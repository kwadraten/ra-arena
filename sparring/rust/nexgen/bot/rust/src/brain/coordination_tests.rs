use super::*;
use crate::brain::directions::tests::replay_setup;
use serde_json::{Value,from_value};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{from_value(x.clone()).unwrap()}
pub(in crate::brain) fn map(w:&mut World,cliff:bool){terrain(w,cliff,false)}
pub(in crate::brain) fn terrain(w:&mut World,cliff:bool,hole:bool){
    terrain_barrier(w,cliff,if hole{Some(43)}else{None})
}
pub(in crate::brain) fn terrain_barrier(w:&mut World,cliff:bool,hole:Option<i32>){
    let q=NavalMapQuery{cells:(0..75).flat_map(|x|(0..60).map(move|y|NavalTerrainCell{
        x,y,land:y<45&&hole!=Some(x),water:y>=45,land_edges:if cliff&&x==43&&y<45{0}else{255},transport_edges:255,..Default::default()
    })).collect(),..Default::default()};
    w.nav=Nav::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&q).unwrap();
    w.ground=ground::Ground::new(&q,&w.nav);
    w.seas=sea::Seas::new(&q);
}
pub(in crate::brain) fn state(w:&mut World,r:&Value)->GameState{
    // Every Fixture defines its own address -> registered type bindings.
    w.catalog.forget();
    let mut s=GameState{current_frame:dec(&r["frame"]),economy_session_id:1,..Default::default()};
    for (ptr,idx,dead,mask)in dec::<Vec<(u32,i32,bool,u32)>>(&r["houses"]){
        s.houses.push(House{self_:ptr,array_index:idx,allies_mask:mask,defeated:dead,faction:"Arabs".into(),type_array_index:6,
            current_player:idx==1&&r["current"]==true,..Default::default()});
    }
    for o in r["units"].as_array().unwrap(){
        let name=o[3].as_str().unwrap();
        // Fixture creates one type entry per object, including several HTNK
        // instances at distinct costs in test_value_share_is_per_eligible_force.
        let mut source=w.types[&w.ids[name]].clone();
        let ty=0x10000+dec::<u32>(&o[0]);source.pointer_self=ty;w.types.insert(ty,source);
        let ot=match w.types[&ty].r#type{7=>6,16=>15,3=>2,_=>1};
        if ot==6{w.specs.insert(ty,Size{w:2,h:2,base:true,adj:2});}
        let t=w.types.get_mut(&ty).unwrap();
        t.cost=dec(&o[8]);
        let k=dec::<i32>(&o[4]);
        s.objects.push(Object{pointer_self:dec(&o[0]),unique_id:dec(&o[1]),pointer_house:dec(&o[2]),pointer_technotypeclass:ty,object_type:ot,
            health:dec(&o[7]),on_map:true,coordinates:Some(ground::xy((dec(&o[5]),dec(&o[6])))),movement_domain:k,airborne:k==3,
            current_mission:dec(&o[9]),deployed:dec(&o[11]),is_harvester:dec(&o[12]),target_object:dec(&o[10]),
            maneuver_telemetry_version:1,combat_telemetry_version:1,armor_multiplier:1.,firepower_multiplier:1.,..Default::default()});
    }
    s
}
#[test]
fn marker_routes_and_values(){
    let Some((mut w,dir))=replay_setup()else{return};
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("flags.json")).unwrap()).unwrap();
    let mut terrain=None;
    let mut errors=0;let mut matches=0;let mut count=0;
    for (i,r) in cases.iter().enumerate(){
        let cliff=!r["cliff"].as_array().unwrap().is_empty();
        if terrain!=Some(cliff){map(&mut w,cliff);terrain=Some(cliff);}
        let s=state(&mut w,r);let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,dec(&r["flags"]));
        let v=View::build(&snap,&s.houses[0]);
        let mut planner=Orders::default();
        let available=interrupt::available(&v,&[1],&dec(&r["excluded"]));
        planner.assign(&v,&[1],&available,dec(&r["ratio"]));
        let got=planner.selected.iter().map(|(&p,z)|(p,z.issuer,z.serial,z.leader,z.goal)).collect::<Vec<_>>();
        let expected=dec::<Vec<(Ptr,i32,u32,Ptr,Pos)>>(&r["chosen"]);
        if got!=expected{println!("{i} {} got {got:?} expected {expected:?}",r["test"]);errors+=1;continue}
        matches+=got.len();
        let mut intents=Actions::new();
        planner.orders(&v,&mut intents,&mut Default::default());
        if r["test"]=="test_factory_exit_timers_survive_split_assignment"{continue}
        assert_eq!(intents.len(),r["result"].as_array().unwrap().len());
        for row in r["result"].as_array().unwrap(){
            let a=&intents[&dec::<u32>(&row[0])];
            let kind=if a.limits.attack_move{"attack_move"}else if a.target!=0{"attack"}else{"hold"};
            assert_eq!(row[1],a.reason,"{i}");assert_eq!(row[2],kind,"{i}");
            assert_eq!(dec::<Option<Vector>>(&row[3]),a.goal());
            assert_eq!(row[4],a.target);assert_eq!(dec::<f64>(&row[5]),a.stop());assert_eq!(row[6],a.stationary);
            count+=1;
        }
    }
    println!("{} marker snapshots {matches} assignments {count} non-egress commands {errors} differences",cases.len());
    assert_eq!(errors,0);assert_eq!((cases.len(),matches,count),(32,36,33));
}

#[derive(Default)]
struct Validator{
    rows:Option<Vec<Marker>>,
    change:Option<Vec<Marker>>,
    replies:usize,
    writes:Vec<Order>,
    refused:bool,
}
impl Native for Validator{
    fn signals(&self)->Option<Vec<Marker>>{self.rows.clone()}
    fn hold_marker(&self)->bool{true}
    fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
        self.replies+=1;
        if let Some(next)=self.change.take(){self.rows=Some(next);}
        q.version=1;
        q.initial_recovery.clear();
        for p in &mut q.probes{
            p.valid=true;p.reachable=true;p.waypoint=p.goal;p.can_attack=p.target!=0;p.in_range=p.target!=0;
        }
        Ok(q)
    }
    fn write(&mut self,q:Order,_:&str)->bool{
        self.writes.push(q);
        !std::mem::take(&mut self.refused)
    }
}
#[test]
fn markers_preview_receipts_membership_and_cancellation(){
    let Some((mut w,dir))=replay_setup()else{return};
    let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("flags.json")).unwrap()).unwrap();
    map(&mut w,false);
    let r=&rows[17];let s=state(&mut w,r);
    let intel=crate::special::Intel::default();
    let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,dec(&r["flags"]));
    let v=View::build(&snap,&s.houses[0]);
    let excluded=HashSet::new();
    for mode in ["stable","changed","rejected","unrelated","unreadable","deleted"]{
        let mut planner=Director::default();let mut dispatch=Dispatch::default();
        let mut io=Validator{rows:Some(snap.markers.clone()),..Default::default()};
        let cmd=planner.start(&v,&[1],&excluded,&HashMap::new(),&Default::default(),&[]).unwrap();
        assert!(planner.preview()&&planner.waiting());
        assert_eq!(cmd.orders.len(),1);assert!(cmd.orders[&100].limits.attack_move);
        match mode{
            "changed"=>io.change=Some(vec![(3,71,2,40,0)]),
            "deleted"=>io.change=Some(vec![]),
            "unrelated"=>io.rows.as_mut().unwrap().push((2,4,10,10,0)),
            "unreadable"=>io.rows=None,
            "rejected"=>io.refused=true,
            _=>{}
        }
        dispatch.submit(&v,&mut planner,&mut io,cmd,&excluded).unwrap();
        if matches!(mode,"changed"|"deleted"){
            assert_eq!(io.replies,1);assert!(io.writes.is_empty()&&!planner.waiting());continue
        }
        assert!(planner.waiting());assert_eq!(io.writes.len(),1);
        while planner.waiting(){
            let cmd=planner.resume(&v).unwrap();
            if !planner.waiting(){assert_eq!(cmd.orders[&100].reason,"COORD:gather");}
            dispatch.submit(&v,&mut planner,&mut io,cmd,&excluded).unwrap();
        }
        assert_eq!(io.writes.len(),if mode=="rejected"{2}else{1},"{mode}");
        for q in &io.writes{assert_eq!((q.actor,q.kind,q.x,q.y),(100,29,9344,4736));}
    }
    let mut aged=Snap::new(&intel,&w,&s,&[],[!0;4],0,snap.markers.clone());
    aged.marker_frame=Some(s.current_frame+91);
    let mut stale=Orders::default();
    stale.assign(&View::build(&aged,&s.houses[0]),&[1],&[],1.);
    assert!(stale.stale);
    aged.marker_frame=Some(s.current_frame+90);
    stale.assign(&View::build(&aged,&s.houses[0]),&[1],&[],1.);
    assert!(!stale.stale);
    aged.marker_frame=None;
    stale.assign(&View::build(&aged,&s.houses[0]),&[1],&[],1.);
    assert!(!stale.stale&&stale.rows.is_empty());
}
#[test]
fn markers_split_preserves_factory_exits(){
    let Some((mut w,dir))=replay_setup()else{return};
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("flags.json")).unwrap()).unwrap();
    map(&mut w,false);
    w.cfg.nx.entry("AICoordination".into()).or_default().insert("Ratio".into(),"0.5".into());
    let mut planner=Director::default();
    let mut exits=clearance::Exits::default();
    let mut ticks=0;
    for r in cases.iter().filter(|r|r["test"]=="test_factory_exit_timers_survive_split_assignment"){
        let s=state(&mut w,r);let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,dec(&r["flags"]));
        let v=View::build(&snap,&s.houses[0]);
        let mut plan=Plan::default();
        exits.inspect(&v,&mut plan,&HashMap::new(),&missions::Operations::default());
        let cmd=planner.plan(&v,&[1],&HashSet::new(),&HashMap::new(),&exits,&plan.legs).unwrap();
        assert_eq!(planner.flags.selected.len(),1);
        for p in [101,102]{
            assert_eq!(exits.origin(p),Some(30));
            if v.f>=150{assert!(cmd.orders[&p].limits.egress);}
            else{assert!(!cmd.orders.contains_key(&p));}
        }
        ticks+=1;
    }
    assert_eq!(ticks,3);
}

#[test]
fn ordered_avoidance_and_aa(){
    use crate::brain::directions::tests::march_data;
    use withdraw::vector;
    let Some((mut w,dir))=replay_setup()else{return};
    w.historical_inputs();
    let cases=march_data(&dir,"avoid");
    map(&mut w,false);
    let mut plan=Director::default();let mut errors=BTreeMap::<String,i32>::new();let mut tracking=0;
    for r in &cases{
        if r["step"]==0{plan=Director::default();}
        let s=state(&mut w,r);
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);let u=snap.index[&100];
        let name=r["name"].as_str().unwrap();
        plan.awareness.owners=vec![1];
        let mut out=Actions::new();
        let expected=dec::<Vec<(Ptr,f64)>>(&r["foes"]);
        let got=avoidance::pursuers(&v,u).into_iter().map(|(t,n)|(t.pointer_self,n)).collect::<Vec<_>>();
        if expected!=got{
            let n=errors.entry("pursuers".into()).or_default();*n+=1;if *n<=2{println!("{name} {got:?} vs {expected:?}");}
        }
        if r["aa"]==true{plan.anti_air(&v,u,&mut out);}
        else{
            let goal=dec::<Pos>(&r["before"][2]);
            let mut a=Action::direct(Purpose::Advance,Step::Move{goal,stop:0.,max:0.,alternatives:vec![],exact:false},0,"original");
            a.limits.attack_move=true;out.insert(100,a);
        }
        if out.get(&100).and_then(|a|a.limits.interdict)!=dec::<Option<(Ptr,u32)>>(&r["tracked"]){
            *errors.entry("intercept".into()).or_default()+=1;
        }
        tracking+=usize::from(!r["tracked"].is_null());
        for phase in ["before","after"]{
            if phase=="after"{plan.mobile.protect(&v,u,r["role"].as_str().unwrap(),&mut out);}
            let a=&out[&100];let e=&r[phase];
            let (kind,max,alts)=match &a.step{
                Step::Move{max,alternatives,..}=>(if a.limits.attack_move{"attack_move"}else{"move"},*max,alternatives.iter().map(|p|vector(*p)).collect::<Vec<_>>()),
                Step::Attack=>("attack",0.,vec![]),Step::Hold=>("hold",0.,vec![]),_=>unreachable!()
            };
            let equal=match (a.goal(),dec::<Option<Vector>>(&e[2])){
                (None,None)=>true,(Some(q),Some(p))=>withdraw::length(p,q)<=1e-9,_=>false
            };
            let check=kind==e[0]&&a.reason==e[1]&&equal&&a.target==e[3]&&a.stop()==dec::<f64>(&e[4])&&max==dec::<f64>(&e[5])&&
                a.safety==e[6]&&a.stationary==e[7]&&a.tower_safe==e[8]&&alts==dec::<Vec<Vector>>(&e[9])&&a.threats==dec::<Vec<(Ptr,f64)>>(&e[10]);
            if !check{
                let n=errors.entry(format!("{phase} {}",e[1])).or_default();*n+=1;
                if *n<=1{println!("{name} {phase} {kind} {} {:?} {} {:?} {:?} vs {e}",a.reason,a.goal(),a.target,alts,a.threats);}
            }
        }
        plan.awareness.observe(&v);
    }
    println!("{} avoidance frames {tracking} AA vs disks {errors:?}",cases.len());
    assert_eq!(cases.len(),312);assert!(tracking>0);assert!(errors.is_empty());
}

#[test]
fn drain_protection_and_receipts(){
    let Some((mut w,dir))=replay_setup()else{return};
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("drain.json")).unwrap()).unwrap();
    map(&mut w,false);
    let mut dr=drain::Drain::default();let(mut sales,mut no,mut errors)=(0,0,0);
    for(i,r)in cases.iter().enumerate(){
        if r["reset"]==true{dr=drain::Drain::default();}
        let mut s=state(&mut w,r);
        let h=&mut s.houses[0];
        h.faction=dec(&r["nation"]);h.power_output=dec(&r["output"]);h.power_drain=dec(&r["draw"]);
        for (u,x)in s.objects.iter_mut().zip(r["units"].as_array().unwrap()){
            u.destination=dec::<Option<Pos>>(&x[13]).map(ground::xy);
            u.immobilized=dec(&x[14]);
        }
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut out=Actions::new();
        for x in r["actions"].as_array().unwrap(){
            let (ptr,uid)=(dec::<Ptr>(&x[0]),dec::<u32>(&x[1]));
            if v.snap.index[&ptr].unique_id!=uid{continue}
            let mut a=Action::direct(Purpose::Fire,if x[2]=="attack"{Step::Attack}else{Step::Hold},dec::<Option<(u32,u32)>>(&x[5]).map_or(0,|k|k.0),"test");
            a.safety=dec(&x[3]);a.limits.egress=dec(&x[4]);a.limits.interdict=dec(&x[6]);
            out.insert(ptr,a);
        }
        dr.observe(&snap,1,&out);dr.frame=Some(dec(&r["at"]));
        let mut p=Plan::default();dr.respond(&v,&mut p,dec(&r["low"])).unwrap();
        let expected=dec::<Vec<(u32,i32,bool)>>(&r["log"]);
        let mut got=vec![];
        while !p.orders.is_empty(){
            let q=p.orders.remove(0);
            assert_eq!((q.op,q.kind,q.heap,q.flag),(5,0,0,0));
            dr.sent(q);
            let ok=expected.get(got.len()).is_none_or(|x|x.2);
            dr.reply(q,ok);got.push((q.actor,q.seat,ok));
            sales+=1;no+=usize::from(!ok);dr.retries(&v,&mut p);
        }
        let mut result=dr.accepted.iter().map(|(&(p,id),&f)|(p,id,f)).collect::<Vec<_>>();result.sort_unstable();
        let retained=dec::<Vec<(u32,u32,u32)>>(&r["retained"]);
        if got!=expected||result!=retained{
            errors+=1;
            if errors<=6{println!("#{i} {} f{} got {got:?} {result:?} expect {expected:?} {retained:?}",r["test"],v.f)}
        }
    }
    println!("{} drain snapshots, {sales} sale requests, {no} refusals, {errors} mismatches",cases.len());
    assert_eq!(errors,0);
}

#[test]
fn far_objective_and_confirmed_short_leg(){
    struct Reply{attempts:Vec<Pos>,issued:Vec<Order>,accept:bool}
    impl Native for Reply{
        fn query(&mut self,mut r:ManeuverQuery)->Result<ManeuverQuery>{
            r.version=1;r.initial_recovery.clear();
            for p in &mut r.probes{
                assert_eq!((p.unit,p.unique_id,p.owner,p.target),(100,200,1,0));
                let q=p.goal.unwrap();self.attempts.push((q.x,q.y));
                p.valid=true;p.reachable=self.attempts.len()>1;p.waypoint=p.goal;
            }
            Ok(r)
        }
        fn hold_marker(&self)->bool{true}
        fn write(&mut self,q:Order,_:&str)->bool{self.issued.push(q);self.accept}
    }
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let data=serde_json::json!({"frame":30,"houses":[[1,1,false,0],[2,2,false,0]],"units":[
        [100,200,1,"HTNK",1,2688,2688,400,900,5,0,false,false],
        [101,201,2,"HTNK",1,10368,2688,400,900,5,0,false,false]]});
    let mut s=state(&mut w,&data);s.objects[0].opportunity_fire=true;
    let goal=mid((35,10));let leg=mid((12,10));let intel=crate::special::Intel::default();
    for k in 0..11{
        w.trees.clear();if k==7{w.trees.insert((12,10));}
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut io=Reply{attempts:vec![],issued:vec![],accept:k!=1};
        let mut p=Director::default();p.awareness.owners=vec![1];
        let mut squad=Squad{id:1,members:[100].into(),target:101,..Default::default()};
        squad.state.task=if k==10{Assignment::Direction}else{Assignment::Far};
        squad.state.route.goals.insert(100,if k==3{leg}else{goal});
        squad.state.route.path=Some(if k==4{vec![goal]}else{vec![leg,goal]});
        if k==2{squad.rear.insert(100);}
        if k==5{squad.retreat=true;}
        if k==6{squad.state.released=true;}
        if k==8{squad.state.route.forbidden.insert((11,10));}
        if k==9{p.awareness.excluded.insert(100);}
        p.roster.squads.push(squad);
        let reason=if k==10{"T1TANK:advance direction (40, 10)"}else{"T1TANK:advance far side"};
        let a=Action::direct(Purpose::Advance,Step::Move{goal,stop:0.,exact:false,max:0.,alternatives:vec![leg]},101,reason);
        let mut dispatch=Dispatch::default();
        dispatch.submit(&v,&mut p,&mut io,Commands{orders:[(100,a)].into(),..Default::default()},&HashSet::new()).unwrap();
        assert_eq!(io.attempts,vec![goal,leg],"scenario {k}");
        assert_eq!(io.issued.len(),usize::from(k<=1||k==10),"scenario {k}");
        if let Some(q)=io.issued.first(){assert_eq!((q.kind,q.x,q.y),(0x77,leg.0,leg.1));}
        assert_eq!(p.roster.squads[0].state.route.goals[&100],if k==0||k==3||k==10{leg}else{goal},"scenario {k}");
    }
}


#[test]
fn assembly_respects_water_and_land_for_each_member(){
    use super::super::super::{member,Theater};
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let intel=crate::special::Intel::default();
    w.cfg.tactical.entry("Arabs".into()).or_default().insert("ROBO".into(),"T1TANK,3".into());
    for reg in ["ROBO","HTNK"]{
        let row=serde_json::json!({"frame":30,"houses":[[1,1,false,0],[2,2,false,0]],"units":[
            [100,1100,1,reg,1,3200,11904,180,600,5,0,false,false],
            [101,1101,1,"ROBO",1,4736,12160,180,600,5,0,false,false]]});
        let mut s=state(&mut w,&row);
        let mut env=Theater::default();
        let mut meeting=march::Assembly::default();
        for f in [30,210]{
            s.current_frame=f;
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            env.prepare(&v,&[1]);
            let team:Vec<_>=s.objects.iter().collect();
            let all:Members=team.iter().map(|&o|(o.pointer_self,member(&v,o,&env.reach))).collect();
            let g=meeting.gather(&v,env.revision,&team,&all,|_|true);
            assert!(g.launched.is_empty()&&g.reinforcements.is_empty());
            assert_eq!(g.steps.len(),2);
            if reg=="HTNK"{
                assert_eq!((meeting.goal,meeting.anchor),(None,0));
                assert!(g.steps.iter().all(|(_,step,_)|matches!(step,Step::Guard)));
            }else if f==30{
                assert_eq!((meeting.goal,meeting.anchor,meeting.two),(Some(mid((15,47))),100,true));
                assert!(g.steps.iter().all(|(_,step,_)|matches!(step,Step::Move{goal,..} if *goal==mid((15,47)))));
            }else{
                assert_eq!(meeting.goal,Some(mid((12,46))));
                assert!(meeting.failed.contains(&(15,47)));
            }
        }
    }
}


#[test]
fn assembly_keeps_the_squad_when_all_meeting_points_have_failed(){
    use super::super::super::member;
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    w.cfg.tactical.entry("Arabs".into()).or_default().insert("HTNK".into(),"T1TANK,3".into());
    let data=serde_json::json!({"frame":30,"houses":[[1,1,false,0],[2,2,false,0]],"units":[
        [100,1100,1,"NACNST",1,1152,1152,1000,3000,5,0,false,false],
        [101,1101,2,"NACNST",1,17536,5248,1000,3000,5,0,false,false],
        [102,1102,1,"HTNK",1,2688,5248,400,900,5,0,false,false],
        [103,1103,1,"HTNK",1,5248,5248,400,900,5,0,false,false],
        [104,1104,1,"HTNK",1,10368,5248,400,900,5,0,false,false]]});
    let intel=crate::special::Intel::default();
    let mut s=state(&mut w,&data);
    let mut ctx=Director::default();ctx.awareness.owners=vec![1];
    ctx.roster.squads.push(Squad{id:1,members:[102,103,104].into(),target:101,..Default::default()});
    for (f,x) in [(30,Some(20)),(210,Some(10)),(390,Some(40)),(570,None),(750,None),(780,Some(25))]{
        s.current_frame=f;
        if f==780{
            for (o,x) in s.objects[2..].iter_mut().zip([6528,6579,6630]){o.coordinates=Some(ground::xy((x,5248)));}
        }
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        ctx.env.prepare(&v,&[1]);
        let team:Vec<_>=s.objects[2..].iter().collect();
        let all:Members=team.iter().map(|&o|(o.pointer_self,member(&v,o,&ctx.env.reach))).collect();
        let mut out=Actions::default();
        let body=ctx.launch(&v,0,&all,team,&mut out,|_|true);
        let squad=&ctx.roster.squads[0];
        assert_eq!(squad.members.len(),3);
        assert_eq!(squad.launched,f==780);
        assert!(!squad.state.released&&squad.rear.is_empty());
        assert_eq!(squad.state.assembly.goal,x.map(|x|mid((x,20))));
        if x.is_none(){
            assert_eq!(squad.state.assembly.failed.len(),3);
            assert_eq!(out.len(),3);
            assert!(out.values().all(|a|a.reason.contains("await reachable assembly")));
        }
        assert_eq!(body.iter().map(|u|u.pointer_self).collect::<Vec<_>>(),
            if f==780{vec![102,103,104]}else{vec![]});
    }
}

#[path="yuri_tests.rs"]
mod armored;

#[test]
fn marker_detour_cannot_be_overwritten_by_a_previous_squad(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let mut game=state(&mut w,&serde_json::json!({
        "frame":60,"houses":[[1,1,false,8],[2,2,false,0],[3,3,false,2]],
        "units":[[100,1100,1,"HTNK",1,2688,2688,400,900,5,0,false,false],
                 [101,1101,1,"HTNK",1,2944,2688,400,900,5,0,false,false],
                 [102,1102,1,"HTNK",1,3200,2688,400,900,5,0,false,false],
                 [103,1103,2,"MTNK",1,3712,2688,400,700,5,0,false,false]]
    }));
    let intel=crate::special::Intel::default();
    for cancel in [false,true]{
        game.current_frame=60;
        let mut planner=Director::default();
        let mut dispatch=Dispatch::default();
        let mut io=Validator{rows:Some(vec![(3,37,36,18,0)]),..Default::default()};
        {
            let snap=Snap::new(&intel,&w,&game,&[],[!0;4],0,io.rows.clone().unwrap());
            let v=View::build(&snap,&game.houses[0]);
            planner.begin(&v,&[&game.objects[0],&game.objects[1],&game.objects[2]]);
            let mut squad=Squad{id:2,members:[100,101,102].into(),home:true,target:103,..Default::default()};
            squad.state.task=Assignment::Field;
            planner.roster.squads.push(squad);
            let cmd=planner.start(&v,&[1],&HashSet::new(),&HashMap::new(),&Default::default(),&[]).unwrap();
            assert!(planner.preview()&&planner.waiting());
            assert_eq!(planner.flags.selected.len(),3);
            assert_eq!(cmd.orders.len(),3);
            assert!(cmd.orders.values().all(|a|a.reason.starts_with("COORD:")));
            if cancel{io.change=Some(vec![]);}
            dispatch.submit(&v,&mut planner,&mut io,cmd,&HashSet::new()).unwrap();
            if cancel{
                assert!(!planner.waiting()&&io.writes.is_empty());
                assert_eq!(planner.roster.squads[0].members.len(),3);
            }else{
                assert_eq!(io.writes.len(),3);
                while planner.waiting(){
                    let cmd=planner.resume(&v).unwrap();
                    for p in 100..=102{
                        if planner.waiting(){assert!(!cmd.orders.contains_key(&p),"old squad repeated {p}");}
                        else{assert!(cmd.orders[&p].reason.starts_with("COORD:"));}
                    }
                    dispatch.submit(&v,&mut planner,&mut io,cmd,&HashSet::new()).unwrap();
                }
                assert_eq!(io.writes.len(),3);
                assert!(planner.roster.squads.is_empty());
            }
        }
        game.current_frame=90;
        let snap=Snap::new(&intel,&w,&game,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&game.houses[0]);
        let cmd=planner.plan(&v,&[1],&HashSet::new(),&HashMap::new(),&Default::default(),&[]).unwrap();
        assert!(planner.flags.selected.is_empty());
        for p in 100..=102{
            assert!(cmd.owned.contains(&p)&&!planner.awareness.excluded.contains(&p));
            assert!(!cmd.orders.get(&p).is_some_and(|a|a.reason.starts_with("COORD:")));
        }
    }
}



// Keep the same controller as exclusions expire, a following target moves,
// and the original issuer loses control of that target.
#[test]
fn marker_claims_and_following_survive_only_the_original_assignment(){
    let Some((mut w,dir))=replay_setup()else{return};
    let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("flags.json")).unwrap()).unwrap();
    map(&mut w,false);
    for start in [5usize,13]{
        let mut d=Director::default();
        for i in start..start+3{
            let r=&rows[i];
            let s=state(&mut w,r);
            let intel=crate::special::Intel::default();
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,dec(&r["flags"]));
            let v=View::build(&snap,&s.houses[0]);
            let excluded=dec::<HashSet<Ptr>>(&r["excluded"]);
            let mut cmd=d.start(&v,&[1],&excluded,&HashMap::new(),&Default::default(),&[]).unwrap();
            let mut count=0;
            while d.waiting(){assert!(count<30);count+=1;cmd=d.resume(&v).unwrap();}
            let expected=dec::<Vec<(Ptr,i32,u32,Ptr,Pos)>>(&r["chosen"]);
            let got=d.flags.selected.iter().map(|(&p,z)|(p,z.issuer,z.serial,z.leader,z.goal)).collect::<Vec<_>>();
            assert_eq!(got,expected,"step {i}");
            let selected=cmd.orders.iter().filter(|(_,a)|a.reason.starts_with("COORD:")).collect::<Vec<_>>();
            assert_eq!(selected.len(),expected.len());
            for row in r["result"].as_array().unwrap(){
                let a=&cmd.orders[&dec::<u32>(&row[0])];
                assert_eq!(a.reason,row[1].as_str().unwrap());
                assert_eq!(a.goal(),dec::<Option<Vector>>(&row[3]));
            }
            if i==7{
                assert!(d.flags.rows.is_empty()&&d.flags.acknowledged.is_empty());
                assert!(d.awareness.excluded.is_empty());
            }
        }
    }
}

// Use a one-worker pool. Change an allied marker after the provisional
// command and before the queued continuation obtains that worker.
#[test]
fn queued_marker_change_drops_the_continuation_before_resume(){
    use std::sync::{atomic::{AtomicU32,Ordering::SeqCst},mpsc::sync_channel};
    use std::time::Duration;
    use crate::bridge::MarkerView;
    let Some((mut w,dir))=replay_setup()else{return};
    let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("flags.json")).unwrap()).unwrap();
    map(&mut w,false);
    let s=state(&mut w,&rows[17]);
    let intel=crate::special::Intel::default();
    let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,dec(&rows[17]["flags"]));
    let v=View::build(&snap,&s.houses[0]);
    let mut team=vec![Brain::new(1,1)];
    let mut plans=vec![(Plan::default(),0)];
    let pool=rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let words:[AtomicU32;83]=std::array::from_fn(|_|AtomicU32::new(0));
    let publish=|mem:&[AtomicU32;83],seq:u32,x:u32|{
        mem[0].store(seq-1,SeqCst);
        for (i,t) in [20,1,3,1,x,16,0].into_iter().enumerate(){mem[i+1].store(t,SeqCst);}
        mem[0].store(seq,SeqCst);
    };
    publish(&words,2,36);
    let (release,wait)=sync_channel::<()>(1);
    let (ready,ack)=sync_channel::<()>(1);
    pool.spawn(move||{ready.send(()).unwrap();wait.recv_timeout(Duration::from_secs(5)).unwrap();});
    ack.recv_timeout(Duration::from_secs(2)).unwrap();
    let early=team[0].director.start(&v,&[1],&HashSet::new(),&HashMap::new(),&Default::default(),&[]).unwrap();
    assert!(team[0].director.preview()&&team[0].director.waiting());
    assert_eq!(early.orders[&100].goal(),Some((9344.,4736.)));
    plans[0].0.maneuver=Some(early);
    plans[0].0.resumed=true;
    let mut batches=0;
    let mut shared=&words;
    pool.in_place_scope(|scope|{
        scope.spawn(|_|{
            Brain::finish_tactics(&mut team,&snap,&mut plans,&mut shared,|mem|Some(MarkerView::new(|n|&mem[n])),|_,_,_,p|{
                let _=p.maneuver.take().unwrap();batches+=1;
                Ok(())
            }).unwrap();
        });
        publish(&words,4,15);
        release.send(()).unwrap();
    });
    assert_eq!(batches,1);
    assert!(plans[0].0.maneuver.is_none()&&plans[0].0.maneuver_error.is_none());
    assert!(team[0].director.flags.stale&&!team[0].director.waiting());
    // resume() would have consumed and acknowledged the old order.
    assert!(team[0].director.flags.acknowledged.is_empty());
    assert!(!team[0].director.preview());
}


include!("marker_replay.rs");
