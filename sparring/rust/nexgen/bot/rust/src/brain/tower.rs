use super::*;
use circles::{Cost,samples};
use withdraw::{vector,coordinates,length};
use crate::brain::{fire::nearest,profiles::Profile};
use std::sync::Arc;
type Mark=(Ptr,u32,Ptr,i32,Pos,Option<Arc<Profile>>);
type Key=(Ptr,u32);
#[derive(Debug,Clone,Default)]
pub(super) struct Denied(HashMap<Ptr,(u32,Pos,Vec<Key>,u32,[Vec<Mark>;2])>);
fn roster(team:&[&Object])->Vec<Key>{
    let mut ids=team.iter().map(|o|(o.pointer_self,o.unique_id)).collect::<Vec<_>>();ids.sort_unstable();ids
}
fn state(v:&View,team:&[&Object],target:&Object)->[Vec<Mark>;2]{
    let reach=number_setting(v,"ReinforcementRadius",12.);
    let warning=number_setting(v,"EncounterRadius",12.);
    let mark=|o:&Object|{
        let p=raw(o);(o.pointer_self,o.unique_id,o.pointer_house,o.health,(p.0/512,p.1/512),v.w.profile(o))
    };
    let mut sides=[team.iter().map(|o|mark(o)).collect::<Vec<_>>(),v.enemy.iter().filter(|o|{
        let limit=reach+warning.max(radius(v,o));
        gap(raw(target),raw(o))<=limit||team.iter().any(|a|gap(raw(a),raw(o))<=limit)
    }).map(|o|mark(o)).collect::<Vec<_>>()];
    for side in &mut sides{side.sort_by_key(|s|s.0);}
    sides
}
pub(super) fn blocked(v:&View,s:&mut Squad,target:Ptr,team:&[&Object])->bool{
    if s.state.denied.0.is_empty(){return false}
    let ids=roster(team);
    s.state.denied.0.retain(|p,(uid,pos,units,until,old)|*until>v.f&&*units==ids&&v.snap.index.get(p).is_some_and(|t|
        live(t)&&*uid==t.unique_id&&gap(raw(t),*pos)<4.&&*old==state(v,team,t)));
    s.state.denied.0.contains_key(&target)
}
#[derive(Clone)]
pub(super) struct Check{pub unit:Ptr,pub grade:Option<i32>,pub ours:Vec<Ptr>,pub enemy:Vec<Ptr>}
fn relevant(a:&Action)->bool{
    a.purpose!=Purpose::Tree&&!a.limits.fighter_return&&!a.limits.harvest&&a.limits.cycle.is_none()&&a.limits.toggle.is_none()
}
fn crossing(v:&View,u:&Object,a:&Action,t:&Exposure,owners:&[Ptr])->Vec<Key>{
    let end=a.end(v,u,owners);let start=vector(raw(u));
    t.towers.iter().filter(|b|samples(start,end).any(|pos|t.covered(b,pos,0.))).map(|b|(b.tower.pointer_self,b.tower.unique_id)).collect()
}
impl Director{
    fn remember_towers(&mut self,v:&View,out:&Actions){
        for s in &mut self.roster.squads{
            if s.retreat||s.state.released||s.home{continue}
            let team:Vec<_>=s.members.difference(&s.rear).filter(|p|!self.awareness.priority.contains(p)&&!self.awareness.excluded.contains(p))
                .filter_map(|p|v.snap.index.get(p).copied()).collect();
            if team.is_empty()||!team.iter().all(|u|out.get(&u.pointer_self).is_some_and(|a|a.reason.ends_with(":tower blocked"))){continue}
            if let Some(&t)=v.snap.index.get(&s.target){
                s.state.denied.0.insert(s.target,(t.unique_id,raw(t),roster(&team),v.f+90,state(v,&team,t)));
                s.state.route.stamp=None;
            }
        }
    }
    fn battle_body<'a>(&self,v:&View<'a>,u:&'a Object,orders:&Actions,s:&Squad,t:&Exposure)->Option<Vec<&'a Object>>{
        let e=s.state.battle.as_ref().filter(|e|e.fight&&e.checked<=v.f&&
            ((v.f-e.checked)as f64)<number_setting(v,"EncounterRecheckFrames",12.)&&e.ours.contains(&u.pointer_self))?;
        let enemies:HashSet<_>=e.theirs.iter().copied().filter(|&p|enemy(v,p).is_some()).collect();
        let original=&orders[&u.pointer_self];
        if !enemies.contains(&original.target)&&!crossing(v,u,original,t,&self.awareness.owners).iter().any(|o|enemies.contains(&o.0)){return None}
        let mut unavailable=self.awareness.excluded.clone();unavailable.extend(&self.awareness.returning);
        for team in &self.roster.squads{
            unavailable.extend(&team.rear);
            if team.retreat||team.state.released{unavailable.extend(&team.members);}
        }
        let mut members=vec![];
        for &p in &e.ours{
            let Some(order)=orders.get(&p)else{continue};
            if unavailable.contains(&p)||order.safety||!relevant(order){continue}
            let Some(&o)=v.snap.index.get(&p)else{continue};
            if !enemies.contains(&order.target)&&!(s.members.contains(&p)&&order.target==s.target){continue}
            if (matches!(order.step,Step::Hold)||order.limits.sentry)&&!enemies.iter().any(|q|v.in_range(o,v.snap.index[q])){continue}
            members.push(o);
        }
        members.iter().any(|o|o.pointer_self==u.pointer_self).then_some(members)
    }
    fn tower_team<'a>(&self,v:&View<'a>,u:&'a Object,orders:&Actions,exposure:&Exposure)->Vec<&'a Object>{
        let p=u.pointer_self;let radius=number_setting(v,"AssemblyRadius",5.);
        let core=self.roster.squads.iter().find(|s|s.members.contains(&p)&&!s.rear.contains(&p));
        let candidates:Vec<_>=if let Some(s)=core.filter(|_|!self.watch.defenders.contains(&p)){
            if let Some(body)=self.battle_body(v,u,orders,s,exposure){return body}
            s.members.difference(&s.rear).filter(|q|!self.awareness.priority.contains(q)).filter_map(|q|v.snap.index.get(q).copied()).collect()
        }else{
            let target=enemy(v,orders[&p].target);
            orders.iter().filter(|(id,i)|**id==p||target.is_some_and(|t|enemy(v,i.target).is_some_and(|b|
                b.pointer_self==t.pointer_self||gap(raw(b),raw(t))<=radius))).filter_map(|(q,_)|v.snap.index.get(q).copied()).collect()
        };
        let mut group:Vec<_>=candidates.into_iter().filter(|o|!self.awareness.excluded.contains(&o.pointer_self)&&
            orders.get(&o.pointer_self).is_some_and(|a|!a.safety)&&gap(raw(u),raw(o))<=radius&&
            march::distance(v,o,raw(u),0.,radius)<=radius).collect();
        if group.is_empty(){group.push(u);}
        group
    }
    fn tower_verdict<'a>(&self,v:&View<'a>,team:&[&'a Object],orders:&Actions)->Result<Check>{
        let mut plan=contact::Plan::default();
        let mut seeds=indexmap::IndexMap::new();
        for &u in team{
            let p=u.pointer_self;let order=&orders[&p];
            let end=order.end(v,u,&self.awareness.owners);
            if let Some(t)=enemy(v,order.target){
                seeds.insert(t.pointer_self,t);if t.object_type==6{plan.objectives.insert(t.pointer_self);}
            }
            let exposure=Exposure::new(v,u);let mut covered=HashSet::new();
            for pos in samples(vector(raw(u)),end){
                let mut enter=false;
                for b in &exposure.towers{
                    let k=b.tower.pointer_self;
                    if !covered.contains(&k)&&exposure.covered(b,pos,0.){
                        seeds.insert(k,b.tower);covered.insert(k);enter=true
                    }
                }
                if enter{plan.advance.push((p,coordinates(pos)));}
            }
            plan.advance.push((p,coordinates(end)));
        }
        if seeds.is_empty(){return Ok(Check{unit:0,grade:None,ours:vec![],enemy:vec![]})}
        let foes=contact::opponents_near(v,&self.awareness,team,&seeds.into_values().collect::<Vec<_>>(),&plan);
        let mut mine=team.to_vec();let mut seen:HashSet<_>=team.iter().map(|o|o.pointer_self).collect();
        for o in interrupt::friendly(v){
            let p=o.pointer_self;
            if !seen.insert(p)||self.awareness.excluded.contains(&p)||orders.get(&p).is_some_and(|a|a.safety){continue}
            if foes.iter().any(|t|(o.object_type==6||matches!(o.current_mission,1|2|5|13)&&o.target_object==t.pointer_self)&&v.in_range(o,t)){
                mine.push(o)
            }
        }
        let sides=[mine,foes];
        let grade=contact::predict(v,&self.awareness,&sides,true,None,&plan)?.and_then(|r|r.grade);
        let [ours,enemy]=sides.map(|side|side.into_iter().map(|o|o.pointer_self).collect());
        Ok(Check{unit:0,grade,ours,enemy})
    }
}

fn safe_goal(v:&View,u:&Object,t:&Exposure,end:Vector)->Vector{
    let at=raw(u);let n=d(end,at);
    if t.to_point(at,end)&&march::direct_to(v,u,end,None){return end}
    let limit=(n.max(4.)*number_setting(v,"DetourRatio",2.)).min(n+number_setting(v,"DetourExtra",40.));
    let mut path=if t.clear(end){
        march::vector_detour(v,u,end,0.,&HashSet::new(),&[],None,12000,limit,|a,b|t.segment(a,b))
    }else{None};
    if path.is_none()&&n>number_setting(v,"EncounterRadius",12.){
        path=march::vector_detour(v,u,end,0.,&HashSet::new(),&[],None,12000,f64::INFINITY,|_,_|true);
    }
    let Some(path)=path else{return end};
    path.iter().rev().copied().find(|&b|gap(at,b)>0.6&&t.segment(at,b)&&march::direct_to(v,u,vector(b),None)).map_or(vector(at),vector)
}
fn avoid<'a>(v:&View<'a>,u:&'a Object,source:&Action,cost:&Cost,protection:&circles::Protection)->Action{
    let t=&cost.exposure;let at=vector(raw(u));
    let danger:Vec<_>=t.towers.iter().filter(|b|t.covered(b,at,0.)).collect();
    if !danger.is_empty(){
        let home=withdraw::home(v,u);let mut options=vec![];
        let leg=number_setting(v,"SortieRetreatDistance",16.);
        let margin=number_setting(v,"AvoidMargin",3.);
        let mobile=v.enemy.iter().filter(|o|o.object_type!=6&&d(at,raw(o))<=leg+radius(v,o)).filter_map(|&o|{
            formation::weapon(v,o,u).map(|r|(vector(raw(o)),d(at,raw(o)).min(r+margin)-0.25))
        }).collect::<Vec<_>>();
        let free=|q|mobile.iter().all(|&(o,k)|nearest(at,q,o)>=k);
        let escape=|goal,alts:Vec<Vector>|{
            let mut a=Action::direct(Purpose::Withdrawal,Step::Hold,0,&format!("{}:tower escape",source.reason));
            a.squad=source.squad;a.move_leg(u,goal,0.,length(goal,at)+1.,alts);
            a.safety=true;a.tower_safe=true;a.limits.tower_exit=true;a.escaping=free(goal);a
        };
        for r in [2.,4.,8.,leg]{for i in 0..16{
            let angle=i as f64*std::f64::consts::PI/8.;
            let q=withdraw::shift(at,(angle.cos(),angle.sin()),r);
            if !t.to_point(raw(u),q)||!march::direct_to(v,u,q,None){continue}
            let remaining=danger.iter().filter(|b|t.covered(b,q,0.)).count();
            let clearance=danger.iter().map(|b|d(q,b.origin)-contact::reach(v,b.tower,u,false)).fold(f64::INFINITY,f64::min);
            let score=(!free(q),remaining,if remaining==0{r}else{-clearance},home.map_or(0.,|o|d(q,raw(o))));
            options.push((score,q));
        }}
        options.sort_by(|a,b|a.0.partial_cmp(&b.0).unwrap());
        if let Some(&(rank,q))=options.first(){
            return escape(q,options.iter().skip(1).filter(|(k,_)|rank.0||!k.0).map(|r|r.1).take(6).collect())
        }
        if let Some(path)=cost.route(v,u,at,None,false,true,true,&protection.reserved){
            if let Some(q)=cost.leg(v,u,&path,f64::INFINITY,|_|true){
                let mut a=escape(q,vec![]);a.limits.cost=Some(cost.segment(at,q));return a
            }
        }
    }
    let foes=v.enemy.iter().copied().filter(|t|v.in_range(u,t)).collect::<Vec<_>>();
    let shot=contact::best(v,u,&foes,"",f64::INFINITY,true,true,None);
    let mut a=Action::direct(Purpose::Guard,Step::Hold,shot.map_or(0,|t|t.pointer_self),&format!("{}:tower blocked",source.reason));
    a.safety=true;a.tower_safe=true;a.limits.sentry=u.object_type==15;a.squad=source.squad;a
}
impl Director{
    pub(super) fn preview_towers(&self,v:&View,out:&mut Actions){
        if !v.enemy.iter().any(|o|o.object_type==6&&v.w.profile(o).is_some_and(|p|!p.weapons.is_empty())){return}
        for (&p,a)in out.iter_mut(){
            if a.tower_safe||a.limits.crush||a.limits.rerouted||a.goal().is_none(){continue}
            let u=v.snap.index[&p];let cover=Exposure::new(v,u);
            if cover.defended(){a.tower_safe=cover.to_point(raw(u),a.end(v,u,&self.awareness.owners));}
        }
    }
    pub(super) fn towers<'a>(&mut self,v:&View<'a>,safety_only:bool,out:&mut Actions)->Result<()>{
        self.protection.reset(v,&self.awareness);self.preview_towers(v,out);
        if !safety_only{self.protection.correct(v,&self.awareness.owners,out);}
        self.checks.clear();
        if !v.enemy.iter().any(|o|o.object_type==6&&v.w.profile(o).is_some_and(|p|!p.weapons.is_empty())){
            if !safety_only{self.remember_towers(v,out);}
            return Ok(())
        }
        let mut orders=out.clone();let mut seen=HashMap::<Vec<Ptr>,Check>::new();
        for (&p,a)in out.iter_mut(){
            if safety_only&&!a.safety||!relevant(a){continue}
            let u=v.snap.index[&p];let at=vector(raw(u));
            let cost=Cost::new(v,u,&a.limits.permit,&self.protection);
            let t=&cost.exposure;if !t.defended(){continue}
            if let (Some(q),Some(b))=(a.goal(),a.limits.cost){
                if cost.allowed(v,u,q,q,b){continue}
            }
            let mut end=a.end(v,u,&self.awareness.owners);let mut moving=length(at,end)>0.01;let mut safe=t.to_point(raw(u),end);
            if moving&&!a.limits.crush&&(!safe||!(march::direct_to(v,u,end,None)||a.dock_path(v,u,end))){
                let candidate=safe_goal(v,u,t,end);
                if length(at,candidate)>0.6&&t.to_point(raw(u),candidate)&&march::direct_to(v,u,candidate,None){
                    a.move_leg(u,candidate,0.,length(at,candidate)+1.,vec![]);
                    orders.insert(p,a.clone());end=candidate;safe=true;moving=true;
                }else if t.clear(end){
                    if let Some(route)=cost.route(v,u,end,None,false,false,false,&self.protection.reserved){
                        if let Some(q)=cost.leg(v,u,&route,f64::INFINITY,|_|true){
                            a.move_leg(u,q,0.,length(at,q)+1.,vec![]);
                            a.tower_safe=true;a.limits.cost=Some(cost.segment(at,q));orders.insert(p,a.clone());continue
                        }
                    }
                }
            }
            let inside=t.towers.iter().any(|b|t.covered(b,at,0.));
            if safe&&(moving||!inside){a.tower_safe=true;a.limit(u,end,moving);orders.insert(p,a.clone());continue}
            if a.safety&&moving{
                if !inside&&!a.limits.egress{*a=avoid(v,u,a,&cost,&self.protection);}
                continue
            }
            let team=self.tower_team(v,u,&orders,t);
            let mut key=team.iter().map(|o|o.pointer_self).collect::<Vec<_>>();key.sort_unstable();
            let mut check=if let Some(prior)=seen.get(&key){prior.clone()}else{
                let verdict=self.tower_verdict(v,&team,&orders)?;seen.insert(key,verdict.clone());verdict
            };
            check.unit=p;let win=check.grade.is_some_and(|g|g>0);
            self.checks.push(check);
            if win{
                a.tower_safe=true;a.limits.permit=crossing(v,u,a,t,&self.awareness.owners);
                a.limit(u,end,moving);orders.insert(p,a.clone());
            }else{*a=avoid(v,u,a,&cost,&self.protection);}
        }
        if !safety_only{self.remember_towers(v,out);}
        Ok(())
    }
    pub(super) fn protect_orders<'a>(&mut self,v:&View<'a>,available:&[&'a Object],safety:bool,out:&mut Actions)->Result<()>{
        self.towers(v,safety,out)?;
        if !safety&&self.protection.correct(v,&self.awareness.owners,out){self.towers(v,safety,out)?;}
        self.radiation(v,available,safety,out);Ok(())
    }
}

#[cfg(test)]
pub(super) fn remember_test_veto(d:&mut Director,v:&View,units:&[&Object]){
    let orders=units.iter().map(|o|(o.pointer_self,Action::direct(Purpose::Advance,Step::Hold,0,"T1TANK:tower blocked"))).collect();
    d.remember_towers(v,&orders);
    assert!(d.roster.squads[0].state.denied.0.contains_key(&d.roster.squads[0].target));
}
