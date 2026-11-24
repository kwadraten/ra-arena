-- One-seat probe: legal Ctrl-fire, tech capture, disguise and infiltration.
local nextMacro = 0
local done = {}
local visits = {}
local wanted = { "GAPOWR", "GAPILE", "E1", "ENGINEER", "SPY" }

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
    for _, k in ipairs({"deploy", "place"}) do
        local a = api.actions(k)[1]
        if a then return issue(a) end
    end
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
    for _, t in ipairs(wanted) do
        if not own[t] and not pending[t] and not done["train-" .. t] then
            for _, a in ipairs(api.actions("produce")) do
                if a.type == t then
                    if a.category == "infantry" then done["train-" .. t] = true end
                    return issue(a)
                end
            end
        end
    end
    for _, kind in ipairs({"force_attack", "capture", "disguise", "infiltrate"}) do
        if not done[kind] then
            local neutral = {}
            for _, b in ipairs(api.neutral_buildings()) do neutral[b.id] = true end
            for _, a in ipairs(api.actions(kind)) do
                local valid = (kind == "force_attack" and a.target == nil)
                    or (kind == "capture" and neutral[a.target])
                    or (kind == "infiltrate" and api.enemy(a.target) ~= nil and (done.disguise or tick > 105))
                    or (kind == "disguise" and api.enemy(a.target) ~= nil)
                if valid then
                    done[kind] = true
                    return issue(a)
                end
            end
        end
    end
    return "wait"
end
