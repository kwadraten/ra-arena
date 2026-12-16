import unittest
from check_continuity import audit


def row(frame, x, dispatch=False, path=None, kept=False):
    pos = [] if x is None else [[3, "T", x, 8, 100]]
    step = {"orderCount": int(dispatch), "actors": [3] if dispatch else [],
            "paths": [[3, path]] if path else [], "kept": []}
    if kept:
        step["kept"].append(dict(actor=3, sent=0, age=frame, idle=16, leg=0, legs=2, next=[6,8]))
    travel = [[3,"T",x,8,"march_path",6,8]] if path else []
    return dict(frame=frame, continuity=step, ledger=dict(roster=pos, attacks=[],travel=travel))


def path(frame=0):
    return row(frame, 2, True, [[6,8],[10,8]])


class TestContinuity(unittest.TestCase):
    def test_progress_to_second_node_is_distinct_from_issue(self):
        r = audit([path(), row(16, 3, kept=True), row(32, 6), row(48, 9)])
        self.assertEqual((1,1,1,1,3), tuple(r[k] for k in
                         ("paths","path_kept","near_later_node","near_final","quiet")))
        self.assertEqual(0, r["censored"] + r["superseded"])

    def test_order_can_be_superseded_untracked_or_censored(self):
        self.assertEqual(1, audit([path()])["censored"])
        self.assertEqual(1, audit([path(),row(16,None)])["untracked"])
        self.assertEqual(1, audit([path(),row(16,4,True)])["superseded_32"])
        self.assertEqual(1, audit([path(),path(16)])["identical_96"])
        self.assertEqual(0, audit([path(),row(16,2,True),path(32)])["identical_96"])

    def test_reject_incomplete_dispatch_forged_holds_and_bad_timing(self):
        for rows in ([path(),row(32,6)], [row(0,4,kept=True)],
                     [path(),row(16,4,True,kept=True)],
                     [row(0,1,False,[[6,8],[9,8]])], [row(0,1,True,[[6,8],[6,8]])],
                     [row(0,1,True,[[6,8],[512,1]])], [row(0,1,True,[[7,8],[3,5]])]):
            with self.assertRaises(ValueError):
                audit(rows)
        for key, bad in (("leg",2),("idle",80),("age",32),("sent",1),("next",[10,8])):
            held = row(16,3,kept=True)
            held["continuity"]["kept"][0][key] = bad
            with self.assertRaises(ValueError):
                audit([path(),held])


if __name__ == "__main__":
    unittest.main()
