"""Offline conditional crate and mixed-tech audit. See CRATE_REWARDS.md for scope."""
import argparse
from collections import Counter
from dataclasses import dataclass
from fractions import Fraction as F
import json
from pathlib import Path
import struct

from variants import layer

ROOT = Path(__file__).resolve().parents[5]
STOCK = ROOT / 'ini/rulesmd.ini'
ORACLE = ROOT / 'third_party/vera20k/tools/spatial_oracle'
SLOTS = ('Money Unit HealBase Cloak Explosion Napalm Squad Darkness Reveal Armor Speed '
         'Firepower ICBM Invulnerability Veteran IonStorm Gas Tiberium Pod').split()
EXTRA = dict(Explosion='Range', Napalm='RateOfFire', Gas='Hp', Tiberium='Healing')
LINES = dict(AMCV='GAPOWR GAPILE GAREFN GAWEAP MTNK',
             SMCV='NAPOWR NAHAND NAREFN NAWEAP HTNK',
             PCV='YAPOWR YABRCK YAREFN YAWEAP LTNK')


def parts(s):
    return tuple(x.strip() for x in s.split(',') if x.strip())


def yes(s):
    return s.lower() in ('yes', 'true', '1', 'on')


@dataclass(frozen=True)
class State:
    country: str = 'Americans'
    bases: bool = True
    player: bool = True  # house.uses_player_rules, includes Brutal VERA
    credits: int = 0
    buildings: int = 1
    vehicles: int = 1
    owned: frozenset = frozenset()  # presence for tracked types, not a count
    land: str = 'Clear'
    aircraft: bool = False
    armed: bool = True
    trainable: bool = True
    elite: bool = False
    upgraded: frozenset = frozenset()  # already ineligible for listed upgrades
    extra: bool = False
    phobos: bool = False


class Rules:
    def __init__(self, *layers):
        self.data, self.weight, self.water, self.mag = {}, {}, {}, {}
        for doc in layers:
            for name, fields in doc.items():
                self.data.setdefault(name, {}).update(fields)
            if 'Powerups' in doc:
                for name in SLOTS:
                    row = parts(doc['Powerups'].get(name, '0,NONE'))
                    self.weight[name] = int(row[0])
                    if len(row) >= 3 and row[2].lower() in ('yes', 'no'):
                        self.water[name] = row[2].lower() == 'yes'
                    if len(row) >= 4:
                        self.mag[name] = F(row[3].rstrip('%')) / (100 if row[3].endswith('%') else 1)
        if not self.weight or min(self.weight.values()) < 0:
            raise ValueError('requires explicit nonnegative Powerups table')
        self.vehicles = tuple(dict.fromkeys(self.data['VehicleTypes'].values()))
        self.crates = self.data['CrateRules']
        self.bases = parts(self.data['General']['BaseUnit'])
        self.miners = parts(self.data['General']['HarvesterUnit'])
        self.refineries = parts(self.data['AI']['BuildRefinery'])
        self.pool = tuple(u for u in self.vehicles if yes(self.data.get(u, {}).get('CrateGoodie', 'no')))

    def first(self, types, country):
        return next((u for u in types if u in self.vehicles and
                     country in parts(self.data[u]['Owner'])), None)

    def forced(self, s):
        floor = 1500
        if s.phobos:
            if not yes(self.crates.get('FreeMCV', 'yes')):
                return False
            floor = int(self.crates.get('FreeMCV.CreditsThreshold', floor))
        return (s.bases and s.buildings == 0 and s.credits > floor
                and self.first(self.bases, s.country) not in s.owned)

    def unit(self, s):
        """Conditional on reaching the Unit dispatch. Continuous reroll approximation."""
        named = self.crates.get('UnitCrateType', '').lower()
        chosen = next((u for u in self.vehicles if u.lower() == named), None)
        if not chosen and self.forced(s):
            chosen = self.first(self.bases, s.country)
        if not chosen and s.owned.intersection(self.refineries[:2]) and not s.owned.intersection(self.miners[:2]):
            chosen = self.first(self.miners, s.country)
        if chosen:
            return {chosen: F(1)}
        weights = {}
        for u in self.pool:
            if u in self.bases and not (s.bases and (s.player or self.forced(s))):
                continue
            reroll = self.data[u].get('CrateGoodie.RerollChance', '0') if s.phobos else '0'
            weight = 1 - min(F(1), max(F(0), F(reroll)))
            if weight:
                weights[u] = weight
        total = sum(weights.values())
        return {k: w / total for k, w in weights.items()} if total else {'NoObject': F(1)}

    def slot(self, name, s):
        if self.forced(s):
            name = 'Unit'
        cap = int(self.crates.get('UnitCrateVehicleCap', 50)) if s.phobos else 50
        if name == 'Unit' and ((cap >= 0 and s.vehicles > cap) or s.land in ('Water', 'Beach')):
            return 'Money'
        extra = s.extra and name in EXTRA
        if s.land == 'Water' and not self.water.get('Firepower' if extra else name, False):
            return 'Money'
        name = EXTRA[name] if extra else name
        if (name == 'Squad' or (name == 'Speed' and s.aircraft)
                or (name == 'Veteran' and (s.elite or not s.trainable))
                or (name in ('Firepower', 'Range', 'RateOfFire') and not s.armed)
                or (name in ('Armor', 'Speed', 'Firepower', 'Cloak', *EXTRA.values()) and name in s.upgraded)):
            return 'Money'
        return name

    def draws(self, stored, extra):
        if not 0 <= stored <= 255:
            raise ValueError('invalid selection byte')
        if stored < len(SLOTS):
            return {SLOTS[stored]: F(1)}
        w = self.weight.copy()
        if extra:
            for name in EXTRA:
                w[name] = w[name] or w['Firepower']
        total = sum(w.values())
        if not 0 < total <= 2147483647:
            raise ValueError('unsupported weight sum')
        return {name: F(weight, total) for name, weight in w.items() if weight}

    def outcomes(self, s, stored=255, placement='placed'):
        out = Counter()
        for raw, p in self.draws(stored, s.extra).items():
            name = self.slot(raw, s)
            if name != 'Unit':
                out[name] += p
            else:
                for vehicle, q in self.unit(s).items():
                    if vehicle == 'NoObject' or placement == 'missing':
                        key = 'NoObject'
                    elif placement == 'fallback':
                        key = 'UnitCash'
                    elif placement == 'placed':
                        key = 'Unit/' + vehicle
                    else:
                        raise ValueError(placement)
                    out[key] += p*q
        return out

    def value(self, s, **kwargs):
        out = self.outcomes(s, **kwargs)
        cash = sum(out[label]*(int(self.mag.get(slot, 0))+450)
                   for label, slot in [('Money', 'Money'), ('UnitCash', 'Unit')])
        vehicles = sum(out['Unit/'+u]*int(self.data.get(u, {}).get('Cost', 0)) for u in self.vehicles)
        mcv = sum(out['Unit/'+u] for u in self.bases)
        foreign = mcv - out['Unit/'+str(self.first(self.bases, s.country))]
        return dict(cash=cash, vehicle_cost=vehicles, mcv=mcv, foreign=foreign)

    def permits(self, code, country, assets, factory, level=10):
        """Stock ordinary positive prerequisites + factory compatibility slice."""
        obj = self.data[code]
        required = parts(obj.get('RequiredHouses', ''))
        if ((required and country not in required) or country in parts(obj.get('ForbiddenHouses', ''))
                or not 0 <= int(obj['TechLevel']) <= level):
            return False
        gen = self.data['General']
        for item in parts(obj.get('Prerequisite', '')):
            group = 'Prerequisite' + item.title()
            choices = parts(gen.get(group, item))
            if item == 'PROC':
                choices += parts(gen.get('PrerequisiteProcAlternate', ''))
            if not assets.intersection(choices):
                return False
        return any(self.data[u].get('Factory') == factory and
                   yes(self.data[u].get('Naval', 'no')) == yes(obj.get('Naval', 'no')) and
                   set(parts(obj['Owner'])).intersection(parts(self.data[u]['Owner']))
                   for u in assets)

    def chain(self, country, mcv, start=()):
        yard = self.data[mcv]['DeploysInto']
        assets = {yard, *start}
        built = []
        for code, group in zip(LINES[mcv].split(), ['Power', '', 'Proc', '', '']):
            if group and assets.intersection(parts(self.data['General']['Prerequisite'+group])
                                             + parts(self.data['General'].get('Prerequisite'+group+'Alternate', ''))):
                continue
            if code in assets:
                continue
            factory = 'UnitType' if code in self.vehicles else 'BuildingType'
            if not self.permits(code, country, assets, factory):
                return built, code
            built.append(code)
            assets.add(code)
        return built, None


def speed_factor(actor, radius, height, multiplier):
    if actor is None:
        return None
    factor = actor.get('factor', 1.0)
    x, y, z = actor.get('delta', (0, 0, 0))
    if (actor.get('kind') != 'aircraft' and actor.get('flags', 4) & 4 and factor == 1
            and x*x + y*y + (z-height)**2 < radius*radius):
        factor = multiplier
    return struct.pack('>d', factor).hex()


def verify():
    """Compare public original-code fixtures. Condition RNG checks on recorded draws."""
    stock = layer(STOCK.read_bytes())
    rules = Rules(stock)
    stats, errors = Counter(), []

    def check(group, name, ok):
        stats[group] += 1
        if not ok:
            errors.append((group, name))

    def rows(file):
        return json.loads((ORACLE / (file+'.json')).read_bytes())

    for row in rows('cash_crate'):
        i = row['input']
        raw = i.get('scalar')
        if raw is None:
            draw = row['ranged'][0]
            cumulative = 0
            for n, name in enumerate(SLOTS):
                cumulative += rules.weight[name]
                if cumulative >= draw['result']:
                    raw = n
                    break
            check('weighted', i['name'], draw['bounds'] == [1, sum(rules.weight.values())])
        amount = row['ranged'][-1]
        base = int(rules.mag['Money'])
        check('cash', i['name'], raw == row['selected'] == 0
              and amount['bounds'] == [base, base+900] and i['balance']+amount['result'] == row['balance'])

    for row in rows('crate_pickup'):
        i = row['input']
        if i.get('mode') == 0:
            continue
        refused = i.get('null_actor') or i.get('overlay') == -1 or not i.get('crate', 1) or i.get('passive')
        actor = i.get('actors', [{}])[0]
        # The native probe's default actor has no armament.
        state = State(aircraft=actor.get('kind') == 'aircraft', armed=False, trainable=False,
                      upgraded=frozenset(['Speed']) if actor.get('factor', 1) != 1 else frozenset())
        expected = [] if refused else [SLOTS.index(rules.slot(SLOTS[p[0]], state)) for p in row['prepared']]
        check('post_draw', i['name'], expected == row['selected'] and bool(expected) != bool(refused))

    for row in rows('crate_speed_effect'):
        i = row['input']
        height = i.get('level', 0)*104 + (52 if i.get('slope') == 1 else 0)
        radius = i.get('radius', int(F(rules.crates['CrateRadius'])*256))
        predicted = [speed_factor(a, radius, height, float(rules.mag['Speed'])) for a in i['actors']]
        check('speed', i['name'], predicted == row['factors'])
    return dict(stats), errors


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--rules', type=Path, default=STOCK)
    p.add_argument('--layer', type=Path, action='append', default=[])
    p.add_argument('--country', default='Americans')
    p.add_argument('--map-mix', type=Path)
    p.add_argument('--map-name')
    p.add_argument('--verify', action='store_true', help='independent stock-only oracle comparisons')
    a = p.parse_args()
    docs = [layer(f.read_bytes()) for f in [a.rules, *a.layer]]
    if bool(a.map_mix) != bool(a.map_name):
        p.error('supply --map-mix and --map-name together')
    if a.map_mix:
        from atlas import load_map
        docs.append(layer(load_map(a.map_mix, a.map_name)))
    r = Rules(*docs)
    print(len(r.vehicles), 'vehicles, pool:', *r.pool)
    scenarios = dict(default={}, extra=dict(extra=True), classic_ai=dict(player=False),
                     no_bases=dict(bases=False), forced=dict(credits=1501, buildings=0),
                     lost_miner=dict(owned=frozenset(['NAREFN'])), beach=dict(land='Beach'),
                     unarmed=dict(armed=False))
    for label, values in scenarios.items():
        s = State(country=a.country, **values)
        print(label, {key: round(float(v), 6) for key, v in r.value(s).items()})
    for mcv in LINES:
        if mcv in r.bases:
            print(mcv, r.data[mcv]['DeploysInto'], r.chain(a.country, mcv))
    if a.verify:
        stats, errors = verify()
        print('stock oracle checks', stats, 'failures', errors)
        if errors:
            raise SystemExit(1)


if __name__ == '__main__':
    main()
