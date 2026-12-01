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
        base = info.cost / 550 -- SREF ~2.18, TELE ~1.82, V3 ~1.45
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

-- Estimate ground combat power of enemy contacts within radius of a point.
local function groundDefenseWeight(binfo)
    if not binfo or binfo.kind ~= "defense" then return 0 end
    -- AA-only defenses (Patriot / Flak Cannon) do not shoot ground units.
    if binfo.vs and (binfo.vs.arm or 0) == 0 and (binfo.vs.inf or 0) == 0 then return 0 end
    return binfo.powered and 2.2 or 1.2
end

function squad.enemyPowerAt(s, x, y, radius)
    local total = 0
    local r2 = radius * radius
    for _, e in ipairs(util.nearby(s,x,y,radius)) do
        local info = K.units[e.type]
        local d2 = util.dist2(x, y, e.x, e.y)
        if e.category ~= "building" and d2 <= r2 then
            local p
            if info and info.role == "miner" then
                p = (info.vs and (info.vs.arm or 0) > 0) and 0.45 or 0
            elseif info and info.role == "brawler" and not info.infantry then
                p = info.cost / 550
            elseif info and info.role == "flanker" then
                p = 0.5
            elseif e.category == "infantry" then
                -- Anti-armor / special infantry (GGI, DESO, SHK, YURI, VIRUS, BRUTE)
                -- are real combat threats, not 0.15 rifle noise.
                if info and (((info.vs and (info.vs.arm or 0) >= 2)) or info.role == "special") then
                    p = (info.cost or 400) / 650
                else
                    p = 0.15
                end
            elseif e.category == "aircraft" then
                p = 1.0
            else
                p = info and (info.cost / 650) or 0.9
            end
            total = total + p * ((e.health or 100) / 100)
        elseif e.category == "building" and d2 <= r2 then
            total = total + groundDefenseWeight(K.bldgs[e.type])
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
            local w = groundDefenseWeight(K.bldgs[b.type])
            if w > 0 and util.dist(x, y, b.x, b.y) <= 10 then cover = cover + w end
        end
    end
    own = own + cover
    local ratio = own / enemy
    -- Defense stands ground: there is nowhere to retreat TO when the enemy
    -- is inside the perimeter — fleeing just yields the base. The stance
    -- only gates HOW aggressively units reposition, never whether they shoot.
    if stance == "defense" then return true end
    if stance == "assault" and s.solver and s.solver.posture == "race" then return true end
    if stance == "harass" then return ratio > 1.7 end
    -- Assault needs a real edge, not a coin flip: attackers fight on the
    -- enemy's ground, in repair range, against reinforced positions. b40:
    -- 1v1 tank trades vs TNKDs are 3:1 losses by retail math — even
    -- "even" fights bleed us dry. Attacking without superiority is how
    -- raids become donations.
    return ratio > 1.45
end

local KEY_BLDG = {
    GACNST = true, NACNST = true, YACNST = true,
    GAWEAP = true, NAWEAP = true, YAWEAP = true,
    GATECH = true, NATECH = true, YATECH = true,
}

-- Squad-level combat state machine with hysteresis + shared focus-fire target.
-- Prevents per-unit oscillation where individual tanks alternate advance/retreat
-- every 16 frames at range borders.
function squad.evaluate(name, group, s, mem, cx, cy)
    mem.squadMode = mem.squadMode or {}
    local st = mem.squadMode[name] or { mode = "engage", since = -1000 }
    mem.squadMode[name] = st
    local own = squad.armyPower(group.ids, s, mem)
    local enemy = squad.enemyPowerAt(s, cx, cy, 14)
    local cover = 0
    if mem.home then
        for _, b in ipairs(s.buildings or {}) do
            local w = groundDefenseWeight(K.bldgs[b.type])
            if w > 0 and util.dist(cx, cy, b.x, b.y) <= 10 then cover = cover + w end
        end
    end
    -- Detect high-value enemy core buildings (ConYard / War Factory / Battle Lab)
    -- within strike reach: worth accepting heavier casualties to destroy them.
    local keySnipe = false
    if group.stance == "assault" and #group.ids >= 3 then
        for _, e in ipairs(util.nearby(s,cx,cy,15)) do
            if e.category == "building" and KEY_BLDG[e.type] and (not group.owner or e.owner==group.owner) then
                keySnipe = true
                break
            end
        end
    end
    group.keySnipe = keySnipe
    local ratio = enemy <= 0.01 and 99 or ((own + cover) / enemy)
    local holdAge = s.frame - st.since
    if group.stance == "defense" or (group.stance == "assault" and s.solver and s.solver.posture == "race") then
        st.mode, st.since = "engage", s.frame
    elseif st.mode == "engage" then
        local retreatBar = group.stance == "harass" and 1.15 or (keySnipe and 0.45 or 0.85)
        if enemy > 0.01 and ratio < retreatBar and holdAge >= 96 then
            st.mode, st.since = "withdraw", s.frame
        end
    else
        local reengageBar = group.stance == "harass" and 1.65 or (keySnipe and 0.90 or 1.35)
        if (enemy <= 0.01 or ratio >= reengageBar) and holdAge >= 112 then
            st.mode, st.since = "engage", s.frame
        end
    end
    group.mode = st.mode
    group.fightVerdict = st.mode ~= "withdraw"

    -- Compute slow-element centroid (infantry + artillery) so fast tanks can
    -- throttle their advance and arrive together as one combined-arms wave.
    local sx, sy, sn = 0, 0, 0
    for _, id in ipairs(group.ids) do
        local m = s.own[id]
        local mi = m and K.units[m.type]
        if mi and (mi.infantry or mi.role == "artillery" or mi.speed == "slow") then
            sx, sy, sn = sx + m.x, sy + m.y, sn + 1
        end
    end
    group.slowCenter = sn > 0 and { x = sx / sn, y = sy / sn } or nil

    -- Pick ONE shared focus-fire target near squad centroid to maximize instant kills.
    local bestId, bestScore
    for _, e in ipairs(util.nearby(s,cx,cy,15)) do
        local dx,dy = cx-e.x,cy-e.y
        local d2 = dx*dx+dy*dy
        if d2 <= 225 and (not group.owner or e.owner==group.owner or d2<=64) then
            local d = math.sqrt(d2)
            local kv = K.killValue[e.type] or (e.category == "building" and 10 or 12)
            local binfo = e.category == "building" and K.bldgs[e.type] or nil
            if binfo and binfo.kind == "defense" and binfo.powered and binfo.vs and (binfo.vs.arm or 0) >= 2 then
                local eRange = binfo.range or 7
                if d <= eRange + 5 then
                    -- Clear long-range powered defenses (Tesla/Prism/Grand Cannon)
                    -- before shooting passive buildings inside their firing arc.
                    kv = kv + 28 + eRange * 2
                end
            elseif KEY_BLDG[e.type] and group.stance == "assault" then
                kv = kv + 35 + ((e.health or 100) <= 60 and 20 or 0)
            elseif e.type == "YURI" or e.type == "YURIPR" or e.type == "MIND" or e.type == "SREF" or e.type == "ZEP" or e.type == "DISK" then
                kv = kv + 18
            end
            local drec = mem.deaths and mem.deaths[util.cell(math.floor(e.x / 8), math.floor(e.y / 8))]
            if drec and drec.count >= 2 and s.frame - drec.at < 4500 then
                kv = kv + 14
            end
            local sc = kv * (1.6 - 0.008 * (e.health or 100)) - d * 1.1
            if not bestScore or sc > bestScore then bestId, bestScore = e.id, sc end
        end
    end
    group.focusTarget = bestId
    return group.fightVerdict
end

-- Keep current aliases only in this step. Remember an air sighting briefly
-- so a blink into fog doesn't send our only AA hull back across the map.
local function perimeter(s,mem)
    local ore=mem.oreCentroid or mem.home
    local miners={}
    local minx,miny,maxx,maxy=math.huge,math.huge,-math.huge,-math.huge
    for _,u in ipairs(s.units) do
        if (K.units[u.type] or {}).role=='miner' then
            miners[#miners+1]=u
            minx,miny,maxx,maxy=math.min(minx,u.x),math.min(miny,u.y),math.max(maxx,u.x),math.max(maxy,u.y)
        end
    end
    local fronts={}
    for _,e in ipairs(s.contacts) do
        local class=K.targetClass(e)
        local kind=class=='bld' and (K.bldgs[e.type] or {}).kind
        if class~='bld' or kind=='defense' or kind=='refinery' then
            local anchor,d2=ore,util.dist2(e.x,e.y,ore.x,ore.y)
            local hd=util.between(e,mem.home)
            -- Faraway miners cannot change this front's raid test, anchor,
            -- or score. Reject their whole bounding box before nearest search.
            local reach=hd<24 and math.max(12,hd+4,(10+hd)/1.5) or 12
            if e.x>=minx-reach and e.x<=maxx+reach and e.y>=miny-reach and e.y<=maxy+reach then
                for _,m in ipairs(miners) do
                    local md=util.dist2(e.x,e.y,m.x,m.y)
                    if md<d2 then anchor,d2=m,md end
                end
            end
            local d=math.sqrt(d2)
            local localRaid=d<=12 or kind~='refinery' and hd<(mem.contested and 18 or 24)
            if localRaid or class=='air' then
                local v=localRaid and math.max(30-d*1.5,20-hd) or -100
                if not fronts[class] or v>fronts[class].value then
                    fronts[class]={anchor=localRaid and (hd+4<d and mem.home or anchor) or ore,
                        target=localRaid and e or nil,value=v}
                end
            end
        end
    end
    if fronts.air then mem.airWatch=s.frame+240
    elseif s.frame<(mem.airWatch or 0) then fronts.air={anchor=ore} end
    if fronts.air and mem.multiFront then
        -- Bombers cross the mineral line on their way to production. Keep
        -- an umbrella over the home district instead of chasing a distant
        -- plane and leaving the radar/power behind the AA weapon envelope.
        fronts.air.anchor=mem.home
        fronts.air.cap=math.min(3,math.max(2,s.air))
        if fronts.air.target and util.between(fronts.air.target,mem.home)>10 then fronts.air.target=nil end
    end
    return fronts
end

-- Outpost foothold protection (iron frontline/oil doctrine). Valuable owned
-- civilian sites (oil derricks, airports) outside the home perimeter are
-- income the enemy removes for free when nothing stands there — in the
-- yr-dune trace a forward CAOILD was raided continuously from capture to
-- destruction while three GGIs idled at the home refinery 20 cells away.
-- This enumerates which posts deserve an escort this step, how large, and
-- which threat classes the escort must counter. Bounded by design:
--  * home priority: posts never form while the home perimeter is invaded,
--    and the two-infantry home garrison is assigned BEFORE escorts.
--  * modest: at most 2 per post, 3 total, and never more than a third of
--    the idle pool — no whole-army pulls, and the post is not allowed to
--    disarm the base when nothing else would remain.
--  * counter-capable: member scoring weights effectiveness vs the observed
--    threat classes at the post (GGI for armor, dogs for rifles, AA for air).
--  * power: when nothing is mobile-threatened, the escort is a deterrent
--    picket (1 unit); powered static cover at the post counts toward the
--    garrison instead of demanding more units.
--  * terrain: posts ringed by impassable cells can't be held by ground
--    escorts — they're skipped rather than feeding units into a trap.
--  * withdrawal: when the local enemy force overwhelms what the modest
--    escort can ever be, the post is abandoned (guardBan) instead of
--    streaming replacements into a lost position. The ban also throttles
--    recapture via site retry, so engineers don't stream identical captures.
local function sitePosts(s, mem, idleCount, defenders, poolUnits, assigned)
    mem.sites = mem.sites or {}
    local home = mem.home
    if not home then return {} end
    -- Home invasion first: an enemy inside the home perimeter freezes every
    -- outpost commitment — the escort would be a detachment from the fight
    -- that decides the match. The indefensible census still runs: a capture
    -- target inside an enemy defense shell stays banned regardless of how
    -- busy home is.
    local invaded = false
    for _, e in ipairs(s.contacts) do
        if e.category ~= "building" and util.between(e, home) < 16 then invaded = true break end
    end
    local poweredOut = (s.cash.powerOutput or 0) - (s.cash.powerDrain or 0) < 0
    -- Withdrawal memory lives keyed by CELL, not on the site record: a lost
    -- site's record is deleted the moment its alias lapses (objectives), and
    -- a recaptured ruin is a fresh record — the indefensible verdict must
    -- survive both or engineers stream identical captures into the same fire.
    mem.siteBan = mem.siteBan or {}
    local posts = {}
    for key, p in pairs(mem.sites) do
        if p.owner then
            local dHome = util.dist(p.x, p.y, home.x, home.y)
            -- Sites inside the home perimeter are covered by the ordinary
            -- defense/perimeter logic; a dedicated escort there is naked
            -- duplication of the home guard.
            if dHome > 14 then
                -- Threat census: mobile combat enemies near the post, and
                -- the composition classes the escort must answer.
                local power, near, nArm, nInf, nAir, nearest = 0, 0, 0, 0, 0, nil
                local nearD = math.huge
                for _, e in ipairs(s.contacts) do
                    local einfo = K.units[e.type]
                    local isMiner = einfo and einfo.role == "miner"
                    local armedMiner = isMiner and einfo.vs and (einfo.vs.arm or 0) > 0
                    if e.category ~= "building" and (not isMiner or armedMiner) then
                        local d = util.dist(e.x, e.y, p.x, p.y)
                        if d <= 15 then
                            near = near + 1
                            local class = K.targetClass(e)
                            if class == 'arm' then nArm = nArm + 1
                            elseif class == 'inf' then nInf = nInf + 1
                            elseif class == 'air' then nAir = nAir + 1 end
                            local ep
                            if class == 'inf' then ep = 0.15
                            elseif class == 'air' then ep = 1.0
                            elseif einfo and einfo.role == "brawler" then ep = einfo.cost / 550
                            elseif einfo and einfo.role == "flanker" then ep = 0.5
                            else ep = 0.9 end
                            power = power + ep * ((e.health or 100) / 100)
                            if d < nearD then nearest, nearD = e, d end
                        end
                    elseif e.category == "building" then
                        -- Static enemy cover at the site: an outpost inside
                        -- the opponent's defense shell is not capturable
                        -- ground no matter how thin the mobile force — the
                        -- yr-dune CAOILD inside three ATESLA arcs is the
                        -- canonical loss. Buildings shoot whatever we send.
                        local binfo = K.bldgs[e.type]
                        if binfo and binfo.kind == "defense" and util.dist(e.x, e.y, p.x, p.y) <= 13 then
                            power = power + 2.2
                            near = near + 1
                        end
                    end
                end
                -- Static cover already standing at the post counts toward the
                -- garrison: the building soaks and deals damage the escort
                -- doesn't have to.
                local cover = 0
                for _, b in ipairs(s.buildings or {}) do
                    local binfo = K.bldgs[b.type]
                    if binfo and binfo.kind == "defense" and util.dist(b.x, b.y, p.x, p.y) <= 8 then
                        cover = cover + (binfo.powered and 2.2 or 1.2)
                    end
                end
                -- Sizing: a raided post gets a pair; quiet posts only keep a
                -- deterrent picket in the early game so mid/late armies stay
                -- concentrated instead of idling across quiet derricks.
                local value = K.siteValue[p.type] or 30
                local committing = s.agenda and s.agenda.attack
                local need = near > 0 and 2 or (value >= 42 and not committing and 1 or 0)
                if cover >= 1.2 then need = math.max(0, need - 1) end
                -- Indefensible verdict: the force at the post exceeds what a
                -- modest escort can ever answer. Withdraw (ban) rather than
                -- stream replacements into the grinder. The census runs for
                -- non-owned sites too: a capture target camped beyond the
                -- risk-scan radius, or inside the enemy defense shell, is a
                -- trap for exactly the same reason.
                local capPower = 2 * 1.35 + cover
                if power > capPower * 1.6 then
                    -- Only a standing garrison "withdraws"; a never-formed
                    -- post just stays unformed. Either way the ban throttles
                    -- recapture streaming through the objectives gates.
                    if not mem.siteBan[key] or s.frame >= mem.siteBan[key] - 1100 then
                        mem.siteBan[key] = s.frame + 1400
                        if s.frame >= (p.retry or 0) then p.retry = s.frame + 1400 end
                        print('siteguard ban', key, 'power', power, 'cap', capPower, 'owner', p.owner)
                    end
                    need = 0
                end
                -- Terrain: a post ringed by impassable cells can't be held
                -- by a ground escort — reinforcing it feeds units into a
                -- pocket they can't fight out of.
                if need > 0 and s.terrain then
                    local open = 0
                    for _, t in ipairs(s.terrain) do
                        if t.kind ~= 7 and util.dist2(t.x, t.y, p.x, p.y) <= 30 then
                            open = open + 1
                            if open >= 2 then break end
                        end
                    end
                    if open < 2 and #s.terrain > 30 then need = 0 end
                end
                if need > 0 and p.owner == 'own' and not invaded
                    and not (mem.siteBan[key] and s.frame < mem.siteBan[key]) then
                    posts[#posts + 1] = {
                        key = key, site = p, need = need, target = nearest,
                        power = power, cover = cover,
                        nArm = nArm, nInf = nInf, nAir = nAir, quiet = near == 0,
                        score = (value >= 50 and 20 or 10) + near * 12 - dHome * 0.35,
                    }
                end
            end
        end
    end
    table.sort(posts, function(a, b)
        if a.score ~= b.score then return a.score > b.score end
        return a.key < b.key
    end)
    -- Modesty caps: at most two posts, three escorts total, and never more
    -- than a third of the idle pool — the outpost screen must not BECOME
    -- the army. An actively raided post gets one extra notch of allowance:
    -- a deterrent that cannot answer the raid is a loss in slow motion.
    local totalCap = math.min(3, math.max(0, math.floor(idleCount / 3) + 1))
    for _, post in ipairs(posts) do
        if not post.quiet then totalCap = math.min(3, totalCap + 1) break end
    end
    local out, spent = {}, 0
    for _, post in ipairs(posts) do
        if #out >= 2 or spent >= totalCap then break end
        -- A garrison of tanks holding a quiet post is exactly the naked
        -- forward armor the enemy wants to pick off; quiet posts prefer
        -- cheap infantry deterrents (scored in the member pick).
        post.cap = math.min(post.need, totalCap - spent)
        if poweredOut and post.quiet then post.cap = math.min(post.cap, 1) end
        spent = spent + post.cap
        out[#out + 1] = post
    end
    return out
end

-- Pick the counter-capable members for one post from the idle pool.
-- Nearby units first (they reinforce in seconds, not minutes); threat-class
-- effectiveness decides ties and quiet-post picks. Units already standing
-- at the post join for free — they're the investment already paid.
local function pickEscort(post, idle, s, mem, want)
    local ids = {}
    local function eff(u)
        local info = K.units[u.type]
        if not info then return 0.2 end
        local vs = info.vs or {}
        if post.quiet then
            -- Deterrent picket: cheap infantry presence preferred — a tank
            -- parked alone on a quiet post is exactly the exposed armor the
            -- enemy wants to pick off, while infantry is both the cheaper
            -- tripwire and the harder counter-composition.
            return (vs.inf or 0) * 0.5 + (vs.arm or 0) * 0.5 + (vs.air or 0) * 0.3
                + (info.infantry and 1.2 or 0)
        end
        return (vs.arm or 0) * post.nArm + (vs.inf or 0) * post.nInf
            + (vs.air or 0) * post.nAir + 0.05
    end
    for _ = 1, want or post.cap do
        local best, rank, bestIdx
        for i, id in ipairs(idle) do
            local u = s.own[id]
            if u then
                local d = util.dist(u.x, u.y, post.site.x, post.site.y)
                local e = eff(u)
                -- Counter-incompetence is disqualifying at an active post:
                -- rifles vs armor raiders, dogs vs anything but infantry.
                if post.quiet or e >= 1.0 then
                    local v = e * 10 - d * 0.6
                    if not rank or v > rank then best, rank, bestIdx = id, v, i end
                end
            end
        end
        if not best then break end
        ids[#ids + 1] = best
        table.remove(idle, bestIdx)
    end
    return ids
end

-- Partition combat units into squads. Returns squads table:
--   { assault = {ids, goal, stance}, defense = {...}, harass = {...} }
-- Roles assigned per unit memory for the tactical layer.
function squad.assign(s, mem, plan)
    local fam = mem.faction
    if not fam then return nil end
    local idle, defenders, poolUnits = {}, {}, {}
    local roles = { brawler = true, flanker = true, artillery = true, aa = true, aircraft = true }
    local fronts=perimeter(s,mem)
    local threats=fronts.arm or fronts.inf or fronts.bld or fronts.air and fronts.air.target
    s.airCover=fronts.air and fronts.air.anchor
    for _, u in ipairs(s.units) do
        local h = mem.units[u.id]
        local info = K.units[u.type]
        if h and info and roles[info.role] and not s.engineers[u.id] and not s.medics[u.id]
            and not s.patrolReserved[u.id] and u.id~=s.gunCar
            and not (mem.gunner and mem.gunner.man==u.id) and not s.unloads[u.id] then
            h.role = info.role
            poolUnits[#poolUnits+1]=u
        end
    end
    local homeGuard=s.frame<(mem.homeRaidUntil or 0)
    local squads={defense={ids=defenders,stance='defense',anchor=homeGuard and mem.home or mem.oreCentroid or mem.home}}
    local assigned={}
    for _,class in ipairs({'air','arm','bld','inf'}) do
        local front=fronts[class]
        if front then
            front.ids,front.stance={},'defense'
            squads[class]=front
            for i=1,(front.cap or (front.target and (class=='arm' and 3 or 2) or 1)) do
                local best,rank
                for _,u in ipairs(poolUnits) do
                    local info=K.units[u.type]
                    local eff=info.vs[class] or 0
                    if not assigned[u.id] and eff>0 then
                        local v=eff*10+math.min(10,info.range or 1)-util.between(u,front.anchor)
                        if info.role=='flanker' and class=='inf' then v=v+9 end
                        if class=='inf' and info.role=='brawler' and not info.infantry then v=v-15 end
                        if not rank or v>rank then best,rank=u,v end
                    end
                end
                if not best then break end
                front.ids[#front.ids+1]=best.id; assigned[best.id]=true
                local h=mem.units[best.id]; h.scoutFrame,h.scoutGoal=nil,nil
            end
        end
    end
    for _,u in ipairs(poolUnits) do
        if not assigned[u.id] then
            local info=K.units[u.type]
            if info.infantry and ((info.vs.arm or 0)>=2 or homeGuard and u.type==fam.rifle)
                and #defenders<(homeGuard and 4 or 2) then defenders[#defenders+1]=u.id
            elseif mem.units[u.id].scoutFrame~=s.frame then idle[#idle+1]=u.id end
        end
    end
    -- Outpost escorts (frontline/oil foothold protection): after the home
    -- garrison and threat-response fronts are filled, surplus idle units
    -- detach to valuable owned sites outside the home perimeter. The
    -- detachments are deliberately modest — see sitePosts for the bounded
    -- sizing, withdrawal and terrain gates. Assigned units leave `idle` so
    -- the harass/assault split never double-books them.
    local posts = sitePosts(s, mem, #idle, defenders, poolUnits, assigned)
    if posts[1] then
        local p0 = posts[1]
        print('siteguard posts=' .. #posts, 'need=' .. p0.need, 'cap=' .. (p0.cap or 0),
            'quiet=' .. tostring(p0.quiet), 'idle=' .. table.concat(idle, ','))
    end
    for pi, post in ipairs(posts) do
        -- Units already standing at the post join for free: they are the
        -- investment already paid, and re-walking them there wastes nothing.
        local ids = {}
        local onsite = 0
        for i = #idle, 1, -1 do
            local u = s.own[idle[i]]
            if u and util.dist(u.x, u.y, post.site.x, post.site.y) <= 10 then
                ids[#ids + 1] = table.remove(idle, i)
                onsite = onsite + 1
                if onsite >= post.cap then break end
            end
        end
        if #ids < post.cap then
            local picked = pickEscort(post, idle, s, mem, post.cap - #ids)
            for _, id in ipairs(picked) do ids[#ids + 1] = id end
        end
        if #ids > 0 then
            print('siteguard site' .. pi, 'ids=' .. table.concat(ids, ','), 'cap=' .. post.cap, 'idleleft=' .. table.concat(idle, ','))
            squads['site' .. pi] = {
                ids = ids, stance = 'defense', post = true,
                anchor = { x = post.site.x, y = post.site.y },
                target = post.target,
            }
            for _, id in ipairs(ids) do
                local h = mem.units[id]
                if h then h.scoutFrame, h.scoutGoal = nil, nil end
            end
        else
            -- Nobody available: return nothing, the post simply goes unheld
            -- this step. Banned/withdrawn posts produce no squad at all, so
            -- their former escorts fall back to reserve/defense naturally.
        end
    end
    -- Front pressure squad (forward barracks doctrine): when the macro plan
    -- staffed a forward barracks, a bounded infantry detachment (the screen
    -- the barracks funded) holds the foothold neighborhood. Members come
    -- from the idle pool AFTER site posts fill: the foothold siteguard is
    -- the safety net, this squad is the standing pressure — cheap counter
    -- infantry only, never armor (tanks parked forward are donations).
    -- Size is capped at 3 and the post is abandoned under overwhelming
    -- local power rather than streaming reinforcements into a grinder.
    if plan.front then
        local front = plan.front
        local enemyPower = squad.enemyPowerAt(s, front.x, front.y, 14)
        local capPower = 3 * 0.35 + (front.cover or 0)
        if enemyPower <= math.max(1.8, capPower * 1.6) then
            local want = math.min(3, math.max(2, math.floor(front.heat or 0) + 1))
            local ids = {}
            -- Units already at the foothold join first: they are the
            -- investment already paid.
            for i = #idle, 1, -1 do
                if #ids >= want then break end
                local u = s.own[idle[i]]
                local info = u and K.units[u.type]
                if u and info and info.infantry and info.role ~= 'flanker'
                    and not s.engineers[u.id]
                    and util.dist(u.x, u.y, front.x, front.y) <= 14 then
                    ids[#ids + 1] = table.remove(idle, i)
                end
            end
            -- Then the nearest counter-infantry within reinforcing range:
            -- pressure decays with walk time, so proximity dominates. Enemy
            -- production on the post means armor pressure — only units that
            -- can hurt armor qualify; a rifle picket there is a donation.
            for i = #idle, 1, -1 do
                if #ids >= want then break end
                local u = s.own[idle[i]]
                local info = u and K.units[u.type]
                if u and info and info.infantry and info.role ~= 'flanker'
                    and not s.engineers[u.id]
                    and ((front.eprod or 0) == 0 or (info.vs.arm or 0) >= 2)
                    and util.dist(u.x, u.y, front.x, front.y) <= 30 then
                    ids[#ids + 1] = table.remove(idle, i)
                end
            end
            if #ids > 0 then
                squads.front = {
                    ids = ids, stance = 'defense', post = true,
                    anchor = { x = front.x, y = front.y },
                }
                for _, id in ipairs(ids) do
                    local h = mem.units[id]
                    if h then h.scoutFrame, h.scoutGoal = nil, nil end
                end
            end
        end
    end
    -- Harass doctrine (human meta: ore-field harassment is THE win
    -- condition — kill 1-2 miners, retreat when reinforcements come).
    -- A small detachment of fast brawlers raids the enemy ore line as soon
    -- as THREE tanks exist: waiting for four-plus wastes the only window
    -- where our economy is still comparable. Income math is brutal: our
    -- best case is ~0.9 c/frame vs their cheat economy, so trading is
    -- losing — only killing THEIR income changes the game. The harass
    -- squad splits off the fastest idle brawlers once the home guard is
    -- assigned; dogs are too fragile and infantry too slow for the job.
    -- Decide main assault vs harass priority: never let a harass split starve
    -- an active assault below its launch threshold.
    local a = plan.agenda
    local threshold = 4
    local allPower = squad.armyPower(idle, s, mem)
    local wantAssault = (a.ready and a.attack and #idle >= threshold)
        or (not a.ready and (#idle >= threshold or allPower >= 5.5 or plan.committed))

    local harass, pool = {}, {}
    local canRaid = mem.enemyOre and s.frame - mem.enemyOre.frame < 1200 and #s.tanks >= 3
        and (not plan.owner or a.mission=='engage' and mem.enemyOre.owner==plan.owner)
        and not (mem.multiFront and not plan.committed)
        and a.guard == 0 and (not a.ready or a.attack or a.goal == 'income' or a.goal == 'muster' or a.goal == 'tech')
    for _, id in ipairs(idle) do
        local u = s.own[id]
        local info = u and K.units[u.type]
        if canRaid and #harass < 3 and info and info.role == "brawler"
            and not info.infantry then
            harass[#harass + 1] = id
        elseif canRaid and info and info.role == "aircraft" then
            if #harass < 4 then
                harass[#harass + 1] = id
            else
                pool[#pool + 1] = id
            end
        else
            pool[#pool + 1] = id
        end
    end
    local groundRaiders, airRaiders = 0, 0
    for _, id in ipairs(harass) do
        local info = s.own[id] and K.units[s.own[id].type]
        if info and info.role == "aircraft" then airRaiders = airRaiders + 1
        else groundRaiders = groundRaiders + 1 end
    end
    local poolPower = squad.armyPower(pool, s, mem)
    local splitBreaksAssault = wantAssault and not (
        (a.ready and a.attack and #pool >= threshold)
        or (not a.ready and (#pool >= threshold or poolPower >= 5.5 or plan.committed))
    )
    if (groundRaiders >= 2 or airRaiders >= 1) and not threats and not splitBreaksAssault then
        squads.harass = { ids = harass, stance = "harass" }
    else
        for _, id in ipairs(harass) do pool[#pool + 1] = id end
        poolPower = allPower
    end
    -- Assault only when massed: when strategy already approved a.attack,
    -- trust it as long as the main pool still has at least 4 combat units.
    if a.ready and a.attack and #pool >= threshold or not a.ready and (#pool >= threshold or poolPower >= 5.5 or plan.committed) then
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
        local home = sq.anchor or mem.home or s.rally
        local close = sq.target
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
            if cover and coverd <= 10 and K.targetClass(close)~='air' then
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
        if mem.enemyOre and s.frame - mem.enemyOre.frame < 1200 then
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
