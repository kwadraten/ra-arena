"""Ares offline study. See FACTORIES.md. Synthetic by default, optional --rules."""
from argparse import ArgumentParser
from dataclasses import dataclass
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rules"))
from economy import stock_rate
from rules_model import parse
from check_hypotheses import read


@dataclass(frozen=True)
class Line:
    unit: int
    current: int
    after: int
    extra_cost: int
    expansion_step: int
    reserve: int = 0


def run(line, funds, horizon, deposits, *, expand):
    """One continuously demanded product, optional new factory paid over a second queue."""
    if not (0 <= horizon <= 100_000 and len(deposits) <= 2048 and funds >= 0):
        raise ValueError("wallet, horizon or event bound")
    if min(line.current, line.after, line.expansion_step, line.unit, line.extra_cost) <= 0 or line.reserve < 0:
        raise ValueError("invalid product or expansion rate")
    incoming = {}
    for t, value in deposits:
        if not 0 <= t <= horizon or value < 0:
            raise ValueError("invalid deposit")
        incoming[t] = incoming.get(t, 0) + value
    # Fixed source order in this experiment. A late structure completion
    # cannot retroactively change an already armed product timer.
    queue = [[line.unit, 0, line.current]]
    if expand:
        queue.append([line.extra_cost, 0, line.expansion_step])
    expanded = None
    deliveries, stalls = [], [0, 0]
    for t in range(horizon + 1):
        funds += incoming.get(t, 0)
        for i, (balance, progress, due_at) in enumerate(queue):
            if t != due_at:
                continue
            rate = line.expansion_step if i else (line.after if expanded is not None else line.current)
            due = balance // max(1, 53 - progress)
            if funds - due < line.reserve and due > 0:
                stalls[i] += 1
                queue[i][2] += rate
                continue
            funds -= due
            if progress < 53:
                queue[i] = [balance - due, progress + 1, t + rate]
            elif i:
                expanded = t
                queue[i] = [0, 54, None]
            else:
                deliveries.append(t)
                queue[i] = [line.unit, 0, t + rate]
    return deliveries, expanded, funds, stalls


def can_sell(factories, proceeds, missing, option_loss, benefit, *, eligible=True, queue_ok=True):
    """Keep the only production route in this marginal expansion study."""
    if min(factories, proceeds, missing, option_loss, benefit) < 0:
        raise ValueError("negative asset")
    return (eligible and queue_ok and factories > 1 and
            0 < missing <= proceeds and benefit > option_loss)


class Economics(unittest.TestCase):
    def test_second_factory_online_only_after_completion(self):
        line = Line(900, 13, 10, 2000, 23)
        base = run(line, 10_000, 2600, [], expand=False)
        add = run(line, 10_000, 2600, [], expand=True)
        self.assertEqual(base[:2], ([702, 1404, 2106], None))
        self.assertEqual(add[1], 1242)
        # Last pre-change due frame at 1248 = 96*13. Twelve steps remain.
        self.assertEqual(add[0], [702, 1368, 1908, 2448])

    def test_speed_without_cash_or_with_queued_deposit(self):
        line = Line(900, 13, 10, 2000, 23)
        base = run(line, 1800, 2600, [], expand=False)
        short = run(line, 1800, 2600, [], expand=True)
        recovered = run(line, 1800, 2600, [(600, 8200)], expand=True)
        self.assertEqual(base[0], [702, 1404])
        self.assertLess(len(short[0]), len(base[0]))
        self.assertIsNone(short[1])
        self.assertEqual(recovered[0], [702, 1368, 1908, 2448])

    def test_floor_and_reserve(self):
        for horizon, expected in [(53, 0), (54, 1), (108, 2)]:
            with self.subTest(horizon=horizon):
                line = Line(100, 1, 1, 500, 5, 100)
                self.assertEqual(len(run(line, 700, horizon, [], expand=True)[0]), expected)
        self.assertEqual(run(Line(100, 1, 1, 500, 5, 100), 199, 54, [], expand=False)[0], [])
        with self.assertRaises(ValueError):
            run(Line(100, 0, 1, 500, 5), 199, 54, [], expand=True)

    def test_sell_is_not_automatic(self):
        for n, gap, loss, blocked, result in [
                (1, 800, 50, False, False), (2, 0, 50, False, False), (2, 1001, 50, False, False),
                (2, 1000, 500, False, False), (2, 1000, 499, True, False), (2, 1000, 499, False, True)]:
            with self.subTest(n=n, gap=gap, loss=loss, blocked=blocked):
                self.assertEqual(can_sell(n, 1000, gap, loss, 500, queue_ok=not blocked), result)


def inspect(path):
    rules = parse(read(path))[0]
    for code in "HTNK MTNK LTNK E2 E1 INIT TELE SREF SMCV GAWEAP NABNKR ORCA".split():
        rates = [stock_rate(rules, code, count=i) for i in range(1, 17)]
        print(code, rates, "2 at 99/100", stock_rate(rules, code, 99, 100, 2))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--rules", type=Path)
    args = parser.parse_args()
    if args.rules:
        if not args.rules.is_file():
            raise SystemExit("SKIP missing rules")
        inspect(args.rules)
    else:
        print("SKIP retail rates without --rules")
    for funds in [1800, 10000]:
        for expand in (False, True):
            print(funds, expand, run(Line(900, 13, 10, 2000, 23), funds, 2600, [], expand=expand))
    unittest.main(argv=[sys.argv[0]])
