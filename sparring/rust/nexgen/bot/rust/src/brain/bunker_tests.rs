use super::*;
use super::super::timing;
use super::coordination::tests::{map,state};
use super::desolator::tests::{record,fixture,equal};
use crate::brain::{directions::tests::replay_setup,battle::forecast};
use crate::wire::ra2yr::GarrisonOccupant;
use serde_json::{json,Value};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}

#[test]
fn bunker_defense(){
    let Some((mut w,dir))=replay_setup()else{return};
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("bunker.json")).unwrap()).unwrap();
    map(&mut w,false);
    let mut issues=BTreeMap::<String,usize>::new();
    let mut battles=0;
    for(i,r)in cases.iter().enumerate(){
        let mut s=state(&mut w,r);
        let b=s.objects.last_mut().unwrap();
        if !r["crew"].is_null(){
            b.garrison_telemetry_version=1;b.garrison_can_fire=dec(&r["fire"]);b.garrison_range_leptons=dec(&r["range"]);
            b.garrison_damage_multiplier=1.2;b.garrison_rof_multiplier=1.2;
            b.garrison_fire_coordinates=dec::<Option<Pos>>(&r["center"]).map(ground::xy);
            b.garrison_occupants=dec::<Vec<(String,String,f32,f64)>>(&r["crew"]).into_iter().map(
                |(reg_id,weapon_id,veterancy,firepower_multiplier)|GarrisonOccupant{reg_id,weapon_id,veterancy,firepower_multiplier}).collect();
        }
        if r["mode"]=="loaded"{
            let mut mutated=b.clone();
            let mut values=vec![];
            for count in [1,5,5,0,5]{
                mutated.garrison_occupants=b.garrison_occupants[..count].to_vec();
                if values.len()==2{
                    for t in &mut mutated.garrison_occupants{t.weapon_id="UCEliteM1Carbine".into();t.veterancy=2.;t.firepower_multiplier=1.3;}
                }
                let p=w.profile(&mutated).unwrap();
                values.push(p.weapons.first().map(|a|(a.damage/a.rof*a.verses[0],a.verses[0])));
            }
            assert!(values[1].unwrap().0>values[0].unwrap().0*4.);
            assert!(values[2].unwrap().1>values[1].unwrap().1);
            assert!(values[3].is_none());
            assert_eq!(values[1],values[4]);
        }
        let intel=crate::special::Intel::default();
        let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
        let u=&s.objects[0];let b=s.objects.last().unwrap();
        let x=Exposure::new(&v,u);let a=raw(u);
        let p=w.profile(b).unwrap();
        let mut check=|k:&str,val:Value|{
            if !equal(&r[k],&val){
                let count=issues.entry(k.into()).or_default();*count+=1;
                if *count<=4{eprintln!("#{i} {} {} {} {k} got {val}, want {}",r["case"],r["reg"],r["mode"],r[k]);}
            }
        };
        check("sensor",json!([w.catalog.origin(b,"NABNKR"),x.defended(),w.in_range(b,u),x.point(a),
            x.segment((32*256+128,a.1),a),p.weapons.iter().map(|w|[w.damage,w.rof,w.verses[0],w.range]).collect::<Vec<_>>()]));
        if !r["grade"].is_null(){
            let us=s.objects.iter().filter(|o|o.pointer_house==1).collect::<Vec<_>>();
            let them=s.objects.iter().filter(|o|o.pointer_house==2).collect::<Vec<_>>();
            let approach=r["case"]=="approach";
            let plan=if approach{contact::positions(&v,&us,&them,&[1],false,true,None)}
                else{contact::Plan{advance:vec![],objectives:Default::default()}};
            let ctx=contact::Awareness{owners:vec![1],..Default::default()};
            forecast::CASUALTIES.with(|z|z.replace(Some(Default::default())));
            let grade=contact::predict(&v,&ctx,&[us,them],approach,None,&plan).unwrap().and_then(|x|x.grade);
            let (initial,losses)=forecast::CASUALTIES.with(|z|z.take().unwrap());
            assert_eq!(json!(initial),r["initial"],"#{i}");
            check("losses",json!([losses.iter().min(),losses.iter().max()]));
            check("grade",json!(grade));battles+=1;
        }
        if !r["path"].is_null(){
            let t=&s.objects[1];
            let f=timing::firing(&v,u,t,&[1]).unwrap();
            check("path",json!([f.cost,f.goal,f.stop,f.route]));
            check("safe",json!(std::iter::once(&a).chain(&f.route).zip(&f.route).all(|(&a,&b)|x.segment(a,b))));
        }
        if !r["home"].is_null(){
            let mut out=Actions::new();
            Director::default().jj_home(&v,u,&mut out);
            let act=&out[&u.pointer_self];
            let alts=act.precise.as_ref().map_or_else(||match &act.step{
                Step::Move{alternatives,..}=>alternatives.iter().map(|&p|withdraw::vector(p)).collect(),
                _=>vec![]
            },|(_,opts)|opts.clone());
            check("home",json!([record(act),alts]));
        }
    }
    eprintln!("bunker {} snapshots {battles} duels, issues {issues:?}",cases.len());
    assert_eq!((cases.len(),battles,issues.len()),(81,15,0));
}
