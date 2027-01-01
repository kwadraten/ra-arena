use super::*;
use super::super::timing;
use crate::brain::fire::target_domain;
use withdraw::vector;

type Ships<'a>=Vec<&'a Object>;
type Zones<'a>=Vec<(&'a Object,f64)>;
#[derive(Default)]
pub(super) struct Fleet{
    contacts:indexmap::IndexMap<Vec<Ptr>,contact::Encounter>,
    health:HashMap<Ptr,(u32,i32)>,
    pub(super) draws:Vec<bool>,
    #[cfg(test)]pub(super) fixed:std::collections::VecDeque<bool>,
}
fn pick<'a>(v:&View,u:&Object,targets:&[&'a Object],combat:bool)->Option<&'a Object>{
    contact::best(v,u,targets,"",f64::INFINITY,true,combat,None)
}
fn naval(v:&View,u:&Object)->bool{yes(v.w.catalog.get(v.w.name(u),"Naval"))}
fn enemies<'a>(v:&View<'a>)->Vec<Ships<'a>>{
    let seen:HashSet<_>=v.enemy.iter().map(|o|o.pointer_self).collect();
    v.snap.troops.list.iter().filter(|t|t.domain==2).map(|t|t.members.iter()
        .filter(|p|seen.contains(p)).map(|p|v.snap.index[p]).collect::<Ships>())
        .filter(|g|!g.is_empty()).collect()
}
fn reachable<'a,'b>(v:&View,leader:&Object,groups:&'b[Ships<'a>])->Vec<(f64,&'b Ships<'a>)>{
    groups.iter().filter_map(|g|{
        let cost=march::vector_distance(v,leader,origin(g),3.,f64::INFINITY);
        cost.is_finite().then_some((cost,g))
    }).collect()
}
impl Director{
    pub(in crate::brain) fn fleet_draws(&self)->&[bool]{&self.fleet.draws}
    pub(super) fn fleet_orders<'a>(&mut self,v:&View<'a>,units:&[&'a Object],out:&mut Actions)->Result<()>{
        self.fleet.draws.clear();
        self.fleet.health.retain(|p,(uid,_)|v.snap.index.get(p).is_some_and(|u|u.unique_id==*uid));
        if !units.iter().any(|u|matches!(role(v,u),"T1NAVI"|"LEIMING"|"HAIXIE"|"YOUYU"|"WUWEI")){
            self.fleet.contacts.clear();return Ok(())
        }
        let available:HashSet<_>=units.iter().map(|u|u.pointer_self).collect();
        let mut seen=HashSet::new();
        let groups=enemies(v);
        for group in crush::allied(v,&self.awareness.owners,2){
            for task in ["LEIMING","T1NAVI"]{
                let team:Ships=group.iter().copied().filter(|u|available.contains(&u.pointer_self)&&role(v,u)==task).collect();
                if team.is_empty(){continue}
                let key=self.fleet.contacts.keys().find(|k|team.iter().any(|u|k.contains(&u.pointer_self))).cloned()
                    .unwrap_or_else(||team.iter().map(|u|u.pointer_self).collect());
                seen.insert(key.clone());
                let is_sub=task=="LEIMING";
                let magnets=if is_sub{avoidance::risk(v,team[0],None,false)}else{vec![]};
                let mut team=team;
                if is_sub{team.retain(|u|!self.awareness.excluded.contains(&u.pointer_self)&&
                    !magnets.iter().any(|&(t,r)|gap(raw(u),raw(t))<=r));}
                if team.is_empty(){continue}
                let previous=self.fleet.contacts.get(&key).cloned();
                let event=contact::sea_contact(v,&self.roster,&self.awareness,&team,previous,&mut ||{
                    use std::hash::{BuildHasher,RandomState};
                    let sample=||RandomState::new().hash_one(())&1==0;
                    #[cfg(test)]let choice=self.fleet.fixed.pop_front().unwrap_or_else(sample);
                    #[cfg(not(test))]let choice=sample();
                    self.fleet.draws.push(choice);choice
                })?;
                let fight=event.encounter.as_ref().is_some_and(|e|e.fight);
                let active=event.encounter.is_some();
                if let Some(e)=event.encounter{self.fleet.contacts.insert(key,e);}else{self.fleet.contacts.shift_remove(&key);}
                let mut navy=vec![];
                if is_sub{
                    navy=v.enemy.iter().copied().filter(|t|t.object_type!=6&&target_domain(t)==2).collect();
                    let planes:Ships=v.enemy.iter().copied().filter(|t|v.w.behavior(v.w.name(t))=="ASW").collect();
                    team.retain(|&u|{
                        let Some(a)=self.response(v,u,fight,&navy,&planes,&magnets)else{return true};
                        out.insert(u.pointer_self,a);false
                    });
                    if team.is_empty(){continue}
                }
                if active&&fight{
                    let ships:Ships=event.near.iter().copied().filter(|t|target_domain(t)==2).collect();
                    for &u in &team{
                        let target=if is_sub{pick(v,u,&ships,true)}else{None}.or_else(||pick(v,u,&event.near,false));
                        let cmd=if let Some(t)=target{clash::engage(v,u,t,&self.awareness.owners,
                            if is_sub{"LEIMING:naval contact"}else{"T1NAVI:fight"})}
                        else if is_sub{self.watch.guard(v,&self.awareness,u,"LEIMING:protect shipyard",true,false)}
                        else{continue};
                        out.insert(u.pointer_self,cmd);
                    }
                    continue
                }
                if active&&!is_sub{
                    let danger:Zones=event.near.iter().map(|&t|(t,radius(v,t))).collect();
                    if !danger.is_empty(){self.fallback.individual(v,&team,&danger,"T1NAVI:retreat",false,out);}
                    continue
                }
                let routes=if !active{reachable(v,team[0],&groups)}else{vec![]};
                if let Some(&(_,foes))=routes.iter().min_by(|a,b|a.0.total_cmp(&b.0)){
                    if !contact::compare(v,&self.awareness,&team,foes,false,false,None)?.is_some_and(|g|g>=0){
                        let label=if is_sub{"LEIMING:protect shipyard"}else{"T1NAVI:protect shipyard"};
                        for &u in &team{out.insert(u.pointer_self,self.watch.guard(v,&self.awareness,u,label,true,false));}
                        continue
                    }
                }
                if is_sub{self.bombard(v,&team,&navy,&magnets,out);continue}
                let mut targets:Ships=v.enemy.iter().copied().filter(|t|t.object_type==6&&naval(v,t)).collect();
                targets.extend(routes.iter().flat_map(|(_,g)|g.iter().copied()));
                for &u in &team{
                    let best=targets.iter().copied().filter_map(|t|{
                        let options=contact::arms(v,u,t,true);
                        let range=options.iter().map(|o|o.range).reduce(f64::max)?;
                        Some((march::distance(v,u,raw(t),range.max(1.),f64::INFINITY),t))
                    }).min_by(|a,b|a.0.total_cmp(&b.0));
                    let a=if let Some((_,t))=best{clash::engage(v,u,t,&self.awareness.owners,"T1NAVI:objective")}
                        else{self.watch.guard(v,&self.awareness,u,"T1NAVI:no target",true,false)};
                    out.insert(u.pointer_self,a);
                }
            }
        }
        self.fleet.contacts.retain(|k,_|seen.contains(k));
        for &u in units{
            let r=role(v,u);
            if matches!(r,"YOUYU"|"HAIXIE"|"WUWEI"){self.ship(v,u,r,units,&groups,out);}
        }
        Ok(())
    }

    fn ship<'a>(&mut self,v:&View<'a>,u:&'a Object,role_name:&str,units:&[&'a Object],groups:&[Ships<'a>],out:&mut Actions){
        let avoid=number_setting(v,"AvoidMargin",3.);
        let danger:Zones=v.enemy.iter().copied().filter(|t|match v.w.behavior(v.w.name(t)){
            "DLPH"=>true,"SUB"|"DEST"|"SQD"=>role_name!="YOUYU",_=>false
        }).map(|t|(t,radius(v,t).max(6.)+avoid)).filter(|&(t,r)|gap(raw(t),raw(u))<=r).collect();
        if !danger.is_empty(){self.fallback.individual(v,&[u],&danger,&format!("{role_name}:avoid"),false,out);return}
        let p=u.pointer_self;
        let owners=&self.awareness.owners;
        let a=match role_name{
            "HAIXIE"=>{
                let close:Ships=v.enemy.iter().copied().filter(|t|v.in_range(u,t)).collect();
                let sky:Ships=close.iter().copied().filter(|t|target_domain(t)==3).collect();
                if let Some(t)=pick(v,u,if sky.is_empty(){&close}else{&sky},false){
                    out.insert(p,clash::engage(v,u,t,owners,"HAIXIE:fire"));return
                }
                let sea_air:Ships=v.enemy.iter().copied().filter(|t|target_domain(t)==3&&v.w.seas.sea_at.contains_key(&point(t))).collect();
                if let Some(t)=pick(v,u,&sea_air,false){
                    let a=clash::engage(v,u,t,owners,"HAIXIE:intercept");
                    if !a.reason.ends_with(":no firing position"){out.insert(p,a);return}
                }
                units.iter().copied().filter(|t|role(v,t)=="T1NAVI")
                    .map(|t|(march::distance(v,u,raw(t),2.,f64::INFINITY),t)).filter(|e|e.0.is_finite())
                    .min_by(|a,b|a.0.total_cmp(&b.0)).map(|(_,t)|allied::march_to(u,vector(raw(t)),2.,false,"HAIXIE:follow"))
            }
            "YOUYU"=>{
                let small:Ships=groups.iter().filter(|g|g.len()<=3).flat_map(|g|g.iter().copied()).collect();
                pick(v,u,&small,false).map(|t|clash::engage(v,u,t,owners,"YOUYU:small group"))
            }
            "WUWEI"=>{
                let targets:Ships=v.enemy.iter().copied().filter(|t|(t.object_type==6||t.movement_domain==2)&&
                    timing::firing(v,u,t,owners).is_some()).collect();
                contact::best(v,u,&targets,"",f64::INFINITY,false,false,None).map(|t|clash::engage(v,u,t,owners,"WUWEI:fire"))
            }
            _=>unreachable!(),
        };
        out.insert(p,a.unwrap_or_else(||self.watch.guard(v,&self.awareness,u,role_name,true,false)));
    }

    fn response<'a>(&mut self,v:&View<'a>,u:&'a Object,fight:bool,navy:&[&'a Object],planes:&[&'a Object],magnets:&[(&Object,f64)])->Option<Action>{
        let p=u.pointer_self;let pos=raw(u);let uid=u.unique_id;
        let hit=self.fleet.health.insert(p,(uid,u.health)).is_some_and(|(id,hp)|id==uid&&u.health<hp);
        let limit=number_setting(v,"EncounterRadius",12.);
        let near=|t:&Object|gap(pos,raw(t))<=limit;
        let incoming:Ships=planes.iter().copied().filter(|t|t.target_object==p&&near(t)).collect();
        let locked:Ships=navy.iter().copied().filter(|t|t.target_object==p).collect();
        let close:Ships=locked.iter().copied().filter(|t|near(t)).collect();
        if incoming.is_empty()&&close.is_empty()&&!hit{
            let (id,r,q,at)=self.mobile.last.get(&p)?;
            if *id!=uid||r!="LEIMING:break contact"||v.f.saturating_sub(*at)>number_setting(v,"EncounterReleaseFrames",150.)as u32||
                gap(pos,*q)<=1.5||!march::direct_to(v,u,vector(*q),None)||!interrupt::spider_safe(pos,*q,magnets){return None}
            let cover=Exposure::new(v,u);
            if !cover.segment(pos,*q)||!cover.rad_segment(pos,*q){return None}
            let step=Step::Move{goal:*q,exact:false,stop:0.,max:2.*number_setting(v,"RetreatDistance",8.),alternatives:vec![]};
            let mut a=Action::direct(Purpose::Withdrawal,step,0,r);a.safety=true;a.tower_safe=true;return Some(a)
        }
        let ships:Ships=navy.iter().copied().filter(|t|near(t)&&!v.eligible(u,t).is_empty()).collect();
        let shots:Ships=ships.iter().copied().filter(|t|v.in_range(u,t)).collect();
        let priority:Ships=shots.iter().copied().filter(|t|t.target_object==p).collect();
        let reply=pick(v,u,if priority.is_empty(){&shots}else{&priority},true);
        if fight{
            if let Some(t)=reply.or_else(||pick(v,u,if close.is_empty(){&ships}else{&close},true)){
                let a=clash::engage(v,u,t,&self.awareness.owners,"LEIMING:counterattack");
                if !a.reason.ends_with(":no firing position"){return Some(a)}
            }
        }
        let mut attackers=[close,locked,incoming,ships].into_iter().find(|g|!g.is_empty()).unwrap_or_default();
        if attackers.is_empty(){attackers.extend(v.enemy.iter().copied().filter(|t|t.pointer_self==u.target_object));}
        if let Some(a)=self.mobile.separate(v,u,&attackers,"LEIMING:break contact",magnets,0){return Some(a)}
        let mut a=if let Some(t)=reply{Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,"LEIMING:trapped counterattack")}
            else{Action::direct(Purpose::Withdrawal,Step::Hold,0,"LEIMING:cancel bombardment")};
        a.safety=true;Some(a)
    }


    fn bombard<'a>(&mut self,v:&View<'a>,team:&[&'a Object],navy:&[&'a Object],magnets:&[(&Object,f64)],out:&mut Actions){
        let muscle:Zones=navy.iter().copied().filter(|t|matches!(v.w.behavior(v.w.name(t)),"BSUB"|"SUB"|"SQD"|"DEST"|"DLPH"))
            .map(|t|{
                let r=v.eligible(t,team[0]).iter().map(|a|a.range).fold(0.,f64::max);
                (t,2.+if r>0.{r}else{radius(v,t)})
            }).collect();
        let avoided:Zones=magnets.iter().chain(&muscle).copied().collect();
        let shores:Ships=v.enemy.iter().copied().filter(|t|if t.object_type==6{!naval(v,t)}else{t.movement_domain==1}).collect();
        'vessel:for &u in team{
            let p=u.pointer_self;let pos=raw(u);
            let nearby:Ships=muscle.iter().filter(|&&(t,r)|gap(raw(t),pos)<=r).map(|&(t,_)|t).collect();
            if !nearby.is_empty(){
                let a=self.mobile.separate(v,u,&nearby,"LEIMING:avoid navy",magnets,0).unwrap_or_else(||{
                    let shots:Ships=nearby.iter().copied().filter(|t|v.in_range(u,t)).collect();
                    let target=pick(v,u,&shots,true);
                    let mut a=Action::direct(Purpose::Withdrawal,if target.is_some(){Step::Attack}else{Step::Hold},
                        target.map_or(0,|t|t.pointer_self),"LEIMING:blocked withdrawal");a.safety=true;a
                });
                out.insert(p,a);continue
            }
            let mut coast=shores.clone();coast.sort_by_key(|t|gap(raw(t),pos).to_bits());
            for t in coast{
                let Some(reach)=contact::arms(v,u,t,true).iter().map(|a|a.range).reduce(f64::max)else{continue};
                if v.in_range(u,t){
                    let range=gap(raw(t),pos);
                    if range<reach-1.5{
                        let goal=escort::toward(vector(raw(t)),vector(pos),reach-0.5);
                        let q=withdraw::safe_point(v,u,goal,&avoided,0.,f64::INFINITY);
                        let end=d(q,raw(t));
                        if range+1.<end&&end<=reach&&march::direct_to(v,u,q,None)&&
                            avoided.iter().all(|&(e,r)|escort::nearest(pos,q,raw(e))>=r){
                            let mut a=allied::march_to(u,q,0.,false,"LEIMING:bombard at maximum range");
                            a.limits.attack_move=true;a.target=t.pointer_self;
                            out.insert(p,a);continue 'vessel
                        }
                    }
                    out.insert(p,Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,"LEIMING:bombard"));continue 'vessel
                }
                if let Some(fire)=timing::firing(v,u,t,&self.awareness.owners){
                    if let Some(q)=allied::leg(v,u,fire.goal,fire.stop,&avoided){
                        out.insert(p,allied::march_to(u,vector(q),0.,false,"LEIMING:approach bombardment range"));continue 'vessel
                    }
                }
            }
            let target=v.enemy.iter().copied().filter(|t|(t.movement_domain==2||t.object_type==6&&naval(v,t))&&
                !contact::arms(v,u,t,true).is_empty()).filter_map(|t|{
                    let f=timing::firing(v,u,t,&self.awareness.owners)?;
                    f.cost.is_finite().then_some((f.cost,t))
                }).min_by(|a,b|a.0.total_cmp(&b.0).then(a.1.pointer_self.cmp(&b.1.pointer_self)));
            let a=if let Some((_,t))=target{clash::engage(v,u,t,&self.awareness.owners,"LEIMING:naval objective")}
                else{self.watch.guard(v,&self.awareness,u,"LEIMING:protect shipyard",true,false)};
            out.insert(p,a);
        }
    }
}
