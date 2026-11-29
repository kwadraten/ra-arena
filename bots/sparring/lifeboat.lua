-- lifeboat: Allied anti-loss sparring bot built around one saved amphibious
-- transport and one spare, undeployed MCV.
--
-- Why this shape (public human play and retail rules):
--   * A human defence against losing the conyard is a spare MCV; it needs
--     War Factory + Service Depot, not a deployed conyard.
--   * An Allied MCV is size 6 and an Amphibious Transport (LCRF) has 12 slots,
--     so one ferry can carry it.  The ferry is amphibious and can pick the MCV
--     up on land, but boarding needs a stopped ferry and a legal boarding cell.
--   * Short Game since RA2 1.002 does not end while an undeployed MCV remains
--     (VERA tracks BaseUnits in limbo too).  A loaded MCV therefore still
--     counts as the lifeboat, but the transport itself is vulnerable once
--     discovered, so it is moved to water far from the enemy.
--   * Old B2 lobby configs have MCVRedeploy=No.  This bot never waits for a
--     conyard pack; it builds the second MCV instead.  If a host happens to
--     offer a building deploy action, the bot may use it opportunistically.
--   * GAYARD is WaterBound (rulesmd.ini).  The bot commits it only when
--     visible water is within build reach of the cluster; otherwise it
--     scouts and places buildings toward the shore first.  A ready structure
--     with no legal place cell is cancelled after a timeout so the building
--     lane never stalls (seen on Isle of Oades).
--
-- Sources:
--   https://www.cnclabs.com/redalert2/allies/units.aspx
--   https://xwis.net/forums/index.php/topic/184470-putting-mcv-in-amphibious-transport-on-tournament-b/
--   https://gamefaqs.gamespot.com/pc/476890-command-and-conquer-red-alert-2-yuris-revenge/faqs/14539
--   https://cnc.fandom.com/wiki/Amphibious_transport_(Red_Alert_2)
--   https://cnc.fandom.com/wiki/Mobile_construction_vehicle_(Red_Alert_2)
--   https://cnc-comm.com/red-alert-2/downloads/patches/1.002
--
-- This is a defensive survival bot, not a victory claim.  If the ferry is
-- found and killed with the MCV aboard, or the short-game rules of a host do
-- not count limbo cargo, the position can still be lost.  On a dry map the
-- same idea degrades to hiding the spare MCV on land; if there is no legal
-- place/order the bot returns an empty order list and waits.

local ALLIED = {
    yard = "GACNST", mcv = "AMCV", power = "GAPOWR", refinery = "GAREFN",
    barracks = "GAPILE", factory = "GAWEAP", miner = "CMIN", tank = "MTNK",
    aaVeh = "FV", aaInf = "GGI", pillbox = "GAPILL", aaDef = "NASAM",
    depot = "GADEPT", air = "JUMPJET", engineer = "ENGINEER",
}
local SOVIET = {
    yard = "NACNST", mcv = "SMCV", power = "NAPOWR", refinery = "NAREFN",
    barracks = "NAHAND", factory = "NAWEAP", miner = "HARV", tank = "HTNK",
    aaVeh = "HTK", aaInf = "FLAKT", pillbox = "NALASR", aaDef = "NAFLAK",
    depot = "NADEPT", air = nil, engineer = "SENGINEER",
}
local YURI = {
    yard = "YACNST", mcv = "PCV", power = "YAPOWR", refinery = "YAREFN",
    barracks = "YABRCK", factory = "YAWEAP", miner = "SMIN", tank = "LTNK",
    aaVeh = "YTNK", aaInf = nil, pillbox = "YAGGUN", aaDef = "YAGGUN",
    depot = "YAGRND", air = nil, engineer = "YENGINEER",
}

local RADAR = { GAAIRC = true, AMRADR = true, NARADR = true, NAPSIS = true }
local MINER = { CMIN = true, HARV = true, SMIN = true }
local AA_STATIC = { NASAM = true, NAFLAK = true, YAGGUN = true }
local AA_MOBILE = { FV = true, HTK = true, YTNK = true, FLAKT = true, GGI = true }
local AA_RANGE = { NASAM = 12, NAFLAK = 12, YAGGUN = 6, FV = 7, HTK = 6,
                   YTNK = 6, FLAKT = 5, GGI = 8 }
local AA_WEIGHT = { NASAM = 2, NAFLAK = 2, YAGGUN = 1.6, FV = 1.2, HTK = 1.3,
                    YTNK = 1.3, FLAKT = 1, GGI = 0.9 }
local REFINERY = { GAREFN = true, NAREFN = true, YAREFN = true }
local FERRY = { LCRF = true, SAPC = true, YHVR = true }
local WATER = 2 -- LandType::Water in the public terrain sample.

local function upper(s) return s and string.upper(s) or "" end
local function dist2(ax, ay, bx, by)
    local dx, dy = ax - bx, ay - by
    return dx * dx + dy * dy
end
local function dist(ax, ay, bx, by) return math.sqrt(dist2(ax, ay, bx, by)) end
local function clamp(v, lo, hi) if v < lo then return lo elseif v > hi then return hi end return v end

local M = {
    home = nil, base = nil, estBase = nil, enemyDir = nil,
    lastOreScan = -100000, lastPrune = -100000, lastRepair = -100000,
    lastHarvest = -100000, lastRally = -100000,
    repair = {}, harvest = {}, deployed = {}, ggi = {}, tankStage = {},
    dryMap = false, noShipyard = false, noShipyardSince = nil,
    noPlaceSince = nil, blockedType = {}, lastFaction = nil,
    readySince = {}, yardCancels = 0, wantShore = false,
    scout = { dir = 0, goal = nil, set = -100000 },
    life = {
        phase = "idle",          -- idle | load | hide | redeploy | lost
        transport = nil, spare = nil, loaded = false,
        boardIssued = -100000, boardX = nil, boardY = nil,
        hideGoal = nil, hideSet = -100000, lost = false,
    },
    -- Per-unit order management.  Re-issuing a move order every decision
    -- restarts the drive and, worse, keeps the unit in motion: a moving
    -- transport answers NoEnter, so the host never enumerates a legal board
    -- candidate (verified in engines/vera host: the passenger click action
    -- refuses a moving non-structure transport; there is no distance gate).
    -- Each managed unit gets one direct parameterized order and is then left
    -- alone until it arrives, stalls, or the goal changes.
    nav = {},
}

local function factionFrom(units, buildings)
    for _, u in ipairs(units) do
        if u.type == ALLIED.mcv then return ALLIED end
        if u.type == SOVIET.mcv then return SOVIET end
        if u.type == YURI.mcv then return YURI end
    end
    for _, b in ipairs(buildings) do
        if b.type == ALLIED.yard then return ALLIED end
        if b.type == SOVIET.yard then return SOVIET end
        if b.type == YURI.yard then return YURI end
    end
    return nil
end

local function collect(api)
    local frame, tick = api.frame(), api.tick()
    local usedObj = {}
    local ctxApi = api
    local units, buildings = api.units(), api.buildings()
    local enemies, production = api.enemies(), api.production()
    local economy, rally, terrain, limits = api.economy(), api.rally(), api.terrain(), api.limits()
    local ctx = {
        frame = frame, tick = tick, units = units, buildings = buildings,
        enemies = enemies, production = production, economy = economy,
        rally = rally, terrain = terrain,
        credits = economy and economy.credits or 10000,
        powerOut = economy and economy.powerOutput or 0,
        powerDrain = economy and economy.powerDrain or 0,
        maxOrders = math.min(16, math.max(1, (limits and limits.maxOrdersPerStep) or 1)),
        count = {}, own = {}, enemyById = {},
        mcvs = {}, builds = {}, miners = {}, ggi = {}, tanks = {}, carriers = {},
        refCount = 0, minerCount = 0, ggiCount = 0, tankCount = 0,
        enemyAir = 0, enemyBldg = 0, aaUnitCount = 0, aaBuildingCount = 0,
        homeDanger = 0, homeThreats = {},
        actions = {}, moveByUnit = {}, amoveByUnit = {}, attackByUnit = {},
        guardByUnit = {}, deployByUnit = {}, boardByUnit = {},
        stopByUnit = {}, produceByType = {}, produceByCat = {},
        head = {}, ready = {}, inflight = {}, inflightType = {},
        structureBusy = false, readyStructure = false, readyTypes = {},
        water = {}, land = {}, waterCells = {},
        usedObj = usedObj, api = ctxApi,
    }
    ctx.F = factionFrom(units, buildings)
    if ctx.F then M.lastFaction = ctx.F end

    local function own(e)
        ctx.own[e.id] = e
        local t = upper(e.type)
        if t ~= "" then ctx.count[t] = (ctx.count[t] or 0) + 1 end
    end
    for _, b in ipairs(buildings) do
        own(b)
        if b.type == "GACNST" or b.type == "NACNST" or b.type == "YACNST" then ctx.yard = b end
        if b.type and REFINERY[upper(b.type)] then ctx.refCount = ctx.refCount + 1 end
        if b.type and RADAR[upper(b.type)] then ctx.radarDone = true end
    end
    for _, u in ipairs(units) do
        own(u)
        local t = upper(u.type)
        if t == "AMCV" or t == "SMCV" or t == "PCV" then
            ctx.mcvs[#ctx.mcvs + 1] = u
        end
        if MINER[t] then ctx.miners[#ctx.miners + 1] = u; ctx.minerCount = ctx.minerCount + 1 end
        if FERRY[t] then ctx.carriers[#ctx.carriers + 1] = u end
        if t == "GGI" or (ctx.F and ctx.F.aaInf and t == ctx.F.aaInf) then
            ctx.ggi[#ctx.ggi + 1] = u; ctx.ggiCount = ctx.ggiCount + 1
        end
        if t == "MTNK" or t == "HTNK" or t == "LTNK" or (ctx.F and t == ctx.F.tank) then
            ctx.tanks[#ctx.tanks + 1] = u; ctx.tankCount = ctx.tankCount + 1
        end
    end
    if #ctx.mcvs > 0 then ctx.mcv = ctx.mcvs[1] end
    for _, e in ipairs(enemies) do
        ctx.enemyById[e.id] = e
        local t = upper(e.type)
        if e.category == "building" then
            ctx.enemyBldg = ctx.enemyBldg + 1
            if AA_STATIC[t] or AA_MOBILE[t] then ctx.aaBuildingCount = ctx.aaBuildingCount + 1 end
        else
            if e.category == "aircraft" or t == "JUMPJET" or t == "COSMO" then
                ctx.enemyAir = ctx.enemyAir + 1
            end
            if AA_STATIC[t] or AA_MOBILE[t] then ctx.aaUnitCount = ctx.aaUnitCount + 1 end
        end
    end
    for _, c in ipairs(terrain) do
        local key = c.x .. "," .. c.y
        if c.kind == WATER then
            ctx.water[key] = true
            ctx.waterCells[#ctx.waterCells + 1] = c
        else
            ctx.land[key] = true
        end
    end
    -- Harness scenarios often carry no terrain at all; the land/water gates
    -- then treat every cell as unknown-passable rather than everything-is-water.
    ctx.terrainSeen = next(ctx.water) ~= nil or next(ctx.land) ~= nil

    for _, p in ipairs(production) do
        local cat, typ = upper(p.category), upper(p.type)
        local state = upper(p.state)
        local ready = state == "READY" or state == "COMPLETE" or state == "DONE"
        local queued = tonumber(p.queued) or 0
        if ready then
            ctx.ready[cat] = p
            if cat == "BUILDING" or cat == "DEFENSE" then
                ctx.readyStructure = true
                ctx.readyTypes[#ctx.readyTypes + 1] = typ
            end
        else
            local active = state == "QUEUED" and 0 or 1
            ctx.inflight[cat] = (ctx.inflight[cat] or 0) + active + queued
            ctx.inflightType[typ] = (ctx.inflightType[typ] or 0) + active + queued
            if active > 0 then
                ctx.head[cat] = p
                if cat == "BUILDING" or cat == "DEFENSE" then ctx.structureBusy = true end
            end
        end
    end
    if ctx.readyStructure then ctx.structureBusy = true end

    local kinds = { "deploy", "place", "produce", "cancel", "attack", "move", "attack_move",
                    "repair", "harvest", "guard", "stop", "set_rally", "board", "unload" }
    for _, kind in ipairs(kinds) do
        local list = api.actions(kind)
        ctx.actions[kind] = list
        if kind == "produce" then
            for _, a in ipairs(list) do
                local t, cat = upper(a.type), upper(a.category)
                if t ~= "" then
                    if not ctx.produceByType[t] then ctx.produceByType[t] = a end
                    if cat ~= "" then
                        ctx.produceByCat[cat] = ctx.produceByCat[cat] or {}
                        ctx.produceByCat[cat][#ctx.produceByCat[cat] + 1] = a
                    end
                end
            end
        elseif kind == "deploy" then
            for _, a in ipairs(list) do if a.unit then ctx.deployByUnit[a.unit] = a end end
        elseif kind == "board" then
            for _, a in ipairs(list) do
                if a.unit then
                    ctx.boardByUnit[a.unit] = ctx.boardByUnit[a.unit] or {}
                    ctx.boardByUnit[a.unit][#ctx.boardByUnit[a.unit] + 1] = a
                end
            end
        elseif kind == "stop" then
            for _, a in ipairs(list) do if a.unit then ctx.stopByUnit[a.unit] = a end end
        elseif kind == "attack" then
            for _, a in ipairs(list) do
                if a.unit then
                    ctx.attackByUnit[a.unit] = ctx.attackByUnit[a.unit] or {}
                    ctx.attackByUnit[a.unit][#ctx.attackByUnit[a.unit] + 1] = a
                end
            end
        elseif kind == "move" or kind == "attack_move" then
            local bucket = kind == "move" and ctx.moveByUnit or ctx.amoveByUnit
            for _, a in ipairs(list) do
                if a.unit and a.x and a.y then
                    bucket[a.unit] = bucket[a.unit] or {}
                    bucket[a.unit][#bucket[a.unit] + 1] = a
                end
            end
        elseif kind == "guard" then
            for _, a in ipairs(list) do if a.unit then ctx.guardByUnit[a.unit] = a end end
        end
    end
    ctx.refCount = math.max(ctx.refCount, 1)
    return ctx
end

local function updateHome(ctx)
    if ctx.yard then
        M.home = { x = ctx.yard.x + 1, y = ctx.yard.y + 1 }
    elseif #ctx.mcvs > 0 then
        M.home = { x = ctx.mcvs[1].x, y = ctx.mcvs[1].y }
    elseif #ctx.buildings > 0 then
        local x, y, n = 0, 0, 0
        for _, b in ipairs(ctx.buildings) do x, y, n = x + b.x, y + b.y, n + 1 end
        M.home = { x = x / n, y = y / n }
    elseif ctx.rally then
        M.home = { x = ctx.rally.x, y = ctx.rally.y }
    end
end

local function updateIntel(ctx)
    local frame = ctx.frame
    local bx, by, bn = 0, 0, 0
    for _, e in ipairs(ctx.enemies) do
        if e.category == "building" then bx, by, bn = bx + e.x, by + e.y, bn + 1 end
    end
    if bn > 0 then
        M.base = { x = bx / bn, y = by / bn }
    end
    if M.home then
        if M.base then
            local dx, dy = M.base.x - M.home.x, M.base.y - M.home.y
            local n = math.max(1, math.sqrt(dx * dx + dy * dy))
            M.enemyDir = { dx / n, dy / n }
            M.estBase = { x = M.base.x, y = M.base.y }
        elseif ctx.rally then
            local dx, dy = ctx.rally.x - M.home.x, ctx.rally.y - M.home.y
            local d = math.max(1, math.sqrt(dx * dx + dy * dy))
            M.enemyDir = { dx / d, dy / d }
            local reach = math.min(90, d * 1.8)
            M.estBase = { x = clamp(M.home.x + M.enemyDir[1] * reach, 0, 511),
                          y = clamp(M.home.y + M.enemyDir[2] * reach, 0, 511) }
        end
    end
    ctx.homeDanger = 0
    ctx.homeThreats = {}
    if M.home then
        for _, e in ipairs(ctx.enemies) do
            local d = dist(e.x, e.y, M.home.x, M.home.y)
            if d < 20 then
                ctx.homeThreats[#ctx.homeThreats + 1] = e
                if e.category ~= "building" then
                    ctx.homeDanger = ctx.homeDanger + (e.category == "aircraft" and 2 or 1)
                end
            end
        end
    end
    if frame - M.lastOreScan >= 260 then
        M.lastOreScan = frame
        local ore = {}
        for _, c in ipairs(ctx.terrain) do
            if c.kind == 5 then
                ore[#ore + 1] = { x = c.x, y = c.y }
                if #ore >= 64 then break end
            end
        end
        if #ore > 0 then M.ore = ore end
    end
    if frame - M.lastPrune >= 150 then
        M.lastPrune = frame
        local function prune(tbl, age, cap)
            local n = 0
            for k, v in pairs(tbl) do
                if frame - v.frame > age then tbl[k] = nil else n = n + 1 end
            end
            if n > cap then
                local list = {}
                for k, v in pairs(tbl) do list[#list + 1] = { k = k, f = v.frame } end
                table.sort(list, function(a, b) return a.f < b.f end)
                for i = 1, math.min(#list, n - cap) do tbl[list[i].k] = nil end
            end
        end
        prune(M.aa or {}, 12000, 28)
    end
end

local function compactAA(ctx)
    local list, seen = {}, {}
    for _, e in ipairs(ctx.enemies) do
        local t = upper(e.type)
        if AA_STATIC[t] or AA_MOBILE[t] then
            local key = e.x .. "," .. e.y
            if not seen[key] then
                seen[key] = true
                list[#list + 1] = { x = e.x, y = e.y, range = AA_RANGE[t] or 8, w = AA_WEIGHT[t] or 1 }
            end
        end
    end
    ctx.aaList = list
end

local function threatAt(ctx, x, y)
    local total = 0
    for _, a in ipairs(ctx.aaList or {}) do
        local r = a.range + 4
        local d = dist(x, y, a.x, a.y)
        if d < r then total = total + (r - d) * a.w end
    end
    for _, e in ipairs(ctx.enemies) do
        if e.category ~= "building" then
            local d = dist(x, y, e.x, e.y)
            if d < 9 then total = total + (9 - d) * 0.35 end
        end
    end
    return total
end

local function pruneOwn(ctx)
    for _, tbl in ipairs({ M.repair, M.harvest, M.deployed, M.ggi, M.tankStage }) do
        for id in pairs(tbl) do if not ctx.own[id] then tbl[id] = nil end end
    end
end

local function addCandidate(ctx, out, seenIds, seenKeys, action, priority)
    if not action or not action.id or seenIds[action.id] then return false end
    local key
    if action.kind == "produce" or action.kind == "place" or action.kind == "hold"
        or action.kind == "resume" or action.kind == "cancel" then
        key = "production:" .. (upper(action.category) ~= "" and upper(action.category) or "building")
    else
        key = "object:" .. (action.unit or action.id)
    end
    if seenKeys[key] then return false end
    if action.unit and ctx.usedObj and ctx.usedObj[action.unit] then return false end
    seenIds[action.id] = true
    seenKeys[key] = true
    if action.unit and ctx.usedObj then ctx.usedObj[action.unit] = true end
    out[#out + 1] = { a = action, p = priority }
    return true
end

local function pickCell(list, u, gx, gy, avoid, j, ctx)
    if not list or #list == 0 then return nil end
    local best, bestScore = nil, -math.huge
    local frame = ctx.frame
    for _, a in ipairs(list) do
        if a.x and a.y then
            local d = dist(a.x, a.y, gx, gy)
            local threat = threatAt(ctx, a.x, a.y)
            local s = -d * 10 - threat * (avoid and 5 or 3)
            local key = a.x .. "," .. a.y
            if j.visits and j.visits[key] and frame - j.visits[key] < 120 then s = s - 16 end
            if ctx.water[key] then s = s + 5 end
            if s > bestScore then best, bestScore = a, s end
        end
    end
    return best
end

-- A shipyard (GAYARD) is WaterBound: it needs a visible water cell within
-- build reach of the existing cluster.  Committing it without that evidence
-- stalls the whole building lane once it is ready (no legal place cell).
local SHORE_REACH = 9

local function nearestWater(ctx, x, y)
    local best = nil
    for _, w in ipairs(ctx.waterCells) do
        local d = dist(x, y, w.x, w.y)
        if not best or d < best then best = d end
    end
    return best
end

local function shoreInReach(ctx)
    for _, w in ipairs(ctx.waterCells) do
        for _, b in ipairs(ctx.buildings) do
            if dist(w.x, w.y, b.x + 1, b.y + 1) <= SHORE_REACH then return true end
        end
    end
    return false
end

local function placeScore(ctx, a)
    local t = upper(a.type)
    local x, y = (a.x or 0) + 1, (a.y or 0) + 1
    local home = M.home or { x = x, y = y }
    local dHome = dist(x, y, home.x, home.y)
    local enemy = M.estBase or home
    local dEnemy = dist(x, y, enemy.x, enemy.y)
    if t == (ctx.F and "GAYARD") or t == "GAYARD" then
        -- Bury the yard/ferry side of the base away from the enemy.
        return 120 + math.min(40, dEnemy) * 1.4 - dHome * 0.45
    end
    if REFINERY[t] then
        local nearest = 40
        for _, o in ipairs(M.ore or {}) do
            local d = dist(x, y, o.x, o.y)
            if d < nearest then nearest = d end
        end
        return 145 - nearest * 3 - dHome * 0.5
    end
    if t == (ctx.F and ctx.F.pillbox) then
        local dir = M.enemyDir or { 0, -1 }
        return 130 - dist(x, y, home.x + dir[1] * 6, home.y + dir[2] * 6) * 4
    end
    if M.wantShore then
        -- Extend the build radius toward the nearest visible water so a
        -- later shipyard commit becomes legal.
        local nw = nearestWater(ctx, x, y)
        if nw then return 110 - dHome * 1.8 + clamp(30 - nw, 0, 30) * 5 end
    end
    return 110 - dHome * 1.8
end

local function bestPlace(ctx)
    local best, score = nil, -math.huge
    for _, a in ipairs(ctx.actions.place or {}) do
        local s = placeScore(ctx, a)
        if s > score then best, score = a, s end
    end
    return best
end

-- A ready structure with no legal place cell blocks the whole building lane
-- (observed on Isle of Oades: a ready GAYARD with no water in reach sat for
-- 12000+ frames).  Cancel is offered every step, so after a timeout we
-- cancel, cool the type down, and let the rest of the macro continue.
local READY_TIMEOUT = 480

local function updatePlacement(ctx, out, seenIds, seenKeys)
    local frame = ctx.frame
    local readyNow = {}
    for _, t in ipairs(ctx.readyTypes) do readyNow[t] = true end
    for t in pairs(M.readySince) do
        if not readyNow[t] then M.readySince[t] = nil end
    end
    for _, t in ipairs(ctx.readyTypes) do
        local placeable = false
        for _, a in ipairs(ctx.actions.place or {}) do
            if upper(a.type) == t then placeable = true break end
        end
        if placeable then
            M.readySince[t] = nil
        else
            M.readySince[t] = M.readySince[t] or frame
            if frame - M.readySince[t] >= READY_TIMEOUT then
                for _, a in ipairs(ctx.actions.cancel or {}) do
                    if upper(a.type) == t then
                        if addCandidate(ctx, out, seenIds, seenKeys, a, 2700) then
                            M.blockedType[t] = frame
                            M.readySince[t] = nil
                            if t == "GAYARD" then
                                M.yardCancels = M.yardCancels + 1
                                if M.yardCancels >= 2 then M.noShipyard = true end
                            end
                        end
                        break
                    end
                end
            end
        end
    end
end

-- While the shore is out of reach, send one cheap unit to reveal water:
-- toward the nearest visible water cell, else probing around the base.
local SCOUT_DIRS = { { 1, 0 }, { 1, 1 }, { 0, 1 }, { -1, 1 },
                     { -1, 0 }, { -1, -1 }, { 0, -1 }, { 1, -1 } }

local function addScoutOrders(ctx, out, seenIds, seenKeys)
    if not M.wantShore or ctx.homeDanger > 0 then return end
    local frame = ctx.frame
    local scout = nil
    for _, u in ipairs(ctx.ggi) do
        if not M.deployed[u.id] then scout = u break end
    end
    if not scout then scout = ctx.tanks[1] end
    if not scout then return end
    local goal, nd = nil, nil
    for _, w in ipairs(ctx.waterCells) do
        local d = dist(scout.x, scout.y, w.x, w.y)
        if not nd or d < nd then nd, goal = d, { x = w.x, y = w.y } end
    end
    if not goal then
        local S = M.scout
        if not S.goal or frame - S.set > 500
            or dist(scout.x, scout.y, S.goal.x, S.goal.y) <= 6 then
            S.dir = (S.dir + 1) % #SCOUT_DIRS
            local d = SCOUT_DIRS[S.dir + 1]
            local h = M.home or { x = scout.x, y = scout.y }
            S.goal = { x = clamp(h.x + d[1] * 26, 2, 509),
                       y = clamp(h.y + d[2] * 26, 2, 509) }
            S.set = frame
        end
        goal = S.goal
    end
    if dist(scout.x, scout.y, goal.x, goal.y) <= 3 then return end
    local cell = pickCell(ctx.moveByUnit[scout.id], scout, goal.x, goal.y, true,
        { visits = {} }, ctx)
    if cell then addCandidate(ctx, out, seenIds, seenKeys, cell, 640) end
end

local FERRY_COST = 900
local MCV_COST = 3000

local function wantedBuilding(ctx)
    if ctx.structureBusy then return nil end
    local F = ctx.F
    if not F then return nil end
    local can = ctx.produceByType
    local function have(t) return ctx.count[t] or 0 end
    local function offer(t) return t and can[t] or nil end
    local power = ctx.powerOut - ctx.powerDrain
    local credits = ctx.credits
    local best, bestPrio = nil, -1
    local function add(t, p)
        if not offer(t) then return end
        if M.blockedType[t] and ctx.frame - M.blockedType[t] < 3000 then return end
        if p > bestPrio then best, bestPrio = t, p end
    end
    if have(F.power) == 0 then add(F.power, 1000)
    elseif power < 20 and credits >= 800 then add(F.power, 960) end
    if have(F.refinery) == 0 then add(F.refinery, 950) end
    if have("GAYARD") == 0 and not M.noShipyard and credits >= 1050 and ctx.shoreReach then
        add("GAYARD", 940)
    end
    if have(F.barracks) == 0 then add(F.barracks, 900) end
    if have(F.factory) == 0 then add(F.factory, 880) end
    if have(F.depot) == 0 and credits >= 850 then add(F.depot, 870) end
    if ctx.homeDanger > 0 and have(F.pillbox) == 0 then add(F.pillbox, 990) end
    if have(F.pillbox) == 0 and ctx.frame > 1800 then add(F.pillbox, 780) end
    if have(F.refinery) < 2 and credits >= 2600 and ctx.frame > 2400 then
        add(F.refinery, 700)
    end
    if ctx.homeDanger > 0 and have(F.pillbox) < 2 and credits >= 700 then add(F.pillbox, 850) end
    if ctx.enemyAir > 0 and have(F.aaDef) == 0 and ctx.radarDone and credits >= 1100 then
        add(F.aaDef, 820)
    end
    if ctx.enemyAir > 0 and not ctx.radarDone and have(F.radar or "GAAIRC") == 0
        and credits >= 1100 then add("GAAIRC", 800) end
    if power < 40 and credits >= 800 then add(F.power, 650) end
    if have(F.refinery) < 3 and credits >= 4500 and ctx.frame > 7000 then add(F.refinery, 500) end
    if power < 90 and credits >= 2500 then add(F.power, 480) end
    return best, bestPrio
end

local function unitWants(ctx, out, seenIds, seenKeys)
    local F = ctx.F
    if not F then return end
    local credits = ctx.credits
    local infBusy = ctx.head.INFANTRY ~= nil
    local vehBusy = ctx.head.VEHICLE ~= nil
    local navBusy = ctx.head.NAVAL ~= nil
    local needSpare = not M.life.spare and not M.life.loaded
        and (ctx.count[F.factory] or 0) >= 1 and (ctx.count[F.depot] or 0) >= 1
    local needFerry = not M.life.transport and not M.life.loaded
        and (ctx.count["GAYARD"] or 0) >= 1
    local saving = (needSpare and credits < MCV_COST + 300)
        or (needFerry and credits < FERRY_COST + 100)

    if not infBusy and credits >= 400 then
        local guardNeed = (ctx.homeDanger > 0 or ctx.enemyAir > 0) and 5 or 3
        if F.aaInf and ctx.ggiCount < guardNeed and ctx.frame > 800 then
            local a = ctx.produceByType[F.aaInf]
            if a then
                local prio = 620
                if ctx.homeDanger > 0 then prio = 1000
                elseif ctx.enemyAir > 0 then prio = 760 end
                if not saving or ctx.homeDanger > 0 then
                    addCandidate(ctx, out, seenIds, seenKeys, a, prio)
                end
            end
        end
    end

    if not vehBusy and credits >= 500 then
        local function vehicle(t, prio)
            local a = t and ctx.produceByType[t]
            if a then addCandidate(ctx, out, seenIds, seenKeys, a, prio) end
        end
        -- The lifeboat itself: a second, undeployed MCV.
        if needSpare and credits >= MCV_COST then
            vehicle(F.mcv, 1300)
        end
        if ctx.homeDanger > 0 and ctx.tankCount < 3 then vehicle(F.tank, 980) end
        if ctx.enemyAir > 0 and (ctx.count[F.aaVeh] or 0) < 2 then vehicle(F.aaVeh, 800) end
        if not saving and ctx.minerCount < math.min(4, 1 + ctx.refCount * 2) then
            vehicle(F.miner, 700)
        end
        if not saving and ctx.tankCount < (ctx.homeDanger > 0 and 4 or 2) then
            vehicle(F.tank, 600)
        end
    end

    if not navBusy and needFerry and credits >= FERRY_COST then
        local a = ctx.produceByType["LCRF"] or ctx.produceByType["SAPC"] or ctx.produceByType["YHVR"]
        if a then addCandidate(ctx, out, seenIds, seenKeys, a, 1200) end
    end
end

-- ---------------------------------------------------------------- lifeboat

-- Direct parameterized order emission.  Returns the request string or nil.
-- `ctx.usedObj` is the per-step unit key mirror of the object dedupe rule:
-- two orders for one object in the same step are a forfeit, so nothing is
-- emitted twice for the same actor.
local function emitDirect(ctx, out, seenIds, seenKeys, kind, unitId, target, prio)
    if ctx.usedObj[unitId] then return nil end
    local req = ctx.api.order(kind, unitId, target)
    if not req then return nil end
    if seenIds[req] then return nil end
    seenIds[req] = true
    ctx.usedObj[unitId] = true
    out[#out + 1] = { a = { id = req, kind = kind, unit = unitId }, p = prio, direct = true }
    return req
end

-- Managed movement.  The engine host REJECTS the whole batch — a forfeit —
-- when any single order fails validation, and a move is valid only when the
-- destination cell itself is enterable: the exact cell of another unit is
-- occupied ground, so ordering the ferry onto the MCV's cell is fatal.
-- Safe primitives, in order of preference:
--   1. enumerated move candidates, which the host pre-validated this step;
--   2. direct parameterized moves only to cells this script can prove
--      enterable (for the amphibious ferry: visible unoccupied water);
--   3. stop, whose validation is capability-only and cannot fail.
-- A managed order is never reset while the unit still moves; reissues happen
-- only on a goal change, a long stall, or completion.
local NAV_STALL = 96

local function navOf(id)
    local n = M.nav[id]
    if not n then
        n = {}
        M.nav[id] = n
    end
    return n
end

-- Position/stationarity bookkeeping, shared by every nav path including
-- phases that only watch a unit (the Enter-mission hold) without ordering it.
local function navTrack(n, u, frame)
    if n.px and (u.x ~= n.px or u.y ~= n.py) then
        n.lastMove, n.still = frame, 0
    else
        n.still = (n.still or 0) + (frame - (n.pf or frame))
    end
    n.px, n.py, n.pf = u.x, u.y, frame
end

-- A direct move target is provably enterable for the hover ferry when it is
-- a visible water cell no own unit occupies.
local function provablyEnterable(ctx, x, y)
    if not ctx.water[x .. "," .. y] then return false end
    for id, e in pairs(ctx.own) do
        if e.x == x and e.y == y and e.category ~= "building" then return false end
    end
    return true
end

local function navStop(ctx, u, out, seenIds, seenKeys, prio)
    if ctx.usedObj[u.id] then return false end
    if emitDirect(ctx, out, seenIds, seenKeys, "stop", u.id, nil, prio) then return true end
    local stop = ctx.stopByUnit[u.id]
    if stop then return addCandidate(ctx, out, seenIds, seenKeys, stop, prio) end
    return false
end

local function navManage(ctx, u, goalX, goalY, arriveR, out, seenIds, seenKeys, prioMove, prioStop)
    local n = navOf(u.id)
    local frame = ctx.frame
    navTrack(n, u, frame)

    if n.goalX ~= goalX or n.goalY ~= goalY then
        n.goalX, n.goalY = goalX, goalY
        n.issued, n.moving, n.arrived, n.stopSent = nil, false, false, false
    end

    local distTo = dist(u.x, u.y, goalX, goalY)
    if distTo <= arriveR then
        n.issued = nil
        n.arrived = true
        if not n.stopSent then
            -- One stop per arrival: legal even on an idle unit, and for a
            -- transport it clears the motion state the host checks before
            -- offering a board candidate.
            if navStop(ctx, u, out, seenIds, seenKeys, prioStop) then
                n.stopSent = true
                n.moving = false
            end
        end
        return "arrived"
    end
    n.arrived, n.stopSent = false, false

    if n.issued then
        if frame - n.issued < NAV_STALL then return "enroute" end
        if frame - (n.lastMove or n.issued) < NAV_STALL then return "enroute" end
        -- Stalled with an order in flight: drop it and reissue once.
        n.issued, n.moving = nil, false
    end

    if not n.issued then
        -- Prefer the host's own pre-validated candidates; they cannot
        -- invalidate the batch.  A direct move is used only for a provably
        -- enterable cell (never an occupied or merely plausible one).
        local cell = pickCell(ctx.moveByUnit[u.id], u, goalX, goalY, true,
            { visits = {} }, ctx)
        local gain = cell and dist(u.x, u.y, goalX, goalY) - dist(cell.x, cell.y, goalX, goalY) or 0
        if cell and gain > 0.5 then
            if addCandidate(ctx, out, seenIds, seenKeys, cell, prioMove) then
                n.issued, n.moving = frame, true
                n.issuedX, n.issuedY = cell.x, cell.y
                return "issued"
            end
        elseif provablyEnterable(ctx, goalX, goalY) then
            local req = emitDirect(ctx, out, seenIds, seenKeys, "move", u.id,
                { x = goalX, y = goalY }, prioMove)
            if req then
                n.issued, n.moving = frame, true
                n.issuedX, n.issuedY = goalX, goalY
                return "issued"
            end
        end
        return "blocked"
    end
    return "enroute"
end

-- Managed approach onto an object: `move` with the object as target (the
-- host turns it into move_target).  The engine resolves the enterable cell
-- beside the object, so admission cannot fail the way a direct move onto an
-- occupied cell can.  Everything else is the same contract as navManage.
local function navManageTarget(ctx, u, target, arriveR, out, seenIds, seenKeys, prioMove, prioStop)
    local n = navOf(u.id)
    local frame = ctx.frame
    if n.px and (u.x ~= n.px or u.y ~= n.py) then
        n.lastMove, n.still = frame, 0
    else
        n.still = (n.still or 0) + (frame - (n.pf or frame))
    end
    n.px, n.py, n.pf = u.x, u.y, frame

    if n.goalObj ~= target.id then
        n.goalObj = target.id
        n.issued, n.moving, n.arrived, n.stopSent = nil, false, false, false
    end

    local distTo = dist(u.x, u.y, target.x, target.y)
    if distTo <= arriveR then
        n.issued = nil
        n.arrived = true
        if not n.stopSent then
            if navStop(ctx, u, out, seenIds, seenKeys, prioStop) then
                n.stopSent = true
                n.moving = false
            end
        end
        return "arrived"
    end
    n.arrived, n.stopSent = false, false

    if n.issued then
        if frame - n.issued < NAV_STALL then return "enroute" end
        if frame - (n.lastMove or n.issued) < NAV_STALL then return "enroute" end
        n.issued, n.moving = nil, false
    end

    if not n.issued then
        local cell = pickCell(ctx.moveByUnit[u.id], u, target.x, target.y, true,
            { visits = {} }, ctx)
        local gain = cell and dist(u.x, u.y, target.x, target.y) - dist(cell.x, cell.y, target.x, target.y) or 0
        -- A candidate chain is used only when it actually approaches; the
        -- object-targeted direct order is preferred because it cannot be
        -- invalidated by cell state.
        local req = emitDirect(ctx, out, seenIds, seenKeys, "move", u.id, target.id, prioMove)
        if req then
            n.issued, n.moving = frame, true
            return "issued"
        end
        if cell and gain > 0.5 then
            if addCandidate(ctx, out, seenIds, seenKeys, cell, prioMove) then
                n.issued, n.moving = frame, true
                return "issued"
            end
        end
        return "blocked"
    end
    return "enroute"
end

local function boardAction(ctx, mcv, ferry)
    local list = ctx.boardByUnit[mcv.id]
    if not list then return nil end
    for _, a in ipairs(list) do
        if a.target == ferry.id then return a end
    end
    return nil
end

local function findTransport(ctx)
    for _, c in ipairs(ctx.carriers) do
        if c.type == "LCRF" or c.type == "SAPC" or c.type == "YHVR" then return c end
    end
    return nil
end

local function updateLife(ctx)
    local L = M.life
    local frame = ctx.frame
    local ferry = L.transport and ctx.own[L.transport] or nil
    if not ferry then
        local found = findTransport(ctx)
        if found then
            L.transport = found.id
            ferry = found
        end
    end
    if L.transport and not ctx.own[L.transport] then
        -- The ferry is gone.  If we had issued a load, the cargo is gone too.
        if L.loaded then L.lost = true end
        L.transport, L.loaded = nil, false
        ferry = nil
    end
    if L.loaded and not ferry then
        -- Loaded cargo without a transport is a lost lifeboat, not a hidden one.
        L.loaded, L.lost = false, true
    end

    -- After an unload, the MCV reappears as a normal own object near the
    -- ferry.  Clear the cargo flag so the redeploy/deploy path can see it,
    -- and reset the board clock so the redeployed spare is not later
    -- mistaken for fresh cargo (which would freeze spare production).
    if L.loaded then
        for _, u in ipairs(ctx.mcvs) do
            if not ferry or dist(u.x, u.y, ferry.x, ferry.y) <= 10 then
                L.loaded = false
                L.spare = u.id
                L.boardIssued = -100000
                break
            end
        end
    end

    local spare = L.spare and ctx.own[L.spare] or nil
    if not spare and ctx.yard and #ctx.mcvs > 0 then
        spare = ctx.mcvs[1]
        L.spare = spare.id
    end
    if L.spare and not ctx.own[L.spare] then
        -- A boarded passenger vanishes from the own-unit list, but so does a
        -- destroyed MCV.  The inference needs three witnesses: a board order
        -- in flight within the docking window, the ferry alive, the MCV's
        -- last known position beside the hull, and no enemy near enough to
        -- have killed it.
        local near = true
        local sn = M.nav[L.spare]
        local tf = L.transport and ctx.own[L.transport]
        if sn and sn.px and tf then
            near = dist(sn.px, sn.py, tf.x, tf.y) <= 12
        end
        local threatened = false
        if tf then
            for _, e in ipairs(ctx.enemies) do
                if dist(tf.x, tf.y, e.x, e.y) < 16 then threatened = true break end
            end
        end
        if L.loaded or (frame - L.boardIssued <= 900 and tf and near and not threatened) then
            L.loaded = true
        elseif frame - L.boardIssued > 900 then
            L.spare = nil
        end
    end
    if L.spare and ctx.own[L.spare] then spare = ctx.own[L.spare] end

    -- If the host offers a conyard/building deploy action, use it as a bonus
    -- when the yard is in danger.  Never wait for it.
    local packYard = nil
    if ctx.yard and ctx.homeDanger > 0 then
        local da = ctx.deployByUnit[ctx.yard.id]
        if da then packYard = da end
    end

    if not ctx.yard then
        if L.loaded and ferry then
            L.phase = "redeploy"
        elseif spare then
            L.phase = "redeploy"
        elseif L.loaded then
            L.phase = "lost"
        else
            L.phase = "lost"
        end
    elseif L.loaded then
        L.phase = "hide"
    elseif spare and ferry then
        L.phase = "load"
    elseif spare and not ferry then
        L.phase = "hide"
    else
        L.phase = "idle"
    end
    L.packYard = packYard
    return spare, ferry
end

local function landNearOre(ctx, fromX, fromY)
    local best, bestScore = nil, -math.huge
    local enemy = M.estBase or M.home
    for _, o in ipairs(M.ore or {}) do
        if enemy and dist(o.x, o.y, enemy.x, enemy.y) > 14 then
            local key = o.x .. "," .. o.y
            if ctx.land[key] or not ctx.water[key] then
                local d = dist(o.x, o.y, fromX, fromY)
                local s = -d * 0.7 + (enemy and dist(o.x, o.y, enemy.x, enemy.y) or 0) * 0.5
                if s > bestScore then best, bestScore = o, s end
            end
        end
    end
    return best
end

local function addLifeOrders(ctx, out, seenIds, seenKeys)
    local L = M.life
    local frame = ctx.frame
    local spare = L.spare and ctx.own[L.spare] or nil
    local ferry = L.transport and ctx.own[L.transport] or nil

    if L.packYard then
        addCandidate(ctx, out, seenIds, seenKeys, L.packYard, 2600)
        return
    end

    if L.phase == "load" and spare and ferry then
        -- Evidence from the host source and the proof-run traces: a board
        -- candidate is offered at any distance once the transport reads
        -- stopped, there is no reactor/MCV gate, and the Enter mission paths
        -- the MCV natively — BUT only over ground: retail boarding needs the
        -- passenger to walk aboard, so the hull must be beached beside it.
        -- Re-issuing the board order restarts the docking walk (proof run:
        -- the MCV froze two cells into its path), so the handshake is issued
        -- exactly once per standstill.
        local board = boardAction(ctx, spare, ferry)
        local sn = navOf(spare.id)
        navTrack(sn, spare, frame)
        navTrack(navOf(ferry.id), ferry, frame)
        -- Boarding completes only when the walking MCV physically reaches
        -- the transport's own cell.  On water that cell is unreachable, so
        -- the handshake is pointless unless the hull stands on land — or the
        -- MCV already did all its walking (inside 1.5 cells, where the last
        -- step is what remains either way).
        local ferryOnLand = not ctx.water[ferry.x .. "," .. ferry.y]
        if board and not ferryOnLand
            and dist(spare.x, spare.y, ferry.x, ferry.y) > 1.5 then
            board = nil
        end
        if board then
            if L.boardIssued > -10000 then
                -- Enter mission in flight: TOTAL SILENCE.  Docking completes
                -- through the passenger's own per-cell arrival on the hull,
                -- which needs the Enter mission, the radio contacts and the
                -- transport's mission state all undisturbed.  A re-issued
                -- board resets the mission; a re-issued stop rewrites the
                -- hull's state.  Neither repeats inside the window (proof3
                -- held both units one cell apart, frozen for 3,700+ frames,
                -- under exactly that spam).
                if frame - L.boardIssued < 640 then return end
                -- One full window with no boarding: the handshake was
                -- refused or never engaged.  Re-arm, but not more often
                -- than every second window while both hulls just sit there.
                if frame - L.boardIssued >= 1280 then L.boardIssued = -100000 end
                return
            end
            -- The candidate itself proves the ferry already reads stopped in
            -- this snapshot.  Exactly ONE stop accompanies the first
            -- handshake of an approach (it also settles any drift from a
            -- managed move); re-armed attempts within the same approach
            -- stay silent so the hull's mission state is never rewritten
            -- mid-docking.
            if not navOf(ferry.id).stopSent then
                if navStop(ctx, ferry, out, seenIds, seenKeys, 2400) then
                    navOf(ferry.id).moving = false
                    navOf(ferry.id).issued = nil
                    navOf(ferry.id).stopSent = true
                end
            end
            if addCandidate(ctx, out, seenIds, seenKeys, board, 2500) then
                L.boardIssued = frame
                L.boardX, L.boardY = spare.x, spare.y
            end
            return
        end
        L.boardIssued = -100000

        local d = dist(spare.x, spare.y, ferry.x, ferry.y)
        local fn = navOf(ferry.id)
        if d <= 2.6 then
            -- In contact but no board offer: the ferry still reads as moving.
            -- Hold position; never re-order it.  At most one stop per
            -- approach attempt, after a real standstill.
            if (fn.still or 0) >= 96 and not fn.stopSent then
                if navStop(ctx, ferry, out, seenIds, seenKeys, 1600) then
                    fn.moving, fn.stopSent = false, true
                end
            end
            return
        end
        fn.stopSent = false

        -- Rendezvous ON GROUND beside the MCV.  The approach is a direct
        -- move_target on the MCV: the engine resolves the destination cell
        -- beside the object itself, so the batch cannot be invalidated by an
        -- occupied or odd cell.  When the host does not expose the shape
        -- (harness mocks) the pre-validated candidate chain is used instead.
        -- The managed order is never reset while the hull still moves.
        navManageTarget(ctx, ferry, spare, 3.2, out, seenIds, seenKeys, 1500, 2400)
        return
    end

    if L.phase == "hide" and ferry then
        -- Loaded cargo rides to open water far from the enemy.  The move is
        -- managed: one direct order to the exact water cell, never reset,
        -- and the boat is left drifting there until it is no longer safe.
        local unsafe = false
        if M.estBase and dist(ferry.x, ferry.y, M.estBase.x, M.estBase.y) < 22 then unsafe = true end
        for _, e in ipairs(ctx.enemies) do
            if dist(ferry.x, ferry.y, e.x, e.y) < 20 then unsafe = true break end
        end
        if (ferry.health or 100) <= 50 then unsafe = true end
        if not L.hideGoal or frame - L.hideSet > 900 or unsafe then
            local dir = M.enemyDir or { 0, -1 }
            local base = M.estBase or M.home or { x = 0, y = 0 }
            local hx = M.home and M.home.x or ferry.x
            local hy = M.home and M.home.y or ferry.y
            local reach = 46
            local gx = clamp(hx - dir[1] * reach, 8, 503)
            local gy = clamp(hy - dir[2] * reach, 8, 503)
            -- Prefer a visible water cell close to that rear goal.  Water is
            -- mandatory for the hideout: on water the amphibious hull cannot
            -- be cornered by ground forces.
            local best, score = nil, -math.huge
            for key in pairs(ctx.water) do
                local x, y = key:match("(%d+),(%d+)")
                x, y = tonumber(x), tonumber(y)
                if x then
                    local s = -dist(x, y, gx, gy) * 1.2 + dist(x, y, base.x, base.y) * 0.7
                    if s > score then best, score = { x = x, y = y }, s end
                end
            end
            local goal = best or { x = gx, y = gy }
            if not L.hideGoal or dist(goal.x, goal.y, L.hideGoal.x, L.hideGoal.y) > 8 then
                L.hideGoal = goal
                L.hideSet = frame
            else
                L.hideSet = frame
            end
        end
        local goal = L.hideGoal
        navManage(ctx, ferry, goal.x, goal.y, 6, out, seenIds, seenKeys, 1600, 600)
        return
    end

    if L.phase == "redeploy" then
        if L.loaded and ferry then
            local unload = nil
            for _, a in ipairs(ctx.actions.unload or {}) do
                if a.unit == ferry.id then unload = a break end
            end
            if unload then
                -- Negotiating the landing is safe here only because the
                -- unload candidate itself is the host's proof that a legal
                -- disembark cell exists under the hull right now.
                navOf(ferry.id).issued = nil
                addCandidate(ctx, out, seenIds, seenKeys, unload, 3000)
            else
                -- No legal unload here (deep water or a crowded shore):
                -- sail to land near ore, one managed order at a time.
                local target = landNearOre(ctx, ferry.x, ferry.y) or M.home
                if target then
                    navManage(ctx, ferry, target.x, target.y, 3, out, seenIds, seenKeys, 2800, 2750)
                end
            end
            return
        end
        if spare then
            local da = ctx.deployByUnit[spare.id]
            if da then
                addCandidate(ctx, out, seenIds, seenKeys, da, 3000)
            else
                local target = landNearOre(ctx, spare.x, spare.y) or M.home
                if target and dist(spare.x, spare.y, target.x, target.y) > 3 then
                    navManage(ctx, spare, target.x, target.y, 3, out, seenIds, seenKeys, 2800, 2750)
                end
            end
            return
        end
        return
    end

    -- Land fallback when the map has no water/shipyard: the spare MCV itself
    -- is moved behind the base.  It is deployed only if the yard is gone.
    if L.phase == "hide" and spare and not ferry then
        if not ctx.yard then
            local da = ctx.deployByUnit[spare.id]
            if da then addCandidate(ctx, out, seenIds, seenKeys, da, 3000) return end
            local target = landNearOre(ctx, spare.x, spare.y) or M.home
            if target then
                navManage(ctx, spare, target.x, target.y, 3, out, seenIds, seenKeys, 2800, 2750)
            end
        else
            local dir = M.enemyDir or { 0, -1 }
            local hx = M.home and M.home.x or spare.x
            local hy = M.home and M.home.y or spare.y
            local gx = clamp(hx - dir[1] * 24, 4, 507)
            local gy = clamp(hy - dir[2] * 24, 4, 507)
            navManage(ctx, spare, gx, gy, 8, out, seenIds, seenKeys, 1400, 500)
        end
        return
    end

    -- No spare yet: keep the saved transport out of the shipyard's front
    -- yard, but not so far that it cannot come back for the MCV.
    if L.phase == "idle" and ferry and not spare then
        if not L.ferryGoal or frame - (L.ferrySet or -100000) > 1400 then
            local dir = M.enemyDir or { 0, -1 }
            local hx = M.home and M.home.x or ferry.x
            local hy = M.home and M.home.y or ferry.y
            local gx = clamp(hx - dir[1] * 18, 6, 505)
            local gy = clamp(hy - dir[2] * 18, 6, 505)
            local best, score = nil, -math.huge
            for key in pairs(ctx.water) do
                local x, y = key:match("(%d+),(%d+)")
                x, y = tonumber(x), tonumber(y)
                if x then
                    local s = -dist(x, y, gx, gy) * 1.1
                    if s > score then best, score = { x = x, y = y }, s end
                end
            end
            L.ferryGoal = best or { x = gx, y = gy }
            L.ferrySet = frame
        end
        local goal = L.ferryGoal
        navManage(ctx, ferry, goal.x, goal.y, 4, out, seenIds, seenKeys, 900, 450)
        return
    end

    -- If the spare is loaded but the ferry is temporarily missing, hold.
    if L.phase == "lost" then return end
end

-- ------------------------------------------------------------- base defence
local function guardPost(ctx, idx)
    local h = M.home or { x = 0, y = 0 }
    local dir = M.enemyDir or { 0, -1 }
    local px, py = -dir[2], dir[1]
    return h.x + dir[1] * 5 + px * ((idx % 3) - 1) * 4,
           h.y + dir[2] * 5 + py * ((idx % 3) - 1) * 4
end
local function nearestHomeThreat(ctx, u, range)
    local best, bestD = nil, range or 10
    for _, e in ipairs(ctx.homeThreats) do
        local d = dist(u.x, u.y, e.x, e.y)
        if d < bestD then best, bestD = e, d end
    end
    return best
end
local function attackFor(ctx, unit, target)
    local list = ctx.attackByUnit[unit]
    if not list then return nil end
    for _, a in ipairs(list) do if a.target == target.id then return a end end
    return nil
end

local function addHomeOrders(ctx, out, seenIds, seenKeys)
    if not ctx.F then return end
    local frame = ctx.frame
    for i, u in ipairs(ctx.ggi) do
        local deployed = M.deployed[u.id]
        local px, py = guardPost(ctx, i)
        local dPost = dist(u.x, u.y, px, py)
        local danger = nearestHomeThreat(ctx, u, 12)
        if not deployed then
            local da = ctx.deployByUnit[u.id]
            if da and dPost <= 3.5 then
                addCandidate(ctx, out, seenIds, seenKeys, da, ctx.homeDanger > 0 and 980 or 420)
                M.deployed[u.id] = true
            elseif danger then
                local atk = attackFor(ctx, u.id, danger)
                if atk and frame - (M.ggi[u.id] or 0) >= 20 then
                    addCandidate(ctx, out, seenIds, seenKeys, atk, 950)
                    M.ggi[u.id] = frame
                end
            elseif dPost > 4 then
                local cell = pickCell(ctx.moveByUnit[u.id], u, px, py, false,
                    M.ggi[u.id .. "v"] or { visits = {} }, ctx)
                if cell then addCandidate(ctx, out, seenIds, seenKeys, cell, 320) end
            end
        else
            local danger2 = nearestHomeThreat(ctx, u, 9)
            if danger2 then
                local atk = attackFor(ctx, u.id, danger2)
                if atk and frame - (M.ggi[u.id] or 0) >= 18 then
                    addCandidate(ctx, out, seenIds, seenKeys, atk, 950)
                    M.ggi[u.id] = frame
                end
            end
        end
    end
    for i, u in ipairs(ctx.tanks) do
        local hp = u.health or 100
        local danger = nearestHomeThreat(ctx, u, 13)
        local action, prio
        if hp <= 35 and M.home then
            local cell = pickCell(ctx.moveByUnit[u.id], u, M.home.x, M.home.y, true,
                M.tankStage[u.id] or { visits = {} }, ctx)
            action, prio = cell, 900
        elseif danger then
            local atk = attackFor(ctx, u.id, danger)
            if atk then action, prio = atk, 960 end
        elseif M.home then
            local px, py = guardPost(ctx, i + 4)
            if dist(u.x, u.y, px, py) > 6 then
                local cell = pickCell(ctx.moveByUnit[u.id], u, px, py, false,
                    M.tankStage[u.id] or { visits = {} }, ctx)
                action, prio = cell, 280
            end
        end
        if action then
            if addCandidate(ctx, out, seenIds, seenKeys, action, prio) then
                M.tankStage[u.id] = M.tankStage[u.id] or { visits = {} }
                if action.x then M.tankStage[u.id].visits[action.x .. "," .. action.y] = frame end
            end
        end
    end
end

local function addEconomyOrders(ctx, out, seenIds, seenKeys)
    local frame = ctx.frame
    if frame - M.lastHarvest < 20 then return end
    for _, u in ipairs(ctx.miners) do
        if frame - (M.harvest[u.id] or -100000) >= 70 then
            for _, a in ipairs(ctx.actions.harvest or {}) do
                if a.unit == u.id then
                    addCandidate(ctx, out, seenIds, seenKeys, a, 180)
                    M.harvest[u.id] = frame
                    M.lastHarvest = frame
                    return
                end
            end
        end
    end
end

local function addRepairOrders(ctx, out, seenIds, seenKeys)
    local frame = ctx.frame
    if frame - M.lastRepair < 30 then return end
    local yardType = ctx.F and ctx.F.yard
    for _, b in ipairs(ctx.buildings) do
        local hp = b.health or 100
        if hp < ((yardType and b.type == yardType) and 80 or 55)
            and frame - (M.repair[b.id] or -100000) > 220 then
            for _, a in ipairs(ctx.actions.repair or {}) do
                if a.unit == b.id then
                    addCandidate(ctx, out, seenIds, seenKeys, a, 520)
                    M.repair[b.id] = frame
                    M.lastRepair = frame
                    return
                end
            end
        end
    end
end

local function decide(api)
    local ctx = collect(api)
    updateHome(ctx)
    updateIntel(ctx)
    compactAA(ctx)
    pruneOwn(ctx)
    local spare, ferry = updateLife(ctx)

    local out, seenIds, seenKeys = {}, {}, {}

    -- Deploy the opening MCV only when there is no conyard at all.  A spare
    -- MCV is not deployed: it is the lifeboat.
    if ctx.mcv and not ctx.yard and #ctx.mcvs == 1 then
        local da = ctx.deployByUnit[ctx.mcv.id]
        if da then return da.id end
    end

    -- Shore gate: only commit a shipyard when visible water is within build
    -- reach of the cluster; otherwise scout and build toward the shore.
    if ctx.F and (ctx.count["GAYARD"] or 0) == 0 and not M.noShipyard then
        ctx.shoreReach = shoreInReach(ctx)
        M.wantShore = not ctx.shoreReach
    else
        ctx.shoreReach = false
        M.wantShore = false
    end

    local place = bestPlace(ctx)
    if place then addCandidate(ctx, out, seenIds, seenKeys, place, 2000) end

    updatePlacement(ctx, out, seenIds, seenKeys)

    local btype = wantedBuilding(ctx)
    if btype and not place then
        local a = ctx.produceByType[btype]
        if a then addCandidate(ctx, out, seenIds, seenKeys, a, 1600) end
    end

    addLifeOrders(ctx, out, seenIds, seenKeys)
    addRepairOrders(ctx, out, seenIds, seenKeys)
    addEconomyOrders(ctx, out, seenIds, seenKeys)
    unitWants(ctx, out, seenIds, seenKeys)
    addScoutOrders(ctx, out, seenIds, seenKeys)
    addHomeOrders(ctx, out, seenIds, seenKeys)

    if #out == 0 then return {} end
    table.sort(out, function(a, b)
        if a.p == b.p then return a.a.id < b.a.id end
        return a.p > b.p
    end)
    local ids = {}
    for i = 1, math.min(#out, ctx.maxOrders) do ids[i] = out[i].a.id end
    if #ids == 1 then return ids[1] end
    return ids
end

return decide
