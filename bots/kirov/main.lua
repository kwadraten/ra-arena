-- kirov: Soviet Kirov Airship (ZEP) rush & turtle bot.
-- Fortifies home with Sentry/Tesla/Flak, rushes Battle Lab (NATECH), and
-- streams Kirov Airships (ZEP) onto enemy ConYards and War Factories!

local BUILD_ORDER = { "NAPOWR", "NAHAND", "NAREFN", "NAWEAP", "NARADR", "NAPOWR", "NATECH", "NAPOWR" }
local DEFENSES = { "NALASR", "TESLA", "NAFLAK" }
local DEF_CAP = { NALASR = 1, TESLA = 2, NAFLAK = 1 }
local TRAIN_ORDER = { "SENGINEER", "ZEP", "HTK", "HTNK", "FLAKT", "E2" }
local TRAIN_CAP = { SENGINEER = 1, ZEP = 10, HTK = 1, HTNK = 0, FLAKT = 2, E2 = 2 }

local TARGET_VALUE = {
    GACNST = 95, NACNST = 95, YACNST = 95,
    GAWEAP = 90, NAWEAP = 90, YAWEAP = 90,
    GATECH = 85, NATECH = 85, YATECH = 85,
    GAREFN = 70, NAREFN = 70, YAREFN = 70,
    NASAM = 65, NAFLAK = 65, YAGGUN = 65,
}

local function upper(s) return s and string.upper(s) or "" end
local function dist2(ax, ay, bx, by) local dx, dy = ax - bx, ay - by; return dx * dx + dy * dy end
local function dist(ax, ay, bx, by) return math.sqrt(dist2(ax, ay, bx, by)) end

local function pick_place(places, buildings, rally)
    local yard = buildings[1]
    for _, b in ipairs(buildings) do
        if upper(b.type) == "NACNST" then yard = b; break end
    end
    local best, best_sc
    for _, a in ipairs(places) do
        local ax, ay = (a.x or 0) + 1, (a.y or 0) + 1
        local min_d = 999
        for _, b in ipairs(buildings) do
            local d = dist(ax, ay, b.x, b.y)
            if d < min_d then min_d = d end
        end
        local sc = (min_d < 4.2) and (-(4.2 - min_d) * 26) or 0
        local t = upper(a.type)
        if (t == "NALASR" or t == "TESLA" or t == "NAFLAK") and rally then
            sc = sc - dist(ax, ay, rally.x, rally.y) * 1.1
        elseif yard then
            sc = sc - math.abs(dist(ax, ay, yard.x, yard.y) - 5.5) * 1.3
        end
        if not best_sc or sc > best_sc then best, best_sc = a, sc end
    end
    return best or places[1]
end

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
    if #place > 0 and tick >= macro_after then return macro(pick_place(place, buildings, rally)) end

    for _, a in ipairs(api.actions("capture")) do
        if tick - (orders[a.unit or "?"] or -100) >= 24 then orders[a.unit or "?"] = tick; return a.id end
    end

    local owned, inflight_cat, inflight_type = {}, {}, {}
    local ready_bldg, ready_def = false, false
    for _, u in ipairs(units) do if u.type then owned[upper(u.type)] = (owned[upper(u.type)] or 0) + 1 end end
    for _, b in ipairs(buildings) do if b.type then owned[upper(b.type)] = (owned[upper(b.type)] or 0) + 1 end end
    for _, p in ipairs(api.production()) do
        local c, t, st = upper(p.category), upper(p.type), upper(p.state)
        local rdy = st == "READY" or st == "COMPLETE" or st == "DONE"
        if rdy and c == "BUILDING" then ready_bldg = true end
        if rdy and c == "DEFENSE" then ready_def = true end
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
        if eco and ((eco.powerOutput or 0) - (eco.powerDrain or 0)) < 75 then
            for _, a in ipairs(produces) do if upper(a.type) == "NAPOWR" then return macro(a) end end
        end
        local want_counts = {}
        for _, want in ipairs(BUILD_ORDER) do
            want_counts[want] = (want_counts[want] or 0) + 1
            if (owned[want] or 0) + (inflight_type[want] or 0) < want_counts[want] then
                for _, a in ipairs(produces) do if upper(a.type) == want and (want ~= "TESLA" or (owned.ZEP or 0)>0) then return macro(a) end end
            end
        end
    end

    if tick >= macro_after and not ready_def and (inflight_cat["DEFENSE"] or 0) == 0
        and (eco == nil or (eco.credits or 0) >= 600) then
        for _, want in ipairs(DEFENSES) do
            if (owned[want] or 0) + (inflight_type[want] or 0) < (DEF_CAP[want] or 2) then
                for _, a in ipairs(produces) do if upper(a.type) == want and (want ~= "TESLA" or (owned.ZEP or 0)>0) then return macro(a) end end
            end
        end
    end

    if tick >= macro_after and (eco == nil or (eco.credits or 0) >= 200) then
        -- Prioritize ZEP once Battle Lab is up!
        local has_tech = (owned["NATECH"] or 0) > 0
        for _, want in ipairs(TRAIN_ORDER) do
            if not (has_tech and (want == "HTNK" or want == "E2") and (eco and (eco.credits or 0) < 2200)) then
                for _, a in ipairs(produces) do
                    local c = upper(a.category)
                    if c ~= "BUILDING" and c ~= "DEFENSE" and upper(a.type) == want then
                        if (inflight_cat[upper(a.category)] or 0) == 0 and (owned[want] or 0) + (inflight_type[want] or 0) < (TRAIN_CAP[want] or 4) then
                            return macro(a)
                        end
                    end
                end
            end
        end
    end

    if #enemies > 0 then
        local best_a, best_sc
        for _, a in ipairs(api.actions("attack")) do
            local src = a.unit and api.unit(a.unit) or nil
            local st = src and upper(src.type) or ""
            local cd = st == "ZEP" and 20 or 8
            if tick - (orders[a.unit or "?"] or -100) >= cd then
                local e = type(a.target) == "string" and api.enemy(a.target) or nil
                if src and e then
                    local d = dist(src.x, src.y, e.x, e.y)
                    local sc = (TARGET_VALUE[upper(e.type)] or 20) - d * (st == "ZEP" and 0.45 or 1.4) + (st == "ZEP" and 35 or 0)
                    if not best_sc or sc > best_sc then best_a, best_sc = a, sc end
                end
            end
        end
        if best_a then orders[best_a.unit or "?"] = tick; return best_a.id end
    end

    for _, a in ipairs(api.actions("harvest")) do
        if tick - (orders[a.unit or "?"] or -100) >= 12 then orders[a.unit or "?"] = tick; return a.id end
    end

    local gx, gy = rally and rally.x or nil, rally and rally.y or nil
    if #enemies > 0 then
        local best_v
        for _, e in ipairs(enemies) do
            local v = TARGET_VALUE[upper(e.type)] or 10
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
                local bonus = (st == "ZEP" and 28 or (a.kind == "attack_move" and 18 or 0))
                local v = prog + bonus - (visits[key] or 0) * 12 - math.max(0, 10 - (tick - last)) * 28
                if v > best_v then best_id, best_v, best_u, best_k = a.id, v, a.unit, key end
            end
        end
    end
    if not best_id then return nil end
    visits[best_k] = (visits[best_k] or 0) + 1
    orders[best_u] = tick
    return best_id
end
