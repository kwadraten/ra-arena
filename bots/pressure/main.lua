-- pressure: all-faction early barracks, fast infantry + armor, continuous attack pressure.
-- Works for Allied, Soviet, and Yuri; places buildings with spacing so exits never block.

local FACTION_PROFILES = {
    allied = {
        build_order = { "GAPOWR", "GAPILE", "GAREFN", "GAWEAP", "GAPOWR" },
        train_order = { "ENGINEER", "E1", "GGI", "MTNK" },
        train_cap = { ENGINEER = 1, E1 = 14, GGI = 4, MTNK = 8 },
    },
    soviet = {
        build_order = { "NAPOWR", "NAHAND", "NAREFN", "NAWEAP", "NAPOWR" },
        train_order = { "SENGINEER", "E2", "FLAKT", "HTNK" },
        train_cap = { SENGINEER = 1, E2 = 16, FLAKT = 4, HTNK = 8 },
    },
    yuri = {
        build_order = { "YAPOWR", "YABRCK", "YAREFN", "YAWEAP", "YAPOWR" },
        train_order = { "YENGINEER", "INIT", "BRUTE", "LTNK", "YTNK" },
        train_cap = { YENGINEER = 1, INIT = 12, BRUTE = 4, LTNK = 8, YTNK = 4 },
    },
}

local DEFAULT_CAP = 10
local MIN_CREDITS = 50
local ORDER_COOLDOWN = 8

local function upper(s) return s and string.upper(s) or "" end
local function dist2(ax, ay, bx, by) local dx, dy = ax - bx, ay - by; return dx * dx + dy * dy end
local function dist(ax, ay, bx, by) return math.sqrt(dist2(ax, ay, bx, by)) end

local function detect_faction(buildings, units)
    for _, b in ipairs(buildings) do
        local t = upper(b.type)
        if t == "GACNST" or t == "GAPOWR" then return "allied" end
        if t == "NACNST" or t == "NAPOWR" then return "soviet" end
        if t == "YACNST" or t == "YAPOWR" then return "yuri" end
    end
    for _, u in ipairs(units) do
        local t = upper(u.type)
        if t == "AMCV" then return "allied" end
        if t == "SMCV" then return "soviet" end
        if t == "PCV" then return "yuri" end
    end
    return "allied"
end

-- Score placement cells to keep breathing room between buildings and never
-- wall off our own barracks/war-factory exit corridor toward the rally point.
local function pick_place(places, buildings, rally)
    local yard = buildings[1]
    for _, b in ipairs(buildings) do
        local t = upper(b.type)
        if t == "GACNST" or t == "NACNST" or t == "YACNST" then yard = b; break end
    end
    local rx, ry = 0, 0
    if yard and rally then
        local d = math.max(1, dist(yard.x, yard.y, rally.x, rally.y))
        rx, ry = (rally.x - yard.x) / d, (rally.y - yard.y) / d
    end
    local best, best_score
    for _, a in ipairs(places) do
        local ax, ay = (a.x or 0) + 1, (a.y or 0) + 1
        local min_d = 999
        for _, b in ipairs(buildings) do
            local d = dist(ax, ay, b.x, b.y)
            if d < min_d then min_d = d end
        end
        local sc = 0
        -- Heavy penalty for packing too close to existing structures (prevents walling-in).
        if min_d < 4.5 then sc = sc - (4.5 - min_d) * 28 end
        if yard then
            local dy = dist(ax, ay, yard.x, yard.y)
            sc = sc - math.abs(dy - 6.0) * 1.5
            -- Keep power/refineries off the direct front exit axis so units stream out cleanly.
            local t = upper(a.type)
            local proj = (ax - yard.x) * rx + (ay - yard.y) * ry
            local perp = math.abs((ax - yard.x) * (-ry) + (ay - yard.y) * rx)
            if t == "GAPOWR" or t == "NAPOWR" or t == "YAPOWR" then
                sc = sc - proj * 1.2 + math.min(6, perp) * 1.2
            elseif t == "GAPILE" or t == "NAHAND" or t == "YABRCK"
                or t == "GAWEAP" or t == "NAWEAP" or t == "YAWEAP" then
                sc = sc + math.min(6, proj) * 0.8 + math.min(5, perp) * 0.6
            end
        end
        if not best_score or sc > best_score then best, best_score = a, sc end
    end
    return best or places[1]
end

local orders = {}
local visits = {}
local macro_after = 0

return function(api)
    local tick = api.tick()
    local actions = api.actions()
    local units = api.units()
    local buildings = api.buildings()
    local production = api.production()
    local enemies = api.enemies()
    local economy = api.economy()
    local rally = api.rally()
    local cd = ORDER_COOLDOWN
    local function macro(a)
        macro_after = tick + 3
        return a.id
    end

    -- 1) Deploy MCV as soon as offered.
    for _, a in ipairs(api.actions("deploy")) do
        local u = a.unit and api.unit(a.unit) or nil
        local ut = u and upper(u.type) or ""
        if u == nil or ut == "" or string.find(ut, "MCV", 1, true) or ut == "PCV" then
            if tick >= macro_after then return macro(a) end
            return "wait"
        end
    end
    if #buildings == 0 and tick >= macro_after then
        local best, score, key
        for _, a in ipairs(api.actions("move")) do
            local u = api.unit(a.unit)
            local ut = u and upper(u.type) or ""
            if u and (string.find(ut, "MCV", 1, true) or ut == "PCV") then
                local dest = a.x .. "," .. a.y
                local cost = dist2(u.x, u.y, a.x, a.y) + 60 * (visits[dest] or 0)
                if not score or cost < score then best, score, key = a, cost, dest end
            end
        end
        if best then
            visits[key] = (visits[key] or 0) + 1
            return macro(best)
        end
    end

    local faction = detect_faction(buildings, units)
    local PROFILE = FACTION_PROFILES[faction]

    -- 2) Production snapshot.
    local inflight_cat, inflight_type = {}, {}
    local ready_building = false
    local function mark(cat, typ, n)
        if cat then inflight_cat[cat] = (inflight_cat[cat] or 0) + n end
        if typ then inflight_type[typ] = (inflight_type[typ] or 0) + n end
    end
    for _, p in ipairs(production) do
        local cat = p.category and upper(p.category) or nil
        local typ = p.type and upper(p.type) or nil
        local state = upper(p.state)
        local progress = tonumber(p.progress) or 0
        local queued = tonumber(p.queued) or 0
        local ready = state == "READY" or state == "COMPLETE" or state == "DONE"
            or (state == "" and progress >= 1)
        if ready and (cat == nil or cat == "BUILDING") then ready_building = true end
        if not ready then mark(cat, typ, 1) end
        if queued > 0 then mark(cat, typ, queued) end
    end

    -- 3) Place finished building with non-blocking spacing.
    local place = api.actions("place")
    if #place > 0 and tick >= macro_after then
        return macro(pick_place(place, buildings, rally))
    end

    -- 4) Capture nearby neutral oil derricks with engineers.
    for _, a in ipairs(api.actions("capture")) do
        local last = orders[a.unit or "?"] or -100000
        if tick - last >= 24 then
            orders[a.unit or "?"] = tick
            return a.id
        end
    end

    -- 5) Attack visible enemies.
    if #enemies > 0 then
        local best_a, best_hp, best_d = nil, math.huge, math.huge
        for _, a in ipairs(api.actions("attack")) do
            local last = orders[a.unit or "?"] or -100000
            if tick - last >= cd then
                local e = type(a.target) == "string" and api.enemy(a.target) or nil
                if e then
                    local src = a.unit and api.unit(a.unit) or nil
                    local d = src and dist2(src.x, src.y, e.x, e.y) or 0
                    local hp = e.health or 100
                    if hp < best_hp or (hp == best_hp and d < best_d) then
                        best_a, best_hp, best_d = a, hp, d
                    end
                end
            end
        end
        if best_a then
            orders[best_a.unit or "?"] = tick
            return best_a.id
        end
    end

    local owned = {}
    for _, e in ipairs(units) do
        if e.type then owned[upper(e.type)] = (owned[upper(e.type)] or 0) + 1 end
    end
    for _, e in ipairs(buildings) do
        if e.type then owned[upper(e.type)] = (owned[upper(e.type)] or 0) + 1 end
    end

    -- 6) Build order (power-aware: add power if browned out).
    local produces = api.actions("produce")
    local building_options = {}
    local in_order = {}
    for _, t in ipairs(PROFILE.build_order) do in_order[t] = true end
    for _, a in ipairs(produces) do
        local cat = upper(a.category)
        if cat == "BUILDING" or (cat == "" and a.type and in_order[upper(a.type)]) then
            building_options[#building_options + 1] = a
        end
    end
    local need_power = economy and ((economy.powerOutput or 0) < (economy.powerDrain or 0))
    if tick >= macro_after and not ready_building and (inflight_cat["BUILDING"] or 0) == 0
        and #building_options > 0 then
        if need_power then
            local ptype = PROFILE.build_order[1]
            for _, a in ipairs(building_options) do
                if upper(a.type) == ptype then return macro(a) end
            end
        end
        local want_counts = {}
        for _, want in ipairs(PROFILE.build_order) do
            want_counts[want] = (want_counts[want] or 0) + 1
            if (owned[want] or 0) + (inflight_type[want] or 0) < want_counts[want] then
                for _, a in ipairs(building_options) do
                    if upper(a.type) == want then return macro(a) end
                end
            end
        end
    end

    -- 7) Train units continuously while treasury allows it.
    if tick >= macro_after and (economy == nil or economy.credits >= MIN_CREDITS) then
        for _, want in ipairs(PROFILE.train_order) do
            for _, a in ipairs(produces) do
                if upper(a.category) ~= "BUILDING" and upper(a.type) == want then
                    local have = (owned[want] or 0) + (inflight_type[want] or 0)
                    if have < (PROFILE.train_cap[want] or DEFAULT_CAP) then
                        return macro(a)
                    end
                end
            end
        end
    end

    -- 8) Repair badly damaged buildings.
    local repairs = api.actions("repair")
    if #repairs > 0 then
        for _, b in ipairs(buildings) do
            if (b.health or 100) < 50 then
                for _, a in ipairs(repairs) do
                    if a.unit == b.id then return a.id end
                end
            end
        end
    end

    -- 9) Keep harvesters busy.
    for _, a in ipairs(api.actions("harvest")) do
        local last = orders[a.unit or "?"] or -100000
        if tick - last >= cd then
            orders[a.unit or "?"] = tick
            return a.id
        end
    end

    -- 10) Advance combat units toward nearest visible enemy or rally.
    local gx, gy
    local cx, cy, n = 0, 0, 0
    for _, u in ipairs(units) do cx, cy, n = cx + u.x, cy + u.y, n + 1 end
    if n > 0 and #enemies > 0 then
        cx, cy = cx / n, cy / n
        local best, bd = nil, math.huge
        for _, e in ipairs(enemies) do
            local d = dist2(cx, cy, e.x, e.y)
            if d < bd then bd, best = d, e end
        end
        if best then gx, gy = best.x, best.y end
    end
    if gx == nil and rally then gx, gy = rally.x, rally.y end
    if gx == nil then return "wait" end

    local best_id, best_value, best_unit, best_key = nil, -math.huge, nil, nil
    for _, a in ipairs(actions) do
        if a.kind == "attack_move" and a.unit and a.x and a.y then
            local src = api.unit(a.unit)
            if src then
                local key = a.unit .. "|" .. a.x .. "," .. a.y
                local last = orders[a.unit] or -100000
                local value = dist2(src.x, src.y, gx, gy) - dist2(a.x, a.y, gx, gy) + 18
                    - (visits[key] or 0) * 12
                    - math.max(0, cd - (tick - last)) * 30
                if value > best_value then
                    best_id, best_value, best_unit, best_key = a.id, value, a.unit, key
                end
            end
        end
    end
    if best_id == nil then return "wait" end
    visits[best_key] = (visits[best_key] or 0) + 1
    orders[best_unit] = tick
    return best_id
end
