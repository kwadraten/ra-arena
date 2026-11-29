-- ore-control: armored expansion / resource-denial sparring opponent.
--
-- Standalone Lua bot for the arena SDK, Allied by default (Soviet tables are
-- included so any seat stays playable). Human-style plan:
--   * deploy the MCV, then power -> refinery -> barracks -> factory;
--   * keep every miner on ore; refineries carry a free miner each, extra
--     miners are bought, and late game a second MCV deploys beside a far
--     ore field while a third+ refinery creeps the base toward ore;
--   * the first tanks hold the economy, the rest mass into one raid group
--     that stages between home and the target, commits once it outnumbers
--     the local defense, prefers enemy miners/refineries, and folds back
--     for a cooldown when the local fight turns bad (no futile charges);
--   * dogs scout the enemy approach, a repair IFV keeps the armor alive,
--     engineers take undefended oil derricks, production never idles.
-- Every order is taken from the current offer list; at most one order per
-- actor per step and one produce per production category per step, and the
-- batch is capped below maxOrdersPerStep, so replies stay legal on both
-- backends. In tactical mode the build code simply finds no offers and the
-- units follow the movement logic alone.

local ALLIED = {
    power = "GAPOWR", refinery = "GAREFN", barracks = "GAPILE", factory = "GAWEAP",
    mcv = "AMCV", miner = "CMIN", tank = "MTNK", dog = "ADOG", support = "FV",
    rifle = "E1",
}
local SOVIET = {
    power = "NAPOWR", refinery = "NAREFN", barracks = "NAHAND", factory = "NAWEAP",
    mcv = "SMCV", miner = "HARV", tank = "HTNK", dog = "DOG", support = "HTK",
    rifle = "E2",
}

local ENEMY_MINER = { CMIN = true, HARV = true, SMIN = true }
local ENEMY_REFINERY = { GAREFN = true, NAREFN = true, YAREFN = true }
local ENEMY_WARFACTORY = { GAWEAP = true, NAWEAP = true, YAWEAP = true }
local ENEMY_YARD = { GACNST = true, NACNST = true, YACNST = true }
local ENEMY_DEFENSE = {
    GAPILL = true, ATESLA = true, NASENT = true, TESLA = true,
    YAGGUN = true, YAPSYT = true, NASAM = true,
}
local DEFENSE_POWER = {
    GAPILL = 0.9, ATESLA = 2.2, NASENT = 0.8, TESLA = 2.2, YAGGUN = 1.0,
    YAPSYT = 1.2, NASAM = 0.8,
}
local VEHICLE_POWER = {
    MTNK = 1.0, HTNK = 1.4, APOC = 2.2, SREF = 1.2, MGTK = 1.3, V3 = 0.7,
    FV = 0.5, HTK = 0.5, FTNK = 0.5, DRON = 0.2, TGUN = 0.6,
}

local COST = {
    GAPOWR = 800, GAREFN = 2000, GAPILE = 500, GAWEAP = 2000, AMCV = 2500,
    NAPOWR = 800, NAREFN = 2000, NAHAND = 500, NAWEAP = 2000, SMCV = 2500,
    CMIN = 1400, HARV = 1400, MTNK = 700, HTNK = 900, ADOG = 200, DOG = 200,
    E1 = 200, E2 = 200, FV = 600, HTK = 500, ENGINEER = 500,
}

local PROFILE = {
    batch_cap = 24,       -- orders per step, well below the 128 limit
    attack_cd = 14,
    move_cd = 26,
    flee_cd = 10,
    harvest_cd = 240,    -- gap between harvest re-issues for one miner
    harvest_quiet = 900, -- after a harvest order, leave the native ore->dock
                          -- cycle alone this long before any other order
    job_cd = 60,         -- engineer board / capture cadence
    repair_cd = 90,      -- repair IFV cadence
    scan_every = 80,     -- ore-field scan interval
    sight_keep = 5400,   -- enemy economy sightings stay raid anchors this long
    danger_keep = 3600,  -- remembered enemy strength stays counted this long
    tank_cap = 16,
    dog_cap = 3,
    rifle_cap = 4,
}

local function upper(s) return s ~= nil and string.upper(s) or "" end

local function dist(ax, ay, bx, by)
    local dx, dy = ax - bx, ay - by
    return math.sqrt(dx * dx + dy * dy)
end

local function key8(x, y) return math.floor(x / 8) * 64 + math.floor(y / 8) end

-- ------------------------------------------------------------------- memory

local mem = {
    side = nil,
    home = nil,         -- {x, y} anchor of our base
    enemyBase = nil,    -- {x, y} estimate: home mirrored across the rally point
    reg = {},            -- own unit id -> stable registration index
    seq = 0,
    last = {},           -- own id -> frame of last order
    visit = {},          -- "id|x,y" -> frame that cell was last ordered
    econ = {},            -- enemy economy sightings keyed by 6-cell bucket
    danger = {},          -- enemy strength sightings keyed by 8-cell bucket
    cleared = {},         -- econ bucket -> frame we judged the spot wrecked
    fields = {},          -- ore anchors {x, y, cells}
    fieldFor = {},        -- miner id -> {x, y} assigned ore anchor
    fieldAt = {},         -- miner id -> frame of last field rotation
    scanAt = -10000,
    raidMode = "stage",  -- stage | commit | retreat
    raidUntil = 0,
    anchor = nil,
    armorMax = 0, armorAt = 0,
    threatAt = -10000, threatPos = nil,
    pausedAt = {},        -- "cat|type" -> first frame seen paused
    competeAt = {},       -- production category -> frame of last savings cancel
    readyAt = 0,
    harvestAt = {},        -- miner id -> frame of last harvest order
    mcvJob = nil,         -- expansion MCV plan {id, x, y, deadline}
    expanded = false,     -- a second yard was deployed somewhere
    oilJob = nil,
    pruneAt = 0,
}

local function prune(frame, ids)
    if frame - mem.pruneAt < 600 then return end
    mem.pruneAt = frame
    for k in pairs(mem.last) do if ids[k] == nil then mem.last[k] = nil end end
    for k in pairs(mem.reg) do if ids[k] == nil then mem.reg[k] = nil end end
    for k in pairs(mem.fieldFor) do if ids[k] == nil then mem.fieldFor[k] = nil end end
    for k in pairs(mem.fieldAt) do if ids[k] == nil then mem.fieldAt[k] = nil end end
    for k in pairs(mem.harvestAt) do if ids[k] == nil then mem.harvestAt[k] = nil end end
    if mem.mcvJob ~= nil and ids[mem.mcvJob.id] == nil then mem.mcvJob = nil end
    for k, e in pairs(mem.econ) do if frame - e.frame > 7200 then mem.econ[k] = nil end end
    for k, e in pairs(mem.danger) do if frame - e.frame > 7200 then mem.danger[k] = nil end end
    for k, f in pairs(mem.cleared) do if frame - f > 7200 then mem.cleared[k] = nil end end
end

return function(api)
    local frame = api.frame()
    local units = api.units()
    local buildings = api.buildings()
    local enemies = api.enemies()
    local production = api.production()
    local economy = api.economy()
    local rally = api.rally()
    local limits = api.limits()
    local cap = math.min(PROFILE.batch_cap, (limits and limits.maxOrdersPerStep) or 16)

    -- ---------------------------------------------------- snapshot indexes
    if mem.side == nil then
        for _, b in ipairs(buildings) do
            if upper(b.type) == "GACNST" then mem.side = ALLIED
            elseif upper(b.type) == "NACNST" then mem.side = SOVIET end
        end
        for _, u in ipairs(units) do
            if upper(u.type) == "AMCV" then mem.side = ALLIED
            elseif upper(u.type) == "SMCV" then mem.side = SOVIET end
        end
        mem.side = mem.side or ALLIED
    end
    local t = mem.side

    local out = {}
    local usedUnit, usedCat = {}, {}
    local function emit(action)
        if #out < cap then
            out[#out + 1] = action.id
            return true
        end
        return false
    end

    -- One pass over the offer list; keep only the kinds this bot uses.
    local acts = { deploy = {}, place = {}, produce = {}, cancel = {} }
    local byUnit = {}
    for _, a in ipairs(api.actions()) do
        local k = a.kind
        if k == "deploy" or k == "place" or k == "produce" or k == "cancel" then
            local list = acts[k]
            list[#list + 1] = a
        end
        if a.unit ~= nil then
            local bu = byUnit[a.unit]
            if bu == nil then bu = {} byUnit[a.unit] = bu end
            bu[#bu + 1] = a
        end
    end

    local ownIds, unitById, enemyById = {}, {}, {}
    local count = {}
    local yard, firstMcv, econSpots = nil, nil, {}
    local tankList, minerList = {}, {}
    local miners, tanks, dogs, rifles, supports, engineers, repairers = 0, 0, 0, 0, 0, 0, 0
    local nRefinery = 0
    for _, b in ipairs(buildings) do
        local ty = upper(b.type)
        ownIds[b.id] = true
        unitById[b.id] = b
        count[ty] = (count[ty] or 0) + 1
        if ty == "GACNST" or ty == "NACNST" then
            yard = b
            mem.home = { x = b.x, y = b.y }
        end
        if ty == t.refinery then nRefinery = nRefinery + 1 end
        econSpots[#econSpots + 1] = b
    end
    for _, u in ipairs(units) do
        local ty = upper(u.type or "")
        ownIds[u.id] = true
        unitById[u.id] = u
        count[ty] = (count[ty] or 0) + 1
        if mem.reg[u.id] == nil then
            mem.seq = mem.seq + 1
            mem.reg[u.id] = mem.seq
        end
        if ty == "AMCV" or ty == "SMCV" then
            if firstMcv == nil and yard == nil then firstMcv = u end
        elseif ty == t.miner then
            miners = miners + 1
            minerList[#minerList + 1] = u
            econSpots[#econSpots + 1] = u
        elseif ty == t.tank then
            tanks = tanks + 1
            tankList[#tankList + 1] = u
        elseif ty == t.dog then
            dogs = dogs + 1
        elseif ty == t.rifle then
            rifles = rifles + 1
        elseif ty == t.support then
            if u.mode == "repair" then repairers = repairers + 1
            else supports = supports + 1 end
        elseif ty == "ENGINEER" then
            engineers = engineers + 1
        end
    end
    for _, e in ipairs(enemies) do enemyById[e.id] = e end
    prune(frame, ownIds)

    if yard == nil then
        if mem.home == nil and firstMcv ~= nil then mem.home = { x = firstMcv.x, y = firstMcv.y } end
        if mem.home == nil and #units > 0 then
            mem.home = { x = units[1].x, y = units[1].y }
        end
    end
    local home = mem.home
    if mem.enemyBase == nil and rally ~= nil and home ~= nil then
        mem.enemyBase = {
            x = math.max(2, math.min(500, 2 * rally.x - home.x)),
            y = math.max(2, math.min(500, 2 * rally.y - home.y)),
        }
    end

    local credits = economy and economy.credits or 0
    local margin = (economy and economy.powerOutput or 0) - (economy and economy.powerDrain or 0)
    local nPower = count[t.power] or 0

    -- --------------------------------- strength maps + enemy economy sight
    local myPow = {}
    for _, u in ipairs(units) do
        local ty = upper(u.type or "")
        local p
        if ty == t.tank then p = 1.0 elseif ty == t.support then p = 0.5
        elseif ty == t.dog then p = 0.3 elseif ty == t.rifle then p = 0.2 end
        if p ~= nil then
            local k = key8(u.x, u.y)
            myPow[k] = (myPow[k] or 0) + p * ((u.health or 100) / 100)
        end
    end
    local function powerNear(map, x, y)
        local bx, by = math.floor(x / 8), math.floor(y / 8)
        local a = map[bx * 64 + by] or 0
        local b = map[(bx - 1) * 64 + by] or 0
        local c = map[(bx + 1) * 64 + by] or 0
        local d = map[bx * 64 + by - 1] or 0
        local e = map[bx * 64 + by + 1] or 0
        return a + b + c + d + e
    end
    local function myPowerNear(x, y) return powerNear(myPow, x, y) end

    local function enemyPowerNear(x, y)
        local total = 0
        local bx, by = math.floor(x / 8), math.floor(y / 8)
        for ix = bx - 1, bx + 1 do
            for iy = by - 1, by + 1 do
                local e = mem.danger[ix * 64 + iy]
                if e ~= nil and dist(x, y, e.x, e.y) <= 10 then
                    local age = frame - e.frame
                    local w = age < 900 and 1.0 or age < PROFILE.danger_keep and 0.6 or 0.3
                    total = total + e.power * w
                end
            end
        end
        return total
    end

    local enemyArmor, enemyAir, econThreat = 0, 0, nil
    for _, e in ipairs(enemies) do
        local ty = upper(e.type)
        local cat = e.category
        if cat == "vehicle" then
            enemyArmor = enemyArmor + 1
            if not ENEMY_MINER[ty] then
                mem.danger[key8(e.x, e.y)] = {
                    x = e.x, y = e.y,
                    power = (VEHICLE_POWER[ty] or 0.9) * ((e.health or 100) / 100),
                    frame = frame,
                }
            end
        elseif cat == "building" and ENEMY_DEFENSE[ty] then
            mem.danger[key8(e.x, e.y)] = { x = e.x, y = e.y, power = DEFENSE_POWER[ty] or 1.0, frame = frame }
        elseif cat == "aircraft" then
            enemyAir = enemyAir + 1
        end
        if (cat == "vehicle" and not ENEMY_MINER[ty]) or cat == "infantry" then
            for _, spot in ipairs(econSpots) do
                local d = dist(e.x, e.y, spot.x, spot.y)
                if d < 13 and (econThreat == nil or d < econThreat.d) then
                    econThreat = { x = e.x, y = e.y, d = d }
                end
            end
        end
        if ENEMY_MINER[ty] or ENEMY_REFINERY[ty] then
            local k = math.floor(e.x / 6) * 96 + math.floor(e.y / 6)
            mem.econ[k] = { x = e.x, y = e.y, frame = frame, refinery = ENEMY_REFINERY[ty] or nil }
            mem.cleared[k] = nil
        end
    end
    if enemyArmor > mem.armorMax or frame - mem.armorAt > 2700 then
        mem.armorMax = enemyArmor
        mem.armorAt = frame
    end
    if econThreat ~= nil then
        mem.threatAt = frame
        mem.threatPos = econThreat
    end
    local defending = frame - mem.threatAt < 240

    -- ------------------------------------------------- ore field bookkeeping
    if frame - mem.scanAt >= PROFILE.scan_every then
        mem.scanAt = frame
        local seen = {}
        for _, c in ipairs(api.terrain()) do
            if c.kind == 5 then
                local k = math.floor(c.x / 7) * 128 + math.floor(c.y / 7)
                if seen[k] == nil then
                    seen[k] = true
                    local anchor
                    for _, f in ipairs(mem.fields) do
                        if dist(f.x, f.y, c.x, c.y) <= 7 then anchor = f break end
                    end
                    if anchor == nil and #mem.fields < 24 then
                        anchor = { x = c.x, y = c.y, cells = 0 }
                        mem.fields[#mem.fields + 1] = anchor
                    end
                    if anchor ~= nil then
                        anchor.x = (anchor.x * anchor.cells + c.x) / (anchor.cells + 1)
                        anchor.y = (anchor.y * anchor.cells + c.y) / (anchor.cells + 1)
                        anchor.cells = anchor.cells + 1
                    end
                end
            end
        end
    end
    local function nearestField(x, y, minDist)
        local best, bd = nil, nil
        for _, f in ipairs(mem.fields) do
            local d = dist(f.x, f.y, x, y)
            if (minDist == nil or d >= minDist) and (bd == nil or d < bd) then
                best, bd = f, d
            end
        end
        return best
    end

    -- --------------------------------------------- undefended oil derricks
    local oilTarget = nil
    if home ~= nil then
        for _, n in ipairs(api.neutral_buildings()) do
            if upper(n.type) == "CAOILD" and dist(n.x, n.y, home.x, home.y) < 26 then
                local safe = true
                for _, e in ipairs(enemies) do
                    if dist(e.x, e.y, n.x, n.y) < 9 then safe = false break end
                end
                if safe and (oilTarget == nil
                    or dist(n.x, n.y, home.x, home.y) < dist(oilTarget.x, oilTarget.y, home.x, home.y)) then
                    oilTarget = n
                end
            end
        end
    end
    mem.oilJob = oilTarget

    -- ------------------------------------------- production lane bookkeeping
    local laneHead, laneQueued, laneRows = {}, {}, {}
    for _, p in ipairs(production) do
        local cat = upper(p.category)
        local st = upper(p.state)
        if cat ~= "" then
            laneRows[cat] = (laneRows[cat] or 0) + 1
            if st == "QUEUED" then
                laneQueued[cat] = (laneQueued[cat] or 0) + (tonumber(p.queued) or 1)
            elseif laneHead[cat] == nil or st == "READY" then
                laneHead[cat] = { state = st, type = upper(p.type), progress = tonumber(p.progress) or 0 }
            end
        end
    end
    -- watchdog: cancel rows stuck paused at zero progress, and ready
    -- buildings that cannot be placed anywhere.
    for cat, head in pairs(laneHead) do
        local k = cat .. "|" .. head.type
        if head.state == "PAUSED" then
            if mem.pausedAt[k] == nil then mem.pausedAt[k] = frame end
            if head.progress < 5 and frame - mem.pausedAt[k] > 900 and not usedCat[cat] then
                for _, a in ipairs(acts.cancel) do
                    if upper(a.category) == cat and upper(a.type) == head.type then
                        usedCat[cat] = true
                        mem.pausedAt[k] = nil
                        emit(a)
                        break
                    end
                end
            end
        else
            mem.pausedAt[k] = nil
        end
        if cat == "BUILDING" then
            if head.state == "READY" and #acts.place == 0 then
                if mem.readyAt == 0 then mem.readyAt = frame end
                if frame - mem.readyAt > 1500 and not usedCat[cat] then
                    for _, a in ipairs(acts.cancel) do
                        if upper(a.category) == "BUILDING" and upper(a.type) == head.type then
                            usedCat[cat] = true
                            mem.readyAt = 0
                            emit(a)
                            break
                        end
                    end
                end
            else
                mem.readyAt = 0
            end
        end
    end

    -- ------------------------------------------------------- macro: deploy
    for _, a in ipairs(acts.deploy) do
        if not usedUnit[a.unit] and ownIds[a.unit] then
            local u = unitById[a.unit]
            local ty = upper(u.type or "")
            if ty == "AMCV" or ty == "SMCV" then
                usedUnit[a.unit] = true
                mem.last[a.unit] = frame
                if yard ~= nil then mem.expanded = true end
                emit(a)
            end
        end
    end

    -- --------------------------------------------------------- macro: place
    if #acts.place > 0 and home ~= nil then
        local best, bestScore = nil, nil
        for _, a in ipairs(acts.place) do
            if a.x ~= nil and a.y ~= nil then
                local score
                if upper(a.type) == t.refinery then
                    local f = nearestField(a.x, a.y, nil)
                    local oreD = f ~= nil and dist(a.x, a.y, f.x, f.y) or 30
                    score = 120 - oreD * 2.2 - dist(a.x, a.y, home.x, home.y) * 0.5
                else
                    local fx, fy = 0, 0
                    if rally ~= nil then
                        local d = math.max(1.0, dist(home.x, home.y, rally.x, rally.y))
                        fx = (rally.x - home.x) / d
                        fy = (rally.y - home.y) / d
                    end
                    score = 100 - dist(a.x, a.y, home.x, home.y) * 1.2
                        + ((a.x - home.x) * fx + (a.y - home.y) * fy) * 1.5
                end
                if bestScore == nil or score > bestScore then
                    best, bestScore = a, score
                end
            end
        end
        if best ~= nil then
            usedCat["BUILDING"] = true
            emit(best)
        end
    end

    -- ------------------------------------------------------ macro: produce
    -- Building plan: one lane, one building, fully funded before it starts.
    local wantBuilding = nil
    if home ~= nil then
        if nPower == 0 then wantBuilding = t.power
        elseif nRefinery == 0 then wantBuilding = t.refinery
        elseif (count[t.barracks] or 0) == 0 then wantBuilding = t.barracks
        elseif (count[t.factory] or 0) == 0 then wantBuilding = t.factory
        elseif margin < 40 then wantBuilding = t.power
        elseif nRefinery < 2 and (tanks >= 2 or frame > 6000) then wantBuilding = t.refinery
        elseif margin < 60 then wantBuilding = t.power
        elseif nRefinery < 3 and (credits > 2400 or frame > 8000) then wantBuilding = t.refinery
        elseif margin < 80 and frame > 12000 then wantBuilding = t.power
        elseif nRefinery < 4 and credits > 6000 and frame > 9000 then wantBuilding = t.refinery
        end
    end
    local wantCost = wantBuilding ~= nil and (COST[wantBuilding] or 2500) or 0

    local buildingSpent = 0
    if wantBuilding ~= nil and laneRows["BUILDING"] == nil and not usedCat["BUILDING"]
        and credits >= wantCost then
        for _, a in ipairs(acts.produce) do
            if upper(a.category) == "BUILDING" and upper(a.type) == wantBuilding then
                usedCat["BUILDING"] = true
                buildingSpent = wantCost
                emit(a)
                break
            end
        end
    end
    -- Units are bought only once the planned building is funded (or bought
    -- this very step), so the building lane never stalls on missing money.
    local reserve = wantBuilding ~= nil and math.max(0, wantCost - credits) or 0
    local freeCash = credits - buildingSpent - reserve

    -- While saving for a planned building, a unit row that sits paused eats
    -- every incoming chunk and the treasury never accumulates. Cancel it,
    -- the way a player stops tank production to save for a refinery.
    if wantBuilding ~= nil and credits < wantCost then
        for _, cat in ipairs({ "VEHICLE", "INFANTRY" }) do
            local row = laneHead[cat]
            if row ~= nil and row.state == "PAUSED" and not usedCat[cat]
                and row.progress < 80
                and frame - (mem.competeAt[cat] or 0) > 600 then
                for _, a in ipairs(acts.cancel) do
                    if upper(a.category) == cat and upper(a.type) == row.type then
                        usedCat[cat] = true
                        mem.competeAt[cat] = frame
                        mem.pausedAt[cat .. "|" .. row.type] = nil
                        emit(a)
                        break
                    end
                end
            end
        end
    end

    local head = laneHead["VEHICLE"]
    local vehicleFree = (head == nil)
        or (head.state == "BUILDING" and head.progress >= 55 and (laneQueued["VEHICLE"] or 0) == 0)
    if vehicleFree and not usedCat["VEHICLE"] and (count[t.factory] or 0) > 0 then
        local pick = nil
        if miners < nRefinery and freeCash >= (COST[t.miner] or 1400) then
            pick = t.miner
        elseif tanks >= 6 and repairers == 0 and supports == 0 and freeCash >= 600 then
            pick = t.support -- becomes the repair platform once an engineer boards
        elseif enemyAir > 0 and supports < 2 and freeCash >= 600 then
            pick = t.support
        elseif freeCash >= 3200 and frame > 9000 and tanks >= 10 and nRefinery >= 3
            and not mem.expanded and mem.mcvJob == nil and home ~= nil
            and nearestField(home.x, home.y, 18) ~= nil then
            pick = t.mcv
        elseif tanks < PROFILE.tank_cap and freeCash >= (COST[t.tank] or 700) then
            pick = t.tank
        elseif tanks < PROFILE.tank_cap + 4 and freeCash >= 1400 then
            pick = t.tank
        end
        if pick ~= nil then
            for _, a in ipairs(acts.produce) do
                if upper(a.category) == "VEHICLE" and upper(a.type) == pick then
                    usedCat["VEHICLE"] = true
                    emit(a)
                    break
                end
            end
        end
    end

    local headI = laneHead["INFANTRY"]
    local infantryFree = (headI == nil)
        or (headI.state == "BUILDING" and headI.progress >= 55 and (laneQueued["INFANTRY"] or 0) == 0)
    if infantryFree and not usedCat["INFANTRY"] and (count[t.barracks] or 0) > 0 then
        local pick = nil
        if dogs < 2 and freeCash >= 200 then
            pick = t.dog
        elseif oilTarget ~= nil and engineers == 0 and freeCash >= 500 then
            pick = "ENGINEER"
        elseif rifles < PROFILE.rifle_cap and frame < 5200 and freeCash >= 200 then
            pick = t.rifle
        elseif tanks >= 6 and engineers == 0 and repairers == 0 and supports > 0
            and freeCash >= 500 then
            pick = "ENGINEER"
        elseif dogs < PROFILE.dog_cap and frame > 3200 and freeCash >= 200 then
            pick = t.dog
        end
        if pick ~= nil then
            for _, a in ipairs(acts.produce) do
                if upper(a.category) == "INFANTRY" and upper(a.type) == pick then
                    usedCat["INFANTRY"] = true
                    emit(a)
                    break
                end
            end
        end
    end

    -- -------------------------------------------------- macro: base repairs
    local repaired = 0
    if credits >= 300 then -- repairing costs a stream of money: skip while broke
        for _, b in ipairs(buildings) do
            if (b.health or 100) < 55 and repaired < 2 then
            local ua = byUnit[b.id]
            if ua ~= nil then
                for _, a in ipairs(ua) do
                    if a.kind == "repair" and not usedUnit[b.id] then
                        usedUnit[b.id] = true
                        repaired = repaired + 1
                        emit(a)
                        break
                    end
                end
            end
        end
    end

    -- -------------------------------------------------- raid state machine
    local anchor = nil
    do
        local bestKey, bestScore = nil, nil
        for k, e in pairs(mem.econ) do
            local age = frame - e.frame
            local cleared = mem.cleared[k]
            if age < PROFILE.sight_keep and (cleared == nil or frame - cleared > 2700) then
                local score = (e.refinery and 66 or 84) - age / 150
                if mem.enemyBase ~= nil then
                    score = score - dist(e.x, e.y, mem.enemyBase.x, mem.enemyBase.y) * 0.25
                end
                if home ~= nil and dist(e.x, e.y, home.x, home.y) < 12 then
                    score = score - 45 -- enemy economy on our doorstep: guards own it
                end
                if bestScore == nil or score > bestScore then
                    bestKey, bestScore = k, score
                end
            end
        end
        if bestKey ~= nil then
            local e = mem.econ[bestKey]
            anchor = { x = e.x, y = e.y, key = bestKey, frame = frame }
            anchor.hasDefense = enemyPowerNear(e.x, e.y) >= 1.6
        elseif mem.enemyBase ~= nil then
            anchor = { x = mem.enemyBase.x, y = mem.enemyBase.y, key = nil, frame = frame }
            anchor.hasDefense = false
        end
        if anchor ~= nil then mem.anchor = anchor end
    end

    -- split armor: first tanks guard home, the rest form the raid group
    local orderedTanks = {}
    for _, u in ipairs(tankList) do orderedTanks[#orderedTanks + 1] = u end
    table.sort(orderedTanks, function(a, b) return mem.reg[a.id] < mem.reg[b.id] end)
    local guardCap = 2
    if mem.armorMax >= 3 then guardCap = 3 end
    if frame > 8000 and #orderedTanks >= 10 then guardCap = 4 end
    local guardSet, raidTanks = {}, {}
    for i, u in ipairs(orderedTanks) do
        if i <= guardCap then guardSet[u.id] = true else raidTanks[#raidTanks + 1] = u end
    end

    local raidThreshold = 4 + math.min(4, math.floor(mem.armorMax / 3))
    local raidHealth, raidNear = 0, 0
    for _, u in ipairs(raidTanks) do
        raidHealth = raidHealth + (u.health or 100)
        if anchor ~= nil and dist(u.x, u.y, anchor.x, anchor.y) < 12 then
            raidNear = raidNear + 1
        end
    end
    local raidAvg = #raidTanks > 0 and raidHealth / #raidTanks or 100

    if mem.raidUntil > frame then
        mem.raidMode = "retreat"
    elseif anchor ~= nil and mem.anchor ~= nil and mem.anchor.key ~= nil
        and #raidTanks >= raidThreshold + (anchor.hasDefense and 1 or 0)
        and raidAvg >= 55 then
        mem.raidMode = "commit"
    elseif mem.raidMode == "commit" then
        -- pull out when the local fight turned bad or the group bled out
        local enemyPow = anchor ~= nil and enemyPowerNear(anchor.x, anchor.y) or 99
        local localPow = anchor ~= nil and myPowerNear(anchor.x, anchor.y) or 0
        if raidNear < raidThreshold - 1 or raidAvg < 45 or localPow < enemyPow * 0.8 then
            mem.raidMode = "stage"
            mem.raidUntil = frame + 700
        end
    else
        mem.raidMode = "stage"
    end

    -- a committed group that finds nothing left to kill marks the spot done
    if mem.raidMode == "commit" and anchor ~= nil and anchor.key ~= nil and raidNear >= 2 then
        local anyEcon = false
        for _, e in ipairs(enemies) do
            if dist(e.x, e.y, anchor.x, anchor.y) < 16
                and (ENEMY_MINER[upper(e.type)] or ENEMY_REFINERY[upper(e.type)]) then
                anyEcon = true
                break
            end
        end
        if not anyEcon then
            mem.cleared[anchor.key] = frame
            mem.raidMode = "stage"
            mem.anchor = nil
        end
    end

    local stage = nil
    if home ~= nil and anchor ~= nil then
        local reach = math.min(0.55, 26 / math.max(1.0, dist(home.x, home.y, anchor.x, anchor.y)))
        stage = {
            x = math.max(2, math.min(500, home.x + (anchor.x - home.x) * reach)),
            y = math.max(2, math.min(500, home.y + (anchor.y - home.y) * reach)),
        }
    end

    local guardPost = nil
    if home ~= nil then
        local cx, cy, n = 0, 0, 0
        for _, b in ipairs(buildings) do
            if upper(b.type) == t.refinery then
                cx, cy, n = cx + b.x, cy + b.y, n + 1
            end
        end
        if n > 0 then
            guardPost = { x = cx / n, y = cy / n }
            if anchor ~= nil then
                local d = math.max(1.0, dist(guardPost.x, guardPost.y, anchor.x, anchor.y))
                guardPost.x = guardPost.x + (anchor.x - guardPost.x) / d * 3
                guardPost.y = guardPost.y + (anchor.y - guardPost.y) / d * 3
            end
        else
            guardPost = { x = home.x, y = home.y }
        end
    end

    local threats = {}
    if defending and home ~= nil then
        for _, e in ipairs(enemies) do
            local ty = upper(e.type)
            if (e.category == "vehicle" and not ENEMY_MINER[ty]) or e.category == "infantry" then
                for _, spot in ipairs(econSpots) do
                    if dist(e.x, e.y, spot.x, spot.y) < 14 then
                        threats[#threats + 1] = e
                        break
                    end
                end
            end
        end
    end

    -- --------------------------------------------------------- unit intents
    local intents = {}
    local function addIntent(u, a, priority)
        if a ~= nil and not usedUnit[u.id] and priority ~= nil then
            intents[#intents + 1] = { u = u, a = a, p = priority }
        end
    end
    local function due(id, cd) return frame - (mem.last[id] or -10000) >= cd end

    -- Enemy chase ranges: harvesters are worth a long run, armor is not.
    local function bestAttack(u, chase)
        local ua = byUnit[u.id]
        if ua == nil then return nil end
        local best, bestScore = nil, nil
        for _, a in ipairs(ua) do
            if a.kind == "attack" and due(u.id, PROFILE.attack_cd) then
                local e = a.target ~= nil and enemyById[a.target] or nil
                if e ~= nil then
                    local ty = upper(e.type)
                    local d = dist(u.x, u.y, e.x, e.y)
                    local base
                    if ENEMY_MINER[ty] then base = 100
                    elseif e.category == "aircraft" then base = 90
                    elseif e.category == "vehicle" then base = 72
                    elseif ENEMY_REFINERY[ty] then base = 62
                    elseif ENEMY_WARFACTORY[ty] then base = 54
                    elseif ENEMY_YARD[ty] then base = 50
                    elseif e.category == "infantry" then base = 58
                    elseif ENEMY_DEFENSE[ty] then base = 32
                    else base = 24 end
                    local score = base - d * 2.0
                    if d > (ENEMY_MINER[ty] and chase or 9) then score = score - 200 end
                    -- futile-charge gate: only bite off fights we can chew
                    local enemyLocal = enemyPowerNear(e.x, e.y)
                    local myLocal = myPowerNear(e.x, e.y) + 1
                    if ENEMY_MINER[ty] then
                        if myLocal < enemyLocal * 0.5 then score = score - 120 end
                    else
                        if myLocal < enemyLocal * 0.85 + 0.5 then score = score - 120 end
                    end
                    if ENEMY_DEFENSE[ty] and myLocal < 1.5 then score = score - 80 end
                    if bestScore == nil or score > bestScore then
                        best, bestScore = a, score
                    end
                end
            end
        end
        if best ~= nil and bestScore >= 20 then
            return best, bestScore
        end
        return nil, nil
    end

    local function bestMove(u, goal, wantAttackMove)
        local ua = byUnit[u.id]
        if ua == nil or goal == nil then return nil end
        local best, bestValue = nil, nil
        local gDist = dist(u.x, u.y, goal.x, goal.y)
        for _, a in ipairs(ua) do
            if (a.kind == "move" or a.kind == "attack_move") and a.x ~= nil and a.y ~= nil then
                local value = (gDist - dist(a.x, a.y, goal.x, goal.y)) * 3.0
                if (a.kind == "attack_move") == wantAttackMove then value = value + 6 end
                local v = mem.visit[u.id .. "|" .. a.x .. "," .. a.y]
                if v ~= nil and frame - v < 240 then value = value - 9 end
                if bestValue == nil or value > bestValue then
                    best, bestValue = a, value
                end
            end
        end
        if best ~= nil and bestValue >= 4 then
            return best, bestValue
        end
        return nil, nil
    end

    local defenderBoost = {}
    if #threats > 0 and #raidTanks > 0 and home ~= nil then
        table.sort(threats, function(a, b)
            return dist(a.x, a.y, home.x, home.y) < dist(b.x, b.y, home.x, home.y)
        end)
        local tx, ty = threats[1].x, threats[1].y
        local recall = {}
        for _, u in ipairs(raidTanks) do recall[#recall + 1] = u end
        table.sort(recall, function(a, b)
            return dist(a.x, a.y, tx, ty) < dist(b.x, b.y, tx, ty)
        end)
        for i = 1, math.min(3, #recall) do defenderBoost[recall[i].id] = true end
    end

    for _, u in ipairs(units) do
        local ty = upper(u.type or "")
        local isTank = ty == t.tank
        local isDog = ty == t.dog
        local isRifle = ty == t.rifle
        local isMiner = ty == t.miner
        local isMcv = ty == "AMCV" or ty == "SMCV"
        local isEngineer = ty == "ENGINEER"
        local isSupport = ty == t.support

        if isEngineer then
            if mem.oilJob ~= nil then
                local cap = nil
                for _, a in ipairs(byUnit[u.id] or {}) do
                    if a.kind == "capture" and a.target == mem.oilJob.id
                        and due(u.id, PROFILE.job_cd) then
                        cap = a
                        break
                    end
                end
                if cap ~= nil then
                    addIntent(u, cap, 66)
                else
                    local a, v = bestMove(u, mem.oilJob, false)
                    if a ~= nil and due(u.id, PROFILE.move_cd) then addIntent(u, a, 30 + (v or 0)) end
                end
            else
                local board = nil
                for _, a in ipairs(byUnit[u.id] or {}) do
                    if a.kind == "board" and due(u.id, PROFILE.job_cd) then
                        board = a
                        break
                    end
                end
                if board ~= nil then
                    addIntent(u, board, 62)
                else
                    local goal = guardPost or home
                    if supports > 0 then
                        local nearest = nil
                        for _, v in ipairs(units) do
                            if upper(v.type or "") == t.support and v.mode ~= "repair" then
                                if nearest == nil
                                    or dist(u.x, u.y, v.x, v.y) < dist(u.x, u.y, nearest.x, nearest.y) then
                                    nearest = v
                                end
                            end
                        end
                        if nearest ~= nil then goal = nearest end
                    end
                    local a, v = bestMove(u, goal, false)
                    if a ~= nil and due(u.id, PROFILE.move_cd) then addIntent(u, a, 28 + (v or 0)) end
                end
            end
        elseif isMcv then
            if yard == nil then
                -- opening MCV: the macro section already deployed it if the
                -- engine offered the action; otherwise shuffle to a spot
                -- where the footprint fits and deploy next step.
                local deployed = usedUnit[u.id]
                if not deployed and due(u.id, 40) and rally ~= nil then
                    local d = math.max(1.0, dist(u.x, u.y, rally.x, rally.y))
                    local goal = { x = u.x + (rally.x - u.x) / d * 4, y = u.y + (rally.y - u.y) / d * 4 }
                    local a, v = bestMove(u, goal, false)
                    if a ~= nil then addIntent(u, a, 150) end
                end
            else
                -- expansion MCV: walk to a far ore field, deploy, give up on timeout
                if mem.mcvJob == nil or mem.mcvJob.id ~= u.id then
                    local f = home ~= nil and nearestField(home.x, home.y, 18) or nil
                    if f ~= nil then
                        mem.mcvJob = { id = u.id, x = f.x, y = f.y, deadline = frame + 2400 }
                    elseif home ~= nil then
                        mem.mcvJob = { id = u.id, x = home.x, y = home.y, deadline = frame + 600 }
                    end
                end
                local job = mem.mcvJob
                if job ~= nil and job.id == u.id then
                    if frame > job.deadline and home ~= nil then job.x, job.y = home.x, home.y end
                    local a, v = bestMove(u, job, false)
                    if a ~= nil and due(u.id, 34) then addIntent(u, a, 46 + (v or 0)) end
                end
            end
        elseif isMiner then
            -- flee anything that hunts harvesters
            local hunted = false
            for _, e in ipairs(enemies) do
                if e.category == "vehicle" and not ENEMY_MINER[upper(e.type)]
                    and dist(e.x, e.y, u.x, u.y) < 7 then
                    hunted = true
                    break
                end
            end
            -- One harvest order starts the native ore -> dock -> ore cycle;
            -- it must be re-issued on its own cadence (mem.harvestAt), never
            -- crowded out by movement cooldowns, and the cycle stays
            -- hands-off for a while so travel orders cannot interrupt it.
            local sinceHarvest = frame - (mem.harvestAt[u.id] or -10000)
            if hunted then
                mem.harvestAt[u.id] = nil -- a flee cancels the mining cycle; re-arm it
                local a, v = bestMove(u, guardPost or home, false)
                if a ~= nil and due(u.id, PROFILE.flee_cd) then addIntent(u, a, 86) end
            elseif sinceHarvest >= PROFILE.harvest_cd then
                local harv = nil
                for _, a in ipairs(byUnit[u.id] or {}) do
                    if a.kind == "harvest" then
                        harv = a
                        break
                    end
                end
                if harv ~= nil then
                    mem.harvestAt[u.id] = frame
                    addIntent(u, harv, 50)
                elseif sinceHarvest >= PROFILE.harvest_quiet and due(u.id, PROFILE.move_cd) then
                    local f = mem.fieldFor[u.id]
                    if f ~= nil and dist(u.x, u.y, f.x, f.y) < 4
                        and frame - (mem.fieldAt[u.id] or 0) > 300 then
                        -- standing on the anchor with no ore to take: rotate
                        mem.fieldAt[u.id] = frame
                        local nextF = nil
                        for _, ff in ipairs(mem.fields) do
                            if ff ~= f and (nextF == nil
                                or dist(u.x, u.y, ff.x, ff.y) < dist(u.x, u.y, nextF.x, nextF.y)) then
                                nextF = ff
                            end
                        end
                        mem.fieldFor[u.id] = nextF or f
                    end
                    local goal = mem.fieldFor[u.id]
                    if goal == nil then goal = nearestField(u.x, u.y, nil) end
                    if goal == nil and home ~= nil then goal = { x = home.x, y = home.y } end
                    if goal ~= nil then
                        mem.fieldFor[u.id] = goal
                        local a, v = bestMove(u, goal, false)
                        if a ~= nil then addIntent(u, a, 34 + (v or 0)) end
                    end
                end
            end
        elseif isSupport and u.mode == "repair" then
            local fixed = nil
            for _, a in ipairs(byUnit[u.id] or {}) do
                if a.kind == "repair_vehicle" and due(u.id, PROFILE.repair_cd) then
                    local tgt = unitById[a.target]
                    if tgt ~= nil and upper(tgt.type or "") == t.tank
                        and (tgt.health or 100) <= 88 and dist(u.x, u.y, tgt.x, tgt.y) <= 11 then
                        fixed = a
                        break
                    end
                end
            end
            if fixed ~= nil then
                addIntent(u, fixed, 70)
            else
                local goal, bd = nil, nil
                for _, v in ipairs(tankList) do
                    if (v.health or 100) <= 85 then
                        local d = dist(u.x, u.y, v.x, v.y)
                        if bd == nil or d < bd then goal, bd = v, d end
                    end
                end
                if goal == nil and #raidTanks > 0 then
                    local cx, cy = 0, 0
                    for _, v in ipairs(raidTanks) do cx, cy = cx + v.x, cy + v.y end
                    goal = { x = cx / #raidTanks, y = cy / #raidTanks }
                end
                if goal == nil then goal = guardPost or home end
                local a, v = bestMove(u, goal, false)
                if a ~= nil and due(u.id, PROFILE.move_cd) then addIntent(u, a, 36 + (v or 0)) end
            end
        elseif isTank or isDog or isRifle or isSupport then
            local goal, chase = nil, 9
            local isGuard = isTank and guardSet[u.id] == true
            if isGuard or isRifle or (isSupport and mem.raidMode ~= "commit") then
                goal = guardPost or home
                if isRifle then chase = 6 end
                if isSupport then chase = 7 end
            end
            if goal == nil and isDog then
                local off = (mem.reg[u.id] % 3) * 5 - 5
                local base = mem.enemyBase or rally or home
                if base ~= nil then
                    goal = {
                        x = math.max(2, math.min(500, base.x + off)),
                        y = math.max(2, math.min(500, base.y - off)),
                    }
                    if dist(u.x, u.y, goal.x, goal.y) < 5 then goal = home or guardPost end
                end
                chase = 6
            end
            if goal == nil and isTank then
                if mem.raidMode == "commit" then
                    goal = anchor
                    chase = 28
                else
                    goal = stage or home
                    chase = mem.raidMode == "retreat" and 9 or 14
                end
            end
            -- economy defense overrides the raid: converge on the intruder
            if defending and (isTank or isSupport) and #threats > 0 then
                local tx, ty, td = nil, nil, nil
                for _, e in ipairs(threats) do
                    local d = dist(u.x, u.y, e.x, e.y)
                    if td == nil or d < td then tx, ty, td = e.x, e.y, d end
                end
                if tx ~= nil and (td < 26 or isGuard or defenderBoost[u.id]) then
                    goal = { x = tx, y = ty }
                    chase = 26
                end
            end

            -- wounded armor walks home instead of feeding the enemy
            local fled = false
            if isTank and (u.health or 100) < 28 then
                for _, e in ipairs(enemies) do
                    if e.category == "vehicle" and dist(e.x, e.y, u.x, u.y) < 6 then
                        local a, v = bestMove(u, stage or home, false)
                        if a ~= nil and due(u.id, PROFILE.flee_cd) then
                            addIntent(u, a, 84)
                            fled = true
                        end
                        break
                    end
                end
            end

            if not fled then
                local atk, as = bestAttack(u, chase)
                if atk ~= nil then
                    addIntent(u, atk, math.min(96, as))
                end
                if goal ~= nil and dist(u.x, u.y, goal.x, goal.y) >= 2.5
                    and due(u.id, PROFILE.move_cd) then
                    local a, v = bestMove(u, goal, isTank or isSupport)
                    if a ~= nil then
                        mem.visit[u.id .. "|" .. a.x .. "," .. a.y] = frame
                        addIntent(u, a, 22 + (v or 0))
                    end
                end
            end
        end
    end

    table.sort(intents, function(a, b) return a.p > b.p end)
    for _, it in ipairs(intents) do
        if #out >= cap then break end
        if not usedUnit[it.u.id] then
            usedUnit[it.u.id] = true
            mem.last[it.u.id] = frame
            out[#out + 1] = it.a.id
        end
    end

    if #out == 0 then return "wait" end
    return out
end
