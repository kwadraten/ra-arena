use super::*;
use super::coordination::tests::{map,state};
use super::desolator::tests::{fixture,equal};
use super::rotor_tests::details;
use crate::brain::directions::tests::replay_setup;
use crate::brain::units::Troop;
use serde_json::{Value,json};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
fn full(a:&Action)->Value{
    let mut row=details(a);
    let (max,options)=if let Step::Move{max,alternatives,..}=&a.step{
        (*max,a.precise.as_ref().map_or_else(||alternatives.iter().map(|&x|withdraw::vector(x)).collect(),|(_,xs)|xs.clone()))
    }else{(a.limits.paused_range,a.precise.as_ref().map_or_else(Vec::new,|(_,alt)|alt.clone()))};
    row.as_array_mut().unwrap().extend([json!(max),json!(options)]);
    row
}
#[test]
fn spider_decisions(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let file=std::fs::File::open(dir.parent().unwrap().join("spider.json.gz")).unwrap();
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut issues=BTreeMap::<String,usize>::new();let mut frames=0;let mut orders=0;
    for(i,seq)in cases.iter().enumerate(){
        let mut d=Director::default();
        for r in seq{
            for (key,id)in [("SpiderPatrolRadius","radius"),("SpiderStandoff","buffer"),("AvoidMargin","margin")]{
                w.cfg.tactical.get_mut("Maneuver").unwrap().insert(key.into(),r[id].to_string());
            }
            let mut s=state(&mut w,r);
            for (u,dir)in s.objects.iter_mut().zip(r["facing"].as_array().unwrap()){u.turret_facing=dec(dir);}
            let intel=crate::special::Intel::default();
            let mut snap=fixture(&intel,&w,&s);
            snap.troops.list.retain(|g|g.owner!=2);snap.troops.index.clear();
            for (id,domain,members)in dec::<Vec<(u32,i32,Vec<Ptr>)>>(&r["groups"]){
                snap.troops.list.push(Troop{id,domain,owner:2,members});
            }
            for (j,g)in snap.troops.list.iter().enumerate(){for &p in &g.members{snap.troops.index.insert(p,j);}}
            let v=View::build(&snap,&s.houses[0]);
            let result=d.plan(&v,&[1],&dec(&r["excluded"]),&Default::default(),&Default::default(),&[]).unwrap();
            frames+=1;
            let mut check=|key:String,want:&Value,got:&Value|{
                if !equal(want,got){
                    let n=issues.entry(key).or_default();*n+=1;
                    if *n<3{eprintln!("#{i} {} {} want {want} got {got}",r["case"],r["frame"]);}
                }
            };
            check("patrols".into(),&r["patrols"],&json!(d.hunters.patrols.iter().collect::<Vec<_>>()));
            let expected:BTreeMap<Ptr,Value>=dec(&r["expected"]);
            orders+=expected.len();
            for p in expected.keys().chain(result.orders.keys()).copied().collect::<BTreeSet<_>>(){
                let want=expected.get(&p).unwrap_or(&Value::Null);
                let got=result.orders.get(&p).map(full).unwrap_or(Value::Null);
                check(format!("{} -> {}",want[3],got[3]),want,&got);
                if let Some(a)=result.orders.get(&p){
                    let threats:Vec<_>=a.threats.iter().map(|&(q,k)|(snap.index[&q],k)).collect();
                    let ok=interrupt::spider_safe(raw(snap.index[&p]),(35*256,20*256),&threats);
                    check("chord".into(),&r["bypass"][p.to_string()],&json!([ok]));
                }
            }
        }
    }
    eprintln!("spider {} sequences {frames} frames {orders} orders {issues:?}",cases.len());
    assert_eq!((cases.len(),frames,orders,issues.len()),(204,702,696,0));
}

#[test]
fn combined_priority(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let cfg=w.cfg.nx.entry("AICoordination".into()).or_default();
    cfg.insert("Enabled".into(),"yes".into());cfg.insert("Ratio".into(),"1".into());
    w.cfg.tactical.get_mut("Arabs").unwrap().insert("SCHP".into(),"WUZHI,3".into());
    let file=std::fs::File::open(dir.parent().unwrap().join("combined.json.gz")).unwrap();
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut issues=BTreeMap::<String,usize>::new();let mut frames=0;let mut orders=0;let mut urgent=0;
    use super::desolator::tests::record;
    for(i,seq)in cases.iter().enumerate(){
        let mut d=Director::default();let mut exits=crate::brain::clearance::Exits::default();
        for r in seq{
            for (key,id)in [("SpiderPatrolRadius","radius"),("SpiderStandoff","ratio")]{
                w.cfg.tactical.get_mut("Maneuver").unwrap().insert(key.into(),r[id].to_string());
            }
            let mut s=state(&mut w,r);
            for (o,immune)in s.objects.iter_mut().zip(dec::<Vec<bool>>(&r["immune"])){o.immune_radiation=immune;}
            let intel=crate::special::Intel::default();
            let mut snap=fixture(&intel,&w,&s);snap.markers=dec(&r["flags"]);
            let v=View::build(&snap,&s.houses[0]);
            let mut p=crate::brain::Plan::default();
            let mut ops=crate::brain::missions::Operations::default();
            for ptr in dec::<Vec<Ptr>>(&r["excluded"]){ops.claim(snap.index[&ptr],v.f+1);}
            exits.inspect(&v,&mut p,&Default::default(),&ops);
            let result=d.plan(&v,&[1],&dec(&r["excluded"]),&Default::default(),&exits,&p.legs).unwrap();
            frames+=1;
            let mut check=|key:String,want:&Value,got:&Value|{
                if !equal(want,got){
                    let n=issues.entry(key).or_default();*n+=1;
                    if *n<=3{eprintln!("#{i} {} {} {} want {want} got {got}",r["case"],r["mode"],r["frame"]);}
                }
            };
            let early=result.early.iter().filter(|b|!b.is_empty()).map(|b|b.iter().map(|(p,a)|(p,record(a))).collect::<Vec<_>>()).collect::<Vec<_>>();
            check("early".into(),&r["early"],&json!(early));
            urgent+=early.iter().map(Vec::len).sum::<usize>();
            let expected:BTreeMap<Ptr,Value>=dec(&r["expected"]);
            orders+=expected.len();
            for p in expected.keys().chain(result.orders.keys()).copied().collect::<BTreeSet<_>>(){
                let want=expected.get(&p).unwrap_or(&Value::Null);
                let got=result.orders.get(&p).map(record).unwrap_or(Value::Null);
                check(format!("{} -> {}",want[3],got[3]),want,&got);
            }
        }
    }
    eprintln!("combined {} sequences {frames} frames {orders} orders {urgent} previews {issues:?}",cases.len());
    assert_eq!((cases.len(),frames,orders,urgent,issues.len()),(48,240,280,81,0));
}
