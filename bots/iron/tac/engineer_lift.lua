-- Transport is a route choice, not a different target class. Only use
-- observed threats, current command candidates and our own board history.
local U=require('lib.util')
local K=require('lib.knowledge')
local L={}
local function offer(s,id,kind,target)
    if kind=='unload' then return s.unloads[id] end
    if kind=='capture' or kind=='board' or kind=='repair_vehicle' then
        local row=(kind=='capture' and s.captures or kind=='board' and s.boards or s.repairs)[id]
        if row then
            if target then return row[target] end
            local _,a=next(row); return a
        end
        return
    end
    for _,a in ipairs(s.orders[id] or {}) do
        if a.kind==kind and (not target or a.target==target) then return a end
    end
end
local function drive(s,u,p,urgent)
    local h=s.mem.units[u.id]
    if not urgent and (s.frame-h.sent<60 or (h.dst and U.between(u,h.dst)>1 and s.frame-h.moved<42 and s.frame-h.sent<100)) then return end
    -- A move that does not close on the destination is not a route order at
    -- all: sparse move sampling can offer only forward candidates, and
    -- picking the least-bad one streams the engineer TOWARD the threat while
    -- believing it is retreating (yr-dune 97067872: the same suicidal steps
    -- re-issued for thousands of frames).
    local best,score
    for _,a in ipairs(s.orders[u.id] or {}) do
        if a.kind=='move' then
            local gain=U.between(u,p)-U.between(a,p)
            if gain>0.5 or urgent and gain>-0.5 then
                local n=-U.between(a,p)
                if urgent then n=gain end
                local visit=h.visits[U.cell(a.x,a.y)]
                if visit and s.frame-visit<180 then n=n-3 end
                if not score or n>score then best,score=a,n end
            end
        end
    end
    return best
end

-- Distance from each defender to the segment, including both ends. A dog,
-- pillbox or rifle covering the last few cells matters more than the label
-- on the building. Armor may cross small-arms fire with the passenger inside.
local function exposed(s,a,b,armored)
    local dx,dy=b.x-a.x,b.y-a.y
    local den=math.max(1,dx*dx+dy*dy)
    for _,t in ipairs(s.guards) do
        if (not armored and t.antiInf) or (armored=='air' and (t.antiAir or 0)>0) or (armored==true and t.antiArmor) then
            local f=math.max(0,math.min(1,((t.x-a.x)*dx+(t.y-a.y)*dy)/den))
            if U.dist2(a.x+dx*f,a.y+dy*f,t.x,t.y)<t.r2 then return true end
        end
    end
    return false
end
local function finish(s,delay)
    s.mem.lift=nil
    s.mem.liftAfter=s.frame+delay
end
local function value(e)
    local b=K.bldgs[e.type]
    return K.siteValue[e.type] or (b and K.captureValue[b.kind]) or (e.canCapture and 18)
end
local function targetFor(s,from,eng,walking)
    local best,score
    local candidates={}
    local ban=s.mem.siteBan
    for _,e in pairs(s.liftTargets) do
        -- Withdrawal memory (squad layer): a site whose local enemy force
        -- overwhelms any modest response is banned ground. The simulator
        -- keeps offering the capture regardless — without this gate the
        -- engineer re-acquires the trap target every tick and streams in.
        -- The site retry clock must gate here too: an aborted mission that
        -- still offers capture candidates re-formed every step otherwise,
        -- which is exactly the streaming the retry exists to prevent.
        local bk=e.site or U.cell(e.x,e.y)
        local claim=e.site and s.siteClaims[e.site]
        local owner=s.mem.siteOwner and s.mem.siteOwner[bk]
        local site=s.mem.sites and s.mem.sites[bk]
        local cooldown=site and s.frame<(site.retry or 0)
        local h=eng and s.mem.units[eng]
        local cellKey=U.cell(e.x,e.y)
        local skipped=h and h.skipTarget and h.skipTarget[cellKey] and s.frame<h.skipTarget[cellKey]
        if not (ban and ban[bk] and s.frame<ban[bk]) and not cooldown and not skipped and (not claim or claim==eng) and (not owner or owner==eng) and (not walking or walking=='plan' or e.report or e.id and offer(s,eng,'capture',e.id) or h and h.site and h.site==e.site) then
            local d=U.between(from,e)
            local n=value(e)-0.7*d
            if s.mem.contested and s.frame<4200 and site and site.owner=='neutral' and e.type=='CAOILD' then
                n=n+24-d*.55
            end
            -- Secure nearby safe income before a speculative raid.
            if s.incomeSite and cellKey==s.incomeSite then n=n+100 end
            if e.id and s.enemy[e.id] and (e.type=='CAOILD' or e.type=='CAAIRP') then n=n+14 end
            -- Early denial is worth more while the opponent still has just
            -- one production line. It does not override an unsafe approach.
            if e.production and s.frame<3600 and d<38 then n=n+22 end
            if h and h.site and h.site==e.site then n=n+7 end
            if h and h.target and h.captureSite==U.cell(e.x,e.y) then n=n+9+(d<13 and 18 or 0) end
            if walking and d<15 then n=n+1.4*(15-d) end
            if s.captureClaims and s.captureClaims[e.id] and s.captureClaims[e.id]~=eng then n=n-25 end
            candidates[#candidates+1]={e=e,score=n}
        end
    end
    table.sort(candidates,function(a,b)
        if a.score~=b.score then return a.score>b.score end
        return U.cell(a.e.x,a.e.y)<U.cell(b.e.x,b.e.y)
    end)
    -- Bound route checks independently of full-map contact count.
    for i=1,math.min(s.frame<3600 and 20 or 8,#candidates) do
        local e=candidates[i].e
        if not exposed(s,walking and from or e,e,false) then return e end
    end
end

function L.prepare(s,mem,fam)
    s.guards,s.liftTargets={},{}
    local function observe(e,canCapture)
        local site=s.siteAlias[e.id]
        if (value(e) or canCapture) and (e.category=='building' or site or canCapture) then
            local bi=K.bldgs[e.type]
            s.liftTargets[U.cell(e.x,e.y)]={id=e.id,type=e.type,x=e.x,y=e.y,site=site and site.key,canCapture=canCapture,production=bi and (bi.kind=='conyard' or bi.kind=='production')}
        end
    end
    for _,e in ipairs(s.contacts) do
        observe(e)
        local b,ui=K.bldgs[e.type],K.units[e.type]
        local range,anti
        if b and b.kind=='defense' then
            range,anti=b.range or 6,(b.vs and b.vs.arm or 0)>=2
        elseif ui and ((ui.vs.inf or 0)>0 or (ui.vs.arm or 0)>0 or (ui.vs.air or 0)>0) then
            range,anti=math.max(2,ui.range or 4),(ui.vs.arm or 0)>=2
        elseif ui and ui.crusher then
            range,anti=0.5,false
        elseif not ui and not b and (e.category=='vehicle' or e.category=='infantry') then
            range,anti=4,e.category=='vehicle'
        end
        local vs=(ui or b or {}).vs
        if range then s.guards[#s.guards+1]={x=e.x,y=e.y,r2=(range+1)^2,antiInf=not vs or (vs.inf or 0)>0 or anti or range==0.5,antiArmor=anti,antiAir=vs and vs.air} end
    end
    for _,p in pairs(mem.sites) do if p.owner=='neutral' and p.alias then observe({id=p.alias,type=p.type,x=p.x,y=p.y}) end end
    -- A scout often only sees a production site for a handful of frames.
    -- Keep a waypoint, never an expired action/alias; visit to reacquire.
    for k,p in pairs(mem.enemyBldgs) do
        local bi=K.bldgs[p.type]
        if not s.liftTargets[k] and bi and (bi.kind=='conyard' or bi.kind=='production') and s.frame-p.frame<920 then
            s.liftTargets[k]={type=p.type,x=p.x,y=p.y,production=true,report=true}
        end
    end
    for _,row in pairs(s.captures) do
        for id in pairs(row) do local obj=s.enemy[id] or s.neutral[id]; if obj then observe(obj,true) end end
    end
    local typ,cost
    for t,cap in pairs(K.transport) do
        if cap.buy and s.offered[t] and (not cost or cap.buy<cost) then typ,cost=t,cap.buy end
    end
    for _,p in ipairs(s.production) do
        if K.transport[p.type] and p.state=='building' then s.liftETA=(100-(p.progress or 0))*4; break end
    end
    local home=mem.home or s.yard or s.mcv
    if not home then return end
    do
        local nearest
        for k,e in pairs(s.liftTargets) do
            local site=mem.sites[k]
            local d=U.between(home,e)
            local enemyDistance=math.huge
            if e.type=='CAOILD' and site and site.owner~='own' and d<=18 then
                for _,b in ipairs(s.contacts) do
                    local bi=K.bldgs[b.type]
                    if bi and (bi.kind=='conyard' or bi.kind=='production') then
                        enemyDistance=math.min(enemyDistance,U.between(e,b))
                    end
                end
            end
            if e.type=='CAOILD' and site and site.owner~='own' and d<=18
                and d<enemyDistance
                and s.frame>=(site.retry or 0)
                and not (mem.siteBan and mem.siteBan[k] and s.frame<mem.siteBan[k])
                and not exposed(s,home,e,false) and (not nearest or d<nearest) then
                s.incomeSite,nearest=k,d
            end
        end
    end
    -- Suppression can reopen a capture corridor long after the opening rush.
    -- Carry a position/target assessment only; the engineer will recheck its
    -- current legal capture offer and guards when it actually leaves barracks.
    local engineerCount=0
    for _ in pairs(s.engineers) do engineerCount=engineerCount+1 end
    if mem.multiFront and s.offered[fam.engineer] and engineerCount<2 then
        -- On a crowded battlefield each barracks repeats the same costly
        -- route/defender survey. Rotate bases so one decision stays bounded.
        local offset=(mem.captureBaseSlice or 0)%math.max(1,#s.buildings)
        for i=1,#s.buildings do
            local at=1+(offset+i-1)%#s.buildings
            local b=s.buildings[at]
            if b.type == fam.barracks then
                mem.captureBaseSlice=at
                local target = targetFor(s,b,nil,'plan')
                if target and U.between(b,target)<40 then
                    s.safeCapture,s.captureBase=target,b
                    break
                end
                if #s.contacts>100 then break end
            end
        end
    end
    if s.frame<3600 then
        local prizes,production=0,false
        for _,e in pairs(s.liftTargets) do
            if (e.production or e.site) and U.between(home,e)<38 and not exposed(s,home,e,false) then
                production=production or e.production
                prizes=prizes+1
                if production and prizes>=2 then s.secondClaim=true;break end
            end
        end
    end
    local j=mem.lift
    local car=j and s.own[j.car]
    if j and not car then finish(s,300); return end
    if not j then
        -- Trade pickup time for driving time; do not wait for a car on a
        -- safe, short walk. Reserve the last AA vehicle if air is overhead.
        if s.frame<(mem.liftAfter or 0) then return end
        local best,passenger,goal,gain
        local factory=typ and not next(s.carriers)
        -- Plan the vehicle before an idle passenger exists: otherwise the
        -- first engineer can already be deep across the map when it rolls out.
        local estimated=factory and targetFor(s,home,nil)
        if factory and estimated and U.between(home,estimated)>20 and s.cash.credits>=900 then s.wantLift=typ end
        for _,u in ipairs(s.units) do
            if s.engineers[u.id] then
                local e=targetFor(s,u,u.id)
                if e then
                    local d=U.between(u,e)
                    local danger=exposed(s,u,e,false)
                    if factory and d>12 and (danger or d>18) then s.wantLift=typ end
                    for id,cap in pairs(s.carriers) do
                        local v=s.own[id]
                        local keepAA=v and s.air>0 and ((K.units[v.type] or {}).role=='aa') and (s.count[v.type] or 0)<2
                        if v and not keepAA and not (mem.gunner and mem.gunner.car==id) and v.mode~='repair' and not s.unloads[id] and
                            (offer(s,u.id,'board',id) or cap.seats and U.between(u,v)<12) and not exposed(s,u,v,false) then
                            -- Time accounting, not cell accounting. The foot
                            -- trip costs d frames of walking; the lift costs
                            -- walking TO the car, waiting out the boarding
                            -- exchange, then cap.travel-scaled driving. Only
                            -- form the job when the transport genuinely
                            -- beats feet — an engineer already deep into a
                            -- safe walk must never be recalled into a car.
                            local walk=d
                            local liftTime=U.between(u,v)+cap.travel*U.between(v,e)+6
                            local benefit=walk-liftTime+(danger and 14 or 0)
                            if exposed(s,v,e,cap.flies and 'air' or true) then benefit=benefit-80 end
                            if benefit>0 and d>5 and (not gain or benefit>gain) then best,passenger,goal,gain=v,u,e,benefit end
                        end
                    end
                end
            end
        end
        if not best then
            -- A confirmed engineer IFV is reusable even after its original
            -- job ended. Prefer local repairs; only divert to an easy drop.
            for _,v in ipairs(s.units) do
                if v.mode=='repair' and s.carriers[v.id] and not offer(s,v.id,'repair_vehicle') then
                    local e=targetFor(s,v,nil)
                    if e and U.between(v,e)<24 and not exposed(s,v,e,true) then
                        mem.lift={car=v.id,phase='drive',goal=e,since=s.frame};break
                    end
                end
            end
            return
        end
        car=best
        j={phase='pickup',eng=passenger.id,car=car.id,goal=goal,since=s.frame}
        mem.lift=j
    end
    local eng=s.own[j.eng]
    local current=s.liftTargets[U.cell(j.goal.x,j.goal.y)]
    if current and current.type==j.goal.type then j.goal=current else current=nil end
    local secure=current and not exposed(s,current,current,false)
    if j.phase=='pickup' then
        if not eng and j.boarded and (offer(s,car.id,'unload') or car.mode=='repair') then
            j.phase,j.since='drive',s.frame
        elseif not eng or not secure or s.frame-j.since>520 then
            if eng and not secure then mem.units[eng.id].retreatUntil=s.frame+160 end
            finish(s,300); return
        end
    end
    if j.phase=='drive' then
        local cap=s.carriers[car.id] or K.unknownTransport
        if not secure or exposed(s,car,j.goal,cap.flies and 'air' or true) or (car.health or 100)<45 or s.frame-j.since>1200 then
            j.phase='return'
        end
    elseif j.phase=='drop' then
        if not eng then
            for _,u in ipairs(s.units) do
                if s.engineers[u.id] and not j.onFoot[u.id] and U.between(u,car)<=5 then eng,j.eng=u,u.id;break end
            end
        end
        if eng then j.phase,j.since='capture',s.frame
        elseif s.frame-j.since>150 then j.phase='return' end
    end
    if (j.phase=='drive' or j.phase=='return') and s.medics[car.id] then
        local patient,score
        for _,a in ipairs(s.orders[car.id] or {}) do
            local v=a.kind=='repair_vehicle' and s.own[a.target]
            if v and (v.health or 100)<80 and U.between(car,v)<14 and not exposed(s,car,v,true) then
                local n=K.patientScore(v,U.between(car,v))
                if not score or n>score then patient,score=v,n end
            end
        end
        if patient and (j.phase=='return' or U.between(car,j.goal)>8 and score>28) then
            j.patient=patient.id
        elseif j.patient and offer(s,car.id,'repair_vehicle',j.patient) and s.own[j.patient] and (s.own[j.patient].health or 100)<95 and
            U.between(car,s.own[j.patient])<15 and not exposed(s,car,s.own[j.patient],true) then
            -- Keep healing through small changes to the target's health.
        else j.patient=nil end
    end
    if j.phase=='capture' and (not eng or not secure or s.frame-j.since>220) then
        if eng and not secure then mem.units[eng.id].retreatUntil=s.frame+160 end
        finish(s,320)
    end
end

function L.intent(u,s)
    local j=s.mem.lift
    if not j or (j.car~=u.id and j.eng~=u.id) then return false end
    local a
    if u.id==j.eng then
        if j.phase=='pickup' and (not j.boarded or s.frame-j.boarded>140) then
            a=offer(s,u.id,'board',j.car)
            if not a and U.between(u,s.own[j.car])>3 then a=drive(s,u,s.own[j.car]) end
        elseif j.phase=='capture' and U.between(u,j.goal)<=7 then
            -- Once unloaded at the doorstep (<=7 cells), always commit to the
            -- capture instead of aborting and getting gunned down on foot.
            local eh=s.mem.units[u.id]
            if not j.captureSent or (s.frame-j.captureSent>140 and (not eh or s.frame-eh.moved>=96)) then
                a=offer(s,u.id,'capture',j.goal.id)
            end
        end
    elseif j.phase=='pickup' and not j.boarded and not offer(s,j.eng,'board',u.id) then
        -- Let the vehicle clear the factory apron before requesting a rendezvous.
        if s.frame-s.mem.units[u.id].born>150 then a=drive(s,u,s.own[j.eng]) end
    elseif j.patient and (j.phase=='drive' or j.phase=='return') then
        local h=s.mem.units[u.id]
        if h.target~=j.patient or s.frame-h.sent>100 then a=offer(s,u.id,'repair_vehicle',j.patient) end
    elseif j.phase=='drive' then
        if j.goal.id and U.between(u,j.goal)<=3.8 and not exposed(s,u,j.goal,false) then a=offer(s,u.id,'unload') end
        if not a then a=drive(s,u,j.goal) end
    elseif j.phase=='capture' then
        -- Pull the transport out on the exact same tick the unloaded engineer
        -- receives its capture order, instead of idling beside the target.
        if U.between(u,s.mem.home)>7 then a=drive(s,u,s.mem.home) end
    elseif j.phase=='return' then
        if U.between(u,s.mem.home)>7 then a=drive(s,u,s.mem.home)
        elseif u.mode=='repair' then finish(s,450) -- hand a loaded IFV back to repairAI
        else a=offer(s,u.id,'unload'); if not a then finish(s,450) end end
    end
    return true,a,148
end

-- Same walk/abort policy for a neutral oil well, a remembered airfield and
-- an enemy factory. Reserve known tech sites unless an exposed prize is
-- much closer. Avoid breaking a progressing capture across alias changes.
function L.walk(u,s,h)
    local p=s.mem.sites[h.site]
    local e=targetFor(s,u,u.id,true)
    local prior=h.target and h.captureSite and (s.mem.enemyBldgs[h.captureSite] or s.mem.sites[h.captureSite])
    -- Retain useful drops: a capture mission on a worthwhile building
    -- outlasts alias loss and fog — the sim keeps channeling it. 420 frames
    -- is far shorter than a full-health capture takes (retail capture is
    -- multi-hundred-frame); aborting at the expiry and driving home threw
    -- away completed work. Hold the mission for the real capture duration
    -- unless fire covers the engineer.
    if prior and s.frame-h.sent<1400 and not s.enemy[h.target] and not s.siteAlias[h.target] and prior.owner~='own' and not exposed(s,u,prior,false) then
        -- Loss of a contact alias doesn't cancel the simulator's capture
        -- mission. Don't countermand it with a retreat to base.
        if not e or not e.production or U.between(u,prior)<12 then return end
    end
    -- Doorstep commit rule: if the engineer already has a legal capture offer
    -- within 6.5 cells (e.g. right in front of an enemy Barracks when infantry
    -- spawns), ALWAYS finish the capture — turning around gets it chased and
    -- killed anyway, whereas committing can steal the building.
    local doorstepAct, doorstepDist, doorstepLocked
    for tid, act in pairs(s.captures[u.id] or {}) do
        local obj = s.enemy[tid] or s.neutral[tid] or s.siteAlias[tid]
        local site = s.siteAlias[tid]
        local claimedByOther = (s.captureClaims and s.captureClaims[tid] and s.captureClaims[tid] ~= u.id)
            or (site and s.siteClaims and s.siteClaims[site.key] and s.siteClaims[site.key] ~= u.id)
        local locked=obj and h.captureSite==U.cell(obj.x,obj.y)
        if obj and not claimedByOther and (not s.incomeSite or locked
            or U.cell(obj.x,obj.y)==s.incomeSite) then
            local d = U.between(u, obj)
            local locked=h.captureSite==U.cell(obj.x,obj.y)
            if d <= 6.5 and (not doorstepDist or locked or not doorstepLocked and d < doorstepDist) then
                doorstepAct, doorstepDist = act, d
                doorstepLocked=locked
            end
        end
    end
    if doorstepAct then
        if h.target == doorstepAct.target and (s.frame - h.sent < 220 or s.frame - h.moved < 120) then return end
        return doorstepAct, 147
    end
    if not e and p and p.owner~='own' then e=p end
    if e and not exposed(s,u,e,false) and (s.frame>=(h.retreatUntil or 0) or U.between(u,e)<4) then
        local alias=e.alias or e.id
        local a=alias and offer(s,u.id,'capture',alias)
        -- If a transport is already arriving, stage instead of walking
        -- into the approach just before the faster delivery option opens.
        local eta=s.liftETA
        if eta and U.between(u,e)>15 and eta<7*U.between(u,e) then return end
        if a then
            if h.target==alias and (s.frame-h.sent<320 or s.frame-h.moved<160) then return end
            return a,139
        end
        if not alias and s.frame-h.sent>=64 and (not h.dst or U.between(u,h.dst)<2.5 or s.frame-h.moved>=80) then
            return drive(s,u,e),90
        end
    end
    if (not e or exposed(s,u,e,false)) and s.repairCount==0 then
        for _,a in ipairs(s.orders[u.id] or {}) do
            local v=a.kind=='board' and s.own[a.target]
            local cap=v and s.carriers[v.id]
            if cap and cap.repairGunner and (s.air==0 or (s.count[v.type] or 0)>1) and not exposed(s,u,v,false) and not (s.mem.lift and s.mem.lift.car==v.id) then
                for _,t in ipairs(s.units) do
                    if t.category=='vehicle' and (t.health or 100)<75 and U.between(t,v)<14 then
                        if h.target~=v.id or s.frame-h.sent>150 then return a,130 end
                        return
                    end
                end
            end
        end
    end
    -- Cancel an outstanding unsafe capture with a move, and put that specific
    -- target on a per-engineer cooldown (600f for guarded enemy buildings,
    -- 220f for contested neutral sites) so the engineer switches targets
    -- instead of ping-ponging back and forth.
    if (e and exposed(s,u,e,false)) or exposed(s,u,u,false) or (h.target and not e) then
        local badKey = h.captureSite or (e and U.cell(e.x,e.y))
        if badKey then
            local isEnemyBldg = e and e.production or (s.mem.enemyBldgs and s.mem.enemyBldgs[badKey])
            h.skipTarget = h.skipTarget or {}
            h.skipTarget[badKey] = s.frame + (isEnemyBldg and 600 or 220)
        end
        h.retreatUntil=s.frame+140
    end
    if s.frame<(h.retreatUntil or 0) and (U.between(u,s.mem.home)>4 or h.target) then
        return drive(s,u,s.mem.home,h.target~=nil),146
    end
    if not e and not h.target and s.frame>=(h.retreatUntil or 0) and s.frame<4200 then
        -- Move behind the scouting screen rather than starting the entire
        -- walk only once a brief capture offer appears on the other side.
        local screen,score
        for _,v in ipairs(s.units) do
            local vh=s.mem.units[v.id]
            if vh and vh.scoutGoal then
                local d=U.between(v,s.mem.home)
                if d>7 and (not score or d>score) then screen,score=v,d end
            end
        end
        if screen and U.between(u,screen)>6 and not exposed(s,u,screen,false) then return drive(s,u,screen),78 end
    end
end

function L.record(s,a)
    local j=s.mem.lift
    if not j then return end
    if a.kind=='board' and a.unit==j.eng and a.target==j.car then j.boarded=s.frame end
    if a.kind=='unload' and a.unit==j.car then
        if j.phase=='return' then finish(s,450);return end
        j.phase,j.since,j.onFoot='drop',s.frame,{}
        for _,u in ipairs(s.units) do j.onFoot[u.id]=true end
    end
    if a.kind=='capture' and a.unit==j.eng then j.captureSent=s.frame end
end
return L
