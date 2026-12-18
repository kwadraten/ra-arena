"""Audit completed league folders and produce linked local standings.

python -B research/verification/scorecard.py --out ../../../runs/card DIR [DIR ...]
Pass one or more disjoint, complete, both-spawn league runs. No fixture runs.
The output directory must be new. This reads match artifacts after play only.
"""
from collections import Counter, defaultdict
from pathlib import Path
import argparse
import json
import os
from urllib.parse import quote

from interventions import metadata, fingerprint
from league import DIFFICULTY, ROOT, sha, verdict, write

VALID = ("win", "loss", "draw", "timeout")
GROUP = {"legacy": "其他对手", "entrants": "选手 Bot", "native": "内置 AI"}
NAMES = {"win": "胜", "loss": "负", "timeout": "超时", "draw": "平",
         "opponent_fault": "对手判负", "own_fault": "Ares 判负", "invalid": "无效"}
MAPS = {"PCOFDUNE.MAP": "沙丘一角", "XMP32S8.MAP": "冰天雪地",
        "TOUROFEGYPT.MAP": "埃及之旅", "XHAILMARY.MAP": "万福玛利亚"}


def require(ok, error):
    if not ok:
        raise ValueError(error)


def outcome(result, opponent):
    """Neither a forfeit nor a clock limit is a combat victory."""
    require(result["bots"] == {"p1": "ares", "p2": opponent}, "seat mismatch")
    raw = verdict(result, opponent)
    if result["status"] == "forfeit" and not result.get("timingFault"):
        faults = result["faults"]
        for p, winner, code in (("p2", "p1", "opponent_fault"), ("p1", "p2", "own_fault")):
            if set(faults) == {p} and result.get("winner") == winner:
                return code
    if opponent in DIFFICULTY and raw == "unverified":
        raise ValueError("unverified native difficulty")
    if opponent == "native-brutal" and raw in VALID:
        require(result.get("nativeBrutalVerified") is True, "missing hard AI proof")
    return raw if raw in VALID else "invalid"


def tally(rows):
    counts = Counter(row["result"] for row in rows)
    total = sum(counts.values())
    valid = sum(counts[k] for k in VALID)
    return dict(total=total, valid=valid, **{k: counts[k] for k in NAMES},
                rate=round(counts["win"]/valid, 6) if valid else None,
                path_orders=sum(r.get("path_orders", 0) for r in rows if r["result"] in VALID))


def check_replay(path, frames, state):
    require(path.is_file() and path.stat().st_size <= 256 * 1024 * 1024, "missing or oversize replay")
    doc = json.loads(path.read_bytes())
    last = doc["ticks"][-1]
    require(last["tick"] == frames and last["state_hash"] == doc["ending"]["state_hash"]
            and f'{last["state_hash"]:016x}' == state, f"replay ending mismatch in {path}")
    return sha(path)


def read_run(folder):
    settings = metadata(folder/"inputs.json")
    summary = metadata(folder/"summary.json")
    tasks, rows = settings["tasks"], summary["rows"]
    require(settings["interval"] == 16 and settings["seat"] == "both"
            and len(rows) == len(tasks) > 0 and not settings["fixture"], "need complete stock pairs")
    inputs = fingerprint(settings)
    hashes = inputs["sha256"]
    require(sha(folder/"ares-bot.exe") == hashes["ares-bot.exe"], "bot snapshot mismatch")
    identity = {key: hashes[key] for key in ("ares-bot.exe", "raarena.exe", "raarena.dll",
                                                "ra-arena-vera.exe", "rulesmd.ini", "artmd.ini")}
    identity["revision"] = settings["judge_revision"]
    for key in ("nodes", "tune", "ablate", "entry", "focus", "shroud", "fog_of_war",
                "mode", "redeploy", "superweapons", "crates", "short_game"):
        identity[key] = settings[key]
    for i, row in enumerate(rows):
        child = folder/f"{i:04}"
        folder_match = child/"match"
        result = metadata(folder_match/"results.jsonl")
        manifest = metadata(folder_match/"manifest.json")
        config = metadata(child/"config.json")
        p = manifest["settings"]
        task = [row[k] for k in ("map", "side", "enemy_side", "opponent", "seed", "swap",
                                  "planner", "free", "style")]
        require(row["index"] == i and tasks[i] == task and row["outcome"] == verdict(result, row["opponent"])
                and row["hash"] == result["stateHash"] and row["frames"] == result["frames"][0]
                and row["code"] in (0, 2), f"inconsistent match summary in {child}")
        name, side, theirs, op, seed, swap, planner, free, style = task
        points = tuple(row["waypoints"])
        require(points == (result["waypoints"]["p1"], result["waypoints"]["p2"])
                and len(set(points)) == 2 and config["lineup"] == [
                    dict(bot="ares", side=side, waypoint=points[0]),
                    dict(bot=op, side=theirs, waypoint=points[1])], "lineup mismatch")
        require(all(all(b.get(k) == v for k, v in a.items())
                    for a, b in zip(config["lineup"], p["lineup"], strict=True)),
                "effective lineup changed")
        for k, value in dict(map=name, rules="full", intervalFrames=16, scenarioSeed=seed,
                shroud=settings["shroud"], fogOfWar=settings["fog_of_war"], crates=settings["crates"],
                shortGame=settings["short_game"], mcvRedeploy=settings["redeploy"],
                superweapons=settings["superweapons"], maxFrames=settings["max_frames"],
                startingCredits=settings["starting_credits"], unitCount=settings["units"],
                gameMode=settings["mode"]).items():
            require(config[k] == value == p[k], f"room setting changed for {k}")
        require(manifest["bots"]["ares"]["sha256"] == identity["ares-bot.exe"], "wrong Ares image")
        played = outcome(result, op)
        frames = result["gameTimeFrames"]
        require(frames == row["frames"] <= settings["max_frames"], "frame count mismatch")
        if played == "timeout":
            require(frames == settings["max_frames"], "premature termination")
        cpp = manifest["bots"].get(op, {})
        roster = settings.get("entrants", {}).get(op)
        if op in DIFFICULTY:
            group, title = "native", op
        else:
            group = "entrants" if roster else "legacy"
            title = cpp["name"]
            require(cpp["kind"] == "cpp" and cpp["workerKind"] == "cpp-appcontainer"
                    and cpp["sha256"] and cpp["sourceSha256"], "missing opponent build proof")
            if roster:
                require(roster["receipt"]["binarySha256"] == cpp["sha256"]
                        and roster["receipt"]["sourceSha256"] == cpp["sourceSha256"]
                        and roster["name"] == title and theirs in roster["sides"], "roster mismatch")
                title += " · " + roster["directory"].split(" at ")[0]
        replay = folder_match/"replays/round-1.json"
        game_hash = manifest.get("roundHashes", {}).get("1") if manifest.get("roundHashes") else None
        digest = None
        if played in VALID:
            require(game_hash and game_hash["rulesHash"] and game_hash["mapHash"], "missing effective hashes")
            digest = check_replay(replay, frames, result["stateHash"])
        orders = result["ordersByKind"][0]
        yield dict(identity=identity, map=name, group=group, title=title, opponent=op,
                   opponent_sha=cpp.get("sha256"), index=i, seed=seed, side=side,
                   enemy_side=theirs, swap=swap, waypoints=list(points), style=style,
                   planner=planner, free=free, result=played, frames=frames, cap=settings["max_frames"],
                   credits=settings["starting_credits"], units=settings["units"], rule_map=game_hash,
                   native_paths=manifest.get("nativePaths", False), faults=result.get("faults"),
                   stalls=result.get("platformStalls"), reason=result["reason"], state=row["hash"],
                   path_orders=orders.get("march_path", 0)+orders.get("attack_march_path", 0),
                   orders=result["ordersSent"][0], replay_sha=digest, replay=str(replay) if digest else None,
                   source=str(folder_match/"results.jsonl"))


def audit(rows):
    require(rows, "empty scorecard")
    first = rows[0]
    assets, opponent_hash, pairs, settings = {}, {}, defaultdict(dict), {}
    for r in rows:
        require(all(r[k] == first[k] for k in ("identity", "planner", "free", "style", "side", "native_paths")),
                "mixed Ares, referee or planner")
        name, op, swap = r["map"], r["opponent"], r["swap"]
        profile = tuple(r[k] for k in ("credits", "units", "cap"))
        require(profile == settings.setdefault(name, profile), "mixed map presets")
        if r["rule_map"]:
            require(assets.setdefault(name, r["rule_map"]) == r["rule_map"], "effective rules/map changed")
        require(opponent_hash.setdefault(op, r["opponent_sha"]) == r["opponent_sha"], "opponent image changed")
        pair = pairs[name, op, r["seed"], r["enemy_side"]]
        require(type(swap) is bool and swap not in pair, "duplicate result")
        pair[swap] = r["waypoints"]
    for key, pair in pairs.items():
        require(len(pair) == 2 and pair[True] == pair[False][::-1], f"missing spawn reversal for {key}")
    opponents = {name: {(op, seed, side) for m, op, seed, side in pairs if m == name} for name in settings}
    require(all(ops == opponents[first["map"]] for ops in opponents.values()), "unbalanced map roster")


def summarise(rows, key):
    return {x: tally([r for r in rows if r[key] == x]) for x in sorted({r[key] for r in rows})}


def report(rows, out):
    audit(rows)
    out.mkdir(parents=True, exist_ok=False)
    overall = tally(rows)
    data = dict(total=overall, groups=summarise(rows, "group"), maps=summarise(rows, "map"),
                opponents=summarise(rows, "opponent"), games=rows)
    write(out/"summary.json", data)
    md = ["# Ares 对战记录", "", "胜率以实战取胜局数除以有效对局数。有效对局包括打满帧数的超时局。"
          "判罚和异常中止单列，均不计入实战胜场。每组交换出生点，Ares 始终为第一席。", "",
          f'程序指纹为 `{rows[0]["identity"]["ares-bot.exe"][:12]}`，每 16 帧决策。'
          f'共 {overall["total"]} 局，其中 {overall["valid"]} 局有效。'
          f'有效局共提交 {overall["path_orders"]} 条多点请求。', "",
          "| 对手或地图 | 实战胜 | 负 | 平 | 超时 | 对手判负 | Ares 判负 | 其他无效 | 胜率 |",
          "|---|---:|---:|---:|---:|---:|---:|---:|---:|"]
    def topline(title, agg):
        pct = "—" if agg["rate"] is None else f'{agg["rate"]:.1%}'
        md.append("| " + title + " | " + " | ".join(str(agg[k]) for k in NAMES) + " | " + pct + " |")
    topline("合计", overall)
    for field, labels in [("groups", GROUP), ("maps", MAPS)]:
        for k, agg in data[field].items():
            topline(labels.get(k, k), agg)
    for op, agg in data["opponents"].items():
        topline(next(r["title"] for r in rows if r["opponent"] == op), agg)
    md.extend(["", "## 逐局核对", "", "帧数链接打开已核对终局哈希的回放或裁判判罚记录。"
               "同地图的换边样本共享种子，不能视为独立随机抽样。"])
    for name in data["maps"]:
        games = [r for r in rows if r["map"] == name]
        g = games[0]
        md.extend(["", f'### {MAPS.get(name, name)}', "",
                   f'初始资金 {g["credits"]}，初始部队参数 {g["units"]}，上限 {g["cap"]} 帧。', "",
                   "| 对手 | 国家编号 | 种子 | 出生点 | 结果 | 帧数 | 路径请求 | 判罚 |",
                   "|---|---:|---:|---|---|---:|---:|---|"])
        for r in sorted(games, key=lambda r: (r["group"],r["opponent"],r["seed"],r["swap"])):
            target = quote(Path(os.path.relpath(r["replay"] or r["source"], out)).as_posix())
            note = "、".join((r["faults"] or {}).values())
            md.append(f'| {r["title"]} | {r["side"]} / {r["enemy_side"]} | {r["seed"]} | '
                      f'{r["waypoints"][0]} / {r["waypoints"][1]} | {NAMES[r["result"]]} | '
                      f'[{r["frames"]}]({target}) | {r["path_orders"]} | {note} |')
    (out/"scorecard.md").write_text("\n".join(md)+"\n", encoding="utf-8")
    return overall


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dirs", nargs="+", type=Path)
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    path = args.out.resolve()
    if not path.is_relative_to((ROOT/"runs").resolve()):
        parser.error("report output belongs under runs")
    print(report([r for p in args.dirs for r in read_run(p.resolve())], path))


if __name__ == "__main__":
    main()
