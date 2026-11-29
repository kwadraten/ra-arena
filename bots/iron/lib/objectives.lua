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
        if p.owner~='own' and s.frame>=(p.retry or 0) and p.risk<72 then s.availableSites=s.availableSites+1 end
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
                if s.frame-h.siteProgress>360 or (p.risk>=72 and d>6) then p.retry=s.frame+480; h.site=nil
                else s.siteClaims[p.key]=u.id end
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
                    if p.owner~='own' and not s.siteClaims[k] and s.frame>=(p.retry or 0) and p.risk<72 then
                        local v=value[p.type]-U.between(u,p)-p.risk-(p.owner=='enemy' and 12 or 0)
                        if v>score or (v==score and k<best.key) then best,score=p,v end
                    end
                end
            end
            if best then
                h.site,h.bestSiteDist,h.siteProgress=best.key,U.between(u,best),s.frame
                s.siteClaims[best.key]=u.id
            end
        end
    end
end

-- Rush the first dogs out on separate bearings, then explore the frontier of
-- our *observed* map. A public rally can be on the wrong side of the map.
function M.scouts(s,mem,fam,api)
    if fam.dog~='DOG' and fam.dog~='ADOG' then return end
    local dogs={}
    local limit=(s.count.CAOILD or 0)>=2 and not s.count.CAAIRP and 3 or 2
    for _,u in ipairs(s.units) do if u.type==fam.dog and #dogs<limit then dogs[#dogs+1]=u end end
    if #dogs==0 then return end
    mem.sentScout=true
    mem.explored=mem.explored or {}
    local grid=mem.explored
    if s.frame>=(mem.nextSurvey or 0) then
        mem.nextSurvey=s.frame+64
        for _,p in ipairs(s.terrain) do grid[U.cell(math.floor(p.x/8),math.floor(p.y/8))]=true end
    end
    local dx,dy=U.direction(s.rally.x-mem.home.x,s.rally.y-mem.home.y)
    if dx==0 and dy==0 then dx=1 end
    for i,u in ipairs(dogs) do
        local h=mem.units[u.id]
        local side=i==1 and -1 or 1
        -- Use the combat scout's enemy-axis approach on short starts. Its
        -- attack and movement scoring can fight through counter-scouts. Once
        -- contact is made the other dog sweeps for civilian objectives.
        local short=U.between(mem.home,s.rally)<28
        local watch=s.frame<3200 and i==1 and mem.enemy and s.frame-mem.enemy.frame<700 and next(s.engineers)
        local sparse=not s.center and i==1 and s.frame>=1150 and s.frame<3600 and not mem.settlement and not next(mem.sites)
        if watch and U.between(u,mem.enemy)<18 then
            -- Stay within scouting distance of the last production report
            -- while a foot passenger approaches; the other dog explores.
            local ux,uy=U.direction(mem.home.x-mem.enemy.x,mem.home.y-mem.enemy.y)
            h.scoutGoal={x=mem.enemy.x+ux*5,y=mem.enemy.y+uy*5}
            h.legStart,h.scoutFrame=s.frame,s.frame
        elseif sparse or (not s.center and short and s.frame<3600 and ((not mem.enemy and s.frame<2200) or (i==1 and mem.enemy and s.frame-mem.enemy.frame<300))) then
            h.scoutFrame=nil
        else
        -- One route probes the far side of the public midpoint first. The
        -- other sweeps the flank. Both turn back to the frontier on arrival.
        if not h.scoutGoal then
            local length=i==2 and math.min(44,U.between(mem.home,s.rally)*1.6+8) or i==3 and -12 or 12
            h.scoutGoal={x=u.x+dx*length-dy*22*side,y=u.y+dy*length+dx*22*side}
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
                        for j,other in ipairs(dogs) do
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
end

return M
