-- sealife: naval turtle & sea-escape bot.
-- Builds a shipyard early whenever water is available, masses warships
-- (DEST/SUB/AEGIS/HYD/DRED/LCRF), parks naval lifeboats at sea, and raids
-- shorelines while defending land with basic armor/infantry.

local FACTION = {
    allied = {
        build = { "GAPOWR", "GAPILE", "GAREFN", "GAYARD", "GAWEAP", "GAPOWR", "GAAIRC" },
        navy = { "LCRF", "DEST", "AEGIS", "CARRIER" },
        land = { "ENGINEER", "GGI", "MTNK", "E1" },
        cap = { DEST = 6, AEGIS = 3, LCRF = 2, CARRIER = 2, ENGINEER = 1, GGI = 4, MTNK = 4, E1 = 6 },
    },
    soviet = {
        build = { "NAPOWR", "NAHAND", "NAREFN", "NAYARD", "NAWEAP", "NAPOWR", "NARADR" },
        navy = { "SAPC", "SUB", "HYD", "DRED" },
        land = { "SENGINEER", "FLAKT", "HTNK", "E2" },
        cap = { SUB = 6, HYD = 3, SAPC = 2, DRED = 2, SENGINEER = 1, FLAKT = 4, HTNK = 4, E2 = 8 },
    },
    yuri = {
        build = { "YAPOWR", "YABRCK", "YAREFN", "YAYARD", "YAWEAP", "YAPOWR", "NAPSIS" },
        navy = { "YHVR", "BSUB" },
        land = { "YENGINEER", "YTNK", "LTNK", "INIT" },
        cap = { BSUB = 6, YHVR = 2, YENGINEER = 1, YTNK = 4, LTNK = 4, INIT = 6 },
    },
}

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
        if yard then sc = sc - math.abs(dist(ax, ay, yard.x, yard.y) - 6.0) * 1.2 end
        if not best_sc or sc > best_sc then best, best_sc = a, sc end
    end
    return best or places[1]
end

local orders, visits, macro_after = {}, {}, 0
local deploy_until, deploy_visits = 0, {}
local blocked_build, ready_since = {}, {}
local escape_board = {}
local ferries = {LCRF=true,SAPC=true,YHVR=true}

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
    if #place > 0 and tick >= macro_after then
        return macro(pick_place(place, buildings))
    end

    -- Preserve a loaded lifeboat at witnessed sea cells. A dying land base
    -- takes precedence over capture/production and ordinary rally movement.
    local endangered=#buildings<=2 and #enemies>0
    for _,b in ipairs(buildings) do
        if (upper(b.type)=="GACNST" or upper(b.type)=="NACNST" or upper(b.type)=="YACNST")
            and (b.health or 100)<=30 then endangered=true end
    end
    if endangered then
        local loaded,pending={},{}
        for id,trip in pairs(escape_board) do
            if not api.unit(trip.car) or tick-trip.tick>100 then escape_board[id]=nil
            elseif not api.unit(id) then loaded[trip.car]=true
            else pending[trip.car]=true end
        end
        for _,a in ipairs(api.actions('unload')) do loaded[a.unit]=true end
        for _,a in ipairs(api.actions('board')) do
            local car=a.target and api.unit(a.target)
            if car and ferries[upper(car.type)] and not loaded[car.id] and not escape_board[a.unit] then
                escape_board[a.unit]={car=car.id,tick=tick}
                return a.id
            end
        end
        local water={}
        for _,p in ipairs(api.terrain()) do if p.kind==2 then water[p.x..','..p.y]=true end end
        local best,score
        for _,a in ipairs(api.actions('move')) do
            local u=a.unit and api.unit(a.unit)
            if u and ferries[upper(u.type)] and not pending[u.id] and water[a.x..','..a.y] then
                local clearance=1000
                for _,e in ipairs(enemies) do clearance=math.min(clearance,dist(a.x,a.y,e.x,e.y)) end
                local v=clearance-(visits[a.unit..'|'..a.x..','..a.y] or 0)*2
                if not score or v>score then best,score=a,v end
            end
        end
        if best and tick-(orders[best.unit] or -100)>=8 then
            local key=best.unit..'|'..best.x..','..best.y
            visits[key]=(visits[key] or 0)+1; orders[best.unit]=tick
            return best.id
        end
    end
    for _, a in ipairs(api.actions("capture")) do
        if not escape_board[a.unit] and tick - (orders[a.unit or "?"] or -100) >= 24 then
            orders[a.unit or "?"] = tick
            return a.id
        end
    end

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
        local want_counts = {}
        for _, want in ipairs(prof.build) do
            want_counts[want] = (want_counts[want] or 0) + 1
            if (owned[want] or 0) + (inflight_type[want] or 0) < want_counts[want] then
                for _, a in ipairs(produces) do
                    if upper(a.type) == want and api.frame()>=(blocked_build[want] or 0) then return macro(a) end
                end
            end
        end
    end

    if tick >= macro_after and (eco == nil or (eco.credits or 0) >= 120) then
        -- Naval fleet priority, then land guard.
        for _, list in ipairs({ prof.navy, prof.land }) do
            for _, want in ipairs(list) do
                for _, a in ipairs(produces) do
                    if upper(a.category) ~= "BUILDING" and upper(a.type) == want then
                        if (inflight_cat[upper(a.category)] or 0) == 0 and (owned[want] or 0) + (inflight_type[want] or 0) < (prof.cap[want] or 4) then
                            return macro(a)
                        end
                    end
                end
            end
        end
    end

    if #enemies > 0 then
        local best_a, best_d
        for _, a in ipairs(api.actions("attack")) do
            if tick - (orders[a.unit or "?"] or -100) >= 8 then
                local src = a.unit and api.unit(a.unit) or nil
                local e = type(a.target) == "string" and api.enemy(a.target) or nil
                if src and e then
                    local d = dist2(src.x, src.y, e.x, e.y)
                    if not best_d or d < best_d then best_a, best_d = a, d end
                end
            end
        end
        if best_a then orders[best_a.unit or "?"] = tick; return best_a.id end
    end

    for _, a in ipairs(api.actions("harvest")) do
        if tick - (orders[a.unit or "?"] or -100) >= 12 then
            orders[a.unit or "?"] = tick
            return a.id
        end
    end

    -- Move ships toward shoreline enemies or spread out at sea; land units defend/push.
    local gx, gy = rally and rally.x or nil, rally and rally.y or nil
    if #enemies > 0 and #units > 0 then
        local u0 = units[1]
        local bd = math.huge
        for _, e in ipairs(enemies) do
            local d = dist2(u0.x, u0.y, e.x, e.y)
            if d < bd then bd, gx, gy = d, e.x, e.y end
        end
    end
    if gx == nil then return nil end

    local best_id, best_v, best_u, best_k = nil, -math.huge, nil, nil
    for _, a in ipairs(api.actions()) do
        if (a.kind == "attack_move" or a.kind == "move") and a.unit and a.x and a.y then
            local src = api.unit(a.unit)
            if src and not escape_board[src.id] and not (endangered and ferries[upper(src.type)])
                and upper(src.type) ~= "CMIN" and upper(src.type) ~= "HARV" and upper(src.type) ~= "SMIN" then
                local st = upper(src.type)
                local is_ferry = st == "LCRF" or st == "SAPC" or st == "YHVR"
                local key = a.unit .. "|" .. a.x .. "," .. a.y
                local last = orders[a.unit] or -100
                local prog = dist2(src.x, src.y, gx, gy) - dist2(a.x, a.y, gx, gy)
                -- Ferries kite away from enemy if land base is dying (lifeboat survival!)
                if is_ferry and #buildings <= 2 then prog = -prog end
                local v = prog + (a.kind == "attack_move" and 16 or 0)
                    - (visits[key] or 0) * 14 - math.max(0, 8 - (tick - last)) * 28
                if v > best_v then best_id, best_v, best_u, best_k = a.id, v, a.unit, key end
            end
        end
    end
    if not best_id then return nil end
    visits[best_k] = (visits[best_k] or 0) + 1
    orders[best_u] = tick
    return best_id
end
