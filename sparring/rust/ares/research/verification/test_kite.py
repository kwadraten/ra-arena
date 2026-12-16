from copy import deepcopy
import unittest

from check_kite import observed, parse
from field import prepare_field
from fixtures import replace_section


def logs():
    first = dict(units={"FV": 1}, runners=[["FV",84,66,100,"",False]],
                 guards=[["SHK",84,70,100]], kites=[], combat=["FV:attack:SHK"])
    rows = [deepcopy(first) for _ in range(13)]
    rows[1]["combat"] = ["FV:kite:SHK"]
    rows[1]["kites"] = [dict(unit="FV",target="SHK",attack=0,remaining=34,
                             range=1536,at=[84,70],to=[84,64],**{"from":[84,66]})]
    return rows


class Movement(unittest.TestCase):
    def test_foe_on_home_line_and_no_overrides(self):
        m = dict(Waypoints={"0":"81056","1":"54082"})
        for name, code, section in [("kite-ifv","MTNK","Units"),("kite-ifv-shock","SHK","Infantry")]:
            result = parse(prepare_field(b"", m, name, replace_section))[0]
            self.assertNotIn(code, result)
            self.assertNotIn("FV", result)
            self.assertTrue(any(f"Computer,{code}," in s and ",Hunt," in s for s in result[section].values()))
            with self.assertRaises(ValueError):
                prepare_field(b"", {**m,code:{"speed":"0"}}, name, replace_section)

    def test_move_is_not_success(self):
        data = logs()
        case = observed(data, "kite-ifv-shock", (6,3))
        self.assertFalse(case["kites"][0]["moved"])
        data[2]["runners"][0][2] = 65
        case = observed(data, "kite-ifv-shock", (6,3))
        self.assertTrue(case["kites"][0]["pulled"])
        self.assertFalse(case["kites"][0]["reached"])
        data[2]["runners"][0][2] = 64
        self.assertTrue(observed(data, "kite-ifv-shock", (6,3))["kites"][0]["reached"])

    def test_identity_and_range_limits(self):
        data = logs()
        data[2]["guards"] = []
        data[4]["guards"][0][3] = 40
        data[5]["units"]["FV"] = 2
        case = observed(data, "kite-ifv-shock", (6,3))
        self.assertEqual((case["observed"],case["opponent_lost"],case["self_lost"]),(2,32,80))
        self.assertIsNone(case["fv_at_window"])
        self.assertIsNone(case["opponent_hp_drop"])
        self.assertEqual((case["favourable"],case["robust"]),(2,0))

    def test_attack_must_precede_verified_movement(self):
        for k,v in [("attack",16),("remaining",0),("from",[4,4]),("range",100)]:
            data = logs()
            data[1]["kites"][0][k] = v
            with self.assertRaises(ValueError):
                observed(data, "kite-ifv-shock", (6,3))


if __name__ == "__main__":
    unittest.main()
