-- blackout: unconventional Allied sparring bot ("Power-Grid Blackout & Pivot").
--
-- Human-style plan:
--   1) Opening & recon: deploy AMCV, Allied Power -> Barracks -> Refinery ->
--      War Factory -> Airforce Command HQ; scout with Attack Dogs and grab
--      visible neutral Tech Oil Derricks with an early Engineer.
--   2) Power-grid blackout: focus Rocketeers, Harriers/Black Eagles and
--      Grizzlies on enemy power plants (GAPOWR/NAPOWR/NANRCT/YAPOWR) to force
--      Low Power (powered defenses offline, production slowed); an
--      Engineer-in-IFV flanks for capture snipes or mobile repair, and a
--      disguised Spy adds a deeper blackout once Battle Lab is up.
--   3) Adaptive pivot: if scouting/attrition shows heavy static defense, dense
--      AA or superior armor, fall back to Allied macro (2nd Refinery, extra
--      Chrono Miners, 2nd War Factory, Battle Lab, Ore Purifier, Prism/Mirage).
--
-- Tactics are grounded in public human play, not engine internals:
--   https://xwis.net/forums/index.php/topic/62084-yr-players-guide/
--   https://gamefaqs.gamespot.com/pc/914165-command-and-conquer-red-alert-2/faqs/9899
--   https://cnc.fandom.com/wiki/Spy_(Red_Alert_2)
--   https://forums.cncnet.org/topic/12733-what-is-the-build-order-for-soviets-in-red-alert-2-yuris-revenge
-- Verified mechanic notes, limits and authorship: see blackout.md.
--
-- Uses only action IDs offered in the current step; one order per unit and per
-- production lane per step (batch capped at 8); enemy-only infiltrate/disguise;
-- enemy-or-neutral capture; bounded loops and state; safe in tactical mode.

local POWER_TYPES = {
    GAPOWR = 4, -- Allied Power Plant (+200 power, 750 HP)
    NAPOWR = 3, -- Soviet Tesla Reactor (+150 power, 750 HP)
    YAPOWR = 3, -- Yuri Bio Reactor (+150+ power, 700 HP)
    NANRCT = 6, -- Soviet Nuclear Reactor (+2000 power, 1000 HP, explosive)
}

local POWERED_DEFENSE = {
    ATESLA = true, -- Allied Prism Tower (Powered=yes)
    GTGCAN = true, -- French Grand Cannon (Powered=yes)
    NASAM  = true, -- Allied Patriot Missile (Powered=yes)
    TESLA  = true, -- Soviet Tesla Coil (Powered=yes)
    NALASR = true, -- Soviet Sentry Gun (Powered=yes in stock rulesmd.ini)
    NAFLAK = true, -- Soviet Flak Cannon (Powered=yes)
    YAGGUN = true, -- Yuri Gatling Cannon (Powered=yes)
    YAPSYT = true, -- Yuri Psychic Tower (Powered=true)
}

local UNPOWERED_DEFENSE = {
    GAPILL = true, -- Allied Pillbox (Power=0, unpowered)
}

local AA_THREAT = {
    NASAM  = true,
    NAFLAK = true,
    YAGGUN = true,
    FV     = true,
    HTK    = true,
    GATK   = true,
    JUMPJET = true,
}

local ANTI_INF_DEFENSE = {
    GAPILL = true,
    NALASR = true,
    YAGGUN = true,
    ATESLA = true,
    TESLA  = true,
    YAPSYT = true,
    ADOG   = true,
    DOG    = true,
    DESO   = true,
    SNIPE  = true,
}

local INDUSTRY_TYPES = {
    GACNST = 5, NACNST = 5, YACNST = 5,
    GAWEAP = 4, NAWEAP = 4, YAWEAP = 4,
    GAAIRC = 3, AMRADR = 3, NARADR = 3, NAPSIS = 3,
    GATECH = 3, NATECH = 3, YATECH = 3,
}

local ECONOMY_TYPES = {
    GAREFN = true, NAREFN = true, YAREFN = true,
    CMIN = true, HARV = true, SMIN = true,
    GAOREP = true,
}

local CAPTURABLE_PRIORITY = {
    NANRCT = 115,
    GACNST = 112, NACNST = 112, YACNST = 112,
    GAPOWR = 104, NAPOWR = 100, YAPOWR = 100,
    GAWEAP = 98,  NAWEAP = 98,  YAWEAP = 98,
    GAREFN = 92,  NAREFN = 92,  YAREFN = 92,
    GATECH = 90,  NATECH = 90,  YATECH = 90,
    GAAIRC = 86,  AMRADR = 86,  NARADR = 86,
}

local SPYABLE_PRIORITY = {
    NANRCT = 130,
    GAPOWR = 122, NAPOWR = 118, YAPOWR = 118,
    GAREFN = 104, NAREFN = 104, YAREFN = 104,
    GAWEAP = 96,  NAWEAP = 96,  YAWEAP = 96,
    GATECH = 92,  NATECH = 92,  YATECH = 92,
    GAPILE = 80,  NAHAND = 80,  YABRCK = 80,
}

local AIR_UNIT = {
    ORCA = true,
    BEAG = true,
}

local ARMOR_UNIT = {
    MTNK = true,
    SREF = true,
    MGTK = true,
    TNKD = true,
}

local MAX_BATCH_ORDERS = 8
local MAX_ENEMIES_SCAN = 64
local MAX_TERRAIN_ORE  = 64
local MAX_VISITS_UNIT  = 48

local function upper(s)
    return s and string.upper(s) or ""
end

local function dist(ax, ay, bx, by)
    local dx, dy = ax - bx, ay - by
    return math.sqrt(dx * dx + dy * dy)
end

local function dist2(ax, ay, bx, by)
    local dx, dy = ax - bx, ay - by
    return dx * dx + dy * dy
end

local function cell_key(x, y)
    return x * 512 + y
end

local function unit_vec(dx, dy)
    local mag = math.sqrt(dx * dx + dy * dy)
    if mag < 1e-4 then return 1, 0 end
    return dx / mag, dy / mag
end

-- Persistent cross-tick state (only from legal observations; no cached action IDs).
local mem = {
    mode = "blackout",       -- "blackout" -> "eco_pivot" (with temporary strike windows)
    pivot_reason = nil,
    strike_until = -1000,
    home = nil,
    enemy_anchor = nil,
    enemy_power_pos = nil,
    prev_enemy_power_ids = {},
    units = {},              -- own unit alias -> tracking table
    ore = {},
    last_ore_scan = -1000,
    last_macro_frame = -1000,
    last_macro_tick = -1000,
    strike_losses = 0,
    had_strike_units = false,
    flank_sign = 1,
    unloaded_eng_until = -1000,
    dock_nudge_frame = -1000,
    spy_sent_frame = -1000,
}

local function remember_visit(h, x, y, frame)
    if h.visit_count >= MAX_VISITS_UNIT then
        h.visits = {}
        h.visit_count = 0
    end
    local k = cell_key(x, y)
    if not h.visits[k] then
        h.visit_count = h.visit_count + 1
    end
    h.visits[k] = frame
end

local function is_defense(t)
    return POWERED_DEFENSE[t] or UNPOWERED_DEFENSE[t]
end

local function is_combat_enemy(e)
    if e.category == "building" then
        return is_defense(e.type)
    end
    return not ECONOMY_TYPES[e.type]
end

local function update_unit_memory(s)
    -- Detect strike-unit attrition for adaptive pivot decisions and prune stale entries.
    for id, h in pairs(mem.units) do
        if not s.own[id] then
            if h.kind == "FV" or h.kind == "JUMPJET" or AIR_UNIT[h.kind] or h.kind == "ENGINEER" then
                -- Ignore engineer disappearing right after boarding an IFV.
                if not (h.kind == "ENGINEER" and s.repair_count > h.prev_repair_count) then
                    mem.strike_losses = mem.strike_losses + 1
                end
            end
            mem.units[id] = nil
        end
    end

    for _, u in ipairs(s.units) do
        local h = mem.units[u.id]
        if not h then
            mem.flank_sign = -mem.flank_sign
            h = {
                x = u.x,
                y = u.y,
                hp = u.health or 100,
                kind = u.type,
                moved = s.frame,
                hit = -1000,
                sent = -1000,
                target = nil,
                dst = nil,
                side = mem.flank_sign,
                disguised = false,
                prev_repair_count = s.repair_count,
                visits = {},
                visit_count = 0,
            }
            mem.units[u.id] = h
            if u.type == "FV" or u.type == "JUMPJET" or AIR_UNIT[u.type] then
                mem.had_strike_units = true
            end
        else
            h.prev_repair_count = s.repair_count
            if h.x ~= u.x or h.y ~= u.y then
                h.x, h.y, h.moved = u.x, u.y, s.frame
            end
            if u.health and u.health < h.hp then
                h.hit = s.frame
            end
            h.hp = u.health or 100
            h.kind = u.type
        end
    end
end

local function assess_battlefield(s, api)
    -- Anchor home location.
    if s.yard then
        mem.home = { x = s.yard.x + 1, y = s.yard.y + 1 }
    elseif not mem.home and s.mcv then
        mem.home = { x = s.mcv.x, y = s.mcv.y }
    elseif not mem.home and s.center then
        mem.home = { x = s.center.x, y = s.center.y }
    end
    local home = mem.home or s.rally or { x = 50, y = 50 }

    -- Refresh nearby ore cells periodically for Refinery placement.
    if s.cash and s.frame - mem.last_ore_scan >= 120 then
        mem.last_ore_scan = s.frame
        local ore = {}
        for _, cell in ipairs(api.terrain()) do
            if cell.kind == 5 and dist(home.x, home.y, cell.x, cell.y) < 18 then
                ore[#ore + 1] = cell
                if #ore >= MAX_TERRAIN_ORE then break end
            end
        end
        mem.ore = ore
    end

    -- Track enemy power grid, defenses, AA, and base centroid.
    local enemy_defenses = 0
    local enemy_aa = 0
    local enemy_combat = 0
    local enemy_power_now = {}
    local enemy_power_count = 0
    local best_power, best_power_score = nil, -math.huge
    local best_base, best_base_score = nil, -math.huge
    local home_threat = nil
    local home_threat_dist = math.huge

    local scanned = 0
    for _, e in ipairs(s.contacts) do
        scanned = scanned + 1
        if scanned > MAX_ENEMIES_SCAN then break end
        local t = e.type
        if e.category == "building" then
            if is_defense(t) then
                enemy_defenses = enemy_defenses + 1
            end
            if POWER_TYPES[t] then
                enemy_power_now[e.id] = { x = e.x, y = e.y, type = t }
                enemy_power_count = enemy_power_count + 1
                local pscore = POWER_TYPES[t] * 20 - dist(e.x, e.y, home.x, home.y) * 0.4
                if pscore > best_power_score then
                    best_power, best_power_score = e, pscore
                end
            end
            if INDUSTRY_TYPES[t] or POWER_TYPES[t] or ECONOMY_TYPES[t] then
                local bscore = (INDUSTRY_TYPES[t] or 2) * 15 - dist(e.x, e.y, home.x, home.y) * 0.3
                if bscore > best_base_score then
                    best_base, best_base_score = e, bscore
                end
            end
        else
            if not ECONOMY_TYPES[t] then
                enemy_combat = enemy_combat + 1
            end
        end
        if AA_THREAT[t] then
            enemy_aa = enemy_aa + 1
        end
        if is_combat_enemy(e) then
            local hd = dist(e.x, e.y, home.x, home.y)
            if hd < 16 and hd < home_threat_dist then
                home_threat = e
                home_threat_dist = hd
            end
        end
    end

    -- Detect if a previously visible enemy power plant disappeared while we had a nearby unit.
    local power_dropped = false
    for pid, pos in pairs(mem.prev_enemy_power_ids) do
        if not enemy_power_now[pid] then
            for _, u in ipairs(s.units) do
                if dist(u.x, u.y, pos.x, pos.y) <= 10 then
                    power_dropped = true
                    break
                end
            end
        end
        if power_dropped then break end
    end
    mem.prev_enemy_power_ids = enemy_power_now

    if power_dropped then
        mem.strike_until = math.max(mem.strike_until, s.frame + 700)
    end

    if best_power then
        mem.enemy_power_pos = { x = best_power.x, y = best_power.y, frame = s.frame }
    end
    if best_base then
        mem.enemy_anchor = { x = best_base.x, y = best_base.y, frame = s.frame }
    end

    -- Decide adaptive pivot from early blackout pressure to Allied economy + tech scaling.
    if mem.mode == "blackout" then
        local own_combat = #s.armor + #s.ifvs + #s.rocketeers + #s.aircraft
        if enemy_defenses >= 2 then
            mem.mode = "eco_pivot"
            mem.pivot_reason = "static_defenses"
        elseif enemy_aa >= 2 and (#s.rocketeers > 0 or #s.aircraft > 0) then
            mem.mode = "eco_pivot"
            mem.pivot_reason = "heavy_aa"
        elseif enemy_combat >= math.max(5, own_combat + 3) and s.frame >= 2600 then
            mem.mode = "eco_pivot"
            mem.pivot_reason = "outnumbered"
        elseif mem.had_strike_units and mem.strike_losses >= 3 then
            mem.mode = "eco_pivot"
            mem.pivot_reason = "attrition"
        elseif s.frame >= 6500 then
            mem.mode = "eco_pivot"
            mem.pivot_reason = "midgame_scale"
        end
    end

    local rally = s.rally or { x = home.x + 12, y = home.y + 12 }
    local dx, dy = unit_vec(rally.x - home.x, rally.y - home.y)
    local span = math.max(12, dist(home.x, home.y, rally.x, rally.y))

    local goal
    if mem.enemy_power_pos and s.frame - mem.enemy_power_pos.frame < 600 then
        goal = mem.enemy_power_pos
    elseif mem.enemy_anchor and s.frame - mem.enemy_anchor.frame < 600 then
        goal = mem.enemy_anchor
    else
        local sweep = s.frame > 3200 and ((math.floor((s.frame - 3200) / 520) % 3) - 1) * 14 or 0
        goal = {
            x = rally.x + dx * span - dy * sweep,
            y = rally.y + dy * span + dx * sweep,
        }
    end

    local stage = {
        x = home.x + dx * math.min(11, span * 0.55),
        y = home.y + dy * math.min(11, span * 0.55),
    }

    local strike_window = s.frame <= mem.strike_until
    local committed = strike_window
        or (mem.mode == "blackout" and (#s.armor >= 2 or #s.rocketeers >= 2 or #s.ifvs >= 1 or s.frame >= 3800))
        or (mem.mode == "eco_pivot" and (#s.armor >= 4 or #s.prisms >= 2 or s.frame >= 9500))

    return {
        home = home,
        dx = dx,
        dy = dy,
        goal = goal,
        stage = stage,
        home_threat = home_threat,
        enemy_defenses = enemy_defenses,
        enemy_aa = enemy_aa,
        enemy_combat = enemy_combat,
        enemy_power_count = enemy_power_count,
        strike_window = strike_window,
        committed = committed,
    }
end

local function local_threat_at(s, x, y, radius, count_anti_inf)
    local count = 0
    local scanned = 0
    for _, e in ipairs(s.contacts) do
        scanned = scanned + 1
        if scanned > MAX_ENEMIES_SCAN then break end
        if dist(x, y, e.x, e.y) <= radius then
            if count_anti_inf then
                if ANTI_INF_DEFENSE[e.type] or e.category == "vehicle" then
                    count = count + 1
                end
            else
                if is_combat_enemy(e) then
                    count = count + 1
                end
            end
        end
    end
    return count
end

local function local_aa_at(s, x, y, radius)
    local count = 0
    local scanned = 0
    for _, e in ipairs(s.contacts) do
        scanned = scanned + 1
        if scanned > MAX_ENEMIES_SCAN then break end
        if AA_THREAT[e.type] and dist(x, y, e.x, e.y) <= radius then
            count = count + 1
        end
    end
    return count
end

-- Choose at most one macro action (deploy / place / produce / building repair).
local function pick_macro_order(s, plan)
    if not s.cash then return nil end

    -- 1) Deploy AMCV immediately when offered.
    for _, a in ipairs(s.macro.deploy) do
        local u = a.unit and s.own[a.unit] or nil
        if (u == nil or string.find(upper(u.type), "MCV", 1, true)) and not s.yard then
            return a
        end
    end

    -- 2) Place finished buildings intelligently.
    if #s.macro.place > 0 and s.tick - mem.last_macro_tick >= 2 then
        local best_a, best_score = nil, -math.huge
        for _, a in ipairs(s.macro.place) do
            local px, py = a.x + 1, a.y + 1
            local d_home = dist(px, py, plan.home.x, plan.home.y)
            local ahead = (px - plan.home.x) * plan.dx + (py - plan.home.y) * plan.dy
            local score = 120 - d_home * 1.4
            if a.type == "GAREFN" then
                local nearest_ore = 14
                for _, o in ipairs(mem.ore) do
                    local d = dist(px, py, o.x, o.y)
                    if d < nearest_ore then nearest_ore = d end
                end
                score = 135 - nearest_ore * 3.0 - d_home * 0.5
            elseif a.type == "GAWEAP" or a.type == "GAPILE" then
                score = 125 + ahead * 1.8 - d_home * 1.1
            elseif a.type == "GAPOWR" or a.type == "GATECH" or a.type == "GAOREP" then
                -- Tuck power & tech slightly back from the front line.
                score = 125 - ahead * 1.6 - d_home * 1.1
            elseif a.type == "GAPILL" or a.type == "NASAM" then
                score = 128 + ahead * 2.4 - d_home * 1.0
            end
            if score > best_score then
                best_a, best_score = a, score
            end
        end
        if best_a then return best_a end
    end

    -- 3) Repair badly damaged own structures if engine offers wrench repair.
    if #s.macro.repair > 0 and s.cash.credits >= 250 then
        for _, a in ipairs(s.macro.repair) do
            local b = a.unit and s.own[a.unit]
            if b and (b.health or 100) < 60 then
                return a
            end
        end
    end

    if s.tick - mem.last_macro_tick < 2 or s.frame - mem.last_macro_frame < 10 then
        return nil
    end

    local function have(t) return s.count[t] or 0 end
    local function total(t) return (s.count[t] or 0) + (s.queued[t] or 0) end

    local credits = s.cash.credits
    local power_surplus = (s.cash.powerOutput or 0) - (s.cash.powerDrain or 0)
    local has_radar = total("GAAIRC") > 0 or total("AMRADR") > 0
    local owned_radar = have("GAAIRC") > 0 or have("AMRADR") > 0
    local eco = (mem.mode == "eco_pivot")

    -- Desired production table: type -> { priority, min_credits }
    local want = {}

    -- Power discipline: never drop into low power ourselves.
    local power_buffer = eco and 75 or 25
    if total("GAPOWR") == 0 or power_surplus < power_buffer then
        want.GAPOWR = { 145, 800 }
    end

    -- Core opening structures.
    if total("GAPILE") == 0 then want.GAPILE = { 140, 500 } end
    if total("GAREFN") == 0 then want.GAREFN = { 142, 2000 } end
    if have("GAREFN") > 0 and total("GAWEAP") == 0 then want.GAWEAP = { 138, 2000 } end

    -- Airforce Command HQ unlocks Rocketeers (JUMPJET) & Harriers/Black Eagles.
    if have("GAWEAP") > 0 and not has_radar then
        local radar_pri = eco and 112 or 128
        want.GAAIRC = { radar_pri, 1000 }
        want.AMRADR = { radar_pri, 1000 }
    end

    -- Early recon dog & neutral oil derrick engineer.
    if have("GAPILE") > 0 then
        local dog_cap = eco and 2 or 3
        if total("ADOG") < dog_cap then
            want.ADOG = { total("ADOG") == 0 and 126 or 96, 200 }
        end
        if next(s.oil) ~= nil and total("ENGINEER") == 0 and credits >= 500 then
            want.ENGINEER = { 124, 500 }
        end
    end

    -- Core blackout wing: Engineer-IFV + Grizzly + Rocketeers + Harrier/Black Eagle.
    if have("GAWEAP") > 0 then
        -- Always replace lost miner first.
        if total("CMIN") == 0 then
            want.CMIN = { 136, 1400 }
        end

        -- Build an IFV (for Engineer-IFV combo and mobile AA/anti-infantry).
        local ifv_cap = eco and 2 or 3
        if total("FV") < ifv_cap then
            want.FV = { (total("FV") == 0 and 125 or 106), 600 }
        end

        -- Train 1 Engineer for IFV boarding when we have an empty IFV and no repair/taxi IFV yet.
        if have("GAPILE") > 0 and s.repair_count == 0 and total("ENGINEER") == 0
            and have("FV") > 0 and credits >= 600 then
            want.ENGINEER = { 122, 500 }
        end

        -- Grizzly tanks form the ground anvil / frontline distraction.
        local tank_cap = eco and 10 or 5
        if total("MTNK") < tank_cap then
            want.MTNK = { (total("MTNK") < 2 and 120 or 104), 700 }
        end
    end

    -- Air power-snipe wing (Rocketeers + Harriers/Black Eagles) if AA is not oppressive.
    if owned_radar then
        local rock_cap = eco and (plan.enemy_aa >= 2 and 2 or 4) or 5
        if have("GAPILE") > 0 and total("JUMPJET") < rock_cap and plan.enemy_aa < 3 then
            want.JUMPJET = { (total("JUMPJET") < 2 and 123 or 105), 600 }
        end
        local air_cap = eco and (plan.enemy_aa >= 2 and 2 or 4) or 3
        local air_total = total("ORCA") + total("BEAG")
        if air_total < air_cap and plan.enemy_aa < 3 then
            want.BEAG = { 116, 1200 }
            want.ORCA = { 114, 1200 }
        end
    end

    -- Economy pivot & late-game tech scaling when enemy is well-defended.
    if eco then
        -- 2nd Ore Refinery (includes free 2nd Chrono Miner).
        if have("GAWEAP") > 0 and total("GAREFN") < 2 then
            want.GAREFN = { 134, 2000 }
        end
        -- Extra Chrono Miners up to 3 total for sustained Allied macro.
        if have("GAWEAP") > 0 and have("GAREFN") >= 2 and total("CMIN") < 3 then
            want.CMIN = { 127, 1400 }
        end
        -- 2nd War Factory (MultipleFactory=0.8 build-speed discount).
        if have("GAREFN") >= 2 and total("GAWEAP") < 2 and credits >= 2200 then
            want.GAWEAP = { 121, 2000 }
        end
        -- Emergency home defense if enemy pushes our base during pivot.
        if plan.home_threat and have("GAPILE") > 0 and total("GAPILL") < 2 then
            want.GAPILL = { 132, 500 }
        end
        if s.enemy_air > 0 and have("GAPILE") > 0 and total("NASAM") < 1 and power_surplus >= 60 then
            want.NASAM = { 129, 1000 }
        end
        -- Battle Lab -> Ore Purifier (+25% ore), Prism Tanks, Mirage Tanks, Spy blackout.
        if owned_radar and have("GAREFN") >= 2 and total("GATECH") == 0 then
            if power_surplus < 110 then
                want.GAPOWR = { 133, 800 }
            else
                want.GATECH = { 126, 2000 }
            end
        end
        if have("GATECH") > 0 then
            if total("GAOREP") == 0 then
                if power_surplus < 210 then
                    want.GAPOWR = { 131, 800 }
                elseif credits >= 2500 then
                    want.GAOREP = { 125, 2500 }
                end
            end
            if total("SREF") < 6 then
                want.SREF = { 119, 1200 }
            end
            if total("MGTK") < 3 then
                want.MGTK = { 113, 1000 }
            end
            -- Train 1 Spy to black out heavily turtled enemy power grids.
            if have("GAPILE") > 0 and total("SPY") == 0
                and s.frame - mem.spy_sent_frame >= 1800 and credits >= 1200 then
                want.SPY = { 117, 1000 }
            end
        end
    end

    -- Select highest-priority legal produce action whose production lane is free.
    local best_a, best_pri = nil, -math.huge
    for _, a in ipairs(s.macro.produce) do
        local spec = want[a.type]
        if spec and credits >= spec[2] then
            local cat = upper(a.category)
            local lane_busy = (s.lanes[cat] or 0)
            local lane_cap = (cat == "VEHICLE" and have("GAWEAP") >= 2) and 2 or 1
            if cat == "BUILDING" or cat == "DEFENSE" then
                if s.ready_building or lane_busy > 0 then
                    spec = nil
                end
            elseif lane_busy >= lane_cap then
                spec = nil
            end
            if spec and spec[1] > best_pri then
                best_a, best_pri = a, spec[1]
            end
        end
    end
    return best_a
end

-- Score an attack target for a given unit role.
local function score_attack_target(u, e, d, role, plan)
    local t = e.type
    local hp = e.health or 100
    local score = 70 + (100 - hp) * 0.25 - d * 2.0

    if role == "power_air" then
        -- Rocketeers & Harriers prioritize enemy power plants above all else!
        if POWER_TYPES[t] then
            score = score + 45 + POWER_TYPES[t] * 6
        elseif INDUSTRY_TYPES[t] then
            score = score + 22
        elseif ECONOMY_TYPES[t] then
            score = score + 16
        elseif AA_THREAT[t] then
            score = score + (u.type == "JUMPJET" and -18 or 12)
        elseif e.category == "vehicle" then
            score = score + 8
        end
    elseif role == "dog" then
        if e.category == "infantry" and d <= 3.2 then
            score = score + 35 + (t == "ENGINEER" and 25 or t == "SPY" and 25 or 0)
        else
            return -1000
        end
    elseif role == "ifv_combat" then
        if e.category == "aircraft" then
            score = score + 38
        elseif e.category == "infantry" then
            score = score + 24
        elseif POWER_TYPES[t] then
            score = score + 20
        else
            score = score - 12
        end
    elseif role == "armor" then
        if plan.strike_window and POWERED_DEFENSE[t] then
            -- During a blackout window, powered defenses are free kills!
            score = score + 34
        elseif POWER_TYPES[t] then
            score = score + 28 + POWER_TYPES[t] * 3
        elseif e.category == "vehicle" and not ECONOMY_TYPES[t] then
            score = score + 24
        elseif is_defense(t) then
            score = score + 22
        elseif INDUSTRY_TYPES[t] then
            score = score + 18
        elseif ECONOMY_TYPES[t] then
            score = score + 14
        elseif e.category == "infantry" then
            score = score - 6
        end
    end
    return score
end

local function pick_move_offer(u, h, orders, kind, gx, gy, frame, avoid_pos)
    local best_a, best_score = nil, -math.huge
    local cur_d = dist(u.x, u.y, gx, gy)
    for _, a in ipairs(orders) do
        if a.kind == kind and a.x and a.y then
            local next_d = dist(a.x, a.y, gx, gy)
            local gain = cur_d - next_d
            local score = 40 + gain * 6.0
            local v = h.visits[cell_key(a.x, a.y)]
            if v and frame - v < 160 then
                score = score - 22
            end
            if avoid_pos then
                local away = dist(a.x, a.y, avoid_pos.x, avoid_pos.y)
                local cur_away = dist(u.x, u.y, avoid_pos.x, avoid_pos.y)
                score = score + (away - cur_away) * 10.0
                if away <= cur_away + 0.4 then score = score - 35 end
            end
            if score > best_score then
                best_a, best_score = a, score
            end
        end
    end
    return best_a, best_score
end

-- Compute the best single order for one unit (returns action, priority or nil).
local function unit_decision(u, s, plan)
    local orders = s.orders[u.id]
    if not orders then return nil end
    local h = mem.units[u.id]
    if not h then return nil end
    local age = s.frame - h.sent
    local t = u.type

    -- MCV repositioning if spawn cell cannot deploy.
    if string.find(upper(t), "MCV", 1, true) and not s.yard then
        if age < 40 then return nil end
        local a = pick_move_offer(u, h, orders, "move", plan.home.x + 2, plan.home.y + 2, s.frame, nil)
        if a then return a, 148 end
        return nil
    end

    -- Harvesters: only nudge when idle and offered harvest.
    if t == "CMIN" then
        if age < 90 then return nil end
        for _, a in ipairs(orders) do
            if a.kind == "harvest" then return a, 55 end
        end
        return nil
    end

    -- 1) ENGINEER: capture enemy power/key building, capture neutral oil, or board an empty IFV.
    if t == "ENGINEER" then
        if age < 20 then return nil end
        -- Immediate capture priority (especially right after IFV unload!).
        local best_cap, cap_pri = nil, -math.huge
        for _, a in ipairs(orders) do
            if a.kind == "capture" and a.target then
                local e = s.enemy[a.target]
                local n = s.oil[a.target]
                if e then
                    local base_p = CAPTURABLE_PRIORITY[e.type] or 84
                    local p = base_p - dist(u.x, u.y, e.x, e.y) * 1.6
                    if p > cap_pri then best_cap, cap_pri = a, p end
                elseif n then
                    local p = 110 - dist(u.x, u.y, n.x, n.y) * 1.3
                    if p > cap_pri then best_cap, cap_pri = a, p end
                end
            end
        end
        if best_cap then return best_cap, cap_pri end

        -- If not freshly unloaded for a capture, board an empty IFV to form our Engineer-IFV.
        if s.frame > mem.unloaded_eng_until and s.repair_count == 0 then
            local best_b, b_pri = nil, -math.huge
            for _, a in ipairs(orders) do
                if a.kind == "board" and a.target then
                    local veh = s.own[a.target]
                    if veh and veh.type == "FV" and veh.mode ~= "repair" then
                        local p = 118 - dist(u.x, u.y, veh.x, veh.y) * 2.0
                        if p > b_pri then best_b, b_pri = a, p end
                    end
                end
            end
            if best_b then return best_b, b_pri end
        end
        return nil
    end

    -- 2) ENGINEER-IFV (FV with mode == "repair"): dual-role flank/capture taxi & mobile repair!
    if t == "FV" and u.mode == "repair" then
        if age < 18 then return nil end
        local threat_here = local_threat_at(s, u.x, u.y, 7, false)

        -- Find best visible capturable enemy target (power plant or ConYard/War Factory).
        local best_cap_e, cap_e_score = nil, -math.huge
        if mem.mode == "blackout" or plan.strike_window then
            local scanned = 0
            for _, e in ipairs(s.contacts) do
                scanned = scanned + 1
                if scanned > MAX_ENEMIES_SCAN then break end
                local cp = CAPTURABLE_PRIORITY[e.type]
                if cp then
                    local guards = local_threat_at(s, e.x, e.y, 6, true)
                    if guards <= 1 then
                        local sc = cp - dist(u.x, u.y, e.x, e.y) * 1.5 - guards * 22
                        if sc > cap_e_score then
                            best_cap_e, cap_e_score = e, sc
                        end
                    end
                end
            end
        end

        -- Unload right beside a lightly guarded enemy power plant / key building!
        if best_cap_e and (u.health or 100) >= 60 and dist(u.x, u.y, best_cap_e.x, best_cap_e.y) <= 4.6 then
            for _, a in ipairs(orders) do
                if a.kind == "unload" then
                    mem.unloaded_eng_until = s.frame + 260
                    return a, 134
                end
            end
        end

        -- If healthy and we have a lightly guarded target, route along a flank toward it.
        if best_cap_e and (u.health or 100) >= 65 and threat_here <= 1 then
            local d_target = dist(u.x, u.y, best_cap_e.x, best_cap_e.y)
            local gx, gy = best_cap_e.x, best_cap_e.y
            if d_target > 9 then
                -- Wide flank offset perpendicular to home->enemy axis to avoid front-line armor.
                gx = best_cap_e.x - plan.dy * 10 * h.side
                gy = best_cap_e.y + plan.dx * 10 * h.side
            end
            if age >= 28 then
                local mv = pick_move_offer(u, h, orders, "move", gx, gy, s.frame, nil)
                if mv then return mv, 112 end
            end
            return nil
        end

        -- Otherwise (contested / eco_pivot / damaged): act as a free mobile repair vehicle!
        if threat_here >= 2 or (u.health or 100) < 60 then
            local mv = pick_move_offer(u, h, orders, "move", plan.home.x, plan.home.y, s.frame, nil)
            if mv then return mv, 108 end
        end
        local best_rep, rep_pri = nil, -math.huge
        for _, a in ipairs(orders) do
            if a.kind == "repair_vehicle" and a.target then
                local patient = s.own[a.target]
                if patient and (patient.health or 100) <= 85 then
                    local d = dist(u.x, u.y, patient.x, patient.y)
                    if d <= 10 then
                        local p = 104 + (100 - (patient.health or 100)) * 0.3 - d * 2.5
                        if h.target == a.target and age < 95 then p = p - 40 end
                        if p > rep_pri then best_rep, rep_pri = a, p end
                    end
                end
            end
        end
        if best_rep then return best_rep, rep_pri end

        -- Trail slightly behind our armor center.
        if age >= 35 then
            local anchor = s.center or plan.stage
            local gx = anchor.x - plan.dx * 3.5
            local gy = anchor.y - plan.dy * 3.5
            local mv = pick_move_offer(u, h, orders, "move", gx, gy, s.frame, nil)
            if mv then return mv, 66 end
        end
        return nil
    end

    -- 3) SPY: disguise as enemy infantry, avoid dogs, infiltrate enemy power plants!
    if t == "SPY" then
        if age < 18 then return nil end
        -- Nearest enemy dog warning.
        local near_dog, near_dog_d = nil, math.huge
        for _, e in ipairs(s.contacts) do
            if e.type == "ADOG" or e.type == "DOG" then
                local d = dist(u.x, u.y, e.x, e.y)
                if d < near_dog_d then near_dog, near_dog_d = e, d end
            end
        end
        if near_dog and near_dog_d < 6.5 then
            local mv = pick_move_offer(u, h, orders, "move", plan.home.x, plan.home.y, s.frame, near_dog)
            if mv then return mv, 128 end
        end

        -- Disguise first when offered on an enemy non-dog infantry.
        if not h.disguised then
            for _, a in ipairs(orders) do
                if a.kind == "disguise" and a.target then
                    local e = s.enemy[a.target]
                    if e and e.category == "infantry" and e.type ~= "ADOG" and e.type ~= "DOG" then
                        h.disguised = true
                        return a, 126
                    end
                end
            end
        end

        -- Infiltrate strictly enemy buildings, prioritizing power plants for blackout!
        local best_inf, inf_pri = nil, -math.huge
        for _, a in ipairs(orders) do
            if a.kind == "infiltrate" and a.target then
                local e = s.enemy[a.target]
                if e and e.category == "building" then
                    local sp = SPYABLE_PRIORITY[e.type]
                    if sp then
                        local d = dist(u.x, u.y, e.x, e.y)
                        if h.disguised or d <= 5.0 or not near_dog then
                            local p = sp - d * 1.4
                            if p > inf_pri then best_inf, inf_pri = a, p end
                        end
                    end
                end
            end
        end
        if best_inf then
            mem.spy_sent_frame = s.frame
            -- Open strike window when spy closes in on an enemy power plant.
            local tgt = s.enemy[best_inf.target]
            if tgt and POWER_TYPES[tgt.type] and dist(u.x, u.y, tgt.x, tgt.y) <= 4.5 then
                mem.strike_until = math.max(mem.strike_until, s.frame + 900)
            end
            return best_inf, inf_pri
        end

        -- Flank toward enemy power anchor.
        if age >= 30 then
            local target = mem.enemy_power_pos or plan.goal
            local gx = target.x - plan.dy * 12 * h.side
            local gy = target.y + plan.dx * 12 * h.side
            local mv = pick_move_offer(u, h, orders, "move", gx, gy, s.frame, near_dog)
            if mv then return mv, 88 end
        end
        return nil
    end

    -- 4) HARRIERS / BLACK EAGLES (ORCA / BEAG): surgical strikes on enemy power plants.
    if AIR_UNIT[t] then
        if age < 95 then return nil end
        local best_atk, atk_pri = nil, -math.huge
        for _, a in ipairs(orders) do
            if a.kind == "attack" and a.target then
                local e = s.enemy[a.target]
                if e then
                    local aa = local_aa_at(s, e.x, e.y, 7)
                    if aa < 2 or #s.aircraft >= 3 or plan.strike_window then
                        local p = score_attack_target(u, e, dist(u.x, u.y, e.x, e.y) * 0.25, "power_air", plan) - aa * 18
                        if p > atk_pri then best_atk, atk_pri = a, p end
                    end
                end
            end
        end
        if best_atk and atk_pri > 65 then
            return best_atk, atk_pri
        end
        return nil
    end

    -- 5) ROCKETEERS (JUMPJET): flying flankers that snipe power plants & evade AA.
    if t == "JUMPJET" then
        if age < 16 then return nil end
        -- Retreat immediately if taking fire near AA threats.
        local near_aa, aa_d = nil, math.huge
        for _, e in ipairs(s.contacts) do
            if AA_THREAT[e.type] then
                local d = dist(u.x, u.y, e.x, e.y)
                if d < aa_d then near_aa, aa_d = e, d end
            end
        end
        if near_aa and aa_d < 8.0 and ((u.health or 100) < 75 or not plan.strike_window) then
            local mv = pick_move_offer(u, h, orders, "move", plan.home.x, plan.home.y, s.frame, near_aa)
            if mv then return mv, 114 end
        end

        local best_atk, atk_pri = nil, -math.huge
        for _, a in ipairs(orders) do
            if a.kind == "attack" and a.target then
                local e = s.enemy[a.target]
                if e then
                    local d = dist(u.x, u.y, e.x, e.y)
                    if d <= 9.5 then
                        local aa = local_aa_at(s, e.x, e.y, 7)
                        local p = score_attack_target(u, e, d, "power_air", plan) - aa * 22
                        if h.target == e.id and age < 110 then p = p - 35 end
                        if p > atk_pri then best_atk, atk_pri = a, p end
                    end
                end
            end
        end
        if best_atk and atk_pri > 64 then
            return best_atk, atk_pri
        end

        if age >= 26 then
            local target = plan.home_threat or (plan.committed and (mem.enemy_power_pos or plan.goal) or plan.stage)
            local gx, gy = target.x, target.y
            if not plan.home_threat and dist(u.x, u.y, gx, gy) > 9 then
                -- Opposite flank from main ground advance to bypass front defenses.
                gx = gx + plan.dy * 11 * h.side
                gy = gy - plan.dx * 11 * h.side
            end
            local mv = pick_move_offer(u, h, orders, "attack_move", gx, gy, s.frame, near_aa)
                or pick_move_offer(u, h, orders, "move", gx, gy, s.frame, near_aa)
            if mv then return mv, 82 end
        end
        return nil
    end

    -- 6) EMPTY IFV: nudge off factory apron if an unboarded engineer is waiting; otherwise anti-air / anti-infantry escort.
    if t == "FV" then
        if age < 16 then return nil end
        if s.free_engineer and s.repair_count == 0 and s.frame - mem.dock_nudge_frame >= 60
            and dist(u.x, u.y, s.free_engineer.x, s.free_engineer.y) <= 12 then
            local mv = pick_move_offer(u, h, orders, "move", s.free_engineer.x, s.free_engineer.y, s.frame, nil)
            if mv then
                mem.dock_nudge_frame = s.frame
                return mv, 102
            end
        end
        local best_atk, atk_pri = nil, -math.huge
        for _, a in ipairs(orders) do
            if a.kind == "attack" and a.target then
                local e = s.enemy[a.target]
                if e and dist(u.x, u.y, e.x, e.y) <= 8.0 then
                    local p = score_attack_target(u, e, dist(u.x, u.y, e.x, e.y), "ifv_combat", plan)
                    if h.target == e.id and age < 100 then p = p - 35 end
                    if p > atk_pri then best_atk, atk_pri = a, p end
                end
            end
        end
        if best_atk and atk_pri > 62 then return best_atk, atk_pri end
        if age >= 28 then
            local anchor = plan.home_threat or s.center or plan.stage
            local mv = pick_move_offer(u, h, orders, "attack_move", anchor.x, anchor.y, s.frame, nil)
                or pick_move_offer(u, h, orders, "move", anchor.x, anchor.y, s.frame, nil)
            if mv then return mv, 72 end
        end
        return nil
    end

    -- 7) ATTACK DOGS (ADOG): early scouting + anti-infantry / anti-engineer screen.
    if t == "ADOG" then
        if age < 16 then return nil end
        local best_atk, atk_pri = nil, -math.huge
        for _, a in ipairs(orders) do
            if a.kind == "attack" and a.target then
                local e = s.enemy[a.target]
                if e then
                    local p = score_attack_target(u, e, dist(u.x, u.y, e.x, e.y), "dog", plan)
                    if p > atk_pri then best_atk, atk_pri = a, p end
                end
            end
        end
        if best_atk and atk_pri > 75 then return best_atk, atk_pri end
        if age >= 26 then
            local gx, gy = plan.goal.x, plan.goal.y
            if s.center then
                gx = s.center.x + plan.dx * 5 - plan.dy * 4 * h.side
                gy = s.center.y + plan.dy * 5 + plan.dx * 4 * h.side
            end
            local mv = pick_move_offer(u, h, orders, "move", gx, gy, s.frame, nil)
            if mv then return mv, 74 end
        end
        return nil
    end

    -- 8) ARMOR (Grizzly MTNK, Prism SREF, Mirage MGTK, Tank Destroyer TNKD) & GI (E1)
    if ARMOR_UNIT[t] or t == "E1" or t == "GGI" then
        if age < 14 then return nil end
        -- Nearest combat threat for kiting/retreat check.
        local closest, nearest = nil, math.huge
        local scanned = 0
        for _, e in ipairs(s.contacts) do
            scanned = scanned + 1
            if scanned > MAX_ENEMIES_SCAN then break end
            if is_combat_enemy(e) then
                local d = dist(u.x, u.y, e.x, e.y)
                if d < nearest then closest, nearest = e, d end
            end
        end

        -- Pull wounded armor back toward our repair IFV or home.
        local retreat_hp = (t == "SREF" and 55 or 35)
        if ARMOR_UNIT[t] and (u.health or 100) <= retreat_hp and s.frame - h.hit <= 55 and closest and nearest <= 8.5 then
            local safe = s.repairers[1] or plan.home
            local mv = pick_move_offer(u, h, orders, "move", safe.x, safe.y, s.frame, closest)
            if mv then return mv, 110 end
        end

        local range = (t == "SREF" and 10.0) or (t == "MGTK" and 8.0) or (ARMOR_UNIT[t] and 6.2) or 5.5
        local best_atk, atk_pri = nil, -math.huge
        for _, a in ipairs(orders) do
            if a.kind == "attack" and a.target then
                local e = s.enemy[a.target]
                if e then
                    local d = dist(u.x, u.y, e.x, e.y)
                    if d <= range then
                        local p = score_attack_target(u, e, d, "armor", plan)
                        if h.target == e.id and age < 110 then p = p - 38 end
                        if p > atk_pri then best_atk, atk_pri = a, p end
                    end
                end
            end
        end
        if best_atk and atk_pri > 62 then
            return best_atk, atk_pri
        end

        if age >= 24 then
            local target = plan.home_threat or (plan.committed and plan.goal or plan.stage)
            local mv = pick_move_offer(u, h, orders, "attack_move", target.x, target.y, s.frame, nil)
                or pick_move_offer(u, h, orders, "move", target.x, target.y, s.frame, nil)
            if mv then return mv, 78 end
        end
    end

    return nil
end

return function(api)
    local tick = api.tick()
    local frame = api.frame()
    local cash = api.economy()
    local units = api.units()
    local buildings = api.buildings()
    local contacts = api.enemies()
    local rally = api.rally()
    local lim = api.limits()
    local max_orders = math.min((lim and lim.maxOrdersPerStep) or 1, MAX_BATCH_ORDERS)
    if max_orders < 1 then max_orders = 1 end

    local s = {
        tick = tick,
        frame = frame,
        cash = cash,
        rally = rally,
        units = units,
        buildings = buildings,
        contacts = contacts,
        own = {},
        enemy = {},
        oil = {},
        count = {},
        queued = {},
        lanes = {},
        ready_building = false,
        yard = nil,
        mcv = nil,
        armor = {},
        prisms = {},
        ifvs = {},
        repairers = {},
        repair_count = 0,
        rocketeers = {},
        aircraft = {},
        free_engineer = nil,
        enemy_air = 0,
        center = nil,
        macro = { deploy = {}, place = {}, produce = {}, repair = {} },
        orders = {},
    }

    local function register_own(obj)
        s.own[obj.id] = obj
        if obj.type then
            s.count[obj.type] = (s.count[obj.type] or 0) + 1
        end
    end

    for _, b in ipairs(buildings) do
        register_own(b)
        if b.type == "GACNST" then s.yard = b end
    end

    local cx, cy, cn = 0, 0, 0
    for _, u in ipairs(units) do
        register_own(u)
        local t = u.type
        if t == "AMCV" then
            s.mcv = u
        elseif t == "FV" then
            s.ifvs[#s.ifvs + 1] = u
            if u.mode == "repair" then
                s.repairers[#s.repairers + 1] = u
                s.repair_count = s.repair_count + 1
            end
        elseif t == "ENGINEER" then
            s.free_engineer = u
        elseif t == "JUMPJET" then
            s.rocketeers[#s.rocketeers + 1] = u
        elseif AIR_UNIT[t] then
            s.aircraft[#s.aircraft + 1] = u
        elseif ARMOR_UNIT[t] then
            s.armor[#s.armor + 1] = u
            if t == "SREF" then s.prisms[#s.prisms + 1] = u end
            cx, cy, cn = cx + u.x, cy + u.y, cn + 1
        end
    end
    if cn > 0 then
        s.center = { x = cx / cn, y = cy / cn }
    end

    for _, e in ipairs(contacts) do
        s.enemy[e.id] = e
        if e.category == "aircraft" then s.enemy_air = s.enemy_air + 1 end
    end

    for _, nb in ipairs(api.neutral_buildings()) do
        if nb.type == "CAOILD" then
            s.oil[nb.id] = nb
        end
    end

    for _, p in ipairs(api.production()) do
        local cat = upper(p.category)
        local typ = upper(p.type)
        local st = upper(p.state)
        local queued = tonumber(p.queued) or 0
        local ready = (st == "READY" or st == "COMPLETE" or st == "DONE")
        if ready and (cat == "BUILDING" or cat == "DEFENSE" or cat == "") then
            s.ready_building = true
        end
        local n = queued + (st == "QUEUED" and 0 or 1)
        if typ ~= "" then s.queued[typ] = (s.queued[typ] or 0) + n end
        if cat ~= "" then s.lanes[cat] = (s.lanes[cat] or 0) + n end
    end

    -- Bucket legal offers in a single bounded pass per action kind.
    for _, kind in ipairs({ "deploy", "place", "produce", "repair" }) do
        s.macro[kind] = api.actions(kind)
    end
    for _, kind in ipairs({
        "attack", "move", "attack_move", "board", "unload",
        "capture", "disguise", "infiltrate", "repair_vehicle", "harvest"
    }) do
        for _, a in ipairs(api.actions(kind)) do
            if a.unit and s.own[a.unit] then
                local list = s.orders[a.unit]
                if not list then
                    list = {}
                    s.orders[a.unit] = list
                end
                list[#list + 1] = a
            end
        end
    end

    update_unit_memory(s)
    local plan = assess_battlefield(s, api)

    -- Build a strictly legal, deduplicated batch up to max_orders.
    local batch = {}
    local used_actor = {}

    local function commit(a)
        if #batch >= max_orders then return false end
        if a.unit then
            if used_actor[a.unit] then return false end
            used_actor[a.unit] = true
        end
        batch[#batch + 1] = a.id
        if a.kind == "deploy" or a.kind == "place" or a.kind == "produce" or a.kind == "repair" then
            mem.last_macro_frame = frame
            mem.last_macro_tick = tick
        end
        local h = a.unit and mem.units[a.unit]
        if h then
            h.sent = frame
            h.target = a.target
            if a.kind == "move" or a.kind == "attack_move" then
                h.dst = { x = a.x, y = a.y }
                remember_visit(h, a.x, a.y, frame)
            else
                h.dst = nil
            end
        end
        return true
    end

    -- Priority 1: at most one macro order per step (never collides on production category).
    local macro_order = pick_macro_order(s, plan)
    if macro_order then
        commit(macro_order)
    end

    -- Priority 2: score per-unit intents and emit the top distinct unit orders.
    if #batch < max_orders then
        local candidates = {}
        for _, u in ipairs(units) do
            if not used_actor[u.id] then
                local a, pri = unit_decision(u, s, plan)
                if a and pri then
                    candidates[#candidates + 1] = { action = a, pri = pri }
                end
            end
        end
        table.sort(candidates, function(x, y) return x.pri > y.pri end)
        for _, item in ipairs(candidates) do
            if #batch >= max_orders then break end
            commit(item.action)
        end
    end

    if #batch == 0 then return "wait" end
    if #batch == 1 then return batch[1] end
    return batch
end
