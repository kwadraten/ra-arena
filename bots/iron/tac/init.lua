-- tac.init: per-unit tactical intents.
--
-- Each combat unit produces at most one scored candidate order per step.
-- The score reflects urgency and quality; the arbiter compares across all
-- units and the macro plan. Role behavior is data-driven off lib.knowledge,
-- with special modules for agents (engineers) and medics (repair IFVs).

local util = require("lib.util")
local K = require("lib.knowledge")
local sq = require("lib.squad")
local ops = require("lib.ops")
local solver = require("lib.solver")
local lift = require('tac.engineer_lift')

local tac = {}

-- ---------------------------------------------------------------- repair IFV
local function repairAI(u, s, plan, orders, h, fam)
    -- linger behind the army centroid
    local rally = s.center or plan.stage
    local dx, dy = util.direction(plan.goal.x - rally.x, plan.goal.y - rally.y)
    local gx, gy = rally.x - dx * 3, rally.y - dy * 3
    local threat = 1000
    for _, e in ipairs(s.contacts) do
        local info = K.units[e.type]
        local eco = info and info.role == "miner"
        if not eco and (e.category ~= "building" or (K.bldgs[e.type] or {}).kind == "defense") then
            threat = math.min(threat, util.between(u, e))
        end
    end
    local patient = h.target and s.own[h.target]
    if patient and (patient.health or 100) < 95 and util.between(u, patient) <= 10 and threat >= 4
        and s.frame - h.sent < 110 then
        return -- keep channeling the current repair
    end
    local order, rank
    for _, a in ipairs(orders) do
        local p
        if a.kind == "repair_vehicle" then
            local target = s.own[a.target]
            if target then
                local d=util.between(u,target)
                if (target.health or 100) <= 85 and d<=14 and threat>=4 then
                    p=98+K.patientScore(target,d)*0.3
                    if h.target == a.target and s.frame - h.sent < 105 then p = nil end
                end
            end
        elseif a.kind == "move" and s.frame - h.sent >= 34 then
            p = 48 + (util.dist(u.x, u.y, gx, gy) - util.dist(a.x, a.y, gx, gy)) * 6
            if h.dst and h.dst.x == a.x and h.dst.y == a.y then p = p - 24 end
            if h.target and s.own[h.target] and s.frame - h.sent < 90 and threat >= 4 then p = nil end
        end
        if p and p > 54 and (not rank or p > rank) then order, rank = a, p end
    end
    return order, rank
end

-- ------------------------------------------------------------ role helpers

-- Where should this unit want to be? Role-dependent goal point.
local function roleGoal(u, s, plan, h, view, fam, sqInfo)
    local info = K.units[u.type] or {}
    local role = info.role or "brawler"
    if sqInfo and sqInfo.stance=='defense' then
        local x,y=sq.squadGoal(sqInfo.squad,s,s.mem,plan)
        return x,y,role
    end
    if role == "aircraft" then return plan.goal.x,plan.goal.y,role end
    if u.type==fam.rifle and s.airCover then return s.airCover.x,s.airCover.y,role end
    if info.infantry and u.type==fam.rifle and not plan.committed and util.between(s.mem.home,s.rally)>=28 then
        for _,eng in ipairs(s.units) do
            if eng.type==fam.engineer and util.between(u,eng)<10 and util.between(eng,s.mem.home)<20 then
                local dx,dy=util.direction(plan.goal.x-eng.x,plan.goal.y-eng.y)
                return eng.x+dx*3,eng.y+dy*3,role
            end
        end
    end
    local target = plan.committed and plan.goal or plan.stage
    -- squad override: reserves stay at staging regardless of commitment
    if sqInfo and sqInfo.stance == "reserve" then
        target = plan.stage
    end
    if sqInfo and sqInfo.stance == "harass" then
        local squad = sqInfo.squad or { stance = "harass", ids = {} }
        local gx, gy = sq.squadGoal(squad, s, s.mem, plan)
        return gx, gy, role
    end

    local gx, gy = target.x, target.y
    if role == "flanker" then
        -- Only objectives.scouts assigns reconnaissance. Unassigned flankers
        -- screen the column or hold the stage; no independent patrol fallback.
        if s.center then
            local vx, vy = util.direction(plan.goal.x - s.center.x, plan.goal.y - s.center.y)
            local lead, forward = nil, -math.huge
            for _, t in ipairs(s.tanks) do
                local projection = t.x * vx + t.y * vy
                if projection > forward then lead, forward = t, projection end
            end
            if lead then
                gx, gy = lead.x + vx * 5 - vy * 3 * h.side, lead.y + vy * 5 + vx * 3 * h.side
                if view.closest and view.range < 7 then
                    local cx, cy = util.direction(view.closest.x - u.x, view.closest.y - u.y)
                    gx, gy = u.x + cx * 2 - cy * 5 * h.side, u.y + cy * 2 + cx * 5 * h.side
                end
            end
        end
    elseif role == "brawler" and info.infantry then
        -- Infantry screen formation (user doctrine: combined arms). Rifles
        -- belong IN FRONT of the tank mass along the threat/goal axis —
        -- close enough that enemy targeting spreads onto them, far enough
        -- that they don't block tank pathing. The screen is the difference
        -- between tanks shooting continuously and tanks absorbing alpha
        -- strikes; against anti-armor specialists (UltraAP 2% vs infantry)
        -- the screen IS the counter.
        if s.center then
            local vx, vy = util.direction(plan.goal.x - s.center.x, plan.goal.y - s.center.y)
            -- lead tank anchor, same as dogs, but tighter: 3 ahead not 5
            local lead, forward = nil, -math.huge
            for _, t in ipairs(s.tanks) do
                local projection = t.x * vx + t.y * vy
                if projection > forward then lead, forward = t, projection end
            end
            if lead then
                gx, gy = lead.x + vx * 3 - vy * 2 * h.side, lead.y + vy * 3 + vx * 2 * h.side
            else
                gx, gy = s.center.x + vx * 4, s.center.y + vy * 4
            end
        end
    elseif role == "brawler" then
        local dx, dy = util.direction(target.x - u.x, target.y - u.y)
        if plan.committed and s.center and not view.escape and view.range > 7 then
            local ahead = (u.x - s.center.x) * dx + (u.y - s.center.y) * dy
            if ahead > 7 and view.tanks == 0 then
                -- don't outrun the squad
                gx, gy = s.center.x + dx * 4, s.center.y + dy * 4
            elseif view.closest then
                gx, gy = view.closest.x - dy * 2 * h.side, view.closest.y + dx * 2 * h.side
            end
        end
    elseif role == "aa" or role == "medic" then
        local rally = s.center or plan.stage
        local dx, dy = util.direction(plan.goal.x - rally.x, plan.goal.y - rally.y)
        gx, gy = rally.x - dx * 3, rally.y - dy * 3
    elseif role == "artillery" then
        -- Follow behind the front-line armor mass when advancing, but never
        -- deadlock at home: if committed on assault and already near/behind
        -- the front line, push toward plan.goal at standoff range.
        local rally = s.center or plan.stage
        local dx, dy = util.direction(plan.goal.x - rally.x, plan.goal.y - rally.y)
        if plan.committed and sqInfo and sqInfo.stance == "assault" then
            local dGoal = util.between(u, plan.goal)
            local cGoal = util.between(rally, plan.goal)
            if dGoal <= cGoal + 4 then
                -- Already at or ahead of the armor line: hold 3 cells behind it
                gx, gy = rally.x - dx * 3, rally.y - dy * 3
            else
                -- Behind the armor line: push directly toward the enemy goal
                gx, gy = plan.goal.x - dx * 5, plan.goal.y - dy * 5
            end
        else
            gx, gy = rally.x - dx * 2, rally.y - dy * 2
        end
    end
    return gx, gy, role
end

-- ------------------------------------------------------------ unit intent
local function patrol(u,s,h,orders,age)
    local info=K.units[u.type]
    local class=u.type=='FV' and 'arm' or u.type=='JUMPJET' and 'air' or 'inf'
    local bite = u.type == 'ADOG' or u.type == 'DOG'
    local hazards={}
    -- Only foes with a matching weapon threaten this patrol. A reachable
    -- rifle is dog prey; a pillbox covering that rifle is still a hazard.
    for _,e in ipairs(s.contacts) do
        local ei=K.units[e.type] or K.bldgs[e.type]
        local d=util.between(u,e)
        if d<22 and ei and ei.vs and (ei.vs[class] or 0)>0 then
            local prey=bite and K.targetClass(e)=='inf' and ei.crushable and d<=5
            local radius=(ei.range or 4)+2
            if not prey and (bite or K.effect(info,e)==0 or e.category=='building' or (u.health or 100)<55 or class=='air' and (ei.vs.air or 0)>=2) then
                hazards[#hazards+1]={x=e.x,y=e.y,r=radius}
            end
        end
    end
    local function risk(p)
        local n=0
        for _,e in ipairs(hazards) do n=n+math.max(0,e.r-util.between(e,p)) end
        return n
    end
    local here=risk(u)
    local unsafePath=h.dst and risk(h.dst)>0
    local attack,shot,move,rank
    for _,a in ipairs(orders) do
        if a.kind=='attack' then
            local e=s.enemy[a.target]
            if e and K.effect(info,e)>0 then
                local d=util.between(u,e)
                if d <= (bite and 8 or info.range+1) and (here==0 or d<=info.range) and
                    (not bite or risk(e)==0) then
                    local v=110-d+(K.engineers[e.type] and 18 or 0)+(100-(e.health or 100))*.12
                    if not shot or v>shot then attack,shot=a,v end
                end
            end
        elseif a.kind=='move' then
            local there=risk(a)
            local gain=util.between(u,h.scoutGoal)-util.between(a,h.scoutGoal)
            local recent=h.visits[util.cell(a.x,a.y)]
            if here>0 and there<here-.3 then
                local v=135+math.min(20,(here-there)*3)+math.min(6,gain)*.15
                if not rank or v>rank then move,rank=a,v end
            elseif here==0 and there==0 and (gain>.25 or unsafePath) then
                local drec = s.mem.deaths and s.mem.deaths[util.cell(math.floor(a.x / 8), math.floor(a.y / 8))]
                local deathPen = (drec and s.frame - drec.at < 3600) and (6 * drec.count) or 0
                local v=74+math.min(12,gain)-(recent and s.frame-recent<180 and 7 or 0)-deathPen
                if not rank or v>rank then move,rank=a,v end
            end
        end
    end
    if attack and (not rank or shot>rank) then
        -- Bite persistence: a dog's kill completes in frames, but the
        -- attack order expires in the sim and re-issuing against the same
        -- target is what actually finishes the bite. Treating the repeat
        -- like tank fire discipline (withhold for 110 frames) let picketed
        -- engineers walk out of the bite radius alive.
        if h.target~=attack.target or age>(bite and 26 or 110) then return attack,shot end
    elseif move and (not h.dst or util.between(u,h.dst)<2 or s.frame-h.moved>56 or age>160 or risk(h.dst)>risk(move)+.3) then
        return move,rank
    end
end

-- ------------------------------------------------ hull-lock firing windows
--
-- Retail verification (ini/rulesmd.ini): the German tank destroyer [TNKD]
-- mounts SABOT (Damage=150, ROF=70, Range=5, Warhead=UltraAP) with
-- Turret=no, Speed=5, ROT=5, Crusher=yes. UltraAP Verses are 2% vs all
-- infantry armor and 2% vs wood/steel/concrete — it CANNOT meaningfully
-- hurt rifles, dogs or static defenses — but 100% vs light/heavy armor,
-- which is why two shells kill a 300 hp grizzly while a grizzly needs
-- seven 65-damage shells back (400 hp). Turret=no is the exploitable
-- fact: a tank destroyer cannot fire while moving, and once it stops it
-- must rotate the whole hull (ROT 5 = slow) toward any attacker outside
-- its facing. Every motion frame is therefore a firing window.
--
-- The window prediction below is strictly observational: contacts carry
-- positions only while visible, and per-step aliases die with the
-- contact. We track each alias's current-vs-previous position across
-- steps; displacement within the last observation marks the unit moving
-- (firing window OPEN), no displacement means stationary/turning (able
-- to fire — hull LOCKED). Nothing is assumed about enemies we cannot
-- currently see, and a lost alias is forgotten rather than predicted.
--
-- Doctrine produced from those facts (replacing the unconditional
-- armorSpec flee rule that ran from every TNKD):
--  * never charge or stand-trade with a locked hull unsupported — 1v1
--    it out-trades us three times over;
--  * a MOVING hull is a zero-threat target: punish the window — engage
--    it directly, or close on it laterally (off its crush line, since
--    Crusher=yes) when outside our envelope;
--  * a locked hull is contained at seesaw range: close enough that its
--    advance re-opens the window, far enough that we don't eat sabot;
--  * while hull pressure exists, shells that can't safely go to the
--    hull go to its local screen instead — escort infantry, dogs and
--    statics — because the UltraAP answer to infantry/statics is 2%:
--    stripping the screen is what the tank can do that the hull cannot.

-- Enemy types with Turret=no in retail rules (hull-locked main gun).
-- TTNK is deliberately absent: the tesla tank has Turret=yes and turns
-- independently of movement, so the old armor-spec rules still apply.
local TURRETLESS = { TNKD = true, HOWI = true, HWTZ = true }

-- Cross-step motion memory keyed by enemy alias. Module-local: mem/state
-- belong to lib.state's owners, and the data is only meaningful inside
-- tactical combat evaluation. Entries die with their alias or when the
-- contact leaves vision for a long stretch (never predict the unseen).
local hullTrack = {}

local function hullMotionScan(s)
    local seen = {}
    for _, e in ipairs(s.contacts) do
        if e.category == "vehicle" and TURRETLESS[e.type] then
            local tr = hullTrack[e.id]
            if not tr then
                tr = { x = e.x, y = e.y, px = e.x, py = e.y, frame = -1000 }
                hullTrack[e.id] = tr
            end
            if tr.frame ~= s.frame then
                if e.x ~= tr.x or e.y ~= tr.y then
                    tr.px, tr.py = tr.x, tr.y
                    tr.x, tr.y = e.x, e.y
                    tr.movedAt = s.frame
                end
                tr.frame = s.frame
            end
            seen[e.id] = true
        end
    end
    -- Forget aliases that left vision. Fog kills prediction by design:
    -- where the hull went and whether it still moves is unknown.
    for id, tr in pairs(hullTrack) do
        if not seen[id] and s.frame - tr.frame > 60 then hullTrack[id] = nil end
    end
end

-- Per-unit picture of hull-locked enemies near this unit. Moving hulls
-- are window-open prey; locked hulls within their weapon envelope are
-- the death zone everything else orbits.
local function hullPicture(u, s)
    hullMotionScan(s)
    local movingHull, lockedHull, hullThreats, lockedNear = {}, {}, 0, 0
    for _, e in ipairs(s.contacts) do
        if e.category == "vehicle" and TURRETLESS[e.type] then
            local d = util.between(u, e)
            if d <= 18 then
                local tr = hullTrack[e.id]
                local moving = tr and tr.movedAt and s.frame - tr.movedAt <= 30
                local row = { e = e, d = d, moving = moving }
                if moving then
                    row.fwx = e.x - tr.px
                    row.fwy = e.y - tr.py
                    if row.fwx * row.fwx + row.fwy * row.fwy < 0.25 then
                        row.fwx, row.fwy = 0, 0 -- displacement noise; treat as bearing unknown
                    else
                        row.fwx, row.fwy = util.direction(row.fwx, row.fwy)
                    end
                    movingHull[#movingHull + 1] = row
                else
                    lockedHull[#lockedHull + 1] = row
                    -- only LOCKED hulls are threats: a hull in motion cannot
                    -- fire, so it never figures into the support math.
                    if d <= 8 then lockedNear = lockedNear + 1 end
                end
                if d <= 8 then hullThreats = hullThreats + 1 end
            end
        end
    end
    return {
        moving = movingHull, locked = lockedHull,
        threats = hullThreats, lockedNear = lockedNear,
        pressure = hullThreats > 0,
    }
end

function tac.repositionStalled(u,s)
    local h=s.mem.units[u.id]
    local progress=h.attackProgress
    if not progress or s.frame-progress.since<1400 or s.frame-h.hit<160 then return end
    local target=s.enemy[progress.target]
    local info=K.units[u.type]
    if not target or not info or info.pad or K.targetClass(u)=='air' then return end
    local range=info.range or 4
    local distance=util.between(u,target)
    local best,rank
    for _,a in ipairs(s.orders[u.id] or {}) do
        local e=a.kind=='attack' and s.enemy[a.target]
        local score
        if e and e.id~=target.id and K.effect(info,e)>0 and util.between(u,e)<=range then
            score=30+K.effect(info,e)
        elseif a.kind=='move' or a.kind=='attack_move' then
            local d=util.between(a,target)
            local cell=util.cell(a.x,a.y)
            local recent=(h.visits[cell] or -10000)>s.frame-2800
            local failed=h.failedMoves and (h.failedMoves[cell] or 0)>s.frame
            if not recent and not failed and util.between(a,u)>=3 and d<=math.max(range+1,distance+3) then
                -- Prefer a step toward gun range with a different firing angle.
                score=10-math.abs(d-range)*.8+util.between(a,u)*.2
            end
        end
        if score and (not rank or score>rank) then best,rank=a,score end
    end
    if best then return best,119 end
end

-- Strip static defenses from outside their firing envelope before the rest
-- of the column commits. Keep the normal micro when mobile guns can reach us.
function tac.siegeIntent(u,s,plan)
    local ui=K.units[u.type]
    if not ui or ui.role~='artillery' or ui.infantry or (ui.vs.bld or 0)<2
        or not plan.goal or (u.health or 100)<55 or s.homeThreat.military>=2 then return end
    local range=ui.range or 0
    if range<8 then return end
    local h=s.mem.units[u.id]
    local defenders={}
    for _,e in ipairs(util.nearby(s,u.x,u.y,range+9)) do
        local ei=K.units[e.type] or K.bldgs[e.type]
        if ei and ei.vs and (ei.vs.arm or 0)>0 then
            if util.between(u,e)<=(ei.range or 4)+1.5 then return end
            defenders[#defenders+1]=e
        end
    end
    local best,rank
    for _,a in ipairs(s.orders[u.id] or {}) do
        local e=a.kind=='attack' and s.enemy[a.target]
        if e and e.category=='building' and (not plan.owner or plan.owner==e.owner) then
            local bi=K.bldgs[e.type] or {}
            local d=util.between(u,e)
            local safe=d<=range-0.5
            if safe then
                local value=(bi.kind=='defense' and 44 or 0)+(K.killValue[e.type] or 8)
                    -(e.health or 100)*.12-d
                if not rank or value>rank then best,rank=a,value end
            end
        end
    end
    if best then
        if h.target==best.target and s.frame-h.sent<380 then return nil,nil,true end
        return best,121
    end
    local home=s.mem.home
    if not plan.committed and home and util.between(u,home)>20 then return end
    local distance=util.between(u,plan.goal)
    if distance<=range-1 or h.dst and s.frame-h.sent<520 and s.frame-h.moved<112 then return end
    for _,a in ipairs(s.orders[u.id] or {}) do
        if a.kind=='move' then
            local d=util.between(a,plan.goal)
            local safe=d<distance-1 and d>=range*.55
            for _,e in ipairs(defenders) do
                local ei=K.units[e.type] or K.bldgs[e.type]
                if util.between(a,e)<=(ei.range or 4)+2 then safe=false;break end
            end
            if safe then
                local value=distance-d
                if not rank or value>rank then best,rank=a,value end
            end
        end
    end
    if best then return best,93 end
end

function tac.unitIntent(u, s, plan, fam, sqInfo, focusAlloc)
    local h = s.mem.units[u.id]
    if not h then return end
    local age = s.frame - h.sent
    local orders = s.orders[u.id]
    if not orders or age < 12 then return end

    -- special modules first
    if s.engineers[u.id] then return lift.walk(u,s,h) end
    if s.medics[u.id] then return repairAI(u, s, plan, orders, h, fam) end
    if u.type=='FV' and s.patrolReserved[u.id] and u.id~=s.gunCar then return end
    if h.scoutFrame==s.frame then return patrol(u,s,h,orders,age) end

    local info = (u.id==s.gunCar and s.gunProfile) or K.units[u.type]
    if not info then
        -- Unknown or map-added combatants: use confirmed attack targets,
        -- never assume every infantry/vehicle has the same weapon.
        local best,score
        for _,a in ipairs(orders) do
            local e=a.kind=='attack' and s.enemy[a.target]
            if e then
                local v=85-util.between(u,e)*0.8+(100-(e.health or 100))*0.2
                if not score or v>score then best,score=a,v end
            elseif a.kind=='attack_move' and age>=48 then
                local goal=plan.committed and plan.goal or plan.stage
                local gain=util.between(u,goal)-util.between(a,goal)
                if gain>1 and (not score or 40+gain>score) then best,score=a,40+gain end
            end
        end
        if best and not (best.target and h.target==best.target and age<120) then return best,score end
        return
    end
    local role = info.role
    if role == "miner" then
        if u.type == "SMIN" then
            local ore = s.mem.expansionOre or s.mem.oreCentroid
            local best,dist
            for _,a in ipairs(orders) do
                if a.kind == "deploy" and (not ore or util.between(u,ore) < 7 or age > 180 and s.frame-h.moved > 150) then return a,117 end
                if a.kind == "move" and ore and age > 60 then
                    local d=util.dist(a.x,a.y,ore.x,ore.y)
                    if d+1<util.between(u,ore) and (not dist or d<dist) then best,dist=a,d end
                end
            end
            if best then return best,65 end
        end
        -- Redeploy only after sustained absence of observed work. A brief
        -- missing harvest offer (fog, unloading, travel) is not unemployment.
        local unemployed = not s.harvesters[u.id] and not next(s.mem.oreMap)
            and (s.oilEconomy or #s.terrainRaw>=1200 and s.frame>=2400
                and s.frame-(s.mem.lastOre or 0)>=1200)
            and (u.cargo or 0)==0
        if unemployed and info.crusher and age >= 32 then
            local prey, preyD
            local nearUnits = util.nearby(s, u.x, u.y, 14)
            for _, e in ipairs(nearUnits) do
                if K.targetClass(e) == 'inf' then
                    local einfo = K.units[e.type]
                    if einfo and einfo.crushable then
                        local d = util.between(u, e)
                        if not preyD or d < preyD then prey, preyD = e, d end
                    end
                end
            end
            if prey then
                local bestCrush, bestScore
                for _, a in ipairs(orders) do
                    if a.kind == "move" and a.x then
                        local d = util.dist(a.x, a.y, prey.x, prey.y)
                        local gain = preyD - d
                        if d < 1.8 or gain > 0.8 then
                            local sc = 124 - d * 2 + gain * 3
                            if not bestScore or sc > bestScore then bestCrush, bestScore = a, sc end
                        end
                    end
                end
                if bestCrush then return bestCrush, bestScore end
            end
            -- Armed miners shoot nearby enemies when unemployed.
            if info.vs and ((info.vs.inf or 0) > 0 or (info.vs.arm or 0) > 0) then
                for _, a in ipairs(orders) do
                    if a.kind == "attack" then
                        local e = s.enemy[a.target]
                        if e and K.effect(info, e) > 0 and util.between(u, e) <= (info.range or 5) + 1 then
                            return a, 95
                        end
                    end
                end
            end
            -- Otherwise join the army as an armored screen.
            local anchor = (plan.committed and plan.goal) or s.center or plan.stage
            if anchor and util.between(u, anchor) > 6 and age >= 48 then
                local bestStep, bestGain
                local curD = util.between(u, anchor)
                for _, a in ipairs(orders) do
                    if a.kind == "move" and a.x then
                        local g = curD - util.dist(a.x, a.y, anchor.x, anchor.y)
                        if g > 1.0 and (not bestGain or g > bestGain) then bestStep, bestGain = a, g end
                    end
                end
                if bestStep then return bestStep, 72 + math.min(12, bestGain) end
            end
            return
        end
        -- Miner retreat: an unattended miner under attack is a dead miner,
        -- and every dead miner is ~1500/min of income gone forever (expert
        -- review, brutal b10: miners picked off one by one from f9120,
        -- economy zeroed by f11040). A fleeing miner that survives resumes
        -- harvesting on its own once the threat leaves; the harvest
        -- fallback in main.lua covers the stationary case.
        if age >= 40 then
            -- Threat classification (user doctrine: miners are crushers,
            -- not victims). A miner is MEDIUM armor and Crusher=yes:
            --  * rifle infantry (E1/E2/INIT) plinking at medium armor is a
            --    rounding error — they are free crush kills.
            --  * dogs literally cannot damage vehicles (parasite bite is
            --    infantry-only) — ignore them entirely.
            --  * REAL threats: anti-armor infantry (GGI missiles, flak,
            --    shock), vehicles, aircraft, and especially terror drones.
            local threat, td2, crushableCount, cx, cy = nil, 144, 0, 0, 0
            for _, e in ipairs(s.contacts) do
                if e.category ~= "building" then
                    local einfo = K.units[e.type]
                    local d2 = util.dist2(u.x, u.y, e.x, e.y)
                    -- vehicles and aircraft are ALWAYS threats to an unarmed
                    -- miner, at any range the sensor can see (the patrol at
                    -- the ore field is what kills miners — b25: TNKD packs
                    -- walked the ore line for 2500 frames picking miners).
                    -- Infantry is classified by weapon below.
                    -- Sight alone is not an attack: enemy harvesters,
                    -- engineers and empty transports must not chase miners
                    -- off their own ore. Use the shared weapon ratings.
                    local harmless = einfo and ((einfo.vs.arm or 0)==0
                        or einfo.role=='miner' and d2>25) or false
                    if K.targetClass(e) == 'inf' and einfo then
                        local vsArm = (einfo.vs and einfo.vs.arm) or 0
                        if vsArm < 2 and einfo.crushable ~= false then
                            -- harmless rifles: crush material, not a threat
                            if d2 <= 100 then crushableCount, cx, cy = crushableCount + 1, cx + e.x, cy + e.y end
                            harmless = true
                        elseif einfo.role == "flanker" and einfo.crushable == false then
                            -- dogs/brutes: no anti-vehicle damage, ignore
                            harmless = true
                        end
                    end
                    if not harmless and d2 < td2 then threat, td2 = e, d2 end
                end
            end
            -- Vehicles/aircraft threaten from much farther than infantry:
            -- their range and speed mean even a 15-cell gap closes deadly
            -- fast. Use a wider capture radius for them.
            if not threat then
                for _, e in ipairs(s.contacts) do
                    local ei=K.units[e.type]
                    if (e.category == "vehicle" or K.targetClass(e)=='air')
                        and (not ei or (ei.vs.arm or 0)>0 and ei.role~='miner') then
                        local d2 = util.dist2(u.x, u.y, e.x, e.y)
                        if d2 < 225 and (not threat or d2 < td2) then threat, td2 = e, d2 end
                    end
                end
            end
            -- Miner crush: drive through the rifle pack. Income stops for a
            -- few frames, but dead enemies never come back to harass. Only
            -- when no real threat is present — never crush INTO missiles.
            if not threat and crushableCount >= 2 then
                cx, cy = cx / crushableCount, cy / crushableCount
                local dx, dy = util.direction(cx - u.x, cy - u.y)
                for _, a in ipairs(orders) do
                    if a.kind == "move" and a.x then
                        local along = (a.x - u.x) * dx + (a.y - u.y) * dy
                        local toC = util.dist(a.x, a.y, cx, cy)
                        if along > 1 and toC < 4 then
                            return a, 120 - toC
                        end
                    end
                end
            end
            local home = s.mem.home
            if threat and home and util.between(u, home) > 5 then
                -- only override when the enemy is genuinely close; distant
                -- scouts shouldn't scare miners off the patch. Vehicles get
                -- no such benefit: a tank AT the ore field is already a kill
                -- in progress.
                -- Vehicles: 12 cells is close enough that they can engage
                -- the miner within seconds; farther than that the patrol
                -- may just be passing. b27 showed the failure of the wider
                -- net: patrols anywhere near the ore kept miners fleeing
                -- forever, a deadlock as fatal as dying.
                local trigger = K.targetClass(threat)=='inf' and 100 or 150
                if td2 <= trigger then
                    -- Escape TOWARD safety, not merely away from the threat:
                    -- pure away-from-threat vectors pushed miners across the
                    -- map into open ground where they died in the open (b43:
                    -- TNKDs camped the north ore line and the miners fled
                    -- southwest past the entire map edge instead of ducking
                    -- behind the refinery 8 cells away). Score candidates
                    -- by distance gained from the threat AND proximity to
                    -- home — the base is where the defenders are.
                    local bestEsc, bestEscScore
                    for _, a in ipairs(orders) do
                        if a.kind == "move" then
                            local gain = util.dist(threat.x, threat.y, a.x, a.y) - util.dist(threat.x, threat.y, u.x, u.y)
                            local homeGain = util.between(u, home) - util.dist(a.x, a.y, home.x, home.y)
                            local score = gain + homeGain * 1.5
                            if gain > 0.5 and (not bestEscScore or score > bestEscScore) then
                                bestEsc, bestEscScore = a, score
                            end
                        end
                    end
                    if bestEsc and bestEscScore > 2 then
                        return bestEsc, 118 - util.between(u, home)
                    end
                end
            end
        end
        return
    end
    if role == "mcv" or role == "economy" or role == "spy" then return end
    if role == "agent" then return end -- engineers handled above; spies TODO

    -- ---- local situation (squared distances; sqrt only where needed)
    local nearest2, danger, closest, nearby = 1000 * 1000, 0, nil, {}
    local myRange=info.range or 5
    local range2,pursuit2=myRange*myRange,(myRange+2.5)^2
    local targetInRange,pursuit=false,nil
    local localTanks = 0
    for _, t in ipairs(s.tanks) do
        if t.id ~= u.id and util.dist2(t.x, t.y, u.x, u.y) < 81 then localTanks = localTanks + 1 end
    end
    for _, e in ipairs(util.nearby(s,u.x,u.y,math.max(11,myRange+2.5))) do
        local d2 = util.dist2(u.x, u.y, e.x, e.y)
        -- Firing and pursuit use the same weapon envelope for every move
        -- candidate. Miners are targets, but never part of the danger list.
        if d2<=pursuit2 and K.effect(info,e)>0 then
            if d2<=range2 then targetInRange=true
            elseif (K.units[e.type] or {}).role=='miner' then pursuit,pursuit2=e,d2 end
        end
        if d2 < 121 then
            local einfo = K.units[e.type]
            local isMiner = einfo and einfo.role == "miner"
            local binfo = K.bldgs[e.type]
            local hardpoint = binfo and binfo.kind == "defense"
            if not isMiner and (e.category ~= "building" or hardpoint) then
                nearby[#nearby + 1] = e
                if d2 < nearest2 then nearest2, closest = d2, e end
                if d2 < 49 then
                    danger = danger + (hardpoint and 2 or e.category == "vehicle" and 1.2 or 0.45)
                end
            end
        end
    end
    local nearest = math.sqrt(nearest2)
    local dog = u.type == "ADOG" or u.type == "DOG"
    -- Armor-specialist evasion applies to VEHICLES only: GGI is also a
    -- "brawler" by role but it is exactly the counter-unit — the TNKD's
    -- UltraAP does 2% to it while its missile does full damage back.
    -- b30: GGIs inherited the tank evasion rule and fled their own prey,
    -- the whole counter chain inverted into farce.
    local armor = role == "brawler" and not info.infantry
    local flak = role == "aa"
    local friends = localTanks + (armor and 1 or 0)
    -- Anti-kiting rule (retail math): deployed GGI missiles do 40 damage at
    -- 100% vs heavy armor with ROF 40 — 1.0 dps vs the grizzly's 1.08 — AND
    -- outrange us 8 vs 5. Tanks fighting inside a deployed-GGI zone of
    -- control lose 1v1 outright. The answer is never trading there: retreat
    -- when outranged enemies dominate the local threat picture, and let
    -- them either stand useless or undeploy and chase (crush bait again).
    -- ARMOR-SPECIALIST evasion (TNKD/TTNK): they two-shot us, we need seven
    -- back — a 3x losing trade even at even numbers. They are slow (5) and
    -- can't hurt infantry/buildings, so evasion is free: pull out of their
    -- 5-cell range and let statics/infantry/their own impotence do the work.
    local outranged, armorSpecNear = 0, 0
    -- Powered base defenses are lethal ground for raiders (b50 autopsy):
    -- ATESLA range 8 vs the grizzly's 5 — two tanks sat at the enemy
    -- perimeter for 3000 frames because the threat scan only consulted
    -- K.units, which contains no buildings at all. The tesla was
    -- OUTRANGING them to death and they never perceived it. Defense
    -- buildings count as outranged threats for everyone EXCEPT committed
    -- assaults — the whole point of an assault is cracking the shell, and
    -- retreating from the target you came to kill is the other failure.
    local assaulting = plan.committed and sqInfo and sqInfo.stance == "assault"
    for _, e in ipairs(nearby) do
        local erange
        local einfo = K.units[e.type]
        if e.category == "building" then
            local binfo = K.bldgs[e.type]
            -- only defenses that can actually hurt this armor class count;
            -- a pillbox (AP rifle) plinking a tank is noise, a tesla coil
            -- outranging it is a death zone.
            if binfo and binfo.powered and binfo.vs and (binfo.vs.arm or 0) >= 2
                and not assaulting then
                erange = binfo.range
            end
        else
            erange = einfo and einfo.range or 4
        end
        if erange and erange > myRange + 1.5 then
            local d = util.between(u, e)
            if d <= erange + 1 then outranged = outranged + 1 end
        end
        if e.type == "TNKD" or e.type == "TTNK" then
            if util.between(u, e) <= 8 then armorSpecNear = armorSpecNear + 1 end
        end
    end
    -- Hull-lock picture: turretless armor specialists (TNKD) whose firing
    -- window is predicted from observed motion. Computed for combat
    -- vehicles only; infantry/dogs run their own crush/static logic and
    -- UltraAP cannot hurt them anyway (2%).
    local hull = armor and hullPicture(u, s)
        or { moving = {}, locked = {}, threats = 0, lockedNear = 0, pressure = false }
    -- Motion-aware threat accounting (replaces unconditional TNKD flight):
    -- a hull-locked specialist IN MOTION cannot fire at all, so it is prey,
    -- not threat. Locked hulls and turreted specialists still count. This
    -- is the difference between exploiting the window and running from a
    -- target that is currently incapable of shooting back.
    local hullThreats = hull.threats
    local function movingHullCount()
        local n = 0
        for _, row in ipairs(hull.moving) do
            if row.d <= 8 then n = n + 1 end
        end
        return n
    end
    if armor and hullThreats > 0 then
        armorSpecNear = armorSpecNear - movingHullCount()
        if armorSpecNear < 0 then armorSpecNear = 0 end
    end
    -- Wound discipline: raiders are irreplaceable assets (a replacement
    -- tank is 7 minutes of miner income). A vehicle at 40% health does NOT
    -- repair itself — the damage is permanent, and every further hit is
    -- compound loss. "Recently hit and enemy close" is the acute case;
    -- "deep in hostile ground with enemies anywhere near" is the chronic
    -- case — b50's raiders sat damaged at the enemy perimeter for 3000
    -- frames because the 48-frame acute window kept expiring. Persistently
    -- wounded units disengage and hold wide; the harass doctrine is raids,
    -- not sieges.
    local keySnipe = sqInfo and sqInfo.squad and sqInfo.squad.keySnipe
    local chronicWound = h.hp <= (keySnipe and 12 or 30) and nearest <= 9
    local wounded = (h.hp <= (keySnipe and 15 or (flak and 55 or 40)) and s.frame - h.hit <= 48 and nearest <= 7)
        or chronicWound
    -- Powered-defense lethality is absolute for raiders: even ONE tesla
    -- outranges a grizzly 8-to-5, and armor cannot siege a powered defense
    -- by harassment. Committed assaults need the higher bar — trading into
    -- the shell is their job. Everyone else: one defense hardpoint in range
    -- is already a killzone.
    local kiteBar = keySnipe and 4 or (assaulting and 2 or 1)
    local kited = not keySnipe and armor and outranged >= kiteBar and friends < outranged + 1
    local outgunned = not keySnipe and armor and armorSpecNear >= 2 and friends < armorSpecNear * 1.5
    local isolated = not keySnipe and armor and danger > math.max(2.5, friends * 1.6) and s.frame - h.hit <= 32

    -- Infantry-vs-armor evasion (b39 endgame): rifle infantry do 15*25%
    -- damage per shot to heavy armor — a rounding error — while tanks crush
    -- them for free. Eight E1s feeding four TNKDs one at a time was the
    -- entire late-game bleed. Infantry that can meaningfully hurt armor
    -- (GGI missiles, flak) fight; small-arms infantry near enemy armor
    -- scatter and let buildings/GGI do the work. TNKDs can't hurt buildings
    -- at all (2%), so standing off costs nothing.
    local smallArms = info.infantry and role~='aircraft' and (info.vs and (info.vs.arm or 0) < 2)
    local armorNear = 0
    local airDanger
    if smallArms then
        for _, e in ipairs(nearby) do
            if K.targetClass(e)=='air' and (info.vs.air or 0)==0 and util.between(u,e)<=8 then
                airDanger=e
            elseif K.targetClass(e)=='arm' and util.between(u, e) <= 7 then
                armorNear = armorNear + 1
            end
        end
    end
    local infFlee = smallArms and armorNear >= 1
    local cover=s.mem.home
    if airDanger then
        local cd=math.huge
        for _,v in ipairs(s.units) do
            local vi=K.units[v.type]
            if vi and (vi.vs.air or 0)>0 and not s.medics[v.id] and v.id~=s.gunCar and not s.patrolReserved[v.id] then
                local d=util.between(u,v)
                if d<cd then cover,cd=v,d end
            end
        end
        for _,b in ipairs(s.buildings) do
            local bi=K.bldgs[b.type]
            if bi and bi.vs and bi.vs.air and util.between(u,b)<cd then cover,cd=b,util.between(u,b) end
        end
    end

    -- Squad-level fight-or-flee: when a unit belongs to an active squad, the
    -- squad's hysteresis state machine owns advance/withdraw so individual
    -- tanks don't oscillate back and forth at weapon-range borders. Only a
    -- critically wounded unit (sticky pullback) or unarmed/small-arms infantry
    -- overrides locally.
    local squadFlee = false
    local inSquad = sqInfo and sqInfo.squad ~= nil
    if inSquad then
        local squadmate = sqInfo.squad
        if squadmate.mode == "withdraw" and nearest < 12 and closest then
            squadFlee = true
        end
    end
    -- Fast moveFire skirmisher kiting (e.g., GI+IFV / GGI+IFV assault car):
    -- exploit speed 9.5 + shoot-on-the-move by kiting backward whenever slower
    -- ground enemies close inside weapon range, and pull back earlier (hp<=55)
    -- to preserve veteran/elite gun cars.
    local isGunCar = u.id == s.gunCar
    local fastSkirmisher = (isGunCar or info.moveFire) and info.speed == "fast"
    local skirmishKite = false
    if fastSkirmisher and closest and closest.category ~= "building" and K.targetClass(closest) ~= "air" then
        local ci = K.units[closest.type]
        if (not ci or ci.speed ~= "fast") and nearest < math.max(3.5, myRange - 0.8) then
            skirmishKite = true
        end
    end
    -- Naked or point-blank artillery preservation (SREF / V3 / TELE): glass-cannon
    -- siege vehicles (range 10-18) must pull back behind friendly tanks whenever
    -- their screen is gone OR any enemy ground unit closes inside 7.5 cells.
    local nakedArtillery = role == "artillery" and not info.infantry
        and closest and closest.category ~= "building" and K.targetClass(closest) ~= "air"
        and ((localTanks == 0 and nearest <= 9.5) or nearest <= 7.5)
    -- Armor bodyguard for nearby artillery (e.g. Grizzly/Mirage protecting Prism):
    -- if an enemy ground unit threatens a friendly artillery within 14 cells,
    -- step forward to intercept and focus-fire that threat instead of idling behind.
    local guardArtThreat
    if armor and #nearby > 0 then
        local bestD = 999
        for _, v in ipairs(s.units) do
            local vi = K.units[v.type]
            if vi and vi.role == "artillery" and not vi.infantry and util.dist2(u.x, u.y, v.x, v.y) <= 196 then
                for _, e in ipairs(nearby) do
                    if e.category ~= "building" and K.targetClass(e) ~= "air" then
                        local de = util.between(v, e)
                        if de <= 9.5 and de < bestD then
                            guardArtThreat, bestD = e, de
                        end
                    end
                end
            end
        end
    end
    local woundBar = (role == "artillery" and not info.infantry) and 55 or (keySnipe and 18 or 38)
    if (wounded and h.hp <= woundBar) or (isGunCar and h.hp <= 55 and nearest <= 9) then
        h.retreatUntil = math.max(h.retreatUntil or 0, s.frame + 140)
    end
    local stickyWound = s.frame < (h.retreatUntil or 0) and nearest <= 12
    local escape
    if inSquad then
        escape = stickyWound or skirmishKite or nakedArtillery or squadFlee or infFlee or airDanger
    else
        escape = wounded or skirmishKite or nakedArtillery or isolated or squadFlee or kited or outgunned or infFlee or airDanger
    end

    local view = { closest = closest, range = nearest, tanks = localTanks, escape = escape }
    local gx, gy = roleGoal(u, s, plan, h, view, fam, sqInfo)
    if guardArtThreat and not escape then
        gx, gy = guardArtThreat.x, guardArtThreat.y
    end

    local movement = (dog or escape or role == "aircraft") and "move" or "attack_move"
    local attack, shot, move, step
    local progress = util.dist(u.x, u.y, gx, gy)
    local inMotion = h.dst and (h.dst.x ~= u.x or h.dst.y ~= u.y)
        and age < 96 and s.frame - h.moved < 32
    local ongoing = h.target and s.enemy[h.target]
    local guard=sqInfo and sqInfo.stance=='defense' and sqInfo.squad
    local intruder=guard and guard.target
    local recall=guard and h.dst and util.dist(h.dst.x,h.dst.y,gx,gy)>progress+1
    local pursueDistance=pursuit and not escape and not dog and not guard and math.sqrt(pursuit2)
    -- Fire-cycle commitment does not apply to hull-locked targets when we
    -- lack the numbers to trade: riding a charge INTO the sabot envelope
    -- for 135 frames because the attack order was legal when issued is the
    -- same suicide with extra steps. Supported fights keep the focus-fire
    -- benefit of the commitment.
    local ongoingMoving = false
    if armor and ongoing then
        for _, row in ipairs(hull.moving) do
            if row.e == ongoing then ongoingMoving = true break end
        end
    end
    local hullCommitted = armor and ongoing and TURRETLESS[ongoing.type]
        and ongoing.category == "vehicle" and not ongoingMoving
        and localTanks + 1 < math.max(1, hull.lockedNear) * 2
        and (ongoing.health or 100) > 16
    local keepShot = ongoing and util.between(u, ongoing) < (dog and 2.5 or 6.3) and age < 135
    if hullCommitted then keepShot = false end

    -- ---- crush interception: rolling over infantry is free and instant,
    -- while shooting them costs 8+ AP rounds each (AP vs none armor = 25%).
    -- Expert review: ALWAYS crush standing/moving E1; crush moving GGI
    -- before they deploy (deployed infantry is crush-immune in retail).
    -- Technique: cross the formation PERPENDICULARLY — trailing behind
    -- never catches anything since speeds are comparable. Since contacts
    -- carry no facing/deployed info, crush any infantry that is CLOSE:
    -- marching infantry crosses us, deployed infantry we simply drive
    -- through their position (crush-immune targets at worst cost a driveby).
    -- Crush opportunism rewrite (b54/b64 zero-kill autopsy): the original
    -- crush INTERCEPTION logic turned tanks into sheepdogs — chasing
    -- infantry at matching speed forever, never halting, never firing.
    -- 60+ battles of evidence: zero confirmed kills, zero building damage.
    -- A tank that never stops moving is a tank that never completes a
    -- fire cycle. Crushing stays as INCIDENTAL damage only: infantry
    -- already within a few cells can be crushed. Against armor/defenses,
    -- only a direct point-blank crush may interrupt shooting; never chase
    -- infantry into the firing line. Capabilities come from the rules table.
    if info.crusher and not escape and age >= 24 then
        local nonInfInRange = false
        for _, e in ipairs(nearby) do
            if K.targetClass(e) ~= 'inf' and util.dist2(u.x, u.y, e.x, e.y) <= range2 then
                nonInfInRange = true
                break
            end
        end
        local maxCrushDist = nonInfInRange and 2.5 or 6.0
        local crush, crushRank
        for _, e in ipairs(nearby) do
            if K.targetClass(e) == 'inf' then
                local einfo = K.units[e.type]
                local de = util.between(u, e)
                if de <= maxCrushDist and einfo and einfo.crushable then
                    for _, a in ipairs(orders) do
                        if a.kind == "move" and a.x then
                            local fail = h.failedMoves and h.failedMoves[util.cell(a.x, a.y)]
                            if not (fail and s.frame < fail) then
                                local da = util.dist(a.x, a.y, e.x, e.y)
                                if da < 1.8 or (not nonInfInRange and de > 2.2 and da + 1.2 < de) then
                                    local r = 126 - de * 2 - da * 2
                                    if not crushRank or r > crushRank then crush, crushRank = a, r end
                                end
                            end
                        end
                    end
                end
            end
        end
        if crush then return crush, crushRank end
    end

    -- Deploy discipline (GGI/FLAKT): the deployed form is the combat form —
    -- 40 damage @ 100% vs heavy at range 8 instead of a rifle tickle, plus
    -- crush immunity. Crush immunity is the difference between a counter
    -- and a speed bump: TNKDs are crushers (retail: Crusher=yes), an
    -- undeployed GGI inside 6 cells is already dead, it just hasn't been
    -- driven over yet (b31r). Deploy at the edge of the missile envelope —
    -- the enemy crossing the last cells eats full-rate fire the whole way.
    if u.type == "GGI" and not (h.deployedAt and s.frame - h.deployedAt < 480) then
        local deployNow = false
        for _, e in ipairs(s.contacts) do
            -- vehicles crush infantry on approach; aircraft can't be hurt
            -- by anything but the missile — both demand the deployed form.
            -- Flying infantry (JUMPJET) reports as infantry, hence type
            -- checks alongside the category.
            local airborne = K.targetClass(e)=='air'
            if e.category == "vehicle" or e.category == "building" or airborne then
                if util.between(u, e) <= 9 then
                    deployNow = true
                    break
                end
            end
        end
        if deployNow and not escape then
            for _, a in ipairs(orders) do
                if a.kind == "deploy" then return a, 96 end
            end
        end
    end

    for _, a in ipairs(orders) do
        -- Shoot-while-retreating: escape suppresses attacks entirely in the
        -- old logic, turning fleeing tanks into free targets. b26: three
        -- grizzlies sat in front of four TNKDs with valid attack candidates
        -- and fired NOTHING — the escape gate blocked the whole branch.
        -- Retreat should reposition, not disarm: only point-blank panic
        -- (dogs fleeing infantry) justifies silence.
        if a.kind == "attack" and not (escape and dog and nearest > 3) then
            local e = s.enemy[a.target]
            if e then
                local d = util.between(u, e)
                local einfo = K.units[e.type]
                local binfo = K.bldgs[e.type]
                local myRange = info.range or 5
                -- range and usability gates
                local usable
                if dog then
                    usable = e.category == "infantry" and d <= 15
                        and not (einfo and einfo.crushable == false and e.type ~= "ENGINEER")
                else
                    local enemySite = e.category == "building" and (e.type == "CAOILD" or e.type == "CAAIRP")
                    usable = role == "aircraft" or d <= myRange + 1.2 or
                        (enemySite and (d <= myRange + 8 or (s.mem.home and util.between(e, s.mem.home) <= 38))) or
                        (e.category == "building" and (plan.committed or sqInfo and sqInfo.stance == "harass"))
                    -- In a multi-front muster, a remote oil derrick is not
                    -- permission for every new hull to charge off alone.
                    if enemySite and s.mem.multiFront and not plan.committed
                        and not (sqInfo and sqInfo.stance=='harass') and d>myRange+1.2 then usable=false end
                end
                -- effectiveness: don't shoot what we can't hurt
                local eff=K.effect(info,e)
                if eff==0 then usable=false end
                -- An assault owns a front, not the right to ignore nearby
                -- threats. Prevent long-distance diversions to third parties.
                if plan.owner and sqInfo and (sqInfo.stance=='assault' or sqInfo.stance=='harass')
                    and e.owner~=plan.owner and d>myRange+1.2 then usable=false end
                if binfo and binfo.kind=='dock' and K.targetClass(u)~='air' and u.category~='naval' and d>myRange then usable=false end
                if guard and d>(info.range or 5)+1 and e~=intruder then usable=false end
                if airDanger and K.engineers[e.type] and d>(info.range or 4) then usable=false end
                -- Hull-lock engagement gate (armor only): a LOCKED turretless
                -- hull out-trades us three times over wherever it can turn to
                -- bear. Charging or stand-trading it unsupported is the
                -- unconditional suicide this doctrine replaces — inside the
                -- sabot envelope AND outside it alike, since an attack order
                -- at long range is just a charge that hasn't closed yet. The
                -- attack is legal only when the window is open (it moves),
                -- the kill is one shell away, or numbers make the trade
                -- cheap. Otherwise the shells go to the screen and the tank
                -- goes lateral or holds the seesaw.
                local eMovingHull, eLockedHull = false, false
                if armor and TURRETLESS[e.type] and e.category == "vehicle" then
                    for _, row in ipairs(hull.moving) do
                        if row.e == e then eMovingHull = true break end
                    end
                    if not eMovingHull then eLockedHull = true end
                    if eLockedHull and d <= 9 then
                        local supported = localTanks + 1 >= math.max(1, hull.lockedNear) * 2
                        local finishing = (e.health or 100) <= 16
                        if not supported and not finishing then usable = false end
                    end
                end
                if usable then
                    -- Attack scoring: the candidate already implies the unit
                    -- can shoot this target; prefer close, wounded, in-foothold
                    -- enemies, but never score so low that a legitimate target
                    -- in range loses to a marginal reposition move.
                    local rank = 73 + (eff-1)*5 + (100 - (e.health or 100)) * 0.24 - d * 1.2
                        + solver.matchupBonus(u, e, d) * 0.45
                    if e==intruder then rank=rank+32 end
                    if guardArtThreat and e.id == guardArtThreat.id then rank = rank + 32 end
                    if d <= (info.range or 5) then rank = rank + 10 end -- in-range bonus
                    -- focus-fire: prefer squad's shared priority target or weakest-in-range
                    if sqInfo and sqInfo.squad and sqInfo.squad.focusTarget == e.id then
                        rank = rank + 10
                    end
                    if focusAlloc then
                        local committed = focusAlloc[e.id] or 0
                        if committed > 0 and committed < 60 then
                            rank = rank + 10  -- pile onto a half-killed target
                        end
                    end
                    if dog then
                        rank = rank + 28
                        if e.type == "YURI" or e.type == "YURIPR" or e.type == "VIRUS" or e.type == "DESO" then
                            rank = rank + 30
                        elseif einfo and einfo.crushable == false then
                            rank = rank - 40
                        end
                        -- dogs hard-counter GGI: the parasite bite ignores
                        -- armor and GGI missiles cannot target infantry, so
                        -- a dog that reaches the line eats a 400-cost unit
                        -- for free. GGI first, then E1.
                        if e.type == "GGI" or e.type == "CLEG" or e.type == "E2" then rank = rank + 22 end
                    elseif armor then
                        rank = rank + (e.category == "vehicle" and 20 or e.category == "infantry" and -9
                            or 5)
                        -- Fire allocation fix (expert review): the ONLY
                        -- infantry dangerous to armor is the missile type
                        -- (GGI deployed, conscript-flak analogs) and special
                        -- uncrushables (Yuri clones, Desolators, Virus).
                        if e.category == "infantry" then
                            if e.type == "YURI" or e.type == "YURIPR" then
                                rank = rank + 28
                            elseif e.type == "DESO" or e.type == "VIRUS" then
                                rank = rank + 18
                            elseif e.type == "GGI" or e.type == "FLAKT" then
                                rank = rank + 34
                            elseif e.type == "E1" or e.type == "E2" then
                                rank = rank - 14
                            end
                        end
                        if binfo then
                            local kv = K.killValue[e.type]
                            if kv then rank = rank + math.min(16, kv * 0.5) end
                            if binfo.kind == "defense" then
                                local eRange = binfo.range or 5
                                local hurtsMe = binfo.vs and ((binfo.vs.arm or 0) >= 1)
                                if binfo.powered and hurtsMe then
                                    -- Table-driven defense threat: prioritize longer-range
                                    -- powered defenses (TESLA/ATESLA/GTGCAN/YAPSYT) that
                                    -- actively outrange or melt our armor/artillery.
                                    rank = rank + 22 + eRange * 1.2 + (d <= eRange + 2 and 14 or 0)
                                else
                                    rank = rank + 10
                                end
                            end
                        end
                        -- Hull-lock target triage (armor only, observational
                        -- motion only): a moving turretless hull cannot fire
                        -- — the window is open and punishing it is free damage
                        -- on a target that normally wins every trade. A locked
                        -- one is a poisoned target for a tank of equal weight:
                        -- shells are better spent stripping its local screen
                        -- (escort infantry, dogs, statics), which UltraAP's
                        -- 2% cannot answer, than feeding shells into a hull
                        -- that is already aimed in.
                        if eMovingHull then
                            rank = rank + 30
                        elseif eLockedHull then
                            rank = rank - 24
                        end
                        if hull.pressure and not TURRETLESS[e.type] then
                            -- screen-strip: while hull pressure exists prefer
                            -- targets the hull itself cannot hurt (infantry
                            -- screen, dogs, static defenses — all 2% to
                            -- UltraAP). The screen is what lets the hull
                            -- advance; the hull cannot protect it.
                            if e.category == "infantry" or e.category == "building" then
                                rank = rank + 20
                                if einfo and einfo.crushable == false and einfo.role == "flanker" then
                                    rank = rank + 4 -- dogs/brutes: uncrushable escort, pure shell work
                                end
                            elseif e.category == "vehicle" and not TURRETLESS[e.type] then
                                rank = rank + 10 -- turreted escorts shoot back but at least trade even
                            end
                        end
                        -- Miner harassment is THE allied win condition in
                        -- human meta ("driving 15 grizzlies into the enemy
                        -- ore field is one of the surest ways to win"; kill
                        -- 1-2 miners, leave when reinforcements arrive).
                        -- Miners can't shoot back (allied), and every dead
                        -- miner is worth more than any tank kill: it's
                        -- income the enemy never gets again.
                        if einfo and einfo.role == "miner" then rank = rank + 26 end
                    elseif role == "aircraft" then
                        rank = rank + math.min(38,d)*0.95
                        if e.category == "building" then rank=rank+(K.killValue[e.type] or 10)*0.65 end
                        if u.type == 'JUMPJET' and einfo and (einfo.vs.air or 0)>0 then rank=rank+18 end
                    elseif flak then
                        rank = rank + (K.targetClass(e)=='air' and 29 or e.category == "infantry" and 18 or -26)
                    elseif role == "artillery" then
                        -- Artillery clears long-range active defenses FIRST (table-driven
                        -- by binfo.range & binfo.vs) so Tesla Coils / Prism Towers / Grand
                        -- Cannons cannot free-fire on our siege line while we shoot passive buildings.
                        rank = rank + (e.category == "building" and 26 or -20)
                        if binfo then
                            local kv = K.killValue[e.type]
                            if kv then rank = rank + math.min(20, kv * 0.6) end
                            if binfo.kind == "defense" and binfo.vs and (binfo.vs.arm or 0) >= 1 then
                                local eRange = binfo.range or 6
                                rank = rank + (binfo.powered and 32 or 14) + eRange * 1.5
                                if d <= eRange + 2 then rank = rank + 18 end
                            end
                        end
                    end
                    -- Intercept capture attempts before they reach our yard.
                    if e.category=='building' and s.mem.poweredDefenses>=2 and s.mem.powerPlants<=3 then
                        if binfo and binfo.kind=='power' then rank=rank+27
                        elseif binfo and binfo.powered and binfo.kind=='defense' and d > (binfo.range or 7) + 2 then rank=rank-8 end
                    end
                    if K.engineers[e.type]
                        and s.mem.home and util.between(e,s.mem.home) < 20 then rank=rank+55 end
                    if ongoing and e.id == ongoing.id and age < 135 then rank = rank + 14 end
                    if keepShot and e.id ~= ongoing.id and (ongoing.health or 100) < 40 then rank = rank - 24 end
                    if not shot or rank > shot then attack, shot = a, rank end
                end
            end
        elseif (a.kind == movement or guard and a.kind=='move') and a.x then
            -- Free-fire discipline: units auto-acquire and shoot targets in
            -- weapon range WITHOUT orders. Every move command resets the
            -- scan cycle — b42's raid tanks danced move/attack for 900
            -- frames at 5 cells from an enemy miner and it walked away at
            -- 55% health. While any hittable enemy sits inside the envelope,
            -- movement is violence against our own DPS: hold position and
            -- let the auto-scan do its work. (Attack orders are still
            -- issued above — they focus fire; movement is what starves it.)
            -- Hull-lock exception: when the only thing inside the envelope
            -- is a LOCKED turretless hull, "hold position and let auto-scan
            -- work" is the losing stand-trade the doctrine forbids — the
            -- seesaw/lateral reposition outranks free-fire there. Screen
            -- targets in range (infantry, statics, escorts) still pin the
            -- tank exactly as before: those are the profitable shells.
            local pinnedByScreen = targetInRange
            if armor and pinnedByScreen and hull.pressure then
                pinnedByScreen = false
                for _, e in ipairs(s.contacts) do
                    if not (e.category == "vehicle" and TURRETLESS[e.type])
                        and util.dist2(u.x, u.y, e.x, e.y) <= range2 and K.effect(info, e) > 0 then
                        pinnedByScreen = true
                        break
                    end
                end
            end
            if escape or ((dog or not pinnedByScreen) and (recall or not inMotion and not keepShot and age>=24)) then
                local x, y = a.x, a.y
                local gain = progress - util.dist(x, y, gx, gy)
                -- Pursuit discipline: an unarmed or hittable enemy just
                -- outside the envelope is worth closing on — a miner at 5.4
                -- cells is two frames of movement away from dying, while
                -- the squad goal will still be there afterward. Only for
                -- targets we can actually hurt, and never at the cost of
                -- walking into the defensive envelope (that's the kiting
                -- trap the outranged rule already guards).
                if pursueDistance then
                    local closing=pursueDistance-util.between(a,pursuit)
                    if closing>.5 then gain=gain+closing*3 end
                end
                -- Arrival discipline: near the goal a unit should HOLD, not
                -- jitter. One-cell shuffles (gain<=1.5) cost an order slot,
                -- reset the attack scan, and ping-pong forever against the
                -- visits penalty (observed: units oscillating 1-2 cells for
                -- thousands of frames around the staging area).
                local trivial = not escape and gain <= 1.5 and progress < 7
                -- Hull-geometry exemption: when a LOCKED hull's sabot
                -- envelope covers the tank, any reposition that leaves that
                -- envelope is a dodge, not jitter — the seesaw/lateral dance
                -- is small moves by design and must survive the anti-jitter
                -- rule. Same for the lateral window-exploit step onto a
                -- moving hull's flank.
                if trivial and armor and hull.pressure then
                    for _, row in ipairs(hull.locked) do
                        if row.d <= 5.6 and util.dist(x, y, row.e.x, row.e.y) > 5.6 then
                            trivial = false
                            break
                        end
                    end
                    if trivial then
                        for _, row in ipairs(hull.moving) do
                            if (row.fwx ~= 0 or row.fwy ~= 0) and row.d <= myRange + 2 then
                                local relx, rely = x - row.e.x, y - row.e.y
                                local n = math.sqrt(relx * relx + rely * rely)
                                if n > 0.01 then
                                    local front = (relx / n) * row.fwx + (rely / n) * row.fwy
                                    if front <= 0.25 then trivial = false break end
                                end
                            end
                        end
                    end
                end
                -- Destination hysteresis: re-issuing attack_move resets the
                -- unit's pathing and scan cycle. If the candidate lands near
                -- the currently ordered destination and the previous order
                -- is still fresh, it is the same order with extra steps —
                -- refuse it outright. The hull dodge exception applies here
                -- too only when the current destination itself sits inside
                -- the envelope (the old order was aimed wrong).
                if not escape and h.dst and age < 96
                    and util.dist(x, y, h.dst.x, h.dst.y) < 3 then
                    trivial = true
                    if armor and hull.pressure then
                        for _, row in ipairs(hull.locked) do
                            if util.dist(x, y, row.e.x, row.e.y) > 5.6
                                and util.dist(h.dst.x, h.dst.y, row.e.x, row.e.y) <= 5.6 then
                                trivial = false
                                break
                            end
                        end
                    end
                end
                local rank = 34 + gain * 4.8 + math.min(18, age * 0.12)
                if guard and gain>1.5 then rank=rank+20 end
                if trivial then rank = -100 end
                local visited = h.visits[util.cell(x, y)]
                if visited and s.frame - visited < 155 then rank = rank - 21 end
                if h.failedMoves and (h.failedMoves[util.cell(x,y)] or 0)>s.frame then rank=rank-100 end
                if escape and closest then
                    local away = 1000
                    for _, e in ipairs(nearby) do away = math.min(away, util.dist(x, y, e.x, e.y)) end
                    rank = 64 + (away - nearest) * 13 + math.min(12, age * 0.1)
                    if away <= nearest + 0.5 then rank = rank - 45 end
                    if airDanger then
                        -- A second engineer or rifle nearby isn't cover. Run
                        -- toward a friendly AA weapon instead of kiting out.
                        rank=75+(util.between(a,airDanger)-util.between(u,airDanger))*7+(util.between(u,cover)-util.between(a,cover))*8
                    end
                    if plan.cannon and away > nearest then
                        rank = rank + math.min(15, math.max(0, util.between(u, plan.cannon) - util.dist(x, y, plan.cannon.x, plan.cannon.y)) * 3)
                    end
                    if armor and away > nearest then
                        for _, r in ipairs(s.repairers) do
                            if util.between(u, r) < 12 then
                                rank = rank + math.min(12, math.max(0, util.between(u, r) - util.dist(x, y, r.x, r.y)) * 2.4)
                                break
                            end
                        end
                    end
                elseif dog and closest and nearest < 7 then
                    local d = util.dist(x, y, closest.x, closest.y)
                    rank = rank + 15 - math.abs(d - 4) * 6
                    if d < 2 then rank = rank - 24 end
                end
                -- Hull-lock movement geometry (armor only): positions are
                -- judged against the firing-window prediction, not the mere
                -- presence of a TNKD.
                --
                --  * LOCKED hulls: the sabot envelope is a death zone for
                --    an unsupported tank. Candidates are pushed to the
                --    seesaw band — just outside range 5, close enough that
                --    the hull's advance re-opens the window. Containment,
                --    not flight: the tank stays in the fight.
                --  * MOVING hulls: cannot fire. Candidates that close the
                --    distance pay, but ONLY laterally — off the hull's
                --    motion line. Straight down the bearing is the crush
                --    line (Crusher=yes) and the shortest turn to a firing
                --    solution, so positions ahead of the hull are poisoned.
                --  * Lateral exploitation is conditional on safety: any of
                --    it is suppressed while other (turreted/infantry/static)
                --    threats already force a general escape — geometry
                --    never outranks survival.
                if armor and (hull.pressure or #hull.moving > 0 or #hull.locked > 0) then
                    -- Unsupported inside a locked hull's sabot envelope:
                    -- every cell of distance regained toward the seesaw band
                    -- is hull rotation time it must spend before firing.
                    -- Capped at the band edge — this is a dodge to seesaw
                    -- range, NOT a rout: the tank stays close enough to
                    -- punish the hull the moment it moves.
                    local unsupported = localTanks + 1 < math.max(1, hull.lockedNear) * 2
                    for _, row in ipairs(hull.locked) do
                        local cd = util.dist(x, y, row.e.x, row.e.y)
                        if cd <= 5.6 then
                            -- inside the sabot envelope of an aimed hull
                            rank = rank - (hull.threats >= 1 and 26 or 10)
                        elseif cd <= 8.5 then
                            rank = rank + 13 -- seesaw band: window re-opens if it advances
                        end
                        if unsupported and row.d <= 5.6 and cd > row.d then
                            rank = rank + (math.min(cd, 8.5) - row.d) * 8
                        end
                    end
                    for _, row in ipairs(hull.moving) do
                        local cd = util.dist(x, y, row.e.x, row.e.y)
                        local relx, rely = x - row.e.x, y - row.e.y
                        local n = math.sqrt(relx * relx + rely * rely)
                        if n > 0.01 and (row.fwx ~= 0 or row.fwy ~= 0) then
                            local front = (relx / n) * row.fwx + (rely / n) * row.fwy
                            if front > 0.55 and cd < 4.5 then
                                -- crush line: ahead of a moving crusher
                                rank = rank - 30
                            elseif front <= 0.25 and cd <= myRange + 0.8 and cd >= 2 then
                                -- lateral window exploit: inside our envelope,
                                -- off the motion line — it cannot fire and
                                -- the slow hull must rotate before it can
                                rank = rank + 20
                            elseif front <= 0.25 and cd < row.d then
                                rank = rank + 12 -- lateral approach outside envelope: close the window
                            end
                        elseif cd < row.d and cd <= myRange + 1.5 then
                            rank = rank + 8 -- bearing unknown: closing a moving hull still pays
                        end
                        if cd < 1.6 then rank = rank - 18 end -- hugging a crusher is never a plan
                    end
                end
                -- crushing is free: stepping onto crushable infantry pays
                if info.crusher then
                    for _, e in ipairs(nearby) do
                        if K.targetClass(e)=='inf' then
                            local einfo = K.units[e.type]
                            if not (einfo and einfo.crushable == false) then
                                if util.dist(x, y, e.x, e.y) < 1.5 then rank = rank + 16 end
                            end
                        end
                    end
                end
                -- don't park on top of squadmates
                for _, t in ipairs(s.tanks) do
                    if t.id ~= u.id and util.dist(x, y, t.x, t.y) < 2 then rank = rank - 4 end
                end
                if not step or rank > step then move, step = a, rank end
            end
        end
    end
    if attack and shot > 58 and not hullCommitted and (not step or shot >= step) then
        if attack.target == h.target and (age < 135 or s.frame - h.moved < 64) then return end
        return attack, shot
    end
    if move and step > 43 then return move, step end
end

return tac
