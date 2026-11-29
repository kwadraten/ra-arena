"""Measure consecutive MTNK production under one vs two Allied war factories
from a native YR probe trace. Distinguishes queue delay (admitted produce ->
work starting) from build time (work starting -> tank appearing) and verifies
the experimental controls: strict vehicle-lane serialization, constant factory
count per tank, ample power and credits."""
import argparse
import json
import sys
from pathlib import Path

PREDICTED_RATIO = 0.8  # stock rulesmd.ini [General] MultipleFactory=0.8


def load_steps(match_dir: Path):
    traces = sorted(match_dir.glob("trace/round-*/*probe*.jsonl"))
    if not traces:
        raise SystemExit(f"no probe trace under {match_dir}")
    steps = []
    with traces[0].open(encoding="utf-8") as f:
        for line in f:
            row = json.loads(line)
            if row.get("type") == "step":
                steps.append(row)
    if not steps:
        raise SystemExit(f"no steps in {traces[0]}")
    return traces[0], steps


def analyze(steps):
    issues = []  # frames where a produce MTNK order was admitted
    instances = []
    current = None
    prev_tanks = 0
    baseline = None
    lane_violations = []
    power_bad = []
    credit_floor = None
    weap_timeline = []

    for row in steps:
        frame = row["frame"]
        obs = row["observation"]
        eco = obs.get("economy") or {}
        if credit_floor is None or eco.get("credits", 0) < credit_floor:
            credit_floor = eco.get("credits", 0)
        vehicles = [p for p in obs.get("production", []) if p["category"] == "vehicle"]
        if len(vehicles) > 1:
            lane_violations.append(frame)
        weap = sum(1 for b in obs.get("buildings", []) if b.get("type") == "GAWEAP")
        weap_timeline.append((frame, weap))
        raw_tanks = sum(1 for u in obs.get("units", []) if u.get("type") == "MTNK")
        if baseline is None:
            baseline = raw_tanks  # starting units, never destroyed in this fixture
        tanks = raw_tanks - baseline

        active = next((p for p in vehicles if p["type"] == "MTNK" and p["state"] not in ("queued",)), None)
        if active is not None:
            if current is None:
                current = {"start": frame, "progress0": active["progress"], "samples": []}
            current["samples"].append((frame, active["progress"], active["state"]))
            current["last"] = frame
            if eco.get("powerOutput", 0) < eco.get("powerDrain", 0):
                power_bad.append(frame)
        elif current is not None and tanks > prev_tanks:
            current["end"] = frame
            instances.append(current)
            current = None

        if current is None and tanks > prev_tanks:
            # Tank appeared without an observed active sample this step; attach
            # the end to the instance closed above or drop silently.
            pass
        prev_tanks = tanks

        for result in row.get("outcomes", []):
            if result.get("kind") == "produce" and result.get("type") == "MTNK" \
                    and result.get("status") == "admitted":
                issues.append(frame)

    if current is not None:
        raise SystemExit(f"match ended while tank {len(instances) + 1} was still building")

    # Pair instances with their issue frames in order and classify by the
    # factory count that must stay constant across the whole build span.
    if len(issues) != len(instances):
        raise SystemExit(f"{len(issues)} admitted MTNK orders but {len(instances)} completed tanks")
    report = []
    for i, (issue, inst) in enumerate(zip(issues, instances)):
        counts = {w for f, w in weap_timeline if inst["start"] <= f <= inst["end"]}
        if len(counts) != 1 or next(iter(counts)) not in (1, 2):
            raise SystemExit(f"tank {i + 1}: factory count {sorted(counts)} not constant across "
                             f"frames {inst['start']}..{inst['end']}")
        factories = next(iter(counts))
        durations = inst["end"] - inst["start"]
        queue_delay = inst["start"] - issue
        report.append({
            "tank": i + 1, "factories": factories,
            "issued": issue, "workStarted": inst["start"], "appeared": inst["end"],
            "queueDelay": queue_delay, "buildFrames": durations,
            "progressSamples": len(inst["samples"]),
            "firstProgress": inst["progress0"],
        })
    return report, lane_violations, power_bad, credit_floor


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("match", type=Path)
    ap.add_argument("--json", type=Path, default=None)
    args = ap.parse_args()

    trace, steps = load_steps(args.match)
    report, lane_violations, power_bad, credit_floor = analyze(steps)

    one = [r["buildFrames"] for r in report if r["factories"] == 1]
    two = [r["buildFrames"] for r in report if r["factories"] == 2]
    print(f"trace: {trace}")
    for r in report:
        print(f"tank {r['tank']}: {r['factories']} factor{'y' if r['factories'] == 1 else 'ies'} "
              f"issued f{r['issued']} work-start f{r['workStarted']} appeared f{r['appeared']} "
              f"build {r['buildFrames']}f queue-delay {r['queueDelay']}f")
    failures = []
    if len(one) != 2 or len(two) != 4:
        failures.append(f"expected 2 tanks with one factory and 4 with two, got {len(one)}/{len(two)}")
    result = {}
    if one and two:
        m1, m2 = sum(one) / len(one), sum(two) / len(two)
        ratio = m2 / m1
        result = {"oneFactoryMeanFrames": m1, "twoFactoryMeanFrames": m2, "ratio": ratio}
        print(f"mean build: 1 factory {m1:.1f}f {one}; 2 factories {m2:.1f}f {two}")
        print(f"ratio 2/1 = {ratio:.3f} (stock rules predict {PREDICTED_RATIO} from MultipleFactory=0.8)")
        if ratio >= 0.95:
            failures.append(f"two factories were not faster (ratio {ratio:.3f})")
        if not (0.6 <= ratio <= 0.95):
            failures.append(f"ratio {ratio:.3f} far from predicted {PREDICTED_RATIO}")
    delays = [r["queueDelay"] for r in report]
    print(f"queue delays (frames): {delays}; power violations: {len(power_bad)}; "
          f"lane violations: {len(lane_violations)}; credit floor: {credit_floor}")
    if power_bad:
        failures.append(f"low power during production at {power_bad[:5]}")
    if lane_violations:
        failures.append(f"vehicle lane was not strictly serial at {lane_violations[:5]}")
    if credit_floor is None or credit_floor <= 0:
        failures.append("credits hit zero; funding was not ample")

    if args.json:
        payload = {"tanks": report, **result,
                   "queueDelays": delays, "creditFloor": credit_floor,
                   "powerViolations": len(power_bad), "laneViolations": len(lane_violations),
                   "failures": failures}
        args.json.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    if failures:
        for f in failures:
            print(f"FAIL: {f}")
        raise SystemExit(1)
    print("PASS: two war factories produced the same tank faster than one, sharing one vehicle lane.")


if __name__ == "__main__":
    main()
