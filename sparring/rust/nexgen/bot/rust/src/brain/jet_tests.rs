use super::*;
use super::coordination::tests::{map,state};
use super::desolator::tests::{fixture,record,equal};
use crate::brain::directions::tests::replay_setup;
use serde_json::Value;
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
#[test]
fn jet_decisions(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let file=std::fs::File::open(dir.parent().unwrap().join("jets.json.gz")).unwrap();
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut issues=BTreeMap::<String,usize>::new();let mut frames=0;let mut orders=0;
    for(i,seq)in cases.iter().enumerate(){
        let mut d=Director::default();
        for r in seq{
            let mut s=state(&mut w,r);s.houses[0].faction=dec(&r["nation"]);
            let air:Vec<Ptr>=dec(&r["airborne"]);let stuck:Vec<Ptr>=dec(&r["immobilized"]);
            for u in &mut s.objects{u.airborne=air.contains(&u.pointer_self);u.immobilized=stuck.contains(&u.pointer_self);}
            let intel=crate::special::Intel::default();
            let mut snap=fixture(&intel,&w,&s);
            snap.ammo=dec(&r["ammo"]);
            let v=View::build(&snap,&s.houses[0]);
            let result=d.plan(&v,&[1],&dec(&r["excluded"]),&Default::default(),&Default::default(),&[]).unwrap();
            frames+=1;
            let check=|x:&str,mut got:Vec<Value>|{
                let mut want=r[x].as_array().unwrap().clone();
                want.sort_by_key(Value::to_string);got.sort_by_key(Value::to_string);
                assert_eq!(got,want,"#{i} {} {} {x}",r["case"],r["frame"]);
            };
            check("targets",d.air.targets.iter().map(|(k,t)|serde_json::json!([k,t])).collect());
            check("impacts",d.air.impacts.iter().map(|(k,t)|serde_json::json!([k,t])).collect());
            check("routes",d.air.routes.iter().map(|(k,o)|serde_json::json!([k,o.target,o.pad,o.turns,o.expires,o.passed,o.returning])).collect());
            let expected:BTreeMap<Ptr,Value>=dec(&r["expected"]);
            orders+=expected.len();
            for p in expected.keys().chain(result.orders.keys()).copied().collect::<BTreeSet<_>>(){
                let want=expected.get(&p).unwrap_or(&Value::Null);
                let got=result.orders.get(&p).map(record).unwrap_or(Value::Null);
                if !equal(want,&got){
                    let n=issues.entry(format!("{} -> {}",want[3],got[3])).or_default();*n+=1;
                    if *n<=2{eprintln!("#{i} {} {} {p} want {want} got {got}",r["case"],r["frame"]);}
                }
            }
        }
    }
    eprintln!("jets {} {frames} {orders} {} {issues:?}",cases.len(),issues.values().sum::<usize>());
    assert_eq!((cases.len(),frames,orders,issues.len()),(138,305,499,0));
}

#[test]
fn jet_marker_and_release(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let cfg=w.cfg.nx.entry("AICoordination".into()).or_default();
    cfg.insert("Enabled".into(),"yes".into());cfg.insert("Ratio".into(),"1".into());
    let file=std::fs::File::open(dir.parent().unwrap().join("jet-flags.json.gz")).unwrap();
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut count=0;let mut frames=0;
    for(i,seq)in cases.iter().enumerate(){
        let mut d=Director::default();
        for r in seq{
            let mut s=state(&mut w,r);s.houses[0].faction=dec(&r["nation"]);
            let air:Vec<Ptr>=dec(&r["airborne"]);
            for u in &mut s.objects{u.airborne=air.contains(&u.pointer_self);}
            let intel=crate::special::Intel::default();
            let mut snap=fixture(&intel,&w,&s);snap.ammo=dec(&r["ammo"]);snap.markers=dec(&r["flags"]);
            let v=View::build(&snap,&s.houses[0]);
            let result=if r["preview"]==true{
                let cmd=d.start(&v,&[1],&dec(&r["excluded"]),&Default::default(),&Default::default(),&[]).unwrap();
                assert!(d.preview());cmd
            }else{d.plan(&v,&[1],&dec(&r["excluded"]),&Default::default(),&Default::default(),&[]).unwrap()};
            let expected:BTreeMap<Ptr,Value>=dec(&r["expected"]);
            assert_eq!(d.air.escorted,dec(&r["escorted"]),"#{i} {} {}",r["case"],r["frame"]);
            assert_eq!(result.orders.len(),expected.len(),"#{i} {} {}",r["case"],r["frame"]);
            for (p,want)in expected{
                let got=record(&result.orders[&p]);assert!(equal(&want,&got),"#{i} {} {} want {want} got {got}",r["case"],r["frame"]);
                count+=1;
            }
            frames+=1;
        }
    }
    assert_eq!((cases.len(),frames,count),(18,72,28));
}


#[test]
fn escort_must_end_when_a_jet_leaves_the_controlled_roster(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let file=std::fs::File::open(dir.parent().unwrap().join("jet-flags.json.gz")).unwrap();
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut count=0;
    for seq in cases.iter().filter(|seq|seq[0]["case"]=="plain"){
        let r=&seq[1];
        let key=dec::<Vec<(Ptr,u32,Ptr)>>(&r["escorted"])[0];
        for change in 0..7 {
            let mut s=state(&mut w,r);s.houses[0].faction=dec(&r["nation"]);
            let jet=s.objects.iter_mut().find(|o|o.pointer_self==key.0).unwrap();
            jet.immobilized=true;
            let mut reserved=HashSet::new();
            match change {
                0=>{},
                1=>jet.pointer_house=2,
                2=>jet.unique_id+=50,
                3=>{reserved.insert(key.0);},
                4=>jet.on_map=false,
                5=>jet.in_limbo=true,
                _=>jet.health=0,
            }
            let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);
            let v=View::build(&snap,&s.houses[0]);
            let mut d=Director::default();
            d.begin(&v,&[]);
            d.air.escorted.insert(key);
            let cmd=d.plan(&v,&[1],&reserved,&Default::default(),&Default::default(),&[]).unwrap();
            assert_eq!(d.air.escorted.contains(&key),change==0,"change {change}");
            assert!(!cmd.orders.contains_key(&key.0));
            count+=1;
        }
    }
    assert_eq!(count,14);
}
