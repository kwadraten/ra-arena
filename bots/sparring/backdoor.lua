-- backdoor: Allied engineer transport + flank feint, durable macro fallback.
-- Plan (sources/limits in backdoor.md): standard Allied opening with
-- GIs/Grizzlies guarding the economy; engineers board a Nighthawk (SHAD, 5
-- seats; an IFV/FV with 1 seat is the fallback taxi); armor feints at the
-- enemy front while the transport swings wide around the flank; at the enemy
-- base it unloads (hovering until the cargo materialises, since move orders
-- preempt an admitted unload) and the dropped engineers capture the best
-- buildings (ConYard > War Factory > Refinery > power). They never re-board
-- at the drop site: boarding is strictly a home-zone activity. Without
-- engineers or a transport (tactical
-- rules, lost factory, no Nighthawk on this side) the same code plays a
-- normal pressure game. Every order comes from the current api.actions(kind)
-- offers; nothing is keyed on action ids.

local PROFILE = {
    build_order = { "GAPOWR", "GAPILE", "GAREFN", "GAWEAP" },
    wants = { { "ENGINEER", 2 }, { "SHAD", 1 }, { "MTNK", 4 }, { "ENGINEER", 6 },
              { "FV", 1 }, { "MTNK", 8 }, { "E1", 10 } }, -- after the war factory
    cost = { E1 = 200, MTNK = 700, ENGINEER = 500, SHAD = 1000, FV = 600 },
    max_out = { E1 = 2, MTNK = 1, ENGINEER = 2, SHAD = 1, FV = 1 },
    min_credits = 100, early_e1 = 5, extra_power_at = 25, max_power = 3,
    board_cd = 130, order_cd = 20, launch_grace = 340, unload_range = 3,
    board_zone = 18, drop_hold = 150, empty_patience = 240, cap_sticky = 260,
    flank_offset = 12, max_orders = 8,
}

local function upper(s) return s and string.upper(s) or "" end
local function has(s, n) return s ~= nil and string.find(s, n, 1, true) ~= nil end
local function d2(ax, ay, bx, by) local dx, dy = ax - bx, ay - by return dx * dx + dy * dy end
local function dist(ax, ay, bx, by) return math.sqrt(d2(ax, ay, bx, by)) end
local function clamp(v, lo, hi) if v < lo then return lo end if v > hi then return hi end return v end

-- Capture priorities: production first, then economy, then power (PlanetCnC).
local CAPTURE = {
    GACNST = 100, NACNST = 100, YACNST = 100, GAWEAP = 82, NAWEAP = 82, YAWEAP = 82,
    NANRCT = 75, GATECH = 68, NATECH = 68, YATECH = 68, GAREFN = 62, NAREFN = 62, YAREFN = 62,
    GAAIRC = 56, AMRADR = 56, NARADR = 56, GAPOWR = 48, NAPOWR = 48, YAPOWR = 48,
    GAPILE = 40, NAHAND = 40, YABRCK = 40, CAOILD = 30,
}
local AA = { NASAM = true, GGI = true, FV = true, HTK = true, NAFLAK = true, YAGGUN = true, JUMPJET = true }
local DEFENSE = { GAPILL = true, NASAM = true, ATESLA = true, GTGCAN = true, NALASR = true,
                  NAFLAK = true, TESLA = true, YAGGUN = true, YAPSYT = true }

local S = { transport = nil, aboard = 0, boarded = {}, first_board = nil, launched = false,
    returning = false, dropped = false, retried = false, unload_frame = 0,
    drop_x = nil, drop_y = nil,
    drop_seen = 0, since = 0, target = nil, target_frame = 0, side = 1,
    veteran = {}, eng_pos = {}, pend_board = {}, cap_ord = {}, scout_flip = false,
    last_pos = nil, last_progress = 0, macro_after = 0, orders = {}, visits = {},
    mcv_move = false, mcv_last = 0 }

return function(api)
    local tick, frame = api.tick(), api.frame()
    local limits = api.limits() or {}
    local maxc = tonumber(limits.maxCellCoordinate) or 511
    local budget = math.min(tonumber(limits.maxOrdersPerStep) or 1, PROFILE.max_orders)
    if budget < 1 then budget = 1 end
    local units, buildings, enemies = api.units() or {}, api.buildings() or {}, api.enemies() or {}
    local economy, rally = api.economy(), api.rally()

    local own, count, inflight, busy_cat = {}, {}, {}, {}
    local engineers, ground = {}, {}
    local mcv, shad, fv = nil, nil, nil
    local bsx, bsy, bn = 0, 0, 0
    for _, u in ipairs(units) do
        own[u.id] = u; local t = upper(u.type); count[t] = (count[t] or 0) + 1
        if t == "ENGINEER" then engineers[#engineers + 1] = u
        elseif t == "SHAD" then shad = shad or u
        elseif t == "FV" then fv = fv or u
        elseif has(t, "MCV") then mcv = mcv or u
        elseif not has(t, "MIN") and not has(t, "HARV") then ground[#ground + 1] = u end
    end
    for _, b in ipairs(buildings) do
        own[b.id] = b; local t = upper(b.type); count[t] = (count[t] or 0) + 1
        bsx, bsy, bn = bsx + b.x, bsy + b.y, bn + 1
    end
    local base = bn > 0 and { x = bsx / bn, y = bsy / bn } or (mcv and { x = mcv.x, y = mcv.y })
        or (rally and { x = rally.x, y = rally.y }) or { x = 88, y = 88 }

    local ready_building = false
    for _, p in ipairs(api.production() or {}) do
        local cat, typ, st = upper(p.category), upper(p.type), upper(p.state)
        local ready = st == "READY" or st == "COMPLETE" or st == "DONE"
            or (st == "" and (tonumber(p.progress) or 0) >= 1)
        if ready and (cat == "BUILDING" or cat == "DEFENSE") then ready_building = true end
        local n = (ready and 0 or 1) + (tonumber(p.queued) or 0)
        if typ ~= "" then inflight[typ] = (inflight[typ] or 0) + n end
        if cat ~= "" then busy_cat[cat] = (busy_cat[cat] or 0) + n end
    end

    local enemy_by_id, neutral_by_id = {}, {}
    local eax, eay, ean = 0, 0, 0
    for _, e in ipairs(enemies) do
        enemy_by_id[e.id] = e
        if upper(e.category) == "BUILDING" then eax, eay, ean = eax + e.x, eay + e.y, ean + 1 end
    end
    for _, n in ipairs(api.neutral_buildings() or {}) do neutral_by_id[n.id] = n end
    local anchor = ean > 0 and { x = eax / ean, y = eay / ean } or nil

    local orders, used = {}, {}
    local function push(a, key)
        if not a or not a.id or #orders >= budget then return false end
        key = key or a.unit or a.id
        if used[key] then return false end
        used[key] = true; orders[#orders + 1] = a.id; S.orders[key] = frame
        return true
    end
    local function may(key, cd) return frame - (S.orders[key] or -100000) >= cd end
    local function pick_move(u, goal, kind)
        local best, bs = nil, -math.huge
        for _, a in ipairs(api.actions(kind)) do
            if a.unit == u.id and a.x and a.y then
                local gain = d2(u.x, u.y, goal.x, goal.y) - d2(a.x, a.y, goal.x, goal.y)
                local v = S.visits[u.id .. "|" .. a.x .. "," .. a.y]
                local score = gain - (v and frame - v < 260 and 8 or 0)
                if score > bs then best, bs = a, score end
            end
        end
        if best then S.visits[best.unit .. "|" .. best.x .. "," .. best.y] = frame end
        return best
    end

    -- 1) Deploy the MCV; if the foundation offer comes back it was refused
    --    (B2's lower spawn does this), so try another cell.
    local mcv_deploy
    for _, a in ipairs(api.actions("deploy")) do
        local u = a.unit and own[a.unit]
        if u and has(upper(u.type), "MCV") then mcv_deploy = a break end
    end
    if #buildings == 0 and mcv then
        if mcv_deploy and not S.mcv_move then
            if tick >= S.macro_after then
                push(mcv_deploy, "macro")
                S.mcv_move, S.mcv_last, S.macro_after = true, frame, tick + 6
            end
        elseif tick >= S.macro_after and (mcv_deploy or frame - S.mcv_last > 400) then
            local goal, best, bc, bk = rally or { x = mcv.x, y = mcv.y - 8 }
            for _, a in ipairs(api.actions("move")) do
                if a.unit == mcv.id then
                    local k = a.x .. "," .. a.y
                    local cost = d2(mcv.x, mcv.y, a.x, a.y) + 60 * (S.visits["mcv|" .. k] or 0)
                        - (d2(mcv.x, mcv.y, goal.x, goal.y) - d2(a.x, a.y, goal.x, goal.y))
                    if not bc or cost < bc then best, bc, bk = a, cost, k end
                end
            end
            if best then
                S.visits["mcv|" .. bk] = (S.visits["mcv|" .. bk] or 0) + 1
                push(best, mcv.id)
                S.mcv_move, S.macro_after = false, tick + 3
            end
        end
    end

    -- 2) Place finished construction, then one construction order at a time.
    local places = api.actions("place")
    if #places > 0 and tick >= S.macro_after then
        push(places[1], "place")
        S.macro_after = tick + 2
    end
    local produces = api.actions("produce")
    if tick >= S.macro_after and not ready_building and (busy_cat.BUILDING or 0) == 0 then
        local wants = {}
        for _, w in ipairs(PROFILE.build_order) do wants[#wants + 1] = w end
        if (count.GAWEAP or 0) > 0 and (count.GAREFN or 0) < 2 then wants[#wants + 1] = "GAREFN" end
        if economy and economy.powerDrain > economy.powerOutput - PROFILE.extra_power_at
            and (count.GAPOWR or 0) < PROFILE.max_power then wants[#wants + 1] = "GAPOWR" end
        for _, want in ipairs(wants) do
            if (count[want] or 0) == 0 and (inflight[want] or 0) == 0 then
                for _, a in ipairs(produces) do
                    if upper(a.type) == want and upper(a.category) == "BUILDING" then
                        push(a, "prod:BUILDING"); S.macro_after = tick + 2; break
                    end
                end
                if used["prod:BUILDING"] then break end
            end
        end
    end

    -- 3) Train within caps while the treasury allows it.
    if tick >= S.macro_after and (not economy or economy.credits >= PROFILE.min_credits) then
        local function can(t, cap)
            if (count[t] or 0) + (inflight[t] or 0) >= cap then return nil end
            if (inflight[t] or 0) >= (PROFILE.max_out[t] or 1) then return nil end
            if economy and economy.credits < (PROFILE.cost[t] or 0) then return nil end
            for _, a in ipairs(produces) do
                if upper(a.type) == t and upper(a.category) ~= "BUILDING" then return a end
            end
            return nil
        end
        local a
        if (count.GAWEAP or 0) == 0 then a = can("E1", PROFILE.early_e1)
        else
            for _, w in ipairs(PROFILE.wants) do
                local skip = w[1] == "FV" and (count.SHAD or 0) + (inflight.SHAD or 0) > 0
                if not skip then a = can(w[1], w[2]) end
                if a then break end
            end
        end
        if a then push(a, "prod:" .. upper(a.category)); S.macro_after = tick + 2 end
    end

    -- 4) Wrench-repair badly damaged buildings.
    for _, a in ipairs(api.actions("repair")) do
        local b = a.unit and own[a.unit]
        if b and (b.health or 100) < 50 then push(a, a.unit) break end
    end

    -- ---------------------------------------------------------- backdoor
    -- Raid rules learned from b2 traces: unloading engineers must never be
    -- re-boarded at the drop site; an admitted unload needs quiet frames
    -- (move orders preempt it); a vanishing engineer counts as aboard only
    -- when it disappeared right next to the taxi.
    if S.transport and not own[S.transport] then
        S.transport, S.aboard, S.boarded, S.first_board = nil, 0, {}, nil
        S.launched, S.returning, S.dropped, S.target = false, false, false, nil
        S.drop_x, S.drop_y, S.drop_seen, S.retried, S.since = nil, nil, 0, false, frame
    end
    local taxi = S.transport and own[S.transport] or nil
    if not taxi and (count.ENGINEER or 0) + (inflight.ENGINEER or 0) > 0 then
        taxi = shad or fv
        if taxi then
            S.transport, S.aboard, S.boarded, S.first_board = taxi.id, 0, {}, nil
            S.launched, S.returning, S.dropped, S.target = false, false, false, nil
            S.drop_x, S.drop_y, S.drop_seen, S.retried, S.since = nil, nil, 0, false, frame
        end
    end

    -- Engineer bookkeeping: veterans (already dropped behind enemy lines)
    -- never board again; vanished engineers only count as cargo when they
    -- disappeared within 3 cells of the taxi (a dead walker is not cargo).
    if taxi then
        local seen_eng = {}
        for _, e in ipairs(engineers) do
            seen_eng[e.id] = true
            -- Visible means outside: clear the in-hold flag or the capture
            -- scan will skip this engineer for the rest of the wave.
            if S.boarded[e.id] then S.boarded[e.id] = nil end
            if not S.veteran[e.id] and S.drop_x and S.dropped
                and d2(e.x, e.y, S.drop_x, S.drop_y) <= 100 then
                S.veteran[e.id] = true
                S.drop_seen = S.drop_seen + 1
            end
        end
        for eid, p in pairs(S.eng_pos) do
            if not seen_eng[eid] and frame - (p.f or 0) >= 16 and not S.veteran[eid] then
                -- Aboard when the walker disappears after a recent admitted
                -- board order with no enemy unit in biting range; anything
                -- else is a death and must not inflate the cargo count.
                local pb = S.pend_board[eid]
                local safe = true
                for _, en in ipairs(enemies) do
                    if upper(en.category) ~= "BUILDING" and p.x and d2(en.x, en.y, p.x, p.y) <= 36 then
                        safe = false break
                    end
                end
                if p.x and not S.boarded[eid] and pb and frame - pb <= 300 and safe then
                    S.aboard = S.aboard + 1
                    S.boarded[eid] = true
                    S.first_board = S.first_board or frame
                end
                S.eng_pos[eid] = nil
                S.pend_board[eid] = nil
            end
        end
        for _, e in ipairs(engineers) do S.eng_pos[e.id] = { x = e.x, y = e.y, f = frame } end
    end

    local seats = taxi and (upper(taxi.type) == "SHAD" and 5 or 1) or 0
    local function try_unload()
        for _, a in ipairs(api.actions("unload")) do
            if a.unit == taxi.id then
                if push(a, taxi.id) then
                    S.dropped, S.unload_frame = true, frame
                    S.drop_x, S.drop_y, S.drop_seen = taxi.x, taxi.y, 0
                end
                return true
            end
        end
        return false
    end

    -- Boarding is a home-base activity. On b2 the two bases sit close enough
    -- that an enemy-edge drop site is still within taxi-home distance, so the
    -- extra veteran guard and the dropped/returning phase flags are what
    -- really keep dropped engineers out of the hold.
    local taxi_home = taxi and dist(taxi.x, taxi.y, base.x, base.y) <= PROFILE.board_zone
        and (not anchor or dist(taxi.x, taxi.y, anchor.x, anchor.y) >= dist(taxi.x, taxi.y, base.x, base.y) - 4)

    if taxi and not S.launched and not S.returning then
        if taxi_home then
            local nearest, nd, boardable = nil, math.huge, 0
            for _, e in ipairs(engineers) do
                if not S.boarded[e.id] and not S.veteran[e.id] then
                    boardable = boardable + 1
                    local dd = d2(e.x, e.y, taxi.x, taxi.y)
                    if dd < nd then nd, nearest = dd, e end
                    local board
                    for _, a in ipairs(api.actions("board")) do
                        if a.unit == e.id and a.target == taxi.id then board = a break end
                    end
                    if board and may(e.id, PROFILE.board_cd) then
                        if push(board, e.id) then S.pend_board[e.id] = frame end
                    elseif dd > 16 and may(e.id, PROFILE.order_cd) then
                        local mv = pick_move(e, { x = taxi.x, y = taxi.y }, "move")
                        if mv then push(mv, e.id) end
                    end
                end
            end
            if S.aboard == 0 and nearest and nd > 25 and may(taxi.id, PROFILE.order_cd) then
                local mv = pick_move(taxi, { x = nearest.x, y = nearest.y }, "move")
                if mv then push(mv, taxi.id) end
            end
            if boardable > 0 then S.since = frame end
            local waited = frame - (S.first_board or frame)
            if S.aboard >= math.min(seats, 3)
                or (S.aboard >= 1 and boardable == 0 and (inflight.ENGINEER or 0) == 0)
                or (S.aboard >= 1 and waited >= PROFILE.launch_grace) then
                S.launched = true
            elseif S.aboard == 0 and boardable == 0 and (inflight.ENGINEER or 0) == 0
                and frame - S.since > PROFILE.empty_patience then
                -- Nothing left to pick up here (this happens when the reset
                -- fired near the drop site): lift off empty and go home.
                S.launched, S.returning = true, true
            end
        else
            -- Taxi drifted out of the home zone before launching: go now with
            -- whatever cargo is inside rather than loitering in the open.
            S.launched = true
        end
    end

    if taxi and S.launched and not S.returning then
        -- Best visible building: value minus distance minus guards, with a
        -- heavy penalty for attack dogs (they eat infantry) and a nudge
        -- toward base-edge targets where defenders are thinnest.
        if not S.target or not enemy_by_id[S.target.id] or frame - S.target_frame >= 60 then
            S.target_frame = frame
            local best, bs = nil, -math.huge
            for _, e in ipairs(enemies) do
                if upper(e.category) == "BUILDING" then
                    local guards, dogs = 0, 0
                    for _, g in ipairs(enemies) do
                        if g.id ~= e.id and upper(g.category) ~= "BUILDING" then
                            local gd = d2(g.x, g.y, e.x, e.y)
                            if gd <= 49 then guards = guards + 1 end
                            if has(upper(g.type), "DOG") and gd <= 100 then dogs = dogs + 1 end
                        elseif g.id ~= e.id and DEFENSE[upper(g.type)] and d2(g.x, g.y, e.x, e.y) <= 49 then
                            guards = guards + 1
                        end
                    end
                    local edge = anchor and dist(e.x, e.y, anchor.x, anchor.y) * 0.4 or 0
                    local score = (CAPTURE[upper(e.type)] or 20) + edge
                        - dist(taxi.x, taxi.y, e.x, e.y) * 0.15 - guards * 12 - dogs * 25
                    if score > bs then best, bs = { id = e.id, x = e.x, y = e.y }, score end
                end
            end
            if best then S.target = best end
        end
        if S.aboard == 0 and not S.dropped then
            -- Launched empty (lift-off after a drop-site reset): straight home.
            S.returning = true
        elseif S.dropped then
            -- Hold position after the unload order: moving preempts the
            -- unload, so the taxi hovers until the cargo materialises.
            if frame - S.unload_frame > PROFILE.drop_hold then
                if S.drop_seen == 0 and not S.retried then
                    -- Refused or preempted: one retry, still holding position.
                    S.retried = true
                    try_unload()
                else
                    S.returning = true
                end
            end
        elseif S.target then
            local dd = dist(taxi.x, taxi.y, S.target.x, S.target.y)
            -- Drop early once the taxi is inside the engagement envelope:
            -- a Nighthawk dies fast under AA, and cargo aboard a dead
            -- transport is lost with it. Better a long walk than no walk.
            local engaged = (taxi.health or 100) <= 70
            if dd <= PROFILE.unload_range or (taxi.health or 100) <= 30
                or (engaged and dd <= PROFILE.unload_range * 3) then
                try_unload()
            else
                local aa = 0
                for _, e in ipairs(enemies) do
                    if AA[upper(e.type)] and d2(e.x, e.y, S.target.x, S.target.y) <= 81 then aa = aa + 1 end
                end
                local goal = { x = S.target.x, y = S.target.y }
                if dd > 14 then
                    -- Swing wide of the base-to-target axis; orbit wider if AA is thick.
                    local off = (aa >= 2) and 18 or PROFILE.flank_offset
                    local dx, dy = S.target.x - base.x, S.target.y - base.y
                    local len = math.sqrt(dx * dx + dy * dy)
                    if len > 4 then
                        goal = { x = clamp(S.target.x - dy / len * off * S.side, 0, maxc),
                                 y = clamp(S.target.y + dx / len * off * S.side, 0, maxc) }
                    end
                end
                if may(taxi.id, PROFILE.order_cd) then
                    local mv = pick_move(taxi, goal, "move")
                    if mv then push(mv, taxi.id) end
                end
                if S.last_pos and d2(taxi.x, taxi.y, S.last_pos.x, S.last_pos.y) < 4 then
                    if frame - S.last_progress > 150 then S.side = -S.side S.last_progress = frame end
                else
                    S.last_pos, S.last_progress = { x = taxi.x, y = taxi.y }, frame
                end
            end
        else
            -- No contact yet: hunt for the enemy base instead of orbiting
            -- the rally point. Guess 1 pushes the base-to-rally axis well
            -- past the rally; guess 2 mirrors our base through the rally.
            -- Flip between them when the taxi arrives or stalls.
            local guesses = {}
            if rally then
                local dx, dy = rally.x - base.x, rally.y - base.y
                local len = math.sqrt(dx * dx + dy * dy)
                if len > 3 then
                    guesses[1] = { x = clamp(rally.x + dx / len * len * 1.2, 0, maxc),
                                   y = clamp(rally.y + dy / len * len * 1.2, 0, maxc) }
                end
                guesses[2] = { x = clamp(2 * rally.x - base.x, 0, maxc),
                               y = clamp(2 * rally.y - base.y, 0, maxc) }
            end
            local goal = guesses[S.scout_flip and 2 or 1] or guesses[1]
                or (rally and { x = rally.x, y = rally.y }) or anchor
            if goal then
                if may(taxi.id, PROFILE.order_cd) then
                    local mv = pick_move(taxi, goal, "move")
                    if mv then push(mv, taxi.id) end
                end
                if dist(taxi.x, taxi.y, goal.x, goal.y) < 6 then
                    S.scout_flip = not S.scout_flip
                elseif S.last_pos and d2(taxi.x, taxi.y, S.last_pos.x, S.last_pos.y) < 4
                    and frame - S.last_progress > 150 then
                    S.scout_flip = not S.scout_flip
                    S.last_progress = frame
                else
                    S.last_pos, S.last_progress = { x = taxi.x, y = taxi.y }, frame
                end
            end
        end
    end

    if taxi and S.returning then
        if may(taxi.id, PROFILE.order_cd) then
            local mv = pick_move(taxi, base, "move")
            if mv then push(mv, taxi.id) end
        end
        -- "Home" must be free of enemy buildings: on b2 the enemy edge can
        -- sit inside the plain distance radius, which used to reset the raid
        -- state right at the drop site and trigger the re-board loop.
        local hostiles = false
        for _, e in ipairs(enemies) do
            if upper(e.category) == "BUILDING" and d2(e.x, e.y, taxi.x, taxi.y) <= 225 then
                hostiles = true break
            end
        end
        if dist(taxi.x, taxi.y, base.x, base.y) < 8 and not hostiles then
            S.transport, S.aboard, S.boarded, S.first_board = nil, 0, {}, nil
            S.launched, S.returning, S.dropped, S.target = false, false, false, nil
            S.drop_x, S.drop_y, S.drop_seen, S.retried, S.since = nil, nil, 0, false, frame
        end
    end

    -- Engineers capture the best offered building (enemy or neutral). The
    -- capture order is sticky: re-issuing it every tick resets the capture
    -- in progress (same preemption pattern as move-vs-unload), so once an
    -- engineer is ordered onto a target it is left alone until the target
    -- leaves the enemy/neutral lists (success or destruction) or the sticky
    -- window expires. Each engineer claims a distinct target when it can.
    local claimed = {}
    for eid, c in pairs(S.cap_ord) do
        if enemy_by_id[c.target] or neutral_by_id[c.target] then
            if own[eid] and frame - c.frame < PROFILE.cap_sticky then
                claimed[c.target] = true
            else
                S.cap_ord[eid] = nil
            end
        else
            S.cap_ord[eid] = nil
        end
    end
    for _, e in ipairs(engineers) do
        if not S.boarded[e.id] and not S.cap_ord[e.id] and may(e.id, PROFILE.order_cd) then
            local best, bs, best_free, bfs = nil, -math.huge, nil, -math.huge
            for _, a in ipairs(api.actions("capture")) do
                if a.unit == e.id and a.target then
                    local t = enemy_by_id[a.target] or neutral_by_id[a.target]
                    if t then
                        local score = (CAPTURE[upper(t.type)] or 10) - dist(e.x, e.y, t.x, t.y) * 1.5
                        if score > bs then best, bs = a, score end
                        if not claimed[a.target] and score > bfs then best_free, bfs = a, score end
                    end
                end
            end
            local choice = best_free or best
            if choice then
                if push(choice, e.id) then
                    claimed[choice.target] = true
                    S.cap_ord[e.id] = { target = choice.target, frame = frame }
                end
            else
                local near_fight = S.veteran[e.id]
                    or (anchor and d2(e.x, e.y, anchor.x, anchor.y) <= 500)
                if near_fight then
                    local tgt, td = nil, math.huge
                    for _, en in ipairs(enemies) do
                        if upper(en.category) == "BUILDING" then
                            local dd = d2(e.x, e.y, en.x, en.y)
                            if dd < td then td, tgt = dd, en end
                        end
                    end
                    if tgt and td > 20 then
                        local mv = pick_move(e, { x = tgt.x, y = tgt.y }, "move")
                        if mv then push(mv, e.id) end
                    end
                end
            end
        end
    end

    -- ------------------------------------------------------- flank feint
    -- Armor presses the enemy base (or through the rally) so the defender
    -- turns toward the front while the transport goes around the back.
    local goal = anchor
    if not goal and rally then
        local dx, dy = rally.x - base.x, rally.y - base.y
        local len = math.sqrt(dx * dx + dy * dy)
        goal = len > 3 and { x = clamp(rally.x + dx / len * 20, 0, maxc),
                             y = clamp(rally.y + dy / len * 20, 0, maxc) } or { x = rally.x, y = rally.y }
    end
    if goal then
        for _, u in ipairs(ground) do
            if may(u.id, PROFILE.order_cd) then
                local atk, as = nil, math.huge
                for _, a in ipairs(api.actions("attack")) do
                    if a.unit == u.id and a.target then
                        local e = enemy_by_id[a.target]
                        if e then
                            local score = (e.health or 100) * 100 + d2(u.x, u.y, e.x, e.y)
                            if score < as then atk, as = a, score end
                        end
                    end
                end
                if atk then push(atk, u.id)
                else
                    local mv = pick_move(u, goal, "attack_move") or pick_move(u, goal, "move")
                    if mv then push(mv, u.id) end
                end
            end
        end
    end

    -- Keep the miners working when nothing else is pending.
    for _, a in ipairs(api.actions("harvest")) do
        if may(a.unit or "?", 60) then push(a, a.unit) break end
    end

    if #orders == 0 then return "wait" end
    return orders
end
