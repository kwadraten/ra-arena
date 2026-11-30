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
local regions=require('lib.regions')
local recon=require('lib.recon')
local macro = require("lib.macro")
local ops = require("lib.ops")
local sq = require("lib.squad")
local tac = require("tac")

local mem = state.newMemory()
local objectives = require('lib.objectives')
local lift = require('tac.engineer_lift')
local gunners = require('tac.gunners')
local backdoor = require('tac.backdoor_watch')
local naval = require('tac.naval')
local sortie = require('tac.sortie')
local garrison = require('tac.garrison')
local cashout = require('tac.miner_cashout')

return function(api)
    -- Late-game orders persist in the sim. At four-frame observation rates
    -- rescoring unchanged paths burns the match-wide instruction allowance.
    local now = api.frame()
    -- After a normal game's worth of scouting/tech, allow the attack and
    -- harvest missions to run. The worker's instruction budget is per match,
    -- even in a 60-minute round. Keep macro/defense active at every wakeup.
    -- Separate combat-response cadence from peaceful macro cadence while
    -- staying safely inside the match-wide Lua instruction budget (even at 60m+).
    -- Because urgent combat units & pending sorties ALWAYS run first every step
    -- (no 10-step rotation wait), 24-80f combat cadence gives 10x faster combat
    -- response than the old blind rotation while using less total budget.
    local cadence
    if mem.combatActive then
        cadence = now > 40000 and 128 or now > 24000 and 80 or now > 15000 and 48 or now > 5000 and 24 or 8
    else
        cadence = now > 40000 and 224 or now > 24000 and 128 or now > 15000 and 64 or now > 5000 and 32 or 8
    end
    -- Full-map contacts remain visible even in a quiet district. Bound the
    -- lifetime cost as well as each decision; existing missions keep running.
    if mem.crowded then cadence = math.max(cadence, now > 12000 and 256 or now > 4000 and 160 or 48) end
    -- A long FFA can become sparse after several armies are eliminated.
    -- Keep the lifetime budget bounded instead of returning to the faster
    -- small-skirmish cadence while all our economy/terrain memory remains.
    if now>40000 then cadence=math.max(cadence,now>75000 and 384 or 256) end
    if mem.lastDecision and now-mem.lastDecision < cadence then
        return backdoor.urgent(api,mem,now)
    end
    mem.lastDecision = now
    local s = state.fold(api, mem)
    if not s then return nil end
    s.mem = mem
    mem.crowded = #s.contacts >= 45
    if not mem.faction then return nil end
    if not s.rally then return nil end
    local fam = mem.faction

    -- Dense battlefields alternate strategic and tactical work. Only scalar
    -- plans persist: production and command candidates always come from this
    -- observation. This bounds a decision without dropping visible enemies.
    local dense = #s.contacts > 60
    local macroStep = not dense or not mem.densePlan or mem.denseNext
    if dense then mem.denseNext = not macroStep end
    if macroStep then
        ops.update(s, mem)
        regions.observe(s,mem)
        recon.observe(s,mem)
    end
    lift.prepare(s,mem,fam)
    gunners.prepare(s,mem)
    local plan
    if macroStep then
        plan = macro.plan(s, api, mem, fam)
        if not plan then return nil end
        if dense then
            mem.densePlan = {goal=plan.goal, stage=plan.stage, cannon=plan.cannon,
                committed=plan.committed, agenda=plan.agenda, front=plan.front,
                savingGoal=plan.savingGoal, savingFor=plan.savingFor,
                airCoverNeeded=plan.airCoverNeeded, emplacement=plan.emplacement}
            mem.denseSolver = s.solver
        end
        naval.prepare(s,mem,plan)
    else
        local p=mem.densePlan
        plan={goal=p.goal,stage=p.stage,cannon=p.cannon,committed=p.committed,
            agenda=p.agenda,front=p.front,savingGoal=p.savingGoal,savingFor=p.savingFor,
            airCoverNeeded=p.airCoverNeeded,emplacement=p.emplacement}
        s.agenda,s.solver=plan.agenda,mem.denseSolver
    end
    sortie.prepare(s,mem,plan,fam)
    garrison.prepare(s,mem,plan,fam,api)
    objectives.scouts(s,mem,fam,api)

    -- squads influence unit stances; absent on small armies
    local squads = not (dense and macroStep) and sq.assign(s, mem, plan)
    local unitSquad = {}
    if squads then
        for name, group in pairs(squads) do
            -- compute one squad-level combat state + shared focus target per step
            if #group.ids > 0 then
                local cx, cy, n = 0, 0, 0
                for _, id in ipairs(group.ids) do
                    local m = s.own[id]
                    if m then cx, cy, n = cx + m.x, cy + m.y, n + 1 end
                end
                if n > 0 then
                    cx, cy = cx / n, cy / n
                    sq.evaluate(name, group, s, mem, cx, cy)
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
    -- Visible backdoor play: ingress picket and saboteur intercept, using
    -- existing units and this step's legal action offers only.
    local bids={}
    if s.captureBase and api.order then
        for _, cap in ipairs(s.captureBase.capabilities or {}) do
            if cap == 'primary_factory' then
                local id=api.order('primary_factory',s.captureBase.id)
                if id then bids[#bids+1]={action={id=id,kind='primary_factory',unit=s.captureBase.id},priority=140} end
                break
            end
        end
    end
    for _, b in ipairs(backdoor.plan(s, mem, fam) or {}) do
        bids[#bids + 1] = b
    end

    -- macro plan's multi-lane build/production picks + any naval/sortie override
    if plan.builds and #plan.builds > 0 then
        for _, b in ipairs(plan.builds) do
            bids[#bids + 1] = { action = b.action, priority = b.priority }
        end
    end
    if plan.build then
        local seen = false
        for _, b in ipairs(plan.builds or {}) do
            if b.action == plan.build then seen = true break end
        end
        if not seen then
            bids[#bids + 1] = { action = plan.build, priority = plan.priority }
        end
    end

    -- Production control: bid from the observed queues; remember only the
    -- commands that arbitration actually emits.
    if not mem.holdCtl then mem.holdCtl = {} end
    local critCash = 420
    local savingsActive = (plan.savingGoal or 0) > 0 and s.cash.credits < (plan.savingGoal or 0)
    local richCash = 1500
    local buildingBuilding, unitBuilding = nil, false
    -- Measure an uninterrupted pause on the *observed lane head*. A change
    -- of product, state or progress starts a new timer (including after a
    -- rejected/stale order). Queued followers are not stalled heads.
    local pauses = {}
    for _, p in ipairs(s.production) do
        if p.state == 'paused' then
            local old = mem.pauses and mem.pauses[p.category]
            pauses[p.category] = old and old.type == p.type and old.progress == p.progress and old
                or {type=p.type, progress=p.progress, since=s.frame}
        end
        local isBldgRow = p.category == "building" or p.category == "defense"
        if isBldgRow and p.state == "building" then
            buildingBuilding = p
        elseif not isBldgRow and (p.state == "building" or p.state == "paused") then
            unitBuilding = true
        end
    end
    mem.pauses = pauses
    local minerWaiting = (s.queued[fam.miner] or 0) > 0
    local function neededAA(t)
        return plan.airCoverNeeded and (t==fam.flak or t==fam.aaInf)
    end
    local function keepVehicle(t,progress)
        return plan.agenda.protect[t]
    end
    -- Invasion inversion only: use the unified combat-only homeThreat count so
    -- stray unarmed miners/engineers never freeze or cancel buildings.
    local invCount = s.homeThreat and s.homeThreat.rawCount or 0
    if invCount >= 3 and s.cash.credits < critCash and buildingBuilding and unitBuilding then
        for _, a in ipairs(api.actions("hold")) do
            if a.kind == "hold" and a.category == "building"
                and a.type == buildingBuilding.type then
                bids[#bids + 1] = { action = a, priority = 115 }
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
                local exempt = uinfo and (uinfo.role == "miner" or uinfo.role=='agent' and ((p.progress or 0)>=85 or s.incomeSite)) or p.category == 'vehicle' and minerWaiting or neededAA(p.type) or keepVehicle(p.type,p.progress)
                if not exempt then
                    for _, a in ipairs(api.actions("hold")) do
                        if a.kind == "hold" and a.category == p.category
                            and a.type == p.type then
                            bids[#bids + 1] = { action = a, priority = 114 }
                            heldTypes[p.type] = true
                            break
                        end
                    end
                end
            end
        end
    end

    -- Liquidate an inexpensive, stalled head to make room for recovery.
    -- Keep miners, near-complete purchases, and recent intentional holds.
    for _,a in ipairs(api.actions('cancel')) do
        local row = pauses[a.category]
        if row and row.type == a.type and (a.category=='vehicle' or a.category=='infantry') then
            local held = mem.holdCtl[a.type]
            local info = K.units[a.type]
            local needIncome = (s.count[fam.miner] or 0)<4 or a.category=='vehicle' and minerWaiting
            if needIncome and s.count[fam.factory] and not (info and (info.role=='miner' or info.role=='agent' and s.incomeSite)) and not neededAA(a.type) and not keepVehicle(a.type,row.progress)
                and (row.progress or 0)<65 and (not held or s.frame-held>=1000)
                and (s.cash.credits<1100 or s.frame-row.since>=1000)
                and (not row.retry or s.frame>=row.retry) then
                bids[#bids+1]={action=a, priority=124}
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
        local invasionCount = s.homeThreat and s.homeThreat.rawCount or 0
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
    -- Observe the head, not just holdCtl: engine auto-pauses and rejected
    -- resume commands need another chance too. A miner queued behind a
    -- paused hull can never finance that hull by itself.
    local resumeAt = math.max(700, (plan.savingGoal or 0) - 200)
    for _,a in ipairs(api.actions('resume')) do
        local row = pauses[a.category]
        if row and row.type == a.type then
            local feedsMiner = a.type == fam.miner or a.category == 'vehicle' and minerWaiting
            local building = a.category == 'building' or a.category == 'defense'
            local needed=feedsMiner and 450 or math.min(richCash,resumeAt)
            local keep=keepVehicle(a.type,row.progress)
            local info=K.units[a.type]
            local finishAgent=info and info.role=='agent' and (row.progress or 0)>=85
            if finishAgent then needed=info.cost*(100-row.progress)/100+30 end
            if keep then
                needed=math.min(needed,math.max(400,K.units[a.type].cost*(100-(row.progress or 0))/100))
            end
            local canFund = s.cash.credits >= needed
            if canFund and (building or feedsMiner or neededAA(a.type) or keep or finishAgent or not savingsActive)
                and (not row.retry or s.frame >= row.retry) then
                bids[#bids+1] = {action=a, priority=feedsMiner and 122 or keep and 121 or 100}
            end
        end
    end

    -- MCV relocation when the base is not deployed yet.
    if s.mcv and not s.yard and not (plan.build and plan.build.kind == "deploy") then
        local h = mem.units[s.mcv.id]
        mem.mcvFailed = mem.mcvFailed or {}
        mem.mcvFailed[util.cell(s.mcv.x, s.mcv.y)] = true
        if h and s.frame-h.sent >= 32 and (not h.dst or s.frame-h.moved > 64 or util.between(s.mcv,h.dst)<1.5) then
            local ground={}
            local terrain = api.terrain()
            for _,p in ipairs(terrain) do ground[util.cell(p.x,p.y)]=p.kind end
            -- Look for any visible clear 4x4 footprint we haven't already failed at.
            local clearGoal, clearDist
            for _, p in ipairs(terrain) do
                if p.kind == 0 and not mem.mcvFailed[util.cell(p.x, p.y)] then
                    local ok = true
                    for x = p.x - 1, p.x + 2 do
                        for y = p.y - 1, p.y + 2 do
                            if ground[util.cell(x, y)] ~= 0 then ok = false; break end
                        end
                        if not ok then break end
                    end
                    if ok then
                        local d = util.between(s.mcv, p)
                        if not clearDist or d < clearDist then clearGoal, clearDist = p, d end
                    end
                end
            end
            local guide = clearGoal or s.rally
            local guideDist = guide and util.between(s.mcv, guide) or 0
            for _, a in ipairs(s.orders[s.mcv.id] or {}) do
                if a.kind == "move" then
                    -- March steadily toward a visible 4x4 clear patch or the map interior
                    -- without zig-zagging into edge pockets.
                    local stepDist = util.between(s.mcv, a)
                    local rank = 86 + math.min(12, stepDist * 2.5)
                    if guide then
                        rank = rank + math.max(-16, math.min(28, (guideDist - util.between(a, guide)) * 4.0))
                    end
                    local clearN = 0
                    for x=a.x-1,a.x+2 do for y=a.y-1,a.y+2 do
                        if ground[util.cell(x,y)] == 0 then clearN = clearN + 1 end
                    end end
                    rank = rank + clearN * 0.5
                    if h.visits[util.cell(a.x, a.y)] or mem.mcvFailed[util.cell(a.x, a.y)] then rank = rank - 28 end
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

    -- Salvage doomed buildings (<=20% HP under fire -> 50% cash refund + free
    -- infantry) and evaluate captured/distant buildings: keep safe production/
    -- conyard footholds, sell redundant or overrun enemy buildings for war funds.
    do
        local surplus = (s.cash.powerOutput or 0) - (s.cash.powerDrain or 0)
        local bestSell, bestSellPrio
        for _, a in ipairs(api.actions('sell')) do
            local b = s.own[a.unit]
            local binfo = b and K.bldgs[b.type]
            if b and binfo and #s.buildings > 1 then
                local localE, firing = 0, false
                for _, e in ipairs(util.nearby(s, b.x, b.y, 11)) do
                    local ei=K.units[e.type] or K.bldgs[e.type]
                    if ei and ei.vs and (ei.vs.bld or 0)>0
                        and util.between(e,b)<=(ei.range or 4)+2 then firing=true end
                    if e.category ~= 'building' then
                        local ei = K.units[e.type]
                        if not (ei and (ei.role == 'miner' or ei.role == 'agent' or ei.role == 'spy')) then
                            localE = localE + 1
                        end
                    end
                end
                local prio
                -- 1. Emergency salvage: building is about to die under enemy fire.
                if (b.health or 100) <= 20 and firing
                    and not (b.type == fam.yard and (s.count[fam.yard] or 0) <= 1) then
                    prio = 136
                -- 2. Captured/distant building evaluation (>16 cells from home).
                elseif mem.home and util.between(b, mem.home) > 16 then
                    local localOwn = 0
                    for _, u in ipairs(s.units) do
                        local ui = K.units[u.type]
                        if ui and ui.role ~= 'miner' and ui.role ~= 'agent' and util.dist2(u.x, u.y, b.x, b.y) <= 144 then
                            localOwn = localOwn + 1
                        end
                    end
                    local k = binfo.kind
                    local exposed = localE >= 2 and localOwn == 0
                    if k == 'conyard' and ((s.count[fam.yard] or 0) > 1 or (b.type ~= fam.yard and s.yard)) then
                        if exposed or (s.cash.credits<1500 and localOwn==0 and mem.multiFront)
                            or (util.between(mem.home, s.rally) >= 28 and util.between(b, mem.home) > 24) then
                            prio = 128
                        end
                    elseif k == 'refinery' and (s.oilEconomy or exposed) then
                        prio = 132
                    elseif k == 'radar' or k == 'tech' or k == 'repair' or k == 'economy' then
                        local dupHome = (b.type == fam.radar and (s.count[fam.radar] or 0) > 1)
                            or (b.type == fam.tech and (s.count[fam.tech] or 0) > 1)
                            or (b.type == fam.depot and (s.count[fam.depot] or 0) > 1)
                        if dupHome or exposed then prio = 130 end
                    elseif k == 'power' and surplus >= (binfo.power or 0)+50 then
                        prio = 128
                    elseif k == 'production' and exposed and (b.health or 100) <= 65 then
                        prio = 132
                    elseif k == 'production' and (s.count[b.type] or 0)>1
                        and s.cash.credits<1200 and localOwn==0
                        and (not s.captureBase or s.captureBase.id~=b.id) then
                        prio = 128
                    end
                end
                if prio and (not bestSellPrio or prio > bestSellPrio) then
                    bestSell, bestSellPrio = a, prio
                end
            end
        end
        if bestSell then
            bids[#bids + 1] = { action = bestSell, priority = bestSellPrio }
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
        local incomeRescue=s.incomeSite and not next(s.engineers)
            and (s.queued[fam.engineer] or 0)==0 and s.cash.credits<K.units[fam.engineer].cost
        local minerRescue=miners==0 and (s.count.CAOILD or 0)==0
            and s.offered[fam.miner] and (s.count[fam.refinery] or 0)>0 and s.cash.credits<1350 and mem.recovering
        if (incomeRescue or minerRescue) and s.frame-(mem.lastRescueSale or -10000)>=240 then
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
                    elseif binfo.kind == "defense" and s.homeThreat.rawCount==0 and s.homeThreat.air==0 then
                        rank = 30
                    end
                end
                if not bestRank or rank > bestRank then best, bestRank = a, rank end
            end
            if best and bestRank > 0 then
                bids[#bids + 1] = { action = best, priority = 119 }
                s.rescueSale=best
                util.log(api, "scorched-sell", best.type, "cash", s.cash.credits)
            end
        end
    end

    -- Priority-tiered tactical scheduling:
    -- 1. Urgent units (pending air sorties, recently hit/wounded, threatened
    --    miners, engineers/lift/gunCar, and units in active combat/withdraw)
    --    are always processed first so micro and coordinated strikes never stall.
    -- 2. Remaining units rotate through a bounded slice whose contact divisor
    --    counts only combat contacts (excluding ordinary enemy buildings), so
    --    entering an enemy base never starves unit responsiveness.
    local combatContacts = {}
    for _, e in ipairs(s.contacts) do
        if e.category ~= "building" or (K.bldgs[e.type] and K.bldgs[e.type].kind == "defense") then
            combatContacts[#combatContacts + 1] = e
        end
    end
    local sortieAssign = mem.sortie and mem.sortie.assign or nil
    local liftCar = mem.lift and mem.lift.car or nil
    local urgent, normal, sortieUnits = {}, {}, {}
    local anyHit, anyPendingSortie = false, false
    for _, u in ipairs((dense and macroStep) and {} or s.units) do
        local h = mem.units[u.id]
        local isPendingSortie = sortieAssign and sortieAssign[u.id] ~= nil
        if isPendingSortie then
            anyPendingSortie = true
            sortieUnits[#sortieUnits + 1] = u
        else
            local isHit = h and h.hit and (s.frame - h.hit <= 48)
            if isHit then anyHit = true end
            local isWounded = h and (h.hp or 100) <= 45 and #combatContacts > 0
            local sqi = unitSquad[u.id]
            local isSpecial = s.engineers[u.id] or u.id == liftCar or u.id == s.gunCar
                or (sqi and sqi.squad and (sqi.stance == "defense" or sqi.squad.mode == "withdraw" or sqi.squad.keySnipe))
            local nearCombat = false
            if #urgent < 12 and not isHit and not isWounded and not isSpecial and #combatContacts > 0 then
                local ui = K.units[u.type]
                local rad2 = (ui and ui.role == "miner") and 196 or 121
                for _, e in ipairs(combatContacts) do
                    if util.dist2(u.x, u.y, e.x, e.y) <= rad2 then nearCombat = true break end
                end
            end
            if isHit or isWounded or isSpecial or nearCombat then
                urgent[#urgent + 1] = u
            else
                normal[#normal + 1] = u
            end
        end
    end
    mem.combatActive = (#combatContacts > 0) or anyHit or anyPendingSortie or (s.homeThreat and s.homeThreat.invaded)

    local function runUnit(u)
        if dense and macroStep then return end
        if s.frame < (mem.units[u.id].factoryExitUntil or 0) then return end
        local handled, a, p = lift.intent(u, s)
        if not handled then handled, a, p = gunners.intent(s, u) end
        if not handled then handled, a, p = sortie.intent(s, u) end
        if not handled then handled, a, p = garrison.intent(s, u) end
        if not handled and s.naval then handled, a, p = naval.intent(s, u, unitSquad[u.id]) end
        if not handled then a, p = tac.unitIntent(u, s, plan, fam, unitSquad[u.id], focusAlloc) end
        if a then bids[#bids + 1] = { action = a, priority = p } end
        if a and a.kind == "attack" then focusAlloc[a.target] = (focusAlloc[a.target] or 0) + 20 end
        if a and a.kind == "capture" then s.captureClaims[a.target] = u.id end
    end

    -- Pending air strike packages always run together so the full volley launches at once.
    -- Scale total per-step unit budget down on very crowded / no-fog frames
    -- (>45 contacts) so a single decision step never hits the instruction cap.
    local stepUnitCap = #s.contacts > 50 and 10 or (#s.contacts > 30 and 13 or 16)
    local ran = 0
    for _, u in ipairs(sortieUnits) do runUnit(u); ran = ran + 1 end
    local urgentCap = dense and macroStep and 0 or math.min(#urgent, math.max(4, stepUnitCap - 3))
    local urgentOffset = (mem.urgentSlice or 0) % math.max(1, #urgent)
    for i = 1, urgentCap do
        runUnit(urgent[1 + (urgentOffset + i - 1) % #urgent])
        ran = ran + 1
    end
    mem.urgentSlice = urgentOffset + urgentCap
    local nNormal = dense and macroStep and 0 or #normal
    if nNormal > 0 then
        local cDiv = math.max(1, math.min(18, #combatContacts))
        local maxSlice = math.max(2, math.min(math.max(2, stepUnitCap - ran), math.floor(72 / cDiv)))
        local slice = math.min(nNormal, maxSlice)
        local offset = (mem.slice or 0) % nNormal
        for i = 1, slice do
            runUnit(normal[1 + (offset + i - 1) % nNormal])
        end
        mem.slice = offset + slice
    end

    -- Keep harvesters busy: low-priority fallback. Re-issuing harvest mid-trip
    -- resets the miner's job (observed: miners oscillating in place, zero
    -- income, production stalls for minutes). Only interrupt our own rescue
    -- approach to hand off to a legal harvest offer.
    local oreMoves = {}
    for _, u in ipairs(s.units) do
        local h = mem.units[u.id]
        local idle, age = s.frame-h.moved, s.frame-h.sent
        local approaching = h.oreStep and age <= 480
        local reached = approaching and h.dst and u.x == h.dst.x and u.y == h.dst.y
        local hasHarvest = s.harvesters[u.id]
        local canApproach = u.type == 'CMIN' or u.type == 'HARV'
        -- An active manual cash-out run owns this miner: re-issuing harvest
        -- mid-enter resets the return mission and oscillates in place, the
        -- exact failure the latch exists to prevent.
        local cashoutRun = mem.cashout and mem.cashout[u.id] and s.frame - mem.cashout[u.id].sent < 560
        local recentlyHit = h.hit and s.frame - h.hit < 48 and idle >= 32 and age >= 48
        if s.frame >= (h.factoryExitUntil or 0) and not cashoutRun and (hasHarvest or canApproach) and (((h.moved == h.born or idle >= 64) and age >= 112) or recentlyHit or (approaching and h.moved > h.sent)) then
            local best,cost,key
            local fbBest,fbCost,fbKey
            local orders = s.orders[u.id] or {}
            for _,a in ipairs(orders) do
                if a.kind == "harvest" then
                    local k = util.cell(a.x,a.y)
                    local ore = mem.oreMap[k]
                    local d = util.between(u,a) - (ore and ore.gems and 8 or 0)
                    if not macro.exposedOre(s,u,a) then
                        if not best or d < cost or d == cost and k < key then
                            best,cost,key = a,d,k
                        end
                    elseif not fbBest or d < fbCost or d == fbCost and k < fbKey then
                        fbBest,fbCost,fbKey = a,d,k
                    end
                end
            end
            local pick = best or (idle >= 112 and fbBest)
            if pick then bids[#bids + 1] = { action = pick, priority = 20 }
            elseif not hasHarvest and canApproach and #orders > 0
                and (idle >= 360 and age >= 360 or reached and idle >= 32)
                and not mem.oreMap[util.cell(u.x,u.y)] then
                -- YR samples harvest at just a few offsets. A stationary miner
                -- outside that radius needs an offered move before it can mine.
                local goal
                for k,p in pairs(mem.oreMap) do
                    local d = util.between(u,p) - (p.gems and 8 or 0)
                    if (not goal or d < cost or d == cost and k < key) and not macro.exposedOre(s,u,p) then
                        goal,cost,key = p,d,k
                    end
                end
                if goal then
                    local limit = util.between(u,goal)-0.5
                    cost = nil
                    for _,a in ipairs(orders) do
                        if a.kind == 'move' then
                            local d,k = util.between(a,goal),util.cell(a.x,a.y)
                            if d <= limit and (not cost or d < cost or d == cost and k < key)
                                and not macro.exposedOre(s,u,a) then best,cost,key = a,d,k end
                        end
                    end
                    if best then oreMoves[best] = true; bids[#bids+1] = { action=best, priority=19 } end
                end
            end
        end
    end

    -- Manual cash-out bids sit just above the harvest fallback: when the
    -- treasury is strapped they are the only orders that matter for miners,
    -- but they must never outrank combat, rescue or production control.
    for _, b in ipairs(cashout.bids(s, mem, fam, api)) do
        bids[#bids + 1] = b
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
        if a==s.rescueSale then mem.lastRescueSale=s.frame end
        -- Only an approach that won arbitration permits immediate handoff to harvest.
        if a.unit then
            local h = mem.units[a.unit]
            if h and (oreMoves[a] or h.oreStep) then h.oreStep = oreMoves[a] end
        end
        if a.kind == 'hold' then mem.holdCtl[a.type] = s.frame
        elseif a.kind == 'resume' or a.kind == 'cancel' then
            mem.holdCtl[a.type] = nil
            if a.kind == 'cancel' and a.category then
                mem.lastCancel = mem.lastCancel or {}
                mem.lastCancel[a.category] = s.frame
            end
            local row = pauses[a.category]
            if row then row.retry = s.frame + 64 end
        end
        state.recordOrder(s, mem, a)
        if a.type==fam.baseDefense then
            if a.kind=='produce' and s.solver and s.solver.snipeOil then
                mem.defenseSite=s.solver.snipeOil
            elseif a.kind=='place' and mem.defenseSite then
                local site=mem.defenseSite
                -- A legal placement far from the requested oil is not cover.
                -- Do not buy the same ineffective defense repeatedly. New
                -- nearby build anchors reopen the attempt, without a map rule.
                if util.between(a,site)>8 then
                    local anchors=0
                    for _,b in ipairs(s.buildings) do
                        local bi=K.bldgs[b.type]
                        if not (bi and bi.kind=='defense') and util.between(b,site)<=12 then anchors=anchors+1 end
                    end
                    mem.siteDefenseBlocked=mem.siteDefenseBlocked or {}
                    mem.siteDefenseBlocked[util.cell(site.x,site.y)]=anchors
                end
                mem.defenseSite=nil
            end
        end
        lift.record(s,a)
        gunners.record(s,a)
        sortie.record(s,a)
        garrison.record(s,mem,a)
        cashout.record(s,mem,a)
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
