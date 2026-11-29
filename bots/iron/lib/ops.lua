-- lib.ops: opponent modeling and target selection intelligence.
--
-- Answers:
--  * what is this enemy building worth destroying (deprivation model)
--  * should we hit power plants to blackout defenses, or hit the defenses?
--  * is there an attack window (enemy wave just left / enemy army elsewhere)
--  * what threat types should production prepare for (air, heavy armor)

local util = require("lib.util")
local K = require("lib.knowledge")

local ops = {}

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
-- Higher = better target. `plan.cannon` used for range-from-threat analysis.
function ops.buildingScore(e, s, mem, plan)
    local counts = mem._enemyBldgCounts
    if not counts then
        counts = enemyBldgCounts(s, mem)
        mem._enemyBldgCounts = counts
    end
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
            local pd, plants = powerSituation(counts)
            if pd >= 2 and plants <= 3 then
                score = 26 + pd * 3 - plants * 2
            elseif pd >= 1 and plants <= 2 then
                score = 20
            else
                score = 8  -- many plants: hopeless, or nothing to shut down
            end
        end
        -- Powered defenses: killing the unit itself when blacking out is
        -- infeasible (too many plants) -> stays high; otherwise slightly lower.
        if info.kind == "defense" and info.powered then
            local pd, plants = powerSituation(counts)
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

    -- Threat proximity: buildings adjacent to powered defenses are risky.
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

-- Called once per step after state.fold: refresh derived opponent state.
function ops.update(s, mem)
    mem._enemyBldgCounts = enemyBldgCounts(s, mem)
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
