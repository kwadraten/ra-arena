-- Build a visible barracks and train a distraction without sending attacks.
local nextMacro = 0
local visits = {}
return function(api)
    local tick = api.tick()
    if tick < nextMacro then return "wait" end
    local own, pending = {}, {}
    for _, b in ipairs(api.buildings()) do own[b.type] = true end
    for _, u in ipairs(api.units()) do own[u.type] = true end
    for _, p in ipairs(api.production()) do pending[p.type] = true end
    local function issue(a)
        nextMacro = tick + 3
        return a.id
    end
    for _, a in ipairs(api.actions("deploy")) do
        if a.type == "AMCV" and not own.GACNST then return issue(a) end
    end
    local placement = api.actions("place")[1]
    if placement then return issue(placement) end
    if own.AMCV and not own.GACNST then
        local best, key, cost
        for _, a in ipairs(api.actions("move")) do
            local u = api.unit(a.unit)
            if u and u.type == "AMCV" then
                local k = a.x .. "," .. a.y
                local x, y = a.x - u.x, a.y - u.y
                local score = x*x + y*y + 60 * (visits[k] or 0)
                if not cost or score < cost then best, key, cost = a, k, score end
            end
        end
        if best then visits[key] = (visits[key] or 0) + 1; return issue(best) end
    end
    for _, t in ipairs({"GAPOWR", "GAPILE", "E1"}) do
        if not own[t] and not pending[t] then
            for _, a in ipairs(api.actions("produce")) do
                if a.type == t then return issue(a) end
            end
        end
    end
    return "wait"
end
