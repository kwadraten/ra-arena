-- demotruck: Libya Demolition Truck (DTRUCK) terror bot (with Soviet fallback).
-- Rushes Radar + War Factory, spams DTRUCKs + Terror Drones + Rhinos, and
-- drives DTRUCKs straight into enemy ConYards, War Factories, and tank blobs!

local BUILD_ORDER = { "NAPOWR", "NAHAND", "NAREFN", "NAWEAP", "NARADR", "NAPOWR", "NADEPT" }
local TRAIN_ORDER = { "SENGINEER", "DTRUCK", "DRON", "HTNK", "FLAKT", "E2" }
local TRAIN_CAP = { SENGINEER = 1, DTRUCK = 10, DRON = 1, HTNK = 1, FLAKT = 2, E2 = 2 }

local function upper(s) return s and string.upper(s) or "" end
local function dist2(ax, ay, bx, by) local dx, dy = ax - bx, ay - by; return dx * dx + dy * dy end
local function dist(ax, ay, bx, by) return math.sqrt(dist2(ax, ay, bx, by)) end

local function pick_place(places, buildings)
    local yard = buildings[1]
    for _, b in ipairs(buildings) do
        local t = upper(b.type)
        if t == "NACNST" or t == "GACNST" or t == "YACNST" then yard = b; break end
    end
    local best, best_sc
    for _, a in ipairs(places) do
        local ax, ay = (a.x or 0) + 1, (a.y or 0) + 1
        local min_d = 999
        for _, b in ipairs(buildings) do
            local d = dist(ax, ay, b.x, b.y)
            if d < min_d then min_d = d end
        end
        local sc = (min_d < 4.5) and (-(4.5 - min_d) * 28) or 0
        if yard then sc = sc - math.abs(dist(ax, ay, yard.x, yard.y) - 6.0) * 1.4 end
        if not best_sc or sc > best_sc then best, best_sc = a, sc end
    end
    return best or places[1]
end

local HIGH_VALUE = {
    GACNST = 90, NACNST = 90, YACNST = 90,
    GAWEAP = 85, NAWEAP = 85, YAWEAP = 85,
    GATECH = 80, NATECH = 80, YATECH = 80,
    GAREFN = 65, NAREFN = 65, YAREFN = 65,
    ATESLA = 70, TESLA = 70, GTGCAN = 75,
}

local orders, visits, macro_after = {}, {}, 0
local deploy_until, deploy_visits = 0, {}
local blocked_build, ready_since = {}, {}

return function(api)
    local tick = math.floor(api.frame() / 16)
    local units = api.units()
    local buildings = api.buildings()
    local enemies = api.enemies()
    local eco = api.economy()
    local rally = api.rally()
    local function macro(a) macro_after = tick + 3; return a.id end

    -- Deployment is asynchronous. Moving during its animation cancels it.
    -- If the spawn is blocked, explore nearby legal cells, never a map waypoint.
    if api.frame() < deploy_until then return nil end
    for _, a in ipairs(api.actions("deploy")) do
        local u = a.unit and api.unit(a.unit)
        local t = u and upper(u.type) or ""
        if t == "AMCV" or t == "SMCV" or t == "PCV" then
            deploy_until = api.frame() + 180
            return macro(a)
        end
    end
    if #buildings == 0 then
        local best, score
        for _, a in ipairs(api.actions("move")) do
            local u = a.unit and api.unit(a.unit)
            if u and (u.type == "AMCV" or u.type == "SMCV" or u.type == "PCV") then
                local key = a.x .. "," .. a.y
                local v = -dist(u.x,u.y,a.x,a.y) - (deploy_visits[key] or 0)*20
                if not score or v>score then best,score=a,v end
            end
        end
        if best then
            local key = best.x .. "," .. best.y
            deploy_visits[key]=(deploy_visits[key] or 0)+1
            deploy_until=api.frame()+96
            return best.id
        end
    end

    local place = api.actions("place")
    if #place > 0 and tick >= macro_after then return macro(pick_place(place, buildings)) end

    for _, a in ipairs(api.actions("capture")) do
        if tick - (orders[a.unit or "?"] or -100) >= 24 then
            orders[a.unit or "?"] = tick
            return a.id
        end
    end

    -- DTRUCKs prioritize high-value enemy core buildings & vehicle clusters!
    local owned, inflight_cat, inflight_type = {}, {}, {}
    local ready_bldg = false
    for _, u in ipairs(units) do if u.type then owned[upper(u.type)] = (owned[upper(u.type)] or 0) + 1 end end
    for _, b in ipairs(buildings) do if b.type then owned[upper(b.type)] = (owned[upper(b.type)] or 0) + 1 end end
    for _, p in ipairs(api.production()) do
        local c, t, st = upper(p.category), upper(p.type), upper(p.state)
        local rdy = st == "READY" or st == "COMPLETE" or st == "DONE"
        if rdy and (c == "" or c == "BUILDING") then ready_bldg = true end
        if not rdy then
            if c ~= "" then inflight_cat[c] = (inflight_cat[c] or 0) + 1 end
            if t ~= "" then inflight_type[t] = (inflight_type[t] or 0) + 1 end
        end
        if (tonumber(p.queued) or 0) > 0 and t ~= "" then
            inflight_type[t] = (inflight_type[t] or 0) + tonumber(p.queued)
        end
    end

    for _, row in ipairs(api.production()) do
        if upper(row.state)=="READY" and upper(row.category)=="BUILDING" and #place==0 then
            ready_since[row.type]=ready_since[row.type] or api.frame()
            if api.frame()-ready_since[row.type]>=240 then
                for _, a in ipairs(api.actions("cancel")) do
                    if a.type==row.type then
                        blocked_build[row.type]=api.frame()+1200
                        ready_since[row.type]=nil
                        return a.id
                    end
                end
            end
        end
    end
    local produces = api.actions("produce")
    if tick >= macro_after and not ready_bldg and (inflight_cat["BUILDING"] or 0) == 0 then
        if eco and (eco.powerOutput or 0) < (eco.powerDrain or 0) then
            for _, a in ipairs(produces) do if upper(a.type) == "NAPOWR" then return macro(a) end end
        end
        local want_counts = {}
        for _, want in ipairs(BUILD_ORDER) do
            want_counts[want] = (want_counts[want] or 0) + 1
            if (owned[want] or 0) + (inflight_type[want] or 0) < want_counts[want] then
                for _, a in ipairs(produces) do if upper(a.type) == want and api.frame()>=(blocked_build[want] or 0) then return macro(a) end end
            end
        end
    end

    if tick >= macro_after and (eco == nil or (eco.credits or 0) >= 150) then
        for _, want in ipairs(TRAIN_ORDER) do
            for _, a in ipairs(produces) do
                if upper(a.category) ~= "BUILDING" and upper(a.type) == want then
                    if (inflight_cat[upper(a.category)] or 0) == 0 and (owned[want] or 0) + (inflight_type[want] or 0) < (TRAIN_CAP[want] or 6) then
                        return macro(a)
                    end
                end
            end
        end
    end

    if #enemies > 0 then
        local best_a, best_sc
        for _, a in ipairs(api.actions("attack")) do
            if tick - (orders[a.unit or "?"] or -100) >= 8 then
                local src = a.unit and api.unit(a.unit) or nil
                local e = type(a.target) == "string" and api.enemy(a.target) or nil
                if src and e then
                    local st = upper(src.type)
                    local d = dist(src.x, src.y, e.x, e.y)
                    local sc = (HIGH_VALUE[upper(e.type)] or 25) - d * 1.2
                    if st == "DTRUCK" then
                        sc = sc + 40
                        if e.category == "building" and HIGH_VALUE[upper(e.type)] then sc = sc + 35 end
                    end
                    if not best_sc or sc > best_sc then best_a, best_sc = a, sc end
                end
            end
        end
        if best_a then orders[best_a.unit or "?"] = tick; return best_a.id end
    end

    for _, a in ipairs(api.actions("harvest")) do
        if tick - (orders[a.unit or "?"] or -100) >= 12 then orders[a.unit or "?"] = tick; return a.id end
    end

    -- Pick highest-value enemy core building as target for DTRUCKs and escorts.
    local gx, gy = rally and rally.x or nil, rally and rally.y or nil
    if #enemies > 0 then
        local best_v
        for _, e in ipairs(enemies) do
            local v = HIGH_VALUE[upper(e.type)] or 10
            if not best_v or v > best_v then best_v, gx, gy = v, e.x, e.y end
        end
    end
    if gx == nil then return nil end

    local best_id, best_v, best_u, best_k = nil, -math.huge, nil, nil
    for _, a in ipairs(api.actions()) do
        if (a.kind == "attack_move" or a.kind == "move") and a.unit and a.x and a.y then
            local src = api.unit(a.unit)
            if src and upper(src.type) ~= "CMIN" and upper(src.type) ~= "HARV" and upper(src.type) ~= "SMIN" then
                local st = upper(src.type)
                local key = a.unit .. "|" .. a.x .. "," .. a.y
                local last = orders[a.unit] or -100
                local prog = dist2(src.x, src.y, gx, gy) - dist2(a.x, a.y, gx, gy)
                local bonus = (st == "DTRUCK" and a.kind == "move") and 24 or (a.kind == "attack_move" and 18 or 0)
                local v = prog + bonus - (visits[key] or 0) * 12 - math.max(0, 6 - (tick - last)) * 28
                if v > best_v then best_id, best_v, best_u, best_k = a.id, v, a.unit, key end
            end
        end
    end
    if not best_id then return nil end
    visits[best_k] = (visits[best_k] or 0) + 1
    orders[best_u] = tick
    return best_id
end
