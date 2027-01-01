use super::*;
use super::super::coordination::tests::{map,state};
use super::super::desolator::tests::{fixture,equal};
use super::super::rotor_tests::details;
use crate::brain::directions::tests::replay_setup;
use serde_json::{Value,json};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}

#[test]
fn rotor_boundaries(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let file=std::fs::File::open(dir.parent().unwrap().join("rotor-edges.json.gz")).unwrap();
    let seq:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut counts=[0;4];
    for(i,rows)in seq.iter().enumerate(){
        let mut flight=Flight::default();
        for(j,r)in rows.iter().enumerate(){
            let mut s=state(&mut w,r);
            if !r["units_vet"].is_null(){
                for(o,num)in s.objects.iter_mut().zip(dec::<Vec<f64>>(&r["units_vet"])){o.veterancy=num as _;}
            }
            let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
            let u=&s.objects[0];
            let rings:Vec<_>=if r["rings"].is_null(){vec![]}else{
                dec::<Vec<(Ptr,f64,f64)>>(&r["rings"]).into_iter().map(|(p,r,k)|{
                    let t=snap.index[&p];assert_eq!(aa(&v,t),Some(k),"aa {i}:{j} {}",w.name(t));(t,r)
                }).collect()
            };
            let got=match r["test"].as_str().unwrap(){
                "coverage"=>{
                    let mut ctx=contact::Awareness::default();
                    for (p,(f,x,y)) in dec::<Vec<(Ptr,(u32,i32,i32))>>(&r["previous"]){ctx.previous.insert(p,(f,(x,y)));}
                    let members:Vec<_>=dec::<Vec<Ptr>>(&r["members"]).iter().map(|p|snap.index[p]).collect();
                    counts[0]+=members.len();
                    let cover=Coverage::new(&v);
                    json!(members.iter().map(|u|encode(&cover.rings(&v,&ctx,u,&members))).collect::<Vec<_>>())
                }
                "cross"=>{
                    counts[1]+=1;
                    let danger:Vec<Ptr>=dec(&r["danger"]);
                    let active:Vec<_>=rings.iter().copied().filter(|(t,_)|danger.contains(&t.pointer_self)).collect();
                    let mut out=Actions::new();
                    let ok=flight.crossfire(&v,u,&active,&rings,false,&mut out);
                    assert_eq!(ok,!out.is_empty());
                    if ok{
                        let a=&out[&u.pointer_self];
                        let actual:Vec<_>=a.threats.iter().map(|&(p,k)|(snap.index[&p],k)).collect();
                        assert!(safe(&v,u,a.goal().unwrap(),&actual));
                        assert!(actual.iter().all(|&(t,_)|d(a.goal().unwrap(),raw(t))>aa(&v,t).unwrap()));
                        details(a)
                    }else{Value::Null}
                }
                "waypoint"=>{
                    counts[2]+=1;
                    let q=flight.waypoint(&v,u,dec(&r["goal"]),&rings,Some(LegKey::Objective(dec(&r["key"]))),&[u],false);
                    assert!(safe(&v,u,q,&rings));json!(q)
                }
                "detour"=>{
                    counts[3]+=1;
                    let q=detour(&v,u,dec(&r["goal"]),&rings,&[u]);
                    assert!(safe(&v,u,q.unwrap_or_else(||dec(&r["goal"])),&rings));json!(q)
                }
                _=>unreachable!()
            };
            assert!(equal(&got,&r["want"]),"#{i}:{j} got {got} expected {}",r["want"]);
        }
    }
    eprintln!("rotor boundaries {counts:?}");
    assert_eq!(counts,[200,26,4,3]);
}
