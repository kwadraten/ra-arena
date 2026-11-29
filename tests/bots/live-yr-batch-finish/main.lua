-- Sell the only construction yard after the batch fixture has time to issue
-- several orders, so both native clients must confirm a terminal result.
return function(api)
  local tick = api.tick()
  local kind = tick < 5 and 'deploy' or tick >= 8 and 'sell'
  if kind then
    for _, a in ipairs(api.actions(kind)) do
      if a.type == 'AMCV' or a.type == 'GACNST' then return a.id end
    end
  end
end
