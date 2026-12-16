import csv
import io
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from audit_matrix import audit

from matrix_p0 import (Model, State, book, compare, control_ledger, generate,
                       matrix_report, roster)


DATA=b"""
[General]
BuildSpeed=.7
DMislType=Child
DMislDamage=90
DMislEliteDamage=120
[CombatDamage]
DMislWarhead=AP
DMislEliteWarhead=AP
OverloadCount=3,6,10
OverloadDamage=0,50,100
OverloadFrames=30,60,60
[Countries]
0=Test
[Test]
Multiplay=yes
[VehicleTypes]
0=Armor
1=Prism
2=Car
3=Boat
4=Sub
5=Brain
6=Spider
[InfantryTypes]
0=Rider
1=Psych
[BuildingTypes]
0=Tower
1=Site
2=Missing
[AircraftTypes]
0=Child
[Armor]
Owner=Test
TechLevel=1
Armor=heavy
Cost=600
Strength=300
Primary=Gun
Secondary=AA
[Prism]
TechLevel=1
Owner=Test
Strength=200
Armor=light
Cost=500
WeaponCount=1
Weapon1=Gun
EliteWeapon1=AA
TurretCount=1
[Car]
Gunner=yes
TurretCount=2
WeaponCount=2
Weapon1=Gun
Weapon2=AA
[Rider]
IFVMode=1
Armor=none
Strength=80
Cost=50
[Boat]
Naval=yes
Primary=Gun
Secondary=Spawner
NavalTargeting=1
Spawns=Child
SpawnsNumber=2
SpawnRegenRate=60
[Sub]
Naval=yes
Underwater=yes
Strength=200
Armor=heavy
[Child]
Armor=special_2
Strength=20
MissileSpawn=yes
[Brain]
Primary=Multiple
[Psych]
Primary=Single
ElitePrimary=Multiple
[Spider]
Primary=Attach
NavalTargeting=6
[Tower]
IsGattling=yes
WeaponStages=2
WeaponCount=4
Weapon1=Gun
Weapon2=AA
Weapon3=Gun
Weapon4=AA
Powered=yes
Armor=wood
Strength=200
[Site]
Armor=wood
Strength=100
ImmuneToPsionics=no
[Gun]
Damage=25
ROF=50
Projectile=Low
Warhead=AP
Range=6
[AA]
Damage=10
ROF=15
Projectile=High
Warhead=AP
[Low]
AG=yes
[High]
AA=yes
AG=no
[AP]
Verses=1,1,1,1,1,1,1,1,1,1,1
[Spawner]
Damage=1
Spawner=yes
ROF=20
[Single]
Warhead=MC
Projectile=Low
Damage=1
[Multiple]
Warhead=MC
Projectile=Low
Damage=3
InfiniteMindControl=yes
[MC]
MindControl=yes
Verses=1,1,1,1,1,1,1,1,1,1,1
[Attach]
Projectile=Low
Warhead=Link
[Link]
Parasite=true
"""


class MatrixTests(unittest.TestCase):
    def setUp(self):
        self.model=Model(DATA)
        self.run_pair=self.model.evaluate

    def test_numbered_passenger_stage(self):
        f=self.run_pair
        self.assertEqual(f("Prism","Armor").slot,"weapon1")
        self.assertEqual(f("Prism","Child",State(elite=True)).slot,"eliteweapon1")
        self.assertEqual(f("Car","Child").mode,"blocked")
        self.assertEqual(f("Car","Child",State(rider="Rider")).mode,"nominal")
        self.assertEqual(f("Car","Child",State(rider="Missing")).mode,"inactive")
        self.assertEqual(f("Tower","Child",State(stage=1)).slot,"weapon4")
        self.assertEqual(f("Tower","Armor",State(stage=1)).slot,"weapon3")
        self.assertEqual(f("Tower","Child",State(stage=2)).mode,"inactive")
        self.assertEqual(f("Tower","Child",State(powered=False)).reason,"offline")

    def test_sea_and_child(self):
        f=self.run_pair
        self.assertEqual(f("Armor","Child").slot,"secondary")
        self.assertEqual(f("Armor","Sub").mode,"blocked")
        self.assertEqual(f("Armor","Sub",State(surface="water")).mode,"nominal")
        self.assertEqual(f("Boat","Armor").mode,"nominal")
        self.assertEqual(f("Boat","Sub").mode,"spawn")
        self.assertIsNone(f("Boat","Sub").hp)
        self.assertEqual(f("Boat","Sub",State(moving=True)).mode,"blocked")
        data=book(self.model)["entities"]["Boat"]["branches"]["spawn"]
        self.assertEqual(data["elite"]["damage"]["wood"],120)

    def test_control_and_asset_time(self):
        f=self.run_pair
        for opts in [dict(installed=True),dict(protected=True),dict(controlled=True),
                     dict(same_owner=True),dict(mission="selling")]:
            self.assertEqual(f("Psych","Armor",State(**opts)).mode,"blocked")
        self.assertEqual(f("Psych","Armor",State(elite=True,links=1)).reason,"replace")
        self.assertEqual(f("Psych","Tower").mode,"blocked")
        self.assertEqual(f("Psych","Site").mode,"control")
        self.assertEqual(f("Brain","Armor",State(links=4)).reason,"admit")
        d=control_ledger(self.model,"Psych","Armor",held_frames=40,window=100,count=1,
                         replace_code="Rider",released=True)
        self.assertEqual((d["asset_time_per_side"],d["cash_delta"],d["active_at_end"]),(220,0,0))
        over=book(self.model)["entities"]["Brain"]["branches"]["control"]["overload"]
        self.assertEqual(over[4],[(31,50),(92,50)])
        self.assertEqual(over[0],[])

    def test_parasite_and_neutral_cases(self):
        f=self.run_pair
        self.assertEqual(f("Spider","Armor").mode,"parasite")
        self.assertEqual(f("Spider","Armor",State(infected=True)).mode,"blocked")
        self.assertEqual(f("Spider","Armor",State(installed=True)).mode,"blocked")
        self.assertEqual(f("Spider","Sub").mode,"blocked")
        self.assertEqual(f("Spider","Site").mode,"blocked")
        self.assertEqual(f("Spider","Missing").mode,"unknown")
        self.assertEqual(f("Armor","Armor",State(distance=6)).mode,"nominal")
        self.assertEqual(f("Armor","Armor",State(distance=7)).mode,"blocked")
        self.assertEqual(f("Armor","Armor",State(visible=False)).mode,"blocked")
        self.assertIsNone(compare(self.model,"Brain","Armor",f("Brain","Armor"),f("Armor","Brain"))[2])

    def test_count_invariants(self):
        buf=io.StringIO()
        d=matrix_report(self.model,buf)
        self.assertEqual(roster(self.model),["Armor","Prism"])
        self.assertEqual(d["candidate_units"]["legacy_primary"]["two_way_credits"],1)
        self.assertEqual(d["candidate_units"]["static_nominal"]["two_way_credits"],4)
        self.assertEqual(d["all_ids"]["pairs"],len(self.model.units)**2)
        rows=list(csv.DictReader(io.StringIO(buf.getvalue())))
        self.assertEqual(len(rows),d["all_ids"]["pairs"])
        for row in rows:
            if row["ratio_b_over_a"]:
                self.assertEqual((row["a_mode"],row["b_mode"]),("nominal","nominal"))

    def test_no_overwrite(self):
        with TemporaryDirectory() as temp:
            path=Path(temp)
            generate(DATA,path)
            self.assertEqual(audit(path)["nominal_candidates"],4)
            with self.assertRaises(ValueError):
                generate(DATA,path)
            matrix=path/"matrix.csv"
            matrix.write_text(matrix.read_text(encoding="utf8").splitlines()[0]+"\n",encoding="utf8")
            with self.assertRaises(ValueError):
                audit(path)
