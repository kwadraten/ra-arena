-- One gunner at a time. Engine offers, not the original house, determine
-- which half of a mixed-tech combination can actually be assembled.
local K=require('lib.knowledge')
local U=require('lib.util')
local G={}

local function blastValue(s,e)
    local cached=s.blastValues[e.id]
    if cached~=nil then return cached end
    s.blastValues[e.id]=0
    if K.targetClass(e)=='air' then return nil end
    local worth=0
    for _,v in ipairs(s.contacts) do
        if K.targetClass(v)~='air' and U.dist2(v.x,v.y,e.x,e.y)<=9 then
            local info=K.units[v.type] or K.bldgs[v.type]
            worth=worth+math.min(1200,info and info.cost or 200)*(v.category=='building' and .55 or .85)
        end
    end
    if worth<1250 then return nil end
    for _,b in ipairs(s.buildings) do if U.between(b,e)<6 then return nil end end
    for _,v in ipairs(s.units) do if v.id~=s.gunCar and U.between(v,e)<6 then return nil end end
    s.blastValues[e.id]=worth
    return worth
end

local function fit(s,mode)
    local p=K.gunnerModes[mode]
    if p.blast then return s.blastPrize and 122 or 0 end
    local m=s.threatMix
    local n=m.inf+m.arm+m.air+math.min(2,m.bld)
    if n==0 then return 0 end
    local v=p.vs
    return 55+26*((v.inf or 0)*m.inf+(v.arm or 0)*m.arm+(v.air or 0)*m.air+(v.bld or 0)*math.min(2,m.bld))/n+math.min(p.range,14)*.4
end

function G.prepare(s,mem)
    s.blastValues={}
    local j=mem.gunner
    if j then
        local car=s.own[j.car]
        if not car or car.mode=='repair' then mem.gunner=nil; return end
        if not j.loaded then
            if j.sent and not s.own[j.man] and s.unloads[j.car] then j.loaded=true;j.lastPrize=s.frame
            elseif not s.own[j.man] or s.frame-j.start>420 then mem.gunner=nil;mem.gunRetry=s.frame+240; return end
        elseif s.own[j.man] then mem.gunner=nil; return end
        s.gunCar=j.car
    end
    local fvOffered=s.offered.FV
    local cars={}
    for id,cap in pairs(s.carriers) do
        if cap.repairGunner and not s.medics[id] and not s.unloads[id] and not (mem.lift and mem.lift.car==id) then cars[#cars+1]=s.own[id] end
    end
    local mixed=s.count.NACNST and s.count.GACNST
    if not j and #cars==0 and not fvOffered and not mixed and not s.count.GACNST then return end
    local blastPossible=mixed or j and K.gunnerModes[j.mode].blast or s.offered.IVAN or s.offered.CIVAN or s.offered.TERROR or s.count.IVAN or s.count.CIVAN or s.count.TERROR
    if blastPossible then
        for _,e in ipairs(s.contacts) do
            local w=blastValue(s,e)
            if w and w>0 then s.blastPrize=w; break end
        end
    end
    if j then return end
    if mem.gunRetry and s.frame<mem.gunRetry then return end
    local best,score,buy,price,buyScore
    for t,mode in pairs(K.gunnerMode) do if s.count[t] or s.offered[t] then
        local v=fit(s,mode)
        -- Keep AA cover if the new weapon cannot engage the observed air.
        if s.air>0 and (s.count.FV or 0)<=1 and not K.gunnerModes[mode].vs.air then v=0 end
        if v>=96 then
            for _,u in ipairs(s.units) do if u.type==t then
                for _,car in ipairs(cars) do
                    local a=(s.boards[u.id] or {})[car.id]
                    local n=v-U.between(u,car)*1.2
                    if a and n>80 and (not score or n>score) then
                        best,score={car=car.id,man=u.id,mode=mode,start=s.frame},n
                    end
                end
                if #cars==0 and fvOffered and (s.count.FV or 0)==0 and v>108 and (not buyScore or v>buyScore) then buy,price,buyScore='FV',600,v end
            end end
            local ui=K.units[t]
            if #cars>0 and ui and s.offered[t] and not s.count[t] and v>108 and (not buyScore or v>buyScore) then buy,price,buyScore=t,ui.cost,v end
        end
    end end
    -- A repair IFV is not a spare hull. If both products are genuinely
    -- unlocked and a valuable cluster still exists, buy the gunner first
    -- and budget for one extra chassis without interrupting the medic.
    local hulls=(s.count.FV or 0)+(s.queued.FV or 0)
    if not best and #cars==0 and mixed and s.blastPrize and fvOffered and s.offered.IVAN and hulls<2 and s.cash.credits>=2600 then
        if not s.count.IVAN and not s.queued.IVAN then buy,price='IVAN',K.units.IVAN.cost
        elseif s.count.IVAN and not s.queued.FV then buy,price='FV',K.transport.FV.buy end
    end
    if best then mem.gunner=best; s.gunCar=best.car
    elseif buy and s.cash.credits>=price+800 then s.gunBuy,s.gunCost=buy,price
    elseif s.cash.credits>=2500 and s.count[mem.faction.factory] then
        for _,path in ipairs(K.mixedTech) do
            local demand=path.mode and (#cars>0 or fvOffered) and fit(s,path.mode)>104 or
                not path.mode and (s.count.IVAN or s.count.SHK or s.count.VIRUS)
            if path.yard~=mem.faction.yard and s.count[path.yard] and demand and not s.offered[path.product] then
                for _,t in ipairs(path.needs) do
                    if not s.count[t] and (s.offered[t] or s.queued[t]) then
                        if not s.queued[t] then s.gunBuy,s.gunCost=t,K.bldgs[t].cost end
                        break
                    end
                end
                if s.gunBuy then break end
            end
        end
    end
end

function G.intent(s,u)
    local j=s.mem.gunner
    if not j then return false end
    if not j.loaded then
        if u.id==j.car then return true end
        if u.id==j.man then
            local a=(s.boards[u.id] or {})[j.car]
            return true,(not j.sent or s.frame-j.sent>140) and a or nil,138
        end
        return false
    end
    if u.id~=j.car then return false end
    local profile=K.gunnerModes[j.mode]
    local best,score
    local h=s.mem.units[u.id]
    for _,a in ipairs(s.orders[u.id] or {}) do
        local e=a.kind=='attack' and s.enemy[a.target]
        if e and K.effect(profile,e)>0 then
            local d=U.between(u,e)
            local worth=profile.blast and blastValue(s,e) or 0
            if not profile.blast or worth and worth>=1250 then
                local n=88+K.effect(profile,e)*8+math.min(32,(worth or 0)/85)+(100-(e.health or 100))*.18-d*.65
                if n>60 and (not score or n>score) then best,score=a,n end
            end
        end
    end
    if best then
        j.lastPrize=s.frame
        if best.target==h.target and s.frame-h.sent<120 then return true end
        return true,best,score
    end
    -- Cancel a now-bad blast approach (e.g. friendly tanks moved into the
    -- group). Unload only at a safe rally, leaving an ordinary IFV again.
    -- In crowded fights target offers are capped. Keep a valid ongoing
    -- mission when its target is still safe, even if the offer vanished.
    if profile.blast and h.target and s.enemy[h.target] and (blastValue(s,s.enemy[h.target]) or 0)>=1250 then return true end
    if profile.blast and (h.target or s.frame-(j.lastPrize or s.frame)>200) then
        if U.between(u,s.mem.home)<7 and s.frame-j.lastPrize>200 and s.unloads[u.id] then
            local clear=true
            for _,e in ipairs(s.contacts) do if U.between(u,e)<9 then clear=false;break end end
            if clear then return true,s.unloads[u.id],132 end
        end
        if not h.target and s.frame-h.sent<90 then return true end
        local back,dist
        for _,a in ipairs(s.orders[u.id] or {}) do
            if a.kind=='move' then
                local d=U.between(a,s.mem.home)
                if not dist or d<dist then back,dist=a,d end
            end
        end
        return true,back,145
    end
    if not profile.blast then
        -- Supply the confirmed weapon while preserving the IFV chassis traits.
        local chassis = K.units.FV or {}
        s.gunProfile = {
            role = 'brawler', range = profile.range, vs = profile.vs, cost = 600,
            speed = chassis.speed or 'fast', moveFire = chassis.moveFire ~= false,
            infantry = false, crushable = false,
        }
        return false
    end
    return true
end

function G.record(s,a)
    local j=s.mem.gunner
    if not j then return end
    if a.kind=='board' and a.unit==j.man and a.target==j.car then j.sent=s.frame end
    if a.kind=='unload' and a.unit==j.car then s.mem.gunner=nil;s.mem.gunRetry=s.frame+400 end
end
return G
