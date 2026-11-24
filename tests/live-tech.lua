-- Live YR SDK probe for the Allied production lanes. Pair with a normal
-- opponent on a map where the probe can build a shipyard near its start.
local buildings = { "GAPOWR", "GAREFN", "GAPILE", "GAWEAP", "AMRADR", "GAYARD", "GAPILL" }
local units = { "E1", "MTNK", "ORCA", "DLPH", "DEST" }
local last = -100
local queue_test = 0

return function(api)
    local tick = api.tick()
    if tick - last < 3 then return "wait" end
    local function issue(a)
        if a then last = tick return a.id end
    end
    local function offer(kind, wanted)
        for _, a in ipairs(api.actions(kind)) do
            if not wanted or a.type == wanted then return a end
        end
    end
    local own, queued = {}, {}
    for _, u in ipairs(api.units()) do if u.type then own[u.type] = true end end
    for _, b in ipairs(api.buildings()) do if b.type then own[b.type] = true end end
    for _, p in ipairs(api.production()) do queued[p.type] = p end
    for _, e in ipairs(api.enemies()) do
        assert(e.id:match("^e%d+$") and api.enemy(e.id).type == e.type)
    end

    local a = offer("deploy", "AMCV") or offer("place")
    if a then return issue(a) end
    for _, wanted in ipairs(buildings) do
        if not own[wanted] and not queued[wanted] then
            a = offer("produce", wanted)
            if a then return issue(a) end
        end
    end

    -- Exercise hold, resume and cancel on the first tank. Production has
    -- to transition back to an empty lane before the bot starts another.
    if queued.MTNK and not own.MTNK then
        local kinds = { "hold", "resume", "cancel" }
        local kind = kinds[queue_test + 1]
        if kind then
            a = offer(kind, "MTNK")
            if a then queue_test = queue_test + 1 return issue(a) end
        end
    end
    for _, wanted in ipairs(units) do
        if not own[wanted] and not queued[wanted] then
            a = offer("produce", wanted)
            if a then return issue(a) end
        end
    end
    if own.AMCV then return "wait" end
    a = offer("attack")
    if a then
        assert(api.enemy(a.target) ~= nil)
        return issue(a)
    end
    local r = api.rally()
    local best, score
    for _, move in ipairs(api.actions("attack_move")) do
        local dx, dy = move.x - r.x, move.y - r.y
        local d = dx * dx + dy * dy
        if not score or d < score then best, score = move, d end
    end
    return issue(best) or "wait"
end
