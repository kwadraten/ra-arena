use super::*;
use super::coordination::tests::{map,state};
use super::desolator::tests::{fixture,record,equal};
use crate::brain::directions::tests::replay_setup;
use serde_json::{Value,json};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
pub(super) fn details(a:&Action)->Value{
    let mut z=record(a);
    z.as_array_mut().unwrap().extend([json!(a.limits.contact),json!(a.threats)]);
    z
}
#[test]
fn rotor_decisions(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    w.cfg.tactical.get_mut("Arabs").unwrap().insert("SCHP".into(),"WUZHI,3".into());
    let file=std::fs::File::open(dir.parent().unwrap().join("rotor.json.gz")).unwrap();
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut issues=BTreeMap::<String,usize>::new();let mut frames=0;let mut orders=0;let mut urgent=0;
    for(i,seq)in cases.iter().enumerate(){
        let mut d=Director::default();
        for r in seq{
            for (key,id)in [("HelicopterMoveDistance","cruise"),("AirDefenseValueRatio","ratio"),("AvoidMargin","margin")]{
                w.cfg.tactical.get_mut("Maneuver").unwrap().insert(key.into(),r[id].to_string());
            }
            let mut s=state(&mut w,r);s.houses[0].faction=dec(&r["nation"]);s.economy_session_id=dec(&r["session"]);
            let air:Vec<Ptr>=dec(&r["airborne"]);
            for u in &mut s.objects{u.airborne=air.contains(&u.pointer_self);}
            let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);
            let v=View::build(&snap,&s.houses[0]);
            let result=d.plan(&v,&[1],&dec(&r["excluded"]),&Default::default(),&Default::default(),&[]).unwrap();
            frames+=1;
            let mut check=|key:String,want:&Value,got:&Value|{
                if !equal(want,got){
                    let n=issues.entry(key).or_default();*n+=1;
                    if *n<3{eprintln!("#{i} {} {} want {want} got {got}",r["case"],r["frame"]);}
                }
            };
            check("body".into(),&r["body"],&json!(d.rotor.body.iter().collect::<Vec<_>>()));
            check("objectives".into(),&r["objectives"],&json!(d.rotor.objectives.iter().collect::<Vec<_>>()));
            let early:Vec<_>=result.early.iter().flat_map(|b|b.iter()).filter(|(_,a)|a.reason.starts_with("WUZHI:")).map(|(p,a)|(p,details(a))).collect();
            urgent+=r["early"].as_array().unwrap().len();
            check("early".into(),&r["early"],&json!(early));
            let expected:BTreeMap<Ptr,Value>=dec(&r["expected"]);
            orders+=expected.len();
            for p in expected.keys().chain(result.orders.keys()).copied().collect::<BTreeSet<_>>(){
                let want=expected.get(&p).unwrap_or(&Value::Null);
                let got=result.orders.get(&p).map(details).unwrap_or(Value::Null);
                check(format!("{} -> {}",want[3],got[3]),want,&got);
            }
        }
    }
    eprintln!("rotor {} sequences {frames} frames {orders} orders {urgent} urgent {issues:?}",cases.len());
    assert_eq!((cases.len(),frames,orders,urgent,issues.len()),(159,447,1460,587,0));
}
