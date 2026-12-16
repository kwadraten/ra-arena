"""Deterministic game-only counterfactuals. Run python -B check_control.py, see CONTROL.md."""
from dataclasses import dataclass
from itertools import product
from collections import deque


@dataclass(frozen=True)
class Site:
    name: str
    x: int
    y: int
    w: int
    h: int
    cost: int
    delay: int
    provider: bool = True
    adjacent: int = 2

    def cells(self):
        if not (1 <= self.w <= 8 and 1 <= self.h <= 8):
            raise ValueError(f"invalid foundation {self}")
        return frozenset(product(range(self.x, self.x + self.w), range(self.y, self.y + self.h)))

    def reaches(self, providers):
        def gap(x, y):
            return max(self.x - x, x - self.x - self.w + 1,
                       self.y - y, y - self.y - self.h + 1, 0)

        return any(0 < gap(x, y) <= self.adjacent + 1 for x, y in providers)


def extension(start, candidates, goal, *, blocked=(), exits=(), cash=4000, reserve=500,
              budget=1000, depth=4):
    """Find feasible chains in a declared finite set, never infer actual host offers."""
    if len(candidates) > 24 or not 0 <= depth <= 6 or not 0 <= budget <= 20000:
        raise ValueError("invalid search bounds")
    if min(cash, reserve) < 0 or any(min(s.cost, s.delay) < 0 for s in (*candidates, goal)):
        raise ValueError("negative cost, delay or funds")
    choices = sorted(candidates, key=lambda s: (s.name, s.x, s.y))
    outcomes = []
    expanded = 0
    truncated = False

    def visit(providers, occupied, path, cost, delay):
        nonlocal expanded, truncated
        if expanded == budget:
            truncated = True
            return
        expanded += 1
        for site in [goal] + (choices if len(path) < depth else []):
            cells = site.cells()
            if cost + site.cost + reserve > cash or occupied & cells or not site.reaches(providers):
                continue
            if site == goal:
                outcomes.append((delay + site.delay, cost + site.cost, path + (site.name,)))
            elif site.provider:
                visit(providers | cells, occupied | cells, path + (site.name,),
                      cost + site.cost, delay + site.delay)

    visit(set(start), set(start) | set(blocked) | set(exits), (), 0, 0)
    return min(outcomes, default=None), truncated


def walk(rows, bridge_open):
    """Synthetic observed terrain. '.' open, '#' blocked, '?' unknown, '=' bridge."""
    if not 0 < len(rows) <= 64 or not 0 < len(rows[0]) <= 64:
        raise ValueError("map outside bounds")
    if any(len(row) != len(rows[0]) or set(row) - set(".#?=SG") for row in rows):
        raise ValueError("invalid grid")
    cells = {(x, y): value for y, row in enumerate(rows) for x, value in enumerate(row)}
    if any(sum(value == key for value in cells.values()) != 1 for key in "SG"):
        raise ValueError("missing or ambiguous endpoint")
    start = next(p for p in cells if cells[p] == "S")
    queue = deque([(start, 0)])
    seen = {start}
    while queue:
        (x, y), steps = queue.popleft()
        if cells[x, y] == "G":
            return steps
        for p in ((x + 1, y), (x, y + 1), (x - 1, y), (x, y - 1)):
            if p not in seen and cells.get(p) in (".", "G", "=" if bridge_open else "."):
                seen.add(p)
                queue.append((p, steps + 1))
    return None


def income(time, opening, travel, *, stock=10, queue=0, load=700):
    """One ordinary synthetic hauler, receive only completed deposits."""
    if min(time, opening, stock, travel, queue, load) < 0:
        raise ValueError("negative production parameter")
    cycles = max(0, time - opening) // (8 + 2 * travel + queue)
    return min(stock, cycles) * load


def relocation(time, distance, *, redeploy, mobile, destination, detour,
               pause=0, stock=10, queue=0):
    """Increment relative to the old depot. Inputs are synthetic ticks and credits."""
    if not (redeploy or mobile) or not destination or detour is None:
        return None
    old = income(time, 0, distance, stock=stock)
    new = income(time, detour + 8, 1, stock=stock, queue=queue)
    return new - old - pause


def derrick(passive, payments, cost=500):
    """Payments counted by observed events, not inferred from elapsed frames."""
    if min(payments, cost) < 0:
        raise ValueError("negative amount")
    return 1000 * int(passive) + 20 * payments - cost


@dataclass(frozen=True)
class Task:
    key: str
    actors: frozenset
    site: str
    eta: int
    expiry: int
    gain: int


def allocate(tasks, now, live, reserved):
    """Pick compatible optional jobs. One snapshot, no orders, no future ID reuse."""
    if len(tasks) > 12 or len({t.key for t in tasks}) != len(tasks):
        raise ValueError("too many tasks or duplicate key")
    valid = sorted((t for t in tasks if t.actors and t.actors <= live and
                    not t.actors & reserved and 0 <= t.eta <= t.expiry - now),
                   key=lambda t: t.key)
    best = (0, ())
    for mask in range(1 << len(valid)):
        jobs = [job for i, job in enumerate(valid) if mask & (1 << i)]
        if len({job.site for job in jobs}) < len(jobs):
            continue
        if len(set().union(*(t.actors for t in jobs))) < sum(len(t.actors) for t in jobs):
            continue
        score = sum(t.gain for t in jobs)
        best = min(best, (-score, tuple(t.key for t in jobs)))
    return -best[0], best[1]


BASE = {(0, 0)}
POWER = Site("NAPOWR", 3, 0, 3, 2, 600, 4)
BARRACKS = Site("NAHAND", 8, 0, 2, 2, 500, 3)
GOAL = Site("NAREFN", 12, 0, 4, 3, 2000, 10)
BRIDGE = ("S.=.G", "##.##", ".....")
JOBS = (
    Task("protect", frozenset("A"), "mine", 2, 4, 450),
    Task("escort", frozenset("AB"), "oil", 3, 4, 600),
    Task("deny", frozenset("B"), "exit", 4, 4, 250),
)


def main():
    print("C01-05", extension(BASE, [POWER, BARRACKS], GOAL),
          "exit protected", extension(BASE, [POWER, BARRACKS], GOAL, exits=[(9, 0)]))
    for stock, queue in ((10, 0), (2, 0), (10, 20)):
        print("C06-08", stock, queue, relocation(90, 8, redeploy=True, mobile=False,
              destination=True, detour=12, pause=600, stock=stock, queue=queue))
    print("C09-10", [derrick(p, n) for p, n in ((True, 0), (False, 24), (False, 25))])
    print("C11-12", [walk(BRIDGE, opened) for opened in (True, False)])
    print("C13-14", [allocate(JOBS, tick, set("AB"), set()) for tick in (0, 1, 5)])


if __name__ == "__main__":
    main()
