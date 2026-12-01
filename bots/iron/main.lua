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
local survival = require("lib.survival")
local ops = require("lib.ops")
local sq = require("lib.squad")
local tac = require("tac")
local mission = require('lib.mission')

local mem = state.newMemory()
local objectives = require('lib.objectives')
local lift = require('tac.engineer_lift')
local gunners = require('tac.gunners')
local backdoor = require('tac.backdoor_watch')
local naval = require('tac.naval')
local sortie = require('tac.sortie')
local airwing = require('tac.airwing')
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
    if mem.crowded then
        local crowdedCadence=now > 12000 and 256 or now > 4000 and 160 or 48
        if mem.contested and now < 7800 then crowdedCadence=now > 4000 and 112 or 32 end
        cadence = math.max(cadence,crowdedCadence)
    end
    -- A long FFA can become sparse after several armies are eliminated.
    -- Keep the lifetime budget bounded instead of returning to the faster
    -- small-skirmish cadence while all our economy/terrain memory remains.
    if now>40000 then cadence=math.max(cadence,now>75000 and 384 or 256) end
    if mem.lastDecision and now-mem.lastDecision < cadence then
        return backdoor.urgent(api,mem,now) or mission.rescue(api,mem,now)
    end
    mem.lastDecision = now
    local s = state.fold(api, mem)
    if not s then return nil end
    s.mem = mem
    mem.crowded = #s.contacts >= 45
    if not mem.faction then return nil end
    if not s.rally then return nil end
    local fam = mem.faction
    survival.assess(s,mem)
    -- A last stand has no infrastructure/squad survey to run. Keep its
    -- production and attacks inside the same bounded decision even in a FFA.
    if s.desperate or not s.yard and not s.mcv then return survival.run(s,api,mem) end

    -- A paid building with many legal sites needs one placement decision,
    -- not another full production/army survey. The next observation resumes
    -- normal planning after the engine consumes this ready queue row.
    if #s.opening>80 or #s.units>40 or #s.buildings>20 then
        local ready=macro.placeReady(s,mem,fam)
        if ready then
            if (K.bldgs[ready.type] or {}).kind=='dock' then
                ready=naval.placeReady(s,mem,ready.type) or ready
            end
            state.recordOrder(s,mem,ready)
            return ready.id
        end
    end

    -- Dense battlefields alternate strategic and tactical work. Only scalar
    -- plans persist: production and command candidates always come from this
    -- observation. This bounds a decision without dropping visible enemies.
    local dense = #s.contacts > 35 or #s.opening > 80 or #s.units>40 or #s.buildings>20
    local massive=#s.contacts>150 and #s.units>40
    local massPhase=mem.massPhase or 0
    if massive and massPhase==0 then
        -- Large armies on both sides need a separate survey slice. Orders
        -- already issued keep running; the next two slices fund and command
        -- the army using freshly resolved offers, never cached action IDs.
        ops.update(s,mem,false,api)
        -- A known rival front already answers the search question. Keep
        -- recon running when no target is known or on alternate surveys.
        if not s.campaign or not s.campaign.owner or (mem.worldSlice or 0)==0 then
            regions.observe(s,mem)
            if not s.campaign or not s.campaign.owner then recon.observe(s,mem) end
        end
        mem.worldSlice=1-(mem.worldSlice or 0)
        if not mem.home and s.yard then mem.home={x=s.yard.x+1,y=s.yard.y+1} end
        macro.scanOre(s,mem)
        mem.massPhase=1
        return nil
    end
    local macroStep = not dense or not mem.densePlan or mem.denseNext
    if massive then macroStep=massPhase==1; mem.massPhase=(massPhase+1)%3
    else mem.massPhase=nil end
    s.deferOreSurvey=massive
    if dense then mem.denseNext = not macroStep end
    if macroStep then
        ops.update(s, mem, massive, not massive and api or nil)
        if not massive then
            regions.observe(s,mem)
            recon.observe(s,mem)
        end
    end
    lift.prepare(s,mem,fam)
    gunners.prepare(s,mem)
    if not dense or not macroStep then
        airwing.prepare(s,mem)
        mem.wingDemand=s.airwing and {type=s.airwing.type,needed=s.airwing.needed} or nil
    elseif mem.wingDemand then
        -- Production needs only a scalar quota. The expensive threat survey
        -- shares the tactical half of a crowded decision, not macro's peak.
        s.airwing={type=mem.wingDemand.type,needed=mem.wingDemand.needed,ids={},units={}}
    end
    local plan
    if macroStep then
        plan = macro.plan(s, api, mem, fam)
        if not plan then return nil end
        if dense then
            mem.densePlan = {goal=plan.goal, stage=plan.stage, cannon=plan.cannon, owner=plan.owner,
                committed=plan.committed, agenda=plan.agenda, front=plan.front,
                savingGoal=plan.savingGoal, savingFor=plan.savingFor, bankFor=plan.bankFor,
                airCoverNeeded=plan.airCoverNeeded, emplacement=plan.emplacement}
            mem.denseSolver = s.solver
        end
        naval.prepare(s,mem,plan)
        -- Dense tactical passes still need the naval mission. Persist only
        -- positions/flags; attacks must resolve this observation's offers.
        mem.navalPlan=s.naval and {goal=s.naval.goal and {x=s.naval.goal.x,y=s.naval.goal.y},
            quiet=s.naval.quiet,live=s.naval.live and true} or nil
    else
        local p=mem.densePlan
        plan={goal=p.goal,stage=p.stage,cannon=p.cannon,committed=p.committed,owner=p.owner,
            agenda=p.agenda,front=p.front,savingGoal=p.savingGoal,savingFor=p.savingFor,
            bankFor=p.bankFor,airCoverNeeded=p.airCoverNeeded,emplacement=p.emplacement}
        s.agenda,s.solver=plan.agenda,mem.denseSolver
        s.naval=mem.navalPlan
    end
    sortie.prepare(s,mem,plan,fam)
    garrison.prepare(s,mem,plan,fam,api)
    s.patrolReserved={}
    if not dense or not macroStep and not (massive and plan.owner and #s.contacts>250) then
        objectives.scouts(s,mem,fam,api)
    end

    local formationOnly=massive and plan.owner and (mem.formationOnly or false)
    if massive and plan.owner and not macroStep then mem.formationOnly=not formationOnly end
    -- squads influence unit stances; the formation-only slice needs anchors
    -- but not another full set of engagement/focus evaluations.
    local squads = not (dense and macroStep) and sq.assign(s, mem, plan)
    if not (dense and macroStep) then
        mem.missionUnits=plan.owner and squads and squads.assault and squads.assault.ids or nil
    end
    local unitSquad = {}
    if squads then
        for name, group in pairs(squads) do
            if name=='assault' then group.owner=plan.owner end
            -- compute one squad-level combat state + shared focus target per step
            if #group.ids > 0 and not formationOnly then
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
    local infantryProduct
    for _,p in ipairs(s.production) do
        if p.category=='infantry' and p.state~='queued' then infantryProduct=p.type;break end
    end
    if not infantryProduct then
        for _,b in ipairs(plan.builds or {}) do
            if b.action.kind=='produce' and b.action.category=='infantry' then infantryProduct=b.action.type;break end
        end
    end
    local productionBase=infantryProduct and K.engineers[infantryProduct] and s.captureBase or nil
    if infantryProduct and not K.engineers[infantryProduct] and mem.home
        and (s.homeThreat.rawCount>0 or s.homeThreat.air>0 or s.homeThreat.intruders>0) then
        local distance
        for _,b in ipairs(s.buildings) do
            if K.productionLane[b.type]=='infantry' then
                local d=util.between(b,mem.home)
                if not distance or d<distance then productionBase,distance=b,d end
            end
        end
    end
    if productionBase and api.order and mem.primaryFactory~=productionBase.id then
        for _, cap in ipairs(productionBase.capabilities or {}) do
            if cap == 'primary_factory' then
                local id=api.order('primary_factory',productionBase.id)
                if id then bids[#bids+1]={action={id=id,kind='primary_factory',unit=productionBase.id},priority=151} end
                break
            end
        end
    end
    for _, b in ipairs(backdoor.plan(s, mem, fam) or {}) do
        bids[#bids + 1] = b
    end
    for _,b in ipairs(airwing.bids(s,mem)) do bids[#bids+1]=b end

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
                if plan.bankFor and (p.progress or 0) >= 65 and (s.queued[plan.bankFor] or 0) == 0 then
                    exempt = true
                end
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
            -- An oil-funded army deliberately has no mining fleet. Do not
            -- scrap its partly paid aircraft for an impossible miner quota.
            local needIncome = not s.oilEconomy and not s.oilSurveyed and (s.count[fam.miner] or 0)<4
                or a.category=='vehicle' and minerWaiting
            if needIncome and s.count[fam.factory] and not (info and (info.role=='miner' or info.role=='agent' and s.incomeSite)) and not neededAA(a.type) and not keepVehicle(a.type,row.progress)
                and (row.progress or 0)<65 and (not held or s.frame-held>=1000)
                and (s.cash.credits<1100 or s.frame-row.since>=1000)
                and (not row.retry or s.frame>=row.retry) then
                bids[#bids+1]={action=a, priority=124}
            end
        end
    end
    if plan.bankFor and s.noMiningIncome then
        local recovery = K.bldgs[plan.bankFor] or K.units[plan.bankFor]
        for _,a in ipairs(api.actions('cancel')) do
            local row = pauses[a.category]
            if row and a.type ~= plan.bankFor and row.type == a.type and s.frame-row.since >= 640
                and (s.cash.credits < recovery.cost or a.category == (s.offered[plan.bankFor] or {}).category)
                and (row.progress or 0) < 60 and not neededAA(a.type) then
                bids[#bids+1]={action=a,priority=125}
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
            local product = K.units[a.type] or K.bldgs[a.type]
            local finish = plan.bankFor and product and (a.type == plan.bankFor or (row.progress or 0) >= 60
                and (s.queued[plan.bankFor] or 0) == 0)
            if finish then needed=product.cost*(100-(row.progress or 0))/100+25 end
            if keep then
                needed=math.min(needed,math.max(400,K.units[a.type].cost*(100-(row.progress or 0))/100))
            end
            local canFund = s.cash.credits >= needed
            if canFund and (building or feedsMiner or neededAA(a.type) or keep or finishAgent or finish or not savingsActive)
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
                        if (not s.deployBlocked or d>=5) and (not clearDist or d < clearDist) then
                            clearGoal, clearDist = p, d
                        end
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

    -- Legal repair offers only appear while the wrench is off. Start early:
    -- a strategic wakeup can be several bomber salvos apart in a large FFA.
    for _, a in ipairs(api.actions("repair")) do
        local b = s.own[a.unit]
        if b and b.health and b.health < 95 and s.cash.credits >= 150 then
            local binfo = K.bldgs[b.type]
            local critical = binfo and (binfo.kind == 'conyard' or binfo.kind == 'production'
                or binfo.kind == 'power' or binfo.kind == 'refinery')
            local rank = critical and 156 or 140
            bids[#bids + 1] = { action = a, priority = rank }
        end
    end

    -- One weighted sale per observation; re-evaluate power and cash afterward.
    local sale,salePriority=survival.sale(s,mem,api,plan.bankFor)
    if sale then bids[#bids+1]={action=sale,priority=salePriority} end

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
    for _, u in ipairs((dense and macroStep or formationOnly) and {} or s.units) do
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
            if #urgent < 12 and not (massive and plan.owner) and not isHit and not isWounded
                and not isSpecial and #combatContacts > 0 then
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
        if s.airwing and s.airwing.ids[u.id] then return end
        if s.frame < (mem.units[u.id].factoryExitUntil or 0) then return end
        if s.frame < (mem.units[u.id].rescuedUntil or 0) then return end
        local handled, a, p = lift.intent(u, s)
        if not handled then handled, a, p = gunners.intent(s, u) end
        if not handled then handled, a, p = sortie.intent(s, u) end
        if not handled then handled, a, p = garrison.intent(s, u) end
        if not handled and s.naval then handled, a, p = naval.intent(s, u, unitSquad[u.id]) end
        if not handled and mem.contested and s.frame >= 12000 then
            a, p = tac.repositionStalled(u,s)
            if not a then a, p, handled = tac.siegeIntent(u,s,plan) end
        end
        if not handled and not a then a, p = tac.unitIntent(u, s, plan, fam, unitSquad[u.id], focusAlloc) end
        if a then bids[#bids + 1] = { action = a, priority = p } end
        if a and a.kind == "attack" then focusAlloc[a.target] = (focusAlloc[a.target] or 0) + 20 end
        if a and a.kind == "capture" then s.captureClaims[a.target] = u.id end
    end

    -- Pending air strike packages always run together so the full volley launches at once.
    -- Scale total per-step unit budget down on very crowded / no-fog frames
    -- (>45 contacts) so a single decision step never hits the instruction cap.
    local stepUnitCap = massive and (plan.owner and 1 or 2) or #s.contacts > 50 and 10 or (#s.contacts > 30 and 13 or 16)
    local ran = 0
    for _, u in ipairs(sortieUnits) do runUnit(u); ran = ran + 1 end
    local urgentCap = (dense and macroStep or formationOnly) and 0 or math.min(#urgent, math.max(massive and 1 or 4, stepUnitCap - 3))
    local urgentOffset = (mem.urgentSlice or 0) % math.max(1, #urgent)
    for i = 1, urgentCap do
        runUnit(urgent[1 + (urgentOffset + i - 1) % #urgent])
        ran = ran + 1
    end
    mem.urgentSlice = urgentOffset + urgentCap
    local nNormal = (dense and macroStep or formationOnly) and 0 or #normal
    if nNormal > 0 then
        local cDiv = math.max(1, math.min(18, #combatContacts))
        local maxSlice = math.max(2, math.min(math.max(2, stepUnitCap - ran), math.floor(72 / cDiv)))
        if massive then maxSlice=math.max(1,stepUnitCap-ran) end
        local slice = math.min(nNormal, maxSlice)
        if massive and plan.owner then slice=math.min(slice,math.max(0,stepUnitCap-ran)) end
        local offset = (mem.slice or 0) % nNormal
        for i = 1, slice do
            runUnit(normal[1 + (offset + i - 1) % nNormal])
        end
        mem.slice = offset + slice
    end

    if massive and not macroStep then
        -- Detailed combat scoring rotates, but newly delivered combat units
        -- must not wait for that rotation to join their formation. This
        -- cheap pass only starts/unsticks legal movement; live attacks and
        -- progressing routes keep running, and detailed bids win arbitration.
        local offset=(mem.formationSlice or 0)%math.max(1,#s.units)
        local sent=0
        for index=1,#s.units do
            local at=1+(offset+index-1)%#s.units
            local u=s.units[at]
            local info,h=K.units[u.type],mem.units[u.id]
            if info and (info.role=='brawler' or info.role=='artillery' or info.role=='aa')
                and not s.engineers[u.id] and not s.medics[u.id] and u.id~=liftCar and u.id~=s.gunCar
                and s.frame-h.sent>=96 and s.frame-(h.hit or -10000)>=96
                and s.frame>=(h.factoryExitUntil or 0) and not (h.target and s.enemy[h.target])
                and (not h.dst or util.between(u,h.dst)<=2 or s.frame-h.moved>480) then
                local group=unitSquad[u.id]
                local goal=group and group.stance=='defense' and group.squad.anchor
                    or plan.committed and plan.goal or plan.stage
                if goal then
                    local distance=util.between(u,goal)
                    local best,gain
                    for _,a in ipairs(s.orders[u.id] or {}) do
                        if a.kind=='move' or a.kind=='attack_move' then
                            local g=distance-util.between(a,goal)
                            if g>2 and (not gain or g>gain) then best,gain=a,g end
                        end
                    end
                    if best then
                        bids[#bids+1]={action=best,priority=37}
                        sent=sent+1;mem.formationSlice=at
                        if sent>=(plan.owner and 4 or 8) then break end
                    end
                end
            end
        end
    end

    -- Keep harvesters busy: low-priority fallback. Re-issuing harvest mid-trip
    -- resets the miner's job (observed: miners oscillating in place, zero
    -- income, production stalls for minutes). Only interrupt our own rescue
    -- approach to hand off to a legal harvest offer.
    local oreMoves = {}
    local minerChecks,minerLimit=0,massive and macroStep and 0 or massive and plan.owner and 1 or dense and 2 or 4
    local minerOffset=(mem.minerSlice or 0)%math.max(1,#s.units)
    for index=1,#s.units do
        local at=1+(minerOffset+index-1)%#s.units
        local u=s.units[at]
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
            -- Existing mining orders persist. Rotate expensive idle-route
            -- searches so many stranded miners cannot exhaust one decision.
            if minerChecks>=minerLimit then break end
            minerChecks=minerChecks+1
            mem.minerSlice=at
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
                -- Share the planner's observed ore patches. Scanning every
                -- resource cell again for every stranded miner made large
                -- ore fields exceed the per-decision instruction budget.
                local patches=mem.ore or {}
                local offset=(h.oreSlice or 0)%math.max(1,#patches)
                local checks=math.min(massive and 4 or 12,#patches)
                for index=1,checks do
                    local p=patches[1+(offset+index-1)%#patches]
                    local k=p.key
                    local d = util.between(u,p) - ((p.gems or 0)>0 and 8 or 0)
                    if (not goal or d < cost or d == cost and k < key) and not macro.exposedOre(s,u,p) then
                        goal,cost,key = p,d,k
                    end
                end
                h.oreSlice=offset+checks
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
    if not mem.contested then
        for _, b in ipairs(cashout.bids(s, mem, fam, api)) do
            bids[#bids + 1] = b
        end
    end

    if #bids == 0 then return nil end
    mission.reserve(s,plan,bids)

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
        local blocked = bid.blocked or key and usedUnits[key] or laneKey and usedLanes[laneKey]
        if a.kind=='sell' and usedLanes.sale then blocked=true end
        if not blocked then
            out[#out + 1] = a
            if a.kind=="sell" then usedLanes.sale=true end
            if key then usedUnits[key] = true end
            if laneKey then usedLanes[laneKey] = true end
            if #out >= cap then break end
        end
    end

    -- record + bookkeeping
    for _, a in ipairs(out) do
        if a.kind=='primary_factory' then mem.primaryFactory=a.unit end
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
    return out[1] and out[1].id
end
