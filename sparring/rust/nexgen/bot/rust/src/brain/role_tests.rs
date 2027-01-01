use super::*;
use super::coordination::tests::{map,state};
use super::desolator::tests::{fixture,record,equal};
use crate::brain::directions::tests::replay_setup;
use serde_json::{json,Value};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}

#[test]
fn field_rejoin_pair_and_idle_air_defense(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let mut s=state(&mut w,&json!({"frame":210,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
        [100,1100,1,"NACNST",0,1408,1408,1000,3000,5,0,false,false],
        [101,1101,1,"HTNK",1,3712,9344,400,900,0,0,false,false],
        [102,1102,1,"HTNK",1,3968,9344,400,900,0,0,false,false],
        [103,1103,1,"HTNK",1,13440,4480,400,900,5,0,false,false],
        [104,1104,1,"HTNK",1,13696,4480,400,900,5,0,false,false],
        [105,1105,1,"HTNK",1,13440,4736,400,900,5,0,false,false],
        [106,1106,1,"HTK",1,2432,1920,180,500,5,0,false,false]
    ]}));
    let intel=Default::default();let mut d=Director::default();
    for frame in [210,254,255,259,302,347]{
        s.current_frame=frame;
        for u in &mut s.objects[1..3]{u.speed_percentage=if frame==259{0.5}else{0.};}
        if frame==302{s.objects[1].unique_id+=1000;s.objects[2].target_object=777;}
        let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
        let tanks:Vec<_>=(101..=105).map(|p|snap.index[&p]).collect();
        let mut out=Actions::new();d.awareness.owners=vec![1];
        // A reserve group spawned outside must not cover itself and wait
        // forever instead of participating in the next allocation.
        if frame==210{
            d.watch.field_units(&v,&tanks,&[]);
            for &u in &tanks{
                let a=d.watch.guard(&v,&d.awareness,u,"await sufficient field force",false,false);
                assert_ne!(a.purpose,Purpose::Join);
            }
        }
        let front=Squad{id:7,members:(103..=105).collect(),launched:true,..Default::default()};
        d.watch.field_units(&v,&tanks,&[front]);
        d.anti_air(&v,snap.index[&106],&mut out);
        assert!(out[&106].reason.ends_with(":cover field")&&out[&106].goal().is_some(),"{:?}",out[&106]);
        if frame==347{d.awareness.priority.insert(101);}
        d.rejoin_stalled(&v,&tanks,&mut out);
        for p in 101..=105{
            if matches!(frame,255|259)&&p<=102{
                let q=out[&p].goal().unwrap();
                assert!(march::d(q,raw(tanks[2]))<gap(raw(snap.index[&p]),raw(tanks[2])));
            }else{assert!(!out.contains_key(&p),"frame {frame} {p}");}
        }
    }
}

#[test]
fn field_retiring_pair_leaves_after_disengaging(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let mut s=state(&mut w,&json!({"frame":200,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
        [100,1100,1,"NACNST",0,1408,1408,1000,3000,5,0,false,false],
        [101,1101,1,"HTNK",1,9600,9344,400,900,0,0,false,false],
        [102,1102,1,"HTNK",1,9856,9344,400,900,0,0,false,false],
        [103,1103,1,"HTNK",1,13440,4480,400,900,5,0,false,false],
        [104,1104,2,"MTNK",1,13696,4480,300,700,5,0,false,false]
    ]}));
    let intel=Default::default();let mut d=Director::default();
    d.awareness.owners=vec![1];
    let squad=Squad{id:7,retreat:true,members:(101..=103).collect(),..Default::default()};
    for frame in [200,244,245,249,260,311]{
        s.current_frame=frame;
        if frame==249{s.objects[1].speed_percentage=0.5;}
        if frame==260{
            s.objects[1].speed_percentage=0.;s.objects[1].unique_id+=1000;
            s.objects[2].target_object=104;
        }
        if frame==311{d.awareness.priority.insert(101);}
        let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
        let team:Vec<_>=(101..=103).map(|p|snap.index[&p]).collect();
        let mut out=Actions::new();
        for &u in &team{
            withdraw::stop(&squad,u,"T1TANK:await squad disengagement",&mut out);
        }
        d.rejoin_stalled(&v,&team,&mut out);
        for &u in &team{
            let a=&out[&u.pointer_self];
            assert!(a.safety&&a.purpose==Purpose::Withdrawal&&a.squad==7);
            if matches!(frame,245|249)&&u.pointer_self!=103{
                let q=a.goal().unwrap();
                assert!(march::d(q,raw(snap.index[&100]))<gap(raw(u),raw(snap.index[&100])));
                assert!(march::d(q,raw(u))<=7.);
            }else{assert!(a.goal().is_none());}
        }
    }
}

#[test]
fn field_local_support_before_yard_deploys(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let s=state(&mut w,&json!({"frame":12,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
        [101,1101,1,"HTNK",1,6528,5248,400,900,0,0,false,false],
        [102,1102,1,"HTNK",1,7040,5248,400,900,0,0,false,false],
        [103,1103,1,"HTNK",1,7296,5248,400,900,0,0,false,false],
        [104,1104,1,"HTNK",1,10624,5248,400,900,0,0,false,false],
        [105,1105,1,"HTNK",1,7552,5248,400,900,0,0,false,false],
        [201,1201,2,"HTNK",1,5248,5248,400,900,0,0,false,false]
    ]}));
    let intel=Default::default();let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
    let mut d=Director::default();d.awareness.owners=vec![1];d.awareness.priority.insert(105);
    let team:Vec<_>=(101..=105).map(|p|snap.index[&p]).collect();
    for grade in [-1,0,1,2]{
        d.awareness.scenario_grade=Some(grade);
        let mut out=Actions::new();
        for &u in &team{
            out.insert(u.pointer_self,d.watch.guard(&v,&d.awareness,u,"await sufficient field force",false,false));
        }
        assert!(matches!(out[&101].step,Step::Attack));
        d.reserve_support(&v,&team,&mut out).unwrap();
        for p in 102..=105{
            let a=&out[&p];
            if grade>0&&p<=103{
                assert_eq!(a.target,201);assert!(a.goal().is_some());
            }else{assert_eq!(a.target,0);assert!(matches!(a.step,Step::Hold));}
        }
    }
}

#[test]
fn field_spread_and_take_legal_shot(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let s=state(&mut w,&json!({"frame":201,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
        [101,1101,1,"E1",1,3712,2944,100,200,5,0,false,false],
        [102,1102,1,"E1",1,3712,2944,100,200,5,0,false,false],
        [103,1103,1,"E1",1,3712,2944,100,200,5,0,false,false],
        [104,1104,1,"MTNK",1,8064,8064,300,700,5,0,false,false],
        [105,1105,1,"MTNK",1,8320,8064,300,700,5,0,false,false],
        [106,1106,2,"E2",1,9088,8064,100,100,5,0,false,false],
        [107,1107,2,"HTNK",1,11136,8064,400,900,5,0,false,false]
    ]}));
    let intel=Default::default();let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
    let mut orders:Actions=(101..=103).map(|p|(p,Action::direct(Purpose::Guard,Step::Hold,0,"JJ:frontier"))).collect();
    infantry::separate(&v,&[&s.objects[0],&s.objects[1],&s.objects[2]],&mut orders);
    let goals:HashSet<_>=orders.values().filter_map(Action::goal).map(|q|road::cell(withdraw::coordinates(q))).collect();
    assert_eq!(goals.len(),2);assert!(!goals.contains(&point(&s.objects[0])));
    let team=[snap.index[&104],snap.index[&105]];let foes=[snap.index[&106],snap.index[&107]];
    assert!(clash::press(&v,&team,&foes,Some(1)));
    assert!(!clash::press(&v,&team,&foes,Some(0)));
    assert!(!clash::press(&v,&team,&foes,Some(-1)));
    let t=clash::immediate(&v,team[0],&foes,None).unwrap();
    assert_eq!(t.pointer_self,106);
    assert!(clash::immediate(&v,team[0],&foes,Some(&HashMap::from([(106,100.)]))).is_none());
    assert!(matches!(clash::engage(&v,team[0],t,&[1],"test").step,Step::Attack));
}

#[test]
fn nest_joint_roster_and_priority() {
    let Some((mut w,_))=replay_setup() else{return};
    map(&mut w,false);
    let mut s=state(&mut w,&json!({"frame":201,"houses":[[1,1,false,6],[2,2,false,6],[3,3,false,8]],"units":[
        [100,1100,1,"GACNST",0,2688,2688,1000,3000,5,0,false,false],
        [101,1101,1,"MTNK",1,3712,2944,300,700,5,0,false,false],
        [102,1102,2,"LTNK",1,3712,3200,300,700,5,0,false,false],
        [103,1103,2,"BRUTE",1,3456,2944,200,500,5,0,false,false],
        [104,1104,1,"ADOG",1,3456,3200,100,200,5,0,false,false],
        [105,1105,1,"MGTK",1,3968,3456,300,1000,5,0,false,false],
        [106,1106,2,"YURI",1,3968,2688,100,800,5,0,false,false],
        [107,1107,1,"ROBO",1,3968,2944,200,600,5,0,false,false],
        [108,1108,2,"YACNST",0,2688,3968,1000,3000,5,0,false,false],
        [109,1109,3,"NACNST",0,13440,3456,1000,3000,5,0,false,false]
    ]}));
    s.houses[0].faction="French".into();s.houses[1].faction="YuriCountry".into();
    let intel=Default::default();
    let mut snap=fixture(&intel,&w,&s);
    snap.allies.teams=vec![vec![1,2],vec![3]];snap.allies.ready=true;
    let v=View::team(&snap,&s.houses[0],&[1,2]);
    for (p,r) in [(101,"NESTMOV"),(102,"NESTMOV"),(103,"NESTDOGMOV"),(104,"NESTDOGMOV"),(106,"JJ"),(107,"YAOKONG")] {
        assert_eq!(active_role(&v,snap.index[&p]),r);
    }
    assert!(!allied::french(&v,snap.index[&101]));
    assert!(!allied::french(&v,snap.index[&107]));
    let mut d=Director::default();
    let a=d.plan(&v,&[1,2],&HashSet::from([105]),&Default::default(),&Default::default(),&[]).unwrap();
    assert!(!a.owned.contains(&105)&&!a.orders.contains_key(&105));
    let squad=d.roster.squads.iter().find(|q|q.members.contains(&101)&&q.members.contains(&102)).unwrap();
    assert_eq!(squad.state.task,Assignment::Pressure);
    assert_eq!(squad.target,109);
    for p in [103,104] {assert_eq!(d.followers.get(&p),Some(&squad.id));}
    eprintln!("joint pressure {:?} dog and brute {:?} reserved 105",squad.members,d.followers);
    snap.allies.teams=vec![vec![1],vec![2],vec![3]];
    let solo=View::build(&snap,&s.houses[0]);
    assert!(allied::french(&solo,snap.index[&101])&&allied::french(&solo,snap.index[&107]));
    assert_eq!(active_role(&solo,snap.index[&104]),"DOGTANK");
    assert_eq!(active_role(&solo,snap.index[&106]),"JJ");
    d.plan(&solo,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
    assert!(d.roster.squads.iter().all(|q|q.state.french&&!q.members.contains(&102)));
}

#[test]
fn nest_micro_and_reassignment() {
    let Some((mut w,_))=replay_setup() else{return};
    map(&mut w,false);
    let mut s=state(&mut w,&json!({"frame":245,"houses":[[1,1,false,6],[2,2,false,6],[3,3,false,8]],"units":[
        [101,1101,1,"TELE",1,5248,5248,150,1000,5,0,false,false],
        [102,1102,1,"MIND",1,5248,5504,500,1750,5,0,false,false],
        [103,1103,2,"BFRT",1,5248,4992,600,2000,5,0,false,false],
        [104,1104,2,"GGI",1,5248,4992,100,400,5,0,false,false],
        [105,1105,2,"ADOG",1,3712,4992,100,200,5,0,false,false],
        [106,1106,2,"ROBO",1,3712,4736,200,600,5,0,false,false],
        [107,1107,3,"HTNK",1,6272,5248,400,900,5,0,false,false],
        [108,1108,1,"LTNK",1,8832,5248,300,700,5,0,false,false]
    ]}));
    s.houses[0].faction="YuriCountry".into();s.houses[1].faction="French".into();
    s.objects[3].transporter=103;s.objects[3].in_limbo=true;
    let intel=Default::default();
    let mut d=Director::default();
    d.awareness.owners=vec![1,2];
    {
        let snap=fixture(&intel,&w,&s);let v=View::team(&snap,&s.houses[0],&[1,2]);
        let tanks=[snap.index[&101],snap.index[&102],snap.index[&103]];
        let mut a:Actions=tanks.iter().map(|o|(o.pointer_self,Action::direct(Purpose::Fire,Step::Attack,107,"contact"))).collect();
        yuri::magnetrons(&v,&tanks,&mut a);
        yuri::contacts(&v,&tanks,&Default::default(),&mut a);
        d.allied_contact(&v,&tanks,&mut a);
        for p in [101,102,103]{eprintln!("unit {p} {} {:?} attack_move={}",a[&p].reason,a[&p].goal(),a[&p].limits.attack_move);}
        assert!(a[&101].limits.attack_move&&a[&101].goal().unwrap().0<5248.);
        assert!(a[&102].reason.contains("mind control")&&a[&102].goal().unwrap().0<5248.);
        assert!(a[&103].reason.starts_with("NESTMOV:passenger"));
        d.escorts(&v,&[snap.index[&105]],&mut a);
        let near=d.escorts.reserve[&105];
        assert_ne!(near,-106);
    }
    for o in &mut s.objects[..3]{o.health=0;}
    for alive in [true,false]{
        if !alive{s.objects[7].health=0;}
        let snap=fixture(&intel,&w,&s);let v=View::team(&snap,&s.houses[0],&[1,2]);
        let mut a=Actions::new();
        d.escorts(&v,&[snap.index[&105]],&mut a);
        if alive{assert_eq!(d.escorts.reserve.get(&105),Some(&-108));}
        else{assert!(!d.escorts.reserve.contains_key(&105));assert!(a[&105].reason.contains("no tanks"));}
    }
    let p=w.ids["VIRUS"];s.objects[6].pointer_technotypeclass=p;s.objects[6].object_type=15;
    s.objects[6].coordinates=Some(ground::xy((4224,4992)));
    let snap=fixture(&intel,&w,&s);let v=View::team(&snap,&s.houses[0],&[1,2]);
    let mut a=Actions::new();d.escorts(&v,&[snap.index[&105]],&mut a);
    assert!(a[&105].reason.starts_with("DOGTANK:avoid"));
}

#[test]
fn country26_layers_and_assignment() {
    use crate::brain::{profiles::Catalog, reload};
    use std::{fs, sync::Arc};
    let Some((mut w,dir))=replay_setup()else{return};
    let root=dir.parent().unwrap();
    let cases:Vec<Value>=serde_json::from_slice(&fs::read(root.join("countries26/cases.json")).unwrap()).unwrap();
    let base:Value=serde_json::from_slice(&fs::read(root.join("roles26-2.json")).unwrap()).unwrap();
    map(&mut w,false);
    let mut s=state(&mut w,&base["aa"][0]);
    let intel=crate::special::Intel::default();
    let mut records=Vec::new();let mut issues=Vec::new();
    assert_eq!(cases.len(),15);
    for row in cases {
        let game=root.join("countries26").join(row["case"].as_str().unwrap());
        w.catalog=Arc::new(Catalog::base(&game).unwrap());
        assert_eq!(json!(w.catalog.countries.names.iter().collect::<BTreeMap<_,_>>()),row["names"],"{}",row["case"]);
        let mut sides=w.catalog.countries.sides.iter().collect::<Vec<_>>();
        sides.sort();assert_eq!(json!(sides),row["sides"]);
        for policy in row["tests"].as_array().unwrap(){
            w.cfg.tactical=reload::policy(&game.join(policy[0].as_str().unwrap())).unwrap();
            for sample in policy[1].as_array().unwrap() {
                let (nation,reg,expected,min):(String,String,String,i32)=dec(sample);
                let mut primary=None;
                // Resolve using the unit's owner, both for our units and for allies.
                for j in [0,2] {
                    s.houses[j].faction=nation.clone();
                    let snap=fixture(&intel,&w,&s);
                    let v=View::build(&snap,&s.houses[0]);
                    let actor=s.objects.iter().find(|o|o.pointer_house==s.houses[j].self_).unwrap();
                    let mut parts=super::super::for_name(&v,actor,&reg).split(',');
                    let role=parts.next().filter(|t|!t.is_empty()).unwrap_or("DUMMY");
                    let minimum=parts.next().map(|n|n.parse::<i32>().unwrap()).unwrap_or(0);
                    let got=(role.to_owned(),minimum);
                    if role!=expected || minimum!=min {
                        issues.push(json!([row["case"],policy[0],sample,j,got]));
                    }
                    if let Some(other)=&primary {assert_eq!(other,&got)}else{primary=Some(got)}
                    s.houses[j].faction="Arabs".into();
                }
                records.push(json!([row["case"],policy[0],nation,reg,primary]));
            }
        }
    }
    if let Some(path)=std::env::var_os("NX_COUNTRY26_RESULTS"){
        fs::write(path,serde_json::to_vec(&json!({"rows":records,"issues":issues})).unwrap()).unwrap();
    }
    eprintln!("15 registries, {} lookups per owner, {} differences {:?}",records.len(),issues.len(),issues.first());
    assert_eq!(records.len(),2745);
    assert!(issues.is_empty());
}

#[test]
fn roles26_aa_retention_and_brute_screen() {
    let Some((mut w,dir)) = replay_setup() else { return };
    let data: Value = serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("roles26-2.json")).unwrap()).unwrap();
    let intel = crate::special::Intel::default();
    let mut observations = vec![];
    let mut failures = 0;
    let mut roles = 0;
    map(&mut w,false);
    for row in data["aa"].as_array().unwrap() {
        let mut s = state(&mut w,row);
        let mut d = Director::default();
        if row["special"]==true {
            w.cfg.tactical.get_mut("Arabs").unwrap().insert("DRON".into(),"COUNTER_AA,3".into());
        }
        let mut bots = [crate::brain::Brain::new(1,1),crate::brain::Brain::new(3,3)];
        for tick in row["steps"].as_array().unwrap() {
            s.current_frame = dec(&tick["frame"]);
            let old: HashSet<Ptr> = dec(&tick["old"]);
            assert_eq!(old,d.escorts.aa);
            let snap = fixture(&intel,&w,&s);
            let v = View::build(&snap,&s.houses[0]);
            let mut goals = HashMap::new();
            for b in &mut bots {
                b.counter_targets = dec::<BTreeMap<String,i32>>(&tick["goals"][b.ptr.to_string()]).into_iter().collect();
                goals.extend(b.air_goals());
            }
            let ids: Vec<Ptr> = dec(&tick["available"]);
            let avail = ids.iter().map(|p|s.objects.iter().find(|o|o.pointer_self==*p).unwrap()).collect::<Vec<_>>();
            d.escorts.assign(&v,&avail,&goals);
            let mut actual = d.escorts.aa.iter().copied().collect::<Vec<_>>();
            actual.sort();
            let tasks: BTreeMap<_,_> = avail.iter().map(|&u|(u.pointer_self,d.escorts.task(&v,u))).collect();
            assert_eq!(json!(actual),tick["aa"]);
            assert_eq!(json!(tasks),tick["roles"]);
            roles+=avail.len();
            observations.push(json!([s.current_frame,actual,tasks]));
        }
    }
    let mut cliff = false;
    let joint: Value = serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("roles26-joint1.json")).unwrap()).unwrap();
    for (i,row) in data["brute"].as_array().unwrap().iter().chain(joint["brute"].as_array().unwrap()).enumerate() {
        if row["cliff"]!=cliff {cliff=!cliff;map(&mut w,cliff);}
        let mut s=state(&mut w,row);
        for h in &mut s.houses {if h.self_!=2 {h.faction="YuriCountry".into();}}
        for o in &s.objects {
            let weapon=crate::brain::tactics::weapon(&w.cfg,w.name(o));
            w.weapons.insert(o.pointer_technotypeclass,weapon);
        }
        let snap = fixture(&intel,&w,&s);
        let v = View::build(&snap,&s.houses[0]);
        let mut d=Director::default();
        d.awareness.owners=if i<84 {vec![1]} else {vec![1,3]};
        let units=interrupt::available(&v,&d.awareness.owners,&HashSet::new());
        let assignments:BTreeMap<_,_>=units.iter().map(|&o|(o.pointer_self,role(&v,o))).collect();
        assert_eq!(json!(assignments),row["roles"]);
        let mut orders=Actions::new();
        d.special_weapons(&v,&units,&mut orders);
        let actual=record(&orders[&100]);
        if !equal(&actual,&row["want"]) {
            if failures<6 {eprintln!("screen case {i}, got {actual} vs {}",row["want"]);}
            failures+=1;
        }
        observations.push(actual);
    }
    if let Some(path)=std::env::var_os("NX_ROLE26_RESULTS") {
        std::fs::write(path,serde_json::to_vec(&observations).unwrap()).unwrap();
    }
    eprintln!("{roles} AA assignments, {} observations, {failures} differences",observations.len());
    assert_eq!((observations.len(),failures),(200,0));
}

#[test]
fn roles26_production_to_air_defense() {
    let Some((mut w,dir))=replay_setup()else{return};
    let mut observations=vec![];
    let mut checked=0;
    for (all,file) in [(false,"roles26-flow1.json"),(true,"roles26-flowall1.json")] {
    let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join(file)).unwrap()).unwrap();
    map(&mut w,false);
    let intel=crate::special::Intel::default();
    let mut b=crate::brain::Brain::new(1,1);
    let mut d=Director::default();
    for tick in rows {
        let s=state(&mut w,&tick);
        let mut snap=fixture(&intel,&w,&s);
        if !all {snap.masks[3]=0;}
        let v=View::build(&snap,&s.houses[0]);
        let ids:Vec<Ptr>=dec(&tick["available"]);
        let avail=ids.iter().map(|p|s.objects.iter().find(|o|o.pointer_self==*p).unwrap()).collect::<Vec<_>>();
        assert_eq!(d.escorts.aa,dec::<HashSet<Ptr>>(&tick["prev"]));
        b.choose_units(&v,crate::brain::production::Intent::Normal);
        let targets=b.counter_targets.iter().collect::<BTreeMap<_,_>>();
        assert_eq!(json!(targets),tick["goals"],"frame {} {} x {}",v.f,tick["name"],tick["num"]);
        d.escorts.assign(&v,&avail,&b.air_goals());
        let roles:BTreeMap<_,_>=avail.iter().map(|&o|(o.pointer_self,d.escorts.task(&v,o))).collect();
        assert_eq!(json!(roles),tick["roles"]);
        assert_eq!(d.escorts.aa,dec::<HashSet<Ptr>>(&tick["aa"]));
        checked+=roles.len();
        observations.push(json!([v.f,targets,roles]));
    }
    }
    if let Some(path)=std::env::var_os("NX_ROLES_FLOW_RESULTS") {
        std::fs::write(path,serde_json::to_vec(&observations).unwrap()).unwrap();
    }
    eprintln!("{} production snapshots, {checked} roles",observations.len());
    assert_eq!((observations.len(),checked),(38,260));
}

#[test]
fn role_resolution(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let src=std::fs::read(dir.parent().unwrap().join("role-inputs.json")).unwrap();
    let (cases,mutations):(Vec<Value>,Vec<(String,String)>)=serde_json::from_slice(&src).unwrap();
    let mut checked=0;let mut active=0;let mut changed=0;
    let mut issues=BTreeMap::<String,usize>::new();
    let intel=crate::special::Intel::default();
    for r in cases{
        let mut s=state(&mut w,&r);
        for o in &s.objects{
            let reg=w.name(o).to_string();let weapon=crate::brain::tactics::weapon(&w.cfg,&reg);
            w.weapons.insert(o.pointer_technotypeclass,weapon);
        }
        let nation:String=dec(&r["nation"]);s.houses[0].faction=nation.clone();
        if let Some(change)=r["change"].as_str(){
            if change=="DefaultNONE"{
                w.cfg.tactical.get_mut(&nation).unwrap().remove("HTNK");
                w.cfg.tactical.get_mut("Default").unwrap().insert("HTNK".into(),"NONE".into());
            }else{
                w.cfg.tactical.get_mut(&nation).unwrap().insert("DRON".into(),format!("{change},3"));
            }
        }
        let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
        let mut d=Director::default();
        if r["change"].is_null(){
            let units=interrupt::available(&v,&[1],&HashSet::new());
            d.escorts.assign(&v,&units,&HashMap::from([((1,"HTK".into()),2)]));
            for (name,want)in r["bindings"].as_object().unwrap(){
                let mut parts=for_name(&v,&s.objects[0],name).split(',');
                let base=match parts.next().unwrap(){""=>"DUMMY",s=>s};
                let minimum=parts.next().map_or(0,|s|s.parse::<u32>().unwrap());
                let actual=units.iter().find(|o|w.name(o)==name).map(|o|d.escorts.task(&v,o));
                if actual.is_some(){active+=1;}
                let got=json!([base,minimum,actual]);checked+=1;
                // The original reference predates the Yuri and GDI infantry changes.
                let updated;
                let want=if nation=="YuriCountry"&&name=="YURI"||
                    name=="TANY"&&matches!(nation.as_str(),"Americans"|"Alliance"|"Germans"|"British"){
                    assert_eq!(want,&json!(["DUMMY",0,"DUMMY"]));
                    updated=json!(["JJ",0,"JJ"]);&updated
                }else{want};
                if *want!=got{
                    *issues.entry(format!("{name}: {want} got {got}")).or_default()+=1;
                }
            }
        }else{
            let got=d.plan(&v,&[1],&HashSet::new(),&Default::default(),&Default::default(),&[]).unwrap();
            let expected:BTreeMap<Ptr,Value>=dec(&r["expected"]);
            for p in expected.keys().chain(got.orders.keys()).copied().collect::<BTreeSet<_>>(){
                let want=expected.get(&p).unwrap_or(&Value::Null);
                let order=got.orders.get(&p).map(record).unwrap_or(Value::Null);
                if !equal(want,&order){*issues.entry(format!("{}: {want} got {order}",r["change"])).or_default()+=1;}
            }
            let mut bots=[crate::brain::Brain::new(1,1)];
            let mut plans=[(crate::brain::Plan::default(),0)];
            bots[0].tactics(&v,&mut plans[0].0,&[1]);
            crate::brain::Brain::finish_tactics(&mut bots,&snap,&mut plans,&mut (),|_|None,|_,_,_,p|{p.maneuver.take();Ok(())}).unwrap();
            let p=&plans[0].0;
            assert!(p.maneuver_error.is_none());
            for o in &p.orders{
                *issues.entry(format!("{} unexpected second planner actor {} kind {}",r["change"],o.actor,o.kind)).or_default()+=1;
            }
            changed+=1;
        }
    }
    let mut s=GameState::default();
    s.houses.push(House{self_:1,array_index:1,faction:"Arabs".into(),type_array_index:6,..Default::default()});
    s.objects.push(Object{pointer_self:100,unique_id:1100,pointer_technotypeclass:w.ids["DRON"],pointer_house:1,object_type:1,health:100,on_map:true,movement_domain:1,..Default::default()});
    for (policy,expect)in &mutations{
        w.cfg.tactical.get_mut("Arabs").unwrap().insert("DRON".into(),format!("{policy},3"));
        let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
        let u=&s.objects[0];let mut d=Director::default();d.escorts.assign(&v,&[u],&HashMap::new());
        assert_eq!(d.escorts.task(&v,u),expect,"{policy}");
    }
    eprintln!("roles {checked} bindings {active} active {} substitutions {changed} decisions {issues:?}",mutations.len());
    assert_eq!((checked,active,mutations.len(),changed,issues.len()),(1630,1420,31,3,0));
}
