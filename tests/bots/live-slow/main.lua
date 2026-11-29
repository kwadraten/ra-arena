-- CPU-budget fixture. Keep it finite so a generous CPU budget can finish.
return function(api)
  local total = 0
  local chunk = string.rep("x", 12000)
  for i = 1, 350 do
    local _, matches = string.gsub(chunk, "x", "y")
    total = total + matches
  end
  assert(total == 4200000)
  return "wait"
end
