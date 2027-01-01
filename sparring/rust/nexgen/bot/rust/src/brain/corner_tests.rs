use super::*;
use crate::brain::directions::{campaign::fixtures::{map,state},tests::replay_setup};
use serde_json::json;


#[derive(Default)]
struct Probes { writes:Vec<Pos>, reject:bool }
impl Native for Probes {
    fn hold_marker(&self)->bool{true}
    fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
        for p in &mut q.probes{
            p.valid=true;p.reachable=!self.reject;p.waypoint=p.goal;p.distance_cells=0.;
        }
        q.version=1; Ok(q)
    }
    fn write(&mut self,q:Order,why:&str)->bool{
        if why=="raid corner exit" { self.writes.push((q.x,q.y)); }
        true
    }
}
// An actual trap in the terrain graph. With the only exit eastward,
// every legal first step initially moves closer to the enemy.
fn pocket(closed:bool,mut run:impl FnMut(&View,&Object,&Object)->Option<Pos>){
    let mut w=if let Some((w,_))=replay_setup(){w}else{
        // Keep this map test runnable without the archived match.
        let game=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
        let mut init=GameState::default();
        for (i,name) in ["HTK","HTNK"].iter().enumerate(){
            init.object_types.push(crate::brain::Type{pointer_self:i as u32+1,r#type:40,
                name:name.to_string(),reg_id:name.to_string(),..Default::default()});
        }
        let q=NavalMapQuery{cells:vec![NavalTerrainCell{land:true,..Default::default()}],..Default::default()};
        World::new(&game,&init,&q).unwrap()
    };
    map(&mut w,false);
    let blocked=|p:Pos| (19..=21).contains(&p.0)&&
            ((p.1==19||p.1==21)||p==(19,20)||closed&&p==(21,20));
    for list in &mut w.ground.edges {list.retain(|&(j,_)|!blocked(w.nav.cells[j]));}
    let r=json!({"frame":30,"houses":[[1,0,false,1],[2,1,false,2]],"units":[
        [101,101,1,"HTK",1,5248,5248,180,500,5,0,false,false],
        [102,102,2,"HTNK",1,6784,5248,400,900,5,0,false,false]]});
    let mut s=state(&mut w,&r);
    let intel=crate::special::Intel::default();
    for f in [30,45,75,90,105,120,135,150,165,180,195,210] {
        s.current_frame=f;
        let next={
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,Default::default());
            let v=View::build(&snap,&s.houses[0]);
            run(&v,&s.objects[0],&s.objects[1])
        };
        if let Some(q)=next {
            assert!(!blocked(road::cell(q)));
            s.objects[0].coordinates=Some(ground::xy(q));
        }
    }
}
#[test]
fn corner_theft_turn_then_clear(){
    let mut brain=Reaction::default();
    let mut io=Probes::default();
    let mut escaped=false;
    pocket(false,|v,u,t|{
        if gap(raw(u),raw(t))>=8.65{escaped=true;return None}
        let before=io.writes.len();
        brain.raid_escape(v,u,&[(raw(t),8.)],"theft approach escape",&mut io).unwrap();
        if v.f<75 {assert_eq!(io.writes.len(),0);}
        let q=io.writes.get(before).copied()?;
        assert!(road::nearest(raw(u),q,raw(t))>=3.6);
        Some(q)
    });
    assert!(escaped,"{:?}",io.writes);
    assert!(io.writes[0].0>5248);
    eprintln!("theft path {:?}",io.writes);
}
#[test]
fn corner_closed_or_rejected_does_not_force_a_step(){
    for closed in [false,true] {
        let mut brain=Reaction::default();
        let mut io=Probes{reject:!closed,..Default::default()};
        pocket(closed,|v,u,t|{
            brain.raid_escape(v,u,&[(raw(t),8.)],"theft approach escape",&mut io).unwrap();
            None
        });
        assert!(io.writes.is_empty());
    }
}
#[test]
fn corner_air_guard_and_individual_route_around_the_end(){
    for aa in [true,false]{
        let mut mobile=avoidance::Mobile::default();
        let mut fallback=withdraw::Fallback::default();
        let mut path=vec![];
        let mut escaped=false;
        pocket(false,|v,u,t|{
            if gap(raw(u),raw(t))>=8.65{escaped=true;return None}
            let mut out=Actions::default();
            let a=if aa{mobile.separate(v,u,&[t],"MEIQIU1:avoid ground",&[(t,8.)],0)}
            else{fallback.individual(v,&[u],&[(t,8.)],"DOGTANK:avoid",false,&mut out);
                out.shift_remove(&u.pointer_self)}?;
            if !a.reason.ends_with(":corner exit"){return None}
            assert!(v.f>=75 && a.safety);
            let q=withdraw::coordinates(a.goal().unwrap());
            assert!(Director::default().allowed(v,u,&a,q,false));
            assert!(road::nearest(raw(u),q,raw(t))>=3.6);
            path.push(q);
            Some(q)
        });
        assert!(escaped,"aa={aa} {path:?}");
        eprintln!("guard={aa} path {path:?}");
    }
}
