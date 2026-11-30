-- tac.sortie: fixed-wing strike coordination for pad aircraft
-- (ORCA Harrier / BEAG Black Eagle).
--
-- Why this exists (trace 97067872 autopsy): the generic per-unit intent
-- sent lone harriers into whatever looked closest. One plane at a time it
-- re-attacked a 1000-strength GAWEAP every ~150 frames — a building that
-- needs SEVEN harrier loads — then picked IFVs (the target's own air
-- defense) as targets. 160 attack orders, zero coordinated strikes, and
-- the wing never accumulated a kill it could finish.
--
-- Retail rulesmd.ini stat blocks this module is built on:
--   ORCA   150 hp light 1200cr  Maverick  150dmg ROF10 rng6 wh=ORCAAP Ammo=1
--   BEAG   200 hp light 1200cr  Maverick2 200dmg ROF10 rng6 wh=ORCAAP Ammo=1
--   ORCAAP Verses = 100% vs every armor class except special_1 (75%).
-- Ammo=1 means each launched plane delivers exactly ONE load: 150 dmg
-- (ORCA) or 200 dmg (BEAG). The dock rearm cycle is engine-side; the SDK
-- exposes no ammo field, so readiness is estimated from the last emitted
-- strike order and flight distance — never assumed fresh per step.
--
-- What the module does:
--   * inventory: owned pad planes, ready vs inflight (cooldown estimate)
--   * targets: ranks CURRENTLY VISIBLE enemies by value, adds remembered
--     enemy buildings only when they also carry a legal attack offer;
--     effective hp = rules Strength x observed health% minus damage
--     already in flight (overkill/reservation accounting)
--   * grouping: a strike commits ceil(hp/hit) ready planes (cap 4) —
--     enough to finish a TNKD (3xORCA / 2xBEAG), a prism tower
--     (4xORCA / 3xBEAG), a 750hp power plant with BEAGs, or a one-hit
--     SREF/V3/TELE artillery piece; lone planes only for one-hit kills
--   * risk: route + target-area AA exposure vs the plane's hp budget;
--     a static SAM site inside the flight corridor is a hard stop unless
--     the value justifies the attrition, mobile AA near the target is
--     counted at half weight; a strike whose expected wear exceeds the
--     target's worth is declined — parked is a valid state
--   * affordability: value-vs-expected-wear comparison in abstract
--     credits; tiny targets (rifles, dogs) are never worth a sortie
--   * production: plane buys only when a radar pad exists, the pad has
--     room, sorties are actually finding worthy targets, and losses are
--     not outrunning kills — no blind escalation
--   * home protection: invaders near home rank above offensive strikes
--
-- Scope discipline: prepare() runs after macro.plan (it may add a
-- produce bid only by the same plan.build/plan.priority mechanism naval
-- uses) and intent() is consulted before tac.unitIntent. Handled planes
-- never reach the generic intent — that is what keeps them from
-- re-attacking unrearmed or wandering into AA.

local U = require('lib.util')
local K = require('lib.knowledge')

local S = {}

-- ---- retail stat block (rulesmd.ini) -----------------------------------
-- hit = one full ammo load applied at ORCAAP's 100% armor verses.
local PLANES = {
    ORCA = { hit = 150, hp = 150, cost = 1200 },
    BEAG = { hit = 200, hp = 200, cost = 1200 },
}
local PADS = { GAAIRC = true, AMRADR = true }          -- Dock list (retail)
local PAD_CAPACITY = 4                                -- retail HelipadCount

-- Target max strength comes from the single authoritative table K.maxHp.
-- Building armor vs ORCAAP is uniformly 100%, so health% scales directly.

-- AA threat = expected damage to ONE plane for a sortie that spends the
-- approach, strafe and egress inside the weapon's footprint. Static sites
-- get full exposure; mobile AA can usually only touch the target area.
-- dmg*burst with the warhead's vs-light modifier already applied.
local solver = require('lib.solver')
local AA = {}
for typ, st in pairs(solver.stats) do
    local info = K.units[typ] or K.bldgs[typ]
    if info and (st.dps.air or 0) > 0 then
        AA[typ] = { dmg=st.dps.air*.55, range=info.range or 6, mobile=st.lane~='defense' }
    end
end

local STRIKE_CAP = 4       -- pad size; bigger packages exceed dock capacity anyway
local ASSIGN_TTL = 60      -- steps the wing coordinator's pick stays valid
local TRACE = 'sortie'

local function planeSpec(t) return PLANES[t] end

-- Round-trip cooldown estimate for a launched strike. The SDK exposes no
-- ammo or landed state, so we budget generously: outbound+inbound at the
-- aircraft cruise rate plus pad handling. A ready-but-really-rearming
-- plane ordered again just keeps its attack mission (harmless), the cost
-- of the estimate being late is a parked turn, not a lost plane.
local function cooldownFor(dist)
    return 150 + math.min(500, dist * 5)
end

-- AA pressure on the straight corridor from `from` to `to`, in expected
-- damage per plane. Enemy AA is sampled at 4 points along the route plus
-- the target cell; remembered AA buildings add a second pass.
local function expectedWear(s, mem, from, to)
    -- Construct one AA index per observation, not once per target.
    if not s.sortieAA then
        local aa, seen = {}, {}
        for _, e in ipairs(s.contacts) do
            local spec = AA[e.type]
            if spec then
                aa[#aa+1] = {x=e.x,y=e.y,spec=spec}
                seen[U.cell(e.x,e.y)] = true
            end
        end
        for key, e in pairs(mem.enemyBldgs) do
            local spec = AA[e.type]
            if spec and not spec.mobile and not seen[key] then aa[#aa+1]={x=e.x,y=e.y,spec=spec} end
        end
        s.sortieAA = aa
    end
    local wear = 0
    local dx,dy = to.x-from.x,to.y-from.y
    local len2 = math.max(1,dx*dx+dy*dy)
    for _, e in ipairs(s.sortieAA) do
        local spec = e.spec
        local t = math.max(0,math.min(1,((e.x-from.x)*dx+(e.y-from.y)*dy)/len2))
        local onroute = U.dist2(e.x,e.y,from.x+t*dx,from.y+t*dy) <= spec.range*spec.range
        local inside = spec.mobile and U.dist2(e.x,e.y,to.x,to.y) <= (spec.range+4)^2
        if inside or onroute then wear = wear + spec.dmg*(spec.mobile and 1.2 or 2.4) end
    end
    return wear
end

-- Abstract target value (~ /120 of credit cost plus utility). Kill-list
-- deprivations mirror ops.buildingScore but stay local: this module is
-- self-contained per the tac/ contract.
local function targetValue(e, s, mem)
    local v = 0
    local info = K.units[e.type]
    local binfo = K.bldgs[e.type]
    if binfo then
        local kv = K.killValue[e.type] or 8
        v = kv * 3 + (binfo.cost or 800) / 120
        if binfo.kind == 'defense' and binfo.powered then v = v + 26 end
        if binfo.kind == 'power' and (mem.poweredDefenses or 0) >= 2
            and (mem.powerPlants or 99) <= 3 then v = v + 40 end
        if binfo.kind == 'production' then
            local n = mem._enemyBldgCounts and mem._enemyBldgCounts[e.type] or 2
            if n == 1 then v = v + 42 end
        end
    elseif info then
        v = (info.cost or 400) / 120
        -- armor specialists are what the wing exists to break (b58 chain);
        -- siege artillery is helpless against air.
        if e.type == 'TNKD' or e.type == 'TTNK' then v = v + 34
        elseif info.role == 'artillery' then v = v + 22
        elseif info.role == 'miner' then v = v + 12
        elseif info.role == 'mcv' then v = v + 30
        end
        if AA[e.type] then v = v + 10 end          -- enemy AA is also prey worth culling
    else
        v = 8
    end
    -- invaders near home are the protected-home case: always worth a sortie
    if mem.home and U.between(e, mem.home) < 30 then v = v + 25 end
    return v
end

-- ---------------------------------------------------------------- prepare
-- Runs each decision step after macro.plan. Maintains mem.sortie =
-- { planes={id->rec}, inflight={poskey->reserved dmg}, assign={id->tgt},
--   stats={strikes,kills,losses} } and may set plan.build.
function S.prepare(s, mem, plan, fam)
    local st = mem.sortie
    if not st then
        st = { planes = {}, inflight = {}, assign = {}, kills = 0, losses = 0, strikes = 0 }
        mem.sortie = st
    end

    -- ---- inventory ------------------------------------------------------
    local wing, ready = {}, {}
    for _, u in ipairs(s.units) do
        local spec = planeSpec(u.type)
        if spec then
            local rec = st.planes[u.id]
            if not rec then rec = { type = u.type, lastStrike = -10000, dist = 0 } st.planes[u.id] = rec end
            rec.type = u.type
            rec.alive = s.frame
            wing[#wing + 1] = u
            local h = mem.units[u.id]
            -- Ready = long past the round-trip cooldown of the last strike
            -- we emitted. A plane that never struck is ready.
            if s.frame - rec.lastStrike >= cooldownFor(rec.dist or 10) then
                ready[#ready + 1] = u
            end
        end
    end
    -- losses: previously seen planes that vanished without capture
    for id, rec in pairs(st.planes) do
        if not s.own[id] and rec.alive and s.frame - rec.alive > 4 then
            st.losses = st.losses + 1
            st.planes[id] = nil
            st.assign[id] = nil
        end
    end
    s.wing = #wing
    if #wing == 0 and not fam then return end

    -- Perimeter state: use unified combat-only homeThreat count.
    local invaded = s.homeThreat and s.homeThreat.rawCount or 0

    -- ---- decay inflight reservations & confirm kills --------------------
    -- Damage already committed ages out after the round-trip window.
    -- If a struck target disappears from contacts (and remembered buildings
    -- for structures) shortly after launch, credit a sortie kill.
    for key, inf in pairs(st.inflight) do
        if inf.tgt and not inf.counted and s.frame - (inf.at or 0) >= 24 and s.frame <= inf.untilFrame then
            local alive = s.enemy[inf.tgt] ~= nil
            if not alive and inf.isBldg then
                alive = mem.enemyBldgs[key] ~= nil
            end
            if not alive then
                st.kills = st.kills + 1
                inf.counted = true
            end
        end
        if s.frame > inf.untilFrame then st.inflight[key] = nil end
    end

    -- ---- candidate targets ----------------------------------------------
    -- Only targets with at least one LEGAL attack offer count: the offer
    -- list is the visibility/legality oracle (roster of real orders).
    -- Building targets are also remembered-position verified so a stale
    -- alias never flies a sortie into empty ground.
    local offered = {}
    for _, u in ipairs(wing) do
        for _, a in ipairs(s.orders[u.id] or {}) do
            if a.kind == 'attack' then
                local list = offered[a.target] or {}
                list[#list + 1] = u.id
                offered[a.target] = list
            end
        end
    end
    -- ---- preserve valid pending assignments across steps ----------------
    -- Pending assignments survive until issued by record() or invalidated,
    -- so a strike package isn't wiped and re-reserved before orders fire.
    local readySet = {}
    for _, r in ipairs(ready) do readySet[r.id] = true end
    local used = {}
    local pendingDmg = {}
    for id, asn in pairs(st.assign) do
        local u = s.own[id]
        local e = asn.tgt and s.enemy[asn.tgt]
        local stillOffered = false
        if u and e and readySet[id] and s.frame - asn.frame <= ASSIGN_TTL then
            for _, a in ipairs(s.orders[id] or {}) do
                if a.kind == 'attack' and a.target == asn.tgt then stillOffered = true break end
            end
        end
        if stillOffered then
            used[id] = true
            pendingDmg[asn.poskey] = (pendingDmg[asn.poskey] or 0) + (asn.hit or PLANES[u.type].hit)
        else
            st.assign[id] = nil
        end
    end

    local origin = mem.home or s.rally
    local candidates = {}
    for _, e in ipairs(s.contacts) do
        local ids = offered[e.id]
        if ids and #ids > 0 then
            local hp = K.hp(e.type)
            local eff = 0
            if hp then
                eff = hp * (e.health or 100) / 100
            elseif e.category == 'building' then
                eff = 600 * (e.health or 100) / 100   -- unknown building: mid steel estimate
            else
                local info = K.units[e.type]
                -- mobile unknowns: only bother when they look dangerous —
                -- a sortie on a stray rifle is a wasted load
                if info and ((info.vs or {}).arm or 0) >= 2 or (K.units[e.type] or {}).role == 'artillery' then
                    eff = 300 * (e.health or 100) / 100
                end
            end
            local pos = { x = e.x, y = e.y }
            local poskey = U.cell(math.floor(e.x + 0.5), math.floor(e.y + 0.5))
            local reserved = st.inflight[poskey]
            if reserved then eff = eff - reserved.dmg end
            if pendingDmg[poskey] then eff = eff - pendingDmg[poskey] end
            if eff > 0 then
                local v = targetValue(e, s, mem) - U.between(pos, origin) * 0.15
                if invaded >= 3 and mem.home and U.between(pos, mem.home) > 34 then
                    v = v - 100   -- home under assault: no offensive errands
                end
                if v > 0 then
                    candidates[#candidates + 1] = { e = e, eff = eff, v = v, ids = ids, pos = pos, poskey = poskey }
                end
            end
        end
    end
    table.sort(candidates, function(a, b) return a.v > b.v end)

    -- ---- risk + grouping + assignment ------------------------------------
    -- Greedy top-down: each candidate gets ceil(eff/hit) ready planes that
    -- carry a legal offer for it, up to STRIKE_CAP and AA attrition limits.
    for ci, c in ipairs(candidates) do
        if ci > 20 then break end
        -- planes legally offered this target and still unassigned
        local pool = {}
        for _, id in ipairs(c.ids) do
            if not used[id] and readySet[id] then
                local u = s.own[id]
                local rec = st.planes[id]
                if u and rec then pool[#pool + 1] = u end
            end
        end
        if #pool > 0 then
            -- expected AA wear per plane on this sortie
            -- budget: how many planes does the kill need? mix hits greedily
            local need, dmg = 0, 0
            local sorted = {}
            for _, u in ipairs(pool) do sorted[#sorted + 1] = u end
            table.sort(sorted, function(a, b)
                if PLANES[a.type].hit ~= PLANES[b.type].hit then
                    return PLANES[a.type].hit > PLANES[b.type].hit  -- beagles first: smallest overshoot
                end
                return (a.health or 100) > (b.health or 100)       -- healthier airframes first
            end)
            for _, u in ipairs(sorted) do
                if dmg < c.eff and need < STRIKE_CAP then
                    need = need + 1
                    -- One full ammo load is exact weapon damage; health affects
                    -- survival budget, never weapon multiplier.
                    dmg = dmg + PLANES[u.type].hit
                end
            end
            local canKill = dmg >= c.eff and need > 0
            local chip = not canKill and #pool >= 2
            -- only strike when (a) the package kills outright, or (b) a
            -- >=2-plane chip run removes at least 60% of the bar and the
            -- target is worth bleeding (defenses/power/production)
            local worthwhile = canKill or (chip and c.v >= 55 and dmg >= c.eff * 0.6)
            if worthwhile then
                local wear = expectedWear(s, mem, origin, c.pos)
                local minHp = math.huge
                for i = 1, need do
                    local u = sorted[i]
                    local uhp = PLANES[u.type].hp * ((u.health or 100) / 100)
                    if uhp < minHp then minHp = uhp end
                end
                local spec = PLANES[sorted[1].type]
                local hpBudget = minHp * 0.9   -- a pass expected to down the weakest airframe is a suicide sortie
                local riskCost = wear / spec.hp * spec.cost * math.max(1, need)
                local gain = c.v * 40
                if wear < hpBudget and gain > riskCost * 1.2 then
                    for i = 1, need do
                        local u = sorted[i]
                        st.assign[u.id] = {
                            tgt = c.e.id, pos = c.pos, poskey = c.poskey,
                            frame = s.frame, hit = PLANES[u.type].hit,
                            isBldg = c.e.category == 'building',
                        }
                        used[u.id] = true
                    end
                end
            end
        end
    end

    -- ---- production -------------------------------------------------------
    -- Meaningful-only buy (no blind escalation): pads exist with spare
    -- docking slots, the wing is either finding kills or has credible
    -- targets waiting, and losses do not outrun kills. The macro layer's
    -- own armor-specialist wing buy stays untouched; this supplements it
    -- only when a genuine sortie picture exists. Priority is deliberately
    -- below armor/counter production so plane buys never starve the
    -- ground answer (affordability vs value).
    if fam then
        local airType = fam.air
        local pads = (s.count.GAAIRC or 0) + (s.count.AMRADR or 0)
        local room = pads * PAD_CAPACITY - #wing - (s.queued[airType] or 0)
        local cred = s.cash.credits
        local bleeding = st.losses >= 3 and st.losses > st.kills + 1
        local waiting = #candidates > 0 and #ready > 0
        local wingless = #wing == 0 and #candidates > 0 and pads > 0
        local want = airType and s.offered[airType] and room > 0
            and cred >= 1400 + (plan.savingGoal or 0)
            and not bleeding and not mem.recovering and invaded < 3
            and (wingless or (#wing < 4 and (waiting or st.kills > 0)) or
                 (#wing < 2 and mem.armorSpecHigh and mem.armorSpecHigh >= 2))
        if want and (not plan.build or (plan.priority or 0) < 90) then
            plan.build, plan.priority = s.offered[airType], 90
        end
    end
end

-- ---------------------------------------------------------------- intent
-- Returns handled [, action, priority] exactly like the other tac modules.
-- Assigned planes emit their legal attack offer; everything else returns
-- handled-with-no-order so the generic intent never launches them blind.
function S.intent(s, u)
    local spec = planeSpec(u.type)
    if not spec then return false end
    local st = s.mem and s.mem.sortie
    if not st then return true end   -- no coordinator state: hold at pad
    local asn = st.assign and st.assign[u.id]
    if asn then
        if s.frame - asn.frame > ASSIGN_TTL then
            st.assign[u.id] = nil
            return true
        end
        local e = s.enemy[asn.tgt]
        if not e then
            st.assign[u.id] = nil     -- target died or left vision mid-step
            return true
        end
        for _, a in ipairs(s.orders[u.id] or {}) do
            if a.kind == 'attack' and a.target == asn.tgt then
                -- do not re-issue while our own strike order is still young:
                -- re-issuing mid-flight just restarts the same approach
                local h = s.mem.units[u.id]
                if h and h.target == asn.tgt and s.frame - h.sent < 60 then
                    return true
                end
                -- record for reservation accounting: actual admission is
                -- confirmed by arbitration via record()
                return true, a, 118 + (e.category == 'building' and 4 or 0)
            end
        end
        -- no live offer for the assigned target this step (visibility
        -- flicker): wait for the coordinator's next pass, stay parked
        return true
    end
    -- Unassigned: parked. That is a legitimate state — a harrier in the
    -- air without a finishing target is exposure without value. If the
    -- naval picture wants a scout, defer to it explicitly.
    if s.naval and s.naval.goal then return false end
    return true
end

-- ---------------------------------------------------------------- record
-- Called for emitted orders after arbitration (mirrors lift/gunners).
-- Confirms the strike: start the cooldown clock from the real send frame
-- and carry the plane's distance for the round-trip estimate.
function S.record(s, a)
    local st = s.mem and s.mem.sortie
    if not st or not a.unit then return end
    local rec = st.planes[a.unit]
    if not rec then return end
    if a.kind == 'attack' then
        local tgt = s.enemy[a.target]
        local asn = st.assign[a.unit]
        rec.lastStrike = s.frame
        local u = s.own[a.unit]
        local dist = (u and tgt) and U.between(u, tgt) or 20
        rec.dist = dist
        st.strikes = st.strikes + 1
        -- Record inflight damage ONLY once the attack order actually passed arbitration.
        local hit = (asn and asn.hit) or (PLANES[rec.type] and PLANES[rec.type].hit) or 150
        local poskey = (asn and asn.poskey) or (tgt and U.cell(math.floor(tgt.x + 0.5), math.floor(tgt.y + 0.5)))
        if poskey then
            local cur = st.inflight[poskey]
            local untilF = s.frame + cooldownFor(dist) + 120
            if cur and s.frame <= cur.untilFrame then
                cur.dmg = cur.dmg + hit
                cur.untilFrame = math.max(cur.untilFrame, untilF)
                cur.tgt = a.target
                cur.at = s.frame
            else
                st.inflight[poskey] = {
                    dmg = hit, untilFrame = untilF, tgt = a.target,
                    at = s.frame, isBldg = (asn and asn.isBldg) or (tgt and tgt.category == 'building'),
                }
            end
        end
        st.assign[a.unit] = nil
    end
end

return S
