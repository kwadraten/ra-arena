"""Disguise oracle audit and a restricted projection of Arena's ground click gates."""
import json
from atlas import ROOT
from check_economy import load
from economy import i32


def move_goal(mapped=True, reachable=True, no_move=False, infantry=False, force=False):
    """Ground Object click after successful classification, valid nearby fallback."""
    return "nearby" if no_move or not mapped or not reachable or infantry and force else "object"


def contact(ground=True, cloaked=False, sensed=False, disguised=False, detected=False, visual=0):
    """Enemy already eligible by type, playfield and object fog."""
    return ground and (not cloaked or sensed) and (not disguised or detected) and visual < 5


def observed_phases(duration, cadence=16):
    """How many offsets of a regular sampler intersect a continuous visibility interval?"""
    if cadence <= 0 or duration < 0:
        raise ValueError("invalid timing")
    return sum(any(t < duration for t in range(first, duration, cadence))
               for first in range(cadence))


def adjacent(frame, offset, chain, active=True):
    return bool(active and frame % 8 and max(map(abs, offset)) == 1 and chain == "enemy")


def oracle():
    data = json.loads(load(ROOT/"third_party/vera20k/tools/spatial_oracle/mirage_disguise.json"))
    for row in data["acquisition"]:
        i = row["input"]
        if not i.get("can_disguise", True) or i.get("perma_disguise"):
            expected = row["before"]["disguised"]
        else:
            expected = not i["drive_destination_prior"] and (
                i["raw_disguised"] or i["disguise_when_still"] and i["radio_contact_slot"] != 0)
        yield "stationary", expected, row["after"]["disguised"]
    for row in data["adjacency"]["controls"]:
        i, frame = row["input"], row["frame"]
        if "chain" in i:
            expected = not adjacent(frame, i["neighbor_offset"], i["chain"], i["game_active"])
        elif "bridge_base" in i:
            b = i["bridge_base"]
            layer = "bridge" if b >= 0 and b <= i["tile_index"] < b+16 else "ground"
            expected = layer != i["enemy_layer"]
        else:
            start, duration = i["start"], i["duration"]
            expected = duration == 0 if start == -1 else i32(frame-start) >= duration
        yield "neighbors/timer", expected, row["after"]["disguised"]
    for row in data["damage"]:
        i, after = row["input"], row["after"]
        loss = max(row["before"]["health"]-after["health"], 0)
        trigger = i["can_disguise"] and not i["perma_disguise"] and after["health"] > 0
        yield "loss", 2*loss if trigger else 0, after["reveal_duration"]


if __name__ == "__main__":
    from collections import Counter
    print(Counter((k, a == b) for k, a, b in oracle()))
