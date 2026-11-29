local function dist(x, y, a, b)
    return math.sqrt((x-a)^2+(y-b)^2)
end

local function between(a, b)
    return dist(a.x, a.y, b.x, b.y)
end

local function cell(x, y)
    return x*512+y
end

local function direction(x, y)
    local n = math.max(1, math.sqrt(x*x+y*y))
    return x/n, y/n
end

local hardpoint = {GAPILL=true, ATESLA=true, GTGCAN=true, NALASR=true,
                   TESLA=true, YAGGUN=true, YAPSYT=true}
local power = {GAPOWR=true, NAPOWR=true, NANRCT=true, YAPOWR=true}
local industry = {GAWEAP=true, NAWEAP=true, YAWEAP=true, GACNST=true, NACNST=true, YACNST=true}
local economy = {CMIN=true, HARV=true, SMIN=true, GAREFN=true, NAREFN=true, YAREFN=true}
local allied = {yard="GACNST", mcv="AMCV", power="GAPOWR", refinery="GAREFN",
    barracks="GAPILE", factory="GAWEAP", miner="CMIN", tank="MTNK", dog="ADOG",
    support="FV", rifle="E1", cannon="GTGCAN", radar="GAAIRC"}
local soviet = {yard="NACNST", mcv="SMCV", power="NAPOWR", refinery="NAREFN",
    barracks="NAHAND", factory="NAWEAP", miner="HARV", tank="HTNK", dog="DOG",
    support="HTK", rifle="E2"}
local memory = {units={}, ore={}, scan=-1000, openingOrder=-1000, sign=1}

local function update(s)
    local m = memory
    for id in pairs(m.units) do
        if not s.own[id] then m.units[id] = nil end
    end
    for _, u in ipairs(s.units) do
        local h = m.units[u.id]
        if not h then
            m.sign = -m.sign
            h = {x=u.x, y=u.y, hp=u.health or 100, moved=s.frame, hit=-1000,
                 sent=-1000, side=m.sign, visits={}}
            m.units[u.id] = h
        end
        if h.x ~= u.x or h.y ~= u.y then
            h.x, h.y, h.moved = u.x, u.y, s.frame
        end
        if u.health and u.health < h.hp then h.hit = s.frame end
        h.hp = u.health or 100
    end
end

-- Strategy sets objectives and runs production; it never issues combat orders.
local function strategy(s, api)
    local m = memory
    local home = m.home
    if s.yard then
        home = {x=s.yard.x+1, y=s.yard.y+1}
    elseif not home and s.mcv then
        home = s.mcv
    end
    m.home = home
    if not home then return end
    local dx, dy = direction(s.rally.x-home.x, s.rally.y-home.y)
    local focus, value
    for _, e in ipairs(s.contacts) do
        if e.category == "building" and (industry[e.type] or power[e.type] or hardpoint[e.type] or economy[e.type]) then
            local v = (industry[e.type] and 23 or power[e.type] and 16 or 11)
                - between(e,s.center or s.rally)*0.7
            if not value or v > value then focus, value = e, v end
        end
    end
    if focus then m.enemy = {x=focus.x, y=focus.y, frame=s.frame} end
    local goal = m.enemy and s.frame-m.enemy.frame < 420 and m.enemy
    if not goal then
        local span = math.max(11,between(home,s.rally))
        local offset = s.frame > 4600 and (math.floor((s.frame-4600)/480)%3-1)*12 or 0
        goal = {x=s.rally.x+dx*span-dy*offset, y=s.rally.y+dy*span+dx*offset}
    end

    if s.frame-m.scan >= 100 then
        m.scan = s.frame
        local ore = {}
        for _, p in ipairs(api.terrain()) do
            if p.kind == 5 and between(home,p) < 14 then
                ore[#ore+1] = p
                if #ore == 64 then break end
            end
        end
        m.ore = ore
    end

    local function have(t) return s.count[t] or 0 end
    local types = s.types
    local cash = s.cash.credits
    local bootstrap = not s.yard or have(types.factory) == 0
    local front = s.center
    local cannon
    for _, b in ipairs(s.cannons) do
        if not cannon or between(b,goal)<between(cannon,goal) then cannon=b end
    end
    local position = front or s.rally
    local emplacement = {x=position.x-dx*2, y=position.y-dy*2}
    if cannon and between(cannon,goal)>12 then
        emplacement={x=cannon.x+dx*6,y=cannon.y+dy*6}
    end
    local plan = {}
    if have(types.power)==0 or s.cash.powerOutput<s.cash.powerDrain then plan[types.power]={135,400} end
    if have(types.refinery)==0 then plan[types.refinery]={133,950} end
    if have(types.barracks)==0 then plan[types.barracks]={129,400} end
    if have(types.factory)==0 then plan[types.factory]={131,1200} end
    -- Pay for the first wave before spending anything on a second miner.
    if have(types.factory)>0 and have(types.miner)==0 then plan[types.miner]={111,650} end
    if #s.tanks>=4 and have(types.miner)==1 and cash > 3800 then plan[types.miner]={94,1500} end
    if #s.tanks < 16 then plan[types.tank]={104,520} end
    if have(types.dog)<(#s.tanks>=5 and 3 or 2) then
        plan[types.dog]={have(types.dog)==0 and 107 or 91,have(types.dog)==0 and 165 or 370}
    end
    if #s.tanks>=3 and cash>2900 and have(types.factory)==1 then plan[types.factory]={99,2900} end

    if have(types.factory)>0 then
        local wanted = s.air>0 and math.min(4,s.air+1)
            or s.foot>=4 and 2 or (#s.tanks>=3 and 1 or 0)
        if have(types.support)-s.repairCount<wanted then
            plan[types.support]={s.air>0 and 115 or s.foot>=4 and 108 or 97,600}
        end
        if types==allied and #s.tanks>=2 and s.repairCount==0 and have("FV")>0
            and have("ENGINEER")==0 and (s.air==0 or have("FV")>=2) then
            plan.ENGINEER={96,850}
        end
        if have("ENGINEER")==0 and next(s.oil) and cash>=600 and #s.tanks>=1 and not plan.ENGINEER then
            plan.ENGINEER={99,600}
        end
    end
    local cannonBudget=0
    -- France invests after getting tanks in the field, not instead of attacking.
    if #s.tanks>=2 then m.firstWave=true end
    if types.cannon and m.firstWave and have(types.miner)>0 and not bootstrap then
        if have(types.radar)==0 then plan[types.radar]={105,1060} end
        if have(types.radar)>0 and s.cash.powerOutput-s.cash.powerDrain<110 then
            plan[types.power]={108,760}
        end
        if have(types.cannon) < (#s.tanks>=5 and 2 or 1)
            and s.cash.powerOutput-s.cash.powerDrain>=100 then
            plan[types.cannon]={109,1100}
            if have(types.cannon)==0 and have(types.radar)>0 and not s.lanes.defense
                and s.frame<11000 then cannonBudget=850 end
        end
    end

    local proposal, score
    local function bid(a, p)
        if not score or p > score then proposal, score = a, p end
    end
    local infantryReserve = bootstrap and have(types.refinery)>0 and 1120 or 0
    for _, a in ipairs(s.opening) do
        if a.kind=="deploy" and s.mcv and a.unit==s.mcv.id then
            bid(a, 150)
        elseif a.kind=="place" then
            local x,y = a.x+1,a.y+1
            local ahead = (x-home.x)*dx+(y-home.y)*dy
            local at = dist(x,y,home.x,home.y)
            local p = 140-at*1.5
            if a.type==types.refinery then
                local nearest = 11
                for _, o in ipairs(m.ore) do nearest=math.min(nearest,dist(x,y,o.x,o.y)) end
                p=p-2.5*nearest
            elseif a.type==types.factory or a.type==types.radar then
                p=p+ahead*2
            elseif a.type==types.cannon then
                p=139-dist(x,y,emplacement.x,emplacement.y)*3
            end
            bid(a,p)
        elseif a.kind=="produce" and s.frame-m.openingOrder>=12 then
            local p=plan[a.type]
            local cap=a.category=="vehicle" and 2 or 1
            local queued=s.queued[a.type] or 0
            local funds=p and p[2]+(a.type==types.dog and infantryReserve or 0)
            if p and a.type==types.tank and #s.tanks>=2 then funds=funds+cannonBudget end
            if p and cash>=funds and (s.lanes[a.category] or 0)<cap
                and (a.type==types.tank or queued==0) then
                bid(a,p[1])
            end
        end
    end
    local committed = #s.tanks >= 2 or (s.frame >= 5800 and #s.tanks>=1)
    local staging = {x=home.x+dx*math.min(12,between(home,s.rally)*0.65),
                     y=home.y+dy*math.min(12,between(home,s.rally)*0.65)}
    return {goal=goal, stage=staging, cannon=cannon, committed=committed, build=proposal, priority=score or 0}
end

local function dogAI(u, s, plan, h, localView)
    local x,y=plan.goal.x,plan.goal.y
    if s.center then
        local vx,vy=direction(x-s.center.x,y-s.center.y)
        local lead,forward=nil,-math.huge
        for _,t in ipairs(s.tanks) do
            local projection=t.x*vx+t.y*vy
            if projection>forward then lead,forward=t,projection end
        end
        x,y=lead.x+vx*5-vy*3*h.side,lead.y+vy*5+vx*3*h.side
        if localView.closest and localView.range<7 then
            local cx,cy=direction(localView.closest.x-u.x,localView.closest.y-u.y)
            x,y=u.x+cx*2-cy*5*h.side,u.y+cy*2+cx*5*h.side
        end
    end
    if #s.tanks==0 and localView.range<7.5 then localView.escape=true end
    return x,y
end

local function tankAI(u, s, plan, h, localView)
    local target=plan.committed and plan.goal or plan.stage
    local dx,dy=direction(target.x-u.x,target.y-u.y)
    if plan.committed and s.center and not localView.escape and localView.range>7 then
        local ahead=(u.x-s.center.x)*dx+(u.y-s.center.y)*dy
        if ahead>7 and localView.tanks==0 then
            return s.center.x+dx*4,s.center.y+dy*4
        elseif localView.closest then
            return localView.closest.x-dy*2*h.side,localView.closest.y+dx*2*h.side
        end
    end
    return target.x,target.y
end

local function supportAI(u, s, plan)
    local rally=s.center or plan.stage
    local dx,dy=direction(plan.goal.x-rally.x,plan.goal.y-rally.y)
    return rally.x-dx*3, rally.y-dy*3
end

local function engineerAI(u, s, orders, h, age)
    if age<125 then return end
    if age<230 and h.target and s.own[h.target] and s.own[h.target].type=="FV" then return end
    local order,rank
    local mayBoard=s.types==allied and s.repairCount==0 and (s.air==0 or (s.count.FV or 0)>=2)
    for _,a in ipairs(orders) do
        local target=a.target and s.own[a.target]
        if mayBoard and a.kind=="board" and target and target.type=="FV" and target.mode~="repair" then
            local distance=between(u,target)
            local score=120-distance*2
            if distance<14 and (not rank or score>rank) then order,rank=a,score end
        elseif a.kind=="capture" and s.oil[a.target] then
            local score=122-between(u,s.oil[a.target])*1.4
            if score>89 and (not rank or score>rank) then order,rank=a,score end
        end
    end
    return order,rank
end

local function repairAI(u, s, plan, orders, h)
    local gx,gy=supportAI(u,s,plan)
    local threat=1000
    for _, e in ipairs(s.contacts) do
        if not economy[e.type] and (e.category~="building" or hardpoint[e.type]) then
            threat=math.min(threat,between(u,e))
        end
    end
    local patient=h.target and s.own[h.target]
    if patient and (patient.health or 100)<95 and between(u,patient)<=10 and threat>=4
        and s.frame-h.sent<110 then return end
    local order,rank
    for _,a in ipairs(orders) do
        local p
        if a.kind=="repair_vehicle" then
            local target=s.own[a.target]
            if target and target.type==s.types.tank and (target.health or 100)<=85
                and between(u,target)<=8 and threat>=4 then
                p=98-between(u,target)*3+(100-target.health)*0.16
                if h.target==a.target and s.frame-h.sent<105 then p=nil end
            end
        elseif a.kind=="move" and s.frame-h.sent>=34 then
            p=48+(dist(u.x,u.y,gx,gy)-dist(a.x,a.y,gx,gy))*6
            if h.dst and h.dst.x==a.x and h.dst.y==a.y then p=p-24 end
            if h.target and s.own[h.target] and s.frame-h.sent<90 and threat>=4 then p=nil end
        end
        if p and p>54 and (not rank or p>rank) then order,rank=a,p end
    end
    return order,rank
end

local function unitIntent(u, s, plan)
    local h=memory.units[u.id]
    local age=s.frame-h.sent
    local orders=s.orders[u.id]
    if not orders or age<12 then return end
    if u.type=="ENGINEER" then return engineerAI(u,s,orders,h,age) end
    if u.type=="FV" and u.mode=="repair" then return repairAI(u,s,plan,orders,h) end
    local target=plan.committed and plan.goal or plan.stage
    local dog=u.type==s.types.dog
    local armor=u.type==s.types.tank
    local flak=u.type==s.types.support
    if not (dog or armor or flak or u.type==s.types.rifle) then return end

    local nearest, danger, closest, nearby = 1000, 0, nil, {}
    local localTanks = 0
    for _, t in ipairs(s.tanks) do
        if t.id~=u.id and between(t,u)<9 then localTanks=localTanks+1 end
    end
    for _, e in ipairs(s.contacts) do
        local d=between(u,e)
        if d<11 and not economy[e.type] and (e.category~="building" or hardpoint[e.type]) then
            nearby[#nearby+1]=e
            if d<nearest then nearest,closest=d,e end
            if d<7 then
                danger=danger+(hardpoint[e.type] and 2 or e.category=="vehicle" and 1.2 or 0.45)
            end
        end
    end
    local friends=localTanks+(armor and 1 or 0)
    local wounded=h.hp<=(flak and 55 or 40) and s.frame-h.hit<=48 and nearest<=7
    local isolated=armor and danger>math.max(2.5,friends*1.6) and s.frame-h.hit<=32
    local view={closest=closest,range=nearest,tanks=localTanks,escape=wounded or isolated}
    local gx,gy=target.x,target.y
    if dog then
        gx,gy=dogAI(u,s,plan,h,view)
    elseif armor then
        gx,gy=tankAI(u,s,plan,h,view)
    elseif flak then
        gx,gy=supportAI(u,s,plan)
    end
    local escape=view.escape
    local movement=(dog or escape) and "move" or "attack_move"

    local attack, shot, move, step
    local progress = dist(u.x,u.y,gx,gy)
    local inMotion=h.dst and (h.dst.x~=u.x or h.dst.y~=u.y)
        and age<68 and s.frame-h.moved<24
    local ongoing=h.target and s.enemy[h.target]
    local keepShot=ongoing and between(u,ongoing)<(dog and 2.5 or 6.3) and age<135
    for _,a in ipairs(orders) do
        if a.kind=="attack" and (not escape or (not dog and nearest<=3)) then
            local e=s.enemy[a.target]
            if e then
                local d=between(u,e)
                local usable=not dog and d<=(flak and 7 or s.types==allied and 5.6 or 6.2)
                    or dog and e.category=="infantry" and d<=2.6 and danger<2.5
                if usable then
                    local rank = 73+(100-(e.health or 100))*0.24-d*2
                    if dog then rank=rank+9
                    elseif armor then
                        rank=rank+(e.category=="vehicle" and 20 or e.category=="infantry" and -9
                            or hardpoint[e.type] and 18 or industry[e.type] and 15
                            or power[e.type] and 13 or 5)
                    elseif flak then
                        rank=rank+(e.category=="aircraft" and 29 or e.category=="infantry" and 18 or -26)
                    end
                    if ongoing and e.id==ongoing.id and age<135 then rank=rank-45 end
                    if keepShot and e.id~=ongoing.id and (ongoing.health or 100)<40 then rank=rank-24 end
                    if not shot or rank>shot then attack,shot=a,rank end
                end
            end
        elseif a.kind==movement and a.x then
            if escape or (not inMotion and not keepShot and age>=24) then
                local x,y=a.x,a.y
                local gain=progress-dist(x,y,gx,gy)
                local rank=34+gain*4.8+math.min(18,age*0.12)
                local visited=h.visits[cell(x,y)]
                if visited and s.frame-visited<155 then rank=rank-21 end
                if escape and closest then
                    local away=1000
                    for _, e in ipairs(nearby) do away=math.min(away,dist(x,y,e.x,e.y)) end
                    rank=64+(away-nearest)*13+math.min(12,age*0.1)
                    if away<=nearest+0.5 then rank=rank-45 end
                    if plan.cannon and away>nearest then
                        rank=rank+math.min(15,math.max(0,between(u,plan.cannon)-dist(x,y,plan.cannon.x,plan.cannon.y))*3)
                    end
                    if armor and away>nearest then
                        for _, r in ipairs(s.repairers) do
                            if between(u,r)<12 then
                                rank=rank+math.min(12,math.max(0,between(u,r)-dist(x,y,r.x,r.y))*2.4)
                                break
                            end
                        end
                    end
                elseif dog and closest and nearest<7 then
                    local d=dist(x,y,closest.x,closest.y)
                    rank=rank+15-math.abs(d-4)*6
                    if d<2 then rank=rank-24 end
                end
                for _, t in ipairs(s.tanks) do
                    if t.id~=u.id and dist(x,y,t.x,t.y)<2 then rank=rank-4 end
                end
                if not step or rank>step then move,step=a,rank end
            end
        end
    end
    if attack and shot>58 and (not step or shot>=step) then return attack,shot end
    if move and step>43 then return move,step end
end

return function(api)
    local cash=api.economy()
    if not cash then return "wait" end
    local units, buildings=api.units(),api.buildings()
    local types=memory.types
    if not types then
        for _, b in ipairs(buildings) do
            if b.type==allied.yard then types=allied elseif b.type==soviet.yard then types=soviet end
        end
        for _, u in ipairs(units) do
            if u.type==allied.mcv then types=allied elseif u.type==soviet.mcv then types=soviet end
        end
        memory.types=types
    end
    if not types then return "wait" end
    local s={frame=api.frame(), rally=api.rally(), cash=cash, units=units, contacts=api.enemies(),
             types=types, tanks={}, cannons={}, air=0, foot=0, repairers={}, repairCount=0,
             own={}, enemy={}, oil={}, count={},
             queued={}, lanes={}, opening={}, orders={}}
    local function own(u)
        s.own[u.id]=u
        if u.type then s.count[u.type]=(s.count[u.type] or 0)+1 end
    end
    for _, b in ipairs(buildings) do
        own(b)
        if b.type==types.yard then s.yard=b end
        if types.cannon and b.type==types.cannon then s.cannons[#s.cannons+1]=b end
    end
    local x,y=0,0
    for _,u in ipairs(s.units) do
        own(u)
        if u.type==types.mcv then s.mcv=u end
        if u.type=="FV" and u.mode=="repair" then
            s.repairers[#s.repairers+1]=u
            s.repairCount=s.repairCount+1
        end
        if u.type==types.tank then
            s.tanks[#s.tanks+1]=u
            x,y=x+u.x,y+u.y
        end
    end
    if #s.tanks>0 then s.center={x=x/#s.tanks,y=y/#s.tanks} end
    for _,e in ipairs(s.contacts) do
        s.enemy[e.id]=e
        if e.category=="aircraft" then s.air=s.air+1 end
        if e.category=="infantry" then s.foot=s.foot+1 end
    end
    for _,n in ipairs(api.neutral_buildings()) do
        if n.type=="CAOILD" then s.oil[n.id]=n end
    end
    for _,p in ipairs(api.production()) do
        local n=p.queued+(p.state=="queued" and 0 or 1)
        s.queued[p.type]=(s.queued[p.type] or 0)+n
        s.lanes[p.category]=(s.lanes[p.category] or 0)+n
    end
    for _,kind in ipairs({"deploy","place","produce","attack","move","attack_move","board","capture","repair_vehicle"}) do
        for _,a in ipairs(api.actions(kind)) do
            if kind=="deploy" or kind=="place" or kind=="produce" then
                s.opening[#s.opening+1]=a
            elseif a.unit then
                local u=s.own[a.unit]
                if u and (kind~="move" or u.type==types.dog or u.type==types.tank
                    or u.type==types.support or u.type==types.rifle or u==s.mcv) then
                    local orders=s.orders[a.unit] or {}
                    s.orders[a.unit]=orders
                    orders[#orders+1]=a
                end
            end
        end
    end
    update(s)
    local plan=strategy(s,api)
    if not plan then return "wait" end
    local choice,priority=plan.build,plan.priority
    if s.mcv and not s.yard and not choice then
        local h=memory.units[s.mcv.id]
        if h and s.frame-h.sent>=50 then
            for _,a in ipairs(s.orders[s.mcv.id] or {}) do
                if a.kind=="move" then
                    local rank=90-dist(a.x,a.y,memory.home.x,memory.home.y)*5
                    if h.visits[cell(a.x,a.y)] then rank=rank-20 end
                    if rank>priority then choice,priority=a,rank end
                end
            end
        end
    end
    for _,u in ipairs(s.units) do
        local a,p=unitIntent(u,s,plan)
        if a and p>priority then choice,priority=a,p end
    end
    if not choice then return "wait" end
    if choice.kind=="produce" then memory.openingOrder=s.frame end
    local h=choice.unit and memory.units[choice.unit]
    if h then
        h.sent,h.target=s.frame,choice.target
        h.dst=(choice.kind=="move" or choice.kind=="attack_move") and {x=choice.x,y=choice.y} or nil
        if h.dst then h.visits[cell(h.dst.x,h.dst.y)]=s.frame end
    end
    return choice.id
end
