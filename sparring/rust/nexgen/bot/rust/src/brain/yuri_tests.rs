use super::*;
use prost::Message;
use serde_json::json;
use withdraw::coordinates;

fn order(a:&Value)->Action{
    let q:Option<Vector>=dec(&a[1]);let step=match a[0].as_str().unwrap(){
        "move"|"attack_move"|"crush"=>Step::Move{goal:coordinates(q.unwrap()),stop:dec(&a[4]),max:0.,exact:false,alternatives:vec![]},
        "hold"=>Step::Hold,
        "attack"=>Step::Attack,
        x=>panic!("unknown {x}")
    };
    let mut r=Action::direct(Purpose::Fire,step,dec(&a[2]),a[3].as_str().unwrap());
    r.limits.attack_move=a[0]=="attack_move";r.limits.crush=a[0]=="crush";
    r.safety=dec(&a[5]);r.limits.egress=dec(&a[6]);r.stationary=dec(&a[7]);r.tower_safe=dec(&a[8]);
    r.precise=q.map(|p|(p,Vec::new()));r
}
fn check(v:&View,r:&Value,actor:Ptr)->bool{
    let u=v.snap.index[&actor];
    let mut out=Actions::from([(actor,order(&r["base"]))]);
    let priority=if r["priority"]==true{HashSet::from([actor])}else{HashSet::new()};
    yuri::magnetrons(v,&[u],&mut out);
    yuri::contacts(v,&[u],&priority,&mut out);
    let a=&out[&actor];
    let expected=order(&r["expected"]);
    let same=match(a.goal(),expected.goal()){
        (Some(x),Some(y))=>withdraw::length(x,y)<1e-9,(None,None)=>true,_=>false
    };
    let kind=|o:&Action|match o.step{Step::Attack=>1,Step::Move{..}=>2,Step::Hold=>3,_=>4};
    let fields=|a:&Action|json!([kind(a),a.target,a.reason,a.stop(),a.safety,a.limits.egress,a.stationary,a.tower_safe]);
    if !same||fields(a)!=fields(&expected){
        println!("f{} {} {} {:?} expect {} {:?} from {}",v.f,v.w.name(u),fields(a),a.goal(),fields(&expected),expected.goal(),r["base"]);
        return false
    }
    true
}
#[test]
fn armored_adjustments(){
    let Some((mut w,dir))=replay_setup()else{return};
    let inputs=crate::brain::directions::tests::march_data(&dir,"yuri-micro");
    let mut wrong=0;let mut counts=[0;4];
    let intel=crate::special::Intel::default();
    map(&mut w,false);
    for r in inputs[0].as_array().unwrap(){
        let mut s=state(&mut w,r);
        s.houses[0].faction="YuriCountry".into();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        wrong+=usize::from(!check(&v,r,s.objects[0].pointer_self));
        counts[0]+=1;counts[1]+=usize::from(r["base"]!=r["expected"]);
    }
    let room=dir.parent().unwrap().join("rooms/valley-sense");
    let case=room.join("micro");
    let terrain=NavalMapQuery::decode(&*std::fs::read(room.join("map.pb")).unwrap()).unwrap();
    let t=GameState::decode(&*std::fs::read(case.join("types.pb")).unwrap()).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&t,&terrain).unwrap();
    let meta=std::fs::read(room.join("nx_building_specs.txt")).unwrap();
    let pid=std::str::from_utf8(meta.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&room,pid,&t);
    for r in inputs[1].as_array().unwrap(){
        let s=GameState::decode(&*std::fs::read(case.join(format!("{}.pb",r["frame"]))).unwrap()).unwrap();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==6).unwrap());
        wrong+=usize::from(!check(&v,r,dec(&r["who"])));
        counts[2]+=1;counts[3]+=usize::from(r["base"]!=r["expected"]);
    }
    println!("synthetic, changes, real, changes {counts:?}, discrepancies {wrong}");
    assert!(counts[0]>=384&&counts[1]>=147&&counts[2]==124&&counts[3]==50);
    assert_eq!(wrong,0);
}
