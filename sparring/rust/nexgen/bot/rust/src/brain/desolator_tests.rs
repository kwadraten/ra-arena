use super::*;
use super::super::coordination::tests::{map,state};
use crate::brain::directions::tests::replay_setup;
use serde_json::{Value,json};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
pub(in crate::brain::directions::campaign) fn record(a:&Action)->Value{
    let kind=if a.limits.fighter_return{"fighter_return"}else if let Some(toggle)=a.limits.toggle{if toggle{"deploy"}else{"undeploy"}}else if a.limits.sentry{"sentry"}else if a.limits.pressure{"pressure_move"}else if a.limits.cycle.is_some(){"radiation"}else if a.limits.harvest{"harvest"}else if a.limits.attack_move{"attack_move"}else{
        match a.step{Step::Move{..}=>"move",Step::Attack=>"attack",Step::Hold=>"hold",Step::Guard=>"guard",Step::Unreachable=>"unreachable"}
    };
    let stop=if let Step::Move{stop,..}=a.step{stop}else{0.};
    json!([kind,a.goal().or_else(||a.limits.cycle.map(vector)),a.target,a.reason,stop,a.safety,a.limits.egress,a.stationary,a.tower_safe])
}
pub(in crate::brain::directions::campaign) fn equal(a:&Value,b:&Value)->bool{
    if a.is_number()&&b.is_number(){(a.as_f64().unwrap()-b.as_f64().unwrap()).abs()<1e-6}
    else if let (Some(xs),Some(ys))=(a.as_array(),b.as_array()){
        xs.len()==ys.len()&&xs.iter().zip(ys.iter()).all(|(x,y)|equal(x,y))
    }else{a==b}
}
#[test]
fn radiation_orders_and_escort(){
    let Some((mut w,dir))=crate::brain::directions::tests::recorded_setup()else{return};
    let file=std::fs::File::open(dir.parent().unwrap().join("deso.json.gz")).unwrap();
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    map(&mut w,false);
    for (section,key,value) in [("Maneuver","TankPressureDistance","1"),("Arabs","HTNK","T1TANK,5"),("Arabs","APOC","T1TANK,3")]{
        w.cfg.tactical.get_mut(section).unwrap().insert(key.into(),value.into());
    }
    let mut errors=0;let mut frames=0;let mut early=0;
    for (i,sequence) in cases.iter().enumerate(){
        let mut d=Director::default();
        for r in sequence{
            let mut s=state(&mut w,r);
            for (o,immune)in s.objects.iter_mut().zip(dec::<Vec<bool>>(&r["immune"])){o.immune_radiation=immune;}
            let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);
            let v=View::build(&snap,&s.houses[0]);
            let result=d.plan(&v,&[1],&dec(&r["excluded"]),&Default::default(),&Default::default(),&[]).unwrap();
            let actor=dec::<Ptr>(&r["who"]);
            let first=result.early.iter().filter_map(|o|o.get(&actor).map(record)).collect::<Vec<_>>();
            early+=first.len();frames+=1;
            let got=result.orders.get(&actor).map(record).unwrap_or(Value::Null);
            if !equal(&got,&r["result"])||!equal(&json!(&first),&r["early"]){
                errors+=1;
                if errors<=12||i>=200{eprintln!("#{i} {} {} got {got} expected {} early {} vs {}",r["case"],r["frame"],r["result"],json!(first),r["early"]);}
            }
        }
    }
    eprintln!("radiation {} sequences {frames} frames {early} early {errors} differences",cases.len());
    assert_eq!((cases.len(),frames,errors),(206,384,0));
}

// test_maneuver.Fixture.world defines a separate troop for every nonbuilding.
pub(in crate::brain::directions::campaign) fn fixture<'a>(intel:&'a crate::special::Intel,w:&'a World,s:&'a GameState)->Snap<'a>{
    let mut snap=Snap::new(intel,w,s,&[],[!0;4],0,vec![]);
    snap.troops=Default::default();snap.troops.frame=Some(s.current_frame);
    for o in &s.objects{
        if o.object_type==6{continue}
        let id=o.pointer_self;
        snap.troops.index.insert(id,snap.troops.list.len());
        snap.troops.list.push(crate::brain::units::Troop{id,owner:o.pointer_house,domain:o.movement_domain,members:vec![id]});
    }
    snap
}
#[test]
fn desolator_priority_and_miner_resume(){
    let Some((mut w,dir))=replay_setup()else{return};
    let cases:Vec<Vec<Value>>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("focus.json")).unwrap()).unwrap();
    let mut errors=0;let mut frames=0;let mut hunters=0;let mut changed=0;let mut blocked=None;
    for (i,seq)in cases.iter().enumerate(){
        let mut d=Director::default();d.awareness.owners=vec![1];
        for r in seq{
            let cliff=r["blocked"]==true;
            if blocked!=Some(cliff){super::super::coordination::tests::terrain(&mut w,false,cliff);blocked=Some(cliff);}
            let mut s=state(&mut w,r);
            let facts=r["facts"].as_array().unwrap();
            for (o,t) in s.objects.iter_mut().zip(facts){
                o.veterancy=dec(&t[0]);o.transporter=dec(&t[1]);o.immobilized=dec(&t[2]);
                o.parasite_eating_me=dec(&t[3]);o.unloading=dec(&t[4]);
            }
            let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);
            let v=View::build(&snap,&s.houses[0]);
            for (o,t)in s.objects.iter().zip(facts){
                assert_eq!(hunter(&v,o),t[5]==true,"hunter {i} {}",v.w.name(o));hunters+=1;
            }
            let actor=dec::<Ptr>(&r["who"]);
            let mut out=Actions::new();
            d.awareness.excluded=dec(&r["excluded"]);
            if r["case"]=="exit"{
                let mut a=escort::moving(snap.index[&actor],(1280.,2560.),0,"exit");
                a.limits.egress=true;out.insert(actor,a);
            }
            d.focus_desolators(&v,&mut out);
            let got=out.get(&actor).map(record).unwrap_or(Value::Null);
            if !equal(&got,&r["result"]){
                errors+=1;if errors<=15{eprintln!("#{i} {} {} {got} vs {}",r["units"][0][3],r["case"],r["result"]);}
            }
            frames+=1;changed+=usize::from(out.get(&actor).is_some_and(|a|a.reason.starts_with("DESO:")));
        }
    }
    eprintln!("{frames} focus frames {hunters} hunters {changed} changes {errors} differences");
    assert_eq!((frames,errors),(161,0));
}

#[derive(Default)]
struct Lease{clock:u32,received:Vec<(u32,i32,Pos)>}
impl dispatch::Native for Lease{
    fn query(&mut self,q:ManeuverQuery)->Result<ManeuverQuery>{
        assert!(q.initial_recovery.is_empty()&&q.probes.len()==1&&q.probes[0].goal.is_none());
        Ok(ManeuverQuery{version:1,frame:self.clock,probes:q.probes.into_iter().map(|p|ManeuverProbe{valid:true,reachable:true,..p}).collect(),..Default::default()})
    }
    fn write(&mut self,o:Order,_:&str)->bool{
        self.received.push((self.clock,o.kind,(o.x,o.y)));
        self.clock!=30
    }
    fn hold_marker(&self)->bool{true}
}
#[test]
fn desolator_renewal(){
    let Some((mut w,dir))=replay_setup()else{return};
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(std::fs::File::open(dir.parent().unwrap().join("deso.json.gz")).unwrap())).unwrap();
    let r=&cases[0][1];map(&mut w,false);
    let mut s=state(&mut w,r);
    let actor=dec::<Ptr>(&r["who"]);
    let intel=crate::special::Intel::default();
    let mut send=dispatch::Dispatch::default();let mut d=Director::default();let mut io=Lease::default();
    for f in [30,31,32,60,61,90,91]{
        io.clock=f;s.current_frame=f;
        let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
        let mut a=Action::direct(Purpose::Fire,Step::Hold,0,"FUSHE:cycle");
        a.limits.cycle=Some((4480+f as i32,3968));
        send.submit(&v,&mut d,&mut io,Commands{orders:Actions::from([(actor,a)]),..Default::default()},&HashSet::new()).unwrap();
    }
    assert_eq!(io.received,[30,31,61,91].map(|f|(f,125,(4480+f as i32,3968))));
}

#[test]
fn bypass_does_not_become_desolator_anchor(){
    struct Bypass(Vec<Pos>);
    impl dispatch::Native for Bypass{
        fn query(&mut self,q:ManeuverQuery)->Result<ManeuverQuery>{
            Ok(ManeuverQuery{version:1,frame:90,probes:q.probes.into_iter().map(|p|ManeuverProbe{
                valid:true,reachable:true,waypoint:Some(ground::xy((3200,3968))),distance_cells:3.,..p
            }).collect(),..Default::default()})
        }
        fn write(&mut self,o:Order,_:&str)->bool{self.0.push((o.x,o.y));true}
        fn hold_marker(&self)->bool{true}
    }
    let Some((mut w,dir))=replay_setup()else{return};
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(std::fs::File::open(dir.parent().unwrap().join("deso.json.gz")).unwrap())).unwrap();
    let r=&cases[0][2];map(&mut w,false);
    let s=state(&mut w,r);
    let actor=dec::<Ptr>(&r["who"]);let intel=crate::special::Intel::default();
    let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
    let mut d=Director::default();let mut io=Bypass(vec![]);
    let mut send=dispatch::Dispatch::default();let u=snap.index[&actor];
    let mut out=Actions::new();d.deso_combat(&v,&[u],&mut out);
    let goal=out[&actor].goal().unwrap();
    assert_ne!(goal,(3200.,3968.));
    send.submit(&v,&mut d,&mut io,Commands{orders:out,..Default::default()},&HashSet::new()).unwrap();
    assert_eq!(io.0,[(3200,3968)]);
    assert_eq!(d.fallback.goals[&actor].2,goal);
}


#[test]
fn radiation_waits_for_a_real_factory_exit_and_resumes_outside(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    for field in [false,true]{
        let mut exits=crate::brain::clearance::Exits::default();
        let mut planner=Director::default();
        for (f,x,foe_x) in [(30,5248,6784),(60,5248,6272),(150,5248,6016),(181,6272,11392)]{
            let row=json!({"frame":f,"houses":[[1,1,false,8],[2,2,false,0],[3,3,false,2]],"units":[
                [100,1100,1,"NAWEAP",1,5248,5248,1000,2000,5,0,false,false],
                [101,1101,1,"BFRT",1,x,5248,600,2000,5,0,false,false],
                [102,1102,2,"DESO",1,foe_x,5248,150,600,5,0,false,false]]});
            let mut s=state(&mut w,&row);s.houses[0].faction="British".into();
            s.objects[2].immune_radiation=true;
            w.rad_frame=f;w.radiation.clear();
            if field{w.radiation.push(ManeuverRadiationSite{x:x+256,y:5248,radius:3.,level:500,frames_left:200,..Default::default()});}
            let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
            let mut dispatch=Plan::default();
            exits.inspect(&v,&mut dispatch,&Default::default(),&Default::default());
            let cmd=planner.plan(&v,&[1],&Default::default(),&Default::default(),&exits,&dispatch.legs).unwrap();
            if f==150{
                assert!(exits.claimed(snap.index[&101]));
                assert_eq!(dispatch.legs.len(),1);
                assert!(cmd.early.iter().all(|batch|!batch.contains_key(&101)));
                let action=&cmd.orders[&101];
                assert!(action.limits.egress&&!action.limits.escape);
                assert_eq!(action.reason,"T1TANK:clear warfactory");
            }else if f==181&&field{
                assert!(!exits.claimed(snap.index[&101]));
                assert!(cmd.early.iter().any(|batch|batch.get(&101).is_some_and(|a|a.limits.escape)));
                assert!(cmd.orders[&101].limits.escape);
            }
        }
    }
}
