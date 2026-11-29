local once, age = {}, {}
local types={'GAPOWR','GAPILE','GAWEAP','GADEPT','AMRADR','YAGRND','YAPOWR'}
local function distance(a,b) return math.max(math.abs(a.x-b.x),math.abs(a.y-b.y)) end
return function(api)
  local own,units,q,orders,used={}, {}, {}, {}, {}
  local tick=api.tick()
  for _,b in ipairs(api.buildings()) do own[b.type]=b end
  for _,u in ipairs(api.units()) do units[u.type]=u end
  for _,p in ipairs(api.production()) do q[p.type]=true end
  local function request(kind,u,arg)
    if not u or used[u.id] then return end
    local r=api.order(kind,u.id,arg)
    if r then orders[#orders+1]=r; used[u.id]=true; return true end
  end
  local function offer(kind, test, score)
    local picked,best
    for _,a in ipairs(api.actions(kind)) do
      if not used[a.unit] and test(a) then
        local n=score and score(a) or 0
        if not picked or n<best then picked,best=a,n end
      end
    end
    if picked then
      orders[#orders+1]=picked.id
      if picked.unit then used[picked.unit]=true end
      return true
    end
  end
  if not own.GACNST then offer('deploy',function(a) return a.type=='AMCV' end); return orders end
  if tick>=145 then for _,a in ipairs(api.actions('sell')) do orders[#orders+1]=a.id end; return orders end
  for _,name in ipairs(types) do
    if not own[name] then
      if offer('place',function(a) return a.type==name end,function(a) return distance(a,{x=80,y=101}) end) then break end
      if q[name] or offer('produce',function(a) return a.type==name end) then break end
    end
  end
  for _,lane in ipairs({{'MTNK','SCHP','CAOS'},{'IVAN','E1','ENGINEER'},{'ORCA'}}) do
    for _,name in ipairs(lane) do
      if not units[name] and not q[name] and not once['build'..name] then
        if offer('produce',function(a) return a.type==name end) then once['build'..name]=true; break end
      end
    end
  end
  local tank,ivan,inf,plane=units.MTNK,units.IVAN,units.E1,units.ORCA
  local depot,grind,reactor=own.GADEPT,own.YAGRND,own.YAPOWR
  if depot and tank and tank.health<100 and tick%6==0 then request('enter',tank,depot.id) end
  if depot and tank and tank.health==100 and not once.damage and tick>32 and inf then
    if distance(inf,tank)>4 then request('move',inf,{x=tank.x-1,y=tank.y})
    else once.damage=offer('force_attack',function(a) return a.unit==inf.id and a.target==tank.id end) end
  elseif tank and tank.health<100 and inf and not once.stopDamage then once.stopDamage=request('stop',inf) end
  if ivan and not once.bomb then
    local victim=units.ENGINEER
    if victim and distance(ivan,victim)>3 then request('move',ivan,{x=victim.x-1,y=victim.y})
    elseif victim then once.bomb=offer('force_attack',function(a) return a.unit==ivan.id and a.target==victim.id end) end
  end
  if not once.detonate then once.detonate=offer('detonate',function() return true end) end
  if reactor and inf and tick%5==0 then
    if distance(reactor,inf)>3 then request('move',inf,{x=reactor.x-1,y=reactor.y})
    else request('enter',inf,reactor.id) end
  end
  if grind and ivan and once.detonate and tick>55 and tick%5==1 and not once.recycle then once.recycle=request('recycle',ivan,grind.id) end
  if grind and tank and tick>62 and tick%5==0 and not once.tankRecycle then once.tankRecycle=request('recycle',tank,grind.id) end
  if units.SCHP and tick>45 and tick%6==0 then
    offer('deploy',function(a) return a.unit==units.SCHP.id end)
  end
  if units.CAOS and tick%6==0 and tick>42 then offer('deploy',function(a) return a.unit==units.CAOS.id end) end
  if plane and own.AMRADR then
    if not age.attack then
      local yard
      for _,e in ipairs(api.enemies()) do if e.type=='GACNST' or e.type=='AMCV' then yard=e end end
      if not yard and tank then
        if not once.planeTarget then
          once.planeTarget=offer('force_attack',function(a) return a.unit==plane.id and a.target==tank.id end)
          if once.planeTarget then age.attack=tick end
        end
      end
      if yard and offer('attack',function(a) return a.unit==plane.id and a.target==yard.id end) then age.attack=tick end
    elseif tick>=age.attack+3 and tick<age.attack+18 and tick%2==0 then request('enter',plane,own.AMRADR.id) end
  end
  return orders
end
