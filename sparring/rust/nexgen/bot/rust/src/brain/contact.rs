use super::*;
use super::super::timing::{self,Motion};
use crate::brain::{battle::forecast,fire::lifted,profiles::Arm,units::Troop,clearance::bounds_distance};
use std::cmp::Ordering;
type Id=(Ptr,u32);
type Units<'a>=Vec<&'a Object>;
type Mark=(Ptr,u32,i32,Pos,bool,i32,Ptr,usize);
#[derive(Debug,Default,Clone)]
pub(super) struct Encounter{
    pub uncertain:Option<bool>,pub targets:BTreeMap<Ptr,u32>,pub order:Vec<Ptr>,pub fight:bool,pub grade:Option<i32>,pub last:u32,
    pub checked:u32,pub engaged:bool,pub warning:f64,pub armor:bool,pub intercepted:bool,signature:[Vec<Mark>;2],
    pub ours:Vec<Ptr>,pub theirs:Vec<Ptr>,pub ready:[usize;2],pub score:Option<[f64;2]>,
}
#[derive(Debug,Default,Clone)]
pub(super) struct Commitment{pub frame:u32,pub targets:HashSet<Ptr>,pub targets_uid:HashSet<Id>,pub identity:HashSet<Id>}
#[derive(Default)]
pub(super) struct Gathering{
    pub tank_body:bool,pub assembling:bool,pub ready:bool,pub keys:HashSet<Id>,pub body:HashSet<Id>,
    pub support:HashSet<Id>,pub until:u32,
}
#[derive(Default)]
pub(super) struct Awareness{
    #[cfg(test)]pub scenario_grade:Option<i32>,
    pub previous:Motion,pub formations:HashMap<u32,Gathering>,pub commitments:HashMap<Ptr,(u32,Ptr,u32)>,
    pub excluded:HashSet<Ptr>,pub returning:HashSet<Ptr>,pub safety:HashSet<Ptr>,pub goals:HashMap<Ptr,Pos>,
    pub owners:Vec<Ptr>,pub priority:HashSet<Ptr>,
}
impl Awareness{
    pub fn observe(&mut self,v:&View){
        self.previous.clear();
        self.previous.extend(v.snap.s.objects.iter().filter(|u|live(u)).map(|u|(u.pointer_self,(v.f,raw(u)))));
    }
}
fn id(o:&Object)->Id{(o.pointer_self,o.unique_id)}
fn ids(units:&[&Object])->Vec<Ptr>{units.iter().map(|u|u.pointer_self).collect()}
pub(super) fn move_to(o:&Object)->Pos{o.destination.map(|p|(p.x,p.y)).unwrap_or_default()}
pub(super) fn toward(u:&Object,goal:Pos,t:&Object)->f64{
    let(x,y)=raw(u);let(a,b)=raw(t);
    (goal.0-x)as f64*(a-x)as f64+(goal.1-y)as f64*(b-y)as f64
}
pub(super) fn arms(v:&View,u:&Object,t:&Object,terrain:bool)->Vec<Arm>{
    let mut r=v.eligible(u,t);
    if terrain{r.retain(|a|v.w.clear_shot(u,raw(u),t,raw(t),a));}
    r
}
pub(super) fn reach(v:&View,u:&Object,t:&Object,control:bool)->f64{
    arms(v,u,t,true).iter().filter(|a|!control||matches!(a.kind,Effect::Control|Effect::Magnetic)).map(|a|a.range).fold(0.,f64::max)
}
pub(super) fn hp_damage(w:&World,u:&Object,t:&Object,options:&[Arm])->f64{
    let (Some(p),Some(q))=(w.profile(u),w.profile(t))else{return 0.};
    options.iter().filter(|a|a.kind==Effect::Direct).map(|a|a.damage*a.burst as f64*a.verses[q.armor as usize]*p.firepower/q.protection).reduce(f64::max).unwrap_or(0.)
}
pub(super) fn salvo(v:&View,u:&Object,t:&Object)->f64{hp_damage(v.w,u,t,&arms(v,u,t,true))}
pub(super) fn best<'a>(v:&View,u:&Object,candidates:&[&'a Object],role:&str,within:f64,terrain:bool,combat:bool,reserved:Option<&HashMap<Ptr,f64>>)->Option<&'a Object>{
    let w=v.w;
    candidates.iter().filter_map(|&t|{
        let dist=gap(raw(u),raw(t));if dist>within{return None}
        let a=arms(v,u,t,terrain);if a.is_empty(){return None}
        let q=w.profile(t)?;
        let ability=a.iter().any(|a|matches!(a.kind,Effect::Control|Effect::Magnetic));
        let vehicle=ability&&t.object_type==1;
        let priority=special(v,t)||role=="MEIQIU2"&&matches!(w.behavior(w.name(t)),"MIND"|"YURI"|"YURIPR");
        let verses=a.iter().map(|a|a.verses[q.armor as usize]).fold(0.,f64::max);
        let b=|x:bool|u8::from(x)as f64;
        let mut key=vec![b(vehicle),if vehicle{w.price(t)as f64}else{0.},b(priority),verses];
        if combat&&!ability{
            let damage=hp_damage(w,u,t,&a);
            let left=t.health as f64-reserved.and_then(|m|m.get(&t.pointer_self)).copied().unwrap_or(0.);
            key.extend([b(v.in_range(u,t)),b(left>0.),b(left>0.&&left<=damage),-(left.max(0.)/damage.max(1.)).ceil()]);
        }
        key.extend([b(u.target_object==t.pointer_self),-dist,-(t.pointer_self as f64)]);
        Some((key,t))
    }).max_by(|a,b|a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal)).map(|x|x.1)
}
fn directed(v:&View,u:&Object,t:&Object)->bool{
    !arms(v,u,t,true).is_empty()||!arms(v,t,u,true).is_empty()
}
pub(super) fn fighting(v:&View,ours:&[&Object],theirs:&[&Object])->bool{
    ours.iter().any(|&u|theirs.iter().any(|&t|v.in_range(u,t)||v.in_range(t,u)))
}
pub(super) fn velocity(f:u32,m:&Motion,u:&Object)->Option<Vector>{
    let &(prior,old)=m.get(&u.pointer_self)?;let dt=f.checked_sub(prior)?;
    if !(1..=60).contains(&dt){return None}
    let p=raw(u);
    Some(((p.0-old.0)as f64/dt as f64,(p.1-old.1)as f64/dt as f64))
}
pub(super) fn neighbors<'a>(v:&View<'a>,ours:&[&Object],m:&Motion)->(Units<'a>,f64){
    let warning=number_setting(v,"EncounterRadius",12.);
    let limit=number_setting(v,"EncounterReleaseRadius",22.)-1.;
    let margin=number_setting(v,"AvoidMargin",3.);
    let boundary=|r:f64,speed:f64|warning.max(r+2.).max(limit.min(r+margin+speed*45.));
    let mut result=vec![];let mut max=warning;
    for &t in &v.enemy{
        if t.object_type==6{continue}
        let upper=boundary(radius(v,t),0.3);
        for &u in ours{
            let length=gap(raw(u),raw(t));if length>upper{continue}
            let closing=match (velocity(v.f,m,u),velocity(v.f,m,t)){
                (Some(a),Some(b)) if length>0.=>{
                    let p=raw(u);let q=raw(t);
                    (((a.0-b.0)*(q.0-p.0)as f64+(a.1-b.1)*(q.1-p.1)as f64)/(length*256.*256.)).clamp(0.,0.3)
                }
                _=>0.,
            };
            let bound=boundary(reach(v,t,u,false),closing);
            if length<=bound{result.push(t);max=max.max(bound);break}
        }
    }
    (result,max)
}
pub(super) fn incoming(v:&View,ours:&[&Object],candidates:&[&Object],ctx:&Awareness)->HashSet<Ptr>{
    let active:Vec<_>=candidates.iter().copied().filter(|&t|t.object_type!=6&&ours.iter().any(|&u|{
        if v.eligible(t,u).is_empty(){return false}
        if t.target_object==u.pointer_self&&v.in_range(t,u){return true}
        let moving=ctx.previous.get(&t.pointer_self).is_some_and(|&(f,p)|{
            let dt=v.f.saturating_sub(f);
            (1..=60).contains(&dt)&& -toward(t,p,u)>256.*dt as f64*gap(raw(u),raw(t))*256.*0.01
        });
        moving||t.current_mission==1&&t.target_object==u.pointer_self||t.current_mission==2&&toward(t,move_to(t),u)>0.
    })).collect();
    if active.is_empty(){return HashSet::new()}
    let opening=timing::projection(v,[ours,&active],&ctx.owners,&ctx.previous,None);
    let mut set:HashSet<_>=active.iter().filter(|t|ours.iter().any(|u|
        opening.at.get(&(t.pointer_self,u.pointer_self)).is_some_and(|&n|n<=45.))).map(|t|t.pointer_self).collect();
    for group in &v.snap.troops.list{
        if group.members.iter().any(|p|set.contains(p)){set.extend(&group.members);}
    }
    set
}
fn routed<'a>(v:&View<'a>,s:&Squad,team:&[&'a Object],near:&mut Units<'a>,ctx:&Awareness){
    let approaching=incoming(v,team,near,ctx);
    let rad=!zones(v,team).is_empty();
    let arrived=!s.state.route.done.is_empty();
    let firing=arrived&&enemy(v,s.target).is_some_and(|base|team.iter().any(|u|v.in_range(u,base)));
    near.retain(|&t|{
        if rad&&v.w.name(t)=="DESO"&&!team.iter().any(|&u|v.in_range(u,t)&&
            Exposure::new(v,u).radiation.iter().all(|&(p,r)|d(p,raw(u))>=r)){return false}
        if approaching.contains(&t.pointer_self)||arrived&&!firing||fighting(v,team,&[t]){return true}
        if s.state.bypass&&s.state.avoid.iter().any(|&(p,uid,pos,r,end)|id(t)==(p,uid)&&end>v.f&&gap(pos,raw(t))<3.&&
            team.iter().all(|u|gap(raw(u),raw(t))>r-1.)){return false}
        let width=(radius(v,t)+2.).max(6.);
        team.iter().any(|u|{
            let a=raw(u);let b=s.state.route.goals.get(&u.pointer_self).copied().unwrap_or_else(||mid(s.gate));
            road::nearest(a,b,raw(t))<=width.min(gap(a,raw(t))-0.05)
        })
    });
}

pub(in crate::brain) fn hostile(a:&House,b:&House)->bool{
    a.self_!=b.self_&&!a.defeated&&!b.defeated&&
    !((0..32).contains(&b.array_index)&&a.allies_mask&(1<<b.array_index)!=0||
      (0..32).contains(&a.array_index)&&b.allies_mask&(1<<a.array_index)!=0)
}
pub(super) fn shared(v:&View,owner:Ptr,other:Ptr)->bool{
    if owner==other{return true}
    let g=&v.snap.allies;
    if !g.ready||!g.teams.iter().any(|team|team.contains(&owner)&&team.contains(&other)){return false}
    let house=|id|v.snap.s.houses.iter().find(|a|a.self_==id);
    matches!((house(owner),house(other)),(Some(a),Some(b)) if !hostile(a,b))
}
fn building(t:&Object)->bool{t.object_type==6}
pub(super) fn home(v:&View,owner:Ptr,p:Pos)->bool{
    let radius=number_setting(v,"BaseRadius",6.);
    // Only this view owns the immutable building list and team membership.
    // Positions use full coordinates. Do not round to the nearest map cell.
    let key=(owner,p,radius.to_bits());
    if let Some(&answer)=v.home_membership.borrow().get(&key){return answer}
    let answer=v.snap.s.objects.iter().any(|b|building(b)&&live(b)&&shared(v,owner,b.pointer_house)&&
        bounds_distance(p,point(b),v.w.size(b.pointer_technotypeclass))<=radius);
    let mut cache=v.home_membership.borrow_mut();
    if cache.len()<4096{cache.insert(key,answer);}
    answer
}
pub(super) struct Reserve<'a>{
    by:HashMap<Ptr,&'a Troop>,
}
impl<'a> Reserve<'a>{
    #[cfg(test)]
    pub(super) fn home_member(&self,ptr:Ptr)->bool{self.by.contains_key(&ptr)}
    pub(super) fn new(v:&View<'a>)->Self{
        let mut by=HashMap::new();
        for g in &v.snap.troops.list{
            if g.members.iter().filter_map(|p|v.snap.index.get(p)).any(|o|home(v,g.owner,raw(o))){
                by.extend(g.members.iter().map(|&p|(p,g)));
            }
        }
        Self{by}
    }
    pub(super) fn army(&self,v:&View<'a>,units:&[&'a Object],opponents:&[&Object],target:Ptr,preferred:&[&Object],required:&HashSet<Ptr>)->Units<'a>{
        let mut choices=HashMap::<Ptr,(bool,bool,u64,Ptr)>::new();let mut seen=HashSet::new();
        for &u in units{
            let Some(&g)=self.by.get(&u.pointer_self)else{continue};
            if !seen.insert(g.id){continue}
            let nearest=g.members.iter().filter_map(|p|v.snap.index.get(p)).flat_map(|o|opponents.iter().map(move |p|gap(raw(o),raw(p)))).fold(f64::INFINITY,f64::min);
            let rank=(!g.members.contains(&target),!preferred.iter().any(|o|g.members.contains(&o.pointer_self)),nearest.to_bits(),g.id);
            choices.entry(g.owner).and_modify(|r|*r=(*r).min(rank)).or_insert(rank);
        }
        units.iter().copied().filter(|u|required.contains(&u.pointer_self)||self.by.get(&u.pointer_self)
            .is_none_or(|g|g.id==choices[&g.owner].3)).collect()
    }
}
pub(super) fn cohesive(v:&View,team:&[&Object],contact:bool)->bool{
    if team.is_empty(){return false}
    let cols=((team.len()as f64*1.5).sqrt().ceil()as usize).clamp(2,7);
    let extent=number_setting(v,"FormationRadius",8.).max(((cols-1)as f64*1.2).hypot((team.len().div_ceil(cols)-1)as f64*1.2)+1.5);
    if contact&&team.iter().enumerate().any(|(i,a)|team[i+1..].iter().any(|b|gap(raw(a),raw(b))>extent)){return false}
    let r=number_setting(v,"AssemblyRadius",5.);
    let mut connected=vec![team[0]];let mut other=team[1..].to_vec();let mut j=0;
    while !other.is_empty()&&j<connected.len(){
        let a=connected[j];j+=1;
        other.retain(|&b|{
            if gap(raw(a),raw(b))<=r&&march::distance(v,a,raw(b),0.,r)<=r{connected.push(b);false}else{true}
        });
    }
    other.is_empty()
}
fn separated(v:&View,roster:&Roster,ctx:&Awareness,team:&[&Object],near:&[&Object],warning:f64,rear:&BTreeSet<Ptr>)->HashSet<Ptr>{
    let mut excluded:HashSet<_>=rear.iter().copied().collect();
    let core:Vec<_>=team.iter().copied().filter(|u|!excluded.contains(&u.pointer_self)).collect();
    if !cohesive(v,&core,true){
        let front:Vec<_>=core.iter().copied().filter(|u|near.iter().any(|t|gap(raw(u),raw(t))<=warning)).collect();
        let committed:Vec<_>=roster.squads.iter().filter(|s|!s.retreat&&!s.state.released).filter_map(|s|s.state.commitment.as_ref())
            .filter(|c|v.f.saturating_sub(c.frame)<=600&&near.iter().any(|t|c.targets.contains(&t.pointer_self))).collect();
        for &u in &core{
            if front.iter().any(|p|p.pointer_self==u.pointer_self){continue}
            let r=if committed.iter().any(|c|c.identity.contains(&id(u))){number_setting(v,"ReinforcementRadius",12.)}
                else{number_setting(v,"AssemblyRadius",5.)};
            if !front.iter().any(|p|gap(raw(u),raw(p))<=r&&march::distance(v,u,raw(p),0.,r)<=r){excluded.insert(u.pointer_self);}
        }
    }
    for &u in team{
        if ctx.formations.values().any(|g|v.f<g.until&&g.support.contains(&id(u)))&&!near.iter().any(|t|v.in_range(u,t)){excluded.insert(u.pointer_self);}
    }
    excluded
}
fn covers_at(w:&World,t:&Object,u:&Object,p:Pos,origin:Pos,arms:&[Arm])->bool{
    let d=gap(origin,p);
    arms.iter().any(|a|(a.range<0.||d<=a.range)&&w.clear_shot(t,raw(t),u,p,a))
}
fn covers(w:&World,t:&Object,u:&Object,p:Pos)->bool{
    covers_at(w,t,u,p,w.catalog.origin(t,w.name(t)),&w.eligible(t,u))
}
fn armed(v:&View,t:&Object)->bool{v.w.profile(t).is_some_and(|p|!p.weapons.is_empty())}
#[derive(Default,Debug)]
pub(super) struct Plan{pub advance:Vec<(Ptr,Pos)>,pub objectives:BTreeSet<Ptr>}
pub(super) fn positions<'a>(v:&View<'a>,ours:&[&'a Object],foes:&[&'a Object],owners:&[Ptr],combat:bool,hypothetical:bool,assault:Option<&'a Object>)->Plan{
    let mut plan=Plan::default();
    for &u in ours{
        if building(u){continue}
        let first=best(v,u,foes,"",f64::INFINITY,false,combat,None);
        let extra=assault.filter(|&a|first.is_none_or(|t|id(t)!=id(a))&&!v.eligible(u,a).is_empty());
        for t in first.into_iter().chain(extra){
            if building(t){plan.objectives.insert(t.pointer_self);}
            let a=raw(u);
            let Some(fire)=timing::firing(v,u,t,owners)else{
                if hypothetical{
                    let distance=v.eligible(u,t).iter().map(|a|a.range).fold(0.,f64::max);
                    let p=timing::approach_point(a,raw(t),(distance-0.5).max(0.5));
                    plan.advance.push((u.pointer_self,(p.0 as i32,p.1 as i32)));
                }
                continue
            };
            let end=timing::approach_point(a,fire.goal,fire.stop);
            let last=fire.route.last().copied().unwrap_or((end.0 as i32,end.1 as i32));
            let mut seen=HashSet::new();
            // The tower and the target stay fixed along this projection.
            // Keep visibility filtering on the view. Range and line of fire
            // still use the exact sampled position, including both endpoints.
            let mut towers:Vec<_>=v.enemy.iter().copied().filter(|o|building(o)).filter_map(|t|{
                let arms=v.eligible(t,u);
                (!arms.is_empty()).then(||(t,v.w.catalog.origin(t,v.w.name(t)),arms))
            }).collect();
            if !towers.is_empty(){
                let mut start=(a.0 as f64,a.1 as f64);
                let mut route:Vec<_>=fire.route.iter().map(|p|(p.0 as f64,p.1 as f64)).collect();
                if route.is_empty(){route.push(end);}
                for b in route{
                    if towers.is_empty(){break}
                    let n=(((start.0-b.0).hypot(start.1-b.1))/64.).ceil().max(1.)as usize;
                    for i in 0..=n{
                        let p=((start.0+(b.0-start.0)*i as f64/n as f64)as i32,(start.1+(b.1-start.1)*i as f64/n as f64)as i32);
                        let count=towers.len();
                        towers.retain(|(t,origin,arms)|!covers_at(v.w,t,u,p,*origin,arms));
                        if count!=towers.len()&&seen.insert(p){plan.advance.push((u.pointer_self,p));}
                        if towers.is_empty(){break}
                    }
                    start=b;
                }
            }
            if !seen.contains(&last){plan.advance.push((u.pointer_self,last));}
        }
    }
    plan
}
fn involved(w:&World,t:&Object,opponents:&[&Object],plan:&Plan,advance:bool)->bool{
    !building(t)||plan.objectives.contains(&t.pointer_self)||opponents.iter().any(|u|(!building(u)||plan.objectives.contains(&u.pointer_self))&&
        (w.in_range(t,u)||advance&&plan.advance.iter().any(|&(ptr,p)|ptr==u.pointer_self&&covers(w,t,u,p))))
}
pub(super) fn batteries(v:&View,teams:&mut [Units;2],plan:&Plan){
    let [a,b]=teams;
    let friendly:Vec<_>=a.iter().copied().filter(|u|involved(v.w,u,b,plan,false)).collect();
    b.retain(|t|involved(v.w,t,a,plan,true));*a=friendly;
}
pub(super) fn participants(v:&View,teams:&mut [Units;2],ctx:&Awareness){
    let [a,b]=teams;
    a.retain(|u|ctx.commitments.get(&u.pointer_self).is_none_or(|&(uid,p,other)|uid!=u.unique_id||b.iter().any(|t|id(t)==(p,other))));
    for team in teams{
        team.retain(|u|!lifted(u));
        if team.iter().any(|u|v.snap.participant(u)){team.retain(|u|v.snap.participant(u));}
    }
}
pub(super) fn nearby<'a>(v:&View<'a>,r:&Reserve<'a>,ctx:&Awareness,team:&[&'a Object],near:&[&'a Object],warning:f64,plan:&Plan,
              target:Ptr,excluded:&HashSet<Ptr>,required:&HashSet<Ptr>)->[Units<'a>;2]{
    let body:Vec<_>=team.iter().copied().filter(|u|!excluded.contains(&u.pointer_self)).collect();
    let foes=r.army(v,near,&body,target,&[],required);
    let empty=HashSet::new();let core=r.army(v,&body,&foes,0,&[],&empty);
    let mut mine:Vec<_>=core.iter().copied().filter(|u|foes.iter().any(|t|gap(raw(u),raw(t))<=warning)).collect();
    let mut theirs=foes.clone();
    let contact:Vec<_>=mine.iter().chain(&theirs).map(|u|raw(u)).collect();
    let filter=!mine.is_empty()||!plan.advance.is_empty();
    let mut seen:HashSet<_>=mine.iter().chain(&theirs).map(|u|u.pointer_self).collect();
    let players:HashMap<_,_>=v.snap.s.houses.iter().filter(|h|!matches!(h.name.as_str(),"Neutral"|"Special")).map(|h|(h.self_,hostile(v.h,h))).collect();
    let radius=number_setting(v,"ReinforcementRadius",12.);
    for u in &v.snap.s.objects{
        let Some(&opposing)=players.get(&u.pointer_house)else{continue};
        if !live(u)||excluded.contains(&u.pointer_self)||!seen.insert(u.pointer_self){continue}
        if building(u)&&!armed(v,u){continue}
        if !(building(u)&&filter)&&!contact.iter().any(|&p|gap(raw(u),p)<=radius){continue}
        if opposing{if enemy(v,u.pointer_self).is_some(){theirs.push(u);}}else{mine.push(u)}
    }
    let mut sides=[r.army(v,&mine,&foes,0,&core,&empty),r.army(v,&theirs,&core,target,&foes,required)];
    if filter{batteries(v,&mut sides,plan);}
    participants(v,&mut sides,ctx);sides
}

pub(super) fn opponents_near<'a>(v:&View<'a>,ctx:&Awareness,team:&[&'a Object],seeds:&[&'a Object],plan:&Plan)->Units<'a>{
    let [_,foes]=nearby(v,&Reserve::new(v),ctx,team,seeds,f64::INFINITY,plan,0,&HashSet::new(),&HashSet::new());
    foes
}
fn on_target(v:&View,u:&Object)->Option<Ptr>{
    if !matches!(u.current_mission,1|2|5|13){return None}
    enemy(v,u.target_object).filter(|t|v.in_range(u,t)).map(|t|t.pointer_self)
}
fn available(v:&View,roster:&Roster,ctx:&Awareness,team:&[&Object],sides:&mut [Units;2]){
    let [mine,theirs]=sides;
    let mut blocked=ctx.excluded.clone();blocked.extend(&ctx.returning);blocked.extend(&ctx.safety);
    let core:HashSet<_>=ids(team).into_iter().collect();
    let targets:HashSet<_>=ids(theirs).into_iter().collect();
    let mut assigned=HashSet::new();
    for s in &roster.squads{
        assigned.extend(s.members.iter().copied());
        if s.retreat{blocked.extend(&s.members);}
        blocked.extend(s.rear.iter().filter(|p|!core.contains(p)));
        if s.members.iter().any(|p|core.contains(p)){continue}
        let formation=ctx.formations.get(&s.id);
        let opponents=opponents(v,s.state.battle.as_ref());
        let same=if opponents.is_empty(){targets.contains(&s.target)}else{opponents.iter().any(|u|targets.contains(&u.pointer_self))};
        for &u in &body(v,s,&ctx.priority){
            let p=u.pointer_self;
            let close=theirs.iter().any(|t|v.in_range(u,t));
            if let Some(actual)=on_target(v,u){
                if !targets.contains(&actual){blocked.insert(p);}
            }else if !same||!close&&ctx.goals.get(&p).copied().or_else(||(u.current_mission==2).then(||move_to(u)))
                 .is_some_and(|goal|!theirs.iter().any(|t|toward(u,goal,t)>0.)){blocked.insert(p);}
            if !close&&(!s.launched||formation.is_some_and(|g|g.assembling||v.f<g.until&&g.support.contains(&id(u)))){blocked.insert(p);}
        }
    }
    mine.retain(|&u|{
        let p=u.pointer_self;
        !blocked.contains(&p)&&(core.contains(&p)||assigned.contains(&p)||!ctx.owners.contains(&u.pointer_house)||
            !matches!(role(v,u),"T1TANK"|"YURITANK"|"FRMOV"|"FRYAOKONG"|"FRYAOSAI")||
            on_target(v,u).is_some_and(|t|targets.contains(&t)))
    });
}
pub(super) fn opponents<'a>(v:&View<'a>,battle:Option<&Encounter>)->Units<'a>{
    let Some(e)=battle else{return vec![]};
    e.order.iter().filter_map(|&p|enemy(v,p).filter(|o|e.targets.get(&p)==Some(&o.unique_id))).collect()
}
fn signature(v:&View,teams:&[Units;2])->[Vec<Mark>;2]{
    let tower=teams[1].iter().any(|t|building(t));
    teams.each_ref().map(|units|{
        let mut parts:Vec<_>=units.iter().map(|u|{
            let pos=if tower{raw(u)}else{point(u)};
            let profile=v.w.profile(u).map_or(0,|p|std::sync::Arc::as_ptr(&p)as usize);
            (u.pointer_self,u.unique_id,u.health,pos,u.deployed,u.current_mission,u.target_object,profile)
        }).collect();
        parts.sort_unstable();parts
    })
}
pub(super) fn predict<'a>(v:&View<'a>,ctx:&Awareness,teams:&[Units<'a>;2],approach:bool,acting:Option<&HashSet<Ptr>>,plan:&Plan)->Result<Option<forecast::Verdict>>{
    #[cfg(test)]
    if let Some(grade)=ctx.scenario_grade{return Ok(Some(forecast::Verdict{grade:Some(grade),lo:0.,hi:0.,median:0.,status:"fixture"}))}
    let mut groups=teams.clone();
    let mut seen:HashSet<_>=ids(&groups[1]).into_iter().collect();
    groups[1].extend(v.enemy.iter().copied().filter(|o|building(o)&&seen.insert(o.pointer_self)&&armed(v,o)));
    if !groups[0].is_empty(){batteries(v,&mut groups,plan);}
    participants(v,&mut groups,ctx);
    if groups.iter().any(|a|a.is_empty()){return Ok(None)}
    let teams=[&groups[0][..],&groups[1][..]];
    let mut start=acting.map(|set|timing::projection(v,teams,&ctx.owners,&ctx.previous,Some(set)));
    for i in 0..2{
        for &t in teams[i].iter().filter(|t|building(t)&&armed(v,t)){
            let profile=start.get_or_insert_with(||forecast::Opening{frames:0.,..Default::default()});
            for &u in teams[1-i]{
                let key=(t.pointer_self,u.pointer_self);
                if !covers(v.w,t,u,raw(u))&&(i==0||!plan.advance.iter().any(|&(p,at)|p==u.pointer_self&&covers(v.w,t,u,at))){
                    profile.at.insert(key,f64::INFINITY);profile.disabled.insert(key);
                }else if profile.at.get(&key).is_some_and(|n|n.is_infinite()){profile.at.insert(key,0.);}
            }
        }
    }
    forecast::evaluate(v.snap,teams,true,!approach,start).map(Some)
}

#[derive(Default,Debug)]
pub(super) struct Evidence{
    pub neighbor:Vec<Ptr>,pub radius:f64,pub target:Ptr,pub near:Vec<Ptr>,pub excluded:BTreeSet<Ptr>,pub required:BTreeSet<Ptr>,
    pub local:[Vec<Ptr>;2],pub plan:Plan,pub approach:Option<bool>,
}
pub(super) struct Event<'a>{
    pub encounter:Option<Encounter>,pub near:Units<'a>,pub done:Vec<Ptr>,
}
fn empty<'a>()->Event<'a>{Event{encounter:None,near:vec![],done:vec![]}}
fn remember(e:&mut Encounter,near:&[&Object]){
    for t in near{
        if e.targets.insert(t.pointer_self,t.unique_id).is_none(){e.order.push(t.pointer_self);}
    }
}
fn staged(ctx:&Awareness,prev:&Encounter,team:&[&Object])->bool{
    ctx.formations.values().any(|g|g.tank_body&&(g.assembling||g.ready)&&g.keys.iter().any(|(p,k)|prev.targets.get(p)==Some(k))&&
        g.body.iter().all(|&(p,_)|team.iter().any(|u|u.pointer_self==p)))
}
pub(super) fn encounter<'a>(v:&View<'a>,roster:&Roster,ctx:&Awareness,team:&[&'a Object],prev:Option<Encounter>,
        approach:Option<&Squad>,target:Ptr,rear:&BTreeSet<Ptr>,evidence:Option<&mut Evidence>)->Result<Event<'a>>{
    encounter_with_objective(v,roster,ctx,team,prev,approach,target,rear,None,evidence)
}
pub(super) fn encounter_with_objective<'a>(v:&View<'a>,roster:&Roster,ctx:&Awareness,team:&[&'a Object],prev:Option<Encounter>,
        approach:Option<&Squad>,target:Ptr,rear:&BTreeSet<Ptr>,assault:Option<&'a Object>,evidence:Option<&mut Evidence>)->Result<Event<'a>>{
    battle_contact(v,roster,ctx,team,prev,approach,target,rear,assault,evidence,None)
}
pub(super) fn sea_contact<'a>(v:&View<'a>,roster:&Roster,ctx:&Awareness,team:&[&'a Object],prev:Option<Encounter>,coin:&mut dyn FnMut()->bool)->Result<Event<'a>>{
    battle_contact(v,roster,ctx,team,prev,None,0,&BTreeSet::new(),None,None,Some(coin))
}
fn battle_contact<'a>(v:&View<'a>,roster:&Roster,ctx:&Awareness,team:&[&'a Object],mut prev:Option<Encounter>,
        approach:Option<&Squad>,target:Ptr,rear:&BTreeSet<Ptr>,assault:Option<&'a Object>,mut evidence:Option<&mut Evidence>,
        coin:Option<&mut dyn FnMut()->bool>)->Result<Event<'a>>{
    let deterministic=coin.is_none();
    if team.is_empty(){return Ok(empty())}
    let w=v.w;
    let (mut near,warning)=neighbors(v,team,&ctx.previous);
    if let Some(log)=evidence.as_deref_mut(){log.neighbor=ids(&near);log.radius=warning;}
    if let Some(s)=approach.filter(|_|!near.is_empty()){routed(v,s,team,&mut near,ctx);}
    near.retain(|&t|team.iter().any(|u|directed(v,u,t)));
    if deterministic{near.extend(v.enemy.iter().copied().filter(|t|building(t)&&team.iter().any(|u|covers(w,t,u,raw(u)))));}
    let mut objective=enemy(v,target);
    if let Some(t)=objective.filter(|t|near.is_empty()&&building(t)&&team.iter().any(|u|gap(raw(u),raw(t))<=warning)){
        if let Some(s)=approach.filter(|s|s.launched&&radius(v,t)==0.){
            let done:Vec<_>=team.iter().filter(|u|v.in_range(u,t)).map(|u|u.pointer_self).collect();
            if !done.is_empty()||s.state.bypass&&!s.state.route.done.is_empty(){return Ok(Event{done,..empty()})}
        }
        near.push(t);
    }
    if near.is_empty()&&prev.as_ref().is_none_or(|p|deterministic&&!staged(ctx,p,team)){return Ok(empty())}
    if !near.is_empty()&&!near.iter().any(|o|o.pointer_self==target){
        let pos=origin(team);
        let leader=team.iter().min_by_key(|o|(d(pos,raw(o)).to_bits(),o.pointer_self)).unwrap();
        objective=best(v,leader,&near,"",f64::INFINITY,false,false,None);
    }
    let target=objective.map_or(0,|o|o.pointer_self);
    let reserve=Reserve::new(v);
    let mut required=HashSet::new();
    let selected=reserve.army(v,&near,team,target,&[],&required);
    let omitted:Vec<_>=near.iter().copied().filter(|t|!selected.iter().any(|o|id(o)==id(t))).collect();
    if deterministic&&!omitted.is_empty(){
        required=incoming(v,team,&omitted,ctx);
        let margin=number_setting(v,"AvoidMargin",3.);
        required.extend(omitted.iter().filter(|t|t.object_type==1&&special(v,t)&&team.iter().any(|u|{
            let r=reach(v,t,u,true);r>0.&&gap(raw(u),raw(t))<=r+margin
        })).map(|t|t.pointer_self));
    }
    near=if required.is_empty(){selected}else{reserve.army(v,&near,team,target,&[],&required)};
    if let Some(p)=prev.as_mut(){
        let mut alive=opponents(v,Some(p));let mut combined=alive.clone();combined.extend(&near);
        let chosen:HashSet<_>=ids(&reserve.army(v,&combined,team,target,&near,&required)).into_iter().collect();
        p.targets.retain(|k,_|chosen.contains(k));p.order.retain(|k|chosen.contains(k));alive.retain(|u|chosen.contains(&u.pointer_self));
        let release=number_setting(v,"EncounterReleaseRadius",22.);
        let touching=alive.iter().any(|t|team.iter().any(|u|gap(raw(u),raw(t))<=release));
        if touching{p.last=v.f;remember(p,&near);}
        if deterministic&&near.is_empty()&&!(touching&&staged(ctx,p,team)){return Ok(empty())}
        if alive.is_empty()||!touching&&v.f.saturating_sub(p.last)>=elapsed_frames(number_setting(v,"EncounterReleaseFrames",150.)){prev=None}
        else if near.is_empty(){return Ok(Event{encounter:prev,near:alive,done:vec![]})}
    }
    if near.is_empty(){return Ok(empty())}
    let excluded=if deterministic{separated(v,roster,ctx,team,&near,warning,rear)}else{HashSet::new()};
    let attacking:Vec<_>=team.iter().copied().filter(|u|!excluded.contains(&u.pointer_self)).collect();
    let plan=positions(v,&attacking,if assault.is_some(){&[]}else{&near},&ctx.owners,deterministic,false,assault);
    let mut sides=nearby(v,&reserve,ctx,team,&near,warning,&plan,target,&excluded,&required);
    if let Some(log)=evidence.as_deref_mut(){
        log.target=target;log.near=ids(&near);log.required=required.into_iter().collect();log.excluded=excluded.into_iter().collect();
        log.local=sides.each_ref().map(|a|ids(a));
    }
    if deterministic{available(v,roster,ctx,team,&mut sides);}
    let key=signature(v,&sides);
    let mut e=prev.unwrap_or_else(||Encounter{last:v.f,..Default::default()});
    e.engaged|=fighting(v,team,&near);e.warning=warning;
    if key!=e.signature||v.f.saturating_sub(e.checked)>=elapsed_frames(number_setting(v,"EncounterRecheckFrames",12.))||e.targets.is_empty(){
        let advancing=!team.iter().any(|u|near.iter().any(|t|v.in_range(u,t)));
        let actors=deterministic.then(||ids(team).into_iter().collect());
        let verdict=predict(v,ctx,&sides,advancing,actors.as_ref(),&plan)?;
        e.grade=verdict.and_then(|r|r.grade);
        e.fight=if let Some(coin)=coin{
            match e.grade{
                Some(-1|0)=>*e.uncertain.get_or_insert_with(coin),
                Some(n)=>n>0,None=>false,
            }
        }else{e.uncertain=None;e.grade.is_some_and(|g|g>=0)};
        e.checked=v.f;e.signature=key;remember(&mut e,&near);
        e.ours=ids(&sides[0]);e.theirs=ids(&sides[1]);
        e.ready=[team.iter().filter(|u|e.ours.contains(&u.pointer_self)&&sides[1].iter().any(|t|v.in_range(u,t))).count(),
            sides[1].iter().filter(|t|team.iter().any(|u|v.in_range(t,u))).count()];
        e.score=verdict.map(|r|[r.lo,r.hi]);
        if let Some(log)=evidence.as_deref_mut(){log.approach=Some(advancing);}
    }
    if let Some(log)=evidence{log.plan=plan;}
    Ok(Event{encounter:Some(e),near,done:vec![]})
}

#[cfg(test)]
impl Encounter{
    pub(super) fn prior(pairs:Vec<Id>,fight:bool,grade:Option<i32>,last:u32,engaged:bool,checked:u32)->Self{
        Self{targets:pairs.iter().copied().collect(),order:pairs.into_iter().map(|p|p.0).collect(),fight,grade,last,engaged,checked,..Default::default()}
    }
}

pub(super) fn defenders<'a>(v:&View<'a>,ctx:&Awareness,foes:&[&'a Object])->Units<'a>{
    let mut teams=nearby(v,&Reserve::new(v),ctx,&[],foes,number_setting(v,"EncounterRadius",12.),&Plan::default(),0,&HashSet::new(),&HashSet::new());
    teams[1].retain(|t|!building(t));std::mem::take(&mut teams[1])
}
pub(super) fn compare<'a>(v:&View<'a>,ctx:&Awareness,ours:&[&'a Object],foes:&[&'a Object],approach:bool,contact:bool,
                           assault:Option<&'a Object>)->Result<Option<i32>>{
    let plan=if (approach||contact||assault.is_some())&&v.enemy.iter().any(|o|building(o)){
        positions(v,ours,foes,&ctx.owners,contact,approach,assault)
    }else{Plan::default()};
    let controlled=contact.then(||ours.iter().filter(|u|ctx.owners.contains(&u.pointer_house)).map(|u|u.pointer_self).collect());
    Ok(predict(v,ctx,&[ours.to_vec(),foes.to_vec()],approach,controlled.as_ref(),&plan)?.and_then(|r|r.grade))
}
pub(super) fn armor<'a>(v:&View<'a>,ctx:&Awareness,s:&Squad,team:&[&'a Object])->Units<'a>{
    if !active(s)||s.home||s.state.front.is_none()||!yes(get(&v.books.cfg.tactical,"Maneuver","UseDirections")){return vec![]}
    let w=v.w;
    let front:Vec<_>=team.iter().copied().filter(|u|matches!(w.name(u),"HTNK"|"MTNK"|"LTNK"|"TNKD")).collect();
    let Some(&lead)=front.iter().min_by_key(|u|gap(raw(u),mid(s.gate)).to_bits())else{return vec![]};
    if home(v,v.h.self_,withdraw::coordinates(origin(&front))){return vec![]}
    let focus=raw(lead);
    let line:Vec<_>=team.iter().copied().filter(|u|gap(focus,raw(u))<=number_setting(v,"FormationRadius",8.)).collect();
    let range=number_setting(v,"EncounterRadius",12.);
    let health=|o:&Object|v.w.types.get(&o.pointer_technotypeclass).map_or(1.,|t|t.strength.max(1)as f64);
    let foes:Vec<_>=v.enemy.iter().copied().filter(|&t|{
        if t.object_type!=1||t.airborne||t.is_harvester||gap(focus,raw(t))>range+6.||salvo(v,t,lead)<0.1*health(lead){return false}
        let r=reach(v,t,lead,false);
        r>=3.&&line.iter().any(|u|{
            let dist=gap(raw(u),raw(t));let to=s.state.route.goals.get(&u.pointer_self).copied().unwrap_or_else(||mid(s.gate));
            dist<=r+3.||t.target_object==u.pointer_self||dist<=range+4.&&road::nearest(raw(u),to,raw(t))<=r+3.
        })
    }).collect();
    if foes.len()<2{return vec![]}
    let value=|u:&Object|w.price(u).max(100)as f64*(u.health as f64/health(u));
    let danger=crate::brain::profiles::compensated(foes.iter().map(|u|value(u)));
    let mut army=crate::brain::profiles::compensated(line.iter().map(|u|value(u)));
    if danger<=army*1.35{return vec![]}
    for u in interrupt::friendly(v){
        if line.iter().any(|o|id(o)==id(u))||ctx.excluded.contains(&u.pointer_self)||gap(focus,raw(u))>range||u.airborne||s.rear.contains(&u.pointer_self){continue}
        if foes.iter().any(|t|v.in_range(u,t)&&salvo(v,u,t)>=0.1*health(t)){
            army+=value(u);if danger<=army*1.35{return vec![]}
        }
    }
    foes
}
pub(super) fn intercepted(v:&View,team:&[&Object],armor:&[&Object])->bool{
    armor.iter().any(|t|team.iter().any(|u|v.in_range(t,u)||t.target_object==u.pointer_self&&t.current_mission==1&&
        gap(raw(t),raw(u))<=number_setting(v,"EncounterRadius",12.)&&!v.eligible(t,u).is_empty()))
}
impl Encounter{
    pub(super) fn overmatched(v:&View,foes:&[&Object],raid:bool)->Self{
        let mut s=Self{last:v.f,intercepted:raid,armor:true,..Default::default()};remember(&mut s,foes);s
    }
    pub(super) fn label(&self)->&'static str{
        if self.armor{"装甲劣势"}else{self.grade.map_or("资料不足",|n|["明显劣势","小劣","接近","小优","明显优势"][(n+2)as usize])}
    }
}

pub(super) fn engagement<'a>(v:&View<'a>,ctx:&Awareness,team:&[&'a Object],near:&[&'a Object])->Units<'a>{
    let radius=number_setting(v,"EncounterRadius",12.);
    let [_,foes]=nearby(v,&Reserve::new(v),ctx,team,near,radius,&Plan::default(),0,&HashSet::new(),&HashSet::new());
    foes
}

#[cfg(test)]
#[test]
fn released_squads_cannot_extend_the_arrival_radius(){
    use super::coordination::tests::{map,state};
    use super::super::tests::replay_setup;
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let tanks= [(101,1,30),(102,1,21),(103,1,17),(104,2,39)].map(|(p,h,x)|
        serde_json::json!([p,p+1000,h,"HTNK",1,x*256+128,20*256+128,400,900,5,0,false,false]));
    let data=serde_json::json!({"frame":900,"houses":[[1,1,false,0],[2,2,false,0]],"units":tanks});
    let s=state(&mut w,&data);
    let intel=crate::special::Intel::default();
    let snap=super::desolator::tests::fixture(&intel,&w,&s);
    let v=View::build(&snap,&s.houses[0]);
    let team=[snap.index[&101],snap.index[&102],snap.index[&103]];
    let ctx=Awareness::default();
    for (age,retreat,released,expected) in [
        (599,false,false,true),(600,false,false,true),(601,false,false,false),
        (600,true,false,false),(599,false,true,false),(600,false,true,false)
    ]{
        let mut roster=Roster::default();
        let mut squad=Squad{retreat,..Default::default()};
        squad.state.released=released;
        squad.state.commitment=Some(Commitment{
            frame:v.f-age,identity:team.iter().map(|u|id(u)).collect(),
            targets:HashSet::from([104]),..Default::default()
        });
        roster.squads.push(squad);
        let excluded=separated(&v,&roster,&ctx,&team,&[snap.index[&104]],12.,&BTreeSet::new());
        assert_eq!(!excluded.contains(&102),expected,"{age} {retreat} {released}");
        assert!(excluded.contains(&103));
    }
}
