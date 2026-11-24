-- Live counterparts to the generic transport policy tests. The map only
-- accelerates the fixture's production and exposes a legal coastline.
local phase, last, rider, boarded, left = 1, -1000, nil, false, false
local boardAt = -1000
local types = {"SHAD", "LCRF"}
local buildings = {"GAPOWR", "GAREFN", "GAPILE", "GAWEAP", "GAYARD"}
local tried = {}

local function d2(x,y,a,b) return (x-a)^2+(y-b)^2 end

return function(api)
    local frame=api.frame()
    assert(frame<10400 or phase==3, "unfinished air/naval fixture: "..(types[phase] or "?"))
    if frame-last<35 then return "wait" end
    local function order(a)
        last=frame
        return a.id
    end
    local function first(kind, ok)
        for _,a in ipairs(api.actions(kind)) do
            if not ok or ok(a) then return a end
        end
    end
    if phase==3 then
        local a=first("sell")
        return a and order(a) or "wait"
    end
    local have, queued, passenger, transport, mcv = {}, {}
    local yard
    for _,b in ipairs(api.buildings()) do
        have[b.type]=true
        if b.type=="GACNST" then yard=b end
    end
    for _,u in ipairs(api.units()) do
        have[u.type]=true
        if u.type=="E1" then passenger=u end
        if u.type==types[phase] then transport=u end
        if u.type=="AMCV" then mcv=u end
    end
    for _,p in ipairs(api.production()) do queued[p.type]=true end
    local a=first("deploy",function(v) return v.type=="AMCV" end)
    if a then return order(a) end
    if mcv and not yard and frame-last>=100 then
        local r=api.rally()
        local move,score
        for _,v in ipairs(api.actions("move")) do
            if v.unit==mcv.id then
                local k=v.x*512+v.y
                local cost=d2(v.x,v.y,r.x,r.y)+d2(v.x,v.y,mcv.x,mcv.y)*0.35+80*(tried[k] or 0)
                if not score or cost<score then move,score=v,cost end
            end
        end
        if move then
            local k=move.x*512+move.y
            tried[k]=(tried[k] or 0)+1
            return order(move)
        end
    end
    local placement,best
    for _,v in ipairs(api.actions("place")) do
        local d=yard and d2(v.x,v.y,yard.x,yard.y) or 0
        if not best or d<best then placement,best=v,d end
    end
    if placement then return order(placement) end
    for _,t in ipairs(buildings) do
        if not have[t] and not queued[t] then
            a=first("produce",function(v) return v.type==t end)
            if a then return order(a) end
        end
    end
    if not transport and not queued[types[phase]] then
        a=first("produce",function(v) return v.type==types[phase] end)
        if a then return order(a) end
    end
    if not passenger and not rider and not queued.E1 then
        a=first("produce",function(v) return v.type=="E1" end)
        if a then return order(a) end
    end
    if not transport then return "wait" end
    local function moveToward(actor, x,y)
        local choice,gain
        for _,v in ipairs(api.actions("move")) do
            if v.unit==actor.id then
                local g=d2(actor.x,actor.y,x,y)-d2(v.x,v.y,x,y)
                if g>1 and (not gain or g>gain) then choice,gain=v,g end
            end
        end
        return choice
    end
    if left and passenger and passenger.id==rider then
        phase,rider,boarded,left=phase+1,nil,false,false
    elseif rider and not passenger then
        boarded=true
        a=first("unload",function(v) return v.unit==transport.id end)
        if a then
            left=true
            return order(a)
        end
        if yard then
            a=moveToward(transport,yard.x,yard.y)
            if a then return order(a) end
        end
    elseif passenger and not boarded then
        if d2(passenger.x,passenger.y,transport.x,transport.y)>49 and frame-boardAt>180 then
            a=moveToward(transport,passenger.x,passenger.y)
            if a then return order(a) end
        end
        a=first("board",function(v) return v.unit==passenger.id and v.target==transport.id end)
        if a then
            rider,boardAt=passenger.id,frame
            return order(a)
        end
        if frame-boardAt>100 then
            -- A transport at a pier can be close but still not on a legal
            -- boarding cell. Try to beach beside the passenger first.
            a=moveToward(transport,passenger.x,passenger.y)
                or (yard and moveToward(transport,yard.x,yard.y))
                or moveToward(passenger,transport.x,transport.y)
            if a then return order(a) end
        end
    end
    return "wait"
end
