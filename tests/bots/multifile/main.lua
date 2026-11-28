local pick, location = require('lib.pick')
assert(location == nil and pick == require('lib.pick'))
assert(require('tactics') == true and require('tactics.init') == true)
assert(require('priority') == 'file-first')
assert(_G.require == require and package == nil and load == nil and io == nil and os == nil and debug == nil)
for _, name in ipairs({'../outside', 'lib/Pick', 'lib..pick', '/main', 'lib.Pick', 'lib\\pick', 'missing', '', 123}) do
  assert(not pcall(require, name))
end

return function(api)
  -- First execution of this existing module takes place during a decision.
  return pick(api, require('lib.policy'))
end
