use super::*;
use super::super::timing;
use withdraw::{coordinates,vector,length};
use circles::{Cost,Protection};
use std::collections::BinaryHeap;
type Id=(Ptr,u32,Ptr);
type Units<'a>=Vec<&'a Object>;
type Slots=BTreeMap<Ptr,Pos>;
type YardKey=(u64,u64,u64,Vec<(Ptr,u32,Ptr,Pos)>,Vec<Ptr>);
#[derive(Default)]
pub(super) struct Push{
    key:Option<YardKey>,pub(super) routes:indexmap::IndexMap<Ptr,f64>,pub(super) verdict:Assessment,
    hp:HashMap<Id,(u32,i32)>,observed:BTreeMap<(Id,Id),u32>,seen:Option<u32>,events:Vec<(Ptr,Ptr)>,
}
#[derive(Default,Debug)]
pub(super) struct Assessment{
    pub advance:bool,pub target:Ptr,pub ours:Vec<Ptr>,pub theirs:Vec<Ptr>,pub grade:Option<i32>,pub empty:bool,
}
#[derive(Default,Debug,Clone)]
pub(super) struct March{
    pub returning:bool,pub layout:Option<(u32,Slots)>,pub rolling:Option<(Vec<(Ptr,u32)>,u32,Slots)>,
    pub wait:Option<(Vec<(Ptr,u32)>,Pos,BTreeMap<Ptr,Vector>)>,
}
fn id(o:&Object)->Id{(o.pointer_self,o.unique_id,o.pointer_house)}
fn ids(units:&[&Object])->Vec<(Ptr,u32)>{units.iter().map(|o|(o.pointer_self,o.unique_id)).collect()}
fn enough(units:&[&Object],all:&Members)->bool{ready(units.iter().filter_map(|u|all.get(&u.pointer_self)))}
fn perimeter(v:&View,b:&Object,macro_map:bool)->Vec<Pos>{
    let(x,y)=point(b);let size=v.w.size(b.pointer_technotypeclass);
    (x-1..=x+size.w).flat_map(|i|(y-1..=y+size.h).map(move|j|(i,j))).filter(|&p|passable(v,p,macro_map)).collect()
}
fn passable(v:&View,p:Pos,macro_map:bool)->bool{
    if !macro_map{return march::allowed(v,p,1)}
    !v.snap.occupied.contains(&p)&&v.w.nav.idx.get(&p).is_some_and(|&i|v.w.ground.land[i as usize])
}
pub(super) fn distances(v:&View,from:&[&Object],targets:&[&Object],limit:f64)->indexmap::IndexMap<Ptr,f64>{
    routes(v,from,targets,limit,false)
}
pub(super) fn routes(v:&View,from:&[&Object],targets:&[&Object],limit:f64,macro_map:bool)->indexmap::IndexMap<Ptr,f64>{
    // Preserve first arrival at each building. Identical perimeter cells
    // follow the order of the requested targets.
    let mut found=indexmap::IndexMap::new();
    if from.is_empty()||targets.is_empty(){return found}
    let mut goals=HashMap::<Pos,Vec<Ptr>>::new();
    for b in targets{for p in perimeter(v,b,macro_map){goals.entry(p).or_default().push(b.pointer_self);}}
    let nav=&v.w.nav;let mut queue=BinaryHeap::new();let mut costs=vec![f64::INFINITY;nav.cells.len()];
    for b in from{for p in perimeter(v,b,macro_map){
        let i=nav.idx[&p]as usize;if costs[i]==0.{continue}
        costs[i]=0.;queue.push(Reverse((0u64,p,i)));
    }}
    while let Some(Reverse((n,p,i)))=queue.pop(){
        let d=f64::from_bits(n);if d>limit{break}if costs[i]!=d{continue}
        if let Some(ids)=goals.get(&p){
            for &key in ids{found.entry(key).or_insert(d);}
            if found.len()==targets.len(){break}
        }
        for &(j,step)in &v.w.ground.edges[i]{
            let q=nav.cells[j];let cost=d+step;
            if cost<=limit&&cost<costs[j]&&passable(v,q,macro_map){
                costs[j]=cost;queue.push(Reverse((cost.to_bits(),q,j)));
            }
        }
    }
    found
}
impl Push{
    pub(super) fn target<'a>(&mut self,v:&View<'a>,owners:&[Ptr])->Option<&'a Object>{
        let limit=number_setting(v,"TankPressureDistance",68.);
        let buildings:Units=v.snap.s.objects.iter().filter(|o|live(o)&&o.object_type==6).collect();
        let key=(v.snap.s.economy_session_id,v.w.ground.revision,limit.to_bits(),buildings.iter().map(|o|at(o)).collect(),owners.to_vec());
        if self.key.as_ref()!=Some(&key){
            let yards:Units=buildings.into_iter().filter(|o|yes(v.w.catalog.get(v.w.name(o),"ConstructionYard"))).collect();
            let own:Units=yards.iter().copied().filter(|o|owners.contains(&o.pointer_house)).collect();
            let targets:Units=yards.iter().copied().filter(|o|enemy(v,o.pointer_self).is_some()).collect();
            self.routes=distances(v,&own,&targets,limit);
            // Persist the same stable unit order across team updates.
            self.routes.sort_unstable_keys();self.key=Some(key);
        }
        // A defeated or newly allied owner can leave a yard on the map.
        // Rank the remaining hostile yards, even when the routes are cached.
        v.enemy.iter().copied().filter(|b|b.object_type==6).filter_map(|b|
            self.routes.get(&b.pointer_self).map(|d|((d.to_bits(),b.pointer_self),b)))
            .min_by_key(|(key,_)|*key).map(|(_,b)|b)
    }
    pub(super) fn attacks(&mut self,v:&View,owners:&[Ptr])->&[(Ptr,Ptr)]{
        if self.seen==Some(v.f){return &self.events}
        self.seen=Some(v.f);
        let ours:HashMap<_,_>=v.snap.s.objects.iter().filter(|o|live(o)&&owners.contains(&o.pointer_house)).map(|o|(id(o),o)).collect();
        let theirs:HashMap<_,_>=v.enemy.iter().map(|&o|(id(o),o)).collect();
        let hurt:HashSet<_>=ours.iter().filter_map(|(&k,t)|self.hp.get(&k).filter(|&&(frame,hp)|v.f>frame&&v.f-frame<=30&&t.health<hp).map(|_|k)).collect();
        self.observed.retain(|(a,b),f|theirs.contains_key(a)&&ours.contains_key(b)&&v.f.saturating_sub(*f)<=30);
        let mut events=BTreeSet::new();let mut current=self.observed.clone();
        for &u in &v.enemy{
            let Some(&t)=v.snap.index.get(&u.target_object)else{continue};
            if ours.contains_key(&id(t))&&v.in_range(u,t)&&(matches!(u.current_mission,1|15|29)||hurt.contains(&id(t))){
                let pair=(id(u),id(t));events.insert(pair);current.insert(pair,v.f);
            }
        }
        for (&(a,b),&f)in &self.observed{
            if hurt.contains(&b)&&f<v.f&&v.in_range(theirs[&a],ours[&b]){events.insert((a,b));current.insert((a,b),f);}
        }
        self.observed=current;self.hp=ours.iter().map(|(&k,o)|(k,(v.f,o.health))).collect();
        self.events=events.into_iter().map(|(a,b)|(a.0,b.0)).collect();&self.events
    }
}
impl Director{
    fn assess<'a>(&self,v:&View<'a>,target:&'a Object)->Result<Assessment>{
        let owners=&self.awareness.owners;
        let active:HashSet<_>=self.roster.squads.iter().filter(|s|s.state.task==Assignment::Pressure&&!s.state.pressure.returning)
            .flat_map(|s|s.members.iter().copied()).collect();
        let mut home=HashSet::new();let mut reserve=HashSet::new();
        for g in &v.snap.troops.list{
            let ours=owners.contains(&g.owner);
            if !ours&&!contact::shared(v,target.pointer_house,g.owner){continue}
            if !g.members.iter().any(|p|v.snap.index.get(p).is_some_and(|o|contact::home(v,g.owner,raw(o)))){continue}
            if ours{home.extend(g.members.iter().copied())}else{reserve.extend(g.members.iter().copied())}
        }
        let armed=|u:&Object|v.w.profile(u).is_some_and(|t|!t.weapons.is_empty())&&v.snap.participant(u);
        let enemies:Units=v.enemy.iter().copied().filter(|o|contact::shared(v,target.pointer_house,o.pointer_house)&&armed(o)&&
            (o.object_type==6||reserve.contains(&o.pointer_self))).collect();
        let ours:Units=v.snap.s.objects.iter().filter(|o|live(o)&&o.object_type!=6&&owners.contains(&o.pointer_house)&&
            !self.awareness.excluded.contains(&o.pointer_self)&&armed(o)&&(active.contains(&o.pointer_self)||home.contains(&o.pointer_self))&&
            (matches!(self.escorts.task(v,o),"JJ"|"T1TANK"|"YURITANK"|"WUZHI")||enemies.iter().any(|t|v.in_range(o,t)))).collect();
        let towers=v.snap.s.objects.iter().filter(|o|live(o)&&o.object_type==6&&owners.contains(&o.pointer_house)&&armed(o)).collect();
        let mut guards=[towers,enemies.clone()];contact::batteries(v,&mut guards,&contact::Plan::default());
        let mut army=ours.clone();army.append(&mut guards[0]);
        let plan=contact::positions(v,&army,&[],owners,false,true,Some(target));
        let mut battle=[army.clone(),enemies.clone()];contact::batteries(v,&mut battle,&plan);
        let empty=battle[1].is_empty();battle[0]=army;
        let grade=if empty{None}else{contact::predict(v,&self.awareness,&battle,true,None,&plan)?.and_then(|r|r.grade)};
        Ok(Assessment{advance:!ours.is_empty()&&(empty||grade.is_some_and(|g|g>=1)),target:target.pointer_self,
            ours:ours.iter().map(|o|o.pointer_self).collect(),theirs:enemies.iter().map(|o|o.pointer_self).collect(),grade,empty})
    }
}

pub(super) fn core<'a>(v:&View,team:&[&'a Object])->&'a Object{
    let limit=number_setting(v,"FormationRadius",8.);
    *team.iter().min_by_key(|u|{
        let mut n=0;
        let total=crate::brain::profiles::compensated(team.iter().map(|t|{
            let d=gap(raw(u),raw(t));if d<=limit{n+=1;}d
        }));
        (Reverse(n),total.to_bits(),u.pointer_self)
    }).unwrap()
}
fn clear(t:&Exposure,p:Vector,margin:f64)->bool{!t.towers.iter().any(|b|t.covered(b,p,margin))}
fn route(v:&View,u:&Object,goal:Vector,cost:&Cost,look:f64)->Option<(Vector,Option<f64>)>{
    let t=&cost.exposure;
    if t.defended(){
        let len=d(goal,raw(u));let max=(len.max(4.)*number_setting(v,"DetourRatio",2.)).min(len+number_setting(v,"DetourExtra",40.));
        for margin in [1.25,0.125]{
            if !clear(t,goal,margin){continue}
            if let Some(path)=march::vector_detour(v,u,goal,0.,&HashSet::new(),&[],None,12000,max,|a,b|t.margin(a,vector(b),margin)){
                if !path.is_empty(){
                    return cost.leg(v,u,&path.into_iter().map(vector).collect::<Vec<_>>(),look,|q|t.margin(raw(u),q,margin)).map(|q|(q,Some(margin)))
                }
            }
        }
    }
    let path=cost.route(v,u,goal,None,false,true,false,&HashSet::new())?;
    cost.leg(v,u,&path,look,|_|true).map(|q|(q,None))
}
pub(super) fn move_member<'a>(v:&View<'a>,u:&'a Object,goal:Vector,reason:&str,target:Ptr,protection:&Protection)->Action{
    let mut a=Action::direct(Purpose::Advance,Step::Hold,0,reason);
    if d(goal,raw(u))<=0.6{return a}
    let cost=Cost::new(v,u,&[],protection);
    let Some((leg,margin))=route(v,u,goal,&cost,f64::INFINITY)else{a.reason.push_str(":route wait");return a};
    a.move_leg(u,leg,0.,d(leg,raw(u))+1.,vec![]);a.target=target;
    let price=cost.segment(vector(raw(u)),leg);
    if margin.is_none(){a.limits.cost=Some(price)}else{a.limits.protected_cost=Some(price)}
    a.tower_safe=true;a.limits.radiation=!cost.exposure.radiation.is_empty();a.limits.rerouted=true;a
}
fn slots(v:&View,team:&[&Object],from:Pos,target:&Object)->Slots{
    let end=raw(target);let dx=(end.0-from.0)as f64;let dy=(end.1-from.1)as f64;
    let n=dx.hypot(dy).max(1.);let(hx,hy)=(dx/n,dy/n);
    let columns=((team.len()as f64*1.5).sqrt().ceil()as usize).max(2);let rows=team.len().div_ceil(columns);
    let mut desired=vec![];
    for i in 0..rows{for j in 0..columns{
        let along=i as f64-(rows-1)as f64/2.;let lateral=j as f64-(columns-1)as f64/2.;
        desired.push((from.0 as f64+(-hy*lateral-hx*along)*384.,from.1 as f64+(hx*lateral-hy*along)*384.))
    }}
    let mut reserved=HashSet::new();let mut result=Slots::new();let mut ordered=team.to_vec();
    ordered.sort_by_key(|o|(gap(raw(o),from).to_bits(),o.pointer_self));
    for u in ordered{
        let t=Exposure::new(v,u);let mut options=vec![];
        for &q in &desired{
            let(x,y)=circles::cell(q);
            for p in [(x,y),(x+1,y),(x-1,y),(x,y+1),(x,y-1)]{
                if reserved.contains(&p)||!march::allowed(v,p,march::domain(v,u)){continue}
                let pos=mid(p);
                if !t.radiation.iter().all(|&(a,r)|d(a,pos)>=r)||!clear(&t,vector(pos),1.25){continue}
                options.push(((d(q,pos)*3.+gap(raw(u),pos)).to_bits(),pos,p));
            }
        }
        if let Some((_,q,p))=options.into_iter().min(){reserved.insert(p);result.insert(u.pointer_self,q);}
    }
    result
}
impl Director{
    fn assemble_pressure<'a>(&mut self,v:&View<'a>,i:usize,team:&[&'a Object],all:&Members,out:&mut Actions)->Option<Units<'a>>{
        let s=&mut self.roster.squads[i];
        let target=enemy(v,s.target)?;let at=raw(core(v,team));let radius=number_setting(v,"AssemblyRadius",5.);
        let local:Units=team.iter().copied().filter(|u|gap(raw(u),at)<=radius&&march::distance(v,u,at,0.5,radius)<=radius).collect();
        let (f,places)=s.state.pressure.layout.get_or_insert_with(||(v.f,slots(v,team,at,target)));
        if enough(&local,all)&&(local.len()==team.len()||v.f.saturating_sub(*f)>=elapsed_frames(formation_wait(v))){
            for &u in team{
                if !local.iter().any(|o|o.pointer_self==u.pointer_self){
                    s.rear.insert(u.pointer_self);
                    out.insert(u.pointer_self,move_member(v,u,vector(at),"T1TANK:pressure join body",0,&self.protection));
                }
            }
            return Some(local)
        }
        for &u in team{
            if let Some(&q)=places.get(&u.pointer_self){out.insert(u.pointer_self,move_member(v,u,vector(q),"T1TANK:pressure gather",0,&self.protection));}
        }
        None
    }
    fn rolling<'a>(&mut self,v:&View<'a>,i:usize,team:&[&'a Object],target:&'a Object,out:&mut Actions){
        let s=&mut self.roster.squads[i];let body=core(v,team);
        let mut identity=ids(team);identity.sort_unstable();
        let state=&mut s.state.pressure.rolling;
        if state.as_ref().is_none_or(|(keys,f,slots)|identity!=*keys||v.f>=*f||
            team.iter().any(|u|slots.get(&u.pointer_self).is_none_or(|&q|gap(raw(u),q)<1.5))){
            let Some(fire)=timing::firing(v,body,target,&self.awareness.owners)else{return};
            let goal=if fire.stop==0.{vector(fire.goal)}else{escort::toward(vector(fire.goal),vector(raw(body)),fire.stop.min(gap(raw(body),fire.goal)))};
            let cost=Cost::new(v,body,&[],&self.protection);
            let Some((step,margin))=route(v,body,goal,&cost,4.5)else{
                for &u in team{out.insert(u.pointer_self,clash::engage(v,u,target,&self.awareness.owners,"T1TANK:pressure advance"));}
                return
            };
            let at=vector(raw(body));let dx=step.0-at.0;let dy=step.1-at.1;
            let mut slots=Slots::new();let mut reserved=HashSet::new();
            let mut ordered=team.to_vec();ordered.sort_by_key(|u|u.pointer_self);
            for u in ordered{
                let cost=Cost::new(v,u,&[],&self.protection);let clearance=margin.unwrap_or(0.125);
                let open=clear(&cost.exposure,step,clearance);
                let (a,b)=vector(raw(u));let goal=if gap(raw(body),raw(u))>number_setting(v,"AssemblyRadius",5.){step}else{(a+dx,b+dy)};
                let(x,y)=circles::cell(goal);let mut options=vec![];
                for a in x-2..=x+2{for b in y-2..=y+2{
                    let p=(a,b);let pos=mid(p);
                    if reserved.contains(&p)||!march::allowed(v,p,march::domain(v,u))||open&&!clear(&cost.exposure,vector(pos),clearance){continue}
                    options.push(((d(goal,pos)+cost.penalty(vector(pos))).to_bits(),pos,p));
                }}
                if let Some((_,q,p))=options.into_iter().min(){reserved.insert(p);slots.insert(u.pointer_self,q);}
            }
            *state=Some((identity,deadline(v.f,formation_wait(v)),slots));
        }
        let slots=&state.as_ref().unwrap().2;
        for &u in team{
            if let Some(&goal)=slots.get(&u.pointer_self){
                out.insert(u.pointer_self,move_member(v,u,vector(goal),"T1TANK:pressure advance",target.pointer_self,&self.protection));
            }
        }
    }
}

pub(super) fn safe(v:&View,u:&Object,q:Vector)->bool{
    let probe=coordinates(q);
    for &t in &v.enemy{
        let separation=if t.object_type==6{
            let (a,b)=point(t);let size=v.w.size(t.pointer_technotypeclass);
            let (x,y)=(q.0/256.,q.1/256.);
            (a as f64-x).max(x-(a+size.w)as f64).max(0.).hypot((b as f64-y).max(y-(b+size.h)as f64).max(0.))
        }else{d(q,raw(t))};
        if separation>radius(v,u).max(radius(v,t))+1.5{continue}
        let ours=v.eligible(u,t).into_iter().filter(|a|v.w.clear_shot(u,probe,t,raw(t),a));
        let theirs=v.eligible(t,u).into_iter().filter(|a|v.w.clear_shot(t,raw(t),u,probe,a));
        let r=ours.chain(theirs).map(|a|a.range).fold(0.,f64::max);
        if r>0.&&separation<=r+1.5{return false}
    }
    true
}
fn wait(v:&View,u:&Object,foes:&[&Object],goal:Option<Vector>)->Action{
    let reason="T1TANK:pressure wait";
    let mut a=Action::direct(Purpose::Guard,Step::Hold,0,reason);a.safety=true;
    let p=vector(raw(u));
    if let Some(q)=goal.filter(|&q|circles::samples(p,q).all(|r|safe(v,u,r))){
        a.reason.push_str(" formation");
        if length(p,q)>0.6{a.move_leg(u,q,0.,number_setting(v,"FormationRadius",8.)+2.,vec![])}
        return a
    }
    if !safe(v,u,p){
        let reach=|t:&Object,b:&Object|v.eligible(t,b).iter().map(|a|a.range).fold(0.,f64::max);
        let zones:Vec<_>=foes.iter().map(|&t|{
            let mut r=reach(u,t).max(reach(t,u))+1.5;
            if t.object_type==6{
                let edge=crate::brain::clearance::bounds_distance(raw(u),point(t),v.w.size(t.pointer_technotypeclass));
                r+=(gap(raw(u),raw(t))-edge).max(0.);
            }
            (t,r)
        }).collect();
        let score=|(t,r):&(&Object,f64)|gap(raw(u),raw(t))-*r;
        if let Some(&(t,r))=zones.iter().min_by(|a,b|score(a).total_cmp(&score(b))){
            let goal=escort::toward(vector(raw(t)),p,(r+0.5).max(gap(raw(u),raw(t))));
            let max=number_setting(v,"RetreatDistance",8.)*2.;
            let q=withdraw::safe_point(v,u,goal,&zones,0.25,max);
            if length(p,q)>=0.6{
                if length(p,q)>0.6{a.move_leg(u,q,0.,max,vec![]);}
                return a
            }
        }
    }
    let seen:Units=v.enemy.iter().copied().filter(|t|v.in_range(u,t)).collect();
    if let Some(t)=contact::best(v,u,&seen,"",f64::INFINITY,true,false,None){
        a.step=Step::Attack;a.target=t.pointer_self;a.stationary=true;
    }
    a
}
impl Director{
    pub(super) fn pressure_home<'a>(&mut self,v:&View<'a>,i:usize,reason:&str,out:&mut Actions){
        let s=&self.roster.squads[i];if clash::protected(s,&self.awareness.priority){return}
        let units=self.assigned_body(v,i,false);if units.is_empty(){return}
        let s=&mut self.roster.squads[i];let march=&mut s.state.pressure;
        march.returning=true;march.rolling=None;march.layout=None;
        self.awareness.formations.remove(&s.id);clash::engaged(s,None);
        let arrived=!s.members.iter().any(|p|self.awareness.priority.contains(p))&&units.iter().all(|u|contact::home(v,v.h.self_,raw(u)));
        if arrived{s.state.released=true;}
        for u in units{
            let p=u.pointer_self;
            if arrived{
                out.entry(p).or_insert_with(||self.watch.guard(v,&self.awareness,u,&format!("T1TANK:pressure {reason}"),false,false));
            }else if !self.watch.defenders.contains(&p){
                out.insert(p,self.watch.post(v,u,"T1TANK:pressure return home",true));
            }
        }
    }
    pub(super) fn pressure_contact<'a>(&mut self,v:&View<'a>,i:usize,team:&[&'a Object],out:&mut Actions)->Result<bool>{
        let touching=contact::fighting(v,team,&v.enemy);
        self.refresh(out);
        let s=&self.roster.squads[i];let assault=if touching{None}else{enemy(v,s.target)};
        let event=contact::encounter_with_objective(v,&self.roster,&self.awareness,team,s.state.battle.clone(),None,s.target,&s.rear,assault,None)?;
        let s=&mut self.roster.squads[i];let near=event.near;
        let Some(mut e)=event.encounter else{clash::engaged(s,None);return Ok(false)};
        if !near.iter().any(|t|team.iter().any(|u|!v.eligible(t,u).is_empty())){
            clash::engaged(s,None);
            for &u in team{
                if let Some(t)=contact::best(v,u,&near,"",f64::INFINITY,false,false,None){
                    out.insert(u.pointer_self,clash::engage(v,u,t,&self.awareness.owners,"T1TANK:pressure unopposed objective"));
                }
            }
            return Ok(true)
        }
        e.fight=e.grade.is_some_and(|g|g>=1);
        let retreat=!e.fight&&(e.engaged||e.grade.is_some_and(|g|g<=-2));
        let fight=e.fight;let grade=e.label();clash::engaged(s,Some(e));
        if retreat{self.pressure_home(v,i,"local advantage lost",out);return Ok(true)}
        if fight{
            if near.iter().all(|t|crate::brain::fire::target_domain(t)==3)&&team.iter().all(|u|near.iter().all(|t|v.eligible(u,t).is_empty())){
                let threats:Units=near.iter().copied().filter(|t|team.iter().any(|u|!v.eligible(t,u).is_empty())).collect();
                if !threats.is_empty(){
                    self.awareness.formations.remove(&s.id);s.state.escape=false;
                    if s.state.exit.path.as_ref().is_some_and(|a|a.reason=="T1TANK:formation point under fire"){s.state.exit.path=None;}
                    self.fallback.single(v,team,&threats,"T1TANK:avoid untargetable contact",false,out);return Ok(true)
                }
            }
            if !touching{return Ok(false)}
            let mut reserved=HashMap::new();
            for &u in team{
                if let Some(t)=contact::best(v,u,&near,"",f64::INFINITY,false,true,Some(&reserved)){
                    out.insert(u.pointer_self,clash::engage(v,u,t,&self.awareness.owners,&format!("T1TANK:pressure contact {grade}")));
                    if v.in_range(u,t){*reserved.entry(t.pointer_self).or_insert(0.)+=contact::salvo(v,u,t);}
                }
            }
            return Ok(true)
        }
        let at=origin(team);
        let Some(&t)=near.iter().min_by_key(|t|d(at,raw(t)).to_bits())else{return Ok(false)};
        let key=ids(team);let prior=&mut s.state.pressure.wait;
        if prior.as_ref().is_none_or(|(k,pos,_)|k!=&key||gap(*pos,raw(t))>2.){
            *prior=Some((key,raw(t),formation::centered(v,&self.awareness,team,t,&near).unwrap_or_default()));
        }
        let goals=&prior.as_ref().unwrap().2;
        for u in team{out.insert(u.pointer_self,wait(v,u,&near,goals.get(&u.pointer_self).copied()));}
        Ok(true)
    }
    pub(super) fn pressure_issue<'a>(&mut self,v:&View<'a>,i:usize,all:&Members,out:&mut Actions)->Result<()>{
        let s=&self.roster.squads[i];
        if s.home{return Ok(())}
        if s.state.pressure.returning{self.pressure_home(v,i,"finish physical return",out);return Ok(())}
        let busy=self.awareness.priority.clone();
        let mut team=self.members(v,i,&busy,out);team.retain(|u|!out.get(&u.pointer_self).is_some_and(|a|a.safety));
        if team.is_empty(){return Ok(())}
        let count=team.len();let events=self.push.attacks(v,&self.awareness.owners);
        team.retain(|&u|{
            let threats:Units=events.iter().filter(|(_,ally)|*ally!=u.pointer_self&&gap(raw(u),raw(v.snap.index[ally]))<=5.)
                .map(|(t,_)|v.snap.index[t]).collect();
            let Some(t)=contact::best(v,u,&threats,"",f64::INFINITY,false,false,None)else{return true};
            let a=clash::engage(v,u,t,&self.awareness.owners,"T1TANK:pressure support nearby ally under attack");
            let blocked=a.reason.ends_with(":no firing position");out.insert(u.pointer_self,a);blocked
        });
        if team.is_empty(){return Ok(())}
        let support=count!=team.len();
        if !self.roster.squads[i].launched&&!contact::fighting(v,&team,&v.enemy){
            let Some(local)=self.assemble_pressure(v,i,&team,all,out)else{return Ok(())};
            team=local;self.roster.squads[i].launched=true;
        }
        if self.pressure_contact(v,i,&team,out)?{return Ok(())}
        if !support&&!enough(&team,all){self.pressure_home(v,i,"below minimum",out);return Ok(())}
        if !self.roster.squads[i].launched{
            let Some(local)=self.assemble_pressure(v,i,&team,all,out)else{return Ok(())};
            team=local;self.roster.squads[i].launched=true;
        }
        if let Some(t)=enemy(v,self.roster.squads[i].target){self.rolling(v,i,&team,t,out);}
        Ok(())
    }
}

impl Director{
    fn watch_reserves<'a>(&mut self,v:&View<'a>,tanks:&[&'a Object],reason:&str,unassigned:bool,out:&mut Actions){
        for &u in tanks{
            let p=u.pointer_self;
            if out.contains_key(&p)||unassigned&&self.roster.squads.iter().any(|s|s.members.contains(&p)){continue}
            let a=self.watch.guard(v,&self.awareness,u,reason,false,false);
            if !unassigned||!guard::leave(v,u,&a){out.insert(p,a);}
        }
    }
    pub(super) fn pressure<'a>(&mut self,v:&View<'a>,tanks:&[&'a Object],all:&Members,out:&mut Actions)->Result<bool>{
        let Some(yard)=self.push.target(v,&self.awareness.owners)else{
            self.push.verdict=Assessment::default();
            for i in 0..self.roster.squads.len(){
                let s=&self.roster.squads[i];
                if s.state.task==Assignment::Pressure&&!s.state.released{self.pressure_home(v,i,"nearby yard lost",out);}
            }
            self.roster.squads.retain(|s|!s.state.released);
            if self.roster.squads.iter().any(|s|s.state.task==Assignment::Pressure){
                self.watch_reserves(v,tanks,"T1TANK:await pressure return",false,out);
                return Ok(true)
            }
            return Ok(false)
        };
        self.push.verdict=self.assess(v,yard)?;
        let target=yard.pointer_self;
        self.roster.squads.retain(|s|!s.state.released);
        let moving=|s:&&Squad|!s.state.pressure.returning;
        if let Some(first)=self.roster.squads.iter().filter(moving).map(|s|s.id).next(){
            if self.roster.squads.iter().filter(moving).any(|s|s.state.task!=Assignment::Pressure){
                let members=self.roster.squads.iter().filter(moving).flat_map(|s|s.members.iter().copied()).collect();
                for s in self.roster.squads.iter().filter(moving){self.awareness.formations.remove(&s.id);}
                self.roster.squads.retain(|s|s.state.pressure.returning||s.id==first);
                let s=self.roster.squads.iter_mut().find(|s|s.id==first).unwrap();
                s.members=members;s.rear.clear();s.launched=false;s.retreat=false;s.state.regroup=false;s.state.escape=false;
                clash::engaged(s,None);
            }
            let lead=self.roster.squads.iter_mut().find(|s|s.id==first).unwrap();lead.state.task=Assignment::Pressure;lead.target=target;
        }
        let returning:HashSet<_>=self.roster.squads.iter().filter(|s|s.state.pressure.returning).flat_map(|s|s.members.iter().copied()).collect();
        for i in 0..self.roster.squads.len(){
            if self.roster.squads[i].state.pressure.returning{self.pressure_home(v,i,"finish physical return",out)}
        }
        if !self.push.verdict.advance{
            for i in 0..self.roster.squads.len(){
                let s=&self.roster.squads[i];
                if !s.state.pressure.returning&&!s.state.released{self.pressure_home(v,i,"base advantage missing",out)}
            }
            self.watch_reserves(v,tanks,"T1TANK:pressure base advantage missing",false,out);
            self.roster.squads.retain(|s|!s.state.released);
            return Ok(true)
        }
        let mut first=self.roster.squads.iter().position(|s|!s.state.pressure.returning&&!s.state.released);
        let pool:Units=tanks.iter().copied().filter(|u|{
            let p=u.pointer_self;
            !returning.contains(&p)&&!out.contains_key(&p)&&first.is_none_or(|i|!self.roster.squads[i].members.contains(&p))&&march::start(v,u)
        }).collect();
        if let Some(i)=first{
            let core=self.assigned_body(v,i,true);
            let s=&mut self.roster.squads[i];
            for u in pool{
                if !core.is_empty()&&allocation::distance(v,u,&core).is_finite(){
                    s.members.insert(u.pointer_self);
                    if s.launched||s.state.pressure.layout.is_some(){s.rear.insert(u.pointer_self);}
                }
            }
        }else if enough(&pool,all){
            let seed=*pool.iter().min_by_key(|u|march::distance(v,u,raw(yard),4.,f64::INFINITY).to_bits()).unwrap();
            let team:Units=pool.into_iter().filter(|u|march::distance(v,u,raw(seed),0.5,f64::INFINITY).is_finite()).collect();
            if enough(&team,all){
                first=Some(self.roster.squads.len());
                let s=Squad{id:self.roster.next,target,members:team.iter().map(|u|u.pointer_self).collect(),
                    state:State{task:Assignment::Pressure,..Default::default()},..Default::default()};
                self.roster.next+=1;self.roster.squads.push(s);
            }
        }
        if let Some(i)=first{self.pressure_issue(v,i,all,out)?;}
        self.watch_reserves(v,tanks,"T1TANK:pressure await minimum",true,out);
        self.roster.squads.retain(|s|!s.state.released);Ok(true)
    }
}


#[cfg(test)]
mod revision_tests{
    use super::*;
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::{fixture,equal};
    use crate::brain::directions::tests::replay_setup;
    use serde_json::{json,Value};

    #[test]
    fn pressure_target_after_terrain_update(){
        let Some((mut w,dir))=replay_setup()else{return};
        w.cfg.tactical.get_mut("Maneuver").unwrap().insert("TankPressureDistance".into(),"68".into());
        let file=std::fs::File::open(dir.parent().unwrap().join("yard23b.json.gz")).unwrap();
        let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
        let mut cliff=None;let mut frames=0;let mut bad=0;
        for (i,seq) in cases.iter().enumerate(){
            let mut push=Push::default();
            for r in seq{
                let blocked=r["cliff"]==true;
                if cliff!=Some(blocked){cliff=Some(blocked);map(&mut w,blocked);}
                let s=state(&mut w,r);let intel=crate::special::Intel::default();
                let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
                let id=push.target(&v,&[1]).map_or(0,|u|u.pointer_self);
                let got=json!([id,push.routes.iter().collect::<Vec<_>>()]);
                let want=json!([r["push"],r["routes"]]);
                if !equal(&got,&want){bad+=1;eprintln!("{i} f{} got {got} vs {want}",v.f);}
                frames+=1;
            }
        }
        assert_eq!((frames,bad),(42,0));
    }
}
