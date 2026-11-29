-- siege-pivot: standalone Allied Red Alert 2 / Yuri's Revenge sparring bot.
--
-- Human-style macro/tech plan:
--   1) Guarded eco buildup: secure power, double Refinery + Chrono Miners,
--      early Pillbox and Grizzly/IFV perimeter to blunt rush pressure.
--   2) Static cover & tech pivot: Airforce HQ -> Battle Lab with strict power
--      headroom, forward Pillboxes, linking Prism Towers, and Patriot AA.
--   3) Mobile AA & counter-air: dynamic IFVs, Guardian GIs (when offered),
--      Rocketeers, and Patriots whenever enemy air threats appear.
--   4) Prism/siege armor & committed endgame pushes: a vanguard (Grizzly +
--      Mirage + Repair IFV + AA IFV) screens Prism Tanks, then launches
--      committed, map-sweeping pushes that scale to long matches.
--
-- Tactics are grounded in public human play, not engine internals:
--   https://xwis.net/forums/index.php/topic/62084-yr-players-guide/
--   https://cnc.fandom.com/wiki/Prism_tower_(Red_Alert_2)
--   https://cnc.fandom.com/wiki/Guardian_GI
--   https://gamefaqs.gamespot.com/pc/476890-command-and-conquer-red-alert-2-yuris-revenge/faqs/14539
-- Verified mechanic notes, limits and authorship: see siege-pivot.md.
--
-- Uses only action IDs offered in the current step; unique actors and unique
-- production lanes per step (batch capped at 8); decision cadence limited by
-- engine frame and per-unit/per-lane cooldowns; state pruned periodically;
-- handles ore depletion, rebuilding and fog sweeps for long matches.

local CONFIG = {
    think_interval = 12,      -- minimum engine frames between active decision steps
    max_batch_orders = 8,     -- keep batches compact for both VERA and CnCNet bridges
    place_cooldown = 20,
    produce_cooldown = 20,
    repair_cooldown = 140,
    sell_cooldown = 140,
    scan_interval = 150,
    prune_interval = 300,
    attack_cooldown = 28,
    same_target_hold = 110,
    move_cooldown = 36,
    kite_cooldown = 20,
    deploy_cooldown = 96,
    mcv_move_cooldown = 44,
    harvest_idle_frames = 105,
    harvest_cooldown = 135,
    board_cooldown = 120,
    capture_cooldown = 160,
    repair_veh_cooldown = 56,
    stuck_ready_frames = 380, -- cancel a READY item only if unplaceable for very long
    air_memory_frames = 1800,
    enemy_memory_frames = 900,
    max_ore_samples = 48,
}

local BUILDING_TYPES = {
    GACNST = true, GAPOWR = true, GAREFN = true, GAPILE = true,
    GAWEAP = true, GAAIRC = true, AMRADR = true, GATECH = true,
    GAOREP = true, GADEPT = true,
}

local DEFENSE_TYPES = {
    GAPILL = true, NASAM = true, ATESLA = true, GTGCAN = true,
}

local INFANTRY_TYPES = {
    E1 = true, GGI = true, ADOG = true, ENGINEER = true, JUMPJET = true,
    CLEG = true, SPY = true, GHOST = true,
}

local VEHICLE_TYPES = {
    AMCV = true, CMIN = true, MTNK = true, FV = true, SREF = true,
    MGTK = true, BFRT = true, ROBO = true, TNKD = true,
}

local AIRCRAFT_TYPES = {
    ORCA = true, BEAG = true, SHAD = true,
}

local ENEMY_AIR_TYPES = {
    JUMPJET = true, SCHP = true, KIROV = true, ORCA = true,
    BEAG = true, SHAD = true, DISK = true, HORNET = true,
}

local ENEMY_AA_STATIC = {
    NASAM = true, NAFLAK = true, YAGGUN = true,
}

local ENEMY_HARDPOINT = {
    GAPILL = true, ATESLA = true, GTGCAN = true, NASAM = true,
    NALASR = true, TESLA = true, NAFLAK = true, NABNKR = true,
    YAGGUN = true, YAPSYT = true, YATOWR = true,
}

local ENEMY_PRODUCTION = {
    GACNST = true, NACNST = true, YACNST = true,
    GAWEAP = true, NAWEAP = true, YAWEAP = true,
    GAPILE = true, NAHAND = true, YABRCK = true,
    GAAIRC = true, AMRADR = true,
    GATECH = true, NATECH = true, YATECH = true,
}

local ENEMY_POWER = {
    GAPOWR = true, NAPOWR = true, NANRCT = true, YAPOWR = true,
}

local ENEMY_ECON = {
    GAREFN = true, NAREFN = true, YAREFN = true, GAOREP = true,
}

local HARVESTER_TYPES = {
    CMIN = true, HARV = true, SMIN = true,
}

-- Cap per-unit enemy scans so late-game battles stay inside the per-decision
-- instruction budget; nearby-threat checks only care about close contacts.
local MAX_ENEMY_SCAN = 128

local CRITICAL_REPAIR_BUILDINGS = {
    GACNST = true, GATECH = true, GAWEAP = true, GAAIRC = true,
    AMRADR = true, GAREFN = true, ATESLA = true, NASAM = true,
    GAPILL = true, GAOREP = true, GAPOWR = true, GAPILE = true,
}

local function upper(s)
    if type(s) ~= "string" then return "" end
    return string.upper(s)
end

local function dist2(ax, ay, bx, by)
    local dx, dy = ax - bx, ay - by
    return dx * dx + dy * dy
end

local function dist(ax, ay, bx, by)
    return math.sqrt(dist2(ax, ay, bx, by))
end

local function between(a, b)
    return dist(a.x, a.y, b.x, b.y)
end

local function cell_key(x, y)
    return x * 512 + y
end

local function norm_dir(dx, dy)
    local len = math.sqrt(dx * dx + dy * dy)
    if len < 0.001 then return 1, 0 end
    return dx / len, dy / len
end

local function clamp(v, lo, hi)
    if v < lo then return lo end
    if v > hi then return hi end
    return v
end

local function resolve_lane(a)
    local cat = upper(a.category)
    if cat ~= "" then return cat end
    local t = upper(a.type)
    if DEFENSE_TYPES[t] then return "DEFENSE" end
    if BUILDING_TYPES[t] then return "BUILDING" end
    if INFANTRY_TYPES[t] then return "INFANTRY" end
    if VEHICLE_TYPES[t] then return "VEHICLE" end
    if AIRCRAFT_TYPES[t] then return "AIRCRAFT" end
    return ""
end

local function is_air_enemy(e)
    return upper(e.category) == "AIRCRAFT" or ENEMY_AIR_TYPES[upper(e.type)] == true
end

local function is_harvester_type(t)
    return HARVESTER_TYPES[upper(t)] == true
end

-- Persistent cross-step state (bounded and periodically pruned).
local mem = {
    last_think = -1000,
    last_scan = -1000,
    last_prune = 0,
    place_cd = -1000,
    sell_cd = -1000,
    lane_cd = {},
    building_cd = {},
    ready_since = {},
    units = {},
    ore = {},
    home = nil,
    yard_seen = false,
    sign = 1,
    air_seen_frame = -10000,
    air_peak = 0,
    last_enemy_bldg = nil,
    last_enemy_force = nil,
    pushing = false,
    push_since = 0,
    sweep_points = nil,
    sweep_idx = 1,
    sweep_arrived = nil,
}

local function update_unit_memory(s)
    local frame = s.frame
    for id in pairs(mem.units) do
        if not s.own[id] then
            mem.units[id] = nil
        end
    end
    for _, u in ipairs(s.units) do
        local h = mem.units[u.id]
        local hp = u.health or 100
        if not h then
            mem.sign = -mem.sign
            h = {
                x = u.x,
                y = u.y,
                hp = hp,
                moved = frame,
                hit = -10000,
                sent = -10000,
                target = nil,
                dst = nil,
                deployed = false,
                side = mem.sign,
                visits = {},
            }
            mem.units[u.id] = h
        else
            if h.x ~= u.x or h.y ~= u.y then
                h.x = u.x
                h.y = u.y
                h.moved = frame
                h.deployed = false
            end
            if hp < h.hp then
                h.hit = frame
            end
            h.hp = hp
        end
    end

    if frame - mem.last_prune >= CONFIG.prune_interval then
        mem.last_prune = frame
        for _, h in pairs(mem.units) do
            for k, t in pairs(h.visits) do
                if frame - t > 240 then
                    h.visits[k] = nil
                end
            end
        end
        for id in pairs(mem.building_cd) do
            if not s.own[id] then
                mem.building_cd[id] = nil
            end
        end
    end
end

local function scan_ore(s, api)
    if not mem.home then return end
    if s.frame - mem.last_scan < CONFIG.scan_interval then return end
    mem.last_scan = s.frame

    local terrain = api.terrain and api.terrain() or {}
    local home = mem.home
    local candidates = {}
    local max_r = (s.frame > 8000) and 32 or 20
    local max_r2 = max_r * max_r

    for _, p in ipairs(terrain) do
        if p.kind == 5 then
            local d2 = dist2(home.x, home.y, p.x, p.y)
            if d2 <= max_r2 then
                candidates[#candidates + 1] = { x = p.x, y = p.y, d2 = d2 }
            end
        end
    end

    if #candidates > CONFIG.max_ore_samples then
        table.sort(candidates, function(a, b)
            if a.d2 ~= b.d2 then return a.d2 < b.d2 end
            if a.x ~= b.x then return a.x < b.x end
            return a.y < b.y
        end)
    end

    local trimmed = {}
    local count = math.min(#candidates, CONFIG.max_ore_samples)
    for i = 1, count do
        trimmed[i] = candidates[i]
    end
    mem.ore = trimmed
end

local function build_sweep_points(home, rally, max_coord)
    local lo = 4
    local hi = math.max(12, max_coord - 4)
    local function pt(x, y)
        return {
            x = clamp(math.floor(x + 0.5), lo, hi),
            y = clamp(math.floor(y + 0.5), lo, hi),
        }
    end

    local dx, dy = norm_dir(rally.x - home.x, rally.y - home.y)
    local px, py = -dy, dx
    local span = math.max(14, dist(home.x, home.y, rally.x, rally.y))
    local mx = rally.x + dx * span
    local my = rally.y + dy * span
    local flank = math.max(12, span * 0.62)

    return {
        pt(mx, my),
        pt(mx + px * flank, my + py * flank),
        pt(mx - px * flank, my - py * flank),
        pt(mx + dx * 14, my + dy * 14),
        pt(rally.x + px * (flank * 1.15), rally.y + py * (flank * 1.15)),
        pt(rally.x - px * (flank * 1.15), rally.y - py * (flank * 1.15)),
        pt(rally.x + dx * (span * 0.55), rally.y + dy * (span * 0.55)),
        pt(home.x + px * flank, home.y + py * flank),
        pt(home.x - px * flank, home.y - py * flank),
    }
end

local function collect_snapshot(api, frame)
    local eco = api.economy and api.economy() or nil
    local rally = api.rally and api.rally() or nil
    local units = api.units and api.units() or {}
    local buildings = api.buildings and api.buildings() or {}
    local enemies = api.enemies and api.enemies() or {}
    local neutrals = api.neutral_buildings and api.neutral_buildings() or {}
    local production = api.production and api.production() or {}
    local limits = api.limits and api.limits() or nil

    local max_orders = (limits and tonumber(limits.maxOrdersPerStep)) or 1
    local max_coord = (limits and tonumber(limits.maxCellCoordinate)) or 511

    local s = {
        frame = frame,
        eco = eco,
        rally = rally,
        units = units,
        buildings = buildings,
        enemies = enemies,
        max_orders = max_orders,
        max_coord = max_coord,
        own = {},
        count = {},
        enemy = {},
        foes = {},
        foe_by_id = {},
        oil = {},
        queued = {},
        lane_count = {},
        lane_ready = {},
        lane_paused = {},
        unit_actions = {},
        macro_actions = {},
        building_actions = {},
        yard = nil,
        mcv = nil,
        prisms = {},
        mirages = {},
        grizzlies = {},
        frontline = {},
        ifvs = {},
        repair_ifvs = {},
        rocketeers = {},
        guards = {},
        dogs = {},
        miners = {},
        engineers = {},
        pillboxes = {},
        prism_towers = {},
        patriots = {},
        air_enemies = {},
        enemy_inf = 0,
        enemy_armor = 0,
        enemy_air = 0,
        home_threat_count = 0,
        home_threat_power = 0,
        closest_home_threat = nil,
        front_center = nil,
        prism_center = nil,
        army_center = nil,
    }

    local function register_own(obj)
        s.own[obj.id] = obj
        local t = upper(obj.type)
        if t ~= "" then
            s.count[t] = (s.count[t] or 0) + 1
        end
        return t
    end

    for _, b in ipairs(buildings) do
        local t = register_own(b)
        if t == "GACNST" then
            s.yard = b
        elseif t == "GAPILL" then
            s.pillboxes[#s.pillboxes + 1] = b
        elseif t == "ATESLA" then
            s.prism_towers[#s.prism_towers + 1] = b
        elseif t == "NASAM" then
            s.patriots[#s.patriots + 1] = b
        end
    end

    local fx, fy, fn = 0, 0, 0
    local sx, sy, sn = 0, 0, 0
    local ax, ay, an = 0, 0, 0
    local ux, uy, un = 0, 0, 0

    for _, u in ipairs(units) do
        local t = register_own(u)
        ux, uy, un = ux + u.x, uy + u.y, un + 1
        if t == "AMCV" or string.find(t, "MCV", 1, true) then
            s.mcv = u
        elseif t == "CMIN" then
            s.miners[#s.miners + 1] = u
        elseif t == "ENGINEER" then
            s.engineers[#s.engineers + 1] = u
        elseif t == "SREF" then
            s.prisms[#s.prisms + 1] = u
            sx, sy, sn = sx + u.x, sy + u.y, sn + 1
            ax, ay, an = ax + u.x, ay + u.y, an + 1
        elseif t == "MGTK" then
            s.mirages[#s.mirages + 1] = u
            s.frontline[#s.frontline + 1] = u
            fx, fy, fn = fx + u.x, fy + u.y, fn + 1
            ax, ay, an = ax + u.x, ay + u.y, an + 1
        elseif t == "MTNK" or t == "TNKD" or t == "BFRT" or t == "ROBO" then
            s.grizzlies[#s.grizzlies + 1] = u
            s.frontline[#s.frontline + 1] = u
            fx, fy, fn = fx + u.x, fy + u.y, fn + 1
            ax, ay, an = ax + u.x, ay + u.y, an + 1
        elseif t == "FV" then
            if upper(u.mode) == "REPAIR" then
                s.repair_ifvs[#s.repair_ifvs + 1] = u
            else
                s.ifvs[#s.ifvs + 1] = u
                ax, ay, an = ax + u.x, ay + u.y, an + 1
            end
        elseif t == "JUMPJET" then
            s.rocketeers[#s.rocketeers + 1] = u
        elseif t == "GGI" or t == "E1" then
            s.guards[#s.guards + 1] = u
        elseif t == "ADOG" then
            s.dogs[#s.dogs + 1] = u
        end
    end

    if fn > 0 then s.front_center = { x = fx / fn, y = fy / fn } end
    if sn > 0 then s.prism_center = { x = sx / sn, y = sy / sn } end
    if an > 0 then s.army_center = { x = ax / an, y = ay / an } end

    if s.yard then
        mem.home = { x = s.yard.x + 1, y = s.yard.y + 1 }
    elseif not mem.home and s.mcv then
        mem.home = { x = s.mcv.x, y = s.mcv.y }
    elseif not mem.home and un > 0 then
        mem.home = { x = ux / un, y = uy / un }
    end

    if not s.rally then
        if mem.home then
            s.rally = { x = mem.home.x + 10, y = mem.home.y }
        else
            s.rally = { x = 64, y = 64 }
        end
    end

    if mem.home and (not mem.sweep_points or (s.yard and not mem.yard_seen)) then
        if s.yard then mem.yard_seen = true end
        mem.sweep_points = build_sweep_points(mem.home, s.rally, max_coord)
        mem.sweep_idx = 1
        mem.sweep_arrived = nil
    end

    local home = mem.home
    local best_bldg, best_bldg_score = nil, -math.huge
    local best_force, best_force_dist = nil, math.huge
    local closest_hd = math.huge

    for _, e in ipairs(enemies) do
        s.enemy[e.id] = e
        local et = upper(e.type)
        local ec = upper(e.category)
        local air = ec == "AIRCRAFT" or ENEMY_AIR_TYPES[et] == true
        local harv = HARVESTER_TYPES[et] == true
        -- Precompute per-enemy flags once so per-unit hot loops avoid string calls.
        local foe = {
            ref = e, x = e.x, y = e.y, t = et, c = ec,
            air = air, harv = harv,
            hard = ENEMY_HARDPOINT[et] == true,
            aa = ENEMY_AA_STATIC[et] == true,
        }
        s.foes[#s.foes + 1] = foe
        s.foe_by_id[e.id] = foe
        if air then
            s.enemy_air = s.enemy_air + 1
            s.air_enemies[#s.air_enemies + 1] = e
        elseif ec == "INFANTRY" then
            s.enemy_inf = s.enemy_inf + 1
        elseif ec == "VEHICLE" and not harv then
            s.enemy_armor = s.enemy_armor + 1
        end

        if ec == "BUILDING" then
            local ref = s.army_center or home or s.rally
            local worth = (ENEMY_PRODUCTION[et] and 34)
                or (ENEMY_HARDPOINT[et] and 24)
                or (ENEMY_ECON[et] and 22)
                or (ENEMY_POWER[et] and 18)
                or 12
            local score = worth - dist(e.x, e.y, ref.x, ref.y) * 0.45
            if score > best_bldg_score then
                best_bldg_score = score
                best_bldg = e
            end
        elseif not harv then
            local ref = s.army_center or home or s.rally
            local df = dist(e.x, e.y, ref.x, ref.y)
            if df < best_force_dist then
                best_force_dist = df
                best_force = e
            end
        end

        if home and not harv then
            local dh = dist(e.x, e.y, home.x, home.y)
            if dh <= 19 and (ec ~= "BUILDING" or ENEMY_HARDPOINT[et]) then
                s.home_threat_count = s.home_threat_count + 1
                local w = air and 1.4
                    or (ec == "VEHICLE" and 1.2)
                    or (ENEMY_HARDPOINT[et] and 1.5)
                    or 0.45
                s.home_threat_power = s.home_threat_power + w
                if dh < closest_hd then
                    closest_hd = dh
                    s.closest_home_threat = e
                end
            end
        end
    end

    if s.enemy_air > 0 then
        mem.air_seen_frame = frame
        if s.enemy_air > mem.air_peak then
            mem.air_peak = s.enemy_air
        end
    elseif frame - mem.air_seen_frame > CONFIG.air_memory_frames then
        mem.air_peak = math.max(0, mem.air_peak - 1)
        if mem.air_peak > 0 then
            mem.air_seen_frame = frame - math.floor(CONFIG.air_memory_frames * 0.5)
        end
    end

    if best_bldg then
        mem.last_enemy_bldg = { x = best_bldg.x, y = best_bldg.y, frame = frame }
    end
    if best_force then
        mem.last_enemy_force = { x = best_force.x, y = best_force.y, frame = frame }
    end

    for _, n in ipairs(neutrals) do
        if upper(n.type) == "CAOILD" then
            s.oil[n.id] = n
        end
    end

    for _, p in ipairs(production) do
        local cat = upper(p.category)
        local typ = upper(p.type)
        local st = upper(p.state)
        local prog = tonumber(p.progress) or 0
        local q = tonumber(p.queued) or 0
        local is_ready = (st == "READY" or st == "COMPLETE" or st == "DONE"
            or (st == "" and prog >= 100))
        local active = (st ~= "QUEUED") and 1 or 0
        local total_n = q + active

        if typ ~= "" then
            s.queued[typ] = (s.queued[typ] or 0) + total_n
        end
        if cat ~= "" then
            s.lane_count[cat] = (s.lane_count[cat] or 0) + total_n
            if is_ready then
                s.lane_ready[cat] = true
            end
            if st == "PAUSED" then
                s.lane_paused[cat] = typ
            end
        end
    end

    -- Track how long a lane has been stuck READY with no placement.
    for _, lane in ipairs({ "BUILDING", "DEFENSE" }) do
        if s.lane_ready[lane] then
            if not mem.ready_since[lane] then
                mem.ready_since[lane] = frame
            end
        else
            mem.ready_since[lane] = nil
        end
    end

    -- Index only the action kinds we use.
    local macro_kinds = { "place", "produce", "resume", "cancel" }
    for _, kind in ipairs(macro_kinds) do
        for _, a in ipairs(api.actions(kind)) do
            s.macro_actions[#s.macro_actions + 1] = a
        end
    end

    local bldg_kinds = { "repair", "sell" }
    for _, kind in ipairs(bldg_kinds) do
        for _, a in ipairs(api.actions(kind)) do
            if a.unit and s.own[a.unit] then
                local list = s.building_actions[a.unit]
                if not list then
                    list = {}
                    s.building_actions[a.unit] = list
                end
                list[#list + 1] = a
            end
        end
    end

    local unit_kinds = {
        "deploy", "attack", "attack_move", "move",
        "harvest", "capture", "board", "repair_vehicle", "engineer_repair",
    }
    for _, kind in ipairs(unit_kinds) do
        for _, a in ipairs(api.actions(kind)) do
            if a.unit and s.own[a.unit] then
                local list = s.unit_actions[a.unit]
                if not list then
                    list = {}
                    s.unit_actions[a.unit] = list
                end
                list[#list + 1] = a
            end
        end
    end

    return s
end

local function compute_strategy(s)
    local frame = s.frame
    local home = mem.home or s.rally
    local dx, dy = norm_dir(s.rally.x - home.x, s.rally.y - home.y)
    local span = math.max(10, dist(home.x, home.y, s.rally.x, s.rally.y))

    local function have(t) return s.count[t] or 0 end
    local function total(t) return (s.count[t] or 0) + (s.queued[t] or 0) end

    local have_radar = have("GAAIRC") + have("AMRADR")
    local total_radar = total("GAAIRC") + total("AMRADR")
    local prism_n = #s.prisms
    local mirage_n = #s.mirages
    local front_n = #s.frontline
    local armor_n = prism_n + front_n
    local combat_n = armor_n + #s.ifvs + #s.rocketeers

    local air_active = s.enemy_air > 0 or (frame - mem.air_seen_frame <= CONFIG.air_memory_frames)
    local air_level = math.max(s.enemy_air, air_active and math.max(1, mem.air_peak) or 0)

    -- Compute defensive staging anchor between home and rally (backed by our static cover).
    local stage_dist = math.min(11, span * 0.42)
    local stage_x = home.x + dx * stage_dist
    local stage_y = home.y + dy * stage_dist
    if #s.prism_towers > 0 then
        local pt = s.prism_towers[1]
        for i = 2, #s.prism_towers do
            local cand = s.prism_towers[i]
            if dist(cand.x, cand.y, s.rally.x, s.rally.y) < dist(pt.x, pt.y, s.rally.x, s.rally.y) then
                pt = cand
            end
        end
        stage_x = pt.x + dx * 2.5
        stage_y = pt.y + dy * 2.5
    elseif #s.pillboxes > 0 then
        local pb = s.pillboxes[1]
        for i = 2, #s.pillboxes do
            local cand = s.pillboxes[i]
            if dist(cand.x, cand.y, s.rally.x, s.rally.y) < dist(pb.x, pb.y, s.rally.x, s.rally.y) then
                pb = cand
            end
        end
        stage_x = pb.x + dx * 2.5
        stage_y = pb.y + dy * 2.5
    end
    local stage = { x = stage_x, y = stage_y }

    -- Committed endgame push hysteresis:
    -- Build up a genuine Prism + screening armor column, then commit decisively.
    local tactical_mode = (s.eco == nil and #s.buildings == 0 and s.mcv == nil)
    if tactical_mode then
        mem.pushing = true
    elseif not mem.pushing then
        local siege_ready = (prism_n >= 4 and front_n >= 3)
            or (prism_n >= 5 and combat_n >= 6)
            or (prism_n >= 3 and armor_n >= 7)
        local fallback_ready = (armor_n >= 10)
            or (frame >= 17000 and combat_n >= 6 and s.home_threat_power < 2.0)
        if (siege_ready or fallback_ready) and s.home_threat_power < 3.5 then
            mem.pushing = true
            mem.push_since = frame
        end
    else
        -- Stay committed until siege momentum is genuinely depleted or base is dying with army nearby.
        local depleted = (prism_n < 2 and armor_n < 4 and combat_n < 5)
        local army_near_home = s.army_center and dist(s.army_center.x, s.army_center.y, home.x, home.y) < 18
        local base_emergency = army_near_home and s.home_threat_power >= 3.5 and (frame - mem.push_since > 180)
        if depleted or base_emergency then
            mem.pushing = false
        end
    end

    -- Determine push objective (enemy building -> enemy force -> systematic fog sweep).
    local push_goal = nil
    if mem.last_enemy_bldg and (frame - mem.last_enemy_bldg.frame <= CONFIG.enemy_memory_frames) then
        push_goal = { x = mem.last_enemy_bldg.x, y = mem.last_enemy_bldg.y }
    elseif mem.last_enemy_force and (frame - mem.last_enemy_force.frame <= 360) then
        push_goal = { x = mem.last_enemy_force.x, y = mem.last_enemy_force.y }
    end

    if not push_goal and mem.sweep_points and #mem.sweep_points > 0 then
        local sp = mem.sweep_points[mem.sweep_idx]
        local scout_ref = s.front_center or s.army_center or s.prism_center
        if mem.pushing and scout_ref and dist(scout_ref.x, scout_ref.y, sp.x, sp.y) <= 9.5 then
            if not mem.sweep_arrived then
                mem.sweep_arrived = frame
            elseif frame - mem.sweep_arrived >= 90 then
                mem.sweep_idx = (mem.sweep_idx % #mem.sweep_points) + 1
                mem.sweep_arrived = nil
                sp = mem.sweep_points[mem.sweep_idx]
            end
        else
            mem.sweep_arrived = nil
        end
        push_goal = sp
    end
    if not push_goal then
        push_goal = { x = s.rally.x + dx * span, y = s.rally.y + dy * span }
    end

    -- Check if our siege army is already far forward during a home raid.
    local army_far_forward = mem.pushing and s.army_center
        and dist(s.army_center.x, s.army_center.y, home.x, home.y) > 22

    return {
        home = home,
        dx = dx,
        dy = dy,
        span = span,
        stage = stage,
        push_goal = push_goal,
        pushing = mem.pushing,
        tactical_mode = tactical_mode,
        have_radar = have_radar,
        total_radar = total_radar,
        air_active = air_active,
        air_level = air_level,
        prism_n = prism_n,
        mirage_n = mirage_n,
        front_n = front_n,
        armor_n = armor_n,
        combat_n = combat_n,
        army_far_forward = army_far_forward,
        have = have,
        total = total,
    }
end

local function add_macro_proposals(s, strat, propose)
    if not s.eco then return end

    local frame = s.frame
    local home = strat.home
    local dx, dy = strat.dx, strat.dy
    local px, py = -dy, dx
    local credits = s.eco.credits or 0
    local power_out = s.eco.powerOutput or 0
    local power_drain = s.eco.powerDrain or 0
    local power_margin = power_out - power_drain
    local have = strat.have
    local total = strat.total

    local has_yard = s.yard ~= nil
    local has_factory = have("GAWEAP") > 0
    local has_barracks = have("GAPILE") > 0
    local has_radar = strat.have_radar > 0
    local has_tech = have("GATECH") > 0
    local under_pressure = s.home_threat_power >= 2.0 and strat.armor_n < 5
    local miner_crisis = has_factory and total("CMIN") == 0 and credits < 1400

    -- 1) Resume any accidentally paused production lane.
    for _, a in ipairs(s.macro_actions) do
        if upper(a.kind) == "RESUME" then
            propose(a, 172)
        end
    end

    -- 2) Place ready buildings/defenses with strategic layout scoring.
    local place_offered_lane = {}
    if frame - mem.place_cd >= CONFIG.place_cooldown then
        for _, a in ipairs(s.macro_actions) do
            if upper(a.kind) == "PLACE" and a.x and a.y then
                local lane = resolve_lane(a)
                if lane ~= "" then place_offered_lane[lane] = true end

                local bt = upper(a.type)
                local bx, by = a.x + 1, a.y + 1
                local at_home = dist(bx, by, home.x, home.y)
                local ahead = (bx - home.x) * dx + (by - home.y) * dy
                local score = 182 - at_home * 1.2

                if bt == "GAREFN" then
                    local best_ore = 16
                    for _, o in ipairs(mem.ore) do
                        local d = dist(bx, by, o.x, o.y)
                        if d < best_ore then best_ore = d end
                    end
                    score = 188 - best_ore * 2.6 - math.max(0, ahead - 6) * 1.5
                elseif bt == "GAPOWR" or bt == "GATECH" or bt == "GAOREP" then
                    -- Tuck power and tech safely behind/beside ConYard.
                    local ideal_x = home.x - dx * 5.5
                    local ideal_y = home.y - dy * 5.5
                    score = 184 - dist(bx, by, ideal_x, ideal_y) * 2.0 - math.max(0, ahead) * 1.2
                elseif bt == "GAAIRC" or bt == "AMRADR" then
                    local ideal_x = home.x - dx * 2 + px * 5
                    local ideal_y = home.y - dy * 2 + py * 5
                    score = 183 - dist(bx, by, ideal_x, ideal_y) * 1.8
                elseif bt == "GAWEAP" or bt == "GAPILE" then
                    local step = (bt == "GAWEAP") and 5.5 or 4.5
                    local ideal_x = home.x + dx * step
                    local ideal_y = home.y + dy * step
                    score = 185 - dist(bx, by, ideal_x, ideal_y) * 1.9
                elseif bt == "GAPILL" then
                    local spread = (#s.pillboxes % 2 == 0) and 3.5 or -3.5
                    local ideal_x = home.x + dx * 7.5 + px * spread
                    local ideal_y = home.y + dy * 7.5 + py * spread
                    if s.closest_home_threat then
                        local tx, ty = norm_dir(s.closest_home_threat.x - home.x, s.closest_home_threat.y - home.y)
                        ideal_x = home.x + tx * 7.5
                        ideal_y = home.y + ty * 7.5
                    end
                    score = 186 - dist(bx, by, ideal_x, ideal_y) * 2.8
                elseif bt == "ATESLA" then
                    -- Place Prism Towers forward and chain the 2nd near the 1st.
                    local ideal_x = home.x + dx * 8.5
                    local ideal_y = home.y + dy * 8.5
                    score = 189 - dist(bx, by, ideal_x, ideal_y) * 2.5
                    if #s.prism_towers > 0 then
                        local p1 = s.prism_towers[1]
                        local link_d = dist(bx, by, p1.x, p1.y)
                        if link_d >= 3.0 and link_d <= 7.0 then
                            score = score + 10
                        else
                            score = score - math.abs(link_d - 5.0) * 2.5
                        end
                    end
                elseif bt == "NASAM" then
                    local spread = (#s.patriots % 2 == 0) and 4.5 or -4.5
                    local ideal_x = home.x + dx * 3.0 + px * spread
                    local ideal_y = home.y + dy * 3.0 + py * spread
                    score = 186 - dist(bx, by, ideal_x, ideal_y) * 2.2
                    for _, pat in ipairs(s.patriots) do
                        if dist(bx, by, pat.x, pat.y) < 3.5 then
                            score = score - 12
                        end
                    end
                end

                propose(a, score)
            end
        end
    end

    -- Escape hatch for a long-stuck READY building with zero placement offers.
    for _, lane in ipairs({ "BUILDING", "DEFENSE" }) do
        local since = mem.ready_since[lane]
        if since and not place_offered_lane[lane] and (frame - since) >= CONFIG.stuck_ready_frames then
            for _, a in ipairs(s.macro_actions) do
                if upper(a.kind) == "CANCEL" and resolve_lane(a) == lane then
                    propose(a, 168)
                end
            end
        end
    end

    -- 3) Target-state reactive production plan.
    local plan = {} -- type -> { priority, min_credits }

    -- Power headroom: strict positive margin so Prism Towers & Patriots stay online.
    local desired_power_margin = has_tech and 140 or (has_radar and 115 or 60)
    if total("GAPOWR") == 0 or power_out < power_drain or power_margin < desired_power_margin then
        local urgent_power = (total("GAPOWR") == 0 or power_out < power_drain)
        plan.GAPOWR = { urgent_power and 154 or 136, urgent_power and 650 or 800 }
    end

    if has_yard then
        -- Core opening: Refinery -> Barracks -> War Factory.
        if total("GAREFN") == 0 then
            plan.GAREFN = { 150, 1400 }
        end
        if total("GAPILE") == 0 and total("GAREFN") >= 1 then
            plan.GAPILE = { 146, 500 }
        end
        if total("GAWEAP") == 0 and total("GAPILE") >= 1 then
            plan.GAWEAP = { 145, 1600 }
        end

        -- Guarded eco buildup: 2nd Refinery after War Factory and initial defense.
        if total("GAREFN") == 1 and has_factory and not under_pressure
            and (strat.armor_n >= 2 or credits >= 2800) then
            plan.GAREFN = { 132, 1950 }
        end

        -- Tech pivot: Airforce HQ -> Battle Lab.
        if strat.total_radar == 0 and has_factory and total("GAREFN") >= 2
            and (not under_pressure or strat.air_active) then
            local prio = strat.air_active and 142 or 129
            plan.GAAIRC = { prio, 1000 }
            plan.AMRADR = { prio, 1000 }
        end

        if total("GATECH") == 0 and has_radar and total("GAREFN") >= 2
            and power_margin >= 100 and not under_pressure and strat.armor_n >= 3 then
            plan.GATECH = { 133, 2000 }
        end

        -- Second War Factory once tech is up (or strong eco in mid-late game).
        if total("GAWEAP") == 1 and (has_tech or strat.armor_n >= 6)
            and total("GAREFN") >= 2 and credits >= 2400 and not under_pressure then
            plan.GAWEAP = { 118, 2200 }
        end

        -- Long-match eco scaling: Ore Purifier and optional 3rd Refinery.
        if total("GAOREP") == 0 and has_tech and total("GAREFN") >= 2
            and strat.armor_n >= 6 and power_margin >= 210 and credits >= 2800 then
            plan.GAOREP = { 114, 2600 }
        end
        if total("GAREFN") == 2 and has_tech and frame >= 7500
            and strat.armor_n >= 6 and credits >= 2500 and not under_pressure then
            plan.GAREFN = { 112, 2200 }
        end

        -- Static cover (Defense lane): Pillboxes early, Patriots for AA, Prism Towers at T3.
        local want_pill = under_pressure and 3 or (has_tech and 2 or 2)
        if total("GAPILL") < want_pill and total("GAREFN") >= 1 then
            local p = (total("GAPILL") == 0) and 144 or (under_pressure and 140 or 122)
            plan.GAPILL = { p, 500 }
        end

        local want_patriot = strat.air_active and math.min(4, strat.air_level + 1)
            or (has_tech and 1 or 0)
        if has_radar and total("NASAM") < want_patriot and power_margin >= 60 then
            plan.NASAM = { strat.air_active and 143 or 116, 1000 }
        end

        local want_prism_tower = under_pressure and 3 or 2
        if has_tech and total("ATESLA") < want_prism_tower and power_margin >= 90 then
            plan.ATESLA = { under_pressure and 142 or 127, 1500 }
        end
    end

    -- Vehicle production (Economy miners -> Siege armor -> Vanguard -> Mobile AA).
    if has_factory then
        local want_miners = (frame >= 9000 or total("GAREFN") >= 3) and 4
            or (total("GAREFN") >= 2 and 3 or 2)
        if total("CMIN") < want_miners then
            local urgent = (total("CMIN") == 0)
            local p = urgent and 152 or (total("CMIN") == 1 and 130 or 115)
            plan.CMIN = { p, urgent and 1400 or 1500 }
        end

        if not miner_crisis then
            -- Mobile AA / anti-infantry IFVs + 1 spare for Repair IFV.
            local repair_slot = (#s.repair_ifvs == 0 and strat.armor_n >= 2) and 1 or 0
            local want_ifv = math.min(6,
                1 + repair_slot
                + (strat.air_active and math.min(4, strat.air_level + 1) or 0)
                + (s.enemy_inf >= 5 and 1 or 0)
            )
            local combat_ifv_total = total("FV") - #s.repair_ifvs
            if combat_ifv_total < want_ifv then
                local p = strat.air_active and 139 or (s.enemy_inf >= 5 and 126 or 117)
                plan.FV = { p, 650 }
            end

            if has_tech then
                -- Core Prism/Siege armor pivot!
                local want_prism = (credits >= 3500) and 10 or 7
                if total("SREF") < want_prism then
                    local p = (strat.prism_n < 4) and 138 or 131
                    plan.SREF = { p, 1250 }
                end

                -- Mirage Tanks protect Prism Tanks against diving armor.
                local want_mirage = math.min(6, math.max(3, math.floor(strat.prism_n * 0.65) + 1))
                if total("MGTK") < want_mirage then
                    plan.MGTK = { (strat.front_n < 3) and 135 or 126, 1050 }
                end

                -- Keep a modest Grizzly screen if Mirages are unavailable or low.
                local want_grizzly = (total("MGTK") >= 3) and 3 or 5
                if total("MTNK") < want_grizzly then
                    plan.MTNK = { (strat.front_n < 3) and 129 or 114, 750 }
                end
            else
                -- Pre-Battle Lab mobile guard force.
                local want_grizzly = under_pressure and 7 or 5
                if total("MTNK") < want_grizzly then
                    plan.MTNK = { under_pressure and 138 or 124, 750 }
                end
            end
        end
    end

    -- Infantry production (Counter-air Rocketeers, Repair/Oil Engineer, Guard GGI/E1, Scout Dog).
    if has_barracks and not miner_crisis then
        -- Counter-air Rocketeers whenever air threat is seen, or small late wing when rich.
        if has_radar then
            local want_jj = strat.air_active and math.min(6, 2 + strat.air_level)
                or (has_tech and credits >= 3200 and 2 or 0)
            if total("JUMPJET") < want_jj then
                plan.JUMPJET = { strat.air_active and 141 or 110, 650 }
            end
        end

        -- Engineer for neutral Oil Derrick or Repair IFV.
        local need_oil_eng = next(s.oil) ~= nil and total("ENGINEER") == 0
            and strat.armor_n >= 1 and not under_pressure
        local need_repair_eng = has_factory and #s.repair_ifvs == 0 and total("ENGINEER") == 0
            and strat.armor_n >= 2 and (have("FV") >= 2 or (not strat.air_active and have("FV") >= 1))
        if need_oil_eng or need_repair_eng then
            plan.ENGINEER = { need_oil_eng and 131 or 125, 550 }
        end

        -- Cheap early scout/anti-dog screen.
        if total("ADOG") < 1 and not has_tech then
            plan.ADOG = { 121, 250 }
        end

        -- Base guard infantry: prefer Guardian GI (anti-armor + AA) if offered, else GI.
        local ggi_offered = false
        for _, a in ipairs(s.macro_actions) do
            if upper(a.kind) == "PRODUCE" and upper(a.type) == "GGI" then
                ggi_offered = true
                break
            end
        end
        local want_guards = (under_pressure or strat.air_active) and 4 or 2
        if ggi_offered then
            if total("GGI") < want_guards then
                plan.GGI = { (under_pressure or strat.air_active) and 131 or 116, 450 }
            end
        else
            if total("E1") < want_guards then
                plan.E1 = { under_pressure and 126 or 111, 250 }
            end
        end
    end

    -- Soft credit reserve when saving for Battle Lab or urgent power/refinery.
    local reserve = 0
    if plan.GAPOWR and (s.lane_count["BUILDING"] or 0) == 0 and not s.lane_ready["BUILDING"] then
        reserve = 650
    elseif plan.GATECH and (s.lane_count["BUILDING"] or 0) == 0 and not s.lane_ready["BUILDING"]
        and not under_pressure and strat.armor_n >= 3 then
        reserve = 1200
    end

    -- Bid offered produce actions respecting lane readiness, queue caps, and lane cooldowns.
    for _, a in ipairs(s.macro_actions) do
        if upper(a.kind) == "PRODUCE" then
            local t = upper(a.type)
            local lane = resolve_lane(a)
            local spec = plan[t]
            if spec and lane ~= "" then
                local last_lane = mem.lane_cd[lane] or -10000
                if frame - last_lane >= CONFIG.produce_cooldown then
                    local is_struct = (lane == "BUILDING" or lane == "DEFENSE")
                    local cap = is_struct and 1 or (lane == "VEHICLE" and 2 or 1)
                    local lane_busy = (s.lane_count[lane] or 0) >= cap
                        or (is_struct and s.lane_ready[lane])
                    local extra = (not is_struct and t ~= "CMIN" and t ~= "FV" and t ~= "JUMPJET")
                        and reserve or 0
                    if not lane_busy and credits >= (spec[2] + extra) then
                        propose(a, spec[1])
                    end
                end
            end
        end
    end

    -- 4) Repair damaged important structures.
    if credits >= 250 then
        for _, b in ipairs(s.buildings) do
            local bt = upper(b.type)
            local hp = b.health or 100
            local threshold = (bt == "GACNST" or bt == "ATESLA" or bt == "GATECH" or bt == "GAWEAP") and 78 or 60
            if CRITICAL_REPAIR_BUILDINGS[bt] and hp <= threshold then
                local last_b = mem.building_cd[b.id] or -10000
                if frame - last_b >= CONFIG.repair_cooldown then
                    for _, a in ipairs(s.building_actions[b.id] or {}) do
                        if upper(a.kind) == "REPAIR" then
                            local prio = (bt == "GACNST" or bt == "ATESLA" or bt == "GATECH") and 147 or 123
                            propose(a, prio)
                            break
                        end
                    end
                end
            end
        end
    end

    -- 5) Emergency miner recovery: sell a non-essential structure if broke with 0 miners.
    if miner_crisis and (frame - mem.sell_cd >= CONFIG.sell_cooldown) then
        for _, b in ipairs(s.buildings) do
            local bt = upper(b.type)
            local sellable = (bt == "GAPILL")
                or (bt == "GAOREP")
                or (bt == "GAPOWR" and power_margin >= 260 and have("GAPOWR") >= 2)
            if sellable then
                for _, a in ipairs(s.building_actions[b.id] or {}) do
                    if upper(a.kind) == "SELL" then
                        propose(a, 149)
                        return
                    end
                end
            end
        end
    end
end

local function pick_best_move(u, h, orders, kind, gx, gy, s, opts)
    local frame = s.frame
    local age = frame - h.sent
    local cur_d = dist(u.x, u.y, gx, gy)
    local best_a, best_score = nil, -math.huge

    local escape = opts and opts.escape
    local nearby = opts and opts.nearby
    local nearest = opts and opts.nearest or 1000
    local min_gain = opts and opts.min_gain or -100
    local spread_group = opts and opts.spread_group
    local avoid_aa = opts and opts.avoid_aa

    for _, a in ipairs(orders) do
        if upper(a.kind) == kind and a.x and a.y then
            local x, y = a.x, a.y
            local gain = cur_d - dist(x, y, gx, gy)
            if gain >= min_gain then
                local score = 52 + gain * 5.2 + math.min(14, age * 0.08)
                local visited = h.visits[cell_key(x, y)]
                if visited and (frame - visited < 160) then
                    score = score - 22
                end
                if h.dst and h.dst.x == x and h.dst.y == y and age < 90 then
                    score = score - 20
                end

                if escape and nearby and #nearby > 0 then
                    local away = 1000
                    for _, e in ipairs(nearby) do
                        local de = dist(x, y, e.x, e.y)
                        if de < away then away = de end
                    end
                    score = 72 + (away - nearest) * 14 + gain * 1.8
                    if away <= nearest + 0.4 then
                        score = score - 48
                    end
                end

                if spread_group then
                    for _, ally in ipairs(spread_group) do
                        if ally.id ~= u.id and dist(x, y, ally.x, ally.y) < 1.9 then
                            score = score - 5
                        end
                    end
                end

                if avoid_aa then
                    local scanned = 0
                    for _, f in ipairs(s.foes) do
                        scanned = scanned + 1
                        if scanned > MAX_ENEMY_SCAN then break end
                        if f.aa and dist2(x, y, f.x, f.y) < 90.25 then
                            score = score - 26
                        end
                    end
                end

                if score > best_score then
                    best_score = score
                    best_a = a
                end
            end
        end
    end

    return best_a, best_score
end

local function propose_unit_orders(s, strat, propose)
    local frame = s.frame
    local home = strat.home
    local dx, dy = strat.dx, strat.dy

    for _, u in ipairs(s.units) do
        local orders = s.unit_actions[u.id]
        local h = mem.units[u.id]
        if orders and #orders > 0 and h then
            local t = upper(u.type)
            local age = frame - h.sent
            local hp = h.hp or 100
            local in_motion = h.dst and (h.dst.x ~= u.x or h.dst.y ~= u.y)
                and age < 72 and (frame - h.moved < 28)

            -- 1) MCV: deploy immediately or relocate to a valid footprint.
            if u == s.mcv then
                local deployed = false
                for _, a in ipairs(orders) do
                    if upper(a.kind) == "DEPLOY" and age >= 24 then
                        propose(a, 200)
                        deployed = true
                        break
                    end
                end
                if not deployed and not s.yard and age >= CONFIG.mcv_move_cooldown then
                    local best_a, best_p = nil, -math.huge
                    for _, a in ipairs(orders) do
                        if upper(a.kind) == "MOVE" and a.x and a.y then
                            local d = dist(a.x, a.y, home.x, home.y)
                            local visited = h.visits[cell_key(a.x, a.y)]
                            local p = 190 - math.abs(d - 4) * 3.5 - (visited and 30 or 0)
                            if p > best_p then
                                best_p = p
                                best_a = a
                            end
                        end
                    end
                    if best_a then propose(best_a, best_p) end
                end

            -- 2) Chrono Miner: leave auto-harvest alone unless stuck idle or critically endangered.
            elseif t == "CMIN" then
                local danger_enemy = nil
                local nearest2 = 1e6
                if hp <= 50 and (frame - h.hit <= 40) then
                    local scanned = 0
                    for _, f in ipairs(s.foes) do
                        scanned = scanned + 1
                        if scanned > MAX_ENEMY_SCAN then break end
                        if not f.harv and f.c ~= "BUILDING" then
                            local d2 = dist2(u.x, u.y, f.x, f.y)
                            if d2 < nearest2 then
                                nearest2 = d2
                                danger_enemy = f.ref
                            end
                        end
                    end
                end
                local nearest_d = math.sqrt(nearest2)
                if danger_enemy and nearest_d <= 5.5 and age >= CONFIG.move_cooldown then
                    local best_a, best_p = pick_best_move(u, h, orders, "MOVE", home.x, home.y, s, {
                        escape = true,
                        nearby = { danger_enemy },
                        nearest = nearest_d,
                    })
                    if best_a and best_p > 60 then
                        propose(best_a, 118)
                    end
                elseif (frame - h.moved >= CONFIG.harvest_idle_frames) and age >= CONFIG.harvest_cooldown then
                    local best_a, best_d = nil, math.huge
                    for _, a in ipairs(orders) do
                        if upper(a.kind) == "HARVEST" and a.x and a.y then
                            local d = dist(u.x, u.y, a.x, a.y)
                            if d < best_d then
                                best_d = d
                                best_a = a
                            end
                        end
                    end
                    if best_a then propose(best_a, 96) end
                end

            -- 3) Engineer: board IFV for mobile repair, capture oil derrick, or emergency building repair.
            elseif t == "ENGINEER" then
                if age >= 50 then
                    local best_a, best_p = nil, -math.huge
                    local may_board = (#s.repair_ifvs == 0)
                        and ((s.count.FV or 0) >= 2 or (not strat.air_active and (s.count.FV or 0) >= 1))
                        and strat.armor_n >= 2
                    for _, a in ipairs(orders) do
                        local ak = upper(a.kind)
                        if ak == "CAPTURE" and s.oil[a.target] and age >= CONFIG.capture_cooldown then
                            local p = 136 - between(u, s.oil[a.target]) * 1.1
                            if p > best_p then best_a, best_p = a, p end
                        elseif may_board and ak == "BOARD" and age >= CONFIG.board_cooldown then
                            local veh = s.own[a.target]
                            if veh and upper(veh.type) == "FV" and upper(veh.mode) ~= "REPAIR" then
                                local d = between(u, veh)
                                local p = 132 - d * 1.8
                                if d <= 16 and p > best_p then best_a, best_p = a, p end
                            end
                        elseif ak == "ENGINEER_REPAIR" then
                            local b = s.own[a.target]
                            if b and (b.health or 100) <= 45 and between(u, b) <= 10 then
                                local p = 130 - between(u, b) * 2
                                if p > best_p then best_a, best_p = a, p end
                            end
                        end
                    end
                    if best_a then
                        propose(best_a, best_p)
                    elseif next(s.oil) ~= nil and age >= CONFIG.move_cooldown and not in_motion then
                        local nearest_oil, nd = nil, math.huge
                        for _, oil in pairs(s.oil) do
                            local d = between(u, oil)
                            if d < nd then nd, nearest_oil = d, oil end
                        end
                        if nearest_oil and nd <= 36 then
                            local mv, mp = pick_best_move(u, h, orders, "MOVE", nearest_oil.x, nearest_oil.y, s)
                            if mv and mp > 54 then propose(mv, 92) end
                        end
                    end
                end

            -- 4) Repair IFV: stay behind armor column and heal damaged Prism/Mirage/Grizzly tanks.
            elseif t == "FV" and upper(u.mode) == "REPAIR" then
                local anchor = s.prism_center or s.army_center or strat.stage
                local gx = anchor.x - dx * 3.0
                local gy = anchor.y - dy * 3.0
                local nearby = {}
                local nearest2 = 1e6
                local scanned = 0
                for _, f in ipairs(s.foes) do
                    scanned = scanned + 1
                    if scanned > MAX_ENEMY_SCAN then break end
                    if not f.harv and (f.c ~= "BUILDING" or f.hard) then
                        local d2 = dist2(u.x, u.y, f.x, f.y)
                        if d2 < 81 then
                            nearby[#nearby + 1] = f.ref
                            if d2 < nearest2 then nearest2 = d2 end
                        end
                    end
                end
                local nearest = math.sqrt(nearest2)

                local patient = h.target and s.own[h.target]
                local busy_healing = patient and (patient.health or 100) < 95
                    and between(u, patient) <= 9 and nearest >= 4.2 and age < 95

                if nearest <= 4.2 and age >= CONFIG.kite_cooldown then
                    local mv, mp = pick_best_move(u, h, orders, "MOVE", home.x, home.y, s, {
                        escape = true, nearby = nearby, nearest = nearest,
                    })
                    if mv and mp > 55 then propose(mv, 114) end
                elseif not busy_healing and age >= CONFIG.repair_veh_cooldown then
                    local best_rep, best_rp = nil, -math.huge
                    for _, a in ipairs(orders) do
                        if upper(a.kind) == "REPAIR_VEHICLE" then
                            local ally = s.own[a.target]
                            if ally and (ally.health or 100) <= 85 then
                                local at = upper(ally.type)
                                local d = between(u, ally)
                                if d <= 10 then
                                    local role_bonus = (at == "SREF" and 20)
                                        or (at == "MGTK" and 14)
                                        or (at == "MTNK" and 10)
                                        or 4
                                    local p = 104 + role_bonus + (100 - (ally.health or 100)) * 0.25 - d * 2.4
                                    if h.target == a.target and age < 95 then p = p - 40 end
                                    if p > best_rp then best_rp, best_rep = p, a end
                                end
                            end
                        end
                    end
                    if best_rep and best_rp > 78 then
                        propose(best_rep, best_rp)
                    elseif age >= CONFIG.move_cooldown and dist(u.x, u.y, gx, gy) > 3.5 then
                        local mv, mp = pick_best_move(u, h, orders, "MOVE", gx, gy, s)
                        if mv and mp > 56 then propose(mv, 76) end
                    end
                end

            -- 5) Guardian GI / GI: static infantry cover deployed near our defensive perimeter.
            elseif t == "GGI" or t == "E1" then
                local has_move = false
                local deploy_action = nil
                for _, a in ipairs(orders) do
                    local ak = upper(a.kind)
                    if ak == "MOVE" or ak == "ATTACK_MOVE" then
                        has_move = true
                    elseif ak == "DEPLOY" then
                        deploy_action = a
                    end
                end
                if has_move then
                    h.deployed = false
                elseif deploy_action then
                    h.deployed = true
                end

                local close_enemy, close_d = nil, 1000
                local close2 = 1e6
                local scanned = 0
                for _, f in ipairs(s.foes) do
                    scanned = scanned + 1
                    if scanned > MAX_ENEMY_SCAN then break end
                    if not f.harv then
                        local d2 = dist2(u.x, u.y, f.x, f.y)
                        if d2 < close2 then
                            close2 = d2
                            close_enemy = f.ref
                        end
                    end
                end
                if close_enemy then close_d = math.sqrt(close2) end

                local guard_pos = strat.stage
                local dist_guard = dist(u.x, u.y, guard_pos.x, guard_pos.y)

                if deploy_action and age >= CONFIG.deploy_cooldown then
                    if not h.deployed then
                        local should_dig = (dist_guard <= 5.5 and not strat.tactical_mode)
                            or (close_enemy and close_d <= (t == "GGI" and 8.0 or 5.5))
                        if should_dig then
                            propose(deploy_action, 112)
                        end
                    else
                        -- Undeploy only in tactical mode when no enemies are in range.
                        if strat.tactical_mode and (not close_enemy or close_d > 8.5) and age >= 180 then
                            propose(deploy_action, 82)
                        end
                    end
                end

                -- Fire at nearby targets (GGI prioritizes air & vehicles when deployed).
                if age >= CONFIG.attack_cooldown then
                    local best_atk, best_ap = nil, -math.huge
                    for _, a in ipairs(orders) do
                        if upper(a.kind) == "ATTACK" then
                            local f = s.foe_by_id[a.target]
                            if f then
                                local e = f.ref
                                local d = between(u, e)
                                local max_r = (t == "GGI") and 8.5 or 6.0
                                if d <= max_r then
                                    local p = 82 + (100 - (e.health or 100)) * 0.2 - d * 2.2
                                    if t == "GGI" then
                                        if f.air then p = p + 28
                                        elseif f.c == "VEHICLE" then p = p + 18 end
                                    else
                                        if f.c == "INFANTRY" then p = p + 16 end
                                    end
                                    if h.target == e.id and age < CONFIG.same_target_hold then p = p - 45 end
                                    if p > best_ap then best_ap, best_atk = p, a end
                                end
                            end
                        end
                    end
                    if best_atk and best_ap > 68 then
                        propose(best_atk, best_ap)
                    elseif not h.deployed and age >= CONFIG.move_cooldown and not in_motion then
                        local gx, gy = guard_pos.x, guard_pos.y
                        if strat.tactical_mode then
                            gx, gy = strat.push_goal.x, strat.push_goal.y
                        end
                        if dist(u.x, u.y, gx, gy) > 3.5 then
                            local mv, mp = pick_best_move(u, h, orders, "ATTACK_MOVE", gx, gy, s)
                            if mv and mp > 54 then propose(mv, 72) end
                        end
                    end
                end

            -- 6) Prism Tank (SREF): stand-off siege breaker with active kiting and frontline screening.
            elseif t == "SREF" then
                local nearby = {}
                local nearest2 = 1e6
                local scanned = 0
                for _, f in ipairs(s.foes) do
                    scanned = scanned + 1
                    if scanned > MAX_ENEMY_SCAN then break end
                    if not f.harv and not f.air and (f.c ~= "BUILDING" or f.hard) then
                        local d2 = dist2(u.x, u.y, f.x, f.y)
                        if d2 < 100 then
                            nearby[#nearby + 1] = f.ref
                            if d2 < nearest2 then nearest2 = d2 end
                        end
                    end
                end
                local nearest = math.sqrt(nearest2)

                local kite_dist = (hp <= 65) and 5.6 or 4.6
                local need_kite = (nearest <= kite_dist)

                if need_kite and age >= CONFIG.kite_cooldown then
                    local retreat_x, retreat_y = home.x, home.y
                    if s.front_center and dist(s.front_center.x, s.front_center.y, home.x, home.y)
                        < dist(u.x, u.y, home.x, home.y) then
                        retreat_x, retreat_y = s.front_center.x, s.front_center.y
                    end
                    local mv, mp = pick_best_move(u, h, orders, "MOVE", retreat_x, retreat_y, s, {
                        escape = true, nearby = nearby, nearest = nearest, spread_group = s.prisms,
                    })
                    if mv and mp > 62 then
                        propose(mv, 124)
                    end
                elseif age >= CONFIG.attack_cooldown then
                    local best_atk, best_ap = nil, -math.huge
                    local ongoing = h.target and s.enemy[h.target]
                    local keep_shot = ongoing and between(u, ongoing) <= 9.0 and age < CONFIG.same_target_hold

                    for _, a in ipairs(orders) do
                        if upper(a.kind) == "ATTACK" then
                            local f = s.foe_by_id[a.target]
                            if f and not f.air then
                                local e = f.ref
                                local d = between(u, e)
                                local et = f.t
                                local ec = f.c
                                local in_defense = dist(e.x, e.y, home.x, home.y) <= 20
                                local max_r = (strat.pushing or in_defense) and 10.5 or 9.2
                                if d <= max_r then
                                    local p = 88 + (100 - (e.health or 100)) * 0.24 - d * 1.6
                                    if f.hard then p = p + 34
                                    elseif ENEMY_PRODUCTION[et] then p = p + 26
                                    elseif ec == "VEHICLE" and not f.harv then p = p + 24
                                    elseif ENEMY_ECON[et] or ENEMY_POWER[et] then p = p + 20
                                    elseif ec == "INFANTRY" then p = p + 18
                                    elseif ec == "BUILDING" then p = p + 16
                                    else p = p + 8 end

                                    if ongoing and e.id == ongoing.id and age < CONFIG.same_target_hold then
                                        p = p - 48
                                    elseif keep_shot and (ongoing.health or 100) <= 45 then
                                        p = p - 24
                                    end
                                    if p > best_ap then best_ap, best_atk = p, a end
                                end
                            end
                        end
                    end

                    if best_atk and best_ap > 76 then
                        propose(best_atk, best_ap)
                    elseif age >= CONFIG.move_cooldown and not in_motion and not keep_shot then
                        -- Trail behind frontline vanguard when pushing; stay behind cover when staging.
                        local gx, gy
                        if strat.pushing then
                            if s.front_center then
                                local vx, vy = norm_dir(strat.push_goal.x - s.front_center.x,
                                    strat.push_goal.y - s.front_center.y)
                                gx = s.front_center.x - vx * 3.0
                                gy = s.front_center.y - vy * 3.0
                                -- If frontline is already close to goal, move within standoff range of goal.
                                if dist(s.front_center.x, s.front_center.y, strat.push_goal.x, strat.push_goal.y) < 9 then
                                    gx = strat.push_goal.x - vx * 6.5
                                    gy = strat.push_goal.y - vy * 6.5
                                end
                            else
                                gx, gy = strat.push_goal.x, strat.push_goal.y
                            end
                        else
                            if s.closest_home_threat and not strat.army_far_forward then
                                local vx, vy = norm_dir(s.closest_home_threat.x - home.x,
                                    s.closest_home_threat.y - home.y)
                                gx = s.closest_home_threat.x - vx * 6.5
                                gy = s.closest_home_threat.y - vy * 6.5
                            else
                                gx = strat.stage.x - dx * 2.5
                                gy = strat.stage.y - dy * 2.5
                            end
                        end
                        if dist(u.x, u.y, gx, gy) > 3.0 then
                            local mv, mp = pick_best_move(u, h, orders, "ATTACK_MOVE", gx, gy, s, {
                                spread_group = s.prisms,
                            })
                            if mv and mp > 56 then propose(mv, math.min(96, mp)) end
                        end
                    end
                end

            -- 7) Frontline Armor (Mirage Tank & Grizzly Tank): screen Prisms and lead pushes.
            elseif t == "MGTK" or t == "MTNK" or t == "TNKD" or t == "BFRT" or t == "ROBO" then
                local nearby = {}
                local nearest2 = 1e6
                local scanned = 0
                for _, f in ipairs(s.foes) do
                    scanned = scanned + 1
                    if scanned > MAX_ENEMY_SCAN then break end
                    if not f.harv and not f.air and (f.c ~= "BUILDING" or f.hard) then
                        local d2 = dist2(u.x, u.y, f.x, f.y)
                        if d2 < 100 then
                            nearby[#nearby + 1] = f.ref
                            if d2 < nearest2 then nearest2 = d2 end
                        end
                    end
                end
                local nearest = math.sqrt(nearest2)

                local wounded_pull = (hp <= 35) and (frame - h.hit <= 48) and (nearest <= 7.0)
                if wounded_pull and age >= CONFIG.kite_cooldown then
                    local rx, ry = home.x, home.y
                    if #s.repair_ifvs > 0 and between(u, s.repair_ifvs[1]) <= 14 then
                        rx, ry = s.repair_ifvs[1].x, s.repair_ifvs[1].y
                    end
                    local mv, mp = pick_best_move(u, h, orders, "MOVE", rx, ry, s, {
                        escape = true, nearby = nearby, nearest = nearest, spread_group = s.frontline,
                    })
                    if mv and mp > 62 then propose(mv, 116) end
                elseif age >= CONFIG.attack_cooldown then
                    local best_atk, best_ap = nil, -math.huge
                    local ongoing = h.target and s.enemy[h.target]
                    local keep_shot = ongoing and between(u, ongoing) <= 6.5 and age < CONFIG.same_target_hold

                    for _, a in ipairs(orders) do
                        if upper(a.kind) == "ATTACK" then
                            local f = s.foe_by_id[a.target]
                            if f and not f.air then
                                local e = f.ref
                                local d = between(u, e)
                                local et = f.t
                                local ec = f.c
                                local in_defense = dist(e.x, e.y, home.x, home.y) <= 20
                                local max_r = (strat.pushing or in_defense) and 8.5 or 7.0
                                if d <= max_r then
                                    local p = 82 + (100 - (e.health or 100)) * 0.24 - d * 2.0
                                    if t == "MGTK" then
                                        if ec == "VEHICLE" and not f.harv then p = p + 30
                                        elseif ec == "INFANTRY" then p = p + 20
                                        elseif f.hard then p = p + 12
                                        else p = p + 6 end
                                    else
                                        if ec == "VEHICLE" and not f.harv then p = p + 24
                                        elseif f.hard then p = p + 18
                                        elseif ENEMY_PRODUCTION[et] then p = p + 16
                                        elseif ENEMY_POWER[et] or ENEMY_ECON[et] then p = p + 14
                                        elseif ec == "INFANTRY" then p = p - 6
                                        else p = p + 8 end
                                    end

                                    -- Peel bonus: protect Prism Tanks from diving threats!
                                    if s.prism_center and dist(e.x, e.y, s.prism_center.x, s.prism_center.y) <= 6.5 then
                                        p = p + 18
                                    end

                                    if ongoing and e.id == ongoing.id and age < CONFIG.same_target_hold then
                                        p = p - 46
                                    elseif keep_shot and (ongoing.health or 100) <= 40 then
                                        p = p - 24
                                    end
                                    if p > best_ap then best_ap, best_atk = p, a end
                                end
                            end
                        end
                    end

                    if best_atk and best_ap > 72 then
                        propose(best_atk, best_ap)
                    elseif age >= CONFIG.move_cooldown and not in_motion and not keep_shot then
                        local gx, gy
                        -- Newly produced units at home clean up local raids while main army finishes push.
                        local defend_raid = s.closest_home_threat
                            and (not strat.army_far_forward or dist(u.x, u.y, home.x, home.y) <= 18)
                        if defend_raid then
                            gx, gy = s.closest_home_threat.x, s.closest_home_threat.y
                        elseif strat.pushing then
                            gx, gy = strat.push_goal.x, strat.push_goal.y
                            -- Don't run far ahead of our Prism Tanks!
                            if s.prism_center then
                                local vx, vy = norm_dir(gx - s.prism_center.x, gy - s.prism_center.y)
                                local ahead_of_prisms = (u.x - s.prism_center.x) * vx + (u.y - s.prism_center.y) * vy
                                if ahead_of_prisms > 7.5 and nearest > 7.0 then
                                    gx = s.prism_center.x + vx * 3.5
                                    gy = s.prism_center.y + vy * 3.5
                                end
                            end
                        else
                            gx = strat.stage.x + dx * 1.5
                            gy = strat.stage.y + dy * 1.5
                        end
                        if dist(u.x, u.y, gx, gy) > 3.0 then
                            local mv, mp = pick_best_move(u, h, orders, "ATTACK_MOVE", gx, gy, s, {
                                spread_group = s.frontline,
                            })
                            if mv and mp > 54 then propose(mv, math.min(92, mp)) end
                        end
                    end
                end

            -- 8) Combat IFV (FV): Mobile AA & anti-infantry escort.
            elseif t == "FV" then
                local nearby_ground = {}
                local nearest_ground2 = 1e6
                local scanned = 0
                for _, f in ipairs(s.foes) do
                    scanned = scanned + 1
                    if scanned > MAX_ENEMY_SCAN then break end
                    if not f.harv and not f.air and f.c == "VEHICLE" then
                        local d2 = dist2(u.x, u.y, f.x, f.y)
                        if d2 < 81 then
                            nearby_ground[#nearby_ground + 1] = f.ref
                            if d2 < nearest_ground2 then nearest_ground2 = d2 end
                        end
                    end
                end
                local nearest_ground = math.sqrt(nearest_ground2)

                local kite_ground = (hp <= 50) and (nearest_ground <= 5.5) and (#s.air_enemies == 0)
                if kite_ground and age >= CONFIG.kite_cooldown then
                    local mv, mp = pick_best_move(u, h, orders, "MOVE", home.x, home.y, s, {
                        escape = true, nearby = nearby_ground, nearest = nearest_ground,
                    })
                    if mv and mp > 58 then propose(mv, 110) end
                elseif age >= CONFIG.attack_cooldown then
                    local best_atk, best_ap = nil, -math.huge
                    local ongoing = h.target and s.enemy[h.target]
                    for _, a in ipairs(orders) do
                        if upper(a.kind) == "ATTACK" then
                            local f = s.foe_by_id[a.target]
                            if f then
                                local e = f.ref
                                local d = between(u, e)
                                local air = f.air
                                local max_r = air and 13.0 or 8.0
                                if d <= max_r then
                                    local p = 82 + (100 - (e.health or 100)) * 0.22 - d * 1.8
                                    if air then p = p + 50
                                    elseif f.c == "INFANTRY" then p = p + 22
                                    elseif f.hard then p = p + 4
                                    else p = p - 8 end
                                    if ongoing and e.id == ongoing.id and age < CONFIG.same_target_hold then
                                        p = p - 44
                                    end
                                    if p > best_ap then best_ap, best_atk = p, a end
                                end
                            end
                        end
                    end

                    if best_atk and best_ap > 72 then
                        propose(best_atk, best_ap)
                    elseif age >= CONFIG.move_cooldown and not in_motion then
                        local gx, gy
                        -- Chase enemy air threats within interception reach!
                        local closest_air, ad = nil, math.huge
                        for _, ae in ipairs(s.air_enemies) do
                            local d = between(u, ae)
                            if d < ad then ad, closest_air = d, ae end
                        end
                        if closest_air and ad <= 26 then
                            gx, gy = closest_air.x, closest_air.y
                        else
                            local escort = s.prism_center or s.army_center or strat.stage
                            gx = escort.x - dx * 1.5 + (-dy) * 2.0 * h.side
                            gy = escort.y - dy * 1.5 + dx * 2.0 * h.side
                        end
                        if dist(u.x, u.y, gx, gy) > 3.0 then
                            local mv, mp = pick_best_move(u, h, orders, "ATTACK_MOVE", gx, gy, s, {
                                spread_group = s.ifvs,
                            })
                            if mv and mp > 54 then propose(mv, math.min(90, mp)) end
                        end
                    end
                end

            -- 9) Rocketeer (JUMPJET): agile counter-air interceptor and flank harasser.
            elseif t == "JUMPJET" then
                if age >= CONFIG.attack_cooldown then
                    local best_atk, best_ap = nil, -math.huge
                    local ongoing = h.target and s.enemy[h.target]
                    for _, a in ipairs(orders) do
                        if upper(a.kind) == "ATTACK" then
                            local f = s.foe_by_id[a.target]
                            if f then
                                local e = f.ref
                                local d = between(u, e)
                                local air = f.air
                                local et = f.t
                                local max_r = air and 22.0 or 11.0
                                if d <= max_r then
                                    local p = 84 + (100 - (e.health or 100)) * 0.22 - d * 1.5
                                    if air then p = p + 55
                                    elseif f.harv then p = p + 22
                                    elseif ENEMY_POWER[et] then p = p + 18
                                    elseif f.c == "INFANTRY" then p = p + 16
                                    elseif f.aa then p = p - 30
                                    else p = p + 8 end
                                    if ongoing and e.id == ongoing.id and age < CONFIG.same_target_hold then
                                        p = p - 42
                                    end
                                    if p > best_ap then best_ap, best_atk = p, a end
                                end
                            end
                        end
                    end

                    if best_atk and best_ap > 76 then
                        propose(best_atk, best_ap)
                    elseif age >= CONFIG.move_cooldown and not in_motion then
                        local gx, gy
                        local closest_air, ad = nil, math.huge
                        for _, ae in ipairs(s.air_enemies) do
                            local d = between(u, ae)
                            if d < ad then ad, closest_air = d, ae end
                        end
                        if closest_air then
                            gx, gy = closest_air.x, closest_air.y
                        elseif strat.pushing then
                            gx = strat.push_goal.x + (-dy) * 5 * h.side
                            gy = strat.push_goal.y + dx * 5 * h.side
                        else
                            gx = strat.stage.x + (-dy) * 4 * h.side
                            gy = strat.stage.y + dx * 4 * h.side
                        end
                        if dist(u.x, u.y, gx, gy) > 3.5 then
                            local mv, mp = pick_best_move(u, h, orders, "ATTACK_MOVE", gx, gy, s, {
                                avoid_aa = (hp <= 75),
                                spread_group = s.rocketeers,
                            })
                            if mv and mp > 54 then propose(mv, math.min(91, mp)) end
                        end
                    end
                end

            -- 10) Attack Dog (ADOG): early scout & anti-infantry / anti-dog screen.
            elseif t == "ADOG" then
                local nearby_danger = {}
                local nearest_danger2 = 1e6
                local scanned = 0
                for _, f in ipairs(s.foes) do
                    scanned = scanned + 1
                    if scanned > MAX_ENEMY_SCAN then break end
                    if not f.harv and f.c ~= "INFANTRY" and (f.c == "VEHICLE" or f.hard) then
                        local d2 = dist2(u.x, u.y, f.x, f.y)
                        if d2 < 81 then
                            nearby_danger[#nearby_danger + 1] = f.ref
                            if d2 < nearest_danger2 then nearest_danger2 = d2 end
                        end
                    end
                end
                local nearest_danger = math.sqrt(nearest_danger2)

                local best_atk, best_ap = nil, -math.huge
                if age >= CONFIG.attack_cooldown then
                    for _, a in ipairs(orders) do
                        if upper(a.kind) == "ATTACK" then
                            local f = s.foe_by_id[a.target]
                            if f and f.c == "INFANTRY" and not f.air then
                                local e = f.ref
                                local d = between(u, e)
                                if d <= 5.0 then
                                    local p = 94 - d * 3.5
                                    if h.target == e.id and age < 90 then p = p - 45 end
                                    if p > best_ap then best_ap, best_atk = p, a end
                                end
                            end
                        end
                    end
                end

                if best_atk and best_ap > 74 then
                    propose(best_atk, best_ap)
                elseif nearest_danger <= 5.0 and age >= CONFIG.kite_cooldown then
                    local mv, mp = pick_best_move(u, h, orders, "MOVE", home.x, home.y, s, {
                        escape = true, nearby = nearby_danger, nearest = nearest_danger,
                    })
                    if mv and mp > 56 then propose(mv, 92) end
                elseif age >= CONFIG.move_cooldown and not in_motion then
                    local gx, gy
                    if not mem.last_enemy_bldg and frame < 4500 then
                        gx, gy = strat.push_goal.x, strat.push_goal.y
                    else
                        local anchor = s.front_center or strat.stage
                        gx = anchor.x + dx * 4.5 + (-dy) * 3.0 * h.side
                        gy = anchor.y + dy * 4.5 + dx * 3.0 * h.side
                    end
                    if dist(u.x, u.y, gx, gy) > 3.5 then
                        local mv, mp = pick_best_move(u, h, orders, "MOVE", gx, gy, s)
                        if mv and mp > 52 then propose(mv, 68) end
                    end
                end
            end
        end
    end
end

return function(api)
    local frame = api.frame()
    if frame < mem.last_think then
        -- Defensive reset if frame clock ever restarts.
        mem.last_think = frame - CONFIG.think_interval
    end
    -- Long positional games share the same 200M instruction allowance as
    -- short games. Leave queued production and persistent orders running.
    local interval = frame>36000 and 160 or frame>18000 and 64 or CONFIG.think_interval
    if frame - mem.last_think < interval then
        return "wait"
    end
    mem.last_think = frame

    local s = collect_snapshot(api, frame)
    if not mem.home then
        return "wait"
    end

    update_unit_memory(s)
    if s.eco then
        scan_ore(s, api)
    end

    local strat = compute_strategy(s)
    local proposals = {}
    local seq = 0

    local function propose(action, prio)
        if not action or type(action.id) ~= "string" or action.id == "" then return end
        seq = seq + 1
        proposals[seq] = { action = action, prio = prio, seq = seq }
    end

    add_macro_proposals(s, strat, propose)
    propose_unit_orders(s, strat, propose)

    if seq == 0 then
        return "wait"
    end

    table.sort(proposals, function(a, b)
        if a.prio ~= b.prio then return a.prio > b.prio end
        return a.seq < b.seq
    end)

    -- Strict batch assembly: legal offered IDs only, unique actors, unique lanes, bounded size.
    local max_batch = math.min(s.max_orders, CONFIG.max_batch_orders)
    if max_batch < 1 then max_batch = 1 end

    local batch = {}
    local accepted = {}
    local used_ids = {}
    local used_actors = {}
    local used_lanes = {}
    local placed_this_step = false
    local unknown_macro_locked = false

    for i = 1, seq do
        if #batch >= max_batch then break end
        local a = proposals[i].action
        local id = a.id
        local ok = not used_ids[id]
        local ak = upper(a.kind)
        local is_macro = (ak == "PRODUCE" or ak == "PLACE" or ak == "HOLD"
            or ak == "RESUME" or ak == "CANCEL")
        local lane = is_macro and resolve_lane(a) or nil

        if ok and a.unit ~= nil and used_actors[a.unit] then
            ok = false
        end
        if ok and is_macro then
            if ak == "PLACE" and placed_this_step then
                ok = false
            elseif lane == "" then
                if unknown_macro_locked or next(used_lanes) ~= nil then
                    ok = false
                end
            else
                if unknown_macro_locked or used_lanes[lane] then
                    ok = false
                end
            end
        end

        if ok then
            used_ids[id] = true
            if a.unit ~= nil then
                used_actors[a.unit] = true
            end
            if is_macro then
                if ak == "PLACE" then
                    placed_this_step = true
                end
                if lane == "" then
                    unknown_macro_locked = true
                else
                    used_lanes[lane] = true
                end
            end
            batch[#batch + 1] = id
            accepted[#accepted + 1] = a
        end
    end

    if #batch == 0 then
        return "wait"
    end

    -- Commit cooldown and execution memory ONLY for orders actually emitted.
    for _, a in ipairs(accepted) do
        local ak = upper(a.kind)
        if ak == "PLACE" then
            mem.place_cd = frame
            local lane = resolve_lane(a)
            if lane ~= "" then mem.ready_since[lane] = nil end
        elseif ak == "PRODUCE" or ak == "RESUME" or ak == "CANCEL" then
            local lane = resolve_lane(a)
            if lane ~= "" then mem.lane_cd[lane] = frame end
            if ak == "CANCEL" and lane ~= "" then mem.ready_since[lane] = nil end
        elseif ak == "REPAIR" and a.unit then
            mem.building_cd[a.unit] = frame
        elseif ak == "SELL" then
            mem.sell_cd = frame
        end

        if a.unit and mem.units[a.unit] then
            local h = mem.units[a.unit]
            h.sent = frame
            if ak == "ATTACK" or ak == "REPAIR_VEHICLE" or ak == "BOARD" or ak == "CAPTURE" then
                h.target = a.target
                h.dst = nil
            elseif (ak == "MOVE" or ak == "ATTACK_MOVE") and a.x and a.y then
                h.target = nil
                h.dst = { x = a.x, y = a.y }
                h.visits[cell_key(a.x, a.y)] = frame
            elseif ak == "DEPLOY" then
                h.target = nil
                h.dst = nil
                local u = s.own[a.unit]
                if u and (upper(u.type) == "GGI" or upper(u.type) == "E1") then
                    h.deployed = not h.deployed
                end
            end
        end
    end

    if #batch == 1 then
        return batch[1]
    end
    return batch
end
