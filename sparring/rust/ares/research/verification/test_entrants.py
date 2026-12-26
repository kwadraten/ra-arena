"""Check roster discovery against the season layout, without building or matches."""
import json
from pathlib import Path
import tempfile
import unittest

from entrants import ROOT, roster


def submit(folder, name="demo", sides=(0,)):
    folder.mkdir(parents=True)
    (folder/"main.cpp").write_text("", encoding="utf8")
    (folder/"bot.json").write_text(json.dumps(dict(name=name, language="cpp", sides=list(sides))),
                                   encoding="utf8")


class RosterTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_finds_flat_season_and_half_submissions(self):
        submit(self.root/"flat at 2026-01-01", "flat")
        submit(self.root/"s1/one at 2026-01-02", "one", (3,))
        submit(self.root/"s2/two at 2026-01-03/1st-half", "two")
        submit(self.root/"s2/two at 2026-01-03/2nd-half", "two")
        (self.root/"ladder").mkdir()
        (self.root/"ladder/README.md").write_text("empty season", encoding="utf8")
        rows = roster(self.root)
        self.assertEqual([r["directory"] for r in rows], [
            "flat at 2026-01-01", "s1/one at 2026-01-02",
            "s2/two at 2026-01-03/1st-half", "s2/two at 2026-01-03/2nd-half"])
        self.assertEqual([r["key"] for r in rows], [f"entrant{i:02d}" for i in range(1, 5)])
        self.assertTrue(all("state" not in r for r in rows), rows)

    def test_reports_sources_without_manifest(self):
        submit(self.root/"s1/good")
        (self.root/"s1/lost").mkdir()
        (self.root/"s1/lost/main.cpp").write_text("", encoding="utf8")
        states = {r["directory"]: r.get("state") for r in roster(self.root)}
        self.assertEqual(states, {"s1/good": None, "s1/lost": "metadata_failure"})

    def test_reports_invalid_sides(self):
        submit(self.root/"s1/bad", sides=(12,))
        self.assertEqual(roster(self.root)[0]["state"], "metadata_failure")

    def test_rejects_empty_and_linked_folders(self):
        with self.assertRaisesRegex(ValueError, "no submissions"):
            roster(self.root)
        submit(self.root/"s1/good")
        try:
            (self.root/"s2").symlink_to(self.root/"s1", target_is_directory=True)
        except OSError:
            self.skipTest("links unavailable")
        with self.assertRaisesRegex(ValueError, "link"):
            roster(self.root)

    def test_repository_roster_covers_every_manifest(self):
        found = {r["directory"] for r in roster(ROOT/"bots") if "state" not in r}
        present = {p.parent.relative_to(ROOT/"bots").as_posix() for p in (ROOT/"bots").rglob("bot.json")}
        self.assertEqual(found, present)


if __name__ == "__main__":
    unittest.main()
