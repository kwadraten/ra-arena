-- lib.recon: global battlefield visibility state, dynamic sector scouting,
-- stale-intel refresh, and Gap Generator (GAGAP) detection.
--
-- Maintains a persistent 8x8 sector grid over the observed battlefield bounds:
--   * tracks last-seen frame per sector (nil = unexplored shroud)
--   * detects Gap Generators both by direct GAGAP sighting AND by re-shroud
--     anomalies (previously seen sector near enemy suddenly disappears while
--     a friendly observer is close enough to see it)
--   * scores every unexplored frontier sector and stale important zone (enemy
--     production, neutral/contested sites, expansion ore)
--   * assigns fast available scouts (dogs, rocketeers, idle IFVs/flak) without
--     hardcoding map dimensions or pulling units out of active combat.
local K = require('lib.knowledge')
local U = require('lib.util')
local R = {}

local SEC = 8
local function skey(sx, sy) return U.cell(sx, sy) end
local function scenter(sx, sy) return sx * SEC + 4, sy * SEC + 4 end

-- Update global visibility grid & Gap Generator tracker from current observation.
function R.observe(s, mem)
    local st = mem.recon
    if not st then
        st = {
            seen = {},      -- sectorKey -> last frame seen
            live = {},      -- sectorKey -> true if seen this survey
            tried = {},     -- sectorKey -> last frame a scout gave up on it
            gaps = {},      -- sectorKey -> {x, y, at, confirmed}
            minX = 999, maxX = -1, minY = 999, maxY = -1,
            nextSurvey = 0,
            exploredCount = 0,
            totalBox = 0,
        }
        mem.recon = st
    end

    -- Direct GAGAP sightings always register a confirmed Gap Generator zone.
    for _, e in ipairs(s.contacts) do
        if e.type == 'GAGAP' then
            local sx, sy = math.floor(e.x / SEC), math.floor(e.y / SEC)
            st.gaps[skey(sx, sy)] = { x = e.x, y = e.y, at = s.frame, confirmed = true }
        end
    end
    for k, g in pairs(st.gaps) do
        if s.frame - g.at > (g.confirmed and 3600 or 1800) then st.gaps[k] = nil end
    end
    if mem.deaths then
        for k, d in pairs(mem.deaths) do
            if s.frame - d.at > 4500 then mem.deaths[k] = nil end
        end
    end

    if s.frame < st.nextSurvey then return st end
    st.nextSurvey = s.frame + 128

    local live = {}
    local function expand(x, y)
        local sx, sy = math.floor(x / SEC), math.floor(y / SEC)
        if sx < st.minX then st.minX = sx end
        if sx > st.maxX then st.maxX = sx end
        if sy < st.minY then st.minY = sy end
        if sy > st.maxY then st.maxY = sy end
        return sx, sy
    end

    -- Scan the full observation (before state's rotating slice) with a bounded
    -- stride so we never mistake an unsampled slice for a Gap Generator re-shroud,
    -- while preserving genuine Gap Generator detection when stride <= 8.
    local terr = s.terrainRaw or s.terrain
    local stride = #terr > 3200 and math.max(8, math.floor(#terr / 600)) or 4
    for i = 1, #terr, stride do
        local p = terr[i]
        local sx, sy = expand(p.x, p.y)
        local k = skey(sx, sy)
        live[k] = true
        if not st.seen[k] then st.exploredCount = st.exploredCount + 1 end
        st.seen[k] = s.frame
    end
    -- Also expand bounds with known anchors (home, rally, enemy, sites).
    if mem.home then expand(mem.home.x, mem.home.y) end
    if s.rally then expand(s.rally.x, s.rally.y) end
    if mem.enemy then expand(mem.enemy.x, mem.enemy.y) end
    for _, p in pairs(mem.sites or {}) do expand(p.x, p.y) end

    -- Re-shroud anomaly detection (real Gap Generator detection): only infer
    -- re-shroud when we scanned the full terrain at fine enough stride (<= 8)
    -- that any visible 8x8 sector is guaranteed to appear in `live`.
    if mem.enemy and #s.units <= 25 and s.terrainRaw and stride <= 8 then
        for _, u in ipairs(s.units) do
            if U.between(u, mem.enemy) < 26 then
                local ux, uy = math.floor(u.x / SEC), math.floor(u.y / SEC)
                for dx = -1, 1 do
                    for dy = -1, 1 do
                        local sx, sy = ux + dx, uy + dy
                        local k = skey(sx, sy)
                        if st.seen[k] and s.frame - st.seen[k] > 96 and not live[k] then
                            local cx, cy = scenter(sx, sy)
                            if U.dist(u.x, u.y, cx, cy) <= 10 and not st.gaps[k] then
                                st.gaps[k] = { x = cx, y = cy, at = s.frame, confirmed = false }
                            end
                        end
                    end
                end
            end
        end
    end

    st.live = live
    if st.maxX >= st.minX and st.maxY >= st.minY then
        st.totalBox = (st.maxX - st.minX + 1) * (st.maxY - st.minY + 1)
    end
    -- Keep legacy mem.explored in sync for strategy.lua compatibility.
    mem.explored = st.seen
    return st
end

local function inGap(st, sx, sy)
    for _, g in pairs(st.gaps) do
        local gx, gy = math.floor(g.x / SEC), math.floor(g.y / SEC)
        if math.abs(sx - gx) <= 1 and math.abs(sy - gy) <= 1 then return true end
    end
    return false
end

-- Pick the best next recon goal for `u`, avoiding `claimed` sectors and
-- active Gap Generator black holes. Combines unexplored frontier sectors
-- (with early home-flank & enemy-corridor weighting) + stale important zones.
function R.pickGoal(s, mem, u, claimed, preferHomeFlank)
    local st = mem.recon
    local home = mem.home or s.yard or s.mcv
    if not st or not home then return nil end

    local best, bestScore, bestKey
    local function consider(sx, sy, base)
        local k = skey(sx, sy)
        if claimed[k] or inGap(st, sx, sy) then return end
        if st.tried[k] and s.frame - st.tried[k] < 1200 then return end
        local cx, cy = scenter(sx, sy)
        local dUnit = U.dist(u.x, u.y, cx, cy)
        local dHome = U.dist(home.x, home.y, cx, cy)
        local sc = base - dUnit * 0.65
        local deathRec = mem.deaths and mem.deaths[k]
        if deathRec and s.frame - deathRec.at < 4500 then
            sc = sc - 30 * deathRec.count
        end
        if preferHomeFlank and dHome >= 14 and dHome <= 42 then
            sc = sc + 26
        end
        if not bestScore or sc > bestScore or (sc == bestScore and k < bestKey) then
            best, bestScore, bestKey = { x = cx, y = cy, key = k }, sc, k
        end
    end

    -- 1. Unexplored frontier sectors (adjacent to at least one explored sector)
    local pad = 2
    local x0 = math.max(0, st.minX - pad)
    local x1 = math.min(63, st.maxX + pad)
    local y0 = math.max(0, st.minY - pad)
    local y1 = math.min(63, st.maxY + pad)
    for sx = x0, x1 do
        for sy = y0, y1 do
            local k = skey(sx, sy)
            if not st.seen[k] then
                if st.seen[skey(sx - 1, sy)] or st.seen[skey(sx + 1, sy)]
                    or st.seen[skey(sx, sy - 1)] or st.seen[skey(sx, sy + 1)] then
                    local cx, cy = scenter(sx, sy)
                    local dHome = U.dist(home.x, home.y, cx, cy)
                    local base = 80 - math.min(35, dHome * 0.28)
                    consider(sx, sy, base)
                end
            end
        end
    end

    -- 2. Stale important zones: enemy production/conyard, neutral/contested sites
    for _, b in pairs(mem.enemyBldgs or {}) do
        local bi = K.bldgs[b.type]
        if bi and (bi.kind == 'production' or bi.kind == 'conyard' or bi.kind == 'tech') then
            local age = s.frame - (b.frame or 0)
            if age > 720 then
                consider(math.floor(b.x / SEC), math.floor(b.y / SEC), 62 + math.min(25, age / 80))
            end
        end
    end
    for _, p in pairs(mem.sites or {}) do
        if p.owner ~= 'own' then
            local sx, sy = math.floor(p.x / SEC), math.floor(p.y / SEC)
            local age = s.frame - (st.seen[skey(sx, sy)] or 0)
            if age > 900 then
                consider(sx, sy, 58)
            end
        end
    end

    return best
end

function R.markTried(mem, goal, frame)
    if mem.recon and goal then
        local k = goal.key or skey(math.floor(goal.x / SEC), math.floor(goal.y / SEC))
        mem.recon.tried[k] = frame
    end
end

return R
