use super::*;
use super::super::coordination::tests::{map,state};
use crate::{brain::directions::tests::replay_setup,special::Feed};
use serde_json::{Value,json};
use std::io::Read;
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
// The isolated commander used zero as the optional target ID for Enter.
// Preserve its actor, mission, coordinates and receiver, then require both
// identities from that tick's published objects in the native request.
pub(super) fn bound_entries(legacy:&Value,s:&GameState)->Value{
    let mut rows=legacy.clone();
    let uid=|addr:&Value|s.objects.iter().find(|o|*addr==o.pointer_self).unwrap().unique_id;
    for item in rows.as_array_mut().unwrap().iter_mut().filter(|r|r[1]==7){
        assert_eq!(item.as_array().unwrap().len(),6);
        assert_eq!(item[5],0);
        let actor=uid(&item[0]);let receiver=uid(&item[4]);
        assert_ne!(actor,0);assert_ne!(receiver,0);
        item[5]=json!(receiver);item.as_array_mut().unwrap().push(json!(actor));
    }
    rows
}
#[derive(Default)]
struct Sim{fail:String,writes:Vec<Value>,probes:Vec<Value>}
impl Native for Sim{
    fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
        let ok=self.fail!="probe"&&(self.fail!="first"||!self.probes.is_empty());
        let mut row=vec![];
        for p in &mut q.probes{
            let c=p.goal.unwrap();
            row.push(json!([p.unit,p.unique_id,p.owner,c.x,c.y,p.max_cells]));
            p.waypoint=p.goal;p.reachable=ok;p.valid=ok;
        }
        self.probes.push(Value::Array(row));
        q.version=1;Ok(q)
    }
    fn write(&mut self,q:Order,_why:&str)->bool{
        self.writes.push(if q.kind==7{json!([q.actor,q.kind,q.x,q.y,q.target,q.flag,q.heap])}
            else{json!([q.actor,q.kind,q.x,q.y,q.target,q.flag])});self.fail!="send"
    }
    fn hold_marker(&self)->bool{true}
}
#[test]
fn ore_escape_end_only_after_last_danger_and_matching_control(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let mut s=state(&mut w,&json!({"houses":[[100,3,false,8]],"frame":55310,"units":[
        [201,1268391,100,"CMIN",1,7808,6528,968,1400,10,0,false,true],
        [202,1267082,100,"HARV",1,8064,6528,988,1400,10,0,false,true],
        [203,1267085,100,"MTNK",1,8320,6528,400,700,5,0,false,false]
    ]}));
    #[derive(Default)]
    struct Bus{sent:Vec<Order>,full:bool}
    impl Native for Bus{
        fn query(&mut self,_q:ManeuverQuery)->Result<ManeuverQuery>{unreachable!()}
        fn write(&mut self,q:Order,_why:&str)->bool{if self.full{return false}self.sent.push(q);true}
        fn hold_marker(&self)->bool{true}
        fn ore_escape(&self)->bool{true}
    }
    let mut rx=Reaction::default();
    let mut bus=Bus::default();
    let intel=Default::default();
    let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
    let h=&s.houses[0];
    let v=View::build(&snap,h);
    let car=&s.objects[0];
    let q=Order::unit(3,car,0x77).pos(9000,8192);
    bus.full=true;
    assert!(!rx.send_task(&v,car,&mut bus,q,"enemy iron escape"));
    assert!(rx.ore_escapes.is_empty());
    bus.full=false;
    for (i,why) in [(0,"cancel unsafe task move"),(0,"enemy iron escape"),(1,"superweapon escape"),
                    (2,"enemy iron escape"),(0,"stand guard")]{
        let u=&s.objects[i];
        assert!(rx.send_task(&v,u,&mut bus,Order::unit(3,u,0x77).pos(9000,8192),why));
    }
    let token=ORE_ESCAPE_TAG|55310;
    assert_eq!(bus.sent.iter().map(|o|o.flag).collect::<Vec<_>>(),[token,token,token,0,0]);
    assert_eq!(rx.ore_escapes.len(),2);
    rx.active.insert(id(car));
    bus.full=true;
    rx.finish_ore_escapes(&snap,h,&mut bus);
    assert_eq!(rx.ore_escapes.len(),2);
    bus.full=false;
    rx.finish_ore_escapes(&snap,h,&mut bus);
    assert_eq!(bus.sent.len(),6);
    let q=bus.sent[5];
    assert_eq!((q.seat,q.heap,q.actor,q.kind,q.flag,q.target),(3,1267082,202,ORE_ESCAPE_END,token,0));
    rx.active.clear();
    s.objects[0].berserk=true;
    s.current_frame+=15;
    let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
    rx.finish_ore_escapes(&snap,&s.houses[0],&mut bus);
    assert_eq!(bus.sent.len(),6);
    s.objects[0].berserk=false;
    s.current_frame+=15;
    let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
    rx.finish_ore_escapes(&snap,&s.houses[0],&mut bus);
    rx.finish_ore_escapes(&snap,&s.houses[0],&mut bus);
    assert_eq!(bus.sent.len(),7);
    assert_eq!((bus.sent[6].heap,bus.sent[6].flag),(1268391,token));
    let v=View::build(&snap,&s.houses[0]);
    assert!(rx.send_task(&v,&s.objects[0],&mut bus,Order::unit(3,&s.objects[0],0x77),"enemy iron escape"));
    assert_ne!(bus.sent[7].flag,token);
    for (owner,newid)in[(100,1268392),(303,1268391)]{
        rx.ore_escapes.insert((201,1268391),token);
        s.objects[0].pointer_house=owner;s.objects[0].unique_id=newid;
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        rx.finish_ore_escapes(&snap,&s.houses[0],&mut bus);
        assert!(rx.ore_escapes.is_empty());
        assert_eq!(bus.sent.len(),8);
    }
}
#[test]
fn special_frame_and_safety(){
    let raw=br#"{"frame":700,"pid":112,"units":[[21,157,3,32]],"hazards":[[4,2,25,257,1009,5.5,800]]}"#;
    let info=Feed::decode(850,112,raw).unwrap();
    assert_eq!(info.shield_time[&(21,157)],32);
    assert_eq!(info.hazards[0],(2,257,1009,5.5,800));
    assert!(Feed::decode(851,112,raw).is_none());
    assert!(Feed::decode(701,113,raw).is_none());
    assert!(!safe((512,0),(-1536,0),&[((0,0),5.)]));
    assert!(safe((512,0),(1536,0),&[((0,0),5.)]));
}
#[test]
fn special_reaction_series(){
    let Some((mut w,dir))=replay_setup()else{return};
    let file=std::fs::File::open(dir.parent().unwrap().join("reactions.json.gz")).unwrap();
    let mut values=Vec::new();
    flate2::read::GzDecoder::new(file).read_to_end(&mut values).unwrap();
    let series:Vec<Vec<Value>>=serde_json::from_slice(&values).unwrap();
    map(&mut w,false);
    let mut issues=BTreeMap::new();
    let mut count=[0usize;6];
    for (i,steps) in series.iter().enumerate(){
        let mut emergency=Reaction::default();count[0]+=1;
        for (j,row) in steps.iter().enumerate(){
            count[1]+=1;
            let mut s=state(&mut w,row);
            s.houses[0].faction=dec(&row["seat"]);
            let setting=if row["case"]=="disabled"{"no"}else{"yes"};
            w.cfg.special.get_mut("Settings").unwrap().insert("ReactiveParasite".into(),setting.into());
            for (u,a) in s.objects.iter_mut().zip(row["extra"].as_array().unwrap()){
                u.parasite_eating_me=dec(&a[0]);u.in_limbo=dec(&a[1]);u.on_map=!u.in_limbo;u.transporter=dec(&a[2]);
                w.types.get_mut(&u.pointer_technotypeclass).unwrap().strength=dec(&a[3]);
            }
            if !row["dest"].is_null(){s.objects[0].destination=Some(xy(dec(&row["dest"])));s.objects[0].current_mission=2;}
            let mut native=row["native"].clone();
            native["pid"]=json!(1234);native["frame"]=row["frame"].clone();
            let intel=Feed::decode(s.current_frame,1234,&serde_json::to_vec(&native).unwrap()).unwrap();
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let mut ops=missions::Operations::default();
            for (ptr,_) in dec::<Vec<Key>>(&row["members"]){ops.claim(snap.index[&ptr],9999);}
            if j==0{emergency.session=Some((s.economy_session_id,v.h.self_));emergency.repairs=dec::<Vec<(Key,Key)>>(&row["repairs"]).into_iter().collect();}
            let mut io=Sim{fail:dec(&row["fail"]),..Default::default()};
            emergency.plan(&v,&ops,&mut Default::default(),&mut Plan::default());
            emergency.flush(&v,&mut io).unwrap();
            count[2]+=io.probes.len();count[3]+=io.writes.len();count[4]+=io.writes.iter().filter(|x|x[1]==117).count();
            count[5]+=io.writes.iter().filter(|x|x[1]==7).count();
            let mut active=emergency.active.iter().copied().collect::<Vec<_>>();active.sort();
            let mut fixed=emergency.repairs.iter().collect::<Vec<_>>();fixed.sort();
            let mut stamps=emergency.task_orders.iter().collect::<Vec<_>>();stamps.sort();
            let mut reference=row.clone();reference["writes"]=bound_entries(&row["writes"],&s);
            let mut failed=|k:&str,got:Value|{
                if got!=reference[k]{
                    let n=issues.entry(format!("{}/{}",row["case"],k)).or_insert(0);
                    if *n<3{println!("case {i} tick {j} {} {} {} got {got} expected {}",row["case"],row["fail"],k,reference[k]);}
                    *n+=1;
                }
            };
            failed("writes",json!(io.writes));failed("probes",json!(io.probes));failed("reactive",json!(active));
            failed("repair",json!(fixed));failed("stamps",json!(stamps));
            let rates:Vec<(Key,(u32,i32,f64))>=dec(&row["health"]);
            if rates.len()!=emergency.health.len()||rates.iter().any(|(k,(f,h,r))|
                emergency.health.get(k).is_none_or(|&(a,b,c)|a!=*f||b!=*h||(c-r).abs()>1e-10)){
                failed("health",json!(emergency.health.iter().collect::<Vec<_>>()));
            }
        }
    }
    println!("episodes views probes writes guarded enter {count:?} errors {issues:?}");
    assert!(issues.is_empty());
}

#[test]
fn attached_drone_near_armor(){
    use prost::Message;
    let Ok(root)=std::env::var("NX_EVIDENCE")else{return};
    let room=Path::new(&root).join("rooms/heck-infect-before");
    let read=|file:&str|std::fs::read(room.join(file)).unwrap();
    let inputs:Vec<Value>=serde_json::from_slice(&read("infection-oracle.json")).unwrap();
    let terrain=NavalMapQuery::decode(&*read("map.pb")).unwrap();
    let t=GameState::decode(&*read("initial.pb")).unwrap();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&t,&terrain).unwrap();
    let meta=read("nx_building_specs.txt");
    let pid=std::str::from_utf8(meta.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&room,pid,&t);
    let intel=Default::default();
    let mut emergency=Reaction::default();let mut total=[0;5];let mut wrong=0;
    for r in inputs{
        let s=GameState::decode(&*read(&format!("infection-frames/{}.pb",r["frame"]))).unwrap();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==1).unwrap());
        let mut p=Plan::default();
        let mut io=Sim::default();
        emergency.plan(&v,&missions::Operations::default(),&mut Default::default(),&mut p);
        emergency.flush(&v,&mut io).unwrap();
        let mut active=emergency.active.iter().copied().collect::<Vec<_>>();active.sort();
        if json!(active)!=r["reactive"]||json!(io.writes)!=bound_entries(&r["writes"],&s)||json!(io.probes)!=r["probes"]{
            println!("{} got {:?} {} {} expected {r}",v.f,active,json!(io.writes),json!(io.probes));wrong+=1;
        }
        total[0]+=1;total[1]+=active.len();total[2]+=io.probes.len();total[3]+=io.writes.len();total[4]+=io.writes.iter().filter(|x|x[1]==117).count();
    }
    println!("replayed views, claims, probes, writes, friendly shots {total:?}, mismatches {wrong}");
    assert_eq!(total[4],25);assert_eq!(wrong,0);
}

#[test]
fn depot_admission_outlives_infection(){
    use prost::Message;
    let Ok(root)=std::env::var("NX_EVIDENCE")else{return};
    let room=Path::new(&root).join("rooms/heck-service-free");
    let read=|file:&str|std::fs::read(room.join(file)).unwrap();
    let inputs:Vec<Value>=serde_json::from_slice(&read("infection-oracle.json")).unwrap();
    let terrain=NavalMapQuery::decode(&*read("map.pb")).unwrap();
    let t=GameState::decode(&*read("initial.pb")).unwrap();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&t,&terrain).unwrap();
    let meta=read("nx_building_specs.txt");
    let pid=std::str::from_utf8(meta.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&room,pid,&t);
    let mut emergency=Reaction::default();let mut protected=vec![];let mut checked=0;
    for r in inputs{
        let s=GameState::decode(&*read(&format!("infection-frames/{}.pb",r["frame"]))).unwrap();
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==1).unwrap());
        let mut io=Sim::default();
        let mut plan=Plan::default();
        emergency.plan(&v,&missions::Operations::default(),&mut Default::default(),&mut plan);
        emergency.flush(&v,&mut io).unwrap();
        let u=s.objects.iter().find(|u|u.unique_id==1073171).unwrap();
        checked+=1;
        if v.f==103{
            assert_eq!(r["writes"][1][1],0x75);
            assert_eq!(r["depot"][1][4],"inf");
            assert!(io.writes.is_empty());
            assert!(emergency.repairs.contains_key(&id(u)));
            assert!(emergency.docking.contains_key(&id(u)));
        }else{assert_eq!(json!(io.writes),bound_entries(&r["writes"],&s),"f{}",v.f);}
        if (24..356).contains(&v.f){
            assert!(emergency.owns(u),"lost while being serviced f{}",v.f);
            assert!(plan.cancel_moves.contains(&u.pointer_self));
            protected.push((v.f,u.health));
        }else{
            assert!(!emergency.owns(u),"failed to release f{}",v.f);
            assert!(!emergency.repairs.contains_key(&id(u)));
        }
    }
    println!("{checked} ticks; admission until full {protected:?}");assert_eq!(checked,88);
}

#[test]
fn full_tank_native_exit_not_canceled(){
    use prost::Message;
    let Ok(root)=std::env::var("NX_EVIDENCE")else{return};
    let room=Path::new(&root).join("rooms/heck-service-return");
    let read=|file:&str|std::fs::read(room.join(file)).unwrap();
    let inputs:Vec<Value>=serde_json::from_slice(&read("infection-oracle.json")).unwrap();
    let terrain=NavalMapQuery::decode(&*read("map.pb")).unwrap();
    let t=GameState::decode(&*read("initial.pb")).unwrap();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&t,&terrain).unwrap();
    let meta=read("nx_building_specs.txt");
    let pid=std::str::from_utf8(meta.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&room,pid,&t);
    let mut emergency=Reaction::default();let mut exits=clearance::Exits::default();
    let ops=missions::Operations::default();let mut found=false;
    for r in inputs{
        let mut s=GameState::decode(&*read(&format!("infection-frames/{}.pb",r["frame"]))).unwrap();
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==1).unwrap());
        let u=s.objects.iter().find(|u|u.unique_id==1073171).unwrap();
        let mut p=Plan::default();let mut io=Sim::default();
        emergency.plan(&v,&ops,&mut Default::default(),&mut p);
        emergency.handoff(&v,&mut exits);
        emergency.flush(&v,&mut io).unwrap();
        exits.inspect(&v,&mut p,&HashMap::new(),&ops);
        if v.f<372{continue}
        assert_eq!(v.f,372);
        assert!(!emergency.owns(u));
        assert!(exits.claimed(u));
        assert!(p.legs.iter().all(|leg|leg.order.actor!=u.pointer_self));
        let mut out=Actions::from([(u.pointer_self,Action::direct(Purpose::Guard,Step::Hold,0,"await minimum:no reachable guard point"))]);
        Director::default().exits(&v,&exits,&p.legs,&mut out);
        assert!(!out.contains_key(&u.pointer_self));
        let u=s.objects.iter_mut().find(|u|u.unique_id==1073171).unwrap();
        let end=u.destination.take().unwrap();
        assert_eq!((end.x,end.y),(26496,31616));
        u.coordinates=Some(end);u.current_mission=5;
        s.current_frame+=20;
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==1).unwrap());
        exits.inspect(&v,&mut Plan::default(),&HashMap::new(),&ops);
        assert!(!exits.claimed(s.objects.iter().find(|u|u.unique_id==1073171).unwrap()));
        found=true;break
    }
    assert!(found);
}


#[test]
fn active_egress_precedes_prepared_task_moves_only_for_the_same_identity(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let s=state(&mut w,&json!({"houses":[[100,3,false,8]],"frame":23146,"units":[
        [201,1270896,100,"FV",1,7808,6528,200,600,2,0,false,false],
        [202,1270897,100,"FV",1,8064,6528,200,600,2,0,false,false]
    ]}));
    let intel=Default::default();let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
    let v=View::build(&snap,&s.houses[0]);
    let u=&s.objects[0];let other=&s.objects[1];
    let mut rx=Reaction::default();
    let mut bus=Sim::default();
    let start=raw(u);
    let stop=Order::unit(3,u,0x77).pos(start.0,start.1);
    let prepared=|u:&Object,why|{
        let p=ManeuverProbe{unit:u.pointer_self,unique_id:u.unique_id,owner:u.pointer_house,
            goal:Some(xy((8832,6528))),max_cells:32.,..Default::default()};
        let trip=Trip{stop:0.,paths:vec![p],alternatives:vec![],circles:vec![]};
        Task{key:id(u),order:Order::unit(3,u,0x77),why,trip:Some(trip),stamp:true}
    };
    rx.active.insert(id(u));
    rx.emit(u,stop,"cancel unsafe task move",false);
    rx.work.push(prepared(u,"enemy iron escape"));
    rx.work.push(prepared(other,"superweapon escape"));
    rx.emit(u,Order::unit(3,u,13),"wait for repair IFV",false);
    rx.task_exits.insert(id(u),Default::default());
    rx.flush(&v,&mut bus).unwrap();
    assert_eq!(bus.probes.len(),1);
    assert_eq!(bus.writes,vec![json!([202,119,8832,6528,0,0]),json!([201,13,0,0,0,0])]);
    assert!(rx.active.contains(&id(u))&&!rx.task_orders.contains_key(&id(u)));
    assert!(rx.task_orders.contains_key(&id(other))&&rx.work.is_empty());
    for stale in [true,false]{
        rx.task_exits.clear();
        if stale{rx.task_exits.insert((201,1270895),Default::default());}
        rx.work.push(prepared(u,"enemy iron escape"));
        let mut bus=Sim::default();
        rx.flush(&v,&mut bus).unwrap();
        assert_eq!(bus.writes,vec![json!([201,119,8832,6528,0,0])]);
        assert!(rx.task_orders.contains_key(&id(u)));
    }
}

#[test]
fn escape_abandons_only_confirmed_gone_units_and_keeps_other_orders(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let s=state(&mut w,&json!({"houses":[[100,3,false,8]],"frame":23146,"units":[
        [201,1270896,100,"FV",1,7808,6528,200,600,2,0,false,false],
        [202,1270897,100,"FV",1,8064,6528,200,600,2,0,false,false]
    ]}));
    let intel=Default::default();let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
    let v=View::build(&snap,&s.houses[0]);
    let u=&s.objects[0];let other=&s.objects[1];
    struct Trace{
        sent:Vec<u32>,probes:Vec<u32>,gone:bool,valid:bool,current:Option<GameState>,
    }
    impl Native for Trace {
        fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
            let first=self.probes.is_empty();
            self.probes.push(q.probes[0].unique_id);
            for p in &mut q.probes{
                p.waypoint=p.goal;p.reachable=!first;p.valid=!first||self.valid;
            }
            q.frame=23147;q.version=1;
            Ok(q)
        }
        fn write(&mut self,q:Order,_why:&str)->bool{self.sent.push(q.heap);true}
        fn refreshed(&mut self,_f:u32)->Result<Option<GameState>>{Ok(self.current.clone())}
        fn hold_marker(&self)->bool{true}
        fn stop_actor_gone(&self,q:Order)->bool{self.gone&&q.actor==201&&q.heap==1270896}
    }
    for i in 0..10 {
        let gone=i!=0;
        let valid=i==1;
        let mut now=s.clone();
        now.current_frame=23148;
        if i==2{now.current_frame=23146;}
        if i==3{now.economy_session_id=now.economy_session_id.wrapping_add(1);}
        if i==4{now.houses[0].self_+=1;}
        if i==5{now.objects[0].pointer_house=999;}
        if i==6{now.objects[0].in_limbo=true;}
        if i==7{now.objects[0].unique_id+=10;}
        if i!=5 && i!=6 && i!=7 {now.objects.remove(0);}
        let current=(i!=8).then_some(now);
        let mut rx=Reaction::default();
        let mut trace=Trace{sent:vec![],probes:vec![],gone,valid,current};
        rx.emit(u,Order::unit(3,u,0x77).pos(7808,6528),"cancel unsafe task move",false);
        for actor in [u,other]{
            let p=ManeuverProbe{unit:actor.pointer_self,unique_id:actor.unique_id,owner:actor.pointer_house,
                goal:Some(xy((8832,6528))),max_cells:32.,..Default::default()};
            let trip=Trip{stop:0.,paths:vec![p],alternatives:vec![vector((7808,7808))],circles:vec![]};
            rx.work.push(Task{key:id(actor),order:Order::unit(3,actor,0x77),why:"enemy iron escape",trip:Some(trip),stamp:true});
        }
        rx.flush(&v,&mut trace).unwrap();
        let removed=matches!(i,7|9);
        let expected=if removed{vec![1270896,1270897]}else{vec![1270896,1270896,1270897]};
        assert_eq!(trace.probes,expected);
        assert_eq!(trace.sent,expected);
        assert_eq!(rx.task_orders.contains_key(&id(u)),!removed);
        assert!(rx.task_orders.contains_key(&id(other)));
    }
}
