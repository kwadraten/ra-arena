-- One offensive contract per match. Strategy proposes (force/credits);
-- this layer owns target commitment, lifecycle, and production reservations.
local U=require('lib.util')
local K=require('lib.knowledge')
local M={}

function M.front(s,m)
    if not s.rivalOrder then return false end
    local x=m.mission
    local current=x and s.rivals[x.owner]
    if x and (not current or current.defeated or not current.anchor or s.frame>=x.deadline) then
        m.missionEvent=x.owner..':'..(current and current.defeated and 'completed' or 'expired')
        if current and not current.defeated then
            m.missionRetry=m.missionRetry or {}
            m.missionRetry[x.owner]=s.frame+960
        end
        m.mission,x=nil,nil
    end
    if not x then
        local best,score
        local origin=s.center or m.home or s.yard or s.rally
        for _,r in ipairs(s.rivalOrder) do
            if r.anchor and s.frame>=((m.missionRetry or {})[r.name] or 0) then
                local v=math.min(18,r.value*.11)+r.confidence*9-U.between(origin,r.anchor)*.55
                    -r.force*2.4-math.min(8,r.third)*1.5
                if m.contested then
                    -- Prefer nearby production we can take out quickly. A single
                    -- abandoned asset can wait while rivals still field armies.
                    v=math.min(3,r.production)*3+r.confidence*9-U.between(origin,r.anchor)*.7
                        -r.force*2.5-math.min(6,r.third)*.55
                    if r.mobile then v=v-14 end
                end
                if not score or v>score or v==score and r.cell<best.cell then best,score=r,v end
            end
        end
        if best then
            x={owner=best.name,phase='muster',started=s.frame,deadline=s.frame+5400}
            m.mission=x
        end
    end
    if x then
        local r=s.rivals[x.owner]
        s.campaign={x=r.anchor.x,y=r.anchor.y,owner=r.name,contacts=r.contacts,buildings=r.sites,mobile=r.mobile}
        m.campaign={x=r.anchor.x,y=r.anchor.y,owner=r.name,force=r.force,cell=r.cell,mobile=r.mobile}
    else
        m.campaign=nil
    end
    return true
end

function M.resolve(s,m,a,api)
    local x=m.mission
    if not x or not s.campaign or not s.campaign.owner then return end
    local r=s.currentRival or s.rivals[x.owner]
    local previous=x.phase
    local readyForce=math.max(0,a.own.army-a.guard-a.post)
    local pressure=(s.homeThreat.military or 0)>=2
    local cleanup=m.contested and s.frame>=12000 and (r.mobile or r.production==0)
        and readyForce>=math.max(1.1,r.force*1.45+.5)
    local favorable=m.contested and readyForce>=math.max(2.8, (r.force or 0)*1.35+1.5)
        and (r.mobile or U.between(s.campaign,m.home or s.yard)<34)
    favorable=favorable or cleanup
    if m.contested and favorable and s.homeThreat.rawCount<3 then pressure=false end
    if x.phase=='engage' and (pressure or readyForce<x.peak*.55 or readyForce<r.force*.65) then
        x.phase='withdraw'
        x.deadline=s.frame+400
    elseif x.phase=='engage' then
        x.peak=math.max(x.peak,readyForce)
        -- Ageing out a sighting is not progress. Require a site to be
        -- contradicted by a new observation (or removed on capture).
        if x.site~=r.cell and not m.enemyBldgs[x.site] and r.visible then
            x.site=r.cell
            x.deadline=s.frame+3600
            U.log(api,'mission','site-cleared','owner',x.owner,'elapsed',s.frame-x.started)
        end
    elseif x.phase=='muster' and (a.attack or favorable) and r.visible and not pressure and readyForce>=r.force*.8 then
        x.phase,x.peak,x.site,x.deadline='engage',readyForce,r.cell,s.frame+3600
        U.log(api,'mission','delivery',s.frame-x.started,'force',math.floor(readyForce))
    end
    a.attack=x.phase=='engage'
    a.mission=x.phase
    if previous~=x.phase or m.missionEvent or not x.logged then
        U.log(api,'mission',x.phase,'owner',x.owner,'elapsed',s.frame-x.started,
            'exit',m.missionEvent or '-', 'budget', math.floor(a.budget))
        m.missionEvent,x.logged=nil,true
    end
end

-- Select lane owners before global command arbitration. A funded first step
-- or protected head must not lose to an unrelated discretionary purchase.
-- Repairs/placement and true emergency bids may still preempt the contract.
function M.reserve(s,plan,bids)
    local a=plan.agenda
    if not a or not a.mission or not a.ready then return end
    local wanted={}
    for _,bid in ipairs(bids) do
        local o=bid.action
        if o.kind=='produce' and a.fund[o.type] then wanted[o.category]=o.type end
    end
    local left=math.max(0,a.free or 0)
    for _,bid in ipairs(bids) do
        local o=bid.action
        if o.kind=='produce' and bid.priority<130 and not a.fund[o.type] then
            local price=(K.units[o.type] or K.bldgs[o.type] or {}).cost or 800
            -- The existing macro already prices queue debt and selects one
            -- purchase per lane. Only reserve cash within its legal proposals.
            if wanted[o.category] or price>left then bid.blocked=true
            else left=left-price end
        elseif (o.kind=='hold' or o.kind=='cancel') and a.protect[o.type] then bid.blocked=true end
    end
end

-- Fast path for an already assigned assault: don't wait for a full strategic
-- survey to pull a critically damaged unit out. Use only a current legal move.
function M.rescue(api,m,now)
    local x,ids=m.mission,m.missionUnits
    if not x or x.phase~='engage' or not ids or #ids==0 or not m.home
        or now<(m.missionRescueAt or 0) then return end
    m.missionRescueAt=now+24
    local offset=(m.missionSlice or 0)%#ids
    local limit=math.min(6,#ids)
    m.missionSlice=offset+limit
    local retreating={}
    for i=1,limit do
        local id=ids[1+(offset+i-1)%#ids]
        local h,u=m.units[id],api.unit(id)
        if h and u and u.health and u.health<=35 and u.health<h.hp
            and now>=(h.rescuedUntil or 0) and U.between(u,m.home)>10 then
            retreating[id]=U.between(u,m.home)
        end
    end
    if not next(retreating) then return end
    local best, gain
    for _, a in ipairs(api.actions('move')) do
        local start=retreating[a.unit]
        if start then
            local progress=start-U.between(a,m.home)
            if progress>1 and (not gain or progress>gain) then best,gain=a,progress end
        end
    end
    if best then
        local h=m.units[best.unit]
        h.rescuedUntil,h.sent,h.target,h.dst=now+160,now,nil,{x=best.x,y=best.y}
        return best.id
    end
end

return M
