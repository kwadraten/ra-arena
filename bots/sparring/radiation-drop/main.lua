-- radiation-drop: Iraq DESO/HTK flank drop with a normal Soviet macro fallback.
--
-- The drop is the real YR tactic: a Flak Track (HTK) carries Iraqi Desolators
-- (DESO), drives wide around the main ground fight, stops, unloads and
-- deploys them.  Deployed Desolators make overlapping radiation fields that
-- kill infantry and melt light vehicles.  They do not damage buildings, so
-- the drop is aimed at soft targets / production chokepoints, while ordinary
-- ground units press the front and keep the enemy from turning on the track.
--
-- All commands are selected from the current api.actions(kind) offers.  The
-- script never invents a board/unload/deploy order and never assumes a fixed
-- passenger count.  If Iraq/DESO or a transport is unavailable, the same
-- macro and attack code keeps playing as an ordinary Soviet bot.
--
-- B2 (XTN04T2.MAP) is the intended sparring map: spawn 0 is at (89,124),
-- spawn 1 at (93,58), rally (88,88).  Nothing below hard-codes those
-- numbers; they only explain why the flank logic is biased across the
-- base-to-rally axis.

local PROFILE = {
    -- Soviet full-game opening.  NAHAND is early for conscript defence;
    -- NARADR unlocks DESO; NAWEAP unlocks HTK.
    build_order = { "NAPOWR", "NAHAND", "NAREFN", "NAWEAP", "NARADR", "NAREFN" },
    extra_power_at = 20,
    max_power_plants = 3,

    -- Keep only a small queue per type so a 600-credit DESO order cannot
    -- reserve the whole treasury while the base is still being built.
    -- HTNK is the retail Rhino; "RHINO" is not a rules ID.
    train_cap = { E2 = 8, HTK = 2, DESO = 5, HTNK = 6 },
    max_outstanding = { E2 = 2, HTK = 1, DESO = 2, HTNK = 1 },
    cost = { E2 = 100, HTK = 500, DESO = 600, HTNK = 900 },

    -- Desolators are slow and expensive.  Two is already a useful bomb;
    -- four or five make a genuinely overlapping field.  The track waits a
    -- short while for stragglers, then leaves with what it has.
    drop_min = 2,
    drop_good = 4,
    load_grace_frames = 900,
    board_cd = 150,
    unload_safe_radius = 8,
    hazard_radius = 9,
    hazard_frames = 1800,
    emergency_hp = 22,
    order_cd = 18,
    track_cd = 5,
    macro_cd = 2,
}

local function upper(s)
    return s and string.upper(s) or ""
end

local function has(s, needle)
    return s ~= nil and string.find(s, needle, 1, true) ~= nil
end

local function d2(ax, ay, bx, by)
    local dx, dy = ax - bx, ay - by
    return dx * dx + dy * dy
end

local function dist(ax, ay, bx, by)
    return math.sqrt(d2(ax, ay, bx, by))
end

local function clamp(v, lo, hi)
    if v < lo then return lo end
    if v > hi then return hi end
    return v
end

local function is_mcv(t)
    return t ~= nil and has(t, "MCV")
end

local function is_harvester(t)
    return t ~= nil and (has(t, "MIN") or has(t, "HARV"))
end

local function building_value(t)
    if has(t, "REFN") or has(t, "WEAP") or has(t, "HAND")
        or has(t, "RADR") or has(t, "POWR") or has(t, "CNST") then
        return 8
    end
    return 3
end

local function enemy_value(e)
    local cat = upper(e.category)
    local t = upper(e.type)
    if cat == "INFANTRY" then
        -- Desolators are primarily an anti-infantry weapon.
        return 18
    elseif cat == "VEHICLE" then
        return 8
    elseif cat == "BUILDING" then
        return building_value(t)
    elseif cat == "AIRCRAFT" then
        return 2
    elseif cat == "NAVAL" then
        return 2
    end
    return 1
end

local function is_soft(e)
    local cat = upper(e.category)
    return cat == "INFANTRY" or cat == "VEHICLE"
end

local State = {
    track = nil,
    loaded = false,
    aboard = 0,
    boarded_ids = {},
    first_board = nil,
    unloading = false,
    unload_frame = nil,
    drop_origin = nil,
    target = nil,
    side = 1,
    goal = nil,
    last_track = nil,
    last_progress = 0,
    stuck_flips = 0,
    deployed = {},
    spent = {},
    hazard = nil,
    enemy_center = nil,
    enemy_frame = nil,
    base_center = nil,
    forward = { x = 0, y = -1 },
    last_order = {},
    visits = {},
    macro_hold = 0,
    mcv_need_move = false,
    mcv_last_deploy = 0,
    drop_done_until = 0,
    last_target_eval = -1000,
    last_log = -10000,
}

return function(api)
    local tick = api.tick()
    local frame = api.frame()
    local limits = api.limits() or {}
    local maxCoord = tonumber(limits.maxCellCoordinate) or 511
    local budget = tonumber(limits.maxOrdersPerStep) or 1
    budget = math.min(budget, 12)
    if budget < 1 then budget = 1 end

    local units = api.units() or {}
    local buildings = api.buildings() or {}
    local enemies = api.enemies() or {}
    local production = api.production() or {}
    local economy = api.economy()
    local rally = api.rally()
    local actions = api.actions() or {}

    local own, ownB = {}, {}
    local count, inflight, busy_cat = {}, {}, {}
    local desos, htk, ground, miners, mcv = {}, {}, {}, {}, nil
    local base_sx, base_sy, base_n = 0, 0, 0

    local function add_type(t, n)
        t = upper(t)
        if t ~= "" then count[t] = (count[t] or 0) + n end
    end

    for _, u in ipairs(units) do
        own[u.id] = u
        local t = upper(u.type)
        add_type(t, 1)
        if t == "DESO" then
            desos[#desos + 1] = u
        elseif t == "HTK" then
            htk[#htk + 1] = u
        elseif is_mcv(t) then
            if mcv == nil then mcv = u end
        elseif is_harvester(t) then
            miners[#miners + 1] = u
        else
            ground[#ground + 1] = u
        end
    end

    for _, b in ipairs(buildings) do
        ownB[b.id] = b
        add_type(b.type, 1)
        base_sx, base_sy, base_n = base_sx + b.x, base_sy + b.y, base_n + 1
    end

    local ready_building = false
    for _, p in ipairs(production) do
        local cat = upper(p.category)
        local typ = upper(p.type)
        local state = upper(p.state)
        local progress = tonumber(p.progress) or 0
        local queued = tonumber(p.queued) or 0
        local ready = state == "READY" or state == "COMPLETE" or state == "DONE"
            or (state == "" and progress >= 1)
        if ready then
            if cat == "BUILDING" then ready_building = true end
        else
            if typ ~= "" then inflight[typ] = (inflight[typ] or 0) + 1 end
            if cat ~= "" then busy_cat[cat] = (busy_cat[cat] or 0) + 1 end
        end
        if queued > 0 and typ ~= "" then
            inflight[typ] = (inflight[typ] or 0) + queued
            if cat ~= "" then busy_cat[cat] = (busy_cat[cat] or 0) + queued end
        end
    end

    local base = nil
    if base_n > 0 then
        base = { x = base_sx / base_n, y = base_sy / base_n }
    elseif mcv then
        base = { x = mcv.x, y = mcv.y }
    elseif #units > 0 then
        local sx, sy = 0, 0
        for _, u in ipairs(units) do sx, sy = sx + u.x, sy + u.y end
        base = { x = sx / #units, y = sy / #units }
    end
    if base then State.base_center = base end

    local enemy_by_id, enemy_sx, enemy_sy, enemy_n = {}, 0, 0, 0
    local soft_n = 0
    for _, e in ipairs(enemies) do
        enemy_by_id[e.id] = e
        if is_soft(e) then
            enemy_sx, enemy_sy, enemy_n = enemy_sx + e.x, enemy_sy + e.y, enemy_n + 1
            soft_n = soft_n + 1
        end
    end
    if enemy_n == 0 then
        for _, e in ipairs(enemies) do
            if upper(e.category) == "BUILDING" then
                enemy_sx, enemy_sy, enemy_n = enemy_sx + e.x, enemy_sy + e.y, enemy_n + 1
            end
        end
    end
    local enemy_center = enemy_n > 0 and { x = enemy_sx / enemy_n, y = enemy_sy / enemy_n } or nil
    if enemy_center then
        State.enemy_center = enemy_center
        State.enemy_frame = frame
    else
        enemy_center = State.enemy_center
    end

    -- Keep the base-to-rally vector.  On B2 this points from the lower start
    -- toward the upper start, but it is recomputed from the public rally.
    if base then
        local dx, dy
        if rally then
            dx, dy = rally.x - base.x, rally.y - base.y
        elseif enemy_center then
            dx, dy = enemy_center.x - base.x, enemy_center.y - base.y
        else
            dx, dy = 0, -1
        end
        local len = math.sqrt(dx * dx + dy * dy)
        if len > 3 then
            State.forward = { x = dx / len, y = dy / len }
        end
    end
    local forward = State.forward

    -- Ground direction: defend the base if it is threatened, otherwise
    -- press the visible enemy centre, otherwise push through the rally.
    local base_threat, threat_target, threat_d = false, nil, math.huge
    if base then
        for _, e in ipairs(enemies) do
            local dd = d2(base.x, base.y, e.x, e.y)
            if dd <= 20 * 20 then
                base_threat = true
                if dd < threat_d then threat_d, threat_target = dd, e end
            end
        end
    end
    local ground_goal = nil
    if base_threat and threat_target then
        ground_goal = { x = threat_target.x, y = threat_target.y }
    elseif enemy_center then
        ground_goal = { x = enemy_center.x, y = enemy_center.y }
    else
        local anchor = rally or base
        if anchor then
            ground_goal = {
                x = clamp(anchor.x + forward.x * 20, 0, maxCoord),
                y = clamp(anchor.y + forward.y * 20, 0, maxCoord),
            }
        end
    end

    -- ---------------------------------------------------------------- orders
    local orders, used = {}, {}
    local function push(a, key)
        if not a or not a.id or #orders >= budget then return false end
        key = key or a.unit or ("order:" .. a.id)
        if used[key] then return false end
        used[key] = true
        orders[#orders + 1] = a.id
        State.last_order[key] = frame
        return true
    end

    local function may_order(key, cd)
        local last = State.last_order[key]
        return last == nil or frame - last >= cd
    end

    -- ---------------------------------------------------------------- macro
    local produces = api.actions("produce") or {}
    local places = api.actions("place") or {}
    local repairs = api.actions("repair") or {}
    local harvests = api.actions("harvest") or {}
    local deploys = api.actions("deploy") or {}
    local board_actions = api.actions("board") or {}
    local unload_actions = api.actions("unload") or {}

    local function find_produce(typ, cat)
        typ, cat = upper(typ), upper(cat)
        for _, a in ipairs(produces) do
            if upper(a.type) == typ and (cat == "" or upper(a.category) == cat) then
                return a
            end
        end
        return nil
    end

    local function available_type(typ)
        return find_produce(typ, "") ~= nil
    end

    local function choose_place()
        if #places == 1 then return places[1] end
        local bx, by = 88, 88
        if base then bx, by = base.x, base.y end
        local best, best_score = nil, math.huge
        for _, a in ipairs(places) do
            if a.x and a.y then
                local dd = dist(a.x, a.y, bx, by)
                -- A loose ring leaves room for the next foundation.
                local score = math.abs(dd - 7) * 7 + dd * 0.4
                local t = upper(a.type)
                if t == "NAWEAP" then
                    score = score - ((a.x - bx) * forward.x + (a.y - by) * forward.y) * 2.5
                end
                if score < best_score then best, best_score = a, score end
            end
        end
        return best or places[1]
    end

    local function choose_train()
        local function outstanding(t)
            return (count[t] or 0) + (inflight[t] or 0)
        end
        local function can(t, cap)
            if not available_type(t) then return false end
            if outstanding(t) >= cap then return false end
            if (inflight[t] or 0) >= (PROFILE.max_outstanding[t] or 1) then return false end
            if economy and economy.credits < (PROFILE.cost[t] or 0) then return false end
            return true
        end

        if (count["NAHAND"] or 0) == 0 then return nil end

        -- Before the factory and radar exist, conscripts are the only
        -- inexpensive defence and the only way to keep ground pressure.
        if (count["NAWEAP"] or 0) == 0 or (count["NARADR"] or 0) == 0 then
            if can("E2", 5) then return "E2" end
            return nil
        end

        if can("HTK", PROFILE.train_cap.HTK) then return "HTK" end
        if can("DESO", PROFILE.train_cap.DESO) then return "DESO" end
        if can("HTNK", PROFILE.train_cap.HTNK) then return "HTNK" end
        if can("E2", PROFILE.train_cap.E2) then return "E2" end
        return nil
    end

    local pick_move
    local function note_visit(actor, a)
        if actor and a and a.x and a.y then
            State.visits[actor.id .. "|" .. a.x .. "," .. a.y] = frame
        end
    end

    local function macro_action()
        -- 1) Deploy the MCV as soon as the engine offers it.  If the offer
        -- returns after a short wait, the foundation was refused; move to
        -- another cell before trying again.  B2's lower start needs this.
        local mcv_deploy = nil
        for _, a in ipairs(deploys) do
            local u = a.unit and own[a.unit] or nil
            local t = upper(u and u.type or a.type)
            if is_mcv(t) then mcv_deploy = a; break end
        end
        if #buildings == 0 and mcv then
            if mcv_deploy and not State.mcv_need_move then
                State.mcv_need_move = true
                State.mcv_last_deploy = frame
                State.macro_hold = tick + 6
                return mcv_deploy, true
            end
            if tick >= State.macro_hold and mcv_deploy and State.mcv_need_move then
                -- The deployment offer came back: that spot is unusable.
                local goal = rally or { x = mcv.x, y = mcv.y - 8 }
                local a = pick_move(api, mcv, goal, "move", nil, own)
                if a then
                    note_visit(mcv, a)
                    State.mcv_need_move = false
                    State.macro_hold = tick + 3
                    return a, true
                end
            end
            -- No offer for a long time can mean the deploy is animating, so
            -- wait rather than cancel it.  Only a repeated offer proves the
            -- foundation was refused.
            if tick >= State.macro_hold and not mcv_deploy
                and frame - (State.mcv_last_deploy or 0) > 400 then
                local goal = rally or { x = mcv.x, y = mcv.y - 8 }
                local a = pick_move(api, mcv, goal, "move", nil, own)
                if a then
                    note_visit(mcv, a)
                    State.mcv_need_move = false
                    State.macro_hold = tick + 3
                    return a, true
                end
            end
        end

        -- 2) Place the finished building before starting another.
        if #places > 0 and tick >= State.macro_hold then
            return choose_place(), false
        end

        -- 3) One construction order at a time.
        if tick >= State.macro_hold and not ready_building
            and (busy_cat["BUILDING"] or 0) == 0 then
            for _, want in ipairs(PROFILE.build_order) do
                if (count[want] or 0) == 0 then
                    local a = find_produce(want, "BUILDING")
                    if a then return a, false end
                end
            end
            if economy and economy.powerDrain > economy.powerOutput - PROFILE.extra_power_at
                and (count["NAPOWR"] or 0) < PROFILE.max_power_plants then
                local a = find_produce("NAPOWR", "BUILDING")
                if a then return a, false end
            end
        end

        -- 4) Production, within the small per-type queue caps.
        if tick >= State.macro_hold then
            local want = choose_train()
            if want then
                local a = find_produce(want, "")
                if a then return a, false end
            end
        end

        -- 5) Repair badly damaged buildings.
        if #repairs > 0 then
            for _, b in ipairs(buildings) do
                if (b.health or 100) < 45 then
                    for _, a in ipairs(repairs) do
                        if a.unit == b.id then return a, false end
                    end
                end
            end
        end

        -- 6) Keep idle miners working when nothing else is pending.
        for _, a in ipairs(harvests) do
            if may_order(a.unit or "?", PROFILE.order_cd) then
                return a, false
            end
        end
        return nil, false
    end

    -- --------------------------------------------------------------- movement
    pick_move = function(api_, actor, goal, mode, avoid, own_)
        if not actor or not goal then return nil end
        local row = nil
        for _, a in ipairs(actions) do
            if a.unit == actor.id then
                row = row or {}
                row[#row + 1] = a
            end
        end
        if not row then return nil end
        local best, best_score = nil, -math.huge
        for _, a in ipairs(row) do
            local ok = false
            if mode == "attack_move" then
                ok = a.kind == "attack_move"
            else
                ok = a.kind == "move" or a.kind == "attack_move"
            end
            if ok and a.x and a.y then
                local start = d2(actor.x, actor.y, goal.x, goal.y)
                local finish = d2(a.x, a.y, goal.x, goal.y)
                local progress = start - finish
                local key = actor.id .. "|" .. a.x .. "," .. a.y
                local visited = State.visits[key]
                local recent = visited and frame - visited < 260 and 1 or 0
                local score = progress * 20 - recent * 8
                if avoid then
                    local away = dist(a.x, a.y, avoid.x, avoid.y)
                    if away < 10 then score = score - (10 - away) * 25 end
                end
                if mode ~= "attack_move" and a.kind == "attack_move" then
                    score = score - 2
                end
                if score > best_score then best, best_score = a, score end
            end
        end
        if not best then return nil end
        local start = d2(actor.x, actor.y, goal.x, goal.y)
        local finish = d2(best.x, best.y, goal.x, goal.y)
        if finish >= start - 1 and best_score < 4 then return nil end
        return best
    end

    local macro, critical = macro_action()
    if macro then
        if critical then return macro.id end
        push(macro, macro.kind == "produce" and ("prod:" .. upper(macro.category or macro.type))
            or macro.kind == "place" and "place"
            or macro.unit or ("macro:" .. macro.id))
        if macro.kind == "produce" or macro.kind == "place" then
            State.macro_hold = tick + PROFILE.macro_cd
        end
    end

    -- ------------------------------------------------------------- drop state
    for _, u in ipairs(desos) do
        if State.deployed[u.id] and ownB[u.id] == nil then
            -- It is still a live deployed source; use the action only when
            -- it is safe to stop refreshing the field.
            local own_close = false
            for _, o in ipairs(units) do
                if o.id ~= u.id and not State.spent[o.id]
                    and d2(o.x, o.y, u.x, u.y) <= 6 * 6 then
                    own_close = true
                    break
                end
            end
            local enemy_close = false
            for _, e in ipairs(enemies) do
                if d2(e.x, e.y, u.x, u.y) <= 8 * 8 then
                    enemy_close = true
                    break
                end
            end
            if own_close and not enemy_close and frame - State.deployed[u.id] > 240
                and frame - State.deployed[u.id] < 4000 then
                for _, a in ipairs(deploys) do
                    if a.unit == u.id and upper(a.type) == "DESO" then
                        push(a, u.id)
                        State.deployed[u.id] = nil
                        State.spent[u.id] = true
                        break
                    end
                end
            end
        end
    end

    local mobile_desos = {}
    for _, u in ipairs(desos) do
        if not State.spent[u.id] then mobile_desos[#mobile_desos + 1] = u end
    end

    -- Pick a transport only when there is a Desolator to put in it.
    local deso_available = (count["DESO"] or 0) + (inflight["DESO"] or 0)
    if State.track and not own[State.track] then
        if #htk == 1 then
            State.track = htk[1].id
        else
            State.track = nil
            State.loaded = false
            State.aboard = 0
            State.boarded_ids = {}
            State.first_board = nil
        end
    end
    if not State.track and deso_available > 0 and #htk > 0 and frame >= State.drop_done_until then
        -- Prefer a track that has no special role yet.
        State.track = htk[1].id
        State.loaded = false
        State.aboard = 0
        State.boarded_ids = {}
        State.first_board = nil
        State.unloading = false
        State.drop_origin = nil
        State.target = nil
        State.goal = nil
        State.last_track = nil
        State.last_progress = frame
        State.stuck_flips = 0
    end
    local track = State.track and own[State.track] or nil

    local function unload_action()
        if not track then return nil end
        for _, a in ipairs(unload_actions) do
            if a.unit == track.id then return a end
        end
        return nil
    end

    local function safe_drop_at(x, y)
        for _, u in ipairs(units) do
            if u.id ~= track.id and not State.spent[u.id] then
                local t = upper(u.type)
                if t ~= "DESO" and d2(u.x, u.y, x, y) <= PROFILE.unload_safe_radius * PROFILE.unload_safe_radius then
                    return false
                end
            end
        end
        -- Do not bomb our own base cluster either.
        for _, b in ipairs(buildings) do
            if d2(b.x, b.y, x, y) <= 5 * 5 then return false end
        end
        return true
    end

    local function own_unit_centroid(exclude_id)
        local sx, sy, n = 0, 0, 0
        for _, u in ipairs(units) do
            if u.id ~= exclude_id and not State.spent[u.id] and upper(u.type) ~= "DESO" then
                local dd = track and d2(u.x, u.y, track.x, track.y) or 0
                if dd <= 14 * 14 then
                    sx, sy, n = sx + u.x, sy + u.y, n + 1
                end
            end
        end
        if n == 0 then return nil end
        return { x = sx / n, y = sy / n }
    end

    local function choose_drop_target()
        if not track or #enemies == 0 then return nil end
        local best, best_score = nil, -math.huge
        local ignored = { [track.id] = true }
        for _, u in ipairs(desos) do ignored[u.id] = true end
        local gx, gy = ground_goal and ground_goal.x or enemy_center and enemy_center.x,
            ground_goal and ground_goal.y or enemy_center and enemy_center.y
        for _, e in ipairs(enemies) do
            local cat = upper(e.category)
            if cat ~= "AIRCRAFT" and cat ~= "NAVAL" then
                -- Never plan a drop inside our own army or base.
                local friendly = false
                for _, u in ipairs(units) do
                    if not ignored[u.id] and not State.spent[u.id]
                        and d2(u.x, u.y, e.x, e.y) <= 7 * 7 then
                        friendly = true
                        break
                    end
                end
                local own_base = false
                for _, b in ipairs(buildings) do
                    if d2(b.x, b.y, e.x, e.y) <= 5 * 5 then
                        own_base = true
                        break
                    end
                end
                if not friendly and not own_base then
                    local value = enemy_value(e)
                    local soft = is_soft(e)
                    local cluster = 0
                    for _, o in ipairs(enemies) do
                        if o.id ~= e.id and d2(o.x, o.y, e.x, e.y) <= 6 * 6 then
                            cluster = cluster + (is_soft(o) and 2 or 1)
                            if is_soft(o) then soft = true end
                        end
                    end
                    value = value + cluster
                    if not soft then value = value * 0.55 end
                    if gx then
                        -- A target away from the ground push is a flank, not
                        -- a second attack on the same front.
                        value = value + math.min(14, dist(e.x, e.y, gx, gy) * 0.35)
                    end
                    value = value - math.min(20, dist(track.x, track.y, e.x, e.y) * 0.08)
                    if value > best_score then best, best_score = e, value end
                end
            end
        end
        if best then
            return { id = best.id, x = best.x, y = best.y, category = upper(best.category), value = best_score }
        end
        return nil
    end

    local function flank_point(tx, ty)
        local dx, dy = tx - track.x, ty - track.y
        local len = math.sqrt(dx * dx + dy * dy)
        if len < 3 then return { x = tx, y = ty } end
        local px, py = -dy / len, dx / len
        local offset = clamp(len * 0.35, 6, 16)
        local best, best_score = nil, math.huge
        for _, side in ipairs({ State.side, -State.side }) do
            local mx = track.x + dx * 0.55 + px * offset * side
            local my = track.y + dy * 0.55 + py * offset * side
            mx = clamp(mx, 0, maxCoord)
            my = clamp(my, 0, maxCoord)
            local threat, friendly = 0, 0
            for _, e in ipairs(enemies) do
                if d2(e.x, e.y, mx, my) <= 8 * 8 then threat = threat + 1 end
            end
            for _, u in ipairs(units) do
                if u.id ~= track.id and upper(u.type) ~= "DESO"
                    and d2(u.x, u.y, mx, my) <= 7 * 7 then
                    friendly = friendly + 1
                end
            end
            local score = threat * 20 + friendly * 8
            if side == State.side then score = score - 2 end
            if score < best_score then
                best, best_score = { x = mx, y = my }, score
            end
        end
        return best or { x = tx, y = ty }
    end

    local function lurk_point()
        local anchor = enemy_center or rally or base
        if not anchor then return nil end
        local px, py = -forward.y, forward.x
        local mx = anchor.x + px * 12 * State.side + forward.x * 8
        local my = anchor.y + py * 12 * State.side + forward.y * 8
        return { x = clamp(mx, 0, maxCoord), y = clamp(my, 0, maxCoord) }
    end

    local function gather_drop()
        if not track then return end
        local unload = unload_action()
        if unload then
            State.loaded = true
            State.first_board = State.first_board or frame
            if State.aboard < 1 then State.aboard = 1 end
        end

        -- A DESO that was ordered to board and has vanished from our own
        -- list is now a passenger.  Count each identity once.
        for id in pairs(State.boarded_ids) do
            if not own[id] then
                if State.boarded_ids[id] ~= true then
                    State.boarded_ids[id] = true
                    State.aboard = State.aboard + 1
                end
            end
        end

        -- Board while the engine still offers the native Enter cursor.  If
        -- it does not, walk the passenger toward the track.  Reissuing the
        -- native entry order too often restarts the walk, so use a long
        -- cooldown and let the unit cover ground.
        local moving = {}
        for _, a in ipairs(board_actions) do
            local u = a.unit and own[a.unit] or nil
            local t = a.target and own[a.target] or nil
            if u and t and t.id == track.id and upper(u.type) == "DESO"
                and not State.spent[u.id] and not State.boarded_ids[u.id]
                and may_order(u.id, PROFILE.board_cd) then
                if push(a, u.id) then
                    State.boarded_ids[u.id] = frame
                    State.first_board = State.first_board or frame
                    moving[u.id] = true
                end
            end
        end

        local nearest = nil
        local nd = math.huge
        for _, u in ipairs(mobile_desos) do
            local dd = d2(u.x, u.y, track.x, track.y)
            if dd < nd then nd, nearest = dd, u end
        end
        if nearest then
            -- Once the track has passengers, keep it as the meeting point.
            -- It is a sitting target, but moving away from a walking
            -- passenger makes boarding much slower.
            if not State.loaded and nd > 4 and may_order(track.id, PROFILE.track_cd) then
                local a = pick_move(api, track, { x = nearest.x, y = nearest.y }, "move", nil, own)
                if a then push(a, track.id) end
            end
            for _, u in ipairs(mobile_desos) do
                if not moving[u.id] and not State.boarded_ids[u.id]
                    and d2(u.x, u.y, track.x, track.y) > 9
                    and may_order(u.id, PROFILE.order_cd) then
                    local a = pick_move(api, u, { x = track.x, y = track.y }, "move", nil, own)
                    if a then push(a, u.id) end
                end
            end
        end
    end

    local function drop_run()
        if not track then return end
        local unload = unload_action()

        if State.unloading then
            -- Wait for the DESOs to appear, then deploy them together.
            local dropped = {}
            for _, u in ipairs(desos) do
                if not State.spent[u.id]
                    and (not State.drop_origin or d2(u.x, u.y, State.drop_origin.x, State.drop_origin.y) <= 12 * 12) then
                    dropped[#dropped + 1] = u
                end
            end
            local deployed_now = 0
            for _, u in ipairs(dropped) do
                for _, a in ipairs(deploys) do
                    if a.unit == u.id and upper(a.type) == "DESO" and may_order(u.id, 4) then
                        if push(a, u.id) then
                            deployed_now = deployed_now + 1
                            State.spent[u.id] = true
                            State.deployed[u.id] = frame
                            if not State.hazard and State.drop_origin then
                                State.hazard = {
                                    x = State.drop_origin.x, y = State.drop_origin.y,
                                    until_frame = frame + PROFILE.hazard_frames,
                                }
                            end
                        end
                        break
                    end
                end
            end

            -- Do not move the track while the native unload mission is still
            -- resolving.  A move order in the same window can cancel the
            -- unload and carry the passengers away again.
            if deployed_now == 0 and frame - (State.unload_frame or frame) <= 120 then
                return
            end

            if deployed_now == 0 and #dropped == 0
                and frame - (State.unload_frame or frame) > 120 then
                -- The unload cursor was offered but the engine refused to
                -- release anyone (blocked cell).  Keep the cargo, move off
                -- this spot and try again somewhere else.
                State.unloading = false
                State.loaded = true
                State.target = nil
                State.goal = nil
                State.drop_origin = nil
                local gx = track.x + (base and (base.x - track.x) or 0)
                local gy = track.y + (base and (base.y - track.y) or 10)
                local a = pick_move(api, track, { x = gx, y = gy }, "move", { x = track.x, y = track.y }, own)
                if a and may_order(track.id, PROFILE.track_cd) then push(a, track.id) end
                return
            end

            -- The track is a vehicle and would melt in its own field.  After
            -- the deploy orders are out, send it away from the drop cell.
            if deployed_now > 0 and State.drop_origin then
                local gx = State.drop_origin.x + (base and (base.x - State.drop_origin.x) or 0)
                local gy = State.drop_origin.y + (base and (base.y - State.drop_origin.y) or 12)
                local a = pick_move(api, track, { x = gx, y = gy }, "move", State.drop_origin, own)
                if a and may_order(track.id, PROFILE.track_cd) then push(a, track.id) end
            end
            if frame - (State.unload_frame or frame) > 360 then
                State.unloading = false
                State.drop_origin = nil
                State.loaded = false
                State.target = nil
                State.goal = nil
                State.track = nil
                State.drop_done_until = frame + 2400
            end
            return
        end

        local waited = frame - (State.first_board or frame)
        local can_leave = false
        if State.loaded then
            if State.aboard >= PROFILE.drop_good then
                can_leave = true
            elseif State.aboard >= PROFILE.drop_min
                and (waited >= PROFILE.load_grace_frames or #mobile_desos == 0) then
                can_leave = true
            elseif State.aboard >= 1 and #mobile_desos == 0
                and (inflight["DESO"] or 0) == 0
                and waited >= PROFILE.load_grace_frames then
                can_leave = true
            elseif State.aboard >= 1 and waited >= PROFILE.load_grace_frames * 2 then
                -- A straggler is stuck or the enemy is closing.  A small
                -- bomb is better than losing the whole timing window.
                can_leave = true
            end
        end
        if not can_leave then
            gather_drop()
            if not can_leave then return end
        end

        -- Loaded: decide where to bomb and how to get there.
        if frame - State.last_target_eval >= 30 then
            State.last_target_eval = frame
            local candidate = choose_drop_target()
            if candidate then
                if not State.target or State.target.id ~= candidate.id
                    or d2(candidate.x, candidate.y, State.target.x, State.target.y) > 10 * 10
                    or candidate.value > (State.target.value or 0) * 1.35 then
                    State.target = candidate
                    State.goal = nil
                end
            elseif State.target and not enemy_by_id[State.target.id] then
                State.target = nil
                State.goal = nil
            end
        end

        local target = State.target
        if not target then
            local lurk = lurk_point()
            if lurk and d2(track.x, track.y, lurk.x, lurk.y) > 8 * 8 then
                local a = pick_move(api, track, lurk, "move", nil, own)
                if a and may_order(track.id, PROFILE.track_cd) then push(a, track.id) end
            end
            return
        end

        local dd = dist(track.x, track.y, target.x, target.y)
        -- Once close, stop and use the native unload cursor.  Before that,
        -- swing wide of the ground push and approach from the flank.
        if dd <= 6 and unload then
            if safe_drop_at(track.x, track.y) then
                if push(unload, track.id) then
                    State.unloading = true
                    State.unload_frame = frame
                    State.drop_origin = { x = track.x, y = track.y }
                    State.loaded = false
                end
                return
            else
                local ownc = own_unit_centroid(track.id)
                local goal = { x = target.x, y = target.y }
                if ownc then
                    local dx, dy = track.x - ownc.x, track.y - ownc.y
                    local len = math.sqrt(dx * dx + dy * dy)
                    if len > 0 then
                        goal = {
                            x = clamp(track.x + dx / len * 10, 0, maxCoord),
                            y = clamp(track.y + dy / len * 10, 0, maxCoord),
                        }
                    end
                end
                local a = pick_move(api, track, goal, "move", ownc, own)
                if a and may_order(track.id, PROFILE.track_cd) then push(a, track.id) end
                return
            end
        end

        if unload and dd <= 8 and safe_drop_at(track.x, track.y) then
            if push(unload, track.id) then
                State.unloading = true
                State.unload_frame = frame
                State.drop_origin = { x = track.x, y = track.y }
                State.loaded = false
            end
            return
        end

        -- Within a few cells of the target, stop re-issuing move orders and
        -- let the native unload cursor appear.  Otherwise a repeated move
        -- command can keep the transport rolling past the drop cell.
        if dd <= 6 then return end

        -- Emergency release if the track is about to die; better a small
        -- field than losing the whole cargo.
        if (track.health or 100) <= PROFILE.emergency_hp and safe_drop_at(track.x, track.y) then
            if unload and push(unload, track.id) then
                State.unloading = true
                State.unload_frame = frame
                State.drop_origin = { x = track.x, y = track.y }
                State.loaded = false
                return
            end
        end

        local goal = State.goal
        if not goal or d2(goal.x, goal.y, target.x, target.y) > 8 * 8 then
            if dd > 22 then
                goal = flank_point(target.x, target.y)
            else
                goal = { x = target.x, y = target.y }
            end
            State.goal = goal
        end
        if d2(track.x, track.y, goal.x, goal.y) <= 4 * 4 and dd > 6 then
            State.goal = { x = target.x, y = target.y }
            goal = State.goal
        end

        -- Detect a blocked flank and try the other shoulder.
        if State.last_track and d2(track.x, track.y, State.last_track.x, State.last_track.y) >= 4 then
            State.last_track = { x = track.x, y = track.y }
            State.last_progress = frame
        elseif not State.last_track then
            State.last_track = { x = track.x, y = track.y }
            State.last_progress = frame
        elseif dd > 8 and frame - State.last_progress > 150 then
            State.side = -State.side
            State.goal = nil
            State.last_progress = frame
            State.stuck_flips = State.stuck_flips + 1
        end

        local a = pick_move(api, track, goal, "move", nil, own)
        if a and may_order(track.id, PROFILE.track_cd) then
            note_visit(track, a)
            push(a, track.id)
        end
    end

    drop_run()

    -- ----------------------------------------------------------- ground push
    -- Keep a radiation field from eating our own ground army.  Move regular
    -- units out of an active field and never attack into it.
    local hazard = State.hazard
    if hazard and frame > hazard.until_frame then
        State.hazard, hazard = nil, nil
    end
    local hazard_r2 = PROFILE.hazard_radius * PROFILE.hazard_radius

    local ground_all = {}
    for _, u in ipairs(units) do
        local t = upper(u.type)
        if t ~= "DESO" and not is_mcv(t) and not is_harvester(t)
            and u.id ~= State.track and not State.spent[u.id] then
            ground_all[#ground_all + 1] = u
        end
    end

    local function target_ok(e)
        if not e then return false end
        if hazard and d2(e.x, e.y, hazard.x, hazard.y) <= hazard_r2 then return false end
        return true
    end

    local function choose_attack(u, row)
        local best, best_score = nil, -math.huge
        for _, a in ipairs(row) do
            if a.kind == "attack" and a.target then
                local e = enemy_by_id[a.target]
                if target_ok(e) then
                    local score = 0
                    if base_threat and base then
                        score = -dist(e.x, e.y, base.x, base.y)
                    else
                        score = -dist(e.x, e.y, u.x, u.y)
                        score = score + enemy_value(e) * 0.15
                    end
                    score = score - (e.health or 100) * 0.02
                    if score > best_score then best, best_score = a, score end
                end
            end
        end
        return best
    end

    local order_cd = PROFILE.order_cd
    local ground_orders = 0
    for _, u in ipairs(ground_all) do
        if ground_orders >= 8 then break end
        local row = nil
        for _, a in ipairs(actions) do
            if a.unit == u.id then
                row = row or {}
                row[#row + 1] = a
            end
        end
        if row and may_order(u.id, order_cd) then
            local pushed = false
            if hazard and d2(u.x, u.y, hazard.x, hazard.y) <= hazard_r2 + 4 * 4 then
                -- Run out of the field before doing anything else.
                local dx, dy = u.x - hazard.x, u.y - hazard.y
                local len = math.sqrt(dx * dx + dy * dy)
                local goal
                if len > 0 then
                    goal = {
                        x = clamp(u.x + dx / len * 12, 0, maxCoord),
                        y = clamp(u.y + dy / len * 12, 0, maxCoord),
                    }
                elseif base then
                    goal = { x = base.x, y = base.y }
                end
                local a = pick_move(api, u, goal, "move", hazard, own)
                if a then note_visit(u, a); pushed = push(a, u.id) end
            end
            if not pushed then
                local a = choose_attack(u, row)
                if a then
                    pushed = push(a, u.id)
                end
            end
            if not pushed then
                local a = pick_move(api, u, ground_goal, "attack_move", nil, own)
                if a then note_visit(u, a); pushed = push(a, u.id) end
            end
            if not pushed then
                local a = pick_move(api, u, ground_goal, "move", nil, own)
                if a then note_visit(u, a); push(a, u.id) end
            end
            if pushed then ground_orders = ground_orders + 1 end
        end
    end

    -- If the drop cannot find a safe target while the base is under attack,
    -- let the mobile Desolators use their rad cannon as ordinary defenders.
    -- This is a direct shot, not a deployment, so it cannot irradiate us.
    if base_threat and not State.loaded and not State.unloading and not State.track then
        for _, u in ipairs(mobile_desos) do
            if ground_orders >= 10 then break end
            if may_order(u.id, order_cd) then
                local row = nil
                for _, a in ipairs(actions) do
                    if a.unit == u.id then row = row or {}; row[#row + 1] = a end
                end
                local a = row and choose_attack(u, row) or nil
                if a and push(a, u.id) then ground_orders = ground_orders + 1 end
            end
        end
    end

    if #orders == 0 then return "wait" end
    return orders
end
