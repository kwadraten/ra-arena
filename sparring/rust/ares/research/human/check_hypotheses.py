"""Offline, bounded research checks. See VALIDATION.md for assumptions and commands."""
from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
import unittest


def read(path):
    with path.open("rb") as src:
        data = src.read(8_388_609)
    if len(data) > 8_388_608:
        raise ValueError(f"input exceeds 8 MiB: {path}")
    return data


def fields(data):
    """Narrow ASCII INI subset. Reject conflicting values when queried."""
    result = {}
    section = ""
    for row in data.decode("latin1").splitlines():
        line = row.partition(";")[0].strip()
        if line.startswith("[") and line.endswith("]"):
            section = line[1:-1].strip().lower()
        elif "=" in line:
            key, value = line.split("=", 1)
            result.setdefault((section, key.strip().lower()), set()).add(value.strip())

    def get(name, key):
        values = result.get((name.lower(), key.lower()), set())
        if len(values) != 1:
            raise ValueError(f"missing or ambiguous [{name}] {key}: {sorted(values)}")
        return next(iter(values))

    return get


def transfer(cash, rate):
    # Applicable here only to the retail half-share and nonnegative credits.
    if cash < 0 or rate != 0.5:
        raise ValueError("outside retail half-share model")
    return cash // 2


def oil_net(old_passive, paid_ticks, startup, amount, cost):
    if paid_ticks < 0:
        raise ValueError("negative payments")
    return startup * old_passive + paid_ticks * amount - cost


def refund(price, soylent, rate):
    # Ordinary human player, unit country and factory multipliers.
    return soylent if soylent else int(price * rate)


def speed(output, drain, floor, cap, penalty):
    if min(output, drain) < 0:
        raise ValueError("negative power")
    if output >= drain:
        return 1
    return min(cap, max(floor, 1 - (1 - output / drain) * penalty))


def ready_tick(cooldown, period):
    if cooldown < 0 or period < 1:
        raise ValueError("invalid clock")
    return ((cooldown + period - 1) // period) * period


def timely_credit(cargo, value, arrival, deadline, shortage):
    return arrival <= deadline and cargo * value >= shortage


def better_split(gains, main_loss, overhead):
    return sum(gains) > main_loss + overhead


def check(label, actual, expected):
    if actual != expected:
        raise AssertionError(f"{label}: observed {actual!r}, expected {expected!r}")


def verify_rules(path):
    raw = read(path)
    get = fields(raw)
    print("rules_sha256", sha256(raw).hexdigest())
    def number(section, name):
        return int(get(section, name))

    def cost(unit):
        return number(unit, "Cost")

    rate = float(get("General", "SpyMoneyStealPercent"))
    check("S03: spy cash", [transfer(n, rate) - cost("SPY")
                            for n in (0, 999, 1999, 2000, 2001, 2002, 6000)],
          [-1000, -501, -1, 0, 0, 1, 2000])
    check("S02: blackout", number("General", "SpyPowerBlackout"), 1000)
    check("S03: candidate", number("NAREFN", "Storage") > 0, True)
    startup, amount, delay = [number("CAOILD", f"ProduceCash{k}") for k in ("Startup", "Amount", "Delay")]
    check("E11: oil", (startup, amount, delay), (1000, 20, 100))
    for eng in ("ENGINEER", "YENGINEER", "SENGINEER"):
        check(f"E11: {eng}", [oil_net(p, n, startup, amount, cost(eng))
                               for p, n in ((True, 0), (False, 0), (False, 24), (False, 25))],
              [500, -500, -20, 0])
    rate = int(get("General", "RefundPercent").removesuffix("%")) / 100
    check("Y01: refund default", rate, 0.5)
    for unit, expected in (("HTNK", 900), ("MTNK", 700), ("SPY", 500), ("ENGINEER", 250)):
        check(f"Y01: {unit}", refund(cost(unit), number(unit, "Soylent"), rate), expected)
    check("Y01: setup", cost("YAGRND") + cost("YURI"), 1400)
    low = [float(get("General", k)) for k in (
        "MinLowPowerProductionSpeed", "MaxLowPowerProductionSpeed", "LowPowerPenaltyModifier")]
    check("S02: power", [speed(n, 100, *low) for n in (0, 50, 75, 99, 100)], [.5, .5, .75, .8, 1])
    for unit, cooldown, next_sample in (("MTNK", 60, 64), ("HTNK", 65, 80)):
        delay = number(get(unit, "Primary"), "ROF")
        check(f"H05: {unit}", (delay, ready_tick(delay, 16)), (cooldown, next_sample))
    for unit in ("GAPILL", "NALASR"):
        check(f"H03: {unit}", (cost(unit), number(unit, "Strength"), number(unit, "Power")), (500, 400, 0))
    check("H01: storage", [number(t, "Storage") for t in ("CMIN", "HARV")], [20, 40])
    check("H01: value", [number(t, "Value") for t in ("Riparius", "Cruentus")], [25, 50])
    print("retail constants and conditional model checks passed")


def verify_oracle(path):
    rows = json.loads(read(path))["infiltrate"]
    count = 0
    for r in rows:
        if (not r["name"].startswith("cash,") or float(r["rules"]["percent"]) != 0.5
                or r["owner"]["balance"] < 0):
            continue
        amount = transfer(r["owner"]["balance"], .5)
        for side, delta in (("owner", -amount), ("infiltrator", amount)):
            check(f"{r['name']} {side}", r["expected"][side]["balance"] - r[side]["balance"], delta)
        count += 1
    check("eligible oracle rows", count, 9)
    print(f"oracle: {count} eligible cash rows checked out of {len(rows)} infiltration rows")


class Synthetic(unittest.TestCase):
    def test_missing_and_conflicting_values(self):
        get = fields(b"[A]\nCost=10\ncost=11\n[B]\ncost=7 ; ok")
        for key in ("cost", "unknown"):
            with self.assertRaises(ValueError):
                get("A", key)
        self.assertEqual(get("b", "Cost"), "7")

    def test_spy(self):
        for cash in (0, 1, 3, 4, 2_147_483_647):
            self.assertIn(cash - 2 * transfer(cash, .5), (0, 1), cash)
        with self.assertRaises(ValueError):
            transfer(-1, .5)

    def test_oil(self):
        self.assertEqual(oil_net(True, 1, 80, 4, 20), 64)
        self.assertEqual(oil_net(False, 1, 80, 4, 20), -16)
        with self.assertRaises(ValueError):
            oil_net(False, -1, 80, 4, 20)

    def test_soylent_precedence(self):
        self.assertEqual(refund(101, 0, .5), 50)
        self.assertEqual(refund(101, 90, .5), 90)

    def test_power(self):
        for output, drain, expected in ((0, 0, 1), (0, 4, .5), (4, 4, 1), (3, 4, .75)):
            self.assertEqual(speed(output, drain, .5, .8, 1), expected, (output, drain))

    def test_clock(self):
        for frames in range(256):
            self.assertLessEqual(frames, ready_tick(frames, 16))
            self.assertLess(ready_tick(frames, 16), frames + 16)
        with self.assertRaises(ValueError):
            ready_tick(1, 0)

    def test_partial_delivery(self):
        for cargo, eta, ok in ((6, 24, True), (5, 24, False), (7, 25, False)):
            self.assertEqual(timely_credit(cargo, 25, eta, 24, 150), ok, (cargo, eta))

    def test_split(self):
        for gains, ok in (((300, 200), True), ((300, 100), False), ((0, 0), False)):
            self.assertEqual(better_split(gains, 350, 50), ok, gains)


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--rules", type=Path)
    parser.add_argument("--oracle", type=Path)
    args = parser.parse_args()
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(Synthetic)
    if not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful():
        raise SystemExit(1)
    for label, path, verify in (("rules", args.rules, verify_rules), ("oracle", args.oracle, verify_oracle)):
        if path is None:
            print(f"SKIP {label}: no --{label} provided")
        else:
            verify(path)
