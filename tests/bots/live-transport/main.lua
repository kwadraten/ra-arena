-- Exercise the stock sequence: board, repair a visibly damaged tank, unload.
-- Only after observing all three effects, sell the fixture's buildings to end the match.
local phase, sent, before = "build", -1000, 100
local structures = {"GAPOWR", "GAREFN", "GAPILE", "GAWEAP"}
local dockAttempt = false

return function(api)
    local frame=api.frame()
    assert(frame<11800 or phase=="done", "unfinished transport fixture: "..phase)
    if frame-sent<18 then return "wait" end
    local function issue(a)
        sent=frame
        return a.id
    end
    local function offer(kind, predicate)
        for _,a in ipairs(api.actions(kind)) do
            if not predicate or predicate(a) then return a end
        end
    end
    local own, queue, tanks, engineer, ifv = {}, {}, {}
    for _,b in ipairs(api.buildings()) do own[b.type]=true end
    for _,u in ipairs(api.units()) do
        if u.type=="FV" then ifv=u end
        if u.type=="ENGINEER" then engineer=u end
        if u.type=="MTNK" then tanks[#tanks+1]=u end
    end
    for _,p in ipairs(api.production()) do queue[p.type]=true end
    if phase=="build" then
        local a=offer("deploy",function(v) return v.type=="AMCV" end) or offer("place")
        if a then return issue(a) end
        for _,t in ipairs(structures) do
            if not own[t] and not queue[t] then
                a=offer("produce",function(v) return v.type==t end)
                if a then return issue(a) end
            end
        end
        if not engineer and not queue.ENGINEER then
            a=offer("produce",function(v) return v.type=="ENGINEER" end)
            if a then return issue(a) end
        end
        if not ifv and not queue.FV then
            a=offer("produce",function(v) return v.type=="FV" end)
            if a then return issue(a) end
        end
        if #tanks<2 and not queue.MTNK then
            a=offer("produce",function(v) return v.type=="MTNK" end)
            if a then return issue(a) end
        end
        if engineer and ifv and #tanks==2 then phase="board" end
    elseif phase=="board" then
        if ifv.mode=="repair" then
            assert(not engineer, "boarded engineer remains independently visible")
            phase="damage"
        elseif engineer then
            local a=offer("board",function(v) return v.unit==engineer.id and v.target==ifv.id end)
            if a then dockAttempt=false; return issue(a) end
            -- A freshly delivered IFV can remain over the factory apron.
            -- Move it to open ground once if the engine refuses boarding.
            if not dockAttempt then
                a=offer("move",function(v) return v.unit==ifv.id end)
                if a then dockAttempt=true; return issue(a) end
            end
        end
    elseif phase=="damage" then
        if tanks[2].health<90 then
            local a=offer("move",function(v) return v.unit==tanks[1].id end)
            if a then
                phase="repair"
                return issue(a)
            end
        elseif frame-sent>=120 then
            local a=offer("force_attack",function(v) return v.unit==tanks[1].id and v.target==tanks[2].id end)
            if a then return issue(a) end
        end
    elseif phase=="repair" then
        local a=offer("repair_vehicle",function(v) return v.unit==ifv.id and v.target==tanks[2].id end)
        if a then
            before=tanks[2].health
            phase="healing"
            return issue(a)
        end
    elseif phase=="healing" then
        if tanks[2].health>before then phase="unload"
        elseif frame-sent>120 then phase="repair" end
    elseif phase=="unload" then
        if ifv.mode~="repair" and engineer then
            phase="done"
        else
            local a=offer("unload",function(v) return v.unit==ifv.id end)
            if a then return issue(a) end
        end
    elseif phase=="done" then
        local a=offer("sell")
        if a then return issue(a) end
    end
    return "wait"
end
