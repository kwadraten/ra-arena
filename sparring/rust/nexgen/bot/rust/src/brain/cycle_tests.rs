use super::*;
use crate::brain::directions::{tests::replay_setup,fixtures::map};
use serde_json::{Value,json};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
fn data(dir:&std::path::Path)->Value{
    serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("task-cycles.json")).unwrap()).unwrap()
}
fn game()->GameState{
    GameState{economy_session_id:1,current_frame:30,tech_level:10,
        houses:vec![House{self_:1,array_index:1,type_array_index:6,faction:"Arabs".into(),..Default::default()}],..Default::default()}
}
#[test]
fn chrono26_schedules_and_receipts(){
 use prost::Message;
 use std::{fs,path::Path,time::Instant};
 let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
 let room=root.join("rooms/valley-cash-gas25a");
 let dir=root.join("chrono26_cases");
 let load=|name:&str|fs::read(room.join(name)).unwrap();
 let init=GameState::decode(&*load("initial.pb")).unwrap();
 let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
                      &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
 let meta=load("nx_building_specs.txt");
 let pid=std::str::from_utf8(meta.split(|&b|b==9).nth(2).unwrap()).unwrap().parse().unwrap();
 w.refresh_specs(&room,pid,&init);
 let read=|name:&str|->Value{serde_json::from_slice(&fs::read(dir.join(name)).unwrap()).unwrap()};
 let agenda=read("agenda.json");let q=&agenda["frames"];
 let cases:Vec<[i32;5]>=dec(&read("cases.json"));
 let verified=read("verified.json");
 let bytes=fs::read(dir.join("three.bin")).unwrap();let mut raw=&bytes[..];let mut states=vec![];
 while !raw.is_empty(){
  let n=u32::from_le_bytes(raw[..4].try_into().unwrap())as usize;
  states.push(GameState::decode(&raw[4..4+n]).unwrap());raw=&raw[4+n..];
 }
 assert_eq!(states.len(),18);
 let intel=crate::special::Intel::default();
 let mut out=vec![];let mut histories=vec![];
 let mut checks=0;
 for j in 0..60{
  w.listener.update_tasks(&dir.join("hot").join(j.to_string()),&mut w.cfg);
  let row=partitions(&w,"Alliance")["ChronoTeam"].clone();
  assert_eq!(json!(row),agenda["cfg"][j as usize]["row"]);
  for ex in agenda["cases"].as_array().unwrap().iter().filter(|ex|ex["cfg"]==j){
   let i:usize=dec(&ex["i"]);
   let mut s=states[i].clone();s.economy_session_id=dec(&ex["session"]);
   let h=&s.houses[0];let mut b=Brain::new(h.array_index,h.self_);
   let mut t=Task::new("ChronoTeam".into(),row.clone());
   t.attempt=dec(&ex["attempt"]);
   t.stage=match ex["stage"].as_str().unwrap(){
    "done"=>Stage::Done,"scheduled"=>Stage::Scheduled,"new"=>Stage::New,_=>unreachable!()
   };
   if t.stage!=Stage::New{t.due=Some(502);}
   b.tasks.tasks.insert(t.name.clone(),t);
   let mut history=vec![];
   for step in ex["steps"].as_array().unwrap(){
    let f=dec(&step["f"]);s.current_frame=f;
    let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    let v=View::build(&snap,&s.houses[0]);
    if step["pending"]==true{b.tasks.awaiting.insert(1,(0,0,f,Instant::now()));}else{b.tasks.awaiting.clear();}
    let err=b.tasks.schedule(&v,dec(&q[i]["expect"]["waiting"])).err().map(|e|e.to_string());
    let t=&b.tasks.tasks["ChronoTeam"];
    let observed=json!({"f":f,"pending":!b.tasks.awaiting.is_empty(),"stage":format!("{:?}",t.stage).to_lowercase(),
       "due":t.due.map_or(-1,i64::from),"attempt":t.attempt,"requests":t.requests.iter().map(|x|&x.reg).collect::<Vec<_>>(),
       "error":err.as_deref().and_then(|e|e.split_whitespace().next())});
    let mut expected=step.clone();expected["error"]=step["error"][0].clone();
    assert_eq!(observed,expected,"schedule {} f{f}",histories.len());
    history.push(observed);checks+=1;
   }
   histories.push(history);
  }
  for &[_id,i,session,at,code] in cases.iter().filter(|a|a[0]==j){
   let idx=i as usize;let mut s=states[idx].clone();let f=502;
   s.current_frame=f;s.economy_session_id=session as u64;
   let h=&s.houses[0];
   let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
   let v=View::build(&snap,h);let mut b=Brain::new(h.array_index,h.self_);
   b.mining.target=serde_json::from_value(q[idx]["target"].clone()).unwrap();
   b.choose_units(&v,crate::brain::production::Intent::Normal);
   assert_eq!(b.waiting_miner,q[idx]["expect"]["waiting"]);
   b.production=Default::default();
   let mut t=Task::new("ChronoTeam".into(),row.clone());t.stage=Stage::Scheduled;t.due=Some(f);
   b.tasks.tasks.insert(t.name.clone(),t);
   let mut p=Plan::default();let mut busy=b.busy_queues(&v);
   b.order_tasks(&v,&mut p,&mut busy);
   if p.schedule_error.is_none(){b.submit_units(&v,&mut p,&busy);}
   let mut wire=std::collections::VecDeque::new();let mut sent=vec![];
   for order in p.orders{
    assert_eq!(order.op,1);
    if b.task_deferred(order.target){b.hold_partner(order,Instant::now());continue}
    b.sent(order,f);wire.push_back(order);
   }
   while let Some(order)=wire.pop_front(){
    let reply=if sent.len()==at as usize{code}else{0};
    sent.push(json!([w.types[&order.target].reg_id,reply]));
    let r=Receipt{order,frame:f,status:if reply==0{1}else{2},code:reply,age:0.};
    let partner=b.partner(&w,&r);b.ack(f,&r,&w);
    if let Some((other,_))=partner{b.sent(other,f);wire.push_back(other);}
   }
   let t=&b.tasks.tasks["ChronoTeam"];
   let mut requests=vec![];let mut reserved=vec![];
   if t.stage==Stage::Active{
    for r in &t.requests{
     requests.push(json!([r.reg,format!("{:?}",r.state).to_lowercase()]));
     if matches!(r.state,State::Ordered|State::Producing){reserved.push(&r.reg);}
    }
   }
   reserved.sort();
   let mut budget=b.production.budget.iter().filter_map(|q|q.first().map(|v|&v.reg)).collect::<Vec<_>>();budget.sort();
   let observed=json!({"sent":sent,"stage":format!("{:?}",t.stage).to_lowercase(),
      "requests":requests,"reserved":reserved,"budget":budget,
      "error":p.schedule_error.as_deref().and_then(|e|e.split_whitespace().next())});
   let mut expected=verified[out.len()].clone();expected["error"]=verified[out.len()]["error"][0].clone();
   assert_eq!(observed,expected,"delivery {}",out.len());
   out.push(observed);
  }
 }
 assert_eq!((histories.len(),checks,out.len()),(2654,15924,2220));
 if let Some(path)=std::env::var_os("NX_CHRONO26_RESULTS"){
  serde_json::to_writer(fs::File::create_new(path).unwrap(),&json!({"schedules":histories,"receipts":out})).unwrap();
 }
}
#[test]
fn scheduled_task_clock(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let intel=crate::special::Intel::default();let mut s=game();let mut count=0;
    let data=data(&dir);
    for entry in data[0].as_array().unwrap(){
        let name:String=dec(&entry[0]);
        let mut book=Book::default();
        book.tasks.insert(name.clone(),Task::new(name.clone(),dec(&entry[1])));
        book.survey.teams=vec![vec![1,3]];
        for tick in entry[2].as_array().unwrap(){
            s.current_frame=dec(&tick[0]);book.opening=dec(&tick[1]);book.survey.ready=dec(&tick[2]);
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            book.schedule(&v,false).unwrap();
            let t=&book.tasks[0];
            assert_eq!(json!([format!("{:?}",t.stage).to_lowercase(),t.due,t.attempt]),json!([tick[3],tick[4],tick[5]]),"{} at {tick}",entry[1]);
            count+=1;
        }
    }
    eprintln!("{} schedules {count} observations",data[0].as_array().unwrap().len());
    assert_eq!(count,12528);
}
#[test]
fn scheduled_task_identity(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let intel=crate::special::Intel::default();
    let data=data(&dir);
    let mut count=0;let mut errors=BTreeMap::new();
    for episode in data[1].as_array().unwrap(){
        let mut s=game();
        let reg=episode[1].as_str().unwrap();
        let product=w.ids[reg];
        let mut ops=missions::Operations::default();
        let mut book=Book::default();
        for (j,row) in episode[3].as_array().unwrap().iter().enumerate(){
            s.current_frame=dec(&row["frame"]);
            s.objects=dec::<Vec<(u32,u32,u32,i32,bool)>>(&row["objects"]).into_iter().map(|(p,n,h,hp,inside)|
                Object{pointer_self:p,unique_id:n,pointer_house:h,health:hp,in_limbo:inside,on_map:!inside,
                pointer_technotypeclass:product,object_type:if reg=="DRON"{1}else{15},..Default::default()}).collect();
            s.factories=dec::<Vec<Key>>(&row["factory"]).into_iter().map(|(owner,object)|Factory{owner,object,..Default::default()}).collect();
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);let v=View::build(&snap,&s.houses[0]);
            if j==0{
                book.refresh(&v,&mut ops);book.tasks.clear();
                let mut task=Task::new("Cycle".into(),Row::from([("Unit".into(),reg.into()),("Action".into(),dec(&episode[0]))]));
                task.stage=Stage::Active;task.requests.push(Request::new(reg,None));book.tasks.insert(task.name.clone(),task);
            }
            if j==0||episode[2]=="timeout"&&j==4{
                book.proposed.insert(product,(0,0,s.objects.iter().map(id).collect()));book.sent(product,v.f);
            }
            if j==1{book.test_ack(product,episode[2]!="reject");}
            book.refresh(&v,&mut ops);
            let t=&book.tasks[0];let r=&t.requests[0];
            let mut held=ops.members.iter().copied().collect::<Vec<_>>();held.sort();
            let done=t.stage==Stage::Done;
            let pending=matches!(r.state,State::Ordered|State::Producing)&&!done;
            let got=json!([done,held,pending,r.unit,format!("{:?}",r.state).to_lowercase()]);
            let want=json!([row["done"],row["held"],row["waiting"],row["key"],row["state"]]);
            if got!=want{
                let n=errors.entry(format!("{}/{}",episode[0],episode[2])).or_insert(0);
                if *n==0{eprintln!("{} {} step {j} got {got} wanted {want}",episode[0],episode[2]);}
                *n+=1;
            }
            count+=1;
        }
    }
    eprintln!("{} orders {count} observations {errors:?}",data[1].as_array().unwrap().len());
    assert_eq!(count,623);assert!(errors.is_empty());
}

#[test]
fn iron23_triggers(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let input:Value=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("iron23-input.json")).unwrap()).unwrap();
    let (mut count,mut errors)=(0,0);
    let intel=Default::default();
    for (i,a) in input[0].as_array().unwrap().iter().enumerate(){
        let mut s=game();
        for k in [2,3]{s.houses.push(House{self_:k,array_index:k as i32,faction:dec(if k==2{&a[5]}else{&a[7]}),defeated:k==2&&a[6]==true,..Default::default()});}
        if a[4]==true{s.objects.push(Object{pointer_self:55,unique_id:333,pointer_house:1,pointer_technotypeclass:w.ids["NAIRON"],on_map:true,health:100,object_type:6,..Default::default()});}
        let mut book=Book::default();
        book.tasks.insert("IronTeam".into(),Task::new("IronTeam".into(),dec(&a[0])));
        book.survey.ready=dec(&a[2]);book.survey.starts=dec(&a[1]);
        if a[3]==true{book.survey.teams=vec![vec![2,3]];}
        for row in a[8].as_array().unwrap(){
            s.current_frame=dec(&row[0]);
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);let pending=dec(&row[1]);
            let enabled=Book::iron_trigger(&v,&book.survey,pending);
            book.schedule(&v,pending).unwrap();
            let t=&book.tasks[0];
            let got=json!([v.f,pending,enabled,format!("{:?}",t.stage).to_lowercase(),t.due,t.attempt,t.requests.iter().map(|r|&r.reg).collect::<Vec<_>>()]);
            if got!=*row{
                if errors<8{eprintln!("case {i} got {got} vs {row}");}
                errors+=1;
            }
            count+=1;
        }
    }
    eprintln!("iron trigger {count} ticks {errors} differences");
    assert_eq!((count,errors),(1280,0));
}

#[test]
fn iron23_receipts(){
    let Some((w,_))=replay_setup()else{return};
    let product=w.by("DRON").unwrap();
    let tp=product.pointer_self;
    let q=Order::factory(1,product,1);
    let ack=|frame,status,code|Receipt{frame,order:q,status,code,age:0.};
    for (status,code) in [(0,0),(2,-1),(2,-4),(2,-5),(2,-10),(1,0)]{
        let mut b=Brain::new(1,1);
        let mut task=Task::new("IronTeam".into(),Row::from([("Action".into(),"Iron".into())]));
        task.stage=Stage::Active;
        task.requests.push(Request::new("DRON",None));
        b.tasks.tasks.insert(task.name.clone(),task);
        let offer=|b:&mut Brain|{
            b.tasks.proposed.insert(tp,(0,0,HashSet::from([(99,199)])));
            let c=production::Choice{reg:"DRON".into(),value:1.,count:Some(1)};
            b.production.orders[3]=Some(c.clone());
            b.production.budget[3]=vec![c];
            b.production.task_owner[3]=Some((0,1));
        };
        offer(&mut b);
        b.task_unpublished(&w,tp);
        assert!(b.production.orders[3].is_none()&&b.production.budget[3].is_empty());
        assert_eq!(b.tasks.tasks[0].requests[0].state,State::Waiting);
        offer(&mut b);b.sent(q,30);
        let now=b.tasks.awaiting[&tp].3;
        b.expire_orders(&w,now+std::time::Duration::from_millis(1999));
        assert_eq!(b.tasks.tasks[0].requests[0].state,State::Ordered);
        b.ack(31,&ack(29,2,-5),&w);
        assert_eq!(b.producing[&tp],30);
        if status==0{b.expire_orders(&w,now+std::time::Duration::from_secs(2));}
        else{b.ack(33,&ack(30,status,code),&w);}
        let t=&b.tasks.tasks[0];
        assert!(b.tasks.awaiting.is_empty()&&b.producing.is_empty());
        assert_eq!(t.stage==Stage::Done,code== -5);
        assert_eq!(b.production.orders[3].is_some(),status==1);
        assert_eq!(!b.production.budget[3].is_empty(),status==1);
        // A failed IronTeam ends above, but DRON remains eligible for a new order.
        assert!(!b.unavailable.contains_key(&tp));
        if status!=1&&code!= -5{
            assert_eq!(t.requests[0].state,State::Waiting);
            offer(&mut b);b.sent(q,75);b.ack(76,&ack(30,2,-5),&w);
            assert_eq!(b.tasks.tasks[0].stage,Stage::Active);
            assert_eq!(b.producing[&tp],75);
            b.ack(77,&ack(75,1,0),&w);
            assert_eq!(b.tasks.tasks[0].requests[0].state,State::Ordered);
        }
    }
}

#[test]
fn uq23_failed_first_order_suppresses_partner(){
    let Some((w,_))=replay_setup()else{return};
    let (car,troop)=(w.by("HTK").unwrap(),w.by("E2").unwrap());
    let mut b=Brain::new(1,1);
    let mut t=Task::new("Transport".into(),Row::from([("Action".into(),"Loadout".into())]));
    t.stage=Stage::Active;t.requests=vec![Request::new("HTK",None),Request::new("E2",None)];
    b.tasks.tasks.insert(t.name.clone(),t);
    for (i,ty) in [car,troop].iter().enumerate(){
        b.tasks.proposed.insert(ty.pointer_self,(0,i,HashSet::new()));
        let c=production::Choice{reg:ty.reg_id.clone(),value:1.,count:Some(1)};
        let k=queue(ty);b.production.orders[k]=Some(c.clone());b.production.budget[k]=vec![c];
            if i<2{b.production.task_owner[k]=Some((0,1));}
    }
    b.task_unpublished(&w,car.pointer_self);
    assert!(b.task_deferred(troop.pointer_self),"ring publication failure must skip the second queue");
    assert!(b.production.budget[2].is_empty()&&b.production.budget[3].is_empty());
    assert_eq!(b.tasks.tasks[0].stage,Stage::Active);
}

#[test]
fn uq23_pair_requires_own_receipt(){
    let Some((w,_))=replay_setup()else{return};
    let (car,troop)=(w.by("HTK").unwrap(),w.by("E2").unwrap());
    for (status,code) in [(0,0),(1,0),(2,-1),(2,-5),(2,-10)] {
        let mut b=Brain::new(1,1);
        let mut t=Task::new("Transport".into(),Row::from([("Action".into(),"Loadout".into())]));
        t.stage=Stage::Active;t.requests=vec![Request::new("HTK",None),Request::new("E2",None)];
        b.tasks.tasks.insert(t.name.clone(),t);
        for (i,ty) in [car,troop].iter().enumerate(){
            b.tasks.proposed.insert(ty.pointer_self,(0,i,HashSet::new()));
        }
        let first=Order::factory(1,car,1);let other=Order::factory(1,troop,1);
        b.sent(first,30);
        let now=b.tasks.awaiting[&car.pointer_self].3;
        assert!(b.task_deferred(other.target));
        b.hold_partner(other,now);
        assert_eq!(b.tasks.follow[&0].len(),1);
        let stale=Receipt{frame:29,order:first,status:1,code:0,age:0.};
        assert!(b.partner(&w,&stale).is_none());b.ack(32,&stale,&w);
        assert_eq!(b.tasks.follow[&0].len(),1);
        if status==0 {
            b.expire_orders(&w,now+std::time::Duration::from_secs(2));
        }else{
            let reply=Receipt{frame:30,order:first,status,code,age:0.};
            let next=b.partner(&w,&reply);
            b.ack(33,&reply,&w);
            assert_eq!(next.is_some(),status==1);
            if let Some((q,start))=next{
                assert_eq!(start,now);assert_eq!(q.target,other.target);
                b.sent(q,33);
                assert_eq!(b.tasks.tasks[0].requests[1].state,State::Ordered);
                b.tasks.tasks[0].requests[1].state=State::Producing;
                let sent=b.tasks.awaiting[&troop.pointer_self].3;
                b.expire_orders(&w,sent+std::time::Duration::from_secs(2));
                assert_eq!(b.tasks.tasks[0].requests[1].state,State::Producing);
            }
        }
        assert!(b.tasks.follow.is_empty()&&b.producing.is_empty()&&b.tasks.awaiting.is_empty());
        assert_eq!(b.tasks.tasks[0].stage==Stage::Done,code== -5);
    }
}

#[test]
fn uq23_cross_queue_reports_and_early_product(){
    let Some((w,_))=replay_setup()else{return};
    let (car,troop,naval)=(w.by("HTNK").unwrap(),w.by("E2").unwrap(),w.by("SUB").unwrap());
    let mut failures=vec![];
    let mut checked=0;
    for (status,code)in [(0,0),(1,0),(2,-5),(2,-2),(2,-32)]{
        for binding in [State::Ordered,State::Producing,State::Active]{
            let mut b=Brain::new(1,1);
            let mut t=Task::new("Transport".into(),Row::from([("Action".into(),"Loadout".into())]));
            t.stage=Stage::Active;t.requests=vec![Request::new("HTNK",None),Request::new("E2",None)];
            b.tasks.tasks.insert(t.name.clone(),t);
            for (i,ty)in [car,troop,naval].iter().enumerate(){
                if i<2{b.tasks.proposed.insert(ty.pointer_self,(0,i,HashSet::new()));}
                let c=production::Choice{reg:ty.reg_id.clone(),value:1.,count:Some(1)};
                let k=queue(ty);b.production.orders[k]=Some(c.clone());b.production.budget[k]=vec![c];
            if i<2{b.production.task_owner[k]=Some((0,1));}
            }
            let first=Order::factory(1,car,1);let second=Order::factory(1,troop,1);
            b.sent(first,30);
            let now=b.tasks.awaiting[&car.pointer_self].3;
            b.hold_partner(second,now);
            let member=&mut b.tasks.tasks[0].requests[0];
            member.state=binding;
            if binding!=State::Ordered{member.unit=Some((13,17));}
            if status==0{b.expire_orders(&w,now+std::time::Duration::from_secs(2));}
            else{
                let reply=Receipt{frame:30,order:first,status,code,age:0.};
                assert_eq!(b.partner(&w,&reply).is_some(),status==1);
                b.ack(80,&reply,&w);
            }
            let t=&b.tasks.tasks[0];
            assert!(b.tasks.follow.is_empty()&&b.tasks.awaiting.is_empty()&&b.producing.is_empty());
            assert_eq!(b.production.orders[4].as_ref().unwrap().reg,"SUB");
            assert_eq!(b.production.budget[4].len(),1);
            if code!=-5 && binding!=State::Ordered{assert_eq!(t.requests[0].state,binding);}
            let holds=[2usize,3].map(|k|b.production.orders[k].is_some()||!b.production.budget[k].is_empty());
            if holds!=[status==1;2]||(t.stage==Stage::Done)!=(code== -5){
                failures.push((status,code,binding,holds,t.stage));
            }
            checked+=1;
        }
    }
    eprintln!("{checked} reports {failures:?}");
    assert_eq!(checked,15);assert!(failures.is_empty());
}

#[test]
fn uq23_same_reg_unrelated_forecast_survives(){
    let Some((w,_))=replay_setup()else{return};
    let car=w.by("HTNK").unwrap();
    for owner in [None,Some((1,1)),Some((0,2))]{
        let mut b=Brain::new(1,1);
        let mut t=Task::new("Transport".into(),Row::from([("Action".into(),"Loadout".into())]));
        t.stage=Stage::Active;t.requests=vec![Request::new("HTNK",None)];
        b.tasks.tasks.insert(t.name.clone(),t);
        b.tasks.proposed.insert(car.pointer_self,(0,0,HashSet::new()));
        let order=Order::factory(1,car,1);
        b.sent(order,30);
        let c=production::Choice::one("HTNK",1.);
        b.production.orders[3]=Some(c.clone());b.production.budget[3]=vec![c];
        b.production.task_owner[3]=owner;
        b.ack(44,&Receipt{frame:30,order,status:2,code:-5,age:1.},&w);
        assert_eq!(b.tasks.tasks[0].stage,Stage::Done);
        assert_eq!(b.production.orders[3].as_ref().unwrap().reg,"HTNK");
        assert_eq!(b.production.budget[3].len(),1);
    }
}

fn orders25_fixture(w:&mut World, barracks:bool)->GameState{
    map(w,false);
    let mut s=game();
    for (i,n)in ["NAWEAP","NAHAND"].iter().enumerate(){
        if !barracks&&i==1{continue}
        s.objects.push(Object{pointer_self:100+i as u32,unique_id:300+i as u32,
            pointer_house:1,pointer_technotypeclass:w.ids[*n],object_type:6,on_map:true,health:500,
            coordinates:Some(ground::xy((2560,2560))),..Default::default()});
    }
    for reg in ["HTK","HTNK","DRON","E2","SENGINEER","FV","GGI","E1","BFRT"]{
        let ty=w.types.get_mut(&w.ids[reg]).unwrap();
        ty.prerequisites.clear();ty.tech_level=1;ty.required_houses= -1;ty.forbidden_houses= -1;
    }
    s
}
#[test]
fn orders25_task_roundtrip(){
    let Some((mut w,dir))=replay_setup()else{return};
    let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap()
        .join("resume25/tasks-in1-cases.json")).unwrap()).unwrap();
    let mut prev=None;let mut b=Brain::new(1,1);let mut out=vec![];
    let mut release=vec![];
    for r in &rows{
        let scene:u32=dec(&r["scene"]);
        let op=r["op"].as_str().unwrap();
        let def=&r["before"];
        let mut s=orders25_fixture(&mut w,!(def["Team"][0]=="Capture"&&r["eligible"]["SENGINEER"]==false));
        s.current_frame=dec(&r["f"]);
        if r["chrono"]==true{
            s.objects.push(Object{pointer_self:109,unique_id:1090,pointer_house:1,pointer_technotypeclass:w.ids["GACSPH"],
                object_type:6,on_map:true,health:500,coordinates:Some(ground::xy((2560,2560))),..Default::default()});
        }
        if let Some(available)=r["eligible"].as_object(){
            for (n,val)in available{
                if val==false{w.types.get_mut(&w.ids[n]).unwrap().tech_level= -1;}
            }
        }
        if prev!=Some(scene){
            prev=Some(scene);b=Brain::new(1,1);
            if op=="select"{
                for name in ["Team","Lower"]{
                    if def[name].is_null(){continue}
                    let spec=&def[name];
                    let mut t=Task::new(name.into(),Row::from([("Action".into(),dec(&spec[0]))]));
                    t.stage=match spec[1].as_str().unwrap(){
                        "active"=>Stage::Active,"scheduled"=>Stage::Scheduled,x=>panic!("state {x}")};
                    if t.stage==Stage::Scheduled{t.due=Some(s.current_frame);}
                    for item in spec[2].as_array().unwrap(){
                        let mut rq=Request::new(item[0].as_str().unwrap(),None);
                        rq.state=match item[1].as_str().unwrap(){
                            "producing"=>State::Producing,"waiting"=>State::Waiting,"active"=>State::Active,_=>unreachable!()};
                        rq.unit=dec(&item[2]);t.requests.push(rq);
                    }
                    b.tasks.tasks.insert(name.into(),t);
                }
            }else if op=="schedule"{
                // The original replaces its request draw with a non-empty
                // stub and asserts only the scheduler's decision.
                let mut t=Task::new("Team".into(),Row::from([("Action".into(),"ChronoTeam".into()),
                    ("Passengers".into(),"SENGINEER".into()),("Transport".into(),"HTK".into())]));
                t.stage=Stage::Scheduled;t.due=Some(dec(&r["due"]));
                b.tasks.tasks.insert(t.name.clone(),t);
            }else{
                let mut t=Task::new("Team".into(),dec(&r["row"]));
                t.stage=Stage::Active;b.tasks.tasks.insert(t.name.clone(),t);
            }
            b.tasks.publish(&mut b.operations);
        }
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut plan=Plan::default();
        let mut busy=b.busy_queues(&v);
        let mut result=Value::Null;
        let mut names=serde_json::Map::new();
        let slots=[(3,"vehicle"),(2,"infantry")];
        let member=Object{pointer_self:123,unique_id:456,..Default::default()};
        let prior=b.operations.claimed(&member,v.f);
        if op=="select"{
            b.production=Default::default();
            for (q,k)in slots{
                let reg=r["regular"][k].as_str().unwrap();
                b.production.orders[q]=Some(production::Choice::one(reg,1.));
            }
            if r["intent"]=="only_miners"{b.expire_chrono(&v,true);}
            else{b.order_tasks(&v,&mut plan,&mut busy);}
            for (q,k)in slots{
                if let Some(ref pick)=b.production.orders[q]{names.insert(k.into(),json!(pick.reg));}
            }
            result=Value::Object(names);
            if prior{release.push((scene,busy[3],b.operations.claimed(&member,v.f)));}
        }else if op=="schedule"{
            b.tasks.schedule(&v,dec(&r["miner"])).unwrap();
        }else{
            let requests=b.tasks.tasks["Team"].passenger_orders(1,1,|_|false).unwrap();
            result=json!(requests.iter().map(|r|&r.reg).collect::<Vec<_>>());
        }
        let mut pending=vec![];
        for t in b.tasks.tasks.values().filter(|t|t.stage==Stage::Active){
            for rq in &t.requests{
                if matches!(rq.state,State::Ordered|State::Producing){
                    let q=queue(w.by(&rq.reg).unwrap());
                    pending.push(slots.iter().find(|s|s.0==q).unwrap().1);
                }
            }
        }
        let stage=format!("{:?}",b.tasks.tasks["Team"].stage).to_lowercase();
        let claims=if b.operations.claimed(&member,v.f){vec![member.pointer_self]}else{vec![]};
        let got=json!({"status":stage,"result":result,"pending":pending,"members":b.operations.members,"claims":claims});
        out.push(json!({"scene":scene,"op":op,"got":got}));
    }
    if let Some(path)=std::env::var_os("NX_TASK25_RESULTS"){
        use std::io::Write;
        std::fs::File::create_new(path).unwrap().write_all(json!(out).to_string().as_bytes()).unwrap();
    }
    eprintln!("released tasks, busy, claimed {release:?}");
    assert_eq!(out.len(),19);
    for (i,t)in out.iter().enumerate(){
        assert_eq!(t["got"],rows[i]["want"],"turn {i}: {}",rows[i]["name"]);
    }
    assert_eq!(release.len(),1);
    assert!(!release[0].2);
    assert!(!release[0].1,"closed team must free the unoccupied queue in this pass");
}

#[test]
fn orders25_task_release_and_occupied_queue(){
    let Some((mut w,dir))=replay_setup()else{return};
    let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap()
        .join("resume25/tasks-priority1.json")).unwrap()).unwrap();
    let mut data=vec![];let mut failures=vec![];
    for (idx,r)in rows.iter().enumerate(){
        let mut s=orders25_fixture(&mut w,true);
        if r["fail"]==true{w.types.get_mut(&w.ids["SENGINEER"]).unwrap().tech_level= -1;}
        let mut b=Brain::new(1,1);
        let old=w.by("HTK").unwrap();
        let mut first=Task::new("Team".into(),Row::from([("Action".into(),"Theft".into())]));
        first.stage=Stage::Active;
        let mut truck=Request::new("HTK",None);
        truck.state=if r["phase"]=="producing"{truck.unit=Some((123,456));State::Producing}else{State::Ordered};
        first.requests=vec![truck,Request::new("SENGINEER",None)];
        b.tasks.tasks.insert(first.name.clone(),first);
        if r["lower"]==true{
            let mut second=Task::new("Lower".into(),Row::from([("Action".into(),"Iron".into())]));
            second.stage=Stage::Active;second.requests.push(Request::new("DRON",None));
            b.tasks.tasks.insert(second.name.clone(),second);
        }
        b.tasks.publish(&mut b.operations);
        match r["held"].as_str().unwrap(){
            "factory"=>{
                s.objects.push(Object{pointer_self:123,unique_id:456,pointer_house:1,pointer_technotypeclass:old.pointer_self,
                    object_type:1,in_limbo:true,health:200,..Default::default()});
                s.factories.push(Factory{owner:1,object:123,..Default::default()});
            },
            "writer"=>b.sent(Order::factory(1,old,1),s.current_frame-5),
            "network"=>s.do_list.push(Event{house_index:1,event_type:14,
                data:Some(event::Data::Production(event::Production{rtti_id:40,heap_id:old.array_index,is_naval:0})),..Default::default()}),
            "none"=>{},_=>unreachable!()
        }
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut plan=Plan::default();let mut busy=b.busy_queues(&v);
        assert_eq!(busy[3],r["held"]!="none");
        b.production.orders[2]=Some(production::Choice::one("E2",1.));
        b.production.orders[3]=Some(production::Choice::one("HTNK",1.));
        b.order_tasks(&v,&mut plan,&mut busy);
        b.submit_units(&v,&mut plan,&busy);
        let mut choice=BTreeMap::new();
        for (k,key)in [(2,"infantry"),(3,"vehicle")]{
            if let Some(pick)=&b.production.orders[k]{choice.insert(key,&pick.reg);}
        }
        let sent:Vec<_>=plan.orders.iter().map(|o|&w.types[&o.target].reg_id).collect();
        let released=r["status"]=="done";
        let mut expected=vec![];
        if released&&r["held"]=="none"{expected.push(&r["choice"]["vehicle"]);}
        expected.push(&r["choice"]["infantry"]);
        if json!(choice)!=r["choice"]||json!(sent)!=json!(expected){failures.push(idx);}
        let mut members:Vec<_>=b.operations.members.iter().copied().collect();members.sort_unstable();
        assert_eq!(json!(members),r["members"]);
        assert_eq!(b.tasks.tasks[0].stage==Stage::Done,released);
        data.push(json!({"turn":idx,"selection":choice,"sent":sent,"physical":r["held"],
            "expected":expected,"claims":members,"active":!released}));
    }
    if let Some(path)=std::env::var_os("NX_RELEASE25_RESULTS"){
        use std::io::Write;
        std::fs::File::create_new(path).unwrap().write_all(json!(data).to_string().as_bytes()).unwrap();
    }
    assert_eq!(data.len(),32);
    assert!(failures.is_empty(),"same-pass or physical queue mismatch {failures:?}");
}

#[test]
fn orders25_task_mixed_priority(){
    let Some((mut w,dir))=replay_setup()else{return};
    let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap()
        .join("resume25/tasks-mixed1.json")).unwrap()).unwrap();
    let s=orders25_fixture(&mut w,true);
    for reg in ["INIT","HARV"]{
        let ty=w.types.get_mut(&w.ids[reg]).unwrap();
        ty.prerequisites.clear();ty.tech_level=1;ty.required_houses= -1;ty.forbidden_houses= -1;
    }
    let intel=Default::default();
    let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    let v=View::build(&snap,&s.houses[0]);
    let mut data=vec![];let mut failures=vec![];
    for (idx,r)in rows.iter().enumerate(){
        let mut b=Brain::new(1,1);
        b.waiting_miner=r["need"]==true;
        for j in r["jobs"].as_array().unwrap(){
            let mut t=Task::new(j[0].as_str().unwrap().into(),Row::from([("Action".into(),j[1].as_str().unwrap().into())]));
            if j[2]==true{t.row.insert("Counter".into(),"yes".into());}
            t.stage=Stage::Active;
            for reg in j[3].as_array().unwrap(){t.requests.push(Request::new(reg.as_str().unwrap(),None));}
            b.tasks.tasks.insert(t.name.clone(),t);
        }
        let mut plan=Plan::default();let mut busy=b.busy_queues(&v);
        for (q,k,normal)in [(2,"infantry","E2"),(3,"vehicle","HTNK")]{
            let reason=r[k].as_str().unwrap();
            b.production.counter_queue[q]=reason.starts_with("counter ");
            b.production.miner_queue[q]=reason.starts_with("miners ");
            let unit=if b.production.miner_queue[q]{"HARV"}else{normal};
            b.production.orders[q]=Some(production::Choice::one(unit,1.));
        }
        // Inputs are the two choices delivered to task selection, independent
        // of which ones an actual recovery plan will provide.
        if r["intent"]=="normal"{b.order_tasks(&v,&mut plan,&mut busy);}
        else{b.expire_chrono(&v,true);}
        b.submit_units(&v,&mut plan,&busy);
        let mut choice=BTreeMap::new();
        for (q,k)in [(2,"infantry"),(3,"vehicle")]{
            if let Some(c)=&b.production.orders[q]{
                let owner=b.production.task_owner[q].map(|(i,_)|b.tasks.tasks[i].name.as_str()).unwrap_or("");
                choice.insert(k,[c.reg.as_str(),owner]);
            }
        }
        let sent:Vec<_>=plan.orders.iter().map(|o|&w.types[&o.target].reg_id).collect();
        let want=[&r["choice"]["vehicle"][0],&r["choice"]["infantry"][0]];
        if json!(choice)!=r["choice"]||json!(sent)!=json!(want){failures.push(idx);}
        data.push(json!({"turn":idx,"selection":choice,"sent":sent}));
    }
    if let Some(path)=std::env::var_os("NX_MIXED25_RESULTS"){
        use std::io::Write;
        std::fs::File::create_new(path).unwrap().write_all(json!(data).to_string().as_bytes()).unwrap();
    }
    assert_eq!(data.len(),1536);
    assert!(failures.is_empty(),"mixed task priority {} failures {:?}",failures.len(),&failures[..failures.len().min(12)]);
}
