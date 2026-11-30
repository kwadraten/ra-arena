"""Exercise the FFA contract with public observations in the real Lua sandbox."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
POLICY = """
local state=require('lib.state')
local ops=require('lib.ops')
local mission=require('lib.mission')
local m=state.newMemory()
return function(api)
    local s=state.fold(api,m)
    m.home=s.yard
    ops.update(s,m,false,api)
    local step=api.tick()
    local a={own={army=18},guard=2,post=1,budget=3400,free=200,attack=true,
        ready=true,fund={MTNK={111,600}},protect={MTNK=true}}
    s.homeThreat.military=step==2 and 3 or 0
    mission.resolve(s,m,a,api)
    if step==0 then
        assert(s.rivalOrder and #s.rivalOrder==2)
        assert(s.campaign.x==s.yard.x+25 and m.mission.phase=='engage')
        local b={{action={kind='produce',category='vehicle',type='MTNK'},priority=111},
            {action={kind='produce',category='vehicle',type='FV'},priority=128},
            {action={kind='produce',category='building',type='GAPOWR'},priority=112},
            {action={kind='cancel',category='vehicle',type='MTNK'},priority=124},
            {action={kind='produce',category='infantry',type='GGI'},priority=136}}
        mission.reserve(s,{agenda=a},b)
        assert(not b[1].blocked and b[2].blocked and b[3].blocked and b[4].blocked and not b[5].blocked)
    elseif step==1 then
        assert(m.mission.phase=='engage' and s.campaign.x==s.yard.x+25)
        assert(#s.campaign.contacts==0 and not s.rivals[m.mission.owner].visible,
            'fog must not persist a mobile alias as a live contact')
    elseif step==2 then
        assert(m.mission.phase=='withdraw' and not a.attack)
    elseif step==3 then
        assert(s.campaign.x==s.yard.x+15 and m.mission.phase=='engage')
        assert(not s.rivals[api.players()[2].name].anchor, 'defeated rival must not retain a base')
    elseif step==4 then
        assert(not m.mission and not s.campaign, 'stalled offensive must expire')
    elseif step==5 then
        assert(m.mission and m.mission.phase=='engage', 'retry after cooldown')
    end
end
"""


def scenario(offset, names):
    home, weak, guarded = names
    def player(name, defeated=False, own=False):
        return dict(name=name, country='Americans', human=True, defeated=defeated, own=own)

    def entity(id, type, x, owner=None, category='building'):
        return dict(id=f'{offset}-{id}', type=type, x=50+x+offset, y=62+offset,
                    health=100, owner=owner, category=category)

    base = entity('home', 'GACNST', 0)
    near = entity('guarded', 'NACNST', 15, guarded)
    far = entity('weak', 'YACNST', 25, weak)
    guards = [entity(f'guard-{i}', 'HTNK', 5, guarded, 'vehicle') for i in range(8)]
    return {'steps': [
        dict(frame=6000, rally=[base['x']+4, base['y']], buildings=[base],
             players=[player(home, own=True), player(weak), player(guarded)], enemies=[near, far, *guards]),
        dict(frame=6300, enemies=[near]),
        dict(frame=6600, enemies=[near, dict(far, id=f'{offset}-reappeared')]),
        dict(frame=7100, players=[player(home, own=True), player(weak, defeated=True), player(guarded)], enemies=[near]),
        dict(frame=10900),
        dict(frame=12100),
    ]}


def main():
    with tempfile.TemporaryDirectory(prefix='iron-mission-') as directory:
        path = Path(directory)
        bot = path / 'policy'
        shutil.copytree(ROOT / 'sparring/iron', bot)
        (bot / 'main.lua').write_text(POLICY, encoding='utf-8')
        for offset, names in [(0, ('self', 'weak', 'guarded')), (93, ('A', 'Z', 'B'))]:
            fixture = path / 'fixture.json'
            fixture.write_text(json.dumps(scenario(offset, names)), encoding='utf-8')
            subprocess.run([sys.executable, 'tools/mock-lua.py', str(bot), str(fixture), '--stats'],
                           cwd=ROOT, check=True)


if __name__ == '__main__':
    main()
