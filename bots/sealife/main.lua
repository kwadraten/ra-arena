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

local shipyards = { GAYARD = true, NAYARD = true, YAYARD = true }
local naval_units = {
    LCRF = true, SAPC = true, YHVR = true,
    DEST = true, AEGIS = true, CARRIER = true,
    SUB = true, HYD = true, DRED = true, BSUB = true,
}

local function terrain_index(terrain)
    local water, land = {}, {}
    local minx, maxx, miny, maxy = 9999, -9999, 9999, -9999
    for _, p in ipairs(terrain or {}) do
        if p.x < minx then minx = p.x end
        if p.x > maxx then maxx = p.x end
        if p.y < miny then miny = p.y end
        if p.y > maxy then maxy = p.y end
        if p.kind == 2 then
            water[p.x .. "," .. p.y] = true
        else
            land[#land + 1] = p
        end
    end
    return water, land, minx, maxx, miny, maxy
end

local function land_clearance(x, y, land)
    if #land == 0 then return 0 end
    -- Index exactly the same witnessed sample as before. Nearest-neighbor
    -- pruning preserves the score without scanning 200+ cells per offer.
    if not land.tree then
        local sample={}
        local step=#land>400 and math.floor(#land/200) or 1
        for i=1,#land,step do sample[#sample+1]=land[i] end
        local function tree(points,axis)
            if #points==0 then return nil end
            table.sort(points,function(a,b) return a[axis]<b[axis] end)
            local mid=math.floor(#points/2)+1
            local left,right={},{}
            for i=1,mid-1 do left[#left+1]=points[i] end
            for i=mid+1,#points do right[#right+1]=points[i] end
            local nextAxis=axis=='x' and 'y' or 'x'
            return {p=points[mid],axis=axis,left=tree(left,nextAxis),right=tree(right,nextAxis)}
        end
        land.tree=tree(sample,'x')
        land.clearance={}
    end
    local key=x..','..y
    if land.clearance[key] then return land.clearance[key] end
    local best=999*999
    local function visit(node)
        if not node then return end
        local dx,dy=x-node.p.x,y-node.p.y
        local d=dx*dx+dy*dy
        if d<best then best=d end
        local split=node.axis=='x' and dx or dy
        visit(split<0 and node.left or node.right)
        if split*split<best then visit(split<0 and node.right or node.left) end
    end
    visit(land.tree)
    best=math.sqrt(best)
    land.clearance[key]=best
    return best
end

local function pick_place(places, buildings, rally, terrain)
    local yard = buildings[1]
    for _, b in ipairs(buildings) do
        local t = upper(b.type)
        if t == "GACNST" or t == "NACNST" or t == "YACNST" then yard = b; break end
    end
    local cx = rally and rally.x or (yard and yard.x or 52)
    local cy = rally and rally.y or (yard and yard.y or 52)
    local water, land = nil, nil
    local best, best_sc
    for _, a in ipairs(places) do
        local ax, ay = (a.x or 0) + 1, (a.y or 0) + 1
        local sc = 0
        if shipyards[upper(a.type)] then
            -- True sea-escape: place the shipyard in the OUTER sea (as far from
            -- map center/rally as possible) and surrounded by open water, away from land.
            if not water then water, land = terrain_index(terrain) end
            local open_water = 0
            for dx = -4, 4, 2 do
                for dy = -4, 4, 2 do
                    if water[(ax + dx) .. "," .. (ay + dy)] then open_water = open_water + 1 end
                end
            end
            sc = dist(ax, ay, cx, cy) * 6.0 + open_water * 2.5 + land_clearance(ax, ay, land) * 4.0
        else
            local min_d = 999
            for _, b in ipairs(buildings) do
                local d = dist(ax, ay, b.x, b.y)
                if d < min_d then min_d = d end
            end
            sc = (min_d < 4.5) and (-(4.5 - min_d) * 28) or 0
            if yard then sc = sc - math.abs(dist(ax, ay, yard.x, yard.y) - 6.0) * 1.2 end
        end
        if not best_sc or sc > best_sc then best, best_sc = a, sc end
    end
    return best or places[1]
end

local orders, visits, macro_after = {}, {}, 0
local deploy_until, deploy_visits = 0, {}
local blocked_build, ready_since = {}, {}
local escape_board = {}
local ferries = {LCRF=true,SAPC=true,YHVR=true}
local last_decision

return function(api)
    -- Orders persist between observations. Re-evaluating the whole sea every
    -- sixteen frames exhausts the match budget before a long FFA ends.
    local frame=api.frame()
    if last_decision and frame-last_decision<(frame>5000 and 96 or 32) then return nil end
    last_decision=frame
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

    local terrain = api.terrain()
    local place = api.actions("place")
    if #place > 0 and tick >= macro_after then
        return macro(pick_place(place, buildings, rally, terrain))
    end

    -- Preserve a loaded lifeboat & naval fleet at outer-edge deep water away from land.
    local endangered=#buildings<=2 and #enemies>0
    for _,b in ipairs(buildings) do
        if (upper(b.type)=="GACNST" or upper(b.type)=="NACNST" or upper(b.type)=="YACNST")
            and (b.health or 100)<=30 then endangered=true end
    end
    local water, land, minx, maxx, miny, maxy = terrain_index(terrain)
    local cx = rally and rally.x or ((minx + maxx) * 0.5)
    local cy = rally and rally.y or ((miny + maxy) * 0.5)
    local sea_scores={}
    local function outer_sea_score(x, y, unit_id)
        local key=x..','..y
        local value=sea_scores[key]
        if not value then
        local edge_dist = math.min(x - minx, maxx - x, y - miny, maxy - y)
        local enemy_clear = 40*40
        for _, e in ipairs(enemies) do
            local dx,dy=x-e.x,y-e.y
            local d=dx*dx+dy*dy
            if d<enemy_clear then enemy_clear=d end
        end
        value=dist(x, y, cx, cy) * 3.0
            + land_clearance(x, y, land) * 6.0
            + math.sqrt(enemy_clear) * 1.5
            - math.max(0, edge_dist) * 1.5
        sea_scores[key]=value
        end
        return value-(visits[unit_id..'|'..key] or 0)*4.0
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
        local best,score
        for _,a in ipairs(api.actions('move')) do
            local u=a.unit and api.unit(a.unit)
            if u and naval_units[upper(u.type)] and not pending[u.id] and water[a.x..','..a.y] then
                local v = outer_sea_score(a.x, a.y, a.unit)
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
            if src and not escape_board[src.id] and not (endangered and naval_units[upper(src.type)])
                and upper(src.type) ~= "CMIN" and upper(src.type) ~= "HARV" and upper(src.type) ~= "SMIN" then
                local st = upper(src.type)
                local is_navy = naval_units[st]
                local key = a.unit .. "|" .. a.x .. "," .. a.y
                local last = orders[a.unit] or -100
                local v
                if is_navy then
                    -- Ships always stage out at the map's outer sea edge, far from land,
                    -- so land artillery/tanks cannot reach them.
                    if water[a.x .. "," .. a.y] and a.kind == "move" then
                        local gain = outer_sea_score(a.x, a.y, a.unit) - outer_sea_score(src.x, src.y, a.unit)
                        if gain > 1.0 then
                            v = gain * 8 - math.max(0, 8 - (tick - last)) * 28
                        end
                    end
                else
                    local prog = dist2(src.x, src.y, gx, gy) - dist2(a.x, a.y, gx, gy)
                    v = prog + (a.kind == "attack_move" and 16 or 0)
                        - (visits[key] or 0) * 14 - math.max(0, 8 - (tick - last)) * 28
                end
                if v and v > best_v then best_id, best_v, best_u, best_k = a.id, v, a.unit, key end
            end
        end
    end
    if not best_id then return nil end
    visits[best_k] = (visits[best_k] or 0) + 1
    orders[best_u] = tick
    return best_id
end
