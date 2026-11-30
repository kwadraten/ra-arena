-- lib.util: geometry, scoring helpers and a deterministic PRNG.
-- No io/os/time in the sandbox; everything here is pure.

local util = {}

-- Optional debug logging through api.log (P8 trace infrastructure).
-- Degrades to a no-op on backends that do not expose it, so bot behavior
-- never depends on the logging channel. Rate-limited per frame: logging is
-- for postmortem analysis, and flooding it would truncate the useful parts.
function util.log(api, ...)
    local fn = api and api.log
    if type(fn) == "function" then
        pcall(fn, ...)
    end
end

function util.dist2(ax, ay, bx, by)
    local dx, dy = ax - bx, ay - by
    return dx * dx + dy * dy
end

function util.dist(ax, ay, bx, by)
    return math.sqrt(util.dist2(ax, ay, bx, by))
end

function util.between(a, b)
    return util.dist(a.x, a.y, b.x, b.y)
end

function util.cell(x, y)
    return x * 512 + y
end

-- Shared per-observation spatial queries. Preserve contact order so replacing
-- a full scan does not change tie breaks. Never discard global intelligence.
function util.nearby(s, x, y, radius)
    if not s.contactGrid then
        local grid, order = {}, {}
        for i,e in ipairs(s.contacts) do
            local key=math.floor(e.x/12)*512+math.floor(e.y/12)
            local bin=grid[key] or {};grid[key]=bin;bin[#bin+1]=e
            order[e.id]=i
        end
        s.contactGrid,s.contactOrder,s.contactQueries=grid,order,{}
    end
    local key=x..':'..y..':'..radius
    if s.contactQueries[key] then return s.contactQueries[key] end
    local out,r2={},radius*radius
    for bx=math.floor((x-radius)/12),math.floor((x+radius)/12) do
        for by=math.floor((y-radius)/12),math.floor((y+radius)/12) do
            for _,e in ipairs(s.contactGrid[bx*512+by] or {}) do
                local dx,dy=x-e.x,y-e.y
                if dx*dx+dy*dy<=r2 then out[#out+1]=e end
            end
        end
    end
    table.sort(out,function(a,b) return s.contactOrder[a.id]<s.contactOrder[b.id] end)
    s.contactQueries[key]=out
    return out
end

-- Unit direction vector; never returns nan for a zero vector.
function util.direction(x, y)
    local n = math.sqrt(x * x + y * y)
    if n < 1 then return 0, 0 end
    return x / n, y / n
end

function util.upper(s)
    return s and string.upper(s) or ""
end

-- Deterministic PRNG (xorshift32). math.random is not reproducible
-- across platforms per the multifile spec, so bots must roll their own.
local Rng = {}
Rng.__index = Rng

function util.rng(seed)
    local r = setmetatable({}, Rng)
    r.state = seed % 2147483647
    if r.state <= 0 then r.state = r.state + 2147483646 end
    return r
end

function Rng:next()
    -- Park-Miller minimal standard
    self.state = (self.state * 16807) % 2147483647
    return self.state
end

function Rng:range(n)
    -- integer in [1, n]
    return (self:next() % n) + 1
end

function Rng:float()
    return self:next() / 2147483647
end

util.Rng = Rng

return util
