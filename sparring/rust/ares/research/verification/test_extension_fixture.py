import unittest

from extension_fixture import EXTENSIONS, prepare_extension


def sample():
    return dict(Waypoints={"0":"81056","1":"54082"},
                Structures={"1":"Neutral,CAOILD,256,56,67,0,None",
                            "2":"Neutral,CAOILD,256,55,67,0,None"})


def run(data,name="extension-link"):
    return prepare_extension({},data,name,lambda d,k,v:{**d,k:v})


class ExtensionCase(unittest.TestCase):
    def test_no_free_provider_and_no_global_changes(self):
        for name,(code,x,y) in EXTENSIONS.items():
            original=sample()
            out=run(original,name)
            self.assertEqual(original,sample())
            self.assertEqual(len(out["Units"]),3)
            self.assertNotIn("1",out["Structures"])
            self.assertEqual(original["Structures"]["2"],out["Structures"]["2"])
            count=6 if name=="extension-tower" else 5
            self.assertEqual(len(out["Structures"]),count+1)
            self.assertEqual(len(out["Tags"]),count)
            self.assertIn(f"Neutral,{code},256,{x},{y},0,",str(out["Structures"]))
            for key,row in out["Structures"].items():
                if key!="2":
                    self.assertIn(row.split(",")[6],out["Tags"])

    def test_fail_closed(self):
        for update in (dict(Units={"1":"custom"}),dict(Triggers={"f1ec0101":"conflict"}),
                       dict(Waypoints={}),dict(Structures={"1":"Neutral,CAOILD,256,56,67,0,Used"})):
            with self.assertRaises(ValueError):
                run({**sample(),**update})
