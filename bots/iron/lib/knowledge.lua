-- lib.knowledge: static rules.md knowledge, hardcoded because the sandbox
-- cannot read files. Values verified against retail Yuri's Revenge
-- rulesmd.ini (extracted via vera20k extract-ini, see tools/ini-roster.py).
--
-- Schema units:  { role, cost, crushable, crusher, vs={inf,arm,bld,air},
--                  range, moveFire, speed }
--   role:    brawler|flanker|aa|artillery|medic|agent|transport|aircraft
--            |economy|miner|spy|special|mcv
--   vs.*:    2 = strong, 1 = normal, 0 = useless (rough Verses tier)
--   range:   rough weapon range in cells (0 = melee/none)
--   speed:   fast|med|slow
-- Schema bldgs: { cost, power, kind, armor }
--   power:   positive = produces, negative = consumes
--   kind:    power|refinery|production|tech|defense|radar|repair|economy|other
--   armor:   wood|steel|concrete-ish tier 1..3 (light..heavy)

local K = {}

-- Transport facts from retail rulesmd.ini (mobile types with Passengers>0).
-- travel = approximate driving time relative to infantry, not a pathfinder.
-- buy only ranks an actually offered product. Use captured or map-added
-- vehicles via observed board candidates, independently of the owning house.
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

-- Retail IFVMode is zero-based (i.e. Ivan mode 7 uses FV Weapon8).
-- Ratings are strategy estimates; 'mode' is a rules fact. The SDK exposes
-- repair mode only, so other modes need our own confirmed boarding history.
K.gunnerModes={
    [2]={range=6,vs={inf=2,arm=1,bld=1}}, [3]={range=7,vs={inf=2,arm=1,bld=1}}, [4]={range=7,vs={inf=2}},
    [5]={range=14,vs={inf=2}}, [6]={range=6,vs={inf=2,arm=2,bld=1}},
    [7]={range=1,blast=true,vs={inf=2,arm=2,bld=2}},
    [8]={range=1,vs={inf=2}}, [9]={range=7,vs={inf=2,arm=1}}, [10]={range=6,vs={inf=1,arm=2,bld=2}},
    [11]={range=1.5,blast=true,vs={inf=2,arm=2,bld=2}},
    [12]={range=12,vs={inf=2,arm=2,bld=2}}, [13]={range=6.5,vs={inf=2,arm=1,bld=1}}, [14]={range=12,vs={inf=2}},
    [15]={range=1,vs={inf=2}}, [16]={range=8,vs={arm=2,air=2,bld=1}},
}
-- Only weapon-changing combat passengers belong here (engineers go to lift).
K.gunnerMode={E1=2,E2=2,SPY=2,FLAKT=3,GHOST=4,TANY=4,BORIS=4,PTROOP=4,CCOMAND=4,
    CLNT=4,ARND=4,STLN=4,SNIPE=5,SHK=6,IVAN=7,CIVAN=7,YURI=8,DESO=9,CLEG=10,TERROR=11,
    COW=12,ALL=12,POLARB=12,JOSH=12,CAML=12,PRES=12,INIT=13,VIRUS=14,YURIPR=15,GGI=16}
-- A foreign construction yard is an opportunity, not an unlock by itself.
-- Work down one affordable, currently offered prerequisite at a time. These
-- are optional investments; they must lose to a missing home factory.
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
    -- ================= Allied infantry =================
    ADOG     = inf("flanker", 200, { crushable = false, vs = { inf = 2, arm = 0, bld = 0, air = 0 }, range = 1, speed = "fast" }),
    E1       = inf("brawler", 200, { vs = { inf = 1, arm = 0, bld = 1, air = 0 }, range = 4, speed = "med" }),
    -- GGI range is the DEPLOYED missile range (8, retail MissileLauncher):
    -- contacts carry no deploy state, and the deployed form is the one
    -- that dictates tank engagement rules. 40 dmg @ 100% vs heavy, ROF 40
    -- means a deployed GGI out-damages AND outranges a grizzly — tanks must
    -- never trade inside that zone of control.
    GGI      = inf("brawler", 400, { vs = { inf = 1, arm = 2, bld = 1, air = 2 }, range = 8, speed = "slow" }), -- deployed missile
    ENGINEER = inf("agent", 500, { vs = { inf = 0, arm = 0, bld = 0, air = 0 }, range = 0, speed = "med" }),
    SNIPE    = inf("artillery", 600, { vs = { inf = 2, arm = 0, bld = 0, air = 0 }, range = 14, speed = "slow" }), -- Britain
    SPY      = inf("spy", 1000, { vs = { inf = 0, arm = 0, bld = 0, air = 0 }, range = 0, speed = "med" }),
    JUMPJET  = inf("aircraft", 600, { vs = { inf = 2, arm = 1, bld = 1, air = 1 }, range = 5, speed = "fast" }),
    CLEG     = inf("special", 1500, { crushable = false, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 5, speed = "fast" }),
    TANY     = inf("special", 1500, { crushable = false, vs = { inf = 2, arm = 0, bld = 2, air = 0 }, range = 6, speed = "med" }),
    GHOST    = inf("special", 1000, { crushable = false, vs = { inf = 2, arm = 0, bld = 2, air = 0 }, range = 5, speed = "med" }),  -- navy seal (YR id)
    -- ================= Soviet infantry =================
    DOG      = inf("flanker", 200, { crushable = false, vs = { inf = 2, arm = 0, bld = 0, air = 0 }, range = 1, speed = "fast" }),
    E2       = inf("brawler", 100, { vs = { inf = 1, arm = 0, bld = 1, air = 0 }, range = 4, speed = "med" }),
    FLAKT    = inf("aa", 300, { vs = { inf = 1, arm = 0, bld = 0, air = 1 }, range = 5, speed = "med" }),
    TERROR   = inf("special", 200, { vs = { inf = 2, arm = 1, bld = 0, air = 0 }, range = 1, speed = "fast" }),  -- Cuba terrorist
    DESO     = inf("special", 600, { crushable = false, vs = { inf = 2, arm = 1, bld = 0, air = 0 }, range = 6, speed = "med" }),  -- Iraq
    IVAN     = inf("special", 600, { vs = { inf = 1, arm = 1, bld = 1, air = 0 }, range = 1, speed = "med" }),   -- crazy ivan
    SHK      = inf("special", 500, { crushable = false, vs = { inf = 1, arm = 2, bld = 0, air = 0 }, range = 5, speed = "med" }),  -- shock trooper
    BORIS    = inf("special", 1500, { crushable = false, vs = { inf = 2, arm = 1, bld = 2, air = 0 }, range = 7, speed = "med" }),
    -- ================= Yuri infantry =================
    INIT     = inf("brawler", 200, { vs = { inf = 1, arm = 0, bld = 1, air = 0 }, range = 5, speed = "med" }),
    BRUTE    = inf("flanker", 500, { crushable = false, vs = { inf = 1, arm = 1, bld = 0, air = 0 }, range = 1, speed = "fast" }),
    VIRUS    = inf("artillery", 700, { vs = { inf = 2, arm = 0, bld = 0, air = 0 }, range = 11, speed = "slow" }),
    YURI     = inf("special", 800, { crushable = false, vs = { inf = 2, arm = 1, bld = 0, air = 0 }, range = 7, speed = "med" }),   -- yuri clone
    YURIPR   = inf("special", 1500, { crushable = false, vs = { inf = 2, arm = 2, bld = 2, air = 0 }, range = 7, speed = "med" }),  -- yuri prime
    SLAV     = inf("economy", 10, { vs = { inf = 0, arm = 0, bld = 0, air = 0 }, range = 1, speed = "slow" }),    -- slave miner worker
    -- ================= Allied vehicles =================
    AMCV     = veh("mcv", 3000, { speed = "slow" }),
    CMIN     = veh("miner", 1400, { crusher = true, vs={inf=0,arm=0,bld=0,air=0}, range=0, armorClass = "medium", speed = "med" }), -- unarmed; only a contact/crush threat
    FV       = veh("aa", 600, { vs = { inf = 1, arm = 0, bld = 0, air = 2 }, range = 6, moveFire = true, speed = "fast" }),
    MTNK     = veh("brawler", 700, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 5, speed = "med" }),   -- grizzly
    MGTK     = veh("brawler", 1000, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 7, speed = "med" }),  -- mirage
    SREF     = veh("artillery", 1200, { vs = { inf = 1, arm = 1, bld = 2, air = 0 }, range = 10, speed = "slow" }),              -- prism tank
    BFRT     = veh("brawler", 2000, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 5, moveFire = true, speed = "slow" }), -- battle fortress
    TNKD     = veh("brawler", 900, { crusher = true, vs = { inf = 1, arm = 2, bld = 0, air = 0 }, range = 5, speed = "slow" }),  -- Germany tank destroyer
    -- ================= Soviet vehicles =================
    SMCV     = veh("mcv", 3000, { speed = "slow" }),
    HARV     = veh("miner", 1400, { crusher = true, vs = { inf = 1, arm = 1, bld = 0, air = 0 }, range = 5.5, speed = "slow" }), -- war miner, armed
    HTK      = veh("aa", 500, { crusher = true, vs = { inf = 1, arm = 0, bld = 0, air = 2 }, range = 5, moveFire = true, speed = "fast" }),
    HTNK     = veh("brawler", 900, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 5.75, speed = "med" }), -- rhino
    TTNK     = veh("brawler", 1200, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 4, speed = "med" }),   -- Russia tesla tank
    DRON     = veh("flanker", 500, { vs = { inf = 0, arm = 2, bld = 0, air = 0 }, range = 2, speed = "fast" }),   -- terror drone, uncrushable
    V3       = veh("artillery", 800, { vs = { inf = 0, arm = 1, bld = 2, air = 0 }, range = 18, speed = "slow" }),
    APOC     = veh("brawler", 1750, { crusher = true, vs = { inf = 1, arm = 2, bld = 2, air = 1 }, range = 5.75, speed = "slow" }),
    DTRUCK   = veh("special", 1500, { vs = { inf = 1, arm = 1, bld = 2, air = 0 }, range = 1, speed = "med" }),   -- Libya demo truck
    -- ================= Yuri vehicles =================
    PCV      = veh("mcv", 3000, { speed = "slow" }),           -- yuri MCV (retail id!)
    SMIN     = veh("miner", 1750, { crusher = true, vs = { inf = 1, arm = 1, bld = 0, air = 0 }, range = 5.5, speed = "slow" }), -- slave miner
    LTNK     = veh("brawler", 700, { crusher = true, vs = { inf = 1, arm = 2, bld = 1, air = 0 }, range = 5, speed = "med" }),   -- lasher
    YTNK     = veh("aa", 600, { vs = { inf = 2, arm = 1, bld = 0, air = 2 }, range = 6, moveFire = true, speed = "med" }),       -- gattling tank
    TELE     = veh("artillery", 1000, { vs = { inf = 0, arm = 1, bld = 2, air = 0 }, range = 12, speed = "slow" }),              -- magnetron
    MIND     = veh("special", 1750, { crusher = true, vs = { inf = 2, arm = 2, bld = 0, air = 0 }, range = 6, speed = "slow" }), -- mastermind
    CAOS     = veh("flanker", 1000, { vs = { inf = 1, arm = 1, bld = 0, air = 0 }, range = 3, speed = "fast" }),  -- chaos drone
    -- ================= Aircraft (produced) =================
    ORCA     = veh("aircraft", 1200, { pad = true, vs = { inf = 0, arm = 2, bld = 1, air = 0 }, range = 6, speed = "fast" }),  -- harrier
    BEAG     = veh("aircraft", 1200, { pad = true, vs = { inf = 0, arm = 2, bld = 1, air = 0 }, range = 6, speed = "fast" }),  -- black eagle, Korea
    SHAD     = veh("transport", 1000, { vs = { inf = 1, arm = 0, bld = 0, air = 0 }, range = 6, speed = "fast" }), -- nighthawk
    SCHP     = veh("artillery", 1100, { vs = { inf = 1, arm = 1, bld = 1, air = 0 }, range = 6, speed = "fast" }), -- siege chopper
    ZEP      = veh("aircraft", 2000, { vs = { inf = 1, arm = 1, bld = 2, air = 0 }, range = 1.5, speed = "slow" }), -- kirov
    DISK     = veh("aircraft", 1750, { vs = { inf = 1, arm = 1, bld = 1, air = 0 }, range = 7, speed = "fast" }),  -- floating disc
    LCRF     = veh("transport", 900, { vs = {inf=0,arm=0,bld=0,air=0}, range=0, speed="fast" }),
    SAPC     = veh("transport", 900, { vs = {inf=0,arm=0,bld=0,air=0}, range=0, speed="fast" }),
    YHVR     = veh("transport", 900, { vs = {inf=0,arm=0,bld=0,air=0}, range=0, speed="fast" }),
}

-- The SDK exposes faction-specific engineer aliases with the same rules.
for t in pairs(K.engineers) do K.units[t]=K.units[t] or K.units.ENGINEER end

-- Naval combat is planned separately from the land army. Last-stand spending
-- still needs the same hull prices and weapon roles as tac.naval.
K.navalUnits={
    DEST=veh('brawler',1000,{vs={inf=1,arm=1,bld=1,air=0},range=8}),
    CARRIER=veh('artillery',2000,{vs={inf=1,arm=2,bld=2,air=0},range=25}),
    DRED=veh('artillery',2000,{vs={inf=1,arm=2,bld=2,air=0},range=25}),
    BSUB=veh('artillery',2000,{vs={inf=1,arm=2,bld=2,air=0},range=20}),
    SUB=veh('brawler',1000,{vs={inf=0,arm=2,bld=0,air=0},range=7}),
    AEGIS=veh('aa',1200,{vs={inf=0,arm=0,bld=0,air=2},range=12}),
    HYD=veh('aa',600,{vs={inf=1,arm=1,bld=0,air=1},range=6}),
}

-- Retention tiers: redundant/idle (10), auxiliary (30), secondary (60),
-- working production (90), income/grid (100), primary construction (120).
-- Context can promote a building; sale code never infers value from price.
K.retention={other=10,support=25,economy=30,repair=30,tech=35,radar=40,
    defense=55,dock=90,production=90,refinery=100,power=100,conyard=120}
K.productionLane={GAPILE='infantry',NAHAND='infantry',YABRCK='infantry',
    GAWEAP='vehicle',NAWEAP='vehicle',YAWEAP='vehicle',
    GAAIRC='aircraft',AMRADR='aircraft',GAYARD='naval',NAYARD='naval',YAYARD='naval'}
local function b(cost, power, kind, armor, spec)
    spec = spec or {}
    spec.cost = cost
    spec.power = power
    spec.kind = kind
    spec.retention = K.retention[kind] or 10
    spec.armor = armor or 2
    return spec
end

K.bldgs = {
    GAYARD=b(1000,-25,'dock',2), NAYARD=b(1000,-20,'dock',2), YAYARD=b(1000,-25,'dock',2),
    -- Allied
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
    -- Soviet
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
    -- Yuri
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

-- Building kill value for target scoring: what destroying it denies.
-- base = intrinsic target value; techCut lists what production chains suffer.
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
    CAOILD = 28, CAAIRP = 26,
}

-- Faction families: which building types identify them and their key types.
K.factions = {
    allied = {
        yard = "GACNST", mcv = "AMCV", power = "GAPOWR", refinery = "GAREFN",
        barracks = "GAPILE", factory = "GAWEAP", radar = "GAAIRC", tech = "GATECH",
        radarAlternatives = {GAAIRC=true, AMRADR=true},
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
        depot = "YAGRND", miner = "SMIN", mobileRefinery = "SMIN", tank = "LTNK", dog = "BRUTE",
        rifle = "INIT", aaVeh = "YTNK", aaInf = nil, flak = "YTNK",
        artillery = "TELE", heavyTank = "MIND", engineer = "YENGINEER",
        baseAA = "YAGGUN", baseDefense = "YAGGUN", powerDefense = "YAPSYT",
        -- grinder doubles as the MCV prereq for yuri; build it where the
        -- service depot would go in other factions.
        buildOrder = { "YAPOWR", "YAREFN", "YABRCK", "YAWEAP", "YAREFN", "NAPSIS", "YATECH", "YAGRND" },
    },
}

-- Country-unique types that reveal the enemy's exact country.
K.countryByUnique = {
    GTGCAN = "france", SNIPE = "britain", TNKD = "germany", BEAG = "korea",
    TTNK = "russia", DESO = "iraq", TERROR = "cuba", DTRUCK = "libya",
}

-- Role fallback for unknown types.
function K.unitInfo(type)
    if not type then return nil end
    local info = K.units[type]
    if info then return info end
    return nil
end

-- Best-effort role for an unknown combat unit.
function K.roleOf(type, category)
    local info = K.unitInfo(type)
    if info then return info.role end
    if category == "infantry" then return "brawler" end
    if category == "aircraft" then return "aircraft" end
    if category == "vehicle" then return "brawler" end
    return "brawler"
end

K.unitFaction = {
    E1="allied", GGI="allied", ADOG="allied", MTNK="allied", TNKD="allied",
    MGTK="allied", SREF="allied", CMIN="allied", FV="allied", ROBO="allied",
    ORCA="allied", BEAG="allied", JUMPJET="allied", GACNST="allied", GAWEAP="allied",
    E2="soviet", FLAKT="soviet", DOG="soviet", HTNK="soviet", TTNK="soviet",
    APOC="soviet", DRON="soviet", HTK="soviet", HARV="soviet", DESO="soviet",
    V3="soviet", ZEP="soviet", NACNST="soviet", NAWEAP="soviet",
    INIT="yuri", BRUTE="yuri", YURI="yuri", YURIPR="yuri", LTNK="yuri",
    YTNK="yuri", MIND="yuri", TELE="yuri", SMIN="yuri", DISK="yuri",
    YACNST="yuri", YAWEAP="yuri",
}

-- Single authoritative retail max-HP table (rulesmd.ini Strength) shared by
-- solver, sortie, and squad so kill math and threat budgets never diverge.
K.maxHp = {
    -- Allied infantry & vehicles
    ADOG = 100, E1 = 125, GGI = 130, ENGINEER = 75, SNIPE = 125, SPY = 100,
    JUMPJET = 125, CLEG = 125, TANY = 125, GHOST = 125,
    AMCV = 1000, CMIN = 1000, FV = 200, MTNK = 300, MGTK = 200, SREF = 150,
    BFRT = 600, TNKD = 400, ORCA = 150, BEAG = 200, SHAD = 175,
    -- Soviet infantry & vehicles
    DOG = 100, E2 = 125, FLAKT = 100, TERROR = 100, DESO = 150, IVAN = 125,
    SHK = 230, BORIS = 150, SENGINEER = 75,
    SMCV = 1000, HARV = 1000, HTK = 180, HTNK = 400, TTNK = 300, DRON = 100,
    V3 = 150, APOC = 800, DTRUCK = 150, SCHP = 225, ZEP = 2000,
    -- Yuri infantry & vehicles
    INIT = 125, BRUTE = 300, VIRUS = 100, YURI = 100, YURIPR = 200, SLAV = 125,
    YENGINEER = 75, PCV = 1000, SMIN = 2000, LTNK = 300, YTNK = 300, TELE = 150,
    MIND = 600, CAOS = 130, DISK = 600,
    -- Naval
    AEGIS = 800, HYD = 400, DEST = 600, DRED = 800, LCRF = 300, SAPC = 300, YHVR = 300,
    -- Buildings (powered defenses, power, production, tech, eco)
    ATESLA = 600, TESLA = 600, GTGCAN = 900, NASAM = 900, NAFLAK = 900, YAGGUN = 810, YAPSYT = 600,
    GAPOWR = 750, NAPOWR = 750, YAPOWR = 700, NANRCT = 1000,
    GAWEAP = 1000, NAWEAP = 1000, YAWEAP = 1000,
    GAREFN = 1000, NAREFN = 1000, YAREFN = 2000,
    GACNST = 1000, NACNST = 1000, YACNST = 1000,
    GAAIRC = 600, AMRADR = 600, NARADR = 1000, NAPSIS = 750,
    GATECH = 500, NATECH = 500, YATECH = 500,
    GAPILE = 500, NAHAND = 500, YABRCK = 500,
    GADEPT = 1200, NADEPT = 1200, YADEPT = 1200,
    GAOREP = 900, NAINDP = 1000, YAGRND = 900,
    GAPILL = 400, NALASR = 400, GAGAP = 900, GAROBO = 600, NABNKR = 600,
    CAOILD = 1000, CAAIRP = 1000,
}

function K.hp(typ)
    return typ and K.maxHp[typ] or nil
end

return K
