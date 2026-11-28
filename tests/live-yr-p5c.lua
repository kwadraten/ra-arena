-- Produces real actors instead of preplacing multiplayer-owned units, which
-- the stock launcher drops on this map. The trace captures effects separately
-- from admission. Build/placement paths are the same as in an ordinary match.
local done, original = {}, {}
local function find(list, kind, predicate)
  for _, o in ipairs(list) do if o.type == kind and (not predicate or predicate(o)) then return o end end
end

return function(api)
  local tick = api.tick()
  local units, buildings, enemies = api.units(), api.buildings(), api.enemies()
  local orders, actors, lanes = {}, {}, {}
  local function issue(kind, actor, target)
    if not actor or actors[actor.id] then return end
    local request = api.order(kind, actor.id, target)
    if request then orders[#orders + 1] = request; actors[actor.id] = true; return true end
  end
  local function offer(kind, predicate, best)
    local selected, score
    for _, a in ipairs(api.actions(kind)) do
      if not actors[a.unit] and not lanes[a.category] and predicate(a) then
        local s = best and best(a) or 0
        if not selected or s < score then selected, score = a, s end
      end
    end
    if selected then
      orders[#orders + 1] = selected.id
      if selected.unit then actors[selected.unit] = true end
      if kind == 'produce' or kind == 'place' then lanes[selected.category] = true end
      return true
    end
  end
  local function mark(key, condition)
    if condition and not done[key] then done[key] = true; api.log('effect', key, api.frame()) end
  end
  local mcv, yard = find(units, 'AMCV'), find(buildings, 'GACNST')
  if mcv and not yard then
    if not offer('deploy', function(a) return a.unit == mcv.id end) and tick % 6 == 3 then
      local moves = api.actions('move')
      for i = #moves, 1, -1 do if moves[i].unit == mcv.id then orders[#orders + 1] = moves[i].id; break end end
    end
    return orders
  end
  if yard then original.yard = original.yard or yard end
  local first = find(buildings, 'GAWEAP')
  local second = find(buildings, 'GAWEAP', function(o) return first and o.id ~= first.id end)
  local function has(o, name)
    for _, k in ipairs(o.capabilities or {}) do if k == name then return true end end
  end
  local secondary = find(buildings, 'GAWEAP', function(o) return has(o, 'primary_factory') end)
  local depot, rad, bunker = find(buildings, 'GADEPT'), find(buildings, 'AMRADR'), find(buildings, 'NATBNK')
  local grinder = find(buildings, 'YAGRND')
  local tank, tanya, ivan, e1 = find(units, 'MTNK'), find(units, 'TANY'), find(units, 'IVAN'), find(units, 'E1')
  local neutral = find(api.neutral_buildings(), 'CACITY01')
  local enemy = find(enemies, 'GACNST')
  for _, o in ipairs(units) do original[o.id] = original[o.id] or o end
  if enemy then original.enemy = enemy end
  local enemyStillVisible = false
  if original.enemy then
    for _, c in ipairs(api.terrain()) do if c.x == original.enemy.x and c.y == original.enemy.y then enemyStillVisible = true end end
  end
  mark('enemy yard removed after C4', done.c4 and original.enemy and not enemy and enemyStillVisible)
  mark('infantry disappeared in garrison', done.garrison and not api.unit(done.garrison))
  mark('unit disappeared in grinder', done.recycle and not api.unit(done.recycle))
  mark('slave miner deployed', find(buildings, 'YAREFN'))
  mark('siege chopper deployed', find(units, 'SCHD'))
  if done.wall and not done['wall candidate removed'] and tick > done.wall + 2 then
    local walls = api.actions('sell_wall')
    mark('wall candidate removed', #walls == 0)
  end
  if tick >= 125 then
    for _, a in ipairs(api.actions('sell')) do orders[#orders + 1] = a.id end
    return orders
  end

  local queued = {}
  for _, q in ipairs(api.production()) do queued[q.type] = true end
  local priority = {'GAPOWR', 'GAPILE', 'GAWEAP', 'GADEPT', 'AMRADR', 'NATBNK', 'YAGRND', 'GAWALL'}
  for _, name in ipairs(priority) do
    if not find(buildings, name) or name == 'GAWEAP' and not second or name == 'GAWALL' and not done.wall then
      if name == 'GAWALL' and (#api.actions('sell_wall') > 0 or done.wall) then break end
      local function distance(a)
        local x, y = yard and yard.x - 3 or 79, yard and (yard.y + (first and -5 or 4)) or 106
        return (a.x - x)^2 + (a.y - y)^2
      end
      if offer('place', function(a) return a.type == name end, distance) then break end
      if queued[name] or offer('produce', function(a) return a.type == name end) then break end
    end
  end
  for _, name in ipairs({'E1', 'TANY', 'IVAN', 'ORCA'}) do
    if not find(units, name) and not queued[name] and not done['produce:' .. name] then
      if offer('produce', function(a) return a.type == name end) then done['produce:' .. name] = true end
    end
  end
  for _, name in ipairs({'MTNK', 'SMIN', 'SCHP', 'CDRON'}) do
    if not find(units, name) and not queued[name] and not done['produce:' .. name] then
      if name ~= 'MTNK' or done.primary then
        if offer('produce', function(a) return a.type == name end) then done['produce:' .. name] = true end
      end
    end
  end
  if second and secondary and not done.rally then
    done.rally = issue('set_rally', secondary, {x = 86, y = 107}) and tick
    if done.rally then done.rallyFactory = secondary.id end
  end
  if done.rally and tick > done.rally + 1 and not done.primary then done.primary = issue('primary_factory', api.unit(done.rallyFactory)) end
  if tank and done.primary then
    mark('tank reached rally', tank.x == 86 and tank.y == 107)
    if tick > 85 and bunker and not done.bunker then done.bunker = issue('enter', tank, bunker.id) end
    local bunkerUnload
    if done.bunker and bunker then
      for _, a in ipairs(api.actions('unload')) do if a.unit == bunker.id then bunkerUnload = a end end
    end
    if done.eject then mark('bunker unload candidate removed', not bunkerUnload)
    elseif bunkerUnload then done.eject = offer('unload', function(a) return a.unit == bunker.id end) end
  end
  local plane = find(units, 'ORCA')
  if plane and rad and enemy and not done.attackplane then
    done.attackplane = offer('attack', function(a) return a.unit == plane.id and a.target == enemy.id end) and tick
  end
  if done.attackplane and tick >= done.attackplane + 2 and tick <= done.attackplane + 18 and plane and rad then
    issue('enter', plane, rad.id)
  end
  if tank and tank.health < 100 and depot and not done.repair then done.repair = issue('enter', tank, depot.id) end
  mark('damaged tank returned to full health', done.repair and tank and tank.health == 100)
  if e1 and neutral and not done.garrison and issue('garrison', e1, neutral.id) then done.garrison = e1.id end
  if tick >= 112 and tanya and enemy and not done.c4 then done.c4 = issue('plant_c4', tanya, enemy.id) end
  if ivan and not done.bomb then
    done.bomb = offer('force_attack', function(a) return a.unit == ivan.id and (a.target == (tank and tank.id) or a.target == (tanya and tanya.id)) end)
  end
  if not done.detonate then done.detonate = offer('detonate', function() return true end) end
  local recycle = find(units, 'IVAN', function() return done.detonate end) or find(units, 'CDRON')
  if grinder and recycle and tick > 60 and not done.recycle and issue('recycle', recycle, grinder.id) then done.recycle = recycle.id end
  if grinder and depot and not done.archive then done.archive = issue('set_archive', grinder, depot.id) end
  for _, name in ipairs({'SMIN','SCHP','CDRON'}) do
    if not done[name] and (name == 'SMIN' or tick % 4 == 0) then
      if offer('deploy', function(a) return a.type == name end) and name == 'SMIN' then done[name] = true end
    end
  end
  if not done.wall then done.wall = offer('sell_wall', function() return true end) and tick end
  if tank and (tick >= 45 or done.ChronoSphereSpecial) then
    for _, sw in ipairs(api.superweapons()) do
      if not done[sw.type] and (sw.type ~= 'IronCurtainSpecial' or done['tank reached chrono destination']) then
        local target = sw.type == 'ChronoWarpSpecial' and {x = 88, y = 104} or {x = tank.x, y = tank.y}
        local request = api.order('superweapon', sw.type, sw.target == 'cell' and target or nil)
        if request then orders[#orders + 1] = request; done[sw.type] = true; api.log('submitted super', sw.type, target.x, target.y); break end
      end
    end
    mark('tank reached chrono destination', done.ChronoWarpSpecial and math.abs(tank.x - 88) <= 1 and math.abs(tank.y - 104) <= 1)
  end
  return orders
end
