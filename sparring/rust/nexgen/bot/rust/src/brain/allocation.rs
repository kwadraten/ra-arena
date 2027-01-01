use super::*;
use std::collections::BinaryHeap;
use crate::brain::clearance::bounds_distance;
// A bridge or tunnel update can change reachability with every building unchanged.
type FieldKey=(u64,u64,Vec<(Ptr,Pos,Ptr,i32,i32,bool)>,u64);
#[derive(Default)]
pub(super) struct Fields{
    key:Option<FieldKey>,dist:Vec<f64>,
}
impl Fields{
    fn update(&mut self,v:&View){
        let limit=number_setting(v,"FieldDistance",68.);
        let buildings:Vec<_>=v.snap.s.objects.iter().filter(|o|live(o)&&o.object_type==6&&v.snap.s.houses.iter().any(|h|
            h.self_==o.pointer_house&&!matches!(h.name.as_str(),"Neutral"|"Special"))).map(|o|{
            let size=v.w.size(o.pointer_technotypeclass);
            (o.pointer_self,point(o),o.pointer_house,size.w,size.h,contact::shared(v,v.h.self_,o.pointer_house))
        }).collect();
        let key=(v.snap.s.economy_session_id,limit.to_bits(),buildings,v.w.ground.revision);
        if self.key.as_ref()==Some(&key){return}
        let nav=&v.w.nav;
        self.dist.clear();self.dist.resize(nav.cells.len(),f64::INFINITY);
        let mut queue=BinaryHeap::new();
        for &(id,at,_,width,height,home)in &key.2{
            if !home{continue}
            let size=v.w.size(v.snap.index[&id].pointer_technotypeclass);
            for x in at.0-1..=at.0+width{for y in at.1-1..=at.1+height{
                let p=(x,y);
                if !march::allowed(v,p,1){continue}
                let j=nav.idx[&p]as usize;let cost=bounds_distance(mid(p),at,size);
                if cost<self.dist[j]{self.dist[j]=cost;queue.push(Reverse((cost.to_bits(),p,j)));}
            }}
        }
        while let Some(Reverse((b,_,j)))=queue.pop(){
            let cost=f64::from_bits(b);
            if self.dist[j]!=cost{continue}
            for &(k,edge)in &v.w.ground.edges[j]{
                let n=cost+edge;let cell=nav.cells[k];
                if n<=limit&&n<self.dist[k]&&march::allowed(v,cell,1){self.dist[k]=n;queue.push(Reverse((n.to_bits(),cell,k)));}
            }
        }
        self.key=Some(key);
    }
    pub fn distance(&self,v:&View,u:&Object)->f64{
        v.w.nav.idx.get(&point(u)).and_then(|&i|self.dist.get(i as usize)).copied().unwrap_or(f64::INFINITY)
    }
    pub fn targets(&mut self,v:&View,fronts:bool)->Vec<(Ptr,Vec<Ptr>)>{
        self.update(v);let mut groups=vec![];
        let limit=number_setting(v,"FieldDistance",68.);
        let visible:HashMap<_,_>=v.enemy.iter().map(|&o|(o.pointer_self,o)).collect();
        for g in &v.snap.troops.list{
            if g.domain!=1{continue}
            let members:Vec<_>=g.members.iter().filter_map(|p|visible.get(p).copied()).collect();
            let nearest=members.iter().map(|o|self.distance(v,o)).fold(f64::INFINITY,f64::min);
            if nearest>limit||members.iter().any(|o|contact::home(v,g.owner,raw(o))){continue}
            if fronts&&!members.iter().any(|o|v.w.name(o)!="DESO"&&self.distance(v,o)<=24.){continue}
            groups.push((nearest.to_bits(),g.id,members.iter().map(|o|o.pointer_self).collect::<Vec<_>>()));
        }
        groups.sort_unstable_by_key(|a|(a.0,a.1));groups.into_iter().map(|(_,k,v)|(k,v)).collect()
    }
}

use super::super::timing;
type Troops<'a>=Vec<&'a Object>;
struct Threat<'a>{key:Ptr,units:Troops<'a>,urgent:bool}
struct Draft<'a>{units:Troops<'a>,target:Ptr,task:Assignment,foes:BTreeSet<Ptr>}
type Profile=(Ptr,u32,i32,Pos);
type Task=(u32,u8,Ptr,BTreeSet<Ptr>,BTreeSet<Ptr>);
type Check=(Vec<Profile>,Vec<(Ptr,Vec<Profile>)>,Vec<Task>,Option<FieldKey>);
// Match floor division of positive durations, including the case where
// a quotient rounds up to the next integer but still has a remainder.
fn patrol_leg(frame:u32,wait:f64)->u32{
    let span=(2.*wait).max(1.);
    let now=f64::from(frame);
    ((now-now%span)/span).round()as u32
}
type Post=(Ptr,u32,(Ptr,u32),u32);
#[derive(Default)]
pub(super) struct Recruits{
    rear:Option<u32>,local:Option<(u32,Check)>,pub(super) unmatched:Option<Ptr>,pub(super) pending:bool,
    posts:HashMap<Post,(Vector,Pos,u32)>,
}
fn enough(team:&[&Object],all:&Members)->bool{ready(team.iter().map(|u|&all[&u.pointer_self]))}
fn assigned(s:&Squad,p:Ptr,include:bool)->bool{
    p==s.target||include&&s.state.assigned.contains(&p)||s.state.battle.as_ref().is_some_and(|e|e.targets.contains_key(&p))
}
fn free<'a>(squads:&[Squad],tanks:&[&'a Object],out:&Actions)->Troops<'a>{
    tanks.iter().copied().filter(|u|!out.contains_key(&u.pointer_self)&&!squads.iter().any(|s|s.members.contains(&u.pointer_self))).collect()
}
fn remove(pool:&mut Troops,team:&[&Object]){
    pool.retain(|u|!team.iter().any(|o|o.pointer_self==u.pointer_self))
}
fn cover(fields:&[Threat],foes:&BTreeSet<Ptr>,covered:&mut HashSet<Ptr>){
    covered.extend(fields.iter().filter(|g|g.units.iter().all(|u|foes.contains(&u.pointer_self))).map(|g|g.key))
}
fn covered(g:&Threat,s:&Squad,include:bool)->bool{
    !s.retreat&&!s.state.released&&g.units.iter().any(|u|assigned(s,u.pointer_self,include))
}
pub(super) fn distance(v:&View,u:&Object,core:&[&Object])->f64{
    core.iter().map(|t|march::distance(v,u,raw(t),0.,f64::INFINITY)).fold(f64::INFINITY,f64::min)
}
fn nearest<'a>(v:&View<'a>,u:&'a Object,targets:&[&'a Object],owners:&[Ptr])->f64{
    // A proved firing route bounds the search. A geometrically closer but
    // unreachable building must never suppress a reachable objective.
    let mut sorted:Vec<_>=targets.iter().map(|&t|{
        let reach=v.eligible(u,t).iter().map(|a|if a.range<0.{f64::INFINITY}else{a.range}).fold(0.,f64::max);
        let lower=if reach<0.||u.object_type==6{0.}else{(gap(raw(u),raw(t))-reach-3.).max(0.)};
        (lower,t)
    }).collect();
    sorted.sort_by_key(|(lo,t)|(lo.to_bits(),t.pointer_self));
    let mut cost=f64::INFINITY;
    for (lo,t) in sorted{
        if lo>=cost{break}
        if let Some(pos)=timing::firing(v,u,t,owners){cost=cost.min(pos.cost);}
    }
    cost
}
fn base<'a>(v:&View<'a>,team:&[&'a Object],owners:&[Ptr])->Option<Ptr>{
    let center=origin(team);
    let lead=*team.iter().min_by_key(|u|d(center,raw(u)).to_bits())?;
    let mut choices:Vec<_>=v.enemy.iter().copied().filter(|o|o.object_type==6).collect();
    choices.sort_by_key(|b|(gap(raw(lead),raw(b)).to_bits(),b.pointer_self));
    choices.into_iter().find(|b|timing::firing(v,lead,b,owners).is_some()).map(|b|b.pointer_self)
}
fn funds<'a>(v:&View<'a>,ctx:&contact::Awareness,team:&[&'a Object],targets:&[&'a Object])->Result<bool>{
    Ok(contact::compare(v,ctx,team,targets,true,false,None)?.is_some_and(|grade|grade>=0))
}
// Bound to one immutable view and defender list for this allocation.
// Share only per-unit plans. Each trial still selects participants anew
// and evaluates all three scenarios with its full ordered army.
struct TrialPlans<'b,'a>{
    view:&'b View<'a>,ctx:&'b contact::Awareness,targets:&'b [&'a Object],
    units:HashMap<Ptr,contact::Plan>,buildings:bool,
}
impl<'b,'a> TrialPlans<'b,'a>{
    fn new(view:&'b View<'a>,ctx:&'b contact::Awareness,targets:&'b [&'a Object])->Self{
        Self{view,ctx,targets,units:HashMap::new(),buildings:view.enemy.iter().any(|u|u.object_type==6)}
    }
    fn plan(&mut self,team:&[&'a Object])->contact::Plan{
        let mut result=contact::Plan::default();
        if self.buildings{
            for &u in team{
                let item=self.units.entry(u.pointer_self).or_insert_with(||{
                    contact::positions(self.view,&[u],self.targets,&self.ctx.owners,false,true,None)
                });
                result.advance.extend_from_slice(&item.advance);
                result.objectives.extend(item.objectives.iter().copied());
            }
        }
        result
    }
    fn funds(&mut self,team:&[&'a Object])->Result<bool>{
        let plan=self.plan(team);
        let verdict=contact::predict(self.view,self.ctx,&[team.to_vec(),self.targets.to_vec()],true,None,&plan)?;
        Ok(verdict.and_then(|r|r.grade).is_some_and(|grade|grade>=0))
    }
}
pub(super) fn form<'a>(v:&View<'a>,ctx:&contact::Awareness,all:&Members,pool:&[&'a Object],foes:&[&'a Object],apart:&[&Object])->Result<Troops<'a>>{
    if !enough(pool,all){return Ok(vec![])}
    let targets:Troops=if foes.is_empty(){v.enemy.iter().copied().filter(|b|b.object_type==6).collect()}else{foes.to_vec()};
    let defenders=if foes.is_empty(){vec![]}else{contact::defenders(v,ctx,foes)};
    let mut trials=(!foes.is_empty()).then(||TrialPlans::new(v,ctx,&defenders));
    let mobile:Troops=pool.iter().copied().filter(|u|march::start(v,u)).collect();
    let mut seeds:Vec<_>=mobile.iter().map(|&u|{
        let travel=nearest(v,u,&targets,&ctx.owners);
        let order=if foes.is_empty()&&!apart.is_empty(){-distance(v,u,apart)}else{travel};
        (order,u,travel)
    }).collect();
    seeds.sort_by(|a,b|a.0.total_cmp(&b.0).then(a.1.pointer_self.cmp(&b.1.pointer_self)));
    let mut searched=HashSet::new();
    for &(_,seed,len) in &seeds{
        let mode=march::domain(v,seed);
        if searched.contains(&seed.pointer_self)||!len.is_finite()||!march::allowed(v,point(seed),mode){continue}
        let mut reachable=vec![];
        for &(_,u,travel)in &seeds{
            if !travel.is_finite(){continue}
            let cost=march::distance(v,u,raw(seed),0.5,f64::INFINITY);
            if !cost.is_finite(){continue}
            if march::domain(v,u)==mode{searched.insert(u.pointer_self);}
            reachable.push((if foes.is_empty(){cost}else{travel},u));
        }
        reachable.sort_by_key(|(c,u)|(c.to_bits(),u.pointer_self));
        let mut trial=vec![];
        for (_,u) in reachable{
            trial.push(u);
            if enough(&trial,all)&&(match &mut trials{None=>true,Some(batch)=>batch.funds(&trial)?}){return Ok(trial)}
        }
    }
    Ok(vec![])
}
impl<'a> Draft<'a>{
    fn field(v:&View<'a>,ctx:&contact::Awareness,units:Troops<'a>,g:&Threat<'a>)->Self{
        let target=g.units.iter().min_by_key(|u|gap(raw(units[0]),raw(u)).to_bits()).unwrap().pointer_self;
        let foes=contact::defenders(v,ctx,&g.units).iter().map(|u|u.pointer_self).collect();
        Self{units,target,task:Assignment::Field,foes}
    }
    fn enlist(self,roster:&mut Roster){
        let s=Squad{id:roster.next,target:self.target,members:self.units.iter().map(|u|u.pointer_self).collect(),
            state:State{task:self.task,assigned:self.foes,..Default::default()},..Default::default()};
        roster.next+=1;roster.squads.push(s);
    }
}
fn opposition<'a>(v:&View<'a>,s:&Squad)->Troops<'a>{
    if s.state.battle.is_some(){contact::opponents(v,s.state.battle.as_ref())}
    else{v.enemy.iter().copied().filter(|u|s.state.assigned.contains(&u.pointer_self)).collect()}
}
impl Director{
    pub(super) fn assigned_body<'a>(&self,v:&View<'a>,index:usize,core:bool)->Troops<'a>{
        let s=&self.roster.squads[index];
        let mut team=body(v,s,&self.awareness.priority);
        team.retain(|u|!self.awareness.excluded.contains(&u.pointer_self)&&(!core||!s.rear.contains(&u.pointer_self)));
        team
    }
    fn enlist(&mut self,v:&View,i:usize,u:&Object,core:&[&Object],always:bool,out:&mut Actions){
        let s=&mut self.roster.squads[i];
        s.members.insert(u.pointer_self);
        if always||s.launched||s.state.engaged{
            s.rear.insert(u.pointer_self);self.reinforce(v,i,u,core,out);
        }
    }
    fn redirect<'a>(&mut self,v:&View<'a>,tanks:&[&'a Object],all:&Members,fields:&[Threat<'a>],out:&mut Actions)->Result<()>{
        if fields.is_empty()||self.allocation.rear.is_some_and(|f|v.f.saturating_sub(f)<90){return Ok(())}
        self.allocation.rear=Some(v.f);
        if !fields.iter().any(|g|g.urgent){return Ok(())}
        let radius=number_setting(v,"ReinforcementRadius",12.);
        let mut guarded=HashSet::new();let mut donors=indexmap::IndexMap::new();
        for (i,s) in self.roster.squads.iter().enumerate(){
            let core=self.assigned_body(v,i,true);
            if core.is_empty(){continue}
            if let Some(g)=fields.iter().filter(|g|covered(g,s,true)).min_by_key(|g|{
                let d=g.units.iter().flat_map(|u|core.iter().map(move|t|gap(raw(u),raw(t)))).fold(f64::INFINITY,f64::min);
                (!g.units.iter().any(|u|u.pointer_self==s.target),d.to_bits(),g.key)
            }){guarded.insert(g.key);}
            if s.home||s.state.task==Assignment::Pressure{continue}
            for u in self.assigned_body(v,i,false){
                let p=u.pointer_self;
                if !s.rear.contains(&p)||out.get(&p).is_some_and(|a|a.reason!="reinforce squad")||
                    core.iter().any(|t|gap(raw(u),raw(t))<=radius)||!withdraw::threats(v,&[u]).is_empty()||
                    Exposure::new(v,u).radiation.iter().any(|&(a,r)|d(a,raw(u))<r){continue}
                donors.insert(p,(i,core.clone()));
            }
        }
        if donors.is_empty(){return Ok(())}
        let mut available=free(&self.roster.squads,tanks,out);
        for g in fields.iter().filter(|g|g.urgent){
            if guarded.contains(&g.key){continue}
            let mut pool=available.clone();
            for (p,(_,core))in &donors{
                let u=v.snap.index[p];let travel=nearest(v,u,&g.units,&self.awareness.owners);
                if travel<=24.&&travel+4.<distance(v,u,core){pool.push(u)}
            }
            let team=form(v,&self.awareness,all,&pool,&g.units,&[])?;
            if !team.iter().any(|u|donors.contains_key(&u.pointer_self)){continue}
            // No changes to donors until the whole intercept can be paid for.
            let plan=Draft::field(v,&self.awareness,team,g);
            for u in &plan.units{
                let p=&u.pointer_self;
                if let Some((i,_))=donors.shift_remove(p){
                    let s=&mut self.roster.squads[i];s.members.remove(p);s.rear.remove(p);
                }
                out.shift_remove(p);self.rendezvous.remove(p);self.fallback.goals.remove(p);
            }
            remove(&mut available,&plan.units);
            cover(fields,&plan.foes,&mut guarded);plan.enlist(&mut self.roster);
        }
        Ok(())
    }
}

impl Director{
    fn fill_waiting<'a>(&mut self,v:&View<'a>,tanks:&[&'a Object],all:&Members,fields:&[Threat<'a>],out:&Actions)->Result<()>{
        let mut waiting:Vec<_>=self.roster.squads.iter().enumerate().filter(|(_,s)|s.state.assembly.waiting&&
            s.state.task==Assignment::Field&&!s.launched&&!s.retreat&&!s.state.regroup&&!s.state.encounter).map(|(i,s)|(s.id,i)).collect();
        if waiting.is_empty()||fields.is_empty(){return Ok(())}
        waiting.sort_unstable();
        let mut pool=free(&self.roster.squads,tanks,out);
        let mut seen=HashSet::new();
        for g in fields{
            let mut found=false;
            for &(id,i)in &waiting{
                let s=&self.roster.squads[i];
                if !g.units.iter().any(|u|u.pointer_self==s.target)||!seen.insert(id){continue}
                found=true;let core=self.assigned_body(v,i,true);let foes=opposition(v,s);
                if core.is_empty()||foes.is_empty(){continue}
                let mut team=self.assigned_body(v,i,false);
                let mut by:Vec<_>=pool.iter().map(|&u|(distance(v,u,&core),u)).filter(|(d,_)|d.is_finite()).collect();
                by.sort_by_key(|(d,u)|(d.to_bits(),u.pointer_self));
                for (_,u)in by{
                    if funds(v,&self.awareness,&team,&foes)?&&enough(&team,all){break}
                    let s=&mut self.roster.squads[i];s.members.insert(u.pointer_self);s.rear.insert(u.pointer_self);
                    team.push(u);remove(&mut pool,&[u]);
                    if pool.is_empty(){return Ok(())}
                }
            }
            if !found&&!self.roster.squads.iter().any(|s|covered(g,s,false)){break}
        }
        Ok(())
    }
    fn local_reserve<'a>(&mut self,v:&View<'a>,all:&Members,pool:&mut Troops<'a>,fields:&[Threat<'a>])->Result<()>{
        if !enough(pool,all){return Ok(())}
        let mark=|u:&&Object|(u.pointer_self,u.unique_id,u.health,point(u));
        let check=(pool.iter().map(mark).collect(),fields.iter().map(|g|(g.key,g.units.iter().map(mark).collect())).collect(),
            self.roster.squads.iter().map(|s|{
                let phase=if s.retreat{1}else if s.state.released{2}else if s.state.regroup{3}else if s.state.engaged{4}else if s.launched{5}else{0};
                (s.id,phase,s.target,s.state.assigned.clone(),s.state.battle.as_ref().map(|e|e.targets.keys().copied().collect()).unwrap_or_default())
            }).collect(),self.routes.key.clone());
        if self.allocation.local.as_ref().is_some_and(|(f,k)|*k==check&&v.f.saturating_sub(*f)<90){return Ok(())}
        self.allocation.local=Some((v.f,check));
        let r=number_setting(v,"EncounterRadius",12.);
        for g in fields{
            if self.roster.squads.iter().any(|s|covered(g,s,true)){continue}
            let mut close:Troops=pool.iter().copied().filter(|u|g.units.iter().any(|t|gap(raw(u),raw(t))<=r)).collect();
            if !enough(&close,all){continue}
            close.retain(|u|g.units.iter().any(|t|timing::firing(v,u,t,&self.awareness.owners).is_some_and(|p|p.cost<=r)));
            let taken=form(v,&self.awareness,all,&close,&g.units,&[])?;
            if taken.is_empty(){continue}
            remove(pool,&taken);Draft::field(v,&self.awareness,taken,g).enlist(&mut self.roster);
        }
        Ok(())
    }
    fn outside<'a>(&mut self,v:&View<'a>,tanks:&[&'a Object],all:&Members,fields:&[Threat<'a>],out:&mut Actions)->Result<()>{
        let mut pool=free(&self.roster.squads,tanks,out);
        if pool.is_empty(){return Ok(())}
        let reinforce=maneuver_enabled(v,"ReinforceField");
        let independent=enough(&pool,all);
        let mut receivers=vec![];
        for (i,s) in self.roster.squads.iter().enumerate(){
            if s.state.released||s.state.regroup||s.retreat&&independent||!s.launched&&!s.state.encounter{continue}
            if reinforce&&(s.retreat||s.state.escape||s.home||s.state.pressure.returning){continue}
            let mut core=self.assigned_body(v,i,true);
            core.retain(|u|!contact::home(v,u.pointer_house,raw(u)));
            if !core.is_empty(){receivers.push((i,s.id,core));}
        }
        if receivers.is_empty(){return Ok(())}
        if !fields.is_empty(){
            self.local_reserve(v,all,&mut pool,fields)?;
            for g in fields{
                if g.urgent&&!self.roster.squads.iter().any(|s|covered(g,s,true))&&
                    !form(v,&self.awareness,all,&pool,&g.units,&[])?.is_empty(){return Ok(())}
            }
        }
        for u in pool{
            if let Some((_,_,i,core))=receivers.iter().map(|(i,id,core)|(distance(v,u,core),*id,*i,core))
                .filter(|r|r.0.is_finite()).min_by_key(|r|(r.0.to_bits(),r.1)){
                self.enlist(v,i,u,core,true,out);
            }
        }
        Ok(())
    }
    fn share<'a>(&mut self,v:&View<'a>,pool:&mut Troops<'a>,plans:&mut[Draft<'a>],out:&mut Actions){
        let mut receivers:Vec<_>=plans.iter().enumerate().map(|(j,p)|(p.units.clone(),None,j)).collect();
        receivers.extend(self.roster.squads.iter().enumerate().filter(|(_,s)|!s.retreat)
            .map(|(i,_)|(self.assigned_body(v,i,false),Some(i),0)));
        pool.retain(|&u|{
            let Some((_,(core,s,j)))=receivers.iter_mut().map(|row|(distance(v,u,&row.0),row))
                .filter(|(d,_)|d.is_finite()).min_by_key(|(d,_)|d.to_bits())else{return true};
            if let Some(i)=s{self.enlist(v,*i,u,core,false,out)}else{plans[*j].units.push(u)}
            core.push(u);false
        });
    }
    fn near_far<'a>(&mut self,v:&View<'a>,all:&Members,pool:&mut Troops<'a>,plans:&mut Vec<Draft<'a>>,out:&mut Actions)->Result<()>{
        let slots:Vec<_>=[Assignment::Near,Assignment::Far].into_iter().filter(|&task|!self.roster.squads.iter()
            .any(|s|!s.retreat&&s.state.task==task)).collect();
        let mut open=slots.len();
        if open>0{
            let first=form(v,&self.awareness,all,pool,&[],&[])?;
            if !first.is_empty(){
                let mut rest=pool.clone();remove(&mut rest,&first);
                let second=if open>1{form(v,&self.awareness,all,&rest,&[],&first)?}else{vec![]};
                let mut teams=vec![first];
                if !second.is_empty(){remove(&mut rest,&second);teams.push(second);}
                for u in rest{
                    if let Some((_,group))=teams.iter_mut().map(|t|(distance(v,u,t),t)).filter(|(d,_)|d.is_finite())
                        .min_by_key(|(d,_)|d.to_bits()){group.push(u)}
                }
                let team=teams.iter().flatten().copied().collect::<Troops>();
                if let Some(target)=base(v,&team,&self.awareness.owners){
                    open-=teams.len();remove(pool,&team);
                    for (units,task)in teams.into_iter().zip(slots){
                        plans.push(Draft{units,task,target,foes:BTreeSet::new()});
                    }
                }
            }
        }
        if pool.is_empty(){return Ok(())}
        let receivers:Vec<_>=self.roster.squads.iter().enumerate().filter(|(i,s)|!s.retreat&&!self.assigned_body(v,*i,false).is_empty()).map(|(i,_)|i).collect();
        for u in pool.clone(){
            let mut viable=vec![];
            for &i in &receivers{
                let s=&self.roster.squads[i];let team=self.assigned_body(v,i,false);
                let cost=distance(v,u,&team);
                if !cost.is_finite(){continue}
                if open>0{
                    let foes=opposition(v,s);
                    if foes.is_empty()||s.state.task!=Assignment::Field&&!s.state.engaged||enough(&team,all)&&funds(v,&self.awareness,&team,&foes)?{continue}
                }
                viable.push((cost.to_bits(),s.id,i));
            }
            if let Some((_,_,i))=viable.into_iter().min(){
                let core=self.assigned_body(v,i,true);self.enlist(v,i,u,&core,false,out);remove(pool,&[u]);
            }
        }
        Ok(())
    }
}

fn armed<'a>(v:&View,foes:&[&'a Object])->Vec<(&'a Object,f64)>{
    foes.iter().filter_map(|&t|{let r=radius(v,t);(t.object_type!=6&&r>0.).then_some((t,7f64.max(r+3.)))}).collect()
}
fn safe(v:&View,u:&Object,end:Pos,armed:&[(&Object,f64)],strict:bool)->bool{
    let a=raw(u);
    if armed.iter().any(|(t,r)|{
        let margin=road::nearest(a,end,raw(t))-*r;
        margin<0.||strict&&margin==0.
    })||!march::direct(v,u,end,&v.w.trees){return false}
    let check=Exposure::new(v,u);check.segment(a,end)&&check.rad_segment(a,end)
}
impl Director{
    fn bypass<'a>(&mut self,v:&View<'a>,pool:&mut Troops<'a>,all:&Members,foes:&[&'a Object]){
        if pool.len()<3||self.options.is_empty()||!self.watch.actual.is_empty(){return}
        let armed=armed(v,foes);
        if armed.is_empty(){return}
        let mobile:Troops=pool.iter().copied().filter(|u|innate(v,u)=="T1TANK"&&march::allowed(v,point(u),march::domain(v,u))
            &&armed.iter().all(|(t,r)|gap(raw(u),raw(t))>*r)).collect();
        if mobile.len()<3||!enough(&mobile,all)||!contact::incoming(v,&mobile,foes,&self.awareness).is_empty(){return}
        let from=origin(&mobile);let total=strength(v,&mobile);
        let mut offers:Vec<_>=self.options.iter().filter(|o|o.funded(total,true)&&!self.roster.squads.iter().any(|s|
            s.state.task==Assignment::Direction&&!s.retreat&&(s.target==o.target||s.gate==o.gate))).collect();
        if offers.is_empty(){return}
        offers.sort_by_key(|o|(Reverse(o.merit(from).to_bits()),o.gate));
        let mut anchors=mobile.clone();anchors.sort_by_key(|u|(d(from,raw(u)).to_bits(),u.pointer_self));
        let radius=number_setting(v,"EncounterRadius",12.);
        let Some((anchor,team))=anchors.into_iter().find_map(|a|{
            let team:Troops=mobile.iter().copied().filter(|u|u.pointer_self==a.pointer_self||
                gap(raw(u),raw(a))<=radius&&safe(v,u,raw(a),&armed,true)).collect();
            (team.len()>=3&&enough(&team,all)).then_some((a,team))
        })else{return};
        let power=strength(v,&team);let radiation=zones(v,&team);
        let avoided:Vec<_>=armed.iter().map(|(t,r)|(raw(t),*r)).collect();
        for o in offers{
            if !o.funded(power,true){continue}
            let Some(f)=self.env.land.fronts.iter().chain(self.flank.added.iter()).find(|f|f.gate==o.gate)else{continue};
            let mut s=Squad{id:self.roster.next,members:team.iter().map(|u|u.pointer_self).collect(),..Default::default()};
            if !s.state.route.find(v,&self.env,&self.options,&team,o.gate,f.arrival,&avoided,&radiation,false){continue}
            s.state.avoid=armed.iter().map(|(t,r)|(t.pointer_self,t.unique_id,raw(t),*r,v.f+360)).collect();
            let a=&mut s.state.assembly;a.goal=Some(raw(anchor));a.anchor=anchor.pointer_self;
            a.best=Some(team.iter().map(|u|gap(raw(u),raw(anchor))).sum());a.progress=Some(v.f);
            commit(v,&mut s,o,f,"assign");s.state.bypass=true;
            self.roster.next+=1;self.roster.squads.push(s);remove(pool,&team);return
        }
    }
    fn contain<'a>(&mut self,v:&View<'a>,pool:&[&'a Object],all:&Members,foes:&[&'a Object],out:&mut Actions){
        let mut team:Troops=pool.iter().copied().filter(|u|innate(v,u)=="T1TANK").collect();
        let armed=armed(v,foes);
        if !enough(&team,all)||armed.is_empty()||!self.watch.actual.is_empty(){return}
        let center=origin(&armed.iter().map(|a|a.0).collect::<Troops>());
        let base=guard::buildings(v);let p=(center.0/256.,center.1/256.);
        let bounds=|o:&Object|{let(x,y)=point(o);let size=v.w.size(o.pointer_technotypeclass);
            (x as f64,y as f64,(x+size.w)as f64,(y+size.h)as f64)};
        let edge=|o:&Object|{let(a,b,c,d)=bounds(o);(a-p.0).max(p.0-c).max(0.).hypot((b-p.1).max(p.1-d).max(0.))};
        let Some(&home)=base.iter().min_by_key(|b|edge(b).to_bits())else{return};
        if edge(home)>24.{return}
        let(a,b,c,e)=bounds(home);let(dx,dy)=((a+c)*0.5-p.0,(b+e)*0.5-p.1);
        let len=dx.hypot(dy);if len<1.{return}
        let(dx,dy)=(dx/len,dy/len);
        let radius=armed.iter().map(|&(o,r)|r+d(center,raw(o))).fold(0.,f64::max);
        let wait=formation_wait(v);
        let leg=patrol_leg(v.f,wait);let side=if leg%2==0{1.}else{-1.};
        let prior=std::mem::take(&mut self.allocation.posts);
        let id=armed.iter().map(|(u,_)|(u.pointer_self,u.unique_id)).min().unwrap();
        let mut occupied=HashSet::new();
        team.sort_by_key(|u|u.pointer_self);
        for (i,u)in team.into_iter().enumerate(){
            if !march::start(v,u){continue}
            if armed.iter().any(|(t,r)|gap(raw(u),raw(t))<*r){
                let threats:Vec<_>=armed.iter().map(|&(u,r)|(u,r-3.)).collect();
                self.fallback.individual(v,&[u],&threats,"T1TANK:screen disengage",false,out);
                continue
            }
            let key=(u.pointer_self,u.unique_id,id,leg);
            let reachable=|goal|!occupied.contains(&road::cell(goal))&&safe(v,u,goal,&armed,false);
            let old=prior.get(&key).copied().filter(|&(pos,goal,f)|v.f.saturating_sub(f)<elapsed_frames(wait)&&withdraw::length(center,pos)<2.&&reachable(goal));
            let choice=old.or_else(||{
                let reach=radius+1.+(i/4)as f64;let ix=(i%4)as f64;
                let mut aims=vec![];
                for lateral in [side*(4.+ix),side*(2.+ix),0.,-side*(3.+ix)]{
                    aims.push((center.0+256.*(dx*reach-dy*lateral),center.1+256.*(dy*reach+dx*lateral)));
                }
                for offset in [1.1,1.55,2.,2.5]{for sign in [side,-side]{
                    let angle=dy.atan2(dx)+sign*offset;
                    aims.push((center.0+256.*reach*angle.cos(),center.1+256.*reach*angle.sin()));
                }}
                let(x,y)=withdraw::vector(raw(u));
                for aim in aims{
                    let scale=(10./d(aim,raw(u)).max(0.01)).min(1.);
                    for k in [scale,scale*0.65,scale*0.35]{
                        let q=mid((((x+(aim.0-x)*k)/256.).floor()as i32,((y+(aim.1-y)*k)/256.).floor()as i32));
                        if !reachable(q)||gap(q,raw(u))<1.&&d(aim,q)>2.{continue}
                        return Some((center,q,v.f))
                    }
                }
                None
            });
            if let Some((pos,q,f))=choice{
                self.allocation.posts.insert(key,(pos,q,f));occupied.insert(road::cell(q));
                let seen:Troops=foes.iter().copied().filter(|t|v.in_range(u,t)).collect();
                let shot=contact::best(v,u,&seen,"",f64::INFINITY,true,true,None);
                let step=Step::toward(u,q,0.,true,gap(raw(u),q)+1.);
                let target=if matches!(step,Step::Hold){0}else{shot.map_or(0,|u|u.pointer_self)};
                out.insert(u.pointer_self,Action::direct(Purpose::Screen,step,target,"T1TANK:screen flank"));
            }
        }
    }
}

impl Director{
    pub(super) fn allocate<'a>(&mut self,v:&View<'a>,tanks:&[&'a Object],all:&Members,fronts:bool,out:&mut Actions)->Result<bool>{
        self.roster.squads.retain(|s|!s.state.released);
        let targets=if tanks.is_empty(){vec![]}else{self.routes.targets(v,fronts)};
        let home=guard::buildings(v);
        let fields:Vec<_>=targets.iter().map(|(key,ids)|{
            let units:Troops=ids.iter().map(|p|v.snap.index[p]).collect();
            let urgent=units.iter().any(|o|home.iter().any(|b|bounds_distance(raw(o),point(b),v.w.size(b.pointer_technotypeclass))<=24.));
            Threat{key:*key,units,urgent}
        }).collect();
        if fronts&&fields.is_empty(){
            let mut blocked=self.awareness.priority.clone();blocked.extend(out.keys().copied());
            blocked.extend(self.awareness.excluded.iter().copied());self.surplus(v,all,&blocked);
        }
        self.redirect(v,tanks,all,&fields,out)?;
        self.fill_waiting(v,tanks,all,&fields,out)?;
        // Even with multiple gates, a handful of unassigned tanks below the
        // independent launch minimum can reinforce an existing outside team.
        if !fronts||maneuver_enabled(v,"ReinforceField")&&!enough(&free(&self.roster.squads,tanks,out),all){
            self.outside(v,tanks,all,&fields,out)?;
        }
        let mut pool=free(&self.roster.squads,tanks,out);
        let key=Self::signature(v,tanks,&targets,&self.awareness.owners,&self.roster.squads);
        let retry=!pool.is_empty()&&(self.previous.as_ref()!=Some(&key)||v.f.saturating_sub(self.attempt)>=90);
        if retry{
            self.previous=Some(key);self.attempt=v.f;self.allocation.unmatched=None;
            let mut guarded:HashSet<_>=fields.iter().filter(|g|self.roster.squads.iter().any(|s|covered(g,s,true))).map(|g|g.key).collect();
            let mut plans=vec![];let mut failed=false;
            for g in &fields{
                if guarded.contains(&g.key){continue}
                if pool.is_empty(){failed=true;break}
                let team=form(v,&self.awareness,all,&pool,&g.units,&[])?;
                if team.is_empty(){
                    self.allocation.unmatched=Some(g.key);
                    if fronts{self.bypass(v,&mut pool,all,&contact::defenders(v,&self.awareness,&g.units));}
                    failed=true;break
                }
                remove(&mut pool,&team);
                let plan=Draft::field(v,&self.awareness,team,g);
                cover(&fields,&plan.foes,&mut guarded);plans.push(plan);
            }
            if !failed{
                if fronts{
                    let mut busy=self.awareness.priority.clone();busy.extend(self.awareness.excluded.iter().copied());
                    let remaining=self.distribute(v,all,&busy,pool.iter().map(|u|u.pointer_self).collect(),out);
                    pool=remaining.iter().map(|p|v.snap.index[p]).collect();
                }else if fields.len()>=2{self.share(v,&mut pool,&mut plans,out)}
                else{self.near_far(v,all,&mut pool,&mut plans,out)?;}
            }
            for plan in plans{plan.enlist(&mut self.roster)}
            self.allocation.pending=!pool.is_empty();
        }
        if yes(get(&v.books.cfg.tactical,"Maneuver","UseDirections")){
            if let Some(g)=fields.iter().find(|g|Some(g.key)==self.allocation.unmatched){
                let open=free(&self.roster.squads,&pool,out);
                if !open.is_empty(){self.contain(v,&open,all,&contact::defenders(v,&self.awareness,&g.units),out);}
            }
        }
        if fronts&&fields.is_empty(){self.reserve(v,tanks,all,out)}
        self.guard_tanks(v,tanks,all,out)?;
        Ok(retry)
    }
}

#[cfg(test)]
#[test]
fn field26_terrain_updates(){
 use std::{fs,path::PathBuf};
 use serde_json::{json,Value,from_value};
 use crate::brain::{directions::{fixtures::state,tests::replay_setup},topology::Topology,units::Troop};
 fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{from_value(x.clone()).unwrap()}
 fn f(q:&Value)->f64{f64::from_bits(dec(q))}
 let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
 let dir=PathBuf::from(root).join("双对话续工_20261227/A/fields26");
 let mut report=vec![];let mut differences=vec![];
 for index in [71,72]{
 let data:Value=serde_json::from_slice(&fs::read(dir.join(format!("{index}.json"))).unwrap()).unwrap();
 let game=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
 let (mut w,_)=replay_setup().unwrap();
 let mut results=vec![];let mut last=None;let mut topo=None::<Topology>;
 let mut history=Fields::default();
 let mut seq=None;
 for (ix,a) in data["jobs"].as_array().unwrap().iter().enumerate(){
  let z=&data["states"][dec::<usize>(&a["state"])];
  let m=dec::<usize>(&z["terrain"]);let series=a.get("series").map(dec::<usize>);let mut changed=false;
  if series!=seq{seq=series;last=None;topo=None;history=Fields::default();}
  if last!=Some(m)||series.is_some(){
   let mut nav=NavalMapQuery{version:1,width:75,height:60,frame:dec(&z["frame"]),..Default::default()};
   for c in data["maps"][m].as_array().unwrap(){
    nav.cells.push(NavalTerrainCell{x:dec(&c[0]),y:dec(&c[1]),land:dec(&c[2]),water:dec(&c[3]),land_edges:dec(&c[4]),transport_edges:dec(&c[5]),bridge:dec(&c[6]),bridge_passable:dec(&c[7]),bridge_land_edges:dec(&c[8]),tunnel:dec(&c[9]),tunnel_x:dec(&c[10]),tunnel_y:dec(&c[11]),..Default::default()});
   }
   if let Some(t)=topo.as_mut(){
    if series.is_some(){assert!(t.due(nav.frame));}
    changed=t.refresh(&game,&mut w,nav.frame,Ok(nav)).unwrap();
   }else{
    w.nav=Nav::new(&game,&nav).unwrap();w.ground=ground::Ground::new(&nav,&w.nav);w.seas=sea::Seas::new(&nav);
    topo=Some(Topology::new(nav.clone(),nav.frame));changed=true;
   }
   last=Some(m);
  }
  let field=a["field"].as_bool().unwrap();
  let sources:Vec<u32>=dec(&a["sources"]);let targets:Vec<u32>=dec(&a["targets"]);
  let limit=f(&a["cap"]);
  let mut s=state(&mut w,z);
  let mut adjusted=vec![];
  if field{
   w.cfg.tactical.get_mut("Maneuver").unwrap().insert("FieldDistance".into(),limit.to_string());
   for o in &mut s.objects{
    if o.object_type!=6{continue}
    let home=sources.contains(&o.pointer_self);
    if home!=(o.pointer_house==1){adjusted.push(o.pointer_self);o.pointer_house=if home{1}else{2};}
   }
  }
  let intel=crate::special::Intel{frame:s.current_frame,..Default::default()};
  let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
  if let Some(rows)=z["troops"].as_array(){
   snap.troops.list.clear();
   for row in rows{snap.troops.list.push(Troop{id:dec(&row[0]),owner:dec(&row[1]),domain:dec(&row[2]),members:dec(&row[3])});}
  }
  let v=View::build(&snap,&s.houses[0]);
  assert_eq!(snap.footprint(),&dec::<HashSet<Pos>>(&z["blocked"]),"job {ix}");
  for (id,(x,y,u,v2))in dec::<Vec<(u32,(i32,i32,i32,i32))>>(&z["bounds"]){
   let b=snap.index[&id];let size=w.size(b.pointer_technotypeclass);
   assert_eq!((point(b),size.w,size.h),((x,y),u-x+1,v2-y+1));
  }
  let objects=|ids:&Vec<u32>|ids.iter().map(|i|snap.index[i]).collect::<Vec<_>>();
  if !field{
   let (own,other)=(objects(&sources),objects(&targets));
   if index==71&&ix==176{
    // Execute the 48 requests against one immutable graph and snapshot.
    let jobs=&data["jobs"].as_array().unwrap()[ix..ix+48];
    let barrier=std::sync::Barrier::new(4);
    std::thread::scope(|scope|{
     for lane in 0..4{
      let (shared,gate)=(&snap,&barrier);
      scope.spawn(move||{
       let v=View::build(shared,&shared.s.houses[0]);
       gate.wait();
       for job in jobs.iter().skip(lane).step_by(4){
        assert_eq!(job["test"],193);assert_eq!(job["state"],8);
        let subset=|name:&str|dec::<Vec<u32>>(&job[name]).iter().map(|i|shared.index[i]).collect::<Vec<_>>();
        let got=pressure::distances(&v,&subset("sources"),&subset("targets"),f(&job["cap"]));
        let actual=got.into_iter().map(|(p,d)|(p,d.to_bits())).collect::<Vec<_>>();
        assert_eq!(actual,dec::<Vec<(u32,u64)>>(&job["out"]));
       }
      });
     }
    });
   }
   let q=pressure::distances(&v,&own,&other,limit);
   let out:Vec<_>=q.into_iter().map(|(p,c)|(p,c.to_bits())).collect();
   results.push(json!({"out":out}));
  }else{
   assert_eq!(number_setting(&v,"FieldDistance",68.).to_bits(),limit.to_bits());
   let mut fresh=Fields::default();fresh.update(&v);
   let export=|field:&Fields|field.dist.iter().enumerate().filter_map(|(i,&d)|d.is_finite().then_some((w.nav.cells[i],d.to_bits()))).collect::<Vec<_>>();
   if series.is_none(){results.push(json!({"out":export(&fresh),"adjusted":adjusted}));}
   else{
    assert!(adjusted.is_empty());
    let hot=history.targets(&v,false);let cold=fresh.targets(&v,false);
    let warm=history.targets(&v,true);let front=fresh.targets(&v,true);
    let ids=|f:&Fields|s.objects.iter().filter(|o|o.object_type!=6).map(|o|(o.pointer_self,f.distance(&v,o).to_bits())).collect::<Vec<_>>();
    results.push(json!({"changed":changed,"hot":hot,"cold":cold,"warm":warm,"front":front,"values":ids(&history),"reference":ids(&fresh)}));
   }
  }
 }

 let jobs=data["jobs"].as_array().unwrap();
 assert_eq!(jobs.len(),results.len());
 for (i,(job,r))in jobs.iter().zip(&results).enumerate(){
  if index==72{
   let expected=&job["main"];
   for (field,key) in [("hot","hot"),("warm","warm"),("values","values"),("cold","hot"),("front","warm"),("reference","values")]{
    if r[field]!=expected[key]{differences.push(json!([i,field]));}
   }
   assert_eq!(r["changed"],job["changed"]);
  }else if job["field"]==true{
   let mut source=dec::<Vec<(Pos,u64)>>(&job["out"]);let mut got=dec::<Vec<(Pos,u64)>>(&r["out"]);
   source.sort_unstable();got.sort_unstable();assert_eq!(source,got,"field {i}");
  }else{
   let source=dec::<Vec<(Ptr,u64)>>(&job["out"]);let got=dec::<Vec<(Ptr,u64)>>(&r["out"]);
   assert_eq!(source,got,"route {i}");
  }
 }
 report.push(json!(results));
 }
 if let Some(out)=std::env::var_os("NX_FIELD26_REFRESH"){
  fs::write(out,serde_json::to_vec(&json!({"diff":differences,"runs":report})).unwrap()).unwrap();
 }
 assert!(differences.is_empty(),"{differences:?}");
}

#[test]
fn fractional_formation_and_patrol_boundaries(){
    for wait in [0.0001f64,0.25,0.5,0.55,1.,5.,5.75,15.5,45.,90.,180.,10000.]{
        for elapsed in [0u32,1,5,6,10,11,12,15,16,89,90,179,180,300,20001]{
            for duration in [wait,2.*wait,(2.*wait).max(180.)]{
                assert_eq!(elapsed>=elapsed_frames(duration),f64::from(elapsed)>=duration);
                let start=1234;
                assert_eq!(start+elapsed>=deadline(start,duration),f64::from(start+elapsed)>=f64::from(start)+duration);
            }
        }
    }
    assert_eq!((patrol_leg(10,5.75),patrol_leg(11,5.75),patrol_leg(12,5.75),patrol_leg(23,5.75)),(0,0,1,2));
    assert_eq!(patrol_leg(11,0.55),9);
}
