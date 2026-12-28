"""Run with python tests/check-render-frames.py (Pillow >= 10.1, no game data)."""
import io
import json
from pathlib import Path
import runpy
import tempfile
from types import SimpleNamespace
import unittest

from PIL import Image


tool = runpy.run_path(str(Path(__file__).resolve().parents[1] / "tools/render-frames.py"))


class SyntheticViewer:
    def __init__(self):
        self.frames = []

    def send(self, cmd, **fields):
        if cmd == "open":
            return dict(last_frame=900, tick_hz=45)
        if cmd == "video_meta":
            return dict(map="fixture", seats=[dict(start=[10, 20])])
        if cmd == "camera":
            self.camera = fields
        if cmd == "seek":
            self.frames.append(fields["frame"])
            return dict(frame=self.frames[-1], state_hash="fixture")
        if cmd == "render":
            Image.new("RGB", (640, 480), "green").save(fields["path"])
            return dict(frame=self.frames[-1])

    def objects(self):
        for _ in range(4):
            yield dict(seat=1, type="TEST", cell=[10, 20], hp=80, mobile=True,
                       screen=[250, 200], viewport=[0, 0, 480, 480])


class RenderTests(unittest.TestCase):
    def test_capture(self):
        viewer = SyntheticViewer()
        args = SimpleNamespace(replay=Path("fixture"), frame=[900, 317, 317], cell=[20, 30], zoom=1.5)
        with tempfile.TemporaryDirectory() as tmp:
            result = tool["capture"](viewer, args, Path(tmp))
            self.assertEqual(viewer.frames, [317, 900])
            self.assertEqual(viewer.camera, dict(cell=[20, 30], zoom=1.5))
            for row in result["frames"]:
                self.assertEqual(len(row["objects"]), 4)
                self.assertEqual(sum(o["labelled"] for o in row["objects"]), 2)
                with Image.open(Path(tmp) / row["file"]) as image:
                    self.assertGreater(len(image.getcolors(maxcolors=65536)), 1)
                    self.assertEqual(len(image.crop((480, 0, 640, 480)).getcolors()), 1)
            args.frame = [901]
            with self.assertRaisesRegex(ValueError, "0..900"):
                tool["capture"](viewer, args, Path(tmp))

    def test_projection(self):
        replies = [
            [[7, 12, 15, 90, 2], [8, 30, 30, 100, 1]],
            dict(viewport=[0, 0, 480, 480], units=[
                dict(id=8, visible=False),
                dict(id=7, visible=True, mobile=False, screen=[70, 90], type="TEST")]),
        ]
        stream = "".join(json.dumps(dict(id=i, ok=True, result=r)) + "\n"
                         for i, r in enumerate(replies, 1))
        proc = SimpleNamespace(stdin=io.StringIO(), stdout=io.StringIO(stream))
        obj, = tool["Viewer"](proc).objects()
        self.assertEqual((obj["type"], obj["cell"], obj["hp"], obj["seat"]), ("TEST", [12, 15], 90, 2))


if __name__ == "__main__":
    unittest.main()
