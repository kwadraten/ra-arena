-- engirush: professional multi-vector building-capture bot.
-- Delivers Engineers via Nighthawk Helicopter (SHAD), IFV (FV), Flak Track
-- (HTK), Amphibious Hovercraft (LCRF/SAPC/YHVR), and on-foot raids to steal
-- enemy ConYards, War Factories, Battle Labs, and Refineries!

local FACTION = {
    allied = {
        build = { "GAPOWR", "GAPILE", "GAREFN", "GAWEAP", "GAAIRC", "GAYARD" },
        eng = "ENGINEER",
        transports = { "SHAD", "FV", "LCRF" },
        escort = { "ADOG", "E1", "MTNK" },
        cap = { ENGINEER = 4, SHAD = 2, FV = 2, LCRF = 1, ADOG = 2, E1 = 4, MTNK = 3 },
    },
    soviet = {
        build = { "NAPOWR", "NAHAND", "NAREFN", "NAWEAP", "NARADR", "NAYARD" },
        eng = "SENGINEER",
        transports = { "HTK", "SAPC" },
        escort = { "DOG", "E2", "HTNK" },
        cap = { SENGINEER = 4, HTK = 3, SAPC = 1, DOG = 2, E2 = 4, HTNK = 3 },
    },
    yuri = {
        build = { "YAPOWR", "YABRCK", "YAREFN", "YAWEAP", "NAPSIS", "YAYARD" },
        eng = "YENGINEER",
        transports = { "YHVR" },
        escort = { "BRUTE", "INIT", "LTNK" },
        cap = { YENGINEER = 4, YHVR = 2, BRUTE = 2, INIT = 4, LTNK = 3 },
    },
}

local PRIZE = {
    GACNST = 100, NACNST = 100, YACNST = 100,
    GAWEAP = 90,  NAWEAP = 90,  YAWEAP = 90,
    GATECH = 85,  NATECH = 85,  YATECH = 85,
    GAREFN = 75,  NAREFN = 75,  YAREFN = 75,
    GAPILE = 65,  NAHAND = 65,  YABRCK = 65,
    GAAIRC = 60,  NARADR = 60,  NAPSIS = 60,
    CAOILD = 55,
}

local TRANS_SET = { SHAD = true, FV = true, HTK = true, LCRF = true, SAPC = true, YHVR = true }
local ENG_SET = { ENGINEER = true, SENGINEER = true, YENGINEER = true }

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

local function pick_place(places, buildings)
    local yard = buildings[1]
    for _, b in ipairs(buildings) do
        local t = upper(b.type)
        if t == "GACNST" or t == "NACNST" or t == "YACNST" then yard = b; break end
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
        if yard then sc = sc - math.abs(dist(ax, ay, yard.x, yard.y) - 6.0) * 1.3 end
        if not best_sc or sc > best_sc then best, best_sc = a, sc end
    end
    return best or places[1]
end

local orders, visits, macro_after = {}, {}, 0
local deploy_until, deploy_visits = 0, {}
local blocked_build, ready_since = {}, {}
local boarding = {}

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

    -- Identify highest-value enemy building prize for transport delivery.
    local prize_e, prize_sc
    for _, e in ipairs(enemies) do
        if e.category == "building" then
            local sc = PRIZE[upper(e.type)] or 30
            if not prize_sc or sc > prize_sc then prize_e, prize_sc = e, sc end
        end
    end

    -- 2) Unload loaded transport right beside the target enemy building!
    local loaded_trans = {}
    for id, trip in pairs(boarding) do
        if not api.unit(trip.car) or tick-trip.tick>160 then boarding[id]=nil
        elseif not api.unit(id) then loaded_trans[trip.car]=true end
    end
    for _, a in ipairs(api.actions("unload")) do
        loaded_trans[a.unit] = a
        local u = a.unit and api.unit(a.unit) or nil
        if u and prize_e and dist(u.x, u.y, prize_e.x, prize_e.y) <= 5.5 then
            if tick - (orders[u.id] or -100) >= 10 then
                orders[u.id] = tick
                for id, trip in pairs(boarding) do if trip.car==u.id then boarding[id]=nil end end
                return a.id
            end
        end
    end

    -- 3) Board waiting engineers into empty transports (SHAD / FV / HTK / LCRF / SAPC / YHVR)!
    for _, a in ipairs(api.actions("board")) do
        local u = a.unit and api.unit(a.unit) or nil
        local t = a.target and api.unit(a.target) or nil
        if u and t and ENG_SET[upper(u.type)] and TRANS_SET[upper(t.type)] and not loaded_trans[t.id] then
            if not boarding[u.id] and dist(u.x,u.y,t.x,t.y)<=12 then
                boarding[u.id]={car=t.id,tick=tick}
                orders[u.id] = tick
                return a.id
            end
        end
    end

    -- 1) Immediate capture whenever an engineer has a legal capture offer!
    local best_cap, best_cap_sc
    for _, a in ipairs(api.actions("capture")) do
        if not boarding[a.unit] and tick - (orders[a.unit or "?"] or -100) >= 16 then
            local src = a.unit and api.unit(a.unit) or nil
            local e = type(a.target) == "string" and api.enemy(a.target) or nil
            local d = (src and e) and dist(src.x, src.y, e.x, e.y) or 15
            local sc = (e and PRIZE[upper(e.type)] or 45) - d * 1.5
            if not best_cap_sc or sc > best_cap_sc then best_cap, best_cap_sc = a, sc end
        end
    end
    if best_cap then orders[best_cap.unit or "?"] = tick; return best_cap.id end

    local prof = FACTION[detect_faction(buildings, units)]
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
            local pt = prof.build[1]
            for _, a in ipairs(produces) do if upper(a.type) == pt then return macro(a) end end
        end
        for _, want in ipairs(prof.build) do
            if (owned[want] or 0) + (inflight_type[want] or 0) == 0 then
                for _, a in ipairs(produces) do if upper(a.type) == want and api.frame()>=(blocked_build[want] or 0) then return macro(a) end end
            end
        end
    end

    if tick >= macro_after and (eco == nil or (eco.credits or 0) >= 150) then
        -- Always keep engineers + transports stocked!
        local want_list = { prof.eng }
        for _, t in ipairs(prof.transports) do want_list[#want_list + 1] = t end
        for _, t in ipairs(prof.escort) do want_list[#want_list + 1] = t end
        for _, want in ipairs(want_list) do
            for _, a in ipairs(produces) do
                if upper(a.category) ~= "BUILDING" and upper(a.type) == want then
                    if (inflight_cat[upper(a.category)] or 0) == 0 and (owned[want] or 0) + (inflight_type[want] or 0) < (prof.cap[want] or 3) then
                        return macro(a)
                    end
                end
            end
        end
    end

    -- 4) Escorts attack visible enemies.
    if #enemies > 0 then
        for _, a in ipairs(api.actions("attack")) do
            local src = a.unit and api.unit(a.unit) or nil
            if src and not TRANS_SET[upper(src.type)] and tick - (orders[src.id] or -100) >= 10 then
                orders[src.id] = tick
                return a.id
            end
        end
    end

    for _, a in ipairs(api.actions("harvest")) do
        if tick - (orders[a.unit or "?"] or -100) >= 12 then orders[a.unit or "?"] = tick; return a.id end
    end

    -- 5) Fly/drive loaded transports directly to the enemy ConYard/War Factory!
    local gx = prize_e and prize_e.x or (rally and rally.x)
    local gy = prize_e and prize_e.y or (rally and rally.y)
    if not gx then return nil end

    local best_id, best_v, best_u, best_k = nil, -math.huge, nil, nil
    for _, a in ipairs(api.actions()) do
        if (a.kind == "move" or a.kind == "attack_move") and a.unit and a.x and a.y then
            local src = api.unit(a.unit)
            if src and upper(src.type) ~= "CMIN" and upper(src.type) ~= "HARV" and upper(src.type) ~= "SMIN" then
                local st = upper(src.type)
                local is_loaded = loaded_trans[src.id] ~= nil
                local is_eng = ENG_SET[st]
                local key = a.unit .. "|" .. a.x .. "," .. a.y
                local last = orders[a.unit] or -100
                local prog = dist2(src.x, src.y, gx, gy) - dist2(a.x, a.y, gx, gy)
                local prio = is_loaded and 40 or (is_eng and 20 or (a.kind == "attack_move" and 14 or 0))
                if not boarding[src.id] and not (TRANS_SET[st] and not is_loaded) then
                    local v = prog + prio - (visits[key] or 0) * 12 - math.max(0, 6 - (tick - last)) * 28
                    if v > best_v then best_id, best_v, best_u, best_k = a.id, v, a.unit, key end
                end
            end
        end
    end
    if not best_id then return nil end
    visits[best_k] = (visits[best_k] or 0) + 1
    orders[best_u] = tick
    return best_id
end
