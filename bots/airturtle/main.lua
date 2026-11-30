-- airturtle: fortify home with towers/AA, build Airforce Command, and bomb
-- enemy power/miners/conyards nonstop with Harriers/Black Eagles + Rocketeers!

local FACTION = {
    allied = {
        build = { "GAPOWR", "GAREFN", "GAPILE", "GAAIRC", "AMRADR", "GAPOWR", "GAWEAP", "GAPOWR" },
        defenses = { "GAPILL", "ATESLA", "NASAM" },
        def_cap = { GAPILL = 3, ATESLA = 4, NASAM = 2 },
        train = { "ENGINEER", "BEAG", "ORCA", "JUMPJET", "GGI", "FV" },
        cap = { ENGINEER = 1, BEAG = 4, ORCA = 4, JUMPJET = 10, GGI = 4, FV = 2 },
    },
    soviet = {
        build = { "NAPOWR", "NAREFN", "NAHAND", "NAWEAP", "NARADR", "NAPOWR", "NATECH" },
        defenses = { "NALASR", "TESLA", "NAFLAK" },
        def_cap = { NALASR = 3, TESLA = 4, NAFLAK = 2 },
        train = { "SENGINEER", "SCHP", "FLAKT", "HTK", "HTNK" },
        cap = { SENGINEER = 1, SCHP = 8, FLAKT = 4, HTK = 3, HTNK = 4 },
    },
    yuri = {
        build = { "YAPOWR", "YAREFN", "YABRCK", "YAWEAP", "NAPSIS", "YAPOWR", "YATECH" },
        defenses = { "YAGGUN", "YAPSYT" },
        def_cap = { YAGGUN = 4, YAPSYT = 3 },
        train = { "YENGINEER", "DISK", "YTNK", "INIT" },
        cap = { YENGINEER = 1, DISK = 8, YTNK = 4, INIT = 6 },
    },
}

local BOMB_VALUE = {
    GAPOWR = 75, NAPOWR = 75, YAPOWR = 75, NANRCT = 95,
    GAWEAP = 85, NAWEAP = 85, YAWEAP = 85,
    GACNST = 80, NACNST = 80, YACNST = 80,
    GAREFN = 70, NAREFN = 70, YAREFN = 70,
    ATESLA = 65, TESLA = 65, GTGCAN = 75,
    CMIN = 72, HARV = 72, SMIN = 72,
    SREF = 80, MGTK = 70, APOC = 75, TNKD = 70,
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

local function pick_place(places, buildings, rally)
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
        local sc = (min_d < 4.0) and (-(4.0 - min_d) * 24) or 0
        local t = upper(a.type)
        local is_def = t == "GAPILL" or t == "ATESLA" or t == "NASAM" or t == "NALASR" or t == "TESLA" or t == "NAFLAK" or t == "YAGGUN" or t == "YAPSYT"
        if is_def and rally then
            -- Ring defenses toward the approach corridor!
            sc = sc - dist(ax, ay, rally.x, rally.y) * 1.2
        elseif yard then
            sc = sc - math.abs(dist(ax, ay, yard.x, yard.y) - 5.5) * 1.2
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

    -- Air raid targeting: aircraft bomb high-value power/miners/production everywhere!
    local prof = FACTION[detect_faction(buildings, units)]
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
    -- Keep power positive + build core tech/airfields.
    if tick >= macro_after and not ready_bldg and (inflight_cat["BUILDING"] or 0) == 0 then
        if eco and ((eco.powerOutput or 0) - (eco.powerDrain or 0)) < 75 then
            local pt = prof.build[1]
            for _, a in ipairs(produces) do if upper(a.type) == pt then return macro(a) end end
        end
        local want_counts = {}
        for _, want in ipairs(prof.build) do
            want_counts[want] = (want_counts[want] or 0) + 1
            if (owned[want] or 0) + (inflight_type[want] or 0) < want_counts[want] then
                for _, a in ipairs(produces) do if upper(a.type) == want and api.frame()>=(blocked_build[want] or 0) then return macro(a) end end
            end
        end
    end

    -- Turtle defense ring in defense lane!
    if tick >= macro_after and not ready_def and (inflight_cat["DEFENSE"] or 0) == 0
        and (eco == nil or (eco.credits or 0) >= 500) then
        for _, want in ipairs(prof.defenses) do
            if (owned[want] or 0) + (inflight_type[want] or 0) < (prof.def_cap[want] or 2) then
                for _, a in ipairs(produces) do if upper(a.type) == want and api.frame()>=(blocked_build[want] or 0) then return macro(a) end end
            end
        end
    end

    -- Spam aircraft + rocketeers!
    if tick >= macro_after and (eco == nil or (eco.credits or 0) >= 200) then
        for _, want in ipairs(prof.train) do
            for _, a in ipairs(produces) do
                local c = upper(a.category)
                if c ~= "BUILDING" and c ~= "DEFENSE" and upper(a.type) == want then
                    if (inflight_cat[upper(a.category)] or 0) == 0 and (owned[want] or 0) + (inflight_type[want] or 0) < (prof.cap[want] or 4) then
                        return macro(a)
                    end
                end
            end
        end
    end

    for _, a in ipairs(api.actions("repair")) do
        local b = a.unit and api.unit(a.unit) or nil
        if b and (b.health or 100) < 65 then return a.id end
    end
    if #enemies > 0 then
        local best_a, best_sc
        for _, a in ipairs(api.actions("attack")) do
            local src = a.unit and api.unit(a.unit) or nil
            local st = src and upper(src.type) or ""
            local is_air = st == "ORCA" or st == "BEAG" or st == "JUMPJET" or st == "DISK" or st == "SCHP"
            local cd = is_air and 18 or 8
            if tick - (orders[a.unit or "?"] or -100) >= cd then
                local e = type(a.target) == "string" and api.enemy(a.target) or nil
                if src and e then
                    local d = dist(src.x, src.y, e.x, e.y)
                    local sc = (BOMB_VALUE[upper(e.type)] or 20) - d * (is_air and 0.4 or 1.4) + (is_air and 30 or 0)
                    if not best_sc or sc > best_sc then best_a, best_sc = a, sc end
                end
            end
        end
        if best_a then orders[best_a.unit or "?"] = tick; return best_a.id end
    end

    for _, a in ipairs(api.actions("harvest")) do
        if tick - (orders[a.unit or "?"] or -100) >= 12 then orders[a.unit or "?"] = tick; return a.id end
    end

    -- Only flying units roam to raid; ground units stay near home to guard the turtle shell.
    local gx, gy = rally and rally.x or nil, rally and rally.y or nil
    if #enemies > 0 then
        local best_v
        for _, e in ipairs(enemies) do
            local v = BOMB_VALUE[upper(e.type)] or 10
            if not best_v or v > best_v then best_v, gx, gy = v, e.x, e.y end
        end
    end
    if gx == nil then return nil end

    local best_id, best_v, best_u, best_k = nil, -math.huge, nil, nil
    for _, a in ipairs(api.actions()) do
        if a.kind == "attack_move" and a.unit and a.x and a.y then
            local src = api.unit(a.unit)
            if src and upper(src.type) ~= "CMIN" and upper(src.type) ~= "HARV" and upper(src.type) ~= "SMIN" then
                local st = upper(src.type)
                local is_air = st == "JUMPJET" or st == "DISK" or st == "SCHP"
                if is_air then
                    local key = a.unit .. "|" .. a.x .. "," .. a.y
                    local last = orders[a.unit] or -100
                    local v = dist2(src.x, src.y, gx, gy) - dist2(a.x, a.y, gx, gy) + 18
                        - (visits[key] or 0) * 12 - math.max(0, 10 - (tick - last)) * 28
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
