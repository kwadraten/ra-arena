-- lib.solver: table-driven numerical combat, reinforcement, and posture solver.
--
-- Replaces ad-hoc per-unit counters with retail stat math:
--   * hp, dps (damage per 100 frames vs inf/arm/bld/air), speed (cells/100f)
--   * computes exact kill-window DPS deficit for incoming air/ground threats
--   * selects the fastest multi-lane reinforcement mix (vehicle + infantry +
--     defense in parallel) to close the deficit before arrival/destruction
--   * compares base-race TTK vs defense viability to choose posture:
--     'push' (concentrate), 'split' (exact D_req + push surplus), or 'race'
local K = require('lib.knowledge')
local U = require('lib.util')
local S = {}

-- Retail combat stat table (hp, dps per 100 frames by target class, speed
-- in cells per 100 frames, production lane). Derived from rulesmd.ini.
S.stats = {
    -- Allied
    ADOG     = { hp=100,  dps={inf=200, arm=0,   bld=0,   air=0},   spd=8.0, lane='infantry' },
    E1       = { hp=125,  dps={inf=45,  arm=12,  bld=25,  air=0},   spd=4.0, lane='infantry' },
    GGI      = { hp=130,  dps={inf=28,  arm=95,  bld=40,  air=85},  spd=3.5, lane='infantry' },
    JUMPJET  = { hp=125,  dps={inf=45,  arm=20,  bld=25,  air=40},  spd=8.0, lane='infantry' },
    FV       = { hp=200,  dps={inf=35,  arm=25,  bld=15,  air=95},  spd=9.5, lane='vehicle'  },
    MTNK     = { hp=300,  dps={inf=18,  arm=65,  bld=50,  air=0},   spd=7.0, lane='vehicle'  },
    MGTK     = { hp=200,  dps={inf=95,  arm=115, bld=40,  air=0},   spd=7.0, lane='vehicle'  },
    SREF     = { hp=150,  dps={inf=115, arm=95,  bld=165, air=0},   spd=4.5, lane='vehicle'  },
    BFRT     = { hp=600,  dps={inf=70,  arm=90,  bld=70,  air=0},   spd=4.0, lane='vehicle'  },
    TNKD     = { hp=400,  dps={inf=2,   arm=145, bld=15,  air=0},   spd=5.0, lane='vehicle'  },
    ORCA     = { hp=150,  dps={inf=0,   arm=110, bld=110, air=0},   spd=12.0,lane='aircraft' },
    BEAG     = { hp=200,  dps={inf=0,   arm=145, bld=145, air=0},   spd=12.0,lane='aircraft' },
    -- Soviet
    DOG      = { hp=100,  dps={inf=200, arm=0,   bld=0,   air=0},   spd=8.0, lane='infantry' },
    E2       = { hp=125,  dps={inf=32,  arm=8,   bld=18,  air=0},   spd=4.0, lane='infantry' },
    FLAKT    = { hp=100,  dps={inf=25,  arm=10,  bld=5,   air=55},  spd=4.0, lane='infantry' },
    DESO     = { hp=150,  dps={inf=180, arm=55,  bld=0,   air=0},   spd=4.0, lane='infantry' },
    SHK      = { hp=230,  dps={inf=45,  arm=95,  bld=35,  air=0},   spd=3.5, lane='infantry' },
    HTK      = { hp=250,  dps={inf=40,  arm=15,  bld=10,  air=90},  spd=8.5, lane='vehicle'  },
    HTNK     = { hp=400,  dps={inf=22,  arm=90,  bld=70,  air=0},   spd=6.0, lane='vehicle'  },
    TTNK     = { hp=300,  dps={inf=60,  arm=105, bld=75,  air=0},   spd=6.0, lane='vehicle'  },
    DRON     = { hp=100,  dps={inf=0,   arm=120, bld=0,   air=0},   spd=10.0,lane='vehicle'  },
    V3       = { hp=150,  dps={inf=20,  arm=40,  bld=135, air=0},   spd=4.0, lane='vehicle'  },
    APOC     = { hp=800,  dps={inf=45,  arm=155, bld=145, air=55},  spd=4.0, lane='vehicle'  },
    SCHP     = { hp=225,  dps={inf=55,  arm=60,  bld=80,  air=0},   spd=7.0, lane='aircraft' },
    ZEP      = { hp=2000, dps={inf=250, arm=250, bld=480, air=0},   spd=2.2, lane='aircraft' },
    -- Yuri
    INIT     = { hp=125,  dps={inf=50,  arm=15,  bld=30,  air=0},   spd=4.0, lane='infantry' },
    BRUTE    = { hp=300,  dps={inf=90,  arm=95,  bld=60,  air=0},   spd=6.0, lane='infantry' },
    VIRUS    = { hp=100,  dps={inf=140, arm=0,   bld=0,   air=0},   spd=3.5, lane='infantry' },
    YURI     = { hp=100,  dps={inf=120, arm=160, bld=0,   air=0},   spd=4.0, lane='infantry' },
    YURIPR   = { hp=200,  dps={inf=150, arm=220, bld=120, air=0},   spd=4.0, lane='infantry' },
    LTNK     = { hp=300,  dps={inf=18,  arm=65,  bld=50,  air=0},   spd=7.0, lane='vehicle'  },
    YTNK     = { hp=300,  dps={inf=95,  arm=40,  bld=20,  air=115}, spd=6.5, lane='vehicle'  },
    TELE     = { hp=150,  dps={inf=0,   arm=60,  bld=135, air=0},   spd=4.5, lane='vehicle'  },
    MIND     = { hp=600,  dps={inf=140, arm=240, bld=0,   air=0},   spd=4.5, lane='vehicle'  },
    DISK     = { hp=600,  dps={inf=80,  arm=80,  bld=120, air=0},   spd=7.0, lane='aircraft' },
    -- Naval AA & strike hulls
    AEGIS    = { hp=800,  dps={inf=0,   arm=0,   bld=0,   air=320}, spd=5.0, lane='naval'    },
    HYD      = { hp=400,  dps={inf=45,  arm=10,  bld=10,  air=125}, spd=8.0, lane='naval'    },
    DEST     = { hp=600,  dps={inf=35,  arm=70,  bld=70,  air=0},   spd=6.0, lane='naval'    },
    DRED     = { hp=800,  dps={inf=60,  arm=90,  bld=180, air=0},   spd=4.0, lane='naval'    },
    -- Static defenses
    GAPILL   = { hp=400,  dps={inf=110, arm=15,  bld=0,   air=0},   spd=0,   lane='defense'  },
    NASAM    = { hp=900,  dps={inf=0,   arm=0,   bld=0,   air=145}, spd=0,   lane='defense'  },
    ATESLA   = { hp=600,  dps={inf=120, arm=160, bld=0,   air=0},   spd=0,   lane='defense'  },
    GTGCAN   = { hp=900,  dps={inf=140, arm=180, bld=120, air=0},   spd=0,   lane='defense'  },
    NALASR   = { hp=400,  dps={inf=110, arm=15,  bld=0,   air=0},   spd=0,   lane='defense'  },
    NAFLAK   = { hp=900,  dps={inf=0,   arm=0,   bld=0,   air=130}, spd=0,   lane='defense'  },
    TESLA    = { hp=600,  dps={inf=120, arm=160, bld=0,   air=0},   spd=0,   lane='defense'  },
    YAGGUN   = { hp=810,  dps={inf=110, arm=30,  bld=0,   air=135}, spd=0,   lane='defense'  },
    YAPSYT   = { hp=600,  dps={inf=100, arm=150, bld=0,   air=0},   spd=0,   lane='defense'  },
}

-- Synchronize every solver entry's hp from the single authoritative K.maxHp table.
for typ, st in pairs(S.stats) do
    local khp = K.hp(typ)
    if khp then st.hp = khp end
end

local DEFAULT_STAT = { hp=200, dps={inf=25, arm=25, bld=20, air=0}, spd=5.0, lane='vehicle' }

function S.stat(typ)
    local st = S.stats[typ]
    if st then return st end
    local khp = K.hp(typ)
    if khp then return { hp = khp, dps = DEFAULT_STAT.dps, spd = DEFAULT_STAT.spd, lane = DEFAULT_STAT.lane } end
    return DEFAULT_STAT
end

-- Generalized table-driven unit-vs-target threat & priority score.
-- Compares our unit's weapon DPS & range against the enemy's DPS, range,
-- and remaining HP across ALL factions (Allied, Soviet, Yuri, country uniques)
-- without hardcoding faction-specific matchups.
function S.matchupBonus(u, e, d)
    local ui = K.units[u.type]
    local ei = K.units[e.type] or K.bldgs[e.type]
    if not ui or not ei then return 0 end
    local myClass = K.targetClass(u)
    local eClass = K.targetClass(e)
    local mySt = S.stat(u.type)
    local eSt = S.stat(e.type)
    local myDps = mySt.dps[eClass] or 0
    local eDps = eSt.dps[myClass] or 0
    if myDps <= 0 then return -20 end
    local myRange = ui.range or 5
    local eRange = ei.range or (e.category == 'building' and 0 or 4)
    local eHp = (K.hp(e.type) or eSt.hp or 250) * ((e.health or 100) / 100)
    -- Threat density: how dangerous is this enemy to our unit class?
    local bonus = math.min(28, eDps * 0.14)
    -- Range advantage / threat: enemies that outrange us or match our range
    -- (Tesla/Prism/Grand Cannon/GGI/Desolator/SREF/V3/TELE) must be cleared first.
    if eDps >= 40 and eRange >= myRange then
        bonus = bonus + 12 + math.min(12, (eRange - myRange) * 2.5)
    elseif eDps >= 40 and d <= eRange + 2 then
        bonus = bonus + 10
    end
    -- Fast kill bonus (low remaining TTK): finishing wounded / fragile high-DPS
    -- threats (SREF 150hp, DESO 150hp, YURI 100hp, MGTK 200hp) removes DPS fast.
    local ttk100 = eHp / math.max(10, myDps)
    if ttk100 <= 2.0 then bonus = bonus + 12
    elseif ttk100 <= 4.0 then bonus = bonus + 6 end
    return bonus
end

local function buildFrames(s, fam, typ, lane)
    local cost = (K.units[typ] or K.bldgs[typ] or {}).cost or 600
    local prods = lane == 'vehicle' and (s.count[fam.factory] or 1)
        or lane == 'infantry' and (s.count[fam.barracks] or 1) or 1
    return math.max(80, cost * 0.8 * (0.8 ^ math.max(0, prods - 1)))
end

-- Sum our EFFECTIVE DPS against a target class within the engagement window.
-- When targetPos & winFrames are supplied, static defenses outside coverage
-- contribute 0 and distant mobile units are discounted by travel time.
function S.ownDps(s, class, targetPos, winFrames)
    local total = 0
    local powered = (s.cash.powerOutput or 0) >= (s.cash.powerDrain or 0)
    local win = math.max(150, winFrames or 600)
    for _, u in ipairs(s.units) do
        local st = S.stats[u.type]
        if st and st.dps[class] and st.dps[class] > 0 then
            local eff = 1.0
            if targetPos then
                local ui = K.units[u.type]
                local rng = (ui and ui.range) or 6
                local dist = math.max(0, U.between(u, targetPos) - rng)
                local spd = math.max(1.5, st.spd or 5.0)
                local travelFrames = (dist / spd) * 100
                eff = math.max(0, (win - travelFrames) / win)
            end
            if eff > 0 then
                total = total + st.dps[class] * (0.4 + 0.006 * (u.health or 100)) * eff
            end
        end
    end
    for _, b in ipairs(s.buildings) do
        local st = S.stats[b.type]
        local bi = K.bldgs[b.type]
        if st and st.dps[class] and st.dps[class] > 0 and (not bi or not bi.powered or powered) then
            local covers = true
            if targetPos then
                local rng = (bi and bi.range) or 10
                covers = U.between(b, targetPos) <= rng + 10
            end
            if covers then
                total = total + st.dps[class]
            end
        end
    end
    return total
end

-- Table-driven multi-lane reinforcement solver: given a DPS deficit against
-- `class` and a kill-window `winFrames`, pick the best offered counter in EACH
-- available lane (infantry, vehicle, defense) until the deficit is closed.
function S.solveDeficit(s, fam, class, deficit, winFrames, prioBase)
    local buys = {}
    if deficit <= 0 then return buys end
    local candidates = {}
    local pool = {}
    local function addPool(t) if t then pool[#pool + 1] = t end end
    addPool(fam.flak); addPool(fam.aaInf); addPool(fam.baseAA)
    addPool('AEGIS'); addPool('HYD')
    addPool(fam.tank); addPool(fam.techArmor); addPool(fam.artillery)
    addPool(fam.heavyTank); addPool(fam.dog); addPool(fam.rifle)
    local seen = {}
    for _, typ in ipairs(pool) do
        if typ and not seen[typ] and s.offered[typ] then
            seen[typ] = true
            local st = S.stats[typ]
            local dps = st and st.dps[class] or 0
            if dps > 0 then
                local cost = (K.units[typ] or K.bldgs[typ] or {}).cost or 600
                local bf = buildFrames(s, fam, typ, st.lane)
                -- Effective DPS delivered before window closes, per credit.
                local activeFrac = math.max(0.15, (winFrames - bf) / math.max(200, winFrames))
                local eff = (dps * activeFrac) / math.max(200, cost)
                -- Don't pick powered AA defense when browned out
                local bi = K.bldgs[typ]
                local powerOk = not bi or not bi.powered or ((s.cash.powerOutput or 0) - (s.cash.powerDrain or 0) >= -(bi.power or 0))
                if powerOk then
                    candidates[#candidates + 1] = {
                        type = typ, lane = st.lane, dps = dps, cost = cost, bf = bf, eff = eff,
                    }
                end
            end
        end
    end
    table.sort(candidates, function(a, b)
        if a.eff ~= b.eff then return a.eff > b.eff end
        return a.cost < b.cost
    end)
    -- Account for already-queued units discounted by their build time in the window.
    local rem = deficit
    for _, c in ipairs(candidates) do
        local q = s.queued[c.type] or 0
        if q > 0 then
            local activeFrac = math.max(0.15, (winFrames - c.bf) / math.max(200, winFrames))
            rem = rem - q * c.dps * activeFrac
        end
    end
    if rem <= 0 then return buys end
    local usedLane = {}
    for _, c in ipairs(candidates) do
        if rem <= 0 then break end
        if not usedLane[c.lane] then
            usedLane[c.lane] = true
            buys[c.type] = { prioBase, math.max(300, math.floor(c.cost * 0.75)) }
            rem = rem - c.dps
        end
    end
    return buys
end

-- Master per-step numerical analysis: air/Kirov budget, base-race vs defense
-- posture, and anti-engineer oil-derrick defense.
function S.analyze(s, mem, fam)
    local home = mem.home or s.yard or s.mcv
    local res = {
        airHP = 0, airBldDPS = 0, kirovs = 0, aaDeficit = 0, aaBuys = {},
        posture = 'push', -- 'push' | 'split' | 'race'
        homeThreatHP = 0, homeThreatBldDPS = 0,
        snipeOil = nil,
    }
    if not home then return res end

    -- 1. Air threat numerical budget (with 360-frame fog persistence so a
    --    Kirov blinking into fog does not cancel the AA build).
    local airHP, airBldDPS, kirovs, disks, minAirDist, airSpdSum, airCnt = 0, 0, 0, 0, 999, 0, 0
    for _, e in ipairs(s.contacts) do
        if K.targetClass(e) == 'air' then
            local st = S.stat(e.type)
            local hp = st.hp * ((e.health or 100) / 100)
            airHP = airHP + hp
            airBldDPS = airBldDPS + (st.dps.bld or 0)
            if e.type == 'ZEP' then kirovs = kirovs + 1 end
            if e.type == 'DISK' then disks = disks + 1 end
            local d = U.between(e, home)
            if d < minAirDist then minAirDist = d end
            airSpdSum = airSpdSum + math.max(1.5, st.spd)
            airCnt = airCnt + 1
        end
    end
    if airHP > 0 then
        mem.airBudget = { hp = airHP, bldDPS = airBldDPS, kirovs = kirovs, disks = disks, dist = minAirDist, spd = airSpdSum / airCnt, at = s.frame }
    elseif mem.airBudget and s.frame - mem.airBudget.at < 360 then
        airHP = mem.airBudget.hp
        airBldDPS = mem.airBudget.bldDPS
        kirovs = mem.airBudget.kirovs
        disks = mem.airBudget.disks or 0
        minAirDist = mem.airBudget.dist
        airCnt = 1
        airSpdSum = mem.airBudget.spd
    end
    res.airHP, res.airBldDPS, res.kirovs = airHP, airBldDPS, kirovs

    if airHP > 0 then
        local avgSpd = airSpdSum / math.max(1, airCnt)
        -- Time (in 100-frame units) until threat reaches home + destroys a key building
        local arrive100 = math.max(2, minAirDist / math.max(1.5, avgSpd))
        local killWin100 = math.max(5, arrive100 + (kirovs > 0 and 5.5 or 3.5))
        local ownAA = S.ownDps(s, 'air', home, killWin100 * 100)
        -- Need enough AA DPS to kill the total air HP with 45% safety margin
        local neededAA = (airHP / killWin100) * 1.45
        if kirovs > 0 then
            -- Kirovs (2000 HP each) demand hard floor of 260 AA DPS per Kirov
            neededAA = math.max(neededAA, kirovs * 260)
        end
        if disks > 0 then
            -- Floating Discs drain power & cash on contact: demand immediate AA
            neededAA = math.max(neededAA, disks * 180)
        end
        local deficit = math.max(0, neededAA - ownAA)
        res.aaDeficit = deficit
        if deficit > 0 then
            local prio = (kirovs > 0 or disks > 0 or minAirDist < 22) and 138 or 132
            res.aaBuys = S.solveDeficit(s, fam, 'air', deficit, killWin100 * 100, prio)
        end
    end

    -- 2. Home ground/air threat vs our offensive position -> posture ('push' | 'split' | 'race')
    local homeHP, homeBldDPS = 0, 0
    for _, e in ipairs(s.contacts) do
        if e.category ~= 'building' then
            local d = U.between(e, home)
            if d < 26 then
                local st = S.stat(e.type)
                homeHP = homeHP + st.hp * ((e.health or 100) / 100)
                homeBldDPS = homeBldDPS + (st.dps.bld or 0)
            end
        end
    end
    res.homeThreatHP, res.homeThreatBldDPS = homeHP, homeBldDPS

    if homeHP > 0 then
        -- Check if our main army is already near the enemy base with higher
        -- building-kill DPS (base-race beats walking back across the map).
        local enemyBase = mem.enemy
        local ownBldDPS, nearEnemyCnt = 0, 0
        if enemyBase then
            for _, u in ipairs(s.units) do
                local st = S.stats[u.type]
                if st and (st.dps.bld or 0) >= 25 and U.between(u, enemyBase) < 24 then
                    ownBldDPS = ownBldDPS + st.dps.bld
                    nearEnemyCnt = nearEnemyCnt + 1
                end
            end
        end
        if nearEnemyCnt >= 4 and ownBldDPS >= math.max(180, homeBldDPS * 1.15) then
            res.posture = 'race'
        else
            res.posture = 'split'
        end
    end

    -- 3. Anti-engineer oil defense: enemy engineer walking toward an owned
    --    oil derrick that has no nearby static defense -> drop a pillbox!
    if fam.baseDefense then
        for _, site in pairs(mem.sites or {}) do
            if site.owner == 'own' then
                local hasCover,anchors = false,0
                for _, b in ipairs(s.buildings) do
                    local bi = K.bldgs[b.type]
                    if not (bi and bi.kind=='defense') and U.between(b,site)<=12 then anchors=anchors+1 end
                    if bi and bi.kind == 'defense' and U.between(b, site) <= 8 then
                        hasCover = true
                    end
                end
                local blocked=mem.siteDefenseBlocked and mem.siteDefenseBlocked[site.key]
                if blocked and anchors<=blocked then hasCover=true end
                if not hasCover then
                    for _, e in ipairs(s.contacts) do
                        if (e.type == 'ENGINEER' or e.type == 'SENGINEER' or e.type == 'YENGINEER')
                            and U.between(e, site) <= 18 then
                            res.snipeOil = { x = site.x, y = site.y }
                            break
                        end
                    end
                end
            end
            if res.snipeOil then break end
        end
    end

    return res
end

return S
