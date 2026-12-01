-- Receding-horizon allocator. Costs are credits, time is engine frames, force
-- is measured in mobile tank equivalents. This layer never issues commands.
local K=require('lib.knowledge')
local U=require('lib.util')
local S={}
local function price(t) return ((K.units[t] or K.bldgs[t] or {}).cost or 800) end
local function power(t) return (K.bldgs[t] or {}).power or 0 end
local function assets(units,buildings)
    local a={army=0,wf=0,miners=0,oils=0,tier=0}
    for _,u in ipairs(units) do
        local i=K.units[u.type]
        if i and i.role=='miner' then a.miners=a.miners+1
        elseif i and (i.role=='brawler' or i.role=='artillery' or i.role=='aircraft' or i.role=='aa'
            or i.role=='special' and not i.infantry and (i.range or 0)>1) then
            a.army=a.army+i.cost/700*(.4+.006*(u.health or 100))
            if u.type=='SREF' or u.type=='MGTK' or u.type=='APOC' or u.type=='TELE' then a.tier=2 end
        end
    end
    for _,b in pairs(buildings) do
        local k=(K.bldgs[b.type] or {}).kind
        if b.type=='GAWEAP' or b.type=='NAWEAP' or b.type=='YAWEAP' then a.wf=a.wf+1 end
        if b.type=='YAREFN' then a.miners=a.miners+1 end
        if b.type=='CAOILD' then a.oils=a.oils+1 end
        a.tier=math.max(a.tier,k=='tech' and 2 or k=='radar' and 1 or 0)
    end
    a.income=a.miners*.48+a.oils*.20
    return a
end

-- Current sightings are a floor. Do not sum mobile aliases across fog.
-- The upper scenario is a planning estimate, never a bound on hidden units.
local function compare(s,m,h)
    local own=assets(s.units,s.buildings)
    local known=assets(s.campaign and s.campaign.contacts or s.contacts,
        s.campaign and s.campaign.buildings or m.enemyBldgs)
    local old=m.opponent or {frame=s.frame,army=0,income=0}
    if s.campaign then old={frame=s.frame,army=0,income=0} end
    local age=s.frame-old.frame
    local army=math.max(known.army,old.army*math.max(0,1-age/2400))
    local income=math.max(known.income,old.income*math.max(0,1-age/3200))
    local target;local newest=-1;local base,line=false,false;local yard
    for key,b in pairs(s.campaign and s.campaign.owner and s.campaign.buildings or m.enemyBldgs) do
        local k=(K.bldgs[b.type] or {}).kind
        if k=='production' or k=='conyard' or k=='refinery' then
            newest=math.max(newest,b.frame)
            if b.frame==s.frame then
                base=base or k=='production' or k=='conyard'
                line=line or k=='refinery'
                if k=='conyard' then yard=b end
            end
            if not target or b.frame<target.frame or b.frame==target.frame and key<U.cell(target.x,target.y) then target=b end
        end
    end
    local uncertainty=newest<0 and 1 or math.min(1,(s.frame-newest)/1200+.2)
    m.opponent={frame=s.frame,army=army,income=income}
    local rival={seenArmy=known.army,army=army,income=income,wf=known.wf,tier=known.tier,
        future=army+math.min(income*h/700,h/(560*.8^math.max(0,known.wf-1)))*(known.wf>0 and 1 or 0)+uncertainty*1.5}
    local stale=target and s.frame-target.frame>600 and target or nil
    -- Visibility is evidence about a question, not a map label. If the
    -- opponent's production and income are both in view, patrol adds nothing.
    -- A distant yard visible without any forward observer (e.g. a satellite)
    -- answers the opening search before the opponent even has a refinery.
    if not yard then
        for _,u in ipairs(s.campaign and s.campaign.contacts or s.contacts) do if u.type=='AMCV' or u.type=='SMCV' or u.type=='PCV' then yard=u;break end end
    end
    local owner=s.campaign and s.campaign.owner
    if m.enemyDistrict and m.enemyDistrict.owner~=owner then m.enemyDistrict,m.districtSight=nil,nil end
    if yard then m.enemyDistrict={x=yard.x,y=yard.y,owner=owner} end
    -- Survey the district itself: even a captured/destroyed enemy yard, or
    -- an engineer walking beside it, must not restart exploration on a
    -- revealed map. Positive sampled cells in four surrounding sectors are
    -- stronger evidence than total terrain count (the API may truncate it).
    local district=m.enemyDistrict
    if district then
        local sectors=m.districtSight or {};m.districtSight=sectors
        for _,p in ipairs(s.terrain) do
            local dx,dy=p.x-district.x,p.y-district.y
            if math.abs(dx)>=2 and math.abs(dy)>=2 and math.abs(dx)<=12 and math.abs(dy)<=12 then
                sectors[(dx<0 and 2 or 0)+(dy<0 and 1 or 0)+1]=s.frame
            end
        end
        local covered=0
        for _,v in pairs(sectors) do if s.frame-v<=180 then covered=covered+1 end end
        if covered==4 and (not stale or U.between(stale,district)<14)
            and not (s.frame>8000 and #s.contacts==0 and next(m.enemyBldgs)==nil) then
            return own,rival,nil,uncertainty,0
        end
    end
    local remote=yard and s.yard and U.between(s.yard,yard)>22
    if remote then
        for _,u in ipairs(s.units) do if U.between(u,yard)<14 then remote=false;break end end
        for _,b in ipairs(s.buildings) do if U.between(b,yard)<14 then remote=false;break end end
    end
    local exploredN=0
    for _ in pairs(m.explored or {}) do exploredN=exploredN+1 end
    local needTwo=not remote and exploredN>=4 and exploredN<44 and s.frame<6500
    local needMap=base and line and not remote and exploredN>=4 and exploredN<60 and s.frame<10000
    local lostEnemy=s.frame>8000 and next(m.enemyBldgs)==nil
    local demand=lostEnemy and 2 or needTwo and 2 or (stale or needMap) and 1 or (base and line or remote) and 0 or (base or target) and 1 or 2
    return own,rival,stale,uncertainty,demand
end

function S.plan(s,m,f)
    local function n(t) return s.count[t] or 0 end
    local cash=s.cash.credits
    local last=m.ledger or {at=s.frame,cash=cash,rows={},start=s.frame,receipts=0,low=cash,vehicle=0,infantry=0}
    m.ledger=last
    local dt=math.min(256,s.frame-last.at)
    local debt,paid,rows,load,grid=0,0,{},{},s.cash.powerOutput-s.cash.powerDrain
    local function duration(t,lane)
        local producers=lane=='vehicle' and n(f.factory) or lane=='infantry' and n(f.barracks) or 1
        return price(t)*.8*.8^math.max(0,producers-1)
    end
    for _,p in ipairs(s.production) do
        local qty=(p.queued or 0)+(p.state=='queued' and 0 or 1)
        local remaining=math.max(0,qty-(p.progress or 0)/100)
        debt=debt+price(p.type)*remaining
        grid=grid+power(p.type)*qty
        load[p.category]=(load[p.category] or 0)+duration(p.type,p.category)*remaining
        if p.state~='queued' then
            local before=last.rows[p.category]
            if before then
                if before.type==p.type and (p.progress or 0)>=before.progress then
                    paid=paid+price(p.type)*((p.progress or 0)-before.progress)/100
                elseif before.progress>=20 then
                    -- Head rolled over to a new unit/type after completing the previous item.
                    local cancelled = m.lastCancel and m.lastCancel[p.category] and s.frame - m.lastCancel[p.category] <= 128
                    if not cancelled then
                        paid=paid+price(before.type)*(100-before.progress)/100
                        paid=paid+price(p.type)*(p.progress or 0)/100
                    end
                end
            end
            rows[p.category]={type=p.type,progress=p.progress or 0}
            if p.state=='building' and (p.category=='vehicle' or p.category=='infantry') then last[p.category]=last[p.category]+dt end
        end
    end
    -- Also account for a lane head that finished and emptied its queue between steps.
    for cat, before in pairs(last.rows) do
        if not rows[cat] and before.progress >= 20 then
            local cancelled = m.lastCancel and m.lastCancel[cat] and s.frame - m.lastCancel[cat] <= 128
            if not cancelled then
                paid = paid + price(before.type) * (100 - before.progress) / 100
            end
        end
    end
    local oils=n('CAOILD'); local miners=n(f.miner)+(f==K.factions.yuri and n(f.refinery) or 0)
    -- Model is a prior only. Net cash plus observed progress approximates
    -- receipts; missed deliveries and refunds are bounded by productive assets.
    local prior=math.min(4,miners*.48+oils*.20)
    if s.oilEconomy then miners=math.max(miners,oils+1) end
    last.receipts=last.receipts+cash-last.cash+paid
    last.low=math.min(last.low,cash)
    if s.frame-last.start>=360 then
        local rate=math.max(0,math.min(prior*1.4,last.receipts/(s.frame-last.start)))
        last.rate=((last.rate or prior)+rate)/2
        last.floor,last.vbusy,last.ibusy=last.low,last.vehicle>=225,last.infantry>=225
        last.start,last.receipts,last.low,last.vehicle,last.infantry=s.frame,0,cash,0,0
    end
    last.cash,last.at,last.rows=cash,s.frame,rows
    local rate=math.min(prior,last.rate or prior)
    local horizon=1200
    local budget=cash+rate*horizon-debt
    local own,rival,scout,uncertainty,demand=compare(s,m,horizon)
    local ht = s.homeThreat or { military = 0, ground = 0, armor = 0, air = 0 }
    local near, ground, armor, air, siege = ht.military, ht.ground, ht.armor, ht.air, 0
    for _, e in ipairs(s.contacts) do
        if e.type == 'SREF' or e.type == 'V3' or e.type == 'MGTK' then m.advanced = s.frame end
    end
    for _,b in pairs(s.campaign and s.campaign.owner and s.campaign.buildings or m.enemyBldgs) do
        if (K.bldgs[b.type] or {}).kind=='defense' then siege=siege+1 end
    end
    local mismatch=(m.advanced and s.frame-m.advanced<1500) or rival.tier>own.tier
    local guard=math.min(4,math.ceil(near));local post=oils>=2 and 1 or 0
    -- The advanced hull is not always techArmor: every family's heavyTank
    -- must count toward the force it was purchased to assemble.
    local heavy=f.heavyTank~=f.techArmor and n(f.heavyTank) or 0
    local hull=n(f.tank)+n(f.techArmor)+n(f.artillery)+heavy
    -- Track recent defense victory to open a counter-attack window.
    if near >= 2 then m.lastInvasionAt = s.frame end
    local counterWindow = m.lastInvasionAt and (s.frame - m.lastInvasionAt <= 600) and near < 1
    -- Escalating deathball tracker: if an assault wave suffered heavy losses
    -- and stalled without killing the enemy, raise the next wave's muster bar
    -- temporarily (decays after 4800f so we never lock into permanent turtle).
    m.failedWaves = m.failedWaves or 0
    if m.failedWaves > 0 and m.lastFailedWave and s.frame - m.lastFailedWave > 4800 then
        m.failedWaves = m.failedWaves - 1
        m.lastFailedWave = s.frame
    end
    if m.wasAttacking then
        m.peakWaveHull = math.max(m.peakWaveHull or 0, hull)
        if hull <= math.max(3, (m.peakWaveHull or 0) - 4) then
            m.failedWaves = math.min(2, m.failedWaves + 1)
            m.lastFailedWave = s.frame
            m.wasAttacking = false
            m.peakWaveHull = 0
        end
    end
    local escalate = m.failedWaves * 2
    local wave=math.max(2,math.min(18,math.ceil(math.max(armor*.8,rival.future*.65))+math.min(2,siege)+escalate))
    local want=guard+post+wave
    local techUnits=(f.artillery and n(f.artillery) or 0)+(f.techArmor and n(f.techArmor) or 0)+heavy
    local frontHulls=n(f.tank)+(f.techArmor and n(f.techArmor) or 0)+heavy
    local siegeReady=n(f.tech)==0 or (techUnits>=4 and frontHulls>=3) or hull>=9
    -- Strength-based attack threshold: scale required army directly against
    -- estimated enemy combat power (rival.future / seenArmy) plus wave escalation,
    -- discounted during an immediate post-defense counter-attack window.
    -- Cap reqArmy when a T3 siege force is online so full-map vision doesn't
    -- paralyze the assault over spread-out defenders across the map.
    local reqArmy=math.max(rival.future*1.05, rival.seenArmy*1.15+1.5) + (m.failedWaves or 0)*2.5
    if counterWindow then reqArmy = reqArmy * 0.80 end
    if n(f.tech) > 0 and techUnits >= 4 then reqArmy = math.min(reqArmy, 12) end
    local minHull=math.min(13, math.max(n(f.tech)>0 and 7 or 6, math.ceil(reqArmy*0.65)))
    local t3Deathball = n(f.tech) > 0 and techUnits >= 5 and hull >= 8
    local decisiveMass=(own.army-guard-post>=reqArmy and hull>=minHull or t3Deathball or hull>=13) and siegeReady and near<2
    local attackNow=decisiveMass
    if attackNow and hull>=minHull then
        m.wasAttacking = true
        m.peakWaveHull = math.max(m.peakWaveHull or 0, hull)
    elseif near>=2 or hull<=3 then
        m.wasAttacking = false
    end
    local a={guard=guard,post=post,wave=wave,attack=attackNow,rate=rate,debt=debt,budget=budget,
        rival=rival,own=own,scout=scout,uncertainty=uncertainty,scouts=near>=2 and 0 or demand,
        ready=miners>=2 and n(f.factory)>0,protect={},fund={},goal='bootstrap',load=load}
    if not a.ready then return a end
    -- Alternatives share the same treasury AND the same lanes. Ordered by
    -- marginal need; a queued item fulfills stock, never creates a second lane.
    local jobs={};local function add(t,l,qty,value)
        if t and qty>(s.queued[t] or 0) then jobs[#jobs+1]={t=t,l=l,v=value} end
    end
    local radar=m.radarOffered or f.radar
    local product=(siege>=2 or mismatch) and f.artillery or f.techArmor or f.heavyTank
    local needTech=(mismatch or siege>=2 or hull>=3) and hull>=2 and miners>=3
    local grow=miners<3 or rate+.35<rival.income and miners<7 and near<1 and hull>=2
    if near>=2 then a.goal='defend' elseif grow then a.goal='income'
    elseif needTech and n(product)==0 then a.goal='tech' elseif a.attack then a.goal='attack' else a.goal='muster' end
    if ground>0 and hull<guard or hull<2 and armor>=2 then add(f.tank,'vehicle',math.max(2,guard)-hull,137) end
    if air>0 then m.airDemand=s.frame+300 end
    if air>0 or s.frame<(m.airDemand or 0) then
        add(f.flak,'vehicle',math.max(1,math.ceil(air/2))-n(f.flak),132)
        if air>=2 and f.aaInf then add(f.aaInf,'infantry',math.ceil(air/2)-n(f.aaInf),131) end
    end
    if grow and near<2 and not s.oilEconomy then add(f.miner,'vehicle',math.max(1,3-miners),126) end
    local advanced=product==f.artillery and f.artillery=='V3' and radar or f.tech
    local nextTech=n(radar)==0 and radar or n(advanced)==0 and advanced or product
    -- Price the complete capability, including first usable payload and power.
    -- In-flight stages already appear in debt. Recheck the horizon after
    -- each placement; never authorize duplicate prerequisites from an ETA.
    local bill,margin=0,grid
    for _,t in ipairs(advanced==radar and {radar,product} or {radar,advanced,product}) do
        if n(t)+(s.queued[t] or 0)==0 then bill=bill+price(t);margin=margin+power(t) end
    end
    if margin<0 then bill=bill+math.ceil(-margin/math.max(1,power(f.power)))*price(f.power) end
    a.techBill=bill
    if needTech and near<2 then
        local nextLane=nextTech==product and 'vehicle' or 'building'
        if grid+power(nextTech)<0 and nextLane=='building' then nextTech=f.power end
        -- Tech chains span a longer 2400f investment horizon than single-unit builds.
        local techBudget = cash + rate * 2400 - debt
        if techBudget>=bill or nextTech==product or nextTech==f.power then
            local techCap=math.min(miners>=4 and 12 or 6,math.max(2,math.floor(hull/2)+2+escalate))
            add(nextTech,nextLane,nextTech==product and techCap-n(product) or 1,124)
        end
    elseif hull>=2 and (siege>=2 or mismatch) and n(advanced)>0 then add(product,'vehicle',math.min(10,math.max(2,math.floor(hull/2)+escalate))-n(product),123) end
    local bank=math.min(last.floor or 0,last.low)
    if near==0 and hull>=2 and miners>=3 and grid>=25 then
        local wfCash=bank>=1250 or (n(f.factory)==1 and miners>=5 and cash>=1600)
        if last.vbusy and n(f.factory)<3 and miners+math.min(2,oils/2)>=n(f.factory)+(f==K.factions.soviet and 5 or 4) and wfCash then
            add(f.factory,'building',1,rival.wf>n(f.factory) and 125 or 120)
        elseif last.ibusy and n(f.barracks)==1 and air+s.foot>=4 and bank>=1600 then add(f.barracks,'building',1,116)
        end
    end
    if f==K.factions.allied and n(f.tech)>0 and near<2 and hull>=2 then
        -- Compare investment against the remaining ore economy, not the
        -- number of factories. Oil credits never receive PurifierBonus.
        local oreRate=math.max(0,rate-oils*.20)
        local payback=(2500+(grid<200 and 800 or 0))/math.max(.01,oreRate*.25)
        local utility
        if n('GAOREP')==0 and miners>=4 and payback<=22000 and (bank>=300 or cash>=1900) and budget>=1800 then utility='GAOREP' end
        -- A gap generator covers a district, not the whole map. Fund only
        -- where valuable assets are exposed to long-range/sortie threats.
        local cover,value
        if s.air>0 or mismatch then
            for _,z in ipairs(s.regions or {}) do
                local v=z.assets+math.min(3,z.ore)
                if z.assets>=4 and (not value or v>value) then cover,value=z,v end
            end
        end
        a.shroud=cover
        if not utility and cover and n('GAGAP')==0 and bank>=350 then utility='GAGAP' end
        if utility and n(utility)==0 and not s.queued[utility] then
            local t=grid+power(utility)<0 and f.power or utility
            add(t,'building',1,119)
        end
    end
    local mainTank=(n(f.tech)>0 and f.techArmor and miners>=3) and f.techArmor or f.tank
    add(mainTank,'vehicle',math.max(want,miners>=4 and (12+escalate) or want)-hull,111)
    table.sort(jobs,function(x,y) return x.v>y.v end)
    local left=budget;local lanes={};local reserve=0
    for _,j in ipairs(jobs) do
        local t,l=j.t,j.l;local cost=price(t);local busy=load[l] or 0
        -- Plan only actionable first steps. A missing offer cannot sequester
        -- funds indefinitely; an occupied lane's remaining cost is already debt.
        if s.offered[t] and not lanes[l] and busy<horizon and (left>=cost or j.v>=130 and cash>=cost*.5) then
            a.fund[t]={j.v,math.max(400,cost-rate*math.min(horizon-busy,duration(t,l))*.65)+reserve}
            lanes[l]=true; left=left-cost; reserve=a.fund[t][2]
        end
    end
    a.free=math.max(0,cash-math.max(0,debt-rate*360)-reserve)
    if hull<want then a.protect[f.tank]=true end
    if needTech or n(advanced)>0 and hull>=2 then a.protect[product]=true end
    if near>=1 or air>0 then a.protect[f.flak]=true end
    return a
end
return S
