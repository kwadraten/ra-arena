-- packed by tools/pack-bot.py; do not edit (edit sources in bots/iron)
local __modules, __cache = {}, {}
local function require(name)
  local v = __cache[name]
  if v ~= nil then return v end
  local f = __modules[name] or error('module not found: ' .. name)
  __cache[name] = true
  v = f()
  if v == nil then v = true end
  __cache[name] = v
  return v
end

__modules["lib.knowledge"] = function()
local K = {}
K.transport = {
FV={seats=1,travel=.42,repairGunner=true,buy=600}, HTK={seats=5,travel=.52,buy=500},
BFRT={seats=5,travel=.95}, SHAD={seats=5,travel=.38,flies=true}, HIND={seats=10,travel=.38,flies=true},
LCRF={seats=12,travel=.72}, SAPC={seats=12,travel=.72}, YHVR={seats=12,travel=.72},
BUS={seats=5,travel=.55}, DDBX={seats=5,travel=.55}, PROPA={seats=5,travel=.55},
}
K.unknownTransport={travel=.75}
K.engineers={ENGINEER=true,SENGINEER=true,YENGINEER=true}
K.siteValue={CAOILD=42,CAAIRP=50}
K.captureValue={conyard=58,production=44,refinery=35,tech=38,power=20,radar=25,repair=22,economy=32}
local classes={infantry='inf',vehicle='arm',naval='arm',building='bld',aircraft='air'}
local flying={JUMPJET=true,COSMO=true,DISK=true,ZEP=true,SCHP=true,SHAD=true}
function K.targetClass(e) return flying[e.type] and 'air' or classes[e.category] or 'arm' end
function K.effect(info,e) return info.vs[K.targetClass(e)] or 0 end
K.gunnerModes={
[2]={range=6,vs={inf=2,arm=1,bld=1}}, [3]={range=7,vs={inf=2,arm=1,bld=1}}, [4]={range=7,vs={inf=2}},
[5]={range=14,vs={inf=2}}, [6]={range=6,vs={inf=2,arm=2,bld=1}},
[7]={range=1,blast=true,vs={inf=2,arm=2,bld=2}},
[8]={range=1,vs={inf=2}}, [9]={range=7,vs={inf=2,arm=1}}, [10]={range=6,vs={inf=1,arm=2,bld=2}},
[11]={range=1.5,blast=true,vs={inf=2,arm=2,bld=2}},
[12]={range=12,vs={inf=2,arm=2,bld=2}}, [13]={range=6.5,vs={inf=2,arm=1,bld=1}}, [14]={range=12,vs={inf=2}},
[15]={range=1,vs={inf=2}}, [16]={range=8,vs={arm=2,air=2,bld=1}},
}
K.gunnerMode={E1=2,E2=2,SPY=2,FLAKT=3,GHOST=4,TANY=4,BORIS=4,PTROOP=4,CCOMAND=4,
CLNT=4,ARND=4,STLN=4,SNIPE=5,SHK=6,IVAN=7,CIVAN=7,YURI=8,DESO=9,CLEG=10,TERROR=11,
COW=12,ALL=12,POLARB=12,JOSH=12,CAML=12,PRES=12,INIT=13,VIRUS=14,YURIPR=15,GGI=16}
K.mixedTech={
{yard='NACNST',product='IVAN',needs={'NAHAND','NARADR','NAREFN'},mode=7},
{yard='YACNST',product='VIRUS',needs={'YABRCK','NAPSIS'},mode=14},
{yard='GACNST',product='FV',needs={'GAWEAP','GAPILE','GAREFN'}},
}
function K.patientScore(u,distance)
local info=K.units[u.type]
local missing=100-(u.health or 100)
return missing*(0.8+math.min((info and info.cost or 800)/2000,0.9))-distance*1.6
end
local function u(role, cost, spec)
spec = spec or {}
spec.role = role
spec.cost = cost
spec.vs = spec.vs or { inf = 1, arm = 1, bld = 1, air = 0 }
spec.crushable = spec.crushable ~= false  -- infantry default crushable
return spec
end
local function inf(role, cost, spec)
spec = u(role, cost, spec)
spec.infantry = true
return spec
end
local function veh(role, cost, spec)
spec = u(role, cost, spec)
spec.crushable = false
spec.infantry = false
return spec
end
K.units = {
ADOG     = inf("flanker", 200, { crushable = false, vs = { inf = 2, arm = 0, bld = 0, air = 0 }, range = 1, speed = "fast" }),
E1       = inf("brawler", 200, { vs = { inf = 1, arm = 0, bld = 1, air = 0 }, range = 4, speed = "med" }),
GGI      = inf("brawler", 400, { vs = { inf = 1, arm = 2, bld = 1, air = 2 }, range = 8, speed = "slow" }), -- deployed missile
ENGINEER = inf("agent", 500, { vs = { inf = 0, arm = 0, bld = 0, air = 0 }, range = 0, speed = "med" }),
SNIPE    = inf("artillery", 600, { vs = { inf = 2, arm = 0, bld = 0, air = 0 }, range = 14, speed = "slow" }), -- Britain
SPY      = inf("spy", 1000, { vs = { inf = 0, arm = 0, bld = 0, air = 0 }, range = 0, speed = "med" }),
JUMPJET  = inf("aircraft", 600, { vs = { inf = 2, arm = 1, bld = 1, air = 1 }, range = 5, speed = "fast" }),
CLEG     = inf("special", 1500, { crushable = false, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 5, speed = "fast" }),
TANY     = inf("special", 1500, { crushable = false, vs = { inf = 2, arm = 0, bld = 2, air = 0 }, range = 6, speed = "med" }),
GHOST    = inf("special", 1000, { crushable = false, vs = { inf = 2, arm = 0, bld = 2, air = 0 }, range = 5, speed = "med" }),  -- navy seal (YR id)
DOG      = inf("flanker", 200, { crushable = false, vs = { inf = 2, arm = 0, bld = 0, air = 0 }, range = 1, speed = "fast" }),
E2       = inf("brawler", 100, { vs = { inf = 1, arm = 0, bld = 1, air = 0 }, range = 4, speed = "med" }),
FLAKT    = inf("aa", 300, { vs = { inf = 1, arm = 0, bld = 0, air = 1 }, range = 5, speed = "med" }),
TERROR   = inf("special", 200, { vs = { inf = 2, arm = 1, bld = 0, air = 0 }, range = 1, speed = "fast" }),  -- Cuba terrorist
DESO     = inf("special", 600, { crushable = false, vs = { inf = 2, arm = 1, bld = 0, air = 0 }, range = 6, speed = "med" }),  -- Iraq
IVAN     = inf("special", 600, { vs = { inf = 1, arm = 1, bld = 1, air = 0 }, range = 1, speed = "med" }),   -- crazy ivan
SHK      = inf("special", 500, { crushable = false, vs = { inf = 1, arm = 2, bld = 0, air = 0 }, range = 5, speed = "med" }),  -- shock trooper
BORIS    = inf("special", 1500, { crushable = false, vs = { inf = 2, arm = 1, bld = 2, air = 0 }, range = 7, speed = "med" }),
INIT     = inf("brawler", 200, { vs = { inf = 1, arm = 0, bld = 1, air = 0 }, range = 5, speed = "med" }),
BRUTE    = inf("flanker", 500, { crushable = false, vs = { inf = 1, arm = 1, bld = 0, air = 0 }, range = 1, speed = "fast" }),
VIRUS    = inf("artillery", 700, { vs = { inf = 2, arm = 0, bld = 0, air = 0 }, range = 11, speed = "slow" }),
YURI     = inf("special", 800, { crushable = false, vs = { inf = 2, arm = 1, bld = 0, air = 0 }, range = 7, speed = "med" }),   -- yuri clone
YURIPR   = inf("special", 1500, { crushable = false, vs = { inf = 2, arm = 2, bld = 2, air = 0 }, range = 7, speed = "med" }),  -- yuri prime
SLAV     = inf("economy", 10, { vs = { inf = 0, arm = 0, bld = 0, air = 0 }, range = 1, speed = "slow" }),    -- slave miner worker
AMCV     = veh("mcv", 3000, { speed = "slow" }),
CMIN     = veh("miner", 1400, { crusher = true, vs={inf=0,arm=0,bld=0,air=0}, range=0, armorClass = "medium", speed = "med" }), -- unarmed; only a contact/crush threat
FV       = veh("aa", 600, { vs = { inf = 1, arm = 0, bld = 0, air = 2 }, range = 6, moveFire = true, speed = "fast" }),
MTNK     = veh("brawler", 700, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 5, speed = "med" }),   -- grizzly
MGTK     = veh("brawler", 1000, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 7, speed = "med" }),  -- mirage
SREF     = veh("artillery", 1200, { vs = { inf = 1, arm = 1, bld = 2, air = 0 }, range = 10, speed = "slow" }),              -- prism tank
BFRT     = veh("brawler", 2000, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 5, moveFire = true, speed = "slow" }), -- battle fortress
TNKD     = veh("brawler", 900, { crusher = true, vs = { inf = 1, arm = 2, bld = 0, air = 0 }, range = 5, speed = "slow" }),  -- Germany tank destroyer
SMCV     = veh("mcv", 3000, { speed = "slow" }),
HARV     = veh("miner", 1400, { crusher = true, vs = { inf = 1, arm = 1, bld = 0, air = 0 }, range = 5.5, speed = "slow" }), -- war miner, armed
HTK      = veh("aa", 500, { crusher = true, vs = { inf = 1, arm = 0, bld = 0, air = 2 }, range = 5, moveFire = true, speed = "fast" }),
HTNK     = veh("brawler", 900, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 5.75, speed = "med" }), -- rhino
TTNK     = veh("brawler", 1200, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 4, speed = "med" }),   -- Russia tesla tank
DRON     = veh("flanker", 500, { vs = { inf = 0, arm = 2, bld = 0, air = 0 }, range = 2, speed = "fast" }),   -- terror drone, uncrushable
V3       = veh("artillery", 800, { vs = { inf = 0, arm = 1, bld = 2, air = 0 }, range = 18, speed = "slow" }),
APOC     = veh("brawler", 1750, { crusher = true, vs = { inf = 1, arm = 2, bld = 2, air = 1 }, range = 5.75, speed = "slow" }),
DTRUCK   = veh("special", 1500, { vs = { inf = 1, arm = 1, bld = 2, air = 0 }, range = 1, speed = "med" }),   -- Libya demo truck
PCV      = veh("mcv", 3000, { speed = "slow" }),           -- yuri MCV (retail id!)
SMIN     = veh("miner", 1750, { crusher = true, vs = { inf = 1, arm = 1, bld = 0, air = 0 }, range = 5.5, speed = "slow" }), -- slave miner
LTNK     = veh("brawler", 700, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 5, speed = "med" }),   -- lasher
YTNK     = veh("aa", 600, { vs = { inf = 2, arm = 1, bld = 0, air = 2 }, range = 6, moveFire = true, speed = "med" }),       -- gattling tank
TELE     = veh("artillery", 1000, { vs = { inf = 0, arm = 1, bld = 2, air = 0 }, range = 12, speed = "slow" }),              -- magnetron
MIND     = veh("special", 1750, { crusher = true, vs = { inf = 2, arm = 2, bld = 0, air = 0 }, range = 6, speed = "slow" }), -- mastermind
CAOS     = veh("flanker", 1000, { vs = { inf = 1, arm = 1, bld = 0, air = 0 }, range = 3, speed = "fast" }),  -- chaos drone
ORCA     = veh("aircraft", 1200, { vs = { inf = 0, arm = 2, bld = 1, air = 0 }, range = 6, speed = "fast" }),  -- harrier
BEAG     = veh("aircraft", 1200, { vs = { inf = 0, arm = 2, bld = 1, air = 0 }, range = 6, speed = "fast" }),  -- black eagle, Korea
SHAD     = veh("transport", 1000, { vs = { inf = 1, arm = 0, bld = 0, air = 0 }, range = 6, speed = "fast" }), -- nighthawk
SCHP     = veh("artillery", 1100, { vs = { inf = 1, arm = 1, bld = 1, air = 0 }, range = 6, speed = "fast" }), -- siege chopper
ZEP      = veh("aircraft", 2000, { vs = { inf = 1, arm = 1, bld = 2, air = 0 }, range = 1.5, speed = "slow" }), -- kirov
DISK     = veh("aircraft", 1750, { vs = { inf = 1, arm = 1, bld = 1, air = 0 }, range = 7, speed = "fast" }),  -- floating disc
}
local function b(cost, power, kind, armor, spec)
spec = spec or {}
spec.cost = cost
spec.power = power
spec.kind = kind
spec.armor = armor or 2
return spec
end
K.bldgs = {
GACNST = b(3000, 0, "conyard", 3),
GAPOWR = b(800, 200, "power", 1),
GAREFN = b(2000, -50, "refinery", 2),
GAPILE = b(500, -10, "production", 1),
GAWEAP = b(2000, -25, "production", 2),
GAAIRC = b(1000, -50, "radar", 1),
GATECH = b(2000, -100, "tech", 1),
GADEPT = b(800, -25, "repair", 2),
GAOREP = b(2500, -200, "economy", 2),
GAPILL = b(500, 0, "defense", 1, { powered = false, vs = { inf = 2 } }),
ATESLA = b(1500, -75, "defense", 2, { powered = true, vs = { arm = 2 }, range = 8 }),   -- prism tower
GTGCAN = b(2000, -100, "defense", 2, { powered = true, vs = { arm = 2, bld = 2 }, range = 15 }),  -- grand cannon, France
NASAM  = b(1000, -50, "defense", 1, { powered = true, vs = { air = 2 }, range = 12 }),  -- patriot missiles (allied AA; retail id!)
GAGAP  = b(1500, -100, "support", 1),
GAROBO = b(600, -100, "support", 1, { powered = true }),   -- robot control center
AMRADR = b(1000, -50, "radar", 1),                          -- airforce command (Korea replaces GAAIRC? both exist)
NACNST = b(3000, 0, "conyard", 3),
NAPOWR = b(600, 150, "power", 1),
NANRCT = b(2000, 2000, "power", 2),
NAREFN = b(2000, -50, "refinery", 2),
NAHAND = b(500, -10, "production", 1),
NAWEAP = b(2000, -25, "production", 2),
NARADR = b(1000, -50, "radar", 1, { powered = true }),
NATECH = b(2000, -100, "tech", 1),
NADEPT = b(800, -20, "repair", 2),
NAINDP = b(2500, -100, "economy", 2),
NALASR = b(500, 0, "defense", 1, { powered = false, vs = { inf = 1, arm = 1 }, range = 5.5 }),  -- sentry gun
NAFLAK = b(1000, -50, "defense", 1, { powered = true, vs = { air = 2 }, range = 12 }),          -- flak cannon
TESLA  = b(1500, -75, "defense", 2, { powered = true, vs = { inf = 2, arm = 2 }, range = 7 }),  -- tesla coil
NABNKR = b(500, 0, "defense", 2, { powered = false }),    -- battle bunker (garrison)
YACNST = b(3000, 0, "conyard", 3),
YAPOWR = b(600, 150, "power", 1),
YAREFN = b(1750, 0, "refinery", 2),                       -- slave miner structure form
YABRCK = b(500, -10, "production", 1),
YAWEAP = b(2000, -25, "production", 2),
NAPSIS = b(1000, -50, "radar", 1, { powered = true }),    -- psychic radar/sensor
YATECH = b(2000, -100, "tech", 1),
YADEPT = b(800, -25, "repair", 2),
YAGRND = b(600, -50, "economy", 2),                       -- grinder; also yuri MCV prereq
YAGGUN = b(1000, -50, "defense", 1, { powered = true, vs = { inf = 2, air = 2 }, range = 6 }),  -- gattling cannon
YAPSYT = b(1500, -100, "defense", 2, { powered = true, vs = { inf = 2, arm = 2 }, range = 7 }), -- psychic tower
NATBNK = b(400, 0, "defense", 2, { powered = false }),    -- tank bunker (yuri)
}
K.killValue = {
GAWEAP = 30, NAWEAP = 30, YAWEAP = 30,   -- vehicle production + MCV prereq
GADEPT = 22, NADEPT = 22, YADEPT = 22,   -- MCV prereq + free repair
GAREFN = 20, NAREFN = 20, YAREFN = 20,   -- economy
GACNST = 26, NACNST = 26, YACNST = 26,   -- expansion/rebuild
GATECH = 18, NATECH = 18, YATECH = 18,   -- high-tech prereq
GAPILE = 12, NAHAND = 12, YABRCK = 12,
GAAIRC = 10, NARADR = 10, NAPSIS = 10,   -- radar offline
GAPOWR = 12, NAPOWR = 10, NANRCT = 22, YAPOWR = 10, -- power plants (conditional, see ops)
GAOREP = 14, NAINDP = 14, YAGRND = 10,
GTGCAN = 24, TESLA = 14, ATESLA = 14, YAPSYT = 14,  -- powered defenses: direct removal
GAPILL = 8, NALASR = 8, YAGGUN = 10, NASAM = 6, NAFLAK = 6,
}
K.factions = {
allied = {
yard = "GACNST", mcv = "AMCV", power = "GAPOWR", refinery = "GAREFN",
barracks = "GAPILE", factory = "GAWEAP", radar = "GAAIRC", tech = "GATECH",
depot = "GADEPT", miner = "CMIN", tank = "MTNK", dog = "ADOG",
rifle = "E1", aaVeh = "FV", aaInf = "GGI", flak = "FV",
artillery = "SREF", heavyTank = "BFRT", techArmor = "MGTK", cannon = "GTGCAN",
air = "ORCA", engineer = "ENGINEER",
baseAA = "NASAM", baseDefense = "GAPILL", powerDefense = "ATESLA",
buildOrder = { "GAPOWR", "GAREFN", "GAPILE", "GAWEAP", "GAREFN", "GAAIRC", "GATECH", "GADEPT" },
},
soviet = {
yard = "NACNST", mcv = "SMCV", power = "NAPOWR", refinery = "NAREFN",
barracks = "NAHAND", factory = "NAWEAP", radar = "NARADR", tech = "NATECH",
depot = "NADEPT", miner = "HARV", tank = "HTNK", dog = "DOG",
rifle = "E2", aaVeh = "HTK", aaInf = "FLAKT", flak = "HTK",
artillery = "V3", heavyTank = "APOC", engineer = "SENGINEER",
baseAA = "NAFLAK", baseDefense = "NALASR", powerDefense = "TESLA",
buildOrder = { "NAPOWR", "NAREFN", "NAHAND", "NAWEAP", "NAREFN", "NARADR", "NATECH", "NADEPT" },
},
yuri = {
yard = "YACNST", mcv = "PCV", power = "YAPOWR", refinery = "YAREFN",
barracks = "YABRCK", factory = "YAWEAP", radar = "NAPSIS", tech = "YATECH",
depot = "YAGRND", miner = "SMIN", tank = "LTNK", dog = "BRUTE",
rifle = "INIT", aaVeh = "YTNK", aaInf = nil, flak = "YTNK",
artillery = "TELE", heavyTank = "MIND", engineer = "YENGINEER",
baseAA = "YAGGUN", baseDefense = "YAGGUN", powerDefense = "YAPSYT",
buildOrder = { "YAPOWR", "YAREFN", "YABRCK", "YAWEAP", "YAREFN", "NAPSIS", "YATECH", "YAGRND" },
},
}
K.countryByUnique = {
GTGCAN = "france", SNIPE = "britain", TNKD = "germany", BEAG = "korea",
TTNK = "russia", DESO = "iraq", TERROR = "cuba", DTRUCK = "libya",
}
function K.unitInfo(type)
if not type then return nil end
local info = K.units[type]
if info then return info end
return nil
end
function K.roleOf(type, category)
local info = K.unitInfo(type)
if info then return info.role end
if category == "infantry" then return "brawler" end
if category == "aircraft" then return "aircraft" end
if category == "vehicle" then return "brawler" end
return "brawler"
end
return K
end

__modules["lib.macro"] = function()
local util = require("lib.util")
local K = require("lib.knowledge")
local macro = {}
local function scanOre(s, api, mem)
if s.frame - mem.scan < 100 then return end
mem.scan = s.frame
local home = mem.home
if not home then return end
mem.oreMap = mem.oreMap or {}
for _, p in ipairs(s.terrain) do
if util.dist2(home.x,home.y,p.x,p.y) <= 40*40 then
local key = util.cell(p.x,p.y)
mem.oreMap[key] = p.kind == 5 and p or nil
end
end
for _, a in ipairs(api.actions("harvest")) do
if a.x and util.between(a,home) <= 40 then mem.oreMap[util.cell(a.x,a.y)] = a end
end
local bins = {}
for _, p in pairs(mem.oreMap) do
local k = util.cell(math.floor(p.x/8),math.floor(p.y/8))
local b = bins[k] or {x=0,y=0,n=0}
b.x,b.y,b.n = b.x+p.x,b.y+p.y,b.n+1
bins[k] = b
end
mem.ore = {}
local near, bestExpansion = math.huge, -math.huge
mem.oreCentroid,mem.expansionOre = nil,nil
for _, b in pairs(bins) do
b.x,b.y = b.x/b.n,b.y/b.n
mem.ore[#mem.ore + 1] = b
local d = util.between(home,b)
local cost = d - math.min(b.n,16)*0.25
if cost < near then near,mem.oreCentroid = cost,b end
local route = 40
for _, ref in ipairs(s.buildings) do
if ref.type == mem.faction.refinery then route = math.min(route,util.between(ref,b)) end
end
local value = math.min(route,24) - d*0.55 + math.min(b.n,24)*0.35
if route >= 9 and value > bestExpansion then bestExpansion,mem.expansionOre = value,b end
end
end
local function chooseGoal(s, mem, fam, ops)
local home = mem.home
local dx, dy = util.direction(s.rally.x - home.x, s.rally.y - home.y)
local focus, fv
for _, e in ipairs(s.contacts) do
if e.category == "building" then
local info = K.bldgs[e.type]
if info and (info.kind ~= "other") then
local v = (K.killValue[e.type] or 8) - util.between(e, s.center or s.rally) * 0.55
if not fv or v > fv then focus, fv = e, v end
end
end
end
for _, e in ipairs(s.contacts) do
local einfo = K.units[e.type]
if einfo and einfo.role == "miner" then
mem.enemyOre = { x = e.x, y = e.y, frame = s.frame }
end
end
if not focus and not mem.enemy then
for _, rec in pairs(mem.enemyBldgs) do
local v = (K.killValue[rec.type] or 8) - util.between(rec,s.center or s.rally)*0.55
if not fv or v > fv then focus,fv = rec,v end
end
end
if focus then mem.enemy = { x = focus.x, y = focus.y, frame = focus.frame or s.frame } end
if mem.enemyOre and s.frame - mem.enemyOre.frame < 500 and not focus then
return mem.enemyOre, util.direction(mem.enemyOre.x - home.x, mem.enemyOre.y - home.y)
end
local goal = mem.enemy
if not goal then
local span = math.max(11, util.between(home, s.rally))
local offset = s.frame > 4600 and (math.floor((s.frame - 4600) / 480) % 3 - 1) * 12 or 0
goal = { x = s.rally.x + dx * span - dy * offset, y = s.rally.y + dy * span + dx * offset }
end
return goal, util.direction(goal.x - home.x, goal.y - home.y)
end
function macro.plan(s, api, mem, fam)
if not mem.home then
if s.yard then mem.home = { x = s.yard.x + 1, y = s.yard.y + 1 }
elseif s.mcv then mem.home = s.mcv end
end
local home = mem.home
if not home then return nil end
if s.yard and not mem.settled then
if util.between(home,s.yard)>3 then mem.home={x=s.yard.x+1,y=s.yard.y+1} end
mem.settled=true
end
scanOre(s, api, mem)
local goal, dx, dy = chooseGoal(s, mem, fam)
local cash = s.cash.credits
local function have(t) return s.count[t] or 0 end
local types = fam
if mem.radarOffered and mem.radarOffered ~= fam.radar then
types = setmetatable({ radar = mem.radarOffered }, { __index = fam })
end
local bootstrap = not s.yard or have(types.factory) == 0
local approach=util.between(home,s.rally)*2
for _,b in pairs(mem.enemyBldgs) do
local bi=K.bldgs[b.type]
if bi and (bi.kind=='production' or bi.kind=='conyard') then approach=math.min(approach,util.between(home,b)) end
end
local airOpening = fam == K.factions.allied and approach >= 56
and have(types.refinery)>0 and have(types.barracks)>0
local front = s.center
local cannon
for _, b in ipairs(s.cannons) do
if not cannon or util.between(b, goal) < util.between(cannon, goal) then cannon = b end
end
local position = front or s.rally
local emplacement = { x = position.x - dx * 2, y = position.y - dy * 2 }
if cannon and util.between(cannon, goal) > 12 then
emplacement = { x = cannon.x + dx * 6, y = cannon.y + dy * 6 }
end
local plan = {}
if s.gunBuy then plan[s.gunBuy]={112,s.gunCost+650} end
local surplus = s.cash.powerOutput - s.cash.powerDrain
mem.tanksBuilt = mem.tanksBuilt or 0
local aliveNow = #s.tanks
if aliveNow > (mem.tankHighWater or 0) then
mem.tanksBuilt = mem.tanksBuilt + (aliveNow - (mem.tankHighWater or 0))
end
mem.tankHighWater = math.max(mem.tankHighWater or 0, aliveNow)
if mem.tanksBuilt >= 2 or (mem.tankProduceOrders or 0) >= 3 then mem.firstWave = true end
local savingFor, savingGoal = nil, 0
local function saveFor(type, cost)
if not savingFor and type and have(type) == 0 and (s.queued[type] or 0) == 0 then
savingFor, savingGoal = type, cost
end
end
if have(types.power) == 0 or surplus < 0 then plan[types.power] = { 135, 400 } end
if have(types.refinery) == 0 then plan[types.refinery] = { 133, 950 } end
if have(types.barracks) == 0 then plan[types.barracks] = { 129, 400 } end
if have(types.factory) == 0 then plan[types.factory] = { 131, 1200 } end
if have(types.power) == 0 then
saveFor(types.power, 800)
plan[types.power] = { 122, 800 }
end
if have(types.power) > 0 then
if have(types.refinery) == 0 then
saveFor(types.refinery, 2000)
plan[types.refinery] = { 121, 2000 }
end
if have(types.factory) == 0 and have(types.refinery) > 0 then
saveFor(types.factory, 2000)
plan[types.factory] = { 120, 2000 }
end
if have(types.barracks) == 0 and have(types.refinery) > 0 then
plan[types.barracks] = { 110, 500 }
end
end
if have(types.factory) > 0 and have(types.miner) == 0 then plan[types.miner] = { 111, 650 } end
local minerCount = have(types.miner) + (fam == K.factions.yuri and have(types.refinery) or 0)
local vehStarvedEarly = false
for _, p in ipairs(s.production) do
if p.category == "vehicle" and p.state == "paused" then
vehStarvedEarly = true
break
end
end
if mem.recovering then
if minerCount >= (mem.recoveryTarget or 99) then mem.recovering = nil end
if mem.recoverySince and s.frame - mem.recoverySince > 3500 then
mem.recovering = nil
mem.recoveryCooldown = s.frame + 2000
end
end
if not mem.recovering and have(types.factory) > 0
and not (mem.recoveryCooldown and s.frame < mem.recoveryCooldown) then
if vehStarvedEarly and minerCount < 4 then
mem.recovering = true
mem.recoverySince = s.frame
mem.recoveryTarget = minerCount + 1
elseif minerCount < 2 and cash < 1400 then
mem.recovering = true
mem.recoverySince = s.frame
mem.recoveryTarget = math.max(2, minerCount + 1)
end
end
local recovering = mem.recovering and have(types.factory) > 0
local enemyArmorSpecEarly = 0
for _, e in ipairs(s.contacts) do
if e.type == "TNKD" or e.type == "TTNK" then enemyArmorSpecEarly = enemyArmorSpecEarly + 1 end
end
mem.armorSpecHigh = math.max(mem.armorSpecHigh or 0, enemyArmorSpecEarly)
local techForced = (enemyArmorSpecEarly >= 2 or mem.armorSpecHigh >= 2) and have(types.miner) >= 3
local invasion = false
for _, e in ipairs(s.contacts) do
if e.category ~= "building" and util.between(e, mem.home) < 18 then
invasion = true
break
end
end
local radarOK = mem.firstWave and minerCount >= 3
and (not recovering or techForced)
and (not invasion or techForced)
local pivot = fam == K.factions.allied and (mem.failedRaids or 0) >= 2
and have(types.factory) > 0 and minerCount >= 1 and not invasion
if pivot or (airOpening and not invasion) then radarOK = true end
local techActive = mem.firstWave and not bootstrap and (not invasion or techForced)
and ((have(types.miner) >= 4 and #s.tanks >= 4) or techForced)
local saveForRaw = saveFor
saveFor = function(type, cost)
if invasion then return end
saveForRaw(type, cost)
end
if radarOK and have(types.radar) == 0 then
plan[types.radar] = { airOpening and 127 or 118, 1000 }
saveFor(types.radar, 1000)
end
local countersExist = (types.cannon and have(types.cannon) > 0)
or (types.air and have(types.air) > 0)
local depotBlocked = mem.armorSpecHigh >= 2 and not countersExist
if techActive then
if have(types.radar) == 0 then
elseif have(types.tech) == 0 then
plan[types.tech] = { 106, 2000 }
saveFor(types.tech, 2000)
elseif have(types.depot) == 0 and not depotBlocked then
plan[types.depot] = { 99, 800 }
end
end
local vehStarved = false
local minerInLane = false
for _, pp in ipairs(s.production) do
if pp.category == "vehicle" then
if pp.state == "paused" then vehStarved = true end
local pinfo = K.units[pp.type]
if pinfo and pinfo.role == "miner" then minerInLane = true end
end
end
local rushWindow = not mem.firstWave
if have(types.factory) > 0 and have(types.refinery) < 2
and (mem.tanksBuilt >= 4 or mem.firstWave) then
plan[types.refinery] = { 117, 1600 }
if not savingFor and not invasion then savingFor, savingGoal = types.refinery, 2000 end
end
local oilBacked=have('CAOILD')>=2 and have(types.refinery)>0 and minerCount>=1
if oilBacked and #s.tanks<4 and not invasion then
if savingFor==types.refinery then savingFor,savingGoal=nil,0 end
plan[types.refinery]=nil
end
local minerCap = math.floor(have(types.refinery) * 2.5)
local countersExist2 = (types.cannon and have(types.cannon) > 0)
or (types.air and have(types.air) >= 2)
or (types.aaInf and (s.count[types.aaInf] or 0) >= 4)
local counterMode = (enemyArmorSpecEarly >= 2 or s.air >= 2) and have(types.radar) > 0 and mem.firstWave
and not countersExist2 and not recovering
if have(types.refinery) >= 1 and mem.expansionOre
and have(types.miner) >= 3 and have(types.refinery) < 3
and mem.firstWave and not recovering then
plan[types.refinery] = { 119, 1700 }
if not savingFor and not invasion then savingFor, savingGoal = types.refinery, 2000 end
end
if not recovering and have(types.factory) > 0 and have(types.refinery) >= 1 then
local cap = math.max(2, math.floor(have(types.refinery) * 2.5))
if minerCount < math.min(3, cap) then
plan[types.miner] = { 112, 1400 }
elseif minerCount < cap and #s.production == 0 and mem.tanksBuilt >= 4 then
plan[types.miner] = { 107, 1400 }
end
end
if recovering then
plan[types.miner] = { 125, 1200 }
if not minerInLane then
savingGoal = math.max(savingGoal, 1400)
if not savingFor then savingFor = types.miner end
end
end
if have(types.miner) >= 2 and have(types.miner) < 4 and have(types.refinery) >= 2 and #s.tanks >= 3 then
plan[types.miner] = { 110, 1400 }
end
if have(types.miner) < minerCap and have(types.miner) >= 4
and #s.tanks >= 4 and cash > 2600 then
plan[types.miner] = { 96, 1400 }
end
local enemyArmorSpec = 0
for _, e in ipairs(s.contacts) do
if e.type == "TNKD" or e.type == "TTNK" then enemyArmorSpec = enemyArmorSpec + 1 end
end
local airThreat = s.air or 0
local preemptArmor = mem.firstWave and have(types.miner) >= 3 and not recovering
if types.aaInf and (enemyArmorSpec >= 2 or airThreat >= 2 or preemptArmor) then
local wantAA = math.min(8, math.max(3, math.max(enemyArmorSpec, airThreat) * 2))
if preemptArmor and enemyArmorSpec < 2 and airThreat < 2 then wantAA = math.min(wantAA, 3) end
if counterMode then wantAA = math.max(wantAA, 5) end
if (s.count[types.aaInf] or 0) < wantAA then
plan[types.aaInf] = { 112, 420 }
end
end
if types.rifle and #s.tanks >= 2 and not recovering then
local wantScreen = math.min(4, #s.tanks)
if enemyArmorSpec >= 2 then wantScreen = math.min(8, enemyArmorSpec * 2) end
if (s.count[types.rifle] or 0) < wantScreen then
plan[types.rifle] = { enemyArmorSpec >= 2 and 108 or 88, enemyArmorSpec >= 2 and 130 or 200 }
end
end
local tankCap = 5
if minerCount >= 3 then tankCap = 7 end
if minerCount >= 4 then tankCap = 11 end
if counterMode then tankCap = math.min(tankCap, 2) end
if #s.tanks < tankCap then
plan[types.tank] = { recovering and 98 or 104, recovering and 720 or 520 }
end
if oilBacked and #s.tanks<4 and enemyArmorSpecEarly<2 and not recovering then
plan[types.tank]={116,580}
end
if types.air and have(types.radar) > 0 and mem.armorSpecHigh >= 2 then
local wing = 0
for _, u in ipairs(s.units) do
if u.type == types.air then wing = wing + 1 end
end
wing = wing + (s.queued[types.air] or 0)
if wing < 4 then
plan[types.air] = { 112, 1200 }
end
end
if fam == K.factions.allied and have(types.radar)>0 and not invasion then
local aa = 0
for _,e in ipairs(s.contacts) do
local ei=K.units[e.type] or K.bldgs[e.type]
if ei and ei.vs and (ei.vs.air or 0)>0 then aa=aa+1 end
end
if aa < 2 and have('JUMPJET') < ((pivot or airOpening) and 5 or 3) then
plan.JUMPJET = { airOpening and 125 or 113, 620 }
end
end
if airOpening and not invasion and have(types.rifle)<4 and have(fam.engineer)>0 then
plan[types.rifle]={125,220}
end
local infThreat, infNear = 0, 0
for _, e in ipairs(s.contacts) do
if e.category == "infantry" and mem.home then
local d = util.between(e, mem.home)
if d < 50 then infThreat = infThreat + 1 end
if d < 26 then infNear = infNear + 1 end
end
end
mem.infThreatHigh = math.max(mem.infThreatHigh or 0, infThreat)
if types.dog then
local dogWant = math.min(4, math.max(2, #s.tanks))
local emergency = infNear >= 3
if emergency then dogWant = math.min(5, math.max(dogWant, infNear)) end
if counterMode then dogWant = math.min(dogWant, have(types.dog)) end
if have(types.dog) < dogWant then
local first = have(types.dog) == 0
local pr = first and 107 or 98
if emergency then pr = 110 end
plan[types.dog] = { pr, first and 165 or (emergency and 120 or 370) }
end
end
if #s.tanks >= 4 and cash > 2400 and have(types.factory) == 1 and minerCount >= 4 then
plan[types.factory] = { 99, 2400 }
end
if have(types.factory) > 0 then
local threatAir = s.air
local wanted = 0
if threatAir > 0 then
wanted = math.min(4, threatAir + 1)
elseif infThreat >= 3 and types.flak
and K.units[types.flak] and (K.units[types.flak].vs.inf or 0) >= 2 then
wanted = 1
end
if wanted > 0 and types.flak and have(types.flak) - s.repairCount < wanted then
plan[types.flak] = { threatAir > 0 and 115 or 108, 600 }
end
if types.techArmor and have(types.tech) > 0 and #s.tanks >= 3 then
if have(types.techArmor) < 2 then
plan[types.techArmor] = { 100, 1100 }
end
end
if types.artillery and have(types.radar) > 0 and #s.tanks >= 3
and (not types.techArmor or have(types.techArmor) >= 1) then
local want = s.vehicles >= 4 and 2 or 1
if have(types.artillery) < want then
plan[types.artillery] = { 92, 800 }
end
end
if types == K.factions.allied and #s.tanks >= 5 and s.repairCount == 0 and have("FV") > 0
and have("ENGINEER") == 0 and (s.air == 0 or have("FV") >= 2) then
plan.ENGINEER = { 96, 850 }
end
end
local pillbox = fam.baseDefense
if pillbox and infNear >= 3 and have(pillbox) < 2 and not bootstrap
and not recovering and mem.firstWave
and (s.count[types.barracks] or 0) > 0 then
plan[pillbox] = { 116, 560 }
end
local cannonBudget = 0
if types.cannon and mem.cannonOffered and mem.firstWave and have(types.miner) > 0 and not bootstrap
and have(types.radar) > 0 and not recovering then
local cannonsWanted = (#s.tanks >= 5 or enemyArmorSpec >= 2) and 2 or 1
if have(types.cannon) < cannonsWanted then
if surplus >= 130 then
plan[types.cannon] = { 113, 1500 }
saveFor(types.cannon, 2000)
else
plan[types.power] = { 117, 800 }
saveFor(types.power, 800)
end
end
end
local powerDef = types.powerDefense
if powerDef and enemyArmorSpec >= 2 and have(types.radar) > 0
and have(powerDef) < 2 and not bootstrap and not recovering then
plan[powerDef] = { 111, 1600 }
if surplus < 100 then plan[types.power] = { 110, 760 } end
end
local engineer = fam.engineer
if engineer and have(types.barracks) > 0 then
local demand = s.availableSites or 0
local raid = mem.enemy and s.frame - mem.enemy.frame < 1000 and not invasion
and s.frame >= (mem.raidCooldown or 0)
local longApproach = util.between(home,s.rally) >= 28 and s.frame < 2600 and have(types.dog)>0
local want=math.min(have(types.factory)>0 and 2 or 1,math.max(demand,(raid or longApproach) and 1 or 0))
if s.secondClaim and not invasion and cash>2200 and s.frame>=(mem.raidCooldown or 0) then want=2 end
if mem.lift and mem.lift.boarded and demand==0 then want=0 end
if s.wantLift and have(s.wantLift)==0 then plan[s.wantLift]={129,600} end
if have(engineer)<want and cash >= (demand>0 and 600 or 1300) and s.frame >= (mem.nextEngineer or 0) then
plan[engineer] = { demand>0 and 128 or 124, 500 }
end
end
if (types.dog=='ADOG' or types.dog=='DOG') and (not mem.sentScout or (s.frame<1800 and have(types.dog)<2 and cash>2600)) then
plan[types.dog]={not mem.sentScout and 127 or 126,200}
end
local forward
if mem.enemy then
for _, b in ipairs(s.buildings) do
if not s.siteAlias[b.id] and util.between(b, mem.enemy) < 17 and util.between(b, home) > 15 then forward=b break end
end
end
local guardSite
if have('CAOILD')>=1 and fam.baseDefense and have(fam.baseDefense)<3 and cash>=650 then
local score
for _,site in pairs(mem.sites) do
if site.owner=='own' then
local covered=false
for _,b in ipairs(s.buildings) do
if b.type==fam.baseDefense and util.between(b,site)<7 then covered=true break end
end
if not covered then
for _,e in ipairs(s.contacts) do
if e.category=='infantry' and e.type~='JUMPJET' and e.type~='COSMO' then
local d=util.between(e,site)
local v=22-d+(site.type=='CAAIRP' and 4 or 0)
if d<17 and (not score or v>score) then
local vx,vy=util.direction(e.x-site.x,e.y-site.y)
guardSite,score={x=site.x+4*vx,y=site.y+4*vy},v
end
end
end
end
end
end
if guardSite then plan[fam.baseDefense]={120,550} end
end
if forward and fam.baseDefense and have(fam.baseDefense) < 3 and cash > 600 then
plan[fam.baseDefense] = { 126, 500 }
end
if forward and have(types.barracks)==1 and cash > 1200 and have(types.factory)>0 then
plan[types.barracks]={125,500}
end
local proposal, score
local function bid(a, p)
if not score or p > score then proposal, score = a, p end
end
local infantryReserve = bootstrap and have(types.refinery) > 0 and 1120 or 0
for _, a in ipairs(s.opening) do
if a.kind == "deploy" and s.mcv and a.unit == s.mcv.id then
bid(a, 150)
elseif a.kind == "place" then
local x, y = a.x + 1, a.y + 1
local ahead = (x - home.x) * dx + (y - home.y) * dy
local at = util.dist(x, y, home.x, home.y)
local p = 140 - at * 1.5
if a.type == types.refinery then
if mem.expansionOre and have(types.refinery) >= 1 then
p = p - 5 * util.dist(x, y, mem.expansionOre.x, mem.expansionOre.y)
else
local nearest = 48
for _, o in ipairs(mem.ore) do nearest = math.min(nearest, util.dist(x, y, o.x, o.y)) end
p = p - 4 * nearest
end
elseif a.type == types.barracks or a.type == types.factory or a.type == types.radar then
p = p + ahead * 2
if a.type == types.factory and at > 9 and have(types.factory)==0 then p=p-at*4 end
elseif a.type == types.cannon then
p = 139 - util.dist(x, y, emplacement.x, emplacement.y) * 3
elseif fam and a.type == fam.baseDefense then
local bx, by = home.x + dx * 9, home.y + dy * 9
if mem.oreCentroid then
local odx, ody = util.direction(mem.oreCentroid.x - home.x, mem.oreCentroid.y - home.y)
bx, by = home.x + odx * 8, home.y + ody * 8
end
local tx, ty, tn = 0, 0, 0
for _, e in ipairs(s.contacts) do
if e.category ~= "building" then tx, ty, tn = tx + e.x, ty + e.y, tn + 1 end
end
if tn > 0 then
local tdx, tdy = util.direction(tx / tn - home.x, ty / tn - home.y)
bx, by = home.x + tdx * 9, home.y + tdy * 9
end
if forward then bx,by = mem.enemy.x,mem.enemy.y end
if guardSite then bx,by=guardSite.x,guardSite.y end
p = 139 - util.dist(x, y, bx, by) * 3
end
bid(a, 200 + p * 0.1)
elseif a.kind == "produce" and s.frame - mem.openingOrder >= 12 then
local p = plan[a.type]
if not p and mem.firstWave and not recovering and cash>=1300 then
local ui=K.units[a.type]
if ui and (ui.role=='brawler' or ui.role=='artillery' or ui.role=='aa' or ui.role=='aircraft') and have(a.type)<2 then
local mix=s.threatMix
local n=mix.inf+mix.arm+mix.air+math.min(mix.bld,2)
if n>=2 then
local vs=ui.vs
local fit=((vs.inf or 0)*mix.inf+(vs.arm or 0)*mix.arm+(vs.air or 0)*mix.air+(vs.bld or 0)*math.min(mix.bld,2))/n
if fit>=1.3 then p={98+fit*5-math.min(3,ui.cost/700),ui.cost+300} end
end
end
end
local cap = a.category == "vehicle" and 2 or 1
if a.type==fam.engineer and (s.availableSites or 0)>0 and have(fam.engineer)==0 and cash>=900 then cap=2 end
local queued = s.queued[a.type] or 0
local funds = p and p[2] + (a.type == types.dog and infantryReserve or 0)
if p and a.type == types.tank and #s.tanks >= 2 then funds = funds + cannonBudget end
local commitReserve = 0
for _, pp in ipairs(s.production) do
if pp.category == "building" and pp.progress and pp.progress < 100 then
local binfo = K.bldgs[pp.type]
local cost = binfo and binfo.cost or 1000
local owed = cost * (100 - pp.progress) / 100 + 200
if owed > commitReserve then commitReserve = owed end
end
end
if p and a.category ~= "building" and commitReserve > 0 then
local uinfo = K.units[a.type]
if not (uinfo and uinfo.role == "miner") then
if a.category == "vehicle" then
if funds < commitReserve then funds = commitReserve end
else
if funds < 600 then funds = 600 end
end
end
end
if p and savingGoal > 0 and a.type ~= savingFor then
local uinfo = K.units[a.type]
local exempt = uinfo and (uinfo.role == "miner" or p[1] >= 110)
if not exempt then funds = savingGoal + 250 end
end
if p and cash >= funds and (s.lanes[a.category] or 0) < cap
and (a.type == types.tank or queued == 0) then
bid(a, p[1])
end
end
end
mem.investments=mem.investments or {}
for _, e in ipairs(s.contacts) do
if e.category == "building" then
local bi = K.bldgs[e.type]
local k=util.cell(e.x,e.y)
if bi and (bi.kind=='radar' or bi.kind=='tech') and mem.investments[k]~=e.type then
mem.investments[k]=e.type
mem.enemyTechFrame=s.frame
end
end
end
local techWindow = mem.enemyTechFrame and (s.frame - mem.enemyTechFrame) < 1200 and not invasion and s.vehicles < #s.tanks
local commitMass = techWindow and 3 or 4
if s.frame > 10000 then
commitMass = math.min(commitMass, 2)
elseif s.frame > 7000 then
commitMass = math.min(commitMass, 3)
end
local committed = #s.tanks >= commitMass
local staging = {
x = home.x + dx * math.min(12, util.between(home, s.rally) * 0.65),
y = home.y + dy * math.min(12, util.between(home, s.rally) * 0.65),
}
return {
goal = goal, stage = staging, cannon = cannon, committed = committed,
build = proposal, priority = score or 0, emplacement = emplacement,
savingGoal = savingGoal, savingFor = savingFor,
}
end
return macro
end

__modules["lib.objectives"] = function()
local U = require('lib.util')
local K = require('lib.knowledge')
local M = {}
local value = K.siteValue
local function spot(mem,e)
local key=U.cell(e.x,e.y)
if mem.sites[key] then return key end
for k,p in pairs(mem.sites) do
if p.type==e.type and U.dist2(e.x,e.y,p.x,p.y)<=2 then return k end
end
return key
end
function M.observe(s,mem,neutrals)
mem.sites=mem.sites or {}
if #neutrals>=2 and s.frame<1400 then mem.settlement=true end
s.siteAlias,s.siteClaims={},{}
local function see(e,owner)
if not value[e.type] then return end
local k=spot(mem,e)
local p=mem.sites[k] or {x=e.x,y=e.y,type=e.type,key=k}
p.owner,p.seen,p.alias=owner,s.frame,e.id
mem.sites[k],s.siteAlias[e.id]=p,p
end
for _,e in ipairs(neutrals) do see(e,'neutral') end
for _,e in ipairs(s.contacts) do see(e,'enemy') end
for _,e in ipairs(s.buildings) do see(e,'own') end
for k,p in pairs(mem.sites) do
if p.seen~=s.frame then p.alias=nil end
if p.owner=='own' and not p.alias then mem.sites[k]=nil end
end
if s.frame>=(mem.siteSweep or 0) and next(mem.sites) then
mem.siteSweep=s.frame+100
for _,t in ipairs(s.terrain or {}) do
local k=U.cell(t.x,t.y)
local p=mem.sites[k]
if p and not p.alias then mem.sites[k]=nil end
end
end
end
function M.assign(s,mem,fam)
s.availableSites=0
for _,p in pairs(mem.sites) do
p.risk=0
if p.owner~='own' then
for _,e in ipairs(s.contacts) do
if e.id~=p.alias and U.dist2(p.x,p.y,e.x,e.y)<64 and
(e.category~='building' or e.type=='GAPILL' or e.type=='NALASR' or e.type=='TESLA' or e.type=='ATESLA') then
p.risk=p.risk+24
end
end
end
if p.owner~='own' and s.frame>=(p.retry or 0) and p.risk<72 then s.availableSites=s.availableSites+1 end
end
for _,u in ipairs(s.units) do
if s.engineers[u.id] then
local h=mem.units[u.id]
local p=mem.sites[h.site]
if p and p.owner~='own' then
local d=U.between(u,p)
if d<h.bestSiteDist-1 then h.bestSiteDist,h.siteProgress=d,s.frame end
if s.frame-h.siteProgress>360 or (p.risk>=72 and d>6) then p.retry=s.frame+480; h.site=nil
else s.siteClaims[p.key]=u.id end
else h.site=nil end
end
end
for _,u in ipairs(s.units) do
if s.engineers[u.id] then
local h=mem.units[u.id]
local best,score=nil,-math.huge
local raid=false
if not h.site and mem.lift and mem.lift.eng==u.id then raid=true end
if not h.site and not s.raidEngineer and (not mem.lift or mem.lift.phase=='pickup') and not (mem.raidCooldown and s.frame<mem.raidCooldown) then
for _,a in ipairs(s.orders[u.id] or {}) do
local e=a.kind=='capture' and s.enemy[a.target]
local bi=e and K.bldgs[e.type]
if bi and (bi.kind=='conyard' or bi.kind=='production') and U.between(u,e)<38 then
raid=true; s.raidEngineer=u.id; break
end
end
end
if not h.site and not raid and not (h.target and s.enemy[h.target] and s.frame-h.sent<420) then
for k,p in pairs(mem.sites) do
if p.owner~='own' and not s.siteClaims[k] and s.frame>=(p.retry or 0) and p.risk<72 then
local v=value[p.type]-U.between(u,p)-p.risk-(p.owner=='enemy' and 12 or 0)
if v>score or (v==score and k<best.key) then best,score=p,v end
end
end
end
if best then
h.site,h.bestSiteDist,h.siteProgress=best.key,U.between(u,best),s.frame
s.siteClaims[best.key]=u.id
end
end
end
end
function M.scouts(s,mem,fam,api)
if fam.dog~='DOG' and fam.dog~='ADOG' then return end
local dogs={}
local limit=(s.count.CAOILD or 0)>=2 and not s.count.CAAIRP and 3 or 2
for _,u in ipairs(s.units) do if u.type==fam.dog and #dogs<limit then dogs[#dogs+1]=u end end
if #dogs==0 then return end
mem.sentScout=true
mem.explored=mem.explored or {}
local grid=mem.explored
if s.frame>=(mem.nextSurvey or 0) then
mem.nextSurvey=s.frame+64
for _,p in ipairs(s.terrain) do grid[U.cell(math.floor(p.x/8),math.floor(p.y/8))]=true end
end
local dx,dy=U.direction(s.rally.x-mem.home.x,s.rally.y-mem.home.y)
if dx==0 and dy==0 then dx=1 end
for i,u in ipairs(dogs) do
local h=mem.units[u.id]
local side=i==1 and -1 or 1
local short=U.between(mem.home,s.rally)<28
local watch=s.frame<3200 and i==1 and mem.enemy and s.frame-mem.enemy.frame<700 and next(s.engineers)
local sparse=not s.center and i==1 and s.frame>=1150 and s.frame<3600 and not mem.settlement and not next(mem.sites)
if watch and U.between(u,mem.enemy)<18 then
local ux,uy=U.direction(mem.home.x-mem.enemy.x,mem.home.y-mem.enemy.y)
h.scoutGoal={x=mem.enemy.x+ux*5,y=mem.enemy.y+uy*5}
h.legStart,h.scoutFrame=s.frame,s.frame
elseif sparse or (not s.center and short and s.frame<3600 and ((not mem.enemy and s.frame<2200) or (i==1 and mem.enemy and s.frame-mem.enemy.frame<300))) then
h.scoutFrame=nil
else
if not h.scoutGoal then
local length=i==2 and math.min(44,U.between(mem.home,s.rally)*1.6+8) or i==3 and -12 or 12
h.scoutGoal={x=u.x+dx*length-dy*22*side,y=u.y+dy*length+dx*22*side}
h.legStart=s.frame
elseif U.between(u,h.scoutGoal)<5 or s.frame-(h.legStart or 0)>340 or (s.frame-h.moved>96 and s.frame-(h.legStart or 0)>80) then
local best,score
h.tried=h.tried or {}
local old=h.scoutGoal
h.tried[U.cell(math.floor(old.x/8),math.floor(old.y/8))]=s.frame
for x=math.max(0,math.floor(u.x/8)-4),math.min(63,math.floor(u.x/8)+4) do
for y=math.max(0,math.floor(u.y/8)-4),math.min(63,math.floor(u.y/8)+4) do
local k=U.cell(x,y)
if not grid[k] and (not h.tried[k] or s.frame-h.tried[k]>1500) and
(grid[k-512] or grid[k+512] or grid[k-1] or grid[k+1]) then
local gx,gy=x*8+4,y*8+4
local v=-U.dist(u.x,u.y,gx,gy)-0.28*U.dist(mem.home.x,mem.home.y,gx,gy)
for j,other in ipairs(dogs) do
if i~=j then v=v+0.36*math.min(40,U.dist(gx,gy,other.x,other.y)) end
end
if not score or v>score then score,best=v,{x=gx,y=gy} end
end
end
end
h.scoutGoal=best or {x=s.rally.x-dy*16*side,y=s.rally.y+dx*16*side}
h.legStart=s.frame
end
h.scoutFrame=s.frame
end
end
end
return M
end

__modules["lib.ops"] = function()
local util = require("lib.util")
local K = require("lib.knowledge")
local ops = {}
local function enemyBldgCounts(s, mem)
local counts = {}
local seen = {}
for _, e in ipairs(s.contacts) do
if e.category == "building" then
counts[e.type] = (counts[e.type] or 0) + 1
seen[util.cell(e.x, e.y)] = true
end
end
for key, rec in pairs(mem.enemyBldgs) do
if not seen[key] and s.frame - rec.frame < 3000 then
counts[rec.type] = (counts[rec.type] or 0) + 1
end
end
return counts
end
local function powerSituation(counts)
local poweredDefense, plants = 0, 0
for t, n in pairs(counts) do
local info = K.bldgs[t]
if info then
if info.kind == "defense" and info.powered then poweredDefense = poweredDefense + n end
if info.kind == "power" then plants = plants + n end
end
end
return poweredDefense, plants
end
function ops.buildingScore(e, s, mem, plan)
local counts = mem._enemyBldgCounts
if not counts then
counts = enemyBldgCounts(s, mem)
mem._enemyBldgCounts = counts
end
local base = K.killValue[e.type] or 8
local score = base
local info = K.bldgs[e.type]
if info then
if info.kind == "production" and counts[e.type] == 1 then
score = score + 14
end
if info.kind == "repair" and counts[e.type] == 1 then
score = score + 8
end
if info.kind == "power" then
local pd, plants = powerSituation(counts)
if pd >= 2 and plants <= 3 then
score = 26 + pd * 3 - plants * 2
elseif pd >= 1 and plants <= 2 then
score = 20
else
score = 8  -- many plants: hopeless, or nothing to shut down
end
end
if info.kind == "defense" and info.powered then
local pd, plants = powerSituation(counts)
if plants <= 2 and pd >= 2 then
score = score - 8  -- blackout will handle them; hit plants
end
end
end
local from = s.center or s.rally or mem.home or { x = 0, y = 0 }
score = score - util.between(e, from) * 0.55
return score
end
function ops.attackWindow(s, mem)
local lastWave = mem.waves[#mem.waves]
if not lastWave then return true end  -- nothing seen yet: free rein early
local since = s.frame - lastWave
return since > 700 and since < 2600
end
function ops.noteThreats(s, mem)
local home = mem.home
if not home then return end
for _, e in ipairs(s.contacts) do
if e.category ~= "building" and util.between(e, home) < 20 then
local last = mem.waves[#mem.waves]
if not last or s.frame - last > 400 then
mem.waves[#mem.waves + 1] = s.frame
end
break
end
end
end
function ops.threatProfile(s, mem)
local air = s.air
local heavy = 0
local arty = 0
for _, e in ipairs(s.contacts) do
if e.type == "APOC" or e.type == "MIND" or e.type == "BFRT" then heavy = heavy + 1 end
if e.type == "V3" or e.type == "SREF" or e.type == "MAGG" or e.type == "ZEP" then arty = arty + 1 end
if e.type == "ZEP" or e.type == "DISK" or e.type == "BPLN" or e.type == "BEAG" then air = air + 2 end
end
return { air = air, heavy = heavy, artillery = arty, foot = s.foot }
end
function ops.update(s, mem)
mem._enemyBldgCounts = enemyBldgCounts(s, mem)
ops.noteThreats(s, mem)
local bx, by, n = 0, 0, 0
for _, e in ipairs(s.contacts) do
if e.category ~= "building" then
bx, by, n = bx + e.x, by + e.y, n + 1
end
end
if n >= 3 then
mem.enemyMain = { x = bx / n, y = by / n, frame = s.frame, count = n }
end
end
return ops
end

__modules["lib.squad"] = function()
local util = require("lib.util")
local K = require("lib.knowledge")
local squad = {}
local function unitPower(u, mem)
local info = K.units[u.type]
local hp = (u.health or 100) / 100
local base
if not info then
base = 1.2
elseif info.role == "brawler" then
base = info.cost / 550 -- grizzly ~1.27, rhino ~1.64, apoc ~3.2
elseif info.role == "aa" then
base = 0.7
elseif info.role == "aircraft" then
base = info.cost / 500 -- orca ~2.4: each sortie is a tank-kill load
elseif info.role == "artillery" then
base = 0.9
elseif info.role == "flanker" then
base = 0.5
elseif info.infantry then
base = 0.35
else
base = 0.6
end
return base * (0.35 + 0.65 * hp)  -- damaged units still shoot
end
squad.unitPower = unitPower
function squad.enemyPowerAt(s, x, y, radius)
local total = 0
local r2 = radius * radius
for _, e in ipairs(s.contacts) do
local info = K.units[e.type]
local d2 = util.dist2(x, y, e.x, e.y)
if e.category ~= "building" and d2 <= r2 then
local p
if info and info.role == "brawler" then p = info.cost / 550
elseif info and info.role == "flanker" then p = 0.5
elseif e.category == "infantry" then p = 0.15 -- rifles barely tickle armor
elseif e.category == "aircraft" then p = 1.0
else p = 0.9 end
total = total + p * ((e.health or 100) / 100)
elseif e.category == "building" and d2 <= r2 then
local binfo = K.bldgs[e.type]
if binfo and binfo.kind == "defense" then
total = total + (binfo.powered and 2.2 or 1.2)
end
end
end
return total
end
function squad.armyPower(ids, s, mem)
local total = 0
for _, id in ipairs(ids) do
local u = s.own[id]
if u then total = total + unitPower(u, mem) end
end
return total
end
function squad.shouldFight(ids, s, mem, x, y, stance)
local own = squad.armyPower(ids, s, mem)
local enemy = squad.enemyPowerAt(s, x, y, 14)
if enemy <= 0.01 then return true end
local cover = 0
if mem.home then
for _, b in ipairs(s.buildings or {}) do
local binfo = K.bldgs[b.type]
if binfo and binfo.kind == "defense" then
local d = util.dist(x, y, b.x, b.y)
if d <= 10 then cover = cover + (binfo.powered and 2.2 or 1.2) end
end
end
end
own = own + cover
local ratio = own / enemy
if stance == "defense" then return true end
if stance == "harass" then return ratio > 1.7 end
return ratio > 1.45
end
local function threatsNearHome(s, mem)
local home = mem.home
if not home then return false end
for _, e in ipairs(s.contacts) do
if e.category ~= "building" and util.between(e, home) < 24 then
return true
end
end
return false
end
function squad.assign(s, mem, plan)
local fam = mem.faction
if not fam then return nil end
local idle, defenders = {}, {}
local roles = { brawler = true, flanker = true, artillery = true, aa = true, aircraft = true }
local threats = threatsNearHome(s, mem)
local armorThreat = false
for _, e in ipairs(s.contacts) do
if e.category == "vehicle" or e.category == "aircraft" then
if mem.home and util.between(e, mem.home) < 24 then
armorThreat = true
break
end
end
end
for _, u in ipairs(s.units) do
local h = mem.units[u.id]
local info = K.units[u.type]
if h and info and roles[info.role] then
h.role = info.role
local aaInfantry = info.infantry and info.vs and (info.vs.arm or 0) >= 2
if aaInfantry and #defenders < 2 then
defenders[#defenders + 1] = u.id
elseif threats and #defenders < 3 and info.role == "brawler" then
if info.infantry or armorThreat then
defenders[#defenders + 1] = u.id
else
idle[#idle + 1] = u.id
end
else
idle[#idle + 1] = u.id
end
end
end
local squads = { defense = { ids = defenders, stance = "defense" } }
local harass, pool = {}, {}
local canRaid = mem.enemyOre and s.frame-mem.enemyOre.frame<500 and #s.tanks>=4
for _, id in ipairs(idle) do
local u = s.own[id]
local info = u and K.units[u.type]
if canRaid and #harass < 3 and info and info.role == "brawler"
and not info.infantry then
harass[#harass + 1] = id
elseif canRaid and info and info.role == "aircraft" then
if #harass < 4 then
harass[#harass + 1] = id
else
pool[#pool + 1] = id
end
else
pool[#pool + 1] = id
end
end
local groundRaiders, airRaiders = 0, 0
for _, id in ipairs(harass) do
local info = s.own[id] and K.units[s.own[id].type]
if info and info.role == "aircraft" then airRaiders = airRaiders + 1
else groundRaiders = groundRaiders + 1 end
end
if (groundRaiders >= 2 or airRaiders >= 1) and not threats then
squads.harass = { ids = harass, stance = "harass" }
else
for _, id in ipairs(harass) do pool[#pool + 1] = id end
end
local threshold = 4
local power = squad.armyPower(pool, s, mem)
if #pool >= threshold or power >= 5.5 or (plan and plan.committed) then
squads.assault = { ids = pool, stance = "assault" }
else
squads.reserve = { ids = pool, stance = "reserve" }
end
return squads
end
function squad.squadGoal(sq, s, mem, plan)
if sq.stance == "defense" then
local home = mem.home or s.rally
local close, cd = nil, math.huge
for _, e in ipairs(s.contacts) do
if e.category ~= "building" and home then
local d = util.between(e, home)
if d < cd then close, cd = e, d end
end
end
if close then
local cover, coverd = nil, math.huge
local fam = mem.faction
local bd = fam and fam.baseDefense
for _, b in ipairs(s.buildings or {}) do
if bd and b.type == bd then
local d = util.between(b, close)
if d < coverd then cover, coverd = b, d end
end
end
if cover and coverd <= 10 then
local dx, dy = util.direction(home.x - cover.x, home.y - cover.y)
return cover.x + dx * 3, cover.y + dy * 3
end
local range = 5
for _, id in ipairs(sq.ids or {}) do
local mu = s.own[id]
local mi = mu and K.units[mu.type]
if mi and (mi.range or 5) > range then range = mi.range end
end
local dx, dy = util.direction(close.x - home.x, close.y - home.y)
local standoff = math.max(0, range - 1)
if mem.oreCentroid and util.between(close, mem.oreCentroid) <= 10 then
standoff = math.max(0, range - 2)
end
return close.x - dx * standoff, close.y - dy * standoff
end
if mem.oreCentroid then
return mem.oreCentroid.x, mem.oreCentroid.y
end
return home.x, home.y
end
if sq.stance == "reserve" then
return plan.stage.x, plan.stage.y
end
if sq.stance == "harass" then
local cx, cy, n = 0, 0, 0
for _, id in ipairs(sq.ids or {}) do
local mu = s.own[id]
if mu then cx, cy, n = cx + mu.x, cy + mu.y, n + 1 end
end
if n > 0 then
cx, cy = cx / n, cy / n
local spread = 0
for _, id in ipairs(sq.ids or {}) do
local mu = s.own[id]
if mu then spread = math.max(spread, util.dist(mu.x, mu.y, cx, cy)) end
end
local staged = plan.stage and util.dist(cx, cy, plan.stage.x, plan.stage.y) < 10
if spread > 7 and not staged then
if plan.stage then return plan.stage.x, plan.stage.y end
return cx, cy
end
end
if mem.enemyOre and s.frame - mem.enemyOre.frame < 500 then
return mem.enemyOre.x, mem.enemyOre.y
end
if mem.enemy then return mem.enemy.x, mem.enemy.y end
return plan.goal.x, plan.goal.y
end
return plan.goal.x, plan.goal.y
end
function squad.aheadOfSquad(u, ids, s, gx, gy)
local cx, cy, n = 0, 0, 0
for _, id in ipairs(ids) do
local m = s.own[id]
if m then cx, cy, n = cx + m.x, cy + m.y, n + 1 end
end
if n < 3 then return false end
cx, cy = cx / n, cy / n
local dx, dy = util.direction(gx - cx, gy - cy)
local ahead = (u.x - cx) * dx + (u.y - cy) * dy
return ahead > 6
end
function squad.pickFocusTarget(candidates, alloc)
local best, bs
for _, c in ipairs(candidates) do
local e = c.enemy
local hp = (e.health or 100)
local committed = alloc[e.id] or 0
local remHp = hp - committed
if remHp > 5 then
local score = (100 - remHp) * 0.5 + c.dpsEff * 30 - c.dist * 1.5
if c.isWeakest then score = score + 12 end
if not bs or score > bs then best, bs = c, score end
end
end
return best
end
return squad
end

__modules["lib.state"] = function()
local util = require("lib.util")
local K = require("lib.knowledge")
local objectives = require('lib.objectives')
local state = {}
function state.newMemory()
return {
units = {},          -- id -> per-unit memory (hp, hit frame, orders, visits)
enemyBldgs = {},     -- cellkey -> {x,y,type,frame} remembered enemy buildings
enemyUnits = {},     -- id -> last seen mobile enemy (short-lived, fog kills aliases)
faction = nil,       -- our faction family table once identified
country = nil,       -- our exact country if inferrable
enemyCountry = nil,
scan = -1000,        -- last ore scan frame
ore = {},
waves = {},          -- frames when enemy attacks hit our base area
lastEnemyContact = -10000,
openingOrder = -1000,
sign = 1,
home = nil,
enemyMain = nil,     -- estimated enemy army position {x,y,frame}
kills = 0, losses = 0,
}
end
local function detectFaction(s, mem)
if mem.faction then return end
for _, b in ipairs(s.buildings) do
for name, fam in pairs(K.factions) do
if b.type == fam.yard then mem.faction = fam mem.factionName = name return end
end
end
for _, u in ipairs(s.units) do
for name, fam in pairs(K.factions) do
if u.type == fam.mcv then mem.faction = fam mem.factionName = name return end
end
end
end
function state.fold(api, mem)
local s = {
frame = api.frame(),
tick = api.tick(),
rally = api.rally(),
cash = api.economy(),
units = api.units(),
buildings = api.buildings(),
contacts = api.enemies(),
own = {}, enemy = {}, count = {},
tanks = {}, cannons = {}, repairers = {}, repairCount = 0,
air = 0, foot = 0, vehicles = 0,
queued = {}, lanes = {}, opening = {}, orders = {}, production = {},
engineers={}, carriers={}, medics={}, offered={}, captures={}, boards={}, unloads={}, repairs={},
threatMix={inf=0,arm=0,air=0,bld=0},
controls = {},
}
if not s.cash then return nil end
local function own(u)
s.own[u.id] = u
if u.type then s.count[u.type] = (s.count[u.type] or 0) + 1 end
end
local fam = nil
detectFaction(s, mem)
fam = mem.faction
for _, b in ipairs(s.buildings) do
own(b)
if fam and b.type == fam.yard then s.yard = b end
if fam and fam.cannon and b.type == fam.cannon then s.cannons[#s.cannons + 1] = b end
end
local x, y = 0, 0
for _, u in ipairs(s.units) do
own(u)
if K.engineers[u.type] then s.engineers[u.id]=true end
if K.transport[u.type] then s.carriers[u.id]=K.transport[u.type] end
if u.mode=='repair' then s.medics[u.id]=true end
if fam then
if u.type == fam.mcv then s.mcv = u end
if u.type == fam.tank then
s.tanks[#s.tanks + 1] = u
x, y = x + u.x, y + u.y
end
end
if u.mode == "repair" then
s.repairers[#s.repairers + 1] = u
s.repairCount = s.repairCount + 1
end
end
if #s.tanks > 0 then s.center = { x = x / #s.tanks, y = y / #s.tanks } end
for _, e in ipairs(s.contacts) do
s.enemy[e.id] = e
local class=K.targetClass(e)
s.threatMix[class]=s.threatMix[class]+1
if class=='air' then
s.air = s.air + 1
end
if e.category == "infantry" then s.foot = s.foot + 1 end
if e.category == "vehicle" then s.vehicles = s.vehicles + 1 end
if not mem.enemyCountry and K.countryByUnique[e.type] then
mem.enemyCountry = K.countryByUnique[e.type]
end
if e.category == "building" then
local key = util.cell(e.x, e.y)
mem.enemyBldgs[key] = { x = e.x, y = e.y, type = e.type, frame = s.frame }
end
mem.lastEnemyContact = s.frame
end
local terrain=api.terrain()
if #terrain>1200 then
local sample={}
local offset=(mem.terrainOffset or 0)%#terrain
for i=1,480 do sample[i]=terrain[1+(offset+i-1)%#terrain] end
mem.terrainOffset=offset+480
terrain=sample
end
s.terrain=terrain
if s.frame >= (mem.verifySites or 0) and next(mem.enemyBldgs) then
mem.verifySites = s.frame + 100
local sites = mem.enemyBldgs
for _, p in ipairs(terrain) do
local k = util.cell(p.x,p.y)
if sites[k] and sites[k].frame ~= s.frame then sites[k] = nil end
end
if mem.enemy and not sites[util.cell(mem.enemy.x,mem.enemy.y)] then mem.enemy = nil end
end
local neutral=api.neutral_buildings()
s.neutral={}
for _,n in ipairs(neutral) do s.neutral[n.id]=n end
objectives.observe(s, mem, neutral)
for _, p in ipairs(api.production()) do
local n = p.queued + (p.state == "queued" and 0 or 1)
s.queued[p.type] = (s.queued[p.type] or 0) + n
s.lanes[p.category] = (s.lanes[p.category] or 0) + n
s.production[#s.production + 1] = p
end
for _, kind in ipairs({ "deploy", "place", "produce", "attack", "move", "attack_move",
"board", "capture", "repair_vehicle", "sell", "repair",
"harvest", "force_attack", "cancel", "unload",
"hold", "resume" }) do
for _, a in ipairs(api.actions(kind)) do
if kind=='capture' or kind=='board' or kind=='repair_vehicle' then
local index=kind=='capture' and s.captures or kind=='board' and s.boards or s.repairs
local row=index[a.unit] or {}; index[a.unit]=row; row[a.target]=a
if kind=='capture' then s.engineers[a.unit]=true
elseif kind=='board' then s.carriers[a.target]=s.carriers[a.target] or K.unknownTransport
else s.medics[a.unit]=true end
elseif kind=='unload' then s.unloads[a.unit]=a
elseif kind=='produce' then s.offered[a.type]=a end
if (kind == "deploy" and s.mcv and a.unit == s.mcv.id) or kind == "place" or kind == "produce" or kind == "cancel" then
s.opening[#s.opening + 1] = a
elseif a.unit then
local u = s.own[a.unit]
if u then
local orders = s.orders[a.unit] or {}
s.orders[a.unit] = orders
orders[#orders + 1] = a
end
end
if kind == "harvest" and a.x and mem.home and util.between(mem.home,a) <= 40 then
mem.oreMap = mem.oreMap or {}
mem.oreMap[util.cell(a.x,a.y)] = { x=a.x, y=a.y }
end
if kind == "produce" then
if fam and a.type == fam.cannon then mem.cannonOffered = true end
if a.type == "AMRADR" then mem.radarOffered = "AMRADR"
elseif a.type == "GAAIRC" and not mem.radarOffered then mem.radarOffered = "GAAIRC" end
end
end
end
state.updateUnits(s, mem)
for id in pairs(s.engineers) do if mem.units[id] then mem.units[id].canCapture=true end end
for _,u in ipairs(s.units) do if mem.units[u.id].canCapture then s.engineers[u.id]=true end end
if fam then objectives.assign(s,mem,fam) end
return s
end
function state.updateUnits(s, mem)
for id, old in pairs(mem.units) do
if not s.own[id] then
local site=mem.sites[old.site]
local job=mem.lift
local boarded=job and job.eng==id and job.boarded and s.own[job.car] and
(s.unloads[job.car] or s.own[job.car].mode=='repair')
if not boarded and site and site.owner~='own' then site.retry=s.frame+480 end
if not boarded and old.captureSite then
local captured = false
for _, b in ipairs(s.buildings) do
if util.dist2(b.x,b.y,math.floor(old.captureSite/512),old.captureSite%512) <= 4 then captured=true break end
end
if captured then mem.failedRaids=0
else
mem.failedRaids=(mem.failedRaids or 0)+1
if mem.failedRaids >= 2 then mem.raidCooldown=s.frame+1800 end
end
end
mem.units[id] = nil
end
end
for _, u in ipairs(s.units) do
local h = mem.units[u.id]
if not h then
mem.sign = -mem.sign
h = {
x = u.x, y = u.y, hp = u.health or 100, moved = s.frame, born = s.frame,
hit = -1000, sent = -1000, side = mem.sign, visits = {},
role = nil, squad = nil, state = "idle", boardType = nil,
}
mem.units[u.id] = h
end
if h.x ~= u.x or h.y ~= u.y then
h.x, h.y, h.moved = u.x, u.y, s.frame
end
if u.health and u.health < h.hp then h.hit = s.frame end
h.hp = u.health or 100
end
end
function state.recordOrder(s, mem, choice)
if not choice then return end
if choice.kind == "produce" then
mem.openingOrder = s.frame
local fam = mem.faction
if fam and choice.type == fam.engineer then mem.nextEngineer = s.frame + (s.cash.credits > 3500 and 220 or 720) end
if fam and choice.type == fam.tank then
mem.tankProduceOrders = (mem.tankProduceOrders or 0) + 1
end
end
local h = choice.unit and mem.units[choice.unit]
if h then
if choice.kind == "capture" then
local target = s.enemy[choice.target] or s.siteAlias[choice.target]
if target then h.captureSite = util.cell(target.x,target.y) end
end
if choice.kind == "deploy" then h.deployedAt = s.frame end
h.sent, h.target = s.frame, choice.target
if choice.kind == "move" or choice.kind == "attack_move" then
h.dst = { x = choice.x, y = choice.y }
if h.dst then h.visits[util.cell(h.dst.x, h.dst.y)] = s.frame end
else
h.dst = nil
end
end
end
return state
end

__modules["lib.util"] = function()
local util = {}
function util.log(api, ...)
local fn = api and api.log
if type(fn) == "function" then
pcall(fn, ...)
end
end
function util.dist2(ax, ay, bx, by)
local dx, dy = ax - bx, ay - by
return dx * dx + dy * dy
end
function util.dist(ax, ay, bx, by)
return math.sqrt(util.dist2(ax, ay, bx, by))
end
function util.between(a, b)
return util.dist(a.x, a.y, b.x, b.y)
end
function util.cell(x, y)
return x * 512 + y
end
function util.direction(x, y)
local n = math.sqrt(x * x + y * y)
if n < 1 then return 0, 0 end
return x / n, y / n
end
function util.upper(s)
return s and string.upper(s) or ""
end
local Rng = {}
Rng.__index = Rng
function util.rng(seed)
local r = setmetatable({}, Rng)
r.state = seed % 2147483647
if r.state <= 0 then r.state = r.state + 2147483646 end
return r
end
function Rng:next()
self.state = (self.state * 16807) % 2147483647
return self.state
end
function Rng:range(n)
return (self:next() % n) + 1
end
function Rng:float()
return self:next() / 2147483647
end
util.Rng = Rng
return util
end

__modules["tac"] = function()
local util = require("lib.util")
local K = require("lib.knowledge")
local sq = require("lib.squad")
local ops = require("lib.ops")
local lift = require('tac.engineer_lift')
local tac = {}
local function repairAI(u, s, plan, orders, h, fam)
local rally = s.center or plan.stage
local dx, dy = util.direction(plan.goal.x - rally.x, plan.goal.y - rally.y)
local gx, gy = rally.x - dx * 3, rally.y - dy * 3
local threat = 1000
for _, e in ipairs(s.contacts) do
local info = K.units[e.type]
local eco = info and info.role == "miner"
if not eco and (e.category ~= "building" or (K.bldgs[e.type] or {}).kind == "defense") then
threat = math.min(threat, util.between(u, e))
end
end
local patient = h.target and s.own[h.target]
if patient and (patient.health or 100) < 95 and util.between(u, patient) <= 10 and threat >= 4
and s.frame - h.sent < 110 then
return -- keep channeling the current repair
end
local order, rank
for _, a in ipairs(orders) do
local p
if a.kind == "repair_vehicle" then
local target = s.own[a.target]
if target then
local d=util.between(u,target)
if (target.health or 100) <= 85 and d<=14 and threat>=4 then
p=98+K.patientScore(target,d)*0.3
if h.target == a.target and s.frame - h.sent < 105 then p = nil end
end
end
elseif a.kind == "move" and s.frame - h.sent >= 34 then
p = 48 + (util.dist(u.x, u.y, gx, gy) - util.dist(a.x, a.y, gx, gy)) * 6
if h.dst and h.dst.x == a.x and h.dst.y == a.y then p = p - 24 end
if h.target and s.own[h.target] and s.frame - h.sent < 90 and threat >= 4 then p = nil end
end
if p and p > 54 and (not rank or p > rank) then order, rank = a, p end
end
return order, rank
end
local function roleGoal(u, s, plan, h, view, fam, sqInfo)
local info = K.units[u.type] or {}
local role = info.role or "brawler"
if role == "aircraft" then return plan.goal.x,plan.goal.y,role end
if info.infantry and u.type==fam.rifle and not plan.committed and util.between(s.mem.home,s.rally)>=28 then
for _,eng in ipairs(s.units) do
if eng.type==fam.engineer then
local dx,dy=util.direction(plan.goal.x-eng.x,plan.goal.y-eng.y)
return eng.x+dx*3,eng.y+dy*3,role
end
end
end
local target = plan.committed and plan.goal or plan.stage
if sqInfo and sqInfo.stance == "reserve" then
target = plan.stage
end
if sqInfo and sqInfo.stance == "defense" then
local squad = sqInfo.squad or { stance = "defense", ids = {} }
local gx, gy = sq.squadGoal(squad, s, s.mem, plan)
return gx, gy, role
end
if sqInfo and sqInfo.stance == "harass" then
local squad = sqInfo.squad or { stance = "harass", ids = {} }
local gx, gy = sq.squadGoal(squad, s, s.mem, plan)
return gx, gy, role
end
local gx, gy = target.x, target.y
if role == "flanker" then
if not s.center and s.mem.scoutSide == nil then
local side = (tonumber((u.id:gsub("%D", ""))) or 1) % 2 == 0 and 1 or -1
local home = s.mem.home or u
local dx, dy = util.direction(s.rally.x - home.x, s.rally.y - home.y)
local ext = util.between(home, s.rally) * 1.6 + 8
gx, gy = home.x + dx * ext - dy * 10 * side, home.y + dy * ext + dx * 10 * side
if not s.mem.enemy and (h.scoutLeg or util.dist(u.x,u.y,gx,gy) < 6 or s.frame-h.moved > 200) then
if not h.scoutLeg or s.frame >= h.nextLeg then
h.scoutLeg=(h.scoutLeg or 0)%4+1
h.nextLeg=s.frame+450
end
local lateral=({22,-12,35,-28})[h.scoutLeg]*side
gx,gy=home.x+dx*ext-dy*lateral,home.y+dy*ext+dx*lateral
end
return gx, gy, role
end
if s.center then
local picket = nil
for _, t in ipairs(s.units) do
local ti = K.units[t.type]
if ti and ti.role == "flanker" then
if not picket or t.id < picket then picket = t.id end
end
end
if u.id == picket and s.mem.enemy and not view.closest then
local home = s.mem.home or u
local dx, dy = util.direction(s.mem.enemy.x - home.x, s.mem.enemy.y - home.y)
local mid = util.between(home, s.mem.enemy) * 0.55
local side = h.side or 1
gx, gy = home.x + dx * mid - dy * 6 * side, home.y + dy * mid + dx * 6 * side
return gx, gy, role
end
local vx, vy = util.direction(plan.goal.x - s.center.x, plan.goal.y - s.center.y)
local lead, forward = nil, -math.huge
for _, t in ipairs(s.tanks) do
local projection = t.x * vx + t.y * vy
if projection > forward then lead, forward = t, projection end
end
if lead then
gx, gy = lead.x + vx * 5 - vy * 3 * h.side, lead.y + vy * 5 + vx * 3 * h.side
if view.closest and view.range < 7 then
local cx, cy = util.direction(view.closest.x - u.x, view.closest.y - u.y)
gx, gy = u.x + cx * 2 - cy * 5 * h.side, u.y + cy * 2 + cx * 5 * h.side
end
end
end
elseif role == "brawler" and info.infantry then
if s.center then
local vx, vy = util.direction(plan.goal.x - s.center.x, plan.goal.y - s.center.y)
local lead, forward = nil, -math.huge
for _, t in ipairs(s.tanks) do
local projection = t.x * vx + t.y * vy
if projection > forward then lead, forward = t, projection end
end
if lead then
gx, gy = lead.x + vx * 3 - vy * 2 * h.side, lead.y + vy * 3 + vx * 2 * h.side
else
gx, gy = s.center.x + vx * 4, s.center.y + vy * 4
end
end
elseif role == "brawler" then
local dx, dy = util.direction(target.x - u.x, target.y - u.y)
if plan.committed and s.center and not view.escape and view.range > 7 then
local ahead = (u.x - s.center.x) * dx + (u.y - s.center.y) * dy
if ahead > 7 and view.tanks == 0 then
gx, gy = s.center.x + dx * 4, s.center.y + dy * 4
elseif view.closest then
gx, gy = view.closest.x - dy * 2 * h.side, view.closest.y + dx * 2 * h.side
end
end
elseif role == "aa" or role == "medic" then
local rally = s.center or plan.stage
local dx, dy = util.direction(plan.goal.x - rally.x, plan.goal.y - rally.y)
gx, gy = rally.x - dx * 3, rally.y - dy * 3
elseif role == "artillery" then
local rally = s.center or plan.stage
local dx, dy = util.direction(plan.goal.x - rally.x, plan.goal.y - rally.y)
gx, gy = rally.x - dx * 1, rally.y - dy * 1
end
return gx, gy, role
end
function tac.unitIntent(u, s, plan, fam, sqInfo, focusAlloc)
local h = s.mem.units[u.id]
if not h then return end
local age = s.frame - h.sent
local orders = s.orders[u.id]
if not orders or age < 12 then return end
if h.scoutFrame==s.frame then
local best,score,intercept
for _,a in ipairs(orders) do
if a.kind=='attack' then
local e=s.enemy[a.target]
if e and K.engineers[e.type] and
(util.between(u,e)<9 or util.between(e,s.mem.home)<16) then intercept=a end
if e and K.targetClass(e)=='inf' and util.between(u,e)<8 then
for _,eng in ipairs(s.units) do
if s.engineers[eng.id] and util.between(eng,e)<9 then intercept=intercept or a break end
end
end
elseif a.kind=='move' then
local v=util.between(u,h.scoutGoal)-util.dist(a.x,a.y,h.scoutGoal.x,h.scoutGoal.y)
local visited=h.visits[util.cell(a.x,a.y)]
if visited and s.frame-visited<180 then v=v-5 end
if not score or v>score then best,score=a,v end
end
end
if intercept then
if h.target~=intercept.target or age>100 then return intercept,145 end
elseif best and (not h.dst or util.between(u,h.dst)<2 or s.frame-h.moved>44 or age>96) then
return best,136
end
return
end
if s.engineers[u.id] then return lift.walk(u,s,h) end
if s.medics[u.id] then return repairAI(u, s, plan, orders, h, fam) end
local info = (u.id==s.gunCar and s.gunProfile) or K.units[u.type]
if not info then
local best,score
for _,a in ipairs(orders) do
local e=a.kind=='attack' and s.enemy[a.target]
if e then
local v=85-util.between(u,e)*0.8+(100-(e.health or 100))*0.2
if not score or v>score then best,score=a,v end
elseif a.kind=='attack_move' and age>=48 then
local goal=plan.committed and plan.goal or plan.stage
local gain=util.between(u,goal)-util.between(a,goal)
if gain>1 and (not score or 40+gain>score) then best,score=a,40+gain end
end
end
if best and not (best.target and h.target==best.target and age<120) then return best,score end
return
end
local role = info.role
if role == "miner" then
if u.type == "SMIN" then
local ore = s.mem.expansionOre or s.mem.oreCentroid
local best,dist
for _,a in ipairs(orders) do
if a.kind == "deploy" and (not ore or util.between(u,ore) < 7 or age > 180 and s.frame-h.moved > 150) then return a,117 end
if a.kind == "move" and ore and age > 60 then
local d=util.dist(a.x,a.y,ore.x,ore.y)
if d+1<util.between(u,ore) and (not dist or d<dist) then best,dist=a,d end
end
end
if best then return best,65 end
end
if age >= 40 then
local threat, td2, crushableCount, cx, cy = nil, 144, 0, 0, 0
for _, e in ipairs(s.contacts) do
if e.category ~= "building" then
local einfo = K.units[e.type]
local d2 = util.dist2(u.x, u.y, e.x, e.y)
local harmless = false
if e.category == "infantry" and einfo then
local vsArm = (einfo.vs and einfo.vs.arm) or 0
if vsArm < 2 and einfo.crushable ~= false then
if d2 <= 100 then crushableCount, cx, cy = crushableCount + 1, cx + e.x, cy + e.y end
harmless = true
elseif einfo.role == "flanker" and einfo.crushable == false then
harmless = true
end
end
if not harmless and d2 < td2 then threat, td2 = e, d2 end
end
end
if not threat then
for _, e in ipairs(s.contacts) do
if e.category == "vehicle" or e.category == "aircraft" then
local d2 = util.dist2(u.x, u.y, e.x, e.y)
if d2 < 225 and (not threat or d2 < td2) then threat, td2 = e, d2 end
end
end
end
if not threat and crushableCount >= 2 then
cx, cy = cx / crushableCount, cy / crushableCount
local dx, dy = util.direction(cx - u.x, cy - u.y)
for _, a in ipairs(orders) do
if a.kind == "move" and a.x then
local along = (a.x - u.x) * dx + (a.y - u.y) * dy
local toC = util.dist(a.x, a.y, cx, cy)
if along > 1 and toC < 4 then
return a, 120 - toC
end
end
end
end
local home = s.mem.home
if threat and home and util.between(u, home) > 5 then
local trigger = threat.category == "infantry" and 100 or 150
if td2 <= trigger then
local bestEsc, bestEscScore
for _, a in ipairs(orders) do
if a.kind == "move" then
local gain = util.dist(threat.x, threat.y, a.x, a.y) - util.dist(threat.x, threat.y, u.x, u.y)
local homeGain = util.between(u, home) - util.dist(a.x, a.y, home.x, home.y)
local score = gain + homeGain * 1.5
if gain > 0.5 and (not bestEscScore or score > bestEscScore) then
bestEsc, bestEscScore = a, score
end
end
end
if bestEsc and bestEscScore > 2 then
return bestEsc, 118 - util.between(u, home)
end
end
end
end
return
end
if role == "mcv" or role == "economy" or role == "spy" then return end
if role == "agent" then return end -- engineers handled above; spies TODO
local nearest2, danger, closest, nearby = 1000 * 1000, 0, nil, {}
local localTanks = 0
for _, t in ipairs(s.tanks) do
if t.id ~= u.id and util.dist2(t.x, t.y, u.x, u.y) < 81 then localTanks = localTanks + 1 end
end
for _, e in ipairs(s.contacts) do
local d2 = util.dist2(u.x, u.y, e.x, e.y)
if d2 < 121 then
local einfo = K.units[e.type]
local isMiner = einfo and einfo.role == "miner"
local binfo = K.bldgs[e.type]
local hardpoint = binfo and binfo.kind == "defense"
if not isMiner and (e.category ~= "building" or hardpoint) then
nearby[#nearby + 1] = e
if d2 < nearest2 then nearest2, closest = d2, e end
if d2 < 49 then
danger = danger + (hardpoint and 2 or e.category == "vehicle" and 1.2 or 0.45)
end
end
end
end
local nearest = math.sqrt(nearest2)
local dog = role == "flanker"
local armor = role == "brawler" and not info.infantry
local flak = role == "aa"
local friends = localTanks + (armor and 1 or 0)
local myRange = (info.range or 5)
local outranged, armorSpecNear = 0, 0
local assaulting = plan.committed and sqInfo and sqInfo.stance == "assault"
for _, e in ipairs(nearby) do
local erange
local einfo = K.units[e.type]
if e.category == "building" then
local binfo = K.bldgs[e.type]
if binfo and binfo.powered and binfo.vs and (binfo.vs.arm or 0) >= 2
and not assaulting then
erange = binfo.range
end
else
erange = einfo and einfo.range or 4
end
if erange and erange > myRange + 1.5 then
local d = util.between(u, e)
if d <= erange + 1 then outranged = outranged + 1 end
end
if e.type == "TNKD" or e.type == "TTNK" then
if util.between(u, e) <= 8 then armorSpecNear = armorSpecNear + 1 end
end
end
local chronicWound = h.hp <= 30 and nearest <= 9
local wounded = (h.hp <= (flak and 55 or 40) and s.frame - h.hit <= 48 and nearest <= 7)
or chronicWound
local kiteBar = assaulting and 2 or 1
local kited = armor and outranged >= kiteBar and friends < outranged + 1
local outgunned = armor and armorSpecNear >= 2 and friends < armorSpecNear * 1.5
local isolated = armor and danger > math.max(2.5, friends * 1.6) and s.frame - h.hit <= 32
local smallArms = info.infantry and (info.vs and (info.vs.arm or 0) < 2)
local armorNear = 0
if smallArms then
for _, e in ipairs(nearby) do
if e.category == "vehicle" and util.between(u, e) <= 7 then
armorNear = armorNear + 1
end
end
end
local infFlee = smallArms and armorNear >= 1
local squadFlee = false
if sqInfo and sqInfo.squad then
local squadmate = sqInfo.squad
if squadmate.stance ~= "defense" and nearest < 6 and closest then
local fight = squadmate.fightVerdict
if fight == false then squadFlee = true end
end
end
local escape = wounded or isolated or squadFlee or kited or outgunned or infFlee
local view = { closest = closest, range = nearest, tanks = localTanks, escape = escape }
local gx, gy = roleGoal(u, s, plan, h, view, fam, sqInfo)
local movement = (dog or escape or role == "aircraft") and "move" or "attack_move"
local attack, shot, move, step
local progress = util.dist(u.x, u.y, gx, gy)
local inMotion = h.dst and (h.dst.x ~= u.x or h.dst.y ~= u.y)
and age < 68 and s.frame - h.moved < 24
local ongoing = h.target and s.enemy[h.target]
local keepShot = ongoing and util.between(u, ongoing) < (dog and 2.5 or 6.3) and age < 135
local fireTargetNear = false
if armor and not escape then
for _, e in ipairs(s.contacts) do
if e.category ~= "building" then
local eff = 1
if e.category == "infantry" then eff = info.vs and info.vs.inf or 1
elseif e.category == "vehicle" then eff = info.vs and info.vs.arm or 1
elseif e.category == "aircraft" then eff = info.vs and info.vs.air or 0 end
if eff > 0 and util.between(u, e) <= (info.range or 5) then
fireTargetNear = true
break
end
end
end
end
if armor and not escape and not fireTargetNear and age >= 30 and nearest <= 2.5 then
local crush, crushRank
for _, a in ipairs(orders) do
if a.kind == "move" and a.x then
for _, e in ipairs(s.contacts) do
if e.category == "infantry" then
local einfo = K.units[e.type]
if not (einfo and einfo.crushable == false)
and util.dist(a.x, a.y, e.x, e.y) < 1.5 then
local r = 122 - util.between(u, e) * 2
if not crushRank or r > crushRank then crush, crushRank = a, r end
break
end
end
end
end
end
if crush then return crush, crushRank end
end
if u.type == "GGI" and not (h.deployedAt and s.frame - h.deployedAt < 480) then
local deployNow = false
for _, e in ipairs(s.contacts) do
local airborne = e.category == "aircraft" or e.type == "JUMPJET" or e.type == "COSMO"
if e.category == "vehicle" or e.category == "building" or airborne then
if util.between(u, e) <= 9 then
deployNow = true
break
end
end
end
if deployNow and not escape then
for _, a in ipairs(orders) do
if a.kind == "deploy" then return a, 96 end
end
end
end
for _, a in ipairs(orders) do
if a.kind == "attack" and not (escape and dog and nearest > 3) then
local e = s.enemy[a.target]
if e then
local d = util.between(u, e)
local einfo = K.units[e.type]
local binfo = K.bldgs[e.type]
local usable
if dog then
usable = e.category == "infantry" and d <= 15
and not (einfo and einfo.crushable == false and e.type ~= "ENGINEER")
else
local myRange = info.range or 5
usable = role == "aircraft" or d <= myRange + 1.2 or
(e.category == "building" and (plan.committed or sqInfo and sqInfo.stance == "harass"))
end
local eff=K.effect(info,e)
if eff==0 then usable=false end
if usable then
local rank = 73 + (eff-1)*5 + (100 - (e.health or 100)) * 0.24 - d * 1.2
if d <= (info.range or 5) then rank = rank + 10 end -- in-range bonus
if focusAlloc then
local committed = focusAlloc[e.id] or 0
if committed > 0 and committed < 60 then
rank = rank + 10  -- pile onto a half-killed target
end
end
if dog then
rank = rank + 28
if einfo and einfo.crushable == false then rank = rank - 40 end
if e.type == "GGI" or e.type == "CLEG" or e.type == "E2" then rank = rank + 22 end
elseif armor then
rank = rank + (e.category == "vehicle" and 20 or e.category == "infantry" and -9
or 5)
if e.category == "infantry" then
if e.type == "GGI" or e.type == "FLAKT" then
rank = rank + 34
elseif e.type == "E1" or e.type == "E2" then
rank = rank - 14
end
end
if binfo then
local kv = K.killValue[e.type]
if kv then rank = rank + math.min(16, kv * 0.5) end
if binfo.kind == "defense" then rank = rank + 10 end
end
if einfo and einfo.role == "miner" then rank = rank + 26 end
elseif role == "aircraft" then
rank = rank + math.min(38,d)*0.95
if e.category == "building" then rank=rank+(K.killValue[e.type] or 10)*0.65 end
if u.type == 'JUMPJET' and einfo and (einfo.vs.air or 0)>0 then rank=rank+18 end
elseif flak then
rank = rank + (e.category == "aircraft" and 29 or e.category == "infantry" and 18 or -26)
elseif role == "artillery" then
rank = rank + (e.category == "building" and 26 or -20)
if binfo then
local kv = K.killValue[e.type]
if kv then rank = rank + math.min(20, kv * 0.6) end
end
end
if K.engineers[e.type]
and s.mem.home and util.between(e,s.mem.home) < 20 then rank=rank+55 end
if ongoing and e.id == ongoing.id and age < 135 then rank = rank + 14 end
if keepShot and e.id ~= ongoing.id and (ongoing.health or 100) < 40 then rank = rank - 24 end
if not shot or rank > shot then attack, shot = a, rank end
end
end
elseif a.kind == movement and a.x then
local targetInRange = false
if not escape and not dog then
for _, e in ipairs(nearby) do
local eff=K.effect(info,e)
if eff > 0 and util.between(u, e) <= (info.range or 5) then
targetInRange = true
break
end
end
end
if escape or (not inMotion and not keepShot and age >= 24 and not targetInRange) then
local x, y = a.x, a.y
local gain = progress - util.dist(x, y, gx, gy)
if not escape and not dog then
for _, e in ipairs(nearby) do
local einfo2 = K.units[e.type]
if einfo2 and einfo2.role == "miner" then
local d = util.between(u, e)
if d <= (info.range or 5) + 2.5 then
local closing = d - util.dist(x, y, e.x, e.y)
if closing > 0.5 then
gain = gain + closing * 3
end
end
end
end
end
local trivial = not escape and gain <= 1.5 and progress < 7
if not escape and h.dst and age < 96
and util.dist(x, y, h.dst.x, h.dst.y) < 3 then
trivial = true
end
local rank = 34 + gain * 4.8 + math.min(18, age * 0.12)
if trivial then rank = -100 end
local visited = h.visits[util.cell(x, y)]
if visited and s.frame - visited < 155 then rank = rank - 21 end
if escape and closest then
local away = 1000
for _, e in ipairs(nearby) do away = math.min(away, util.dist(x, y, e.x, e.y)) end
rank = 64 + (away - nearest) * 13 + math.min(12, age * 0.1)
if away <= nearest + 0.5 then rank = rank - 45 end
if plan.cannon and away > nearest then
rank = rank + math.min(15, math.max(0, util.between(u, plan.cannon) - util.dist(x, y, plan.cannon.x, plan.cannon.y)) * 3)
end
if armor and away > nearest then
for _, r in ipairs(s.repairers) do
if util.between(u, r) < 12 then
rank = rank + math.min(12, math.max(0, util.between(u, r) - util.dist(x, y, r.x, r.y)) * 2.4)
break
end
end
end
elseif dog and closest and nearest < 7 then
local d = util.dist(x, y, closest.x, closest.y)
rank = rank + 15 - math.abs(d - 4) * 6
if d < 2 then rank = rank - 24 end
end
if info.crusher then
for _, e in ipairs(nearby) do
if e.category == "infantry" then
local einfo = K.units[e.type]
if not (einfo and einfo.crushable == false) then
if util.dist(x, y, e.x, e.y) < 1.5 then rank = rank + 16 end
end
end
end
end
for _, t in ipairs(s.tanks) do
if t.id ~= u.id and util.dist(x, y, t.x, t.y) < 2 then rank = rank - 4 end
end
if not step or rank > step then move, step = a, rank end
end
end
end
if attack and shot > 58 and (not step or shot >= step) then
if attack.target == h.target and age < 135 then return end
return attack, shot
end
if move and step > 43 then return move, step end
end
return tac
end

__modules["tac.engineer_lift"] = function()
local U=require('lib.util')
local K=require('lib.knowledge')
local L={}
local function offer(s,id,kind,target)
if kind=='unload' then return s.unloads[id] end
if kind=='capture' or kind=='board' or kind=='repair_vehicle' then
local row=(kind=='capture' and s.captures or kind=='board' and s.boards or s.repairs)[id]
if row then
if target then return row[target] end
local _,a=next(row); return a
end
return
end
for _,a in ipairs(s.orders[id] or {}) do
if a.kind==kind and (not target or a.target==target) then return a end
end
end
local function drive(s,u,p,urgent)
local h=s.mem.units[u.id]
if not urgent and (s.frame-h.sent<60 or (h.dst and U.between(u,h.dst)>1 and s.frame-h.moved<42 and s.frame-h.sent<100)) then return end
local best,score
for _,a in ipairs(s.orders[u.id] or {}) do
if a.kind=='move' then
local n=-U.between(a,p)
local visit=h.visits[U.cell(a.x,a.y)]
if visit and s.frame-visit<180 then n=n-3 end
if not score or n>score then best,score=a,n end
end
end
return best
end
local function exposed(s,a,b,armored)
local dx,dy=b.x-a.x,b.y-a.y
local den=math.max(1,dx*dx+dy*dy)
for _,t in ipairs(s.guards) do
if (not armored and t.antiInf) or (armored=='air' and (t.antiAir or 0)>0) or (armored==true and t.antiArmor) then
local f=math.max(0,math.min(1,((t.x-a.x)*dx+(t.y-a.y)*dy)/den))
if U.dist2(a.x+dx*f,a.y+dy*f,t.x,t.y)<t.r2 then return true end
end
end
return false
end
local function finish(s,delay)
s.mem.lift=nil
s.mem.liftAfter=s.frame+delay
end
local function value(e)
local b=K.bldgs[e.type]
return K.siteValue[e.type] or (b and K.captureValue[b.kind]) or (e.canCapture and 18)
end
local function targetFor(s,from,eng,walking)
local best,score
for _,e in pairs(s.liftTargets) do
local claim=e.site and s.siteClaims[e.site]
local h=eng and s.mem.units[eng]
if (not claim or claim==eng) and (not walking or e.report or e.id and offer(s,eng,'capture',e.id) or h and h.site and h.site==e.site) then
local d=U.between(from,e)
local n=value(e)-0.7*d
if e.production and s.frame<3600 and d<38 then n=n+22 end
if h and h.site and h.site==e.site then n=n+7 end
if h and h.target and h.captureSite==U.cell(e.x,e.y) then n=n+9+(d<13 and 18 or 0) end
if walking and d<15 then n=n+1.4*(15-d) end
if s.captureClaims and s.captureClaims[e.id] and s.captureClaims[e.id]~=eng then n=n-25 end
if (not score or n>score or (n==score and U.cell(e.x,e.y)<U.cell(best.x,best.y))) and not exposed(s,walking and from or e,e,false) then best,score=e,n end
end
end
return best
end
function L.prepare(s,mem,fam)
s.guards,s.liftTargets={},{}
local function observe(e,canCapture)
local site=s.siteAlias[e.id]
if (value(e) or canCapture) and (e.category=='building' or site or canCapture) then
local bi=K.bldgs[e.type]
s.liftTargets[U.cell(e.x,e.y)]={id=e.id,type=e.type,x=e.x,y=e.y,site=site and site.key,canCapture=canCapture,production=bi and (bi.kind=='conyard' or bi.kind=='production')}
end
end
for _,e in ipairs(s.contacts) do
observe(e)
local b,ui=K.bldgs[e.type],K.units[e.type]
local range,anti
if b and b.kind=='defense' then
range,anti=b.range or 6,(b.vs and b.vs.arm or 0)>=2
elseif ui and ((ui.vs.inf or 0)>0 or (ui.vs.arm or 0)>0 or (ui.vs.air or 0)>0) then
range,anti=math.max(2,ui.range or 4),(ui.vs.arm or 0)>=2
elseif ui and ui.crusher then
range,anti=0.5,false
elseif not ui and not b and (e.category=='vehicle' or e.category=='infantry') then
range,anti=4,e.category=='vehicle'
end
local vs=(ui or b or {}).vs
if range then s.guards[#s.guards+1]={x=e.x,y=e.y,r2=(range+1)^2,antiInf=not vs or (vs.inf or 0)>0 or anti or range==0.5,antiArmor=anti,antiAir=vs and vs.air} end
end
for _,p in pairs(mem.sites) do if p.owner=='neutral' and p.alias then observe({id=p.alias,type=p.type,x=p.x,y=p.y}) end end
for k,p in pairs(mem.enemyBldgs) do
local bi=K.bldgs[p.type]
if not s.liftTargets[k] and bi and (bi.kind=='conyard' or bi.kind=='production') and s.frame-p.frame<920 then
s.liftTargets[k]={type=p.type,x=p.x,y=p.y,production=true,report=true}
end
end
for _,row in pairs(s.captures) do
for id in pairs(row) do local obj=s.enemy[id] or s.neutral[id]; if obj then observe(obj,true) end end
end
local typ,cost
for t,cap in pairs(K.transport) do
if cap.buy and s.offered[t] and (not cost or cap.buy<cost) then typ,cost=t,cap.buy end
end
for _,p in ipairs(s.production) do
if K.transport[p.type] and p.state=='building' then s.liftETA=(100-(p.progress or 0))*4; break end
end
local home=mem.home or s.yard or s.mcv
if not home then return end
if s.frame<3600 then
local prizes,production=0,false
for _,e in pairs(s.liftTargets) do
if (e.production or e.site) and U.between(home,e)<38 and not exposed(s,home,e,false) then
production=production or e.production
prizes=prizes+1
if production and prizes>=2 then s.secondClaim=true;break end
end
end
end
local j=mem.lift
local car=j and s.own[j.car]
if j and not car then finish(s,300); return end
if not j then
if s.frame<(mem.liftAfter or 0) then return end
local best,passenger,goal,gain
local factory=typ and not next(s.carriers)
local estimated=targetFor(s,home,nil)
if factory and estimated and U.between(home,estimated)>20 and s.cash.credits>=900 then s.wantLift=typ end
for _,u in ipairs(s.units) do
if s.engineers[u.id] then
local e=targetFor(s,u,u.id)
if e then
local d=U.between(u,e)
local danger=exposed(s,u,e,false)
if factory and d>12 and (danger or d>18) then s.wantLift=typ end
for id,cap in pairs(s.carriers) do
local v=s.own[id]
local keepAA=v and s.air>0 and ((K.units[v.type] or {}).role=='aa') and (s.count[v.type] or 0)<2
if v and not keepAA and not (mem.gunner and mem.gunner.car==id) and v.mode~='repair' and not s.unloads[id] and
(offer(s,u.id,'board',id) or cap.seats and U.between(u,v)<12) and not exposed(s,u,v,false) then
local benefit=d-U.between(u,v)-cap.travel*U.between(v,e)-3+(danger and 14 or 0)
if exposed(s,v,e,cap.flies and 'air' or true) then benefit=benefit-80 end
if benefit>0 and d>5 and (not gain or benefit>gain) then best,passenger,goal,gain=v,u,e,benefit end
end
end
end
end
end
if not best then
for _,v in ipairs(s.units) do
if v.mode=='repair' and s.carriers[v.id] and not offer(s,v.id,'repair_vehicle') then
local e=targetFor(s,v,nil)
if e and U.between(v,e)<24 and not exposed(s,v,e,true) then
mem.lift={car=v.id,phase='drive',goal=e,since=s.frame};break
end
end
end
return
end
car=best
j={phase='pickup',eng=passenger.id,car=car.id,goal=goal,since=s.frame}
mem.lift=j
end
local eng=s.own[j.eng]
local current=s.liftTargets[U.cell(j.goal.x,j.goal.y)]
if current and current.type==j.goal.type then j.goal=current else current=nil end
local secure=current and not exposed(s,current,current,false)
if j.phase=='pickup' then
if not eng and j.boarded and (offer(s,car.id,'unload') or car.mode=='repair') then
j.phase,j.since='drive',s.frame
elseif not eng or not secure or s.frame-j.since>520 then
if eng and not secure then mem.units[eng.id].retreatUntil=s.frame+160 end
finish(s,300); return
end
end
if j.phase=='drive' then
local cap=s.carriers[car.id] or K.unknownTransport
if not secure or exposed(s,car,j.goal,cap.flies and 'air' or true) or (car.health or 100)<45 or s.frame-j.since>1200 then
j.phase='return'
end
elseif j.phase=='drop' then
if not eng then
for _,u in ipairs(s.units) do
if s.engineers[u.id] and not j.onFoot[u.id] and U.between(u,car)<=5 then eng,j.eng=u,u.id;break end
end
end
if eng then j.phase,j.since='capture',s.frame
elseif s.frame-j.since>150 then j.phase='return' end
end
if (j.phase=='drive' or j.phase=='return') and s.medics[car.id] then
local patient,score
for _,a in ipairs(s.orders[car.id] or {}) do
local v=a.kind=='repair_vehicle' and s.own[a.target]
if v and (v.health or 100)<80 and U.between(car,v)<14 and not exposed(s,car,v,true) then
local n=K.patientScore(v,U.between(car,v))
if not score or n>score then patient,score=v,n end
end
end
if patient and (j.phase=='return' or U.between(car,j.goal)>8 and score>28) then
j.patient=patient.id
elseif j.patient and offer(s,car.id,'repair_vehicle',j.patient) and s.own[j.patient] and (s.own[j.patient].health or 100)<95 and
U.between(car,s.own[j.patient])<15 and not exposed(s,car,s.own[j.patient],true) then
else j.patient=nil end
end
if j.phase=='capture' and (not eng or not secure or s.frame-j.since>220) then
if eng and not secure then mem.units[eng.id].retreatUntil=s.frame+160 end
finish(s,320)
end
end
function L.intent(u,s)
local j=s.mem.lift
if not j or (j.car~=u.id and j.eng~=u.id) then return false end
local a
if u.id==j.eng then
if j.phase=='pickup' and (not j.boarded or s.frame-j.boarded>140) then
a=offer(s,u.id,'board',j.car)
if not a and U.between(u,s.own[j.car])>3 then a=drive(s,u,s.own[j.car]) end
elseif j.phase=='capture' and U.between(u,j.goal)<=7 and not exposed(s,u,j.goal,false) then
if not j.captureSent or s.frame-j.captureSent>100 then a=offer(s,u.id,'capture',j.goal.id) end
end
elseif j.phase=='pickup' and not j.boarded and not offer(s,j.eng,'board',u.id) then
if s.frame-s.mem.units[u.id].born>150 then a=drive(s,u,s.own[j.eng]) end
elseif j.patient and (j.phase=='drive' or j.phase=='return') then
local h=s.mem.units[u.id]
if h.target~=j.patient or s.frame-h.sent>100 then a=offer(s,u.id,'repair_vehicle',j.patient) end
elseif j.phase=='drive' then
if j.goal.id and U.between(u,j.goal)<=3.8 and not exposed(s,u,j.goal,false) then a=offer(s,u.id,'unload') end
if not a then a=drive(s,u,j.goal) end
elseif j.phase=='return' then
if U.between(u,s.mem.home)>7 then a=drive(s,u,s.mem.home)
elseif u.mode=='repair' then finish(s,450) -- hand a loaded IFV back to repairAI
else a=offer(s,u.id,'unload'); if not a then finish(s,450) end end
end
return true,a,148
end
function L.walk(u,s,h)
local p=s.mem.sites[h.site]
local e=targetFor(s,u,u.id,true)
local prior=h.target and h.captureSite and (s.mem.enemyBldgs[h.captureSite] or s.mem.sites[h.captureSite])
if prior and s.frame-h.sent<420 and not s.enemy[h.target] and not s.siteAlias[h.target] and prior.owner~='own' and not exposed(s,u,prior,false) then
if not e or not e.production or U.between(u,prior)<12 then return end
end
if not e and p and p.owner~='own' then e=p end
if e and not exposed(s,u,e,false) and (s.frame>=(h.retreatUntil or 0) or U.between(u,e)<4) then
local alias=e.alias or e.id
local a=alias and offer(s,u.id,'capture',alias)
local eta=s.liftETA
if eta and U.between(u,e)>15 and eta<7*U.between(u,e) then return end
if a then
if h.target==alias and s.frame-h.sent<320 then return end
return a,139
end
if not alias and s.frame-h.sent>=45 then return drive(s,u,e),90 end
end
if (not e or exposed(s,u,e,false)) and s.repairCount==0 then
for _,a in ipairs(s.orders[u.id] or {}) do
local v=a.kind=='board' and s.own[a.target]
local cap=v and s.carriers[v.id]
if cap and cap.repairGunner and (s.air==0 or (s.count[v.type] or 0)>1) and not exposed(s,u,v,false) and not (s.mem.lift and s.mem.lift.car==v.id) then
for _,t in ipairs(s.units) do
if t.category=='vehicle' and (t.health or 100)<75 and U.between(t,v)<14 then
if h.target~=v.id or s.frame-h.sent>150 then return a,130 end
return
end
end
end
end
end
if (e and exposed(s,u,e,false)) or exposed(s,u,u,false) or (h.target and not e) then
h.retreatUntil=s.frame+120
end
if s.frame<(h.retreatUntil or 0) and (U.between(u,s.mem.home)>4 or h.target) then
return drive(s,u,s.mem.home,h.target~=nil),146
end
if not e and not h.target and s.frame>=(h.retreatUntil or 0) and s.frame<4200 then
local screen,score
for _,v in ipairs(s.units) do
local vh=s.mem.units[v.id]
if vh and vh.scoutGoal then
local d=U.between(v,s.mem.home)
if d>7 and (not score or d>score) then screen,score=v,d end
end
end
if screen and U.between(u,screen)>6 and not exposed(s,u,screen,false) then return drive(s,u,screen),78 end
end
end
function L.record(s,a)
local j=s.mem.lift
if not j then return end
if a.kind=='board' and a.unit==j.eng and a.target==j.car then j.boarded=s.frame end
if a.kind=='unload' and a.unit==j.car then
if j.phase=='return' then finish(s,450);return end
j.phase,j.since,j.onFoot='drop',s.frame,{}
for _,u in ipairs(s.units) do j.onFoot[u.id]=true end
end
if a.kind=='capture' and a.unit==j.eng then j.captureSent=s.frame end
end
return L
end

__modules["tac.gunners"] = function()
local K=require('lib.knowledge')
local U=require('lib.util')
local G={}
local function blastValue(s,e)
local cached=s.blastValues[e.id]
if cached~=nil then return cached end
s.blastValues[e.id]=0
if K.targetClass(e)=='air' then return nil end
local worth=0
for _,v in ipairs(s.contacts) do
if K.targetClass(v)~='air' and U.dist2(v.x,v.y,e.x,e.y)<=9 then
local info=K.units[v.type] or K.bldgs[v.type]
worth=worth+math.min(1200,info and info.cost or 200)*(v.category=='building' and .55 or .85)
end
end
if worth<1250 then return nil end
for _,b in ipairs(s.buildings) do if U.between(b,e)<6 then return nil end end
for _,v in ipairs(s.units) do if v.id~=s.gunCar and U.between(v,e)<6 then return nil end end
s.blastValues[e.id]=worth
return worth
end
local function fit(s,mode)
local p=K.gunnerModes[mode]
if p.blast then return s.blastPrize and 122 or 0 end
local m=s.threatMix
local n=m.inf+m.arm+m.air+math.min(2,m.bld)
if n==0 then return 0 end
local v=p.vs
return 55+26*((v.inf or 0)*m.inf+(v.arm or 0)*m.arm+(v.air or 0)*m.air+(v.bld or 0)*math.min(2,m.bld))/n+math.min(p.range,14)*.4
end
function G.prepare(s,mem)
s.blastValues={}
local j=mem.gunner
if j then
local car=s.own[j.car]
if not car or car.mode=='repair' then mem.gunner=nil; return end
if not j.loaded then
if j.sent and not s.own[j.man] and s.unloads[j.car] then j.loaded=true;j.lastPrize=s.frame
elseif not s.own[j.man] or s.frame-j.start>420 then mem.gunner=nil;mem.gunRetry=s.frame+240; return end
elseif s.own[j.man] then mem.gunner=nil; return end
s.gunCar=j.car
end
local fvOffered=s.offered.FV
local cars={}
for id,cap in pairs(s.carriers) do
if cap.repairGunner and not s.medics[id] and not s.unloads[id] and not (mem.lift and mem.lift.car==id) then cars[#cars+1]=s.own[id] end
end
local mixed=s.count.NACNST and s.count.GACNST
if not j and #cars==0 and not fvOffered and not mixed and not s.count.GACNST then return end
local blastPossible=mixed or j and K.gunnerModes[j.mode].blast or s.offered.IVAN or s.offered.CIVAN or s.offered.TERROR or s.count.IVAN or s.count.CIVAN or s.count.TERROR
if blastPossible then
for _,e in ipairs(s.contacts) do
local w=blastValue(s,e)
if w and w>0 then s.blastPrize=w; break end
end
end
if j then return end
if mem.gunRetry and s.frame<mem.gunRetry then return end
local best,score,buy,price,buyScore
for t,mode in pairs(K.gunnerMode) do if s.count[t] or s.offered[t] then
local v=fit(s,mode)
if s.air>0 and (s.count.FV or 0)<=1 and not K.gunnerModes[mode].vs.air then v=0 end
if v>=96 then
for _,u in ipairs(s.units) do if u.type==t then
for _,car in ipairs(cars) do
local a=(s.boards[u.id] or {})[car.id]
local n=v-U.between(u,car)*1.2
if a and n>80 and (not score or n>score) then
best,score={car=car.id,man=u.id,mode=mode,start=s.frame},n
end
end
if #cars==0 and fvOffered and (s.count.FV or 0)==0 and v>108 and (not buyScore or v>buyScore) then buy,price,buyScore='FV',600,v end
end end
local ui=K.units[t]
if #cars>0 and ui and s.offered[t] and not s.count[t] and v>108 and (not buyScore or v>buyScore) then buy,price,buyScore=t,ui.cost,v end
end
end end
local hulls=(s.count.FV or 0)+(s.queued.FV or 0)
if not best and #cars==0 and mixed and s.blastPrize and fvOffered and s.offered.IVAN and hulls<2 and s.cash.credits>=2600 then
if not s.count.IVAN and not s.queued.IVAN then buy,price='IVAN',K.units.IVAN.cost
elseif s.count.IVAN and not s.queued.FV then buy,price='FV',K.transport.FV.buy end
end
if best then mem.gunner=best; s.gunCar=best.car
elseif buy and s.cash.credits>=price+800 then s.gunBuy,s.gunCost=buy,price
elseif s.cash.credits>=2500 and s.count[mem.faction.factory] then
for _,path in ipairs(K.mixedTech) do
local demand=path.mode and (#cars>0 or fvOffered) and fit(s,path.mode)>104 or
not path.mode and (s.count.IVAN or s.count.SHK or s.count.VIRUS)
if path.yard~=mem.faction.yard and s.count[path.yard] and demand and not s.offered[path.product] then
for _,t in ipairs(path.needs) do
if not s.count[t] and (s.offered[t] or s.queued[t]) then
if not s.queued[t] then s.gunBuy,s.gunCost=t,K.bldgs[t].cost end
break
end
end
if s.gunBuy then break end
end
end
end
end
function G.intent(s,u)
local j=s.mem.gunner
if not j then return false end
if not j.loaded then
if u.id==j.car then return true end
if u.id==j.man then
local a=(s.boards[u.id] or {})[j.car]
return true,(not j.sent or s.frame-j.sent>140) and a or nil,138
end
return false
end
if u.id~=j.car then return false end
local profile=K.gunnerModes[j.mode]
local best,score
local h=s.mem.units[u.id]
for _,a in ipairs(s.orders[u.id] or {}) do
local e=a.kind=='attack' and s.enemy[a.target]
if e and K.effect(profile,e)>0 then
local d=U.between(u,e)
local worth=profile.blast and blastValue(s,e) or 0
if not profile.blast or worth and worth>=1250 then
local n=88+K.effect(profile,e)*8+math.min(32,(worth or 0)/85)+(100-(e.health or 100))*.18-d*.65
if n>60 and (not score or n>score) then best,score=a,n end
end
end
end
if best then
j.lastPrize=s.frame
if best.target==h.target and s.frame-h.sent<120 then return true end
return true,best,score
end
if profile.blast and h.target and s.enemy[h.target] and (blastValue(s,s.enemy[h.target]) or 0)>=1250 then return true end
if profile.blast and (h.target or s.frame-(j.lastPrize or s.frame)>200) then
if U.between(u,s.mem.home)<7 and s.frame-j.lastPrize>200 and s.unloads[u.id] then
local clear=true
for _,e in ipairs(s.contacts) do if U.between(u,e)<9 then clear=false;break end end
if clear then return true,s.unloads[u.id],132 end
end
if not h.target and s.frame-h.sent<90 then return true end
local back,dist
for _,a in ipairs(s.orders[u.id] or {}) do
if a.kind=='move' then
local d=U.between(a,s.mem.home)
if not dist or d<dist then back,dist=a,d end
end
end
return true,back,145
end
if not profile.blast then
s.gunProfile={role='brawler',range=profile.range,vs=profile.vs,cost=600}
return false
end
return true
end
function G.record(s,a)
local j=s.mem.gunner
if not j then return end
if a.kind=='board' and a.unit==j.man and a.target==j.car then j.sent=s.frame end
if a.kind=='unload' and a.unit==j.car then s.mem.gunner=nil;s.mem.gunRetry=s.frame+400 end
end
return G
end

local util = require("lib.util")
local K = require("lib.knowledge")
local state = require("lib.state")
local macro = require("lib.macro")
local ops = require("lib.ops")
local sq = require("lib.squad")
local tac = require("tac")
local mem = state.newMemory()
local objectives = require('lib.objectives')
local lift = require('tac.engineer_lift')
local gunners = require('tac.gunners')
return function(api)
local now = api.frame()
local cadence=now>15000 and 40 or now>5000 and 24 or 0
if mem.lastDecision and now-mem.lastDecision < cadence then return nil end
mem.lastDecision = now
local s = state.fold(api, mem)
if not s then return nil end
s.mem = mem
if not mem.faction then return nil end
if not s.rally then return nil end
local fam = mem.faction
ops.update(s, mem)
lift.prepare(s,mem,fam)
gunners.prepare(s,mem)
local plan = macro.plan(s, api, mem, fam)
if not plan then return nil end
objectives.scouts(s,mem,fam,api)
local squads = sq.assign(s, mem, plan)
local unitSquad = {}
if squads then
for _, group in pairs(squads) do
if #group.ids > 0 then
local cx, cy, n = 0, 0, 0
for _, id in ipairs(group.ids) do
local m = s.own[id]
if m then cx, cy, n = cx + m.x, cy + m.y, n + 1 end
end
if n > 0 then
cx, cy = cx / n, cy / n
group.fightVerdict = sq.shouldFight(group.ids, s, mem, cx, cy, group.stance)
end
end
for _, id in ipairs(group.ids) do
unitSquad[id] = { squad = group, stance = group.stance }
end
end
end
local focusAlloc = {}
s.captureClaims = {}
for _, u in ipairs(s.units) do
local h = mem.units[u.id]
if s.engineers[u.id] and h.target and s.frame-h.sent < 420 then
s.captureClaims[h.target] = u.id
end
end
local bids = {}
if plan.build then
bids[#bids + 1] = { action = plan.build, priority = plan.priority }
end
if not mem.holdCtl then mem.holdCtl = {} end
local critCash = 420
local savingsActive = (plan.savingGoal or 0) > 0 and s.cash.credits < (plan.savingGoal or 0)
local richCash = 1500
local buildingBuilding, unitBuilding = nil, false
for _, p in ipairs(s.production) do
local isBldgRow = p.category == "building" or p.category == "defense"
if isBldgRow and p.state == "building" then
buildingBuilding = p
elseif not isBldgRow and (p.state == "building" or p.state == "paused") then
unitBuilding = true
end
end
local invCount = 0
if mem.home then
for _, e in ipairs(s.contacts or {}) do
if e.category ~= "building" and util.between(e, mem.home) < 16 then
invCount = invCount + 1
end
end
end
if invCount >= 3 and s.cash.credits < critCash and buildingBuilding and unitBuilding then
for _, a in ipairs(api.actions("hold")) do
if a.kind == "hold" and a.category == "building"
and a.type == buildingBuilding.type then
bids[#bids + 1] = { action = a, priority = 115 }
mem.holdCtl[a.type] = s.frame
util.log(api, "hold", a.type, "cash", s.cash.credits)
break
end
end
end
if (buildingBuilding and s.cash.credits < 500) or savingsActive then
local heldTypes = {}
for _, p in ipairs(s.production) do
local isBldgRow = p.category == "building" or p.category == "defense"
if not isBldgRow and p.state == "building" and not heldTypes[p.type] then
local uinfo = K.units[p.type]
local exempt = uinfo and uinfo.role == "miner"
if not exempt then
for _, a in ipairs(api.actions("hold")) do
if a.kind == "hold" and a.category == p.category
and a.type == p.type then
bids[#bids + 1] = { action = a, priority = 114 }
mem.holdCtl[a.type] = s.frame
heldTypes[p.type] = true
util.log(api, "hold-save", a.type, "cash", s.cash.credits)
break
end
end
end
end
end
end
if s.cash.credits < 1100 and fam then
local headType, headProgress, headIsMiner = nil, 0, false
local headCategory = "vehicle"
for _, p in ipairs(s.production) do
if p.category == "vehicle" and p.state == "paused" then
headType, headProgress = p.type, p.progress or 0
headIsMiner = K.units[p.type] and K.units[p.type].role == "miner"
break
end
end
if not headType then
for _, p in ipairs(s.production) do
if p.category == "infantry" and p.state == "paused" then
headType, headProgress = p.type, p.progress or 0
headCategory = "infantry"
break
end
end
end
if headType and mem.holdCtl and mem.holdCtl[headType]
and s.frame - mem.holdCtl[headType] < 1000 then
headType = nil
end
local minerCount = s.count[fam.miner] or 0
if headType and not headIsMiner and headProgress < 65
and minerCount < 4 and (s.count[fam.factory] or 0) > 0 then
for _, a in ipairs(api.actions("cancel")) do
if a.kind == "cancel" and a.type == headType and a.category == headCategory then
bids[#bids + 1] = { action = a, priority = 124 }
mem.holdCtl[headType] = nil
util.log(api, "cancel-starved", headType, headProgress, "cash", s.cash.credits)
break
end
end
end
end
if s.contacts and #s.contacts > 0 then
local invasionCount = 0
if mem.home then
for _, e in ipairs(s.contacts or {}) do
if e.category ~= "building" and util.between(e, mem.home) < 16 then
invasionCount = invasionCount + 1
end
end
end
if invasionCount >= 3 then
for _, p in ipairs(s.production) do
if p.category == "building" and p.state == "paused" then
local pinfo = K.bldgs[p.type]
local luxury = pinfo and pinfo.kind ~= "power"
and pinfo.kind ~= "refinery" and pinfo.kind ~= "production"
and pinfo.kind ~= "conyard"
if luxury and (mem.armorSpecHigh or 0) >= 2
and (p.type == fam.radar or p.type == fam.tech) then
luxury = false
end
if luxury then
for _, a in ipairs(api.actions("cancel")) do
if a.kind == "cancel" and a.type == p.type and a.category == "building" then
bids[#bids + 1] = { action = a, priority = 123 }
util.log(api, "cancel-tech", p.type, p.progress or 0, "cash", s.cash.credits,
"rec", mem.recovering and 1 or 0, "inv", invasionCount)
break
end
end
break
end
end
end
end
end
local resumeAt = math.max(700, (plan.savingGoal or 0) - 200)
if s.cash.credits >= richCash or s.cash.credits >= resumeAt then
for typeId, heldFrame in pairs(mem.holdCtl) do
if heldFrame ~= s.frame then
local uinfo = K.units[typeId]
local savingsBlocked = savingsActive and uinfo and uinfo.role ~= "miner"
local serializeBlocked = buildingBuilding and uinfo and uinfo.role ~= "miner"
and s.cash.credits < 500
local isBuilding = K.bldgs[typeId] ~= nil
if not ((savingsBlocked or serializeBlocked) and not isBuilding) then
for _, a in ipairs(api.actions("resume")) do
if a.kind == "resume" and a.type == typeId then
bids[#bids + 1] = { action = a, priority = 100 }
mem.holdCtl[typeId] = nil
util.log(api, "resume", typeId, "cash", s.cash.credits)
break
end
end
end
end
end
end
if s.mcv and not s.yard and not (plan.build and plan.build.kind == "deploy") then
local h = mem.units[s.mcv.id]
if h and s.frame-h.sent >= 50 and (not h.dst or s.frame-h.moved > 75 or util.between(s.mcv,h.dst)<1.5) then
local ground={}
for _,p in ipairs(api.terrain()) do ground[util.cell(p.x,p.y)]=p.kind end
for _, a in ipairs(s.orders[s.mcv.id] or {}) do
if a.kind == "move" then
local rank=86
for x=a.x-1,a.x+2 do for y=a.y-1,a.y+2 do
local k=ground[util.cell(x,y)]
rank=rank+(k==0 and 2 or k==nil and -2 or 0)
end end
if h.visits[util.cell(a.x, a.y)] then rank = rank - 20 end
bids[#bids + 1] = { action = a, priority = rank }
end
end
end
end
for _, a in ipairs(api.actions("repair")) do
local b = s.own[a.unit]
if b and b.health and b.health <= 55 and s.cash.credits >= 300 then
local binfo = K.bldgs[b.type]
local rank = (binfo and binfo.kind == "defense") and 96 or 88
bids[#bids + 1] = { action = a, priority = rank }
end
end
if (s.count[fam.yard] or 0)>1 and util.between(mem.home,s.rally)>=28 then
for _,a in ipairs(api.actions('sell')) do
local b=s.own[a.unit]
if b and b.type==fam.yard and util.between(b,mem.home)>24 then
bids[#bids+1]={action=a,priority=128}
break
end
end
end
do
local miners = 0
for _, u in ipairs(s.units) do
local ui = K.units[u.type]
if ui and ui.role == "miner" then miners = miners + 1 end
end
if miners == 0 and s.cash.credits < 1350 and mem.recovering then
local best, bestRank
local surplus = (s.cash.powerOutput or 0) - (s.cash.powerDrain or 0)
for _, a in ipairs(api.actions("sell")) do
local binfo = K.bldgs[a.type]
local rank = 0
if binfo then
if binfo.kind == "radar" or binfo.kind == "tech" or binfo.kind == "repair" then
rank = 100 + (binfo.cost or 0) / 50  -- radar/depot/tech: pure luxury
elseif binfo.kind == "power" and surplus > 150 then
rank = 40  -- surplus power only; a browned-out base builds nothing
elseif binfo.kind == "defense" then
rank = 30
end
end
if not bestRank or rank > bestRank then best, bestRank = a, rank end
end
if best and bestRank > 0 then
bids[#bids + 1] = { action = best, priority = 119 }
util.log(api, "scorched-sell", best.type, "cash", s.cash.credits)
end
end
end
for _, u in ipairs(s.units) do
local handled,a,p=lift.intent(u,s)
if not handled then handled,a,p=gunners.intent(s,u) end
if not handled then a,p=tac.unitIntent(u, s, plan, fam, unitSquad[u.id], focusAlloc) end
if a then bids[#bids + 1] = { action = a, priority = p } end
if a and a.kind == "attack" then focusAlloc[a.target] = (focusAlloc[a.target] or 0) + 20 end
if a and a.kind == "capture" then s.captureClaims[a.target] = u.id end
end
for _, a in ipairs(api.actions("harvest")) do
local u = s.own[a.unit]
local h = mem.units[a.unit]
if u and h then
if h.lastX == nil then
h.lastX, h.lastY = u.x, u.y
elseif h.lastX ~= u.x or h.lastY ~= u.y then
h.lastX, h.lastY, h.lastMove = u.x, u.y, s.frame
end
local idle = h.lastMove and (s.frame - h.lastMove) or 1000
if idle >= 120 and s.frame - h.sent >= 120 then
bids[#bids + 1] = { action = a, priority = 20 }
end
end
end
if #bids == 0 then return nil end
table.sort(bids, function(a, b) return a.priority > b.priority end)
local cap = 1
if api.limits then
local lim = api.limits()
if lim and lim.maxOrdersPerStep then cap = math.max(1, lim.maxOrdersPerStep) end
end
local usedUnits, usedLanes = {}, {}
local out = {}
for _, bid in ipairs(bids) do
local a = bid.action
local key = a.unit
local laneKey
if not key and (a.kind == "produce" or a.kind == "place" or a.kind == "cancel"
or a.kind == "hold" or a.kind == "resume") then
laneKey = "lane:" .. (a.category or a.kind)
end
local blocked = key and usedUnits[key] or laneKey and usedLanes[laneKey]
if not blocked then
out[#out + 1] = a
if key then usedUnits[key] = true end
if laneKey then usedLanes[laneKey] = true end
if #out >= cap then break end
end
end
for _, a in ipairs(out) do
state.recordOrder(s, mem, a)
lift.record(s,a)
gunners.record(s,a)
end
for _, a in ipairs(out) do
if a.kind == "produce" or a.kind == "place" or a.kind == "hold" or a.kind == "resume" then
util.log(api, "f" .. s.frame, a.kind, a.type or a.unit or "?", "cash", s.cash.credits)
end
end
if s.frame % 480 == 0 then
util.log(api, "hb f" .. s.frame, "cash", s.cash.credits, "tanks", #s.tanks,
"units", #s.units, "save", plan.savingGoal or 0)
end
if cap > 1 and #out > 1 then
local ids = {}
for i, a in ipairs(out) do ids[i] = a.id end
return ids
end
return out[1].id
end
