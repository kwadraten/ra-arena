"""Full-fidelity squad+intent debug replicating the mock scenario's step 1."""
import pathlib
from lupa import LuaRuntime

lua = LuaRuntime(unpack_returned_tuples=True)
lua.execute("""
package = { loaded = {}, preload = {} }
function require(name)
    if package.loaded[name] then return package.loaded[name] end
    local f = package.preload[name]
    if not f then error('module not found: ' .. name) end
    local v = f()
    package.loaded[name] = v
    return v
end
""")
root = pathlib.Path('bots/iron')
for path in sorted(root.rglob('*.lua')):
    rel = path.relative_to(root).as_posix()
    mod = rel[:-4].replace('/', '.')
    if mod.endswith('.init'):
        mod = mod[:-5]
    if rel == 'main.lua':
        continue
    src = path.read_text(encoding='utf-8')
    lua.execute('package.preload[' + repr(mod) + '] = function()\n' + src + '\nend')

sq = lua.eval("require('lib.squad')")
K = lua.eval("require('lib.knowledge')")

def unit(uid, t, cat, x, y, hp=100):
    return {"id": uid, "type": t, "category": cat, "x": x, "y": y, "health": hp}

# step 1 state of the scenario
units = [
    unit("ggi1", "GGI", "infantry", 43, 70),
    unit("ggi2", "GGI", "infantry", 44, 71),
    unit("ggi3", "GGI", "infantry", 52, 62),
    unit("mtnk", "MTNK", "vehicle", 38, 64),
]
enemies = [unit("tnkd", "TNKD", "vehicle", 66, 46)]
buildings = [
    unit("yard", "GACNST", "building", 40, 70),
    unit("pow", "GAPOWR", "building", 38, 72),
    unit("ref", "GAREFN", "building", 44, 74),
    unit("oil", "CAOILD", "building", 68, 44),
]

s = lua.table()
s.frame = 6150
s.units = lua.table_from(units)
s.buildings = lua.table_from(buildings)
s.contacts = lua.table_from(enemies)
s.cash = lua.table(credits=3000, powerOutput=400, powerDrain=100)
s.own = lua.table()
s.count = lua.table()
for u in units + buildings:
    s.own[u["id"]] = lua.table_from(u)
    s.count[u["type"]] = (s.count[u["type"]] or 0) + 1
s.tanks = lua.table_from([u for u in units if u["type"] == "MTNK"])
s.cannons = lua.table()
for k in ("engineers","medics","patrolReserved","unloads","boards","repairs","captures","carriers"):
    setattr(s, k, lua.table())
s.threatMix = lua.table(inf=0, arm=1, air=0, bld=0)
s.air = 0
s.foot = 0
s.vehicles = 1
s.rally = lua.table(x=20, y=20)
s.center = lua.table(x=38, y=64)

mem = lua.table()
mem.faction = K.factions.allied
mem.home = lua.table(x=40, y=70)
mem.units = lua.table()
for u in units:
    mem.units[u["id"]] = lua.table(x=u["x"], y=u["y"], hp=100, moved=6150, born=0, hit=-1000, sent=-1000, side=1, visits=lua.table())
mem.sites = lua.table()
key = 68 * 512 + 44
mem.sites[key] = lua.table(x=68, y=44, type="CAOILD", key=key, owner="own", seen=6150)
mem.scan = 6000
mem.ore = lua.table()
mem.oreMap = lua.table()
mem.waves = lua.table()
mem.tanksBuilt = 3
mem.tankHighWater = 1
mem.firstWave = True

plan = lua.table(goal=lua.table(x=20, y=20), stage=lua.table(x=36, y=60), committed=False)

squads = sq.assign(s, mem, plan)
for k in squads:
    grp = squads[k]
    ids = []
    try:
        for i in range(1, len(grp.ids) + 1):
            ids.append(grp.ids[i])
    except Exception as e:
        ids = ["err"]
    tgt = grp.target
    tt = tgt and (tgt.get("type") if hasattr(tgt, "get") else getattr(tgt, "type", None))
    print(f"{k}: stance={grp.stance} ids={ids} anchor={grp.anchor and (grp.anchor.x, grp.anchor.y)} tgt={tt}")

# direct instrumentation: recompute what the post scan should see
lua.execute("""
local util = require('lib.util')
local K = require('lib.knowledge')
""")
probe = lua.eval("""
function(s, mem)
    local util = require('lib.util')
    local K = require('lib.knowledge')
    local out = {}
    for key, p in pairs(mem.sites) do
        if p.owner == 'own' then
            local dHome = util.dist(p.x, p.y, mem.home.x, mem.home.y)
            local near, power = 0, 0
            for _, e in ipairs(s.contacts) do
                if e.category ~= 'building' then
                    local d = util.dist(e.x, e.y, p.x, p.y)
                    if d <= 15 then near = near + 1 end
                end
            end
            out[#out+1] = string.format('site owner=%s dHome=%.1f near=%d ban=%s', p.owner, dHome, near, tostring(p.guardBan))
        end
    end
    return table.concat(out, '; ')
end
""")
print("post probe:", probe(s, mem))

idleprobe = lua.eval("""
function(s, mem)
    local out = {}
    for _, u in ipairs(s.units) do
        local h = mem.units[u.id]
        out[#out+1] = u.id .. ':' .. (h and h.scoutFrame and 'scout' or 'free')
    end
    return table.concat(out, ' ')
end
""")
print("units:", idleprobe(s, mem))
