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
    if role == "aircraft" then return plan.goal.x,plan.goal.y,role end
    if info.infantry and u.type==fam.rifle and not plan.committed and util.between(s.mem.home,s.rally)>=28 then
        for _,eng in ipairs(s.units) do
            if eng.type==fam.engineer then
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
    if sqInfo and sqInfo.stance == "defense" then
        local squad = sqInfo.squad or { stance = "defense", ids = {} }
        local gx, gy = sq.squadGoal(squad, s, s.mem, plan)
        return gx, gy, role
    end
    if sqInfo and sqInfo.stance == "harass" then
        local squad = sqInfo.squad or { stance = "harass", ids = {} }
        local gx, gy = sq.squadGoal(squad, s, s.mem, plan)
        return gx, gy, role
    end

    local gx, gy = target.x, target.y
    if role == "flanker" then
        -- Scouting is the first job (human meta: 2-4 dogs out the barracks
        -- straight at the enemy base — the intel is the build-order
        -- classifier everything else keys on). Before any tank mass
        -- exists, dogs range toward the rally/enemy direction instead of
        -- idling at staging. Once tanks exist they revert to screening.
        if not s.center and s.mem.scoutSide == nil then
            -- deterministic split: even ids sweep left, odd ids right.
            -- Push PAST the rally point: arena spawns are mirror-symmetric,
            -- so extending the home->rally vector approximates the enemy
            -- spawn quadrant. The point is map vision, not precision.
            local side = (tonumber((u.id:gsub("%D", ""))) or 1) % 2 == 0 and 1 or -1
            local home = s.mem.home or u
            local dx, dy = util.direction(s.rally.x - home.x, s.rally.y - home.y)
            local ext = util.between(home, s.rally) * 1.6 + 8
            gx, gy = home.x + dx * ext - dy * 10 * side, home.y + dy * ext + dx * 10 * side
            -- A rally is public, not a promise that the opponent spawned
            -- on its axis. Sweep across the far half if the first pass misses.
            if not s.mem.enemy and (h.scoutLeg or util.dist(u.x,u.y,gx,gy) < 6 or s.frame-h.moved > 200) then
                if not h.scoutLeg or s.frame >= h.nextLeg then
                    h.scoutLeg=(h.scoutLeg or 0)%4+1
                    h.nextLeg=s.frame+450
                end
                local lateral=({22,-12,35,-28})[h.scoutLeg]*side
                gx,gy=home.x+dx*ext-dy*lateral,home.y+dy*ext+dx*lateral
            end
            return gx, gy, role
        end
        -- dogs/brutes screen ahead and to the side of the tank mass.
        -- EXCEPT: a single dedicated picket keeps forward observation —
        -- reaction-time math: enemy waves cross the map in ~300 frames,
        -- counter production takes 400+ frames, so a wave first seen at
        -- the perimeter is a wave that arrives before its counter exists.
        -- The picket dog (deterministic: lowest id) patrols the enemy axis
        -- midpoint instead of hugging the tanks.
        if s.center then
            local picket = nil
            for _, t in ipairs(s.units) do
                local ti = K.units[t.type]
                if ti and ti.role == "flanker" then
                    if not picket or t.id < picket then picket = t.id end
                end
            end
            if u.id == picket and s.mem.enemy and not view.closest then
                local home = s.mem.home or u
                local dx, dy = util.direction(s.mem.enemy.x - home.x, s.mem.enemy.y - home.y)
                local mid = util.between(home, s.mem.enemy) * 0.55
                -- weave: alternate sides of the axis so the patrol covers
                -- a band, not a line
                local side = h.side or 1
                gx, gy = home.x + dx * mid - dy * 6 * side, home.y + dy * mid + dx * 6 * side
                return gx, gy, role
            end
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
        -- stay at standoff range behind the brawler line
        local rally = s.center or plan.stage
        local dx, dy = util.direction(plan.goal.x - rally.x, plan.goal.y - rally.y)
        gx, gy = rally.x - dx * 1, rally.y - dy * 1
        -- but when the enemy base is the goal, creep in just enough
    end
    return gx, gy, role
end

-- ------------------------------------------------------------ unit intent
function tac.unitIntent(u, s, plan, fam, sqInfo, focusAlloc)
    local h = s.mem.units[u.id]
    if not h then return end
    local age = s.frame - h.sent
    local orders = s.orders[u.id]
    if not orders or age < 12 then return end

    if h.scoutFrame==s.frame then
        local best,score,intercept
        for _,a in ipairs(orders) do
            if a.kind=='attack' then
                local e=s.enemy[a.target]
                if e and K.engineers[e.type] and
                    (util.between(u,e)<9 or util.between(e,s.mem.home)<16) then intercept=a end
                if e and K.targetClass(e)=='inf' and util.between(u,e)<8 then
                    for _,eng in ipairs(s.units) do
                        if s.engineers[eng.id] and util.between(eng,e)<9 then intercept=intercept or a break end
                    end
                end
            elseif a.kind=='move' then
                local v=util.between(u,h.scoutGoal)-util.dist(a.x,a.y,h.scoutGoal.x,h.scoutGoal.y)
                local visited=h.visits[util.cell(a.x,a.y)]
                if visited and s.frame-visited<180 then v=v-5 end
                if not score or v>score then best,score=a,v end
            end
        end
        if intercept then
            if h.target~=intercept.target or age>100 then return intercept,145 end
        elseif best and (not h.dst or util.between(u,h.dst)<2 or s.frame-h.moved>44 or age>96) then
            return best,136
        end
        return
    end

    -- special modules first
    if s.engineers[u.id] then return lift.walk(u,s,h) end
    if s.medics[u.id] then return repairAI(u, s, plan, orders, h, fam) end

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
                    local harmless = false
                    if e.category == "infantry" and einfo then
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
                    if e.category == "vehicle" or e.category == "aircraft" then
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
                local trigger = threat.category == "infantry" and 100 or 150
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
    local localTanks = 0
    for _, t in ipairs(s.tanks) do
        if t.id ~= u.id and util.dist2(t.x, t.y, u.x, u.y) < 81 then localTanks = localTanks + 1 end
    end
    for _, e in ipairs(s.contacts) do
        local d2 = util.dist2(u.x, u.y, e.x, e.y)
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
    local dog = role == "flanker"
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
    local myRange = (info.range or 5)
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
    -- Wound discipline: raiders are irreplaceable assets (a replacement
    -- tank is 7 minutes of miner income). A vehicle at 40% health does NOT
    -- repair itself — the damage is permanent, and every further hit is
    -- compound loss. "Recently hit and enemy close" is the acute case;
    -- "deep in hostile ground with enemies anywhere near" is the chronic
    -- case — b50's raiders sat damaged at the enemy perimeter for 3000
    -- frames because the 48-frame acute window kept expiring. Persistently
    -- wounded units disengage and hold wide; the harass doctrine is raids,
    -- not sieges.
    local chronicWound = h.hp <= 30 and nearest <= 9
    local wounded = (h.hp <= (flak and 55 or 40) and s.frame - h.hit <= 48 and nearest <= 7)
        or chronicWound
    -- Powered-defense lethality is absolute for raiders: even ONE tesla
    -- outranges a grizzly 8-to-5, and armor cannot siege a powered defense
    -- by harassment. Committed assaults need the higher bar — trading into
    -- the shell is their job. Everyone else: one defense hardpoint in range
    -- is already a killzone.
    local kiteBar = assaulting and 2 or 1
    local kited = armor and outranged >= kiteBar and friends < outranged + 1
    local outgunned = armor and armorSpecNear >= 2 and friends < armorSpecNear * 1.5
    local isolated = armor and danger > math.max(2.5, friends * 1.6) and s.frame - h.hit <= 32

    -- Infantry-vs-armor evasion (b39 endgame): rifle infantry do 15*25%
    -- damage per shot to heavy armor — a rounding error — while tanks crush
    -- them for free. Eight E1s feeding four TNKDs one at a time was the
    -- entire late-game bleed. Infantry that can meaningfully hurt armor
    -- (GGI missiles, flak) fight; small-arms infantry near enemy armor
    -- scatter and let buildings/GGI do the work. TNKDs can't hurt buildings
    -- at all (2%), so standing off costs nothing.
    local smallArms = info.infantry and (info.vs and (info.vs.arm or 0) < 2)
    local armorNear = 0
    if smallArms then
        for _, e in ipairs(nearby) do
            if e.category == "vehicle" and util.between(u, e) <= 7 then
                armorNear = armorNear + 1
            end
        end
    end
    local infFlee = smallArms and armorNear >= 1

    -- squad-level fight-or-flee: use the per-step cached squad verdict when
    -- available (main.lua computes it once); fall back to a fresh evaluation
    -- only if the cache is missing. Never scan per unit.
    local squadFlee = false
    if sqInfo and sqInfo.squad then
        local squadmate = sqInfo.squad
        if squadmate.stance ~= "defense" and nearest < 6 and closest then
            local fight = squadmate.fightVerdict
            if fight == false then squadFlee = true end
        end
    end
    local escape = wounded or isolated or squadFlee or kited or outgunned or infFlee

    local view = { closest = closest, range = nearest, tanks = localTanks, escape = escape }
    local gx, gy = roleGoal(u, s, plan, h, view, fam, sqInfo)

    local movement = (dog or escape or role == "aircraft") and "move" or "attack_move"
    local attack, shot, move, step
    local progress = util.dist(u.x, u.y, gx, gy)
    local inMotion = h.dst and (h.dst.x ~= u.x or h.dst.y ~= u.y)
        and age < 68 and s.frame - h.moved < 24
    local ongoing = h.target and s.enemy[h.target]
    local keepShot = ongoing and util.between(u, ongoing) < (dog and 2.5 or 6.3) and age < 135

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
    -- already within 2.5 cells is one hop from dead. Nothing may move
    -- the tank while a hittable target sits inside weapon range —
    -- fire that actually lands beats crush that never connects.
    local fireTargetNear = false
    if armor and not escape then
        for _, e in ipairs(s.contacts) do
            if e.category ~= "building" then
                local eff = 1
                if e.category == "infantry" then eff = info.vs and info.vs.inf or 1
                elseif e.category == "vehicle" then eff = info.vs and info.vs.arm or 1
                elseif e.category == "aircraft" then eff = info.vs and info.vs.air or 0 end
                if eff > 0 and util.between(u, e) <= (info.range or 5) then
                    fireTargetNear = true
                    break
                end
            end
        end
    end
    if armor and not escape and not fireTargetNear and age >= 30 and nearest <= 2.5 then
        local crush, crushRank
        for _, a in ipairs(orders) do
            if a.kind == "move" and a.x then
                for _, e in ipairs(s.contacts) do
                    if e.category == "infantry" then
                        local einfo = K.units[e.type]
                        if not (einfo and einfo.crushable == false)
                            and util.dist(a.x, a.y, e.x, e.y) < 1.5 then
                            local r = 122 - util.between(u, e) * 2
                            if not crushRank or r > crushRank then crush, crushRank = a, r end
                            break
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
            local airborne = e.category == "aircraft" or e.type == "JUMPJET" or e.type == "COSMO"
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
                -- range and usability gates
                local usable
                if dog then
                    usable = e.category == "infantry" and d <= 15
                        and not (einfo and einfo.crushable == false and e.type ~= "ENGINEER")
                else
                    local myRange = info.range or 5
                    usable = role == "aircraft" or d <= myRange + 1.2 or
                        (e.category == "building" and (plan.committed or sqInfo and sqInfo.stance == "harass"))
                end
                -- effectiveness: don't shoot what we can't hurt
                local eff=K.effect(info,e)
                if eff==0 then usable=false end
                if usable then
                    -- Attack scoring: the candidate already implies the unit
                    -- can shoot this target; prefer close, wounded, in-foothold
                    -- enemies, but never score so low that a legitimate target
                    -- in range loses to a marginal reposition move.
                    local rank = 73 + (eff-1)*5 + (100 - (e.health or 100)) * 0.24 - d * 1.2
                    if d <= (info.range or 5) then rank = rank + 10 end -- in-range bonus
                    -- focus-fire: prefer squad-committed or weakest-in-range targets
                    if focusAlloc then
                        local committed = focusAlloc[e.id] or 0
                        if committed > 0 and committed < 60 then
                            rank = rank + 10  -- pile onto a half-killed target
                        end
                    end
                    if dog then
                        rank = rank + 28
                        if einfo and einfo.crushable == false then rank = rank - 40 end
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
                        -- (GGI deployed, conscript-flak analogs). AP shells
                        -- hurt all infantry equally poorly (25%), so shells
                        -- go to the threat; rifles (E1) are crush bait and
                        -- the LAST thing worth a shot.
                        if e.category == "infantry" then
                            if e.type == "GGI" or e.type == "FLAKT" then
                                rank = rank + 34
                            elseif e.type == "E1" or e.type == "E2" then
                                rank = rank - 14
                            end
                        end
                        if binfo then
                            local kv = K.killValue[e.type]
                            if kv then rank = rank + math.min(16, kv * 0.5) end
                            if binfo.kind == "defense" then rank = rank + 10 end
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
                        rank = rank + (e.category == "aircraft" and 29 or e.category == "infantry" and 18 or -26)
                    elseif role == "artillery" then
                        -- artillery loves buildings, hates mobile things close by
                        rank = rank + (e.category == "building" and 26 or -20)
                        if binfo then
                            local kv = K.killValue[e.type]
                            if kv then rank = rank + math.min(20, kv * 0.6) end
                        end
                    end
                    -- Intercept capture attempts before they reach our yard.
                    if K.engineers[e.type]
                        and s.mem.home and util.between(e,s.mem.home) < 20 then rank=rank+55 end
                    if ongoing and e.id == ongoing.id and age < 135 then rank = rank + 14 end
                    if keepShot and e.id ~= ongoing.id and (ongoing.health or 100) < 40 then rank = rank - 24 end
                    if not shot or rank > shot then attack, shot = a, rank end
                end
            end
        elseif a.kind == movement and a.x then
            -- Free-fire discipline: units auto-acquire and shoot targets in
            -- weapon range WITHOUT orders. Every move command resets the
            -- scan cycle — b42's raid tanks danced move/attack for 900
            -- frames at 5 cells from an enemy miner and it walked away at
            -- 55% health. While any hittable enemy sits inside the envelope,
            -- movement is violence against our own DPS: hold position and
            -- let the auto-scan do its work. (Attack orders are still
            -- issued above — they focus fire; movement is what starves it.)
            local targetInRange = false
            if not escape and not dog then
                for _, e in ipairs(nearby) do
                    local eff=K.effect(info,e)
                    if eff > 0 and util.between(u, e) <= (info.range or 5) then
                        targetInRange = true
                        break
                    end
                end
            end
            if escape or (not inMotion and not keepShot and age >= 24 and not targetInRange) then
                local x, y = a.x, a.y
                local gain = progress - util.dist(x, y, gx, gy)
                -- Pursuit discipline: an unarmed or hittable enemy just
                -- outside the envelope is worth closing on — a miner at 5.4
                -- cells is two frames of movement away from dying, while
                -- the squad goal will still be there afterward. Only for
                -- targets we can actually hurt, and never at the cost of
                -- walking into the defensive envelope (that's the kiting
                -- trap the outranged rule already guards).
                if not escape and not dog then
                    for _, e in ipairs(nearby) do
                        local einfo2 = K.units[e.type]
                        if einfo2 and einfo2.role == "miner" then
                            local d = util.between(u, e)
                            if d <= (info.range or 5) + 2.5 then
                                local closing = d - util.dist(x, y, e.x, e.y)
                                if closing > 0.5 then
                                    gain = gain + closing * 3
                                end
                            end
                        end
                    end
                end
                -- Arrival discipline: near the goal a unit should HOLD, not
                -- jitter. One-cell shuffles (gain<=1.5) cost an order slot,
                -- reset the attack scan, and ping-pong forever against the
                -- visits penalty (observed: units oscillating 1-2 cells for
                -- thousands of frames around the staging area).
                local trivial = not escape and gain <= 1.5 and progress < 7
                -- Destination hysteresis: re-issuing attack_move resets the
                -- unit's pathing and scan cycle. If the candidate lands near
                -- the currently ordered destination and the previous order
                -- is still fresh, it is the same order with extra steps —
                -- refuse it outright.
                if not escape and h.dst and age < 96
                    and util.dist(x, y, h.dst.x, h.dst.y) < 3 then
                    trivial = true
                end
                local rank = 34 + gain * 4.8 + math.min(18, age * 0.12)
                if trivial then rank = -100 end
                local visited = h.visits[util.cell(x, y)]
                if visited and s.frame - visited < 155 then rank = rank - 21 end
                if escape and closest then
                    local away = 1000
                    for _, e in ipairs(nearby) do away = math.min(away, util.dist(x, y, e.x, e.y)) end
                    rank = 64 + (away - nearest) * 13 + math.min(12, age * 0.1)
                    if away <= nearest + 0.5 then rank = rank - 45 end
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
                -- crushing is free: stepping onto crushable infantry pays
                if info.crusher then
                    for _, e in ipairs(nearby) do
                        if e.category == "infantry" then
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
    if attack and shot > 58 and (not step or shot >= step) then
        if attack.target == h.target and age < 135 then return end
        return attack, shot
    end
    if move and step > 43 then return move, step end
end

return tac
