"""Summarize a verified practice round offline, including native AI production."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path


def summarize(run, round_id, player=None):
    directory = run / "review" / f"round-{round_id}"
    index = json.loads((directory / "index.json").read_bytes())
    if (index["round"] != round_id or index["version"] not in (1, 2)
            or index["status"] not in ("finished", "timeout") or index["hz"] <= 0):
        raise ValueError("invalid review index")
    if player and player not in index["coverage"]:
        raise ValueError("unknown player")
    digest = hashlib.sha256()
    previous = {}
    timeline = []
    last = -1
    with (directory / "snapshots.jsonl").open("rb") as src:
        for line in src:
            digest.update(line)
            row = json.loads(line)
            frame = row["frame"]
            if (last < 0 and frame != 0) or frame <= last:
                raise ValueError("invalid sample order")
            changes = {}
            for seat, data in row["players"].items():
                if player and seat != player:
                    continue
                stats = data["stats"]
                produced = Counter(stats["producedByType"])
                losses = stats["buildingsLost"] + stats["unitsLost"]
                queue = Counter(item[1] for item in data["production"])
                old, lost, prior_queue = previous.get(seat, (Counter(), 0, Counter()))
                if frame in (0, index["frames"]) or produced != old or losses != lost or queue != prior_queue:
                    changes[seat] = dict(credits=data["credits"], produced=produced - old,
                                         lost=losses - lost, queue=queue)
                previous[seat] = produced, losses, queue
            if changes:
                timeline.append(dict(frame=frame, seconds=round(frame / index["hz"], 2), players=changes))
            last = frame
    if digest.hexdigest().upper() != index["snapshotsSha256"].upper() or last != index["frames"]:
        raise ValueError("incomplete or mismatched review snapshots")
    return dict(status=index["status"], winners=index["winners"], hz=index["hz"], timeline=timeline)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run", type=Path, required=True)
    parser.add_argument("--round", type=int, default=1)
    parser.add_argument("--player", help="p1, p2, ... (default: all)")
    args = parser.parse_args()
    try:
        print(json.dumps(summarize(args.run, args.round, args.player), separators=(",", ":")))
    except (OSError, ValueError, KeyError, TypeError) as exc:
        parser.error(f"cannot read completed review: {exc}")
