use super::*;
use super::coordination::tests::{map,state};
use super::desolator::tests::{fixture,record,equal};
use crate::brain::directions::tests::replay_setup;
use serde_json::{Value,json};
use withdraw::vector;
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
#[test]
fn fleet_scenarios(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    w.cfg.tactical.get_mut("Maneuver").unwrap().insert("TankPressureDistance".into(),"1".into());
    let file=std::fs::File::open(dir.parent().unwrap().join("fleet-lease.json.gz")).unwrap();
    let data:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut issues=BTreeMap::<String,usize>::new();let mut frames=0;let mut orders=0;
    for(i,seq)in data.iter().enumerate(){
        let mut d=Director::default();
        for r in seq{
            let mut s=state(&mut w,r);
            s.houses[0].faction=dec(&r["nation"]);
            let intel=crate::special::Intel::default();
            let mut snap=fixture(&intel,&w,&s);
            let packs:Vec<Vec<Ptr>>=dec(&r["groups"]);
            if !packs.is_empty(){
                let mut list=vec![];
                for members in packs{
                    let id=members[0];let o=snap.index[&id];
                    snap.troops.list.retain(|g|!members.contains(&g.id));
                    list.push(crate::brain::units::Troop{id,owner:o.pointer_house,domain:o.movement_domain,members});
                }
                list.append(&mut snap.troops.list);
                snap.troops.list=list;
                for(k,g)in snap.troops.list.iter().enumerate(){for &p in &g.members{snap.troops.index.insert(p,k);}}
            }
            let v=View::build(&snap,&s.houses[0]);d.session=Some((s.economy_session_id,1));
            if d.roster.next==0{d.roster.next=1}
            d.awareness.scenario_grade=dec(&r["grade"]);
            d.fleet.fixed=dec(&r["draws"]);
            let result=d.plan(&v,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
            if json!(d.fleet.draws)!=r["draws"]{*issues.entry("number of draws".into()).or_default()+=1;eprintln!("#{i} {} {} draws {:?} wanted {}",r["case"],r["frame"],d.fleet.draws,r["draws"]);}
            frames+=1;
            let expected:BTreeMap<Ptr,Value>=dec(&r["expected"]);
            orders+=expected.len();
            for p in expected.keys().chain(result.orders.keys()).copied().collect::<BTreeSet<_>>(){
                let want=expected.get(&p).unwrap_or(&Value::Null);
                let got=result.orders.get(&p).map(|a|{
                    let mut rec=record(a);
                    let(max,alts,exact)=if let Step::Move{max,alternatives,exact,..}=&a.step{(*max,alternatives.iter().copied().map(vector).collect(),*exact)}else{(0.,vec![],false)};
                    let alts=a.precise.as_ref().map_or(alts,|(_,p)|p.clone());
                    rec.as_array_mut().unwrap().extend([json!(max),json!(alts),json!(exact)]);
                    rec
                }).unwrap_or(Value::Null);
                if !equal(want,&got){
                    let code=format!("{} -> {}",want[3],got[3]);
                    let n=issues.entry(code).or_default();*n+=1;
                    if *n<=2{eprintln!("#{i} {} {} {p} want {want} got {got}",r["case"],r["frame"]);}
                }
            }
        }
    }
    eprintln!("navy {} {frames} {orders} {} {issues:?}",data.len(),issues.values().sum::<usize>());
    assert_eq!((data.len(),frames,orders,issues.len()),(302,665,736,0));
}

#[test]
fn map24_intercept_bridge_aircraft(){
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let dir=std::path::PathBuf::from(root).join("resume24/sea24a");
    let (mut w,_)=replay_setup().unwrap();
    let game=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.join("navy.json")).unwrap()).unwrap();
    assert_eq!(cases.len(),24);
    let mut issues=vec![];
    for case in &cases{
        let name=case["name"].as_str().unwrap();
        let r=&case["data"];
        let q=NavalMapQuery::decode(&*std::fs::read(dir.join(format!("{name}.pb"))).unwrap()).unwrap();
        w.nav=Nav::new(&game,&q).unwrap();
        w.ground=ground::Ground::new(&q,&w.nav);
        w.seas=sea::Seas::new(&q);
        let p=(46,dec::<i32>(&case["row"]));
        let rect=chain::Rect::new(0,Size{w:1,h:1,adj:0,base:false},p);
        assert_eq!(json!(w.seas.sea_for(rect)),case["sea"]);
        assert_eq!(json!(w.seas.sea_at.contains_key(&p)),case["eligible"]);
        let mut d=Director::default();
        let mut s=state(&mut w,r);
        s.houses[0].faction=dec(&r["nation"]);
        let intel=crate::special::Intel::default();let snap=fixture(&intel,&w,&s);
        let v=View::build(&snap,&s.houses[0]);d.session=Some((s.economy_session_id,1));d.roster.next=1;
        d.fleet.fixed=dec(&r["draws"]);
        let result=d.plan(&v,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
        let expected:BTreeMap<Ptr,Value>=dec(&r["expected"]);
        assert_eq!(expected.len(),result.orders.len(),"{}",r["case"]);
        for(&id,want)in &expected{
            let a=&result.orders[&id];let mut got=record(a);
            let(max,alts,exact)=if let Step::Move{max,alternatives,exact,..}=&a.step{(*max,alternatives.iter().copied().map(vector).collect(),*exact)}else{(0.,vec![],false)};
            let alts=a.precise.as_ref().map_or(alts,|(_,p)|p.clone());
            got.as_array_mut().unwrap().extend([json!(max),json!(alts),json!(exact)]);
            if !equal(want,&got){issues.push(format!("{} {id} want {want} got {got}",r["case"]));}
        }
        if json!(d.fleet.draws)!=r["draws"]{issues.push(format!("{} draws",r["case"]));}
    }
    assert!(issues.is_empty(),"{} {issues:?}",issues.len());
}
