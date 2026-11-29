-- drone-rush: Soviet double Terror Drone opening into a Rhino army.
--
-- Source: CnCNet RA2/YR FAQ, "Double Drone Rush: Soviets against Soviet"
--   Tesla Reactor -> Barracks (scout) -> Refinery -> War Factory
--   (2 Terror Drones, 1 War Miner, Rhino tanks) -> Refinery -> War Factory
--
-- The bot only uses orders offered by the current Lua snapshot.  Drones are
-- explicitly ordered to attack enemy miners only when api.actions("attack")
-- offers such a target; everything else is movement or production.
-- Home/rally are used instead of hard-coded B2 spawn coordinates, so the
-- same script works from either side of the B2 mirror.

local SOV = {
    yard = "NACNST",
    mcv = "SMCV",
    power = "NAPOWR",
    refinery = "NAREFN",
    barracks = "NAHAND",
    factory = "NAWEAP",
    miner = "HARV",
    tank = "HTNK",
    drone = "DRON",
    dog = "DOG",
    rifle = "E2",
    defense = "NALASR",
}

local MINER = { HARV = true, CMIN = true, SMIN = true }
local ENEMY_REFINERY = { NAREFN = true, GAREFN = true, YAREFN = true }
local COUNTER_TYPE = {
    TESLA = true, E2 = true, DOG = true, FLAKT = true,
    SHK = true, DESO = true, IVAN = true, TANY = true,
}
local CRITICAL_BUILDING = {
    NACNST = true, NAPOWR = true, NAREFN = true,
    NAHAND = true, NAWEAP = true,
}

local MAX_DRONES = 2
local MAX_DOGS = 2

-- Known terrain memory.  B2's lakes and cliffs are only visible piecemeal, so
-- the bot remembers every cell it has seen and uses bridge cells as waypoints.
-- Kinds observed on B2: 0 clear, 2 water, 3 bridge, 5 ore, 6 shore, 7 cliff.
local BLOCKED = { [2] = true, [4] = true, [7] = true }

local function up(s)
    return s and string.upper(s) or ""
end

local function d2(ax, ay, bx, by)
    local dx, dy = ax - bx, ay - by
    return dx * dx + dy * dy
end

local function dist(ax, ay, bx, by)
    return math.sqrt(d2(ax, ay, bx, by))
end

local function cell_key(x, y)
    return x .. "," .. y
end

local function dir_to(ax, ay, bx, by)
    local dx, dy = bx - ax, by - ay
    local n = math.sqrt(dx * dx + dy * dy)
    if n < 0.1 then return 0, -1 end
    return dx / n, dy / n
end

local S = {
    tick = -1,
    last_macro = -1000,
    home = nil,
    rally = nil,
    drone_seq = 0,
    drone_order = {},
    drone_claim = {},
    drone_hold = {},
    drones_started = 0,
    drones_done_tick = nil,
    extra_miner_started = false,
    rhinos_started = 0,
    dogs_started = 0,
    rifles_started = 0,
    dog_sent = {},
    last_order = {},
    last_attack = {},
    visited = {},
    seen_miner = {},
    last_miner = nil,
    ore = nil,
    ore_scan = -1000,
    cells = {},
    bridges = {},
    map_scan = -1000,
    deploy_tick = nil,
    saw_deploy = false,
    nudge = {},
}

local function remember_terrain(api, tick)
    if tick - S.map_scan < 4 then return end
    S.map_scan = tick
    for _, p in ipairs(api.terrain() or {}) do
        local k = p.kind
        S.cells[cell_key(p.x, p.y)] = k
        if k == 3 then
            S.bridges[cell_key(p.x, p.y)] = { x = p.x, y = p.y }
        end
    end
end

local function blocked_between(ax, ay, bx, by)
    local dx, dy = bx - ax, by - ay
    local steps = math.max(math.abs(dx), math.abs(dy))
    if steps < 2 then return false end
    for i = 1, steps - 1 do
        local f = i / steps
        local x = math.floor(ax + dx * f + 0.5)
        local y = math.floor(ay + dy * f + 0.5)
        local k = S.cells[cell_key(x, y)]
        if k and BLOCKED[k] then return true end
    end
    return false
end

-- If the straight line is known to cross water/cliff, detour through a known
-- bridge.  This is what turns B2's narrow centre crossing from a stuck
-- greedy walk into a usable drone/dog/Rhino route.
local function route(ax, ay, tx, ty)
    if not tx or not ty or not blocked_between(ax, ay, tx, ty) then
        return tx, ty
    end
    local best, best_cost
    for _, b in pairs(S.bridges) do
        local d = dist(ax, ay, b.x, b.y)
        if d > 1.5 then
            local cost = d + dist(b.x, b.y, tx, ty)
            if not best_cost or cost < best_cost then
                best, best_cost = b, cost
            end
        end
    end
    if best then return best.x, best.y end
    return tx, ty
end

local function macro(a, tick)
    S.last_macro = tick + 2
    return a.id
end

local function action_target(api, a)
    if type(a.target) ~= "string" then return nil end
    return api.enemy(a.target)
end

local function first_of(list, typ)
    for _, o in ipairs(list) do
        if up(o.type) == typ then return o end
    end
end

local function pending_building(production, ready)
    for _, p in ipairs(production) do
        local st = up(p.state)
        local cat = up(p.category)
        local t = up(p.type)
        local is_ready = st == "READY" or st == "COMPLETE" or st == "DONE"
            or (st == "" and (tonumber(p.progress) or 0) >= 100)
        if is_ready and (cat == "BUILDING" or CRITICAL_BUILDING[t]) then
            ready = true
        end
    end
    return ready
end

local function collect_pending(production)
    local pending = {}
    for _, p in ipairs(production) do
        local st = up(p.state)
        local t = up(p.type)
        local is_ready = st == "READY" or st == "COMPLETE" or st == "DONE"
            or (st == "" and (tonumber(p.progress) or 0) >= 100)
        if t ~= "" and not is_ready then
            local n = (tonumber(p.queued) or 0)
            if st ~= "QUEUED" then n = n + 1 end
            pending[t] = (pending[t] or 0) + n
        end
    end
    return pending
end

local function nearest_ore(api, home, tick)
    if S.ore and tick - S.ore_scan < 300 then return S.ore end
    S.ore_scan = tick
    local ore = {}
    if not home then
        S.ore = ore
        return ore
    end
    for _, p in ipairs(api.terrain() or {}) do
        if p.kind == 5 and d2(p.x, p.y, home.x, home.y) <= 20 * 20 then
            ore[#ore + 1] = p
            if #ore >= 48 then break end
        end
    end
    S.ore = ore
    return ore
end

local function choose_place(api, places, home, rally, tick)
    if not home then return places[1] end
    local ex, ey = dir_to(home.x, home.y, rally and rally.x or home.x,
        rally and rally.y or home.y)
    local ore = nil
    local best, best_score
    for _, a in ipairs(places) do
        local t = up(a.type)
        local cx, cy = a.x + 1, a.y + 1
        local score = -dist(cx, cy, home.x, home.y) * 2
        local away = dist(cx, cy, home.x, home.y)
        if t == SOV.refinery then
            ore = ore or nearest_ore(api, home, tick)
            local near = 999
            for _, p in ipairs(ore) do
                local d = dist(cx, cy, p.x, p.y)
                if d < near then near = d end
            end
            if near < 999 then score = score - near * 3 end
            if away > 18 then score = score - 50 end
        elseif t == SOV.defense then
            score = score + ((cx - home.x) * ex + (cy - home.y) * ey) * 2
        else
            score = score + ((cx - home.x) * ex + (cy - home.y) * ey) * 0.3
        end
        if not best_score or score > best_score then
            best, best_score = a, score
        end
    end
    return best or places[1]
end

local function choose_build(api, counts, pending, ready_build, tick)
    local econ = api.economy()
    local cash = econ and (tonumber(econ.credits) or 0) or 0
    local power = econ and ((tonumber(econ.powerOutput) or 0)
        - (tonumber(econ.powerDrain) or 0)) or 0
    local have = function(t) return counts[t] or 0 end
    local pend = function(t) return pending[t] or 0 end
    local produces = api.actions("produce")
    local function find(t, cat)
        for _, a in ipairs(produces) do
            if up(a.type) == t and (cat == nil or up(a.category) == cat) then
                return a
            end
        end
    end
    local function add(list, t, cost, allowed)
        if allowed and cash >= cost then list[#list + 1] = t end
    end

    if ready_build then return nil end

    -- Construction.  Refinery before the second factory; the first refinery's
    -- free War Miner is the early economy.
    local builds = {}
    if have(SOV.power) == 0 and pend(SOV.power) == 0 then
        add(builds, SOV.power, 600, true)
    end
    if have(SOV.power) > 0 and have(SOV.barracks) == 0
        and pend(SOV.barracks) == 0 then
        add(builds, SOV.barracks, 500, true)
    end
    if have(SOV.barracks) > 0 and have(SOV.refinery) == 0
        and pend(SOV.refinery) == 0 then
        add(builds, SOV.refinery, 2000, true)
    end
    if have(SOV.refinery) > 0 and have(SOV.factory) == 0
        and pend(SOV.factory) == 0 then
        add(builds, SOV.factory, 2000, true)
    end
    if have(SOV.power) > 0 and power < 20 and pend(SOV.power) == 0 then
        add(builds, SOV.power, 600, true)
    end
    -- Second refinery only after the first Rhino is paid for; this is the
    -- FAQ's "Refinery -> Refinery (sell) -> War Factory" economy step.
    if S.rhinos_started >= 1 and have(SOV.refinery) < 2
        and pend(SOV.refinery) == 0 and cash >= 2100 then
        add(builds, SOV.refinery, 2000, true)
    end
    if have(SOV.refinery) >= 2 and have(SOV.factory) < 2
        and S.rhinos_started >= 3 and pend(SOV.factory) == 0
        and cash >= 2300 then
        add(builds, SOV.factory, 2000, true)
    end
    -- Do not let an early scout or a lone infantry raid pull money out of the
    -- war-factory timing.  A sentry is useful only once the factory is up and
    -- at least one Rhino has been paid for.
    if S.threat and have(SOV.factory) > 0 and S.rhinos_started >= 1
        and have(SOV.defense) == 0 and pend(SOV.defense) == 0
        and have(SOV.barracks) > 0 and cash >= 900 then
        add(builds, SOV.defense, 500, true)
    end
    for _, t in ipairs(builds) do
        local a = find(t, "BUILDING")
        if not a then a = find(t) end
        if a then return a end
    end

    -- Scout dog(s), then the two drones.  Drone production is the point of
    -- the opening, so it is checked before the defensive conscripts.
    if have(SOV.barracks) > 0 and S.dogs_started < MAX_DOGS
        and (have(SOV.dog) + pend(SOV.dog)) < MAX_DOGS and cash >= 200 then
        local a = find(SOV.dog, "INFANTRY")
        if a then
            S.dogs_started = S.dogs_started + 1
            return a
        end
    end
    if have(SOV.factory) > 0 and S.drones_started < MAX_DRONES
        and pend(SOV.drone) < (MAX_DRONES - S.drones_started)
        and cash >= 500 then
        local a = find(SOV.drone, "VEHICLE")
        if a then
            S.drones_started = S.drones_started + 1
            if S.drones_started >= MAX_DRONES then
                S.drones_done_tick = S.drones_done_tick or tick
            end
            return a
        end
    end
    if S.drones_started >= MAX_DRONES and have(SOV.factory) > 0
        and not S.extra_miner_started
        and (have(SOV.miner) + pend(SOV.miner)) < 2 and cash >= 1400 then
        local a = find(SOV.miner, "VEHICLE")
        if a then
            S.extra_miner_started = true
            return a
        end
    end

    local rifle_cap = S.threat and 4 or 2
    if have(SOV.barracks) > 0 and S.rifles_started < rifle_cap
        and (have(SOV.factory) > 0 or cash >= 1200)
        and pend(SOV.rifle) == 0 and cash >= 100 then
        local a = find(SOV.rifle, "INFANTRY")
        if a then
            S.rifles_started = S.rifles_started + 1
            return a
        end
    end

    -- Rhino line.  The miner is normally started first, but a long cash
    -- shortage should not freeze the army completely.
    local miner_ready = S.extra_miner_started
        or (have(SOV.miner) + pend(SOV.miner)) >= 2
        or (S.drones_done_tick and tick - S.drones_done_tick > 120)
    if S.drones_started >= MAX_DRONES and miner_ready and have(SOV.factory) > 0
        and pend(SOV.tank) < (have(SOV.factory) >= 2 and 4 or 2)
        and cash >= 900 then
        local a = find(SOV.tank, "VEHICLE")
        if a then
            S.rhinos_started = S.rhinos_started + 1
            return a
        end
    end
    return nil
end

local function sort_drones(drones)
    for _, u in ipairs(drones) do
        if not S.drone_order[u.id] then
            S.drone_seq = S.drone_seq + 1
            S.drone_order[u.id] = S.drone_seq
        end
    end
    table.sort(drones, function(a, b)
        local oa = S.drone_order[a.id] or 9999
        local ob = S.drone_order[b.id] or 9999
        if oa ~= ob then return oa < ob end
        return a.id < b.id
    end)
end

local function choose_drone_targets(drones, miners, refineries, tick)
    local claimed = {}
    for id, t in pairs(S.drone_claim) do
        if tick - t < 60 then claimed[id] = true end
    end
    local targets = {}
    local function score(d, e)
        local s = -dist(d.x, d.y, e.x, e.y) * 2
        if e.health and e.health < 80 then
            s = s + (100 - e.health) * 0.4
        end
        for _, r in ipairs(refineries) do
            local near = dist(e.x, e.y, r.x, r.y)
            if near < 10 then
                s = s + (10 - near) * 2
                break
            end
        end
        return s
    end
    for _, d in ipairs(drones) do
        local best, best_score
        for _, e in ipairs(miners) do
            if not claimed[e.id] then
                local s = score(d, e)
                if not best_score or s > best_score then
                    best, best_score = e, s
                end
            end
        end
        if best then
            targets[d.id] = best
            claimed[best.id] = true
        end
    end
    return targets
end

local function drone_attack(api, drones, tick)
    local by_id = {}
    for _, d in ipairs(drones) do by_id[d.id] = d end
    local best, best_score
    for _, a in ipairs(api.actions("attack")) do
        local d = a.unit and by_id[a.unit] or nil
        local e = d and action_target(api, a) or nil
        if d and e and MINER[up(e.type)] then
            local last = S.last_order[d.id] or -1000
            if tick - last >= 3 then
                local score = 100 - dist(d.x, d.y, e.x, e.y) * 2
                local claim = S.drone_claim[e.id]
                if claim and tick - claim < 30 then score = score - 15 end
                if e.health and e.health < 80 then
                    score = score + (100 - e.health) * 0.3
                end
                if not best_score or score > best_score then
                    best, best_score = a, score
                end
            end
        end
    end
    if best then
        local e = action_target(api, best)
        if e then S.drone_claim[e.id] = tick end
        S.last_order[best.unit] = tick
        S.drone_hold[best.unit] = tick
        S.last_attack[best.unit] = { target = best.target, tick = tick }
        return best.id
    end
end

local function drone_move(api, d, target, ex, ey, home, tick, enemies)
    if target and dist(d.x, d.y, target.x, target.y) <= 2.2 then
        return nil
    end
    if tick - (S.drone_hold[d.id] or -1000) < 18 then return nil end
    if tick - (S.last_order[d.id] or -1000) < 5 then return nil end

    local tx, ty
    if target then
        tx, ty = target.x, target.y
    elseif S.last_miner then
        tx, ty = S.last_miner.x, S.last_miner.y
    elseif home then
        tx, ty = home.x + ex * 40, home.y + ey * 40
    else
        return nil
    end

    -- A drone can outrun a tank but not survive a choke-point camp.  If a
    -- vehicle, defensive building, or close infantry is on top of it, step
    -- away for one order and try the miner again after the cooldown.
    local threat, threat_d
    for _, e in ipairs(enemies) do
        local t = up(e.type)
        if not MINER[t] then
            local dd = dist(d.x, d.y, e.x, e.y)
            if dd < 5 and (e.category == "vehicle" or e.category == "building"
                or (e.category == "infantry" and dd < 3))
                and (not threat_d or dd < threat_d) then
                threat, threat_d = e, dd
            end
        end
    end
    if threat then
        tx, ty = d.x + (d.x - threat.x) * 3, d.y + (d.y - threat.y) * 3
    else
        tx, ty = route(d.x, d.y, tx, ty)
    end

    local best, best_score, key
    for _, a in ipairs(api.actions("move")) do
        if a.unit == d.id and a.x and a.y then
            local gain = dist(d.x, d.y, tx, ty) - dist(a.x, a.y, tx, ty)
            local k = d.id .. "|" .. a.x .. "," .. a.y
            local score = gain * 5
            local visit = S.visited[k]
            if visit and tick - visit < 50 then score = score - 18 end
            for _, e in ipairs(enemies) do
                local t = up(e.type)
                if not MINER[t] then
                    local dd = dist(a.x, a.y, e.x, e.y)
                    if dd < 9 then
                        local weight = e.category == "vehicle" and 28
                            or e.category == "building" and 24 or 10
                        score = score - weight * (9 - dd)
                    end
                end
            end
            if not best_score or score > best_score then
                best, best_score, key = a, score, k
            end
        end
    end
    if best then
        S.visited[key] = tick
        S.last_order[d.id] = tick
        return best.id
    end
end

local function push_point(enemies, home, rally, ex, ey)
    local best, best_score
    for _, e in ipairs(enemies) do
        if e.category == "building" then
            local t = up(e.type)
            local score = 5
            if t == SOV.yard or t == SOV.factory then
                score = 35
            elseif ENEMY_REFINERY[t] then
                score = 28
            elseif t == SOV.barracks or t == SOV.power then
                score = 18
            end
            if home then
                score = score - dist(e.x, e.y, home.x, home.y) * 0.2
            end
            if not best_score or score > best_score then
                best, best_score = e, score
            end
        end
    end
    if best then return best.x, best.y end
    if rally then return rally.x + ex * 16, rally.y + ey * 16 end
    if home then return home.x + ex * 20, home.y + ey * 20 end
    return nil, nil
end

local function rhino_attack(api, rhinos, tick, home, threat)
    local by_id = {}
    for _, r in ipairs(rhinos) do by_id[r.id] = r end
    local best, best_score
    for _, a in ipairs(api.actions("attack")) do
        local r = a.unit and by_id[a.unit] or nil
        local e = r and action_target(api, a) or nil
        if r and e then
            local last = S.last_order[r.id] or -1000
            if tick - last >= 6 then
                local t = up(e.type)
                local score = 80 - dist(r.x, r.y, e.x, e.y) * 2
                if e.category == "vehicle" then score = score + 25 end
                if t == SOV.drone and threat then score = score + 70 end
                if e.category == "infantry" then score = score + 12 end
                if e.category == "building" then
                    if ENEMY_REFINERY[t] or t == SOV.factory or t == SOV.yard then
                        score = score + 20
                    else
                        score = score + 4
                    end
                end
                if MINER[t] then score = score - 20 end
                if home and threat and dist(e.x, e.y, home.x, home.y) < 24 then
                    score = score + 40
                end
                local hp = e.health or 100
                score = score + (100 - hp) * 0.25
                if not best_score or score > best_score then
                    best, best_score = a, score
                end
            end
        end
    end
    if best then
        S.last_order[best.unit] = tick
        return best.id
    end
end

local function rhino_move(api, rhinos, tx, ty, tick, committed)
    if not tx or not ty then return nil end
    local best, best_score, best_unit, key
    for _, a in ipairs(api.actions("attack_move")) do
        if a.unit and a.x and a.y then
            local r = nil
            for _, u in ipairs(rhinos) do
                if u.id == a.unit then r = u break end
            end
            if r and dist(r.x, r.y, tx, ty) > 4 then
                local last = S.last_order[r.id] or -1000
                if tick - last >= 24 then
                    local rtx, rty = route(r.x, r.y, tx, ty)
                    local gain = dist(r.x, r.y, rtx, rty)
                        - dist(a.x, a.y, rtx, rty)
                    local k = r.id .. "|" .. a.x .. "," .. a.y
                    local score = gain * 4 + (committed and 14 or 4)
                    local visit = S.visited[k]
                    if visit and tick - visit < 70 then score = score - 20 end
                    if not best_score or score > best_score then
                        best, best_score, best_unit, key = a, score, r.id, k
                    end
                end
            end
        end
    end
    if best then
        S.visited[key] = tick
        S.last_order[best_unit] = tick
        return best.id
    end
    for _, a in ipairs(api.actions("move")) do
        if a.unit and a.x and a.y then
            local r = nil
            for _, u in ipairs(rhinos) do
                if u.id == a.unit then r = u break end
            end
            if r and dist(r.x, r.y, tx, ty) > 4 then
                local last = S.last_order[r.id] or -1000
                if tick - last >= 24 then
                    local rtx, rty = route(r.x, r.y, tx, ty)
                    local gain = dist(r.x, r.y, rtx, rty)
                        - dist(a.x, a.y, rtx, rty)
                    local k = r.id .. "|" .. a.x .. "," .. a.y
                    local score = gain * 4
                    local visit = S.visited[k]
                    if visit and tick - visit < 70 then score = score - 20 end
                    if not best_score or score > best_score then
                        best, best_score, best_unit, key = a, score, r.id, k
                    end
                end
            end
        end
    end
    if best then
        S.visited[key] = tick
        S.last_order[best_unit] = tick
        return best.id
    end
end

local function guard_center(units, home)
    local harv
    for _, u in ipairs(units) do
        if up(u.type) == SOV.miner then
            if not harv or (home and d2(u.x, u.y, home.x, home.y)
                < d2(harv.x, harv.y, home.x, home.y)) then
                harv = u
            end
        end
    end
    if harv then return harv.x, harv.y end
    if home then return home.x, home.y end
    return nil, nil
end

local function infantry_attack(api, guards, tick, threat)
    local by_id = {}
    for _, g in ipairs(guards) do by_id[g.id] = g end
    local best, best_score
    for _, a in ipairs(api.actions("attack")) do
        local g = a.unit and by_id[a.unit] or nil
        local e = g and action_target(api, a) or nil
        if g and e and e.category == "infantry" then
            local last = S.last_order[g.id] or -1000
            if tick - last >= 8 then
                local t = up(e.type)
                local score = 70 - dist(g.x, g.y, e.x, e.y) * 2
                if t == SOV.drone or t == "DRON" then score = score + 60 end
                if threat then score = score + 10 end
                if not best_score or score > best_score then
                    best, best_score = a, score
                end
            end
        end
    end
    if best then
        S.last_order[best.unit] = tick
        return best.id
    end
end

local function infantry_move(api, g, tx, ty, tick, cooldown)
    if not tx or not ty then return nil end
    if dist(g.x, g.y, tx, ty) <= 3 then return nil end
    if tick - (S.last_order[g.id] or -1000) < cooldown then return nil end
    tx, ty = route(g.x, g.y, tx, ty)
    local best, best_score, key
    for _, a in ipairs(api.actions("move")) do
        if a.unit == g.id and a.x and a.y then
            local gain = dist(g.x, g.y, tx, ty) - dist(a.x, a.y, tx, ty)
            local k = g.id .. "|" .. a.x .. "," .. a.y
            local score = gain * 4
            local visit = S.visited[k]
            if visit and tick - visit < 80 then score = score - 18 end
            if not best_score or score > best_score then
                best, best_score, key = a, score, k
            end
        end
    end
    if best then
        S.visited[key] = tick
        S.last_order[g.id] = tick
        return best.id
    end
end

return function(api)
    local tick = api.tick()
    S.tick = tick
    remember_terrain(api, tick)
    local units = api.units() or {}
    local buildings = api.buildings() or {}
    local enemies = api.enemies() or {}
    local production = api.production() or {}
    local rally = api.rally()
    if rally then S.rally = rally end

    local own, counts = {}, {}
    local drones, rhinos, guards, dogs, harvesters = {}, {}, {}, {}, {}
    local yard, mcv, refinery
    for _, u in ipairs(units) do
        own[u.id] = u
        local t = up(u.type)
        counts[t] = (counts[t] or 0) + 1
        if t == SOV.mcv then mcv = u end
        if t == SOV.drone then drones[#drones + 1] = u end
        if t == SOV.tank then rhinos[#rhinos + 1] = u end
        if t == SOV.rifle then guards[#guards + 1] = u end
        if t == SOV.dog then dogs[#dogs + 1] = u end
        if t == SOV.miner then harvesters[#harvesters + 1] = u end
    end
    for _, b in ipairs(buildings) do
        own[b.id] = b
        local t = up(b.type)
        counts[t] = (counts[t] or 0) + 1
        if t == SOV.yard then yard = b end
        if t == SOV.refinery then refinery = b end
    end

    local home = yard or mcv or refinery
    if home then S.home = { x = home.x, y = home.y } end
    if not S.home and rally then S.home = { x = rally.x, y = rally.y } end
    local H = S.home
    local ex, ey = 0, -1
    if H and S.rally then
        ex, ey = dir_to(H.x, H.y, S.rally.x, S.rally.y)
    end

    local enemy_by_id = {}
    local miners, enemy_refineries = {}, {}
    local infantry = 0
    for _, e in ipairs(enemies) do
        enemy_by_id[e.id] = e
        local t = up(e.type)
        if MINER[t] then
            miners[#miners + 1] = e
            S.seen_miner[e.id] = { x = e.x, y = e.y, tick = tick }
        end
        if ENEMY_REFINERY[t] then enemy_refineries[#enemy_refineries + 1] = e end
        if e.category == "infantry" then infantry = infantry + 1 end
        if COUNTER_TYPE[t] or t == "NADEPT" or t == "GADEPT" or t == "YADEPT" then
            S.counter = true
        end
    end
    if infantry >= 2 then S.counter = true end
    if #miners > 0 then
        local m = miners[1]
        S.last_miner = { x = m.x, y = m.y, tick = tick }
    end

    -- Threat near home or near our harvesters.  Miners themselves are not a
    -- threat; enemy drones and combat vehicles are.
    local threat_count = 0
    local emergency = false
    for _, e in ipairs(enemies) do
        local t = up(e.type)
        if not MINER[t] then
            local near_home = H and dist(e.x, e.y, H.x, H.y) < 26
            local near_miner = false
            for _, h in ipairs(harvesters) do
                if dist(e.x, e.y, h.x, h.y) < 12 then near_miner = true break end
            end
            if near_home or near_miner then
                threat_count = threat_count + 1
                if e.category == "vehicle" or t == SOV.drone then emergency = true end
            end
        end
    end
    if threat_count >= 2 then emergency = true end
    S.threat = threat_count > 0
    S.emergency = emergency and #rhinos + #guards > 0

    local ready_build = pending_building(production, false)
    local pending = collect_pending(production)

    -- 1) Deploy the MCV before anything else.  Do not keep re-issuing deploy
    --    while the deployment animation is still running.
    local deploy_actions = api.actions("deploy")
    if #deploy_actions > 0 then S.saw_deploy = true end
    if #buildings == 0 and tick >= S.last_macro
        and (not S.deploy_tick or tick - S.deploy_tick >= 40) then
        for _, a in ipairs(deploy_actions) do
            local u = a.unit and own[a.unit] or nil
            if not u or not u.type
                or string.find(up(u.type), "MCV", 1, true) then
                S.deploy_tick = tick
                return macro(a, tick)
            end
        end
    end

    -- No deployment footprint here (e.g. a tight VERA spawn): nudge the MCV
    -- one candidate cell.  Never do this after the engine has offered deploy,
    -- because a move order would cancel the in-progress deployment.
    if #buildings == 0 and mcv and not S.saw_deploy and tick >= S.last_macro then
        local best, best_score, key
        for _, a in ipairs(api.actions("move")) do
            if a.unit == mcv.id and a.x and a.y then
                local k = a.x .. "," .. a.y
                local score = -d2(mcv.x, mcv.y, a.x, a.y)
                    - 80 * (S.nudge[k] or 0)
                if not best_score or score > best_score then
                    best, best_score, key = a, score, k
                end
            end
        end
        if best then
            S.nudge[key] = (S.nudge[key] or 0) + 1
            return macro(best, tick)
        end
    end

    -- 2) Place a finished building before starting another one.
    local places = api.actions("place")
    if #places > 0 and tick >= S.last_macro then
        return macro(choose_place(api, places, H, S.rally, tick), tick)
    end

    -- 3) Repair a badly damaged critical building when the offer exists.
    if tick >= S.last_macro and S.home then
        local econ = api.economy()
        local cash = econ and (tonumber(econ.credits) or 0) or 0
        if cash >= 300 then
            for _, b in ipairs(buildings) do
                if CRITICAL_BUILDING[up(b.type)] and (b.health or 100) < 55 then
                    for _, a in ipairs(api.actions("repair")) do
                        if a.unit == b.id then return macro(a, tick) end
                    end
                end
            end
        end
    end

    -- 4) Emergency defence: shoot before spending the next build tick.
    if S.emergency then
        local a = rhino_attack(api, rhinos, tick, H, true)
            or infantry_attack(api, guards, tick, true)
        if a then return a end
    end

    -- 5) Production.
    if tick >= S.last_macro then
        local a = choose_build(api, counts, pending, ready_build, tick)
        if a then return macro(a, tick) end
    end

    -- 6) Drone harassment: first drone takes the best miner, second takes a
    --    different one when possible.  Explicit attacks are miner-only.
    for id, t in pairs(S.drone_claim) do
        if tick - t > 120 or not enemy_by_id[id] then S.drone_claim[id] = nil end
    end
    if #drones > 0 then
        sort_drones(drones)
        local a = drone_attack(api, drones, tick)
        if a then return a end
        local targets = choose_drone_targets(drones, miners, enemy_refineries, tick)
        for i, d in ipairs(drones) do
            local m = targets[d.id]
            -- The first drone leads; the second trails it until the lead has
            -- crossed the centre, so one choke-point fight does not eat both.
            if i > 1 and drones[1] and H then
                local lead = drones[1]
                if dist(lead.x, lead.y, H.x, H.y) < 30
                    and dist(d.x, d.y, lead.x, lead.y) < 6 then
                    m = { x = lead.x - ex * 7, y = lead.y - ey * 7 }
                end
            end
            local id = drone_move(api, d, m, ex, ey, H, tick, enemies)
            if id then return id end
        end
    end

    -- 7) Rhino combat and movement.
    if #rhinos > 0 then
        local a = rhino_attack(api, rhinos, tick, H, S.threat)
        if a then return a end
        if S.counter and #rhinos >= 4 then S.committed = true end
        if #rhinos >= 8 then S.committed = true end
        if tick > 1500 and #rhinos >= 4 then S.committed = true end
        local tx, ty
        if S.threat and H then
            local best, bd
            for _, e in ipairs(enemies) do
                if not MINER[up(e.type)] then
                    local d = d2(e.x, e.y, H.x, H.y)
                    if not bd or d < bd then best, bd = e, d end
                end
            end
            if best then tx, ty = best.x, best.y end
        end
        if not tx then
            if S.committed then
                tx, ty = push_point(enemies, H, S.rally, ex, ey)
            elseif H then
                tx, ty = H.x + ex * 9, H.y + ey * 9
            end
        end
        local id = rhino_move(api, rhinos, tx, ty, tick, S.committed)
        if id then return id end
    end

    -- 8) Dogs scout toward the enemy side; they only explicitly attack
    --    infantry, never miners.
    if #dogs > 0 then
        for _, d in ipairs(dogs) do
            if not S.dog_sent[d.id] then
                if H and dist(d.x, d.y, H.x, H.y) > 18 then
                    S.dog_sent[d.id] = true
                else
                    local tx, ty = push_point(enemies, H, S.rally, ex, ey)
                    local id = infantry_move(api, d, tx, ty, tick, 30)
                    if id then return id end
                end
            end
        end
        local a = infantry_attack(api, dogs, tick, S.threat)
        if a then return a end
    end

    -- 9) Conscripts guard the mining cluster.
    if #guards > 0 then
        local a = infantry_attack(api, guards, tick, S.threat)
        if a then return a end
        local gx, gy = guard_center(harvesters, H)
        for _, g in ipairs(guards) do
            local id = infantry_move(api, g, gx, gy, tick, 80)
            if id then return id end
        end
    end

    -- 10) Keep a harvester working when the engine offers the action.
    for _, a in ipairs(api.actions("harvest")) do
        local last = S.last_order[a.unit or "?"] or -100000
        if tick - last >= 60 then
            S.last_order[a.unit or "?"] = tick
            return a.id
        end
    end

    return "wait"
end
