-- Controlled experiment probe: one vs two Allied war factories producing the
-- exact same MTNK tanks, both sharing the single stock vehicle production
-- lane. Strictly serializes vehicle-lane items so consecutive tanks never
-- queue behind each other: queue delay (issue -> work starting) and build
-- time (work starting -> tank appears) stay separable in the trace.
--
-- Phases inside a single match:
--   build power/refinery/barracks and one war factory,
--   produce 2 consecutive MTNK with exactly one factory,
--   then build and place the second war factory,
--   produce 4 consecutive MTNK with exactly two factories.
local BUILDINGS = { "GAPOWR", "GAREFN", "GAPILE", "GAWEAP" }

local baseline

return function(api)
    local frame = api.frame()
    local own, weap, rawTanks = {}, 0, 0
    for _, b in ipairs(api.buildings()) do
        if b.type then
            own[b.type] = true
            if b.type == "GAWEAP" then weap = weap + 1 end
        end
    end
    for _, u in ipairs(api.units()) do
        if u.type == "MTNK" then rawTanks = rawTanks + 1 end
    end
    -- unitCount 4 gives both seats starting units (possibly Grizzlies). The
    -- passive opponent never attacks, so counting produced tanks relative to
    -- the starting count is exact.
    if not baseline then baseline = rawTanks end
    local tanks = rawTanks - baseline
    local queued, vehicleBusy = {}, false
    for _, p in ipairs(api.production()) do
        queued[p.type] = p
        if p.category == "vehicle" then vehicleBusy = true end
    end

    local function offer(kind, type)
        for _, a in ipairs(api.actions(kind)) do
            if not type or a.type == type then return a end
        end
    end

    -- Deploy, then place anything ready: placement has priority so the
    -- building lane never stalls waiting for a free cell.
    local a = offer("deploy", "AMCV") or offer("place")
    if a then return a.id end

    -- First base buildings, including the one initial war factory.
    if not own.GACNST then
        -- The deploy offer needs the whole construction-yard footprint clear
        -- and visible. Starting units crowd the spawn: scatter them away from
        -- the rally area first, one move every few frames so travel continues.
        local r = api.rally()
        scatterAt = scatterAt or {}
        for _, u in ipairs(api.units()) do
            if u.type ~= "AMCV" then
                local near = (u.x - r.x)^2 + (u.y - r.y)^2 <= 64
                local cool = frame - (scatterAt[u.id] or -1000)
                if near and cool > 30 then
                    local best, score
                    for _, m in ipairs(api.actions("move")) do
                        if m.unit == u.id then
                            local d = (m.x - r.x)^2 + (m.y - r.y)^2
                            if not score or d > score then best, score = m, d end
                        end
                    end
                    if best then scatterAt[u.id] = frame return best.id end
                end
            end
        end
        -- Drive the MCV toward the clearest visible ground until deploying
        -- becomes legal: score terrain kind-0 (clear) density over a 5x5
        -- window, then walk the MCV toward the densest patch in sight range.
        local density = {}
        for _, c in ipairs(api.terrain()) do
            if c.kind == 0 then
                local gx, gy = math.floor(c.x / 2), math.floor(c.y / 2)
                local key = gx * 1000 + gy
                density[key] = (density[key] or 0) + 1
            end
        end
        local tx, ty, bestScore
        for key, n in pairs(density) do
            local gx, gy = math.floor(key / 1000), key % 1000
            if n >= 8 and (not bestScore or n > bestScore) then
                bestScore, tx, ty = n, gx * 2 + 1, gy * 2 + 1
            end
        end
        if not tx then tx, ty = r.x, r.y end
        for _, u in ipairs(api.units()) do
            if u.type == "AMCV" then
                if (u.x - tx)^2 + (u.y - ty)^2 <= 4 then return "wait" end
                if not mcvMoveAt or frame - mcvMoveAt > 60 then
                    local best, score
                    for _, m in ipairs(api.actions("move")) do
                        if m.unit == u.id then
                            local d = (m.x - tx)^2 + (m.y - ty)^2
                            if not score or d < score then best, score = m, d end
                        end
                    end
                    if best then mcvMoveAt = frame return best.id end
                end
                return "wait"
            end
        end
        return "wait"
    end
    for _, wanted in ipairs(BUILDINGS) do
        if not own[wanted] and not queued[wanted] then
            a = offer("produce", wanted)
            if a then return a.id end
        end
    end

    -- The second war factory must not be in the building lane while any tank
    -- is being produced or placed, so no tank spans both factory counts.
    if weap == 1 and tanks >= 2 and not queued.GAWEAP and not vehicleBusy then
        a = offer("produce", "GAWEAP")
        if a then return a.id end
    end

    -- Tanks: 2 consecutive while weap == 1, then 4 more once weap == 2.
    local target = weap >= 2 and 6 or 2
    if weap >= 1 and tanks < target and not vehicleBusy then
        a = offer("produce", "MTNK")
        if a then return a.id end
    end
    return "wait"
end
