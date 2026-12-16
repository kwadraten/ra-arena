"""Check the American single-charge fixture pair, including public PDPLANE
and E1 counts. In each RUN/0000/match, use the same host for replay checking:
ra-arena-vera.exe verify --ra2-dir <retail> --replay replays/round-1.json
--config engine/round-1.json --trace-views 0 > seat0.views
python -B check_drop.py RUN/0000 [--control ABLATED/0000]
No opponent command or non-public replay entity enters the analysis.
"""
import argparse
from collections import Counter
import json
from pathlib import Path

from check_infiltration import lines, parse, small, TICK
from drop_fixture import DROP_CASES


def launches(ticks, frames):
    result = []
    if len(ticks) != frames:
        raise ValueError("wrong replay size")
    for tick, entry in enumerate(ticks, 1):
        if entry["tick"] != tick:
            raise ValueError("nonconsecutive replay")
        for c in entry["commands"]:
            if c["owner"] != 0:
                continue
            shot = c["payload"].get("LaunchSuperWeapon")
            if shot is None:
                continue
            x, y = shot["target_rx"], shot["target_ry"]
            if (shot["sw_type_id"] != 8 or c["execute_tick"] != tick
                    or (tick-1) % TICK or not (0 <= x < 512 and 0 <= y < 512)):
                raise ValueError("not the expected stock American launch")
            result.append((tick-1, x, y))
    if len(result) > 1:
        raise ValueError("multiple waves, change analysis horizon")
    return result


def view_lines(path):
    # Verifier emits a TSV line per action, far more than the diagnostic
    # one-row-per-observation cap. Bound bytes as well as individual lines.
    if not path.is_file() or path.stat().st_size > 128 * 1024 * 1024:
        raise ValueError("unexpected public projection size")
    with path.open("rb") as source:
        while raw := source.readline(1048577):
            if len(raw)>1048576:
                raise ValueError("oversize public row")
            yield raw.decode("utf-8").rstrip("\r\n")


def projection(raw, frames, expected):
    samples = []
    verified = False
    for line in raw:
        if line.startswith("VR "):
            _, frame, size = line.split()
            if int(frame) != len(samples)*TICK or int(frame) >= frames or not 0 < int(size) <= 1048576:
                raise ValueError("wrong observation window")
            samples.append({"E1": [], "PDPLANE": [], "MTNK": [], "assets": {},
                            "infantry":set(), "attackers":set(), "enemy_infantry":[]})
        elif line.startswith("a\tattack\t"):
            samples[-1]["attackers"].add(line.split("\t")[2])
        elif line.startswith(("o\t","e\t")):
            group, actor, x, y, category, code, hp, *_ = line.split("\t")
            x, y, hp = int(x), int(y), int(hp)
            if group == "o" and code in ("E1","PDPLANE","MTNK"):
                samples[-1][code].append((x,y))
                if code == "E1":
                    samples[-1]["infantry"].add(actor)
            if group == "e" and code == "E2" and near((x,y),(55,80),16):
                samples[-1]["enemy_infantry"].append((x,y))
            if (group == "e" and category == "building"
                    and (code,x,y) in (("NAWEAP",73,76),("NAPOWR",71,81))):
                samples[-1]["assets"][code] = hp
        elif line.startswith("verified hashes="):
            verified = line == f"verified hashes={frames} final_tick={frames} hash={expected}"
    if not verified:
        raise ValueError("missing or wrong verified replay hash")
    for sample in samples:
        sample["attack_offers"] = len(sample.pop("infantry") & sample.pop("attackers"))
    return samples


def near(p,q,d):
    return (p[0]-q[0])**2 + (p[1]-q[1])**2 <= d*d


def audit(rows, views, shots):
    launch = shots[0] if shots else None
    pivot = launch[1:] if launch else None
    report = dict(launch=launch, first={}, assets_min={}, peak_local=0, peak_growth=0,
                  peak_with_armor=0, peak_near_base=0, defender_hp_min={},
                  peak_hostiles=0, peak_defenders_in_contact=0)
    first = report["first"]
    if not views:
        raise ValueError("missing views")
    initial = len(views[0]["E1"])
    prev = Counter()
    changes = []
    status = dict(peak_falling=0,peak_landed=0,deploy_before_attack=0,ambiguous_frames=0)
    have_status = False
    base_total, base_local = None,None
    for (frame, cash, _, _, _, _, data), view in zip(rows,views,strict=True):
        ledger = data["ledger"]
        if ledger["balance"] != cash or ledger["schema"] != 1:
            raise ValueError("wrong ledger")
        if any(len(view[k]) != ledger["units"].get(k,0) for k in ("E1","PDPLANE","MTNK")):
            raise ValueError("roster mismatch")
        if frame == TICK and not any(a[:3] == ["AMRADR",60,80] for a in ledger["assets"]):
            raise ValueError("airfield was not transferred")
        events = data["skills"]
        for event in events:
            if event.startswith("drop_"):
                first.setdefault(event,frame)
        if "dropStatus" in data:
            have_status = True
            ds = data["dropStatus"]
            falling = set(ds["falling"])
            landed = {key for key, _, _ in ds["landed"]}
            if (len(falling) != len(ds["falling"]) or len(landed) != len(ds["landed"])
                    or falling & landed):
                raise ValueError("conflicting public status")
            if falling or landed:
                if not launch or frame <= launch[0] or "drop_cohort" not in first:
                    raise ValueError("descent status before public cohort")
                if len(falling | landed)>min(len(view["E1"]),8):
                    status["ambiguous_frames"]+=1
            if falling:
                first.setdefault("falling",frame)
                status["peak_falling"] = max(status["peak_falling"],len(falling))
            if landed:
                first.setdefault("landed",frame)
                status["peak_landed"] = max(status["peak_landed"],len(landed))
        if launch and launch[0] == frame and "drop_claim" not in events:
            raise ValueError("launch without current claim")
        for code,hp in view["assets"].items():
            previous_hp = report["assets_min"].get(code,100)
            report["assets_min"][code] = min(previous_hp,hp)
        troops = view["E1"]
        for code,x,y,hp,*_ in ledger["assets"]:
            if code in ("AMRADR","GACNST","GAPOWR") and near((x,y),(55,80),10):
                key=f"{code}@{x},{y}"
                report["defender_hp_min"][key]=min(hp,report["defender_hp_min"].get(key,100))
        if frame >= 864 and view["enemy_infantry"]:
            visible=view["enemy_infantry"]
            first.setdefault("visible_reinforcements",frame)
            report["peak_hostiles"]=max(report["peak_hostiles"],len(visible))
            close=sum(any(near(p,q,6) for q in visible) for p in troops)
            report["peak_defenders_in_contact"]=max(report["peak_defenders_in_contact"],close)
        report["end_assets"] = view["assets"]
        report["end_infantry"] = len(troops)
        local = sum(near(p,pivot,7) for p in troops) if pivot else 0
        if not launch or frame <= launch[0]:
            base_total,base_local = len(troops),local
            if "drop_cohort" in events:
                raise ValueError("cohort without preceding launch")
            continue
        if view["PDPLANE"]:
            first.setdefault("aircraft_seen",frame)
        if any(near(p,pivot,6) for p in view["PDPLANE"]):
            first.setdefault("passed_near",frame)
        if "passed_near" not in first:
            base_total,base_local=len(troops),local
        if local >= base_local+2 and len(troops) >= base_total+2:
            first.setdefault("nearby_growth",frame)
        if "drop_cohort" in events and (not {"passed_near","nearby_growth"} <= first.keys()
                or frame-first["passed_near"]>160 or local>base_local+8):
            raise ValueError("uncorroborated local cohort")
        # A current action is not proof of execution. Count opportunities
        # separately and only for scenes without a preexisting infantry force.
        if initial == 0 and view["attack_offers"]:
            first.setdefault("infantry_attack_available",frame)
        if initial == 0 and "infantry_attack_available" not in first:
            status["deploy_before_attack"]+=events.count("deploy_claim")
            current = Counter(troops)
            if current != prev:
                changes.append([frame, sum((current-prev).values()), sum((prev-current).values())])
            prev = current
        armor = sum(any(near(p,q,10) for q in view["MTNK"]) for p in troops)
        guards = sum(near(p,(55,80),12) for p in troops)
        for k, value in (("peak_local",local),("peak_growth",len(troops)-base_total),
                         ("peak_with_armor",armor),("peak_near_base",guards)):
            report[k] = max(report[k],value)
    if have_status:
        report["status"]=status
    if not initial and launch:
        # Public cell multiplicities, not persistent identifiers. A swap
        # inside a group is not distinguishable from stationary occupants.
        report["pre_attack_cell_additions_removals"] = changes
        if changes and "infantry_attack_available" in first:
            report["first_infantry_to_offer"] = first["infantry_attack_available"]-changes[0][0]
    return report


def check(path):
    m=small(path/"summary.json")
    cfg=small(path.parent/"inputs.json")
    frames=m["frames"]
    if (m["intervention"] not in DROP_CASES or m["intervention"] != cfg["fixture"]
            or m["map"]!="PCOFDUNE.MAP" or m["waypoints"]!=[0,1] or m["swap"]
            or (m["side"],m["enemy_side"],m["opponent"]) != (0,6,"native-brutal")
            or not cfg["record_economy"] or cfg["interval"]!=TICK or cfg["mode"]!="yr:battle"
            or m["outcome"]=="invalid" or not 16 < frames <= 3200):
        raise ValueError("not a valid American charge fixture")
    replay=path/"match/replays/round-1.json"
    if replay.stat().st_size > 32*1024*1024:
        raise ValueError("oversize replay")
    shots=launches(json.loads(replay.read_bytes())["ticks"],frames)
    views=projection(view_lines(path/"match/seat0.views"),frames,m["hash"])
    if len(views)!=m["samples"]:
        raise ValueError("missing public samples")
    data=audit(parse(lines(path/"ares.tsv"),lines(path/"ares.jsonl")),views,shots)
    hashes={Path(k.replace(chr(92),"/")).name:v for k,v in cfg["sha256"].items()}
    if (not {"fixture.map","rulesmd.ini","RaArena.exe","ra-arena-vera.exe"} <= hashes.keys()
            or not any(k.startswith("ares-") and k.endswith(".exe") for k in hashes)):
        raise ValueError("incomplete binary provenance")
    key=[m["seed"],frames,hashes,{k:v for k,v in cfg.items() if k not in ("sha256","ablate","tasks")}]
    data.update(disabled=cfg["ablate"],fixture=m["intervention"],frames=frames,outcome=m["outcome"])
    return key,data


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder",type=Path)
    parser.add_argument("--control",type=Path)
    args=parser.parse_args()
    key,result=check(args.folder)
    if args.control:
        old,control=check(args.control)
        arms=(sorted(result["disabled"]),sorted(control["disabled"]))
        if key!=old or arms not in [([],["airdrop"]),([],["descent"]),(["descent"],["airdrop","descent"])]:
            parser.error("use matching settings and binaries, only --ablate airdrop or --ablate descent")
        result=dict(current=result,control=control)
    print(json.dumps(result,indent=2))
