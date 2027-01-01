//! Transport assembly. Only a passenger with a confirmed transporter pointer is aboard.
use super::*;
use crate::brain::task_book::{lookup,State,Task as Team};
use task_motion::threats;

impl Reaction{
    fn truck_objective<'a>(v:&View<'a>,truck:&Object)->Option<&'a Object>{
        let enemies=v.enemy.iter().map(|&u|(u.pointer_self,u)).collect::<HashMap<_,_>>();
        let mut candidates=vec![];
        for g in v.snap.troops.list.iter().filter(|g|g.domain==1){
            let mut fighters=g.members.iter().filter_map(|p|enemies.get(p).copied()).filter(|u|
                !u.is_harvester&&!(v.w.miner(v.w.name(u))||v.w.mcv(v.w.name(u))||matches!(v.w.name(u),"SMON"|"SLAV"))&&
                v.w.profile(u).is_some_and(|q|q.weapons.iter().any(|a|a.range>0.))).collect::<Vec<_>>();
            if fighters.is_empty(){continue}
            let value=fighters.iter().map(|u|i64::from(v.w.price(u))).sum::<i64>();
            fighters.sort_by_key(|u|gap(raw(truck),raw(u)).to_bits());
            candidates.push((-value,g.id,fighters));
        }
        candidates.sort_by_key(|(cost,group,_)|(*cost,*group));
        let mut best:Option<((i64,u64,u32,u32),&Object)>=None;
        for (cost,gid,fighters) in candidates{
            if best.is_some_and(|(k,_)|cost>k.0){break}
            for u in fighters{
                if best.is_some_and(|(k,_)|gap(raw(truck),raw(u))>f64::from_bits(k.1)+2.){continue}
                let length=march::distance(v,truck,raw(u),0.,f64::INFINITY);
                if !length.is_finite(){continue}
                let key=(cost,length.to_bits(),gid,u.pointer_self);
                if best.is_none_or(|(old,_)|key<old){best=Some((key,u));}
            }
        }
        best.map(|(_,u)|u)
    }

    fn detach_truck(pair:&mut [task_book::Request],released:&mut Vec<Key>){
        for r in pair{
            if let Some(key)=r.unit{released.push(key);}
            r.detach_truck();
        }
    }

    pub(super) fn advance_trucks(&mut self,v:&View,t:&mut Team,io:&mut impl Native,released:&mut Vec<Key>)->Result<()>{
        let trips=&mut t.trucks.get_or_insert_with(Default::default).trips;
        let mine=|key:Key|lookup(v,key).filter(|u|u.pointer_house==v.h.self_);
        for (idx,pair) in t.requests.chunks_exact_mut(2).enumerate(){
            if pair.iter().any(|r|r.terminal()){
                if pair.iter().any(|r|r.state!=State::Done){Self::detach_truck(pair,released);}
                continue
            }
            let Some(truck)=pair[0].unit.and_then(mine).filter(|u|live(u))else{continue};
            if pair[0].state!=State::Active||self.unavailable_for_crew(truck){continue}
            let rider=pair[1].unit.and_then(mine);
            let trip=trips.entry(idx).or_default();
            if !trip.loaded&&(rider.is_none()||pair[1].state!=State::Active)&&
                (trip.parked.is_none_or(|f|f==0||matches!(truck.current_mission,2|15)&&v.f.saturating_sub(f)>=30)){
                let p=raw(truck);
                let mut order=Order::unit(v.h.array_index,truck,0x77).pos(p.0,p.1);
                if io.hold_marker(){order.z=0x484f4c44;}
                if io.write(order,"DESOHTKMOV wait"){trip.parked=Some(v.f);}
            }
            let Some(rider)=rider.filter(|_|pair[1].state==State::Active)else{continue};
            if trip.loaded&&rider.transporter==0&&live(rider){
                Self::detach_truck(pair,released);continue
            }
            if !self.board(v,truck,&[rider],io)?{continue}
            trip.loaded=true;
            let current=trip.target.and_then(|(key,next)|enemy(v,key.0).filter(|u|id(u)==key&&v.f<next));
            let target=if let Some(u)=current{u}else{
                let Some(u)=Self::truck_objective(v,truck)else{
                    if v.f.saturating_sub(*trip.idle.get_or_insert(v.f))>300{self.unload_transport(v,truck,io);}
                    continue
                };
                trip.idle=None;trip.target=Some((id(u),v.f.saturating_add(45)));u
            };
            if gap(raw(truck),raw(target))<=8.&&march::distance(v,truck,raw(target),0.,9.)<=9.{
                self.unload_transport(v,truck,io);
            }else{
                self.task_path(v,truck,raw(target),5.,None,&[],"DESOHTKMOV",io)?;
            }
        }
        if t.requests.iter().all(|r|r.terminal()){t.stage=task_book::Stage::Done;}
        Ok(())
    }
}

impl Reaction{
    // A temporary loss of control delays execution without freeing a seat for a duplicate order.
    pub(in crate::brain) fn reserved_for_other_task(&self,u:&Object)->bool{
        self.active.contains(&id(u))||self.task_exits.contains_key(&id(u))
    }
    pub(in crate::brain) fn unavailable_for_crew(&self,u:&Object)->bool{
        u.berserk||crate::brain::fire::lifted(u)||self.reserved_for_other_task(u)
    }
    pub(super) fn rendezvous(&mut self,v:&View,truck:&Object,riders:&[&Object],raid_pickup:bool,io:&mut impl Native)->Result<Option<Pos>>{
        let eligible=|u:&&Object|!u.in_limbo&&u.health>0&&u.transporter==0&&!self.unavailable_for_crew(u);
        if truck.in_limbo||self.unavailable_for_crew(truck){return Ok(None)}
        let start=raw(truck);
        let Some(rider)=riders.iter().copied().filter(eligible)
            .min_by_key(|u|(gap(start,raw(u)).to_bits(),id(u)))else{return Ok(None)};
        let entering=riders.iter().copied().filter(eligible).any(|u|u.current_mission==7&&gap(start,raw(u))<=3.);
        if gap(start,raw(rider))<=2.6||entering{
            if matches!(truck.current_mission,1|2|15)&&!truck.airborne&&!self.stamped(id(truck),v.f,"assembly wait",30){
                let mut order=Order::unit(v.h.array_index,truck,0x77).pos(start.0,start.1);
                if io.hold_marker(){order.z=0x484f4c44;}
                if io.write(order,"assembly wait"){self.task_orders.insert(id(truck),(v.f,"assembly wait".into()));}
            }
            return Ok(None)
        }
        let circles=if raid_pickup{raid::risks(v,truck,None,true)}else{threats(v,truck)};
        if raid::screened(start,raw(rider),1.,&circles){return Ok(None)}
        let Some(path)=march::detour(v,truck,raw(rider),1.,&HashSet::new(),&[],None,4096,f64::INFINITY,
            |a,b|safe(a,b,&circles))else{return Ok(None)};
        if path.is_empty(){return Ok(None)}
        let pace=|u:&Object|rule(v.w,v.w.name(u),"Speed",1.).max(1.);
        let split=((path.len() as f64*pace(truck)/(pace(truck)+pace(rider))) as usize).min(path.len()-1);
        let exposure=Exposure::new(v,rider);
        for i in (0..=split).rev(){
            let to=path[i];
            if !march::allowed(v,cell(to),march::domain(v,rider))||!exposure.point(to){continue}
            let (why,mode)=if raid_pickup{("raid pickup",raid::Check::Drive)}else{("assembly pickup",raid::Check::Normal)};
            if self.checked_move(v,truck,to,0.,&circles,Some(&path[..=i]),why,mode,io)?{
                return Ok(Some(to))
            }
            break
        }
        Ok(None)
    }
    pub(super) fn board(&mut self,v:&View,truck:&Object,riders:&[&Object],io:&mut impl Native)->Result<bool>{
        if self.unavailable_for_crew(truck){return Ok(false)}
        let meeting=self.rendezvous(v,truck,riders,false,io)?;
        let (mut full,mut entering)=(true,false);
        for &u in riders{
            if u.transporter==truck.pointer_self{continue}
            full=false;
            if u.in_limbo||u.health<=0||self.unavailable_for_crew(u){continue}
            let key=id(u);let stamp=self.task_orders.get(&key);
            if u.deployed{
                if stamp.is_none_or(|(f,_)|v.f.saturating_sub(*f)>30){
                    io.write(Order::posture(v.h.array_index,u,false),"stand up");
                    self.task_orders.insert(key,(v.f,"stand up".into()));
                }
            }else if gap(raw(u),raw(truck))>2.6{
                let goal=meeting.filter(|&q|gap(raw(u),q)>=1.).unwrap_or_else(||raw(truck));
                let risk=threats(v,u);
                if !self.safe_task_move(v,u,goal,1.,&risk,None,"boarding approach",io)?&&goal!=raw(truck){
                    self.safe_task_move(v,u,raw(truck),1.,&risk,None,"boarding approach",io)?;
                }
            }else if !entering{
                if (u.current_mission!=7||u.target_object!=0&&u.target_object!=truck.pointer_self
                    ||stamp.is_none_or(|(f,_)|v.f.saturating_sub(*f)>=120))&&!self.stamped(key,v.f,"boarding",120)
                    &&io.write(enter(v,u,truck),"boarding"){
                    self.task_orders.insert(key,(v.f,"boarding".into()));
                }
                entering=true;
            }
        }
        Ok(full)
    }
    // A moving pickup can finish its hold inside a refinery. Enter can
    // then be accepted repeatedly without ever establishing a radio link.
    // Only recover at the existing retry boundary, with an empty vehicle.
    fn pickup_outlets(&self,v:&View,truck:&Object,rider:&Object)->Option<(Key,Vec<Pos>)>{
        let clear=|u:&Object|u.pointer_house==v.h.self_&&u.unique_id!=0&&live(u)&&u.coordinates.is_some()&&
            u.first_radio_link==0&&u.transporter==0&&u.target_object==0&&!u.mind_controlled&&!u.immobilized&&
            !u.deployed&&!u.deploying&&!u.undeploying&&!u.on_bridge&&!u.airborne&&u.parasite_eating_me==0&&
            matches!(u.current_mission,0|5)&&!self.unavailable_for_crew(u)&&!crate::brain::fire::order_locked(v.snap,u);
        if v.h.defeated||v.h.current_player||v.h.is_human_player||truck.object_type!=1||truck.is_harvester||
            rider.object_type!=15||!clear(truck)||!clear(rider)||v.snap.crews.contains_key(&truck.pointer_self)||
            truck.speed_percentage!=0.||contact::move_to(truck)!=(0,0)||gap(raw(truck),raw(rider))>2.6||
            !v.snap.footprint().contains(&point(truck)){return None}
        let here=point(truck);
        let b=*v.own.iter().find(|&&b|b.object_type==6&&live(b)&&b.pointer_house==truck.pointer_house&&
            b.unique_id!=0&&yes(v.w.catalog.get(v.w.name(b),"Refinery"))&&
            v.w.shapes.get(&b.pointer_technotypeclass).is_some_and(|s|
                s.body.contains(&(here.0-point(b).0,here.1-point(b).1))))?;
        let (x,y)=point(rider);
        let from=raw(truck);let passenger=raw(rider);
        let danger=threats(v,truck);let foot=threats(v,rider);
        let ride=Exposure::new(v,truck);let walk=Exposure::new(v,rider);
        let mut goals=vec![];
        // Enumerate the cell centers inside the same 2.6-cell boarding
        // radius. Both units must be safe there. No blocked transit cell
        // is opened, even inside the origin building.
        for i in x-3..=x+3{for j in y-3..=y+3{
            let q=ground::mid((i,j));let separation=gap(passenger,q);
            if !(0.75..=2.6).contains(&separation)||
                bounds_distance(q,point(b),v.w.size(b.pointer_technotypeclass))<1.||
                !march::allowed(v,(i,j),march::domain(v,rider))||
                !march::direct_to(v,truck,vector(q),None)||
                !safe(from,q,&danger)||!safe(passenger,q,&foot)||
                !ride.segment(from,q)||!ride.rad_segment(from,q)||!walk.segment(passenger,q)||!walk.rad_segment(passenger,q)||
                v.snap.s.objects.iter().any(|o|live(o)&&o.pointer_self!=truck.pointer_self&&
                    o.object_type!=6&&!o.airborne&&gap(raw(o),q)<0.75){continue}
            goals.push(q);
        }}
        goals.sort_by_cached_key(|&q|(gap(from,q).to_bits(),gap(passenger,q).to_bits(),q));
        Some((id(b),goals))
    }
    fn retry_pickup(&mut self,v:&View,truck:&Object,crew:&[&Object],io:&mut impl Native)->Result<bool>{
        let Some(&rider)=crew.first()else{return Ok(false)};
        if !self.task_orders.get(&id(rider)).is_some_and(|(f,why)|why=="boarding"&&v.f.saturating_sub(*f)>=120){
            return Ok(false)
        }
        if crew.iter().any(|m|m.transporter!=0||m.first_radio_link!=0||m.current_mission==7){return Ok(false)}
        if self.stamped(id(truck),v.f,"boarding exit",30)&&truck.current_mission==2{return Ok(true)}
        let Some((building,mut goals))=self.pickup_outlets(v,truck,rider)else{return Ok(false)};
        if goals.is_empty(){return Ok(false)}
        let leg=clearance::Leg::new(v,truck,move_code(truck),goals.iter().copied(),2.*2.6);
        let request=ManeuverQuery{probes:leg.probes,..Default::default()};
        let reply=io.query(request.clone())?;
        dispatch::validate(&request,&reply)?;
        if let Some(s)=io.refreshed(reply.frame)?.filter(|s|s.current_frame>v.f){
            if s.economy_session_id!=v.snap.s.economy_session_id{return Ok(true)}
            let Some(h)=s.houses.iter().find(|h|h.self_==v.h.self_)else{return Ok(true)};
            let mut snap=v.snap.combat_snapshot(&s);iron::block_trees(&mut snap);
            let fresh=View::build(&snap,h);
            let Some(car)=lookup(&fresh,id(truck))else{return Ok(true)};
            let Some(man)=lookup(&fresh,id(rider))else{return Ok(true)};
            if raw(car)!=raw(truck)||crew.iter().any(|m|lookup(&fresh,id(m)).is_none_or(|u|
                u.pointer_house!=h.self_||u.transporter!=0||u.first_radio_link!=0||u.current_mission==7)){return Ok(true)}
            let Some((key,valid))=self.pickup_outlets(&fresh,car,man)else{return Ok(true)};
            if key!=building{return Ok(true)}
            goals.retain(|q|valid.contains(q));
            if goals.is_empty(){return Ok(true)}
        }
        for (q,r) in request.probes.iter().zip(reply.probes){
            let (Some(p),Some(to))=(q.goal,r.waypoint)else{continue};
            let goal=(p.x,p.y);
            if !r.valid||!r.reachable||!r.distance_cells.is_finite()||r.distance_cells<0.||
                r.distance_cells>gap(raw(truck),goal)+0.75||(to.x,to.y)!=goal||!goals.contains(&goal){continue}
            if io.write(leg.order.pos(p.x,p.y),"boarding exit"){
                self.task_orders.insert(id(truck),(v.f,"boarding exit".into()));return Ok(true)
            }
            break
        }
        Ok(false)
    }
    pub(super) fn assemble_crew(&mut self,v:&View,task:&mut Team,io:&mut impl Native,testing:bool)->Result<()>{
        if task.requests.iter().any(|r|r.state==State::Lost){
            if !task.requests.iter().any(|r|matches!(r.state,State::Ordered|State::Producing)){task.close();}
            return Ok(())
        }
        if task.requests.iter().any(|r|r.state!=State::Active){return Ok(())}
        let Some(us)=task.requests.iter().map(|r|lookup(v,r.unit?).filter(|o|o.pointer_house==v.h.self_)).collect::<Option<Vec<_>>>()else{return Ok(())};
        let Some((&truck,crew))=us.split_first()else{return Ok(())};
        let mut nav=v.snap.combat_snapshot(v.snap.s);
        iron::block_trees(&mut nav);
        let world=View::build(&nav,v.h);
        if self.retry_pickup(&world,truck,crew,io)?{return Ok(())}
        if self.board(&world,truck,crew,io)?{
            if testing{io.observe(serde_json::json!({"assembled":task.name,"product":task.row.get("Product"),"chassis":id(truck),
                "crew":crew.iter().map(|u|(id(u),u.transporter)).collect::<Vec<_>>() }));}
            for u in us{self.task_orders.remove(&id(u));}
            task.close();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::directions::{campaign::fixtures::{map,state},tests::replay_setup};
    use serde_json::{json,Value};
    #[derive(Default)]
    struct Trace{pos:HashMap<u32,Pos>,toggles:Vec<(u32,u32)>,events:Vec<Value>,no_ride:bool,fail:bool,truck:u32,risk_mode:Option<u8>}
    impl Native for Trace{
        fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
            self.events.push(json!(["Q",q.probes.iter().map(|p|{let g=p.goal.unwrap();
                json!([p.unit,p.unique_id,g.x,g.y,p.max_cells])}).collect::<Vec<_>>()]));
            for (j,p) in q.probes.iter_mut().enumerate(){
                p.valid=true;p.reachable=!(self.no_ride&&p.unit==self.truck || j==0 && self.risk_mode==Some(2));p.waypoint=p.goal;
                let g=p.goal.unwrap();p.distance_cells=gap(self.pos[&p.unit],(g.x,g.y));
                if j==0 && self.risk_mode.is_some_and(|m|m&1!=0){p.distance_cells+=1.;}
            }
            q.version=1;Ok(q)
        }
        fn hold_marker(&self)->bool{true}
        fn write(&mut self,q:Order,_:&str)->bool{
            if q.op==3{assert_eq!(q.kind,2);self.toggles.push((q.actor,q.heap));}
            self.events.push(if q.op==3{json!(["D",q.actor])}else{
                json!(["W",q.actor,q.kind,[q.x,q.y],q.target,i32::from(q.z==0x484f4c44)])});
            !(self.fail&&q.kind==7)
        }
    }
    #[test]
    fn crew26_pause_and_resume(){
        use crate::brain::task_book::{example,Stage};
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        let intel=Default::default();
        let mut count=0;
        for truck in ["FV","BFRT","SHAD"]{for rider in ["GGI","E1","ENGINEER","GHOST","SNIPE"]{
            for locked in [0usize,1]{for gas in [false,true]{
                let mut s=state(&mut w,&json!({"frame":100,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
                    [100,1100,1,truck,1,7808,5248,400,900,5,0,false,false],
                    [101,1101,1,rider,1,7552,5248,100,200,5,0,false,false]]}));
                let mut t=example("Loadout",truck,(100,1100),(0,0));
                t.requests.extend(example("Loadout",rider,(101,1101),(0,0)).requests);
                let mut r=Reaction::default();
                let mut io=Trace{pos:s.objects.iter().map(|u|(u.pointer_self,raw(u))).collect(),..Default::default()};
                for f in [100,130,131,132,133,134,135,136]{
                    s.current_frame=f;
                    s.objects[locked].berserk=gas&&f<=130;
                    s.objects[locked].magnetic_motion=!gas&&f<=130;
                    s.objects[1].in_limbo=f>=133;
                    s.objects[1].transporter=if f<133{0}else if f==133{200}else{100};
                    s.objects[1].unique_id=if f==134{2101}else{1101};
                    s.objects[1].pointer_house=if f==135{2}else{1};
                    let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
                    let v=View::build(&snap,&s.houses[0]);
                    io.events.clear();
                    r.assemble_crew(&v,&mut t,&mut io,false).unwrap();
                    assert_eq!(t.stage==Stage::Done,f==136);
                    if f==131{
                        assert_eq!(io.events.len(),1);
                        let e=&io.events[0];
                        assert_eq!((&e[0],&e[1],&e[2],&e[4]),(&json!("W"),&json!(101),&json!(7),&json!(100)));
                    }else{assert!(io.events.is_empty(),"{truck} {rider} {locked} {gas} {f} {:?}",io.events);}
                }
                assert!(r.task_orders.is_empty());count+=1;
            }}
        }}
        assert_eq!(count,60);
    }
    #[test]
    fn sale23_entry_points(){
        let Some((mut w,dir))=replay_setup()else{return};
        map(&mut w,false);
        let cases:Vec<(String,i32,i32,i32,i32,Pos,u8)>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("board23-live2.json")).unwrap()).unwrap();
        let original:Vec<(String,i32,i32,i32,i32,Pos)>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("board23-live.json")).unwrap()).unwrap();
        let mut failures=BTreeMap::new();
        let h=House{self_:1,array_index:1,..Default::default()};
        let s=GameState{houses:vec![h],..Default::default()};
        let intel=crate::special::Intel::default();
        assert_eq!(cases.len(),1800);
        assert_eq!(original.len(),600);
        for mode in 0..3{
            w.ground.passable=(0..75).flat_map(|i|(0..45).filter_map(move|j|
                (mode==1||mode==2&&(i+j)%3==1).then_some((i,j)))).collect();
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            for (i,(reg,x,y,a,b,want,_))in cases.iter().filter(|x|x.6==mode).cloned().enumerate(){
                if mode==1{assert_eq!(original[i],(reg.clone(),x,y,a,b,want));}
                let truck=Object{pointer_self:13,unique_id:0xf0000000+i as u32,object_type:1,pointer_technotypeclass:w.ids[&reg],coordinates:Some(xy((a,b))),..Default::default()};
                let u=Object{pointer_self:14,unique_id:2500+i as u32,object_type:15,coordinates:Some(xy((x,y))),..Default::default()};
                let order=enter(&v,&u,&truck);
                assert_eq!((order.op,order.kind,order.seat),(7,7,1));
                assert_eq!((order.actor,order.heap,order.target,order.flag),(14,u.unique_id,13,truck.unique_id));
                if (order.x,order.y)!=want{let t=failures.entry((mode,reg)).or_insert((0,(x,y),(order.x,order.y),want));t.0+=1;}
            }
        }
        eprintln!("entry mismatches {failures:?}");
        assert!(failures.is_empty());
    }
    #[test]
    fn board24_isolated_pair_routes(){
        check_pair_routes("valley-cash-board24a","board24path","outlet24");
    }
    #[test]
    fn board24_closed_lane_beyond_rim(){
        check_pair_routes("valley-cash-retreat24a","crew24ref1","crew24path3");
    }
    fn check_pair_routes(tag:&str,frames:&str,placement:&str){
        use prost::Message;
        let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
        let out=root.join("rooms").join(tag);
        let rows=root.join("resume24").join(frames);
        let load=|n:&str|std::fs::read(out.join(n)).unwrap();
        let init=GameState::decode(&*load("initial.pb")).unwrap();
        let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
        let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&map).unwrap();
        let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
        w.refresh_specs(&out,pid,&init);
        w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
        let samples:Vec<(u32,i32,Key,Key,Vec<Value>)>=serde_json::from_slice(&std::fs::read(rows.join("frames.json")).unwrap()).unwrap();
        let data=root.join("resume24").join(placement);
        let input:Value=serde_json::from_slice(&std::fs::read(data.join("place.json")).unwrap()).unwrap();
        let before=GameState::decode(&*std::fs::read(data.join("before.pb")).unwrap()).unwrap();
        let owner=input["seat"].as_i64().unwrap() as i32;
        let ty=input["type"].as_u64().unwrap() as u32;
        let which=input["product"].as_u64().unwrap() as u32;
        let original:Vec<Pos>=serde_json::from_value(input["sites"].clone()).unwrap();
        let mut sites=original.clone();
        let intel=Default::default();
        w.refresh_fields(&before);
        let pre=Snap::new(&intel,&w,&before,&[],[0;4],0,vec![]);
        let v=View::build(&pre,before.houses.iter().find(|h|h.array_index==owner).unwrap());
        crate::brain::layout::prefer_outlets(&v,ty,&mut sites);
        eprintln!("{} in-game options, {:?} to {:?}",sites.len(),original[0],sites[0]);
        assert_ne!(sites[0],original[0]);
        let mut ordered=sites.clone();ordered.sort_unstable();
        let mut all=original.clone();all.sort_unstable();
        assert_eq!(ordered,all);
        let mut again=sites.clone();
        crate::brain::layout::prefer_outlets(&v,ty,&mut again);
        assert_eq!(again,sites);
        let mut constrained=vec![original[0]];
        crate::brain::layout::prefer_outlets(&v,ty,&mut constrained);
        assert_eq!(constrained,[original[0]]);
        let reference:Vec<(u32,Pos,usize,usize,Vec<Circle>)>=if frames=="crew24ref1"{
            let rows:Vec<_>=serde_json::from_slice(&std::fs::read(rows.join("paths.json")).unwrap()).unwrap();
            assert_eq!((rows.len(),samples.len()),(38,19));
            rows
        }else{vec![]};
        let mut got=[0;2];
        for (frame,seat,truck_key,rider_key,exits) in samples{
            let mut s=GameState::decode(&*std::fs::read(rows.join(format!("{frame}.pb"))).unwrap()).unwrap();
            assert!(exits.is_empty());
            for (mode,&pos) in [original[0],sites[0]].iter().enumerate(){
                let gun=s.objects.iter_mut().find(|o|o.unique_id==which&&o.pointer_technotypeclass==ty).unwrap();
                assert_eq!(point(gun),original[0]);
                let c=gun.coordinates.as_mut().unwrap();
                c.x+=(pos.0-original[0].0)*256;c.y+=(pos.1-original[0].1)*256;
                w.refresh_fields(&s);
                let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
                snap.troops=units::Groups::upper_bound(&s);iron::block_trees(&mut snap);
                let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==seat).unwrap());
                let truck=lookup(&v,truck_key).unwrap();let rider=lookup(&v,rider_key).unwrap();
                let mut io=Trace{pos:s.objects.iter().map(|u|(u.pointer_self,raw(u))).collect(),truck:truck.pointer_self,..Default::default()};
                let circles=threats(&v,rider);
                let path=march::detour(&v,rider,raw(truck),1.,&HashSet::new(),&[],None,4096,f64::INFINITY,|x,y|safe(x,y,&circles));
                let mut r=Reaction::default();
                assert!(!r.board(&v,truck,&[rider],&mut io).unwrap());
                let writes=io.events.iter().filter(|x|x[0]=="W").count();
                let terrain=march::detour(&v,rider,raw(truck),1.,&HashSet::new(),&[],None,4096,f64::INFINITY,|_,_|true);
                eprintln!("f{frame} {pos:?} ground {:?}, safe {:?}, nearby {:?}, probes and writes {}, orders {writes}",
                    terrain.as_ref().map(Vec::len),path.as_ref().map(Vec::len),circles.iter().filter(|&&(p,r)|gap(p,raw(truck))<r||gap(p,raw(rider))<r).collect::<Vec<_>>(),io.events.len());
                assert_eq!(terrain.is_some(),mode==1);
                if frames=="board24path"{assert_eq!(path.is_some(),mode==1);}
                else{
                    let (_,_,land,allowed,near)=reference.iter().find(|&&(f,q,..)|f==frame&&q==pos).unwrap();
                    assert_eq!(terrain.as_ref().map_or(0,Vec::len),*land);
                    assert_eq!(path.as_ref().map_or(0,Vec::len),*allowed);
                    let inside=circles.iter().copied().filter(|&(p,r)|gap(p,raw(truck))<r||gap(p,raw(rider))<r).collect::<Vec<_>>();
                    assert_eq!(&inside,near);
                    assert_eq!(writes,if *allowed>0{2}else{0});
                }
                if writes>0{got[mode]+=1;}
            }
        }
        assert_eq!(got,if frames=="board24path"{[0,5]}else{[0,18]},"no attempt to collect a tracked passenger");
    }
    #[test]
    fn board24_posture_on_wire(){
        let mut u=Object{unique_id:0xf0000001,pointer_self:41,object_type:15,..Default::default()};
        for desired in [true,false]{
            let q=Order::posture(2,&u,desired);
            assert_eq!((q.seat,q.op,q.actor,q.heap,q.kind),(2,3,41,u.unique_id,if desired{1}else{2}));
        }
        for ty in [1,2,6]{
            u.object_type=ty;
            for desired in [true,false]{assert_eq!(Order::posture(2,&u,desired).kind,0);}
        }
    }
    #[test]
    fn board24_actual_crew_missing_and_delivery_queues(){
        use crate::brain::task_book::{example,Stage};
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        let mut s=state(&mut w,&json!({"frame":10,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
            [100,1100,1,"BFRT",1,5760,6272,600,2000,5,0,false,false],
            [101,1101,1,"GGI",1,2688,640,100,400,5,0,false,false],
            [102,1102,1,"GGI",1,2688,896,100,400,5,0,false,false],
            [103,1103,1,"GGI",1,2688,1152,100,400,5,0,false,false]]}));
        let intel=Default::default();
        let make=||{
            let mut team=example("Loadout","BFRT",(100,1100),(0,0));
            for n in 101..=103{
                team.requests.extend(example("Loadout","GGI",(n,n+1000),(0,0)).requests);
            }
            team
        };
        for case in 0..=8{
            for (i,u) in s.objects.iter_mut().enumerate().skip(1){
                u.pointer_house=if case==7&&i==1{2}else{1};
                u.in_limbo=case!=0;
                u.transporter=if case==0{0}else if case==2&&i==1{200}else{100};
            }
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let mut io=Trace{pos:s.objects.iter().map(|u|(u.pointer_self,raw(u))).collect(),..Default::default()};
            let mut r=Reaction::default();
            let mut t=make();
            if case<=2{
                let full=r.board(&v,&s.objects[0],&s.objects[1..].iter().collect::<Vec<_>>(),&mut io).unwrap();
                assert_eq!(full,case==1);
                let sent:Vec<_>=io.events.iter().filter(|q|q[0]=="W").map(|q|q[1].as_u64().unwrap()).collect();
                if case==0{assert_eq!(sent,[100,101,102,103]);}
                else{assert!(sent.is_empty());}
            }
            if (3..=5).contains(&case){
                t.requests[1].state=State::Lost;
                if case==4{t.requests[2].state=State::Ordered}
                if case==5{t.requests[2].state=State::Producing}
            }
            if case==6{t.requests[1].state=State::Waiting;}
            if case==8{t.requests[1].unit=Some((101,4000));}
            for u in &s.objects{r.task_orders.insert(id(u),(10,"boarding".into()));}
            io.events.clear();
            r.assemble_crew(&v,&mut t,&mut io,false).unwrap();
            assert_eq!(t.stage==Stage::Done,matches!(case,1|3),"case {case}");
            if case!=0{assert!(io.events.is_empty());}
            if case==1{assert!(r.task_orders.is_empty());}
            if matches!(case,4|5){
                t.requests[2].state=State::Active;
                r.assemble_crew(&v,&mut t,&mut io,false).unwrap();
                assert_eq!(t.stage,Stage::Done);
                assert!(io.events.is_empty());
            }
        }
    }
    #[test]
    fn board24_threats_and_safe_prefixes(){
        let Some((mut w,dir))=replay_setup()else{return};
        map(&mut w,false);
        let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("resume24/board24-risk1.json")).unwrap()).unwrap();
        let mut count=0;let mut errors=0;let mut calls=0;
        for (i,row) in rows.iter().enumerate(){
            let s=state(&mut w,row);
            w.trees=serde_json::from_value(row["trees"].clone()).unwrap();
            let intel=Default::default();
            let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            snap.troops=units::Groups::upper_bound(&s);iron::block_trees(&mut snap);
            let v=View::build(&snap,&s.houses[0]);
            let mut r=Reaction::default();
            let truck=&s.objects[0];let crew:Vec<_>=s.objects[1..s.objects.len()-1].iter().collect();
            let mode=row["mode"].as_u64().unwrap()as u8;
            if mode&2!=0{r.active.insert(id(crew[0]));}
            let mut io=Trace{pos:s.objects.iter().map(|u|(u.pointer_self,raw(u))).collect(),truck:truck.pointer_self,risk_mode:Some(mode),..Default::default()};
            let result=r.board(&v,truck,&crew,&mut io).unwrap();
            let circles:Vec<_>=s.objects[..s.objects.len()-1].iter().map(|u|threats(&v,u).len()).collect();
            let expected=row["calls"].as_array().unwrap();
            calls+=expected.len();
            if result!=row["full"]||*expected!=io.events||json!(circles)!=row["circles"]{
                if errors<6{
                    let k=io.events.iter().zip(expected).take_while(|(x,y)|x==y).count();
                    eprintln!("case {i} {} mode {mode} {circles:?}/{} diff {k} {} expected {}",row["product"],row["circles"],json!(io.events.get(k)),json!(expected.get(k)));
                }
                errors+=1;
            }
            count+=1;
        }
        assert_eq!((count,calls,errors),(480,1512,0));
    }
    #[test]
    fn load23_board_continuous(){
        let Some((mut w,dir))=replay_setup()else{return};
        map(&mut w,false);
        let data:Vec<Vec<Value>>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("board23-input.json")).unwrap()).unwrap();
        let(mut frames,mut errors,mut calls)=(0,0,0);
        let mut toggle_count=0;
        for(i,episode)in data.iter().enumerate(){
            let mut r=Reaction::default();
            for(j,row)in episode.iter().enumerate(){
                let mut s=state(&mut w,row);
                w.trees=serde_json::from_value(row["trees"].clone()).unwrap();
                for(k,u)in s.objects.iter_mut().enumerate(){u.transporter=row["units"][k][13].as_u64().unwrap()as u32;}
                let intel=crate::special::Intel::default();
                let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
                snap.troops=units::Groups::upper_bound(&s);iron::block_trees(&mut snap);
                let v=View::build(&snap,&s.houses[0]);
                r.active.clear();r.task_exits.clear();
                let truck=&s.objects[0];let crew:Vec<_>=s.objects[1..].iter().collect();
                if row["egress"]==true{r.task_exits.insert(id(truck),Default::default());}
                if row["reactive"]==true{r.active.insert(id(crew[0]));}
                let mut io=Trace{pos:s.objects.iter().map(|u|(u.pointer_self,raw(u))).collect(),truck:truck.pointer_self,no_ride:i&8!=0&&j==1,fail:i&4!=0&&j==3,..Default::default()};
                let result=r.board(&v,truck,&crew,&mut io).unwrap();
                for &(ptr,uid) in &io.toggles{
                    let passenger=crew.iter().find(|u|u.pointer_self==ptr).unwrap();
                    assert!(passenger.deployed && uid!=0 && uid==passenger.unique_id,"stand-up must address the same rider, got {uid}, expected {}",passenger.unique_id);
                    toggle_count+=1;
                }
                let expect=row["calls"].as_array().unwrap();
                if result!=row["full"]||*expect!=io.events{
                    if errors<10{
                        let k=io.events.iter().zip(expect).take_while(|(a,b)|a==b).count();
                        eprintln!("{} {} f{} full {result} vs {} at {k}: {} vs {}",row["product"],i,v.f,row["full"],json!(io.events.get(k)),json!(expect.get(k)));
                    }
                    errors+=1;
                }
                frames+=1;calls+=expect.len();
            }
        }
        eprintln!("{frames} frames {calls} probes/orders {errors} mismatches");
        assert_eq!((frames,calls,errors),(1248,1190,0));
        assert!(toggle_count>0);eprintln!("{toggle_count} stand-up identities matched");
    }
}
