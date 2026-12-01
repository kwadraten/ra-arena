local K = require('lib.knowledge')
local U = require('lib.util')

local C = {}

-- Secure local income and a screen before paying for the next tech tier.
-- This is the opening for crowded games with several reachable oil sites.
function C.opening(s, mem, fam, plan, savingFor, savingGoal, surplus)
    if not mem.contested or not s.yard or s.frame >= 10500 then return savingFor, savingGoal end
    local function have(t) return s.count[t] or 0 end
    local function stock(t) return have(t) + (s.queued[t] or 0) end
    local function prioritize(t, priority, reserve)
        if not t or not s.offered[t] then return end
        local info = K.units[t] or K.bldgs[t]
        plan[t] = {priority, info.cost + (reserve or 0)}
    end

    local home = mem.home or s.yard
    local localOil = 0
    for _, site in pairs(mem.sites) do
        if site.type == 'CAOILD' and site.owner == 'neutral' and site.alias and site.risk < 48
            and U.between(home, site) <= (s.frame < 2200 and 32 or 23) then
            localOil = localOil + 1
        end
    end
    local oils = have('CAOILD')
    local threat = s.homeThreat
    local armor = #s.tanks
    local rifles = have(fam.rifle)
    local screen = armor + 0.4 * rifles
    local oilOnly = s.oilEconomy or s.oilSurveyed
    local reserve = oilOnly and oils == 0 and localOil > 0 and stock(fam.engineer) == 0 and 500 or 0
    local guard = threat.rawCount >= 4 or threat.military >= 2
    local protected = s.agenda.protect

    if stock(fam.barracks) == 0 then
        prioritize(fam.barracks, 151)
        if s.offered[fam.barracks] then
            plan[fam.refinery] = nil
            savingFor, savingGoal = fam.barracks, K.bldgs[fam.barracks].cost
        end
    end
    if have(fam.barracks) > 0 then
        local engineers = math.min(localOil, s.frame < 3200 and 3 or 1)
        if guard and oils > 0 then engineers = math.min(engineers, 1) end
        if stock(fam.engineer) < engineers then prioritize(fam.engineer, 150) end
        if engineers > 0 and oils == 0 then protected[fam.engineer] = true end
        if threat.intruders > 0 and stock(fam.dog) < 2 then
            prioritize(fam.dog, 152)
            protected[fam.dog] = true
        end
        if stock(fam.rifle) < (guard and 6 or 3) and (not guard or rifles < 3 or armor < 3) then
            prioritize(fam.rifle, guard and 147 or 134, reserve)
            if guard then protected[fam.rifle] = true end
        end
        if fam.aaInf and stock(fam.aaInf) < math.min(5, math.ceil((threat.air + threat.armor) / 2))
            and (threat.air > 0 or mem.faction == K.factions.allied) then
            prioritize(fam.aaInf, 146, reserve)
        end
        local cover = 0
        for _, b in ipairs(s.buildings) do
            if b.type == fam.baseDefense and U.between(b, home) < 12 then cover = cover + 1 end
        end
        local defense = K.bldgs[fam.baseDefense]
        local desired = (guard or threat.intruders > 0) and 2 or 1
        if cover < desired and (s.queued[fam.baseDefense] or 0) == 0 then
            if surplus + defense.power >= 0 then prioritize(fam.baseDefense, guard and 150 or 136, reserve)
            elseif guard then prioritize(fam.power, 150, reserve) end
        end
    end
    if oilOnly then
        plan[fam.miner] = nil
        if savingFor == fam.miner then savingFor, savingGoal = nil, 0 end
    elseif have(fam.factory) > 0 and not guard and stock(fam.miner) < 3 and mem.faction ~= K.factions.yuri then
        prioritize(fam.miner, armor >= 2 and 142 or 130)
    end
    if have(fam.factory) > 0 then
        local tanks = guard and 7 or 4
        if stock(fam.tank) < tanks then
            prioritize(fam.tank, guard and 144 or 133, reserve)
            if guard then protected[fam.tank] = true end
        end
        if stock(fam.flak) < math.min(5, math.max(0, math.ceil(threat.air / 2))) then
            prioritize(fam.flak, 149, reserve)
        elseif mem.faction == K.factions.yuri and threat.infantry >= 3 and stock(fam.flak) < 3 then
            prioritize(fam.flak, 145, reserve)
        end
    end
    if guard and screen < 5 then
        plan[fam.tech], plan[fam.radar] = nil, nil
        if mem.radarOffered then plan[mem.radarOffered] = nil end
        if savingFor == fam.tech or savingFor == fam.radar or savingFor == mem.radarOffered then
            savingFor, savingGoal = nil, 0
        end
    end
    return savingFor, savingGoal
end

return C
