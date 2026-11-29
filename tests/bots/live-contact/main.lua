-- Pair with an aggressive bot on the close tactical duel map.
return function(api)
    for _, a in ipairs(api.actions("attack")) do
        local e = assert(api.enemy(a.target))
        assert(e.x == a.x and e.y == a.y)
        return a.id
    end
    local r = api.rally()
    local best, score
    for _, a in ipairs(api.actions("attack_move")) do
        local dx, dy = a.x - r.x, a.y - r.y
        local d = dx * dx + dy * dy
        if not score or d < score then best, score = a.id, d end
    end
    return best or "wait"
end
