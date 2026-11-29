"""Drive lib.squad + tac reasoning directly in Python via lupa, replicating
mock scenario state, to see exactly why units do/don't get assigned."""
import sys
from lupa import LuaRuntime

lua = LuaRuntime(unpack_returned_tuples=True)

# minimal package shim for require("lib.x")
loader = lua.eval("""
function()
    package = package or {}
    package.loaded = package.loaded or {}
    package.preload = package.preload or {}
end
""")
try:
    loader()
except Exception:
    pass

lua.execute("""
package = {
    loaded = {},
    preload = {},
}
function require(name)
    if package.loaded[name] then return package.loaded[name] end
    local f = package.preload[name]
    if not f then error("module not found: " .. name) end
    local v = f()
    package.loaded[name] = v
    return v
end
""")

import pathlib
root = pathlib.Path("bots/iron")
for path in sorted(root.rglob("*.lua")):
    rel = path.relative_to(root).as_posix()
    mod = rel[:-4].replace("/", ".")
    if mod.endswith(".init"):
        mod = mod[:-5]
    if rel == "main.lua":
        continue
    src = path.read_text(encoding="utf-8")
    lua.execute(f"package.preload[{mod!r}] = function()\n" + src + "\nend")

sq = lua.eval("require('lib.squad')")
K = lua.eval("require('lib.knowledge')")
util = lua.eval("require('lib.util')")

# ---- replicate step-2 state of iron-siteguard-escort.json ----
def unit(uid, t, cat, x, y, hp=100):
    return {"id": uid, "type": t, "category": cat, "x": x, "y": y, "health": hp}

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

# emulate state.fold essentials
s = lua.table()
s.frame = 6060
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
s.engineers = lua.table()
s.medics = lua.table()
s.patrolReserved = lua.table()
s.unloads = lua.table()
s.boards = lua.table()
s.repairs = lua.table()
s.captures = lua.table()
s.carriers = lua.table()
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
    mem.units[u["id"]] = lua.table(x=u["x"], y=u["y"], hp=100, moved=0, born=0, hit=-1000, sent=-1000, side=1, visits=lua.table())
mem.sites = lua.table()
key = 68 * 512 + 44
mem.sites[key] = lua.table(x=68, y=44, type="CAOILD", key=key, owner="own", seen=6060)
mem.scan = 6000
mem.ore = lua.table()
mem.oreMap = lua.table()
mem.waves = lua.table()
mem.tanksBuilt = 3
mem.tankHighWater = 1
mem.firstWave = True

plan = lua.table(
    goal=lua.table(x=20, y=20), stage=lua.table(x=36, y=60),
    committed=False,
)

squads = sq.assign(s, mem, plan)
print("squads:")
for name, grp in pairs(squads) if False else []:
    pass
# python-side iteration
for k in squads:
    grp = squads[k]
    ids = [grp.ids[i] for i in grp.ids] if hasattr(grp.ids, '__iter__') else []
    anchor = grp.anchor
    tgt = grp.target
    tname = tgt and (tgt.get("type") if hasattr(tgt, "get") else getattr(tgt, "type", None))
    print(f"  {k}: stance={grp.stance} ids={ids} anchor={anchor and (anchor.x, anchor.y)} target={tname}")

# emulate main.lua squad mapping for mtnk and dump unitIntent decision factors
tac = lua.eval("require('tac')")
memUnits = mem.units
unitSquad = lua.table()
for k in squads:
    grp = squads[k]
    try:
        ln = len(grp.ids)
    except Exception:
        ln = 0
    for i in range(1, ln + 1):
        unitSquad[grp.ids[i]] = lua.table(squad=grp, stance=grp.stance)

s.mem = mem
print("mtnk squad info:", unitSquad["mtnk"] and unitSquad["mtnk"].stance)
print("ggi2 squad info:", unitSquad["ggi2"] and unitSquad["ggi2"].stance)
print("ggi1 squad info:", unitSquad["ggi1"] and unitSquad["ggi1"].stance)
print("ggi3 squad info:", unitSquad["ggi3"] and unitSquad["ggi3"].stance)
