-- Retail smoke: issue an independent command to each orderable infantry or
-- vehicle, and preserve the order of api.units() in the submitted batch.
return function(api)
  local orders, max = {}, api.limits().maxOrdersPerStep
  local kind = api.tick() % 3 == 0 and 'scatter' or (api.tick() % 3 == 1 and 'guard' or 'stop')
  for _, unit in ipairs(api.units()) do
    local request = api.order(kind, unit.id)
    if request then orders[#orders+1] = request end
    if #orders == max then break end
  end
  return orders
end
