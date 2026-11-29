-- lib.squad: army-level coordination.
--
-- The arbiter can still issue only one order per step, so squads do not move
-- units directly. They decide, per unit: stance (engage/hold/retreat/rally),
-- a squad goal position, and focus-fire bookkeeping shared across the squad.
-- The tactical layer turns that into scored candidate orders.
--
-- Squads:
--   assault  main push group, formed when the idle pool reaches threshold
--   defense  units held back or recalled when threats near home
--   harass   small fast detachment for miners/economy harassment (optional)
--
-- Membership is recomputed cheaply every step; squads are logical, not
-- permanent rosters, but sticky enough to keep coherence.

local util = require("lib.util")
local K = require("lib.knowledge")

local squad = {}

-- Coarse combat strength: hp-scaled unit power. Not exact DPS; tuned tiers.
local function unitPower(u, mem)
    local info = K.units[u.type]
    local hp = (u.health or 100) / 100
    local base
    if not info then
        base = 1.2
    elseif info.role == "brawler" then
        base = info.cost / 550 -- grizzly ~1.27, rhino ~1.64, apoc ~3.2
    elseif info.role == "aa" then
        base = 0.7
    elseif info.role == "aircraft" then
        base = info.cost / 500 -- orca ~2.4: each sortie is a tank-kill load
    elseif info.role == "artillery" then
        base = 0.9
    elseif info.role == "flanker" then
        base = 0.5
    elseif info.infantry then
        base = 0.35
    else
        base = 0.6
    end
    return base * (0.35 + 0.65 * hp)  -- damaged units still shoot
end

squad.unitPower = unitPower

-- Estimate power of a group of enemy contacts within radius of a point.
function squad.enemyPowerAt(s, x, y, radius)
    local total = 0
    local r2 = radius * radius
    for _, e in ipairs(s.contacts) do
        local info = K.units[e.type]
        local d2 = util.dist2(x, y, e.x, e.y)
        if e.category ~= "building" and d2 <= r2 then
            local p
            if info and info.role == "brawler" then p = info.cost / 550
            elseif info and info.role == "flanker" then p = 0.5
            elseif e.category == "infantry" then p = 0.15 -- rifles barely tickle armor
            elseif e.category == "aircraft" then p = 1.0
            else p = 0.9 end
            total = total + p * ((e.health or 100) / 100)
        elseif e.category == "building" and d2 <= r2 then
            -- static defenses hurt; weight powered/base defenses
            local binfo = K.bldgs[e.type]
            if binfo and binfo.kind == "defense" then
                total = total + (binfo.powered and 2.2 or 1.2)
            end
        end
    end
    return total
end

function squad.armyPower(ids, s, mem)
    local total = 0
    for _, id in ipairs(ids) do
        local u = s.own[id]
        if u then total = total + unitPower(u, mem) end
    end
    return total
end

-- Fight-or-flee: compare weighted power at the engagement point.
-- stance: "assault" (balanced), "harass" (only sure wins), "defense" (fight).
function squad.shouldFight(ids, s, mem, x, y, stance)
    local own = squad.armyPower(ids, s, mem)
    local enemy = squad.enemyPowerAt(s, x, y, 14)
    if enemy <= 0.01 then return true end
    -- Static defense weight: fighting near our own defensive buildings is
    -- force multiplication — the tower/cannon/pillbox deals damage and soaks
    -- return fire (user doctrine: retreat INTO the defense line). Defenders
    -- counting their cover correctly stand and fight in situations that are
    -- hopeless in the open field.
    local cover = 0
    if mem.home then
        for _, b in ipairs(s.buildings or {}) do
            local binfo = K.bldgs[b.type]
            if binfo and binfo.kind == "defense" then
                local d = util.dist(x, y, b.x, b.y)
                if d <= 10 then cover = cover + (binfo.powered and 2.2 or 1.2) end
            end
        end
    end
    own = own + cover
    local ratio = own / enemy
    -- Defense stands ground: there is nowhere to retreat TO when the enemy
    -- is inside the perimeter — fleeing just yields the base. The stance
    -- only gates HOW aggressively units reposition, never whether they shoot.
    if stance == "defense" then return true end
    if stance == "harass" then return ratio > 1.7 end
    -- Assault needs a real edge, not a coin flip: attackers fight on the
    -- enemy's ground, in repair range, against reinforced positions. b40:
    -- 1v1 tank trades vs TNKDs are 3:1 losses by retail math — even
    -- "even" fights bleed us dry. Attacking without superiority is how
    -- raids become donations.
    return ratio > 1.45
end

local function threatsNearHome(s, mem)
    local home = mem.home
    if not home then return false end
    for _, e in ipairs(s.contacts) do
        if e.category ~= "building" and util.between(e, home) < 24 then
            return true
        end
    end
    return false
end

-- Partition combat units into squads. Returns squads table:
--   { assault = {ids, goal, stance}, defense = {...}, harass = {...} }
-- Roles assigned per unit memory for the tactical layer.
function squad.assign(s, mem, plan)
    local fam = mem.faction
    if not fam then return nil end
    local idle, defenders = {}, {}
    local roles = { brawler = true, flanker = true, artillery = true, aa = true, aircraft = true }
    local threats = threatsNearHome(s, mem)

    -- Threat composition matters more than threat presence. Infantry
    -- threats are dog/pillbox work — dogs kill rifles outright and cost a
    -- seventh of a tank; spending tank-guard slots on infantry raids is
    -- exactly the misallocation that keeps the offense piecemeal (b41: two
    -- GGIs walking the map vacuumed all three tanks into defense, and the
    -- "assault" was one lonely tank feeding itself to their base).
    -- Vehicles/aircraft are what tanks exist to fight.
    local armorThreat = false
    for _, e in ipairs(s.contacts) do
        if e.category == "vehicle" or e.category == "aircraft" then
            if mem.home and util.between(e, mem.home) < 24 then
                armorThreat = true
                break
            end
        end
    end

    for _, u in ipairs(s.units) do
        local h = mem.units[u.id]
        local info = K.units[u.type]
        if h and info and roles[info.role] then
            h.role = info.role
            -- keep a small home guard only against armor/air threats, and
            -- prefer infantry defenders (GGI counter armor; rifles sponge).
            -- Tanks guard only when nothing cheaper can.
            -- GGI-tier anti-armor infantry are PERMANENT ore-line pickets:
            -- they are too slow to raid, useless in reserve, and the only
            -- cheap hard-counter to armor specialists in the game. Whether
            -- or not a threat is visible, the first two belong on the ore
            -- line — the picket positioning in squadGoal does the rest.
            local aaInfantry = info.infantry and info.vs and (info.vs.arm or 0) >= 2
            if aaInfantry and #defenders < 2 then
                defenders[#defenders + 1] = u.id
            elseif threats and #defenders < 3 and info.role == "brawler" then
                -- Infantry defenders answer any threat (GGI is the armor
                -- counter, rifles sponge); tanks only stand guard against
                -- vehicle/air threats — their armor-piercing shells are
                -- wasted on rifles and every tank on guard duty is a tank
                -- not raiding.
                if info.infantry or armorThreat then
                    defenders[#defenders + 1] = u.id
                else
                    idle[#idle + 1] = u.id
                end
            else
                idle[#idle + 1] = u.id
            end
        end
    end

    local squads = { defense = { ids = defenders, stance = "defense" } }
    -- Harass doctrine (human meta: ore-field harassment is THE win
    -- condition — kill 1-2 miners, retreat when reinforcements come).
    -- A small detachment of fast brawlers raids the enemy ore line as soon
    -- as THREE tanks exist: waiting for four-plus wastes the only window
    -- where our economy is still comparable. Income math is brutal: our
    -- best case is ~0.9 c/frame vs their cheat economy, so trading is
    -- losing — only killing THEIR income changes the game. The harass
    -- squad splits off the fastest idle brawlers once the home guard is
    -- assigned; dogs are too fragile and infantry too slow for the job.
    local harass, pool = {}, {}
    -- Keep the main armor group together through the first engagement.
    -- Split off raiders only when there is a recently sighted miner, not
    -- merely a remembered building somewhere behind static defenses.
    local canRaid = mem.enemyOre and s.frame-mem.enemyOre.frame<500 and #s.tanks>=4
    for _, id in ipairs(idle) do
        local u = s.own[id]
        local info = u and K.units[u.type]
        -- speed is irrelevant: miners don't dodge, and the retreat verdict
        -- is what keeps the raiders alive. Grizzlies (med speed) were
        -- filtered out by a fast-only gate that made the entire harass
        -- doctrine dead code (b38: zero harass squads ever formed).
        if canRaid and #harass < 3 and info and info.role == "brawler"
            and not info.infantry then
            harass[#harass + 1] = id
        elseif canRaid and info and info.role == "aircraft" then
            -- aircraft always raid: they are fast, immune to the armor
            -- specialists' anti-armor-only cannons, and their entire value
            -- is ordinance delivered onto the enemy. Cap 4 in the wing.
            if #harass < 4 then
                harass[#harass + 1] = id
            else
                pool[#pool + 1] = id
            end
        else
            pool[#pool + 1] = id
        end
    end
    -- Aircraft raid solo: ground cohesion rules don't apply to a unit the
    -- enemy literally cannot shoot at. Ground raiders still need a pair.
    local groundRaiders, airRaiders = 0, 0
    for _, id in ipairs(harass) do
        local info = s.own[id] and K.units[s.own[id].type]
        if info and info.role == "aircraft" then airRaiders = airRaiders + 1
        else groundRaiders = groundRaiders + 1 end
    end
    if (groundRaiders >= 2 or airRaiders >= 1) and not threats then
        squads.harass = { ids = harass, stance = "harass" }
    else
        for _, id in ipairs(harass) do pool[#pool + 1] = id end
    end
    -- Assault only when massed: no piecemeal feeding.
    local threshold = 4
    local power = squad.armyPower(pool, s, mem)
    if #pool >= threshold or power >= 5.5 or (plan and plan.committed) then
        squads.assault = { ids = pool, stance = "assault" }
    else
        squads.reserve = { ids = pool, stance = "reserve" }
    end
    return squads
end

-- Squad-level goal: where should this squad's units head?
-- assault: strategic goal (focus building or rally push) unless fight says flee
-- reserve: staging area between home and rally
function squad.squadGoal(sq, s, mem, plan)
    if sq.stance == "defense" then
        local home = mem.home or s.rally
        -- intercept the closest threat to home
        local close, cd = nil, math.huge
        for _, e in ipairs(s.contacts) do
            if e.category ~= "building" and home then
                local d = util.between(e, home)
                if d < cd then close, cd = e, d end
            end
        end
        -- Pillbox cover doctrine (user review): the defense structure soaks
        -- damage and blocks the path — tanks fight BEHIND it, not in front
        -- of it and not chasing into the open. When a base-defense building
        -- sits near the threat axis, defenders hold one cell behind it on
        -- the home side. Chasing is reserved for the assault squad.
        if close then
            local cover, coverd = nil, math.huge
            local fam = mem.faction
            local bd = fam and fam.baseDefense
            for _, b in ipairs(s.buildings or {}) do
                if bd and b.type == bd then
                    local d = util.between(b, close)
                    if d < coverd then cover, coverd = b, d end
                end
            end
            if cover and coverd <= 10 then
                local dx, dy = util.direction(home.x - cover.x, home.y - cover.y)
                return cover.x + dx * 3, cover.y + dy * 3
            end
            -- Engagement-range discipline: defenders should advance to the
            -- edge of their weapon envelope, not the enemy's position.
            -- b29: GGIs defending the ore camp piled ON the TNKDs' location
            -- in the goal calculation, then stalled in no-man's-land — the
            -- move candidates 5 cells out never reached missile range and
            -- the arrival discipline killed every shuffle. Infantry counter
            -- units outrange armor specialists (GGI 8 vs TNKD 5): the goal
            -- is exactly range minus one, close enough to fire, far enough
            -- that the enemy must close through our shots.
            local range = 5
            for _, id in ipairs(sq.ids or {}) do
                local mu = s.own[id]
                local mi = mu and K.units[mu.type]
                if mi and (mi.range or 5) > range then range = mi.range end
            end
            local dx, dy = util.direction(close.x - home.x, close.y - home.y)
            -- Ore-retake doctrine: an enemy CAMPING the ore line is not a
            -- threat that comes to you — it is a siege of your income.
            -- Standing at weapons-range of the enemy position waiting for
            -- them to advance is exactly what they want (b30: GGIs held 12
            -- cells off a TNKD camp for 2000 frames, miners starved). When
            -- the threat sits near the ore centroid, defenders move ONTO
            -- firing positions: the counter-units outrange them and the
            -- campers either die or withdraw.
            local standoff = math.max(0, range - 1)
            if mem.oreCentroid and util.between(close, mem.oreCentroid) <= 10 then
                standoff = math.max(0, range - 2)
            end
            return close.x - dx * standoff, close.y - dy * standoff
        end
        -- Ore-line picket (reaction-time math): the ore field is the war's
        -- front line — TNKDs can't hurt buildings, so the siege target is
        -- always the miners. A defense squad idling at home reacts to a
        -- wave only after it crosses the perimeter; stationed AT the ore
        -- centroid it meets the same wave 300-500 frames earlier, which is
        -- the difference between miners escaping behind the counter-force
        -- and miners dying in the open. No visible threat means quiet —
        -- and quiet is when the picket matters most.
        if mem.oreCentroid then
            return mem.oreCentroid.x, mem.oreCentroid.y
        end
        return home.x, home.y
    end
    if sq.stance == "reserve" then
        return plan.stage.x, plan.stage.y
    end
    if sq.stance == "harass" then
        -- Cohesion discipline (piecemeal-feeding autopsy, b50): tanks
        -- trickled off the factory assembly line and walked the enemy ore
        -- line ONE AT A TIME — each arriving alone against deployed GGI,
        -- dying for nothing. The raid only works as a burst: enemy chrono
        -- miners teleport home at low health, so sustained single-tank DPS
        -- never converts — only a 3-tank alpha kills a miner before the
        -- recall. Until the squad is within 9 cells of its own centroid,
        -- its goal is the staging point, not the front. Arriving together
        -- IS the mission.
        local cx, cy, n = 0, 0, 0
        for _, id in ipairs(sq.ids or {}) do
            local mu = s.own[id]
            if mu then cx, cy, n = cx + mu.x, cy + mu.y, n + 1 end
        end
        if n > 0 then
            cx, cy = cx / n, cy / n
            local spread = 0
            for _, id in ipairs(sq.ids or {}) do
                local mu = s.own[id]
                if mu then spread = math.max(spread, util.dist(mu.x, mu.y, cx, cy)) end
            end
            local staged = plan.stage and util.dist(cx, cy, plan.stage.x, plan.stage.y) < 10
            if spread > 7 and not staged then
                if plan.stage then return plan.stage.x, plan.stage.y end
                return cx, cy
            end
        end
        -- Hit the ore line, not the base: miners are unarmed income, and
        -- the raid fails the moment defenders mass — the fight-verdict
        -- ratio for harass (1.7) turns the squad home long before that.
        if mem.enemyOre and s.frame - mem.enemyOre.frame < 500 then
            return mem.enemyOre.x, mem.enemyOre.y
        end
        -- raid intel too stale or never gathered: the ore fields are near
        -- the enemy base, so pushing at the base still crosses the income.
        if mem.enemy then return mem.enemy.x, mem.enemy.y end
        return plan.goal.x, plan.goal.y
    end
    return plan.goal.x, plan.goal.y
end

-- Cohesion helper: is `u` ahead of the squad centroid along the goal vector?
function squad.aheadOfSquad(u, ids, s, gx, gy)
    local cx, cy, n = 0, 0, 0
    for _, id in ipairs(ids) do
        local m = s.own[id]
        if m then cx, cy, n = cx + m.x, cy + m.y, n + 1 end
    end
    if n < 3 then return false end
    cx, cy = cx / n, cy / n
    local dx, dy = util.direction(gx - cx, gy - cy)
    local ahead = (u.x - cx) * dx + (u.y - cy) * dy
    return ahead > 6
end

-- Focus-fire bookkeeping: per step, squad units register their target.
-- Tactical layer consults this to avoid overkill and pick weakest-in-range.
function squad.pickFocusTarget(candidates, alloc)
    -- candidates: array of {action, enemy, dpsEff, dist}; alloc: enemyId -> committed damage
    local best, bs
    for _, c in ipairs(candidates) do
        local e = c.enemy
        local hp = (e.health or 100)
        local committed = alloc[e.id] or 0
        local remHp = hp - committed
        if remHp > 5 then
            -- prefer: nearly dead (secure kill), then high threat-to-kill-cost ratio
            local score = (100 - remHp) * 0.5 + c.dpsEff * 30 - c.dist * 1.5
            if c.isWeakest then score = score + 12 end
            if not bs or score > bs then best, bs = c, score end
        end
    end
    return best
end

return squad
