-- Live counterparts to the generic transport policy tests. The map only
-- accelerates the fixture's production and exposes a legal coastline.
local phase, last, rider, boarded, left = 1, -1000, nil, false, false
local boardAt = -1000
local types = {"SHAD", "LCRF"}
local buildings = {"GAPOWR", "GAREFN", "GAPILE", "GAWEAP", "AMRADR", "GAYARD"}
local tried = {}
local travelAt, unloadedAt

local function d2(x,y,a,b) return (x-a)^2+(y-b)^2 end

return function(api)
    local frame=api.frame()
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
    for _,p in ipairs(api.production()) do queued[p.type]=p.state end
    if frame>=10400 then
        local q, available={},{}
        for _,a in ipairs(api.actions("produce")) do available[#available+1]=a.type end
        for t,state in pairs(queued) do q[#q+1]=t..":"..state end
        table.sort(q)
        error("unfinished air/naval fixture: "..types[phase]..", boarded="..tostring(boarded)..
              ", unload issued="..tostring(left).."; queue "..table.concat(q,",").."; buildable "..table.concat(available,","))
    end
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
    -- The closest placements can crowd the yard on this map, leaving no
    -- visible 3x3 foundation for the war factory. Use the tech probe's order.
    local placement=first("place")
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
        api.log(types[phase], 'same passenger returned', passenger.id, frame)
        phase,rider,boarded,left=phase+1,nil,false,false
        travelAt,unloadedAt=nil,nil
    elseif rider and not passenger then
        boarded=true
        a=first("unload",function(v) return v.unit==transport.id end)
        if a and (not unloadedAt or frame-unloadedAt>=120) then
            left=true
            unloadedAt=frame
            return order(a)
        end
        if yard then
            a=moveToward(transport,yard.x,yard.y)
            if a then return order(a) end
        end
    elseif passenger and not boarded then
        if phase==2 and transport.capabilities then
            -- On this map the naval factory exit faces a cliff. The stock
            -- cursor can offer board despite the infantry having no route.
            -- Sail around to the open approach before trying the handshake.
            local meet={x=65,y=85}
            if d2(transport.x,transport.y,meet.x,meet.y)>4 then
                if not travelAt or frame-travelAt>=120 then
                    travelAt=frame
                    local request=api.order('move',transport.id,meet)
                    if request then last=frame; return request end
                end
                return 'wait'
            end
            if d2(passenger.x,passenger.y,transport.x,transport.y)>16 then
                local step=moveToward(passenger,transport.x,transport.y)
                if step then return order(step) end
            end
        end
        -- Allow time for the original entry mission to finish. Reissuing the
        -- same order every decision can restart docking while the rider walks.
        if rider and frame-boardAt<130 then return 'wait' end
        a=first("board",function(v) return v.unit==passenger.id and v.target==transport.id end)
        if a then
            rider,boardAt=passenger.id,frame
            return order(a)
        end
        if frame-boardAt>100 and frame-last>180 then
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
