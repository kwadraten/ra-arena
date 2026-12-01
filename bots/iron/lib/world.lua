-- Rebuild contact groups from this observation. Persist estimates, never
-- mobile aliases or action offers, across disappearing/reappearing contacts.
local K=require('lib.knowledge')
local U=require('lib.util')
local W={}

local function groundPower(e)
    local info=K.units[e.type]
    if info and (info.role=='brawler' or info.role=='artillery' or info.role=='special')
        and e.category~='naval' and K.targetClass(e)~='air' and (info.vs.arm or 0)>0 then
        return info.cost/700*(.4+.006*(e.health or 100))
    end
    local b=K.bldgs[e.type]
    if b and b.kind=='defense' then return .65*(e.health or 100)/100 end
    return 0
end

local function districtPower(e)
    local unit = K.units[e.type]
    if unit and ((unit.vs.arm or 0) + (unit.vs.inf or 0) + (unit.vs.bld or 0)) > 0
        and unit.role ~= 'miner' then
        local weight = unit.infantry and .62 or .9
        return unit.cost / 700 * weight * (.4 + .006 * (e.health or 100))
    end
    return groundPower(e)
end

function W.observe(s,m,players)
    if #players==0 then return end
    local byName,order={},{}
    m.rivals=m.rivals or {}
    for _,p in ipairs(players) do
        if not p.own then
            if p.defeated then m.rivals[p.name]=nil end
            local r={name=p.name,defeated=p.defeated,contacts={},sites={},counts={},force=0,value=0}
            byName[p.name]=r
            order[#order+1]=r
        end
    end
    s.rivals=byName
    if #order<2 then return end
    s.rivalOrder=order
    for _,e in ipairs(s.contacts) do
        local r=byName[e.owner]
        if r and not r.defeated then
            r.contacts[#r.contacts+1]=e
            if e.category=='building' then r.visible=true end
        end
    end
    local origin=s.center or m.home or s.yard or s.rally
    for cell,b in pairs(m.enemyBldgs) do
        local r=byName[b.owner]
        local age=s.frame-b.frame
        if r and r.defeated then
            m.enemyBldgs[cell]=nil
        elseif r and age<=4800 then
            r.sites[cell]=b
            r.counts[b.type]=(r.counts[b.type] or 0)+1
            local info=K.bldgs[b.type]
            local value=(K.killValue[b.type] or 8)*(1-age/5400)
            r.value=r.value+value
            -- A dock remains a valid campaign when all land targets are gone.
            local rank=value-(info and info.kind=='dock' and 22 or 0)-U.between(b,origin)*.65
            if not r.rank or rank>r.rank or rank==r.rank and cell<r.cell then
                r.anchor,r.rank,r.cell=b,rank,cell
            end
        end
    end
    for _,r in ipairs(order) do
        if m.contested and not r.anchor then
            local best, distance
            for _, e in ipairs(r.contacts) do
                local d=U.between(e,origin)
                if not distance or d<distance then best,distance=e,d end
            end
            if best then
                r.anchor, r.cell = best, U.cell(best.x,best.y)
                r.mobile, r.visible = true, true
            end
        end
        if r.anchor then
            local old=m.rivals[r.name]
            local third=0
            for _,e in ipairs(U.nearby(s,r.anchor.x,r.anchor.y,18)) do
                local strength=m.contested and districtPower(e) or groundPower(e)
                if e.owner==r.name then r.force=r.force+strength
                elseif e.category~='building' then third=third+strength end
            end
            r.third=third -- presence, not proof these units are engaging the rival
            r.force=math.max(r.force,old and old.force*math.max(0,1-(s.frame-old.frame)/1800) or 0)
            local fresh=s.frame-(r.anchor.frame or s.frame)
            r.confidence=math.max(0,1-fresh/4800)
            if m.contested then
                r.production=0
                for _, b in pairs(r.sites) do
                    local kind=(K.bldgs[b.type] or {}).kind
                    if kind=='conyard' or kind=='production' then r.production=r.production+1 end
                end
            end
            m.rivals[r.name]={frame=s.frame,force=r.force}
        end
    end
end

return W
