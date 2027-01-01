use super::*;
use crate::brain::directions::{tests::replay_setup,fixtures::map};
use serde_json::{Value,json};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
fn obj(w:&World,reg:&str,p:u32)->Object{
    Object{pointer_self:p,unique_id:p+1000,pointer_house:1,pointer_technotypeclass:w.ids[reg],object_type:6,on_map:true,health:500,
           coordinates:Some(ground::xy(((p-90)as i32*768,2560))),..Default::default()}
}
fn types(w:&mut World){
    // Model the same can_build predicate as the fixture. Actual building,
    // unit type and native factory category come from the replay.
    for n in ["INIT","YAPOWR","NAPOWR","GAPOWR","NANRCT","SENGINEER","E2","HTNK"]{
        let t=w.types.get_mut(&w.ids[n]).unwrap();
        t.prerequisites.clear();t.tech_level=1;t.required_houses= -1;t.forbidden_houses= -1;
    }
}
#[test]
fn power_decisions(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);types(&mut w);
    let data:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("power-inputs.json")).unwrap()).unwrap();
    let mut errors=BTreeMap::new();let mut attempts=0;let mut generated=0;
    for r in &data{
        // The source fixture supplies an already derived surplus for both
        // channels. Two plants supply at least 300 in the opening estimate.
        let h=House{self_:1,array_index:1,type_array_index:9,faction:dec(&r[0]),power_output:300,power_drain:300-dec::<i32>(&r[2]),..Default::default()};
        let mut s=GameState{current_frame:500,tech_level:10,houses:vec![h],economy_session_id:1,..Default::default()};
        let mut b=Brain::new(1,1);
        let style=r[4].as_str().unwrap();
        let busy=r[3]==true;
        let selected=matches!(style,"main"|"both")&&!busy;
        let main=w.by("NAPSIS").unwrap();let gun=w.by("YAPSYT").unwrap();
        let names=["YAPOWR","YAPOWR","YACNST","YABRCK","NATECH"];
        for (i,name)in names.iter().enumerate(){
            if *name=="YABRCK"&&r[6]==false{continue}
            s.objects.push(obj(&w,name,i as u32+100));
        }
        if matches!(style,"tower"|"both"|"held"){
            let mut pending=obj(&w,"YAPSYT",110);pending.in_limbo=true;pending.on_map=false;
            s.objects.push(pending);s.factories.push(Factory{owner:1,object:110,..Default::default()});
            if style=="held"{b.defenses.held=Some(gun.pointer_self);}
        }
        let intel=crate::special::Feed::decode(500,123,&serde_json::to_vec(&r[5]).unwrap()).unwrap_or_default();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut plan=Plan::default();
        let supplemented=!busy&&b.supplement(&v,&mut plan,selected.then_some(main),selected);
        let choice=if supplemented{plan.orders.first().map(|q|if w.types[&q.target].reg_id=="NANRCT"{"nuclear"}else{"power"})}
            else{selected.then_some("target")};
        let need=b.power.requested||b.defense_needs_power(&v);
        b.tasks.request_power(&v,busy,need);
        let actual=b.tasks.tasks.get("DefensePower").and_then(|t|t.requests[0].target);
        if actual.is_some(){generated+=1;}
        if supplemented{attempts+=1;}
        let got=json!([slot(&v),shortage(&v,gun,false),choice,actual]);
        let want=json!([r[7],r[8],r[9],r[10]]);
        if got!=want{
            let n=errors.entry(format!("{}/{style}",r[1])).or_insert(0);
            if *n==0{eprintln!("at {r} got {got} expected {want}");}*n+=1;
        }
    }
    eprintln!("{} decisions {attempts} supplements {generated} tasks {errors:?}",data.len());
    assert!(errors.is_empty());assert_eq!((data.len(),generated),(1400,114));
}
#[test]
fn power_order_memory(){
    let mut supply=Supply{wait:Some(12),..Default::default()};
    for command in [17,17]{supply.ack(command,true);assert_eq!(supply.wait,Some(12));}
    supply.candidate(12,12);supply.ack(12,false);assert_eq!(supply.wait,Some(12));
    supply.candidate(12,12);supply.ack(12,true);assert_eq!(supply.wait,None);
    supply.wait=Some(12);supply.candidate(13,12);supply.ack(13,true);assert_eq!(supply.wait,None);
}
#[test]
fn power_and_ordinary_queues(){
    use task_book::Stage;
    let Some((mut w,_dir))=replay_setup()else{return};
    map(&mut w,false);types(&mut w);
    let mut s=GameState{current_frame:500,tech_level:10,economy_session_id:1,
        houses:vec![House{self_:1,array_index:1,type_array_index:9,faction:"YuriCountry".into(),..Default::default()}],..Default::default()};
    s.objects.push(obj(&w,"YAPOWR",100));
    let intel=crate::special::Intel{frame:500,reactors:vec![(100,1100,1,0,5)],..Default::default()};
    let mut b=Brain::new(1,1);
    let mut p=Plan::default();let mut busy=[false;6];
    let start=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    let v=View::build(&start,&s.houses[0]);
    b.tasks.refresh(&v,&mut b.operations);b.tasks.tasks.clear();
    for (name,reg) in [("A","E2"),("B","SENGINEER")]{
        let mut t=task_book::example("Capture",reg,(5,8),(6,2));
        t.name=name.into();t.requests[0].state=task_book::State::Waiting;t.requests[0].unit=None;
        b.tasks.tasks.insert(name.to_owned(),t);
    }
    b.power.requested=true;
    b.order_tasks(&v,&mut p,&mut busy);
    assert!(p.orders.is_empty());assert_eq!(busy,[false;6]);assert_eq!(b.tasks.tasks.len(),2);
    assert!(b.tasks.tasks.values().all(|t|t.stage==Stage::Active));
    s.objects.push(obj(&w,"YABRCK",101));
    s.objects.push(obj(&w,"YAWEAP",102));
    let start=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    let v=View::build(&start,&s.houses[0]);
    assert!(b.start(&v,w.by("HTNK").unwrap(),&mut p));
    b.order_tasks(&v,&mut p,&mut busy);
    assert_eq!(b.tasks.tasks.len(),3);assert_eq!(p.orders.len(),2);
    assert_eq!(p.orders[0].target,w.ids["HTNK"]);assert_eq!(p.orders[1].target,w.ids["INIT"]);
    assert!(busy[2]&&!busy[3]);
    let other=p.orders[1].target;b.tasks.sent(other,500);b.tasks.test_ack(other,false);
    assert_eq!(b.tasks.tasks["DefensePower"].stage,Stage::Done);
    b.power.requested=false;p.orders.clear();busy.fill(false);
    b.order_tasks(&v,&mut p,&mut busy);assert_eq!(p.orders.len(),1);
    assert_eq!(p.orders[0].target,w.ids["E2"]);assert!(busy[2]);
    b.tasks.sent(p.orders[0].target,500);
    p.orders.clear();busy.fill(false);
    b.order_tasks(&v,&mut p,&mut busy);assert!(p.orders.is_empty()&&busy[2]);
}

#[test]
fn placed_reactor_waits_for_meter_then_allows_real_shortage() {
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);types(&mut w);
    let mut s=GameState{current_frame:680,tech_level:10,houses:vec![House{self_:1,array_index:1,
        type_array_index:8,faction:"Russians".into(),money:10000,available_money:10000,..Default::default()}],
        ..Default::default()};
    s.objects.push(obj(&w,"NACNST",100));
    s.objects.push(obj(&w,"NANRCT",101));
    let mut tower=obj(&w,"YAGGUN",102);
    tower.in_limbo=true;tower.on_map=false;s.objects.push(tower);
    s.factories.push(Factory{owner:1,object:102,..Default::default()});
    let mut b=Brain::new(1,1);
    let intel=Default::default();
    for (mission,output,drain,consumed,order) in [(-1,0,0,true,false),(-1,2000,0,false,false),(5,2000,1999,true,true)] {
        s.objects[1].current_mission=mission;s.houses[0].power_output=output;s.houses[0].power_drain=drain;
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut p=Plan::default();
        assert_eq!(b.supplement(&v,&mut p,w.by("NAHAND"),false),consumed);
        assert_eq!(!p.orders.is_empty(),order);
        s.current_frame+=1;
    }
}
