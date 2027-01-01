use super::*;
use super::super::coordination::tests::{map,state};
use super::super::desolator::tests::{fixture,record,equal};
use crate::brain::directions::tests::replay_setup;
use serde_json::{Value,json};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}

#[test]
fn mixed_allied_crews(){verify("allied-inputs",(160,309,151,0))}
#[test]
fn selected_targets(){verify("target-inputs",(161,433,433,0))}
fn verify(dataset:&str,totals:(usize,usize,usize,usize)){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    w.cfg.tactical.get_mut("Maneuver").unwrap().insert("TankPressureDistance".into(),"1".into());
    let file=std::fs::File::open(dir.parent().unwrap().join(format!("{dataset}.json.gz"))).unwrap();
    let items:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut issues=BTreeMap::<String,usize>::new();let mut count=0;let mut checked=0;
    for(i,seq)in items.iter().enumerate(){
        let mut director=Director::default();
        for row in seq{
            let (vehicle,crew)=dec(&row["recipe"]);
            w.cfg.passengers.insert("BFRT1".into(),crate::config::Recipe{vehicle,crew});
            let mut s=state(&mut w,row);
            s.houses[0].faction=dec(&row["nation"]);
            for (o,extra) in s.objects.iter_mut().zip(row["extra"].as_array().unwrap()){
                o.current_weapon_number=dec(&extra[0]);o.transporter=dec(&extra[1]);o.in_limbo=dec(&extra[2]);o.on_map=!o.in_limbo;
                o.immune_radiation=dec(&extra[3]);
            }
            let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);
            let v=View::build(&snap,&s.houses[0]);let who=dec::<u32>(&row["who"]);let u=snap.index[&who];
            let role=role_for(&v,u);
            count+=1;
            assert_eq!(role,row["role"],"scene {i} {who} {} {}",row["case"],v.w.name(u));
            if !row["original"].is_null(){assert_eq!(loaded(&v,u),row["original"],"scene {i}");}
            if row["normalize"]==true{continue}
            let result=director.plan(&v,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
            let action=result.orders.get(&who);
            let got=if let Some(a)=action{
                let mut rec=record(a);
                let(max,alts,exact)=if let Step::Move{max,alternatives,exact,..}=&a.step{(*max,alternatives.iter().copied().map(vector).collect(),*exact)}else{(0.,vec![],false)};
                let alts=a.precise.as_ref().map_or(alts,|(_,p)|p.clone());
                rec.as_array_mut().unwrap().extend([json!(max),json!(alts),json!(exact)]);
                rec
            }else{Value::Null};
            // Empty BFRTs still have a 5.5-cell gun. Only the three
            // in-range reserve cases change from a guard post to a shot.
            let shot;
            let want=if dataset=="allied-inputs"&&matches!(i,71|75|79)&&row["frame"]==30{
                assert_eq!(row["expected"][3],"await sufficient field force:frontier");
                assert_eq!(v.w.name(u),"BFRT");
                assert!(v.in_range(u,snap.index[&102]));
                shot=json!(["attack",null,102,"T1TANK:reserve fire",0,false,false,false,false,0,[],false]);
                &shot
            }else{&row["expected"]};
            checked+=1;
            if !equal(want,&got){
                let field=(0..12).find(|&k|!equal(&want[k],&got[k]));
                let key=format!("{} -> {} {field:?}",want[3],got[3]);
                let n=issues.entry(key).or_default();
                if *n<1{eprintln!("scene {i} {} {} got {got} need {want}",row["case"],v.f);}
                *n+=1;
            }
        }
    }
    eprintln!("{} sequences {count} roles {checked} actions {issues:?}",items.len());
    assert_eq!((items.len(),count,checked,issues.len()),totals);
}
#[test]
fn all_six_recipes(){
    let Some((w,_))=replay_setup()else{return};
    let data=&w.cfg.passengers;
    assert_eq!(data.len(),6);
    for (key,t,parts)in [
        ("GGIFV","FV",vec!["GGI"]),("BFRT1","BFRT",vec!["E1","E1","GGI","GGI","GGI"]),
        ("GHOSTFV","FV",vec!["GHOST"]),("ENGIFV","FV",vec!["ENGINEER"]),("DESOHTK","HTK",vec!["DESO"]),("SNIPEFV","FV",vec!["SNIPE"])
    ]{
        assert_eq!(data[key].vehicle,t);
        assert_eq!(data[key].crew,parts);
    }
    for (input,n)in [("E1*2 +GGI*3",5),("E1*20",20),("E1*0",0),("E1*21",0),("E1*20+E1",0),("E1+",0),("*2",0),("E1*NaN",0),("",0)]{
        let mut unit=crate::config::Data::new();
        unit.insert("Passengers".into(),vec![vec!["A".into(),"C".into(),input.into()]]);
        let parsed=crate::config::passengers(&unit);
        if n>0{assert_eq!(parsed.unwrap()["A"].crew.len(),n)}else{assert!(parsed.is_err())}
        let rows=unit.get_mut("Passengers").unwrap();rows.push(rows[0].clone());assert!(crate::config::passengers(&unit).is_err());
    }
}

#[test]
fn stance24_live_foundation_egress(){
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let get=|path:&std::path::Path|GameState::decode(&*std::fs::read(path).unwrap()).unwrap();
    for (tag,uid,house) in [("lan24-board64r2",1039798u32,3),("lan24-gi64r2",1073825,2),("lan24-gi64s",1074081,2),
            ("lan24-gi68",1073675,3),("lan24-gi68",1073689,3),("lan24-gi69cr3",1074000,2)]{
        let dir=root.join("rooms").join(tag);
        let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
        let init=get(&dir.join("initial.pb"));
        let s=get(&root.join("resume24/stance-exit").join(format!("{tag}.pb")));
        let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
        let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&map).unwrap();
        let pid=std::str::from_utf8(load("p0/nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
        w.refresh_specs(&dir.join("p0"),pid,&init);
        w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
        let intel=crate::special::Intel::default();
        let snap=fixture(&intel,&w,&s);
        let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==house).unwrap());
        let u=*v.own.iter().find(|u|u.unique_id==uid).unwrap();
        let p=u.pointer_self;
        assert!(v.snap.footprint().contains(&point(u)));
        let dir=Director::default();
        let mut out=Actions::new();
        dir.allied_contact(&v,&[u],&mut out);
        if tag=="lan24-board64r2"{
            assert_eq!(u.current_mission,2);
            assert!(u.destination.is_some_and(|x|!snap.footprint().contains(&road::cell((x.x,x.y)))));
            assert!(out.is_empty(),"let the real exit move finish before deployment");
            let mut stationary=u.clone();
            stationary.current_mission=5;stationary.destination=None;
            dir.allied_contact(&v,&[&stationary],&mut out);
        }
        let a=&out[&p];
        println!("{tag} {uid} {:?} {} {:?}",point(u),a.reason,a.goal());
        assert!(a.limits.egress&&a.limits.toggle.is_none(),"stop deploying inside a building: {tag}");
        let dest=coordinates(a.goal().unwrap());
        assert!(!snap.footprint().contains(&road::cell(dest)));
        if matches!(tag,"lan24-gi68"|"lan24-gi69cr3"){
            struct Capture{rows:Vec<Value>,written:Vec<Order>}
            impl Native for Capture{
                fn hold_marker(&self)->bool{true}
                fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
                    q.version=1;
                    for probe in &mut q.probes{
                        let way=probe.goal.unwrap();
                        let x=self.rows.iter().find(|r|r[1]==probe.unique_id&&r[4]==json!([way.x,way.y])).unwrap();
                        assert_eq!(probe.unit,x[0].as_u64().unwrap()as u32);
                        assert_eq!(serde_json::json!([way.x,way.y]),x[4]);
                        assert_eq!(probe.stop_cells,x[5].as_f64().unwrap());
                        assert_eq!(probe.max_cells,x[6].as_f64().unwrap());
                        probe.valid=true;probe.reachable=true;probe.waypoint=Some(way);
                        probe.distance_cells=x[11].as_f64().unwrap();
                    }
                    Ok(q)
                }
                fn write(&mut self,o:Order,_:&str)->bool{self.written.push(o);true}
            }
            let record=if tag=="lan24-gi68"{"actual68.json"}else{"actual69cr3.json"};
            let mut check=Capture{rows:serde_json::from_slice(&std::fs::read(root.join("resume24/stance-exit").join(record)).unwrap()).unwrap(),written:vec![]};
            if tag=="lan24-gi69cr3"{
                let g=&w.ground;let i=w.nav.idx[&point(u)]as usize;
                println!("source {:?} land {} walk {} single {} start {} direct {}",raw(u),g.land[i],g.edges[i].len(),g.infantry[i].len(),march::start(&v,u),march::direct_to(&v,u,vector(dest),None));
                let mut d=Director::default();d.awareness.owners=vec![v.h.self_];
                d.protect_orders(&v,&[u],false,&mut out).unwrap();
                assert!(out[&p].tower_safe);
                assert!(!march::direct_to(&v,u,vector(dest),None));
                assert!(march::foundation_exit(&v,u,dest));
                for bad in [raw(u),(dest.0-512,dest.1),mid((point(u).0+1,point(u).1))]{
                    assert!(!march::foundation_exit(&v,u,bad));
                }
                for wrong in [Object{pointer_house:0,..u.clone()},Object{transporter:p,..u.clone()},
                    Object{object_type:1,..u.clone()},Object{health:0,..u.clone()},Object{on_bridge:true,..u.clone()}]{
                    assert!(!march::foundation_exit(&v,&wrong,dest));
                }
            }
            let a=&out[&p];
            let mut cmds=Commands::default();
            cmds.orders.insert(p,a.clone());
            Dispatch::default().submit(&v,&mut Director::default(),&mut check,cmds,&Default::default()).unwrap();
            assert_eq!(check.written.len(),1);
            let q=check.written[0];
            assert_eq!((q.heap,q.kind,q.x,q.y),(u.unique_id,0x79,dest.0,dest.1),"must exit actual building to a safe adjacent cell");
        }
        let mut moving=u.clone();
        moving.current_mission=2;
        moving.destination=Some(ground::xy(dest));
        out.clear();
        dir.allied_contact(&v,&[&moving],&mut out);
        assert!(!out.contains_key(&p));
        let mut there=moving.clone();
        there.current_mission=5;there.coordinates=moving.destination;there.destination=None;
        dir.allied_contact(&v,&[&there],&mut out);
        let armed=Object{deployed:true,..there.clone()};
        let need=v.enemy.iter().any(|t|w.in_range(&armed,t));
        assert_eq!(out.get(&p).and_then(|x|x.limits.toggle),need.then_some(true));
        if tag=="lan24-gi64r2"{
            assert!(need);
            let crossing=*v.own.iter().find(|u|u.unique_id==1074153).unwrap();
            dir.allied_contact(&v,&[crossing],&mut out);
            assert_eq!(out[&crossing.pointer_self].limits.toggle,Some(true));
        }
        let mut prior=Action::direct(Purpose::Guard,Step::Hold,0,"avoid");
        prior.safety=true;
        out.insert(p,prior);
        dir.allied_contact(&v,&[u],&mut out);
        assert!(out[&p].safety);
    }
}

#[test]
fn allied25_original_crew_orders(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    w.cfg.tactical.get_mut("Maneuver").unwrap().insert("TankPressureDistance".into(),"1".into());
    let file=std::fs::File::open(dir.parent().unwrap().join("resume25/allyops-cap1-cases.json")).unwrap();
    let rows:Vec<(Value,Value)>=serde_json::from_reader(file).unwrap();
    let mut output=vec![];
    let mut failures=0;
    let mut plan=Director::default();
    let mut prev=None;
    for (i,(r,expected))in rows.iter().enumerate(){
        let seq=dec::<usize>(&r["seq"]);
        if prev!=Some(seq){plan=Director::default();prev=Some(seq)}
        let mut s=state(&mut w,r);
        s.houses[0].faction=dec(&r["nation"]);
        for (o,extra)in s.objects.iter_mut().zip(r["extra"].as_array().unwrap()){
            o.current_weapon_number=dec(&extra[0]);o.transporter=dec(&extra[1]);o.in_limbo=dec(&extra[2]);
            o.on_map=dec(&extra[3]);o.immune_radiation=dec(&extra[4]);
        }
        let intel=crate::special::Intel::default();
        let snap=fixture(&intel,&w,&s);
        let v=View::build(&snap,&s.houses[0]);
        let who=dec::<u32>(&r["who"]);
        let u=snap.index[&who];
        let roles=dec::<Vec<u32>>(&r["roles"]).into_iter().map(|p|role_for(&v,snap.index[&p])).collect::<Vec<_>>();
        let result=plan.plan(&v,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
        let mut got=json!({"order":result.orders.get(&who).map(record),"roles":roles});
        if v.w.name(u)=="ROBO"{
            got["nav"]=json!([50,20].map(|y|march::allowed(&v,(40,y),march::domain(&v,u))));
        }
        if got["roles"]!=expected["roles"]||got["nav"]!=expected["nav"]||!equal(&got["order"],&expected["order"]){
            eprintln!("row {i} {} {got} need {expected}",r["name"]);failures+=1;
        }
        output.push(got);
    }
    if let Some(path)=std::env::var_os("NX_ALLYOPS_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&output).unwrap();
    }
    assert_eq!((output.len(),prev,failures),(16,Some(14),0));
}

#[test]
fn allied25_owner_recipes_and_safe_movement(){
    let Some((mut w,dir))=replay_setup()else{return};
    let base=w.cfg.tactical.clone();
    let file=std::fs::File::open(dir.parent().unwrap().join("resume25/ally-edges2.json")).unwrap();
    let corpus:Value=serde_json::from_reader(file).unwrap();
    let mut mismatches=vec![];let mut output=vec![];
    let mut barrier=None;
    for (i,row) in corpus["rows"].as_array().unwrap().iter().enumerate(){
        let (r,expected)=(&row[0],&row[1]);
        let mode=r["mode"].as_str().unwrap_or("");
        let kind=r["kind"].as_str().unwrap();
        if barrier!=Some(mode=="hole"){
            barrier=Some(mode=="hole");
            super::super::coordination::tests::terrain(&mut w,false,mode=="hole");
        }
        w.cfg.tactical=base.clone();
        w.cfg.tactical.get_mut("Maneuver").unwrap().insert("TankPressureDistance".into(),"1".into());
        for (section,edits)in r["edits"].as_object().unwrap(){
            for (key,role)in edits.as_object().unwrap(){
                w.cfg.tactical.get_mut(section).unwrap().insert(key.clone(),dec(role));
            }
        }
        let mut s=state(&mut w,r);
        s.houses[0].faction=dec(&r["nation"]);
        s.houses[2].faction=dec(&r["ally"]);
        for (o,a)in s.objects.iter_mut().zip(r["extra"].as_array().unwrap()){
            o.current_weapon_number=dec(&a[0]);o.transporter=dec(&a[1]);o.in_limbo=dec(&a[2]);o.on_map=dec(&a[3]);o.immune_radiation=dec(&a[4]);
        }
        let intel=crate::special::Intel::default();
        let snap=fixture(&intel,&w,&s);
        let v=View::build(&snap,&s.houses[0]);
        let p=dec::<u32>(&r["who"]);let u=snap.index[&p];
        let available=s.objects.iter().filter(|o|matches!(o.pointer_house,1|3)&&!o.in_limbo&&o.object_type!=6).collect::<Vec<_>>();
        let mut ctx=Director::default();ctx.awareness.owners=vec![1,3];
        let mut out=Actions::new();
        if matches!(mode,"protect"|"priority"|"safety"|"exit"|"wrong"|"return"|"retreat"|"front"|"base")||mode=="ordinary"&&kind=="fort"{
            let reason=match mode{"return"=>"FRMOV:return","retreat"=>"FRMOV:retreat","front"=>"FRMOV:front","base"=>"FRMOV:base",_=>"existing"};
            let mut a=Action::direct(Purpose::Guard,Step::Hold,dec(&r["target"]),reason);
            a.safety=mode=="safety";a.limits.egress=mode=="exit";a.limits.sentry=mode=="wrong";
            if mode=="priority"{ctx.awareness.priority.insert(p);}
            out.insert(p,a);
        }
        match kind{
            "crew"=>{},
            "fort"=>ctx.allied_contact(&v,&[u],&mut out),
            "sniper"|"repair"|"dolphin"=>ctx.allied_orders(&v,&available,&mut out),
            _=>panic!("{kind}")
        }
        let label=loaded(&v,u);
        let original=matches!(label,"FRMOV"|"FRYAOKONG"|"FRYAOSAI"|"GI"|"YAOKONG"|"YAOSAI"|"HAITUN"|"MCVMOV").then_some(label);
        let got=json!({"role":role_for(&v,u),"original":original,"order":out.get(&p).map(record)});
        if got["role"]!=expected["role"]||got["original"]!=expected["original"]||!equal(&got["order"],&expected["order"]){
            if mismatches.len()<8{eprintln!("{i} {kind} {mode} {got} vs {expected}");}
            mismatches.push(i);
        }
        output.push(got);
    }
    if let Some(path)=std::env::var_os("NX_ALLY_EDGE_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&output).unwrap();
    }
    eprintln!("{} alliances / fortress / sniper / repair / fleet rows, differences {mismatches:?}",output.len());
    assert_eq!((output.len(),mismatches.len()),(300,0));
}


// Match the assigned role against the passengers actually aboard, including
// a casualty whose transport pointer has not yet been cleared by the engine.
#[test]
fn france_loses_one_gunner_between_plans(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let roster=["GGI","GGI","GGI","E1","E1"];
    w.cfg.passengers.insert("BFRT1".into(),crate::config::Recipe{
        vehicle:"BFRT".into(),crew:roster.iter().map(|&name|name.to_owned()).collect()
    });
    let mut row=json!({
        "frame":30,"houses":[[1,1,false,0],[2,2,false,0],[3,3,false,2]],
        "units":[
            [100,1100,1,"GACNST",1,1664,5760,1000,3000,5,0,false,false],
            [101,1101,1,"BFRT",1,2688,5504,600,2000,5,0,false,false],
            [102,1102,2,"HTNK",1,3968,5504,400,900,5,0,false,false]
        ]
    });
    for (i,&name) in roster.iter().rev().enumerate(){
        let (hp,cost)=if name=="E1"{(125,200)}else{(100,400)};
        row["units"].as_array_mut().unwrap().push(json!([103+i,1103+i,1,name,1,2688,5504,hp,cost,5,0,false,false]));
    }
    let mut s=state(&mut w,&row);s.houses[0].faction="French".into();
    for o in &mut s.objects[3..]{o.transporter=101;o.in_limbo=true;}
    let mut director=Director::default();
    let intel=crate::special::Intel::default();
    for (frame,size,expect)in [(30,5,"FRYAOSAI"),(60,4,"YAOSAI")]{
        s.current_frame=frame;
        if frame==60{s.objects.last_mut().unwrap().health=0;}
        let snap=fixture(&intel,&w,&s);
        let v=View::build(&snap,&s.houses[0]);
        assert_eq!(snap.crews[&101].len(),size);
        let result=director.plan(&v,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
        assert_eq!(loaded(&v,snap.index[&101]),expect);
        if frame==30{
            let action=&result.orders[&101];
            assert!(action.reason.starts_with("FRYAOSAI:"),"{}",action.reason);
        }
    }
}
