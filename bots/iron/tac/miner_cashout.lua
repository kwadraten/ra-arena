-- miner_cashout: conservative manual cash-out for own miners.
--
-- Evidence (runs/yr-brutal-vs-iron-dune-01): chrono miners dwell stationary
-- on ore for hundreds of frames while the treasury sits below 100 credits
-- and production rows stall in flight. Original YR admits a manual
-- harvester->own refinery entry click: the refinery CAN_LOAD arm answers
-- ROGER for any DockUnload building and harvester unit regardless of load,
-- and the unload mission pays whatever cargo is aboard. The Arena "enter"
-- parameterized order is exactly that click (docs/lua.md; VERA validates it
-- through the stock What_Action_OnObject chain). This module orders it only
-- when every conservative gate passes:
--
--   * strapped: credits under 100 with any production row unfinished, or
--     credits under 600 while a non-miner product is already in flight
--     (the exact stall the trace shows: GAREFN 79% at 89 credits);
--   * observed harvesting: the miner is standing still on a remembered ore
--     cell long enough to have bitten real cargo (or carries cargo per the
--     view's cargo field when the platform supplies it);
--   * not returning empty: the miner is not already beside a refinery pad
--     (docking or just departed), and no recent order of ours is in flight;
--   * no depot conflicts: at most one manual cash-out run at a time, and
--     never into a refinery another miner is currently walking to;
--   * no oscillation: an issued run latches the miner for a bounded window;
--     the latch clears on any observed income or expiry. Nothing here ever
--     re-issues harvest, so a run that aborts simply falls back to the
--     ordinary idle-harvest keeper.
--
-- Chrono escape is free, not extra policy: CMIN's own Enter path teleports
-- onto the pad in stock YR, so this order doubles as the escape when the
-- field is threatened.
local U = require('lib.util')
local K = require('lib.knowledge')
local C = {}

-- Thresholds in frames; observations arrive every 8-24 frames depending on
-- the interval, so dwell is measured coarsely.
local DWELL_GOOD = 240     -- dwell worth interrupting a full cycle for
local LATCH_FRAMES = 560   -- one manual run's throttle window
local SENT_GUARD = 200     -- never countermand our own very recent order
local PAD_RADIUS = 5       -- cells around a refinery anchor treated as "home"
local BUSY_RADIUS = 8      -- another miner near a refinery means its dock link may be busy

local function minerRole(t)
    local info = K.units[t]
    return info and info.role == "miner"
end

-- A refinery is any building whose rules kind is "refinery". Slaves count
-- only in structure form; deployable miners are not pads.
local function refineries(s)
    local out = {}
    for _, b in ipairs(s.buildings) do
        local info = K.bldgs[b.type]
        if info and info.kind == "refinery" then out[#out + 1] = b end
    end
    return out
end

local function strapped(s)
    local cash = s.cash.credits
    if cash < 100 then
        for _, p in ipairs(s.production) do
            if p.state == "building" or p.state == "paused" then return true end
        end
    end
    if cash < 600 then
        for _, p in ipairs(s.production) do
            if (p.state == "building" or p.state == "paused") and (p.progress or 0) > 0 then
                local info = K.units[p.type]
                if not (info and info.role == "miner") then return true end
            end
        end
    end
    return false
end

-- Standing on a remembered ore cell. oreMap is built from visible terrain
-- kind 5 and harvest offers, both seat-own evidence.
local function onOre(mem, u)
    local cell = mem.oreMap and mem.oreMap[U.cell(u.x, u.y)]
    return cell ~= nil
end

-- Continuous time in the field: miners shuffle between adjacent ore chunks
-- while biting, so movement inside the patch must not restart the clock.
-- Only leaving ore entirely (or warping home) clears it.
local function fieldDwell(s, mem, u, h)
    if not mem.cashoutDwell then mem.cashoutDwell = {} end
    if onOre(mem, u) then
        local start = mem.cashoutDwell[u.id]
        if not start then
            start = math.min(s.frame, h.moved)
            mem.cashoutDwell[u.id] = start
        end
        return s.frame - start
    end
    mem.cashoutDwell[u.id] = nil
    return 0
end

local function nearAnyRefinery(refs, u)
    for _, r in ipairs(refs) do
        -- Refinery anchors sit at the NW corner of a 3x2-3x3 footprint; a
        -- generous radius keeps docking/departing miners out of scope.
        if math.abs(u.x - (r.x + 2)) <= PAD_RADIUS and math.abs(u.y - (r.y + 2)) <= PAD_RADIUS then
            return true
        end
    end
    return false
end

-- One bid per step at most: the latch serializes runs across the fleet.
function C.bids(s, mem, fam, api)
    -- Field-dwell maintenance runs every step for every miner, independent
    -- of the gates below: a miner that leaves ore must restart its clock
    -- even while strapped, latched or standing beside the pad.
    if not mem.cashoutDwell then mem.cashoutDwell = {} end
    local dwells = {}
    for _, u in ipairs(s.units) do
        if minerRole(u.type) then
            dwells[u.id] = fieldDwell(s, mem, u, mem.units[u.id] or { moved = s.frame })
        end
    end
    for id in pairs(mem.cashoutDwell) do
        if not s.own[id] then mem.cashoutDwell[id] = nil end
    end
    if not strapped(s) then return {} end
    if not mem.cashout then mem.cashout = {} end

    -- Expire and income-clear latches. Refunds/cancels also bump credits;
    -- clearing early only costs a throttle window, never correctness.
    local income = mem.cashoutIncome and s.cash.credits > mem.cashoutIncome
    if income then mem.cashoutIncome = nil end
    local active = 0
    local targeted = {}
    for id, run in pairs(mem.cashout) do
        if not s.own[id] or s.frame - run.sent >= LATCH_FRAMES or income then
            mem.cashout[id] = nil
        else
            active = active + 1
            targeted[run.ref] = true
        end
    end
    if active > 0 then return {} end

    local refs = refineries(s)
    if #refs == 0 then return {} end
    if s.cash.powerOutput < s.cash.powerDrain then return {} end
    -- Any other miner anywhere on the map can already hold a refinery's hidden
    -- radio link (e.g. a full CMIN chrono-returning from 20 cells away), and
    -- entering an occupied dock fails engine validation and forfeits the match.
    -- Restrict manual cash-out to the single-miner case where no radio-link
    -- contention is possible.
    local minerCount = 0
    for _, m in ipairs(s.units) do
        if minerRole(m.type) then minerCount = minerCount + 1 end
    end
    if minerCount ~= 1 then return {} end

    local function isRefBusy(r, selfId)
        for _, m in ipairs(s.units) do
            if m.id ~= selfId and minerRole(m.type) and U.between(m, r) <= BUSY_RADIUS then
                return true
            end
        end
        return false
    end

    local out = {}
    for _, u in ipairs(s.units) do
        if minerRole(u.type) then
            local h = mem.units[u.id]
            local maxFull = u.type == "CMIN" and 18 or 36
            local alreadyFull = u.cargo and u.cargo >= maxFull
            if h and s.frame - h.sent >= SENT_GUARD and not alreadyFull and not nearAnyRefinery(refs, u) then
                local loaded = u.cargo and u.cargo >= 2
                local biting = onOre(mem, u) and (dwells[u.id] or 0) >= DWELL_GOOD
                if loaded or biting then
                    -- Nearest untargeted, unoccupied refinery; enter is legal
                    -- only against a building we own with a free dock link.
                    local best, bd
                    for _, r in ipairs(refs) do
                        if not targeted[r.id] and not isRefBusy(r, u.id) then
                            local d = U.between(u, r)
                            if not bd or d < bd then best, bd = r, d end
                        end
                    end
                    if best then
                        local token = api and api.order("enter", u.id, best.id)
                        if token then
                            out[#out + 1] = {
                                action = {
                                    id = token, kind = "enter",
                                    unit = u.id, target = best.id,
                                    x = best.x, y = best.y,
                                },
                                priority = 26,
                            }
                            -- A single run per decision burst even before the
                            -- latch lands: two miners warping onto one pad is
                            -- the depot conflict this module exists to avoid.
                            break
                        end
                    end
                end
            end
        end
    end
    return out
end

-- Called by arbitration only for orders actually emitted, so the throttle
-- window reflects a real command, not an outranked bid.
function C.record(s, mem, a)
    if a and a.kind == "enter" and a.unit and a.target then
        if not mem.cashout then mem.cashout = {} end
        mem.cashout[a.unit] = { ref = a.target, sent = s.frame }
        mem.cashoutIncome = s.cash.credits
    end
end

return C
