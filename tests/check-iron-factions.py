"""Cross-faction naval cleanup using translated public observations."""
import copy
import importlib.util
import json
from pathlib import Path
import tempfile

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("ffa", ROOT / "tests/check-iron-ffa.py")
ffa = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ffa)


def transform(value, types, dx, dy):
    if isinstance(value, list):
        return [transform(v, types, dx, dy) for v in value]
    if not isinstance(value, dict):
        return value
    result = {k: transform(v, types, dx, dy) for k, v in value.items()}
    if "type" in result:
        result["type"] = types.get(result["type"], result["type"])
        if result["type"] in ("ZEP", "DISK") and "category" in result:
            result["category"] = "vehicle"
        elif result['type'] == 'JUMPJET' and 'category' in result:
            result['category'] = 'infantry'
    if "x" in result:
        result["x"] += dx
        result["y"] += dy
    if "rally" in result:
        result["rally"] = [result["rally"][0] + dx, result["rally"][1] + dy]
    return result


def main():
    bombard = json.loads((ROOT / "tools/mock-scenarios/iron-naval-bombard.json").read_text())
    lifeboat = json.loads((ROOT / "tools/mock-scenarios/iron-naval-lifeboat.json").read_text())
    with tempfile.TemporaryDirectory(prefix="iron-factions-") as d:
        directory = Path(d)
        for dx, dy in ((0, 0), (173, -39)):
            # Do not repeatedly feed a pair of expensive aircraft into AA.
            # Increase the next wave after an observed loss; no hidden armies.
            for flyer in ('DISK','ZEP'):
                e=ffa.entity
                wave=[e('fly'+str(i),flyer,50+i,51,'vehicle') for i in range(4)]
                shots=[dict(id='hit'+str(i),kind='attack',unit='fly'+str(i),target='aa') for i in range(4)]
                guarded=dict(frame=6000,rally=[60,55],maxOrdersPerStep=8,
                    economy=dict(credits=0,powerOutput=200,powerDrain=0),
                    buildings=[e('home','GACNST',50,50)],
                    enemies=[e('aa','NASAM',70,50),e('yard1','NACNST',200,200),e('yard2','YACNST',250,250)],
                    units=wave[:2],actions=shots[:2],expect=[])
                ffa.check(f'learn-air-wave-size-{flyer}-{dx}',transform(dict(steps=[guarded,
                    dict(frame=6320,units=wave[:3],actions=shots[:3],expect=['hit0','hit1','hit2']),
                    dict(frame=6640,units=wave[:1],actions=shots[:1],expect=[]),
                    dict(frame=6960,units=wave[:3],actions=shots[:3],expect=[]),
                    dict(frame=7280,units=wave,actions=shots,expect=['hit0','hit1','hit2','hit3'])]),{},dx,dy),directory)
            # The deployed/mobile forms are one refinery investment. On
            # exhausted ground an intact miner must not block the tech chain
            # by triggering another replacement building every cycle.
            e = ffa.entity
            lift = dict(frame=2000,rally=[65,50],maxOrdersPerStep=8,
                economy=dict(credits=6000,powerOutput=500,powerDrain=100),
                buildings=[e('home','GACNST',40,40),e('power','GAPOWR',38,40),
                           e('rax','GAPILE',44,40),e('factory','GAWEAP',40,46),e('ref','GAREFN',45,46)],
                units=[e('miner','CMIN',48,48,'vehicle'),e('engineer','ENGINEER',41,41,'infantry')],
                neutralBuildings=[e('oil','CAOILD',85,40)],enemies=[],
                actions=[dict(id='car',kind='produce',type='FV',category='vehicle'),
                         dict(id='walk',kind='capture',unit='engineer',target='oil')],expect=['car','walk'])
            for faction, types in (
                ('allied', {}), ('soviet', dict(GACNST='NACNST',GAPOWR='NAPOWR',GAPILE='NAHAND',
                    GAWEAP='NAWEAP',GAREFN='NAREFN',CMIN='HARV',ENGINEER='SENGINEER',FV='HTK')),
            ):
                ffa.check(f'one-queued-engineer-transport-{faction}-{dx}', transform(dict(steps=[lift,
                    dict(frame=2400,production=[dict(type='FV',category='vehicle',state='building',progress=20,queued=0)],
                         units=[lift['units'][0],e('engineer','ENGINEER',50,41,'infantry')],
                         actions=lift['actions'][:1],expect=[])]), types, dx, dy), directory)
            mobile = dict(frame=6000, rally=[70, 60], maxOrdersPerStep=1,
                economy=dict(credits=2500, powerOutput=500, powerDrain=100),
                buildings=[e('home','YACNST',40,40),e('power','YAPOWR',38,40),
                           e('rax','YABRCK',44,40),e('factory','YAWEAP',40,46),
                           e('oil','CAOILD',36,36)],
                units=[e('miner','SMIN',48,48,'vehicle')], enemies=[],
                terrain=[dict(x=x,y=y,kind=0) for x in range(20,60) for y in range(20,60)],
                actions=[dict(id='replace',kind='produce',type='YAREFN',category='building'),
                         dict(id='radar',kind='produce',type='NAPSIS',category='building')],
                expect=['radar'])
            ffa.check(f'mobile-refinery-tech-{dx}', transform(dict(steps=[mobile,
                dict(frame=6400,units=[],expect=['replace'])]), {}, dx, dy), directory)
            for faction, types, radar in (
                ('yuri', {}, 'NAPSIS'),
                ('soviet', dict(YACNST='NACNST',YAPOWR='NAPOWR',YABRCK='NAHAND',
                               YAWEAP='NAWEAP',SMIN='HARV',YAREFN='NAREFN',NAPSIS='NARADR'), 'NARADR'),
                ('usa', dict(YACNST='GACNST',YAPOWR='GAPOWR',YABRCK='GAPILE',
                            YAWEAP='GAWEAP',SMIN='CMIN',YAREFN='GAREFN',NAPSIS='AMRADR'), 'AMRADR'),
            ):
                tech = copy.deepcopy(mobile)
                tech['buildings'].append(e('refinery','YAREFN',45,46))
                tech['actions'] = [dict(id='radar',kind='produce',type='NAPSIS',category='building')]
                if faction != 'usa':
                    tech['actions'].append(dict(id='foreign',kind='produce',type='GAAIRC',category='building'))
                ffa.check(f'country-radar-{faction}-{dx}', transform(dict(steps=[tech,
                    dict(frame=6400,actions=tech['actions'][:1])]), types, dx, dy), directory)
            rebuild = copy.deepcopy(mobile)
            rebuild['buildings'] = [b for b in rebuild['buildings'] if b['type'] != 'YABRCK']
            rebuild['buildings'] += [e('radar','NAPSIS',36,42),e('lab','YATECH',36,46)]
            rebuild['units'] += [e(f'tank{i}','LTNK',42+i,46,'vehicle') for i in range(4)]
            rebuild['units'] += [e(f'gun{i}','TELE',42+i,47,'vehicle') for i in range(3)]
            rebuild['enemies'] = [e('foe','NACNST',85,85),e('other','GACNST',100,100)]
            rebuild['economy']['credits'] = 1000
            rebuild['actions'] = [dict(id='rebuild',kind='produce',type='YABRCK',category='building'),
                                  dict(id='gun',kind='produce',type='TELE',category='vehicle'),
                                  dict(id='tank',kind='produce',type='LTNK',category='vehicle')]
            rebuild['expect'] = ['rebuild']
            ffa.check(f'rebuild-before-siege-{dx}', transform(dict(steps=[rebuild]), {}, dx, dy), directory)
            air_rebuild = copy.deepcopy(rebuild)
            air_rebuild['economy']['credits'] = 2000
            air_rebuild['actions'] = [rebuild['actions'][0],
                                     dict(id='air',kind='produce',type='DISK',category='vehicle')]
            air_rebuild['expect'] = ['air']
            ffa.check(f'rebuild-after-air-losses-{dx}', transform(dict(steps=[air_rebuild]+
                [dict(frame=6000+400*i,expect=['air'] if i<6 else ['rebuild']) for i in range(1,8)]), {}, dx, dy), directory)
            wing = copy.deepcopy(air_rebuild)
            wing['buildings'].append(e('rax','YABRCK',44,40))
            wing['actions'] = rebuild['actions'][1:] + air_rebuild['actions'][1:]
            wing['expect'] = ['air']
            ffa.check(f'fund-durable-air-before-refilling-siege-{dx}', transform(dict(steps=[wing,
                dict(frame=6400,units=wing['units']+[e('disc1','DISK',42,42,'vehicle')]),
                dict(frame=6800,units=wing['units']+[e('disc1','DISK',42,42,'vehicle'),e('disc2','DISK',43,42,'vehicle')],expect=['gun'])]), {}, dx, dy), directory)
            soviet_wing = copy.deepcopy(wing)
            soviet_wing['buildings'].append(e('ref','YAREFN',46,42))
            powered_wing = copy.deepcopy(wing)
            powered_wing['economy'].update(powerOutput=350,powerDrain=275)
            ffa.check(f'fund-air-on-positive-grid-{dx}', transform(dict(steps=[powered_wing]), {}, dx, dy), directory)
            paused_wing = copy.deepcopy(soviet_wing)
            paused_wing['economy']['credits'] = 500
            paused_wing['production'] = [dict(category='vehicle',type='DISK',progress=40,state='paused',queued=0)]
            paused_wing['actions'] = [dict(id='scrap',kind='cancel',category='vehicle',type='DISK')]
            paused_wing['expect'] = []
            ffa.check(f'keep-oil-funded-aircraft-{dx}', transform(dict(steps=[paused_wing,
                dict(frame=7600)]), {}, dx, dy), directory)
            ffa.check(f'fund-durable-soviet-air-{dx}', transform(dict(steps=[soviet_wing,
                dict(frame=6400,units=wing['units']+[e('air1','DISK',42,42,'vehicle')]),
                dict(frame=6800,units=wing['units']+[e('air1','DISK',42,42,'vehicle'),e('air2','DISK',43,42,'vehicle')],expect=['gun'])]),
                dict(YACNST='NACNST',YAPOWR='NAPOWR',YABRCK='NAHAND',YAWEAP='NAWEAP',
                     YAREFN='NAREFN',SMIN='HARV',NAPSIS='NARADR',YATECH='NATECH',LTNK='HTNK',TELE='V3',DISK='ZEP'), dx, dy), directory)
            assembled = copy.deepcopy(soviet_wing)
            assembled['units'] += [e(f'air{i}','DISK',40+i%3,40+i//3,'vehicle') for i in range(7)]
            assembled['enemies'] += [e('aa','NAFLAK',70,50),e('flak','FLAKT',70,52,'infantry')]
            ffa.check(f'complete-air-wave-before-refilling-siege-{dx}', transform(dict(steps=[assembled,
                dict(frame=6400,units=assembled['units']+[e('air7','DISK',42,42,'vehicle')],expect=['gun'])]),
                dict(YACNST='GACNST',YAPOWR='GAPOWR',YABRCK='GAPILE',YAWEAP='GAWEAP',
                     YAREFN='GAREFN',SMIN='CMIN',NAPSIS='GAAIRC',YATECH='GATECH',LTNK='MGTK',TELE='SREF',DISK='JUMPJET'), dx, dy), directory)
            ore_wing = copy.deepcopy(soviet_wing)
            ore_wing['terrain'][0] = dict(x=48,y=48,kind=5)
            ore_wing['units'].append(e('miner2','SMIN',49,48,'vehicle'))
            ffa.check(f'fund-air-with-working-ore-{dx}', transform(dict(steps=[ore_wing]), {}, dx, dy), directory)
            heavy = copy.deepcopy(soviet_wing)
            heavy.update(maxOrdersPerStep=16,units=[e(f'heavy{i}','APOC',64+i%3,50+i//3,'vehicle') for i in range(8)],
                         enemies=[e('target','GACNST',80,50),e('distant','YACNST',120,120)],
                         actions=[dict(id=f'attack{i}',kind='attack',unit=f'heavy{i}',target='target') for i in range(8)],
                         expect=[f'attack{i}' for i in range(8)])
            ffa.check(f'heavy-armor-counts-toward-muster-{dx}', transform(dict(steps=[heavy]),
                dict(YACNST='NACNST',YAPOWR='NAPOWR',YABRCK='NAHAND',YAWEAP='NAWEAP',
                     YAREFN='NAREFN',NAPSIS='NARADR',YATECH='NATECH'), dx, dy), directory)
            heavy['actions'] = [dict(id=f'advance{i}',kind='attack_move',unit=f'heavy{i}',x=76,y=50) for i in range(8)]
            heavy['expect'] = [f'advance{i}' for i in range(8)]
            ffa.check(f'heavy-control-counts-toward-muster-{dx}', transform(dict(steps=[heavy]),
                dict(APOC='MIND'), dx, dy), directory)
            for faction, types in (
                ("soviet", dict(GACNST="NACNST", GAWEAP="NAWEAP", GAREFN="NAREFN", CMIN="HARV", GAYARD="NAYARD")),
                ("yuri", dict(GACNST="YACNST", GAWEAP="YAWEAP", GAREFN="YAREFN", CMIN="SMIN", GAYARD="YAYARD", DRED="BSUB")),
            ):
                ffa.check(f"bombard-{faction}-{dx}", transform(bombard, types, dx, dy), directory)
            for faction, types in (
                ("soviet", dict(GACNST="NACNST", GAWEAP="NAWEAP", GAREFN="NAREFN", CMIN="HARV", GAYARD="NAYARD", MTNK="HTNK", DEST="SUB", AEGIS="HYD", LCRF="SAPC", ORCA="ZEP", JUMPJET="ZEP")),
                ("yuri", dict(GACNST="YACNST", GAWEAP="YAWEAP", GAREFN="YAREFN", CMIN="SMIN", GAYARD="YAYARD", MTNK="LTNK", DEST="BSUB", LCRF="YHVR", ORCA="DISK", JUMPJET="DISK")),
            ):
                ffa.check(f"lifeboat-{faction}-{dx}", transform(lifeboat, types, dx, dy), directory)


if __name__ == "__main__":
    main()
