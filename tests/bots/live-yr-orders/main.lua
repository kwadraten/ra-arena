-- Movement and stop effect probe using unmodified tactical starting units.
local original, dest, actor, stop, stalled, scattered
return function(api)
  local units, tiles = api.units(), api.terrain()
  local tick = api.tick()
  if not original then
    for _, u in ipairs(units) do
      if u.type == 'MTNK' then original = u; break end
    end
    if not original then return end
    for _, c in ipairs(tiles) do
      local dx, dy = c.x - original.x, c.y - original.y
      if c.kind == 0 and math.max(math.abs(dx), math.abs(dy)) > 5 then
        dest = c; break
      end
    end
    if not dest then original = nil; return end
    api.log('far destination', original.x, original.y, dest.x, dest.y)
    return api.order('move', original.id, dest)
  end
  actor = api.unit(original.id)
  if not actor then return end
  if not stop then
    if actor.x ~= original.x or actor.y ~= original.y then
      stop = tick
      api.log('far move changed position', api.frame(), actor.x, actor.y)
      return api.order('stop', actor.id)
    end
  elseif tick == stop + 4 then
    stalled = actor
  elseif tick == stop + 6 and stalled then
    if actor.x == stalled.x and actor.y == stalled.y and (actor.x ~= dest.x or actor.y ~= dest.y) then
      api.log('stop held short of destination', api.frame(), actor.x, actor.y)
    end
    return api.order('move', actor.id, {x = 511, y = 511})
  elseif tick == stop + 7 then
    scattered = actor
    return api.order('scatter', actor.id)
  elseif tick == stop + 12 and scattered then
    if actor.x ~= scattered.x or actor.y ~= scattered.y then api.log('scatter changed position', api.frame(), actor.x, actor.y) end
    return api.order('guard', actor.id)
  elseif tick == stop + 13 then
    return api.order('guard', actor.id, dest)
  elseif tick == stop + 14 then
    for _, u in ipairs(units) do if u.id ~= actor.id then return api.order('guard', actor.id, u.id) end end
  elseif tick == stop + 15 then
    for _, u in ipairs(api.enemies()) do
      local infantry
      for _, own in ipairs(units) do if own.type == 'E1' then infantry = own; break end end
      if infantry then return api.order('move', infantry.id, u.id) end
    end
  elseif tick >= stop + 16 and tick <= stop + 24 then
    for _, u in ipairs(api.enemies()) do return api.order('attack_move', actor.id, u.id) end
  end
end
