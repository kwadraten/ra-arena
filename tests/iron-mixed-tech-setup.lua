-- Optional controlled prefix for a packed Iron, used by the live fixture.
-- Acquire the foreign yard and produce the stock combination via actual
-- offers. The unchanged tournament bot chooses boarding and engagement.
local capturedAt=-1000
local moved={}
local function setup(api)
    local have,queued={},{}
    for _,v in ipairs(api.buildings()) do have[v.type]=v end
    for _,v in ipairs(api.units()) do have[v.type]=v end
    for _,v in ipairs(api.production()) do queued[v.type]=true end
    if have.IVAN and have.FV then
        -- Stage on passable ground outside both factory exits. The policy
        -- still sees real board/unload/attack offers and chooses the gunner.
        for _,p in ipairs({{'FV',73,101},{'IVAN',72,101}}) do
            local v=have[p[1]]
            if (v.x-p[2])^2+(v.y-p[3])^2>9 then
                if api.frame()-(moved[v.id] or -1000)>100 then
                    local best,d
                    for _,a in ipairs(api.actions('move')) do if a.unit==v.id then
                        local n=(a.x-p[2])^2+(a.y-p[3])^2
                        if not d or n<d then best,d=a,n end
                    end end
                    if best then moved[v.id]=api.frame();return true,best.id end
                end
                return true,'wait'
            end
        end
        return false
    end
    for _,a in ipairs(api.actions('deploy')) do if a.type=='AMCV' then return true,a.id end end
    for _,a in ipairs(api.actions('place')) do return true,a.id end
    if not have.NACNST and have.ENGINEER and api.frame()-capturedAt>240 then
        for _,e in ipairs(api.neutral_buildings()) do if e.type=='NACNST' then
            for _,a in ipairs(api.actions('capture')) do if a.target==e.id and a.unit==have.ENGINEER.id then capturedAt=api.frame();return true,a.id end end
        end end
    end
    for _,t in ipairs({'GAPOWR','GAPILE','GAREFN','GAWEAP','FV','ENGINEER','NAHAND','NAREFN','NARADR','IVAN'}) do
        if not have[t] and not queued[t] and not (t=='ENGINEER' and have.NACNST) then
            for _,a in ipairs(api.actions('produce')) do if a.type==t then return true,a.id end end
        end
    end
    return true,'wait'
end
