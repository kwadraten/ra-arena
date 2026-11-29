-- cohesion: advance on the rally point while keeping the squad together.
-- Keep the squad together while advancing toward the rally point.
-- Unlike rush.lua this variant also rewards closing the distance to the
-- squad centroid and gives attack_move a larger bonus.

local function distance(x, y, tx, ty)
    return (x - tx) * (x - tx) + (y - ty) * (y - ty)
end

local recent = {} -- [unit .. "|" .. x .. "," .. y] -> visit count
local orders = {} -- [unit] -> last tick this unit was ordered

return function(api)
    local units = api.units()
    if #units == 0 then
        return "wait"
    end

    local tick = api.tick()
    local rally = api.rally()
    if not rally then
        return "wait"
    end

    local positions = {}
    local cx, cy, count = 0, 0, 0
    for _, u in ipairs(units) do
        positions[u.id] = u
        cx = cx + u.x
        cy = cy + u.y
        count = count + 1
    end
    cx, cy = cx / count, cy / count

    local best_value, best_id, best_unit, best_dst = -math.huge, nil, nil, nil
    for _, a in ipairs(api.actions()) do
        local src = a.unit and positions[a.unit] or nil
        if src ~= nil and a.x ~= nil and a.y ~= nil
            and (a.kind == "move" or a.kind == "attack_move") then
            local progress = distance(src.x, src.y, rally.x, rally.y)
                - distance(a.x, a.y, rally.x, rally.y)
            local regroup = distance(src.x, src.y, cx, cy)
                - distance(a.x, a.y, cx, cy)
            local key = a.unit .. "|" .. a.x .. "," .. a.y
            local visits = recent[key] or 0
            local last_order = orders[a.unit] or -100
            local still_busy = math.max(0, 4 - (tick - last_order))

            -- cohesion: progress counts less, staying near the centroid counts.
            local value = 0.75 * progress + 0.7 * regroup
                + (a.kind == "attack_move" and 26 or 0)
                - visits * 14 - still_busy * 28

            if value > best_value
                or (value == best_value and best_id ~= nil and a.id > best_id) then
                best_value, best_id, best_unit = value, a.id, a.unit
                best_dst = a.x .. "," .. a.y
            end
        end
    end

    if best_id == nil then
        return "wait"
    end

    local key = best_unit .. "|" .. best_dst
    recent[key] = (recent[key] or 0) + 1
    orders[best_unit] = tick
    return best_id
end
