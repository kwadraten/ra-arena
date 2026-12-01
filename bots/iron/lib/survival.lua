-- Last-stand policy uses only folded seat observations and current offers.
local K=require('lib.knowledge')
local U=require('lib.util')
local S={}
local function info(t) return K.units[t] or K.navalUnits[t] end

function S.combat(t)
    local i=info(t)
    return i and i.role~='miner' and i.role~='mcv' and i.role~='agent'
        and i.role~='spy' and i.role~='transport' and i.role~='medic'
        and ((i.vs.inf or 0)+(i.vs.arm or 0)+(i.vs.bld or 0)+(i.vs.air or 0)>0)
end

function S.assess(s,mem,full)
    if not full and s.yard and s.homeThreat.rawCount<12 then
        s.desperate,mem.desperate=false,false
        mem.deadLanes=nil
        return
    end
    local c={lanes={},kinds={},miners=0,army=0,producers=0,offered={},busy={}}
    -- Count types, not entities: a crowded placement pass has little budget
    -- left after folding hundreds of public contacts and legal sites.
    for t,n in pairs(s.count) do
        local ui,bi=info(t),K.bldgs[t]
        if ui and ui.role=='miner' then c.miners=c.miners+n end
        if ui and S.combat(t) then c.army=c.army+n end
        if bi then c.kinds[bi.kind]=(c.kinds[bi.kind] or 0)+n end
        local lane=K.productionLane[t]
        if lane then c.lanes[lane]=(c.lanes[lane] or 0)+n;c.producers=c.producers+n end
    end
    local recovery=s.mcv~=nil
    for t,a in pairs(s.offered) do
        if S.combat(t) then
            c.offered[a.category]=true
            local cost=info(t).cost
            if not c.cheapest or cost<c.cheapest then c.cheapest,c.lastLane=cost,a.category end
        end
        if (K.units[t] or {}).role=='mcv' then recovery=true end
    end
    for _,p in ipairs(s.production) do
        c.busy[p.category]=true
        if (K.units[p.type] or {}).role=='mcv' then recovery=true end
    end
    c.income=(s.count.CAOILD or 0)>0 or c.miners>0 or (s.count.YAREFN or 0)>0
    local pressure=s.homeThreat.rawCount>=12 and s.homeThreat.rawCount>math.max(4,c.army)*3
    s.desperate=not s.yard and not recovery or c.producers>0 and c.producers<=2
        and not c.income and pressure and not s.incomeSite and not s.safeCapture
    s.survival=c
    mem.deadLanes=mem.deadLanes or {}
    for lane in pairs(c.lanes) do
        if c.offered[lane] or c.busy[lane] then mem.deadLanes[lane]=nil
        else mem.deadLanes[lane]=mem.deadLanes[lane] or s.frame end
    end
    -- A restored yard/MCV or income can leave the mode on the next observation.
    mem.desperate=s.desperate
end

function S.retention(s,mem,b)
    local c=s.survival
    local i=K.bldgs[b.type] or {kind='other',retention=10,power=0}
    local k,lane=i.kind,K.productionLane[b.type]
    local weight=i.retention
    local core=false
    if K.siteValue[b.type] then return 110,true end
    if k=='conyard' then
        core=s.yard and s.yard.id==b.id
        weight=core and 120 or 60
        if not core and mem.home then
            local anchor=U.between(b,mem.home)<=16
            for _,other in ipairs(s.buildings) do
                local oi=K.bldgs[other.type]
                if other.id~=b.id and (K.siteValue[other.type] or oi and oi.kind~='defense')
                    and U.between(b,other)<=12 then anchor=true;break end
            end
            -- Another owned anchor preserves the beachhead after this sale.
            -- A unique foreign yard still stays until its active blueprint finishes.
            local blueprint=false
            if b.type~=(s.yard and s.yard.type) and (s.count[b.type] or 0)==1 then
                for _,f in pairs(K.factions) do
                    if f.yard==b.type then
                        for _,p in ipairs(s.production) do
                            if p.category=='building' and (p.type==f.power or p.type==f.barracks
                                or p.type==f.factory or p.type==f.refinery or p.type==f.radar
                                or p.type==f.tech or p.type==f.depot) then blueprint=true;break end
                        end
                    end
                end
            end
            if anchor and not blueprint then weight=10
            elseif not anchor then
                local foothold=false
                for _,u in ipairs(s.units) do
                    if S.combat(u.type) and U.between(u,b)<=12 then foothold=true;break end
                end
                if not foothold and not blueprint then weight=5 end
            end
        end
    elseif lane then
        core=c.lanes[lane]==1 and (lane=='vehicle' or lane=='infantry' or c.offered[lane] or c.busy[lane])
        weight=core and 100 or 60
        -- An unused airfield is also a radar, so redundant copies are luxury.
        if k=='radar' and not c.offered[lane] and not c.busy[lane] then weight=40;core=false end
    elseif k=='power' then
        core=c.kinds.power==1 or (s.cash.powerOutput or 0)-(s.cash.powerDrain or 0)-(i.power or 0)<0
        weight=core and 110 or 60
    elseif k=='refinery' then
        core=c.miners>0 or b.type=='YAREFN'
        weight=core and 105 or 60
    end
    if not core and (k=='radar' and not c.offered[lane] and not c.busy[lane]
        or k=='tech' or k=='repair' or k=='support' or k=='economy' or k=='other') then
        if (s.count[b.type] or 0)>1 then weight=10 end
        if mem.home and U.between(b,mem.home)>24 and not (s.captureBase and s.captureBase.id==b.id) then
            weight=5
        end
    end
    return weight,core
end

function S.sale(s,mem,api,bankFor)
    local offers=api.actions('sell')
    if #offers==0 then return end
    if not s.survival then S.assess(s,mem,true) end
    local c=s.survival
    local surplus=(s.cash.powerOutput or 0)-(s.cash.powerDrain or 0)
    local low=s.cash.credits<500
    local rescue=s.incomeSite and not next(s.engineers) and s.cash.credits<500
        or c.miners==0 and not c.income and mem.recovering and s.offered[mem.faction.miner]
        and s.cash.credits<1350
    local item=bankFor and (K.bldgs[bankFor] or K.units[bankFor])
    local fundRecovery=item and s.noMiningIncome and (s.count.CAOILD or 0)==0
        and (s.queued[bankFor] or 0)==0 and s.cash.credits<item.cost and s.homeThreat.rawCount<2
    local best,rank,priority
    for _,a in ipairs(offers) do
        local b=s.own[a.unit]
        if b then
            local i=K.bldgs[b.type] or {kind='other',power=0}
            local weight,core=S.retention(s,mem,b)
            local lane=K.productionLane[b.type]
            local drain=math.max(0,-(i.power or 0))
            local firing=false
            if (b.health or 100)<=20 then
                for _,e in ipairs(U.nearby(s,b.x,b.y,18)) do
                    local ei=K.units[e.type] or K.bldgs[e.type]
                    if ei and ei.vs and (ei.vs.bld or 0)>0 and U.between(e,b)<=(ei.range or 4)+2 then firing=true;break end
                end
            end
            local doomed=firing and (b.health or 100)<=20 and not (s.yard and s.yard.id==b.id)
            -- Never cut the remaining AA or a working production lane to fix power.
            local spareDefense=i.kind=='defense' and (s.count[b.type] or 0)>1
            local auxiliary=weight<60 or spareDefense
            local blackout=surplus<0 and drain>0 and not core and auxiliary
            -- A low bank balance during normal construction is not proof
            -- that its unique tech/radar is useless. Selling it each time it
            -- finishes creates an endless rebuild/refund loop.
            local disposable=weight<=10 and low or weight<60 and rescue
                or fundRecovery and (spareDefense and (s.count[b.type] or 0)>2
                    or lane=='infantry' and c.lanes.infantry>1 or weight<60 and not lane)
            local final=s.desperate and not core and (auxiliary or low and not lane)
            -- Keep the final factory and grid while they can convert money into units.
            -- If a lane has no legal combat offers and no queue, its bricks are all it has left.
            if s.desperate and low and not c.income and (not lane or not c.offered[lane] and not c.busy[lane])
                and (c.producers==0 or not core and (i.kind~='power' or surplus>=(i.power or 0))) then final=true end
            if s.desperate and low and not c.income and lane and mem.deadLanes[lane]
                and s.frame-mem.deadLanes[lane]>=240 then final=true end
            -- Terminal funding: once luxuries are gone, trade expensive or
            -- duplicate production for the cheapest surviving combat lane.
            -- The last plant can fund that lane only after lower-weight assets.
            local empty=s.desperate and not c.income and c.cheapest and s.cash.credits<c.cheapest
            if empty and (lane and c.producers>1 and (lane~=c.lastLane or c.lanes[lane]>1)
                or i.kind=='power' and c.producers>0) then final=true end
            if #s.buildings>1 and (doomed or blackout or disposable or final)
                and (not core or doomed or final) then
                local r=1000-weight*5
                if blackout then r=r+1000+math.min(drain,math.max(1,-surplus))*2 end
                if doomed then r=r+2000 end
                if not rank or r>rank then best,rank,priority=a,r,blackout and 168 or doomed and 166 or 138 end
            end
        end
    end
    return best,priority
end

function S.plan(s,api,mem,agenda,goal)
    local origin=s.center or mem.home or s.rally
    local distance
    for _,e in ipairs(s.contacts) do
        local d=U.between(origin,e)+(e.category=='building' and 0 or 8)
        if not distance or d<distance then goal,distance=e,d end
    end
    if s.desperate then agenda.attack,agenda.ready,agenda.guard,agenda.scouts=true,true,0,0 end
    agenda.protect,agenda.fund={},{}
    local lanes={}
    local function bid(a,p,cost)
        local lane=a.category or a.kind
        if not lanes[lane] or p>lanes[lane].priority then
            lanes[lane]={action=a,priority=p,cost=cost or 0}
        end
    end
    for _,a in ipairs(api.actions('cancel')) do
        if K.bldgs[a.type] or a.category=='building' or a.category=='defense'
            or not S.combat(a.type) and (K.units[a.type] or {}).role~='mcv' then bid(a,205) end
    end
    for _,a in ipairs(api.actions('resume')) do
        if S.combat(a.type) then bid(a,190)
        elseif (K.units[a.type] or {}).role=='mcv' then bid(a,200) end
    end
    for _,a in ipairs(s.opening) do
        local ui=info(a.type)
        if a.kind=='deploy' and s.mcv and a.unit==s.mcv.id and not s.deployBlocked then bid(a,210)
        elseif a.kind=='produce' and ui and ui.role=='mcv' and not s.mcv and not s.yard
            and (s.queued[a.type] or 0)==0 and (s.lanes[a.category] or 0)<3
            and s.cash.credits>=ui.cost then bid(a,200,ui.cost)
        elseif a.kind=='produce' and ui and S.combat(a.type) and s.cash.credits>=ui.cost
            and (s.lanes[a.category] or 0)<(s.cash.credits>=3000 and 3 or 1) then
            local mix=s.threatMix
            local fit=(ui.vs.inf or 0)*math.min(6,mix.inf)+(ui.vs.arm or 0)*math.min(6,mix.arm)
                +(ui.vs.air or 0)*math.min(6,mix.air)+(ui.vs.bld or 0)*2
            bid(a,160+fit-math.min(6,ui.cost/500)-(s.count[a.type] or 0)*.1,ui.cost)
        end
    end
    local builds={}
    for _,b in pairs(lanes) do builds[#builds+1]=b end
    table.sort(builds,function(a,b) return a.priority>b.priority end)
    local cash=s.cash.credits
    local funded={}
    for _,b in ipairs(builds) do
        if cash>=b.cost then funded[#funded+1]=b;cash=cash-b.cost end
    end
    return {goal=goal,stage=goal,committed=s.desperate or agenda.attack,desperate=s.desperate,agenda=agenda,
        builds=funded,priority=0,savingGoal=0,commitReserve=0}
end

function S.intent(u,s,plan)
    if not S.combat(u.type) then return nil end
    local best,score
    for _,a in ipairs(s.orders[u.id] or {}) do
        local p
        local e=a.target and s.enemy[a.target]
        if a.kind=='attack' and e and K.effect(info(u.type),e)>0 then
            p=150+K.effect(info(u.type),e)*3-U.between(u,e)*.2
        elseif (a.kind=='move' or a.kind=='attack_move') and plan.goal then
            local gain=U.between(u,plan.goal)-U.between(a,plan.goal)
            if gain>0 then p=110+math.min(20,gain)+(a.kind=='attack_move' and 2 or 0) end
        end
        if p and (not score or p>score) then best,score=a,p end
    end
    return best,score
end

function S.run(s,api,mem)
    local plan=S.plan(s,api,mem,{attack=true,ready=true,guard=0,scouts=0},mem.enemy or s.rally)
    local bids=plan.builds
    local sale,p=S.sale(s,mem,api)
    if sale then bids[#bids+1]={action=sale,priority=p} end
    for _,bid in ipairs(require('tac.backdoor_watch').plan(s,mem,mem.faction) or {}) do
        bids[#bids+1]=bid
    end
    local lift=require('tac.engineer_lift')
    if mem.contested and mem.home and next(s.engineers) then
        lift.prepare(s,mem,mem.faction)
        s.captureClaims={}
    end
    -- Rotate the whole surviving force; ongoing attack missions persist.
    local offset=(mem.lastStandSlice or 0)%math.max(1,#s.units)
    local n=math.min(#s.units,#s.contacts>150 and 8 or 16)
    for j=1,n do
        local u=s.units[1+(offset+j-1)%#s.units]
        local a,priority
        if s.captureClaims then
            local handled
            handled,a,priority=lift.intent(u,s)
            if not handled and s.engineers[u.id] then a,priority=lift.walk(u,s,mem.units[u.id]) end
        end
        if not a then a,priority=S.intent(u,s,plan) end
        if a then bids[#bids+1]={action=a,priority=priority} end
        if a and a.kind=='capture' then s.captureClaims[a.target]=u.id end
    end
    mem.lastStandSlice=offset+n
    table.sort(bids,function(a,b) return a.priority>b.priority end)
    local used,out={},{}
    local cap=api.limits and api.limits().maxOrdersPerStep or 1
    for _,bid in ipairs(bids) do
        local a=bid.action
        local key=a.unit or 'lane:'..(a.category or a.kind)
        if not used[key] and not (a.kind=='sell' and used.sale) then
            out[#out+1]=a.id;used[key]=true
            if a.kind=='sell' then used.sale=true end
            require('lib.state').recordOrder(s,mem,a)
            lift.record(s,a)
            if mem.holdCtl and (a.kind=='resume' or a.kind=='cancel') then mem.holdCtl[a.type]=nil end
            if #out>=cap then break end
        end
    end
    if #out==0 then return nil end
    return cap==1 and out[1] or out
end
return S
