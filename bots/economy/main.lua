-- economy: secure power and ore income first, then mass tanks.
--
-- Uses the extended Lua SDK: api.production(), api.enemies(), api.unit(),
-- api.enemy() and the api.actions(kind) kind filter. Every order is chosen
-- from the current offer list, so the script stays legal in both a
-- base-building match and a pure tactical (move/attack_move only) match --
-- nothing is keyed on action ids.

local PROFILE = {
    -- Exact rules IDs for the Allied opening in the example configuration.
    build_order = { "GAPOWR", "GAREFN", "GAPILE", "GAWEAP" },
    -- War factory before barracks filler: this bot wins with MTNKs.
    train_order = { "MTNK", "E1" },
    train_cap = { MTNK = 10, E1 = 4 },
    default_cap = 6,
    min_credits = 150, -- do not spend the last reserves on units
    order_cooldown = 12,
}

local function upper(s) return s and string.upper(s) or "" end

local function dist2(ax, ay, bx, by)
    local dx, dy = ax - bx, ay - by
    return dx * dx + dy * dy
end

local orders = {} -- unit alias -> last tick we ordered it
local visits = {} -- "unit|x,y" -> times ordered to the same cell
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
    local cd = PROFILE.order_cooldown
    local function macro(a)
        macro_after = tick + 3 -- allow the synchronized event to reach the queue
        return a.id
    end

    -- 1) Deploy the MCV as soon as the engine allows it.
    for _, a in ipairs(api.actions("deploy")) do
        local u = a.unit and api.unit(a.unit) or nil
        if u == nil or u.type == nil
            or string.find(upper(u.type), "MCV", 1, true) then
            if tick >= macro_after then return macro(a) end
            return "wait"
        end
    end
    -- No deployment footprint here: try another visible nearby cell.
    if #buildings == 0 and tick >= macro_after then
        local best, score, key
        for _, a in ipairs(api.actions("move")) do
            local u = api.unit(a.unit)
            if u and string.find(upper(u.type), "MCV", 1, true) then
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

    -- 2) Fold the production snapshot into busy/ready bookkeeping.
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
        if ready and (cat == nil or cat == "BUILDING") then
            ready_building = true
        end
        if not ready then mark(cat, typ, 1) end
        if queued > 0 then mark(cat, typ, queued) end
    end

    -- 3) Finished construction is placed before anything new is queued.
    local place = api.actions("place")
    if #place > 0 and tick >= macro_after then
        return macro(place[1])
    end

    -- 4) Attack visible enemies. Orders persist in the engine, so one
    --    attack order per unit per cooldown is enough.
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
        if best_a == nil then
            for _, a in ipairs(api.actions("attack")) do
                local last = orders[a.unit or "?"] or -100000
                if tick - last >= cd then best_a = a break end
            end
        end
        if best_a then
            orders[best_a.unit or "?"] = tick
            return best_a.id
        end
    end

    -- Types we already own, units and buildings alike.
    local owned = {}
    for _, e in ipairs(units) do
        if e.type then owned[upper(e.type)] = (owned[upper(e.type)] or 0) + 1 end
    end
    for _, e in ipairs(buildings) do
        if e.type then owned[upper(e.type)] = (owned[upper(e.type)] or 0) + 1 end
    end

    -- 5) Construction, one building at a time: a new produce order only
    --    goes out once the finished one has been placed.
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

    if tick >= macro_after and not ready_building and (inflight_cat["BUILDING"] or 0) == 0
        and #building_options > 0 then
        for _, want in ipairs(PROFILE.build_order) do
            if not owned[want] and (inflight_type[want] or 0) == 0 then
                for _, a in ipairs(building_options) do
                    if upper(a.type) == want then return macro(a) end
                end
            end
        end
    end

    -- 6) Train units within caps while the treasury allows it.
    if tick >= macro_after and (economy == nil or economy.credits >= PROFILE.min_credits) then
        for _, want in ipairs(PROFILE.train_order) do
            for _, a in ipairs(produces) do
                if upper(a.category) ~= "BUILDING" and upper(a.type) == want then
                    local have = (owned[want] or 0) + (inflight_type[want] or 0)
                    if have < (PROFILE.train_cap[want] or PROFILE.default_cap) then
                        return macro(a)
                    end
                end
            end
        end
    end

    -- 7) Patch up badly damaged buildings when the engine offers repairs.
    local repairs = api.actions("repair")
    if #repairs > 0 then
        for _, b in ipairs(buildings) do
            if (b.health or 100) < 50 then
                for _, a in ipairs(repairs) do
                    if a.unit == b.id then
                        return a.id
                    end
                end
            end
        end
    end

    -- 8) Keep harvesters busy when nothing else is pending.
    for _, a in ipairs(api.actions("harvest")) do
        local last = orders[a.unit or "?"] or -100000
        if tick - last >= cd then
            orders[a.unit or "?"] = tick
            return a.id
        end
    end

    -- 9) Otherwise advance combat units on the nearest visible enemy,
    --    or on the rally point. Leave auto-harvesters alone.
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
                local value = dist2(src.x, src.y, gx, gy) - dist2(a.x, a.y, gx, gy)
                    + (a.kind == "attack_move" and 18 or 0)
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
