local function distance(x,y,a,b)
    return math.sqrt((x-a)^2+(y-b)^2)
end

local function cell(x,y) return x*512+y end
local mobile = {MTNK=true,FV=true,E1=true,GGI=true,SREF=true,MGTK=true,ROBO=true}
local forts = {NALASR=true,TESLA=true,GAPILL=true,YAGGUN=true,GTGCAN=true,ATESLA=true}
local stores = {NAREFN=true,NAWEAP=true,GAREFN=true,GAWEAP=true,YAREFN=true,YAWEAP=true}
local miners = {HARV=true,CMIN=true,SMIN=true}
local attempts, issued, ore, dugIn = {}, {}, {}, {}
local nextThink, nextScan, lastSeen = 0, 0, -1000
local homeX, homeY, targetX, targetY
local sweep = 0

return function(api)
    local frame = api.frame()
    if frame < nextThink then return "wait" end
    nextThink = frame+12
    local eco = api.economy()
    if not eco then return "wait" end
    local rally = api.rally()
    local units, blds = api.units(), api.buildings()
    local own, have, line, queue, enemy = {}, {}, {}, {}, {}
    local yard, mcv, scout, guns = nil,nil,nil,{}
    for _, b in ipairs(blds) do
        own[b.id] = b
        if b.type then have[b.type] = (have[b.type] or 0)+1 end
        if b.type == "GACNST" then yard = b end
        if b.type == "GTGCAN" then guns[#guns+1]=b end
    end
    for _,u in ipairs(units) do
        own[u.id] = u
        if u.type then have[u.type] = (have[u.type] or 0)+1 end
        if u.type == "AMCV" then mcv = u end
        if u.type == "E1" and not scout then scout=u end
    end
    if yard then homeX,homeY=yard.x+1,yard.y+1
    elseif mcv and not homeX then homeX,homeY=mcv.x,mcv.y end
    if not homeX then return "wait" end
    local dx,dy = rally.x-homeX,rally.y-homeY
    local denom=math.max(1,math.sqrt(dx*dx+dy*dy))
    dx,dy=dx/denom,dy/denom
    local towardX,towardY=rally.x+dx*17,rally.y+dy*17
    local oil={}
    for _,e in ipairs(api.neutral_buildings()) do
        if e.type=="CAOILD" then oil[e.id]=e end
    end

    local frontX,frontY=homeX,homeY
    for _,b in ipairs(guns) do
        if distance(b.x,b.y,towardX,towardY)<distance(frontX,frontY,towardX,towardY) then
            frontX,frontY=b.x,b.y
        end
    end
    local air, foot, threats, close = 0,0,0,nil
    local best
    for _,e in ipairs(api.enemies()) do
        enemy[e.id]=e
        local dh=distance(e.x,e.y,homeX,homeY)
        local df=distance(e.x,e.y,frontX,frontY)
        if e.category=="building" then
            local worth=(forts[e.type] and 25 or stores[e.type] and 18 or 11)-df
            if not best or worth>best then best,targetX,targetY,lastSeen=worth,e.x,e.y,frame end
        elseif not miners[e.type] and math.min(dh,df)<19 then
            threats=threats+1
            if e.category=="infantry" then foot=foot+1 end
            if e.category=="aircraft" or e.type=="SCHP" then air=air+1 end
            if not close or df<distance(close.x,close.y,frontX,frontY) then close=e end
        end
    end
    if not best and frame-lastSeen>820 and distance(frontX,frontY,towardX,towardY)<13 then
        sweep=math.floor(frame/1150)%4
        if sweep==1 then towardX,towardY=towardX+dy*10,towardY-dx*10
        elseif sweep==2 then towardX,towardY=towardX-dy*10,towardY+dx*10
        elseif sweep==3 then towardX,towardY=towardX+dx*10,towardY+dy*10 end
    end
    local goalX,goalY=towardX,towardY
    if targetX and frame-lastSeen<820 then goalX,goalY=targetX,targetY end
    if frame>=nextScan then
        nextScan=frame+108
        for _,p in ipairs(api.terrain()) do
            local k=cell(p.x,p.y)
            if p.kind==5 then ore[k]=p else ore[k]=nil end
        end
    end
    for _,q in ipairs(api.production()) do
        local n=q.queued+(q.state=="queued" and 0 or 1)
        queue[q.type]=(queue[q.type] or 0)+n
        line[q.category]=(line[q.category] or 0)+n
    end
    local function total(t) return (have[t] or 0)+(queue[t] or 0) end
    local function age(k) return frame-(attempts[k] or -1000) end
    local order,score
    local function bid(a,p)
        if not score or p>score then order,score=a,p end
    end
    for _,a in ipairs(api.actions("deploy")) do
        local u=own[a.unit]
        if u and u==mcv and age(a.unit)>48 then bid(a,148) end
        if u and u.type=="GGI" and age(a.unit)>100 then
            local near=close and distance(u.x,u.y,close.x,close.y)
            if dugIn[u.id] then
                if not near and age(u.id)>350 then bid(a,94) end
            elseif near and near<7 and close.category~="infantry" then
                bid(a,120)
            end
        end
    end
    local span=distance(frontX,frontY,goalX,goalY)
    local creep=#guns>=1 and span>8 and (not close or distance(close.x,close.y,frontX,frontY)>5)
    if age("place")>24 then
        for _,a in ipairs(api.actions("place")) do
            local px,py=a.x+1,a.y+1
            local at=distance(px,py,homeX,homeY)
            local advance=span-distance(px,py,goalX,goalY)
            local safety=distance(px,py,frontX,frontY)
            local p=122-at*1.5
            if a.type=="GAREFN" then
                local bestOre=12
                for _,tile in pairs(ore) do
                    bestOre=math.min(bestOre,distance(a.x+2,a.y+2,tile.x,tile.y))
                end
                p=p-2.2*bestOre
            elseif a.type=="GTGCAN" then
                if #guns==0 then
                    p=135-distance(px,py,homeX+dx*13,homeY+dy*13)*3
                else
                    p=130+advance*2.2-math.max(0,safety-7)*6
                end
            elseif a.type=="GAPOWR" and creep then
                p=124+advance*2.4-math.max(0,safety-7)*5
            elseif #guns==0 and (a.type=="GAPOWR" or a.type=="GAPILE" or a.type=="GAAIRC") then
                local step=a.type=="GAAIRC" and 11 or a.type=="GAPILE" and 8 or 5
                p=126-distance(px,py,homeX+dx*step,homeY+dy*step)*2.1
            elseif a.category=="defense" then
                local tx,ty=frontX+dx*3,frontY+dy*3
                if close then tx,ty=(frontX+close.x)*0.5,(frontY+close.y)*0.5 end
                p=118-distance(px,py,tx,ty)*3.2
            end
            bid(a,p)
        end
    end
    local plan={}
    if total("GAPOWR")==0 or eco.powerOutput-eco.powerDrain<75
        or (creep and #guns>=2 and eco.credits>=2000 and total("GAPOWR")<#guns+3) then
        plan.GAPOWR={117,760}
    end
    if total("GAREFN")<2 then plan.GAREFN={114,1480} end
    if total("GAPILE")==0 then plan.GAPILE={113,490} end
    if total("GAAIRC")==0 then plan.GAAIRC={108,1100} end
    if total("GAWEAP")==0 then plan.GAWEAP={105,1500} end
    if total("GAREFN")==2 and #guns>=2 then plan.GAREFN={103,1950} end
    if total("GATECH")==0 and #guns>=2 then plan.GATECH={94,2250} end
    if total("GTGCAN")<math.min(10,span>8 and #guns+1 or 2)
        and eco.powerOutput-eco.powerDrain>=75 then plan.GTGCAN={113,1550} end
    if total("GAPILL")<(threats>=3 and 4 or 1) and total("GAREFN")>=1 then
        plan.GAPILL={threats>4 and #guns<2 and 118 or 96,490}
    end
    if total("NASAM")<math.min(4,air+1) and (air>0 or #guns>=2) then plan.NASAM={104,940} end
    if total("CMIN")<3 and total("GAREFN")>=2 then plan.CMIN={102,total("CMIN")==0 and 500 or 1450} end
    if total("MTNK")<(threats>=3 and 5 or 2) then plan.MTNK={87,840} end
    if total("FV")<math.min(6,1+air+math.floor(foot/4)) then plan.FV={86+math.min(18,air*6+foot),670} end
    if total("SREF")<7 then plan.SREF={105,1480} end
    if total("E1")<1 then plan.E1={74,210} end
    if total("GGI")<(threats>2 and 4 or 1) then plan.GGI={85,490} end
    if next(oil) and total("ENGINEER")==0 then plan.ENGINEER={116,520} end
    local reserve=plan.GTGCAN and not line.defense and 1500 or 0
    for _,a in ipairs(api.actions("produce")) do
        local p=plan[a.type]
        local n=(a.category=="vehicle" or a.category=="infantry") and 2 or 1
        local extra=(a.category=="vehicle" or a.category=="infantry")
            and a.type~="CMIN" and a.type~="ENGINEER" and reserve or 0
        if p and eco.credits>=p[2]+extra and (line[a.category] or 0)<n and age(a.category)>22 then
            bid(a,p[1])
        end
    end
    for _,a in ipairs(api.actions("capture")) do
        if oil[a.target] and age(a.unit)>220 then bid(a,125) end
    end
    if total("CMIN")==0 and have.GAWEAP and eco.credits<500 then
        for _,a in ipairs(api.actions("sell")) do
            local b=own[a.unit]
            if b and ((b.type=="GAPOWR" and eco.powerOutput-eco.powerDrain>=250) or b.type=="GAPILL") then
                bid(a,137)
            end
        end
    end
    for _,a in ipairs(api.actions("repair")) do
        local b=own[a.unit]
        if b and b.health and b.health<=60 and age(b.id)>135 and eco.credits>=300 then
            bid(a,b.type=="GTGCAN" and 118 or 100)
        end
    end

    local push=#guns>=2 and ((have.SREF or 0)>=2 or distance(frontX,frontY,goalX,goalY)<14)
    for _,a in ipairs(api.actions("attack")) do
        local u,e=own[a.unit],enemy[a.target]
        if u and e and mobile[u.type] and age(u.id)>35 then
            local d=distance(u.x,u.y,e.x,e.y)
            local defended=distance(e.x,e.y,frontX,frontY)<15 or distance(e.x,e.y,homeX,homeY)<13
            local old=issued[u.id]
            if (defended or push or d<=6) and d<24 and (not old or old.target~=e.id or age(u.id)>195) then
                local p=76-d*1.35+(100-e.health)*0.21
                if e.category=="aircraft" then p=p+(u.type=="FV" and 30 or -30)
                elseif e.category=="infantry" then p=p+((u.type=="FV" or u.type=="SREF") and 19 or -7)
                elseif u.type=="SREF" and e.category=="building" then p=p+23
                elseif e.category=="vehicle" and not miners[e.type] then p=p+13 end
                bid(a,p)
            end
        end
    end
    if not score or score<83 then
        local move=api.actions(mcv and "move" or "attack_move")
        for _,a in ipairs(move) do
            local u=own[a.unit]
            if u and not dugIn[u.id] and (u==mcv or mobile[u.type]) and age(u.id)>42 then
                local old=issued[u.id]
                if not old or not enemy[old.target] or age(u.id)>165 then
                    local gx,gy=frontX+dx*3,frontY+dy*3
                    if u==mcv then gx,gy=homeX,homeY
                    elseif push or (u==scout and frame>1650 and not close) then gx,gy=goalX,goalY
                    elseif close then gx,gy=(gx+close.x)*0.5,(gy+close.y)*0.5 end
                    local d=distance(u.x,u.y,gx,gy)
                    local after=distance(a.x,a.y,gx,gy)
                    if d>3 or u==mcv then
                        local penalty=old and old.k==cell(a.x,a.y) and 28 or 0
                        bid(a,48+math.min(13,age(u.id)*0.065)+(d-after)*4.7-penalty)
                    end
                end
            end
        end
    end
    if not order then return "wait" end
    attempts[order.unit or (order.kind=="produce" and order.category or order.kind)]=frame
    if order.unit then
        issued[order.unit]={target=order.target,k=order.x and cell(order.x,order.y)}
        if order.kind=="deploy" and own[order.unit].type=="GGI" then
            dugIn[order.unit]=not dugIn[order.unit]
        end
    end
    return order.id
end
