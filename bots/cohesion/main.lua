-- cohesion: all-faction base-building + tightly grouped squad advance around
-- the army centroid toward the nearest enemy or rally point.

local FACTION_PROFILES = {
    allied = { build = { "GAPOWR", "GAREFN", "GAPILE", "GAWEAP" }, train = { "ENGINEER", "MTNK", "GGI", "E1" }, cap = { ENGINEER = 1, MTNK = 12, GGI = 4, E1 = 8 } },
    soviet = { build = { "NAPOWR", "NAREFN", "NAHAND", "NAWEAP" }, train = { "SENGINEER", "HTNK", "FLAKT", "E2" }, cap = { SENGINEER = 1, HTNK = 12, FLAKT = 4, E2 = 10 } },
    yuri   = { build = { "YAPOWR", "YAREFN", "YABRCK", "YAWEAP" }, train = { "YENGINEER", "LTNK", "YTNK", "INIT" }, cap = { YENGINEER = 1, LTNK = 12, YTNK = 4, INIT = 8 } },
}

local function upper(s) return s and string.upper(s) or "" end
local function distance(x, y, tx, ty) return (x - tx) * (x - tx) + (y - ty) * (y - ty) end
local function dist(x, y, tx, ty) return math.sqrt(distance(x, y, tx, ty)) end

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

local function pick_place(places, buildings, rally)
    local yard = buildings[1]
    for _, b in ipairs(buildings) do
        local t = upper(b.type)
        if t == "GACNST" or t == "NACNST" or t == "YACNST" then yard = b; break end
    end
    local best, best_score
    for _, a in ipairs(places) do
        local ax, ay = (a.x or 0) + 1, (a.y or 0) + 1
        local min_d = 999
        for _, b in ipairs(buildings) do
            local d = dist(ax, ay, b.x, b.y)
            if d < min_d then min_d = d end
        end
        local sc = (min_d < 4.5) and (-(4.5 - min_d) * 28) or 0
        if yard then sc = sc - math.abs(dist(ax, ay, yard.x, yard.y) - 6.0) * 1.5 end
        if not best_score or sc > best_score then best, best_score = a, sc end
    end
    return best or places[1]
end

local recent = {}
local orders = {}
local macro_after = 0

return function(api)
    local units = api.units()
    local buildings = api.buildings and api.buildings() or {}
    local tick = api.tick()
    local rally = api.rally()

    local function macro(a) macro_after = tick + 3; return a.id end

    -- 1) Deploy MCV immediately in full base-building matches so it never wanders.
    if api.actions then
        for _, a in ipairs(api.actions("deploy")) do
            local u = a.unit and api.unit and api.unit(a.unit) or nil
            local ut = u and upper(u.type) or ""
            if u == nil or ut == "" or string.find(ut, "MCV", 1, true) or ut == "PCV" then
                if tick >= macro_after then return macro(a) end
                return "wait"
            end
        end
        local places = api.actions("place")
        if #places > 0 and tick >= macro_after then
            return macro(pick_place(places, buildings, rally))
        end
        for _, a in ipairs(api.actions("capture")) do
            if tick - (orders[a.unit or "?"] or -100) >= 20 then
                orders[a.unit or "?"] = tick
                return a.id
            end
        end
        local produces = api.actions("produce")
        if #produces > 0 and tick >= macro_after then
            local prof = FACTION_PROFILES[detect_faction(buildings, units)]
            local owned, inflight_cat, inflight_type = {}, {}, {}
            for _, u in ipairs(units) do if u.type then owned[upper(u.type)] = (owned[upper(u.type)] or 0) + 1 end end
            for _, b in ipairs(buildings) do if b.type then owned[upper(b.type)] = (owned[upper(b.type)] or 0) + 1 end end
            for _, p in ipairs(api.production and api.production() or {}) do
                local c, t, st = upper(p.category), upper(p.type), upper(p.state)
                if st ~= "READY" and st ~= "COMPLETE" and st ~= "DONE" then
                    if c ~= "" then inflight_cat[c] = (inflight_cat[c] or 0) + 1 end
                    if t ~= "" then inflight_type[t] = (inflight_type[t] or 0) + 1 end
                end
                if (tonumber(p.queued) or 0) > 0 and t ~= "" then
                    inflight_type[t] = (inflight_type[t] or 0) + tonumber(p.queued)
                end
            end
            if (inflight_cat["BUILDING"] or 0) == 0 then
                for _, want in ipairs(prof.build) do
                    if (owned[want] or 0) + (inflight_type[want] or 0) == 0 then
                        for _, a in ipairs(produces) do
                            if upper(a.type) == want then return macro(a) end
                        end
                    end
                end
            end
            local eco = api.economy and api.economy() or nil
            if eco == nil or (eco.credits or 0) >= 120 then
                for _, want in ipairs(prof.train) do
                    for _, a in ipairs(produces) do
                        if upper(a.category) ~= "BUILDING" and upper(a.type) == want then
                            if (owned[want] or 0) + (inflight_type[want] or 0) < (prof.cap[want] or 10) then
                                return macro(a)
                            end
                        end
                    end
                end
            end
        end
    end

    if #units == 0 or not rally then return "wait" end

    local positions = {}
    local cx, cy, count = 0, 0, 0
    for _, u in ipairs(units) do
        positions[u.id] = u
        cx = cx + u.x
        cy = cy + u.y
        count = count + 1
    end
    cx, cy = cx / count, cy / count

    local gx, gy = rally.x, rally.y
    local enemies = api.enemies and api.enemies() or {}
    if #enemies > 0 then
        local bd = math.huge
        for _, e in ipairs(enemies) do
            local d = distance(cx, cy, e.x, e.y)
            if d < bd then bd, gx, gy = d, e.x, e.y end
        end
        if api.actions then
            for _, a in ipairs(api.actions("attack")) do
                if tick - (orders[a.unit or "?"] or -100) >= 6 then
                    orders[a.unit or "?"] = tick
                    return a.id
                end
            end
        end
    end

    local best_value, best_id, best_unit, best_dst = -math.huge, nil, nil, nil
    for _, a in ipairs(api.actions()) do
        local src = a.unit and positions[a.unit] or nil
        local st = src and upper(src.type) or ""
        local is_mcv = string.find(st, "MCV", 1, true) or st == "PCV"
        if src ~= nil and a.x ~= nil and a.y ~= nil
            and (a.kind == "move" or a.kind == "attack_move")
            and (not is_mcv or #buildings == 0) then
            local progress = distance(src.x, src.y, gx, gy) - distance(a.x, a.y, gx, gy)
            local regroup = distance(src.x, src.y, cx, cy) - distance(a.x, a.y, cx, cy)
            local key = a.unit .. "|" .. a.x .. "," .. a.y
            local visits = recent[key] or 0
            local last_order = orders[a.unit] or -100
            local still_busy = math.max(0, 4 - (tick - last_order))
            local value = 0.75 * progress + 0.7 * regroup
                + (a.kind == "attack_move" and 26 or 0)
                - visits * 14 - still_busy * 28
            if value > best_value or (value == best_value and best_id ~= nil and a.id > best_id) then
                best_value, best_id, best_unit, best_dst = value, a.id, a.unit, a.x .. "," .. a.y
            end
        end
    end

    if best_id == nil then return "wait" end
    recent[best_unit .. "|" .. best_dst] = (recent[best_unit .. "|" .. best_dst] or 0) + 1
    orders[best_unit] = tick
    return best_id
end
