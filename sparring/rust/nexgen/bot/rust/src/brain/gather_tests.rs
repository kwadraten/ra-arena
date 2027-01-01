use super::*;
use super::super::super::tests::march_data;
use serde_json::{Value,from_value};
use prost::Message;
fn decode<T:serde::de::DeserializeOwned>(v:&Value)->T{from_value(v.clone()).unwrap_or_else(|e|panic!("{e}: {v}"))}
#[test]
fn native_heck_assembly(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let dir=std::path::PathBuf::from(root).join("rooms/heck-points-new");
    let types=GameState::decode(&*std::fs::read(dir.join("initial.pb")).unwrap()).unwrap();
    let map=NavalMapQuery::decode(&*std::fs::read(dir.join("map.pb")).unwrap()).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&types,&map).unwrap();
    let data=std::fs::read(dir.join("nx_building_specs.txt")).unwrap();
    let pid=std::str::from_utf8(data.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&dir,pid,&types);
    assert!(world.shapes.len()>350);
    let cases=march_data(&dir,"gather");let mut errors=BTreeMap::<String,u32>::new();
    let mut counts=[0;5];
    for r in &cases{
        let f:u32=decode(&r["f"]);
        let state=GameState::decode(&*std::fs::read(dir.join(format!("layout_cases/{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let lookup=|key:&str|decode::<Vec<Ptr>>(&r[key]).into_iter().map(|p|snap.index[&p]).collect::<Vec<_>>();
        let team=lookup("tanks");let dogs=lookup("dogs");let targets=lookup("enemies");let t=snap.index[&decode::<Ptr>(&r["target"])];
        let mut ctx=contact::Awareness::default();ctx.owners.push(h.self_);ctx.previous=decode(&r["old"]);
        let mut s=Squad::default();s.state.task=if r["far"]==true{Assignment::Far}else{Assignment::Direction};
        s.state.route.forbidden=decode(&r["blocked"]);let blocked=&s.state.route.forbidden;let failed=decode(&r["failed"]);
        let pos:Option<Vector>=decode(&r["origin"]);let want:Option<Goals>=decode(&r["expected"]);
        let mode=r["mode"].as_str().unwrap();
        let got=match mode{
            "screen"=>{counts[0]+=1;gather::screens(&v,&ctx,&team,&dogs,t,&targets,blocked,&failed,pos.unwrap())}
            "step"=>{counts[1]+=1;gather::step(&v,&ctx,&team,&dogs,t,blocked,&failed,&s)}
            "rally"=>{counts[2]+=1;rally(&v,&ctx,&team,t,&targets,blocked,&failed,pos)}
            _=>unreachable!(),
        };
        counts[3]+=usize::from(want.is_none());counts[4]+=want.as_ref().map_or(0,|s|s.len());
        let ok=match (&got,&want){
            (Some(a),Some(b))=>a.len()==b.len()&&a.iter().all(|(id,&q)|b.get(id).is_some_and(|&p|withdraw::length(p,q)<1e-8)),
            (None,None)=>true,
            _=>false
        };
        if !ok{
            let n=errors.entry(mode.to_owned()).or_default();*n+=1;
            if *n<=3{println!("f{f} {mode} {} dogs {got:?} != {want:?}",dogs.len());}
        }
    }
    println!("dog lines, convergence, body, no layout, points {counts:?}");assert!(errors.is_empty(),"{errors:?}");
}
