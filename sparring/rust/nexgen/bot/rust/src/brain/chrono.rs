//! Paired IFVs. Departure and arrival use separate, identity-checked observations.
use super::*;
use crate::brain::{task_book::{self,Task as Team,State,Stage,Request},ground::mid};
use task_motion::{friendly,threats};

pub(super) fn ready(v:&View)->Option<(u32,f64)>{
    v.snap.intel.supers.iter().find(|q|q.kind==9&&q.ready&&q.seat==v.h.array_index).map(|q|(q.index,q.radius))
}
pub(super) fn disk(radius:f64)->Vec<Pos>{
    let n=((radius+0.1).floor()as i32).max(0);
    (-n..=n).flat_map(|x|(-n..=n).filter_map(move |y|
        (x.abs().max(y.abs())+x.abs().min(y.abs())/2<=n).then_some((x,y)))).collect()
}
pub(super) fn send(v:&View,index:u32,src:Pos,dest:Pos,io:&mut impl Native)->bool{
    let (x,y)=cell(dest);
    if !(0..32768).contains(&x)||!(0..32768).contains(&y){return false}
    io.write(Order{op:9,kind:2,heap:index,seat:v.h.array_index,x:src.0,y:src.1,z:x|(y<<16),..Default::default()},"chronosphere")
}
pub(super) fn legal(v:&View,b:&Object,reg:&str)->bool{
    let intel=v.snap.intel;
    let k=id(b);
    let current=intel.frame.abs_diff(v.f)<=150;
    let (name,live,default)=match reg{
        "ENGINEER"|"SENGINEER"|"YENGINEER"=>("Capturable",intel.buildings.get(&k.0).filter(|r|r.0==k.1).map(|r|r.2),true),
        "TANY"|"GHOST"=>("CanC4",intel.infiltration.get(&k).map(|r|r.0),true),
        "SPY"=>("Spyable",intel.infiltration.get(&k).map(|r|r.1),false),
        _=>return false
    };
    if let Some(ok)=live.filter(|_|current){return ok}
    let flag=get(&v.w.cfg.rules,v.w.name(b),name);
    if flag.is_empty(){default}else{yes(flag)}
}
pub(super) fn outside(v:&View,b:&Object,p:Pos)->f64{
    bounds_distance(p,point(b),v.w.size(b.pointer_technotypeclass))
}
fn protected(v:&View,b:&Object,truck:&Object)->bool{
    v.enemy.iter().any(|&u|{
        if u.pointer_self==b.pointer_self{return false}
        let reach=contact::arms(v,u,truck,false).iter().map(|a|a.range).fold(0.,f64::max);
        if reach<=0.{return false}
        let d=outside(v,b,raw(u));
        d<=reach+2.||u.object_type!=6&&d<=6.
    })
}
fn garrisons(v:&View)->HashMap<u32,usize>{
    let mut numbers=HashMap::new();
    let radius=rule_base(v);
    for h in v.snap.s.houses.iter().filter(|h|v.enemy.iter().any(|u|u.pointer_house==h.self_)){
        let owners=v.snap.allies.cohort(v.snap.s,h);
        let bases=v.snap.s.objects.iter().filter(|b|b.object_type==6&&live(b)&&owners.contains(&b.pointer_house)).collect::<Vec<_>>();
        let count=v.snap.troops.list.iter().filter(|g|g.owner==h.self_&&g.members.iter().filter_map(|p|v.snap.index.get(p))
            .any(|u|bases.iter().any(|b|outside(v,b,raw(u))<=radius))).map(|g|g.members.len()).sum();
        numbers.insert(h.self_,count);
    }
    numbers
}
pub(super) fn rule_base(v:&View)->f64{get(&v.books.cfg.tactical,"Maneuver","BaseRadius").parse().unwrap_or(6.)}
fn drop_target(v:&View,t:&mut Team,pairs:&[(usize,&Object)],offsets:&[Pos])->Option<Pos>{
    let garrison=garrisons(v);
    let sites=v.enemy.iter().copied().filter(|b|b.object_type==6&&!protected(v,b,pairs[0].1)).collect::<Vec<_>>();
    let options=pairs.iter().map(|(i,_)|{
        let reg=&t.requests[i+1].reg;
        sites.iter().copied().filter(|b|legal(v,b,reg)).collect::<Vec<_>>()
    }).collect::<Vec<_>>();
    let occupied=v.snap.s.objects.iter().filter(|u|u.object_type!=6&&live(u)&&(friendly(v,u)||v.enemy.iter().any(|e|e.pointer_house==u.pointer_house))).map(point).collect::<HashSet<_>>();
    let mut choices=options.iter().flatten().copied().collect::<Vec<_>>();
    choices.sort_by_key(|b|(garrison.get(&b.pointer_house).copied().unwrap_or(0),b.pointer_self));
    choices.dedup_by_key(|b|b.pointer_self);
    for b in choices{
        if !options.iter().all(|row|row.iter().any(|x|x.pointer_house==b.pointer_house)){continue}
        let Some(landing)=island::nearby(v,b,offsets,&occupied)else{continue};
        let mut taken=HashSet::new();
        for (row,&(i,_))in options.iter().zip(pairs){
            let target=row.iter().copied().filter(|x|x.pointer_house==b.pointer_house)
                .min_by_key(|x|(taken.contains(&x.pointer_self),gap(raw(x),raw(b)).to_bits(),x.pointer_self))?;
            t.requests[i+1].target=Some(id(target));
            taken.insert(target.pointer_self);
        }
        return Some(mid(landing))
    }
    None
}
impl Reaction{
    fn send_team(&mut self,v:&View,t:&mut Team,pairs:&[(usize,&Object)],io:&mut impl Native)->bool{
        if let Some((f,destination))=t.raid.sent{
            // A carrier can land and leave the drop zone between two decisions.
            if pairs.iter().any(|&(_,u)|gap(raw(u),destination)<=5.
                || live(u) && u.pointer_house==v.h.self_ && io.chrono_arrived(u,f,destination))
            {
                t.stage=Stage::Assault;
                return true
            }
            if v.f.saturating_sub(f)<150{return false}
            t.raid.sent=None;
        }
        let charge=ready(v);
        let offsets=disk(charge.map_or(1.4,|q|q.1));
        let friendly_cells=||v.snap.s.objects.iter().filter(|o|o.object_type!=6&&live(o)&&friendly(v,o)
            &&!pairs.iter().any(|&(_,p)|id(p)==id(o))).map(point);
        let mut goals=offsets.clone();
        goals.sort_by_key(|&p|(p.0.abs()+p.1.abs(),p));
        // Only assigned cells need to stay clear. Charging can expand the
        // source disk around a team that is already in position.
        if let Some((x,y))=t.rally{
            let buildings=v.snap.footprint();
            if goals.len()>=pairs.len()&&goals.iter().take(pairs.len())
                .any(|&(i,j)|buildings.contains(&(x+i,y+j))){
                t.rally=None;
            }
        }
        if t.rally.is_none(){
            let busy=friendly_cells().collect::<HashSet<_>>();
            let mut yards=v.own.iter().copied().filter(|b|b.object_type==6).collect::<Vec<_>>();
            yards.sort_by_key(|b|(v.w.name(b)!="GACSPH",b.pointer_self));
            t.rally=yards.into_iter().find_map(|b|island::nearby(v,b,&offsets,&busy));
        }
        let Some(center)=t.rally else{return false};
        if offsets.len()<pairs.len(){return false}
        for p in &mut goals{p.0+=center.0;p.1+=center.1;}
        let mut together=true;
        for (goal,&(_,truck)) in goals.iter().zip(pairs){
            let k=id(truck);
            if point(truck)!=*goal{
                if self.task_orders.get(&k).is_none_or(|&(f,_)|v.f.saturating_sub(f)>45){
                    let (x,y)=mid(*goal);
                    io.write(Order{op:7,seat:v.h.array_index,actor:k.0,kind:2,x,y,..Default::default()},"chrono rally");
                    self.task_orders.insert(k,(v.f,"chrono rally".into()));
                }
                together=false;
            }else if truck.current_mission==2{io.write(Order::unit(v.h.array_index,truck,13),"chrono hold");}
        }
        let Some((index,_))=charge.filter(|_|together)else{return false};
        if friendly_cells().any(|p|goals.contains(&p)){t.rally=None;return false}
        if let Some(dest)=drop_target(v,t,pairs,&offsets){
            if send(v,index,mid(center),dest,io){
                t.raid.sent=Some((v.f,dest));self.last_chrono=Some(v.f);
                for &(_,u) in pairs {
                    io.watch_chrono(u,v.f,dest);
                }
            }
        }
        false
    }

    pub(super) fn plant(&mut self,v:&View,t:&mut Team,u:&Object,b:&Object,risk:&[Circle],io:&mut impl Native)->Result<()>{
        let key=id(u);
        let age=t.raid.planted.get(&key).filter(|x|x.0==id(b)).map(|x|v.f.saturating_sub(x.1));
        if u.current_mission==17&&u.target_object==b.pointer_self&&age.is_some_and(|f|f<75){return Ok(())}
        if outside(v,b,raw(u))<=1.2{
            if age.is_none_or(|f|f>=30)&&io.write(enter(v,u,b),"plant C4"){
                t.raid.planted.insert(key,(id(b),v.f));self.raid_until=Some(v.f);
                self.task_orders.insert(key,(v.f,"plant C4".into()));
            }
            return Ok(())
        }
        let mut snap=v.snap.combat_snapshot(v.snap.s);
        iron::block_trees(&mut snap);
        let obstacles=v.snap.s.objects.iter().filter(|o|o.object_type==1&&live(o)&&!o.airborne
            &&point(o)!=point(u)&&outside(v,b,raw(o))<=3.).map(point).collect::<HashSet<_>>();
        // The unit mask belongs to the entry search only. The native movement probe uses normal terrain.
        let nav=View::build(&snap,v.h);
        let goals=entries(&nav,u,b).into_iter().filter(|&p|outside(v,b,mid(p))<=0.8&&!obstacles.contains(&p)).collect::<HashSet<_>>();
        let Some(&goal)=goals.iter().min_by_key(|&&p|(gap(raw(u),mid(p)).to_bits(),p))else{return Ok(())};
        if raid::screened(raw(u),mid(goal),0.,risk){return Ok(())}
        if let Some(path)=march::detour(&nav,u,mid(goal),0.,&obstacles,&[],Some(&goals),1600,f64::INFINITY,|a,b|safe(a,b,risk)){
            if let Some(&end)=path.last(){
                self.safe_task_move(&nav,u,end,0.,risk,Some(&path),"approach C4",io)?;
            }
        }
        Ok(())
    }
    pub(super) fn raid(&mut self,v:&View,t:&mut Team,io:&mut impl Native)->Result<()>{
        let chrono=t.action()=="ChronoTeam";
        if chrono&&t.stage!=Stage::Assault&&!v.own.iter().any(|b|b.object_type==6&&v.w.name(b)=="GACSPH"){t.close();return Ok(())}
        if t.raid.selling.is_some(){return Ok(())}
        let owned=|r:&Request|r.unit.and_then(|k|task_book::lookup(v,k)).filter(|u|u.pointer_house==v.h.self_);
        let mut pairs=vec![];let mut ready=true;
        let (mut first,mut started)=(0,v.f);
        if let Some(pass)=t.raid.pass.take(){
            if !pass.accepted||pass.session!=v.snap.s.economy_session_id||pass.owner!=v.h.self_||
                pass.attempt!=t.attempt||pass.started>v.f{return Ok(())}
            first=pass.next;ready=pass.ready;started=pass.started;
            // Resolve earlier pairs again without issuing their boarding commands twice.
            for &i in &pass.assembled{
                let car=&t.requests[i];let r=&t.requests[i+1];
                let truck=owned(car);
                let Some(u)=owned(r).filter(|o|r.state==State::Active&&!self.unavailable_for_crew(o))else{ready=false;continue};
                if !r.returning&&truck.is_none_or(|o|u.transporter!=o.pointer_self)||
                   truck.is_some_and(|o|u.transporter==o.pointer_self&&crate::brain::fire::order_locked(v.snap,o)){
                    ready=false;continue
                }
                pairs.push((i,truck,u));
            }
        }
        for i in (first..t.requests.len().saturating_sub(1)).step_by(2){
            let (l,r)=t.requests.split_at_mut(i+1);
            let (car,r)=(&mut l[i],&mut r[0]);
            if r.state==State::Done{continue}
            if r.reg=="ENGINEER"&&r.returning{
                if let Some(b)=v.own.iter().find(|o|o.object_type==6&&Some(id(o))==r.target){
                    if !b.on_map||b.in_limbo||b.current_mission==18{return Ok(())}
                    // The engine already accepted a sale if Selling is active.
                    if b.current_mission==19{r.state=State::Done;continue}
                    let token=task_book::SalePass::token();
                    if io.write(Order{op:5,seat:v.h.array_index,actor:b.pointer_self,x:b.unique_id as i32,capture:token,..Default::default()},"sell captured"){
                        t.raid.selling=Some((i+1,id(b),v.f));
                        t.raid.pass=Some(Box::new(task_book::SalePass{
                            token,attempt:t.attempt,session:v.snap.s.economy_session_id,owner:v.h.self_,next:i+2,
                            ready,assembled:pairs.iter().map(|p|p.0).collect(),started,accepted:false,
                        }));
                    }
                    return Ok(())
                }
            }
            let truck=owned(car);let passenger=owned(r);
            // The pair stays assigned during pickup and descent. Do not
            // board, unload, feint, release or retarget a suspended carrier.
            if truck.is_some_and(|o|crate::brain::fire::order_locked(v.snap,o)&&
                (!r.returning||passenger.is_some_and(|r|r.transporter==o.pointer_self))){
                ready=false;continue
            }
            if r.state==State::Lost||car.state==State::Lost&&!r.returning{
                if r.reg=="ENGINEER"&&r.returning&&r.unit.is_some_and(|k|started.saturating_sub(*t.raid.lost_since.entry(k).or_insert(started))<90){return Ok(())}
                if truck.is_some(){self.release(car);}
                self.release(r);continue
            }
            let Some(u)=passenger.filter(|u|r.state==State::Active&&!self.active.contains(&id(u)))else{ready=false;continue};
            if !r.returning{
                let Some(truck)=truck.filter(|o|car.state==State::Active&&!self.unavailable_for_crew(o))else{ready=false;continue};
                if u.transporter!=truck.pointer_self{
                    let mut nav=v.snap.combat_snapshot(v.snap.s);iron::block_trees(&mut nav);
                    let grid=View::build(&nav,v.h);
                    if !chrono{
                        if self.pickup(&grid,truck,u,io)?{ready=false;continue}
                        if self.raid_escape(v,truck,&raid::risks(v,truck,Some(u),false),"allied raid evade",io)?{
                            if live(u){self.raid_escape(v,u,&raid::risks(v,u,None,false),"allied escort evade",io)?;}
                            ready=false;continue
                        }
                    }
                    if !self.board(&grid,truck,&[u],io)?{ready=false;continue}
                }
            }
            pairs.push((i,truck,u));
        }
        if !ready&&t.stage!=Stage::Assault{return Ok(())}
        if pairs.is_empty(){if ready{t.close();}return Ok(())}
        if chrono&&t.stage!=Stage::Assault{
            let vehicles=pairs.iter().filter_map(|&(i,x,_)|x.map(|o|(i,o))).collect::<Vec<_>>();
            if vehicles.is_empty()||!self.send_team(v,t,&vehicles,io){return Ok(())}
        }
        for (i,truck,u)in pairs{
            let aboard=truck.filter(|o|u.transporter==o.pointer_self);
            let observer=aboard.unwrap_or(u);
            if !live(observer){continue}
            let mut targets=v.enemy.iter().copied().filter(|o|o.object_type==6&&legal(v,o,&t.requests[i+1].reg)).peekable();
            if targets.peek().is_none(){
                if let Some(car)=aboard{
                    if chrono{self.unload_transport(v,car,io);}else{
                        let mut nav=v.snap.combat_snapshot(v.snap.s);iron::block_trees(&mut nav);
                        self.loaded_return(&View::build(&nav,v.h),car,u,io)?;
                    }
                }
                else{self.release(&mut t.requests[i+1]);if truck.is_some(){self.release(&mut t.requests[i]);}}
                continue
            }
            if let Some(car)=aboard.filter(|_|!chrono){
                let mut nav=v.snap.combat_snapshot(v.snap.s);iron::block_trees(&mut nav);
                let current=t.requests[i+1].target;
                if let Some(drop)=self.drop_approach(&View::build(&nav,v.h),t,car,u,&targets.collect::<Vec<_>>(),current,"allied raid",io)?{
                    t.requests[i+1].target=Some(drop);t.requests[i+1].returning=true;
                }
                continue
            }
            let target=if let Some(goal)=targets.clone().find(|o|Some(id(o))==t.requests[i+1].target){goal}else{
                let risk=threats(v,observer);
                let b=targets.min_by_key(|o|{
                    let danger=risk.iter().filter(|&&(p,r)|outside(v,o,p)<r).count();
                    let cost=march::distance(v,observer,raw(o),2.,f64::INFINITY)+danger as f64*25.;
                    (cost.to_bits(),o.pointer_self)
                }).unwrap();
                t.requests[i+1].target=Some(id(b));b
            };
            if let Some(car)=aboard{
                if self.unload_transport(v,car,io){t.requests[i+1].returning=true;}
            }else{
                if truck.is_some()&&!t.requests[i].terminal(){self.release(&mut t.requests[i]);}
                if !chrono{self.on_foot(v,t,u,target,io)?;continue}
                if u.current_mission==8&&u.target_object==target.pointer_self{continue}
                if matches!(t.requests[i+1].reg.as_str(),"TANY"|"GHOST"){
                    self.plant(v,t,u,target,&[],io)?;
                }else if outside(v,target,raw(u))<=5.{
                    let k=id(u);
                    if !self.stamped(k,v.f,"allied raid enter",120)&&io.write(enter(v,u,target),"allied raid enter"){
                        self.task_orders.insert(k,(v.f,"allied raid enter".into()));
                    }
                }else{self.approach_building(v,u,target,&[],"allied approach",io)?;}
            }
        }
        Ok(())
    }
}

impl Brain{
    pub(crate) fn capture_waiting(&self,token:u32)->bool{
        token!=0&&self.tasks.tasks.values().any(|t|t.raid.pass.as_ref().is_some_and(|p|p.accepted&&p.token==token))
    }
    pub(crate) fn discard_capture(&mut self,token:u32){
        for t in self.tasks.tasks.values_mut(){
            if t.raid.pass.as_ref().is_some_and(|p|p.token==token&&p.accepted){t.raid.pass=None;}
        }
    }
    pub(crate) fn resume_capture(&mut self,token:u32,s:&Snap,io:&mut impl Native)->Result<()>{
        if token==0{return Ok(())}
        let Some(t)=self.tasks.tasks.values_mut().find(|t|t.raid.pass.as_ref().is_some_and(|p|p.token==token&&p.accepted))else{return Ok(())};
        let Some(h)=s.s.houses.iter().find(|h|h.self_==self.ptr&&h.array_index==self.id&&controlled(h))else{
            t.raid.pass=None;return Ok(())
        };
        let v=View::build(s,h);
        if !matches!(t.stage,Stage::Active|Stage::Assault)||task_book::enabled_setting(&v)!=Some(true){
            t.raid.pass=None;return Ok(())
        }
        let result=self.reaction.raid(&v,t,&mut TaskCommands{snap:s,inner:io});
        self.drain.raid_until=self.reaction.raid_until;
        self.tasks.publish(&mut self.operations);
        result
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::directions::{campaign::fixtures::{map,state},tests::replay_setup};
    use serde_json::{json,Value,from_value};
    use crate::special::{Intel,Super};
    #[derive(Default)]
    struct Log{
        events:Vec<Value>,refuse:bool,
        watched:Vec<(Key,u32,Pos)>,seen:Option<(Key,u32,Pos)>,
    }
    impl Native for Log{
        fn watch_chrono(&mut self,u:&Object,sent:u32,dest:Pos){
            self.watched.push((id(u),sent,dest));
        }
        fn chrono_arrived(&self,u:&Object,sent:u32,dest:Pos)->bool{
            self.seen==Some((id(u),sent,dest))
        }
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,_:ManeuverQuery)->Result<ManeuverQuery>{panic!("unplanned navigation")}
        fn write(&mut self,q:Order,_:&str)->bool{
            if q.op==9{
                self.events.push(json!([0,9,q.heap,[q.x,q.y],mid((q.z&65535,q.z>>16))]));
                !self.refuse
            }else{self.events.push(json!([q.actor,q.kind,q.x,q.y]));true}
        }
    }
    #[test]
    fn chrono_rally_rechecks_foundations_before_moving() {
        let mut w=crate::brain::expansion::tests::fixture_world();
        let info=Intel::default();
        let center=(18,23);
        let truck=(80,190);
        let mut s=GameState{
            current_frame:200,
            houses:vec![House{self_:11,array_index:1,faction:"British".into(),..Default::default()}],
            objects:vec![Object{
                pointer_house:11,pointer_self:truck.0,unique_id:truck.1,object_type:1,pointer_technotypeclass:2,
                health:200,on_map:true,current_mission:5,coordinates:Some(crate::brain::ground::xy(mid(center))),
                ..Default::default()
            },Object{
                pointer_house:11,pointer_self:131,unique_id:312,object_type:6,pointer_technotypeclass:1,
                health:1000,on_map:true,coordinates:Some(crate::brain::ground::xy(mid((14,23)))),
                ..Default::default()
            }],..Default::default()
        };
        let check=|w:&World,s:&GameState| {
            let snap=Snap::new(&info,w,s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let mut t=task_book::example("ChronoTeam","FV",truck,(0,0));
            t.rally=Some(center);
            let mut io=Log::default();
            assert!(!Reaction::default().send_team(&v,&mut t,&[(0,&s.objects[0])],&mut io));
            assert!(io.watched.is_empty()&&t.raid.sent.is_none());
            (t.rally,io.events)
        };
        // A crew already on its own cell is not an obstacle.
        assert_eq!(check(&w,&s),(Some(center),vec![]));
        let mut building=s.objects[1].clone();
        building.pointer_self+=1;building.unique_id+=1;
        building.coordinates=Some(crate::brain::ground::xy(mid((19,24))));
        s.objects.push(building);
        // No vehicle needs the corner, so a structure there must not force a reroll.
        assert_eq!(check(&w,&s),(Some(center),vec![]));
        s.objects[0].coordinates=Some(crate::brain::ground::xy(mid((22,23))));
        s.objects[2].coordinates=Some(crate::brain::ground::xy(mid(center)));
        let (new,actions)=check(&w,&s);let fresh=new.unwrap();
        assert_ne!(fresh,center);
        let (x,y)=mid(fresh);
        assert_eq!(actions,vec![json!([truck.0,2,x,y])]);
        w.ground.passable.clear();
        assert_eq!(check(&w,&s),(None,vec![]));
    }
    #[test]
    fn chrono_path_observation_keeps_a_real_arrival_between_orders() {
        let w=crate::brain::expansion::tests::fixture_world();
        let info=Intel::default();
        let source=(12,13);
        let dest=mid((41,40));
        let key=(313,851);
        let mut s=GameState{
            current_frame:250,
            houses:vec![House{self_:11,array_index:1,faction:"British".into(),..Default::default()}],
            objects:vec![Object{
                pointer_house:11,pointer_self:key.0,unique_id:key.1,object_type:1,
                pointer_technotypeclass:2,health:200,on_map:true,current_mission:5,
                coordinates:Some(crate::brain::ground::xy((dest.0-6*256,dest.1))),
                ..Default::default()
            }],..Default::default()
        };
        let check=|s:&GameState,seen:Option<(Key,u32,Pos)>,arrived:bool,returns:bool|{
            let snap=Snap::new(&info,&w,s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let mut t=task_book::example("ChronoTeam","FV",key,(0,0));
            t.rally=Some(source);t.raid.sent=Some((100,dest));
            let mut io=Log{seen,..Default::default()};
            let ok=Reaction::default().send_team(&v,&mut t,&[(0,&s.objects[0])],&mut io);
            assert_eq!(ok,arrived);
            assert_eq!(t.stage==Stage::Assault,arrived);
            assert_eq!(t.raid.sent.is_none(),returns);
            assert_eq!(io.events.len(),usize::from(returns));
            if returns {
                let at=mid(source);
                assert_eq!(io.events[0],json!([key.0,2,at.0,at.1]));
            }
        };
        check(&s,Some((key,100,dest)),true,false);
        check(&s,None,false,true);
        check(&s,Some(((key.0,key.1+1),100,dest)),false,true);
        check(&s,Some(((key.0+1,key.1),100,dest)),false,true);
        check(&s,Some((key,99,dest)),false,true);
        check(&s,Some((key,100,(dest.0+1,dest.1))),false,true);
        s.current_frame=249;
        check(&s,None,false,false);
        s.current_frame=252;
        s.objects[0].coordinates=Some(crate::brain::ground::xy((dest.0-5*256,dest.1)));
        check(&s,None,true,false);
        s.objects[0].coordinates=Some(crate::brain::ground::xy((dest.0-5*256-1,dest.1)));
        check(&s,None,false,true);
    }
    fn number(v:&Value)->u32{v.as_u64().unwrap()as u32}
    #[test]
    fn chrono23_departure_arrival(){
        let Some((mut w,dir))=replay_setup()else{return};map(&mut w,false);
        let episodes:Vec<Vec<Value>>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("chrono23-sequence.json")).unwrap()).unwrap();
        let (mut diffs,mut frames,mut calls,mut travel)=(0,0,0,0);
        for (scenario,rows)in episodes.iter().enumerate(){
            let n=number(&rows[0]["count"])as usize;let mode=number(&rows[0]["mode"]);
            let mut task=task_book::example("ChronoTeam","FV",(1,1),(2,2));
            task.requests.clear();
            for i in 0..n{
                for j in [i+2,n+i+2]{
                    let o=&rows[0]["units"][j];
                    let mut req=task_book::example("ChronoTeam",o[3].as_str().unwrap(),(number(&o[0]),number(&o[1])),(0,0)).requests.remove(0);
                    req.target=None;task.requests.push(req);
                }
            }
            w.ground.passable=(0..if mode==6{28}else{75}).flat_map(|x|(0..45).map(move|y|(x,y))).collect();
            let mut brain=Reaction::default();
            for row in rows{
                let mut s=state(&mut w,&row);
                for (i,u)in s.objects.iter_mut().enumerate(){u.transporter=number(&row["units"][i][13]);}
                let mut intel=Intel::default();
                intel.frame=s.current_frame;
                for b in row["native"].as_array().unwrap(){
                    intel.buildings.insert(number(&b[0]),(number(&b[1]),0,b[5]==true||b[5]==1));
                    intel.infiltration.insert((number(&b[0]),number(&b[1])),(b[6]==true||b[6]==1,b[7]==true||b[7]==1));
                }
                intel.supers.push(Super{seat:1,index:7,kind:9,ready:row["charge"]==true,radius:from_value(row["radius"].clone()).unwrap()});
                let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
                let v=View::build(&snap,&s.houses[0]);
                let mut log=Log{refuse:row["refused"]==true,..Default::default()};
                let pairs=(0..n).map(|i|(2*i,&s.objects[i+2])).collect::<Vec<_>>();
                let ok=brain.send_team(&v,&mut task,&pairs,&mut log);
                if !log.refuse && log.events.iter().any(|e|e[1]==9){
                    let (sent,dest)=task.raid.sent.unwrap();
                    assert_eq!(sent,v.f);
                    assert_eq!(log.watched,pairs.iter().map(|&(_,u)|(id(u),sent,dest)).collect::<Vec<_>>());
                }else{
                    assert!(log.watched.is_empty());
                }
                let got=json!([task.rally,ok,task.raid.sent.map(|x|x.0),task.requests.iter().skip(1).step_by(2).map(|r|r.target).collect::<Vec<_>>(),log.events]);
                if got!=row["expect"]{
                    if diffs<4{eprintln!("case {scenario}, {} {got} vs {}",v.f,row["expect"]);}diffs+=1;
                }
                frames+=1;calls+=log.events.len();travel+=usize::from(ok);
            }
        }
        eprintln!("chrono: {frames} frames {calls} events {travel} arrivals {diffs} differences");
        assert_eq!((frames,calls,travel,diffs),(804,553,28,0));
    }
}

#[cfg(test)]
mod captures{
 use super::*;
 use crate::brain::{directions::{campaign::fixtures::{map,state},tests::replay_setup},Brain,Receipt};
 use crate::special::Intel;
 use serde_json::{Value,json,from_value};
 #[derive(Default)]
 struct Log{sales:Vec<Order>,blocked:Vec<u32>,cut:bool}
 impl Native for Log{
  fn hold_marker(&self)->bool{true}
  fn query(&mut self,_:ManeuverQuery)->Result<ManeuverQuery>{panic!("no movement expected")}
  fn write(&mut self,q:Order,why:&str)->bool{
   assert_eq!((q.op,q.kind,why),(5,0,"sell captured"));
   self.sales.push(q);!(self.cut&&self.blocked.contains(&q.actor))
  }
 }
 #[test]
 fn sale26_receipt_liveness(){
  let Some((mut w,_))=replay_setup()else{return};
  map(&mut w,false);
  for mode in 0..=22{
   let mut s=state(&mut w,&json!({"frame":200,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
    [104,1104,1,"NAPOWR",1,10368,6272,750,600,5,0,false,false],
    [105,1105,1,"NAHAND",1,11648,6272,500,500,5,0,false,false]]}));
   s.houses[0].faction="Alliance".into();
   s.economy_session_id=6;
   let intel=Intel::default();
   let mut b=Brain::new(1,1);
   let mut t=task_book::example("ChronoTeam","FV",(0,0),(0,0));
   t.stage=Stage::Assault;t.requests.clear();
   for p in [104u32,105]{
    let mut car=task_book::example("ChronoTeam","FV",(p-4,p+996),(0,0)).requests.remove(0);
    car.state=State::Done;
    let mut engineer=task_book::example("ChronoTeam","ENGINEER",(p-2,p+998),(p,p+1000)).requests.remove(0);
    engineer.returning=true;
    t.requests.extend([car,engineer]);
   }
   let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
   let v=View::build(&snap,&s.houses[0]);
   let mut log=Log::default();
   b.reaction.raid(&v,&mut t,&mut log).unwrap();
   b.reaction.raid(&v,&mut t,&mut log).unwrap();
   assert_eq!(log.sales.len(),1);
   let q=log.sales[0];assert_eq!((q.actor,q.x),(104,1104));
   b.tasks.tasks.insert("Probe".into(),t);
   let reply=|order,frame,status,code|Receipt{order,frame,status,code,age:0.};
   for bad in [
    reply(Order{capture:q.capture.wrapping_add(1),..q},200,1,0),
    reply(Order{seat:2,..q},200,1,0),reply(Order{x:2104,..q},200,1,0),
    reply(Order{capture:0,..q},200,1,0),reply(q,199,1,0),
   ]{
    b.ack(201,&bad,&w);
    assert!(!b.capture_waiting(q.capture));
    assert_eq!(b.tasks.tasks["Probe"].raid.selling,Some((1,(104,1104),200)));
   }
   s.current_frame=202;
   match mode{
    1=>s.objects[1].unique_id+=1,
    2=>s.objects[1].pointer_house=2,
    3=>s.objects[1].health=0,
    4=>s.objects[1].on_map=false,
    5=>s.objects[1].in_limbo=true,
    6=>s.objects[1].current_mission=18,
    7=>s.objects[1].current_mission=19,
    8=>s.houses[0].current_player=true,
    9=>s.houses[0].is_human_player=true,
    10=>s.houses[0].defeated=true,
    11=>s.houses[0].self_=3,
    12=>s.houses[0].array_index=3,
    13=>s.economy_session_id+=1,
    14=>s.current_frame=199,
    15=>b.tasks.tasks.get_mut("Probe").unwrap().attempt+=1,
    16=>b.tasks.tasks.get_mut("Probe").unwrap().close(),
    17=>b.tasks.tasks.get_mut("Probe").unwrap().requests[1].target=None,
    18=>s.objects[1].object_type=1,
    19=>s.objects.clear(),
    _=>()
   }
   let ack=reply(q,200,if mode==20{2}else{1},if mode==21{-11}else{0});
   b.ack(202,&ack,&w);
   if mode==22{b.discard_capture(q.capture);}
   let fresh=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
   b.resume_capture(q.capture,&fresh,&mut log).unwrap();
   b.ack(202,&ack,&w);
   b.resume_capture(q.capture,&fresh,&mut log).unwrap();
   assert_eq!(log.sales.len(),if mode==0{2}else{1},"case {mode}");
   if mode==0{
    let next=log.sales[1];assert_ne!(q.capture,next.capture);
    assert_eq!((next.seat,next.actor,next.x),(1,105,1105));
    assert_eq!(b.tasks.tasks["Probe"].stage,Stage::Assault);
    b.ack(204,&reply(next,202,1,0),&w);
    assert_eq!(b.tasks.tasks["Probe"].stage,Stage::Done);
   }
  }
 }
 #[test]
 fn sale26_follow(){
  use std::{fs,path::PathBuf};
  let Some((mut w,_))=replay_setup()else{return};
  let d=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("sale26_cases");
  let mut observed=vec![];
  for (label,total,count) in [("first",532,8022),("extend",140,2520)]{
  let inputs:Vec<Value>=serde_json::from_slice(&fs::read(d.join(format!("{label}.json"))).unwrap()).unwrap();
  let mut result=vec![];
  map(&mut w,false);
  for cut in [false,true]{
   let mut pass=vec![];let mut all=0;let mut frames=0;let mut stage=0;let mut changes=0;let mut distinct=0;
   for x in &inputs{
    let mut delivered=HashSet::new();
    let action=x["action"].as_str().unwrap();
    let mut b=Brain::new(1,1);
    let mut reaction=Reaction::default();let mut steps=vec![];
    for (i,z)in x["steps"].as_array().unwrap().iter().enumerate(){
     let mut s=state(&mut w,z);s.houses[0].faction="Alliance".into();
     let mut intel=Intel::default();intel.frame=s.current_frame;
     for building in s.objects.iter().filter(|o|o.object_type==6){
      intel.buildings.insert(building.pointer_self,(building.unique_id,0,true));
     }
     let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);let v=View::build(&snap,&s.houses[0]);
     assert_eq!(task_book::enabled_setting(&v),Some(true));
     if i==0{
      b.tasks.refresh(&v,&mut b.operations);
      let mut t=task_book::example(action,"FV",(0,0),(0,0));
      if action=="ChronoTeam"{t.stage=Stage::Assault;}
      t.requests.clear();
      for triple in x["initial"].as_array().unwrap(){
       let (car,eng,goal)=from_value(triple.clone()).unwrap();
       let mut c=task_book::example(action,"FV",car,(0,0)).requests.remove(0);
       c.target=None;c.state=State::Done;
       let mut r=task_book::example(action,"ENGINEER",eng,goal).requests.remove(0);
       r.returning=true;
       t.requests.extend([c,r]);
      }
      b.tasks.tasks.insert("Probe".into(),t);
     }
     b.tasks.refresh(&v,&mut b.operations);
     let mut log=Log{blocked:from_value(z["deny"].clone()).unwrap(),cut,..Default::default()};
     reaction.execute_tasks(&v,&mut b.tasks,&mut log,false).unwrap();
     let pending=b.tasks.tasks["Probe"].raid.selling;
     let mut sold=vec![];
     let mut pos=0;
     while pos<log.sales.len(){
      let q=log.sales[pos];pos+=1;assert_eq!(pos,log.sales.len());
      assert_ne!(q.capture,0);assert!(pos<=x["initial"].as_array().unwrap().len());
      let allow=!log.blocked.contains(&q.actor);
      sold.push(json!([q.actor,q.seat,allow]));
      assert!(s.objects.iter().any(|o|o.pointer_house==1&&id(o)==(q.actor,q.x as u32)));
      if allow||!cut{
       let r=Receipt{order:q,status:if allow{1}else{2},code:if allow{0}else{-11},frame:v.f,age:0.};
       b.ack(v.f,&r,&w);
       if b.capture_waiting(q.capture){assert!(allow);b.resume_capture(q.capture,&snap,&mut log).unwrap();}
       if !allow{assert_eq!(pos,log.sales.len());}
      }
     }
     b.tasks.publish(&mut b.operations);
     let t=&b.tasks.tasks["Probe"];assert!(t.raid.selling.is_none());
     let riders=||t.requests.iter().skip(1).step_by(2);
     for item in &sold{if item[2]==true{delivered.insert(item[0].as_u64().unwrap());}}
     if json!(sold)!=z["expected"]["sales"]{changes+=1;}
     if z["expected"]["stage"]!=format!("{:?}",t.stage).to_lowercase(){stage+=1;}
     frames+=1;all+=sold.iter().filter(|o|o[2]==true).count();
     steps.push(json!({"frame":v.f,"pending":pending,"actual":{
      "stage":format!("{:?}",t.stage).to_lowercase(),"states":riders().map(|r|match r.state{State::Active=>"active",State::Done=>"released",State::Lost=>"lost",_=>panic!("unexpected state")}).collect::<Vec<_>>(),
      "members":riders().map(|r|b.operations.members.contains(&r.unit.unwrap())).collect::<Vec<_>>(),
      "start":riders().map(|r|t.raid.lost_since.get(&r.unit.unwrap())).collect::<Vec<_>>(),
      "sales":sold,"targets":riders().map(|r|r.target).collect::<Vec<_>>()
     }}));
     assert_eq!(steps.last().unwrap()["actual"],z["expected"],"{label} {} {i}",pass.len());
    }
    distinct+=delivered.len();pass.push(steps);
   }
   eprintln!("sale26 {label} cut={cut} frames {frames} accepted {all} distinct {distinct}/{total} stage disparities {stage} order disparities {changes}");
   assert_eq!(frames,count);
   assert_eq!((distinct,all,stage,changes),(total,if label=="first"{556}else{140},0,0));
   if cut{
    let old:&Vec<Vec<Value>>=&result[0];
    for (i,row)in pass.iter().enumerate(){for (j,t)in row.iter().enumerate(){
     // A local refusal has no pending receipt. Compare the settled objects after delivery.
     assert_eq!(t["actual"],old[i][j]["actual"],"{label} {i} {j}");
    }}
   }
   result.push(pass);
  }
  observed.push(result.remove(0));
  }
  if let Some(file)=std::env::var_os("NX_SALE26_RESULTS"){
   serde_json::to_writer(fs::File::create_new(file).unwrap(),&observed).unwrap();
  }
 }
}
