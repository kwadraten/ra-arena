local sent, firedAt, mutationTarget = {}, -100
local buildings = {'GAPOWR','GAPILE','GADEPT','AMRADR','NAMISL'}
local schedule = {'IronCurtainSpecial','ForceShieldSpecial','PsychicRevealSpecial','SpyPlaneSpecial',
  'ParaDropSpecial','AmericanParaDropSpecial','GeneticConverterSpecial','PsychicDominatorSpecial',
  'LightningStormSpecial','NukeSpecial'}

return function(api)
  local tick = api.tick()
  local own, q, y, enemy = {}, {}, nil, nil
  for _, b in ipairs(api.buildings()) do own[b.type]=b; if b.type=='GACNST' then y=b end end
  for _, p in ipairs(api.production()) do q[p.type]=true end
  for _, e in ipairs(api.enemies()) do if e.type=='GACNST' then enemy=e end end
  local function offer(kind, type)
    for _, a in ipairs(api.actions(kind)) do if a.type==type then return a.id end end
  end
  if not y then return offer('deploy','AMCV') end
  if tick>=125 then
    local sales={}; for _,a in ipairs(api.actions('sell')) do sales[#sales+1]=a.id end; return sales
  end
  for _,type in ipairs(buildings) do
    if not own[type] then
      local place=offer('place',type); if place then return place end
      if q[type] then break end
      local build=offer('produce',type); if build then return build end
    end
  end
  if tick-firedAt<5 then return end
  for _,id in ipairs(schedule) do
    if not sent[id] then
      for _,sw in ipairs(api.superweapons()) do
        if sw.type==id and (id~='ForceShieldSpecial' or own.GAPILE) then
          if id=='GeneticConverterSpecial' and not mutationTarget then
            for _,u in ipairs(api.units()) do if u.type=='E1' then mutationTarget=u; break end end
            if not mutationTarget then
              if not q.E1 then return offer('produce','E1') end
              return
            end
          end
          local pos = id=='ForceShieldSpecial' and own.GAPILE or
            id=='IronCurtainSpecial' and y or
            id=='NukeSpecial' and own.NAMISL and enemy or
            (id=='PsychicDominatorSpecial' and enemy or (id=='LightningStormSpecial' and enemy)) or
            id=='GeneticConverterSpecial' and (api.unit(mutationTarget.id) or mutationTarget) or
            id=='PsychicRevealSpecial' and {x=84,y=104} or
            id=='AmericanParaDropSpecial' and {x=85,y=107} or {x=84,y=104}
          if id=='NukeSpecial' and not enemy then return end
          local request=api.order('superweapon',id,sw.target=='cell' and pos or nil)
          if request then
            sent[id]=true; firedAt=tick; api.log('fire',id,sw.target,pos.x,pos.y); return request
          end
        end
      end
    end
  end
end
