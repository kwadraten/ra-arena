-- Strategic civilian buildings have stable locations, but their SDK aliases
-- are only valid in the current observation. Reserve the location, not the ID.
local U = require('lib.util')
local K = require('lib.knowledge')
local M = {}
local value = K.siteValue
local function spot(mem,e)
    local key=U.cell(e.x,e.y)
    if mem.sites[key] then return key end
    -- Own buildings can use the foundation origin rather than contact center.
    for k,p in pairs(mem.sites) do
        if p.type==e.type and U.dist2(e.x,e.y,p.x,p.y)<=2 then return k end
    end
    return key
end

function M.observe(s,mem,neutrals)
    mem.sites=mem.sites or {}
    -- Nearby settlements are worth a flank sweep; open terrain with no
    -- civilian contacts favors scouting the opponent's production first.
    if #neutrals>=2 and s.frame<1400 then mem.settlement=true end
    s.siteAlias,s.siteClaims={},{}
    local function see(e,owner)
        if not value[e.type] then return end
        local k=spot(mem,e)
        local p=mem.sites[k] or {x=e.x,y=e.y,type=e.type,key=k}
        p.owner,p.seen,p.alias=owner,s.frame,e.id
        mem.sites[k],s.siteAlias[e.id]=p,p
    end
    for _,e in ipairs(neutrals) do see(e,'neutral') end
    for _,e in ipairs(s.contacts) do see(e,'enemy') end
    for _,e in ipairs(s.buildings) do see(e,'own') end
    for k,p in pairs(mem.sites) do
        if p.seen~=s.frame then p.alias=nil end
        if p.owner=='own' and not p.alias then mem.sites[k]=nil end
    end
    if s.frame>=(mem.siteSweep or 0) and next(mem.sites) then
        mem.siteSweep=s.frame+100
        for _,t in ipairs(s.terrain or {}) do
            local k=U.cell(t.x,t.y)
            local p=mem.sites[k]
            if p and not p.alias then mem.sites[k]=nil end
        end
    end
end

function M.assign(s,mem,fam)
    s.availableSites=0
    -- Persistent reservations: the per-step s.siteClaims rebuild misses any
    -- engineer skipped by the rotation slice, letting a second engineer or
    -- a transport job double-book the same site. mem.siteOwner survives the
    -- whole mission, regardless of approach method (foot or lift).
    mem.siteOwner=mem.siteOwner or {}
    for key,id in pairs(mem.siteOwner) do
        if not (s.engineers[id] and s.own[id] and mem.units[id] and mem.units[id].site==key) then mem.siteOwner[key]=nil end
    end
    for _,p in pairs(mem.sites) do
        p.risk=0
        if p.owner~='own' then
            for _,e in ipairs(s.contacts) do
                if e.id~=p.alias and U.dist2(p.x,p.y,e.x,e.y)<64 and
                    (e.category~='building' or e.type=='GAPILL' or e.type=='NALASR' or e.type=='TESLA' or e.type=='ATESLA') then
                    p.risk=p.risk+24
                end
            end
        end
        if p.owner~='own' and s.frame>=(p.retry or 0) and p.risk<72
            and not (mem.siteBan and mem.siteBan[p.key] and s.frame<mem.siteBan[p.key]) then s.availableSites=s.availableSites+1 end
    end
    -- Keep missions sticky across fog. Expire an unreachable reservation even
    -- if the unit keeps receiving path orders without getting any closer.
    for _,u in ipairs(s.units) do
        if s.engineers[u.id] then
            local h=mem.units[u.id]
            local p=mem.sites[h.site]
            if p and p.owner~='own' then
                local d=U.between(u,p)
                if d<h.bestSiteDist-1 then h.bestSiteDist,h.siteProgress=d,s.frame end
                if s.frame-h.siteProgress>360 or (p.risk>=72 and d>6)
                    or (mem.siteBan and mem.siteBan[p.key] and s.frame<mem.siteBan[p.key]) then
                    print('obj abort', u.id, 'ban', mem.siteBan and mem.siteBan[p.key], 'frame', s.frame)
                    p.retry=s.frame+480; h.site=nil; mem.siteOwner[p.key]=nil
                else
                    s.siteClaims[p.key]=u.id
                    if not (mem.lift and mem.lift.eng==u.id) then mem.siteOwner[p.key]=u.id end
                end
            else h.site=nil end
        end
    end
    for _,u in ipairs(s.units) do
        if s.engineers[u.id] then
            local h=mem.units[u.id]
            local best,score=nil,-math.huge
            -- If scouts found a production building before it is defended,
            -- leave one engineer for the raid. Others still work tech sites.
            local raid=false
            if not h.site and mem.lift and mem.lift.eng==u.id then raid=true end
            if not h.site and not s.raidEngineer and (not mem.lift or mem.lift.phase=='pickup') and not (mem.raidCooldown and s.frame<mem.raidCooldown) then
                for _,a in ipairs(s.orders[u.id] or {}) do
                    local e=a.kind=='capture' and s.enemy[a.target]
                    local bi=e and K.bldgs[e.type]
                    if bi and (bi.kind=='conyard' or bi.kind=='production') and U.between(u,e)<38 then
                        raid=true; s.raidEngineer=u.id; break
                    end
                end
            end
            if not h.site and not raid and not (h.target and s.enemy[h.target] and s.frame-h.sent<420) then
                for k,p in pairs(mem.sites) do
                    if p.owner~='own' and not s.siteClaims[k] and not mem.siteOwner[k] and s.frame>=(p.retry or 0) and p.risk<72
                        and not (mem.siteBan and mem.siteBan[k] and s.frame<mem.siteBan[k]) then
                        local v=value[p.type]-U.between(u,p)-p.risk-(p.owner=='enemy' and 12 or 0)
                        if v>score or (v==score and k<best.key) then best,score=p,v end
                    end
                end
            end
            if best then
                h.site,h.bestSiteDist,h.siteProgress=best.key,U.between(u,best),s.frame
                s.siteClaims[best.key]=u.id; mem.siteOwner[best.key]=u.id
            end
        end
    end
end

-- Fill a bounded frontier patrol. Use a spare hull/rocketeer to cover a
-- missing dog or a third bearing; keep the rest available for fighting.
function M.scouts(s,mem,fam,api)
    local scouts={}
    local limit=s.agenda.scouts
    local reserved={}
    s.patrolReserved=reserved
    for id in pairs(s.engineers) do
        -- Includes the ad-hoc engineer -> repair IFV board in lift.walk.
        local h=mem.units[id]
        if h and h.target and s.own[h.target] and s.own[h.target].type=='FV' and s.frame-h.sent<160 then reserved[h.target]=true end
        if s.repairCount==0 then
            for car in pairs(s.boards[id] or {}) do
                local v=s.own[car]
                if v and v.type=='FV' and (s.air==0 or s.count.FV>1) then
                    for _,t in ipairs(s.units) do
                        if t.category=='vehicle' and (t.health or 100)<75 and U.between(t,v)<14 then reserved[car]=true;break end
                    end
                end
            end
        end
    end
    if mem.lift then reserved[mem.lift.car]=true end
    if mem.gunner then reserved[mem.gunner.car]=true end
    local fv,jet
    for _,u in ipairs(s.units) do
        if not s.engineers[u.id] and not s.medics[u.id] then
            if (u.type=='ADOG' or u.type=='DOG') and #scouts<limit then scouts[#scouts+1]=u
            elseif u.type=='FV' and not fv and not reserved[u.id] and not s.unloads[u.id] then fv=u
            elseif u.type=='JUMPJET' and not jet then jet=u end
        end
    end
    if #scouts>0 then mem.sentScout=true end -- opening dog quota
    if jet and #scouts<limit then scouts[#scouts+1]=jet end
    if fv and #scouts<limit then scouts[#scouts+1]=fv end
    local selected={}
    for _,u in ipairs(scouts) do selected[u.id]=true end
    for _,u in ipairs(s.units) do
        if not selected[u.id] then mem.units[u.id].scoutGoal=nil end
    end
    if #scouts==0 then return end
    mem.explored=mem.explored or {}
    local grid=mem.explored
    if s.frame>=(mem.nextSurvey or 0) then
        mem.nextSurvey=s.frame+64
        for _,p in ipairs(s.terrain) do grid[U.cell(math.floor(p.x/8),math.floor(p.y/8))]=true end
    end
    local dx,dy=U.direction(s.rally.x-mem.home.x,s.rally.y-mem.home.y)
    if dx==0 and dy==0 then dx=1 end
    for i,u in ipairs(scouts) do
        local h=mem.units[u.id]
        local side=i==1 and -1 or 1
        -- Use the combat scout's enemy-axis approach on short starts. Its
        -- attack and movement scoring can fight through counter-scouts. Once
        -- contact is made the other dog sweeps for civilian objectives.
        local short=U.between(mem.home,s.rally)<28
        local dog=u.type=='ADOG' or u.type=='DOG'
        -- Barracks picket: a witnessed enemy production building is the most
        -- valuable tile on the map for a dog. Engineers and infantry that
        -- emerge from it are free kills as long as no anti-infantry weapon
        -- covers the exit. This does not expire with intel freshness or the
        -- early raid window: a picket that costs nothing and bites every
        -- reinforcement is worth a dog even in the late game. Only one dog
        -- serves; the other scout keeps exploring.
        local rax,raxD
        if dog and i==1 and mem.home then
            for k,p in pairs(mem.enemyBldgs) do
                local bi=K.bldgs[p.type]
                if bi and bi.kind=='production' then
                    local d=U.dist(mem.home.x,mem.home.y,p.x,p.y)
                    if not raxD or d<raxD then rax,raxD=p,d end
                end
            end
        end
        local sparse=not s.center and i==1 and s.frame>=1150 and s.frame<3600 and not mem.settlement and not next(mem.sites)
        local report=s.agenda and s.agenda.scout
        if report and i==1 and U.between(u,report)>12 then
            local ux,uy=U.direction(mem.home.x-report.x,mem.home.y-report.y)
            h.scoutGoal={x=report.x+ux*8,y=report.y+uy*8};h.legStart=s.frame
        elseif rax and U.between(u,rax)<18 then
            -- Hold the exit picket: bite range covers whatever walks out of
            -- the production door while the patrol layer's hazard model keeps
            -- the dog out of covering fire. No retreat, no suicide — the
            -- patrol simply cannot step into hazard cells, and without cover
            -- the goal is already the kill zone. When covering fire appears
            -- the patrol stalls at its edge; when the building dies the
            -- memory clears and the picket ends by itself.
            local ux,uy=U.direction(mem.home.x-rax.x,mem.home.y-rax.y)
            h.scoutGoal={x=rax.x+ux*2.5,y=rax.y+uy*2.5}
            h.legStart,h.scoutFrame=s.frame,s.frame
        elseif not h.scoutGoal then
            local length=i==2 and math.min(44,U.between(mem.home,s.rally)*1.6+8) or i==3 and -12 or 12
            if dog and (sparse or short and not s.center and s.frame<2200) then
                local ext=U.between(mem.home,s.rally)*1.6+8
                h.scoutGoal={x=mem.home.x+dx*ext-dy*10*side,y=mem.home.y+dy*ext+dx*10*side}
            else
                h.scoutGoal={x=u.x+dx*length-dy*22*side,y=u.y+dy*length+dx*22*side}
            end
            h.legStart=s.frame
        elseif U.between(u,h.scoutGoal)<5 or s.frame-(h.legStart or 0)>340 or (s.frame-h.moved>96 and s.frame-(h.legStart or 0)>80) then
            local best,score
            -- Choose a local unexplored sector, biasing away from the other
            -- scout. Penalize recently tried sectors at impassable edges.
            h.tried=h.tried or {}
            local old=h.scoutGoal
            h.tried[U.cell(math.floor(old.x/8),math.floor(old.y/8))]=s.frame
            for x=math.max(0,math.floor(u.x/8)-4),math.min(63,math.floor(u.x/8)+4) do
                for y=math.max(0,math.floor(u.y/8)-4),math.min(63,math.floor(u.y/8)+4) do
                    local k=U.cell(x,y)
                    if not grid[k] and (not h.tried[k] or s.frame-h.tried[k]>1500) and
                        (grid[k-512] or grid[k+512] or grid[k-1] or grid[k+1]) then
                        local gx,gy=x*8+4,y*8+4
                        local v=-U.dist(u.x,u.y,gx,gy)-0.28*U.dist(mem.home.x,mem.home.y,gx,gy)
                        for j,other in ipairs(scouts) do
                            if i~=j then v=v+0.36*math.min(40,U.dist(gx,gy,other.x,other.y)) end
                        end
                        if not score or v>score then score,best=v,{x=gx,y=gy} end
                    end
                end
            end
            h.scoutGoal=best or {x=s.rally.x-dy*16*side,y=s.rally.y+dx*16*side}
            h.legStart=s.frame
        end
        h.scoutFrame=s.frame
    end
end

return M
