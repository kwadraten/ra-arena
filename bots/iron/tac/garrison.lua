-- tac.garrison: occupy strategic neutral/own garrisonable buildings on the map.
--
-- Uses the mapObjects/garrison protocol (docs/lua.md):
--   * neutralBuildings with capacity > 0 and own buildings with occupants < capacity
--   * infantry whose capabilities include "garrison" (E1, E2, INIT, etc.)
--   * parameterized api.order("garrison", unitId, buildingId)
--
-- Legality guarantees (zero invalid_action risk):
--   * target MUST be currently visible in s.neutral or s.own (never s.enemy)
--   * target health >= 40 (retail forbids garrisoning red-HP buildings < 25%)
--   * target occupants + in-flight assignments < target capacity
--   * unit capabilities explicitly advertise "garrison"
local U = require('lib.util')
local G = {}

local MAX_PER_POST = 4    -- 4 GIs/Conscripts/Initiates = strong bunker without over-investing
local MAX_POSTS = 3       -- up to 3 key buildings (home/chokepoint + forward enemy-pinning)
local MIN_HEALTH = 40     -- well above the 25% red-HP garrison lockout
local REISSUE_CD = 64     -- avoid spamming the same garrison order every step

local function hasCap(u, cap)
    local caps = u and u.capabilities
    if not caps then return false end
    for i = 1, #caps do
        if caps[i] == cap then return true end
    end
    return false
end

-- Score a garrisonable building by strategic value: approaches between home
-- and rally/enemy, near owned oil wells, and inside the defensive perimeter.
local function scorePost(s, mem, b)
    local home = mem.home or s.yard or s.mcv
    if not home then return -1 end
    local dHome = U.between(b, home)
    local nearOwnedSite = false
    for _, site in pairs(mem.sites or {}) do
        if site.owner == 'own' and U.between(b, site) <= 16 then
            nearOwnedSite = true
            break
        end
    end
    local nearEnemy = mem.enemy and U.between(b, mem.enemy) <= 22
    -- Allow buildings near home, near any captured forward oil/site, or
    -- right outside the enemy base (pins enemy counterattacks!).
    if dHome > 38 and not nearOwnedSite and not nearEnemy then return -1 end
    local score = 36 - math.min(36, dHome * 0.65) + math.min(10, b.capacity or 0) * 1.5
    local front = mem.enemy or s.rally
    if front then
        local dFront = U.between(b, front)
        local dBaseFront = U.between(home, front)
        if dFront < dBaseFront then
            score = score + math.min(20, (dBaseFront - dFront) * 0.9)
        end
    end
    if nearOwnedSite then score = score + 16 end
    if nearEnemy then score = score + 22 end
    if (b.occupants or 0) > 0 then score = score + 10 end
    return score
end

function G.prepare(s, mem, plan, fam, api)
    local posts = {}
    local function consider(b, isOwn)
        if not b or not b.capacity or b.capacity <= 0 then return end
        if (b.health or 100) < MIN_HEALTH then return end
        local occ = isOwn and (b.occupants or 0) or 0
        if occ >= b.capacity then return end
        local sc = scorePost(s, mem, b)
        if sc > 10 then
            posts[#posts + 1] = {
                id = b.id, x = b.x, y = b.y,
                occ = occ, cap = b.capacity,
                want = math.min(b.capacity, MAX_PER_POST),
                score = sc, assigned = 0,
            }
        end
    end
    for _, b in ipairs(s.buildings) do consider(b, true) end
    for _, n in pairs(s.neutral or {}) do consider(n, false) end
    table.sort(posts, function(a, b)
        if a.score ~= b.score then return a.score > b.score end
        return a.id < b.id
    end)
    if #posts > MAX_POSTS then
        for i = #posts, MAX_POSTS + 1, -1 do posts[i] = nil end
    end
    s.garrisonPosts = posts
    s.garrisonApi = api

    -- Production synergy: if we have a barracks, a known high-value under-filled
    -- chokepoint building, and modest cash, train cheap occupiers (E1/E2/INIT)
    -- without overriding core bootstrap/economy/factory priorities.
    if #posts == 0 or not fam or not fam.rifle or s.frame > 9500 then return end
    if (s.count[fam.barracks] or 0) == 0 or (s.count[fam.refinery] or 0) == 0 then return end
    local need = 0
    for _, p in ipairs(posts) do
        if p.occ < p.want then need = need + (p.want - p.occ) end
    end
    if need <= 0 then return end
    local freeOcc = 0
    for _, u in ipairs(s.units) do
        if hasCap(u, 'garrison') then freeOcc = freeOcc + 1 end
    end
    local queued = s.queued[fam.rifle] or 0
    if freeOcc + queued < math.min(need, 4)
        and s.offered[fam.rifle] and not s.lanes.infantry
        and s.cash.credits >= 550
        and (not plan.build or plan.priority < 114) then
        local prio = (s.frame < 6500 or (s.count[fam.factory] or 0) > 0) and 114 or 106
        if not plan.build or plan.priority < prio then
            plan.build, plan.priority = s.offered[fam.rifle], prio
        end
    end
end

function G.intent(s, u)
    local posts = s.garrisonPosts
    if not posts or #posts == 0 then return false end
    if not hasCap(u, 'garrison') then return false end
    local api = s.garrisonApi
    if not api then return false end

    local best, bestScore
    for _, p in ipairs(posts) do
        if p.occ + p.assigned < p.want and p.occ + p.assigned < p.cap then
            local d = U.dist(u.x, u.y, p.x, p.y)
            if d <= 42 then
                local sc = p.score - d * 1.4
                if not bestScore or sc > bestScore then best, bestScore = p, sc end
            end
        end
    end
    if not best then return false end

    local h = s.mem.units[u.id]
    if h and h.garrisonTarget == best.id and (s.frame - h.sent < 120 or s.frame - h.moved < 140) then
        best.assigned = best.assigned + 1
        return true
    end
    local token = api.order('garrison', u.id, best.id)
    if not token then return false end
    best.assigned = best.assigned + 1
    return true, {
        id = token, kind = 'garrison',
        unit = u.id, target = best.id,
        x = best.x, y = best.y,
    }, 108
end

function G.record(s, mem, a)
    if a and a.kind == 'garrison' and a.unit then
        local h = mem.units[a.unit]
        if h then h.garrisonTarget = a.target end
    end
end

return G
