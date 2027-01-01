use super::*;
use withdraw::{vector,length};
use crate::brain::fire::target_domain;

#[derive(Default)]
pub(super) struct Agents{
    miners:HashMap<Ptr,u32>,
    escorts:HashMap<Ptr,(u32,i64)>,
    pub infantry_target:Ptr,
    pub infantry_members:HashSet<Ptr>,
    pub in_formation:HashSet<Ptr>,
}
fn hunter(v:&View,u:&Object)->bool{
    let n=v.w.name(u);
    matches!(n,"YTNK"|"DRON"|"CAOS"|"HARV"|"JUMPJET"|"DISK"|"SCHP")||
    matches!(n,"HTNK"|"MTNK"|"LTNK")&&u.veterancy>=2.||formation::anti_infantry(v,u)
}
fn immunity(v:&View,u:&Object)->bool{
    if u.maneuver_telemetry_version>0{u.immune_radiation}else{yes(v.w.catalog.get(v.w.name(u),"ImmuneToRadiation"))}
}
fn rise(v:&View,u:&Object,t:&Object,reason:&str)->Action{
    let aim=escort::toward(vector(raw(u)),vector(raw(t)),1.);
    let end=withdraw::safe_point(v,u,aim,&[],0.,f64::INFINITY);
    escort::moving(u,end,0,reason)
}
fn danger<'a>(v:&View<'a>,u:&Object)->Vec<(&'a Object,f64)>{
    let r=number_setting(v,"RadiationAvoidRadius",30.);
    v.enemy.iter().copied().filter(|e|(matches!(v.w.name(e),"DRON"|"CAOS")||e.movement_domain==3)&&gap(raw(u),raw(e))<=r).map(|e|(e,r)).collect()
}
impl Director{
    pub(super) fn focus_desolators<'a>(&mut self,v:&View<'a>,out:&mut Actions){
        let mut old=std::mem::take(&mut self.deso.miners);
        let goals=v.enemy.iter().copied().filter(|u|v.w.name(u)=="DESO").collect::<Vec<_>>();
        if !goals.is_empty(){
            for u in &v.snap.s.objects{
                let p=u.pointer_self;
                if !live(u)||u.object_type==6||!self.awareness.owners.contains(&u.pointer_house)||
                    self.awareness.excluded.contains(&p)||u.immobilized||u.parasite_eating_me!=0||role(v,u)=="SNIPEFVMOV"||
                    !hunter(v,u)||out.get(&p).is_some_and(|a|a.limits.egress){continue}
                let n=v.w.name(u);
                let folded=u.deployed&&matches!(n,"DESO"|"SCHP");
                let mut ready;
                let shot=if folded{ready=u.clone();ready.deployed=false;&ready}else{u};
                let Some(enemy)=goals.iter().copied().filter(|t|gap(raw(u),raw(t))<=6.&&
                    march::distance(v,u,raw(t),0.,6.)<=6.&&!v.eligible(shot,t).is_empty())
                    .min_by_key(|t|(gap(raw(u),raw(t)).to_bits(),t.pointer_self))else{continue};
                let a=if folded{rise(v,u,enemy,"DESO:rise for priority focus")}else if n=="HARV"{
                    if u.unloading||matches!(u.current_mission,15|16){continue}
                    old.remove(&p);self.deso.miners.insert(p,u.unique_id);
                    Action::direct(Purpose::Fire,Step::Attack,enemy.pointer_self,"DESO:priority focus")
                }else{clash::engage(v,u,enemy,&self.awareness.owners,"DESO:priority focus")};
                out.insert(p,a);
            }
        }
        for (p,uid) in old{
            if !self.awareness.excluded.contains(&p)&&v.snap.index.get(&p).is_some_and(|u|u.unique_id==uid&&live(u)&&self.awareness.owners.contains(&u.pointer_house)){
                let mut a=Action::direct(Purpose::Guard,Step::Hold,0,"DESO:resume harvest");
                a.limits.harvest=true;out.insert(p,a);
            }
        }
    }
    pub(super) fn focus_early<'a>(&mut self,v:&View<'a>,turn:&mut Turn)->Result<()>{
        let mut early=turn.out.iter().filter(|(_,a)|a.limits.egress).map(|(&p,a)|(p,a.clone())).collect::<Actions>();
        self.focus_desolators(v,&mut early);
        early.retain(|_,a|a.reason.starts_with("DESO:"));
        if early.is_empty(){return Ok(())}
        let selected=early.keys().filter_map(|p|v.snap.index.get(p).copied()).collect::<Vec<_>>();
        self.protect_orders(v,&selected,false,&mut early)?;
        early.retain(|p,a|a.reason.starts_with("DESO:")&&!self.protection.urgent.contains_key(p));
        for (&p,a) in &early{
            self.awareness.priority.insert(p);
            let key=a.identity(v);
            self.awareness.commitments.insert(p,(v.snap.index[&p].unique_id,key.0,key.1));
        }
        turn.out.extend(early.clone());turn.focus=early;Ok(())
    }
    pub(super) fn deso_escape<'a>(&self,v:&View<'a>,available:&[&'a Object],turn:&Turn)->Actions{
        let mut result=Actions::new();
        let mut preview=None;
        for &u in available{
            let p=u.pointer_self;
            if role(v,u)!="FUSHE"||u.unique_id==0||turn.out.contains_key(&p)||self.awareness.priority.contains(&p)||
                turn.exits.claimed(u)||self.deso.in_formation.contains(&p){continue}
            let threats=danger(v,u);
            if threats.is_empty(){continue}
            let t=Exposure::new(v,u);
            if !t.radiation.is_empty(){continue}
            let prior=v.paths.take();
            preview.get_or_insert_with(||self.fallback.clone()).individual(v,&[u],&threats,"FUSHE:avoid",false,&mut result);
            v.paths.replace(prior);
            if !t.defended(){continue}
            let Some(a)=result.get_mut(&p)else{continue};
            let end=a.end(v,u,&self.awareness.owners);
            let moving=length(vector(raw(u)),end)>0.01;
            if !t.to_point(raw(u),end)||(moving&&!march::direct_to(v,u,end,None))||
                (!moving&&t.towers.iter().any(|b|t.covered(b,vector(raw(u)),0.))){
                result.shift_remove(&p);continue
            }
            a.tower_safe=true;
            // Apply the same checked movement mode as the final tower pass.
            a.limit(u,end,moving);
        }
        result
    }
    pub(super) fn deso_combat<'a>(&mut self,v:&View<'a>,available:&[&'a Object],out:&mut Actions){
        for &u in available{
            if role(v,u)!="FUSHE"{continue}
            let threats=danger(v,u);
            if !threats.is_empty(){
                self.fallback.individual(v,&[u],&threats,"FUSHE:avoid",false,out);continue
            }
            let catalog=&v.w.catalog;
            let warhead=catalog.get(catalog.get(v.w.name(u),"Secondary"),"Warhead");
            let r=catalog.get(warhead,"CellSpread").parse::<f64>().unwrap_or(10.).max(1.);
            let near=|x:&Object|x.object_type!=6&&target_domain(x)!=3&&!immunity(v,x)&&gap(raw(x),raw(u))<=r;
            let foes=v.enemy.iter().copied().filter(|x|near(x)).collect::<Vec<_>>();
            let Some(&enemy)=foes.iter().min_by_key(|x|gap(raw(x),raw(u)).to_bits())else{continue};
            let friends=interrupt::friendly(v).into_iter().filter(|x|near(x)).collect::<Vec<_>>();
            let value=|team:&[&Object]|team.iter().map(|x|v.w.types[&x.pointer_technotypeclass].cost as i64).sum::<i64>();
            let order=if !friends.is_empty()&&value(&friends)>=value(&foes){
                if u.deployed{rise(v,u,enemy,"FUSHE:rise to protect friendly")}
                else if let Some(t)=contact::best(v,u,&foes,"",f64::INFINITY,true,false,None){
                    Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,"FUSHE:friendly value >= enemy")
                }else{Action::direct(Purpose::Fire,Step::Hold,0,"FUSHE:protect friendly")}
            }else{
                let mut a=Action::direct(Purpose::Fire,Step::Hold,0,"FUSHE:cycle");
                a.limits.cycle=Some(raw(enemy));a
            };
            out.insert(u.pointer_self,order);
        }
    }
}

impl Director{
    pub(super) fn deso_follow<'a>(&mut self,v:&View<'a>,available:&[&'a Object],out:&mut Actions){
        self.deso.escorts.retain(|p,(uid,_)|v.snap.index.get(p).is_some_and(|o|live(o)&&o.unique_id==*uid));
        for &u in available{
            let p=u.pointer_self;
            if role(v,u)!="FUSHE"||out.contains_key(&p)||self.awareness.priority.contains(&p){continue}
            let range=number_setting(v,"RadiationBuildingDistance",68.);
            let sites=v.enemy.iter().copied().filter(|b|b.object_type==6&&march::distance(v,u,raw(b),1.,f64::INFINITY)<=range)
                .map(|b|(b.pointer_self,b)).collect::<HashMap<_,_>>();
            let mut groups=Vec::new();
            for s in &self.roster.squads{
                let Some(b)=sites.get(&s.target)else{continue};
                if s.state.battle.as_ref().is_some_and(|e|!e.fight){continue}
                for q in &s.members{
                    if self.awareness.priority.contains(q)||self.awareness.excluded.contains(q){continue}
                    let Some(a)=out.get(q)else{continue};
                    if !a.safety&&(matches!(a.step,Step::Move{..}|Step::Attack)||matches!(a.step,Step::Hold)&&a.reason=="T1TANK:assemble"){
                        if let Some(t)=v.snap.index.get(q){groups.push((i64::from(s.id),*b,*t));}
                    }
                }
            }
            if let Some(b)=sites.get(&self.deso.infantry_target){
                for team in escort::cooperating(v,&self.awareness,1){
                    let qualified=team.into_iter().filter(|t|self.deso.infantry_members.contains(&t.pointer_self)&&
                        role(v,t)=="JJ"&&!self.awareness.excluded.contains(&t.pointer_self)&&out.get(&t.pointer_self)
                        .is_some_and(|a|!a.safety&&(a.limits.pressure||a.limits.sentry)&&a.reason.contains("advance"))).collect::<Vec<_>>();
                    if let Some(key)=qualified.iter().map(|t|t.pointer_self).min(){
                        groups.extend(qualified.into_iter().map(|t|(-i64::from(key),*b,t)));
                    }
                }
            }
            let mut choices=vec![];
            for (id,b,t) in groups{
                let mut goal=escort::toward(vector(raw(t)),vector(raw(b)),-number_setting(v,"FollowDistance",3.));
                if !march::allowed(v,circles::cell(goal),march::domain(v,u)){goal=vector(raw(t));}
                let cost=march::vector_distance(v,u,goal,0.5,f64::INFINITY);
                if cost.is_finite(){choices.push((cost,id,t.pointer_self,goal));}
            }
            let by_cost=|&(cost,id,ptr,_):&(f64,i64,Ptr,Vector)|(cost.to_bits(),id,ptr);
            let a=if let Some(first)=choices.iter().copied().min_by_key(by_cost){
                let radius=number_setting(v,"AssemblyRadius",5.);
                let (_,id,_,goal)=choices.into_iter().filter(|&(cost,id,_,_)|self.deso.escorts.get(&p)==Some(&(u.unique_id,id))&&cost<=first.0+radius)
                    .min_by_key(by_cost).unwrap_or(first);
                self.deso.escorts.insert(p,(u.unique_id,id));
                let mut a=escort::moving(u,goal,0,"FUSHE:follow advancing army");
                if let Step::Move{ref mut stop,..}=a.step{*stop=0.5;}
                a
            }else{
                self.deso.escorts.remove(&p);
                self.watch.guard(v,&self.awareness,u,if sites.is_empty(){"FUSHE"}else{"FUSHE:no advancing army"},false,false)
            };
            out.insert(p,a);
        }
    }
}

#[cfg(test)]
#[path="desolator_tests.rs"] pub(super) mod tests;
