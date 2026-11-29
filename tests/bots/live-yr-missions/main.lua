local stage, at, actor, post, initial = 0, 0
local function distance(a,b) return math.max(math.abs(a.x-b.x),math.abs(a.y-b.y)) end
return function(api)
  local now=api.frame()
  if not actor then
    for _,u in ipairs(api.units()) do if u.type=='MTNK' then actor=u.id; initial=u; break end end
  end
  local u=actor and api.unit(actor)
  if not u then return end
  local function send(kind, target)
    local r=api.order(kind,actor,target)
    if r then stage=stage+1; at=now; api.log(kind, actor, now); return r end
  end
  if stage==0 then return send('guard') end
  if now-at<95 then return end
  if stage==1 then
    api.log('held own post',initial.x,initial.y,u.x,u.y)
    for _,c in ipairs(api.terrain()) do
      if c.kind==0 and distance(u,c)==4 then post=c; return send('guard',c) end
    end
  elseif stage==2 then
    api.log('cell post observed',post.x,post.y,u.x,u.y)
    for _,t in ipairs(api.units()) do if t.id~=actor and t.type=='MTNK' then post=t; return send('guard',t.id) end end
  elseif stage==3 then
    api.log('object post observed',post.id,post.x,post.y,u.x,u.y)
    for _,t in ipairs(api.units()) do if t.id~=actor and t.id~=post.id and t.type=='MTNK' and distance(t,u)>2 then
      post=t; return send('move',t.id)
    end end
  elseif stage==4 then
    api.log('move endpoint',post.id,post.x,post.y,u.x,u.y)
    for _,e in ipairs(api.enemies()) do if e.type=='MTNK' then post=e; return send('attack_move',e.id) end end
  elseif stage==5 then
    local enemy=api.enemy(post.id)
    api.log('attack-move endpoint',u.x,u.y,post.health,enemy and enemy.health or -1)
    stage=6
  end
end
