-- Base traffic uses retail foundations, never map coordinates. Observations
-- contain foundation origins for owned buildings and legal placement offers.
local K=require('lib.knowledge')
local U=require('lib.util')
local P={}
local sizes={
    GACNST={4,4},NACNST={4,4},YACNST={4,4},
    GAWEAP={5,3},NAWEAP={5,3},YAWEAP={5,3},
    GAREFN={4,3},NAREFN={4,3},YAREFN={2,2},
    GAPILE={3,2},NAHAND={2,2},YABRCK={2,3},
    GAPOWR={2,2},NAPOWR={3,2},YAPOWR={2,2},NANRCT={4,4},
    GAAIRC={3,2},AMRADR={3,2},NARADR={2,2},NAPSIS={2,2},
    GATECH={3,2},NATECH={3,3},YATECH={3,2},
    GADEPT={3,3},NADEPT={4,3},YADEPT={3,3},YAGRND={3,3},
    GAOREP={3,3},NAINDP={3,3},CAOILD={2,2},
    CAAIRP={3,3},GTGCAN={2,2},NABNKR={2,2},NATBNK={2,2},
    GAYARD={4,4},NAYARD={4,4},YAYARD={4,4},
}
local exits={GAWEAP=true,NAWEAP=true,YAWEAP=true,GAREFN=true,NAREFN=true,YAREFN=true}
local function rect(b)
    local size=sizes[b.type]
    local kind=(K.bldgs[b.type] or {}).kind
    local w,h=1,1
    if size then w,h=size[1],size[2]
    elseif kind and kind~='defense' then w,h=2,2 end
    return {x=b.x,y=b.y,r=b.x+w-1,b=b.y+h-1,kind=kind,exit=exits[b.type]}
end
local function overlap(a,b)
    return a.x<=b.r and a.r>=b.x and a.y<=b.b and a.b>=b.y
end
local function apron(r)
    -- Both positive axes include the vehicle bib and refinery queue cell.
    return {x=r.r+1,y=r.y,r=r.r+3,b=r.b+3},
           {x=r.x,y=r.b+1,r=r.r,b=r.b+3}
end
local function put(grid,x,y,v)
    local row=grid[x]
    if not row then row={};grid[x]=row end
    row[y]=v
end
local function get(grid,x,y)
    return grid[x] and grid[x][y]
end
function P.penalty(s,a)
    local layout=s.placementLayout
    if not layout then
        layout={buildings={},reserved={},doors={}}
        s.placementLayout=layout
        local function add(b,reserve)
            local r=rect(b)
            layout.buildings[#layout.buildings+1]=r
            if reserve and r.exit then
                local p,q=apron(r)
                layout.reserved[#layout.reserved+1]=p
                layout.reserved[#layout.reserved+1]=q
                for _,area in ipairs({p,q}) do
                    for x=area.x,area.r do for y=area.y,area.b do put(layout.doors,x,y,true) end end
                end
            end
        end
        for _,b in ipairs(s.buildings) do add(b,true) end
        for _,b in pairs(s.neutral or {}) do add(b,false) end
    end
    -- Most defense foundations are one cell; this is also the dense 128
    -- offer case. A shared door mask avoids repeating rectangle work.
    if (K.bldgs[a.type] or {}).kind=='defense' and not sizes[a.type] then
        return get(layout.doors,a.x,a.y) and 1200 or 0
    end
    local r,penalty=rect(a),0
    -- Even defenses must leave vehicle doors and miner docks unobstructed.
    for _,p in ipairs(layout.reserved) do
        if overlap(r,p) then penalty=penalty+1200 end
    end
    if r.kind~='defense' and r.kind~='dock' then
        -- Spacious ground in an enemy firing lane is not a safe production
        -- district. Bucket observed weapons once; query only nearby cells.
        if not layout.threats then
            layout.threats={}
            layout.threatRadius=0
            for _,e in ipairs(s.contacts) do
                local i=K.units[e.type] or K.bldgs[e.type]
                local damage=i and i.vs and i.vs.bld or 0
                if damage>0 then
                    local x,y=math.floor(e.x/8),math.floor(e.y/8)
                    local row=layout.threats[x]
                    if not row then row={};layout.threats[x]=row end
                    local cell=row[y]
                    if not cell then cell={};row[y]=cell end
                    cell[#cell+1]={x=e.x,y=e.y,range=(i.range or 5)+5,weight=damage*20}
                    layout.threatRadius=math.max(layout.threatRadius,(i.range or 5)+5)
                end
            end
        end
        local cx,cy=(r.x+r.r)/2,(r.y+r.b)/2
        local tx,ty=math.floor(cx/8),math.floor(cy/8)
        local reach=math.ceil(layout.threatRadius/8)
        for x=tx-reach,tx+reach do
            local row=layout.threats[x]
            if row then for y=ty-reach,ty+reach do
                local cell=row[y]
                if cell then for _,e in ipairs(cell) do
                    penalty=penalty+math.max(0,e.range-U.dist(cx,cy,e.x,e.y))*e.weight
                end end
            end end
        end
        for _,b in ipairs(layout.buildings) do
            if b.kind~='defense' and b.kind~='dock' then
                local gap=math.max(b.x-r.r-1,r.x-b.r-1,b.y-r.b-1,r.y-b.b-1)
                if gap<1 then penalty=penalty+180
                elseif gap<2 then penalty=penalty+18 end
            end
        end
    end
    if r.exit then
        if not layout.terrain then
            layout.terrain={}
            local minx,miny,maxx,maxy=r.x-1,r.y-1,r.r+3,r.b+3
            for _,c in ipairs(s.opening) do
                if c.kind=='place' and exits[c.type] then
                    local d=rect(c)
                    minx,miny=math.min(minx,d.x-1),math.min(miny,d.y-1)
                    maxx,maxy=math.max(maxx,d.r+3),math.max(maxy,d.b+3)
                end
            end
            for _,p in ipairs(s.terrainRaw or s.terrain or {}) do
                if p.x>=minx and p.x<=maxx and p.y>=miny and p.y<=maxy then
                    local blocked=p.kind==2 or p.kind==3 or p.kind==4 or p.kind==6 or p.object
                    put(layout.terrain,p.x,p.y,blocked and 1 or 0)
                end
            end
            local function occupy(r)
                if r.x>maxx or r.r<minx or r.y>maxy or r.b<miny then return end
                for x=r.x,r.r do for y=r.y,r.b do put(layout.terrain,x,y,1) end end
            end
            for _,b in ipairs(layout.buildings) do occupy(b) end
            for _,b in ipairs(s.contacts) do if b.category=='building' then occupy(rect(b)) end end
        end
        local function obstruction(area)
            local cost=0
            -- Missing cells include fog, sampling holes and map edges. Do
            -- not claim they are impassable; prefer witnessed open land.
            for x=area.x,area.r do
                local row=layout.terrain[x]
                if row then
                    for y=area.y,area.b do cost=cost+(row[y] or .01) end
                else cost=cost+(area.b-area.y+1)*.01 end
            end
            return cost
        end
        local p,q=apron(r)
        penalty=penalty+100*(obstruction(p)+obstruction(q))
        -- Check the remaining perimeter too: an open door in a terrain or
        -- building pocket still leaves units unable to reach the battlefield.
        penalty=penalty+12*(obstruction({x=r.x-1,r=r.r,y=r.y-1,b=r.y-1})
            +obstruction({x=r.x-1,r=r.x-1,y=r.y,b=r.b}))
    end
    return penalty
end
return P
