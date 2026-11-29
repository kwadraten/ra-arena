-- main.lua: iron entry point.
--
-- Multi-order control loop: collects scored bids from every subsystem and
-- emits the top N as an array when the runtime supports it
-- (api.maxOrdersPerStep > 1), falling back to the single best order on
-- legacy backends. Conflict resolution: one order per unit per step;
-- production/dedup handled per lane.

local util = require("lib.util")
local K = require("lib.knowledge")
local state = require("lib.state")
local macro = require("lib.macro")
local ops = require("lib.ops")
local sq = require("lib.squad")
local tac = require("tac")

local mem = state.newMemory()
local objectives = require('lib.objectives')
local lift = require('tac.engineer_lift')
local gunners = require('tac.gunners')

return function(api)
    -- Late-game orders persist in the sim. At four-frame observation rates
    -- rescoring unchanged paths burns the match-wide instruction allowance.
    local now = api.frame()
    local cadence=now>15000 and 40 or now>5000 and 24 or 0
    if mem.lastDecision and now-mem.lastDecision < cadence then return nil end
    mem.lastDecision = now
    local s = state.fold(api, mem)
    if not s then return nil end
    s.mem = mem
    if not mem.faction then return nil end
    if not s.rally then return nil end
    local fam = mem.faction

    ops.update(s, mem)
    lift.prepare(s,mem,fam)
    gunners.prepare(s,mem)
    local plan = macro.plan(s, api, mem, fam)
    if not plan then return nil end
    objectives.scouts(s,mem,fam,api)

    -- squads influence unit stances; absent on small armies
    local squads = sq.assign(s, mem, plan)
    local unitSquad = {}
    if squads then
        for _, group in pairs(squads) do
            -- compute one fight verdict per squad per step, at the squad's
            -- centroid: cheap and shared by all members.
            if #group.ids > 0 then
                local cx, cy, n = 0, 0, 0
                for _, id in ipairs(group.ids) do
                    local m = s.own[id]
                    if m then cx, cy, n = cx + m.x, cy + m.y, n + 1 end
                end
                if n > 0 then
                    cx, cy = cx / n, cy / n
                    group.fightVerdict = sq.shouldFight(group.ids, s, mem, cx, cy, group.stance)
                end
            end
            for _, id in ipairs(group.ids) do
                unitSquad[id] = { squad = group, stance = group.stance }
            end
        end
    end

    -- focus-fire allocation, rebuilt per step
    local focusAlloc = {}
    s.captureClaims = {}
    for _, u in ipairs(s.units) do
        local h = mem.units[u.id]
        if s.engineers[u.id] and h.target and s.frame-h.sent < 420 then
            s.captureClaims[h.target] = u.id
        end
    end

    -- ---- collect bids: {action, priority} sorted at the end
    local bids = {}

    -- macro plan's build/production pick
    if plan.build then
        bids[#bids + 1] = { action = plan.build, priority = plan.priority }
    end

    -- ---- treasury triage: construction serialization.
    --
    -- Failure mode observed vs brutal (b60, the hold/resume oscillation):
    -- a building under construction drains ~1.4 credits/frame — more than
    -- total income at low miner counts — while unit production drains
    -- 0.63+ on top. Running both simultaneously means BOTH auto-pause
    -- from starvation, the hold/resume logic flaps between them, and
    -- nothing finishes for thousands of frames. Human players know this
    -- instinctively: you don't build a tank while the war factory is
    -- going up. Doctrine:
    --   1. While any building is under construction and the treasury is
    --      not rich, ALL non-miner unit production holds. The building
    --      gets every credit of income and finishes fast.
    --   2. Buildings are never held for poverty — holding the building
    --      to feed units just recreates the dual-starvation (the units
    --      then drain the treasury the building needed).
    --   3. Units resume only when no building is under construction or
    --      the treasury is genuinely rich.
    --   4. Inversion: during a real invasion the priorities flip — hold
    --      the building, finish the defense units.
    if not mem.holdCtl then mem.holdCtl = {} end
    local critCash = 420
    local savingsActive = (plan.savingGoal or 0) > 0 and s.cash.credits < (plan.savingGoal or 0)
    local richCash = 1500
    local buildingBuilding, unitBuilding = nil, false
    for _, p in ipairs(s.production) do
        local isBldgRow = p.category == "building" or p.category == "defense"
        if isBldgRow and p.state == "building" then
            buildingBuilding = p
        elseif not isBldgRow and (p.state == "building" or p.state == "paused") then
            unitBuilding = true
        end
    end
    -- Invasion inversion only: a genuine assault inside the perimeter
    -- makes defense units more urgent than the building. Peacetime
    -- construction NEVER holds for units (rule 2).
    local invCount = 0
    if mem.home then
        for _, e in ipairs(s.contacts or {}) do
            if e.category ~= "building" and util.between(e, mem.home) < 16 then
                invCount = invCount + 1
            end
        end
    end
    if invCount >= 3 and s.cash.credits < critCash and buildingBuilding and unitBuilding then
        for _, a in ipairs(api.actions("hold")) do
            if a.kind == "hold" and a.category == "building"
                and a.type == buildingBuilding.type then
                bids[#bids + 1] = { action = a, priority = 115 }
                mem.holdCtl[a.type] = s.frame
                util.log(api, "hold", a.type, "cash", s.cash.credits)
                break
            end
        end
    end
    -- Construction serialization: while a building is going up and the
    -- treasury is not rich, every non-miner unit in flight holds. This
    -- subsumes the old savings-accumulation hold: the savings goal banks
    -- cash exactly because nothing else is allowed to eat it.
    -- Serialization relaxed (b73 drain measurement): net cash drain during
    -- solo construction is ZERO in median — income covers the build. The
    -- old doctrine (hold all units below richCash=1500 during construction)
    -- was mathematically equivalent to "no army ever", since construction
    -- is nearly continuous. Holds now fire only when the treasury is
    -- actually critical (below 500): at that point every credit of income
    -- must feed the in-flight rows. Savings-active holds are unchanged —
    -- they are the accumulation mechanism, not construction discipline.
    if (buildingBuilding and s.cash.credits < 500) or savingsActive then
        -- one hold per type per step: two rows in the same lane or a type
        -- already held by the building-triage above must not duplicate —
        -- the platform rejects duplicate actors outright (b56 forfeit).
        local heldTypes = {}
        for _, p in ipairs(s.production) do
            -- defense-category rows are BUILDINGS (pillboxes, towers) in a
            -- separate queue — freezing them is never savings discipline,
            -- and it ping-ponged against the resume logic every 4 frames
            -- (b65: GAPILL hold/resume x30 while the radar starved).
            local isBldgRow = p.category == "building" or p.category == "defense"
            if not isBldgRow and p.state == "building" and not heldTypes[p.type] then
                local uinfo = K.units[p.type]
                local exempt = uinfo and uinfo.role == "miner"
                if not exempt then
                    for _, a in ipairs(api.actions("hold")) do
                        if a.kind == "hold" and a.category == p.category
                            and a.type == p.type then
                            bids[#bids + 1] = { action = a, priority = 114 }
                            mem.holdCtl[a.type] = s.frame
                            heldTypes[p.type] = true
                            util.log(api, "hold-save", a.type, "cash", s.cash.credits)
                            break
                        end
                    end
                end
            end
        end
    end

    -- ---- poverty trap escape: cancel starved lane heads.
    --
    -- Death spiral signature (b13): a half-built tank auto-pauses from
    -- starvation, keeps absorbing every drip of income at 0 net progress,
    -- and cash can NEVER accumulate toward the recovery miner that would
    -- fix the income problem. Income math: ~0.5 credits/frame/miner vs.
    -- tank drain ~0.63/frame — one tank out-spends two miners.
    -- Rule: when the vehicle lane head is starvation-paused at low
    -- progress, and a recovery miner is warranted, cancel the head and
    -- let the treasury fill. Sunk cost hurts; eternal starvation hurts
    -- more. Above 65% progress the unit is almost done — let it finish.
    if s.cash.credits < 1100 and fam then
        local headType, headProgress, headIsMiner = nil, 0, false
        local headCategory = "vehicle"
        for _, p in ipairs(s.production) do
            if p.category == "vehicle" and p.state == "paused" then
                headType, headProgress = p.type, p.progress or 0
                headIsMiner = K.units[p.type] and K.units[p.type].role == "miner"
                break
            end
        end
        -- Infantry lane symmetry (b68): a paused 3% dog corked the infantry
        -- queue for 5000 frames — GGI counters could never even ENTER
        -- production because the lane was occupied. The vehicle-only
        -- version of this rule left half the treasury trapped.
        if not headType then
            for _, p in ipairs(s.production) do
                if p.category == "infantry" and p.state == "paused" then
                    headType, headProgress = p.type, p.progress or 0
                    headCategory = "infantry"
                    break
                end
            end
        end
        -- never cancel a MANUALLY held unit: the hold is the treasury
        -- discipline working as designed, not starvation. b61 oscillation:
        -- produce FV -> hold-save (savings) -> cancel-starved reads the
        -- manual pause as starvation -> cancel -> reproduce, 4-frame cycle
        -- that churned the vehicle lane so the recovery miner never even
        -- entered the queue.
        -- Manual-hold immunity EXPIRES (b68 treasury deadlock autopsy):
        -- the hold was legitimate while construction/savings drained the
        -- treasury, but once income is dead the cash can never reach the
        -- resume threshold (1200) NOR the recovery-miner floor (1200) —
        -- the only escape is liquidating the half-built unit for its
        -- refund, and the permanent immunity blocked exactly that. After
        -- 1000 frames a stale hold is indistinguishable from starvation.
        if headType and mem.holdCtl and mem.holdCtl[headType]
            and s.frame - mem.holdCtl[headType] < 1000 then
            headType = nil
        end
        local minerCount = s.count[fam.miner] or 0
        if headType and not headIsMiner and headProgress < 65
            and minerCount < 4 and (s.count[fam.factory] or 0) > 0 then
            for _, a in ipairs(api.actions("cancel")) do
                if a.kind == "cancel" and a.type == headType and a.category == headCategory then
                    bids[#bids + 1] = { action = a, priority = 124 }
                    mem.holdCtl[headType] = nil
                    util.log(api, "cancel-starved", headType, headProgress, "cash", s.cash.credits)
                    break
                end
            end
        end
    end

    -- Tech-row liquidation (b46 deadlock anatomy): a building-lane tech row
    -- (radar/depot/tech) paused by OutOfFunds never finishes and never
    -- refunds — b46's GAAIRC sat paused for 4000 frames of continuous
    -- invasion, the savings gate meanwhile froze every credit below 1250,
    -- and recovery miners/GGI counters both starved behind a building
    -- we couldn't use and wouldn't cancel. During recovery or invasion,
    -- luxury tech rows are liquidated: the refund is immediate war funds.
    -- Trigger discipline (b52 oscillation autopsy): recovery-triggered
    -- liquidation burned legitimately-queued radar progress over and over —
    -- the radar gets queued in recovery gaps (recovery clears when the
    -- replacement miner arrives), then a fresh starvation event re-triggers
    -- recovery and the liquidation destroys the radar's sunk progress.
    -- Meanwhile scorched-sell already handles the zero-income recovery
    -- case. Liquidation is reserved for the true emergency: a real force
    -- deep inside the perimeter, where the war fund matters more than any
    -- tech. Anything less is churn.
    if s.contacts and #s.contacts > 0 then
        local invasionCount = 0
        if mem.home then
            for _, e in ipairs(s.contacts or {}) do
                if e.category ~= "building" and util.between(e, mem.home) < 16 then
                    invasionCount = invasionCount + 1
                end
            end
        end
        if invasionCount >= 3 then
            for _, p in ipairs(s.production) do
                if p.category == "building" and p.state == "paused" then
                    local pinfo = K.bldgs[p.type]
                    -- luxury = anything not on the production path: radar,
                    -- tech, repair depot, defenses. Power/refinery/factory/
                    -- barracks rows are the war effort itself.
                    local luxury = pinfo and pinfo.kind ~= "power"
                        and pinfo.kind ~= "refinery" and pinfo.kind ~= "production"
                        and pinfo.kind ~= "conyard"
                    -- Never liquidate the tech path while armor specialists
                    -- are the threat (b58: cancel-tech destroyed the radar
                    -- 200 frames before completion against a TNKD wave —
                    -- burning the exact building whose cannon/ORCA unlocks
                    -- are the ONLY answer to that wave). When the siege is
                    -- tank destroyers, tech IS the war fund.
                    if luxury and (mem.armorSpecHigh or 0) >= 2
                        and (p.type == fam.radar or p.type == fam.tech) then
                        luxury = false
                    end
                    if luxury then
                        for _, a in ipairs(api.actions("cancel")) do
                            if a.kind == "cancel" and a.type == p.type and a.category == "building" then
                                bids[#bids + 1] = { action = a, priority = 123 }
                                util.log(api, "cancel-tech", p.type, p.progress or 0, "cash", s.cash.credits,
                                    "rec", mem.recovering and 1 or 0, "inv", invasionCount)
                                break
                            end
                        end
                        break
                    end
                end
            end
        end
    end
    -- Resume anything we manually held once the treasury can feed it.
    -- The correct bar is the macro savings goal: the savings gate already
    -- stops units from eating below it, so cash accumulates toward it no
    -- matter how busy the lanes are. Resuming below it just re-creates the
    -- starvation ping-pong the hold was meant to end (observed b8: a held
    -- power plant + continuous miner production parked cash at ~450
    -- forever, resume never fired, no power -> slow everything -> dead).
    -- Hysteresis discipline (b56 forfeit autopsy): the resume threshold
    -- (savingGoal - 200) sat BELOW the savings-release line (savingGoal),
    -- so in the 1800-2000 band a unit was hold-saved one step and resumed
    -- the next — worse, when the hold and the resume landed in the SAME
    -- step the platform rejected the decision as a duplicate actor and
    -- the match was forfeited outright. Rules: never resume a type in the
    -- same frame it was held, and never resume a non-miner unit while the
    -- treasury is still below the savings goal — it would be re-held
    -- immediately anyway.
    local resumeAt = math.max(700, (plan.savingGoal or 0) - 200)
    if s.cash.credits >= richCash or s.cash.credits >= resumeAt then
        for typeId, heldFrame in pairs(mem.holdCtl) do
            if heldFrame ~= s.frame then
                local uinfo = K.units[typeId]
                local savingsBlocked = savingsActive and uinfo and uinfo.role ~= "miner"
                -- serialization gate: units stay frozen while a building is
                -- still under construction and the treasury is not rich —
                -- resuming them mid-construction is exactly the dual-drain
                -- oscillation this system exists to end (b60: radar held
                -- and resumed across 5000 frames without completing).
                local serializeBlocked = buildingBuilding and uinfo and uinfo.role ~= "miner"
                    and s.cash.credits < 500
                -- buildings are exempt from the savings block: a held power
                -- plant or refinery must finish or nothing else matters.
                local isBuilding = K.bldgs[typeId] ~= nil
                if not ((savingsBlocked or serializeBlocked) and not isBuilding) then
                    for _, a in ipairs(api.actions("resume")) do
                        if a.kind == "resume" and a.type == typeId then
                            bids[#bids + 1] = { action = a, priority = 100 }
                            mem.holdCtl[typeId] = nil
                            util.log(api, "resume", typeId, "cash", s.cash.credits)
                            break
                        end
                    end
                end
            end
        end
    end

    -- MCV relocation when the base is not deployed yet.
    if s.mcv and not s.yard and not (plan.build and plan.build.kind == "deploy") then
        local h = mem.units[s.mcv.id]
        if h and s.frame-h.sent >= 50 and (not h.dst or s.frame-h.moved > 75 or util.between(s.mcv,h.dst)<1.5) then
            local ground={}
            for _,p in ipairs(api.terrain()) do ground[util.cell(p.x,p.y)]=p.kind end
            for _, a in ipairs(s.orders[s.mcv.id] or {}) do
                if a.kind == "move" then
                    -- Prefer a fully observed, clear footprint. Hugging the
                    -- original spawn walks into narrowing map-edge slivers.
                    local rank=86
                    for x=a.x-1,a.x+2 do for y=a.y-1,a.y+2 do
                        local k=ground[util.cell(x,y)]
                        rank=rank+(k==0 and 2 or k==nil and -2 or 0)
                    end end
                    if h.visits[util.cell(a.x, a.y)] then rank = rank - 20 end
                    bids[#bids + 1] = { action = a, priority = rank }
                end
            end
        end
    end

    -- repair/sell candidates (CnCNet backend only; absent elsewhere)
    for _, a in ipairs(api.actions("repair")) do
        local b = s.own[a.unit]
        if b and b.health and b.health <= 55 and s.cash.credits >= 300 then
            local binfo = K.bldgs[b.type]
            local rank = (binfo and binfo.kind == "defense") and 96 or 88
            bids[#bids + 1] = { action = a, priority = rank }
        end
    end

    -- A captured, exposed second yard has already denied rebuilding. On
    -- a long map sell it for cash and local infantry instead of rebuilding
    -- our own expensive production next to the opponent's entire army.
    if (s.count[fam.yard] or 0)>1 and util.between(mem.home,s.rally)>=28 then
        for _,a in ipairs(api.actions('sell')) do
            local b=s.own[a.unit]
            if b and b.type==fam.yard and util.between(b,mem.home)>24 then
                bids[#bids+1]={action=a,priority=128}
                break
            end
        end
    end

    -- Scorched-earth recovery (b38 endgame autopsy): zero miners + zero
    -- income + cash below the miner price = permanent death by arithmetic —
    -- cash sat at exactly 200 for 7000 frames while five buildings rusted.
    -- A building is worth nothing if the economy is dead; selling one funds
    -- the miner that restarts everything. Sell order: tech structures first
    -- (radar/depot/tech — useless without an army), never the construction
    -- yard, never the refinery while a miner might still dock. Half the
    -- sale price is the refund; a 1000-cost radar returns 500.
    do
        local miners = 0
        for _, u in ipairs(s.units) do
            local ui = K.units[u.type]
            if ui and ui.role == "miner" then miners = miners + 1 end
        end
        -- ONE sale per decision burst: the observation is stale until the
        -- next step, and selling everything at once is exactly what b39 did —
        -- seven buildings liquidated in 24 frames including the factory and
        -- refineries, the very production path the miner needed. The goal
        -- is 1400 for one miner, not a yard sale.
        if miners == 0 and s.cash.credits < 1350 and mem.recovering then
            local best, bestRank
            local surplus = (s.cash.powerOutput or 0) - (s.cash.powerDrain or 0)
            for _, a in ipairs(api.actions("sell")) do
                local binfo = K.bldgs[a.type]
                local rank = 0
                if binfo then
                    -- Production path is untouchable: factory makes the
                    -- miner, refinery docks it, barracks is the only
                    -- infantry spine, yard rebuilds everything else.
                    if binfo.kind == "radar" or binfo.kind == "tech" or binfo.kind == "repair" then
                        rank = 100 + (binfo.cost or 0) / 50  -- radar/depot/tech: pure luxury
                    elseif binfo.kind == "power" and surplus > 150 then
                        rank = 40  -- surplus power only; a browned-out base builds nothing
                    elseif binfo.kind == "defense" then
                        rank = 30
                    end
                end
                if not bestRank or rank > bestRank then best, bestRank = a, rank end
            end
            if best and bestRank > 0 then
                bids[#bids + 1] = { action = best, priority = 119 }
                util.log(api, "scorched-sell", best.type, "cash", s.cash.credits)
            end
        end
    end

    for _, u in ipairs(s.units) do
        local handled,a,p=lift.intent(u,s)
        if not handled then handled,a,p=gunners.intent(s,u) end
        if not handled then a,p=tac.unitIntent(u, s, plan, fam, unitSquad[u.id], focusAlloc) end
        if a then bids[#bids + 1] = { action = a, priority = p } end
        if a and a.kind == "attack" then focusAlloc[a.target] = (focusAlloc[a.target] or 0) + 20 end
        if a and a.kind == "capture" then s.captureClaims[a.target] = u.id end
    end

    -- Keep harvesters busy: low-priority fallback. Re-issuing harvest mid-trip
    -- resets the miner's job (observed: miners oscillating in place, zero
    -- income, production stalls for minutes). Only re-issue when the miner
    -- has been stationary for a while.
    for _, a in ipairs(api.actions("harvest")) do
        local u = s.own[a.unit]
        local h = mem.units[a.unit]
        if u and h then
            if h.lastX == nil then
                -- first sighting: record position but do NOT treat it as
                -- movement — a freshly-built idle miner is exactly what the
                -- harvest fallback exists for.
                h.lastX, h.lastY = u.x, u.y
            elseif h.lastX ~= u.x or h.lastY ~= u.y then
                h.lastX, h.lastY, h.lastMove = u.x, u.y, s.frame
            end
            -- A miner with no recorded movement is treated as long-idle:
            -- en-route miners constantly update lastMove, so this only
            -- affects miners that have genuinely never budged since we
            -- first saw them.
            local idle = h.lastMove and (s.frame - h.lastMove) or 1000
            if idle >= 120 and s.frame - h.sent >= 120 then
                bids[#bids + 1] = { action = a, priority = 20 }
            end
        end
    end

    if #bids == 0 then return nil end

    -- ---- conflict resolution + top-N emission
    -- One order per unit; production orders have no unit but conflict per
    -- lane in practice (queueing the same lane twice per step is waste).
    table.sort(bids, function(a, b) return a.priority > b.priority end)
    local cap = 1
    if api.limits then
        local lim = api.limits()
        if lim and lim.maxOrdersPerStep then cap = math.max(1, lim.maxOrdersPerStep) end
    end
    local usedUnits, usedLanes = {}, {}
    local out = {}
    for _, bid in ipairs(bids) do
        local a = bid.action
        local key = a.unit
        local laneKey
        if not key and (a.kind == "produce" or a.kind == "place" or a.kind == "cancel"
                        or a.kind == "hold" or a.kind == "resume") then
            -- Platform law (BotSession.cs keying): produce/hold/resume/
            -- cancel/place ALL share the key "production:<category>" — one
            -- queue operation per category per step, and a duplicate is an
            -- INSTANT FORFEIT (b56: produce CMIN + resume MTNK in the same
            -- vehicle lane ended the match). The earlier "complementary
            -- keyspace" assumption was simply wrong. Control ops and
            -- produces now compete for the same lane key by priority.
            laneKey = "lane:" .. (a.category or a.kind)
        end
        local blocked = key and usedUnits[key] or laneKey and usedLanes[laneKey]
        if not blocked then
            out[#out + 1] = a
            if key then usedUnits[key] = true end
            if laneKey then usedLanes[laneKey] = true end
            if #out >= cap then break end
        end
    end

    -- record + bookkeeping
    for _, a in ipairs(out) do
        state.recordOrder(s, mem, a)
        lift.record(s,a)
        gunners.record(s,a)
    end

    -- Sparse decision log (P8 trace channel; no-op when unavailable).
    -- Only log production/placement/hold/resume events plus a periodic
    -- heartbeat, so the 4 KiB/step budget is never threatened.
    for _, a in ipairs(out) do
        if a.kind == "produce" or a.kind == "place" or a.kind == "hold" or a.kind == "resume" then
            util.log(api, "f" .. s.frame, a.kind, a.type or a.unit or "?", "cash", s.cash.credits)
        end
    end
    if s.frame % 480 == 0 then
        util.log(api, "hb f" .. s.frame, "cash", s.cash.credits, "tanks", #s.tanks,
            "units", #s.units, "save", plan.savingGoal or 0)
    end

    if cap > 1 and #out > 1 then
        local ids = {}
        for i, a in ipairs(out) do ids[i] = a.id end
        return ids
    end
    return out[1].id
end
