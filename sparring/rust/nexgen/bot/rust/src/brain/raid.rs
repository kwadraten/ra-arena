//! Ground raids keep two envelopes. A truck can drive past a guard dog,
//! but must not let its passenger out next to one.
use super::*;
use crate::brain::{ground::mid,road,task_book::{self,Task as Team,State}};
use task_motion::threats;
#[derive(Clone,Copy)]
pub(super) enum Check<'a>{Normal,Drive,Rider(Option<&'a Object>)}
// Static probe reachability says nothing about a friendly mobile parked
// on the last commanded waypoint. Keep that evidence local to the task.
pub(super) struct Passage {
    rider:Key, objective:Option<Key>, origin:Pos,
    last:Option<task_book::RaidLeg>,
    pub(super) blocked:HashSet<Pos>,
    pub(super) issued:Option<Pos>,
}
impl Passage {
    pub(super) fn aboard(&self,v:&View,truck:&Object)->bool {
        task_book::lookup(v,self.rider).is_some_and(|p|p.pointer_house==v.h.self_ && p.transporter==truck.pointer_self)
    }
    pub(super) fn taken(&self,v:&View,truck:&Object,p:Pos)->bool {
        v.own.iter().any(|o|o.object_type!=6 && !o.airborne && o.on_bridge==truck.on_bridge &&
            live(o) && id(o)!=self.rider && o.pointer_self!=truck.pointer_self && point(o)==p)
    }
    pub(super) fn valid(&self,v:&View,truck:&Object)->bool {
        raw(truck)==self.origin && matches!(truck.current_mission,2|5) &&
        truck.target_object==0 && road::destination(truck).is_none() &&
        live(truck) && !truck.immobilized && !truck.deployed && !truck.airborne &&
        truck.transporter==0 && truck.pointer_house==v.h.self_ &&
        self.objective.is_none_or(|k|v.enemy.iter().any(|b|id(b)==k && live(b)))
    }
    fn new(r:&Reaction,v:&View,t:&Team,truck:&Object,rider:Key,objective:Option<Key>,why:&str)->Self {
        let key=id(truck);
        let origin=raw(truck);
        let last=t.raid.legs.get(&key).copied().filter(|leg|
            leg.rider==rider && leg.objective==objective && leg.origin==origin &&
            leg.sent<v.f && r.task_orders.get(&key).is_some_and(|(f,name)|*f==leg.sent && name==why));
        let mut pass=Self{rider,objective,origin,last,blocked:HashSet::new(),issued:None};
        if let Some(leg)=last.filter(|leg|v.f.saturating_sub(leg.since)>=dispatch::interval(v)) {
            let p=leg.avoided.unwrap_or(cell(leg.waypoint));
            if p!=cell(origin) && pass.aboard(v,truck) && pass.valid(v,truck) && pass.taken(v,truck,p) {
                pass.blocked.insert(p);
            }
        }
        pass
    }
    fn commit(self,t:&mut Team,key:Key,f:u32) {
        let Some(waypoint)=self.issued else{return};
        let avoided=self.blocked.iter().next().copied();
        let since=self.last.filter(|leg|leg.waypoint==waypoint||avoided.is_some()).map_or(f,|leg|leg.since);
        t.raid.legs.insert(key,task_book::RaidLeg{rider:self.rider,objective:self.objective,origin:self.origin,waypoint,since,sent:f,avoided});
    }
}
pub(super) fn risks(v:&View,u:&Object,passenger:Option<&Object>,drive:bool)->Vec<Circle>{
    v.enemy.iter().filter_map(|&e|{
        let range=|t:&Object|contact::arms(v,e,t,false).into_iter().map(|w|w.range).fold(0.,f64::max);
        let reach=range(u).max(passenger.map_or(0.,range));
        let building=e.object_type==6;
        let targeted=e.target_object==u.pointer_self;
        let moving=matches!(e.current_mission,1..=3)||targeted;
        let speed=rule(v.w,v.w.name(e),"Speed",0.);
        let radius=if drive{
            if reach<=0.{return None}
            reach+1.5+if !building&&moving{(speed*0.35).min(2.5)}else{0.}
        }else if building{
            if reach<=0.{return None}
            reach+2.
        }else if reach>0.{
            let closing=targeted||moving&&road::destination(e).is_some_and(|d|contact::toward(e,d,u)>0.);
            let lead=if closing{(speed*0.55).min(4.)}else{(speed*0.2).min(1.)};
            4f64.max(reach+1.5)+lead
        }else if e.is_harvester{3.}else{2.};
        Some((road::origin(v.w,e),radius))
    }).collect()
}
// Navigation.detour rejects the hint before it considers alternate goals.
pub(super) fn screened(from:Pos,goal:Pos,stop:f64,circles:&[Circle])->bool{
    circles.iter().any(|&(p,r)|gap(from,p)>=r&&gap(goal,p)+stop+0.5<r)
}
fn step((x,y):Pos,cells:i32,angle:f64)->Pos{
    mid(cell(((x as f64+256.*cells as f64*angle.cos())as i32,(y as f64+256.*cells as f64*angle.sin())as i32)))
}
fn bearing(a:Pos,b:Pos)->f64{((a.1-b.1)as f64).atan2((a.0-b.0)as f64)}
pub(super) fn hold(v:&View,truck:&Object,stay:bool)->Order{
    let p=raw(truck);
    let mut q=Order::unit(v.h.array_index,truck,0x77).pos(p.0,p.1);
    if stay{q.z=0x484f4c44}
    q
}
pub(super) fn halt_inf(v:&View,u:&Object)->Order{
    let mut q=Order::unit(v.h.array_index,u,0x7a);q.flag=0x5146;q
}
impl Reaction{
    pub(super) fn raid_escape(&mut self,v:&View,u:&Object,circles:&[Circle],why:&'static str,io:&mut impl Native)->Result<bool>{
        #[cfg(test)]
        io.observe(serde_json::json!({"raid_escape":true}));
        let fleeing=self.escape(v,u,circles,why);
        if fleeing{self.flush(v,io)?;}
        Ok(fleeing)
    }
    pub(super) fn pickup(&mut self,v:&View,truck:&Object,crew:&Object,io:&mut impl Native)->Result<bool>{
        if !live(crew)||crew.deployed||self.task_exits.contains_key(&id(crew)){return Ok(false)}
        let a=raw(truck);let b=raw(crew);let dist=gap(a,b);
        let hard=risks(v,truck,None,true);
        let boarding=crew.current_mission==7&&(crew.target_object==0||crew.target_object==truck.pointer_self);
        let recent=self.stamped(id(crew),v.f,"raid board",180);
        let moving=matches!(truck.current_mission,1|2|15);
        if boarding&&recent&&dist<=1.&&!moving&&hard.iter().all(|&(o,r)|gap(a,o)>=r){return Ok(true)}
        if self.raid_escape(v,truck,&hard,"raid pickup evade",io)?{
            self.raid_escape(v,crew,&risks(v,crew,None,false),"raid escort evade",io)?;
            return Ok(true)
        }
        let dogs=||v.enemy.iter().copied().filter(|e|matches!(v.w.name(e),"DOG"|"ADOG"));
        let dog=dogs().filter(|&e|{
            let chasing=e.target_object==crew.pointer_self;
            (chasing||gap(raw(e),b)<7.)&&(v.in_range(truck,e)||chasing&&gap(raw(e),a)<=9.&&
                contact::reach(v,truck,e,false)>0.&&safe(a,raw(e),&hard))
        }).min_by_key(|e|gap(raw(e),b).to_bits());
        if let Some(dog)=dog{
            if (truck.target_object!=dog.pointer_self||truck.current_mission!=1)&&!self.stamped(id(truck),v.f,"raid cover",25){
                let shot=if v.in_range(truck,dog){0x76}else{0x78};
                if shot==0x76&&truck.current_mission==1&&truck.target_object!=dog.pointer_self{
                    io.write(hold(v,truck,io.hold_marker()),"raid brake");
                }
                if io.write(Order::unit(v.h.array_index,truck,shot).aim(dog),"raid cover"){
                    self.task_orders.insert(id(truck),(v.f,"raid cover".into()));
                }
            }
            if dist>2.&&gap(raw(dog),b)<dist*2.+2.{
                let danger=risks(v,crew,None,false);
                let away=bearing(b,raw(dog));
                let mut steps=[0.5,-0.5,0.,1.1,-1.1,1.45,-1.45].map(|d|step(b,4,away+d));
                steps.sort_by_key(|&q|float_sort(gap(q,a)-0.4*gap(q,raw(dog))));
                for q in steps{
                    if !safe(b,q,&danger)||!march::direct_to(v,crew,vector(q),None){continue}
                    if self.checked_move(v,crew,q,0.,&danger,Some(&[q]),"raid dodge",Check::Rider(Some(crew)),io)?{return Ok(true)}
                }
                if crew.current_mission==7{io.write(halt_inf(v,crew),"raid wait under cover");}
                return Ok(true)
            }
        }else if dist>2.6{
            let Some(meeting)=self.rendezvous(v,truck,&[crew],true,io)?else{return Ok(false)};
            if dist>4.&&!boarding&&!dogs().any(|e|gap(raw(e),b)<7.)&&
                self.safe_task_move(v,crew,meeting,0.6,&threats(v,crew),None,"raid meet",io)?{return Ok(true)}
        }else if moving&&!self.stamped(id(truck),v.f,"raid wait",40)&&io.write(hold(v,truck,io.hold_marker()),"raid wait"){
            self.task_orders.insert(id(truck),(v.f,"raid wait".into()));
        }
        if (!boarding||!recent)&&!self.stamped(id(crew),v.f,"raid board",120)&&io.write(enter(v,crew,truck),"raid board"){
            self.task_orders.insert(id(crew),(v.f,"raid board".into()));
        }
        Ok(true)
    }

    fn feint(&mut self,v:&View,t:&mut Team,truck:&Object,sites:&[&Object],risk:&[Circle],why:&'static str,io:&mut impl Native)->Result<bool>{
        let pos=raw(truck);
        let Some(&b)=sites.iter().min_by_key(|b|(gap(pos,raw(b)).to_bits(),b.pointer_self))else{return Ok(false)};
        let hard=risks(v,truck,None,true);
        let previous=t.raid.feints.get(&id(truck)).copied();
        if let (Some((f,last,_)),Some(dest))=(previous,truck.destination){
            let q=(dest.x,dest.y);
            if v.f.saturating_sub(f)<75&&truck.current_mission==2&&gap(q,last)<1.5&&gap(pos,q)>1.&&safe(pos,q,&hard){return Ok(true)}
        }
        let nearby=|list:&[Circle]|list.iter().copied().filter(|&(p,r)|gap(pos,p)<r+14.).collect::<Vec<_>>();
        let local=nearby(risk);let guns=nearby(&hard);
        let margin=|q:Pos,c:&[Circle]|if c.is_empty(){14.}else{road::margin(q,c)};
        let radial=bearing(pos,raw(b));
        let chase=margin(pos,&guns)<1.;
        let heading=previous.filter(|&(f,_,_)|v.f.saturating_sub(f)<115).map(|(_,q,p)|bearing(q,p));
        let mut choices=vec![];
        for n in [7,4,2]{
            for i in 0..16{
                let angle=radial+i as f64*PI/8.;
                let q=step(pos,n,angle);
                if !march::allowed(v,cell(q),march::domain(v,truck))||!safe(pos,q,&guns){continue}
                let mut score=margin(q,&guns).min(if chase{7.}else{4.})*3.+margin(q,&local).min(2.)*0.65
                    -(chrono::outside(v,b,q)-7.).abs()*if chase{0.35}else{1.}+n as f64*0.4+(angle-radial).sin();
                if let Some(h)=heading{score+=(angle-h).cos()*if chase{3.}else{1.};}
                if previous.is_some_and(|(f,_,start)|v.f.saturating_sub(f)<110&&gap(q,start)<3.){score-=5.;}
                choices.push((float_sort(score),q));
            }
        }
        choices.sort_unstable_by(|a,b|b.cmp(a));
        let exposure=Exposure::new(v,truck);
        let reason=if why=="theft approach"{"theft approach feint"}else{"allied raid feint"};
        let mut tries=0;
        for (_,q) in choices{
            if !march::direct_to(v,truck,vector(q),None)||!exposure.segment(pos,q)||!exposure.rad_segment(pos,q){continue}
            if self.checked_move(v,truck,q,0.,&hard,Some(&[q]),reason,Check::Drive,io)?{
                t.raid.feints.insert(id(truck),(v.f,q,pos));
                return Ok(true)
            }
            tries+=1;if tries>=3{break}
        }
        Ok(false)
    }
}

impl Reaction{
    pub(super) fn loaded_return(&mut self,v:&View,truck:&Object,crew:&Object,io:&mut impl Native)->Result<()>{
        if truck.current_mission==16||self.unavailable_for_crew(truck){return Ok(())}
        let circles=risks(v,truck,Some(crew),false);
        if self.raid_escape(v,truck,&circles,"raid evade",io)?{return Ok(())}
        let home=v.own.iter().copied().filter(|b|b.object_type==6).min_by_key(|b|chrono::outside(v,b,raw(truck)).to_bits());
        if let Some(b)=home.filter(|b|chrono::outside(v,b,raw(truck))>chrono::rule_base(v)){
            self.checked_move(v,truck,raw(b),4.,&circles,None,"raid return",Check::Rider(Some(crew)),io)?;
        }else if truck.current_mission==2{io.write(hold(v,truck,false),"raid stop at home");}
        Ok(())
    }
}
type Cells<'a>=HashMap<Pos,&'a Object>;
fn drop_cells<'a>(v:&View,truck:&Object,crew:&Object,sites:&[&'a Object],risk:&[Circle],preferred:Option<Key>)->[Cells<'a>;2]{
    let mut sites=sites.to_vec();
    sites.sort_by_key(|b|(Some(id(b))!=preferred,gap(raw(truck),raw(b)).to_bits(),b.pointer_self));
    let taken=v.snap.s.objects.iter().filter(|u|live(u)&&u.pointer_self!=truck.pointer_self&&u.pointer_self!=crew.pointer_self&&
        u.object_type!=6&&!u.airborne).map(point).collect::<HashSet<_>>();
    let drive=march::domain(v,truck);let foot=march::domain(v,crew);
    let mut result=[HashMap::new(),HashMap::new()];
    for b in sites{
        let mut ring=entries(v,crew,b);
        ring.retain(|&p|!taken.contains(&p)&&chrono::outside(v,b,mid(p))<=0.71&&risk.iter().all(|&(c,r)|gap(mid(p),c)>=r));
        for &p in &ring{
            if !march::allowed(v,p,drive){continue}
            let i=v.w.nav.idx[&p] as usize;
            if !march::neighbors(v.w,i,foot,false).iter().any(|&(j,_)|{
                let q=v.w.nav.cells[j];ring.contains(&q)&&safe(mid(p),mid(q),risk)
            }){continue}
            result[usize::from(chrono::outside(v,b,mid(p))>0.5)].entry(p).or_insert(b);
        }
    }
    result
}
impl Reaction{
    pub(super) fn drop_approach(&mut self,v:&View,t:&mut Team,truck:&Object,crew:&Object,sites:&[&Object],current:Option<Key>,why:&'static str,io:&mut impl Native)->Result<Option<Key>>{
        if crate::brain::fire::order_locked(v.snap,truck){return Ok(None)}
        let key=id(truck);let pos=raw(truck);
        if truck.current_mission==16||self.stamped(key,v.f,"unload",30){return Ok(None)}
        let circles=risks(v,truck,Some(crew),false);let hard=risks(v,truck,None,true);
        if hard.iter().any(|&(o,r)|gap(pos,o)<r){
            if !self.feint(v,t,truck,sites,&circles,why,io)?{
                self.raid_escape(v,truck,&circles,if why=="theft approach"{"theft approach escape"}else{"allied raid escape"},io)?;
            }
            return Ok(None)
        }
        let rolling=road::destination(truck).filter(|_|truck.current_mission==2);
        if let Some(dest)=rolling{
            if !safe(pos,dest,&hard){
                if !self.feint(v,t,truck,sites,&circles,why,io)?{io.write(hold(v,truck,false),"raid brake");}
                return Ok(None)
            }
            if self.stamped(key,v.f,why,30){return Ok(None)}
        }
        let preferred=t.raid.approaches.get(&key).copied().or(current);
        let sets=drop_cells(v,truck,crew,sites,&circles,preferred);
        let parked=cell(pos);
        if let Some(&b)=sets[0].get(&parked).or_else(||sets[1].get(&parked)).filter(|b|
            preferred.is_none()||Some(id(b))==preferred||!sets[0].values().any(|o|Some(id(o))==preferred)){
            self.raid_until=Some(v.f+75);
            if rolling.is_some(){return Ok(None)}
            if chrono::outside(v,b,pos)>0.8{
                self.checked_path(v,truck,mid(parked),0.,None,&circles,why,Check::Rider(Some(crew)),io)?;
                return Ok(None)
            }
            return Ok(self.unload_transport(v,truck,io).then_some(id(b)))
        }
        let mut pass=Passage::new(self,v,t,truck,id(crew),current,why);
        if sets.iter().all(|m|m.is_empty()){
            if let Some(&b)=sites.iter().min_by_key(|o|gap(pos,raw(o)).to_bits()).filter(|b|chrono::outside(v,b,pos)>12.&&!screened(pos,raw(b),10.,&hard)){
                if let Some(path)=march::detour(v,truck,raw(b),10.,&pass.blocked,&[],None,12000,f64::INFINITY,|a,b|safe(a,b,&hard)){
                    if let Some(&goal)=path.last(){
                        if self.checked_leg(v,truck,goal,0.,&hard,Some(&path),why,Check::Drive,io,Some(&mut pass))?{
                            pass.commit(t,key,v.f);
                            return Ok(None)
                        }
                    }
                }
            }
        }else{
            for (drive,risk) in [(false,&circles),(true,&hard)]{
                for goals in &sets{
                    let Some(&p)=goals.keys().min_by_key(|&&p|{
                        let extra=if drive||preferred==Some(id(goals[&p])){0.}else{6.};
                        ((gap(pos,mid(p))+extra).to_bits(),p)
                    })else{continue};
                    if screened(pos,mid(p),0.,risk){continue}
                    let ends=goals.keys().copied().collect();
                    let Some(path)=march::detour(v,truck,mid(p),0.,&pass.blocked,&[],Some(&ends),12000,f64::INFINITY,|a,b|safe(a,b,risk))else{continue};
                    let Some(&goal)=path.last()else{continue};
                    let Some(b)=goals.get(&cell(goal))else{return Ok(None)};
                    t.raid.approaches.insert(key,id(b));
                    if path.len()<=9{self.raid_until=Some(v.f+75);}
                    let mode=if drive{Check::Drive}else{Check::Rider(Some(crew))};
                    if self.checked_leg(v,truck,goal,0.,risk,Some(&path),why,mode,io,Some(&mut pass))?{
                        pass.commit(t,key,v.f);
                    }else{
                        self.feint(v,t,truck,sites,&circles,why,io)?;
                    }
                    return Ok(None)
                }
            }
        }
        if !self.feint(v,t,truck,sites,&circles,why,io)?{
            self.raid_escape(v,truck,&circles,if why=="theft approach"{"theft approach evade"}else{"allied raid evade"},io)?;
        }
        Ok(None)
    }
}

impl Reaction{
    pub(super) fn on_foot(&mut self,v:&View,t:&mut Team,u:&Object,b:&Object,io:&mut impl Native)->Result<()>{
        if u.current_mission==8&&u.target_object==b.pointer_self{return Ok(())}
        let k=id(u);
        let dist=chrono::outside(v,b,raw(u));
        let near=dist<=5.;
        if near&&t.raid.exited.insert(k)&&u.current_mission==2&&road::destination(u).is_some_and(|p|chrono::outside(v,b,p)>dist+0.1){
            io.write(halt_inf(v,u),"raid cancel exit");
        }
        let danger=if near{vec![]}else{risks(v,u,None,false)};
        if !near&&self.raid_escape(v,u,&danger,"raid evade",io)?{return Ok(())}
        if matches!(v.w.name(u),"GHOST"|"TANY"){return self.plant(v,t,u,b,&danger,io)}
        if near{
            if t.raid.entered.get(&k).is_some_and(|&(target,f)|id(b)==target&&v.f.saturating_sub(f)<20){return Ok(())}
            if io.write(enter(v,u,b),"raid enter"){
                t.raid.entered.insert(k,(id(b),v.f));
                self.task_orders.insert(k,(v.f,"raid enter".into()));
            }
        }else{
            self.approach_building(v,u,b,&danger,"raid approach",io)?;
        }
        Ok(())
    }
    pub(super) fn theft(&mut self,v:&View,t:&mut Team,io:&mut impl Native)->Result<()>{
        if t.requests.len()!=2||t.raid.selling.is_some(){return Ok(())}
        let owned=|k|task_book::lookup(v,k).filter(|u|u.pointer_house==v.h.self_);
        let truck=t.requests[0].unit.and_then(owned);
        let engineer=t.requests[1].unit.and_then(owned);
        if truck.is_some_and(|car|crate::brain::fire::order_locked(v.snap,car)&&
            (!t.requests[1].returning||engineer.is_some_and(|r|r.transporter==car.pointer_self))){return Ok(())}
        if let Some(b)=t.requests[1].target.and_then(owned).filter(|b|b.object_type==6&&live(b)){
            if io.write(Order{op:5,seat:v.h.array_index,actor:b.pointer_self,x:b.unique_id as i32,..Default::default()},"sell captured"){
                t.raid.selling=Some((1,id(b),v.f));
            }
            return Ok(())
        }
        if t.requests.iter().any(|r|matches!(r.state,State::Waiting|State::Ordered|State::Producing)){return Ok(())}
        let unloaded=t.requests[1].returning;
        let Some(crew)=engineer.filter(|_|truck.is_some()||unloaded)else{
            if truck.is_some(){self.release(&mut t.requests[0]);}
            t.close();return Ok(())
        };
        let candidates=v.enemy.iter().copied().filter(|b|b.object_type==6&&chrono::legal(v,b,"ENGINEER")).collect::<Vec<_>>();
        let has_seat=truck.is_some_and(|u|crew.transporter==u.pointer_self);
        if candidates.is_empty(){
            if let Some(car)=truck.filter(|_|has_seat){self.loaded_return(v,car,crew,io)?;}
            else if unloaded{t.close();}
            return Ok(())
        }
        let chosen=if let Some(&b)=candidates.iter().find(|b|Some(id(b))==t.requests[1].target){b}else{
            let Some(observer)=(if unloaded&&crew.transporter==0{Some(crew)}else{truck})else{return Ok(())};
            let b=*candidates.iter().min_by_key(|b|march::distance(v,observer,raw(b),2.,f64::INFINITY).to_bits()).unwrap();
            t.requests[1].target=Some(id(b));b
        };
        if unloaded&&crew.transporter==0{
            if truck.is_some()&&!t.requests[0].terminal(){self.release(&mut t.requests[0]);}
            if live(crew)&&!self.active.contains(&id(crew)){self.on_foot(v,t,crew,chosen,io)?;}
            return Ok(())
        }
        let Some(car)=truck.filter(|car|!self.unavailable_for_crew(car)&&!self.unavailable_for_crew(crew))else{return Ok(())};
        if has_seat{
            let mut s=v.snap.combat_snapshot(v.snap.s);iron::block_trees(&mut s);
            let nav=View::build(&s,v.h);
            if let Some(target)=self.drop_approach(&nav,t,car,crew,&candidates,t.requests[1].target,"theft approach",io)?{
                t.requests[1].target=Some(target);t.requests[1].returning=true;
            }
            return Ok(())
        }
        if unloaded{return Ok(())}
        let mut s=v.snap.combat_snapshot(v.snap.s);iron::block_trees(&mut s);
        if self.pickup(&View::build(&s,v.h),car,crew,io)?{return Ok(())}
        if self.raid_escape(v,car,&risks(v,car,Some(crew),false),"theft evade pursuit",io)?{
            self.raid_escape(v,crew,&risks(v,crew,None,false),"theft engineer evade",io)?;
        }else if gap(raw(crew),raw(car))>2.{
            self.task_path(v,crew,raw(car),1.,None,&risks(v,crew,None,false),"theft load",io)?;
        }else if !self.stamped(id(crew),v.f,"theft board",120)&&io.write(enter(v,crew,car),"theft board"){
            self.task_orders.insert(id(crew),(v.f,"theft board".into()));
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::directions::{campaign::fixtures::{map,state},tests::replay_setup};
    use serde_json::{Value,json,from_value};
    #[derive(Default)]
    struct Recorder{i:usize,log:Vec<Value>}
    impl Native for Recorder{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
            self.log.push(json!(["Q",q.probes.iter().map(|p|{let g=p.goal.unwrap();[p.unit as i32,g.x,g.y]}).collect::<Vec<_>>()]));
            for p in &mut q.probes{p.valid=true;p.reachable=self.i%11!=10;p.waypoint=p.goal;p.distance_cells=0.;}
            q.version=1;Ok(q)
        }
        fn write(&mut self,q:Order,_:&str)->bool{
            self.log.push(if q.kind==7{json!(["E",q.actor,q.target])}else{
                json!(["W",q.actor,q.kind,[q.x,q.y],q.target,i32::from(q.z==0x484f4c44),i32::from(q.flag==0x5146)])
            });
            !((q.kind==7&&self.i%8==6)||(q.kind==16&&self.i%8==7))
        }
    }
    #[derive(Default)]
    struct RaidProbe{
        escape:bool,refuse:bool,reject:bool,path:Option<Value>,tactics:Vec<Value>,enter:Vec<(u32,u32)>,unload:Vec<Value>
    }
    impl Native for RaidProbe{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
            for p in &mut q.probes{p.valid=true;p.reachable=true;p.waypoint=p.goal;p.distance_cells=0.;}
            q.version=1;Ok(q)
        }
        fn observe(&mut self,row:Value){
            if row["raid_escape"]==true{self.escape=true;}
            if let Some(p)=row.get("planned_raid"){self.path=Some(p.clone());}
        }
        fn write(&mut self,q:Order,_:&str)->bool{
            match q.kind{
                7=>self.enter.push((q.actor,q.target)),
                16=>self.unload.push(json!([q.actor,q.kind])),
                _=>self.tactics.push(json!([q.actor,q.kind,[q.x,q.y],q.target,i32::from(q.z==0x484f4c44),i32::from(q.flag==0x5146)]))
            }
            !self.refuse&&(q.kind!=16||!self.reject)
        }
    }
    #[test]
    fn raid24_original_sequences(){
        let Some((mut w,dir))=replay_setup()else{return};
        map(&mut w,false);
        let file=dir.parent().unwrap().join("resume24/raid24b/data.json");
        let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let mut errors=vec![];let mut results=vec![];
        let mut session=None;let mut refusal_checked=false;
        for (i,row)in rows.iter().enumerate(){
            let mut s=state(&mut w,row);
            for (u,x)in s.objects.iter_mut().zip(row["units"].as_array().unwrap()){
                u.transporter=from_value(x[13].clone()).unwrap();
                u.destination=from_value::<Option<Pos>>(x[15].clone()).unwrap().map(xy);
            }
            let intel=crate::special::Intel::default();
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let [truck,crew,b]=[0,1,2].map(|j|&s.objects[j]);
            let seq=row["seq"].as_u64().unwrap();
            if session.as_ref().is_none_or(|x:&(u64,Reaction,Team)|x.0!=seq){
                let mut t=task_book::example("AlliedTheft",v.w.name(truck),id(truck),id(b));
                t.requests[0].target=None;
                let mut rider=task_book::example("AlliedTheft",v.w.name(crew),id(crew),id(b)).requests.pop().unwrap();
                rider.target=from_value(row["target"].clone()).unwrap();
                rider.returning=row["ret"].as_bool().unwrap();
                t.requests.push(rider);
                let mut r=Reaction::default();
                for (k,f,reason)in from_value::<Vec<(Key,u32,String)>>(row["orders"].clone()).unwrap(){
                    r.task_orders.insert(k,(f,reason));
                }
                if !row["feint"].is_null(){t.raid.feints.insert(id(truck),from_value(row["feint"].clone()).unwrap());}
                session=Some((seq,r,t));
            }
            let (_,r,t)=session.as_mut().unwrap();
            if row["exit"]==true{r.task_exits.insert(id(truck),Default::default());}
            let mut io=RaidProbe{reject:row["reject"]==true,..Default::default()};
            if row["what"]=="pickup"&&r.stamped(id(crew),v.f,"raid board",u32::MAX)&&!r.stamped(id(crew),v.f,"raid board",180){
                let mut failed=Reaction::default();
                failed.task_orders.clone_from(&r.task_orders);
                let mut blocked=RaidProbe{refuse:true,..Default::default()};
                assert!(failed.pickup(&v,truck,crew,&mut blocked).unwrap());
                assert!(!blocked.tactics.is_empty());
                assert_eq!(failed.task_orders,r.task_orders);
                let mut retry=RaidProbe::default();
                assert!(failed.pickup(&v,truck,crew,&mut retry).unwrap());
                assert!(failed.stamped(id(crew),v.f,"raid escort evade",30));
                assert!(failed.stamped(id(truck),v.f,"raid pickup evade",30));
                assert!(!failed.stamped(id(crew),v.f,"raid board",u32::MAX));
                refusal_checked=true;
            }
            let mut ok=Value::Null;
            match row["what"].as_str().unwrap(){
                "pickup"=>ok=json!(r.pickup(&v,truck,crew,&mut io).unwrap()),
                "advance"=>r.raid(&v,t,&mut io).unwrap(),
                "plant"=>r.plant(&v,t,crew,b,&[],&mut io).unwrap(),
                "approach"=>{r.drop_approach(&v,t,truck,crew,&[b],None,"allied raid",&mut io).unwrap();}
                _=>panic!("unexpected test call")
            }
            let mut orders=r.task_orders.iter().map(|(&key,(frame,reason))|(key,frame,reason)).collect::<Vec<_>>();
            orders.sort();
            let path=if row["mock_move"]==true{io.path}else{None};
            let out=json!({"risk":risks(&v,truck,Some(crew),false),"hard":risks(&v,truck,None,true),
                "ok":ok,"path":path,"ret":t.requests[1].returning,"target":t.requests[1].target,
                "unload":io.unload,"enter":io.enter,"tactics":io.tactics,"orders":orders,"approach":t.raid.approaches.get(&id(truck))});
            for (k,x)in out.as_object().unwrap(){
                // One original case replaces _move itself. Its only observables are
                // the planned route and selected building, before any order is sent.
                if row["mock_move"]==true && matches!(k.as_str(),"orders"|"tactics"){continue}
                let matches=if matches!(k.as_str(),"risk"|"hard"){
                    from_value::<Vec<Circle>>(x.clone()).unwrap()==from_value::<Vec<Circle>>(row["out"][k].clone()).unwrap()
                }else{x==&row["out"][k]};
                if !matches{errors.push((i,k.clone()));eprintln!("raid24 {i} {k}: {x} expected {}",row["out"][k]);}
            }
            results.push(out);
        }
        if let Some(file)=std::env::var_os("NX_RAID_RESULTS"){
            std::fs::write(file,serde_json::to_vec(&results).unwrap()).unwrap();
        }
        eprintln!("raid24 checked {} snapshots, differences {errors:?}",results.len());
        assert_eq!(results.len(),24);assert!(refusal_checked);assert!(errors.is_empty());
    }
    #[test]
    fn land24_original_delivery(){
        let Some((mut w,dir))=replay_setup()else{return};
        let file=dir.parent().unwrap().join("resume24/land24a/data.json");
        let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let mut errors=vec![];let mut results=vec![];let mut session=None;
        for (i,row)in rows.iter().enumerate(){
            let seq=row["seq"].as_u64().unwrap();
            let lost=row["what"]=="_theft";
            let fresh=session.as_ref().is_none_or(|x:&(u64,Reaction,Team)|x.0!=seq);
            if fresh{
                map(&mut w,false);
                // The fixture edits nav.blocked, not the precomputed ground
                // connections. Share the same occupied-cell mask with detours.
                w.trees=from_value(row["blocked"].clone()).unwrap();
            }
            let mut s=state(&mut w,row);
            for (u,x)in s.objects.iter_mut().zip(row["units"].as_array().unwrap()){
                u.transporter=from_value(x[13].clone()).unwrap();
                u.destination=from_value::<Option<Pos>>(x[15].clone()).unwrap().map(xy);
            }
            let intel=crate::special::Intel::default();
            if row["no_target"]==true{s.objects[2].in_limbo=true;s.objects[2].on_map=false;}
            let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            iron::block_trees(&mut snap);
            let v=View::build(&snap,&s.houses[0]);
            let crew=&s.objects[usize::from(!lost)];
            let b=&s.objects[1+usize::from(!lost)];
            let truck=(!lost).then(||&s.objects[0]);
            if fresh{
                let job=if lost{"Theft"}else{"AlliedTheft"};
                let mut t=task_book::example(job,if lost{"HTK"}else{"FV"},truck.map_or((0,0),id),id(b));
                if lost{t.requests[0].state=State::Lost;}
                t.requests[0].target=None;
                let mut rider=task_book::example(job,v.w.name(crew),id(crew),id(b)).requests.pop().unwrap();
                rider.target=from_value(row["target"].clone()).unwrap();
                rider.returning=row["ret"]==true;
                t.requests.push(rider);
                session=Some((seq,Reaction::default(),t));
            }
            let (_,r,t)=session.as_mut().unwrap();
            let mut io=RaidProbe::default();
            let mut ok=Value::Null;
            match row["what"].as_str().unwrap(){
                "pickup"=>ok=json!(r.pickup(&v,truck.unwrap(),crew,&mut io).unwrap()),
                "advance"=>r.raid(&v,t,&mut io).unwrap(),
                "on_foot"=>r.on_foot(&v,t,crew,b,&mut io).unwrap(),
                "approach"=>{r.drop_approach(&v,t,truck.unwrap(),crew,&[b],None,"allied raid",&mut io).unwrap();}
                "_theft"=>r.theft(&v,t,&mut io).unwrap(),
                _=>panic!("unexpected test call")
            }
            let out=json!({"ok":ok,"member":t.requests[0].state==State::Active,"ret":t.requests[1].returning,"target":t.requests[1].target,
                "escape":row["escape_mock"]==true&&io.escape,"unload":io.unload,"enter":io.enter,"tactics":io.tactics});
            if out!=row["out"]{eprintln!("landing {i} {out} expected {}",row["out"]);errors.push(i);}
            results.push(out);
        }
        if let Some(file)=std::env::var_os("NX_LAND_RESULTS"){
            std::fs::write(file,serde_json::to_vec(&results).unwrap()).unwrap();
        }
        eprintln!("landing {} snapshots, differences {errors:?}",results.len());
        assert_eq!(results.len(),19);assert!(errors.is_empty());
    }
    #[test]
    fn raid23_dog_route_exit(){
        let Some((mut w,dir))=replay_setup()else{return};
        map(&mut w,false);
        let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("raid23-inputs.json")).unwrap()).unwrap();
        let mut errors=[0;6];let mut events=0;
        for row in &rows{
            let mut s=state(&mut w,row);
            for (u,x)in s.objects.iter_mut().zip(row["units"].as_array().unwrap()){
                u.transporter=from_value(x[13].clone()).unwrap();
                u.destination=from_value::<Option<Pos>>(x[15].clone()).unwrap().map(xy);
            }
            let intel=crate::special::Intel::default();
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let [truck,crew,b,other]=[0,1,2,3].map(|i|&s.objects[i]);
            let pref=from_value(row["preferred"].clone()).unwrap();
            let circles=risks(&v,truck,Some(crew),false);let hard=risks(&v,truck,None,true);
            let sets=drop_cells(&v,truck,crew,&[b,other],&circles,pref);
            let entries=sets.map(|m|{
                let mut x=m.into_iter().map(|((x,y),b)|(x,y,b.pointer_self)).collect::<Vec<_>>();
                x.sort();x
            });
            let check=|errors:&mut [usize;6],m:usize,found:Value,expected:&Value|{
                if &found!=expected{
                    if errors[m]<24{eprintln!("{} {} {} check {} got {found} vs {expected}",row["what"],row["i"],row["mode"],m);}
                    errors[m]+=1;
                }
            };
            check(&mut errors,0,json!(circles),&row["risks"]);
            check(&mut errors,1,json!(hard),&row["hard"]);
            check(&mut errors,2,json!(entries),&row["entries"]);
            let mut task=task_book::example("AlliedTheft","FV",id(truck),id(b));
            let mut r=Reaction::default();
            let mut io=Recorder{i:from_value(row["i"].clone()).unwrap(),..Default::default()};
            let (m,answer)=match row["what"].as_str().unwrap(){
                "pickup"=>(4,json!(r.pickup(&v,truck,crew,&mut io).unwrap())),
                "foot"=>{r.on_foot(&v,&mut task,crew,b,&mut io).unwrap();(5,Value::Null)}
                _=>(3,json!(r.drop_approach(&v,&mut task,truck,crew,&[b,other],pref,"allied raid",&mut io).unwrap().map(|k|k.0)))
            };
            events+=io.log.len();
            check(&mut errors,m,json!([answer,io.log]),&json!([row["ok"],row["calls"]]));
        }
        eprintln!("raid: {} scenarios, {events} events, discrepancies {errors:?}",rows.len());
        assert_eq!(rows.len(),720);assert_eq!(errors,[0;6]);assert_eq!(events,1761);
    }
}

#[cfg(test)]
#[path="corner_tests.rs"]
mod corner_tests;
