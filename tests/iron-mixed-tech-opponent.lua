-- Passive armor near the yard creates a valuable cluster for the live probe.
local parked={}
return function(api)
    local have,q={},{}
    for _,b in ipairs(api.buildings()) do have[b.type]=true end
    local tanks=0
    for _,u in ipairs(api.units()) do if u.type=='MTNK' then
        tanks=tanks+1
        if api.frame()-(parked[u.id] or 0)>96 then
            local x,y=68+(tanks%2),87-(tanks%2)
            local best,d=nil,(u.x-x)^2+(u.y-y)^2
            for _,a in ipairs(api.actions('move')) do if a.unit==u.id then
                local n=(a.x-x)^2+(a.y-y)^2
                if n<d then best,d=a,n end
            end end
            if best then parked[u.id]=api.frame();return best.id end
        end
    end end
    for _,p in ipairs(api.production()) do q[p.type]=true end
    for _,a in ipairs(api.actions('deploy')) do if a.type=='AMCV' then return a.id end end
    for _,a in ipairs(api.actions('place')) do return a.id end
    for _,t in ipairs({'GAPOWR','GAPILE','GAREFN','GAWEAP','MTNK'}) do
        if not have[t] and not q[t] and (t~='MTNK' or tanks<3) then
            for _,a in ipairs(api.actions('produce')) do if a.type==t then return a.id end end
        end
    end
end
