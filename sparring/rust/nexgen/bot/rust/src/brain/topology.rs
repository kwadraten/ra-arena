//! Shared geographic observation for every seat in one live match.
use super::*;
use std::sync::Arc;

pub(crate) struct Topology {
    pub current: Arc<NavalMapQuery>,
    last: u32,
    retry: bool,
}
impl Topology {
    pub fn new(map: NavalMapQuery, frame: u32) -> Self {
        let retry=map.version!=1||map.cells.is_empty();
        Self { current: Arc::new(map), last: frame, retry }
    }
    pub fn due(&self, f:u32)->bool {
        self.retry || f<self.last || f-self.last>=300
    }
    pub fn refresh(&mut self, game:&Path, w:&mut World, f:u32, read:Result<NavalMapQuery>)->Result<bool>{
        // Never expose a partial geography. Continue using intact paths on a
        // failed observation, but withdraw both strategic connectivity claims.
        w.map_failed=true;
        self.retry=true;
        let map=read?;
        let previous=self.current.as_ref();
        anyhow::ensure!(map.version==1 && !map.cells.is_empty(), "invalid terrain observation");
        anyhow::ensure!((map.width,map.height)==(previous.width,previous.height)
            && map.cells.len()==previous.cells.len(),"incomplete in-match terrain");
        // The observation frame changes every time the engine replies.
        // Compare all cell fields, including low bridges, tunnels, both edge
        // sets, level, resource spawners and the transport profile.
        let changed=previous.version!=1||map.cells!=previous.cells;
        if changed {
            anyhow::ensure!(map.cells.iter().zip(&previous.cells).all(|(a,b)|
                (a.x,a.y)==(b.x,b.y)),"in-match terrain grid changed");
            let nav=Nav::new(game,&map)?;
            let mut ground=ground::Ground::new(&map,&nav);
            let seas=sea::Seas::new(&map);
            // MapData is a separate publication: its deployment mask, coast
            // geometry and ore order do not come from NavalMapQuery.
            let old=&mut w.ground;
            ground.buildable=std::mem::take(&mut old.buildable);
            ground.terrain=std::mem::take(&mut old.terrain);
            ground.geo=std::mem::take(&mut old.geo);
            ground.water=std::mem::take(&mut old.water);
            ground.passable=std::mem::take(&mut old.passable);
            ground.land_order=std::mem::take(&mut old.land_order);
            w.ground=ground;
            w.nav=nav;
            w.seas=seas;
            w.fields_dirty=true;
            self.current=Arc::new(map);
        }
        // DefenseDirector retains its last complete home view across failed refreshes.
        w.defense_map_ready=true;
        w.map_failed=false;
        self.last=f;
        self.retry=false;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    use serde_json::{json,Value};
    #[test]
    fn crew26_home_view_requires_a_good_map(){
        let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
        let room=std::path::PathBuf::from(root).join("rooms/valley-cash-gas25a");
        let init=GameState::decode(&*std::fs::read(room.join("initial.pb")).unwrap()).unwrap();
        let map=NavalMapQuery::decode(&*std::fs::read(room.join("map.pb")).unwrap()).unwrap();
        assert_eq!(map.version,1);
        let mut first=map.clone();first.version=0;
        let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
        let mut w=World::new(&game,&init,&first).unwrap();
        let mut topology=Topology::new(first.clone(),0);
        assert!(!w.defense_map_ready);
        for frame in [100,101,102,103,402,403,404,405]{
            if frame==402{assert!(!topology.due(frame));continue}
            assert!(topology.due(frame));
            let data=match frame{
                100|403=>Err(anyhow::anyhow!("terrain not available")),
                101|404=>Ok(NavalMapQuery{version:1,..Default::default()}),
                102=>Ok(first.clone()),
                _=>Ok(map.clone())
            };
            let success=topology.refresh(&game,&mut w,frame,data).is_ok();
            assert_eq!(success,matches!(frame,103|405));
            assert_eq!(w.defense_map_ready,frame>=103);
            assert_eq!(topology.current.version==1,frame>=103);
            assert_ne!(w.map_failed,success);
        }
    }

    #[test]
    fn map24_recheck_bridge_and_failed_publication(){
        let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
        let root=std::path::PathBuf::from(root);
        let dir=root.join("resume24/map24b");
        let read=|name:&str|std::fs::read(dir.join(name)).unwrap();
        let expected:Value=serde_json::from_slice(&read("expect.json")).unwrap();
        let room=root.join("rooms").join(expected["room"].as_str().unwrap());
        let init=GameState::decode(&*std::fs::read(room.join("initial.pb")).unwrap()).unwrap();
        let mut state=GameState::decode(&*read("state.pb")).unwrap();
        let query=|i|NavalMapQuery::decode(&*read(&format!("{i}.pb"))).unwrap();
        let map=query(0);
        let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
        let mut w=World::new(&game,&init,&map).unwrap();
        w.refresh_specs(&room,0,&init);
        let mut topology=Topology::new(map,state.current_frame);
        let mut b=Brain::new(1,state.houses[1].self_);
        b.opened=true;
        let intel=crate::special::Intel::default();
        let mut misses=vec![];let mut revision=0;
        for (i,row)in expected["rows"].as_array().unwrap().iter().enumerate(){
            let map=query(i);
            let f=map.frame;
            if i==0{assert!(!topology.due(f+299));}
            else{assert!(!topology.due(f-1));}
            if i>0{
                assert!(topology.due(f));
                let rev=w.ground.revision;
                let old=topology.current.clone();
                let changed=topology.refresh(&game,&mut w,f,Ok(map)).unwrap();
                assert_eq!(json!(changed),row[2]);
                assert_eq!(changed,rev!=w.ground.revision);
                assert_eq!(old.cells,query(i-1).cells);
                assert_eq!(changed,!Arc::ptr_eq(&old,&topology.current));
                assert!(!topology.due(f));assert!(topology.due(f-1));
            }
            for dimensions in expected["sizes"].as_array().unwrap(){
                let b=state.objects.iter().find(|o|json!(o.pointer_self)==dimensions[0]).unwrap();
                let size=w.size(b.pointer_technotypeclass);
                assert_eq!(json!([size.w,size.h]),json!([dimensions[1],dimensions[2]]));
            }
            state.current_frame=f;w.refresh_fields(&state);
            let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
            let mut v=View::build(&snap,&state.houses[1]);
            let changed=row[2]==true;
            revision+=u64::from(changed);
            b.director.map24_probe(&v,revision,changed);
            b.layout.map24_probe(&v,i,changed);
            let got=expected["limits"].as_array().unwrap().iter().map(|n|
                b.defenses.building_routes(&v,n.as_f64().unwrap())).collect::<Vec<_>>();
            let facts=w.seas.rank(&v);
            let wet=facts.best().is_some();
            let steps=[false,true].map(|r|w.ground.survey.distance(&w.nav,(9,6),(25,6),r));
            for (j,n)in steps.into_iter().enumerate(){
                let same=if let Some(v)=row[4][j].as_f64(){(n-v).abs()<1e-7}else{n.is_infinite()};
                if !same{misses.push(format!("step {i} {j} got {n} want {}",row[4][j]));}
            }
            if json!(got)!=row[3]||json!(facts.disconnected)!=row[5]||json!(wet)!=row[6]{
                misses.push(format!("row {i} got {:?} dry {} wet {wet} want {row}",got,facts.disconnected));
            }
            v.populate(&w.nav.route(v.home,&[]));
            if i==0{
                assert_eq!(v.facts.var("HasConnectedSea"),1.);
                assert_eq!(v.facts.var("NoEnemyLandConnection"),1.);
                let rev=w.ground.revision;
                let frozen=topology.current.clone();
                let mut broken=query(1);broken.cells.pop();
                assert!(topology.refresh(&game,&mut w,317,Ok(broken)).is_err());
                assert_eq!(rev,w.ground.revision);assert!(topology.due(317));
                let mut broken=query(1);broken.version=0;
                assert!(topology.refresh(&game,&mut w,317,Ok(broken)).is_err());
                assert!(topology.refresh(&game,&mut w,317,Err(anyhow::anyhow!("query failed"))).is_err());
                let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
                let mut v=View::build(&snap,&state.houses[1]);
                v.populate(&w.nav.route(v.home,&[]));
                assert_eq!(v.facts.var("HasConnectedSea"),0.);
                assert_eq!(v.facts.var("NoEnemyLandConnection"),0.);
                assert!(!topology.refresh(&game,&mut w,f,Ok(query(0))).unwrap());
                assert!(!w.map_failed);assert!(Arc::ptr_eq(&frozen,&topology.current));
                let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
                let v=View::build(&snap,&state.houses[1]);
                let unready=sea::Seas::default().rank(&v);
                assert!(unready.areas.is_empty()&&!unready.disconnected&&unready.best().is_none());
                let mut mine=w.seas.rank(&v);
                let theirs=View::build(&snap,&state.houses[0]);
                let theirs_before=w.seas.rank(&theirs).areas;
                mine.areas[0].score=123.;
                assert_eq!(theirs_before,w.seas.rank(&theirs).areas);
                assert_ne!(mine.areas,w.seas.rank(&v).areas);
            }
        }
        assert!(b.opened);
        assert!(misses.is_empty(),"{misses:?}");
    }
}

#[test]
fn map24_score_and_mobile_bases(){
    use prost::Message;
    use serde_json::{json,Value};
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let root=std::path::PathBuf::from(root);
    let dir=root.join("resume24/map24scores");
    let rows:Value=serde_json::from_slice(&std::fs::read(dir.join("cases.json")).unwrap()).unwrap();
    let init=GameState::decode(&*std::fs::read(root.join("rooms/dev24b-yards58/initial.pb")).unwrap()).unwrap();
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let intel=crate::special::Intel::default();
    let mut maps=HashMap::new();
    let mut errors=vec![];
    for r in rows.as_array().unwrap(){
        let tag=r["map"].as_str().unwrap();
        let w=maps.entry(tag).or_insert_with(||{
            let map=NavalMapQuery::decode(&*std::fs::read(dir.join(format!("{tag}.pb"))).unwrap()).unwrap();
            let mut w=World::new(&game,&init,&map).unwrap();
            w.specs.insert(w.ids["NACNST"],Size{w:1,h:1,base:true,adj:0});
            w
        });
        w.cfg.dev.insert("SeaScoring".into(),vec![vec!["ConnectionDistance".into(),r["radius"].to_string()]]);
        let mut s=GameState{current_frame:100,tech_level:10,..Default::default()};
        for player in r["players"].as_array().unwrap(){
            s.houses.push(House{self_:player[0].as_u64().unwrap()as u32,array_index:player[1].as_i64().unwrap()as i32,
                type_array_index:6,faction:"Arabs".into(),allies_mask:serde_json::from_value(player[2].clone()).unwrap(),
                defeated:player[3]==true,..Default::default()});
        }
        for u in r["actors"].as_array().unwrap(){
            let int=|i:usize|u[i].as_i64().unwrap()as i32;
            let id=u[2].as_str().unwrap();
            s.objects.push(Object{pointer_self:int(0)as u32,unique_id:int(0)as u32,pointer_house:int(1)as u32,
                pointer_technotypeclass:w.ids[id],coordinates:Some(ground::xy((int(3),int(4)))),health:int(5),on_map:true,
                object_type:if id=="NACNST"{6}else{1},in_limbo:u[6]==true,..Default::default()});
        }
        w.refresh_fields(&s);
        let snap=Snap::new(&intel,w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let ranking=w.seas.rank(&v);
        let t=&ranking.areas[0];
        let want=&r["result"];
        let actual=json!([ranking.best().is_some(),ranking.disconnected,t.score,t.bridge,t.enemies]);
        if actual[0]!=want[0]||actual[1]!=want[1]||t.score!=want[2].as_f64().unwrap()||actual[3]!=want[3]||actual[4]!=want[4]{
            errors.push(format!("{} got {actual} want {want}",r["test"]));
        }
        if !s.objects.iter().any(|o|o.object_type==6&&o.pointer_house!=s.houses[0].self_){
            assert!(!directions::tower_distance(&v,100.));
        }
    }
    assert_eq!(maps.len(),4);assert_eq!(rows.as_array().unwrap().len(),21);
    assert!(errors.is_empty(),"{errors:?}");
}
