-- Persistent-flight aircraft strike as a group, independently of ground
-- muster. All targets and commands come from the current observation.
local K=require('lib.knowledge')
local U=require('lib.util')
local solver=require('lib.solver')
local W={}
local function flyer(t)
    local i,st=K.units[t],solver.stats[t]
    return i and st and not i.pad and st.dps.bld>0
        and K.targetClass({type=t,category=st.lane})=='air'
end

function W.prepare(s,mem)
    if not mem.multiFront and not s.oilEconomy then return end
    local home=mem.home or s.yard or s.mcv or s.rally
    if not home then return end
    local typ,value
    for t in pairs(s.offered) do
        if flyer(t) then
            local st,i=solver.stats[t],K.units[t]
            local v=math.sqrt(st.hp*st.dps.bld)/i.cost
            if not value or v>value or v==value and t<typ then typ,value=t,v end
        end
    end
    local ids,wing,hp={}, {},0
    for _,u in ipairs(s.units) do
        if flyer(u.type) and not s.engineers[u.id] then
            ids[u.id]=true;wing[#wing+1]=u
            hp=hp+(K.maxHp[u.type] or solver.stats[u.type].hp)*(u.health or 100)/100
            typ=typ or u.type
        end
    end
    if not typ then return end
    local previous=mem.wingAssault
    if previous and #wing<math.max(2,math.ceil(previous.size*.5)) then
        -- Replacing the same small failed wave never changes the fight.
        -- Learn only from our own surviving aircraft, bounded to this district.
        mem.wingLoss={x=previous.x,y=previous.y,
            extra=math.min(3,(mem.wingLoss and mem.wingLoss.extra or 0)+1)}
        mem.wingAssault=nil
    end
    local aa={}
    for _,e in ipairs(s.contacts) do
        local st=solver.stats[e.type]
        if st and st.dps.air>0 then aa[#aa+1]=e end
    end
    local best,score,need,bestThreat
    local st=solver.stats[typ]
    local candidates={}
    for _,e in ipairs(s.contacts) do
        local cls=K.targetClass(e)
        local bi=K.bldgs[e.type]
        local es=solver.stats[e.type]
        if st.dps[cls]>0 and (bi or es and es.dps.air>0 or e.category=='naval'
            or e.type=='LCRF' or e.type=='SAPC' or e.type=='YHVR') then
            candidates[#candidates+1]={e=e,value=(K.killValue[e.type] or 12)
                +(es and es.dps.air>0 and 60 or 0)-U.between(e,home)*.35}
        end
    end
    table.sort(candidates,function(a,b)
        if a.value~=b.value then return a.value>b.value end
        return U.cell(a.e.x,a.e.y)<U.cell(b.e.x,b.e.y)
    end)
    for index,c in ipairs(candidates) do
        if index>(#aa>20 and 8 or 24) then break end
        local e=c.e
        local cls=K.targetClass(e)
            local dx,dy=e.x-home.x,e.y-home.y
            local length=math.max(1,dx*dx+dy*dy)
            local ah,ad=0,0
            for _,a in ipairs(aa) do
                local ai=K.units[a.type] or K.bldgs[a.type]
                local along=math.max(0,math.min(1,((a.x-home.x)*dx+(a.y-home.y)*dy)/length))
                if U.dist2(a.x,a.y,home.x+along*dx,home.y+along*dy)<=((ai and ai.range or 6)+5)^2 then
                    local ast=solver.stats[a.type]
                    ah=ah+ast.hp*(a.health or 100)/100; ad=ad+ast.dps.air
                end
            end
            local reserve=ad>0 and math.max(3,math.min(6,math.ceil(750/st.hp))) or 2
            local demand=math.max(reserve,math.min(12,math.ceil(math.sqrt(ah*ad*1.5/math.max(1,st.hp*st.dps[cls])))))
            if ad>0 and mem.wingLoss and U.between(e,mem.wingLoss)<16 then
                demand=math.min(12,demand+mem.wingLoss.extra)
            end
            local v=c.value-demand*12
            if mem.wingGoal and U.between(e,mem.wingGoal)<2 then v=v+8 end
            if not score or v>score then best,score,need,bestThreat=e,v,demand,math.sqrt(ah*ad) end
    end
    if not best then return end
    mem.wingGoal={x=best.x,y=best.y}
    local damage,staged=0,0
    for _,u in ipairs(wing) do
        damage=damage+solver.stats[u.type].dps[K.targetClass(best)]
        if U.between(u,home)<=10 then staged=staged+1 end
    end
    local rally=home
    if s.frame>=12000 and #wing>=need and staged<need then
        -- Survivors already grouped at the front can take another objective.
        -- Pick a rally in the existing group so reinforcements join it.
        for i=1,math.min(#wing,12) do
            local center=wing[i]
            local count=0
            for _,u in ipairs(wing) do
                if U.between(u,center)<=9 then count=count+1 end
            end
            if count>staged then rally,staged=center,count end
        end
    end
    local ready=staged>=need and math.sqrt(hp*damage)>=bestThreat*1.1 or staged>=12
    -- Assembly and withdrawal are different thresholds. Losing the first
    -- aircraft must not recall a whole wave while it is stripping defenses.
    -- Persist a location and force size, never a stale enemy/action alias.
    local assault=mem.wingAssault
    if assault and U.between(best,assault)<12 and #wing>=math.max(2,math.ceil(assault.size*.5))
        and s.frame-assault.at<2400 then ready=true end
    if ready then
        if not assault or U.between(best,assault)>=2 then
            mem.wingAssault={x=best.x,y=best.y,size=#wing,at=s.frame}
        end
    else mem.wingAssault=nil end
    s.airwing={ids=ids,units=wing,type=typ,goal=best,needed=need,ready=ready,home=rally}
end

function W.bids(s,mem)
    local w=s.airwing;local bids={}
    if not w then return bids end
    for _,u in ipairs(w.units) do
        local h=mem.units[u.id]
        local goal=w.ready and w.goal or w.home
        local pick,rank
        for _,a in ipairs(s.orders[u.id] or {}) do
            if w.ready and a.kind=='attack' and a.target==w.goal.id then pick,rank=a,140;break end
            if a.kind=='move' and U.between(u,goal)>5 then
                local gain=U.between(u,goal)-U.between(a,goal)
                if gain>1 and (not rank or gain>rank) then pick,rank=a,gain end
            end
        end
        if pick and s.frame-h.sent>=96 and not (pick.kind=='attack' and h.target==pick.target and s.frame-h.sent<640) then
            bids[#bids+1]={action=pick,priority=125}
        end
    end
    return bids
end
return W
