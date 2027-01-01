//! Passenger eligibility from the reference assertions, then the actual decisions around a lost base.
use super::*;
use prost::Message;
use serde_json::{json,Value};
use crate::brain::directions::{fixtures::{map as test_map,state},tests::replay_setup};
fn decode<T:serde::de::DeserializeOwned>(r:&Value)->T{serde_json::from_value(r.clone()).unwrap()}
fn ordered(sets:[HashSet<Ptr>;2])->[Vec<Ptr>;2]{
    sets.map(|group|{let mut result:Vec<_>=group.into_iter().collect();result.sort_unstable();result})
}
#[test]
fn chaos25_target_replay(){
    use std::io::{Read,BufRead,BufReader};
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let base=std::path::PathBuf::from(root);
    let Some((mut fields,_))=replay_setup()else{panic!("fixture missing")};
    test_map(&mut fields,false);
    let path=base.join("resume25/chaos-cases1-cases.json");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut roles=vec![];let mut failures=vec![];
    for (i,r) in cases.iter().enumerate(){
        let units:Vec<(Ptr,String,Ptr)>=decode(&r[0]);let known:Vec<Ptr>=decode(&r[1]);
        let setup=units.iter().map(|(ptr,reg,_)|
            json!([ptr,ptr+500,2,reg,1,2688,2944,100,500,5,0,false,false])).collect::<Vec<_>>();
        let mut s=state(&mut fields,&json!({"frame":60,"houses":[[101,1,false,2],[2,2,false,4]],"units":setup}));
        for (o,(_,_,host))in s.objects.iter_mut().zip(&units){
            o.transporter=*host;o.on_map=known.contains(&o.pointer_self);o.in_limbo=!o.on_map;
        }
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&fields,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut seen=v.enemy.iter().map(|u|u.pointer_self).collect::<Vec<_>>();seen.sort_unstable();
        if seen!=known{failures.push(format!("exposed {i} {seen:?} {known:?}"))}
        let result=ordered(raid_targets(&v));
        if json!(result)!=r[2]||v.chaos_target_present()!=result.iter().any(|s|!s.is_empty()){
            failures.push(format!("roles {i} {r} {result:?}"))
        }
        roles.push(json!([r[0],seen,result]));
    }
    let data:Value=serde_json::from_slice(&std::fs::read(base.join("resume25/chaosb1/audit.json")).unwrap()).unwrap();
    let dir=base.join("rooms").join(data["tag"].as_str().unwrap());
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let types=GameState::decode(&*load("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&types,&map).unwrap();
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let specs=load("nx_building_specs.txt");
    let pid=std::str::from_utf8(specs.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&dir,pid,&types);
    let hazard=load("hazards.bin");let mut bytes=hazard.as_slice();
    let header=|b:&[u8]|u32::from_le_bytes(b[..4].try_into().unwrap());
    let mut fp=BufReader::new(std::fs::File::open(dir.join("decisions.bin")).unwrap());
    let lines=|name|BufReader::new(std::fs::File::open(dir.join(name)).unwrap()).lines();
    let absent=lines("groups.jsonl").map(|line|{let row:Value=serde_json::from_str(&line.unwrap()).unwrap();
        let f=decode::<u32>(&row["f"]);
        (f,decode::<Vec<Ptr>>(&row["unavailable"]))}).take_while(|(f,_)|*f<=decode::<u32>(&data["through"])).collect::<BTreeMap<_,_>>();
    let mut out=vec![];
    for row in data["log"].as_array().unwrap(){
        let f=decode::<u32>(&row["f"]);let house=decode::<i32>(&row["h"]);
        let uid=decode::<u32>(&row["unit"][0]);
        while !bytes.is_empty()&&header(bytes)<=f{
            let n=header(&bytes[8..]) as usize;
            w.radiation(header(bytes),ManeuverQuery::decode(&bytes[12..12+n]).unwrap(),header(&bytes[4..])!=0);
            bytes=&bytes[12+n..];
        }
        let s=loop{
            let mut head=[0;4];fp.read_exact(&mut head).unwrap();
            let mut bytes=vec![0;header(&head)as usize];fp.read_exact(&mut bytes).unwrap();
            let s=GameState::decode(bytes.as_slice()).unwrap();assert!(s.current_frame<=f);
            if s.current_frame==f{break s}
        };
        w.refresh_fields(&s);
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        snap.troops.frame=Some(f);snap.troops.unavailable=absent[&f].clone();
        let filtered=snap.combat_objects();let focused=filtered.as_ref().map(|s|snap.combat_snapshot(s));
        let scene=focused.as_ref().unwrap_or(&snap);
        let h=scene.s.houses.iter().find(|h|h.array_index==house).unwrap();let v=View::build(scene,h);
        let u=v.own.iter().copied().find(|o|o.unique_id==uid).unwrap();
        let pools=raid_targets(&v);let ids=ordered(pools.clone());
        let want=decode::<[Vec<Value>;2]>(&row["pools"]).map(|set|set.iter().map(|r|decode::<u32>(&r[3])).collect::<Vec<_>>());
        if ids!=want{failures.push(format!("pools {f} {ids:?} {want:?}"))}
        let mut picked=None;
        for pool in &pools{
            let candidates=v.enemy.iter().copied().filter(|e|pool.contains(&e.pointer_self)).collect::<Vec<_>>();
            picked=contact::best(&v,u,&candidates,"",f64::INFINITY,true,false,None);
            if picked.is_some(){break}
        }
        let pick=picked.map(|t|t.unique_id);
        let mut trace=json!({"f":f,"uid":uid,"pools":ids,"target":pick});
        let branch=row["branch"].as_str().unwrap();
        if branch!="superseded" && row["live"][0]!="GANKDESO:avoid ground troops"{
            let expect=row["queries"].as_array().unwrap().last().and_then(|q|q[1][0].as_u64()).map(|n|n as u32);
            if pick!=expect{failures.push(format!("pick {f} {pick:?} {expect:?}"))}
            if let Some(target)=picked{
                let mut orders=Actions::new();let mut ctx=Director::default();
                ctx.awareness.owners=vec![h.self_];
                ctx.chaos(&v,u,&pools,&mut Default::default(),&mut orders);
                ctx.protect_orders(&v,&[u],false,&mut orders).unwrap();
                let a=&orders[&u.pointer_self];
                trace["action"]=json!([a.reason,a.goal(),a.target]);
                let want=decode::<Option<(f64,f64)>>(&row["live"][1]);
                if a.reason!=row["live"][0].as_str().unwrap()||a.goal()!=want||a.target!=decode::<Ptr>(&row["live"][2]){
                    failures.push(format!("leg {f} {} {}",trace["action"],row["live"]))
                }
                if branch=="no path"{
                    let q=a.goal().unwrap();let goal=(q.0 as i32,q.1 as i32);
                    let mut arrived=u.clone();arrived.coordinates=Some(crate::brain::ground::xy(goal));
                    let reach=contact::reach(&v,u,target,false);
                    let at=gap(mid(point(u)),raw(target));let range=v.in_range(&arrived,target);
                    trace["fallback"]=json!([reach,at,range,goal,raw(target)]);
                    if at>reach.max(1.)+0.5||!range{failures.push(format!("fallback {f} {}",trace["fallback"]))}
                }
            }
        }
        out.push(trace);
    }
    if let Some(path)=std::env::var_os("NX_CHAOS25_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&json!({"roles":roles,"trace":out,"failures":failures})).unwrap();
    }
    assert_eq!(roles.len(),400);assert_eq!(out.len(),576);
    assert!(failures.is_empty(),"{} failures {:?}",failures.len(),&failures[..failures.len().min(4)]);
}
