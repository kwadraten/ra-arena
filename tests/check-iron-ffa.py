"""FFA regressions: coordinated flight, harmless contacts, crowded budgets.

Uses the real sandbox and synthetic, translated public observations only.
"""
import copy
import importlib.util
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def entity(id, type, x, y, category="building"):
    return dict(id=id, type=type, x=x, y=y, category=category, health=100)


def check(name, scenario, directory, budget=False):
    path = directory / (name + ".json")
    path.write_text(json.dumps(scenario), encoding="utf-8")
    run = subprocess.run([sys.executable, "tools/mock-lua.py", "sparring/iron", str(path), "--stats"],
                         cwd=ROOT, capture_output=True, text=True)
    assert run.returncode == 0, (name, run.stdout, run.stderr)
    if budget:
        peak = int(re.search(r"instructions: peak=(\d+)", run.stdout)[1])
        assert peak < 380000, (name, peak)
    print(name, "PASS", flush=True)


def main():
    with tempfile.TemporaryDirectory(prefix="iron-ffa-") as d:
        directory = Path(d)
        search_bot=directory/'search-policy'
        shutil.copytree(ROOT/'sparring/iron',search_bot)
        (search_bot/'main.lua').write_text("""
local state=require('lib.state')
local strategy=require('lib.strategy')
local objectives=require('lib.objectives')
local mem=state.newMemory()
return function(api)
    local s=state.fold(api,mem)
    mem.home=mem.home or s.yard
    s.mem=mem
    s.agenda=strategy.plan(s,mem,mem.faction)
    objectives.scouts(s,mem,mem.faction,api)
    if s.frame>=9000 then
        assert(s.agenda.scouts>=2,'lost contact must reopen search')
        assert(mem.units.scout0.scoutGoal and mem.units.scout1.scoutGoal,
            'both surviving flyers must receive search missions')
    end
end
""",encoding='utf-8')
        for dx, dy in ((0, 0), (173, -39)):
            def e(id, type, x, y, category="building"):
                return entity(id, type, x + dx, y + dy, category)
            def place(id, type, x, y, category='building'):
                return dict(id=id, kind='place', type=type, category=category, x=x+dx, y=y+dy)
            terrain=[dict(x=x+dx,y=y+dy,kind=0) for x in range(30,85) for y in range(30,85)]
            layout=dict(frame=2000,rally=[70+dx,60+dy],maxOrdersPerStep=1,
                economy=dict(credits=0,powerOutput=300,powerDrain=0),units=[],enemies=[],
                buildings=[e('home','GACNST',40,40)],terrain=terrain)
            # Each family uses its actual footprint. Bad sites are nearer
            # home; the choice must come from exit clearance, not distance.
            for typ,w,h in [('GAWEAP',5,3),('NAWEAP',5,3),('YAWEAP',5,3),('GAREFN',4,3),('NAREFN',4,3),('YAREFN',2,2)]:
                for obstruction in ('water','rock','wall','tree','edge','building'):
                    blocked=copy.deepcopy(layout)
                    blocked.update(actions=[place('blocked',typ,46,40),place('open',typ,40,48)],expect=['open'])
                    for p in blocked['terrain']:
                        if 46+w <= p['x']-dx <= 48+w and 40 <= p['y']-dy <= 45:
                            if obstruction=='tree': p['object']='TREE01'
                            elif obstruction!='building': p['kind']={'water':2,'rock':3,'wall':4,'edge':2}[obstruction]
                    if obstruction=='edge':
                        blocked['terrain']=[p for p in blocked['terrain'] if p['x']-dx<46+w]
                    if obstruction=='building': blocked['buildings'].append(e('blocker','GAPOWR',46+w,40))
                    check(f'exit-{typ}-{obstruction}-{dx}',dict(steps=[blocked]),directory)
                for side in ('x','y'):
                    for typ2,category in [('GAPOWR','building'),('GAPILL','defense'),('GTGCAN','defense')]:
                        reserve=copy.deepcopy(layout)
                        reserve['buildings'].append(e('producer',typ,50,50))
                        reserve.update(actions=[place('seal',typ2,50+w if side=='x' else 51,50 if side=='x' else 50+h,category),
                                                place('lane',typ2,46,46,category)],expect=['lane'])
                        check(f'reserve-{typ}-{typ2}-{side}-{dx}',dict(steps=[reserve]),directory)
            packed=copy.deepcopy(layout)
            packed.update(actions=[place('packed','GAPOWR',44,40),place('lane','GAPOWR',46,40)],expect=['lane'])
            check(f'base-passable-lane-{dx}',dict(steps=[packed]),directory)
            dock=copy.deepcopy(layout)
            dock['buildings'].append(e('factory','GAWEAP',50,50))
            dock['terrain']=[dict(x=55+dx,y=50+dy,kind=2),dict(x=65+dx,y=50+dy,kind=2)]
            dock.update(actions=[place(f'seal{i}','GAYARD',55,50) for i in range(127)]
                        +[place('open-dock','GAYARD',65,50)],expect=['open-dock'])
            check(f'dedicated-dock-reserves-exit-{dx}',dict(steps=[dock]),directory)
            wing = [e(f"w{i}", "JUMPJET", 50+i, 51, "infantry") for i in range(3)]
            attacks = [dict(id=f"hit{i}", unit=f"w{i}", kind="attack", target="yard1") for i in range(3)]
            base = dict(frame=6000, rally=[60+dx, 55+dy], maxOrdersPerStep=8,
                        economy=dict(credits=0, powerOutput=200, powerDrain=0),
                        buildings=[e("home", "GACNST", 50, 50)],
                        enemies=[e("yard1", "NACNST", 70, 50), e("yard2", "YACNST", 100, 90)],
                        units=wing[:1], actions=attacks[:1], expect=[])
            check(f"wing-{dx}", dict(steps=[base, dict(frame=6320, units=wing, actions=attacks,
                  expect=["hit0", "hit1", "hit2"])]), directory)
            sea=copy.deepcopy(base)
            sea.update(units=wing,enemies=[e('boat','LCRF',120,110,'naval')],
                actions=[dict(id=f'sea{i}',kind='attack',unit=f'w{i}',target='boat') for i in range(3)],
                expect=['sea0','sea1','sea2'])
            check(f'outer-water-flight-{dx}',dict(steps=[base,dict(sea,frame=6320)]),directory)
            for yard,flyer,category in [('GACNST','JUMPJET','infantry'),('NACNST','ZEP','vehicle'),('YACNST','DISK','vehicle')]:
                search=copy.deepcopy(base)
                search.update(buildings=[e('home',yard,50,50)],units=[],actions=[],expect=[],
                    enemies=[e('yard1','NACNST',70,50)],
                    terrain=[dict(x=x+dx,y=y+dy,kind=0) for x in range(50,91) for y in range(40,61)])
                vanished=dict(frame=9000,enemies=[],
                    units=[e('scout0',flyer,50,50,category),e('scout1',flyer,51,50,category)],
                    actions=[dict(id='search0',kind='move',unit='scout0',x=58+dx,y=42+dy),
                             dict(id='search1',kind='move',unit='scout1',x=59+dx,y=58+dy),
                             dict(id='stage0',kind='move',unit='scout0',x=56+dx,y=53+dy),
                             dict(id='stage1',kind='move',unit='scout1',x=56+dx,y=53+dy)],
                    expect=['search0','search1'])
                check(f'search-after-cleared-district-{flyer}-{dx}',dict(steps=[search,vanished]),directory)
                policy=copy.deepcopy(dict(steps=[search,vanished]))
                policy['steps'][1]['expect']=[]
                policy_path=directory/f'search-policy-{flyer}-{dx}.json'
                policy_path.write_text(json.dumps(policy),encoding='utf-8')
                policy_run=subprocess.run([sys.executable,'tools/mock-lua.py',str(search_bot),str(policy_path)],
                    cwd=ROOT,capture_output=True,text=True)
                assert policy_run.returncode==0,(policy_run.stdout,policy_run.stderr)
            corridor=copy.deepcopy(base)
            corridor.update(units=wing,actions=attacks,expect=[])
            corridor['enemies'].append(e('flak','FLAKT',60,50,'infantry'))
            check(f'guarded-flight-corridor-{dx}',dict(steps=[corridor]),directory)
            assault=copy.deepcopy(base)
            wave=[e(f'w{i}','JUMPJET',50+i,51,'infantry') for i in range(6)]
            shots=[dict(id=f'shot{i}',unit=f'w{i}',kind='attack',target='flak') for i in range(6)]
            assault.update(units=wave,actions=shots,expect=[f'shot{i}' for i in range(6)],
                enemies=[e('flak','FLAKT',70,50,'infantry'),e('yard1','NACNST',200,200),e('yard2','YACNST',250,250)])
            check(f'finish-air-assault-{dx}',dict(steps=[assault,
                dict(frame=6680,units=[dict(u,x=u['x']+10) for u in wave[:5]],actions=shots[:5],expect=[f'shot{i}' for i in range(5)]),
                dict(frame=7400,units=wave[:2],actions=shots[:2],expect=[])]),directory)
            for type in ("CMIN", "LCRF", "ENGINEER"):
                miner = copy.deepcopy(base)
                miner.update(units=[e("miner", "CMIN", 60, 50, "vehicle")],
                             enemies=[e("visitor", type, 66, 50, "infantry" if type=="ENGINEER" else "vehicle")],
                             actions=[dict(id="mine", kind="harvest", unit="miner", x=60+dx, y=51+dy),
                                      dict(id="flee", kind="move", unit="miner", x=55+dx, y=50+dy)],
                             expect=["mine"])
                check(f"harvest-{type}-{dx}", dict(steps=[miner]), directory)
        # Engineers lost before receiving a capture order still cost money.
        # A remote failed route must cool down; safe home income remains
        # covered separately by the existing three-faction fixtures.
        eng = entity("eng1", "ENGINEER", 55, 55, "infantry")
        raid = dict(frame=6000, rally=[70, 60], economy=dict(credits=2000, powerOutput=200, powerDrain=10),
                    buildings=[entity("hq", "GACNST", 50, 50), entity("rax", "GAPILE", 52, 50)],
                    neutralBuildings=[entity("oil", "CAOILD", 75, 75)], units=[eng], actions=[], expect=[])
        buy = [dict(id="replace", kind="produce", type="ENGINEER", category="infantry")]
        eng2 = dict(eng, id="eng2")
        check("failed-approach-cooldown", dict(steps=[raid,
              dict(frame=6400, units=[], actions=[]), dict(frame=7200, units=[eng2]),
              dict(frame=7600, units=[], actions=buy), dict(frame=8200),
              dict(frame=9800, expect=["replace"])]), directory)
        # Repeated losses cannot spend every oil payment on the same cheap
        # aircraft while the missing factory remains unaffordable forever.
        infrastructure = dict(frame=6000, rally=[70, 50], maxOrdersPerStep=1,
            economy=dict(credits=2100, powerOutput=500, powerDrain=150), units=[],
            buildings=[entity('hq','GACNST',50,50),entity('oil','CAOILD',47,50),
                entity('power','GAPOWR',49,48),entity('rax','GAPILE',52,50),
                entity('ref','GAREFN',52,53),entity('radar','GAAIRC',48,52),
                entity('shell','GTGCAN',56,50)],
            enemies=[entity('enemy','NACNST',80,50),entity('other','YACNST',90,80)],
            terrain=[dict(x=x,y=y,kind=0) for x in range(30,70) for y in range(30,70)],
            actions=[dict(id='wing',kind='produce',type='JUMPJET',category='infantry'),
                     dict(id='factory',kind='produce',type='GAWEAP',category='building')],
            expect=['wing'])
        check('fund-infrastructure-after-air-losses',dict(steps=[infrastructure]+[
            dict(frame=6000+400*i,expect=['wing'] if i<6 else ['factory']) for i in range(1,7)]),directory)
        siege=copy.deepcopy(infrastructure)
        siege['buildings'] += [entity('factory','GAWEAP',50,55),entity('lab','GATECH',47,53)]
        siege.update(actions=[dict(id='screen',kind='produce',type='MGTK',category='vehicle'),
                              dict(id='siege',kind='produce',type='SREF',category='vehicle'),
                              dict(id='wing',kind='produce',type='JUMPJET',category='infantry')],expect=['screen'])
        screen=entity('tank','MGTK',52,55,'vehicle')
        check('fund-balanced-siege',dict(steps=[siege,
            dict(frame=6400,units=[screen],expect=['siege']),
            dict(frame=6800,units=[screen,entity('gun','SREF',51,55,'vehicle')],expect=['screen'])]),directory)
        raid_savings=copy.deepcopy(siege)
        raid_savings.update(units=[screen],actions=siege['actions'][:2]+[
            dict(id='raid',kind='produce',type='ENGINEER',category='infantry')],expect=[])
        raid_savings['economy']['credits']=900
        check('non-income-raid-respects-siege-funds',dict(steps=[raid_savings,
            dict(frame=6400,economy=dict(credits=1300,powerOutput=500,powerDrain=150),expect=['siege'])]),directory)
        stalled=copy.deepcopy(infrastructure)
        loaded=dict(entity('miner','CMIN',54,55,'vehicle'),cargo=2)
        stalled['buildings'].append(entity('factory','GAWEAP',50,55))
        stalled['terrain'][0]=dict(x=54,y=56,kind=5)
        stalled.update(frame=2000,units=[loaded],actions=[
            dict(id='miner',kind='produce',type='CMIN',category='vehicle'),
            dict(id='wing',kind='produce',type='JUMPJET',category='infantry'),
            dict(id='harvest',kind='harvest',unit='miner',x=54,y=56)],expect=['miner'])
        check('stalled-loaded-miner',dict(steps=[stalled,
            dict(frame=6000,expect=['wing']),
            dict(frame=6400,units=[dict(loaded,cargo=3)],expect=['miner'])]),directory)
        umbrella=copy.deepcopy(infrastructure)
        umbrella.update(units=[entity(f'aa{i}','FV',57+i,52,'vehicle') for i in range(4)],
            actions=[dict(id='umbrella',kind='produce',type='NASAM',category='defense')],expect=['umbrella'])
        umbrella['units'].append(dict(entity('miner','CMIN',54,55,'vehicle'),cargo=2))
        umbrella['terrain'][0]=dict(x=54,y=56,kind=5)
        umbrella['enemies'] += [entity(f'air{i}','JUMPJET',55+i,50,'infantry') for i in range(4)]
        protected=umbrella['buildings']+[entity('sam1','NASAM',51,52)]
        check('home-aa-despite-mobile-cover',dict(steps=[umbrella,
            dict(frame=6400,buildings=protected),
            dict(frame=6800,buildings=protected+[entity('sam2','NASAM',48,49)],expect=[])]),directory)
        spec = importlib.util.spec_from_file_location("budget", ROOT / "tests/check-iron-budget.py")
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        scenario = mod.scenario("allied", 350, True)
        for j, step in enumerate(scenario["steps"]):
            for i in range(6):
                step["units"].append(entity(f"wing{i}", "JUMPJET", 45+i, 45, "infantry"))
                step["actions"].append(dict(id=f"w{j}_{i}", kind="attack", unit=f"wing{i}", target=f"e{j}_6"))
            step["actions"].append(dict(id=f"buildwing{j}", kind="produce", type="JUMPJET", category="infantry"))
        check("dense-wing", scenario, directory, budget=True)
        # A full observed terrain feed plus 128 factory sites used to push
        # clearance and the strategic planner over the same decision limit.
        factory=mod.scenario('allied',350,True)
        for step in factory['steps']:
            step['terrain']=[dict(x=x,y=y,kind=0 if y<68 else 2)
                             for x in range(16,80) for y in range(16,80)]
            for a in step['actions']:
                if a['kind']=='place': a.update(type='GAWEAP',category='building')
            step['production']=[dict(type='GAWEAP',category='building',state='ready',progress=100,queued=0)]
        check('dense-factory-clearance',factory,directory,budget=True)


if __name__ == "__main__":
    main()
