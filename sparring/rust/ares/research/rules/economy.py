"""Offline cash-clock and two-house ledger for the stock game. No engine imports."""
from dataclasses import dataclass
from fractions import Fraction
import struct


def f32(n):
    return struct.unpack("<f", struct.pack("<f", float(n)))[0]


def chopped(value, precision=53):
    """Exact binary significand truncation for small finite fixture inputs."""
    value = Fraction(value)
    if not value:
        return value
    exponent = abs(value.numerator).bit_length() - value.denominator.bit_length()
    if abs(value) < Fraction(2) ** exponent:
        exponent -= 1
    unit = Fraction(2) ** (exponent - precision + 1)
    return int(value / unit) * unit


def i32(n):
    return (int(n) + 2**31) % 2**32 - 2**31


def deposit(balance, bales, value, income=1., scale=1.):
    amount = f32(bales * scale)
    gain = chopped(chopped(value * Fraction(f32(income))) * Fraction(amount))
    return i32(chopped(balance + gain))


def infiltration(a, b, percent):
    """Cash branch, stock wallets only. Debit capped, credit uses the request."""
    request = int(chopped(b * Fraction(f32(percent))))
    debit = min(b, request)
    return i32(a + request), i32(b - debit), debit


def duration(cost, build_speed, country, multiplier, output, drain, penalty,
             low, high, count, multiple, wall=1.):
    if not 0 <= count <= 256:
        raise ValueError("invalid factory count")
    base = int(chopped(chopped(cost * Fraction(build_speed)) * Fraction(0.9)))
    base = int(chopped(base * Fraction(country)))
    base = int(chopped(base * Fraction(multiplier)))
    ratio = 1 if drain == 0 or output >= drain else chopped(Fraction(output, drain), 24)
    speed = max(Fraction(low), 1 - (1 - ratio) * Fraction(penalty))
    if ratio < 1:
        speed = min(Fraction(high), speed)
    base = int(chopped(base / (speed or Fraction(f32(.01)))))
    if multiple > 0:
        for _ in range(1, count):
            base = int(chopped(base * Fraction(multiple)))
    return int(chopped(base * Fraction(wall)))


def step_rate(total):
    return min(255, max(1, total // 54))


def stock_rate(rules, code, output=100, drain=100, count=1):
    g, obj = rules["General"], rules[code]
    if count < 1:
        raise ValueError("no factory")
    return step_rate(duration(
        int(obj["cost"]), f32(g["buildspeed"]), 1, f32(obj.get("buildtimemultiplier", 1)),
        output, drain, f32(g["lowpowerpenaltymodifier"]), f32(g["minlowpowerproductionspeed"]),
        f32(g["maxlowpowerproductionspeed"]), count, f32(g["multiplefactory"]),
    ))


@dataclass(frozen=True)
class Queue:
    cost: int
    period: int
    demand: int = 1


def curve(initial, queues, deposits, horizon, start=0):
    """Fixed production conditions, ordered queues. No new item without demand."""
    if not 0 <= start <= horizon <= start + 1_000_000 or initial < 0 or len(queues) > 6:
        raise ValueError("invalid horizon, wallet or queue count")
    if any(q.cost < 0 or not 1 <= q.period <= 255 or q.demand < 1 for q in queues):
        raise ValueError("invalid queue")
    income = {}
    for t, n in deposits:
        if t < start or n < 0:
            raise ValueError("invalid deposit")
        if t <= horizon:
            income[t] = income.get(t, 0) + n
    balance, area, last, stalls = initial, 0, start, 0
    unpaid = [q.cost for q in queues]
    progress = [0] * len(queues)
    finished = [[] for _ in queues]
    events = set(income)
    for q in queues:
        events.update(range(start + q.period, horizon + 1, q.period))
    attempts = []
    for t in sorted(events):
        area += balance * (t - last)
        last = t
        balance += income.get(t, 0)
        for j, q in enumerate(queues):
            if t == start or (t - start) % q.period or len(finished[j]) >= q.demand:
                continue
            due = unpaid[j] // max(1, 53 - progress[j])
            held = balance < due
            if held:
                stalls += 1
            else:
                balance -= due
                unpaid[j] -= due
                progress[j] += 1
            attempts.append([t, progress[j], held, balance, j])
            if progress[j] == 54:
                finished[j].append(t)
                if len(finished[j]) < q.demand:
                    progress[j], unpaid[j] = 0, q.cost
    area += balance * (horizon - last)
    return {"balance": balance, "spent": initial + sum(income.values()) - balance,
            "cash_frames": area, "stalls": stalls, "finished": finished,
            "progress": progress, "attempts": attempts}


def oil_income(rules, horizon, neutral=True, missed=(), *, first_due=None, skipped=()):
    """Stock YR. Missed payment rearms, skipped update leaves the timer dead."""
    oil = rules["CAOILD"]
    delay = int(oil["producecashdelay"])
    if not 2 <= delay or not 0 <= horizon <= 1_000_000:
        raise ValueError("invalid oil timer")
    period = delay - 1
    if neutral and int(oil["producecashstartup"]):
        first_due = period
    if first_due is None or not 0 <= first_due <= period:
        raise ValueError("need inherited oil timer phase")
    result = [(0, int(oil["producecashstartup"]))] if neutral else []
    for t in range(first_due, horizon + 1, period):
        if t in skipped:
            break
        if t not in missed:
            result.append((t, int(oil["producecashamount"])))
    return result


@dataclass(frozen=True)
class Swing:
    # Changes relative to the matched alternative. Never debit a purchase twice.
    cash_a: float = 0
    cash_b: float = 0
    assets_a: float = 0
    assets_b: float = 0
    opportunity: float = 0

    @property
    def net(self):
        return self.cash_a - self.cash_b + self.assets_a - self.assets_b - self.opportunity


def transfer(value, held, horizon, *, neutral=False, income_a=0, income_denied=0,
             actor_loss=0, opportunity=0):
    """Terminal balance plus separate asset-time exposure, not a cash equivalent."""
    if value < 0 or not 0 <= held <= horizon or horizon <= 0:
        raise ValueError("invalid exposure")
    terminal = value if held == horizon else 0
    return (Swing(income_a, 0 if neutral else -income_denied,
                  terminal - actor_loss, 0 if neutral else -terminal, opportunity),
            value * held * (1 if neutral else 2))


def protected(value, before, after, expense, opportunity=0):
    if not (0 <= before <= 1 and 0 <= after <= 1) or min(value, expense, opportunity) < 0:
        raise ValueError("invalid cost or probability")
    return Swing(cash_a=-expense, assets_a=(before - after) * value, opportunity=opportunity)
