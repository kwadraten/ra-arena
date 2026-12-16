"""Repeatable retail-data, original-oracle and synthetic counterexamples."""
from dataclasses import replace
from fractions import Fraction as F
import unittest

from crate_rewards import LINES, STOCK, Rules, State, layer, verify


class Crates(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.ini = layer(STOCK.read_bytes())
        cls.r = Rules(cls.ini)
        cls.countries = tuple(cls.ini['Countries'].values())[:10]
        cls.lost = State(credits=1501, buildings=0)

    def patch(self, text):
        return Rules(self.ini, layer(text.encode()))

    def test_stock_random(self):
        self.assertEqual((len(self.r.vehicles), len(self.r.pool)), (80, 13))
        for country in self.countries:
            s = State(country=country)
            self.assertEqual(sum(self.r.outcomes(s).values()), 1)
            self.assertEqual(self.r.value(s), dict(mcv=F(6,143), foreign=F(4,143),
                                                  cash=F(4900,11), vehicle_cost=F(44800,143)))
            self.assertEqual(self.r.value(replace(s, extra=True))['foreign'], F(4,195))
            self.assertEqual(self.r.value(replace(s, player=False))['mcv'], 0)
            self.assertEqual(self.r.value(replace(s, bases=False))['mcv'], 0)

    def test_preempt_overrides_fixed_money_but_not_eligibility(self):
        r = self.r
        for state in (self.lost, replace(self.lost, player=False),
                      replace(self.lost, owned={'SMCV'}), replace(self.lost, vehicles=50)):
            self.assertEqual(r.outcomes(state, 0), {'Unit/AMCV': 1})
        for state in (replace(self.lost, credits=1500), replace(self.lost, buildings=1),
                      replace(self.lost, owned={'AMCV'}), replace(self.lost, bases=False),
                      replace(self.lost, vehicles=51), replace(self.lost, land='Beach'),
                      replace(self.lost, land='Water')):
            self.assertEqual(r.outcomes(state, 0), {'Money': 1})

    def test_named_non_goodie_ignores_country_and_preference(self):
        r = self.patch('[CrateRules]\nUnitCrateType=HTNK')
        self.assertNotIn('HTNK', r.pool)
        for s in (self.lost, State(owned={'GAREFN'}), State(player=False, bases=False)):
            self.assertEqual(r.outcomes(s, 1), {'Unit/HTNK': 1})
        self.assertEqual(r.outcomes(State(land='Beach'), 1), {'Money': 1})
        self.assertEqual(r.outcomes(State(), 0), {'Money': 1})

    def test_miners(self):
        self.assertEqual(self.r.outcomes(State(owned={'NAREFN', 'SMIN'}), 1), {'Unit/CMIN': 1})
        self.assertEqual(self.r.outcomes(State(country='Arabs', owned={'GAREFN'}), 1), {'Unit/HARV': 1})
        for s in [State(owned={'YAREFN'}), State(owned={'GAREFN','HARV'}),
                  State(country='YuriCountry', owned={'GAREFN'})]:
            self.assertEqual(self.r.value(s)['mcv'], F(6,143))

    def test_placements(self):
        amounts = [self.r.value(State(), stored=1, placement=p)['cash'] for p in
                   ['placed','fallback','missing']]
        self.assertEqual(amounts, [0,450,0])
        self.assertEqual(self.r.value(State(vehicles=51), stored=1)['cash'], 2450)

    def test_who_collects(self):
        self.assertEqual(self.r.value(State(armed=False, trainable=False))['cash'], F(12250,11))
        self.assertEqual(self.r.outcomes(State(aircraft=True), 10), {'Money': 1})
        self.assertEqual(self.r.outcomes(State(elite=True), 14), {'Money': 1})
        self.assertEqual(self.r.outcomes(State(upgraded={'Armor'}), 9), {'Money': 1})

    def test_layer_and_stored(self):
        r = self.patch('[Powerups]\nUnit=1,NONE')
        self.assertEqual(r.draws(19, False), {'Unit': 1})
        self.assertEqual(r.draws(18, False), {'Pod': 1})
        self.assertEqual(r.value(State(vehicles=51))['cash'], 2450)
        self.assertTrue(r.water['Money'])
        self.assertEqual(self.patch('[powerups]\nUnit=1,NONE').weight, self.r.weight)
        with self.assertRaises(ValueError):
            self.patch('[Powerups]\nUnit=0,NONE').draws(255, False)

    def test_extension_switches(self):
        r = self.patch('[CrateRules]\nFreeMCV=no\nUnitCrateVehicleCap=-1\n[AMCV]\nCrateGoodie.RerollChance=1')
        self.assertTrue(r.forced(self.lost))
        self.assertFalse(r.forced(replace(self.lost, phobos=True)))
        self.assertEqual(r.outcomes(State(vehicles=51), 1), {'Money': 1})
        self.assertEqual(len(r.outcomes(State(vehicles=51, phobos=True), 1)), 12)
        r = self.patch('[CrateRules]\nFreeMCV.CreditsThreshold=1000')
        self.assertTrue(r.forced(replace(self.lost, credits=1001, phobos=True)))
        self.assertFalse(r.forced(replace(self.lost, credits=1000, phobos=True)))

    def test_empty_pool(self):
        r = Rules(self.ini, {u: {'CrateGoodie':'no'} for u in self.r.pool if u not in LINES})
        self.assertEqual(r.outcomes(State(bases=False), 1), {'NoObject': 1})

    def test_ten_by_three_ladders(self):
        self.assertEqual(len(self.countries), 10)
        for country in self.countries:
            for mcv, path in LINES.items():
                codes = path.split()
                self.assertEqual(self.r.chain(country, mcv), (codes, None))
                for proc in ('NAREFN','SMIN'):
                    self.assertEqual(self.r.chain(country, mcv, {'NAPOWR',proc}),
                                     ([codes[1],*codes[3:]], None))

    def test_country_and_factory(self):
        assets = {'GAWEAP','NARADR'}
        self.assertTrue(self.r.permits('TNKD','Germans',assets,'UnitType'))
        self.assertFalse(self.r.permits('TNKD','Americans',assets,'UnitType'))
        self.assertFalse(self.r.permits('NAWEAP','Russians',{'NACNST','GAPILE','NAREFN'},'BuildingType'))
        r = self.patch('[GAWEAP]\nOwner=YuriCountry')
        self.assertFalse(r.permits('MTNK','Americans',assets,'UnitType'))

    def test_oracle(self):
        counts, failures = verify()
        self.assertEqual(failures, [])
        self.assertEqual(counts, dict(weighted=2, cash=3, post_draw=20, speed=23))
