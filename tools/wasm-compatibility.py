"""Summarize independent opening probes for one Wasm file. Never grants rating eligibility.

Run with --module opening.wasm and one or more of --arena, --desktop and --browser
pointing to locally produced JSON reports. Use --out NEW.json to save the result.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def hex_id(value, length=64):
    require(isinstance(value, str) and re.fullmatch(f"[0-9a-f]{{{length}}}", value), "invalid digest")
    return value


def check_native(report, target):
    require(report["version"] == 1 and report["suite"] == target + "-opening", "wrong native probe")
    movement = report["maxDeltaX"]
    require(report["map"] == "XMP02T2.MAP" and report["seed"] == 498121141 and
            report["seats"] == 2 and report["frames"] == 1600 and report["trained"] == "E1" and
            isinstance(movement, list) and len(movement) == 2 and all(type(dx) is int and dx >= 3 for dx in movement),
            "expected production and movement on both native seats")
    fields = dict(probeSha256=hex_id(report["probeSha256"]), map=report["map"], seed=report["seed"],
                  seats=report["seats"], frames=report["frames"], trained=report["trained"], maxDeltaX=movement)
    if target == "browser":
        require(isinstance(report["browserVersion"], str) and report["browserVersion"].strip(), "missing browser")
        fields["browserVersion"] = report["browserVersion"]
    return fields


def check_arena(report):
    require(report["version"] == 2 and report["suite"] == "mixed-opening" and
            report["ranked"] is False and report["terminalVerified"] is False and
            report["replayVerifiedWithoutModule"] is True, "expected verified unranked opening replay")
    expected = {"yr:battle": (1, "E1"), "yr:duel": (6, "ADOG"),
                "yr:navalwar": (8, "GGI"), "yr:meatgrind": (7, "E1")}
    builds, coverage, results = set(), {}, []
    for case in report["cases"]:
        ctx, runs = case["context"], case["runs"]
        moon, cpp = ctx["bots"]["Moon"], ctx["bots"]["Cpp"]
        require(moon["kind"] == "wasm" and moon["sha256"] == report["moduleSha256"] and
                moon["workerKind"] == "wasmtime-appcontainer" and cpp["kind"] == "cpp",
                "inconsistent opening bot identity")
        builds.add((hex_id(moon["workerSha256"]), hex_id(cpp["sha256"]), hex_id(ctx["engine"], 40)))
        mode, map_id = ctx["mode"], hex_id(ctx["mapSha256"])
        effective = ctx["effectiveMode"]
        require(effective["namespace"] == "yr" and effective["unitCount"] == 0 and
                (effective["originalRow"], ctx["trained"]) == expected[mode], "unexpected opening mode or unit")
        require(mode not in coverage.setdefault(map_id, set()), "duplicate map and mode")
        coverage[map_id].add(mode)
        require(ctx["timing"]["mode"] == "lockstep" and ctx["timing"]["noCpuLimit"] is False and
                ctx["timing"]["botCpuMs"] > 0, "missing CPU limit")
        require(len(runs) == 2 and {r["moonSeat"] for r in runs} == {1, 2}, "missing seat reversal")
        for run in runs:
            require(type(run["moonSeat"]) is int and len(run["workers"]) == 2, "invalid seats")
            seat = run["moonSeat"] - 1
            require(run["moonWaypoint"] == seat and run["frames"] == 2400 and run["status"] == "timeout"
                    and run["workers"][seat] == moon["workerKind"] and run["workers"][1-seat] == "cpp-appcontainer",
                    "missing opening or worker isolation")
            orders = run["orders"][seat]
            require(run["movementSeen"] is True and isinstance(run["trainedTypes"], list)
                    and ctx["trained"] in run["trainedTypes"] and
                    orders.get("produce", 0) > 0 and orders.get("move", 0) + orders.get("march", 0) > 0,
                    "opening did not produce and move")
            hex_id(run["stateHash"], 16)
        results.append(dict(mode=mode, mapSha256=map_id, rulesHash=hex_id(ctx["rulesHash"], 16),
                            forcedOptionsSha256=hex_id(ctx["forcedOptionsSha256"]), trained=ctx["trained"]))
    pair = {"yr:battle", "yr:navalwar"}
    require(sorted(coverage.values(), key=len) == [pair, pair | {"yr:duel", "yr:meatgrind"}],
            "incomplete opening matrix")
    require(len(builds) == 1, "changed build within matrix")
    worker, cpp, engine = builds.pop()
    return dict(hostSha256=hex_id(report["hostSha256"]), workerSha256=worker, opponentSha256=cpp,
                engine=engine, replayVerifiedWithoutModule=True, cases=results)


def summarize(module, **reports):
    sha = digest(module.read_bytes())
    summary = dict(version=1, moduleSha256=sha, scope="opening-only", ratingEligible=False, targets={})
    for target, path in reports.items():
        if not path:
            summary["targets"][target] = dict(status="untested")
            continue
        raw = path.read_bytes()
        report = json.loads(raw)
        require(report["moduleSha256"] == sha, f"{target} used another module")
        details = check_arena(report) if target == "arena" else check_native(report, target)
        summary["targets"][target] = dict(status="passed", evidenceSha256=digest(raw), **details)
    return summary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", type=Path, required=True)
    for name in ("arena", "desktop", "browser"):
        parser.add_argument("--" + name, type=Path)
    parser.add_argument("--out", type=Path)
    args = vars(parser.parse_args())
    out, module = args.pop("out"), args.pop("module")
    if not any(args.values()):
        parser.error("supply at least one report")
    try:
        result = json.dumps(summarize(module, **args), indent=2)
        if out:
            with out.open("x", encoding="utf-8") as f:
                print(result, file=f)
        else:
            print(result)
    except (KeyError, IndexError, TypeError, ValueError, OSError) as error:
        parser.error(str(error))
