-- lib.state: fold the frozen per-step snapshot into a working state table,
-- and own the cross-frame memory (unit tracking, enemy buildings, waves).
--
-- Design notes:
-- * `s` is rebuilt every step from the api; nothing in it survives a step.
-- * `mem` persists in the Lua closure across the whole match.
-- * Enemy contacts use per-step aliases that die with the contact; buildings
--   do not move, so we remember them by position instead.

local util = require("lib.util")
local K = require("lib.knowledge")
local objectives = require('lib.objectives')

local state = {}

function state.newMemory()
    return {
        units = {},          -- id -> per-unit memory (hp, hit frame, orders, visits)
        enemyBldgs = {},     -- cellkey -> {x,y,type,frame} remembered enemy buildings
        enemyUnits = {},     -- id -> last seen mobile enemy (short-lived, fog kills aliases)
        faction = nil,       -- our faction family table once identified
        country = nil,       -- our exact country if inferrable
        enemyCountry = nil,
        scan = -1000,        -- last ore scan frame
        ore = {},
        oreMap = {},         -- nearby resource cells last seen by this seat
        waves = {},          -- frames when enemy attacks hit our base area
        lastEnemyContact = -10000,
        openingOrder = -1000,
        sign = 1,
        home = nil,
        enemyMain = nil,     -- estimated enemy army position {x,y,frame}
        kills = 0, losses = 0,
    }
end

-- Identify our faction family from the construction yard or MCV type.
local function detectFaction(s, mem)
    if mem.faction then return end
    for _, b in ipairs(s.buildings) do
        for name, fam in pairs(K.factions) do
            if b.type == fam.yard then mem.faction = fam mem.factionName = name return end
        end
    end
    for _, u in ipairs(s.units) do
        for name, fam in pairs(K.factions) do
            if u.type == fam.mcv then mem.faction = fam mem.factionName = name return end
        end
    end
end

function state.fold(api, mem)
    local s = {
        frame = api.frame(),
        tick = api.tick(),
        rally = api.rally(),
        cash = api.economy(),
        units = api.units(),
        buildings = api.buildings(),
        contacts = api.enemies(),
        own = {}, enemy = {}, count = {},
        tanks = {}, cannons = {}, repairers = {}, repairCount = 0,
        air = 0, foot = 0, vehicles = 0,
        queued = {}, lanes = {}, opening = {}, orders = {}, production = {},
        engineers={}, carriers={}, medics={}, offered={}, captures={}, boards={}, unloads={}, repairs={},
        threatMix={inf=0,arm=0,air=0,bld=0},
        controls = {}, harvesters = {},
    }
    if not s.cash then return nil end
    mem.firstObservation = mem.firstObservation or s.frame

    local function own(u)
        s.own[u.id] = u
        if u.type then s.count[u.type] = (s.count[u.type] or 0) + 1 end
    end
    local fam = nil
    detectFaction(s, mem)
    fam = mem.faction

    for _, b in ipairs(s.buildings) do
        own(b)
        mem.enemyBldgs[util.cell(b.x,b.y)]=nil
        if fam and b.type == fam.yard then s.yard = b end
        if fam and fam.cannon and b.type == fam.cannon then s.cannons[#s.cannons + 1] = b end
    end
    local x, y, cxn = 0, 0, 0
    for _, u in ipairs(s.units) do
        own(u)
        if K.engineers[u.type] then s.engineers[u.id]=true end
        if K.transport[u.type] then s.carriers[u.id]=K.transport[u.type] end
        if u.mode=='repair' then s.medics[u.id]=true end
        if fam then
            if u.type == fam.mcv then s.mcv = u end
            if u.type == fam.tank then
                s.tanks[#s.tanks + 1] = u
            end
            if u.type == fam.tank or u.type == fam.techArmor or u.type == fam.heavyTank then
                x, y, cxn = x + u.x, y + u.y, cxn + 1
            end
        end
        if u.mode == "repair" then
            s.repairers[#s.repairers + 1] = u
            s.repairCount = s.repairCount + 1
        end
    end
    if cxn > 0 then s.center = { x = x / cxn, y = y / cxn } end

    -- Enemy contacts: refresh memory and detect country.
    for _, e in ipairs(s.contacts) do
        s.enemy[e.id] = e
        -- JUMPJET/cosmonaut-tier infantry fly: the engine reports them as
        -- "infantry" but they camp overhead immune to everything ballistic.
        -- b32: five rocketeers parked over the base killing miners one by
        -- one while the AA gate never saw a single "aircraft".
        local class=K.targetClass(e)
        s.threatMix[class]=s.threatMix[class]+1
        if class=='air' then
            s.air = s.air + 1
        end
        if e.category == "infantry" then s.foot = s.foot + 1 end
        if e.category == "vehicle" then s.vehicles = s.vehicles + 1 end
        if not mem.enemyCountry and K.countryByUnique[e.type] then
            mem.enemyCountry = K.countryByUnique[e.type]
        end
        if e.category == "building" then
            local key = util.cell(e.x, e.y)
            mem.enemyBldgs[key] = { x = e.x, y = e.y, type = e.type, frame = s.frame }
        end
        mem.lastEnemyContact = s.frame
    end
    -- Forget remembered buildings that we can currently see are gone.
    -- (If the cell is visible and no building contact exists there, it died.)
    -- Check the observed terrain, not elapsed time in fog. Never infer a
    -- loss just because an alias changed. The scan is shared by all units.
    -- Full-reveal maps can return several thousand cells. The four map
    -- consumers share a rotating sample so a simultaneous survey doesn't
    -- exhaust the per-decision instruction budget during a large fight.
    local terrain=api.terrain()
    s.terrainRaw = terrain
    if #terrain>1200 then
        local sample={}
        local offset=(mem.terrainOffset or 0)%#terrain
        for i=1,480 do sample[i]=terrain[1+(offset+i-1)%#terrain] end
        mem.terrainOffset=offset+480
        terrain=sample
    end
    s.terrain=terrain
    -- Terrain owns the subtype. A harvest offer proves ore exists but says
    -- nothing about its value; a later visible empty/ordinary cell supersedes it.
    local oreHome = mem.home or s.yard or s.mcv
    if oreHome then
        for _, p in ipairs(terrain) do
            local key = util.cell(p.x,p.y)
            if p.kind ~= 5 then mem.oreMap[key] = nil
            elseif util.dist2(oreHome.x,oreHome.y,p.x,p.y) <= 96*96 then mem.oreMap[key] = p end
        end
    end
    if s.frame >= (mem.verifySites or 0) and next(mem.enemyBldgs) then
        mem.verifySites = s.frame + 100
        local sites = mem.enemyBldgs
        for _, p in ipairs(terrain) do
            local k = util.cell(p.x,p.y)
            if sites[k] and sites[k].frame ~= s.frame then sites[k] = nil end
        end
        if mem.enemy and not sites[util.cell(mem.enemy.x,mem.enemy.y)] then mem.enemy = nil end
    end

    local neutral=api.neutral_buildings()
    s.neutral={}
    for _,n in ipairs(neutral) do s.neutral[n.id]=n end
    objectives.observe(s, mem, neutral)
    for _, p in ipairs(api.production()) do
        local n = p.queued + (p.state == "queued" and 0 or 1)
        s.queued[p.type] = (s.queued[p.type] or 0) + n
        s.lanes[p.category] = (s.lanes[p.category] or 0) + n
        s.production[#s.production + 1] = p
    end
    for _, kind in ipairs({ "deploy", "place", "produce", "attack", "move", "attack_move",
                            "board", "capture", "repair_vehicle", "sell", "repair",
                            "harvest", "force_attack", "cancel", "unload",
                            "hold", "resume" }) do
        for _, a in ipairs(api.actions(kind)) do
            if kind=='capture' or kind=='board' or kind=='repair_vehicle' then
                local index=kind=='capture' and s.captures or kind=='board' and s.boards or s.repairs
                local row=index[a.unit] or {}; index[a.unit]=row; row[a.target]=a
                if kind=='capture' then s.engineers[a.unit]=true
                elseif kind=='board' then s.carriers[a.target]=s.carriers[a.target] or K.unknownTransport
                else s.medics[a.unit]=true end
            elseif kind=='unload' then s.unloads[a.unit]=a
            elseif kind=='produce' then s.offered[a.type]=a end
            if (kind == "deploy" and s.mcv and a.unit == s.mcv.id) or kind == "place" or kind == "produce" or kind == "cancel" then
                s.opening[#s.opening + 1] = a
            elseif a.unit then
                local u = s.own[a.unit]
                if u then
                    local orders = s.orders[a.unit] or {}
                    s.orders[a.unit] = orders
                    orders[#orders + 1] = a
                end
            end
            -- harvest candidates point at visible ore: harvest them as ore
            -- intel for refinery placement. api.terrain() often never reveals
            -- the ore (fog), so this is the only reliable early signal.
            if kind == "harvest" then
                s.harvesters[a.unit] = true
                if a.x and oreHome and util.between(oreHome,a) <= 96 then
                    local key = util.cell(a.x,a.y)
                    if not mem.oreMap[key] then mem.oreMap[key] = { x=a.x, y=a.y } end
                end
            end
            -- Country substitution detection: Americans build AMRADR instead
            -- of GAAIRC (retail rules: RequiredHouses/ForbiddenHouses). The
            -- candidate list is ground truth — remember whichever radar type
            -- is actually offered. (Observed deadlock: side 0 = Americans,
            -- GAAIRC never offered, tech transition stalled forever.)
            if kind == "produce" then
                if fam and a.type == fam.cannon then mem.cannonOffered = true end
                if a.type == "AMRADR" then mem.radarOffered = "AMRADR"
                elseif a.type == "GAAIRC" and not mem.radarOffered then mem.radarOffered = "GAAIRC" end
            end
        end
    end

    -- Unified home threat summary shared by main, macro, strategy, and sortie.
    -- Excludes unarmed miners, engineers, and spies (handled by backdoor_watch);
    -- armed miners (HARV/SMIN) count at half weight only when very close.
    local ht = { military = 0, rawCount = 0, ground = 0, air = 0, armor = 0, invaded = false }
    local thHome = mem.home or s.yard or s.mcv
    local enemyCores = {}
    for _, e in ipairs(s.contacts) do
        local bi = K.bldgs[e.type]
        if bi and (bi.kind == 'conyard' or bi.kind == 'production') then enemyCores[#enemyCores+1] = e end
    end
    if thHome then
        for _, e in ipairs(s.contacts) do
            if e.category ~= "building" then
                local info = K.units[e.type]
                local role = info and info.role
                local isNonCombat = role == "agent" or role == "spy" or role == "economy"
                local isMiner = role == "miner"
                local armedMiner = isMiner and info and info.vs and (info.vs.arm or 0) > 0
                if not isNonCombat and (not isMiner or armedMiner) then
                    local d = util.between(e, thHome)
                    local cl = K.targetClass(e)
                    local garrison = false
                    if d > 10 and d < 18 then
                        for _, b in ipairs(enemyCores) do
                            if util.dist2(e.x,e.y,b.x,b.y) < 64 then garrison = true; break end
                        end
                    end
                    if cl == "arm" and not isMiner and d < 32 then ht.armor = ht.armor + 1 end
                    if cl == "air" and d < 40 then ht.air = ht.air + 1 end
                    if not garrison and d < 18 and (not isMiner or d < 12) then
                        local w = isMiner and 0.5 or (cl == "inf" and 0.35 or 1.0)
                        ht.military = ht.military + w
                        if cl ~= "air" then ht.ground = ht.ground + 1 end
                        if d < 16 then ht.rawCount = ht.rawCount + (isMiner and 0 or 1) end
                        ht.invaded = true
                    end
                end
            end
        end
    end
    s.homeThreat = ht

    -- Oil-only economies must not wait forever for nonexistent mining income.
    -- Require repeated positive oil ownership and no observed ore/harvest offer.
    if next(s.harvesters) or next(mem.oreMap) then mem.lastOre = s.frame end
    if next(mem.oreMap) or next(s.harvesters) then mem.oilConfirmed=nil end
    if (s.count.CAOILD or 0)>=1 then mem.oilConfirmed=true end
    s.oilEconomy = mem.oilConfirmed and #s.terrainRaw >= 1200 and s.frame >= 1200
        and not next(mem.oreMap) and s.frame - (mem.lastOre or 0) >= 1200

    state.updateUnits(s, mem)
    for id in pairs(s.engineers) do if mem.units[id] then mem.units[id].canCapture=true end end
    for _,u in ipairs(s.units) do if mem.units[u.id].canCapture then s.engineers[u.id]=true end end
    if fam then objectives.assign(s,mem,fam) end
    return s
end

-- Per-unit memory lifecycle: hp/hit/moved tracking, squad membership, role.
function state.updateUnits(s, mem)
    for id, old in pairs(mem.units) do
        if not s.own[id] then
            local site=mem.sites[old.site]
            local job=mem.lift
            local boarded=job and job.eng==id and job.boarded and s.own[job.car] and
                (s.unloads[job.car] or s.own[job.car].mode=='repair')
            if not boarded and site and site.owner~='own' then site.retry=s.frame+480 end
            if not boarded and old.captureSite then
                local captured = false
                for _, b in ipairs(s.buildings) do
                    if util.dist2(b.x,b.y,math.floor(old.captureSite/512),old.captureSite%512) <= 4 then captured=true break end
                end
                if captured then mem.failedRaids=0
                else
                    mem.failedRaids=(mem.failedRaids or 0)+1
                    if mem.failedRaids >= 2 then mem.raidCooldown=s.frame+1800 end
                end
            end
            -- Record friendly death location for scout avoidance & hotspot targeting
            -- (exclude engineers that boarded a transport or infantry that garrisoned).
            local garrisoned = old.garrisonTarget and s.frame - (old.sent or 0) < 200
            if not boarded and not garrisoned and old.x and old.y then
                mem.deaths = mem.deaths or {}
                local dk = util.cell(math.floor(old.x / 8), math.floor(old.y / 8))
                local rec = mem.deaths[dk]
                if rec and s.frame - rec.at < 4500 then
                    rec.count, rec.x, rec.y, rec.at = math.min(8, rec.count + 1), old.x, old.y, s.frame
                else
                    mem.deaths[dk] = { x = old.x, y = old.y, count = 1, at = s.frame }
                end
            end
            mem.units[id] = nil
        end
    end
    for _, u in ipairs(s.units) do
        local h = mem.units[u.id]
        if not h then
            mem.sign = -mem.sign
            h = {
                x = u.x, y = u.y, hp = u.health or 100, moved = s.frame, born = s.frame,
                hit = -1000, sent = -1000, side = mem.sign, visits = {},
                role = nil, squad = nil, state = "idle", boardType = nil,
            }
            mem.units[u.id] = h
            -- A newly visible factory product can still be driving through
            -- its producer's footprint. Do not replace that exit mission.
            if u.category=='vehicle' and s.frame>mem.firstObservation
                and (K.units[u.type] or {}).role~='mcv' then
                for _, b in ipairs(s.buildings) do
                    if mem.faction and b.type==mem.faction.factory and util.between(u,b)<=5 then
                        h.factoryExitUntil=s.frame+160
                        break
                    end
                end
            end
        end
        if h.x ~= u.x or h.y ~= u.y then
            h.x, h.y, h.moved = u.x, u.y, s.frame
        end
        if h.dst and h.moved<=h.sent and s.frame-h.sent>=160
            and util.dist2(u.x,u.y,h.dst.x,h.dst.y)>4 and h.failedOrder~=h.sent then
            h.failedOrder=h.sent
            h.failedMoves=h.failedMoves or {}
            h.failedMoves[util.cell(h.dst.x,h.dst.y)]=s.frame+2400
        end
        if u.health and u.health < h.hp then h.hit = s.frame end
        h.hp = u.health or 100
    end
end

-- Record a finished order into per-unit memory (called by arbitration).
function state.recordOrder(s, mem, choice)
    if not choice then return end
    if choice.kind == "produce" then
        mem.openingOrder = s.frame
        local fam = mem.faction
        if fam and choice.type == fam.engineer then mem.nextEngineer = s.frame + (s.cash.credits > 3500 and 220 or 720) end
        if fam and choice.type == fam.tank then
            mem.tankProduceOrders = (mem.tankProduceOrders or 0) + 1
        end
    end
    local h = choice.unit and mem.units[choice.unit]
    if h then
        if choice.kind == "capture" then
            local target = s.enemy[choice.target] or s.siteAlias[choice.target]
            if target then h.captureSite = util.cell(target.x,target.y) end
            local site=s.siteAlias[choice.target]
            if site then
                if h.site and mem.siteOwner[h.site]==choice.unit then mem.siteOwner[h.site]=nil end
                h.site,h.bestSiteDist,h.siteProgress=site.key,util.between(s.own[choice.unit],site),s.frame
                mem.siteOwner[site.key]=choice.unit
            end
        end
        if choice.kind == "deploy" then h.deployedAt = s.frame end
        h.sent, h.target = s.frame, choice.target
        if choice.kind == "move" or choice.kind == "attack_move" then
            h.dst = { x = choice.x, y = choice.y }
            if h.dst then h.visits[util.cell(h.dst.x, h.dst.y)] = s.frame end
        else
            h.dst = nil
        end
    end
end

return state
