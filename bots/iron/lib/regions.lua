-- Observed asset districts; no formation or movement orders.
local K=require('lib.knowledge')
local U=require('lib.util')
local R={}
function R.observe(s,m)
    local zones={}
    local function nearest(p)
        local best,dist=nil,math.huge
        for _,z in ipairs(zones) do
            local v=U.dist2(p.x,p.y,z.x,z.y)
            if v<dist then best,dist=z,v end
        end
        return best,dist
    end
    for _,b in ipairs(s.buildings) do
        local z,dist=nearest(b)
        if dist>144 and #zones<18 then z={x=b.x,y=b.y,assets=0,ore=0};zones[#zones+1]=z end
        local k=(K.bldgs[b.type] or {}).kind
        z.assets=z.assets+(k=='conyard' and 4 or k=='tech' and 3 or k=='refinery' and 2 or 1)
    end
    for _,p in ipairs(m.ore or {}) do local z,dist=nearest(p);if z and dist<=256 then z.ore=z.ore+1 end end
    s.regions=zones
end
return R
