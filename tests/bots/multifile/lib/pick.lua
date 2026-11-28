return function(api, policy)
  policy.calls = policy.calls + 1
  local actions = api.actions()
  if policy.calls % 2 == 0 then return 'wait' end
  return actions[2] and actions[2].id or 'wait'
end
