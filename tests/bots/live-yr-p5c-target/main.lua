return function(api)
  local tick = api.tick()
  if tick < 18 then
    local mcv
    for _, u in ipairs(api.units()) do if u.type == 'AMCV' then mcv = u end end
    if mcv and tick <= 2 then return api.order('move', mcv.id, { x = 80, y = 103 }) end
    for _, a in ipairs(api.actions('deploy')) do if a.type == 'AMCV' then return a.id end end
    if mcv and tick >= 3 and tick % 3 == 0 then
      local best, score
      for _, a in ipairs(api.actions('move')) do
        if a.unit == mcv.id then
          local s = (a.x - 80)^2 + (a.y - 103)^2
          if not best or s < score then best, score = a, s end
        end
      end
      if best then return best.id end
    end
  end
  if tick >= 18 and tick <= 35 then
    local power
    for _, b in ipairs(api.buildings()) do if b.type == 'GAPOWR' then power = b end end
    if not power then
      for _, a in ipairs(api.actions('place')) do if a.type == 'GAPOWR' then return a.id end end
      for _, q in ipairs(api.production()) do if q.type == 'GAPOWR' then return end end
      for _, a in ipairs(api.actions('produce')) do if a.type == 'GAPOWR' then return a.id end end
    end
  end
  if tick >= 130 then
    local sales = {}
    for _, a in ipairs(api.actions('sell')) do sales[#sales + 1] = a.id end
    return sales
  end
end
