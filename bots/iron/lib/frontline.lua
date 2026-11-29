-- lib.frontline: forward expansion decision making (frontline/oil doctrine).
--
-- Owns the foothold verdict: WHICH forward build radius to exploit, whether
-- to pay for cover there, and whether a forward barracks is worth its 500.
-- macro.lua consumes the verdict; squad.lua consumes plan.front for the
-- local pressure screen. One module, no orders — decisions only.
--
-- Scoring inputs, all observable:
--   income/resources  owned site value (CAOILD 42/CAAIRP 50) + ore memory
--   risk              mobile enemy power near the foothold + enemy PRODUCTION
--                     within 24 cells (the yr-dune CAOILD sat inside the
--                     enemy spawn radius and was razed in 4000 frames)
--   coverage          our defenses already standing in range
--   repeated fights   heat decaying over 2400 frames per foothold cell
--   treasury/debt     the strategy layer's committed-credit ledger
-- Alternative comparison is implicit: score<=0 means hold-at-home wins, and
-- the barracks branch needs a higher bar than the defense branch.
local U=require('lib.util')
local K=require('lib.knowledge')
local F={}

-- Power of enemy contacts within radius of a point. Miners and scouts of
-- opportunity excluded: they don't raze buildings.
function F.threatAt(s,x,y,r)
    local power,n=0,0
    for _,e in ipairs(s.contacts) do
        local ei=K.units[e.type]
        if e.category~='building' and not (ei and ei.role=='miner') then
            local d=U.dist(x,y,e.x,e.y)
            if d<=r then
                n=n+1
                local cl=K.targetClass(e)
                power=power+(cl=='inf' and .25 or ei and ei.role=='brawler' and ei.cost/550 or .8)*((e.health or 100)/100)
            end
        elseif e.category=='building' then
            local bi=K.bldgs[e.type]
            if bi and bi.kind=='defense' and U.dist(x,y,e.x,e.y)<=r then power,n=power+2,n+1 end
        end
    end
    return power,n
end

-- Enemy production buildings within radius of a point: a foothold inside
-- the opponent's spawn radius faces continuous pressure, not raids.
function F.enemyProductionAt(mem,x,y,r)
    local n=0
    for _,b in pairs(mem.enemyBldgs) do
        local bi=K.bldgs[b.type]
        if bi and (bi.kind=='production' or bi.kind=='conyard') and U.dist(x,y,b.x,b.y)<=r then n=n+1 end
    end
    return n
end

-- Repeated-fight memory: sightings near a foothold are heat, decaying over
-- 2400 frames. Called once per decision with the live contact list.
local function heat(s,mem,key,x,y)
    mem.frontHeat=mem.frontHeat or {}
    local h=mem.frontHeat[key] or {n=0,at=-10000}
    local _,n=F.threatAt(s,x,y,15)
    if n>0 then h.n,h.at=math.min(6,h.n+1),s.frame end
    local age=s.frame-h.at
    local v=age<2400 and h.n*(1-age/2400) or 0
    mem.frontHeat[key]=h
    return v
end

-- Enumerate legal footholds this step: owned valuable sites outside the
-- home perimeter, plus own forward buildings inside the enemy's shadow that
-- already grant a build radius. Returns the best-scoring foothold, all
-- candidates, and a heat-updated memory. score<=0 = hold at home instead.
function F.decide(s,mem,agenda)
    local home=mem.home
    if not home then return nil end
    local debt=agenda and agenda.debt or 0
    local income=agenda and agenda.rate or 1
    local margin=s.cash.credits+income*600-debt
    local best,all=nil,{}
    local function consider(x,y,kind,siteType,bid)
        local dHome=U.dist(x,y,home.x,home.y)
        if dHome<=14 then return end
        local key=U.cell(math.floor(x),math.floor(y))
        -- income/resources: site value dominates; ore memory within reach
        -- of the build radius is expansion upside.
        local value=(K.siteValue[siteType] or (kind=='forward' and 12 or 0))
        for _,o in ipairs(mem.ore or {}) do
            if U.dist(x,y,o.x,o.y)<=14 then value=value+math.min(14,o.n)*.5 end
        end
        local risk=F.threatAt(s,x,y,16)
        local eprod=F.enemyProductionAt(mem,x,y,24)
        local cover=0
        for _,b in ipairs(s.buildings) do
            local bi=K.bldgs[b.type]
            if bi and bi.kind=='defense' and U.dist(x,y,b.x,b.y)<=9 then
                cover=cover+(bi.powered and 2.2 or 1.2)
            end
        end
        local hot=heat(s,mem,key,x,y)
        -- Score: income over a 2400-frame hold vs the expected loss. Heat
        -- is deliberately NOT a score input: contested ground is not
        -- automatically worth more — heat-with-risk is a grinder, and the
        -- risk term already prices it. Heat instead gates the barracks
        -- (proof the local battle is survivable) and orders the defense
        -- priority in macro. An empty treasury can't fund a fight.
        local score=value*.5+cover*8-risk*10-eprod*18
        if margin<700 then score=score-18 end
        local cand={x=x,y=y,key=key,kind=kind,bid=bid,score=score,risk=risk,heat=hot,
            cover=cover,eprod=eprod,value=value,dHome=dHome,margin=margin}
        all[#all+1]=cand
        if not best or score>best.score then best=cand end
    end
    for key,p in pairs(mem.sites or {}) do
        if p.owner=='own' then consider(p.x,p.y,'site',p.type,nil) end
    end
    -- Own forward non-site buildings in the enemy shadow: they exist only
    -- because a capture earned the radius; the enemy position is the proof.
    if mem.enemy then
        for _,b in ipairs(s.buildings) do
            if not s.siteAlias[b.id] and U.dist(b.x,b.y,mem.enemy.x,mem.enemy.y)<17 then
                consider(b.x,b.y,'forward',b.type,b.id)
            end
        end
    end
    return best,all
end

return F
