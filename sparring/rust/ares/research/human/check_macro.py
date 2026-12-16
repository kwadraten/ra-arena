"""Bounded game economy counterfactuals for MACRO.md. No match, network or runtime imports."""
from dataclasses import dataclass
from itertools import product


@dataclass(frozen=True)
class Patch:
    trip: int       # gather + travel, excluding dock service
    dock: int       # one serialized unloading slot
    stock: int      # whole loads
    payout: int
    ready: int = 0  # includes travel for the first assignment and any site opening delay


def deposits(patch, workers, horizon):
    if min(patch.trip, patch.dock) <= 0 or min(patch.stock, patch.payout, patch.ready) < 0:
        raise ValueError("invalid ore or service parameters")
    if not 0 <= workers <= 12 or not 0 <= horizon <= 4096 or patch.stock > 128:
        raise ValueError("outside synthetic bounds")
    available = [patch.ready] * workers
    free = patch.ready
    for i in range(patch.stock if workers else 0):
        slot = i % workers
        free = max(free, available[slot] + patch.trip) + patch.dock
        if free > horizon:
            break
        yield free
        available[slot] = free


def split(patches, workers, horizon):
    """Small identical fleets, independent depots. Unproductive spare slots can idle."""
    if not 1 <= len(patches) <= 3 or not 0 <= workers <= 12:
        raise ValueError("bad allocation size")
    cash = [[len(list(deposits(p, n, horizon))) * p.payout for n in range(workers + 1)]
            for p in patches]
    plans = ((-sum(cash[i][n] for i, n in enumerate(plan)), sum(plan), plan)
             for plan in product(range(workers + 1), repeat=len(patches))
             if sum(plan) <= workers)
    neg, _, assignment = min(plans)
    return -neg, assignment


@dataclass(frozen=True)
class Middle:
    extra_income: int  # relative to staying, including retained home deposits
    idle_loss: int     # separate queue/opportunity cost, no duplicated income
    exposure: int
    move: int
    unfold: int
    support: int       # earliest adequate support arrival, absolute
    threat: int        # earliest hostile arrival, absolute
    mobile: bool = False
    redeploy: bool = True
    reachable: bool = True
    foundation: bool = True
    next_site: bool = True


def middle(m):
    if min(m.idle_loss, m.exposure, m.move, m.unfold, m.support, m.threat) < 0:
        raise ValueError("negative deadline or loss")
    if not ((m.mobile or m.redeploy) and m.reachable and m.foundation and m.next_site):
        return "blocked"
    if max(m.move + m.unfold, m.support) >= m.threat:
        return "late"
    return "compare" if m.extra_income > m.idle_loss + m.exposure else "stay"


@dataclass(frozen=True)
class Window:
    credit: int
    cost: int
    cadence: int
    travel: int
    cutoff: int
    refund: int | None
    sale_delay: int
    swing: int         # conservative added board value per EXTRA arriving unit
    lost_options: int  # rebuilding, defense and expansion in this horizon
    factory: bool = True
    legal: bool = True
    retained: bool = True
    queue_free: int = 0


def sell(w):
    """Whole-unit prepayment, one serial queue, strict arrival before cutoff."""
    if min(w.cost, w.cadence) <= 0 or min(w.credit, w.travel, w.cutoff, w.sale_delay,
                                        w.lost_options, w.queue_free) < 0:
        raise ValueError("bad queue")
    if not (w.factory and w.legal and w.retained) or w.refund is None or w.refund <= 0:
        return "blocked", 0

    def slots(begin):
        return max(0, (w.cutoff - 1 - w.travel - begin) // w.cadence)

    ordinary = min(w.credit // w.cost, slots(w.queue_free))
    first_extra = max(w.sale_delay, w.queue_free + ordinary * w.cadence)
    extra = min((w.credit + w.refund) // w.cost - ordinary, slots(first_extra))
    if extra == 0:
        return "no-window", 0
    return ("compare" if extra * w.swing > w.lost_options else "keep"), extra


if __name__ == "__main__":
    from dataclasses import replace
    p = Patch(6, 2, 40, 500)
    print("M01-03", split([p, Patch(10, 2, 40, 1000)], 6, 24),
          split([p, Patch(10, 2, 40, 1000, 18)], 6, 24))
    m = Middle(1500, 600, 400, 12, 8, 17, 21)
    print("M04-06", middle(m), middle(replace(m, move=13)), middle(replace(m, extra_income=800)))
    w = Window(0, 900, 10, 8, 31, 1500, 2, 1000, 700)
    print("M07-09", sell(w), sell(replace(w, cost=700)), sell(replace(w, credit=1800)))
