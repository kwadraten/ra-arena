-- rush: drive every unit toward the public rally point as fast as possible.
-- Send units directly toward the rally point.
-- decide(api) keeps its bookkeeping in upvalues, so it survives between ticks.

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
    for _, u in ipairs(units) do
        positions[u.id] = u
    end

    local best_value, best_id, best_unit, best_dst = -math.huge, nil, nil, nil
    for _, a in ipairs(api.actions()) do
        local src = a.unit and positions[a.unit] or nil
        if src ~= nil and a.x ~= nil and a.y ~= nil
            and (a.kind == "move" or a.kind == "attack_move") then
            local progress = distance(src.x, src.y, rally.x, rally.y)
                - distance(a.x, a.y, rally.x, rally.y)
            local key = a.unit .. "|" .. a.x .. "," .. a.y
            local visits = recent[key] or 0
            local last_order = orders[a.unit] or -100
            local still_busy = math.max(0, 4 - (tick - last_order))

            -- rush: pure advance, small bonus for attack orders.
            local value = 1.3 * progress
                + (a.kind == "attack_move" and 18 or 0)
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
