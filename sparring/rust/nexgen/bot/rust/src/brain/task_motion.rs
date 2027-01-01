use super::*;
use crate::brain::{task_book::{self,Book,Request,Stage,State},point_order};
use serde_json::json;

#[derive(Clone,Copy)]
#[cfg_attr(test,derive(Default))]
pub(super) struct Egress{building:Key,born:u32,last:u32,pos:Pos}
pub(super) struct Ingress{target:Key,last:u32,pos:Pos}
// Engine route probes can keep approving the same point for a soldier
// wedged at a barracks exit. Only while the next infantry product waits
// do we try another member of that same, validated set of points.
#[derive(Clone,Copy)]
pub(super) struct GarrisonStart{
    owner:Ptr, source:Key, building:Key, product:Key, pos:Pos, since:u32, last:u32,
}
impl GarrisonStart{
    fn observe(&mut self,now:Self){
        if (self.owner,self.source,self.building,self.product)!=(now.owner,now.source,now.building,now.product)||
            self.last>now.last||now.last-self.last>120||gap(self.pos,now.pos)>0.0625{
            *self=now;
        }else{self.last=now.last;}
    }
    fn offset(&self,f:u32,b:Option<Key>)->usize{
        if self.last!=f||b!=Some(self.building){return 0}
        (f.saturating_sub(self.since)/120%3) as usize
    }
}
fn garrison_start(v:&View,u:&Object,b:&Object)->Option<GarrisonStart>{
    if u.object_type!=15||!live(u)||u.pointer_house!=v.h.self_||u.transporter!=0||
        u.immobilized||u.on_bridge||u.deployed||u.deploying||u.undeploying||
        u.speed_percentage!=0.||u.target_object!=0||u.first_radio_link!=0||
        !matches!(u.current_mission,0|2|5)||contact::move_to(u)!=(0,0)||
        crate::brain::fire::order_locked(v.snap,u){return None}
    let (_,next,_)=v.factories.iter().find(|(fac,o,_)|fac.completed&&
        o.object_type==15&&o.pointer_house==v.h.self_&&o.in_limbo&&!o.on_map&&id(o)!=id(u))?;
    let pos=raw(u);
    let base=v.own.iter().copied().find(|a|a.object_type==6&&live(a)&&
        get(&v.w.cfg.rules,v.w.name(a),"Factory")=="InfantryType"&&outside(v,pos,a)<1.5)?;
    Some(GarrisonStart{owner:v.h.self_,source:id(base),building:id(b),product:id(next),pos,since:v.f,last:v.f})
}
fn outside(v:&View,p:Pos,b:&Object)->f64{
    bounds_distance(p,point(b),v.w.size(b.pointer_technotypeclass))
}
pub(super) fn threats(v:&View,u:&Object)->Vec<Circle>{
    v.enemy.iter().filter_map(|&e|{
        let reach=contact::arms(v,e,u,false).iter().map(|a|a.range).fold(0.,f64::max);
        if reach<=0.{return None}
        let reg=v.w.name(e);
        let moving=matches!(e.current_mission,1|2)||e.target_object==u.pointer_self;
        let lead=if moving&&e.object_type!=6{rule(v.w,reg,"Speed",0.)}else{0.};
        Some((v.w.catalog.origin(e,reg),reach+2.+lead))
    }).collect()
}
fn stop(v:&View,u:&Object,io:&mut impl Native,why:&str){
    let p=raw(u);
    io.write(Order::unit(v.h.array_index,u,move_code(u)).pos(p.0,p.1),why);
}
pub(super) fn friendly(v:&View,b:&Object)->bool{
    b.pointer_house==v.h.self_||v.snap.s.houses.iter().any(|h|
        h.self_==b.pointer_house&&!matches!(h.name.as_str(),"Neutral"|"Special")&&!matches!(h.faction.as_str(),"Neutral"|"Special")
        &&(v.h.allies_mask&1u32.checked_shl(h.array_index as u32).unwrap_or(0)!=0||
            h.allies_mask&1u32.checked_shl(v.h.array_index as u32).unwrap_or(0)!=0))
}

impl Reaction{
    pub(super) fn clear_task_exits(&mut self,v:&View,ops:&missions::Operations,io:&mut impl Native)->Result<()>{
        let mut next=HashMap::new();
        // Captive admissions and safe path retries use the same per-unit
        // stamp as manufactured crews. Losing it here reset the 60-frame
        // admission / 30-frame approach intervals at every special tick.
        self.power_entries.retain(|key,_|ops.members.contains(key));
        self.garrison_starts.retain(|key,s|ops.members.contains(key)&&v.f.saturating_sub(s.last)<=120);
        self.task_orders.retain(|key,_|self.active.contains(key) || ops.members.contains(key) || ops.captives.contains_key(key) || ops.mutants.contains(key) || ops.recycler==Some(*key) || self.prisoners.admitted.contains_key(key));
        for &u in v.own.iter().filter(|u|u.object_type!=6&&ops.members.contains(&id(u))){
            let key=id(u);let old=self.task_exits.get(&key);
            let class=if u.object_type==15{"InfantryType"}else{"UnitType"};
            let p=raw(u);
            // Clone exits have Cloning=yes but no Factory tag. A hold on
            // their foundation blocks the next clone as well as this one.
            let clone_exit=self.initiates.contains(&key)&&u.object_type==15&&!self.active.contains(&key);
            let Some(&b)=v.own.iter().find(|b|b.object_type==6&&
                (get(&v.w.cfg.rules,v.w.name(b),"Factory")==class||
                 clone_exit&&yes(get(&v.w.cfg.rules,v.w.name(b),"Cloning")))&&{
                let m=outside(v,p,b);
                m==0.||m<1.&&old.is_some_and(|e|e.building==id(b))
            })else{continue};
            let exit=next.entry(key).or_insert_with(||old.filter(|e|e.building==id(b)).copied()
                    .unwrap_or(Egress{building:id(b),born:v.f,last:v.f,pos:p}));
            if gap(exit.pos,p)>0.0625{exit.last=v.f;exit.pos=p;}
            if u.current_mission==5&&v.f-exit.born<if u.object_type==15{30}else{120}{continue}
            let dest=contact::move_to(u);
            if matches!(u.current_mission,2|5|16)&&dest!=(0,0)&&outside(v,dest,b)>=1.&&v.f-exit.last<120{continue}
            let circles=threats(v,u);
            let k=march::domain(v,u);
            let mut goals=point_order::ordered(clearance::circular(p,&[3.,5.,2.],16).into_iter()
                .filter(|&q|march::allowed(v,cell(q),k)&&outside(v,q,b)>=1.&&safe(p,q,&circles)));
            goals.sort_by_cached_key(|&q|(v.own.iter().filter(|a|a.object_type!=6&&a.pointer_self!=key.0&&gap(raw(a),q)<0.75).count(),gap(p,q).to_bits()));
            if goals.is_empty(){continue}
            let stalled=v.f.saturating_sub(exit.last)>=120;
            if stalled{
                if let Some(door)=clearance::loading_lane(v,u,b){
                    if let Some(i)=goals.iter().position(|&q|q==door){goals[..=i].rotate_right(1);}
                }
            }
            let leg=clearance::Leg::new(v,u,move_code(u),goals.into_iter().take(6),24.);
            let q=ManeuverQuery{probes:leg.probes,..Default::default()};
            let r=io.query(q.clone())?;dispatch::validate(&q,&r)?;
            for (probe,reply) in q.probes.iter().zip(&r.probes){
                if !reply.valid||!reply.reachable{continue}
                let Some(to)=reply.waypoint else{continue};
                if safe(p,(to.x,to.y),&circles){
                    let order=self.rally_order(leg.order.pos(to.x,to.y));
                    io.write(dispatch::factory_order(v,u,stalled.then_some(id(b)),probe,reply,order),"special factory exit");
                    break
                }
            }
        }
        self.task_exits=next;Ok(())
    }
    pub(super) fn stamped(&self,key:Key,frame:u32,why:&str,delay:u32)->bool{
        self.task_orders.get(&key).is_some_and(|(f,reason)|frame.saturating_sub(*f)<delay&&reason==why)
    }
    pub(super) fn release(&mut self,r:&mut Request){
        r.state=State::Done;
        if let Some(k)=r.unit{
            self.task_orders.remove(&k);
            self.garrison_starts.remove(&k);
            self.power_entries.remove(&k);
        }
    }
    pub(super) fn approach_building(&mut self,v:&View,u:&Object,b:&Object,circles:&[Circle],why:&str,io:&mut impl Native)->Result<bool>{
        self.task_path(v,u,raw(b),2.,Some(b),circles,why,io)
    }
    pub(super) fn task_path(&mut self,v:&View,u:&Object,goal:Pos,radius:f64,b:Option<&Object>,circles:&[Circle],why:&str,io:&mut impl Native)->Result<bool>{
        self.checked_path(v,u,goal,radius,b,circles,why,raid::Check::Normal,io)
    }
    pub(super) fn checked_path(&mut self,v:&View,u:&Object,goal:Pos,radius:f64,b:Option<&Object>,circles:&[Circle],why:&str,check:raid::Check,io:&mut impl Native)->Result<bool>{
        let key=id(u);
        if self.task_exits.contains_key(&key)||crate::brain::fire::order_locked(v.snap,u){return Ok(false)}
        let start=raw(u);let dest=contact::move_to(u);
        if dest!=(0,0){
            if safe(start,dest,circles){
                if u.current_mission==2&&self.stamped(key,v.f,why,30){return Ok(true)}
            }else{
                let cancel=Order::unit(v.h.array_index,u,move_code(u)).pos(start.0,start.1);
                io.write(self.rally_order(cancel),"cancel unsafe task move");
            }
        }
        if gap(start,goal)<=radius{return Ok(true)}
        let goals=b.map(|target|entries(v,u,target));
        let probes=candidates(v,u,vector(goal),radius,circles,goals.as_ref());
        if probes.is_empty(){return Ok(false)}
        let q=ManeuverQuery{probes,..Default::default()};
        let r=io.query(q.clone())?;dispatch::validate(&q,&r)?;
        let mut current=start;
        let revised;
        let mut obstacles=circles;
        let mut refreshed=false;
        if !circles.is_empty()&&r.probes.iter().any(|a|a.valid&&a.reachable){
            if let Some(s)=io.refreshed(r.frame)?.filter(|s|s.current_frame>v.f){
                if s.economy_session_id!=v.snap.s.economy_session_id{return Ok(false)}
                let Some(h)=s.houses.iter().find(|h|h.self_==v.h.self_&&!h.defeated)else{return Ok(false)};
                let snapshot=v.snap.combat_snapshot(&s);
                let fresh=View::build(&snapshot,h);
                let Some(now)=task_book::lookup(&fresh,key).filter(|o|o.pointer_house==h.self_&&live(o))else{return Ok(false)};
                if crate::brain::fire::order_locked(fresh.snap,now){return Ok(false)}
                refreshed=true;current=raw(now);revised=match check{
                    raid::Check::Rider(crew)=>raid::risks(&fresh,now,crew,false),
                    raid::Check::Drive=>raid::risks(&fresh,now,None,true),
                    raid::Check::Normal=>threats(&fresh,now)
                };obstacles=&revised;
            }
        }
        // Compare the native path length with the pose that requested it.
        // Only a candidate which passed that check advances the reference
        // pose and threat set for the remaining (shorter) prefixes.
        let mut origin=start;
        let mut guarded=!circles.is_empty()||matches!(check,raid::Check::Drive);
        let skip=self.garrison_starts.get(&key).map_or(0,|s|s.offset(v.f,b.map(id)));
        let mut deferred=Vec::new();
        let mut issue=|p:Pos|{
            if !io.write(self.rally_order(Order::unit(v.h.array_index,u,move_code(u)).pos(p.0,p.1)),why){return false}
            self.task_orders.insert(key,(v.f,why.into()));true
        };
        for a in r.probes{
            if !a.valid||!a.reachable{continue}
            let Some(to)=a.waypoint else{continue};
            let p=(to.x,to.y);
            if guarded&&a.distance_cells>gap(origin,p)+0.75{continue}
            if refreshed{
                origin=current;
                guarded=!obstacles.is_empty()||matches!(check,raid::Check::Drive);
            }
            if !safe(current,p,obstacles){continue}
            if deferred.len()<skip{deferred.push(p);continue}
            if issue(p){return Ok(true)}
        }
        // A rejected write or the absence of a second safe point must not
        // discard the original choices.
        Ok(deferred.into_iter().any(issue))
    }
}

impl Reaction{
    fn return_capture(&mut self,v:&View,u:&Object,r:&mut Request,io:&mut impl Native)->Result<()>{
        let key=id(u);
        if self.task_exits.contains_key(&key)||self.active.contains(&key){return Ok(())}
        let mut any=false;
        let home=v.own.iter().copied().filter(|b|b.object_type==6&&Some(id(b))!=r.target&&live(b)).filter_map(|base|{
            any=true;
            let dist=march::distance(v,u,raw(base),3.,f64::INFINITY);
            let low=!matches!(v.w.name(base),"GACNST"|"NACNST"|"YACNST"|"GAPILE"|"NAHAND"|"YABRCK");
            dist.is_finite().then_some(((low,dist.to_bits(),base.pointer_self),base))
        }).min_by_key(|t|t.0).map(|t|t.1);
        if let Some(home)=home{
            if outside(v,raw(u),home)>3.{
                let danger=threats(v,u);
                if self.approach_building(v,u,home,&danger,"capture return",io)?{return Ok(())}
                if self.escape(v,u,&danger,"capture evade"){self.flush(v,io)?;}
                else{stop(v,u,io,"capture return blocked");}
                return Ok(())
            }
        }else if any{
            stop(v,u,io,"capture no home path");return Ok(())
        }
        stop(v,u,io,"capture return arrived");self.release(r);Ok(())
    }
    // Retain the original assignment. A one-cell exit is not an approach,
    // a completed entry, or a reason to train a replacement.
    fn exit_for_entry(&mut self,v:&View,u:&Object,b:&Object,base:Key,io:&mut impl Native)->Result<()>{
        use crate::brain::fire::Exposure;
        let p=raw(u);let here=point(u);let key=id(u);let dest=contact::move_to(u);
        if crate::brain::fire::order_locked(v.snap,u)||u.current_mission==8||
            (u.current_mission==2&&dest!=(0,0)&&march::open(v,cell(dest))&&
             self.stamped(key,v.f,"task foundation exit",30)){return Ok(())}
        let risk=threats(v,u);let cover=Exposure::new(v,u);
        let mut points=Vec::new();
        for x in here.0-1..=here.0+1{for y in here.1-1..=here.1+1{
            let q=mid((x,y));
            if !march::task_edge(v,u,q)||!safe(p,q,&risk)||!cover.segment(p,q)||!cover.rad_segment(p,q){continue}
            let taken=v.snap.s.objects.iter().filter(|t|live(t)&&point(t)==(x,y)&&!t.airborne).count();
            let distance=outside(v,q,b);
            points.push((distance>3.,taken,distance.to_bits(),gap(p,q).to_bits(),q));
        }}
        if points.is_empty(){return Ok(())}
        points.sort_unstable();
        let leg=clearance::Leg::new(v,u,move_code(u),points.into_iter().map(|t|t.4),24.);
        let q=ManeuverQuery{probes:leg.probes,..Default::default()};
        let reply=io.query(q.clone())?;dispatch::validate(&q,&reply)?;
        if !reply.probes.iter().any(|a|a.valid&&a.reachable){return Ok(())}
        let state=io.refreshed(reply.frame)?.filter(|s|s.current_frame>v.f);
        let snap;let latest;let mut now=u;let mut scene=v;
        if let Some(s)=&state{
            if s.economy_session_id!=v.snap.s.economy_session_id{return Ok(())}
            let Some(h)=s.houses.iter().find(|h|h.self_==v.h.self_&&h.array_index==v.h.array_index&&!h.defeated)else{return Ok(())};
            snap=v.snap.combat_snapshot(s);latest=View::build(&snap,h);scene=&latest;
            let Some(current)=task_book::lookup(scene,key)else{return Ok(())};
            if current.current_mission==8||point(current)!=here||march::task_foundation(scene,current)!=Some(base)||
                (current.current_mission==2&&contact::move_to(current)!=(0,0)&&
                    (u.current_mission!=2||contact::move_to(current)!=dest))||
                crate::brain::fire::order_locked(scene.snap,current)||
                !task_book::lookup(scene,id(b)).is_some_and(|t|live(t)&&t.pointer_house==b.pointer_house){return Ok(())}
            now=current;
        }
        let risk=if state.is_some(){threats(scene,now)}else{risk};
        let cover=Exposure::new(scene,now);
        for (planned,a) in q.probes.iter().zip(reply.probes){
            if !a.valid||!a.reachable{continue}
            let (Some(goal),Some(step))=(planned.goal,a.waypoint)else{continue};
            let dest=(step.x,step.y);
            if cell(dest)!=cell((goal.x,goal.y))||!a.distance_cells.is_finite()||a.distance_cells<0.||
                a.distance_cells>gap(p,dest)+0.75||
                !march::task_edge(scene,now,dest)||!safe(raw(now),dest,&risk)||
                !cover.segment(raw(now),dest)||!cover.rad_segment(raw(now),dest){continue}
            if io.write(self.rally_order(leg.order.pos(step.x,step.y)),"task foundation exit"){
                self.task_orders.insert(key,(scene.f,"task foundation exit".into()));
                break
            }
        }
        Ok(())
    }
    // Mission::Enter can route away from the reactor before coming around a
    // factory. A fresh approach during that leg would cancel the engine route.
    fn entering_power(&mut self,v:&View,u:&Object,b:&Object,why:&str)->bool{
        let key=id(u);
        let Some(entry)=self.power_entries.get_mut(&key)else{return false};
        if u.current_mission!=7||entry.target!=id(b)||
            !self.task_orders.get(&key).is_some_and(|(_,name)|name==why)||
            u.first_radio_link!=0&&u.first_radio_link!=b.pointer_self{
            self.power_entries.remove(&key);
            return false
        }
        let p=raw(u);
        if gap(entry.pos,p)>0.0625{entry.last=v.f;entry.pos=p;}
        v.f.saturating_sub(entry.last)<120
    }
    fn capture(&mut self,v:&View,task:&mut task_book::Task,io:&mut impl Native)->Result<()>{
        let engineer=task.action()=="Capture";
        let power=task.action()=="Power";let garrison=task.action()=="Garrison";
        let why=format!("enter {}",task.name);
        for r in task.requests.iter_mut().filter(|r|r.state==State::Active){
            let Some(u)=r.unit.and_then(|key|task_book::lookup(v,key)).filter(|u|u.pointer_house==v.h.self_)else{continue};
            let key=id(u);let b=r.target.and_then(|k|task_book::lookup(v,k));
            if power{
                // A reactor can be captured without changing address or UID.
                if u.transporter!=0||!live(u)||!b.is_some_and(|b|live(b)&&b.object_type==6&&b.pointer_house==v.h.self_){
                    self.release(r);continue
                }
            }
            if engineer{
                r.returning|=b.is_some_and(|b|friendly(v,b));
                if r.returning{self.return_capture(v,u,r,io)?;continue}
            }
            let Some(b)=b.filter(|b|power||b.pointer_house!=v.h.self_)else{self.release(r);continue};
            if garrison{
                let Some(open)=task_book::can_enter(v,b)else{continue};
                if !open{
                    stop(v,u,io,"garrison closed");self.release(r);continue
                }
            }
            if self.task_exits.contains_key(&key)||self.active.contains(&key){
                if power{self.power_entries.remove(&key);}
                continue
            }
            if power&&self.entering_power(v,u,b,&why){continue}
            if outside(v,raw(u),b)<=3.{
                if !self.stamped(key,v.f,&why,120)&&io.write(enter(v,u,b),&why){
                    if power{self.power_entries.insert(key,Ingress{target:id(b),last:v.f,pos:raw(u)});}
                    self.task_orders.insert(key,(v.f,why.clone()));
                }
            }else if let Some(base)=march::task_foundation(v,u){
                self.exit_for_entry(v,u,b,base,io)?;
            }else{
                if let Some(now)=garrison.then(||garrison_start(v,u,b)).flatten(){
                    self.garrison_starts.entry(key).and_modify(|old|old.observe(now)).or_insert(now);
                }else{self.garrison_starts.remove(&key);}
                self.approach_building(v,u,b,&threats(v,u),&task.name,io)?;
            }
        }
        if task.requests.iter().all(Request::terminal){task.stage=Stage::Done;}
        Ok(())
    }
    pub(super) fn rally_order(&self,mut q:Order)->Order{
        if q.kind==0x79 && self.initiates.contains(&(q.actor,q.heap)){q.flag=0x5146}
        q
    }
    fn gather_initiates(&mut self,v:&View,task:&task_book::Task,io:&mut impl Native)->Result<()>{
        let slaves=v.own.iter().copied().filter(|o|v.w.name(o)=="SLAV").collect::<Vec<_>>();
        let warhead=get(&v.w.cfg.rules,"General","MutateExplosionWarhead");
        let radius=rule(v.w,if warhead.is_empty(){"MutateExplosion"}else{warhead},"CellSpread",5.);
        let aim=slaves.iter().copied().max_by_key(|u|{
            (slaves.iter().filter(|o|gap(raw(o),raw(u))<=radius).count(),std::cmp::Reverse(u.pointer_self))
        });
        for &u in &v.own{
            let key=id(u);
            if !self.initiates.contains(&key) || !task.requests.iter().any(|r|r.unit==Some(key)&&!r.terminal())
                || self.active.contains(&key) || self.task_exits.contains_key(&key){continue}
            let risks=threats(v,u);
            if risks.iter().any(|&(p,r)|gap(raw(u),p)<=r){
                self.escape(v,u,&risks,"mutator rally escape");
                self.flush(v,io)?;
                continue
            }
            if let Some(slave)=aim.filter(|s|gap(raw(s),raw(u))>1.5){
                if self.task_path(v,u,raw(slave),1.,None,&risks,"mutator rally",io)?{continue}
            }
            if (u.current_mission==1 || !self.stamped(key,v.f,"mutator hold",90))
                && io.write(raid::halt_inf(v,u),"mutator hold"){
                self.task_orders.insert(key,(v.f,"mutator hold".into()));
            }
        }
        Ok(())
    }
    pub(super) fn execute_tasks(&mut self,v:&View,book:&mut Book,io:&mut impl Native,testing:bool)->Result<()>{
        self.ordinary_chrono(v,book,io,testing)?;
        let mut released=vec![];
        for task in book.tasks.values_mut().filter(|t|matches!(t.stage,Stage::Active|Stage::Assault)){
            if task.action()=="PrepareBrutes"{self.gather_initiates(v,task,io)?;}
            if task.action()=="ChaosRaid"{
                for r in &task.requests{
                    if matches!(r.state,State::Active|State::Lost){
                        if let Some(k)=r.unit{self.task_orders.remove(&k);}
                        task.stage=Stage::Done;
                    }
                }
            }
            if task.action()=="AntiRush"{
                let targets=task.rush_targets().iter().filter_map(|&key|task_book::lookup(v,key))
                    .filter(|o|live(o)&&o.parasite_eating_me==0&&!o.airborne).collect::<Vec<_>>();
                let drones=task.requests.iter().filter(|r|r.state==State::Active)
                    .filter_map(|r|task_book::lookup(v,r.unit?))
                    .filter(|u|live(u)&&u.pointer_house==v.h.self_&&!crate::brain::fire::order_locked(v.snap,u))
                    .collect::<Vec<_>>();
                if !targets.is_empty(){
                    super::iron::attack(v,&drones,&[targets],io,"anti-rush drone");
                }
            }
            if task.action()=="Iron"{self.iron(v,task,io,testing)?;}
            if matches!(task.action(),"ChronoTeam"|"AlliedTheft"){self.raid(v,task,io)?;}
            if task.action()=="Theft"{self.theft(v,task,io)?;}
            if task.action()=="IslandCapture"{self.island(v,task,io,testing)?;}
            if task.action()=="Loadout"{self.assemble_crew(v,task,io,testing)?;}
            if task.action()=="RadiationTruck"{self.advance_trucks(v,task,io,&mut released)?;}
            if matches!(task.action(),"Garrison"|"Capture"|"Power"){self.capture(v,task,io)?;}
        }
        for key in released{
            let still_assigned=book.tasks.values().any(|t|matches!(t.stage,Stage::Active|Stage::Assault)&&
                t.requests.iter().any(|r|r.unit==Some(key)&&!r.terminal()));
            if !still_assigned{self.task_orders.remove(&key);}
        }
        if testing&&!book.tasks.is_empty(){
            let rows=book.tasks.values().map(|t|(&t.name,format!("{:?}",t.stage),t.due,t.attempt,
                t.requests.iter().map(|r|(&r.reg,r.unit,r.target,format!("{:?}",r.state),r.returning)).collect::<Vec<_>>())).collect::<Vec<_>>();
            io.observe(json!({"tasks":rows,"opening_mode":book.opening,"egress":self.task_exits.keys().collect::<Vec<_>>()}));
        }
        Ok(())
    }
}

#[cfg(test)]
mod initiate_tests{
    #[test]
    fn garrison_exit_retry_requires_same_product_target_and_stall(){
        let make=|f|GarrisonStart{owner:1,source:(2,3),building:(4,5),product:(6,7),pos:(14588,10056),since:f,last:f};
        let mut s=make(10);
        for (f,i) in [(129,0),(130,1),(250,2),(370,0)]{
            s.observe(make(f));assert_eq!(s.offset(f,Some((4,5))),i);
            assert_eq!(s.offset(f,Some((4,6))),0);assert_eq!(s.offset(f+1,Some((4,5))),0);
        }
        for change in 0..7{
            let mut old=make(10);let mut current=make(130);
            match change{
                0=>current.owner+=1,1=>current.source.1+=1,2=>current.building.1+=1,3=>current.product.1+=1,
                4=>current.pos.0+=17,5=>current=make(131),_=>current=make(9),
            }
            old.observe(current);assert_eq!(old.since,current.last);
            assert_eq!(old.offset(current.last,Some(current.building)),0);
        }
    }
    use super::*;
    use crate::brain::directions::{fixtures::{map,state},tests::replay_setup};
    #[derive(Default)]
    struct Trace{blocked:bool,orders:Vec<(u32,u32,i32,u32,&'static str)>,probes:usize}
    impl Native for Trace{
        fn write(&mut self,o:Order,why:&str)->bool{
            if why=="iron stage"{
                assert_eq!((o.op,o.actor,o.heap,o.kind,o.x,o.y),(9,0,0,0,0,0));
                return true
            }
            let reason=match why{
                "mutator hold"=>"hold","mutator rally"=>"rally","mutator rally escape"=>"evade",
                "cancel unsafe task move"=>"stop",_=>"other"};
            self.orders.push((o.actor,o.heap,o.kind,o.flag,reason));true
        }
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
            q.version=1;
            self.probes+=q.probes.len();
            for p in &mut q.probes{p.waypoint=p.goal;p.valid=true;p.reachable=!self.blocked;}
            Ok(q)
        }
    }
    #[test]
    fn init24_cancel_unsafe_rally_retains_fire_discipline(){
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        let mut s=state(&mut w,&json!({"frame":450,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
            [101,201,1,"INIT",1,2688,2688,100,200,2,0,false,false]
        ]}));
        let risk=(5248,2688);
        s.objects[0].destination=Some(xy(risk));
        let info=crate::special::Intel::default();
        let snap=Snap::new(&info,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        for (heap,flag) in [(201,0x5146),(202,0)]{
            let mut b=Brain::new(1,1);
            b.reaction.initiates.insert((101,heap));
            let mut trace=Trace::default();
            assert!(b.reaction.task_path(&v,&s.objects[0],(2688,2688),1.,None,&[(risk,2.)],"mutator rally",&mut trace).unwrap());
            assert_eq!(trace.orders,[(101,201,0x79,flag,"stop")]);
        }
    }
    #[test]
    fn init24_clone_exit_only_for_prepared_infantry(){
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        let mut s=state(&mut w,&json!({"frame":450,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
            [101,201,1,"INIT",1,2944,2944,100,200,5,0,false,false],
            [102,202,1,"INIT",1,2944,2944,100,200,5,0,false,false],
            [103,203,1,"NACLON",1,2688,2688,1000,2500,5,0,false,false]
        ]}));
        s.houses[0].faction="YuriCountry".into();
        let mut b=Brain::new(1,1);
        b.operations.members.extend([(101,201),(102,202)]);
        b.reaction.initiates.insert((101,201));
        let info=crate::special::Intel::default();
        for (offset,count) in [(0,0),(29,0),(30,1)]{
            s.current_frame=450+offset;
            let snap=Snap::new(&info,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let mut trace=Trace::default();
            b.reaction.clear_task_exits(&v,&b.operations,&mut trace).unwrap();
            assert_eq!(b.reaction.task_exits.len(),1);
            assert_eq!(trace.orders.len(),count);
            if count>0{assert_eq!(trace.orders[0],(101,201,0x79,0x5146,"other"));}
        }
    }
    #[test]
    fn entry24_reactor_ownership_and_admission(){
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        let s=state(&mut w,&json!({"frame":510,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
            [106,206,1,"INIT",1,6016,5248,100,800,5,0,false,false],
            [107,207,1,"YAPOWR",1,6272,5248,500,500,5,0,false,false]
        ]}));
        let info=crate::special::Intel::default();
        for condition in 0..9{
            let mut state=s.clone();
            let b=&mut state.objects[1];b.object_type=6;
            match condition{
                1=>b.pointer_house=2,2=>b.health=0,3=>b.on_map=false,4=>b.unique_id+=1,5=>b.in_limbo=true,
                6=>state.objects[0].transporter=107,7=>state.objects[0].transporter=108,
                8=>state.objects[0].in_limbo=true,_=>()
            }
            let snap=Snap::new(&info,&w,&state,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&state.houses[0]);
            let mut op=Reaction::default();let mut io=Trace::default();
            let mut task=task_book::example("Power","INIT",(106,206),(107,207));
            op.capture(&v,&mut task,&mut io).unwrap();
            assert_eq!(io.probes,0);
            if condition==0{
                assert_eq!(io.orders,vec![(106,206,7,207,"other")]);assert_eq!(task.stage,Stage::Active);
                op.capture(&v,&mut task,&mut io).unwrap();assert_eq!(io.orders.len(),1);
            }else{
                assert_eq!(task.stage,Stage::Done,"case {condition}");assert!(io.orders.is_empty());
            }
        }
    }
    #[test]
    fn raid24_lost_identity_releases_and_allows_fresh_attempt(){
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        let mut s=state(&mut w,&json!({"frame":450,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
            [106,206,1,"CAOS",1,6016,5248,100,800,5,0,false,false],
            [107,207,2,"ENGINEER",1,3200,2688,50,500,5,0,false,false]
        ]}));
        s.houses[0].faction="YuriCountry".into();
        let info=crate::special::Intel::default();
        for mode in 0..4{
            let mut state=s.clone();
            let mut b=Brain::new(1,1);
            let snap=Snap::new(&info,&w,&state,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&state.houses[0]);
            b.tasks.refresh(&v,&mut b.operations);
            let mut raid=task_book::example("ChaosRaid","CAOS",(106,206),(0,0));
            for (key,value) in [("Unit","CAOS"),("Uses","/"),("Probability","1")]{
                raid.row.insert(key.into(),value.into());
            }
            raid.due=Some(400);
            raid.requests[0].state=State::Producing;
            b.tasks.tasks.clear();
            b.tasks.tasks.insert("raid".into(),raid);
            b.tasks.publish(&mut b.operations);
            assert!(b.operations.members.contains(&(106,206)));
            state.current_frame+=1;
            match mode{
                0=>state.objects[0].unique_id+=1,
                1=>state.objects[0].pointer_house=2,
                2=>{state.objects.remove(0);},
                _=>{}
            }
            let snap=Snap::new(&info,&w,&state,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&state.houses[0]);
            b.tasks.refresh(&v,&mut b.operations);
            assert_eq!(b.tasks.tasks["raid"].requests[0].state,if mode==3{State::Active}else{State::Lost});
            assert_eq!(b.operations.members.contains(&(106,206)),mode==3);
            b.reaction.execute_tasks(&v,&mut b.tasks,&mut Trace::default(),true).unwrap();
            b.tasks.publish(&mut b.operations);
            assert!(b.operations.members.is_empty());
            let t=b.tasks.tasks.get_mut("raid").unwrap();
            assert_eq!(t.stage,Stage::Done);
            task_book::try_raid_again(t,&v,true);
            assert!(t.requests.is_empty());
            assert_eq!(t.attempt,2);
            task_book::try_raid_again(t,&v,false);
            assert_eq!(t.stage,Stage::Active);
            assert_eq!(t.requests.len(),1);
            assert_eq!(t.requests[0].state,State::Waiting);
            assert_eq!(t.requests[0].unit,None);
        }
    }
    #[test]
    fn init24_paid_initiate_egress_rally_threat_and_handoff(){
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        let mut s=state(&mut w,&json!({"frame":450,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
            [101,201,1,"INIT",1,2688,2688,100,200,5,0,false,false],
            [102,202,1,"INIT",1,2688,2944,100,200,5,0,false,false],
            [103,203,1,"SLAV",1,5248,2688,100,0,5,0,false,false],
            [104,204,1,"SLAV",1,5504,2688,100,0,5,0,false,false],
            [105,205,1,"SLAV",1,2688,2944,100,0,5,0,false,false],
            [106,206,1,"CAOS",1,6016,5248,100,800,5,0,false,false],
            [107,207,2,"HTNK",1,3200,2688,400,900,5,0,false,false]
        ]}));
        s.houses[0].faction="YuriCountry".into();
        s.objects[6].on_map=false;
        let mut b=Brain::new(1,1);
        b.tasks.tasks.insert("prep".into(),task_book::example("PrepareBrutes","INIT",(101,201),(0,0)));
        b.tasks.tasks.insert("raid".into(),task_book::example("ChaosRaid","CAOS",(106,206),(0,0)));
        b.tasks.publish(&mut b.operations);
        let info=crate::special::Intel::default();
        let run=|b:&mut Brain,s:&GameState,blocked:bool|{
            let snap=Snap::new(&info,&w,s,&[],[!0;4],0,vec![]);
            b.reaction.last=Some(s.current_frame);
            let mut trace=Trace{blocked,..Default::default()};
            b.react(&snap,&mut trace,true).unwrap();
            trace
        };
        let mut t=run(&mut b,&s,false);
        assert!(t.probes>0);
        assert_eq!(t.orders,[(101,201,0x79,0x5146,"rally")]);
        assert_eq!(b.tasks.tasks["raid"].stage,Stage::Done);
        assert!(!b.operations.members.contains(&(106,206)));
        assert!(b.operations.members.contains(&(101,201)));
        s.current_frame+=31;
        t=run(&mut b,&s,true);
        assert!(t.probes>0);
        assert_eq!(t.orders,[(101,201,0x7a,0x5146,"hold")]);
        s.objects[2].on_map=false;s.objects[3].on_map=false;
        s.current_frame+=89;
        assert!(run(&mut b,&s,false).orders.is_empty());
        s.current_frame+=1;
        assert_eq!(run(&mut b,&s,false).orders,[(101,201,0x7a,0x5146,"hold")]);
        s.current_frame+=1;s.objects[0].current_mission=1;
        assert_eq!(run(&mut b,&s,false).orders,[(101,201,0x7a,0x5146,"hold")]);
        b.reaction.active.insert((101,201));s.current_frame+=15;
        assert!(run(&mut b,&s,false).orders.is_empty());
        b.reaction.active.clear();
        s.objects[6].on_map=true;s.current_frame+=15;
        t=run(&mut b,&s,false);
        assert_eq!(t.orders,[(101,201,0x79,0x5146,"evade")]);
        s.objects[0].unique_id+=1;b.reaction.active.clear();
        s.current_frame+=15;assert!(run(&mut b,&s,false).orders.is_empty());
    }
}
