"""Second seat for the explicitly authored infiltration trials.

Read current public aliases only. This seat does not load the map, replay,
a simulator, Ares state, or the other controller's telemetry. Run through
spy_trial.py. The passive arm issues no orders, including production.
"""
import json
import sys


class Probe:
    def __init__(self, active):
        self.active = active
        self.masked = False
        self.entry = None
        self.scouted = False

    def act(self, w):
        if not self.active:
            return []
        spy = next((u for u in w["units"] if u["type"] == "SPY"), None)
        if not spy:
            return []
        sites = {u["id"]: u for u in w["enemies"]}
        candidates = [a for a in w["actions"] if a.get("unit") == spy["id"]
                      and a.get("target") in sites]
        if not self.masked:
            for a in candidates:
                if a["kind"] == "disguise" and sites[a["target"]]["type"] == "E1":
                    self.masked = True
                    return [a["id"]]
        if (not self.scouted and self.entry is None and "march" in spy.get("capabilities", ())
                and not any(s["type"] == "GAREFN" for s in sites.values())):
            # Approach the public scenario landmark once. Wait for the
            # actual visible site and a matching offered infiltration.
            self.scouted = True
            return [f'r:{w["tick"]}:march:{spy["id"]}:67:81']
        if self.entry is not None and w["frame"] - self.entry < 320:
            return []
        for a in candidates:
            target = sites[a["target"]]
            if (a["kind"] == "infiltrate" and target["type"] == "GAREFN"
                    and (target["x"], target["y"]) == (62, 81)):
                self.entry = w["frame"]
                return [a["id"]]
        return []


def main():
    if len(sys.argv) != 3 or sys.argv[1] not in ("passive", "active"):
        raise SystemExit("run via spy_trial.py")
    seat = Probe(sys.argv[1] == "active")
    with open(sys.argv[2], "x", encoding="utf8") as log:
        for line in sys.stdin:
            if line.strip() == "BOOT":
                ans = dict(type="ready", protocolVersion=2, name="probe", version="2")
            else:
                w = json.loads(line)
                picks = seat.act(w)
                admitted = [a["kind"] for a in w["actions"] if a["id"] in picks]
                if picks and picks[0].startswith("r:"):
                    admitted.append("march")
                own = w["economy"]
                # Only the probe's own readings are written. The arbiter
                # joins both streams after the game and replay validation.
                sample = dict(frame=w["frame"], balance=own["credits"],
                              power=own["powerOutput"], orders=admitted,
                              spy=any(u["type"] == "SPY" for u in w["units"]),
                              infantry=[[u["type"], u["x"], u["y"]]
                                        for u in w["units"] if u["type"] == "E1"])
                print(json.dumps(sample), file=log, flush=True)
                ans = dict(type="act", tick=w["tick"], actionIds=picks)
            print(json.dumps(ans), flush=True)


if __name__ == "__main__":
    main()
