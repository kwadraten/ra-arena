-- magnet-raid.lua: Yuri mirror opening built around fast Magnetron harassment.
--
-- The plan follows the human YR opening documented in bots/sparring/magnet-raid.md:
-- Bio Reactor -> Barracks -> Slave Miner -> War Factory -> Gattling screen ->
-- second Slave Miner -> Psychic Radar -> Magnetrons -> third Slave Miner ->
-- Battle Lab/Floating Disc only when the economy and anti-air screen allow it.
--
-- Rules kept deliberately strict:
--   * Every attack targets an object offered by api.actions("attack") in the
--     current snapshot. No target is remembered as alive/dead and no order is
--     assumed to have killed anything.
--   * The only non-enumerated orders are self-actions authorised by the
--     current unit.capabilities list (deploy/stop), exactly as the Lua SDK
--     documents parameterised actions.
--   * Harass targets are enemy miners first, then MCVs, then other vehicles.
--     Gattling Tanks screen the Magnetrons / shoot lifted vehicles, and also
--     form the standing anti-air core.
--
-- Single file, no require(), so it can be moved to any bot directory.

local TYPE = {
    power = "YAPOWR",
    barracks = "YABRCK",
    refinery = "YAREFN",
    factory = "YAWEAP",
    radar = "NAPSIS",
    lab = "YATECH",
    baseAA = "YAGGUN",
    minerUnit = "SMIN",
    gattling = "YTNK",
    magnetron = "TELE",
    lasher = "LTNK",
    disk = "DISK",
    initiate = "INIT",
    mcv = "PCV",
}

local MINER = { SMIN = true, HARV = true, CMIN = true }
local MCV = { PCV = true, SMCV = true, AMCV = true }
local REFINERY = { YAREFN = true, NAREFN = true, GAREFN = true }
local POWER = { YAPOWR = true, NAPOWR = true, GAPOWR = true, NANRCT = true }
local DEFENSE = {
    YAGGUN = true, YAPSYT = true, NALASR = true, NAFLAK = true, TESLA = true,
    GAPILL = true, ATESLA = true, NASAM = true, GTGCAN = true, NATBNK = true,
}
local AA_UNIT = { YTNK = true, HTK = true, FV = true }
local AA_BUILDING = { YAGGUN = true, NAFLAK = true, NASAM = true, YAPSYT = true, ATESLA = true, TESLA = true }
local AIR = { DISK = true, ZEP = true, ORCA = true, BEAG = true, SHAD = true, JUMPJET = true, SCHP = true, COSMO = true }
local VEHICLE_VALUE = {
    APOC = 1750, BFRT = 2000, MIND = 1750, TTNK = 1200, TNKD = 900, MTNK = 700,
    HTNK = 900, LTNK = 700, MGTK = 1000, SREF = 1200, V3 = 800, DRON = 500,
    CAOS = 1000, TELE = 1000, DISK = 1750, HARV = 1400, CMIN = 1400, SMIN = 1750,
}
local COST = {
    YAPOWR = 600, YABRCK = 500, YAREFN = 1750, YAWEAP = 2000, NAPSIS = 1000,
    YATECH = 2000, YAGGUN = 1000, YTNK = 600, TELE = 1000, LTNK = 700,
    DISK = 1750, INIT = 200, SMIN = 1750,
}

local function sq(ax, ay, bx, by)
    local dx, dy = ax - bx, ay - by
    return dx * dx + dy * dy
end

local function dist(ax, ay, bx, by)
    return math.sqrt(sq(ax, ay, bx, by))
end

local function count(list, typ)
    local n = 0
    for _, x in ipairs(list) do
        if x.type == typ then n = n + 1 end
    end
    return n
end

local function findProduce(actions, typ, category)
    for _, a in ipairs(actions) do
        if a.kind == "produce" and a.type == typ and a.category == category then
            return a
        end
    end
    return nil
end

local function hasCap(unit, cap)
    if not unit or not unit.capabilities then return false end
    for _, c in ipairs(unit.capabilities) do
        if c == cap then return true end
    end
    return false
end

local function nearest(list, x, y)
    local best, bestD
    for _, e in ipairs(list) do
        local d = sq(e.x, e.y, x, y)
        if not bestD or d < bestD then best, bestD = e, d end
    end
    return best, bestD and math.sqrt(bestD) or math.huge
end

local function countNear(list, x, y, radius)
    local n, r2 = 0, radius * radius
    for _, e in ipairs(list) do
        if sq(e.x, e.y, x, y) <= r2 then n = n + 1 end
    end
    return n
end

local function isAir(e)
    return e.category == "aircraft" or AIR[e.type] == true
end

-- Memory lives in this closure and survives decisions. Only observations and
-- order receipts are stored; no target is ever marked killed by us.
local mem = {
    orderAt = {},
    orderKey = {},
    visits = {},
    magTarget = {},
    lastProduce = {},
    lastPlace = -1000,
    lastDeploy = -1000,
    lastLog = -1000,
}

local function canSend(id, frame, key, cooldown)
    local last = mem.orderAt[id]
    if last and frame - last < cooldown and mem.orderKey[id] == key then
        return false
    end
    return true
end

local function markSent(id, frame, key)
    mem.orderAt[id] = frame
    mem.orderKey[id] = key
end

local function addOrder(out, a, priority, key, frame, usedUnits)
    if not a or not a.id then return end
    local unitKey = a.unit and ("u:" .. a.unit) or nil
    if unitKey and usedUnits[unitKey] then return end
    if unitKey then usedUnits[unitKey] = true end
    out[#out + 1] = { id = a.id, priority = priority or 50, key = key }
    if a.unit then markSent(a.unit, frame, key or (a.kind or "?")) end
end

local function choosePlace(actions, buildings, terrain, homeX, homeY, frame)
    local best, bestScore
    local ore = {}
    for _, c in ipairs(terrain) do
        if c.kind == 5 then ore[#ore + 1] = c end
    end
    for _, a in ipairs(actions) do
        if a.kind == "place" and a.x and a.y then
            local score
            if a.type == TYPE.refinery then
                local _, od = nearest(ore, a.x, a.y)
                score = -4 * od - 0.8 * dist(a.x, a.y, homeX, homeY)
                -- Spread refineries over separate patches; a second dock on the
                -- same patch is worth less than opening the next one.
                for _, b in ipairs(buildings) do
                    if b.type == TYPE.refinery and sq(a.x, a.y, b.x, b.y) < 25 then
                        score = score - 18
                    end
                end
            else
                score = -3 * dist(a.x, a.y, homeX, homeY)
            end
            score = score - 0.15 * (mem.visits["place:" .. a.x .. "," .. a.y] or 0)
            if not bestScore or score > bestScore then
                best, bestScore = a, score
            end
        end
    end
    if best then
        local k = "place:" .. best.x .. "," .. best.y
        mem.visits[k] = (mem.visits[k] or 0) + 1
    end
    return best
end

local function chooseMove(actions, unit, gx, gy, frame)
    local best, bestScore
    for _, a in ipairs(actions) do
        if (a.kind == "move" or a.kind == "attack_move") and a.x and a.y then
            local gain = sq(unit.x, unit.y, gx, gy) - sq(a.x, a.y, gx, gy)
            local key = unit.id .. "|" .. a.x .. "," .. a.y
            local score = gain
                + (a.kind == "attack_move" and 8 or 0)
                - (mem.visits[key] or 0) * 5
                - (mem.orderAt[unit.id] and frame - mem.orderAt[unit.id] < 18 and 40 or 0)
            if not bestScore or score > bestScore then
                best, bestScore = a, score
            end
        end
    end
    if best then
        local key = unit.id .. "|" .. best.x .. "," .. best.y
        mem.visits[key] = (mem.visits[key] or 0) + 1
    end
    return best
end

local function targetScore(unit, e, ctx, focusID)
    local t = e.type or ""
    local cat = e.category or ""
    local ux, uy = unit.x, unit.y
    local d = dist(ux, uy, e.x, e.y)
    local hp = e.health or 100
    local aa = countNear(ctx.aa, e.x, e.y, 7)
    local df = countNear(ctx.defenses, e.x, e.y, 8)
    local s

    if unit.type == TYPE.magnetron then
        -- Magnetic beam is a vehicle-only lift; buildings are a last-resort
        -- chip and infantry/air are untouchable for a Magnetron.
        if cat ~= "vehicle" and cat ~= "naval" then return -1e9 end
        if MINER[t] then
            s = 260
        elseif MCV[t] then
            s = 190
        else
            s = 70 + (VEHICLE_VALUE[t] or 80) / 40
        end
        s = s + (100 - hp) * 0.45 - d * 0.7
        local ref, rd = nearest(ctx.refineries, e.x, e.y)
        if ref and rd <= 7 then s = s + 24 end
        s = s - aa * 14 - df * 9
        if hp <= 35 then s = s - aa * 10 end
        if e.id == focusID then s = s + 18 end
    elseif unit.type == TYPE.gattling then
        if isAir(e) then
            s = 300
        elseif e.id == focusID then
            s = 220                 -- shoot the vehicle a Magnetron is lifting
        elseif cat == "infantry" then
            s = 120
        elseif cat == "vehicle" then
            s = 85 + (100 - hp) * 0.3
        elseif cat == "building" then
            s = 12
        else
            s = 8
        end
        s = s - d * 0.35
    elseif unit.type == TYPE.disk then
        if REFINERY[t] then
            s = 300                 -- drain the enemy slave miner/refinery
        elseif POWER[t] then
            s = 250                 -- cut the enemy grid
        elseif DEFENSE[t] then
            s = 190                 -- disable one powered defence
        elseif cat == "building" then
            s = 100
        elseif cat == "infantry" then
            s = 55
        else
            s = 25
        end
        s = s - aa * 45 - df * 25
        if hp <= 40 then s = s - 80 end
        s = s - d * 0.2
    elseif unit.type == TYPE.lasher then
        if cat == "infantry" then
            s = 110
        elseif MINER[t] then
            s = 100
        elseif cat == "vehicle" then
            s = 85
        elseif cat == "building" then
            s = 18
        else
            s = 6
        end
        s = s - d * 0.35
    elseif unit.type == TYPE.initiate then
        if cat == "infantry" then
            s = 90
        elseif cat == "vehicle" then
            s = 10
        elseif cat == "building" then
            s = -20
        else
            s = 0
        end
        s = s - d * 0.5
    else
        if cat == "infantry" then
            s = 60
        elseif cat == "vehicle" then
            s = 55
        elseif cat == "building" then
            s = 20
        else
            s = 10
        end
        s = s - d * 0.3
    end
    return s
end

local function chooseAttack(actions, unit, emap, ctx, focusID)
    local best, bestScore
    for _, a in ipairs(actions) do
        if a.kind == "attack" and a.target then
            local e = emap[a.target]
            if e and (e.health == nil or e.health > 0) then
                local s = targetScore(unit, e, ctx, focusID)
                if s > -1e8 and (not bestScore or s > bestScore) then
                    best, bestScore = a, s
                end
            end
        end
    end
    return best, bestScore
end

local function newContext(enemies)
    local ctx = {
        enemies = enemies,
        emap = {},
        miners = {}, refineries = {}, powers = {}, aa = {}, defenses = {},
        air = {}, infantry = {}, vehicles = {}, buildings = {},
    }
    for _, e in ipairs(enemies) do
        ctx.emap[e.id] = e
        local t = e.type or ""
        local cat = e.category or ""
        if MINER[t] then ctx.miners[#ctx.miners + 1] = e end
        if REFINERY[t] then ctx.refineries[#ctx.refineries + 1] = e end
        if POWER[t] then ctx.powers[#ctx.powers + 1] = e end
        if AA_UNIT[t] or AA_BUILDING[t] then ctx.aa[#ctx.aa + 1] = e end
        if DEFENSE[t] then ctx.defenses[#ctx.defenses + 1] = e end
        if isAir(e) then ctx.air[#ctx.air + 1] = e end
        if cat == "infantry" then ctx.infantry[#ctx.infantry + 1] = e end
        if cat == "vehicle" or cat == "naval" then ctx.vehicles[#ctx.vehicles + 1] = e end
        if cat == "building" then ctx.buildings[#ctx.buildings + 1] = e end
    end
    return ctx
end

local function currentFocus(ctx)
    local best, bestFrame = nil, -1
    for _, m in pairs(mem.magTarget) do
        local e = ctx.emap[m.target]
        if e and m.frame > bestFrame then
            best, bestFrame = e, m.frame
        end
    end
    return best and best.id or nil
end

return function(api)
    local frame = api.frame()
    local actions = api.actions()
    local units = api.units()
    local buildings = api.buildings()
    local production = api.production()
    local economy = api.economy()
    local terrain = api.terrain()
    local enemies = api.enemies()
    local rally = api.rally()
    local credits = economy and tonumber(economy.credits) or 0
    local powerOutput = economy and tonumber(economy.powerOutput) or 0
    local powerDrain = economy and tonumber(economy.powerDrain) or 0
    local surplus = powerOutput - powerDrain
    local out = {}
    local usedUnits = {}
    local cap = 1
    if api.limits then
        local lim = api.limits()
        if lim and lim.maxOrdersPerStep then cap = math.max(1, lim.maxOrdersPerStep) end
    end

    -- ---------------- deploy / place -------------------------------------
    local mcv
    local homeX, homeY, homeN = 0, 0, 0
    for _, b in ipairs(buildings) do
        homeX, homeY, homeN = homeX + b.x, homeY + b.y, homeN + 1
        if b.type == TYPE.factory or b.type == "YACNST" then
            if b.type == "YACNST" then mcv = mcv or b end
        end
    end
    if homeN > 0 then
        homeX, homeY = homeX / homeN, homeY / homeN
    elseif #units > 0 then
        homeX, homeY = units[1].x, units[1].y
    elseif rally then
        homeX, homeY = rally.x, rally.y
    else
        homeX, homeY = 88, 88
    end

    local deploy = api.actions("deploy")
    for _, a in ipairs(deploy) do
        local u = a.unit and api.unit(a.unit) or nil
        if not u or not u.type or u.type == TYPE.mcv or string.find(u.type, "MCV", 1, true) then
            if frame - mem.lastDeploy >= 18 then
                mem.lastDeploy = frame
                addOrder(out, a, 200, "deploy", frame, usedUnits)
            end
            break
        end
    end

    local place = api.actions("place")
    if #place > 0 and frame - mem.lastPlace >= 12 then
        local p = choosePlace(place, buildings, terrain, homeX, homeY, frame)
        if p then
            mem.lastPlace = frame
            addOrder(out, p, 198, "place", frame, usedUnits)
        end
    end

    -- ---------------- snapshot folding -----------------------------------
    local have, inflight, queued = {}, {}, {}
    local buildingBusy, readyBuilding = false, false
    for _, u in ipairs(units) do
        if u.type then have[u.type] = (have[u.type] or 0) + 1 end
    end
    for _, b in ipairs(buildings) do
        if b.type then have[b.type] = (have[b.type] or 0) + 1 end
    end
    for _, p in ipairs(production) do
        local n = 1 + (tonumber(p.queued) or 0)
        if p.type then
            inflight[p.type] = (inflight[p.type] or 0) + n
            queued[p.type] = (queued[p.type] or 0) + (tonumber(p.queued) or 0)
        end
        local st = p.state or ""
        local isBuildingRow = p.category == "building" or p.category == "defense"
        if isBuildingRow and st == "ready" then readyBuilding = true end
        if isBuildingRow and (st == "building" or st == "paused") then
            buildingBusy = true
        end
    end
    local function need(typ, target)
        return (have[typ] or 0) + (inflight[typ] or 0) < target
    end
    local ctx = newContext(enemies)
    local focusID = currentFocus(ctx)
    local enemyAir = #ctx.air
    local enemyEco = #ctx.refineries + #ctx.powers
    -- YAREFN is placed as a building but may pack itself into an SMIN to
    -- reach ore. Both count as one slave-miner economy unit.
    local minerCount = (have[TYPE.refinery] or 0) + (have[TYPE.minerUnit] or 0)
        + (inflight[TYPE.refinery] or 0) + (inflight[TYPE.minerUnit] or 0)

    -- ---------------- production ------------------------------------------
    local produces = api.actions("produce")
    local unitPick = {}
    local function pickUnit(category, typ, priority, target, floor)
        if unitPick[category] then return end
        if not need(typ, target) then return end
        local a = findProduce(produces, typ, category)
        if not a then return end
        if credits < (floor or math.min(COST[typ] or 500, 300)) then return end
        unitPick[category] = { action = a, priority = priority }
    end

    -- Anti-air first: two Gattlings are the standing screen. Magnetrons only
    -- start after that because an unescorted Mag dies to one aircraft or a
    -- few riflemen.
    if (have[TYPE.factory] or 0) > 0 then
        if enemyAir > 0 and need(TYPE.gattling, 4) then
            pickUnit("vehicle", TYPE.gattling, 160, 4, 300)
        elseif need(TYPE.gattling, 2) then
            pickUnit("vehicle", TYPE.gattling, 155, 2, 300)
        elseif (have[TYPE.radar] or 0) > 0 and need(TYPE.magnetron, 2) then
            pickUnit("vehicle", TYPE.magnetron, 152, 2, 500)
        elseif need(TYPE.gattling, 3) then
            pickUnit("vehicle", TYPE.gattling, 148, 3, 300)
        elseif #ctx.vehicles > 0 and need(TYPE.magnetron, 3) then
            pickUnit("vehicle", TYPE.magnetron, 142, 3, 600)
        elseif need(TYPE.lasher, 2) then
            pickUnit("vehicle", TYPE.lasher, 132, 2, 350)
        elseif (have[TYPE.lab] or 0) > 0 and enemyEco > 0
            and need(TYPE.disk, 1) and (have[TYPE.gattling] or 0) >= 3 then
            pickUnit("vehicle", TYPE.disk, 138, 1, 900)
        elseif need(TYPE.gattling, 4) then
            pickUnit("vehicle", TYPE.gattling, 128, 4, 300)
        end
    end
    if (have[TYPE.barracks] or 0) > 0 and need(TYPE.initiate, 2) then
        pickUnit("infantry", TYPE.initiate, 118, 2, 120)
    end

    local buildingPick
    local function pickBuilding(typ, priority, target, floor)
        if buildingPick or buildingBusy or readyBuilding then return end
        if not need(typ, target) then return end
        local category = typ == TYPE.baseAA and "defense" or "building"
        local a = findProduce(produces, typ, category)
        if not a then return end
        if credits < (floor or math.min(COST[typ] or 800, 600)) then return end
        buildingPick = { action = a, priority = priority }
    end

    local wantPower = 1
    if minerCount >= 1 and ((have[TYPE.radar] or 0) + (have[TYPE.lab] or 0) > 0
        or surplus < 90) then
        wantPower = 2
    end
    if enemyAir > 0 and (have[TYPE.baseAA] or 0) > 0 then wantPower = math.max(wantPower, 3) end

    if (have[TYPE.power] or 0) == 0 then
        pickBuilding(TYPE.power, 175, 1, 300)
    elseif (have[TYPE.barracks] or 0) == 0 then
        pickBuilding(TYPE.barracks, 173, 1, 300)
    elseif minerCount < 1 then
        pickBuilding(TYPE.refinery, 171, 1, 900)
    elseif (have[TYPE.factory] or 0) == 0 then
        pickBuilding(TYPE.factory, 169, 1, 900)
    elseif minerCount < 2 then
        pickBuilding(TYPE.refinery, 167, 2, 900)
    elseif (have[TYPE.radar] or 0) == 0 then
        pickBuilding(TYPE.radar, 166, 1, 600)
    elseif enemyAir > 0 and need(TYPE.baseAA, 1) and (have[TYPE.factory] or 0) > 0 then
        pickBuilding(TYPE.baseAA, 165, 1, 600)
    elseif minerCount < 3 then
        pickBuilding(TYPE.refinery, 163, 3, 900)
    elseif (have[TYPE.lab] or 0) == 0
        and (have[TYPE.magnetron] or 0) + (inflight[TYPE.magnetron] or 0) >= 2 then
        pickBuilding(TYPE.lab, 161, 1, 900)
    elseif (have[TYPE.lab] or 0) > 0 and need(TYPE.baseAA, 1) then
        pickBuilding(TYPE.baseAA, 150, 1, 600)
    end
    -- Extra power can be postponed by the main chain (for example while the
    -- lab is unaffordable), but a brown-out must still be fixed eventually.
    if not buildingPick and (have[TYPE.power] or 0) < wantPower then
        pickBuilding(TYPE.power, 145, wantPower, 300)
    end

    if buildingPick then
        addOrder(out, buildingPick.action, buildingPick.priority, "prod:building", frame, usedUnits)
    end
    for category, pick in pairs(unitPick) do
        addOrder(out, pick.action, pick.priority, "prod:" .. category, frame, usedUnits)
    end

    -- ---------------- repairs ---------------------------------------------
    for _, a in ipairs(api.actions("repair")) do
        local b = a.unit and api.unit(a.unit) or nil
        if b and (b.health or 100) <= 45 and credits >= 400 then
            addOrder(out, a, 140, "repair", frame, usedUnits)
        end
    end

    -- ---------------- tactical order collection ---------------------------
    local byUnit = {}
    for _, a in ipairs(actions) do
        if a.unit then
            local t = byUnit[a.unit]
            if not t then t = {}; byUnit[a.unit] = t end
            t[#t + 1] = a
        end
    end

    local baseGoalX, baseGoalY
    if #ctx.buildings > 0 then
        local sx, sy = 0, 0
        for _, e in ipairs(ctx.buildings) do sx, sy = sx + e.x, sy + e.y end
        baseGoalX, baseGoalY = sx / #ctx.buildings, sy / #ctx.buildings
    elseif rally then
        baseGoalX, baseGoalY = rally.x, rally.y
    else
        baseGoalX, baseGoalY = homeX, homeY
    end

    local function escortGoal(unit)
        local mag, md = nearest(
            (function()
                local list = {}
                for _, u in ipairs(units) do
                    if u.type == TYPE.magnetron then list[#list + 1] = u end
                end
                return list
            end)(), unit.x, unit.y)
        if mag and md > 5 then return mag.x, mag.y end
        return baseGoalX, baseGoalY
    end

    local function handleCombatUnit(u)
        local list = byUnit[u.id] or {}
        local key = "idle"
        if u.type == TYPE.magnetron then
            -- Optional lift-drop: only for a miner that was working next to a
            -- refinery and only when the interface actually advertises "stop".
            local m = mem.magTarget[u.id]
            if m and m.dropped ~= true and hasCap(u, "stop") then
                local e = ctx.emap[m.target]
                if e and MINER[e.type] then
                    local ref, rd = nearest(ctx.refineries, e.x, e.y)
                    if ref and rd <= 8 and dist(u.x, u.y, ref.x, ref.y) <= 16
                        and frame - (m.frame or frame) >= 20 then
                        local stop = api.order("stop", u.id)
                        if stop then
                            m.dropped = true
                            addOrder(out, { id = stop, unit = u.id, kind = "stop" }, 170,
                                "stop", frame, usedUnits)
                            return
                        end
                    end
                end
            end
            local a, score = chooseAttack(list, u, ctx.emap, ctx, focusID)
            if a then
                key = "attack:" .. tostring(a.target)
                if canSend(u.id, frame, key, 72) then
                    mem.magTarget[u.id] = { target = a.target, frame = frame, dropped = false }
                    focusID = a.target
                    addOrder(out, a, score or 100, key, frame, usedUnits)
                end
                return
            end
            -- No liftable vehicle visible: walk toward the enemy ore line/base.
            local gx, gy = baseGoalX, baseGoalY
            local miner = ctx.miners[1]
            if miner then gx, gy = miner.x, miner.y
            elseif ctx.refineries[1] then gx, gy = ctx.refineries[1].x, ctx.refineries[1].y end
            if sq(u.x, u.y, gx, gy) > 9 then
                local move = chooseMove(list, u, gx, gy, frame)
                if move and canSend(u.id, frame, "move:" .. move.x .. "," .. move.y, 24) then
                    addOrder(out, move, 90, "move:" .. move.x .. "," .. move.y, frame, usedUnits)
                end
            end
            return
        end

        local a, score = chooseAttack(list, u, ctx.emap, ctx, focusID)
        if a then
            key = "attack:" .. tostring(a.target)
            if canSend(u.id, frame, key, u.type == TYPE.gattling and 36 or 48) then
                addOrder(out, a, score or 90, key, frame, usedUnits)
            end
            return
        end

        local gx, gy
        if u.type == TYPE.initiate then
            gx, gy = baseGoalX, baseGoalY
        elseif u.type == TYPE.disk then
            local ref = ctx.refineries[1]
            local pw = ctx.powers[1]
            if ref then gx, gy = ref.x, ref.y
            elseif pw then gx, gy = pw.x, pw.y
            else gx, gy = baseGoalX, baseGoalY end
        elseif u.type == TYPE.gattling or u.type == TYPE.lasher then
            gx, gy = escortGoal(u)
        else
            gx, gy = baseGoalX, baseGoalY
        end
        if sq(u.x, u.y, gx, gy) > 9 then
            local move = chooseMove(list, u, gx, gy, frame)
            if move and canSend(u.id, frame, "move:" .. move.x .. "," .. move.y, 24) then
                addOrder(out, move, 80, "move:" .. move.x .. "," .. move.y, frame, usedUnits)
            end
        end
    end

    -- Magnetrons first so the Gattlings get this tick's lift target.
    for _, u in ipairs(units) do
        if u.type == TYPE.magnetron then handleCombatUnit(u) end
    end
    for _, u in ipairs(units) do
        if u.type ~= TYPE.magnetron then
            if u.type == TYPE.minerUnit then
                local list = byUnit[u.id] or {}
                local bestH, bestAction, bestKey
                for _, a in ipairs(list) do
                    if a.kind == "harvest" and a.x and a.y then
                        local d = sq(u.x, u.y, a.x, a.y)
                        local k = "harvest:" .. a.x .. "," .. a.y
                        if not bestH or d < bestH then
                            bestH, bestAction, bestKey = d, a, k
                        end
                    end
                end
                if bestAction and canSend(u.id, frame, bestKey, 60) then
                    addOrder(out, bestAction, 70, bestKey, frame, usedUnits)
                end
            elseif u.type == TYPE.initiate or u.type == TYPE.gattling
                or u.type == TYPE.lasher or u.type == TYPE.disk then
                handleCombatUnit(u)
            end
        end
    end

    -- Sparse trace heartbeat for reviewing the opening; no gameplay meaning.
    if frame - mem.lastLog >= 900 then
        mem.lastLog = frame
        api.log("f" .. frame, "cash", credits, "ref", minerCount,
            "gat", have[TYPE.gattling] or 0, "mag", have[TYPE.magnetron] or 0,
            "disc", have[TYPE.disk] or 0, "air", enemyAir, "eco", enemyEco)
    end

    if #out == 0 then return nil end
    table.sort(out, function(a, b) return a.priority > b.priority end)
    local ids = {}
    for _, o in ipairs(out) do
        ids[#ids + 1] = o.id
        if #ids >= cap then break end
    end
    if #ids == 1 then return ids[1] end
    return ids
end
