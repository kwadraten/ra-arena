-- lib.ops: opponent modeling and target selection intelligence.
--
-- Answers:
--  * what is this enemy building worth destroying (deprivation model)
--  * should we hit power plants to blackout defenses, or hit the defenses?
--  * is there an attack window (enemy wave just left / enemy army elsewhere)
--  * what threat types should production prepare for (air, heavy armor)

local util = require("lib.util")
local K = require("lib.knowledge")
local solver = require('lib.solver')
local world = require('lib.world')
local mission = require('lib.mission')

local ops = {}

-- Spatial districts use only current contacts and remembered building cells.
-- Owner identity is deliberately unnecessary: adjacent allies still form one
-- defensive position, while isolated bases can be defeated separately.
local function districts(s, mem, cachedOnly)
    if s.frame < 6000 then return end
    local cores = {}
    for _, e in ipairs(s.contacts) do
        if (K.bldgs[e.type] or {}).kind == 'conyard' then cores[#cores+1] = e end
    end
    if #cores >= 2 then mem.multiFront = true end
    if not mem.multiFront then return end
    local current=mem.campaign
    if cachedOnly and not current then
        local origin=s.center or mem.home or s.rally
        local distance
        for _,c in ipairs(cores) do
            local d=util.dist2(c.x,c.y,origin.x,origin.y)
            if not distance or d<distance then current,distance=c,d end
        end
    end
    if current and (cachedOnly or s.frame < (mem.campaignSurvey or 0)) then
        local z={x=current.x,y=current.y,contacts={},buildings={}}
        for _, e in ipairs(s.contacts) do
            if util.dist2(e.x,e.y,z.x,z.y)<=18*18 then
                z.contacts[#z.contacts+1]=e
                if e.category=='building' then z.buildings[util.cell(e.x,e.y)]=e end
            end
        end
        if next(z.buildings) then s.campaign=z; return end
    end
    if cachedOnly then return end
    mem.campaignSurvey=s.frame+640
    local zones = {}
    local function seed(p)
        for _, z in ipairs(zones) do if (p.x-z.x)^2+(p.y-z.y)^2<144 then return end end
        if #zones < 16 then zones[#zones+1]={x=p.x,y=p.y,contacts={},buildings={},force=0,value=0} end
    end
    if mem.campaign then seed(mem.campaign) end
    for _, e in ipairs(cores) do seed(e) end
    for _, e in ipairs(s.contacts) do
        if e.category=='building' then
            local nearest=math.huge
            for _, z in ipairs(zones) do nearest=math.min(nearest,(e.x-z.x)^2+(e.y-z.y)^2) end
            if nearest>18*18 then seed(e) end
        end
    end
    for _, e in ipairs(s.contacts) do
        local zone, distance
        for _, z in ipairs(zones) do
            local dx,dy=e.x-z.x,e.y-z.y
            local d=dx*dx+dy*dy
            if not distance or d<distance then zone,distance=z,d end
        end
        if zone and distance<=26*26 then
            zone.contacts[#zone.contacts+1]=e
            local bi,ui,st=K.bldgs[e.type],K.units[e.type],solver.stats[e.type]
            if e.category=='building' then
                zone.buildings[util.cell(e.x,e.y)]=e
                zone.value=zone.value+(K.killValue[e.type] or 8)
            end
            if st and not (ui and (ui.role=='miner' or ui.role=='agent')) then
                zone.force=zone.force+math.sqrt(st.hp*math.max(st.dps.arm,st.dps.inf)) / 200
                    *((e.health or 100)/100)
            end
        end
    end
    local best, score
    for _, z in ipairs(zones) do
        if next(z.buildings) then
            local distance=util.between(z,s.center or mem.home or s.rally)
            local v=40-distance*.9-z.force*1.5+math.min(12,z.value*.05)
            if mem.campaign and util.between(z,mem.campaign)<2 then v=v+24 end
            if not score or v>score then best,score=z,v end
        end
    end
    s.campaign=best
    mem.campaign=best and {x=best.x,y=best.y} or nil
end

-- Count currently visible enemy buildings by kind; remembered buildings
-- (fogged but stationary) still count unless re-observed destroyed.
local function enemyBldgCounts(s, mem)
    local counts = {}
    local seen = {}
    for _, e in ipairs(s.contacts) do
        if e.category == "building" then
            counts[e.type] = (counts[e.type] or 0) + 1
            seen[util.cell(e.x, e.y)] = true
        end
    end
    for key, rec in pairs(mem.enemyBldgs) do
        if not seen[key] and s.frame - rec.frame < 3000 then
            counts[rec.type] = (counts[rec.type] or 0) + 1
        end
    end
    return counts
end

-- Estimated enemy powered-defense and power-plant situation.
local function powerSituation(counts)
    local poweredDefense, plants = 0, 0
    for t, n in pairs(counts) do
        local info = K.bldgs[t]
        if info then
            if info.kind == "defense" and info.powered then poweredDefense = poweredDefense + n end
            if info.kind == "power" then plants = plants + n end
        end
    end
    return poweredDefense, plants
end

-- Deprivation score for one enemy building contact `e`.
-- Higher = better target, including travel from the current force.
function ops.buildingScore(e, s, mem)
    local rival=s.rivals and s.rivals[e.owner]
    local counts = rival and rival.counts or mem._enemyBldgCounts
    local base = K.killValue[e.type] or 8
    local score = base
    local info = K.bldgs[e.type]

    if info then
        -- Last-of-a-kind production buildings are worth far more:
        -- killing the only war factory cancels vehicle production outright.
        if info.kind == "production" and counts[e.type] == 1 then
            score = score + 14
        end
        -- Depot: MCV prerequisite + free repairs.
        if info.kind == "repair" and counts[e.type] == 1 then
            score = score + 8
        end
        -- Power plants: only valuable when the payoff is a blackout.
        -- Payoff = powered defenses offline + slowed production + radar down.
        -- If the enemy has powered defenses and few plants, each plant is
        -- a lever; with many plants or no powered defenses, low value.
        if info.kind == "power" then
            local pd, plants = mem.poweredDefenses, mem.powerPlants
            if rival then pd,plants=powerSituation(counts) end
            if pd >= 2 and plants <= 3 then
                score = 47 + math.min(6,pd) * 3 - plants * 2
            elseif pd >= 1 and plants <= 2 then
                score = 20
            else
                score = 8  -- many plants: hopeless, or nothing to shut down
            end
        end
        -- Powered defenses: killing the unit itself when blacking out is
        -- infeasible (too many plants) -> stays high; otherwise slightly lower.
        if info.kind == "defense" and info.powered then
            local pd, plants = mem.poweredDefenses, mem.powerPlants
            if rival then pd,plants=powerSituation(counts) end
            if plants <= 2 and pd >= 2 then
                score = score - 8  -- blackout will handle them; hit plants
            end
        end
        -- Refinery: attrition only. Value decays vs strong static play; keep
        -- decent early. Depots/factories beat it late.
    end

    -- Distance penalty: farther targets cost travel time.
    local from = s.center or s.rally or mem.home or { x = 0, y = 0 }
    score = score - util.between(e, from) * 0.55

    return score
end

-- Is the enemy in an attack-lull? Track contacts near our base to timestamp
-- waves; a window opens ~TeamDelays(2000 frames worst case) after a wave.
function ops.attackWindow(s, mem)
    -- Heuristic: no fresh wave evidence in the last ~40% of a team cycle.
    local lastWave = mem.waves[#mem.waves]
    if not lastWave then return true end  -- nothing seen yet: free rein early
    local since = s.frame - lastWave
    return since > 700 and since < 2600
end

-- Register an enemy contact near our home as wave evidence.
function ops.noteThreats(s, mem)
    local home = mem.home
    if not home then return end
    for _, e in ipairs(s.contacts) do
        if e.category ~= "building" and util.between(e, home) < 20 then
            local last = mem.waves[#mem.waves]
            if not last or s.frame - last > 400 then
                mem.waves[#mem.waves + 1] = s.frame
            end
            break
        end
    end
end

-- Threat profile for production planning.
function ops.threatProfile(s, mem)
    local air = s.air
    local heavy = 0
    local arty = 0
    for _, e in ipairs(s.contacts) do
        if e.type == "APOC" or e.type == "MIND" or e.type == "BFRT" then heavy = heavy + 1 end
        if e.type == "V3" or e.type == "SREF" or e.type == "MAGG" or e.type == "ZEP" then arty = arty + 1 end
        if e.type == "ZEP" or e.type == "DISK" or e.type == "BPLN" or e.type == "BEAG" then air = air + 2 end
    end
    return { air = air, heavy = heavy, artillery = arty, foot = s.foot }
end

function ops.survey(s,mem,api)
    if api and api.players then world.observe(s,mem,api.players()) end
    mem.hasRosterFront=mission.front(s,mem)
end

-- Called after state.fold. On massive maps the seat survey runs in a separate
-- slice. Rebind contacts to this observation; never cache a contact alias.
function ops.update(s, mem, cachedOnly, api)
    if api then ops.survey(s,mem,api) end
    if not mem.hasRosterFront then districts(s,mem,cachedOnly)
    elseif not api and mem.campaign then
        local c=mem.campaign
        local contacts,buildings={},{}
        local visible=false
        for _,e in ipairs(s.contacts) do
            if e.owner==c.owner then
                contacts[#contacts+1]=e
                if c.mobile or e.category=='building' then visible=true end
            end
        end
        for k,b in pairs(mem.enemyBldgs) do if b.owner==c.owner then buildings[k]=b end end
        s.campaign={x=c.x,y=c.y,owner=c.owner,contacts=contacts,buildings=buildings,mobile=c.mobile}
        s.currentRival={visible=visible,force=c.force,cell=c.cell,mobile=c.mobile}
    end
    mem._enemyBldgCounts = enemyBldgCounts(s, mem)
    mem.poweredDefenses,mem.powerPlants = powerSituation(mem._enemyBldgCounts)
    ops.noteThreats(s, mem)
    -- Track the bulk of the visible enemy army for avoidance/engagement.
    local bx, by, n = 0, 0, 0
    for _, e in ipairs(s.contacts) do
        if e.category ~= "building" then
            bx, by, n = bx + e.x, by + e.y, n + 1
        end
    end
    if n >= 3 then
        mem.enemyMain = { x = bx / n, y = by / n, frame = s.frame, count = n }
    end
end

return ops
