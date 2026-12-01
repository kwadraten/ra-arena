-- A dock keeps a player alive even after their visible land base falls.
-- Reports are positions. Only a fresh legal attack offer conveys a target.
--
-- Naval investment is proactive but limited: a shipyard and a small hull
-- group only where witnessed, CONNECTED water (LandType 2; kind 6 is
-- impassable beach) makes denial or shore bombardment real. Weapon limits
-- are retail facts: a sub's torpedoes cannot touch land, a destroyer's 155mm
-- reaches 8 cells of shoreline, dreadnought/carrier ordnance reaches 25,
-- and a Boomer's secondary cruise launcher reaches 20.
-- Hulls anchor at the goal water instead of marching in land formations.
local U=require('lib.util')
local K=require('lib.knowledge')
local placement=require('lib.placement')
local N={}
local ferry={LCRF=true,SAPC=true,YHVR=true}
-- Surface-strike weapons only. An Aegis and an empty landing craft aren't
-- substitutes for a destroyer; flying transports stay with the lift planner.
-- land = weapon can hit shore targets (155mm range 8, Dred/Hornet 25);
-- torpedo boats are sea-denial only.
local boats={DEST=1000,CARRIER=2000,DRED=2000,BSUB=2000,SUB=1000,AEGIS=1200,HYD=600}
local aaBoats={AEGIS=true,HYD=true}
local landOk={DEST=8,DRED=25,CARRIER=25,BSUB=20}
local wings={JUMPJET=600,ORCA=1200,BEAG=1200,DISK=1750,ZEP=2000}
local yards={'GAYARD','NAYARD','YAYARD'}
local function dock(t) return (K.bldgs[t] or {}).kind=='dock' end
local function sector(p) return U.cell(math.floor(p.x/8),math.floor(p.y/8)) end

-- Distance to the nearest witnessed water cell; math.huge when none known.
local function waterNear(n,x,y)
    n.waterDistances=n.waterDistances or {}
    local key=U.cell(x,y)
    local cached=n.waterDistances[key]
    if cached then return cached end
    local best=math.huge
    for _,p in pairs(n.wpos) do
        local d=U.dist2(x,y,p.x,p.y)
        if d<best then best=d end
    end
    best=math.sqrt(best)
    n.waterDistances[key]=best
    return best
end

function N.placeReady(s,mem,typ)
    local n=mem.naval
    if not n then
        n={wpos={}}
        for _,p in ipairs(s.terrainRaw or s.terrain) do
            if p.kind==2 then n.wpos[sector(p)]=p end
        end
    end
    local best,score
    for _,a in ipairs(s.opening) do
        if a.kind=='place' and a.type==typ then
            local v=60-waterNear(n,a.x,a.y)-U.between(a,mem.home or s.yard or s.rally)*.25
                -placement.penalty(s,a)
            if not score or v>score then best,score=a,v end
        end
    end
    return score and score>-math.huge and best or nil
end

function N.prepare(s,mem,plan)
    local n=mem.naval or {coast={},visited={},water={},wpos={}}
    mem.naval=n
    local waterTarget,d,land,alarm
    for _,e in ipairs(s.contacts) do
        if dock(e.type) or ferry[e.type] or e.category=='naval' then
            local v=U.between(e,mem.home)-(dock(e.type) and 1000 or 0)
            if not d or v<d then waterTarget,d=e,v end
            if ferry[e.type] then n.ferry={x=e.x,y=e.y,frame=s.frame} end
        elseif e.category=='building' then land=true; n.sawBase=true
        elseif U.between(e,mem.home)<18 then alarm=true end
    end
    if waterTarget then n.lastSea=s.frame end
    -- A late vanished land base is reason to search a known shoreline;
    -- ordinary land starts must not trigger an opening naval build.
    local lostBase=not land and (n.sawBase and s.frame>=4000 or s.frame>8000 and s.frame-mem.lastEnemyContact>1800)
    local shoreReport
    for _,b in pairs(mem.enemyBldgs) do
        if dock(b.type) then
            if not shoreReport or b.frame>shoreReport.frame then shoreReport=b end
        else land=true end
    end
    -- Survey cadence: water connectivity and shoreline value are re-evaluated
    -- as exploration arrives, independent of any live contact. LandType 2 is
    -- the only ship-passable kind; beach (6) marks the shore for scouts.
    if s.frame>=(n.nextSurvey or 0) then
        n.nextSurvey=s.frame+(#s.contacts>40 and 480 or 96)
        for _,p in ipairs(s.terrain) do
            local k=sector(p)
            if p.kind==2 then
                if not n.water[k] then n.water[k]=true; n.wpos[k]={x=p.x,y=p.y}; n.waterDistances=nil end
                if not n.coast[k] then n.coast[k]={x=p.x,y=p.y,kind=2} end
            elseif p.kind==6 then
                if not n.coast[k] then n.coast[k]={x=p.x,y=p.y,kind=6} end
            end
        end
        if not next(n.coast) and not waterTarget and not shoreReport then return end
        -- Largest 4-connected water-sector component. Isolated pools are
        -- puddles: no ship purchased on their strength ever reaches the war.
        local seen,best={},{}
        local size=0
        for k in pairs(n.water) do
            if not seen[k] then
                local c,stack=0,{k}
                seen[k]=true
                while #stack>0 do
                    local cur=table.remove(stack)
                    c=c+1
                    local fx,fy=math.floor(cur/512),cur%512
                    for _,o in ipairs({{1,0},{-1,0},{0,1},{0,-1}}) do
                        local nk=U.cell(fx+o[1],fy+o[2])
                        if n.water[nk] and not seen[nk] then seen[nk]=true;stack[#stack+1]=nk end
                    end
                end
                if c>size then size=c end
            end
        end
        n.sea=size
        -- Shore-bombardment evidence: a remembered enemy building within
        -- reach of witnessed water. Beyond 9 cells only DRED/CARRIER ordnance
        -- (range 25) can service it; inside 9 a destroyer suffices.
        local bs,bd,bv
        for _,b in pairs(mem.enemyBldgs) do
            if not dock(b.type) then
                local wd=waterNear(n,b.x,b.y)
                if wd<=20 then
                    local v=(K.killValue[b.type] or 10)-wd*.5
                    if not bv or v>bv then bs,bd,bv=b,wd,v end
                end
            end
        end
        n.shore,n.shoreDist=bs,bd
    end
    local report=waterTarget or shoreReport
    if not report and n.ferry and s.frame-n.ferry.frame<450 then report=n.ferry end
    -- An enemy dock or ship is positive proof of navigable water; our own
    -- survey must otherwise show a connected sea before a single credit
    -- moves. Bombardment needs both the sea and a shoreline target.
    local proof=waterTarget or shoreReport
    local sea=(n.sea or 0)>=5
    local bombard=sea and n.shore
    local ownDock=(s.count.GAYARD or 0)+(s.count.NAYARD or 0)+(s.count.YAYARD or 0)>0
    local heavyAir=sea and (ownDock or s.cash.credits>=5000)
        and ((s.homeThreat and s.homeThreat.air or 0)>=2)
    -- Sea-island resource utilization: detect neutral/enemy oil derricks or
    -- airports near connected water so we can build 1 amphibious ferry (LCRF/
    -- SAPC/YHVR) for engineer_lift to capture island resources.
    local islandSite
    if sea then
        for _, site in pairs(mem.sites or {}) do
            if site.owner ~= 'own' and (site.type == 'CAOILD' or site.type == 'CAAIRP')
                and waterNear(n, site.x, site.y) <= 10 then
                islandSite = site
                break
            end
        end
    end
    if not report and bombard then report=n.shore end
    if not report and heavyAir then report=mem.home end
    if not report and islandSite and s.frame >= 5500 then report=islandSite end
    if not report and (land or not lostBase and s.frame-(n.lastSea or -10000)>3600) then return end
    if not report and not next(n.coast) then return end
    -- Only park the land army at home when no enemy land base is known AND
    -- we either have a proven dock/ship out at sea (proof) or the enemy land
    -- base has vanished into a late-game naval search (lostBase). Never
    -- paralyze the land army over an uncaptured island oil derrick or heavyAir!
    s.naval={goal=report,live=waterTarget,quiet=not alarm and not land}
    -- Only park the land army at home when we have ALREADY destroyed the
    -- enemy's land base (n.sawBase) or only have a tiny land force facing a
    -- proven sea target. Never paralyze a full land army (6+ hulls) before
    -- the enemy's land base has even been found!
    local landHulls = 0
    for _, u in ipairs(s.units) do
        local ui = K.units[u.type]
        if ui and not ui.infantry and (ui.role == "brawler" or ui.role == "artillery" or ui.role == "special") then
            landHulls = landHulls + 1
        end
    end
    if s.naval.quiet and (n.sawBase or (proof and landHulls < 6)) then
        -- Land units still intercept nearby incursions, but their strategic
        -- goal is a known friendly cell, not a last-seen ship out at sea.
        plan.goal,plan.stage,plan.committed=mem.home,mem.home,false
    end
    local scout,dist,hulls,wingCount,strikers
    hulls,wingCount,strikers=0,0,0
    for _,u in ipairs(s.units) do
        if wings[u.type] or boats[u.type] then
            if boats[u.type] then hulls=hulls+1 else wingCount=wingCount+1 end
            if boats[u.type] and not aaBoats[u.type] then strikers=strikers+1 end
            local v=U.between(u,report or s.rally)-(u.id==n.scout and 12 or 0)-(wings[u.type] and 16 or 0)
            if not dist or v<dist then scout,dist=u,v end
        end
    end
    if scout then
        n.scout=scout.id
        if not report and (not n.leg or U.between(scout,n.leg)<5 or s.frame-n.legFrame>280) then
            if n.leg then n.visited[sector(n.leg)]=s.frame end
            local bestS,score
            for k,p in pairs(n.coast) do
                if U.between(scout,p)>4 and s.frame-(n.visited[k] or -10000)>900 then
                    local v=-U.between(scout,p)+(p.kind==6 and 8 or 0)
                    if not score or v>score or v==score and k<sector(bestS) then bestS,score=p,v end
                end
            end
            n.leg,n.legFrame=bestS,s.frame
        elseif report then n.leg=nil end
    end
    -- A paid-off shipyard sitting in the build queue is placed at the legal
    -- candidate closest to witnessed water — the generic home-scored cell
    -- strands it inland where no hull can ever be delivered.
    for _,a in ipairs(s.opening) do
        if a.kind=='place' and dock(a.type) then
            local best=N.placeReady(s,mem,a.type)
            if best
                and (not plan.build or plan.priority<200 or plan.build.kind=='place' and plan.build.type~=a.type or plan.build.id~=best.id) then
                plan.build,plan.priority=best,240
            end
            break
        end
    end
    if mem.recovering or s.frame-mem.openingOrder<20 then return end
    -- Treasury integration: naval spending is discretionary. It never eats
    -- the phase savings goal, never spends the strategy layer's committed
    -- budget (agenda.free), and never fires while a hull row is still in the
    -- naval lane — one purchased, delivered ship at a time.
    local ag=plan.agenda
    local reserve=(plan.savingGoal or 0)+300
    local function afford(cost, urgentAA)
        if urgentAA then return s.cash.credits >= cost end
        -- Once only sea survivors remain, reserved land spending must not
        -- prevent the first weapon capable of finishing the match.
        if s.naval.quiet and proof then return s.cash.credits>=cost end
        if s.cash.credits<cost+reserve then return false end
        if ag and ag.free and ag.free<cost then return false end
        return true
    end
    local navyWorth=proof or sea
    -- Proactive (non-proof) naval investment must wait until the land army and
    -- economy are established; spending 1000-2000 credits on an early shipyard
    -- during the opening land battle starves tank production.
    local proactiveOk=proof or (s.frame>=8500 and (s.cash.credits>=5000 or (#s.tanks>=4 and not alarm)))
    -- Hull doctrine: bombardment wants standoff ordnance, denial wants
    -- surface strikers. Aircraft round out a search, they are not the navy.
    -- Amphibious ferry for island resources (LCRF / SAPC / YHVR): build 1
    -- transport when a neutral/enemy coastal/island oil derrick exists so
    -- tac.engineer_lift can ferry an engineer across water.
    local haveFerry = (s.count.LCRF or 0) + (s.count.SAPC or 0) + (s.count.YHVR or 0)
        + (s.queued.LCRF or 0) + (s.queued.SAPC or 0) + (s.queued.YHVR or 0)
    if islandSite and haveFerry == 0 and not alarm and not s.lanes.naval
        and (not plan.build or plan.priority < 120) then
        for _, ft in ipairs({'LCRF', 'SAPC', 'YHVR'}) do
            if s.offered[ft] and afford(900, false) then
                plan.build, plan.priority = s.offered[ft], 120
                return
            end
        end
    end
    local order
    if not (proof and strikers==0) and ((s.solver and s.solver.aaDeficit and s.solver.aaDeficit > 0) or s.air > 0) then
        -- Naval AA powerhouses (Allied AEGIS 320 AA DPS, Soviet HYD 125 AA DPS)
        -- defend the sky using the naval lane without blocking War Factory/Barracks.
        order={'AEGIS','HYD','DEST','DRED','CARRIER','SUB','BSUB'}
    elseif bombard and not proof then
        order=(n.shoreDist or 20)>8 and {'DRED','CARRIER','BSUB','DEST','SUB'} or {'DEST','DRED','CARRIER','BSUB','SUB'}
    else
        order={'DEST','SUB','BSUB','DRED','CARRIER'}
    end
    local airOrder={'ORCA','DISK','JUMPJET','BEAG','ZEP'}
    if (hulls+(s.queued.DEST or 0)+(s.queued.SUB or 0)+(s.queued.BSUB or 0)+(s.queued.DRED or 0)+(s.queued.CARRIER or 0)+(s.queued.AEGIS or 0)+(s.queued.HYD or 0)<4 or proof and strikers==0)
        and navyWorth and (proactiveOk or heavyAir or (s.solver and s.solver.aaDeficit and s.solver.aaDeficit > 0)) and not s.lanes.naval and (not plan.build or plan.priority<119) then
        for _,t in ipairs(order) do
            local a=s.offered[t]
            local urgentAA = heavyAir and aaBoats[t]
            if a and not s.queued[t] and afford(boats[t], urgentAA) then plan.build,plan.priority=a,urgentAA and 126 or 119;return end
        end
    end
    -- Air scout/strike fallback: cheap first, capped, and never the only
    -- answer when a hull lane exists and water is proven.
    if wingCount<2 and (not plan.build or plan.priority<119) then
        for _,t in ipairs(airOrder) do
            local a=s.offered[t]
            if a and not s.lanes[a.category] and not s.queued[t] and afford(wings[t]) then plan.build,plan.priority=a,119;return end
        end
    end
    -- The shipyard itself: one only, where water is proven or connected, and
    -- only when the treasury can also carry the first hull it exists for.
    local yardReady = (proactiveOk and s.cash.credits>=2200+reserve and (not ag or not ag.free or ag.free>=1000))
        or (heavyAir and s.cash.credits>=1050)
    if report and navyWorth and yardReady
        and (not plan.build or plan.priority<(heavyAir and 124 or 119)) then
        for _,t in ipairs(yards) do
            if s.offered[t] and not s.count[t] and not s.queued[t] and not s.lanes.building then plan.build,plan.priority=s.offered[t],heavyAir and 124 or 119;return end
        end
    end
end

function N.intent(s,u,group)
    local job,n=s.naval,s.mem.naval
    local air= wings[u.type]
    if not air and not boats[u.type] then return false end
    if group and group.stance=='defense' or s.engineers[u.id] then return false end
    local h=s.mem.units[u.id]
    local goal=job.goal or n.leg
    local best,score,attack,rank
    for _,a in ipairs(s.orders[u.id] or {}) do
        local e=a.kind=='attack' and s.enemy[a.target]
        if e and (dock(e.type) or ferry[e.type] or e.category=='naval') then
            local v=126+(dock(e.type) and 8 or 0)-math.min(10,U.between(e,u)*.1)
            if not rank or v>rank then attack,rank=a,v end
        elseif e and aaBoats[u.type] and K.targetClass(e)=='air' then
            local v=134+(e.type=='ZEP' and 12 or e.type=='DISK' and 10 or 0)-math.min(10,U.between(e,u)*.15)
            if not rank or v>rank then attack,rank=a,v end
        elseif e and e.category=='building' and landOk[u.type] then
            -- Shore bombardment: legal offers only, scored by kill value and
            -- the hull's actual weapon reach. Torpedo boats never see these.
            local d=U.between(e,u)
            if d<=landOk[u.type]+2 then
                local v=100+math.min(16,(K.killValue[e.type] or 8)*.5)-math.min(20,d*.4)
                if not rank or v>rank then attack,rank=a,v end
            end
        elseif goal and u.id==n.scout and (a.kind=='move' or a.kind=='attack_move') then
            local gain=U.between(u,goal)-U.between(a,goal)
            if gain>.3 and (not score or gain>score) then best,score=a,gain end
        end
    end
    if attack then
        if h.target==attack.target and s.frame-h.sent<160 then return true end
        return true,attack,rank
    end
    if u.id~=n.scout then
        -- Naval groups anchor: a hull with no target holds water instead of
        -- marching in land formations. Only a goal far outside the group's
        -- water justifies a move, throttled and never closer than 9 cells.
        if air then return false end
        if not goal then return true end
        if U.between(u,goal)<=12 then return true end
        local move,gain
        for _,a in ipairs(s.orders[u.id] or {}) do
            if a.kind=='move' then
                local g=U.between(u,goal)-U.between(a,goal)
                if g>2 and (not gain or g>gain) then move,gain=a,g end
            end
        end
        if move and s.frame-h.sent>=48 and (not h.dst or U.between(u,h.dst)<2 or s.frame-h.sent>160) then
            return true,move,90
        end
        return true
    end
    if not goal then
        -- Only offered moves; no map size, spawn locations or hidden tiles.
        for _,a in ipairs(s.orders[u.id] or {}) do
            if a.kind=='move' then
                local k=sector(a)
                local v=(n.coast[k] and 0 or 5)+math.min(45,U.between(a,s.mem.home))*.15
                    -math.max(0,600-(s.frame-(n.visited[k] or -10000)))
                if not score or v>score then best,score=a,v end
            end
        end
    end
    if not job.quiet and not job.live then return not air end
    if best and s.frame-h.sent>=24 and (not h.dst or U.between(u,h.dst)<2 or s.frame-h.sent>96) then
        if not goal then n.visited[sector(u)]=s.frame end
        return true,best,94
    end
    return true
end
return N
