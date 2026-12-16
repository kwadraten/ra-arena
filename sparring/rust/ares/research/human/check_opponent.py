"""Offline behavioral hypotheses, not opponent identification.

python -B check_opponent.py < public-events.jsonl
See OPENRA.md for evidence contracts. Each row covers a single observed
approach and includes the complete set of NEW events for that frame.
"""
import json
import sys
from collections import deque

# Independent families. A position sample or the same event on two frames
# may not stand in for a second family.
RULES = {
    "O1": (("new_wave", "rear_closing"), ("route_quiet", "formation_retreat")),
    "O2": (("leader_waits", "rear_closing"), ("formation_retreat", "formation_breaks")),
    "O3": (("group_damage", "formation_retreat"), ("renewed_push", "new_wave")),
    "O4": (("economic_pressure", "front_thins", "group_turns_home"),
           ("fresh_local_defenders", "front_reoccupied")),
    "O5": (("outward_build", "mine_roundtrip", "both_bases"), ("old_site_empty",)),
    "O6": (("sortie_return", "air_corridor_reused"), ("air_quiet",)),
    "O7": (("main_contact", "parallel_special"), ("carrier_clear_window",)),
    "O8": (("sea_presence", "coast_approach"), ("coast_parallel",)),
    "O9": (("wave_composition_repeats", "route_repeats"), ("different_composition",)),
    "O10": (("rebuild_at_exit", "old_site_empty"), ("both_bases",)),
}
ABSENCE = frozenset(("route_quiet", "air_quiet", "old_site_empty",
                     "carrier_clear_window", "front_thins"))
VOCAB = frozenset(e for pair in RULES.values() for family in pair for e in family)
TICK = 16
TTL = 12 * TICK


class Route:
    """One route in one current game. No world state lookup or persistence."""

    def __init__(self):
        self.frame = None
        self.support = {key: deque() for key in RULES}
        self.active = set()

    def observe(self, frame, events=(), covered=False, horizon_met=False):
        if (type(frame) is not int or frame < 0 or frame % TICK or
                self.frame is not None and frame <= self.frame):
            raise ValueError("one increasing observation per tick")
        if type(covered) is not bool or type(horizon_met) is not bool:
            raise ValueError("coverage must be explicit")
        if (not isinstance(events, (list, tuple)) or len(events) > len(VOCAB)
                or not all(isinstance(e, str) and e in VOCAB for e in events)):
            raise ValueError("unknown or nonpublic event family")
        current = set(events)
        # Discontinuity or incomplete coverage cannot support claims about
        # what was missing during a required window.
        if not (covered and horizon_met and self.frame == frame-TICK):
            current -= ABSENCE
        self.frame = frame
        previous = self.active
        self.active = set()
        rejected = set()
        for key, (required, contrary) in RULES.items():
            history = self.support[key]
            while history and frame-history[0][0] >= TTL:
                history.popleft()
            if current.intersection(contrary):
                if history:
                    rejected.add(key)
                history.clear()
                continue
            history.extend((frame, event) for event in required if event in current)
            if (len({f for f, _ in history}) >= 2 and
                    len({e for _, e in history}) == len(required)):
                self.active.add(key)
        return dict(active=sorted(self.active), raised=sorted(self.active-previous),
                    contradicted=sorted(rejected), expired=sorted(previous-self.active-rejected))


def main(rows):
    routes = {}
    for i, row in enumerate(rows):
        if i >= 65536 or len(row) > 4096:
            raise ValueError("event input limit")
        data = json.loads(row)
        if not isinstance(data, dict) or set(data) != {"route", "frame", "events", "covered", "horizon_met"}:
            raise ValueError("expected one public route record")
        route = data.pop("route")
        if type(route) is not int or not 0 <= route < 64:
            raise ValueError("use a bounded local route index")
        state = routes.setdefault(route, Route()).observe(**data)
        yield dict(route=route, frame=data["frame"], **state)


if __name__ == "__main__":
    for result in main(sys.stdin):
        print(json.dumps(result))
