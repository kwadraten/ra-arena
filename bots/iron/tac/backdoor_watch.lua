-- backdoor_watch: evidence-only counter to visible backdoor play.
-- A visible transport closing on a key building is intercepted on sight:
-- anti-air-capable defenders shoot it while it is inbound, and one cheap
-- picket prepositions at the threatened building's entrance so dropped
-- cargo lands inside a defense. Cargo is never guessed;
-- only this step's legal action offers are used. A visible
-- SEAL/engineer/spy beside a key building still triggers the emergency
-- intercept, but shooting the transport outranks shooting its cargo.
local U=require('lib.util')
local K=require('lib.knowledge')
local B={}
local SAB={SPY=true,GHOST=true,TANY=true,SEAL=true}
local KEY={production=true,refinery=true,radar=true,tech=true,power=true,conyard=true}

local function saboteur(e) return SAB[e.type] or K.engineers[e.type] end

local function preserveYard(mem, building, frame)
    return mem.contested and frame < 9000 and (K.bldgs[building.type] or {}).kind == 'conyard'
end

local function interceptRange(mem, info, threat)
    if mem.contested and K.engineers[threat.type] and (info.role=='flanker' or info.infantry) then
        return 13
    end
    return (info.range or 4) + 2
end

local function assets(s,fam)
    local a={}
    for _,b in ipairs(s.buildings or {}) do
        local i=K.bldgs[b.type]
        if K.siteValue[b.type] or i and (b.type==fam.yard or KEY[i.kind]) then a[#a+1]=b end
    end
    return a
end

local function nearest(x,y,list)
    local best,bd
    for _,b in ipairs(list) do
        local d=U.dist(x,y,b.x,b.y)
        if not bd or d<bd then best,bd=b,d end
    end
    return best,bd
end

local function offer(s,id,kind,target)
    for _,a in ipairs(s.orders[id] or {}) do
        if a.kind==kind and (not target or a.target==target) then return a end
    end
end

local function moveNear(s,u,p)
    local best,bd
    for _,a in ipairs(s.orders[u.id] or {}) do
        if a.kind=='move' then
            local d=U.dist(a.x,a.y,p.x,p.y)
            if not bd or d<bd then best,bd=a,d end
        end
    end
    if best and bd+2<U.between(u,p) then return best end
end

local function free(s,mem,u)
    local l,g=mem.lift,mem.gunner
    if s.engineers[u.id] or s.medics[u.id] or s.unloads[u.id] then return false end
    if l and (l.car==u.id or l.eng==u.id) then return false end
    if g and (g.car==u.id or g.man==u.id) then return false end
    return true
end

-- The expensive strategic pass can sleep on a crowded map. Doorstep
-- defense cannot: engineers cross a building entrance between those passes.
-- This bounded fast path uses fresh observations and fresh offers only.
function B.urgent(api,mem,frame)
    if not mem.faction or frame-(mem.lastBackdoorScan or -10000)<32 then return nil end
    mem.lastBackdoorScan=frame
    local buildings=api.buildings()
    local keys=assets({buildings=buildings},mem.faction)
    if #keys==0 then return nil end
    local threat,anchor,distance
    for _,e in ipairs(api.enemies()) do
        if saboteur(e) or K.transport[e.type] then
            local b,d=nearest(e.x,e.y,keys)
            if d<=14 and (not distance or d<distance) then threat,anchor,distance=e,b,d end
        end
    end
    if not threat then return nil end
    local orders,used={},{}
    local shots=0
    mem.urgentSent=mem.urgentSent or {}
    local limit=api.limits and api.limits().maxOrdersPerStep or 1
    for _,a in ipairs(api.actions('attack')) do
        if a.target==threat.id and not used[a.unit] then
            local u=api.unit(a.unit)
            local i=u and K.units[u.type]
            if i and i.vs and K.effect(i,threat)>0 and U.between(u,threat)<=interceptRange(mem,i,threat) then
                shots=shots+1
                if frame-(mem.urgentSent[a.unit] or -10000)>=96 and #orders<math.min(3,limit) then
                    orders[#orders+1]=a.id
                    used[a.unit]=true
                    mem.urgentSent[a.unit]=frame
                end
            end
        end
    end
    if shots==0 and K.engineers[threat.type] and distance<=2.5 and #buildings>1
        and not preserveYard(mem,anchor,frame) then
        for _,a in ipairs(api.actions('sell')) do
            if a.unit==anchor.id then return a.id end
        end
    end
    if #orders>0 then return orders end
end

function B.plan(s,mem,fam)
    local keys=assets(s,fam)
    if #keys==0 then return nil end
    local bids,used={},{}
    local home=mem.home or keys[1]
    local watch=mem.backdoorWatch or {}
    mem.backdoorWatch=watch

    -- Layer 1: interdict a closing transport. The anchored picket point is
    -- fixed at the building entrance on the approach bearing seen when the
    -- transport first entered the inner ring: chasing the aircraft is
    -- hopeless (it outruns everything), the cargo walk is not.
    local ingress,anchor,transport
    for _,e in ipairs(s.contacts) do
        if K.transport[e.type] then
            local a,d=nearest(e.x,e.y,keys)
            local w=watch[e.id]
            if not w then w={} watch[e.id]=w end
            w.frame,w.x,w.y,w.d=s.frame,e.x,e.y,d
            if not w.px and d<=24 then
                -- pin the entrance point once, on the bearing of the first
                -- inside-ring observation; it never chases the aircraft.
                local dx,dy=U.direction(e.x-a.x,e.y-a.y)
                w.px,w.py=a.x+dx*5,a.y+dy*5
                w.anchor=a
            end
            if d<=24 and w.px and (not transport or d<watch[transport.id].d) then
                ingress={x=w.px,y=w.py}
                anchor=w.anchor or a
                transport=e
            end
        end
    end
    for id,r in pairs(watch) do if s.frame-r.frame>600 then watch[id]=nil end end
    if transport then
        -- Shoot the transport with units whose weapon can reach it (the
        -- attack offer itself is the range proof). Attackers are chosen by
        -- anti-air effect first: an FV that can hurt it beats a tank that
        -- can only look at it. Two shooters at most; the rest hold posture.
        local shots={}
        for _,u in ipairs(s.units) do
            local i=K.units[u.type]
            if i and free(s,mem,u) and i.role~='miner' and i.role~='mcv' then
                local a=offer(s,u.id,'attack',transport.id)
                if a then
                    local v=K.effect(i,transport)*120-U.between(u,transport)
                    shots[#shots+1]={u=u,a=a,v=v}
                end
            end
        end
        table.sort(shots,function(x,y) return x.v>y.v end)
        for n=1,math.min(4,#shots) do
            if K.effect(K.units[shots[n].u.type],transport)>0 then
                bids[#bids+1]={action=shots[n].a,priority=154-n}
                used[shots[n].u.id]=true
            end
        end
        -- One cheap, fast picket walks to the entrance point and stays:
        -- prefer anti-air movers so the guard also shoots on the way in.
        if ingress then
            local cand
            for _,u in ipairs(s.units) do
                local i=K.units[u.type]
                if i and free(s,mem,u) and not used[u.id] and U.between(u,anchor)<=26
                    and (i.role=='aa' or i.speed=='fast' and (i.role=='flanker' or i.role=='brawler')) then
                    local v=(i.vs.air or 0)*30-U.between(u,ingress)
                    if not cand or v>cand.v then cand={u=u,v=v} end
                end
            end
            if cand then
                local a=moveNear(s,cand.u,ingress)
                if a then bids[#bids+1]={action=a,priority=80} used[cand.u.id]=true end
            end
        end
    end

    -- Layer 2: emergency intercept. The contact type must literally be a
    -- SEAL/engineer/spy (a disguised spy stays an ordinary contact); it must
    -- be near a key building. Use only this step's legal attack offers.
    local threats={}
    for _,e in ipairs(s.contacts) do
        if saboteur(e) then
            local b,d=nearest(e.x,e.y,keys)
            if d<=14 then threats[#threats+1]={e=e,d=d,b=b} end
        end
    end
    table.sort(threats,function(x,y) return x.d<y.d end)
    for _,t in ipairs(threats) do
        local shots,movers={},{}
        for _,u in ipairs(s.units) do
            local i=K.units[u.type] or {}
            if free(s,mem,u) and not used[u.id] and i.role~='miner' and i.role~='mcv' then
                local d=U.between(u,t.e)
                local a=offer(s,u.id,'attack',t.e.id)
                if a and d<=interceptRange(mem,i,t.e) and i.vs and K.effect(i,t.e)>0 then
                    local v=200-d+(i.role=='flanker' and 26 or i.infantry and 8 or 0)
                    shots[#shots+1]={u=u,a=a,v=v}
                elseif d<=14 and (i.role=='flanker' or i.infantry) then
                    local m=moveNear(s,u,t.e)
                    if m then movers[#movers+1]={u=u,a=m,d=d} end
                end
            end
        end
        -- Only a positively identified engineer at the door can force a
        -- sale. A transport sighting never proves its cargo. Do not sell
        -- when an in-range defender can intercept, or sell the last building.
        if K.engineers[t.e.type] and t.d<=2.5 and #shots==0 and #s.buildings>1
            and not preserveYard(mem,t.b,s.frame) then
            local a=offer(s,t.b.id,'sell')
            if a then bids[#bids+1]={action=a,priority=170} end
        end
        table.sort(shots,function(x,y) return x.v>y.v end)
        if #shots>0 then
            for n=1,math.min(2,#shots) do
                bids[#bids+1]={action=shots[n].a,priority=150+2-n}
                used[shots[n].u.id]=true
            end
        else
            -- No shot offered yet: close only the nearest pair, on foot.
            table.sort(movers,function(x,y) return x.d<y.d end)
            for n=1,math.min(2,#movers) do
                bids[#bids+1]={action=movers[n].a,priority=146-n}
                used[movers[n].u.id]=true
            end
        end
    end
    return bids
end
return B
