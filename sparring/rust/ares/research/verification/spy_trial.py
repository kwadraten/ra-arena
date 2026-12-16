"""Opt-in bilateral retail spy and reconnaissance experiments. Inputs and post-match outputs stay local.

Example from sparring/rust/ares
    python -B research/verification/spy_trial.py --case cash power door \
        --out ../../../runs/spy-experiment --bot ../../../runtime/ares/target/fast/ares-bot.exe \
        --judge ../../../runtime/ares/judge-path/RaArena.exe \
        --host ../../../runtime/ares/judge-path/ra-arena-vera.exe

Both sides use real public observations every 16 frames. Only a completed
match with a matching replay hash reaches the evidence classifier. The map
is an intervention, never an input to a win-rate estimate.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess
import sys

from campaign_fixture import prepare_deployment
from experiment import check
from fixtures import replace_section
from league import ROOT, HOME, fixture_snapshot, sha, write, verdict
from offline import verified

SITE = (62, 81)
TEST = {"cash": "GAREFN", "power": "GAPOWR", "tech": "GATECH", "factory": "GAWEAP",
        "barracks": "GAPILE", "dog": "GAREFN", "door": "GAREFN", "shift": "GAREFN"}
DEFEND = {"door", "shift"}
RECON = {"plane": ("NARADR", "SpyPlaneSpecial"), "reveal": ("NAPSIS", "PsychicRevealSpecial")}
MARK = (79, 54)
SUPPORT = (*RECON, "mutation")


def layout(case):
    if case == "mutation":
        targets = [(1, "E1", x, y) for x,y in [(77,53),(78,54),(79,53),(79,55)]]
        return targets, [(0,"GAPOWR",52,74),(0,"GAPOWR",47,74),(0,"YAGNTC",51,79)], {}
    if case in RECON:
        return [], [(0, "GAPOWR", 52, 74), (0, RECON[case][0], 51, 79),
                    (1, "GAPOWR", *MARK)], {}
    if case in DEFEND:
        delay = 300 if case == "shift" else 0
        troops = [(1, "SPY", 74, 76), (0, "ADOG", 60, 82), (0, "E1", 55, 85)]
        return troops, [(0, TEST[case], *SITE)], {troops[0]: delay}
    troops = [(0, "SPY", 55, 85), (1, "E1", 68, 82)]
    if case == "dog":
        troops.append((1, "ADOG", 61, 82))
    buildings = [(1, TEST[case], *SITE)]
    if case in ("tech", "factory", "barracks"):
        buildings.extend([(0, "GAPOWR", 52, 74), (0, "GAPILE", 51, 79)])
    if case == "factory":
        buildings.extend([(0, "GAWEAP", 46, 83), (0, "GAREFN", 47, 74)])
    return troops, buildings, {}


def compile_map(a, case, root):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]/"rules"))
    try:
        import atlas
        from terrain import build as surface
        raw = atlas.load_map(a.game/"multimd.mix", "PCOFDUNE.MAP")
        meta = atlas.parse(raw.decode("latin1").encode())[0]
        units, sites, delays = layout(case)
        raw = prepare_deployment(raw, meta, units, sites, replace_section, delays=delays)
        if case in SUPPORT:
            # Keep a ground scout from revealing the marker before the radar recharges.
            # This small stock intervention has no replacements for the support rules.
            check(not meta.get("GAPILE"), "unexpected barracks layer")
            raw = replace_section(raw, "GAPILE", {"TechLevel": "-1"})
        rules = (a.ini/"rulesmd.ini").read_bytes()
        art = (a.ini/"artmd.ini").read_bytes()
        plan = atlas.build(raw, rules, [0, 1])
        floor = surface(raw, rules, art, a.ini, a.game)
        check(plan["source"] == floor["source"] and plan["rules"] == floor["rules"],
              "map/rules mismatch")
        (root/"trial.map").write_bytes(raw)
        write(root/"atlas.json", plan)
        write(root/"terrain.json", floor)
        return plan["source"] + "-" + plan["rules"]
    finally:
        sys.path.pop(0)


def rows(file):
    with file.open(encoding="utf8") as f:
        for line in f:
            yield json.loads(line)


def veteran(case, records, first):
    """Require the first observed rank on a new body at its own exit.

    The replay's aggregate kill counter also changes with ownership.
    Confirm the matching build queue on the preceding decision instead.
    """
    lane, code = ("vehicle", "MTNK") if case == "factory" else ("infantry", "E1")
    for prev, row in zip(records, records[1:]):
        a, b = prev["ledger"], row["ledger"]
        if prev["frame"] <= first or a["units"].get("SPY", 0):
            continue
        if b["units"].get(code, 0) != 1 + a["units"].get(code, 0):
            continue
        if not any(q[:2] == [lane, code] and q[2] >= 75 for q in a["queues"]):
            continue
        exits = [(u[1], u[2]) for u in a["assets"] if u[0] == TEST[case] and u[3] > 0]
        before = sum(c == code and v >= 1 for c, _, _, v in a["ranks"])
        old = {actor for actor, unit, *_ in a["roster"] if unit == code}
        arrivals = [(x, y) for actor, unit, x, y, _ in b["roster"]
                    if unit == code and actor not in old]
        if len(arrivals) != 1 or len(old) != a["units"].get(code, 0):
            continue
        nearby = [(x, y, v) for c, x, y, v in b["ranks"] if c == code
                  and (x, y) == arrivals[0]
                  and any((x - i)**2 + (y - j)**2 <= 36 for i, j in exits)]
        # A pre-existing promoted unit can't prove a new veteran delivery.
        if not before and len(nearby) == 1 and nearby[0][2] >= 1:
            return [row["frame"], code, *nearby[0]]


def reconnaissance(case, records, timeline, orders, samples):
    """A new observation and a verified target are independent of a submitted click."""
    check(records and timeline and timeline[0]["frame"] == 0
          and len(records) == len(samples) and all(row["frame"] == tick["frame"] == i*16
          for i, (row, tick) in enumerate(zip(records, samples))), "sample gap")
    station, ability = RECON[case]
    check(not orders[1] and all(not s["orders"] for s in samples), "probe moved")
    check(any(any(o[0] == station and o[3] > 0 for o in s["players"]["p1"]["objects"])
              for s in timeline), "station transfer missing")
    check(any(any(o[:3] == ["GAPOWR", *MARK] and o[3] > 0 for o in s["players"]["p2"]["objects"])
              for s in timeline), "target transfer missing")
    clicks = []
    for row in records:
        for action in row["requests"]:
            fields = action.split(":")
            if len(fields) == 6 and fields[2:4] == ["superweapon", ability]:
                clicks.append([row["frame"], int(fields[4]), int(fields[5])])
    check(orders[0].get("superweapon", 0) == len(clicks), "support admission mismatch")
    seen = [row["frame"] for row in records if any(
        o[0] == "GAPOWR" and abs(o[1]-MARK[0]) <= 1 and abs(o[2]-MARK[1]) <= 1
        for o in row["ledger"]["threats"])]
    updates = [row["frame"] for row in records if "recon_view" in row["skills"]]
    result = dict(orders=len(clicks), clicks=clicks, updates=updates,
                  first_seen=seen[0] if seen else None, evidence="no_order")
    if clicks:
        result["evidence"] = "order"
        window = 1200 if case == "plane" else 96
        if seen and any(f < seen[0] <= f+window and (x-MARK[0])**2+(y-MARK[1])**2 <= 100
                        and any(f < u <= f+window for u in updates) for f,x,y in clicks):
            result["evidence"] = "new_contact"
    return result


def conversion(records, timeline, orders, samples):
    """Corroborate a charged offer by an independent loss and a friendly arrival."""
    check(records and timeline and timeline[0]["frame"] == 0 and len(records) == len(samples)
          and all(q["frame"] == t["frame"] == i * 16
                  for i, (q, t) in enumerate(zip(records, samples))), "sample gap")
    check(not orders[1] and all(not t["orders"] for t in samples), "probe moved")
    check(any(any(o[0]=="YAGNTC" and o[3]>0 for o in t["players"]["p1"]["objects"])
              for t in timeline), "station transfer missing")
    check(any(len(t["infantry"]) == 4 for t in samples), "target transfer missing")
    def nearby(p, x, y):
        return (p[0]-x)**2 + (p[1]-y)**2 <= 25
    def mutants(q, x, y):
        return sum(u[1] == "BRUTE" and nearby(u[2:], x, y) for u in q["ledger"]["roster"])
    clicks = []
    for i, q in enumerate(records):
        for request in q["requests"]:
            a = request.split(":")
            if len(a)==6 and a[2:4] == ["superweapon","GeneticConverterSpecial"]:
                clicks.append((i, int(a[4]), int(a[5])))
    check(orders[0].get("superweapon", 0) == len(clicks), "support admission mismatch")
    intact = all(len(t["infantry"])==4 for t in samples[1:])
    result = dict(orders=len(clicks), intact=intact, evidence="order" if clicks else "no_order")
    for i, x, y in clicks:
        before = sum(nearby(o[1:], x, y) for o in samples[i]["infantry"])
        if before < 3 or mutants(records[i], x, y):
            continue
        for j in range(i+1, min(len(records),i+13)):
            row = records[j]
            born = mutants(row, x, y)
            lost = len(samples[i]["infantry"])-len(samples[j]["infantry"])
            if born and lost >= born and "mutation_arrival" in row["skills"]:
                result.update(evidence="conversion_pair", order_frame=16*i,
                              arrival_frame=16*j, cell=[x,y], lost=lost, born=born)
                return result
    return result


def evaluate(case, records, timeline, orders, samples):
    """Require a separate effect witness. Disappearance alone never qualifies."""
    if case in RECON:
        return reconnaissance(case, records, timeline, orders, samples)
    if case == "mutation":
        return conversion(records, timeline, orders, samples)
    attacker, defender = ("p2", "p1") if case in DEFEND else ("p1", "p2")

    def spy_at(step):
        return [o[1:3] for o in step["players"][attacker]["objects"] if o[0] == "SPY"]

    def alive(step):
        return any(o[:3] == [TEST[case], *SITE] and o[3] > 0
                   for o in step["players"][defender]["objects"])

    check(timeline and records and records[0]["frame"] == timeline[0]["frame"] == 0,
          "empty evidence")
    check(len(records) == len(samples) and all(
        row["frame"] == tick["frame"] == 16 * i
        for i, (row, tick) in enumerate(zip(records, samples))), "sample gap")
    check(any(alive(s) for s in timeline), "fixture transfer missing")
    tags = Counter(tag for row in records for tag in row["skills"]
                   if tag.startswith(("guard_", "raid_", "cell_", "spy_")))
    if case in DEFEND:
        entries = [r["frame"] for r in samples if "infiltrate" in r["orders"]]
        present = any(s["spy"] for s in samples)
    else:
        entries = [row["frame"] for row in records if any(
            i[:5] == ["infiltrate", TEST[case], *SITE, "SPY"] for i in row["ledger"]["intents"])]
        present = any(row["ledger"]["units"].get("SPY", 0) for row in records)
    count = orders[1 if case in DEFEND else 0].get("infiltrate", 0)
    check(count == len(entries), "wrong target or mismatched order count")
    check(present, "operative did not spawn")
    output = dict(orders=count, entry_frames=entries, skills=dict(tags),
                  target=TEST[case], target_intact=alive(timeline[-1]),
                  spy_ever_present=present, spy_remaining=bool(spy_at(timeline[-1])),
                  evidence="order" if count else "no_order")
    first = entries[0] if entries else 0
    # Stolen credits are booked as spending. The observer never buys,
    # sells or harvests, so any other debit invalidates this comparison.
    probe = [s["players"]["p2"] for s in timeline]
    check(not set(orders[1]) - ({"disguise", "infiltrate", "march"} if case in DEFEND else set())
          and all(not p["production"] and p["stats"]["built"] == 0
                  and p["stats"]["spent"] == (0 if case in DEFEND else
                      probe[0]["credits"] - p["credits"]) for p in probe),
          "unexpected production or unexplained probe debit")
    pair_cash = [[s["frame"], s["players"]["p1"]["credits"],
                  s["players"]["p2"]["credits"]] for s in timeline]
    output["balances"] = pair_cash
    if case in DEFEND:
        gain = pair_cash[-1][2] - pair_cash[0][2]
        if count and gain > 0 and output["target_intact"]:
            output.update(evidence="cash_lost", transfer=gain)
        elif (count and not output["spy_remaining"] and not samples[-1]["spy"]
              and output["target_intact"] and gain == 0):
            output["evidence"] = "no_transfer_after_attempt"
        return output
    after = [s for s in timeline if s["frame"] > first and alive(s)]
    if not count or not after:
        return output
    if TEST[case] == "GAREFN":
        for s in after:
            ours = s["players"]["p1"]
            stolen = pair_cash[0][2] - s["players"]["p2"]["credits"]
            net = ours["credits"] + ours["stats"]["spent"] - pair_cash[0][1]
            if stolen == pair_cash[0][2] // 2 and net == stolen and not spy_at(s):
                output.update(evidence="matched_cash_transfer", transfer=stolen, frame=s["frame"])
                break
    elif case == "power":
        power = [(s["frame"], s["power"]) for s in samples if s["frame"] >= first]
        if power and power[0][1] > 0 and output["target_intact"]:
            start = next((f for f, p in power if p == 0), None)
            stop = next((f for f, p in power if start and f > start and p > 0), None)
            if stop and stop - start >= 16 and any(
                    start <= s["frame"] < stop and s["players"][defender]["power"][0] == 0
                    for s in after):
                output.update(evidence="power_recovered_after_zero", frame=start,
                              restored=stop, duration=stop-start)
    elif case == "tech":
        offers = [r["frame"] for r in records if "CCOMAND" in r["ledger"].get("unlocks", ())]
        if offers and min(offers) > first:
            output.update(evidence="new_stolen_tech_offer", frame=min(offers))
    else:
        delivery = veteran(case, records, first)
        if delivery:
            output.update(evidence="veteran_at_delivery", example=delivery)
    return output


def contrast(case, active, control, legacy=False, *, shroud=True):
    """Test the predicted effect, including abstention when the target is already visible."""
    if case in RECON:
        check(not control["orders"], "reconnaissance ablation leaked an order")
        if not shroud:
            return (active["first_seen"] == control["first_seen"] in (0, 16)
                    and not active["orders"] and not active["updates"] and not control["updates"])
        return active["evidence"] == "new_contact" and control["first_seen"] is None
    if case == "mutation":
        check(not control["orders"], "conversion ablation leaked an order")
        return active["evidence"] == "conversion_pair" and control["intact"]
    if case in DEFEND:
        return (active["evidence"] == "no_transfer_after_attempt"
                and control["evidence"] == "cash_lost")
    success = {"power": "power_recovered_after_zero", "tech": "new_stolen_tech_offer",
               "factory": "veteran_at_delivery", "barracks": "veteran_at_delivery"}
    effect = success.get(case, "matched_cash_transfer")
    if not legacy:
        check(not control["orders"], "entry ablation leaked an order")
    return active["evidence"] == effect and control["evidence"] != effect


def run(a, case, root, key, ablate):
    arm = "control" if ablate else "active"
    d = root/arm
    d.mkdir()
    defend = case in DEFEND
    probe = Path(__file__).with_name("spy_probe.py").resolve()
    flags = ["--ablate", ablate] if ablate else []

    botargs = ["--atlas", root/"atlas.json", key, "--terrain", root/"terrain.json",
               "--rules", a.ini/"rulesmd.ini", "--art", a.ini/"artmd.ini",
               "--metrics", d/"ares.tsv", "--diagnostics", d/"ares.jsonl", "--record-economy",
               "--planner", "asymmetric", "--nodes", 96, "--free", 4, "--match-info", "--short-game",
               "--redeploy", *flags]
    cfg = dict(map=str(root/"trial.map"), rules="full", gameMode="yr:battle",
               intervalFrames=16, scenarioSeed=a.seed, startingCredits=1000 if case in SUPPORT else 10000, unitCount=0,
               maxFrames=5120 if case in SUPPORT else 6400 if case=="shift" else 3200 if case in ("barracks", "factory", "tech") else 1920,
               shroud=a.shroud, fogOfWar=False, superweapons=case=="mutation", crates=False, repeats=1,
               botMs=600, shortGame=True, mcvRedeploy=True, trace="none",
               lineup=[dict(bot=k, side=0, waypoint=i) for i, k in enumerate(("ares", "probe"))],
               bots=dict(ares=dict(kind="exe", path=str(a.out/"ares-bot.exe"), args=list(map(str,botargs))),
                         probe=dict(kind="exe", path=sys.executable, args=["-I","-B",str(probe),
                                     "active" if defend else "passive", str(d/"probe.jsonl")])))
    write(d/"config.json",cfg)
    cmd=[a.judge, "run", "--config", d/"config.json", "--game", a.game, "--vera-host", a.host,
         "--out", d/"match", "--allow-exe-bots"]
    with (d/"stdout.log").open("xb") as log:
        job = subprocess.run(cmd,stdout=log, stderr=subprocess.STDOUT,timeout=a.timeout)
    check(job.returncode in (0, 2), f"intervention failed {d}")
    result = next(rows(d/"match/results.jsonl"))
    check(verdict(result, "probe") == "timeout" and not any(result["platformStalls"])
          and result["frames"][0] == cfg["maxFrames"] and result["seed"] == a.seed,
          f"invalid observation window {d}")
    verified(a,d,dict(frames=cfg["maxFrames"], hash=result["stateHash"]))
    timeline = list(rows(d/"positions.jsonl"))
    events = list(rows(d/"ares.jsonl"))
    check(len(events)*16 == cfg["maxFrames"], "missing seat samples")
    score = evaluate(case, events, timeline, result["ordersByKind"], list(rows(d/"probe.jsonl")))
    score.update(ablation=ablate, state_hash=result["stateHash"],verified=True,
                 sha256={name:sha(d/name) for name in
                         ("positions.jsonl", "config.json", "ares.jsonl", "probe.jsonl", "match/replays/round-1.json")})
    write(d/"effect.json",score)
    print(case,arm,score["evidence"],score.get("transfer"),score["orders"],flush=True)
    return score


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out",type=Path,required=True)
    for flag in ("bot","judge","host"):
        p.add_argument("--"+flag,type=Path,required=True)
    p.add_argument("--case",nargs="+",dest="cases",choices=(*TEST, *SUPPORT),required=True)
    p.add_argument("--seed",type=int,default=42)
    p.add_argument("--game",type=Path,default=ROOT/"runtime/yr")
    p.add_argument("--ini",type=Path,default=ROOT/"ini")
    p.add_argument("--shroud",action=argparse.BooleanOptionalAction,default=False)
    p.add_argument("--timeout",type=int,default=240)
    p.add_argument("--legacy", action="store_true",
                   help="compare to fallback raid logic instead of disabling every spy entry")
    a=p.parse_args()
    for k,v in vars(a).items():
        if isinstance(v,Path):
            setattr(a,k,v.resolve())
    check(a.out.is_relative_to((ROOT/"runs").resolve()) and len(set(a.cases))==len(a.cases)
          and 0 < a.seed <= 100000000 and 10 <= a.timeout <= 3600, "invalid experiment")
    a.out.mkdir(parents=True)
    fixture_snapshot(a.bot,a.out/"ares-bot.exe",HOME/"fixture-binaries")
    files=[a.out/"ares-bot.exe",a.host,a.judge,Path(__file__).with_name("spy_probe.py"),
           a.ini/"rulesmd.ini",a.ini/"artmd.ini"]
    if a.judge.with_suffix(".dll").exists():
        files.append(a.judge.with_suffix(".dll"))
    initial={str(f):sha(f) for f in files}
    write(a.out/"inputs.json",dict(sha256=initial,cases=a.cases,interval=16,
                                   shroud=a.shroud, seed=a.seed, legacy=a.legacy))
    results={}
    for case in a.cases:
        root=a.out/case
        root.mkdir()
        key=compile_map(a,case,root)
        off = ("mutation" if case == "mutation" else "recon-support" if case in RECON else "counterespionage" if case in DEFEND
               else "infiltration" if a.legacy else "spy-entry")
        results[case]=[run(a,case,root,key,arm) for arm in (None,off)]
        check(all(sha(Path(f))==v for f,v in initial.items()),"changed binaries")
    write(a.out/"summary.json", results)
    write(a.out/"contrasts.json", {case: contrast(case, *pair, legacy=a.legacy, shroud=a.shroud)
                                   for case, pair in results.items()})


if __name__=="__main__":
    main()
