-- lib.macro: economy, production and placement.
--
-- Responsibilities:
--  * pick strategic goal/staging/commitment state (offense direction)
--  * decide what to produce this step (build order + adaptive ratios)
--  * choose building placement candidates
--  * ore scanning for refinery placement
--
-- The output is a `plan` table consumed by ops, squad and tactical layers.

local util = require("lib.util")
local K = require("lib.knowledge")
local ops = require('lib.ops')
local strategy=require('lib.strategy')
local frontline=require('lib.frontline')
local solver=require('lib.solver')
local recon=require('lib.recon')
local placement=require('lib.placement')

local macro = {}

-- Check the direct approach against this step's observed threats to miners.
-- This is a risk estimate, not knowledge of the miner's engine path.
function macro.exposedOre(s, from, to)
    if not s.oreGuards then
        local guards,reach = {},0
        for _,e in ipairs(s.contacts) do
            local info = K.units[e.type] or K.bldgs[e.type]
            -- An enemy miner (Soviet HARV / Yuri SMIN) tickling our Chrono Miner
            -- must NEVER lock down our entire ore field and halt harvesting.
            if not (info and info.role == 'miner') then
                local arm = info and info.vs and info.vs.arm or 0
                local mobile = e.category == 'vehicle' or e.category == 'naval' or e.category == 'aircraft' or K.targetClass(e) == 'air'
                if arm >= 2 or mobile and (arm > 0 or not info) or e.category == 'building' and arm > 0 then
                    local range = (info and info.range or 5) + (mobile and 3 or 1)
                    local key=util.cell(math.floor(e.x/16),math.floor(e.y/16))
                    local bin=guards[key] or {}; guards[key]=bin
                    bin[#bin+1] = {x=e.x,y=e.y,r2=range*range}
                    reach=math.max(reach,range)
                end
            end
        end
        s.oreGuards,s.oreGuardReach = guards,reach
    end
    local dx,dy = to.x-from.x,to.y-from.y
    local len2 = math.max(1,dx*dx+dy*dy)
    -- A weapon outside this expanded segment box cannot cover the route.
    -- Query spatial bins instead of rescanning every enemy for every patch.
    local reach=s.oreGuardReach
    for x=math.floor((math.min(from.x,to.x)-reach)/16),math.floor((math.max(from.x,to.x)+reach)/16) do
        for y=math.floor((math.min(from.y,to.y)-reach)/16),math.floor((math.max(from.y,to.y)+reach)/16) do
            for _,g in ipairs(s.oreGuards[util.cell(x,y)] or {}) do
                local t = math.max(0,math.min(1,((g.x-from.x)*dx+(g.y-from.y)*dy)/len2))
                if util.dist2(from.x+t*dx,from.y+t*dy,g.x,g.y) <= g.r2 then return true end
            end
        end
    end
    return false
end

-- Ore scan bookkeeping (100-frame cadence). Radius must comfortably exceed
-- the typical home-to-ore distance on skirmish maps: at 14 the scan missed
-- the nearest patch entirely (14.56 away on XMP02T2) and the refinery got
-- placed with zero ore guidance, halving income.
local function scanOre(s, mem)
    if s.frame - mem.scan < 100 then return end
    mem.scan = s.frame
    local home = mem.home
    if not home then return end
    -- Score actual patches, never the average of two unrelated fields.
    -- Eight-cell bins bound both work per placement and memory on big maps.
    local keys={}
    for k in pairs(mem.oreBins) do keys[#keys+1]=k end
    table.sort(keys)
    local quota=#s.contacts>100 and math.min(8,#keys) or #keys
    local offset=(mem.oreRiskSlice or 0)%math.max(1,#keys)
    local refresh={}
    for i=1,quota do refresh[keys[1+(offset+i-1)%#keys]]=true end
    mem.oreRiskSlice=offset+quota
    mem.oreRisks=mem.oreRisks or {}
    mem.ore = {}
    local near, bestExpansion = math.huge, -math.huge
    mem.oreCentroid,mem.expansionOre = nil,nil
    for _,key in ipairs(keys) do
        local total=mem.oreBins[key]
        local b={x=total.x/(total.n+total.gems),y=total.y/(total.n+total.gems),n=total.n,gems=total.gems,key=key}
        mem.ore[#mem.ore + 1] = b
        local d = util.between(home,b)
        if refresh[key] then mem.oreRisks[key]=macro.exposedOre(s,home,b) end
        -- Unsurveyed patches are conservative. Every patch rotates through
        -- this survey; actual miner commands still recheck current threats.
        local exposed = mem.oreRisks[key]~=false
        b.bias = (exposed and 40 or 0) - 8*b.gems/b.n
        local cost = d + b.bias - math.min(b.n,16)*0.25
        if cost < near or cost == near and b.key < mem.oreCentroid.key then near,mem.oreCentroid = cost,b end
        local route = 40
        for _, ref in ipairs(s.buildings) do
            if ref.type == mem.faction.refinery then route = math.min(route,util.between(ref,b)) end
        end
        local value = math.min(route,24) - d*0.55 + math.min(b.n,24)*0.35 - b.bias
        if not exposed and route >= 9 and (value > bestExpansion or value == bestExpansion and b.key < mem.expansionOre.key) then
            bestExpansion,mem.expansionOre = value,b
        end
    end
end

macro.scanOre=scanOre
-- Choose the strategic goal point: focus enemy building if seen, else push
-- past the rally point. Output feeds squads and unit intents.
local function chooseGoal(s, mem)
    local home = mem.home
    local owner=s.campaign and s.campaign.owner
    if owner and mem.enemy and mem.enemy.owner~=owner then mem.enemy=nil end
    local dx, dy = util.direction(s.rally.x - home.x, s.rally.y - home.y)
    -- Focus the best enemy building target visible right now.
    local focus, fv
    for _, e in ipairs(s.campaign and s.campaign.contacts or s.contacts) do
        if e.category == "building" then
            local info = K.bldgs[e.type]
            if info and info.kind ~= "other" then
                local v = ops.buildingScore(e,s,mem) - (info.kind == 'dock' and 40 or 0)
                if not fv or v > fv then focus, fv = e, v end
            end
        end
    end
    -- Miner-hunt targeting (human meta: ore-field harassment is THE allied
    -- win condition). Enemy miner sightings get their own memory channel:
    -- the assault goal prefers a live miner position over buildings —
    -- miners are unarmed income, and every kill denies the brutal cheat
    -- economy more than any building.
    for _, e in ipairs(s.contacts) do
        local einfo = K.units[e.type]
        if einfo and einfo.role == "miner" and (not s.campaign or not s.campaign.owner or s.campaign.owner==e.owner) then
            mem.enemyOre = { x = e.x, y = e.y, frame = s.frame, owner=e.owner }
        end
    end
    if not focus and (not mem.enemy or s.campaign and s.campaign.owner) then
        for _, rec in pairs(s.campaign and s.campaign.buildings or mem.enemyBldgs) do
            local k = (K.bldgs[rec.type] or {}).kind
            local v = ops.buildingScore(rec,s,mem) - (k == 'dock' and 40 or 0)
            if not fv or v > fv then focus,fv = rec,v end
        end
    end
    if focus then mem.enemy = { x = focus.x, y = focus.y, frame = focus.frame or s.frame, owner=focus.owner } end
    -- Count combat vehicles/artillery generically from K.units role (works for
    -- all factions & countries: Allied, Soviet, Yuri, and any country unique).
    local assaultHulls = 0
    for _, u in ipairs(s.units) do
        local ui = K.units[u.type]
        if ui and not ui.infantry and (ui.role == "brawler" or ui.role == "artillery" or ui.role == "special") then
            assaultHulls = assaultHulls + 1
        end
    end
    if mem.enemyOre and s.frame - mem.enemyOre.frame < 500 and not focus and (not mem.enemy or assaultHulls < 5) then
        return mem.enemyOre, util.direction(mem.enemyOre.x - home.x, mem.enemyOre.y - home.y)
    end
    -- Enemy base position is PERMANENT intel: buildings don't move. The
    -- 420-frame expiry made sense for mobile threats but it amputated the
    -- entire offense — b36: the construction yard scouted at f1448 was
    -- "forgotten" by f1900, and three tanks idled at home for 4000 frames
    -- with nowhere to go. Stale base intel beats no intel every time.
    local goal = mem.enemy or s.campaign and s.campaign.mobile and s.campaign
    if not goal then
        local span = math.max(11, util.between(home, s.rally))
        local offset = s.frame > 4600 and (math.floor((s.frame - 4600) / 480) % 3 - 1) * 12 or 0
        goal = { x = s.rally.x + dx * span - dy * offset, y = s.rally.y + dy * span + dx * offset }
        -- Only invoke recon sweep in true endgame cleanup after our army has
        -- already pushed past the enemy side without finding remaining buildings,
        -- and mark visited/timed-out sweep sectors tried so we never stall on
        -- an unreachable water or cliff corner next to home.
        local armyNearOpp = s.center and util.between(s.center, goal) < 16
        if s.frame > 18000 and (armyNearOpp or mem.sweepActive) then
            mem.sweepActive = true
            if mem.sweepGoal and (s.frame >= (mem.sweepAt or 0) or (s.center and util.between(s.center, mem.sweepGoal) < 14)) then
                recon.markTried(mem, mem.sweepGoal, s.frame)
                mem.sweepGoal = nil
            end
            if not mem.sweepGoal then
                mem.sweepGoal = recon.pickGoal(s, mem, s.center or s.rally, {})
                mem.sweepAt = s.frame + 640
            end
            if mem.sweepGoal then goal = mem.sweepGoal end
        end
    else
        mem.sweepActive = nil
        mem.sweepGoal = nil
    end
    return goal, util.direction(goal.x - home.x, goal.y - home.y)
end

-- Shared site scoring also runs alone when a large placement stream would
-- otherwise compete with a full strategic and combat pass for one budget.
local function placementScore(s,mem,a,c)
    local home,types,fam=c.home,c.types,c.fam
    local dx,dy=c.dx,c.dy
    local agenda,guardSite,forward,crawlTarget=c.agenda,c.guardSite,c.forward,c.crawlTarget
    local siegeType,airAsset,emplacement=c.siegeType,c.airAsset,c.emplacement
    local threatX,threatY,threatN=c.threatX,c.threatY,c.threatN
    local function have(t) return s.count[t] or 0 end
    local x, y = a.x + 1, a.y + 1
    local ahead = (x - home.x) * dx + (y - home.y) * dy
    local at = util.dist(x, y, home.x, home.y)
    local p = 140 - at * 1.5
    local expansion=s.siegeExpand or c.siegeExpand
    if a.type == types.power and expansion then
        p = 145-util.dist(x,y,expansion.x,expansion.y)*3
    elseif a.type == types.refinery then
        -- Compare the dock's trip to each patch, discounted for
        -- gems and penalized for an exposed approach from home.
        if mem.expansionOre and have(types.refinery) >= 1 then
            p = p - 5 * util.dist(x, y, mem.expansionOre.x, mem.expansionOre.y)
        else
            local nearest = 48
            for _, o in ipairs(mem.ore) do nearest = math.min(nearest, util.dist(x, y, o.x, o.y) + o.bias) end
            p = p - 4 * nearest
        end
    elseif a.type=='GAGAP' and agenda.shroud then
        p=150-util.dist(x,y,agenda.shroud.x,agenda.shroud.y)*3
    elseif a.type == types.radar or a.type == types.tech or a.type == types.depot or a.type=='GAOREP' then
        -- These are prerequisites, not front-line firing positions.
        -- Losing the air HQ on a captured derrick's build radius
        -- repeatedly drained the native Dune economy of rebuilds.
        p=145-at*3
    elseif a.type == types.barracks or a.type == types.factory then
        p = p + ahead * 2
        if a.type == types.factory then p=145-at*4 end
        if a.type == types.factory and at > 9 and have(types.factory)==0 then p=p-at*4 end
    elseif (a.type == siegeType or a.type == types.powerDefense) and (guardSite or forward or crawlTarget) then
        -- Powered anti-armor emplacements belong AT the foothold or
        -- crawled forward toward the enemy base on the forwardmost legal cell.
        local anchor = crawlTarget or guardSite or forward
        if a.type==siegeType and have(siegeType)==0 then
            anchor={x=home.x+dx*6,y=home.y+dy*6}
        end
        p = 139 - util.dist(x, y, anchor.x, anchor.y) * 3
    elseif a.type == types.baseAA and airAsset then
        p=145-util.dist(x,y,airAsset.x,airAsset.y)*4
    elseif a.type == types.cannon then
        p = 139 - util.dist(x, y, emplacement.x, emplacement.y) * 3
    elseif fam and a.type == fam.baseDefense then
        -- Pillbox architecture (user doctrine): the building IS the
        -- wall — it blocks the approach path, soaks damage meant
        -- for tanks, and anchors the retreat position. Placement
        -- priorities: (1) the ORE LINE when miners work away from
        -- home — miner hunts are the standard harassment and the
        -- ore line is where defenses earn their cost back; (2) the
        -- live threat axis; (3) the generic enemy axis.
        local bx, by = home.x + dx * 9, home.y + dy * 9
        if mem.oreCentroid then
            local odx, ody = util.direction(mem.oreCentroid.x - home.x, mem.oreCentroid.y - home.y)
            bx, by = home.x + odx * 8, home.y + ody * 8
        end
        -- if a threat centroid is visible, aim the pillbox at it
        if threatN > 0 then
            local tdx, tdy = util.direction(threatX / threatN - home.x, threatY / threatN - home.y)
            bx, by = home.x + tdx * 9, home.y + tdy * 9
        end
        -- Foothold cover belongs AT the foothold: candidates are
        -- constrained to the build radius around it, and aiming at
        -- the enemy base is noise. The threat-approach direction is
        -- already handled by guardSite when a contact is visible.
        if forward then bx,by = forward.x,forward.y end
        if guardSite then bx,by=guardSite.x,guardSite.y end
        p = 139 - util.dist(x, y, bx, by) * 3
        if mem.contested and s.frame < 4200 and s.yard then
            p=p-math.max(0,util.dist(x,y,s.yard.x+1,s.yard.y+1)-4)*7
        end
    end
    return p-placement.penalty(s,a)
end

function macro.placeReady(s,mem,fam)
    local home=mem.home or s.yard or s.mcv
    if not home then return nil end
    local c=mem.placementContext
    if not c then
        local dx,dy=util.direction(s.rally.x-home.x,s.rally.y-home.y)
        c={home=home,types=fam,fam=fam,dx=dx,dy=dy,agenda={},
            emplacement={x=home.x+dx*8,y=home.y+dy*8},threatX=0,threatY=0,threatN=0}
    end
    local best,score
    for _,a in ipairs(s.opening) do
        if a.kind=='place' then
            local p=placementScore(s,mem,a,c)
            if not score or p>score then best,score=a,p end
        end
    end
    return best
end

-- Production decision. Mirrors and generalizes the original iron plan.
-- Returns the plan table: {goal, stage, cannon, committed, build, priority}
function macro.plan(s, api, mem, fam)
    if not mem.home then
        if s.yard then mem.home = { x = s.yard.x + 1, y = s.yard.y + 1 }
        elseif s.mcv then mem.home = s.mcv end
    end
    local home = mem.home
    if not home then return nil end


    if s.yard and not mem.settled then
        if util.between(home,s.yard)>3 then mem.home={x=s.yard.x+1,y=s.yard.y+1} end
        mem.settled=true
    end

    if not s.deferOreSurvey then scanOre(s, mem) end
    local goal, dx, dy = chooseGoal(s, mem)
    local cash = s.cash.credits
    local function have(t)
        local n=s.count[t] or 0
        -- A mobile refinery is still owned infrastructure. Deployment can
        -- change with exhausted ore; rebuilding it on every transition
        -- consumes the entire income and prevents radar/lab completion.
        if t==fam.refinery and fam.mobileRefinery then n=n+(s.count[fam.mobileRefinery] or 0) end
        return n
    end
    local types = fam
    local agenda=strategy.plan(s,mem,fam)
    require('lib.mission').resolve(s,mem,agenda,api)
    s.agenda=agenda
    if s.desperate or not s.yard then return require("lib.survival").plan(s,api,mem,agenda,goal) end
    if mem.lastScouts~=agenda.scouts or agenda.ready and (mem.lastGoal~=agenda.goal or s.frame>=(mem.planLog or 0)) then
        util.log(api,'strategy',agenda.goal,'cash',cash,'owed',math.floor(agenda.debt),'available',math.floor(agenda.budget),
            'own/opp',math.floor(agenda.own.army),math.ceil(agenda.rival.future),'guard/wave/scouts',agenda.guard,agenda.wave,agenda.scouts)
        mem.lastGoal,mem.planLog,mem.lastScouts=agenda.goal,s.frame+600,agenda.scouts
    end
    -- Country radar substitution (retail rules): Americans build AMRADR,
    -- every other Allied country GAAIRC. The candidate stream is ground
    -- truth; lib.state remembers whichever type is actually offered.
    -- Without this the tech transition deadlocks for Americans (side 0):
    -- GAAIRC is never offered, so the radar bid never fires.
    if mem.radarOffered and fam.radarAlternatives and fam.radarAlternatives[mem.radarOffered]
        and mem.radarOffered ~= fam.radar then
        types = setmetatable({ radar = mem.radarOffered }, { __index = fam })
    end
    local bootstrap = not s.yard or have(types.factory) == 0
    -- On large maps slow engineers and tanks give a defender ample warning.
    -- An early radar opens flying infantry before armor crosses the map.
    -- Rally is not a map-size oracle. Once scouts locate enemy production,
    -- replace the pre-contact estimate with the observed walking distance.
    local approach=util.between(home,s.rally)*2
    for _,b in pairs(mem.enemyBldgs) do
        local bi=K.bldgs[b.type]
        if bi and (bi.kind=='production' or bi.kind=='conyard') then approach=math.min(approach,util.between(home,b)) end
    end
    local airOpening = fam == K.factions.allied and approach >= 56
        and have(types.refinery)>0 and have(types.barracks)>0

    -- Front-line emplacement for country defenses (France grand cannon etc.)
    local front = s.center
    local cannon
    for _, b in ipairs(s.cannons) do
        if not cannon or util.between(b, goal) < util.between(cannon, goal) then cannon = b end
    end
    local position = front or s.rally
    local emplacement = { x = position.x - dx * 2, y = position.y - dy * 2 }
    if cannon and util.between(cannon, goal) > 12 then
        emplacement = { x = cannon.x + dx * 6, y = cannon.y + dy * 6 }
    end

    -- ---- Build plan: type -> {priority, credit reserve}
    --
    -- Phase-driven budgeting: the current phase's building target defines a
    -- savings goal; military production may only spend cash above that goal.
    -- Without this the cheap units (AA, tanks) eat the treasury forever and
    -- the expensive tech buildings never start (observed in smoke test m1).
    local plan = {}
    if s.gunBuy then plan[s.gunBuy]={112,s.gunCost+650} end
    local surplus = s.cash.powerOutput - s.cash.powerDrain
    -- Healthy installed plants with zero reported output indicate suppressed
    -- generation, not a missing plant. More plants cannot cure that outage.
    if s.cash.powerOutput==0 then
        local installed=0
        for _,b in ipairs(s.buildings) do
            local bi=K.bldgs[b.type]
            if bi and (bi.power or 0)>0 then installed=installed+bi.power*(b.health or 100)/100 end
        end
        if installed>s.cash.powerDrain then surplus=installed-s.cash.powerDrain end
    end
    -- First wave credit: count peak tank mass, not current survivors. Units
    -- die in combat; tying the tech transition to live count deadlocks the
    -- bot when the front is bloody (observed: no radar after 22000 frames).
    -- Fallback: our own production orders also feed the count.
    mem.tanksBuilt = mem.tanksBuilt or 0
    local aliveNow = #s.tanks
    if aliveNow > (mem.tankHighWater or 0) then
        mem.tanksBuilt = mem.tanksBuilt + (aliveNow - (mem.tankHighWater or 0))
    end
    mem.tankHighWater = math.max(mem.tankHighWater or 0, aliveNow)
    if mem.tanksBuilt >= 2 or (mem.tankProduceOrders or 0) >= 3 then mem.firstWave = true end

    -- Establish the current phase target and its savings goal.
    local savingFor, savingGoal = nil, 0
    local function saveFor(type, cost)
        -- only one savings target at a time; first call wins
        if not savingFor and type and have(type) == 0 and (s.queued[type] or 0) == 0 then
            savingFor, savingGoal = type, cost
        end
    end

    if have(types.power) == 0 or surplus < 0 then plan[types.power] = { 135, 400 } end
    if have(types.refinery) == 0 then plan[types.refinery] = { 133, 950 } end
    if have(types.barracks) == 0 then plan[types.barracks] = { 129, 400 } end
    if have(types.factory) == 0 then plan[types.factory] = { 131, 1200 } end
    -- Bootstrap: core buildings come before everything, AND must actually
    -- be (re)bought. saveFor alone only reserves cash; the purchase happens
    -- here. Missing this was a fatal death-spiral driver: the war factory
    -- dies late-game, nothing ever re-enters the plan, cash piles up
    -- uselessly to 4000+ while the tank lane rots (observed b7 f13760+).
    if have(types.power) == 0 then
        saveFor(types.power, 800)
        plan[types.power] = { 122, 800 }
    end
    if have(types.power) > 0 then
        if have(types.refinery) == 0 then
            saveFor(types.refinery, 2000)
            plan[types.refinery] = { 121, 2000 }
        end
        if have(types.factory) == 0 and have(types.refinery) > 0 then
            saveFor(types.factory, 1500)
            plan[types.factory] = { 131, 1200 }
        end
        if have(types.barracks) == 0 and have(types.refinery) > 0 then
            plan[types.barracks] = { 110, 500 }
        end
    end

    -- First miner before anything extra.
    if have(types.factory) > 0 and have(types.miner) == 0
        and not (fam.mobileRefinery and have(types.refinery)>0) then plan[types.miner] = { 111, 650 } end

    -- Tech transition only once the economy can carry it. Observed collapse
    -- mode vs brutal: radar+depot+power ate 2600 credits before the first
    -- enemy wave, the army was 3 tanks, the wave walked in, both miners died
    -- and income never recovered. Tech is a luxury: miners first, second
    -- refinery first, army mass first.
    -- Human-meta tempo (CnCNet/XWIS consensus): 4 miners before the second
    -- factory, 5 miners before tech. The brutal AI cheats income, so we
    -- keep a slightly leaner gate — but tech at 3 miners repeatedly proved
    -- it eats exactly the cash that buys survival (b16/b18: radar+depot
    -- chain while the tank lane starved). EXCEPTION: armor-specialist
    -- threats (TNKD/TTNK) force the issue — prism towers are the ONLY cost-
    -- efficient static answer and they need radar. When the enemy fields
    -- them, tech is survival, not luxury: drop the tank-mass requirement.
    -- Recovery state computed UP FRONT (b52 scope bug): the radarOK gate
    -- referenced `recovering` before its declaration, so Lua read a nil
    -- global — the radar was queued DURING recovery and the cancel-tech
    -- liquidation then destroyed it, a produce/cancel oscillation that
    -- repeated forever. Order matters: recovery first, then every consumer.
    -- A deployed Yuri slave miner IS the refinery, not a missing vehicle.
    local minerCount = fam.mobileRefinery and have(types.refinery) or have(types.miner)
    if s.oilEconomy then minerCount = math.max(minerCount, have('CAOILD') + 1); mem.recovering = nil end
    -- Derricks help sustain a lane, but are immediately lost if recaptured.
    -- Count them conservatively and never scale from a flag without miners.
    local vehStarvedEarly = false
    for _, p in ipairs(s.production) do
        if p.category == "vehicle" and p.state == "paused" then
            vehStarvedEarly = true
            break
        end
    end
    if mem.recovering then
        if minerCount >= (mem.recoveryTarget or 99) then mem.recovering = nil end
        -- Recovery timeout (b67 deadlock autopsy): miners die to the siege
        -- as fast as we replace them, so the recovery target is unreachable
        -- and recovery becomes permanent — and since recovery blocked ALL
        -- tank/tech production, the base defended itself with dogs while
        -- the treasury logic froze. Income-first is correct for minutes,
        -- not forever: after 3500 frames we accept the current economy and
        -- fight with what exists. A dead recovery is better than a dead base.
        if mem.recoverySince and s.frame - mem.recoverySince > 3500 then
            mem.recovering = nil
            -- Cooldown: the trigger conditions (starved lane / miner deficit)
            -- are still true the very next step, so without a refractory
            -- period recovery re-engages instantly and the timeout is
            -- meaningless. 2000 frames of military production between
            -- recovery episodes.
            mem.recoveryCooldown = s.frame + 2000
        end
    end
    if not s.oilEconomy and not mem.recovering and have(types.factory) > 0
        and not (mem.recoveryCooldown and s.frame < mem.recoveryCooldown) then
        if vehStarvedEarly and minerCount < 4 and (cash < 1400 or minerCount < 2) then
            mem.recovering = true
            mem.recoverySince = s.frame
            mem.recoveryTarget = minerCount + 1
        elseif minerCount < 2 and cash < 1400 then
            mem.recovering = true
            mem.recoverySince = s.frame
            mem.recoveryTarget = math.max(2, minerCount + 1)
        end
    end
    local recovering = mem.recovering and have(types.factory) > 0

    local enemyArmorSpecEarly = 0
    for _, e in ipairs(s.contacts) do
        if e.type == "TNKD" or e.type == "TTNK" then enemyArmorSpecEarly = enemyArmorSpecEarly + 1 end
    end
    -- Armor-specialist memory: a TNKD wave sighting is permanent intel.
    -- The counter chain (radar -> cannons / ORCA wings) must not wind down
    -- the moment the wave walks out of vision.
    mem.armorSpecHigh = math.max(mem.armorSpecHigh or 0, enemyArmorSpecEarly)
    -- Enemy tech intel (b60 timing autopsy): the TNKD wave arrives f8500-
    -- 9000, but the counter chain (radar 1000 + construction ~1400 frames)
    -- must START by f6000. Reactive detection on wave sighting is 3000
    -- frames too late — the only timely signal is the enemy's OWN tech
    -- buildings. Enemy radar/tech in memory means specialists are
    -- 1500-3000 frames out: treat it as the wave warning.
    -- A radar is evidence of tech spending, not evidence of two tank
    -- destroyers. Only observed units should force the specialist counter.
    local techForced = (enemyArmorSpecEarly >= 2 or mem.armorSpecHigh >= 2) and have(types.miner) >= 3
    -- Radar alone is cheap (1000) and gates the entire defensive tech tree
    -- (prism towers, grand cannon). Hold it at 3 miners once the first wave
    -- has been survived; the expensive tech/depot tiers keep the 4-miner
    -- gate. b24 post-mortem: armor specialists hit at f8800, long before
    -- the 4-miner gate could ever open — defense tech arrived posthumously.
    -- Invasion gate (b38): tech is a peacetime investment. Radar AND depot
    -- went up at f8448/f9564 while TNKDs were 10 cells from the refinery,
    -- eating exactly the 1800 that would have replaced the dead tanks.
    -- Any enemy combat unit inside the home perimeter freezes the entire
    -- tech chain until the perimeter is clear.
    local invasion = s.homeThreat and s.homeThreat.invaded or false
    for _, e in ipairs(s.contacts) do
        if util.between(e,home)<32 and (e.type=='DRON' or e.type=='HTNK' or e.type=='MTNK' or e.type=='LTNK') then
            mem.armorAlarm=s.frame+640
            if e.type=='DRON' then mem.droneAlarm=s.frame+480 end
        end
    end
    local armorRush=s.frame<(mem.armorAlarm or 0) and #s.tanks<4
    -- Recovery exclusion: recovery mode liquidates paused luxury rows for
    -- war funds, so queueing the radar during recovery is a produce/cancel
    -- oscillation that burns time and lane slots for nothing (b51: GAAIRC
    -- queued f10072, canceled f10496, re-queued f10500, canceled f10708 —
    -- the radar never existed and the treasury churned). Tech waits for
    -- stability: recovery over, invasion clear, income present.
    -- Armor-specialist override: when tank destroyers are the threat, the
    -- radar IS the defense (cannon/ORCA unlocks). Waiting for the invasion
    -- to clear first is circular — the invasion doesn't clear until the
    -- counters exist (b58: TNKDs sat in vision range for 4000 frames).
    -- Radar during recovery (b67): armor specialists are usually WHY the
    -- recovery is happening, and the radar is the unlock for their only
    -- counters. Banning it makes recovery permanent. techForced alone
    -- suffices — the specialist memory is permanent intel.
    local radarOK = mem.firstWave and minerCount >= 3
        and (not recovering or techForced)
        and (not invasion or techForced)
    -- When the opponent holds the engineer rush with ground infantry,
    -- radar unlocks a mobile unit immune to their deployed rifles. Do not
    -- wait for a third harvester while a captured yard is being retaken.
    local pivot = fam == K.factions.allied and (mem.failedRaids or 0) >= 2
        and have(types.factory) > 0 and minerCount >= 1 and not invasion
    if pivot or (airOpening and not bootstrap and minerCount >= 2 and #s.tanks >= 2 and not invasion) then radarOK = true end
    -- Invasion treasury release: a paused radar row (queued in a quiet gap)
    -- Invasion savings suppression (execution-order autopsy, b54): the
    -- original release ran BEFORE the radar/expansion locks re-applied
    -- them, and since savingFor/savingGoal are per-step locals it never
    -- had any effect at all — the treasury stayed locked through entire
    -- invasions, unit production froze, and the enemy dismantled the base
    -- while 1700 credits sat idle. The correct structure: no savings lock
    -- is even ALLOWED to form while the perimeter is breached. War time
    -- is not savings time. (saveFor is wrapped below, so every savings
    -- target — radar, tech, refinery, cannon — shares the suppression.)
    local saveForRaw = saveFor
    saveFor = function(type, cost)
        if invasion then return end
        saveForRaw(type, cost)
    end
    if radarOK and have(types.radar) == 0 then
        -- reserve == exact cost: the savings gate already banked the money,
        -- a padded reserve here just re-delays the purchase by the pad.
        plan[types.radar] = { airOpening and 127 or 118, 1000 }
        saveFor(types.radar, 1000)
    end
    -- Tier-3 Battle Lab transition: once Radar + 2 refineries + 4+ miners AND
    -- at least 4 front-line hulls are online, save cleanly for Battle Lab so we
    -- unlock Mirage/Prism/Ore Purifier without starving early wave defense.
    local combatHulls = #s.tanks + (types.techArmor and have(types.techArmor) or 0) + (types.artillery and have(types.artillery) or 0)
    if types.tech and have(types.radar) > 0 and have(types.tech) == 0
        and have(types.refinery) >= 2 and minerCount >= 4 and combatHulls >= 4
        and not invasion and not recovering and not bootstrap then
        if surplus >= 100 then
            plan[types.tech] = { 125, 1600 }
            saveFor(types.tech, 1750)
        else
            if not plan[types.power] or plan[types.power][1] < 125 then
                plan[types.power] = { 125, 700 }
            end
            saveFor(types.power, 800)
        end
    end
    -- Tech sequencing vs armor specialists (b69 build-order autopsy):
    -- radar finished f6700 for the first time ever — then the depot
    -- started immediately, the wave-1 GGI mass stayed frozen at 3%
    -- forever, and the TNKDs arrived to face zero infantry. The depot
    -- is a repair pad: pure luxury against tank destroyers whose siege
    -- answer is cannons/ORCA wings. When specialists are the confirmed
    -- threat, depot+tech wait until the counter chain (first cannon or
    -- first aircraft) actually exists.
    local countersExist = (types.cannon and have(types.cannon) > 0)
        or (types.air and have(types.air) > 0)
    local depotBlocked = mem.armorSpecHigh >= 2 and not countersExist
    if agenda.ready and have(types.tech)>0 and have(types.depot)==0 and not invasion and not depotBlocked then
        plan[types.depot]={99,800}
    end

    local minerInLane = (s.queued[types.miner] or 0) > 0
    local refs = have(types.refinery)
    local refInLane = (s.queued[types.refinery] or 0) > 0
    local incomeReady = minerCount >= 2 or have('CAOILD') >= 2
    -- A nearby second field pays off even when our opening used aircraft or
    -- an IFV instead of tanks. Do not reserve its full price again in flight.
    if not s.oilEconomy and have(types.factory) > 0 and refs == 1
        and not refInLane and not invasion and not armorRush and (mem.firstWave or incomeReady and mem.expansionOre or minerCount >= 4 or s.frame >= 5500) then
        local urgentRef = minerCount >= 4 or s.frame >= 5500
        local refFloor = urgentRef and 1100 or 1600
        plan[types.refinery] = { urgentRef and 123 or 117, refFloor }
        -- explicit savings lock (saveFor itself requires have==0; refinery-2
        -- is a second copy). This freezes unit spending above the goal.
        if not savingFor and not invasion then savingFor, savingGoal = types.refinery, urgentRef and 1300 or 2000 end
    end
    -- Derrick income pays for armor without tying up the vehicle queue in the
    -- early opening; midgame (f6000+) always needs 2+ refineries to keep pace.
    local oilBacked=have('CAOILD')>=2 and have(types.refinery)>0 and minerCount>=1 and s.frame<6000
    if oilBacked and #s.tanks<4 and not invasion and not mem.expansionOre then
        if savingFor==types.refinery then savingFor,savingGoal=nil,0 end
        plan[types.refinery]=nil
    end
    -- Expansion doctrine (user review): scaling beyond 2 miners-per-refinery
    -- is EXPANSION, not more solo miners. A refinery ships with a free
    -- miner, never occupies the vehicle lane, and — placed at the next ore
    -- field — shortens every trip for the miners working that field.
    -- Observed b17: 4 miners crowding one home patch yielded LESS income
    -- than 3 (f12000-14000 +2000 -> f14000-16000 +819). Miners target 2 per
    -- refinery; the expansion comes when miners >= 2.5x refs and cash is
    -- comfortable, or reactively whenever the recovery logic needs income
    -- and the lane is already busy.
    -- Human meta: allied chrono miners carry half a load, so the ratio is
    -- 2.5 miners per refinery (5 per 2), not 2.
    -- A deployed slave miner *is* its field's unloading point. Applying the
    -- Allied docking ratio to Yuri creates fresh demand on every deployment.
    local minerCap = fam==K.factions.yuri and math.min(5,refs+(mem.expansionOre and 1 or 0)) or math.floor(refs * 2.5)
    -- Counter-chain mode (b70 decisive-window autopsy): the 2300 frames
    -- between radar completion (~f6700) and the armor-specialist wave
    -- (~f9000) decide the match. b70 spent them on a second power plant,
    -- a pillbox, a tank, a miner and a dog — and faced the wave with one
    -- frozen GGI. While the counter chain (GGI mass + ORCA wing + first
    -- cannon) is incomplete, EVERY other lane spend is theft from the
    -- war effort: tanks cap at 2, no extra miners, no dogs, no IFV, no
    -- expansion. The mode lifts when the counters exist or the radar
    -- isn't up yet.
    local countersExist2 = (types.cannon and have(types.cannon) > 0)
        or (types.air and have(types.air) >= 2)
        or (types.aaInf and (s.count[types.aaInf] or 0) >= 4)
    local counterMode = (enemyArmorSpecEarly >= 2 or s.air >= 2) and have(types.radar) > 0 and mem.firstWave
        and not countersExist2 and not recovering

    -- Add a 3rd unloading point only when expansion ore is found and our army
    -- is established — never freeze military production with a 2000cr lock for
    -- a 3rd/4th refinery.
    if refs >= 2 and mem.expansionOre and minerCount >= minerCap - 1
        and refs < 3 and combatHulls >= 5 and not refInLane and not invasion and not armorRush and not recovering then
        plan[types.refinery] = { 118, 1800 }
    end
    -- Use spare refinery capacity even if other lanes are busy. The first
    -- extra miner outranks speculative tech/lifts, but not emergency AA.
    if not s.oilEconomy and not recovering and have(types.factory) > 0 and refs >= 1 then
        local incoming = refInLane and 1 or 0  -- refinery delivers a miner
        if minerCount + incoming < minerCap and not minerInLane then
            if minerCount < 2 and not invasion then plan[types.miner] = { 130, 1200 }
            elseif (not armorRush and not invasion) or minerCount < 2 then plan[types.miner] = { 110, 1400 } end
        end
    end
    if recovering then
        plan[types.miner] = { minerCount < 2 and not invasion and 130 or 125, 1200 }
        -- Savings discipline only while the miner is NOT yet in production:
        -- once it is queued the money is already committed, and re-locking
        -- 1400 against the unit lanes just freezes every tank at cash<1650
        -- while the treasury sits idle (b67: the savings lock plus the
        -- recovery tank-ban left the entire army at 1-2 tanks for 8000
        -- frames).
        if not minerInLane then
            savingGoal = math.max(savingGoal, 1400)
            if not savingFor then savingFor = types.miner end
        end
    end
    -- Combined-arms screen (user doctrine): infantry in front of tanks
    -- disperses enemy fire — every shot a sponge eats is a shot the tanks
    -- don't. Doubly true against anti-armor specialists: the TNKD's UltraAP
    -- warhead does 2% to infantry, so rifles are a mathematically free
    -- counter (observed b22: 4 TNKDs ground the whole army into the dirt
    -- while infantry would have eaten them for breakfast). Rifles are also
    -- the cheapest mass for the human-meta damage-sponge screen.
    local enemyArmorSpec, yuriThreat = 0, 0
    for _, e in ipairs(s.contacts) do
        if e.type == "TNKD" or e.type == "TTNK" then enemyArmorSpec = enemyArmorSpec + 1 end
        if e.type == "YURI" or e.type == "YURIPR" or e.type == "MIND" or e.type == "YAPSYT" then
            yuriThreat = yuriThreat + 1
            mem.mindControlSeen = true
        end
    end
    if yuriThreat > 0 then mem.yuriSeen = s.frame end
    if (yuriThreat > 0 or mem.yuriSeen and s.frame - mem.yuriSeen < 900 or mem.mindControlSeen and have(types.factory) > 0)
        and (types.dog == "ADOG" or types.dog == "DOG")
        and have(types.barracks) > 0 and have(types.dog) < math.min(5, math.max(3, yuriThreat * 2)) then
        plan[types.dog] = { yuriThreat > 0 and 115 or 111, 250 }
    end
    -- Mind-control-immune air snipers (Rocketeers) kill YURIPR/YURI/MIND before
    -- they can steal our ConYard or tank line.
    if mem.mindControlSeen and have(types.radar) > 0 and s.offered.JUMPJET
        and have("JUMPJET") < 4 and minerCount >= 3 and not recovering then
        plan.JUMPJET = { 116, 650 }
    end
    -- ANTI-ARMOR INFANTRY is the hard counter to armor specialists, not
    -- rifles: GGI missiles are 40 dmg @ 100% vs heavy (same as vs tanks!)
    -- while the TNKD's UltraAP does 2% to infantry — three GGIs (1200)
    -- out-trade any number of tank destroyers, and they are the ONLY
    -- answer to ore-line camping that doesn't lose the exchange math.
    -- b27 post-mortem: TNKDs camped the ore field for 3000 frames, miners
    -- fled forever, income zeroed. Rifles can't fix that; GGIs can.
    -- NOT gated on recovery: the armor specialists are usually WHY the
    -- recovery is happening (they camp the ore line and kill the miners).
    -- Blocking the counter during recovery is a self-reinforcing deadlock —
    -- b28: miners die -> recovery active -> no GGI -> TNKDs keep camping.
    -- The miner still outranks (125 vs 112), this only spends the overflow.
    -- AIR threats use the same channel: GGI missiles are AA heatseekers
    -- (retail AAHeatSeeker2) — the GGI is the cheapest, factory-free air
    -- counter in the game, and the ONLY one available when income is dead
    -- (b33: rocketeers camped overhead, the IFV response needed cash the
    -- dead miners couldn't provide — 400-cost infantry breaks the loop).
    if s.air > 0 then mem.airSeen = s.frame end
    local airThreat = math.max(s.air, mem.airSeen and s.frame-mem.airSeen<480 and 1 or 0)
    -- Preemptive counter-production: every brutal escalation since b20 has
    -- been armor-specialist or air. Waiting for the first TNKD sighting to
    -- start GGI production means the counter-force exists 2000 frames
    -- after the siege begins — exactly the window where miners die. The
    -- first wave survived means the midgame starts now; the midgame IS
    -- armor. 400-cost double-duty infantry (anti-armor + AA) is cheap
    -- insurance even when the prediction is wrong.
    local preemptArmor = mem.firstWave and have(types.miner) >= 3 and not recovering
    if types.aaInf and (airThreat > 0 or (K.units[types.aaInf].vs.arm or 0)>=2 and (enemyArmorSpec >= 2 or preemptArmor)) then
        -- Critical-mass doctrine: one GGI is a speed bump (1.0 dps vs a
        -- 400hp TNKD that retreats to repair = eternal siege); a FOUR-pack
        -- focus-firing one target kills it in ~100 frames, before repair
        -- can undo the damage. The siege equilibrium only breaks when the
        -- counter-force kills faster than the enemy repairs. Mass over
        -- match: 2x the armor-specialist count, minimum 3.
        local wantAA = math.min(8, math.max(airThreat==1 and 2 or 3, math.max(enemyArmorSpec, airThreat) * 2))
        if preemptArmor and enemyArmorSpec < 2 and airThreat < 2 then wantAA = math.min(wantAA, 3) end
        -- Counter-mode mass: 4 GGIs focus-firing kill a TNKD in ~100 frames
        -- (before repairs undo it); 3 is a speed bump. When the mode is on,
        -- the mass IS the strategy.
        if counterMode then wantAA = math.max(wantAA, 5) end
        if (s.count[types.aaInf] or 0) < wantAA then
            plan[types.aaInf] = { 112, 420 }
        end
    end
    local heavyMass = #s.tanks + (types.artillery and have(types.artillery) or 0) + (types.techArmor and have(types.techArmor) or 0)
    if types.rifle and heavyMass >= 2 and not recovering then
        local wantScreen = math.min(4, heavyMass)
        if enemyArmorSpec >= 2 then wantScreen = math.min(8, enemyArmorSpec * 2) end
        if (s.count[types.rifle] or 0) < wantScreen then
            local prio = enemyArmorSpec >= 2 and 108 or (minerCount >= 3 and cash >= 1000 and 103 or 88)
            plan[types.rifle] = { prio, enemyArmorSpec >= 2 and 130 or 250 }
        end
    end
    -- Combined-arms dog meatshield: cheap 200cr dogs run ahead of tanks/prisms
    -- once economy is established (3+ miners, surplus cash) without starving early tanks.
    if (types.dog == "ADOG" or types.dog == "DOG") and heavyMass >= 4 and minerCount >= 3
        and have(types.barracks) > 0 and not recovering and have(types.dog) < 3 and cash >= 1100 then
        if not plan[types.dog] or plan[types.dog][1] < 103 then
            plan[types.dog] = { 103, 350 }
        end
    end
    -- Tank-mass discipline (b51 autopsy): the "5 and done" cap disarmed us
    -- exactly as the economy stabilized — zero tanks built between f6000
    -- and f15800, then one enemy armor wave (4 MTNK + siege + IFV) walked
    -- through a base defended by miners and GGI. Infantry hard-counters
    -- armor SPECIALISTS (UltraAP 2% vs infantry); against mirror grizzlies
    -- (105mm kills infantry fine) the ONLY ground answer is your own tank
    -- mass. The stream never stops: cap is what the economy can replenish,
    -- not a fixed roster. Miners outrank tanks only while the income can't
    -- even sustain the stream — below 3 miners the tank cap is 5, at 4+
    -- the lane is for armor.
    local tankCap = 5
    if minerCount >= 3 then tankCap = 7 end
    if minerCount >= 4 then tankCap = 11 end
    -- Once Battle Lab is up and economy can fund tier-3 armor, transition the
    -- War Factory queue from basic grizzlies to Mirage + Prism deathballs.
    if have(types.tech) > 0 and types.techArmor and minerCount >= 3 then
        tankCap = math.min(tankCap, 3)
    end
    -- Counter-mode triage: tanks can't hurt tank destroyers (3:1 losing
    -- trade) — every tank in the lane is a GGI/ORCA that isn't. Two for
    -- screening/crushing is plenty.
    if counterMode then tankCap = math.min(tankCap, 2) end
    -- Recovery no longer bans tanks (b67): banning them made recovery a
    -- death spiral — miners die to the siege because nothing defends them,
    -- so recovery never clears, so nothing is ever built. The miner still
    -- outranks (125 vs 98); tanks just spend the overflow. Slight reserve
    -- raise during recovery so the miner budget is protected first.
    if #s.tanks < tankCap then
        plan[types.tank] = { recovering and 98 or 104, recovering and 720 or 520 }
    end
    if oilBacked and #s.tanks<4 and enemyArmorSpecEarly<2 and not recovering then
        plan[types.tank]={116,580}
    end
    -- The B2 double-drone opener transitions into massed conventional armor.
    -- A fourth miner or Soviet flak troopers can't hold that timing. Keep
    -- the vehicle lane on tanks; a sentry/pillbox covers parasite approaches.
    if armorRush and minerCount>=2 and enemyArmorSpecEarly<2 then
        plan[types.tank]={121,600}
        if s.offered.SHK and have('SHK')<2 then plan.SHK={118,550} end
        if s.frame<(mem.droneAlarm or 0) and have(types.baseDefense)==0 then plan[types.baseDefense]={128,500} end
    end
    -- Multi-opponent detection (fair, purely from observed enemy factions):
    -- fighting 2+ distinct factions at once demands a real perimeter shell
    -- (pillboxes + prism/tesla towers) so waves shatter while our economy scales.
    mem.seenFactions = mem.seenFactions or {}
    for _, e in ipairs(s.contacts) do
        local ef = K.unitFaction and K.unitFaction[e.type]
        if ef then mem.seenFactions[ef] = true end
    end
    local factionCount = 0
    for _ in pairs(mem.seenFactions) do factionCount = factionCount + 1 end
    local multiEnemy = mem.multiFront or factionCount >= 2
    -- Multi-opponent perimeter fortress (1v5 / FFA): 2 Pillboxes + 3 Prism/Tesla
    -- Towers trade at 5:1 cost efficiency so multi-front waves shatter at home.
    if multiEnemy and have(types.barracks) > 0 and not bootstrap then
        if types.baseDefense and have(types.baseDefense) < 2 and cash >= 500 then
            plan[types.baseDefense] = { 121, 500 }
        end
        if types.powerDefense and have(types.radar) > 0 and have(types.powerDefense) < 3 then
            if surplus >= 75 and cash >= 1500 then
                plan[types.powerDefense] = { 123, 1500 }
            elseif surplus < 75 and cash >= 800 then
                plan[types.power] = { 123, 800 }
            end
        end
    end

    -- Terror Drone emergency response: drones kill unarmed miners and lonely
    -- tanks instantly. Pillbox + 3 riflemen shred drones and cannot be infected;
    -- a service depot cures infected miners.
    local droneAlert = s.frame < (mem.droneAlarm or 0)
    if droneAlert then
        if types.baseDefense and have(types.baseDefense) < 1 and have(types.barracks) > 0 then
            plan[types.baseDefense] = { 128, 500 }
        end
        if types.rifle and have(types.barracks) > 0 and have(types.rifle) < 3 then
            plan[types.rifle] = { 124, 200 }
        end
        if types.depot and have(types.depot) == 0 and have(types.factory) > 0 and cash >= 900 then
            plan[types.depot] = { 116, 800 }
        end
    end
    -- Air counter-siege wing (b58 armor-specialist autopsy): TNKD/TTNK
    -- cannons are anti-armor-only — they cannot target aircraft AT ALL.
    -- Once the radar exists, a wing of ORCAs is a zero-risk siege breaker:
    -- ORCAAP is 100% vs heavy, one full 3-rocket load (450 dmg) kills a
    -- TNKD outright, and the raiders can never shoot back. Tanks fighting
    -- tank destroyers trade at 3:1 losses; infantry sponges only slow the
    -- bleeding; the air wing is the only economically positive answer.
    -- Cap 4: ammo micro means massed wings don't scale linearly.
    -- armorSpecHigh >= 2 means tank destroyers are confirmed massed: the
    -- wing IS the recovery, since nothing else can break the ore camp.
    if types.air and have(types.radar) > 0 and mem.armorSpecHigh >= 2 then
        local wing = 0
        for _, u in ipairs(s.units) do
            if u.type == types.air then wing = wing + 1 end
        end
        wing = wing + (s.queued[types.air] or 0)
        if wing < 4 then
            plan[types.air] = { 112, 1200 }
        end
    end
    if fam == K.factions.allied and have(types.radar)>0 and not invasion then
        local aa = 0
        for _,e in ipairs(s.contacts) do
            local ei=K.units[e.type] or K.bldgs[e.type]
            if ei and ei.vs and (ei.vs.air or 0)>0 then aa=aa+1 end
        end
        if aa < 2 and have('JUMPJET') < (incomeReady and ((pivot or airOpening) and 5 or 3) or 1) then
            plan.JUMPJET = { airOpening and 125 or 113, 620 }
        end
        if s.frame > 16000 and minerCount >= 4 and have('JUMPJET') < 2 and cash >= 1100 and not plan.JUMPJET then
            plan.JUMPJET = { 112, 650 }
        end
    end

    -- On a long walk do not send every engineer through the same guarded
    -- choke. Stage a cheap infantry escort before committing more specialists.
    if airOpening and s.threatMix.inf>0 and airThreat==0 and not invasion and have(types.rifle)<1 and have(fam.engineer)>0 then
        plan[types.rifle]={101,220}
    end
    -- Dogs/flankers: cheap escorts, the hard counter to infantry waves.
    -- Expert review: dogs ignore infantry armor (parasite bite), and GGI
    -- missiles cannot target them — 4 dogs (800) is the cheapest insurance
    -- against the E1+GGI waves that were zeroing the tank force (b15/b16).
    -- Ratio 1:1 with tanks up to 4, then hold. REACTIVE escalation: when
    -- enemy infantry is already inside our perimeter, dogs are emergency
    -- units, not escorts — priority jumps above non-critical production.
    -- Threat radius: attack waves stage at their forward buildings which
    -- can be 30+ cells from our yard while already marching on us. 30 was
    -- measured too small in b18 — the E1+GGI blob at (75,55) never counted
    -- while our yard sits at (55,80). The reactive response must trigger
    -- on approach, not on arrival.
    -- Threat semantics matter: a forward enemy base means infantry is
    -- permanently inside a naive radius, and b19 showed the consequence —
    -- dog production fired continuously (8 dogs = 1600 credits), starved
    -- the recovery miner for 3400 frames, and the tank lane died entirely.
    -- Threat is graded by proximity: only infantry actually deep in our
    -- perimeter counts as an emergency; distant concentrations are noted
    -- for sizing but don't trigger the cash-burning reactive tier.
    local infThreat, infNear = 0, 0
    for _, e in ipairs(s.contacts) do
        if K.targetClass(e) == 'inf' and mem.home then
            local d = util.between(e, mem.home)
            if d < 50 then infThreat = infThreat + 1 end
            if d < 26 then infNear = infNear + 1 end
        end
    end
    mem.infThreatHigh = math.max(mem.infThreatHigh or 0, infThreat)
    if types.dog then
        -- Human-meta sizing (CnCNet): 2-4 scout/escort dogs by map size,
        -- ~5 dogs + pillboxes vs a dedicated infantry rush — but dogs are
        -- NEVER a budget priority over miners and tanks. b19's death
        -- spiral: reactive dogs at 110 bypassed the savings gate forever
        -- (forward-base infantry saturated the threat radius), 8 dogs ate
        -- 1600, the recovery miner waited 3400 frames. The reactive tier
        -- now keys on NEAR infantry only, and total dogs are hard-capped.
        local dogWant = agenda.scouts
        local emergency = infNear >= 3
        if emergency then dogWant = math.min(5, math.max(dogWant, infNear)) end
        -- Anti-rush sizing looks at the wider perimeter but never exceeds
        -- the human-meta cap, and never exceeds what we can afford without
        -- strangling the lanes: dogs are cheap individually and fatal in
        -- aggregate.
        if counterMode then dogWant = math.min(dogWant, have(types.dog)) end
        if have(types.dog) < dogWant then
            local first = have(types.dog) == 0
            local pr = first and 107 or 98
            if emergency then pr = 110 end
            plan[types.dog] = { pr, first and 165 or (emergency and 120 or 370) }
        end
    end
    -- Same-category buildings accelerate one shared queue. Buy throughput
    -- only when it was actually used, income can feed it and cash survived
    -- a delivery cycle. In a rush finish fighting units before infrastructure.

    -- Support/AA vehicles scaled to observed threats. AA is a RESPONSE,
    -- not a precaution: b18 burned 1200 on two IFVs before the first wave
    -- with zero enemy aircraft on the field — that cash was the difference
    -- between having and not having the third miner. Nothing AA is built
    -- until an enemy aircraft (or air-capable production structure) has
    -- actually been observed. The flak vehicle doubles as the anti-infantry
    -- skirmisher for factions whose flak carries a strong anti-inf weapon
    -- (Yuri gattling), but that role is still gated on the infantry threat.
    if have(types.factory) > 0 then
        local threatAir = airThreat
        local wanted = 0
        if threatAir > 0 then
            wanted = math.min(4, threatAir + 1)
        elseif types.flak=='FV' and incomeReady and not recovering and not invasion and agenda.scouts>0 then
            -- One mobile scout can become the ore escort without waiting for
            -- the first rocketeer to actually enter firing range. Don't buy
            -- a fleet on the strength of a single radar sighting.
            for _,b in pairs(mem.enemyBldgs) do
                if b.type=='GAAIRC' or b.type=='AMRADR' then wanted=1; break end
            end
        elseif infThreat >= 3 and types.flak
            and K.units[types.flak] and (K.units[types.flak].vs.inf or 0) >= 2 then
            -- gattling-tier flak doubles as the reactive anti-inf skirmisher
            wanted = 1
        end
        local availableFlak = types.flak and have(types.flak) - s.repairCount or 0
        if mem.gunner and s.own[mem.gunner.car] and not K.gunnerModes[mem.gunner.mode].vs.air then
            availableFlak=availableFlak-1
        end
        if wanted > 0 and availableFlak < wanted and types.flak then
            plan[types.flak] = { threatAir > 0 and 115 or 108, 600 }
        end
        -- Tech-armor first, artillery second (human meta: mirage is the
        -- allied main battle answer to rhinos — prisms are a siege/anti-
        -- infantry advantage amplifier, NOT an equalizer; they lose to
        -- everything that closes the distance without a heavy screen).
        local screenHulls = #s.tanks + (types.techArmor and have(types.techArmor) or 0)
        local escalate = (mem.failedWaves or 0) * 2
        if types.techArmor and have(types.tech) > 0 then
            local wantTA = (minerCount >= 5 and 10 or minerCount >= 4 and 7 or 3) + escalate
            local nArt = types.artillery and have(types.artillery) or 0
            if have(types.techArmor) < wantTA then
                plan[types.techArmor] = { have(types.techArmor) <= nArt and 120 or 116, 1000 }
            end
        end
        -- Artillery once radar/tech exists or threat has heavy armor.
        -- Never build naked glass-cannon prisms without a front-line screen.
        if types.artillery and have(types.radar) > 0 and screenHulls >= 2
            and (not types.techArmor or have(types.techArmor) >= 1 or have(types.tech) > 0) then
            local artCap = (minerCount >= 5 and 9 or 6) + escalate
            local want = (have(types.tech) > 0 and minerCount >= 4) and math.min(artCap, screenHulls) or (s.vehicles >= 4 and 2 or 1)
            if have(types.artillery) < want then
                plan[types.artillery] = { have(types.tech) > 0 and 119 or 92, have(types.tech) > 0 and 1200 or 800 }
            end
        end
        -- Against a confirmed static shell, an offered standoff weapon is
        -- worth more than the next medium tank, provided a front-line screen exists.
        if mem.poweredDefenses>=2 and screenHulls>=2 and minerCount>=3 and not invasion
            and (types.artillery=='SREF' or types.artillery=='V3') and have(types.artillery)<math.min(5, screenHulls) then
            plan[types.artillery]={120,1200}
        end
        -- Allied: engineer into IFV for repair vehicle. Delayed until the
        -- army is real: an early engineer was observed eating barracks time
        -- while contributing nothing to the wave defense. Note: with the
        -- reactive-AA gate the IFV count is often zero — the repair-IFV
        -- pair is then simply skipped rather than forcing an IFV purchase.
        if types == K.factions.allied and #s.tanks >= 5 and s.repairCount == 0 and have("FV") > 0
            and have("ENGINEER") == 0 and (s.air == 0 or have("FV") >= 2) then
            plan.ENGINEER = { 96, 850 }
        end
    end

    -- A rocketeer wing can cut power or income before another IFV rolls
    -- out. Put one fixed umbrella over the threatened asset when our mobile
    -- cover is outnumbered, and rebuild lost power before adding another.
    local airAsset, airDanger
    local layeredAA=mem.multiFront
    if s.air>=2 and types.baseAA and have(types.power)>0 then
        local batteries={}
        for _,b in ipairs(s.buildings) do
            local bi=K.bldgs[b.type]
            if bi and bi.vs and (bi.vs.air or 0)>0 then batteries[#batteries+1]=b end
        end
        for _,b in ipairs(s.buildings) do
            if b.type==types.power or b.type==types.refinery or b.type==types.factory or b.type==types.yard then
                local attackers=0
                for _,e in ipairs(s.contacts) do
                    if K.targetClass(e)=='air' and util.between(e,b)<=17 then attackers=attackers+1 end
                end
                if attackers>0 then
                    local cover=0
                    for _,aa in ipairs(batteries) do
                        if util.between(aa,b)<=(K.bldgs[aa.type].range or 8)-2 then cover=cover+1 end
                    end
                    local wanted=layeredAA and math.min(4,math.max(2,math.ceil(attackers/2))) or 1
                    local danger=(wanted-cover)*100+attackers-util.between(b,home)*.25
                    if cover<wanted and (not airDanger or danger>airDanger) then airAsset,airDanger=b,danger end
                end
            end
        end
        -- Lost mining income is a reason to preserve the remaining grid,
        -- not to disable overlapping AA. Cover follows threatened assets;
        -- a remote captured battery cannot satisfy home protection.
        if airAsset and (layeredAA or s.air>have(types.flak)-s.repairCount) then
            if surplus>=50 then plan[types.baseAA]={layeredAA and 138 or 131,K.bldgs[types.baseAA].cost}
            else plan[types.power]={layeredAA and 138 or 131,K.bldgs[types.power].cost} end
        end
    end

    -- Static defense line: pillbox-tier buildings are the cost-efficient
    -- answer to infantry waves (50 dmg @ SA 100% vs none, ROF 26, FREE
    -- power) and they never need micro. Tanks mathematically cannot trade
    -- inside deployed-GGI zones (outranged 8 vs 5, out-damaged 1v1), so
    -- the perimeter needs static teeth. Reactive: infantry deep in the
    -- perimeter or recurrent waves trigger one near-home emplacement.
    local pillbox = fam.baseDefense
    -- Gated on observed threat, not threat-memory: infThreatHigh is a
    -- cumulative max and once it stays high the pillbox plan fires forever.
    -- b21: two pillboxes before the first wave ate 1000+ credits of opening
    -- economy — exactly the tank and miner money that decides the first
    -- engagement. Reactive only, and never during recovery.
    -- Opening cost audit (b70): one pillbox fired pre-wave in EVERY loss
    -- since b60, costing 500-560 of wave-1 counter budget against infantry
    -- that the dogs/rifles already handle. Pillboxes are architecture for
    -- the SIEGE phase, not the opening — gate them behind the siege signal
    -- (armor specialists or massed infantry actually inside the perimeter).
    -- Skip redundant pillboxes when garrisoned buildings already cover the front
    local garrisonedCount = 0
    for _, b in ipairs(s.buildings) do
        if (b.occupants or 0) > 0 then garrisonedCount = garrisonedCount + 1 end
    end
    local pillCap = garrisonedCount >= 2 and 1 or 2
    if pillbox and infNear >= 3 and have(pillbox) < pillCap and not bootstrap
        and not recovering and mem.firstWave
        and (s.count[types.barracks] or 0) > 0 then
        plan[pillbox] = { 116, 560 }
    end

    -- Country power defense (France): forward cannons behind the first wave.
    -- Power arithmetic (b53 deadlock): one plant gives surplus 90 after the
    -- base load, so the >= 100 gate NEVER opened with a single plant — and
    -- the power top-up only fired below 110, meaning the surplus sat at
    -- ~90 forever. The cannon drains 100: the correct structure is power
    -- FIRST (surplus buffer 150+), then the cannon. The cannon is the
    -- answer to TNKD siege warfare (range 15 outranges 5 three-fold) —
    -- it's not a luxury, it's France's win condition.
    local cannonBudget = 0
    local wantCannon = (mem.armorSpecHigh >= 2) or (have(types.tech) > 0 and minerCount >= 4 and cash >= 2400)
    if types.cannon and mem.cannonOffered and wantCannon and mem.firstWave and have(types.miner) > 0 and not bootstrap
        and have(types.radar) > 0 and not recovering then
        local cannonsWanted = 1
        if have(types.cannon) < cannonsWanted then
            if surplus >= 130 then
                plan[types.cannon] = { 113, 1500 }
                if mem.armorSpecHigh >= 2 then saveFor(types.cannon, 2000) end
            else
                -- not enough power for the cannon: the plant IS the cannon
                -- plan's first installment. 117 outranks the radar echo and
                -- most unit production — power is a one-time 800 spend.
                if not plan[types.power] or plan[types.power][1]<117 then plan[types.power]={117,800} end
                if mem.armorSpecHigh >= 2 then saveFor(types.power, 800) end
            end
        end
    end
    -- Power-defense towers (prism/tesla): the anti-armor static answer.
    -- TNKD math (retail): SABOT two-shots a grizzly, a grizzly needs seven
    -- hits back — tank-on-tank against destroyers is a 3x losing trade no
    -- micro can fix. The prism tower does 120 @ 100% vs heavy, outranges
    -- everything at 8. When enemy armor-specialists (or armor mass beyond
    -- what we can match) appear, the defense budget belongs in towers.
    local powerDef = types.powerDefense
    -- Forward base-crawl: once tech + real tank mass + surplus cash are online,
    -- creep a forward Prism Tower / Tesla Coil toward the enemy without
    -- starving early-midgame army or tech production.
    local crawlTarget
    local siegeType
    if powerDef and mem.enemy and have(types.tech) > 0 and #s.tanks >= 4 and surplus >= 120 and cash >= 2200
        and not recovering and not invasion and have(powerDef) < 2 then
        local dHomeEnemy = util.between(home, mem.enemy)
        for _, b in ipairs(s.buildings) do
            if util.between(b, mem.enemy) + 10 < dHomeEnemy then
                crawlTarget = mem.enemy
                break
            end
        end
        if crawlTarget and (not plan[powerDef] or plan[powerDef][1] < 112) then
            plan[powerDef] = { 112, 2200 }
        end
    end

    if powerDef and enemyArmorSpec >= 2 and have(types.radar) > 0
        and have(powerDef) < 2 and not bootstrap and not recovering then
        plan[powerDef] = { 111, 1600 }
        if surplus < 100 and not plan[types.power] then plan[types.power] = { 110, 760 } end
    end

    -- One engineer converts a safe neutral derrick into immediate capital,
    -- recurring income and a forward construction radius. A scouted enemy
    -- yard/factory is also worth a capture attempt, before it is fortified.
    local engineer = fam.engineer
    if engineer and have(types.barracks) > 0 then
        local demand = s.availableSites or 0
        if #s.tanks >= 3 and not invasion then
            for _, site in pairs(mem.sites or {}) do
                if site.owner == 'enemy' and (site.type == 'CAOILD' or site.type == 'CAAIRP') then
                    demand = demand + 1
                end
            end
        end
        local raid = mem.enemy and s.frame < 4800 and s.frame - mem.enemy.frame < 1000 and not invasion
            and s.frame >= (mem.raidCooldown or 0)
        local longApproach = util.between(home,s.rally) >= 28 and s.frame < 2600 and have(types.dog)>0
        -- Start with a scout/first claim. Expand only for distinct observed
        -- objectives; a single exposed yard does not warrant three engineers.
        local want=math.min(have(types.factory)>0 and 2 or 1,math.max(demand,(raid or longApproach) and 1 or 0))
        if s.secondClaim and not invasion and cash>2200 and s.frame>=(mem.raidCooldown or 0) then want=2 end
        if mem.lift and mem.lift.boarded and demand==0 then want=0 end
        if s.wantLift and have(s.wantLift)+(s.queued[s.wantLift] or 0)==0
            and (incomeReady or cash>=2400) then plan[s.wantLift]={129,600} end
        if have(engineer)<want and cash >= (demand>0 and 600 or 1300) and s.frame >= (mem.nextEngineer or 0) then
            plan[engineer] = { demand>0 and 128 or 124, 500 }
        end
    end
    if (types.dog=='ADOG' or types.dog=='DOG') and have(types.dog)<agenda.scouts and (not mem.sentScout or s.frame<1800 and cash>2600) then
        plan[types.dog]={not mem.sentScout and 127 or 126,200}
    end

    -- Forward expansion decision (lib.frontline): score EVERY legal foothold
    -- by income/resources, risk, defensive coverage, nearby enemy production,
    -- repeated fights and the treasury/debt margin. Holding at home is the
    -- alternative — a foothold scoring <= 0 gets neither defense nor a
    -- barracks, no matter how close to the enemy it sits. The unconditional
    -- nearest-enemy-building rule repeatedly built into the enemy spawn
    -- radius (yr-dune CAOILD@(68,55) razed f2691->f6648 inside continuous
    -- pressure from enemy production at (76,55)).
    local foothold = frontline.decide(s, mem, agenda)
    local forward
    if foothold and foothold.score > 0 then forward = foothold end
    mem.foothold = forward
    -- Human pillbox timing: place cover on the threatened approach to a
    -- valuable foothold, not at an arbitrary point between it and home.
    -- Threat-adaptive cover (frontline/oil doctrine): the scan used to see
    -- infantry only, so armor raids on a derrick (the standard brutal
    -- response — the yr-dune forward CAOILD died to exactly that) never
    -- triggered any emplacement. Armor threats want a POWERED anti-armor
    -- piece (prism/tesla-tier) when the treasury and grid can carry it;
    -- infantry threats keep the free-power pillbox. One emplacement per
    -- site: re-check coverage by ANY defense type so a live pillbox or
    -- tower already standing there ends the spending.
    local guardSite, guardArmor
    if have('CAOILD')>=1 and fam.baseDefense and cash>=650 then
        local score
        for _,site in pairs(mem.sites) do
            if site.owner=='own' and frontline.enemyProductionAt(mem,site.x,site.y,24)==0 then
                local covered=false
                for _,b in ipairs(s.buildings) do
                    local binfo=K.bldgs[b.type]
                    if binfo and binfo.kind=='defense' and util.between(b,site)<8 then covered=true break end
                end
                if not covered then
                    for _,e in ipairs(s.contacts) do
                        local mobile=e.category=='infantry' or e.category=='vehicle'
                        if mobile and e.type~='JUMPJET' and e.type~='COSMO' then
                            local einfo=K.units[e.type]
                            if not (einfo and einfo.role=='miner') then
                                local d=util.between(e,site)
                                local v=22-d+(site.type=='CAAIRP' and 4 or 0)
                                if e.category=='vehicle' then v=v+6 end
                                if d<17 and (not score or v>score) then
                                    local vx,vy=util.direction(e.x-site.x,e.y-site.y)
                                    guardSite,score={x=site.x+4*vx,y=site.y+4*vy},v
                                    guardArmor=e.category=='vehicle' and einfo and (einfo.vs.arm or 0)>=2
                                end
                            end
                        end
                    end
                end
            end
        end
        if guardSite then
            -- Powered anti-armor cover only when the grid can carry it; a
            -- browned-out base gets the free-power pillbox or nothing.
            if guardArmor and types.powerDefense and have(types.radar)>0 and surplus>=75
                and have(types.powerDefense)<3 then
                plan[types.powerDefense]={120,1550}
            elseif have(fam.baseDefense)<3 then
                plan[fam.baseDefense]={120,550}
            end
        end
    end
    if forward and fam.baseDefense and have(fam.baseDefense) < 3 and cash > 600
        and not recovering then
        -- Coverage check (yr-dune autopsy): the foothold pillboxes were
        -- built, destroyed, and never rebuilt because this branch paid no
        -- attention to what already stood there — and in the inverse case
        -- it kept producing duplicates beside a live one. Build only when
        -- the foothold has no defense in coverage range at all.
        -- Foothold-vs-home comparison: frontline.decide already priced the
        -- risk; a covered position is worth defending only while its score
        -- stays positive. Repeated-fight heat raises the defense priority —
        -- contested ground is exactly where the emplacement pays back.
        if forward.cover < 1.2 and forward.score > 8 then
            -- Armor raids on the foothold want the powered piece when the
            -- grid can carry it; otherwise the pillbox still walls infantry.
            local armorRaid=false
            for _,e in ipairs(s.contacts) do
                local einfo=K.units[e.type]
                if e.category=='vehicle' and einfo and (einfo.vs.arm or 0)>=2
                    and util.between(e,forward)<17 then armorRaid=true break end
            end
            local defendPrio=119+math.min(6,math.floor(forward.heat*2))
            if armorRaid and types.powerDefense and have(types.radar)>0 and surplus>=75
                and have(types.powerDefense)<3 then
                plan[types.powerDefense]={defendPrio,1550}
            else
                plan[fam.baseDefense] = { defendPrio, 500 }
            end
        end
    end
    -- Forward barracks decision (frontline doctrine): spawn reinforcements
    -- locally ONLY where the ground can actually be held. Required evidence:
    -- positive foothold score after risk/production penalties, treasury
    -- margin above the committed-debt burn, and either static cover already
    -- standing or fight heat proving we are winning the local battle. A
    -- bare foothold inside the enemy production shadow gets no barracks —
    -- feeding 500 credits of replaceable production into continuous pressure
    -- is a donation. Platform check (docs/lua.md, LuaWorker api.order):
    -- produce orders are lane-global; there is NO producer-specific produce,
    -- and primary_factory/set_rally requests are emitted only through
    -- main.lua arbitration. The barracks is therefore bought strictly for
    -- lawful local spawn/delivery acceleration and build radius — no fake
    -- per-barracks production orders anywhere in this bot.
    local forwardRax
    if forward and have(types.factory)>0 then
        for _, b in ipairs(s.buildings) do
            if b.type == types.barracks and util.between(b, forward) < 12 then forwardRax=b break end
        end
    end
    -- Treasury gate (ongoing-debt comparison): the 500 is affordable only
    -- when income covers the committed debt inside ~600 frames and cash
    -- still carries a reserve. forward.margin = cash + income*600 - debt,
    -- computed by frontline.decide from the strategy ledger.
    if forward and not forwardRax and have(types.barracks)==1 and cash > 1100
        and forward.margin > 900
        and have(types.factory)>0 and not recovering and not invasion
        and forward.eprod == 0 and (forward.cover >= 1.2 or forward.heat >= 1.5) then
        plan[types.barracks]={117,500}
    end
    -- Local pressure screen: a staffed forward barracks funds a bounded
    -- rifle/GGI detachment whose entire job is the foothold neighborhood.
    -- Composition counters what threatens the post (GGI vs armor/air, rifles
    -- as cheap sponge otherwise); size never exceeds 3, it never pulls cash
    -- the home counter lanes need, and squad.lua assigns the members.
    local frontInf = 0
    if forwardRax then
        local armored = forward.risk >= 1 or forward.eprod > 0
        local want = math.min(3, math.max(2, math.floor(forward.heat) + 1))
        for _, u in ipairs(s.units) do
            if (u.type == types.rifle or types.aaInf and u.type == types.aaInf)
                and util.between(u, forward) < 16 then frontInf = frontInf + 1 end
        end
        local screenType = armored and types.aaInf or types.rifle
        if screenType and frontInf + (s.queued[screenType] or 0) < want and cash > 900
            and not recovering and not invasion then
            plan[screenType] = { 103, 500 }
        end
    end

    -- Exploit the lab. A shell of pillboxes, or prism escorted by grizzlies,
    -- calls for standoff fire *with* an escort, not eight more rifle units.
    -- Buy armor first if the screen collapsed. The first paid tech vehicle
    -- should finish before another speculative expansion/air wing.
    -- Second & third war factory + second barracks when rich: convert surplus
    -- cash ($3500+) into faster production throughput instead of banking $10k+.
    if have(types.factory) == 1 and have(types.tech) > 0 and minerCount >= 5
        and not invasion and not recovering and surplus >= 40 and cash >= 1400 then
        plan[types.factory] = { 121, 1400 }
    elseif have(types.factory) >= 1 and have(types.factory) < 3 and cash >= 3800
        and not recovering and surplus >= 40 then
        plan[types.factory] = { 123, 2500 }
    end
    if have(types.barracks) == 1 and cash >= 3200 and not recovering and surplus >= 20 then
        plan[types.barracks] = { 118, 2000 }
    end

    -- Cash-overflow war machine (faction-agnostic): never die with $4,000-$15,000
    -- unspent in the bank! Scales primary T3/T2 armor, artillery, AA/infantry,
    -- and powered defenses for ANY faction (Allied, Soviet, Yuri).
    if cash >= 3500 and not recovering and have(types.factory) > 0 then
        local richBonus = math.min(12, math.floor((cash - 2500) / 800))
        local primaryT3 = types.techArmor or types.heavyTank
        if have(types.tech) > 0 and primaryT3 and s.offered[primaryT3] then
            if have(primaryT3) < 12 + richBonus then
                plan[primaryT3] = { 122, 1200 }
            end
            if types.artillery and s.offered[types.artillery] and have(types.artillery) < 8 + math.floor(richBonus * 0.6) then
                if not plan[types.artillery] or plan[types.artillery][1] < 121 then
                    plan[types.artillery] = { 121, 1400 }
                end
            end
        elseif have(types.tank) < 12 + richBonus then
            plan[types.tank] = { 122, 900 }
        end
        if types.aaInf and s.offered[types.aaInf] and have(types.barracks) > 0 and have(types.aaInf) < 8 + math.floor(richBonus * 0.5) then
            if not plan[types.aaInf] or plan[types.aaInf][1] < 118 then
                plan[types.aaInf] = { 118, 600 }
            end
        elseif types.rifle and s.offered[types.rifle] and have(types.barracks) > 0 and have(types.rifle) < 8 + math.floor(richBonus * 0.4) then
            if not plan[types.rifle] or plan[types.rifle][1] < 116 then
                plan[types.rifle] = { 116, 400 }
            end
        end
        if have(types.radar) > 0 and s.offered.JUMPJET and have('JUMPJET') < 6 then
            if not plan.JUMPJET or plan.JUMPJET[1] < 117 then
                plan.JUMPJET = { 117, 800 }
            end
        end
        if types.powerDefense and s.offered[types.powerDefense] and have(types.radar) > 0 and have(types.powerDefense) < 4 and cash >= 4500 then
            if surplus >= 100 then
                if not plan[types.powerDefense] or plan[types.powerDefense][1] < 119 then
                    plan[types.powerDefense] = { 119, 2000 }
                end
            elseif not plan[types.power] then
                plan[types.power] = { 119, 900 }
            end
        end
    end

    -- Table-driven numerical combat & multi-lane AA/anti-engineer solver.
    local sv = solver.analyze(s, mem, fam)
    s.solver = sv
    for t, b in pairs(sv.aaBuys) do
        if not plan[t] or plan[t][1] < b[1] then plan[t] = b end
    end
    if sv.snipeOil and fam.baseDefense and cash >= 500 then
        guardSite = sv.snipeOil
        plan[fam.baseDefense] = { 128, 500 }
    end

    for t, b in pairs(agenda.fund) do
        local blocked = false
        -- Hard cap enforcement: strategy must not re-authorize basic tanks when
        -- counterMode or tier-3 transition capped them, nor queue luxury tech
        -- during recovery unless techForced.
        if t == types.tank and (#s.tanks + (s.queued[types.tank] or 0)) >= tankCap then
            blocked = true
        elseif recovering and not techForced then
            local bi = K.bldgs[t]
            if bi and (bi.kind == 'radar' or bi.kind == 'tech' or bi.kind == 'repair' or bi.kind == 'economy' or bi.kind == 'support') then
                blocked = true
            end
        end
        if not blocked and (not plan[t] or plan[t][1] <= b[1]) then plan[t] = b end
    end

    if s.oilEconomy then
        local investment, coreInvestment
        local captureIncome=s.incomeSite or s.safeCapture and s.safeCapture.type=='CAOILD'
        if have(types.tech)>0 then mem.hadTech=true end
        local fieldArmy=0
        if mem.hadTech and have(types.tech)==0 then
            for _,u in ipairs(s.units) do
                local ui=K.units[u.type]
                if ui and not ui.infantry and (ui.role=='brawler' or ui.role=='artillery') then fieldArmy=fieldArmy+1 end
            end
        end
        local rebuildScreen=mem.hadTech and have(types.tech)==0 and fieldArmy<3
        plan[types.miner] = nil
        if have(types.refinery) > 0 then plan[types.refinery] = nil end
        -- Infrastructure unlocks useful force even when the only income is oil.
        -- A destroyed prerequisite must be rebuilt before reserving money
        -- for an unavailable laboratory. Only current offers can lock cash.
        for _, t in ipairs({types.barracks,types.refinery,types.factory,types.radar,types.tech}) do
            if have(t)==0 and s.offered[t] and (t~=types.tech or not rebuildScreen) then
                local cost=K.bldgs[t].cost
                investment=t
                coreInvestment=t
                plan[t]={128,math.min(cost,1700)}
                break
            end
        end
        if investment and surplus < 100 and investment~=types.barracks and s.offered[types.power] then
            plan[types.power] = {129, 700}; investment = types.power
        end
        -- Distant infantry is not an endless demand for replacement dogs.
        if not s.homeThreat or s.homeThreat.rawCount < 2 then plan[types.dog] = nil end
        -- Static siege exploits owned build radii on cramped terrain. Pick
        -- from legal offers using the same range/DPS tables for every faction.
        local bestValue = 0
        for t in pairs(K.bldgs) do
            local bi, st = K.bldgs[t], solver.stats[t]
            if (s.offered[t] or s.queued[t]) and bi and bi.kind == 'defense' and st and (st.dps.arm or 0) >= 100 then
                local value = (bi.range or 4) * (st.dps.arm + (st.dps.bld or 0)) / bi.cost
                if value > bestValue then siegeType,bestValue = t,value end
            end
        end
        -- Finish the technology chain after the first protective emplacement.
        -- A remote campaign goal must not perpetually replace the laboratory
        -- with another static defense while our oil income is being saved.
        if siegeType and mem.enemy and (have(siegeType)==0 or not investment and have(types.tech)>0) then
            local covered = false
            local siegeDistance = math.huge
            local forwardDistance = math.huge
            for _, b in ipairs(s.buildings) do
                local bi = K.bldgs[b.type]
                if b.type==siegeType then siegeDistance=math.min(siegeDistance,util.between(b,mem.enemy)) end
                if bi and bi.kind~='defense' then forwardDistance=math.min(forwardDistance,util.between(b,mem.enemy)) end
                if bi and bi.kind == 'defense' and (bi.range or 0) >= 7
                    and util.between(b, mem.enemy) <= (bi.range or 0)-1 then covered = true; break end
            end
            if not covered then
                crawlTarget = mem.enemy
                local bi = K.bldgs[siegeType]
                if siegeDistance<math.huge and siegeDistance>(bi.range or 7) and have(siegeType)>=2
                    and forwardDistance>=siegeDistance-3 then
                    plan[types.power] = {129, 700}; investment = types.power
                    s.siegeExpand = mem.enemy
                elseif surplus < -(bi.power or 0)+25 then plan[types.power] = {129, 700}; investment = types.power
                else plan[siegeType] = {130, bi.cost*.85}; investment = siegeType end
            end
        end
        if have(types.radar) > 0 then
            for t in pairs(s.offered) do
                local ui, st = K.units[t], solver.stats[t]
                if ui and st and (ui.role == 'aircraft' or K.targetClass({type=t,category='vehicle'}) == 'air')
                    and st.dps.bld > 0 and have(t)+(s.queued[t] or 0) < 8 then
                    plan[t] = {120, math.max(600, ui.cost)}
                end
            end
        end
        -- Once the home emplacements and tech are paid for, fund a mobile
        -- siege wing before extending another chain of static build radii.
        -- Rank only offered flyers by authoritative damage/cost, regardless
        -- of faction or country (including captured production).
        if have(types.radar)>0 and (not siegeType or have(siegeType)>=1) then
            local airType, airValue
            for t in pairs(s.offered) do
                local ui,st=K.units[t],solver.stats[t]
                if ui and st and not ui.pad and K.targetClass({type=t,category=st.lane})=='air'
                    and st.dps.bld>0 and have(t)+(s.queued[t] or 0)<
                        (s.airwing and s.airwing.type==t and math.min(12,math.max(3,s.airwing.needed+1)) or have(types.tech)>0 and 6 or 3) then
                    local v=st.dps.bld/ui.cost
                    if not airValue or v>airValue or v==airValue and t<airType then airType,airValue=t,v end
                end
            end
            if airType then
                if investment and surplus>=100 and (s.queued[investment] or 0)==0
                    and ((mem.wingBought or 0)<6 or have(types.tech)>0 and not coreInvestment) then
                    plan[investment]=nil
                    investment=nil
                    savingFor,savingGoal=nil,0
                end
                plan[airType]={132,K.units[airType].cost}
            end
        end
        -- A fortified multi-front game also needs a ground siege force.
        -- Repeated air replacements must not consume the whole treasury
        -- while completed high-tech production remains unused. Build a
        -- balanced screen and standoff battery from current legal offers.
        if mem.multiFront and have(types.tech)>0 and surplus>=100 and not coreInvestment then
            local artillery,quality
            for t in pairs(s.offered) do
                local ui,st=K.units[t],solver.stats[t]
                if ui and st and ui.role=='artillery' and not ui.infantry
                    and st.dps.bld>0 and (ui.range or 0)>=8 then
                    local q=ui.range*st.dps.bld/ui.cost
                    if not quality or q>quality or q==quality and t<artillery then artillery,quality=t,q end
                end
            end
            local screen=s.offered[types.techArmor] and types.techArmor or types.tank
            if artillery and s.offered[screen] then
                local guns,guards=have(artillery),have(screen)
                local product=guards<4 and (guards<=guns or guns>=4) and screen or guns<4 and artillery
                -- Repeated glass-artillery losses must not consume every
                -- payment before a durable flying group can leave home.
                -- Compare offered weapons by durability/damage per credit;
                -- retain the ground preference when it is more efficient.
                local w=s.airwing
                if product and guards>=2 and w and s.offered[w.type] then
                    local ai,gi=K.units[w.type],K.units[artillery]
                    local ast,gst=solver.stats[w.type],solver.stats[artillery]
                    local need=math.min(12,math.max(2,w.needed or 2))
                    local airHave=have(w.type)+(s.queued[w.type] or 0)
                    local assembling=airHave>=math.min(3,need) and airHave<need
                    local efficient=ast and gst and ai and airHave<math.min(3,need)
                        and ast.hp*ast.dps.bld/(ai.cost*ai.cost)>gst.hp*gst.dps.bld/(gi.cost*gi.cost)
                    if assembling or efficient then
                        product=nil
                        plan[w.type]={134,ai.cost}
                        investment=w.type
                    end
                end
                if product then
                    investment=product
                    plan[product]={134,K.units[product].cost}
                end
            end
        end
        if investment then
            -- Attrition must not turn a missing barracks/refinery/factory
            -- into permanent loss of that lane. A small initial air response
            -- is allowed, then rebuild before buying more replacements.
            if coreInvestment and (mem.wingBought or 0)>=6 then
                plan[investment][1]=math.max(134,plan[investment][1])
            end
            savingFor = investment
            savingGoal = (s.queued[investment] or 0) > 0 and 0 or plan[investment][2]
            -- Oil income cannot fund three concurrent lanes during the first
            -- siege investment. Reserve its remaining cost, then reopen units.
            local reserve = savingGoal
            for _, row in ipairs(s.production) do
                if row.type == investment then
                    reserve = math.max(reserve, (K.bldgs[investment] or K.units[investment]).cost*(1-(row.progress or 0)/100))
                end
            end
            if cash < reserve + 700 then
                for t in pairs(plan) do
                    local ui = K.units[t]
                    if ui and t~=investment and not (ui.role=='agent' and captureIncome)
                        and not (sv.aaBuys[t] and s.homeThreat.air > 0) then plan[t] = nil end
                    local bi=K.bldgs[t]
                    if bi and t~=investment and (s.queued[t] or 0)==0
                        and not (bi.kind=='power' and surplus<0)
                        and not (t==types.baseAA and s.homeThreat.air>0)
                        and not (t==types.baseDefense and have(t)==0 and s.homeThreat.rawCount>=3) then
                        plan[t]=nil
                    end
                end
            end
        end
        -- A laboratory repeatedly rebuilt into a siege consumes all oil
        -- receipts. Establish a fighting screen before starting that tier.
        if rebuildScreen and have(types.factory)>0 then
            plan[types.tech]=nil
            if savingFor==types.tech then savingFor,savingGoal=nil,0 end
            if s.offered[types.tank] then plan[types.tank]={134,K.units[types.tank].cost} end
            if fieldArmy>=2 and types.artillery and s.offered[types.artillery] then
                plan[types.artillery]={135,K.units[types.artillery].cost}
            end
        end
        if s.safeCapture and have(types.engineer)+(s.queued[types.engineer] or 0)<2
            and (captureIncome or not investment or cash>=savingGoal+K.units[types.engineer].cost)
            and s.frame>=(mem.raidCooldown or 0) then plan[types.engineer]={131,500} end
    end

    -- The wing planner also runs while mining. Its demand must reach the
    -- treasury there too: otherwise a rich ore economy can replenish land
    -- units forever without funding its already-selected flying force.
    if not s.oilEconomy and mem.multiFront and s.airwing and incomeReady and not recovering
        and have(types.tech)>0 and have(types.factory)>0 and have(types.barracks)>0
        and have(types.refinery)>0 and have(types.power)>0 and surplus>=0 then
        local w=s.airwing
        local info=K.units[w.type]
        local need=math.min(12,math.max(2,w.needed or 2))
        if info and s.offered[w.type] and have(w.type)+(s.queued[w.type] or 0)<need then
            plan[w.type]={131,info.cost+savingGoal}
        end
    end

    -- Protect the home production district before funding a distant siege.
    -- A lone oil-field pillbox does not cover a second approach. This uses
    -- observed nearby infantry, not the total armies on a revealed map.
    if mem.multiFront and types.baseDefense and have(types.barracks)>0 then
        local n,x,y=s.homeThreat.infantry,s.homeThreat.infantryX,s.homeThreat.infantryY
        if n>=3 and have(types.baseDefense)<math.min(4,1+math.ceil(n/3)) then
            plan[types.baseDefense]={138,K.bldgs[types.baseDefense].cost}
            guardSite={x=x/n,y=y/n}
        end
    end

    -- A failed raid must not lock out the cheap, safe income replacement.
    -- Reserve its full cost before optional infrastructure/army purchases.
    local incomeEngineer = s.incomeSite and have(fam.engineer)==0
        and (s.queued[fam.engineer] or 0)==0 and have(types.barracks)>0
    if incomeEngineer then
        local cost=K.units[fam.engineer].cost
        plan[fam.engineer]={139,cost}
        savingFor,savingGoal=fam.engineer,cost
    end

    -- Protect the construction district, not the global count of defenses.
    -- Engineers are excluded from military threat strength, but still need
    -- a ranged picket before they reach the power plant or yard entrance.
    if s.yard and have(types.barracks)>0 then
        local ht=s.homeThreat
        local intruders,infantry,tx,ty=ht.intruders,ht.infantry,ht.infantryX,ht.infantryY
        if intruders>0 or infantry>=2 then mem.homeRaidUntil=s.frame+1800 end
        if s.frame<(mem.homeRaidUntil or 0) then
            local rifles=0
            for _,u in ipairs(s.units) do
                if u.type==types.rifle and util.between(u,s.yard)<=14 then rifles=rifles+1 end
            end
            local want=math.min(8,math.max(2,math.ceil(infantry/2)))
            if rifles+(s.queued[types.rifle] or 0)<want and s.offered[types.rifle] then
                plan[types.rifle]={145,K.units[types.rifle].cost}
            end
            local defense=types.baseDefense
            local bi=K.bldgs[defense]
            local cover=0
            for _,b in ipairs(s.buildings) do
                local info=K.bldgs[b.type]
                if info and info.kind=='defense' and (info.vs.inf or 0)>0
                    -- Foundation origins are not point targets: the yard
                    -- spans four cells. A turret covering its perimeter need
                    -- not reach the yard's far foundation corner itself.
                    and util.between(b,s.yard)<=(info.range or 5)+3 then cover=cover+1 end
            end
            local need=math.min(3,math.max(1,math.ceil(infantry/5)))
            if cover<need and have(defense)<6 and s.offered[defense] then
                if surplus+(bi.power or 0)<0 then plan[types.power]={147,K.bldgs[types.power].cost}
                else plan[defense]={146,bi.cost} end
                local gx,gy=dx,dy
                if infantry>0 then gx,gy=util.direction(tx/infantry-s.yard.x,ty/infantry-s.yard.y) end
                guardSite={x=s.yard.x+gx*3,y=s.yard.y+gy*3}
            end
        end
    end

    if s.yard and surplus<0 and s.offered[types.power] then
        local cost=K.bldgs[types.power].cost
        plan[types.power]={148,cost}
        savingFor,savingGoal=types.power,cost
    end

    -- Recovery is driven by legal offers, including captured production.
    -- Losing construction must not leave building savings locking live lanes.
    if not s.yard then
        savingFor,savingGoal=nil,0
        if not s.mcv then
            for t in pairs(s.offered) do
                local ui=K.units[t]
                if ui and ui.role=='mcv' and have(t)+(s.queued[t] or 0)==0 then
                    plan[t]={149,ui.cost}
                    -- Buy an affordable replacement first, but an unaffordable
                    -- MCV must not freeze the last surviving combat lanes.
                    savingFor,savingGoal=t,cash>=ui.cost and ui.cost or 0
                    break
                end
            end
        end
        for t in pairs(plan) do if K.bldgs[t] then plan[t]=nil end end
    elseif have(types.factory)>0 and have(types.depot)==0 and s.offered[types.depot]
        and cash>=3000 and (s.homeThreat.rawCount>0 or s.homeThreat.air>0) then
        plan[types.depot]={135,K.bldgs[types.depot].cost}
    end
    if not s.yard and cash>=500 then
        for t in pairs(s.offered) do
            local ui=K.units[t]
            if ui and (ui.role=='brawler' or ui.role=='artillery' or ui.role=='aa' or ui.role=='aircraft') then
                local mix=s.threatMix
                local vs=ui.vs or {}
                local fit=((vs.inf or 0)*math.min(8,mix.inf)+(vs.arm or 0)*math.min(8,mix.arm)
                    +(vs.air or 0)*math.min(8,mix.air)+(vs.bld or 0)*2)
                    /math.max(2,math.min(8,mix.inf)+math.min(8,mix.arm)+math.min(8,mix.air)+2)
                local p=121+math.min(12,fit*3)-have(t)*.35
                if not plan[t] or plan[t][1]<p then plan[t]={p,ui.cost+savingGoal} end
            end
        end
    end

    savingFor, savingGoal = require('lib.contested').opening(s, mem, types, plan, savingFor, savingGoal, surplus)
    local bankFor
    if mem.contested and s.frame >= 6500 and s.homeThreat.military < 2 then
        local weakIncome = s.noMiningIncome and have('CAOILD') <= 1
        local ore = next(mem.oreBins) and not s.oilSurveyed
        if s.incomeSite and have('CAOILD') < 2 and have(fam.engineer) == 0 then
            bankFor = have(types.barracks) == 0 and types.barracks or fam.engineer
        elseif weakIncome and ore and have(types.refinery) == 0 then
            bankFor = types.refinery
        elseif weakIncome and ore and have(types.miner) == 0 and not fam.mobileRefinery then
            bankFor = have(types.factory) == 0 and types.factory or types.miner
        elseif weakIncome and have(types.factory) == 0 then
            bankFor = types.factory
        elseif not recovering and have(types.factory) > 0 and s.frame >= 12000 then
            local gun = types.artillery
            local guards = have(types.tank) + have(types.techArmor)
            if s.offered[gun] and have(gun) + (s.queued[gun] or 0) < math.min(5, 2 + guards) then
                bankFor = gun
            elseif mem.faction == K.factions.yuri and s.offered[types.heavyTank] and guards < 3 then
                bankFor = types.heavyTank
            elseif guards < 5 and s.offered[types.tank] then
                bankFor = types.tank
            elseif s.campaign and have(types.radar) == 0 and s.offered[types.radar] then
                bankFor = types.radar
            elseif s.campaign and gun ~= 'V3' and have(types.tech) == 0 and s.offered[types.tech] then
                bankFor = types.tech
            end
        end
        if bankFor and (s.offered[bankFor] or (s.queued[bankFor] or 0) > 0) then
            if K.bldgs[bankFor] and surplus + (K.bldgs[bankFor].power or 0) < 0
                and s.offered[types.power] then bankFor = types.power end
            local cost = (K.bldgs[bankFor] or K.units[bankFor]).cost
            local queued = (s.queued[bankFor] or 0) > 0
            savingFor, savingGoal = bankFor, queued and 0 or cost
            plan[bankFor] = {151, cost}
            agenda.protect[bankFor] = true
            if weakIncome or s.oilEconomy then
                for t in pairs(plan) do
                    if t ~= bankFor and not (s.homeThreat.air > 0
                        and (t == types.flak or t == types.aaInf or t == types.baseAA)) then
                        plan[t] = nil
                    end
                end
            end
        else
            bankFor = nil
        end
    end

    -- ---- Score the opening candidates (deploy/place/produce) per lane
    local proposal, score
    local laneBest = {} -- laneKey -> { action, priority, funds, cost }
    local function bid(a, p, funds)
        local tier=0
        if agenda.mission and agenda.ready then
            tier=a.kind~='produce' and 3 or p>=130 and 2 or agenda.fund[a.type] and 1 or 0
        end
        if not score or p > score then proposal, score = a, p end
        local lk = (a.kind == "deploy") and "deploy" or ("lane:" .. (a.category or a.kind))
        local cur = laneBest[lk]
        if not cur or tier > cur.tier or tier==cur.tier and p > cur.priority then
            local cost = a.kind == "produce" and ((K.units[a.type] or K.bldgs[a.type] or {}).cost or 600) or 0
            laneBest[lk] = { action = a, priority = p, funds = funds or 0, cost = cost, tier=tier }
        end
    end
    local infantryReserve = bootstrap and have(types.refinery) > 0 and 1120 or 0
    local commitReserve = 0
    for _,pp in ipairs(s.production) do
        if pp.category=='building' and pp.progress and pp.progress<100 then
            local bi=K.bldgs[pp.type]
            commitReserve=math.max(commitReserve,(bi and bi.cost or 1000)*(100-pp.progress)/100+200)
        end
    end
    if not s.yard then commitReserve=0 end
    -- Placement candidates share a threat axis. Computing it separately for
    -- all 128 legal cells multiplied the full-map scan by the placement cap.
    local threatX, threatY, threatN = 0, 0, 0
    local placementBest={}
    for _, e in ipairs(s.contacts) do
        if e.category~='building' then threatX,threatY,threatN=threatX+e.x,threatY+e.y,threatN+1 end
    end
    local placementContext={home=home,types=types,fam=fam,dx=dx,dy=dy,
        agenda={shroud=agenda.shroud},guardSite=guardSite,forward=forward,crawlTarget=crawlTarget,
        siegeExpand=s.siegeExpand,
        siegeType=siegeType,airAsset=airAsset,emplacement=emplacement,
        threatX=threatX,threatY=threatY,threatN=threatN}
    mem.placementContext=placementContext
    for _, a in ipairs(s.opening) do
        if a.kind == "deploy" and s.mcv and a.unit == s.mcv.id and not s.deployBlocked then
            bid(a, 150)
        elseif a.kind == "place" then
            local p=placementScore(s,mem,a,placementContext)
            local lane=a.category or a.kind
            local best=placementBest[lane]
            if not best or p>best.score then placementBest[lane]={action=a,score=p} end
        elseif a.kind == "produce" and s.frame - mem.openingOrder >= 12 then
            local p = plan[a.type]
            -- Score off-template combat products (country uniques, captured
            -- factories) against the visible composition. Core rebuilding,
            -- income recovery and urgent AA remain higher bids. Do not buy
            -- agents or transports on a generic damage estimate.
            if not p and not bankFor and mem.firstWave and not recovering and cash>=1300 then
                local ui=K.units[a.type]
                if ui and (ui.role=='brawler' or ui.role=='artillery' or ui.role=='aa' or ui.role=='aircraft') and have(a.type)<2 then
                    local mix=s.threatMix
                    local n=mix.inf+mix.arm+mix.air+math.min(mix.bld,2)
                    if n>=2 then
                        local vs=ui.vs
                        local fit=((vs.inf or 0)*mix.inf+(vs.arm or 0)*mix.arm+(vs.air or 0)*mix.air+(vs.bld or 0)*math.min(mix.bld,2))/n
                        if fit>=1.3 then p={98+fit*5-math.min(3,ui.cost/700),ui.cost+300} end
                    end
                end
            end
            local richQueue = cash >= 3000 and (a.category == "vehicle" or a.category == "infantry")
            local cap = richQueue and 4 or (a.category == "vehicle" and 2 or 1)
            if a.type==fam.engineer and (s.availableSites or 0)>0 and have(fam.engineer)==0 and cash>=900 then cap=2 end
            local queued = s.queued[a.type] or 0
            local uiQ = K.units[a.type]
            local canStack = a.type == types.tank
                or (richQueue and uiQ and (uiQ.role == "brawler" or uiQ.role == "artillery" or uiQ.role == "aa") and queued < 3)
            if mem.contested and s.frame < 4200 and a.category == "infantry" then
                local oilEngineer = a.type == fam.engineer and p and p[1] >= 150
                cap = oilEngineer and 2 or 1
                canStack = oilEngineer and queued < 2
            end
            local funds = p and p[2] + (a.type == types.dog and infantryReserve or 0)
            if p and a.type == types.tank and #s.tanks >= 2 then funds = funds + cannonBudget end
            -- Committed-construction reserve: a building under construction
            -- drains ~1.4-2.6 c/frame. Units must not drag cash so low that
            -- the building starves — but the original formula (full REMAINING
            -- cost + 200) made construction a total unit-production ban,
            -- and since construction is nearly continuous, the army never
            -- existed (b73: zero GGI mass for 9000 frames while the cannon
            -- chain built alone). Correct sizing: the reserve only needs to
            -- cover the drain long enough for income to refill it — the
            -- treasury-serialization doctrine in main.lua already throttles
            -- ACTIVE unit rows. Cheap infantry/aircraft get a modest floor;
            -- only vehicles (the expensive lane) keep the strict reserve.
            if p and a.category ~= "building" and commitReserve > 0 then
                local uinfo = K.units[a.type]
                if not (uinfo and uinfo.role == "miner") then
                    if a.category == "vehicle" then
                        if funds < commitReserve then funds = commitReserve end
                    else
                        -- infantry/aircraft are the cheap counter lanes:
                        -- 400-1200 cost units must flow DURING construction
                        -- or the decisive-window army can never exist.
                        if funds < 600 then funds = 600 end
                    end
                end
            end
            -- Phase savings: unit production must not eat into the building
            -- savings goal. Units may only spend cash ABOVE the savings goal;
            -- otherwise cheap units keep the treasury at their own reserve
            -- floor forever and expensive tech never starts (smoke m1/m2).
            -- Miners are exempt: they ARE the income that funds the savings.
            if p and savingGoal > 0 and a.type ~= savingFor then
                local uinfo = K.units[a.type]
                -- Emergency-tier production (reactive dogs at prio >= 108
                -- when infantry is inside the perimeter) bypasses savings
                -- just like miners do: a savings goal is meaningless if the
                -- base falls while reaching it.
                -- Emergency tier is >= 110 (reactive dogs/infantry with a
                -- live perimeter breach). 108-tier production (reactive
                -- screens, preemptive AA) is IMPORTANT but not worth
                -- delaying defense tech over — b25: 41 E1s trickled out
                -- during the radar savings window and the radar never
                -- started. Rifles and dogs at non-emergency priority never
                -- bypass.
                -- Miners, T3/armor-rush units (prio >= 119), and true emergency orders
                -- may bypass non-bootstrap savings; routine Tier-1 units (103-116) wait
                -- ~10s so Radar / Refinery-2 / Battle Lab actually start.
                local exempt = uinfo and (uinfo.role == "miner" or p[1] >= 119)
                    or airAsset and a.type==types.baseAA or (armorRush or droneAlert) and a.type==types.baseDefense
                    or multiEnemy and (a.type == types.baseDefense or a.type == types.powerDefense)
                if not exempt then funds = math.max(funds,savingGoal + 250) end
            end
            if p and agenda.fund[a.type]==p then
                -- Strategy-funded items still obey active building savings unless emergency/T3.
                if savingGoal > 0 and a.type ~= savingFor and p[1] < 119 then
                    funds = math.max(p[2], savingGoal + 250)
                else
                    funds = p[2]
                end
            elseif p and agenda.ready and p[1]<110 and agenda.free<((K.units[a.type] or K.bldgs[a.type] or {}).cost or 800) then funds=math.huge end
            if p and cash >= funds and (s.lanes[a.category] or 0) < (a.type == bankFor and 1 or cap)
                and (canStack or queued == 0) then
                bid(a, p[1], funds)
            end
        end
    end

    for _,best in pairs(placementBest) do
        local p=best.score
        bid(best.action,210+9*p/(100+math.abs(p)))
    end

    -- Multi-lane budget-checked submission: select the top bid per lane in
    -- priority order while respecting the unified cash & savingGoal budget.
    local laneList = {}
    for _, item in pairs(laneBest) do laneList[#laneList + 1] = item end
    table.sort(laneList, function(a,b) return a.tier>b.tier or a.tier==b.tier and a.priority>b.priority end)
    local builds = {}
    local availCash = cash
    if s.oilEconomy or incomeEngineer then
        -- Credits on screen include money already committed to queued rows.
        -- Oil income cannot refinance a fresh queue every sixteen frames.
        for _, row in ipairs(s.production) do
            local info=K.units[row.type] or K.bldgs[row.type]
            if info then
                local remaining=(row.state=='ready' and 0 or 1-(row.progress or 0)/100)+(row.queued or 0)
                availCash=availCash-info.cost*remaining
            end
        end
    end
    for _, item in ipairs(laneList) do
        if item.action.kind ~= "produce" then
            builds[#builds + 1] = item
        elseif availCash >= math.max(item.funds,(s.oilEconomy or incomeEngineer) and item.cost or 0) then
            builds[#builds + 1] = item
            availCash = availCash - item.cost * ((s.oilEconomy or incomeEngineer) and 1 or 0.5)
        end
    end
    if s.oilEconomy or incomeEngineer or agenda.mission and agenda.ready then
        -- The single-pick fallback must not bypass the shared queue ledger.
        proposal=builds[1] and builds[1].action or nil
        score=builds[1] and builds[1].priority or 0
    end

    -- Commitment = permission to assault. Piecemeal feeding is the number
    -- one way to lose RTS: one or two tanks walking into a defended base die
    -- for nothing. The old fallback (1 tank after frame 5800) did exactly
    -- that. Now: commit only at real mass; defenders still fight near home
    -- via squad stances, so patience is not passivity.
    -- Window detection (human meta): enemy non-combat investment is our
    -- strength differential. Radar/tech/eco buildings in view mean their
    -- army is 1000-2500 credits thinner than ours — commit with less mass.
    local committed=agenda.attack
    local staging = {
        x = home.x + dx * math.min(12, util.between(home, s.rally) * 0.65),
        y = home.y + dy * math.min(12, util.between(home, s.rally) * 0.65),
    }
    if mem.contested and s.homeThreat.military >= 1 and not committed then staging=home end
    if agenda.mission=='withdraw' then staging=home end
    return {
        goal = goal, stage = staging, cannon = cannon, committed = committed,
        owner = s.campaign and s.campaign.owner,
        build = proposal, priority = score or 0, builds = builds, emplacement = emplacement,
        airCoverNeeded = airThreat>0, agenda=agenda,
        savingGoal = savingGoal, savingFor = savingFor,
        bankFor = bankFor,
        front = forwardRax and forward or nil,
    }
end

return macro
