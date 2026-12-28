#!/usr/bin/env python3
"""Render selected VERA20K replay frames with observer labels, e.g.
python tools/render-frames.py --replay runs/a/replays/round-1.json --frame 450 900 --cell 39 82 --zoom 1.2 --out runs/a/base
Requires the arena viewer, matching game assets and Pillow >= 10.1.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
COLORS = ("#72ddff", "#ff9682", "#bfacff", "#9bea82", "#ffce68", "#ff9bdf", "#68fddd", "#ffffff")


def game_dir(explicit):
    game = explicit or os.getenv("RA_ARENA_GAME_DIR") or os.getenv("RA2_DIR")
    config = ROOT / "arena.local.json"
    if not game and config.is_file():
        local = json.loads(config.read_bytes()).get("gameDir")
        if local:
            game = ROOT / local
    if not game or not Path(game).is_dir():
        raise ValueError("supply the retail game directory with --game")
    return Path(game).resolve()


def viewer_path():
    binary = "ra-arena-viewer.exe" if os.name == "nt" else "ra-arena-viewer"
    path = Path("target/fast") / binary
    return ROOT / path if (ROOT / path).is_file() else ROOT / "third_party/vera20k" / path


class Viewer:
    def __init__(self, process):
        self.process = process
        self.serial = 0

    def send(self, cmd, **fields):
        self.serial += 1
        request = dict(id=self.serial, cmd=cmd, **fields)
        self.process.stdin.write(json.dumps(request) + "\n")
        self.process.stdin.flush()
        line = self.process.stdout.readline()
        if not line:
            raise ValueError(f"viewer exited during {cmd}")
        reply = json.loads(line)
        if reply["id"] != self.serial:
            raise ValueError("viewer reply ID mismatch")
        if not reply["ok"]:
            raise ValueError(f"{cmd}: {reply['error']['message']}")
        return reply["result"]

    def objects(self):
        probe = {row[0]: row[1:] for row in self.send("video_probe")}
        ids = list(probe)
        # Keep each control line under the viewer's 64 KiB limit.
        for start in range(0, len(ids), 1024):
            projection = self.send("video_project", units=ids[start:start + 1024])
            for obj in projection["units"]:
                if obj["visible"]:
                    x, y, hp, seat = probe[obj["id"]]
                    kind = obj.get("type") or ("Unit" if obj["mobile"] else "Building")
                    yield dict(seat=seat, type=kind, hp=hp, cell=[x, y], screen=obj["screen"],
                               mobile=obj["mobile"], viewport=projection["viewport"])


def annotate(path, objects, caption):
    from PIL import Image, ImageDraw, ImageFont

    with Image.open(path) as source:
        image = source.convert("RGB")
    draw = ImageDraw.Draw(image)
    font = ImageFont.load_default(size=15)
    occupied = []

    def label(x, y, text, color, bounds, offsets):
        left, top, w, h = bounds
        width = round(draw.textlength(text, font=font)) + 12
        for offset in offsets:
            a = max(left, min(round(x - width / 2), left + w - width))
            b = round(y + offset)
            if b < top or b + 22 > top + h or not a <= x <= a + width:
                continue
            if any(a < r and a + width > l and b < d and b + 22 > t for l, t, r, d in occupied):
                continue
            occupied.append((a, b, a + width, b + 22))
            draw.text((a + 6, b + 10), text, font=font, fill=color, anchor="lm",
                      stroke_width=2, stroke_fill="#080c12")
            return True
        return False

    label(12, 10, caption, "white", (0, 0, *image.size), [0])
    for obj in sorted(objects, key=lambda o: o["mobile"]):
        x, y = obj["screen"]
        cx, cy = obj["cell"]
        seat = obj["seat"]
        text = f"P{seat} {obj['type']}  {obj['hp']} HP  ({cx},{cy})"
        offsets = [-36, 10] if obj["mobile"] else [-58, 18]
        obj["labelled"] = label(x, y, text, COLORS[seat - 1], obj.pop("viewport"), offsets)
    image.save(path)


def capture(viewer, args, directory):
    opened = viewer.send("open", replay=str(args.replay.resolve()))
    frames = sorted(set(args.frame))
    if frames[0] < 0 or frames[-1] > opened["last_frame"]:
        raise ValueError(f"frame must be in 0..{opened['last_frame']}")
    meta = viewer.send("video_meta")
    cell = args.cell or (meta["seats"] and meta["seats"][0]["start"])
    if not cell:
        raise ValueError("no P1 start in replay, specify --cell X Y")
    viewer.send("view", player="observer")
    viewer.send("overlay", sidebar=True, info=True)
    viewer.send("camera", cell=cell, zoom=args.zoom)
    result = dict(map=meta["map"], hz=opened["tick_hz"], cell=cell, zoom=args.zoom, frames=[])
    for frame in frames:
        status = viewer.send("seek", frame=frame)
        name = f"frame-{frame:08d}.png"
        path = directory / name
        rendered = viewer.send("render", format="png", path=str(path), hash=False)
        if rendered["frame"] != frame or status["frame"] != frame:
            raise ValueError("unexpected replay frame")
        objects = list(viewer.objects())
        minutes, seconds = divmod(frame // result["hz"], 60)
        caption = f"F {frame}    {minutes:02}:{seconds:02}    Cell {cell[0]},{cell[1]}    {args.zoom:g}x"
        annotate(path, objects, caption)
        result["frames"].append(dict(frame=frame, file=name, stateHash=status["state_hash"], objects=objects))
    viewer.send("quit")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--replay", type=Path, required=True)
    parser.add_argument("--frame", type=int, nargs="+", required=True, help="exact simulation frame numbers")
    parser.add_argument("--cell", type=int, nargs=2, metavar=("X", "Y"), help="camera center (default P1 start)")
    parser.add_argument("--zoom", type=float, default=1, help="0.5 to 4 (default 1)")
    parser.add_argument("--out", type=Path, required=True, help="new output directory")
    parser.add_argument("--viewer", type=Path, default=viewer_path())
    parser.add_argument("--game", type=Path)
    args = parser.parse_args()
    try:
        from PIL import ImageFont, features
        if not features.check("freetype2"):
            parser.error("Pillow needs FreeType support")
        ImageFont.load_default(size=15)
    except (ImportError, TypeError):
        parser.error("install Pillow >= 10.1 with FreeType")
    try:
        game = game_dir(args.game)
        out = args.out.resolve()
        if out.exists() or out.is_relative_to(game):
            parser.error("--out must be a new directory outside the game installation")
        if not args.replay.is_file() or not args.viewer.is_file():
            parser.error("missing replay or viewer (see docs/vera-viewer.md)")
        if not 0.5 <= args.zoom <= 4:
            parser.error("--zoom must be 0.5 to 4")
        out.parent.mkdir(parents=True, exist_ok=True)
        cmd = [args.viewer.resolve(), "--arena-control", "stdin", "--offscreen", "--ra2-dir", game]
        with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
            with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8") as proc:
                try:
                    result = capture(Viewer(proc), args, Path(tmp))
                    if proc.wait(timeout=30):
                        raise ValueError("viewer failed to exit cleanly")
                finally:
                    if proc.poll() is None:
                        proc.kill()
            (Path(tmp) / "index.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
            Path(tmp).rename(out)
        for frame in result["frames"]:
            print(out / frame["file"])
    except (OSError, ValueError, KeyError, subprocess.TimeoutExpired) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
