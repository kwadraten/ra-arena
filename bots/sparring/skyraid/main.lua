-- skyraid: Allied rocketeer harassment sparring bot.
--
-- Human-style plan, deliberately not a perfect solver:
--   * power -> refinery -> barracks -> radar (Airforce Command HQ), then
--     war factory, a second refinery and a first pillbox;
--   * keep 2-3 Guardian GIs / a pillbox at home, then make a small wave of
--     Rocketeers and split them across four approach lanes;
--   * hunt miners and isolated power/refinery targets, never park in the
--     radius of a known Patriot / Flak / Gattling / IFV / Guardian GI;
--   * if the opponent visibly commits to AA, fade the air wave and switch to
--     Grizzly + Guardian GI ground pressure while keeping home defence.
--
-- The strategy comes from public human play, not from engine internals:
--   https://gamefaqs.gamespot.com/pc/476890-command-and-conquer-red-alert-2-yuris-revenge/faqs/31699
--   https://gamefaqs.gamespot.com/pc/476890-command-and-conquer-red-alert-2-yuris-revenge/faqs/18220
--   https://cncmaps.net/red-alert-2-rush/
--   https://xwis.net/forums/index.php/topic/62084-yr-players-guide/
--   https://www.reddit.com/r/commandandconquer/comments/bahlmw/how_can_i_defend_against_rocketeers/
--
-- Bot-facing rules used here:
--   * every order comes from this step's offer list;
--   * one order per own object and one production order per category;
--   * enemy aliases are not durable, so objectives are stored as cells with
--     timestamps; only the current alias is used for attack orders;
--   * memory and per-step work are capped for long matches.

local ALLIED = {
    yard = "GACNST", mcv = "AMCV", power = "GAPOWR", refinery = "GAREFN",
    barracks = "GAPILE", factory = "GAWEAP", miner = "CMIN", tank = "MTNK",
    aaVeh = "FV", aaInf = "GGI", pillbox = "GAPILL", aaDef = "NASAM",
    depot = "GADEPT", air = "JUMPJET", dog = "ADOG", rifle = "E1",
}
local SOVIET = {
    yard = "NACNST", mcv = "SMCV", power = "NAPOWR", refinery = "NAREFN",
    barracks = "NAHAND", factory = "NAWEAP", miner = "HARV", tank = "HTNK",
    aaVeh = "HTK", aaInf = "FLAKT", pillbox = "NALASR", aaDef = "NAFLAK",
    depot = "NADEPT", air = nil, dog = "DOG", rifle = "E2",
}
local YURI = {
    yard = "YACNST", mcv = "PCV", power = "YAPOWR", refinery = "YAREFN",
    barracks = "YABRCK", factory = "YAWEAP", miner = "SMIN", tank = "LTNK",
    aaVeh = "YTNK", aaInf = nil, pillbox = "YAGGUN", aaDef = "YAGGUN",
    depot = "YAGRND", air = nil, dog = "BRUTE", rifle = "INIT",
}

local RADAR = { GAAIRC = true, AMRADR = true, NARADR = true, NAPSIS = true }
local MINER = { CMIN = true, HARV = true, SMIN = true }
local AA_STATIC = { NASAM = true, NAFLAK = true, YAGGUN = true }
local AA_MOBILE = { FV = true, HTK = true, YTNK = true, FLAKT = true,
                    GGI = true, AEGIS = true, HYD = true }
local AA_RANGE = { NASAM = 12, NAFLAK = 12, YAGGUN = 6, FV = 7, HTK = 6,
                   YTNK = 6, FLAKT = 5, GGI = 8, AEGIS = 12, HYD = 6 }
local AA_WEIGHT = { NASAM = 2.2, NAFLAK = 2.2, YAGGUN = 1.8, FV = 1.3,
                    HTK = 1.4, YTNK = 1.4, FLAKT = 1.1, GGI = 1.0,
                    AEGIS = 1.8, HYD = 1.2 }
local FLYING = { JUMPJET = true, COSMO = true, DISK = true, ZEP = true,
                 SCHP = true, ORCA = true, BEAG = true, SHAD = true }
local POWER_BLDG = { GAPOWR = true, NAPOWR = true, YAPOWR = true, NANRCT = true }
local REFINERY_BLDG = { GAREFN = true, NAREFN = true, YAREFN = true }

local function upper(s) return s and string.upper(s) or "" end
local function dist2(ax, ay, bx, by)
    local dx, dy = ax - bx, ay - by
    return dx * dx + dy * dy
end
local function dist(ax, ay, bx, by) return math.sqrt(dist2(ax, ay, bx, by)) end
local function clamp(v, lo, hi) if v < lo then return lo elseif v > hi then return hi end return v end
local function sign(n) return n < 0 and -1 or 1 end

local M = {
    home = nil, base = nil, baseFrame = -1000000, enemyDir = nil,
    miners = {}, minerCount = 0, lastMinerKey = nil,
    aa = {}, aaCount = 0,
    ore = {}, lastOreScan = -100000, lastPrune = -100000,
    jets = {}, laneUse = { 0, 0, 0, 0 }, deathFrames = {},
    ggi = {}, deployed = {}, tankStage = {},
    lastRally = -100000, lastRepair = -100000, lastHarvest = -100000,
    repair = {}, harvest = {},
    mode = "air", modeFrame = 0, lastFaction = nil, lastLog = -100000,
    radarType = nil, phase = 0,
}

local function laneAngle(lane, frame)
    local a = (lane - 1) * (math.pi / 2) + 0.55
    return a + math.sin((frame or 0) * 0.0017 + lane) * 0.22
end
local function laneOffset(lane, radius, frame)
    local a = laneAngle(lane, frame)
    return math.cos(a) * radius, math.sin(a) * radius
end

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

local function updateHome(ctx)
    if ctx.yard then
        M.home = { x = ctx.yard.x + 1, y = ctx.yard.y + 1 }
    elseif ctx.mcv then
        M.home = { x = ctx.mcv.x, y = ctx.mcv.y }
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
    local hx, hy = M.home and M.home.x or 0, M.home and M.home.y or 0

    -- Enemy buildings give a durable base objective.  Mobile enemy aliases
    -- are not stored, only the last seen cells of the two things worth
    -- returning to: miners and static AA.
    local bx, by, bn = 0, 0, 0
    for _, e in ipairs(ctx.enemies) do
        if e.category == "building" then bx, by, bn = bx + e.x, by + e.y, bn + 1 end
        local t = upper(e.type)
        if MINER[t] then
            local key = e.x .. "," .. e.y
            if not M.miners[key] then
                M.miners[key] = { x = e.x, y = e.y, frame = frame, type = t }
                M.minerCount = M.minerCount + 1
            else
                M.miners[key].frame = frame
            end
        elseif AA_STATIC[t] then
            local key = e.x .. "," .. e.y
            if not M.aa[key] then
                M.aa[key] = { x = e.x, y = e.y, frame = frame, range = AA_RANGE[t] or 10, w = AA_WEIGHT[t] or 1 }
                M.aaCount = M.aaCount + 1
            else
                M.aa[key].frame = frame
            end
        end
    end
    if bn > 0 then
        M.base = { x = bx / bn, y = by / bn }
        M.baseFrame = frame
    end
    if M.base then
        local dx, dy = M.base.x - hx, M.base.y - hy
        local n = math.max(1, math.sqrt(dx * dx + dy * dy))
        M.enemyDir = { dx / n, dy / n }
        M.estBase = { x = M.base.x, y = M.base.y }
    elseif ctx.rally and M.home then
        local dx, dy = ctx.rally.x - hx, ctx.rally.y - hy
        local d = math.max(1, math.sqrt(dx * dx + dy * dy))
        M.enemyDir = { dx / d, dy / d }
        -- The public rally is normally between the two bases.  Extrapolate
        -- through it so four idle rocketeers do not orbit the home ore field
        -- forever when no enemy object is visible yet.
        local reach = math.min(90, d * 1.8)
        M.estBase = { x = clamp(hx + M.enemyDir[1] * reach, 0, 511),
                      y = clamp(hy + M.enemyDir[2] * reach, 0, 511) }
    end

    -- Home danger must use the current yard position, not last frame's.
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
                ore[#ore + 1] = { x = c.x, y = c.y, gems = c.gems == true }
                if #ore >= 80 then break end
            end
        end
        if #ore > 0 then M.ore = ore end
    end

    if frame - M.lastPrune >= 150 then
        M.lastPrune = frame
        local function prune(tbl, maxAge, maxCount)
            local n = 0
            for k, v in pairs(tbl) do
                if frame - v.frame > maxAge then
                    tbl[k] = nil
                else
                    n = n + 1
                end
            end
            if n > maxCount then
                -- Bounded memory: drop the oldest half when a long match piles up.
                local list = {}
                for k, v in pairs(tbl) do list[#list + 1] = { k = k, f = v.frame } end
                table.sort(list, function(a, b) return a.f < b.f end)
                for i = 1, math.min(#list, n - maxCount) do tbl[list[i].k] = nil end
            end
        end
        prune(M.miners, 9600, 18)
        prune(M.aa, 12000, 28)
        M.minerCount = 0
        for _ in pairs(M.miners) do M.minerCount = M.minerCount + 1 end
        M.aaCount = 0
        for _ in pairs(M.aa) do M.aaCount = M.aaCount + 1 end
    end
end

local function collect(api)
    local frame, tick = api.frame(), api.tick()
    local units, buildings = api.units(), api.buildings()
    local enemies, production = api.enemies(), api.production()
    local economy, rally, terrain = api.economy(), api.rally(), api.terrain()
    local limits = api.limits()
    local ctx = {
        frame = frame, tick = tick, units = units, buildings = buildings,
        enemies = enemies, production = production, economy = economy,
        rally = rally, terrain = terrain,
        credits = economy and economy.credits or 10000,
        powerOut = economy and economy.powerOutput or 0,
        powerDrain = economy and economy.powerDrain or 0,
        maxOrders = math.min(16, math.max(1, (limits and limits.maxOrdersPerStep) or 1)),
        count = {}, own = {}, enemyById = {},
        jets = {}, ggi = {}, tanks = {}, miners = {}, carriers = {},
        refCount = 0, minerCount = 0, jetCount = 0, ggiCount = 0,
        tankCount = 0, aaVehCount = 0, enemyAir = 0, enemyBldg = 0,
        aaUnitCount = 0, aaBuildingCount = 0, homeDanger = 0,
        homeThreats = {}, actions = {},
        attackByUnit = {}, moveByUnit = {}, amoveByUnit = {},
        guardByUnit = {}, deployByUnit = {}, boardByUnit = {},
        produceByType = {}, produceByCat = {},
        head = {}, ready = {}, inflight = {}, inflightType = {},
        structureBusy = false, readyStructure = false,
    }
    ctx.F = factionFrom(units, buildings)
    if ctx.F then
        M.lastFaction = ctx.F
        if ctx.F == ALLIED then M.phase = 0 elseif ctx.F == SOVIET then M.phase = 1 else M.phase = 2 end
    end

    local function own(e)
        ctx.own[e.id] = e
        local t = upper(e.type)
        if t ~= "" then ctx.count[t] = (ctx.count[t] or 0) + 1 end
    end
    for _, b in ipairs(buildings) do
        own(b)
        if b.type == (ctx.F and ctx.F.yard or "GACNST") then ctx.yard = b end
        if b.type == "GACNST" or b.type == "NACNST" or b.type == "YACNST" then ctx.yard = b end
        if b.type and REFINERY_BLDG[upper(b.type)] then ctx.refCount = ctx.refCount + 1 end
        if b.type and RADAR[upper(b.type)] then ctx.radarDone = true; M.radarType = upper(b.type) end
    end
    for _, u in ipairs(units) do
        own(u)
        local t = upper(u.type)
        if t == (ctx.F and ctx.F.mcv or "AMCV") then ctx.mcv = u end
        if t == "AMCV" or t == "SMCV" or t == "PCV" then ctx.mcv = u end
        if MINER[t] then ctx.miners[#ctx.miners + 1] = u; ctx.minerCount = ctx.minerCount + 1 end
        local airType = (ctx.F and ctx.F.air) or "JUMPJET"
        if t == airType or t == "JUMPJET" or t == "COSMO" then
            ctx.jets[#ctx.jets + 1] = u; ctx.jetCount = ctx.jetCount + 1
        end
        local aaInfType = (ctx.F and ctx.F.aaInf) or "GGI"
        if t == "GGI" or t == aaInfType then
            ctx.ggi[#ctx.ggi + 1] = u; ctx.ggiCount = ctx.ggiCount + 1
        end
        local tankType = (ctx.F and ctx.F.tank) or "MTNK"
        if t == tankType or t == "MTNK" or t == "HTNK" or t == "LTNK" then
            ctx.tanks[#ctx.tanks + 1] = u; ctx.tankCount = ctx.tankCount + 1
        end
        if ctx.F and t == ctx.F.aaVeh then ctx.aaVehCount = ctx.aaVehCount + 1 end
        if t == "LCRF" or t == "SAPC" or t == "YHVR" or t == "SHAD" then
            ctx.carriers[#ctx.carriers + 1] = u
        end
    end

    for _, e in ipairs(enemies) do
        ctx.enemyById[e.id] = e
        local t = upper(e.type)
        if e.category == "building" then
            ctx.enemyBldg = ctx.enemyBldg + 1
        elseif e.category == "aircraft" or FLYING[t] then
            ctx.enemyAir = ctx.enemyAir + 1
        end
        if AA_STATIC[t] or AA_MOBILE[t] then
            if e.category == "building" then ctx.aaBuildingCount = ctx.aaBuildingCount + 1
            else ctx.aaUnitCount = ctx.aaUnitCount + 1 end
        end
    end

    for _, p in ipairs(production) do
        local cat, typ = upper(p.category), upper(p.type)
        local state = upper(p.state)
        local ready = state == "READY" or state == "COMPLETE" or state == "DONE"
        local queued = tonumber(p.queued) or 0
        if ready then
            ctx.ready[cat] = p
            if cat == "BUILDING" or cat == "DEFENSE" then ctx.readyStructure = true end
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

    local kinds = { "deploy", "place", "produce", "attack", "move", "attack_move",
                    "repair", "harvest", "guard", "set_rally" }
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
                    if RADAR[t] then M.radarType = t end
                end
            end
        elseif kind == "deploy" then
            for _, a in ipairs(list) do
                if a.unit then ctx.deployByUnit[a.unit] = a end
            end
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
            for _, a in ipairs(list) do
                if a.unit then ctx.guardByUnit[a.unit] = a end
            end
        end
    end
    if not ctx.radarDone then
        for _, b in ipairs(buildings) do
            if b.type and RADAR[upper(b.type)] then ctx.radarDone = true end
        end
    end
    ctx.refCount = math.max(ctx.refCount, 1)
    return ctx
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
    for _, a in pairs(M.aa) do
        local key = a.x .. "," .. a.y
        if not seen[key] then
            seen[key] = true
            list[#list + 1] = { x = a.x, y = a.y, range = a.range, w = a.w }
        end
    end
    ctx.aaList = list
end

local function threatAt(ctx, x, y)
    local total = 0
    for _, a in ipairs(ctx.aaList or {}) do
        local r = a.range + 5
        local d = dist(x, y, a.x, a.y)
        if d < r then total = total + (r - d) * a.w end
    end
    return total
end

local function precomputeThreats(ctx)
    ctx.enemyThreat = {}
    for _, e in ipairs(ctx.enemies) do
        ctx.enemyThreat[e.id] = threatAt(ctx, e.x, e.y)
    end
end

local function laneFor(id, frame)
    local j = M.jets[id]
    if j then return j end
    local best, bestUse = 1, math.huge
    for lane = 1, 4 do
        local n = M.laneUse[lane] or 0
        if n < bestUse then best, bestUse = lane, n end
    end
    j = { lane = best, nextOrder = frame - 1, hp = 100, hitFrame = frame - 1000,
          target = nil, targetX = nil, targetY = nil, retarget = frame,
          visits = {}, lastCell = nil, recallUntil = -1 }
    M.jets[id] = j
    M.laneUse[best] = (M.laneUse[best] or 0) + 1
    return j
end

local function pruneJets(ctx)
    local live = {}
    for _, u in ipairs(ctx.jets) do live[u.id] = true end
    for id, j in pairs(M.jets) do
        if not live[id] then
            M.laneUse[j.lane] = math.max(0, (M.laneUse[j.lane] or 1) - 1)
            M.jets[id] = nil
            M.deathFrames[#M.deathFrames + 1] = ctx.frame
        end
    end
    local keep = {}
    for _, f in ipairs(M.deathFrames) do
        if ctx.frame - f <= 4200 then keep[#keep + 1] = f end
    end
    M.deathFrames = keep
end

local function recentDeaths(frame)
    local n = 0
    for _, f in ipairs(M.deathFrames) do if frame - f <= 4200 then n = n + 1 end end
    return n
end

local function objective(ctx, u, j)
    local frame = ctx.frame
    local best, bestScore = nil, -math.huge
    -- Last known miners are the strongest durable objective.
    for _, m in pairs(M.miners) do
        local threat = threatAt(ctx, m.x, m.y)
        local d = dist(u.x, u.y, m.x, m.y)
        local s = 70 - d * 0.35 - threat * 2.4
        if frame - m.frame > 5000 then s = s - 18 end
        if s > bestScore then best, bestScore = m, s end
    end
    if not best and M.estBase then
        local threat = threatAt(ctx, M.estBase.x, M.estBase.y)
        local d = dist(u.x, u.y, M.estBase.x, M.estBase.y)
        bestScore = 60 - d * 0.12 - threat * 2.2
        best = M.estBase
    end
    if #M.ore > 0 then
        for _, o in ipairs(M.ore) do
            local dHome = M.home and dist(o.x, o.y, M.home.x, M.home.y) or 0
            if dHome > 18 then
                local threat = threatAt(ctx, o.x, o.y)
                local d = dist(u.x, u.y, o.x, o.y)
                local s = 45 - d * 0.25 - threat * 2.2 + (o.gems and 6 or 0)
                if M.estBase and dist(o.x, o.y, M.estBase.x, M.estBase.y) < 22 then s = s + 22 end
                if s > bestScore then best, bestScore = o, s end
            end
        end
    end
    if not best and ctx.rally then best = { x = ctx.rally.x, y = ctx.rally.y } end
    if not best then return nil end
    local ox, oy = laneOffset(j.lane, 5 + (j.lane % 2), frame)
    return { x = clamp(best.x + ox, 0, 511), y = clamp(best.y + oy, 0, 511) }
end

local function isAA(t) return AA_STATIC[t] or AA_MOBILE[t] end

local function targetValue(e)
    local t = upper(e.type)
    if MINER[t] then return 130 end
    if e.category == "building" then
        if AA_STATIC[t] then return 3 end
        if POWER_BLDG[t] then return 52 end
        if REFINERY_BLDG[t] then return 45 end
        if t == "GAWEAP" or t == "NAWEAP" or t == "YAWEAP" then return 54 end
        if RADAR[t] then return 48 end
        if t == "GAPILE" or t == "NAHAND" or t == "YABRCK" then return 36 end
        if t == "GACNST" or t == "NACNST" or t == "YACNST" then return 34 end
        return 18
    end
    if e.category == "aircraft" or FLYING[t] then return 30 end
    if e.category == "infantry" then
        if AA_MOBILE[t] then return 14 end
        return 32
    end
    if e.category == "vehicle" then
        if AA_MOBILE[t] then return 18 end
        return 34
    end
    return 20
end

local function pickAirTarget(ctx, u, j, claimed)
    local best, bestScore = nil, -math.huge
    for _, e in ipairs(ctx.enemies) do
        if e.id ~= u.id then
            local t = upper(e.type)
            local value = targetValue(e)
            local threat = ctx.enemyThreat[e.id] or 0
            local d = dist(u.x, u.y, e.x, e.y)
            value = value - math.min(30, d * 0.30) - threat * 2.6
            if isAA(t) then value = value - 32 - threat * 1.4 end
            value = value - (claimed[e.id] or 0) * 34
            if (e.health or 100) <= 45 then value = value + 7 end
            if j.target == e.id then value = value + 8 end
            if value > bestScore then best, bestScore = e, value end
        end
    end
    if bestScore < -12 then return nil end
    return best
end

local function pickCell(list, u, gx, gy, retreat, j, ctx)
    if not list or #list == 0 then return nil end
    local frame = ctx.frame
    local best, bestScore = nil, -math.huge
    for _, a in ipairs(list) do
        if a.x and a.y then
            local d = dist(a.x, a.y, gx, gy)
            local threat = threatAt(ctx, a.x, a.y)
            local s
            if retreat then
                s = -d * 12 - threat * 5
            else
                s = -d * 12 - threat * 3.2
            end
            local key = a.x .. "," .. a.y
            local last = j.visits[key]
            if last and frame - last < 120 then s = s - 18 end
            if j.lastCell == key then s = s - 6 end
            if s > bestScore then best, bestScore = a, s end
        end
    end
    return best, bestScore
end

local function addCandidate(ctx, out, seenIds, seenKeys, action, priority, keyOverride)
    if not action or not action.id then return false end
    if seenIds[action.id] then return false end
    local key = keyOverride
    if not key then
        if action.kind == "produce" or action.kind == "hold" or action.kind == "resume"
            or action.kind == "cancel" or action.kind == "place" then
            key = "production:" .. (upper(action.category) ~= "" and upper(action.category) or "building")
        else
            key = "object:" .. (action.unit or action.id)
        end
    end
    if seenKeys[key] then return false end
    seenIds[action.id] = true
    seenKeys[key] = true
    out[#out + 1] = { a = action, p = priority }
    return true
end

local function placeScore(ctx, a)
    local t = upper(a.type)
    local x, y = (a.x or 0) + 1, (a.y or 0) + 1
    local home = M.home or { x = x, y = y }
    local dHome = dist(x, y, home.x, home.y)
    local score = 100 - dHome * 1.6
    local F = ctx.F
    if REFINERY_BLDG[t] then
        local nearest = 40
        for _, o in ipairs(M.ore) do
            local d = dist(x, y, o.x, o.y)
            if d < nearest then nearest = d end
        end
        score = 150 - nearest * 3.2 - dHome * 0.5
    elseif t == (F and F.pillbox) or t == (F and F.aaDef) then
        local dir = M.enemyDir or { 0, -1 }
        local idealX = home.x + dir[1] * 6
        local idealY = home.y + dir[2] * 6
        score = 135 - dist(x, y, idealX, idealY) * 4
    elseif t == (F and F.power) or t == M.radarType then
        score = 115 - dHome * 2.3
    elseif t == (F and F.refinery) then
        score = 120 - dHome * 1.8
    else
        score = 112 - dHome * 1.9
    end
    return score
end

local function bestPlace(ctx)
    local list = ctx.actions.place or {}
    local best, bestScore = nil, -math.huge
    for _, a in ipairs(list) do
        local s = placeScore(ctx, a)
        if s > bestScore then best, bestScore = a, s end
    end
    return best
end

local function wantedBuilding(ctx)
    if ctx.structureBusy then return nil end
    local F = ctx.F
    local can = ctx.produceByType
    if not F then return nil end
    local function have(t) return ctx.count[t] or 0 end
    local function offer(t) return t and can[t] or nil end
    local power = ctx.powerOut - ctx.powerDrain
    local credits = ctx.credits
    local best, bestPrio = nil, -1
    local function add(t, p)
        if offer(t) and p > bestPrio then best, bestPrio = t, p end
    end
    if have(F.power) == 0 then
        add(F.power, 1000)
    elseif power < 20 and credits >= 800 then
        add(F.power, 980)
    end
    if have(F.refinery) == 0 then add(F.refinery, 950) end
    if have(F.barracks) == 0 then add(F.barracks, 900) end
    local radar = M.radarType
    if radar and have(radar) == 0 then add(radar, F.air and 880 or 600) end
    if have(F.factory) == 0 then add(F.factory, 860) end
    if ctx.homeDanger > 0 and have(F.pillbox) == 0 then add(F.pillbox, 930) end
    if have(F.pillbox) == 0 and ctx.frame > 2200 then add(F.pillbox, 790) end
    if have(F.refinery) > 0 and have(F.refinery) < 2 and credits >= 2000
        and (ctx.minerCount < 2 or credits > 2800) then
        add(F.refinery, 760)
    end
    if (ctx.mode == "ground" or ctx.homeDanger > 0) and have(F.depot) == 0
        and credits >= 1200 then add(F.depot, 780) end
    if ctx.enemyAir > 0 and have(F.aaDef) == 0 and credits >= 1100 then add(F.aaDef, 840) end
    if have(F.barracks) > 0 and ctx.jetCount >= 5 and have(F.barracks) < 2
        and credits >= 2000 then add(F.barracks, 640) end
    if power < 40 and credits >= 800 then add(F.power, 620) end
    local maxRef = (credits > 6000 and ctx.frame > 6000) and 4 or 3
    if have(F.refinery) < maxRef and credits >= 3200 and ctx.frame > 5000 then
        add(F.refinery, 520)
    end
    if ctx.homeDanger > 0 and have(F.pillbox) < 3 and credits >= 700 then
        add(F.pillbox, 800)
    end
    if ctx.enemyAir > 0 and have(F.aaDef) < 2 and credits >= 1200 then
        add(F.aaDef, 600)
    end
    if ctx.mode == "ground" and have(F.factory) < 2 and credits >= 5000
        and ctx.frame > 9000 then add(F.factory, 540) end
    return best, bestPrio
end

local function unitWants(ctx, out, seenIds, seenKeys)
    local F = ctx.F
    if not F then return end
    local credits = ctx.credits
    local infBusy = ctx.head.INFANTRY ~= nil
    local vehBusy = ctx.head.VEHICLE ~= nil
    local function produce(action, prio)
        addCandidate(ctx, out, seenIds, seenKeys, action, prio)
    end

    if not infBusy and credits >= 400 then
        local enemyAir = ctx.enemyAir > 0
        local guardNeed = (ctx.homeDanger > 0 or enemyAir) and 4 or 2
        if F.aaInf and ctx.ggiCount < guardNeed and ctx.frame > 900 then
            local a = ctx.produceByType[F.aaInf]
            local prio = 640
            if ctx.homeDanger > 0 then prio = 1000
            elseif enemyAir then prio = 760
            elseif ctx.ggiCount == 0 and ctx.jetCount >= 2 then prio = 720 end
            if a then produce(a, prio) end
        end
        if F.air and ctx.radarDone and ctx.jetCount < ctx.airCap and credits >= 650 then
            local a = ctx.produceByType[F.air]
            if a then produce(a, ctx.mode == "air" and 710 or 520) end
        end
        if ctx.mode == "ground" and F.aaInf and ctx.ggiCount < 5 and credits >= 400 then
            local a = ctx.produceByType[F.aaInf]
            if a then produce(a, 670) end
        end
    end

    if not vehBusy and credits >= 500 then
        local function vehicle(t, prio)
            local a = t and ctx.produceByType[t]
            if a then produce(a, prio) end
        end
        if ctx.homeDanger > 0 and ctx.tankCount < 3 then vehicle(F.tank, 980) end
        if ctx.enemyAir > 0 and ctx.aaVehCount < 2 then vehicle(F.aaVeh, 860) end
        if F.miner then
            local target = math.min(8, 1 + ctx.refCount * 2)
            if ctx.minerCount < target and ctx.count[F.miner] == 0 then
                vehicle(F.miner, 830)
            elseif ctx.minerCount < target and credits >= 1600 then
                vehicle(F.miner, 620)
            end
        end
        if ctx.mode == "ground" then
            local cap = 6 + math.min(4, ctx.refCount)
            if ctx.tankCount < cap and credits >= 850 then vehicle(F.tank, 790) end
        elseif ctx.tankCount < (ctx.homeDanger > 0 and 4 or 1) and credits >= 850 then
            vehicle(F.tank, 600)
        end
    end
end

local function airCap(ctx)
    local base = 4 + math.min(3, ctx.refCount)
    if ctx.frame > 8000 and ctx.credits > 2500 then base = base + 2 end
    if ctx.mode == "ground" then base = math.min(base, 4) end
    if ctx.credits < 800 then base = math.min(base, ctx.jetCount) end
    return math.min(10, base)
end

local function guardPost(ctx, idx)
    local h = M.home or { x = 0, y = 0 }
    local dir = M.enemyDir or { 0, -1 }
    local px, py = -dir[2], dir[1]
    local spread = ((idx % 3) - 1) * 4
    local ahead = 5 + (idx % 2) * 2
    return h.x + dir[1] * ahead + px * spread, h.y + dir[2] * ahead + py * spread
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
    if not list or not target then return nil end
    for _, a in ipairs(list) do
        if a.target == target.id then return a end
    end
    return nil
end

local function addJetOrders(ctx, out, seenIds, seenKeys, claimed)
    local frame = ctx.frame
    for _, u in ipairs(ctx.jets) do
        local j = laneFor(u.id, frame)
        local hp = u.health or 100
        if hp < j.hp then j.hitFrame = frame end
        j.hp = hp
        local moved = (u.x ~= j.lastX or u.y ~= j.lastY)
        if moved then j.lastX, j.lastY = u.x, u.y end

        local current = j.target and ctx.enemyById[j.target] or nil
        if current and frame >= j.retarget then
            local t = upper(current.type)
            if isAA(t) or (ctx.enemyThreat[current.id] or 0) > 13 then
                current = nil
                j.retarget = frame
            end
        end
        if not current then
            current = pickAirTarget(ctx, u, j, claimed)
            j.retarget = frame + 90 + (u.id:len() % 3) * 25
            j.target = current and current.id or nil
            j.targetX = current and current.x or nil
            j.targetY = current and current.y or nil
        end

        local selfThreat = threatAt(ctx, u.x, u.y)
        local low = hp <= 45
        local hurt = frame - j.hitFrame < 90 and hp < 75
        local enemyAirNear = false
        for _, e in ipairs(ctx.homeThreats) do
            if e.category == "aircraft" or FLYING[upper(e.type)] then enemyAirNear = true break end
        end
        local retreat = (low and selfThreat > 0) or (hurt and selfThreat > 2)
        if enemyAirNear and M.home and dist(u.x, u.y, M.home.x, M.home.y) > 20 then
            retreat = true
        end

        if frame >= j.nextOrder then
            local action = nil
            local prio = 300
            if retreat and M.home then
                local gx = M.home.x + (u.id:len() % 3 - 1) * 3
                local gy = M.home.y + (u.id:len() % 3 - 1) * 3
                local cell = pickCell(ctx.moveByUnit[u.id], u, gx, gy, true, j, ctx)
                action, prio = cell, 950
                if cell then j.lastCell = cell.x .. "," .. cell.y end
            elseif current then
                local d = dist(u.x, u.y, current.x, current.y)
                if d <= 6.2 and not isAA(upper(current.type)) then
                    local atk = attackFor(ctx, u.id, current)
                    if atk then action, prio = atk, 900 end
                end
                if not action then
                    local ox, oy = laneOffset(j.lane, 4.5, frame)
                    local gx = current.x + ox
                    local gy = current.y + oy
                    local tthreat = threatAt(ctx, current.x, current.y)
                    if tthreat > 12 then
                        gx = current.x + ox * 1.8
                        gy = current.y + oy * 1.8
                    end
                    local list = ctx.amoveByUnit[u.id] or ctx.moveByUnit[u.id]
                    local cell = pickCell(list, u, gx, gy, false, j, ctx)
                    action, prio = cell, 620
                    if cell then j.lastCell = cell.x .. "," .. cell.y end
                end
            else
                local goal = objective(ctx, u, j)
                if goal then
                    local cell = pickCell(ctx.amoveByUnit[u.id] or ctx.moveByUnit[u.id], u, goal.x, goal.y, false, j, ctx)
                    action, prio = cell, 360
                    if cell then j.lastCell = cell.x .. "," .. cell.y end
                end
            end
            if action then
                if addCandidate(ctx, out, seenIds, seenKeys, action, prio) then
                    if current then
                        claimed[current.id] = (claimed[current.id] or 0) + 1
                    end
                    if j.lastCell then
                        j.visits[j.lastCell] = frame
                    end
                    j.nextOrder = frame + (retreat and 14 or 22) + (u.id:len() % 4) * 3
                end
            end
        end
    end
end

local function addHomeOrders(ctx, out, seenIds, seenKeys)
    local frame = ctx.frame
    local F = ctx.F
    if not F then return end

    -- Deployed Guardian GIs are the core home guard: missiles hit both armour
    -- and aircraft, and they do not get pulled into the rocketeer raid.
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
            elseif danger and frame - (M.ggi[u.id] or 0) >= 20 then
                local atk = attackFor(ctx, u.id, danger)
                if atk then
                    addCandidate(ctx, out, seenIds, seenKeys, atk, 940)
                    M.ggi[u.id] = frame
                end
            elseif dPost > 4 then
                local cell = pickCell(ctx.moveByUnit[u.id], u, px, py, false,
                    M.jets[u.id] or { visits = {} }, ctx)
                if cell then addCandidate(ctx, out, seenIds, seenKeys, cell, 300) end
            end
        else
            local danger2 = nearestHomeThreat(ctx, u, 9)
            if danger2 then
                local atk = attackFor(ctx, u.id, danger2)
                if atk and frame - (M.ggi[u.id] or 0) >= 18 then
                    addCandidate(ctx, out, seenIds, seenKeys, atk, 940)
                    M.ggi[u.id] = frame
                end
            end
        end
    end

    -- Tanks: in air mode they are a small home guard.  In ground mode they
    -- stage and push, but never all leave if the base is under attack.
    local staged = 0
    for i, u in ipairs(ctx.tanks) do
        local hp = u.health or 100
        local nearHome = M.home and dist(u.x, u.y, M.home.x, M.home.y) <= 22
        local danger = nearestHomeThreat(ctx, u, 13)
        local action, prio
        if hp <= 34 and M.home then
            local cell = pickCell(ctx.moveByUnit[u.id], u, M.home.x, M.home.y, true,
                M.tankStage[u.id] or { visits = {} }, ctx)
            action, prio = cell, 900
        elseif danger then
            local atk = attackFor(ctx, u.id, danger)
            if atk then action, prio = atk, 960 end
        elseif ctx.mode == "ground" then
            local go = (staged < 2 and M.home) or (M.base or M.home)
            if go then
                staged = staged + 1
                local dir = M.enemyDir or { 0, -1 }
                local px, py = -dir[2], dir[1]
                local gx = go.x + dir[1] * 5 + px * ((i % 3) - 1) * 3
                local gy = go.y + dir[2] * 5 + py * ((i % 3) - 1) * 3
                if M.base then gx, gy = M.base.x + px * ((i % 3) - 1) * 3, M.base.y + py * ((i % 3) - 1) * 3 end
                local list = ctx.amoveByUnit[u.id] or ctx.moveByUnit[u.id]
                local cell = pickCell(list, u, gx, gy, false,
                    M.tankStage[u.id] or { visits = {} }, ctx)
                action, prio = cell, 600
            end
        elseif nearHome and not M.homeDanger then
            local px, py = guardPost(ctx, i + 4)
            if dist(u.x, u.y, px, py) > 5 then
                local cell = pickCell(ctx.moveByUnit[u.id], u, px, py, false,
                    M.tankStage[u.id] or { visits = {} }, ctx)
                action, prio = cell, 260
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
    if ctx.miners and #ctx.miners > 0 and frame - M.lastHarvest >= 20 then
        for _, u in ipairs(ctx.miners) do
            local last = M.harvest[u.id] or -100000
            if frame - last >= 70 then
                for _, a in ipairs(ctx.actions.harvest or {}) do
                    if a.unit == u.id then
                        addCandidate(ctx, out, seenIds, seenKeys, a, 170)
                        M.harvest[u.id] = frame
                        M.lastHarvest = frame
                        return
                    end
                end
            end
        end
    end
end

local function addRepairOrders(ctx, out, seenIds, seenKeys)
    local frame = ctx.frame
    local yardType = ctx.F and ctx.F.yard
    if frame - M.lastRepair < 30 then return end
    for _, b in ipairs(ctx.buildings) do
        local hp = b.health or 100
        local limit = (yardType and b.type == yardType) and 80 or 55
        if hp < limit and frame - (M.repair[b.id] or -100000) > 220 then
            for _, a in ipairs(ctx.actions.repair or {}) do
                if a.unit == b.id then
                    addCandidate(ctx, out, seenIds, seenKeys, a,
                        (yardType and b.type == yardType) and 600 or 500)
                    M.repair[b.id] = frame
                    M.lastRepair = frame
                    return
                end
            end
        end
    end
end

local function addRally(ctx, out, seenIds, seenKeys)
    if not ctx.F or not ctx.F.air or ctx.mode ~= "air" then return end
    if ctx.frame - M.lastRally < 2000 or not M.home then return end
    local barrier
    for _, b in ipairs(ctx.buildings) do
        if b.type == ctx.F.barracks then barrier = b break end
    end
    if not barrier then return end
    local dir = M.enemyDir or { 0, -1 }
    local gx = M.home.x + dir[1] * 6
    local gy = M.home.y + dir[2] * 6
    local best, bestD = nil, math.huge
    for _, a in ipairs(ctx.actions.set_rally or {}) do
        if a.unit == barrier.id and a.x and a.y then
            local d = dist(a.x, a.y, gx, gy)
            if d < bestD then best, bestD = a, d end
        end
    end
    if best then
        addCandidate(ctx, out, seenIds, seenKeys, best, 250)
        M.lastRally = ctx.frame
    end
end

local function pruneOwn(ctx)
    for _, tbl in ipairs({ M.deployed, M.ggi, M.harvest, M.repair, M.tankStage }) do
        for id in pairs(tbl) do
            if not ctx.own[id] then tbl[id] = nil end
        end
    end
end

local function updateMode(ctx)
    local frame = ctx.frame
    local aa = ctx.aaUnitCount + ctx.aaBuildingCount
    local deaths = recentDeaths(frame)
    if aa >= 3 or (aa >= 2 and deaths >= 2) or deaths >= 4 then
        if M.mode ~= "ground" then M.mode, M.modeFrame = "ground", frame end
    elseif M.mode == "ground" and aa == 0 and deaths == 0 and frame - M.modeFrame > 3200 then
        M.mode, M.modeFrame = "air", frame
    end
    ctx.mode = M.mode
    ctx.recentDeaths = deaths
    ctx.aaTotal = aa
    ctx.airCap = airCap(ctx)
end

local function decide(api)
    local ctx = collect(api)
    updateHome(ctx)
    updateIntel(ctx)
    compactAA(ctx)
    precomputeThreats(ctx)
    pruneJets(ctx)
    pruneOwn(ctx)
    updateMode(ctx)

    local out, seenIds, seenKeys = {}, {}, {}
    local claimed = {}

    -- MCV deployment is a hard gate: do not mix it with other orders.
    local F = ctx.F
    if ctx.mcv and not ctx.yard then
        local da = ctx.deployByUnit[ctx.mcv.id]
        if da and (not ctx.mcv.type or upper(ctx.mcv.type):find("MCV", 1, true)) then
            return da.id
        end
    end

    -- Place a finished structure before starting another one.
    local place = bestPlace(ctx)
    if place then
        addCandidate(ctx, out, seenIds, seenKeys, place, 2000)
    end

    -- Construction (one structure lane at a time).
    local btype, bprio = wantedBuilding(ctx)
    if btype and not place then
        local a = ctx.produceByType[btype]
        if a then addCandidate(ctx, out, seenIds, seenKeys, a, 1500 + (bprio or 0) / 1000) end
    end

    -- Permanent improvements that do not consume a production lane.
    addRepairOrders(ctx, out, seenIds, seenKeys)
    addRally(ctx, out, seenIds, seenKeys)
    addEconomyOrders(ctx, out, seenIds, seenKeys)

    -- Unit production (one order per lane; helper only checks lane heads).
    unitWants(ctx, out, seenIds, seenKeys)

    -- Combat micro and home defence.
    addHomeOrders(ctx, out, seenIds, seenKeys)
    addJetOrders(ctx, out, seenIds, seenKeys, claimed)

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
