#[path="gather.rs"] mod gather;
#[path="ranks.rs"] mod ranks;
pub(super) use ranks::Ranks;
use super::*;
use withdraw::{coordinates,vector,forward,shift};
use crate::brain::profiles::compensated;
type Id=(Ptr,u32);
type Slots=BTreeMap<Ptr,Pos>;
#[derive(Debug,Default,Clone)]
pub(super) struct Layout{
    escape:BTreeMap<Ptr,Vector>,leg:Option<f64>,best:Option<f64>,progress:Option<u32>,
    pending:Option<Regroup>,retry:u32,
    grid:Grid,screen_ready:bool,screens:HashSet<Id>,pub offsets:HashMap<Id,Vector>,
    hp:HashMap<Id,i32>,hits:HashMap<Id,u32>,support:Grid,cooldown:u32,

}
#[derive(Debug,Clone)]
struct Regroup{
    identity:HashSet<Id>,targets:Vec<Id>,slots:Slots,best:f64,progress:u32,
}
#[cfg(test)]
impl Layout{
    pub(super) fn readiness26_support(&mut self,units:&[&Object]){
        for (i,o)in units.iter().enumerate(){
            self.support.goals.insert(o.pointer_self,((29.5+(i%4)as f64*1.2)*256.,(19.5+(i/4)as f64*1.2)*256.));
            self.support.limits.insert(o.pointer_self,8.);
        }
    }
}
fn id(u:&Object)->Id{(u.pointer_self,u.unique_id)}
pub(super) fn width(count:usize)->usize{((count as f64*1.5).sqrt().ceil()as usize).clamp(2,7)}
pub(super) fn direction(team:&[&Object],target:&Object)->(Vector,Vector){
    let pos=origin(team);(pos,forward(pos,vector(raw(target))))
}
pub(super) fn along(p:Pos,origin:Vector,h:Vector)->f64{
    ((p.0 as f64-origin.0)*h.0+(p.1 as f64-origin.1)*h.1)/256.
}
fn side(p:Pos,origin:Vector,h:Vector)->f64{
    ((p.1 as f64-origin.1)*h.0-(p.0 as f64-origin.0)*h.1)/256.
}
fn bounds(a:impl Iterator<Item=f64>)->(f64,f64){a.fold((f64::INFINITY,f64::NEG_INFINITY),|(lo,hi),x|(lo.min(x),hi.max(x)))}
pub(super) fn spans(team:&[&Object],target:&Object)->Vector{
    let (from,h)=direction(team,target);
    let (a,b)=bounds(team.iter().map(|u|along(raw(u),from,h)));
    let (c,d)=bounds(team.iter().map(|u|side(raw(u),from,h)));
    (b-a,d-c)
}
fn stretched(team:&[&Object],target:&Object)->bool{
    if d(origin(team),raw(target))<1./256.{return false}
    let (depth,lateral)=spans(team,target);let cols=width(team.len());
    depth>2f64.max((team.len().div_ceil(cols)-1)as f64*1.2+1.)||lateral>2f64.max((cols-1)as f64*1.2+1.)
}
fn front(team:&[&Object],target:&Object,radius:f64)->Vector{
    let first=team.iter().min_by_key(|u|gap(raw(u),raw(target)).to_bits()).unwrap();
    let core:Vec<_>=team.iter().copied().filter(|u|gap(raw(u),raw(first))<=radius).collect();
    let (origin,h)=direction(&core,target);
    let lead=core.iter().map(|u|along(raw(u),origin,h)).fold(f64::NEG_INFINITY,f64::max);
    shift(origin,h,lead)
}
fn contact_target<'a>(team:&[&Object],foes:&[&'a Object])->&'a Object{
    *foes.iter().min_by_key(|t|team.iter().map(|u|gap(raw(u),raw(t)).to_bits()).min()).unwrap()
}
fn screen_formed(team:&[&Object],dogs:&[&Object],target:&Object)->bool{
    if dogs.is_empty(){return true}
    let (pos,h)=direction(team,target);
    let edges=bounds(team.iter().map(|u|side(raw(u),pos,h)));let extra=1.5f64.max(0.35*(dogs.len()-1)as f64);
    let lead=team.iter().map(|u|along(raw(u),pos,h)).fold(f64::NEG_INFINITY,f64::max);
    dogs.iter().filter(|u|along(raw(u),pos,h)>=lead+0.35&&
        (edges.0-extra..=edges.1+extra).contains(&side(raw(u),pos,h))).count()>=team.len().min(dogs.len())
}
fn actual(v:&View,u:&Object)->bool{
    matches!(u.current_mission,1|2|5|11)&&(u.current_mission==1||u.opportunity_fire)&&enemy(v,u.target_object).is_some_and(|t|v.in_range(u,t))
}
pub(super) fn anti_infantry(v:&View,t:&Object)->bool{
    let name=|o:&Object|v.w.behavior(v.w.name(o));
    matches!(name(t),"DESO"|"VIRUS"|"SNIPE"|"GHOST"|"TANY") ||
        v.snap.crews.get(&t.pointer_self).is_some_and(|crew|crew.iter().any(|u|
            matches!(name(u),"DESO"|"VIRUS"|"SNIPE") ||
            matches!(name(t),"FV"|"BFRT")&&matches!(name(u),"GHOST"|"TANY")))
}
pub(super) fn killer_range(v:&View,t:&Object)->f64{
    let r=v.snap.crews.get(&t.pointer_self).into_iter().flatten().map(|o|radius(v,o))
        .fold(radius(v,t).max(5.),f64::max);
    r+number_setting(v,"AvoidMargin",3.)
}
fn margin(v:&View,ctx:&contact::Awareness,t:&Object,p:Vector)->f64{
    let Some(&(old,a))=ctx.previous.get(&t.pointer_self)else{return 0.5};
    let elapsed=v.f.saturating_sub(old);let b=raw(t);let length=d(p,b);
    if !(1..=180).contains(&elapsed)||length<=0.{return 0.5}
    let dx=(b.0-a.0)as f64/elapsed as f64;let dy=(b.1-a.1)as f64/elapsed as f64;
    let closing=((dx*(p.0-b.0 as f64)+dy*(p.1-b.1 as f64))/(length*256.*256.)).clamp(0.,0.3);
    let horizon=number_setting(v,"EncounterRecheckFrames",12.).max((elapsed+12).min(60)as f64);
    0.5+number_setting(v,"AvoidMargin",3.).min(closing*horizon)
}
pub(super) fn weapon(v:&View,t:&Object,u:&Object)->Option<f64>{
    let arms=v.eligible(t,u);
    (!arms.is_empty()).then(||arms.iter().map(|a|a.range).fold(0.,f64::max))
}
fn secure(v:&View,ctx:&contact::Awareness,u:&Object,q:Pos,threats:&[&Object],cover:&Exposure)->bool{
    safe(v,ctx,u,vector(q),threats,cover)
}
// Compare the same padded 8-cell buckets as the reference circle index.
// A point lookup over a borrowed slice keeps input order and no stale pointers.
fn possible(v:&View,t:&Object,bucket:Vector,margin:f64)->bool{
    let mut reach=0.0_f64;
    if let Some(profile)=v.w.profile(t){
        for w in &profile.weapons{
            if !w.range.is_finite(){return true}
            reach=reach.max(w.range);
        }
    }
    let extent=(reach+margin)*256.;
    let bounds=|x:i32|(((x as f64-extent)/2048.).floor()-1.,((x as f64+extent)/2048.).floor()+1.);
    let (x,y)=raw(t);
    let (l,r)=bounds(x);let (a,b)=bounds(y);
    (r-l+1.)*(b-a+1.)>256.||(l<=bucket.0&&bucket.0<=r&&a<=bucket.1&&bucket.1<=b)
}
pub(super) fn safe(v:&View,ctx:&contact::Awareness,u:&Object,q:Vector,threats:&[&Object],cover:&Exposure)->bool{
    if !cover.clear(q){return false}
    if threats.is_empty(){return true}
    let tank=matches!(role(v,u),"T1TANK"|"YURITANK"|"DOGTANK"|"SHOUREN");
    let filter=if threats.len()>8&&q.0.is_finite()&&q.1.is_finite(){
        let extra=if tank{number_setting(v,"AvoidMargin",3.)}else{1.};
        extra.is_finite().then(||(((q.0/2048.).floor(),(q.1/2048.).floor()),0.5+extra.max(0.)))
    }else{None};
    threats.iter().all(|&t|{
        if let Some((bucket,upper))=filter{if !possible(v,t,bucket,upper){return true}}
        let m=if tank{margin(v,ctx,t,q)}else{1.5};
        weapon(v,t,u).is_none_or(|r|d(q,raw(t))>r+m)
    })
}
fn surrounding<'a>(v:&View<'a>,team:&[&Object])->Vec<&'a Object>{
    let trigger=number_setting(v,"FormationTriggerMargin",6.);
    v.enemy.iter().copied().filter(|t|{
        let upper=radius(v,t)+trigger;
        team.iter().any(|u|{let d=gap(raw(u),raw(t));d<=upper&&weapon(v,t,u).is_some_and(|r|d<=r+trigger)})
    }).collect()
}
fn committed(g:&contact::Gathering,team:&[&Object],foes:&[&Object])->bool{
    g.ready&&team.iter().any(|u|g.body.contains(&id(u)))&&foes.iter().any(|t|g.keys.contains(&id(t)))
}
pub(super) fn formed(v:&View,ctx:&contact::Awareness,team:&[&Object],foes:&[&Object])->bool{
    contact::cohesive(v,team,true)&&(team.len()<tank_minimum(v)||
        ctx.formations.values().any(|g|committed(g,team,foes)&&team.iter().all(|u|g.body.contains(&id(u))))||
        !stretched(team,contact_target(team,foes)))
}
pub(super) type BodyForecasts=HashMap<[Vec<Ptr>;2],bool>;
fn independent<'a>(v:&View<'a>,ctx:&contact::Awareness,cache:&mut BodyForecasts,team:&[&'a Object],foes:&[&'a Object])->Result<bool>{
    if foes.is_empty()||!contact::cohesive(v,team,true){return Ok(false)}
    if team.len()>=tank_minimum(v){
        let from=origin(team);let t=foes.iter().min_by_key(|t|d(from,raw(t)).to_bits()).unwrap();
        let (depth,frontage)=spans(team,t);let screen=number_setting(v,"ScreenDistance",2.);
        if depth>screen&&frontage<screen.min(depth/2.){return Ok(false)}
    }
    let mut hostile=foes.to_vec();
    hostile.extend(v.enemy.iter().copied().filter(|t|!foes.iter().any(|p|id(p)==id(t))&&team.iter().any(|u|
        gap(raw(u),raw(t))<=number_setting(v,"EncounterRadius",12.)&&!v.eligible(t,u).is_empty())));
    if !hostile.iter().any(|t|team.iter().any(|u|!v.eligible(t,u).is_empty())){return Ok(true)}
    // The early protection pass and the final screen may ask about the same
    // body. Keep the unescorted verdict only for this planning turn.
    let key=[team,&hostile[..]].map(|side|{
        let mut ids:Vec<_>=side.iter().map(|u|u.pointer_self).collect();
        ids.sort_unstable();ids
    });
    if let Some(&ready)=cache.get(&key){return Ok(ready)}
    let ready=contact::compare(v,ctx,team,&hostile,true,true,None)?.is_some_and(|grade|grade>=1);
    cache.insert(key,ready);
    Ok(ready)
}
impl Director{
    fn dogs<'a>(&self,v:&View<'a>,s:&Squad,team:&[&Object],out:&Actions,free:bool)->Vec<&'a Object>{
        let danger:Vec<_>=v.enemy.iter().copied().filter(|t|anti_infantry(v,t))
            .map(|t|(raw(t),killer_range(v,t))).collect();
        let limit=number_setting(v,"FormationRadius",8.);
        interrupt::available(v,&self.awareness.owners,&self.awareness.excluded).into_iter().filter(|&u|{
            let p=u.pointer_self;
            role(v,u)=="DOGTANK"&&self.followers.get(&p).map_or(free,|&k|k==s.id)&&!out.get(&p).is_some_and(|a|a.safety)&&
                !danger.iter().any(|&(a,r)|gap(raw(u),a)<=r)&&(free||!actual(v,u))&&
                team.iter().any(|o|gap(raw(u),raw(o))<=limit&&
                    (active_role(v,u)!="NESTDOGMOV"||active_role(v,o)=="NESTMOV")&&march::distance(v,u,raw(o),0.,limit)<=limit)
        }).collect()
    }
    pub(super) fn protect<'a>(&mut self,v:&View<'a>,out:&mut Actions)->Result<()>{
        for i in 0..self.roster.squads.len(){
            let s=&self.roster.squads[i];
            if s.retreat||s.state.released{continue}
            let Some(e)=s.state.battle.as_ref().filter(|e|e.fight)else{continue};
            let team:Vec<_>=body(v,s,&self.awareness.priority).into_iter().filter(|u|!s.rear.contains(&u.pointer_self)&&
                !self.awareness.excluded.contains(&u.pointer_self)&&matches!(role(v,u),"T1TANK"|"YURITANK")).collect();
            if team.len()<2||team.iter().any(|u|out.get(&u.pointer_self).is_some_and(|a|a.safety)){continue}
            let foes=contact::opponents(v,Some(e));if foes.is_empty(){continue}
            if !s.state.escape&&clash::press(v,&team,&foes,e.grade){continue}
            let settled=formed(v,&self.awareness,&team,&foes);
            if !s.state.escape&&self.awareness.formations.get(&s.id).is_some_and(|g|committed(g,&team,&foes))&&(e.engaged||settled){continue}
            let dogs=self.dogs(v,s,&team,out,false);let target=contact_target(&team,&foes);
            let ready=independent(v,&self.awareness,&mut self.body_forecasts,&team,&foes)?||settled&&screen_formed(&team,&dogs,target);
            self.protect_body(v,i,&team,&foes,&dogs,target,ready,out);
        }
        Ok(())
    }
    fn protect_body<'a>(&mut self,v:&View<'a>,i:usize,team:&[&'a Object],foes:&[&'a Object],
                        dogs:&[&'a Object],target:&Object,ready:bool,out:&mut Actions)->bool{
        let threats=surrounding(v,team);
        let exposed=team.iter().any(|&u|!secure(v,&self.awareness,u,raw(u),&threats,&Exposure::new(v,u)));
        let s=&mut self.roster.squads[i];
        let layout=&mut s.state.layout;
        let reason="T1TANK:formation point under fire";
        if !layout.escape.is_empty(){
            for &u in team{
                if let Some(g)=self.fallback.goals.get(&u.pointer_self).filter(|g|g.0==u.unique_id&&g.1==reason){layout.escape.insert(u.pointer_self,g.2);}
            }
            let remaining=|u:&Object|layout.escape.get(&u.pointer_self).map_or(0.,|&g|d(g,raw(u)));
            let total=compensated(team.iter().map(|u|remaining(u)));
            if total<layout.best.unwrap_or(f64::INFINITY)-0.25{layout.best=Some(total);layout.progress=Some(v.f);}
            let arrived=team.iter().all(|u|remaining(u)<=1.);
            let stalled=v.f.saturating_sub(layout.progress.unwrap_or(v.f))>=elapsed_frames(2.*formation_wait(v));
            if !exposed&&(arrived||ready||stalled){
                layout.escape.clear();layout.leg=None;layout.progress=None;layout.best=None;s.state.escape=false;
                if s.state.exit.path.as_ref().is_some_and(|l|l.reason==reason){s.state.exit.path=None;}
                for u in team{
                    if self.fallback.goals.get(&u.pointer_self).is_some_and(|g|g.1==reason){self.fallback.goals.remove(&u.pointer_self);}
                }
            }
        }
        let escaping=!layout.escape.is_empty();
        if !escaping&&(ready||!exposed){return false}
        layout.grid.goals.clear();layout.grid.blocked=false;layout.grid.pivot=None;
        layout.screen_ready=false;
        layout.hp=team.iter().map(|u|(id(u),u.health)).collect();
        let entry=self.awareness.formations.entry(s.id).or_default();
        entry.tank_body=true;entry.assembling=true;entry.ready=false;
        entry.body=team.iter().map(|u|id(u)).collect();entry.keys=s.state.battle.as_ref().unwrap().targets.iter().map(|(&p,&id)|(p,id)).collect();
        let pos=front(team,target,number_setting(v,"FormationRadius",8.));
        let enemies=if threats.is_empty(){foes}else{&threats};
        let leg=*layout.leg.get_or_insert_with(||enemies.iter().map(|o|
            radius(v,o)+number_setting(v,"AvoidMargin",3.)-d(pos,raw(o))+1.).fold(0.,f64::max)
            .min(number_setting(v,"RetreatDistance",8.)).max(4.));
        self.fallback.group(v,s,team,enemies,reason,escaping,Some(leg),Some(pos),out);
        s.state.escape=true;
        s.state.layout.escape=team.iter().map(|u|{
            let p=u.pointer_self;
            let dest=out.get(&p).and_then(|o|o.precise.as_ref().filter(|_|matches!(o.step,Step::Move{..}))).map_or(vector(raw(u)),|a|a.0);
            (p,dest)
        }).collect();
        for &u in dogs{self.escort(v,i,u,"DOGTANK",out);}
        true
    }
}

fn body_slots<'a>(v:&View<'a>,ctx:&contact::Awareness,team:&[&'a Object],anchor:Vector,target:&Object,enemies:&[&Object],
                  blocked:&HashSet<Pos>,failed:&HashSet<(Ptr,Pos)>,from:Vector)->Option<Slots>{
    let h=forward(from,vector(raw(target)));
    let cols=width(team.len());let rows=team.len().div_ceil(cols);
    let radius=(cols.max(rows)as f64*1.2).ceil()as i32+1;
    let mut order=team.to_vec();
    order.sort_by(|a,b|side(raw(a),from,h).total_cmp(&side(raw(b),from,h)).then(a.pointer_self.cmp(&b.pointer_self)));
    for off in [0.,-0.5,0.5]{
        let pivot=shift(anchor,(-h.1,h.0),off);
        let (x,y)=road::cell(coordinates(pivot));let mut points=vec![];
        for i in x-radius..=x+radius{for j in y-radius..=y+radius{
            let p=mid((i,j));let ahead=along(p,pivot,h);let wide=side(p,pivot,h);
            if ahead>=-((rows-1)as f64)*1.2-0.6&&ahead<=0.6&&wide.abs()<=(cols-1)as f64*0.6+0.5&&along(p,from,h)<= -0.5{points.push(p);}
        }}
        let mut slots=Slots::new();
        for &u in &order{
            let t=Exposure::new(v,u);
            points.sort_by_key(|&p|((gap(raw(u),p)+0.2*d(pivot,p)).to_bits(),p));
            let Some(i)=points.iter().position(|&p|{
                let cell=road::cell(p);
                !v.w.trees.contains(&cell)&&!failed.contains(&(u.pointer_self,cell))&&march::allowed(v,cell,march::domain(v,u))&&
                    secure(v,ctx,u,p,enemies,&t)&&(blocked.is_empty()||march::direct(v,u,p,blocked))&&march::distance(v,u,p,0.,f64::INFINITY).is_finite()
            })else{break};
            slots.insert(u.pointer_self,points.remove(i));
        }
        if slots.len()!=team.len(){continue}
        let arrived:Vec<_>=team.iter().map(|&&ref u|{
            let mut a=u.clone();let q=slots[&a.pointer_self];let p=a.coordinates.get_or_insert_default();p.x=q.0;p.y=q.1;a
        }).collect();
        let units:Vec<_>=arrived.iter().collect();
        if contact::cohesive(v,&units,true)&&!stretched(&units,target){return Some(slots)}
    }
    None
}
impl Director{
    pub(super) fn propose<'a>(&mut self,v:&View<'a>,i:usize,team:&[&'a Object],e:&contact::Encounter,
                foes:&[&'a Object],all:&Members,out:&mut Actions)->Result<bool>{
        let s=&self.roster.squads[i];
        if foes.is_empty()||v.f<s.state.layout.retry{return Ok(false)}
        let exposed=team.iter().filter(|u|foes.iter().any(|t|v.in_range(t,u))).count();
        if exposed>=team.len().div_ceil(3).max(3){return Ok(false)}
        let candidates:Vec<_>=body(v,s,&self.awareness.priority).into_iter().filter(|u|!self.awareness.excluded.contains(&u.pointer_self)&&
            !out.get(&u.pointer_self).is_some_and(|a|a.safety)).collect();
        if candidates.len()<3{return Ok(false)}
        let from=origin(&candidates);let anchor=raw(candidates.iter().min_by_key(|u|(d(from,raw(u)).to_bits(),u.pointer_self)).unwrap());
        let r=number_setting(v,"FormationRadius",8.)*4.;
        let core:Vec<_>=candidates.iter().copied().filter(|u|gap(raw(u),anchor)<=r&&march::distance(v,u,anchor,0.,r)<=r).collect();
        let known=core.iter().filter(|u|e.ours.contains(&u.pointer_self)).count();
        if core.len()<=2.max(known)||!ready(core.iter().filter_map(|u|all.get(&u.pointer_self)))||contact::cohesive(v,&core,true){return Ok(false)}
        let threats=contact::defenders(v,&self.awareness,foes);let mut force=core.clone();
        force.extend(self.dogs(v,s,&core,out,true));
        if !contact::compare(v,&self.awareness,&force,&threats,true,false,None)?.is_some_and(|n|n>=0){return Ok(false)}
        let t=foes.iter().min_by_key(|u|gap(anchor,raw(u)).to_bits()).unwrap();
        let empty=HashSet::new();let mask=if matches!(s.state.task,Assignment::Far|Assignment::Direction){&s.state.route.forbidden}else{&empty};
        let Some(slots)=body_slots(v,&self.awareness,&core,vector(anchor),t,&threats,mask,&HashSet::new(),vector(anchor))else{return Ok(false)};
        let s=&mut self.roster.squads[i];
        s.state.layout.pending=Some(Regroup{identity:core.iter().map(|u|id(u)).collect(),targets:threats.iter().map(|t|id(t)).collect(),slots,best:f64::INFINITY,progress:v.f});
        s.rear.extend(candidates.iter().filter(|u|!core.iter().any(|p|id(p)==id(u))).map(|u|u.pointer_self));
        s.state.regroup=true;self.awareness.formations.remove(&s.id);
        Ok(self.continue_regroup(v,i,out))
    }
    pub(super) fn continue_regroup<'a>(&mut self,v:&View<'a>,i:usize,out:&mut Actions)->bool{
        let s=&mut self.roster.squads[i];
        let Some(mut state)=s.state.layout.pending.take()else{return false};
        let units=body(v,s,&self.awareness.priority);
        let team:Vec<_>=units.iter().copied().filter(|u|state.identity.contains(&id(u))).collect();
        let wait=formation_wait(v);
        let old=s.state.layout.retry;s.state.layout.retry=deadline(v.f,wait);s.state.regroup=false;
        if team.len()!=state.identity.len()||!state.targets.iter().any(|&(p,k)|enemy(v,p).is_some_and(|t|t.unique_id==k)){return false}
        let threats:Vec<_>=v.enemy.iter().copied().filter(|t|team.iter().any(|u|gap(raw(u),raw(t))<=32.&&!v.eligible(t,u).is_empty())).collect();
        let mut costs=vec![];
        for &u in &team{
            let p=state.slots[&u.pointer_self];
            let t=Exposure::new(v,u);
            if v.w.trees.contains(&road::cell(p))||!secure(v,&self.awareness,u,p,&threats,&t)||!t.rad_segment(p,p){return false}
            costs.push(march::distance(v,u,p,0.5,f64::INFINITY));
        }
        let total=compensated(costs.iter().copied());
        if !total.is_finite(){return false}
        if total<state.best-0.5{state.best=total;state.progress=v.f;}
        if v.f.saturating_sub(state.progress)>=elapsed_frames(2.*wait){return false}
        if contact::cohesive(v,&team,true){
            s.state.battle=None;s.state.encounter=false;s.state.engaged=false;s.launched=true;
            for u in team{s.rear.remove(&u.pointer_self);}
            s.state.commitment=Some(contact::Commitment{frame:v.f,targets:state.targets.iter().map(|p|p.0).collect(),
                targets_uid:state.targets.into_iter().collect(),identity:state.identity});
            return false
        }
        let mut orders=vec![];
        for (&u,cost)in team.iter().zip(costs){
            if out.get(&u.pointer_self).is_some_and(|a|a.safety){continue}
            let goal=state.slots[&u.pointer_self];let a=raw(u);let t=Exposure::new(v,u);
            let geometry=withdraw::Geometry::new(v,u,&threats);
            let safe=|a,b|geometry.mobile(vector(b))&&t.segment(a,b)&&t.rad_segment(a,b);
            let valid=|q|march::direct_to(v,u,vector(q),None)&&safe(a,q);
            let target=if valid(goal){goal}else{
                let path=march::detour(v,u,goal,0.5,&HashSet::new(),&[],None,12000,cost+8.,safe);
                let Some(p)=path.into_iter().flatten().rev().find(|&p|valid(p))else{return false};p
            };
            orders.push((u,target));
        }
        for (u,p)in orders{
            let mut a=Action::direct(Purpose::Assemble,Step::toward(u,p,0.5,false,0.),0,"T1TANK:regroup contact");
            a.squad=s.id;a.safety=true;a.escaping=true;out.insert(u.pointer_self,a);
        }
        s.state.layout.pending=Some(state);s.state.regroup=true;s.state.layout.retry=old;
        for u in units{
            if !team.iter().any(|p|id(p)==id(u))&&!out.contains_key(&u.pointer_self){self.reinforce(v,i,u,&team,out);}
        }
        true
    }
    pub(super) fn accept(&mut self,v:&View,i:usize,team:&[&Object],e:&contact::Encounter,foes:&[&Object]){
        let s=&self.roster.squads[i];
        let Some(credit)=s.state.commitment.as_ref()else{return};
        if v.f.saturating_sub(credit.frame)>600||!e.fight||e.checked!=v.f||team.is_empty()||
            !team.iter().any(|u|credit.identity.contains(&id(u)))||!team.iter().all(|u|e.ours.contains(&u.pointer_self))||
            !contact::cohesive(v,team,true)||!e.targets.iter().any(|(&p,&k)|credit.targets_uid.contains(&(p,k))){return}
        let g=self.awareness.formations.entry(s.id).or_default();
        if committed(g,team,foes)&&team.iter().all(|u|g.body.contains(&id(u))){return}
        *g=contact::Gathering{tank_body:true,ready:true,body:team.iter().map(|u|id(u)).collect(),
            keys:e.targets.iter().map(|(&p,&k)|(p,k)).collect(),..Default::default()};
    }
}

type Goals=BTreeMap<Ptr,Vector>;
type Denied=HashSet<(Ptr,Pos)>;
#[derive(Default,Clone,Debug)]
struct Grid{
    goals:Goals,limits:HashMap<Ptr,f64>,failed:Denied,retry:HashMap<(Ptr,Pos),u32>,revision:u64,
    pivot:Option<Vector>,best:Option<f64>,progress:u32,until:u32,blocked:bool,step:bool,
}
fn clear(v:&View,u:&Object,p:Vector,forbidden:&HashSet<Pos>,failed:&Denied)->bool{
    let q=road::cell(coordinates(p));
    !v.w.trees.contains(&q)&&!failed.contains(&(u.pointer_self,q))&&(forbidden.is_empty()||march::direct_to(v,u,p,Some(forbidden)))
}
pub(super) fn rows(from:Vector,h:Vector,amount:usize,width:usize,pitch:f64,lead:f64)->Vec<Vector>{
    (0..amount).map(|i|{
        let (row,col)=(i/width,i%width);let n=width.min(amount-row*width);
        let lateral=(col as f64-(n as f64-1.)/2.)*pitch;let ahead=lead-row as f64*pitch;
        (from.0+256.*(h.0*ahead-h.1*lateral),from.1+256.*(h.1*ahead+h.0*lateral))
    }).collect()
}
fn lane<'a>(v:&View<'a>,ctx:&contact::Awareness,team:&[&'a Object],anchor:Vector,target:&Object,foes:&[&Object],
            blocked:&HashSet<Pos>,failed:&Denied)->Option<Goals>{
    let (start,h)=direction(team,target);
    let h=if d(start,raw(target))>1./256.{h}else{(1.,0.)};
    let mut points=rows(anchor,h,team.len(),((team.len()as f64).sqrt().ceil()as usize).clamp(2,4),1.2,0.);
    let mut ordered=team.to_vec();ordered.sort_by_key(|u|d(anchor,raw(u)).to_bits());
    let mut goals=Goals::new();
    for u in ordered{
        let t=Exposure::new(v,u);
        let valid=|p|clear(v,u,p,blocked,failed)&&secure(v,ctx,u,coordinates(p),foes,&t)&&march::vector_distance(v,u,p,0.,f64::INFINITY).is_finite();
        let best=points.iter().enumerate().filter(|&(_,p)|march::allowed(v,road::cell(coordinates(*p)),march::domain(v,u))&&valid(*p))
             .min_by_key(|(_,p)|d(**p,raw(u)).to_bits()).map(|(i,_)|i);
        let goal=if let Some(i)=best{points.remove(i)}else if valid(anchor){anchor}else{return None};
        goals.insert(u.pointer_self,goal);
    }
    Some(goals)
}
pub(super) fn centered<'a>(v:&View<'a>,ctx:&contact::Awareness,team:&[&'a Object],target:&Object,foes:&[&Object])->Option<Goals>{
    let (from,h)=direction(team,target);if d(from,raw(target))<1./256.||!stretched(team,target){return None}
    let projections=bounds(team.iter().map(|u|along(raw(u),from,h)));
    let mut lead=(projections.0+projections.1)/2.;
    let q=coordinates(shift(from,h,lead+0.75));
    if team.iter().any(|&u|!secure(v,ctx,u,q,foes,&Exposure::new(v,u))){lead-=1.5;}
    let mut points=rows(from,h,team.len(),width(team.len()),1.2,lead);
    let mut ordered=team.to_vec();ordered.sort_by(|a,b|along(raw(b),from,h).total_cmp(&along(raw(a),from,h)).then(a.pointer_self.cmp(&b.pointer_self)));
    let mut goals=Goals::new();
    for u in ordered{
        let t=Exposure::new(v,u);
        let pick=points.iter().enumerate().filter(|&(_,&p)|{
            let len=d(p,raw(u));
            len<=number_setting(v,"FormationRadius",8.)&&secure(v,ctx,u,coordinates(p),foes,&t)&&
            march::vector_distance(v,u,p,0.,len+1.)<=len+1.&&goals.values().all(|&q|withdraw::length(p,q)>0.5)
        }).min_by_key(|(_,p)|d(**p,raw(u)).to_bits()).map(|(i,_)|i)?;
        goals.insert(u.pointer_self,points.remove(pick));
    }
    team.iter().any(|u|d(goals[&u.pointer_self],raw(u))>1.4).then_some(goals)
}
fn rally<'a>(v:&View<'a>,ctx:&contact::Awareness,team:&[&'a Object],target:&Object,foes:&[&Object],
             blocked:&HashSet<Pos>,failed:&Denied,pos:Option<Vector>)->Option<Goals>{
    let radius=number_setting(v,"FormationRadius",8.);
    if team.iter().any(|u|team.iter().any(|t|gap(raw(u),raw(t))>radius)){
        let first=*team.iter().min_by_key(|o|gap(raw(o),raw(target)).to_bits())?;
        let last=*team.iter().min_by_key(|o|Reverse(gap(raw(o),raw(target)).to_bits()))?;
        if gap(raw(first),raw(last))>radius{
            if let Some(slots)=lane(v,ctx,team,origin(&[first,last]),target,foes,blocked,failed){
                if team.iter().all(|&u|{let t=Exposure::new(v,u);let p=coordinates(slots[&u.pointer_self]);t.segment(raw(u),p)&&t.rad_segment(raw(u),p)}){return Some(slots)}
            }
        }
        let from=pos.unwrap_or_else(||front(team,target,radius));let h=forward(from,vector(raw(target)));
        for back in [1.5,2.5,3.5,5.5,8.]{
            if back>=5.5&&(blocked.is_empty()||back>radius){continue}
            if let Some(slots)=body_slots(v,ctx,team,shift(from,h,-back),target,foes,blocked,failed,from){
                return Some(slots.into_iter().map(|(p,q)|(p,vector(q))).collect())
            }
        }
        return None
    }
    let from=origin(team);
    if team.len()==2{if let Some(g)=lane(v,ctx,team,from,target,foes,blocked,failed){return Some(g)}}
    if let Some(g)=centered(v,ctx,team,target,foes){
        if team.iter().all(|u|clear(v,u,g[&u.pointer_self],blocked,failed)){return Some(g)}
    }
    let mut sorted=team.to_vec();sorted.sort_by_key(|u|d(from,raw(u)).to_bits());
    let threats:Vec<_>=foes.iter().map(|&t|(t,super::radius(v,t)+0.5)).collect();
    let goal=withdraw::safe_point(v,sorted[0],from,&threats,0.,f64::INFINITY);
    std::iter::once(goal).chain(sorted.into_iter().map(|u|vector(raw(u)))).find_map(|q|lane(v,ctx,team,q,target,foes,blocked,failed))
}
fn unknown(v:&View,o:&Object)->bool{
    let Some(profile)=v.w.profile(o)else{return true};
    v.w.catalog.section(v.w.name(o)).is_some_and(|row|row.iter().any(|(k,t)|{
        let lower=k.to_ascii_lowercase();let m=lower.strip_prefix("elite").unwrap_or(&lower);
        let weapon=matches!(m,"primary"|"secondary")||m.strip_prefix("weapon").is_some_and(|a|!a.is_empty()&&a.bytes().all(|b|b.is_ascii_digit()));
        weapon&&!t.trim().is_empty()&&!t.trim().eq_ignore_ascii_case("none")&&!profile.weapons.iter().any(|a|a.name.eq_ignore_ascii_case(t.trim()))
    }))
}
fn unopposed(v:&View,team:&[&Object],foes:&[&Object],e:&contact::Encounter,out:&Actions)->bool{
    if foes.iter().any(|t|t.object_type!=6||unknown(v,t)||v.w.profile(t).is_none_or(|p|!p.weapons.is_empty())){return false}
    let mut points:Vec<_>=team.iter().chain(foes).map(|o|vector(raw(o))).collect();
    for u in team{
        if let Some(Action{step:Step::Move{goal,stop,..},..})=out.get(&u.pointer_self){points.push(super::super::timing::approach_point(raw(u),*goal,*stop));}
    }
    for &t in &v.enemy{
        let profile=v.w.profile(t);let unknown=unknown(v,t);
        if !unknown&&profile.as_ref().is_some_and(|p|p.weapons.is_empty()){continue}
        let pos=if t.object_type==6{v.w.catalog.origin(t,v.w.name(t))}else{raw(t)};
        let reach=if profile.is_some_and(|p|p.weapons.iter().any(|a|a.range<0.)){f64::INFINITY}else{radius(v,t)};
        let radius=number_setting(v,"EncounterRadius",12.).max(number_setting(v,"ReinforcementRadius",12.)).max(reach+number_setting(v,"FormationTriggerMargin",6.));
        if !e.theirs.contains(&t.pointer_self)&&points.iter().all(|&p|d(p,pos)>radius){continue}
        if unknown||team.iter().any(|u|!v.eligible(t,u).is_empty()){return false}
    }
    true
}
impl Action {
    pub(super) fn formation_slot(&mut self,mode:&str,goal:Vector,max:f64,reached:bool) {
        self.target=0;
        self.precise=(!reached).then_some((goal,vec![]));
        self.reason.push_str(&format!(":formation {mode}"));
        if reached {
            // A reversing magnetron can enter formation with attack-move set.
            // Dispatch gives these flags priority over the step. A unit that
            // is already in position has no route to validate or send.
            self.limits.paused_range=max;
            self.limits.attack_move=false;
            self.limits.pressure=false;
            self.limits.crush=false;
            self.step=Step::Hold;
        } else {
            self.step=Step::Move{goal:coordinates(goal),exact:false,stop:0.,max,alternatives:vec![]};
        }
    }
}
impl Grid{
    fn issue(&mut self,v:&View,team:&[&Object],mode:&str,out:&mut Actions){
        for &u in team{
            let ptr=u.pointer_self;let goal=self.goals[&ptr];let q=coordinates(goal);
            let dist=d(goal,raw(u));let reached=dist<=0.7||role(v,u)=="DOGTANK"&&matches!(u.current_mission,0|5|13)&&point(u)==road::cell(q);
            let max=*self.limits.entry(ptr).or_insert_with(||if mode=="support"{dist+1.}else{
                (number_setting(v,"FormationRadius",8.)+2.).max(march::vector_distance(v,u,goal,0.,f64::INFINITY)+3.)
            });
            let Some(a)=out.get_mut(&ptr)else{continue};
            a.formation_slot(mode,goal,max,reached);
        }
    }
}

pub(super) fn support_path<'a>(v:&View<'a>,ctx:&contact::Awareness,u:&'a Object,goal:Vector,blocked:&HashSet<Pos>)->bool{
    let pos=raw(u);let q=coordinates(goal);let t=Exposure::new(v,u);
    if d(goal,pos)>number_setting(v,"FormationRadius",8.)||!secure(v,ctx,u,pos,&v.enemy,&t)||!secure(v,ctx,u,q,&v.enemy,&t)
        ||!t.segment(pos,q)||!march::direct_to(v,u,goal,Some(blocked)){return false}
    let a=vector(pos);let dx=goal.0-a.0;let dy=goal.1-a.1;let den=dx*dx+dy*dy;
    let at=|ratio:f64|coordinates((a.0+dx*ratio,a.1+dy*ratio));
    for &o in &v.enemy{
        if o.object_type==6{continue}
        let p=raw(o);let ratio=if den==0.{0.}else{(((p.0-pos.0)as f64*dx+(p.1-pos.1)as f64*dy)/den).clamp(0.,1.)};
        if !secure(v,ctx,u,at(ratio),&[o],&t){return false}
    }
    let steps=(d(goal,pos)*3.).ceil().max(1.)as usize;
    (0..=steps).all(|i|!v.w.trees.contains(&road::cell(at(i as f64/steps as f64))))
}
fn finish(v:&View,l:&mut Layout,g:&mut contact::Gathering){
    l.support=Grid::default();g.until=0;g.support.clear();l.cooldown=deadline(v.f,number_setting(v,"FormationCooldownFrames",180.));
}
fn support<'a>(v:&View<'a>,ctx:&contact::Awareness,l:&mut Layout,g:&mut contact::Gathering,team:&[&'a Object],target:&Object,
               blocked:&HashSet<Pos>,out:&mut Actions){
    let until=deadline(v.f,number_setting(v,"FormationCooldownFrames",180.));
    l.hits.retain(|key,end|*end>v.f&&team.iter().any(|u|id(u)==*key));
    for &u in team{if l.hp.get(&id(u)).is_some_and(|&old|u.health<old){l.hits.insert(id(u),until);}}
    if team.len()<tank_minimum(v){
        if !g.support.is_empty(){finish(v,l,g);}return
    }
    if g.support.is_empty()&&(v.f<l.cooldown||!stretched(team,target)){return}
    let safe:Vec<_>=team.iter().copied().filter(|&u|out.get(&u.pointer_self).is_some_and(|a|!a.safety&&matches!(a.step,Step::Move{..}))&&
        !l.hits.contains_key(&id(u))&&!actual(v,u)&&!v.enemy.iter().any(|t|v.in_range(u,t))&&secure(v,ctx,u,raw(u),&v.enemy,&Exposure::new(v,u))).collect();
    let forming:Vec<_>;
    if !g.support.is_empty(){
        forming=safe.into_iter().filter(|u|g.support.contains(&id(u))).collect();
        if forming.len()!=g.support.len()||v.f>=g.until||!stretched(&forming,target)||forming.iter().any(|u|
            !support_path(v,ctx,u,l.support.goals[&u.pointer_self],blocked)){finish(v,l,g);return}
    }else{
        if safe.len()<3{return}
        let lead=raw(safe.iter().min_by_key(|o|gap(raw(o),raw(target)).to_bits()).unwrap());
        let radius=number_setting(v,"FormationRadius",8.);
        forming=safe.into_iter().filter(|u|gap(raw(u),lead)<=radius&&march::distance(v,u,lead,0.,radius)<=radius).collect();
        if forming.len()<3||!stretched(&forming,target){return}
        let Some(goals)=rally(v,ctx,&forming,target,&v.enemy,blocked,&Denied::new(),None)else{finish(v,l,g);return};
        let cells:HashSet<_>=goals.values().map(|&p|road::cell(coordinates(p))).collect();
        if cells.len()!=forming.len()||forming.iter().any(|&u|!support_path(v,ctx,u,goals[&u.pointer_self],blocked)){finish(v,l,g);return}
        let arrived:Vec<_>=forming.iter().map(|&u|{
            let mut o=u.clone();let p=o.coordinates.get_or_insert_default();(p.x,p.y)=coordinates(goals[&o.pointer_self]);o
        }).collect();
        let units:Vec<_>=arrived.iter().collect();
        if !contact::cohesive(v,&units,true)||stretched(&units,target){finish(v,l,g);return}
        g.support=forming.iter().map(|u|id(u)).collect();
        g.until=deadline(v.f,formation_wait(v).min(number_setting(v,"TankSupportWaitFrames",45.)));
        l.support=Grid{goals,..Default::default()};
    }
    l.support.issue(v,&forming,"support",out);
}
impl Director{
    pub(super) fn compact<'a>(&mut self,v:&View<'a>,out:&mut Actions)->Result<()>{
        let mut retained=HashMap::new();
        for i in 0..self.roster.squads.len(){
            let s=&self.roster.squads[i];let sid=s.id;
            let Some(e)=s.state.battle.as_ref().filter(|e|!s.retreat&&!s.state.released&&e.fight&&e.grade.is_some_and(|g|g>=0))else{continue};
            let team:Vec<_>=body(v,s,&self.awareness.priority).into_iter().filter(|u|
                !s.rear.contains(&u.pointer_self)&&!self.awareness.excluded.contains(&u.pointer_self)&&matches!(role(v,u),"T1TANK"|"YURITANK")).collect();
            if team.len()<2{continue}
            if team.iter().any(|u|out.get(&u.pointer_self).is_none_or(|a|a.safety)){
                if s.state.escape{if let Some(g)=self.awareness.formations.remove(&sid){retained.insert(sid,g);}}
                continue
            }
            let foes=contact::opponents(v,Some(e));if foes.is_empty()||unopposed(v,&team,&foes,e,out){continue}
            if !s.state.escape&&clash::press(v,&team,&foes,e.grade){continue}
            let target=contact_target(&team,&foes);
            let identity:HashSet<_>=team.iter().map(|u|id(u)).collect();
            let keys:HashSet<_>=e.targets.iter().map(|(&p,&k)|(p,k)).collect();
            let hp=team.iter().map(|u|(id(u),u.health)).collect();
            let formed=formed(v,&self.awareness,&team,&foes);
            let engaged=!s.state.escape&&(e.engaged||formed)
                &&self.awareness.formations.get(&sid).is_some_and(|g|committed(g,&team,&foes));
            // Escorts may have joined since the early protection pass. Recheck
            // exposure with the current screen before assigning rally points.
            let (independent_body,dogs)=if engaged{(false,Vec::new())}else{
                let dogs=self.dogs(v,s,&team,out,false);
                let alone=independent(v,&self.awareness,&mut self.body_forecasts,&team,&foes)?;
                let ready=alone||formed&&screen_formed(&team,&dogs,target);
                if self.protect_body(v,i,&team,&foes,&dogs,target,ready,out){
                    if let Some(g)=self.awareness.formations.remove(&sid){retained.insert(sid,g);}
                    continue
                }
                (alone,dogs)
            };
            let s=&self.roster.squads[i];
            let empty=HashSet::new();
            let blocked=if matches!(s.state.task,Assignment::Far|Assignment::Direction){&s.state.route.forbidden}else{&empty};
            let mut g=self.awareness.formations.remove(&sid).unwrap_or_default();
            let mut l=s.state.layout.clone();
            let mut refresh=vec![];let mut escape=None;
            if engaged{
                support(v,&self.awareness,&mut l,&mut g,&team,target,blocked,out);
                g.assembling=false;g.ready=true;l.grid.goals.clear();
            }else{
                if identity.is_disjoint(&g.body)||keys.is_disjoint(&g.keys){
                    g=Default::default();l=Layout{retry:l.retry,pending:l.pending,..Default::default()};
                }
                if g.body!=identity{l.grid.goals.clear();}
                let dogs:Vec<_>=dogs.into_iter().filter(|u|out.contains_key(&u.pointer_self)).collect();
                let screens=dogs.iter().map(|u|id(u)).collect();
                if l.screens!=screens{
                    l.grid.goals.clear();l.grid.blocked=false;
                    if l.screens.is_empty()||!l.screens.is_subset(&screens){l.screen_ready=false;}
                    l.screens=screens;
                }
                if independent_body||formed&&(l.screen_ready||screen_formed(&team,&dogs,target)){
                    let (from,h)=direction(&team,target);
                    let front=team.iter().map(|u|along(raw(u),from,h)).fold(f64::NEG_INFINITY,f64::max);
                    l.offsets=dogs.iter().map(|u|(id(u),((along(raw(u),from,h)-front).max(1.2),side(raw(u),from,h)))).collect();
                    l.screen_ready=true;g.ready=true;g.assembling=false;l.grid.blocked=false;l.grid.step=false;
                    refresh=dogs;
                }else{
                    let grid=&mut l.grid;
                    let wait=formation_wait(v);
                    if self.env.revision!=grid.revision{grid.failed.clear();grid.revision=self.env.revision;}
                    grid.retry.retain(|k,f|{if v.f>=*f{grid.failed.remove(k);false}else{true}});
                    let mut forming=team.clone();forming.extend(&dogs);
                    let local=if grid.step{&v.enemy}else{&foes};
                    let mut invalid=forming.iter().any(|&u|grid.goals.get(&u.pointer_self).is_none_or(|&p|{
                        let q=coordinates(p);v.w.trees.contains(&road::cell(q))||!safe(v,&self.awareness,u,p,local,&Exposure::new(v,u))||
                            !march::vector_distance(v,u,p,0.,f64::INFINITY).is_finite()
                    }));
                    if grid.step&&!invalid{
                        let moving:Vec<_>=team.iter().filter(|u|d(grid.goals[&u.pointer_self],raw(u))>0.7).collect();
                        invalid=moving.is_empty()||moving.iter().any(|u|!blocked.is_empty()&&!march::direct_to(v,u,grid.goals[&u.pointer_self],Some(blocked)));
                    }
                    let remaining=|slots:&Goals|compensated(forming.iter().map(|u|march::vector_distance(v,u,slots[&u.pointer_self],0.,f64::INFINITY)));
                    let mut stalled=false;
                    if !invalid&&!grid.blocked{
                        let n=remaining(&grid.goals);
                        if n<grid.best.unwrap_or(f64::INFINITY)-0.25{grid.best=Some(n);grid.progress=v.f;}
                        stalled=v.f.saturating_sub(grid.progress)>=elapsed_frames(wait);
                        if stalled{for &u in &forming{
                            let q=grid.goals[&u.pointer_self];if d(q,raw(u))>0.7{grid.failed.insert((u.pointer_self,road::cell(coordinates(q))));}
                        }}
                    }
                    if invalid||stalled||grid.blocked&&v.f>=grid.until{
                        let from=*grid.pivot.get_or_insert_with(||front(&team,target,number_setting(v,"FormationRadius",8.)));
                        let mut proposed=if dogs.is_empty(){
                            rally(v,&self.awareness,&team,target,&foes,blocked,&grid.failed,Some(from))
                        }else{
                            gather::screens(v,&self.awareness,&team,&dogs,target,&foes,blocked,&grid.failed,from)
                        };
                        grid.step=false;
                        if proposed.is_none()&&(!blocked.is_empty()||!dogs.is_empty()||grid.blocked){
                            proposed=gather::step(v,&self.awareness,&team,&dogs,target,blocked,&grid.failed,s);
                            if proposed.is_some(){grid.step=true;grid.pivot=None;}
                        }
                        grid.blocked=proposed.is_none();
                        let goals=proposed.unwrap_or_else(||forming.iter().map(|u|(u.pointer_self,vector(raw(u)))).collect());
                        if goals!=grid.goals{grid.limits.clear();}
                        grid.goals=goals;grid.until=deadline(v.f,wait);grid.best=Some(remaining(&grid.goals));grid.progress=v.f;
                    }
                    if grid.blocked&&team.iter().any(|&u|!secure(v,&self.awareness,u,raw(u),&foes,&Exposure::new(v,u))){
                        grid.goals.clear();
                        escape=Some((dogs,front(&team,target,number_setting(v,"FormationRadius",8.))));
                    }else{grid.issue(v,&forming,"assemble",out);}
                    // Same body and same contact can briefly lose cohesion.
                    // Keep its earned readiness while it reforms. An actual
                    // escape still cancels readiness until protection clears.
                    g.assembling=true;
                    if escape.is_some(){g.ready=false;}
                }
            }
            g.tank_body=true;g.body=identity;g.keys=keys;l.hp=hp;
            self.roster.squads[i].state.layout=l;
            if let Some((dogs,pos))=escape{
                let s=&mut self.roster.squads[i];
                let reason="T1TANK:formation point under fire";
                self.fallback.group(v,s,&team,&foes,reason,false,Some(4.),Some(pos),out);
                s.state.escape=true;
                s.state.layout.escape=team.iter().map(|u|(u.pointer_self,out.get(&u.pointer_self).and_then(Action::goal).unwrap_or(vector(raw(u))))).collect();
                for u in dogs{self.escort(v,i,u,"DOGTANK",out);}
            }
            if !refresh.is_empty(){
                self.awareness.formations.insert(sid,g);
                for u in &refresh{self.escorts.forget(u.pointer_self);}
                self.escorts(v,&refresh,out);
                g=self.awareness.formations.remove(&sid).unwrap();
            }
            retained.insert(sid,g);
        }
        self.awareness.formations=retained;
        for s in &mut self.roster.squads{
            if !self.awareness.formations.contains_key(&s.id){
                s.state.escape=false;let l=&mut s.state.layout;
                *l=Layout{pending:l.pending.take(),retry:l.retry,..Default::default()};
            }
        }
        self.unassigned(v,out);
        Ok(())
    }
    pub(in crate::brain) fn reject_slot(&mut self,v:&View,u:&Object,goal:Pos,exhausted:bool)->bool{
        for s in &mut self.roster.squads{
            let Some(g)=self.awareness.formations.get_mut(&s.id)else{continue};let l=&mut s.state.layout;
            if g.support.contains(&id(u))&&l.support.goals.get(&u.pointer_self).is_some_and(|&q|d(q,goal)<=0.01){
                finish(v,l,g);return true
            }
            if !g.tank_body||!(g.body.contains(&id(u))||l.screens.contains(&id(u))){continue}
            if l.grid.goals.get(&u.pointer_self).is_none_or(|&p|d(p,goal)>0.01){continue}
            let key=(u.pointer_self,road::cell(goal));l.grid.failed.insert(key);
            if exhausted{l.grid.retry.insert(key,deadline(v.f,formation_wait(v)));}
            l.grid.blocked=true;l.grid.until=v.f;return true
        }
        false
    }
}

#[cfg(test)]
#[path="gather_tests.rs"] mod gather_tests;

#[cfg(test)]
#[test]
fn readiness26_guards(){
    use crate::brain::{directions::tests::replay_setup,profiles::Catalog};
    use serde_json::{Value,json};
    use std::{sync::Arc,fs,path::PathBuf};
    let Some((mut w,_))=replay_setup()else{return};
    let base=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("双对话续工_20261227/A/readiness");
    let data:Value=serde_json::from_slice(&fs::read(base.join("guards26.json")).unwrap()).unwrap();
    let game=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    fixtures::map(&mut w,false);
    let normal=w.catalog.clone();
    let mut catalogs=HashMap::new();
    for reg in ["HTK","NALASR"]{
        let mut source=vec![(reg.to_owned(),"Primary".to_string(),"UnknownGroundGun".to_string())];
        for (k,val) in [("Damage","50"),("Projectile","UnknownProjectile"),("Warhead","UnknownWarhead")]{
            source.push(("UnknownGroundGun".into(),k.into(),val.into()));
        }
        catalogs.insert(reg,Arc::new(Catalog::estimate_fixture(&game,source,normal.settings.max_frames)));
    }
    let intel=crate::special::Intel::default();
    let mut results=vec![];let mut gaps=vec![];
    for (i,r) in data["rows"].as_array().unwrap().iter().enumerate(){
        w.catalog=if r["broken"]==true{catalogs[r["reg"].as_str().unwrap()].clone()}else{normal.clone()};
        w.catalog.forget();
        let state=fixtures::state(&mut w,r);
        let snap=Snap::new(&intel,&w,&state,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&state.houses[0]);
        let tanks=(102..114).map(|p|snap.index[&p]).collect::<Vec<_>>();
        let mut e=contact::Encounter::default();e.theirs.push(101);
        if r["predicted"]==true{e.theirs.push(114);}
        let mut a=Actions::new();
        if r["projected"]==true{
            a.insert(102,Action::direct(Purpose::Advance,Step::Move{goal:(12672,5248),exact:false,stop:2.,max:0.,alternatives:vec![]},101,"advance"));
        }
        let actual=unopposed(&v,&tanks,&[snap.index[&101]],&e,&a);
        if r["unopposed"]!=actual{gaps.push(i);}
        results.push(actual);
    }
    assert_eq!(results.len(),288);
    if let Some(file)=std::env::var_os("NX_GUARDS26_RESULTS"){
        serde_json::to_writer(fs::File::create_new(file).unwrap(),&json!({"actual":results,"gaps":gaps})).unwrap();
    }
    eprintln!("guards26 {} differences {}",results.len(),gaps.len());
    assert!(gaps.is_empty(),"{gaps:?}");
}


#[cfg(test)]
#[test]
fn independent_body_reuses_only_the_same_battle_this_turn(){
    use crate::brain::directions::tests::replay_setup;
    use serde_json::json;
    let Some((mut w,_))=replay_setup()else{return};
    fixtures::map(&mut w,false);
    let row=json!({"houses":[[1,1,false,0],[2,2,false,0]],"frame":30,
        "units":[[102,1102,1,"HTNK",1,5248,5248,400,900,5,0,false,false],
        [103,1103,1,"HTNK",1,5504,5248,400,900,5,0,false,false],
        [104,1104,1,"HTNK",1,5248,5504,400,900,5,0,false,false],
        [105,1105,2,"HTNK",1,7040,5248,400,900,5,0,false,false],
        [106,1106,2,"HTNK",1,14464,5248,400,900,5,0,false,false]]});
    let s=fixtures::state(&mut w,&row);
    let intel=crate::special::Intel::default();
    let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
    let v=View::build(&snap,&s.houses[0]);
    let mut planner=Director::default();
    let team=[snap.index[&102],snap.index[&103],snap.index[&104]];
    let foe=snap.index[&105];
    planner.begin(&v,&team);
    planner.awareness.owners=vec![1];
    planner.awareness.scenario_grade=Some(1);
    assert!(independent(&v,&planner.awareness,&mut planner.body_forecasts,&team,&[foe]).unwrap());
    planner.awareness.scenario_grade=Some(-2);
    assert!(independent(&v,&planner.awareness,&mut planner.body_forecasts,&[team[2],team[1],team[0]],&[foe]).unwrap());
    assert!(!independent(&v,&planner.awareness,&mut planner.body_forecasts,&team[..2],&[foe]).unwrap());
    assert!(!independent(&v,&planner.awareness,&mut planner.body_forecasts,&team,&[foe,snap.index[&106]]).unwrap());
    assert_eq!(planner.body_forecasts.len(),3);
    planner.begin(&v,&team);
    assert!(planner.body_forecasts.is_empty());
    assert!(!independent(&v,&planner.awareness,&mut planner.body_forecasts,&team,&[foe]).unwrap());
}
