use super::*;
use crate::brain::directions::{fixtures::{map,state},tests::replay_setup};
use serde_json::json;
fn configured(w:&World)->Task{
    let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let (ini,names)=crate::config::policy_books::tasks(&folder.join("SpecialTasks.xlsx")).unwrap();
    let row=task_rows(w,"Arabs",&ini,&names)["AntiRush"];
    Task::new("AntiRush".into(),row.clone())
}
#[test]
fn route_and_value_boundaries(){
    assert!(far_enough(60.,60.));assert!(!far_enough(59.99,60.));
    assert!(!far_enough(f64::INFINITY,60.));
    assert!(check_value(4999,5000.));assert!(!check_value(5000,5000.));
}
#[test]
fn task_registration_and_difficulty(){
    let Some((w,_))=replay_setup()else{return};
    let folder=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    for hard in [false,true]{
        let (ini,names)=crate::config::policy_books::tasks(&folder.join(if hard{"SpecialTasks_Hard.xlsx"}else{"SpecialTasks.xlsx"})).unwrap();
        for (nation,soviet) in [("Arabs",true),("Russians",true),("Confederation",true),("Africans",true),("French",false),("YuriCountry",false)]{
            let rows=task_rows(&w,nation,&ini,&names);
            assert_eq!(rows.contains_key("AntiRush"),soviet&&!hard,"{nation}");
            if let Some(r)=rows.get("AntiRush"){
                assert_eq!(r["Uses"],"/");assert_eq!(r["Action"],"AntiRush");
                assert_eq!(r["Unit"],"DRON");assert_eq!(r["Product"],"NALASR");
                assert_eq!(r["MinRoute"],"60");assert_eq!(r["MaxValue"],"5000");
            }
        }
    }
}
fn scenario(w:&mut World)->GameState{
    map(w,false);w.defense_map_ready=true;
    state(w,&json!({"frame":100,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
        [11,101,1,"NACNST",0,1152,5248,1000,3000,5,0,false,false],
        [12,102,2,"NACNST",0,18048,5248,1000,3000,5,0,false,false],
        [13,103,1,"HARV",1,2176,5248,1000,1400,5,0,false,true],
        [14,104,2,"HTNK",1,2944,5248,400,900,1,13,false,false],
        [15,105,2,"E2",1,3200,5248,100,100,5,0,false,false]
    ]}))
}
fn step(w:&World,s:&GameState,t:&mut Task,selected:bool,submitted:bool){
    let intel=crate::special::Intel::default();
    let mut snap=Snap::new(&intel,w,s,&[],[!0;4],0,vec![]);
    snap.troops=units::Groups::upper_bound(s);
    let v=View::build(&snap,&s.houses[0]);
    t.observe_rush(&v,true).unwrap();
    t.prepare_rush(&v,selected,submitted).unwrap();
}
#[test]
fn trigger_is_local_to_house_and_attacking_group(){
    let Some((mut w,_))=replay_setup()else{return};
    for case in 0..10{
        let mut s=scenario(&mut w);
        let mut t=configured(&w);
        match case{
            1=>s.objects[3].target_object=0,
            2=>s.objects[3].parasite_eating_me=55,
            3=>s.objects[3].pointer_house=1,
            4=>s.objects[1].coordinates=Some(ground::xy((13184,5248))),
            5=>s.objects[2].pointer_house=2,
            6=>{w.types.get_mut(&(0x10000+15)).unwrap().cost=4100;}
            7=>{w.types.get_mut(&(0x10000+15)).unwrap().cost=4099;}
            8=>{let mut u=s.objects[3].clone();u.pointer_house=1;u.unique_id=901;u.pointer_self=800;s.objects.push(u);}
            9=>{s.objects[3].target_object=11;s.objects[3].coordinates=Some(ground::xy((1920,5248)));}
            _=>{}
        }
        step(&w,&s,&mut t,false,false);
        assert_eq!(t.stage==Stage::Active,matches!(case,0|7|9),"case {case}");
    }
}
#[test]
fn wait_for_one_miner_then_track_and_release(){
    let Some((mut w,_))=replay_setup()else{return};
    let mut s=scenario(&mut w);let mut t=configured(&w);
    step(&w,&s,&mut t,true,false);
    assert_eq!(t.stage,Stage::WaitingHarv);
    step(&w,&s,&mut t,true,true);
    assert!(t.requests.is_empty());
    let mut m=s.objects[2].clone();m.unique_id=1050;m.pointer_self=501;
    s.objects.push(m);
    step(&w,&s,&mut t,true,false);
    assert_eq!(t.stage,Stage::Active);assert_eq!(t.rush_targets(),&[(14,104)]);
    s.objects[3].target_object=0;
    step(&w,&s,&mut t,true,false);assert_eq!(t.stage,Stage::Active);
    s.objects[3].parasite_eating_me=909;
    step(&w,&s,&mut t,true,false);assert_eq!(t.stage,Stage::Done);
    s.objects[3].target_object=13;s.objects[3].parasite_eating_me=0;
    step(&w,&s,&mut t,false,false);assert_eq!(t.stage,Stage::Active);
    s.objects[3].coordinates=Some(ground::xy((12160,5248)));
    step(&w,&s,&mut t,false,false);assert_eq!(t.stage,Stage::Done);
}
