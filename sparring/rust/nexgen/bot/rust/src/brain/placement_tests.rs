use super::*;
use serde_json::{Value,from_value};
#[derive(Default)]
struct Oracle{
    valid:HashSet<(u32,Pos)>,
    calls:Vec<(u32,u32,bool,Vec<Pos>)>,
}
impl Engine for Oracle{
    fn place(&mut self,mut request:PlaceQuery)->Result<PlaceQuery>{
        let points:Vec<_>=request.coordinates.iter().map(|p|(p.x/256,p.y/256)).collect();
        assert!(points.len()<=900&&!points.is_empty());
        assert_eq!(request.house_class,101);
        self.calls.push((request.type_class,request.house_class,request.terrain_only,points));
        request.coordinates.retain(|p|self.valid.contains(&(request.type_class,(p.x/256,p.y/256))));
        Ok(request)
    }
    fn probe(&mut self,_:ManeuverQuery)->Result<(ManeuverQuery,Option<GameState>)>{unreachable!()}
}
#[test]
fn first_refinery_exception_releases_the_reached_field_and_its_reservation(){
    let mut w=expansion::tests::fixture_world();
    let state=GameState{houses:vec![House{self_:101,array_index:1,faction:"Arabs".into(),..Default::default()}],..Default::default()};
    let rich=Field{cells:vec![(6,2)],total:1500,rich:1500,..Default::default()};
    let other=Field{cells:vec![(21,2)],total:2000,..Default::default()};
    let here=key(&rich);let next=key(&other);
    w.fields=vec![rich,other];
    let intel=Default::default();
    let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
    let v=View::build(&snap,&state.houses[0]);
    let mut l=Layout::default();
    l.anchors.push(Rect::new(1,Size{w:3,h:3,base:true,adj:2},(1,1)));
    l.ready.insert(here.clone(),Some(true));
    assert_eq!(key(l.select(&v).unwrap()),here);
    l.reserved.insert((3,3));
    l.set_skip_first_refinery(true);
    assert!(l.reserved.is_empty());
    assert_eq!(key(l.select(&v).unwrap()),next);
    l.set_skip_first_refinery(false);
    assert_eq!(key(l.select(&v).unwrap()),here);
}
#[test]
fn placement_adapter_scenarios(){
    let mut w=expansion::tests::fixture_world();
    let cases=serde_json::from_str::<Vec<Value>>(include_str!("placement_scenarios.json")).unwrap();
    assert_eq!(cases.len(),22);
    let mut errors=vec![];
    for case in cases{
        let name=case["name"].as_str().unwrap();
        let mut l=Layout::default();
        let mut schema=Value::Null;
        for (step,e) in case["snapshots"].as_array().unwrap().iter().enumerate(){
            let ty=e["ty"].as_u64().unwrap() as u32;
            let ptr=e["obj"].as_u64().unwrap() as u32;
            let token=(ptr,ptr,ty);
            let frame=e["f"].as_u64().unwrap() as u32;
            if e["event"]=="record_rejection"{l.reject(token,from_value(e["cell"].clone()).unwrap(),frame);continue}
            if e["event"]=="record_success"{l.attempts.entry(token).or_default().cached=None;continue}
            let getset=|k:&str|from_value::<HashSet<Pos>>(e[k].clone()).unwrap();
            let new_schema=json!([e["grid"],e["meta"],e["naval"]]);
            if new_schema!=schema{w.spec_revision+=1;schema=new_schema;}
            w.ground.terrain=getset("grid");w.ground.buildable=w.ground.terrain.clone();w.ground.passable=getset("walk");
            let mut engine=Oracle{valid:from_value(e["allowed"].clone()).unwrap(),..Default::default()};
            let mut state=GameState{current_frame:frame,houses:vec![House{self_:101,array_index:1,faction:"Arabs".into(),type_array_index:6,current_player:e["current"]==true,..Default::default()}],..Default::default()};
            w.types.clear();w.ids.clear();w.specs.clear();w.shapes.clear();w.fields.clear();
            let config=w.cfg.nx.entry("BuildingPlacement".into()).or_default();config.clear();
            config.insert("NavalPlacementMode".into(),e["naval"].as_str().unwrap().into());
            if !e["naval"].as_str().unwrap().is_empty(){
                let map=NavalMapQuery{cells:(0..30).flat_map(|x|(0..10).map(move |y|NavalTerrainCell{x,y,land:!(5..25).contains(&x),water:(5..25).contains(&x),land_edges:255,transport_edges:255,..Default::default()})).collect(),..Default::default()};
                w.seas=sea::Seas::new(&map);
            }
            for m in e["meta"].as_array().unwrap(){
                let n=|i:usize|m[i].as_i64().unwrap() as i32;
                let id=n(0) as u32;let reg=m[7].as_str().unwrap();
                let key=match m[8].as_str().unwrap(){"center"=>"CenterBuildings","refinery"=>"OreBuildings",_=>"ExtendBuildings"};
                config.entry(key.into()).or_default().push_str(&format!("{reg},"));
                let alias=match reg{"BASE"=>"NACNST","REFINERY"=>"NAREFN","POWER"=>"NAPOWR",other=>other};
                w.ids.insert(alias.into(),id);
                let size=Size{w:n(1),h:n(2),adj:n(3),base:n(4)!=0};
                w.types.insert(id,Type{pointer_self:id,array_index:id as i32,reg_id:reg.into(),r#type:7,naval:n(6)!=0,..Default::default()});
                w.specs.insert(id,size);
                w.shapes.insert(id,ground::Foundation{size,naval:n(6)!=0,refinery:n(5)!=0,body:vec![],placement:vec![],exit:(0,0,0)});
            }
            for [id,house,t,x,y,limbo] in from_value::<Vec<[i32;6]>>(e["objects"].clone()).unwrap(){
                state.objects.push(Object{pointer_self:id as u32,pointer_technotypeclass:t as u32,unique_id:id as u32,pointer_house:house as u32,
                    object_type:6,on_map:limbo==0,in_limbo:limbo!=0,health:100,coordinates:Some(xy((x*256,y*256))),..Default::default()});
            }
            w.buildings=state.objects.iter().filter(|o|live(o)).map(|o|(o.pointer_self,o.unique_id,o.pointer_house,o.pointer_technotypeclass,point(o))).collect();
            if ty!=0{
                state.objects.push(Object{pointer_self:ptr,unique_id:ptr,pointer_house:101,pointer_technotypeclass:ty,in_limbo:true,..Default::default()});
                state.factories.push(Factory{owner:101,object:ptr,completed:true,..Default::default()});
            }
            for f in e["fields"].as_array().unwrap(){
                let mut field=Field{cells:from_value(f[0].clone()).unwrap(),centroid:from_value(f[1].clone()).unwrap(),total:f[2].as_i64().unwrap(),rich:f[3].as_i64().unwrap(),..Default::default()};
                if f[4]==true{field.refinery.insert(101,(1,Some(true)));}
                w.fields.push(field);
            }
            let intel=Default::default();let s=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
            let v=View::build(&s,&state.houses[0]);
            if !getset("forced").is_empty(){l.reserved=getset("forced");}
            l.prepare(&v);
            let mut actual=vec![];
            let active=!l.anchors.is_empty()&&!v.w.ground.terrain.is_empty();
            if active{
                l.readiness(&v,&mut engine).unwrap();
                if ty!=0{actual=l.candidates(&v,token,false,&mut engine).unwrap()}
            }
            let mut anchors:Vec<_>=l.anchors.iter().map(|a|a.at).collect();anchors.sort_unstable();
            let readiness:Vec<_>=w.fields.iter().map(|f|l.ready.get(&key(f)).copied().flatten()).collect();
            let path=l.path.iter().map(|p|(&w.types[&p.ty].reg_id,p.at)).collect::<Vec<_>>();
            let deferred=l.delayed.iter().filter(|(_,t)|**t>frame).map(|(k,_)|k.clone()).collect::<HashSet<_>>();
            let denied=l.forbidden.iter().filter(|(_,t)|**t>frame).map(|(&(i,p),_)|(w.types[&i].reg_id.clone(),p)).collect::<HashSet<_>>();
            macro_rules! check{
                ($label:expr,$x:expr,$y:expr)=>{
                    if $x!=$y{errors.push(format!("{name} #{step} {} {:.140} expected {:.140}",$label,format!("{:?}",$x),format!("{:?}",$y)));}
                }
            }
            check!("ordered",actual,from_value::<Vec<Pos>>(e["expected"].clone()).unwrap());
            check!("reservations",l.reserved,getset("reserved"));
            check!("anchors",anchors,from_value::<Vec<Pos>>(e["anchors"].clone()).unwrap());
            check!("path",json!(path),e["path"]);
            check!("ready",json!(l.published),e["ready"]);
            check!("cache",json!(readiness),e["cache"]);
            check!("target",l.target,getset("target"));
            check!("deferred",deferred,from_value::<HashSet<Vec<Pos>>>(e["deferred"].clone()).unwrap());
            check!("blocked",denied,from_value::<HashSet<(String,Pos)>>(e["forbidden"].clone()).unwrap());
            let expected=from_value::<Vec<(u32,u32,bool,Vec<Pos>)>>(e["calls"].clone()).unwrap();
            check!("batches",engine.calls,expected);
        }
    }
    assert!(errors.is_empty(),"{}",errors.join("\n"));
}

#[test]
fn grinder_sides_and_complete_wall_ring_with_foreign_overlays(){
    let mut w=expansion::tests::fixture_world();
    for (id,name,width,base) in [(12,"YAGRND",2,true),(13,"GAFWLL",1,false),(14,"CAOILD",2,true)]{
        w.types.insert(id,Type{r#type:7,pointer_self:id,reg_id:name.into(),..Default::default()});
        w.ids.insert(name.into(),id);
        let size=Size{w:width,h:width,base,adj:2};
        w.specs.insert(id,size);
        w.shapes.insert(id,ground::Foundation{size,naval:false,refinery:false,body:vec![],placement:vec![],exit:(0,0,0)});
    }
    w.cfg.rules.entry("CAOILD".into()).or_default().insert("Capturable".into(),"yes".into());
    let mut state=GameState{current_frame:200,houses:vec![
        House{self_:101,array_index:1,type_array_index:9,faction:"YuriCountry".into(),..Default::default()},
        House{self_:102,array_index:2,type_array_index:7,faction:"Arabs".into(),..Default::default()}],..Default::default()};
    for (ptr,t,x,y) in [(15,12,15,10),(16,14,55,10)]{
        state.objects.push(Object{pointer_self:ptr,unique_id:ptr,pointer_house:101,pointer_technotypeclass:t,health:100,
            object_type:6,on_map:true,coordinates:Some(xy((256*x,256*y))),..Default::default()});
    }
    w.refresh_fields(&state);
    let mut intel=crate::special::Intel{frame:50,walls:vec![(1,54,9),(2,57,9)],..Default::default()};
    let ring:HashSet<_>=at(&w,14,(55,10)).grow(1).filter(|&(x,y)|x==54||x==57||y==9||y==12).collect();
    let run=|world:&World,state:&GameState,intel:&crate::special::Intel,omit:Option<Pos>|{
        let snap=Snap::new(intel,world,state,&[],[0;4],0,vec![]);let v=View::build(&snap,&state.houses[0]);
        let mut l=Layout::default();l.prepare(&v);
        let mut engine=Oracle::default();
        for id in [12,13]{engine.valid.extend(l.frontier(&v,id).into_iter().filter(|p|Some(*p)!=omit).map(|p|(id,p)));}
        l.yuri(&v,&mut engine).unwrap();l
    };
    let initial=run(&w,&state,&intel,None);
    assert_eq!(initial.walls,ring.difference(&[(54,9)].into()).copied().collect::<HashSet<_>>());
    assert!(initial.walls.contains(&(57,9)));
    assert!(!initial.grinders.is_empty());
    let d=w.ground.distances(&w.nav,&[(15,10)],&[],f64::INFINITY);
    assert!(initial.grinders.iter().all(|&p|w.nav.at(&d,p)>=40.));
    assert!(run(&w,&state,&intel,Some((56,9))).walls.is_empty());
    intel.frame=49;
    assert_eq!(run(&w,&state,&intel,None).walls,ring);
    // As in WorldModel.enemies, wall planning includes defeated opponents,
    // but excludes a country when either side has declared an alliance.
    state.houses[1].defeated=true;
    assert_eq!(run(&w,&state,&intel,None).walls,ring);
    state.houses[1].allies_mask=1<<1;
    assert!(run(&w,&state,&intel,None).walls.is_empty());
    state.houses[1].allies_mask=0;
    state.houses[1].defeated=false;
    state.houses[0].allies_mask=1<<2;
    assert!(run(&w,&state,&intel,None).walls.is_empty());
    state.houses[0].allies_mask=0;
    state.houses[1].faction="YuriCountry".into();
    assert!(run(&w,&state,&intel,None).walls.is_empty());
    let p=*initial.grinders.iter().min().unwrap();
    let (x,y)=p;
    for q in [(x+1,y-1),(x+1,y+2),(x-1,y+1),(x+2,y+1)]{w.ground.passable.remove(&q);}
    assert!(!run(&w,&state,&intel,None).grinders.contains(&p));
}
#[test]
fn tower_coverage_c4_release_and_second_cannon_lane(){
    let mut w=expansion::tests::fixture_world();
    let mut state=GameState{current_frame:10,houses:vec![
        House{self_:101,array_index:1,type_array_index:2,faction:"French".into(),..Default::default()},
        House{self_:102,array_index:2,type_array_index:7,faction:"Arabs".into(),..Default::default()}],..Default::default()};
    for (id,name,x,y,h,width,height,cost) in [(21,"GACNST",16,5,101,3,3,3000),(22,"GAREFN",16,37,101,4,3,2000),
        (23,"NACNST",62,22,102,3,3,3000),(24,"GTGCAN",20,6,101,2,2,2000),(25,"TANY",20,37,102,1,1,1000),
        (26,"NASAM",0,0,0,1,1,1000),(27,"GAPILL",0,0,0,1,1,500)]{
        let building=id!=25;
        w.types.insert(id,Type{r#type:if building{7}else{16},pointer_self:id,reg_id:name.into(),cost,build_category:if matches!(id,24|26|27){5}else{1},..Default::default()});
        w.ids.insert(name.into(),id);
        w.specs.insert(id,Size{w:width,h:height,base:id<24,adj:2});
        if h!=0{state.objects.push(Object{pointer_self:id,unique_id:id,pointer_house:h,pointer_technotypeclass:id,health:100,
            object_type:if building{6}else{15},movement_domain:if building{0}else{1},
            on_map:true,coordinates:Some(xy(ground::mid((x,y)))),..Default::default()});}
    }
    let intel=Default::default();let mut snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
    snap.troops=units::Groups::upper_bound(&state);
    let v=View::build(&snap,&state.houses[0]);
    let mut l=Layout::default();
    let mut sites=vec![(27,9),(19,34)];
    l.defense_rank(&v,24,"GrandCannon",false,&mut sites);
    assert_eq!(sites[0],(19,34));
    let mut sites=vec![(70,5),(20,6),(16,37)];
    l.defense_rank(&v,26,"AntiAir",false,&mut sites);
    assert_eq!(sites[0],(20,6));
    let mut sites=vec![(20,35),(19,37),(26,40)];
    l.defense_target=Some((25,25));
    l.defense_rank(&v,27,"AntiInfiltration",true,&mut sites);
    assert_eq!(sites,vec![(20,35),(19,37)]);
    let mut sites=vec![(21,37),(18,37),(16,5)];
    l.defense_rank(&v,27,"Front",false,&mut sites);
    assert_eq!(sites[0],(21,37));
}

#[derive(Default)]
struct Witness(VecDeque<Option<(bool,u32)>>);
impl Engine for Witness{
    fn place(&mut self,_:PlaceQuery)->Result<PlaceQuery>{unreachable!()}
    fn probe(&mut self,_:ManeuverQuery)->Result<(ManeuverQuery,Option<GameState>)>{unreachable!()}
    fn pending(&mut self,owner:u32,token:Token)->Result<Option<(bool,u32)>>{
        assert_eq!(owner,0x9000);
        assert_eq!(token.0,0x1234);
        Ok(self.0.pop_front().expect("unexpected status read"))
    }
}
#[test]
fn factory_submissions_follow_original_execution_cases(){
    let tests:Vec<Value>=serde_json::from_str(include_str!("placement_execution.json")).unwrap();
    assert_eq!(tests.len(),22);
    let mut ticks=0;
    let mut writes=0;
    for case in tests{
        let name=case["name"].as_str().unwrap();
        let mut state=Layout::default();
        for row in case["steps"].as_array().unwrap(){
            let f=from_value::<u32>(row["frame"].clone()).unwrap();
            let ty=from_value::<u32>(row["ty"].clone()).unwrap();
            let token=(0x1234,0x1234,ty);
            let mut io=Witness(from_value(row["reads"].clone()).unwrap());
            ticks+=1;
            state.reset_producer(f,from_value(row["buildings"].clone()).unwrap(),from_value(row["roles"].clone()).unwrap());
            state.attempts.retain(|&t,_|t==token);
            state.active.retain(|_,t|*t==token);
            let start=ty!=0&&state.begin(0x9000,token,f,&mut io).unwrap();
            assert_eq!(start,!row["search"].is_null(),"{name} {f}");
            if start{
                assert_eq!(state.attempts[&token].page-1,row["search"][0].as_u64().unwrap()as u32,"{name} {f}");
                if let Some(cells)=row["search"][1].as_array(){
                    let fresh=io.pending(0x9000,token).unwrap();
                    state.ranked(None,token,f,fresh,from_value(json!(cells)).unwrap());
                }
            }
            let mut n=0;
            while let Some((x,y))=state.offer(token){
                let cmd=&row["writes"][n];
                assert_eq!(json!([x,y]),cmd[0],"{name} {f} #{n}");
                let q=Order{op:2,target:ty,x:x*256,y:y*256,..Default::default()};
                state.sent(q,f);
                assert!(state.offer(token).is_none());
                let fresh=io.pending(0x9000,token).unwrap();
                state.ack(q,fresh.map_or(f,|a|a.1),cmd[1].as_bool().unwrap(),fresh.map(|a|a.0));
                n+=1;
            }
            writes+=n;
            assert!(n<=8);
            assert_eq!(n,row["writes"].as_array().unwrap().len(),"{name} {f}");
            assert!(io.0.is_empty(),"{name} {f}");
            let expected=row["expected"].as_array().unwrap();
            assert_eq!(state.attempts.len(),expected.len(),"{name} {f}");
            if let Some(a)=state.attempts.get(&token){
                let mut rejected=a.rejected.iter().map(|(&p,&t)|(p,t)).collect::<Vec<_>>();
                rejected.sort_unstable();
                assert_eq!(json!({"attempt":a.page,"ty":ty,"rejected":rejected,"pending":a.pending}),expected[0],"{name} {f}");
            }
        }
    }
    assert_eq!((ticks,writes),(46,83));
}
#[test]
fn absence_is_distinct_from_read_failure_and_foreign_base_reset(){
    let token=(100,5,10);
    let mut state=Layout::default();
    state.attempts.entry(token).or_default();
    state.ranked(None,token,100,Some((true,101)),vec![(1,1),(2,1)]);
    let q=Order{op:2,target:10,x:256,y:256,..Default::default()};
    assert!(state.offer(token).is_some());
    state.sent(q,101);
    state.ack(q,120,false,None);
    assert!(state.offer(token).is_none());
    assert!(state.forbidden.is_empty()&&state.attempts[&token].rejected.is_empty());
    let mut s=GameState::default();
    s.factories.push(Factory{completed:true,owner:1,object:100,..Default::default()});
    s.objects.push(Object{pointer_self:100,unique_id:5,pointer_house:1,pointer_technotypeclass:10,in_limbo:true,..Default::default()});
    assert!(completed(&s,1,token));
    s.objects[0].pointer_house=2;
    assert!(!completed(&s,1,token));
    s.objects[0].pointer_house=1;
    s.objects[0].in_limbo=false;
    assert!(!completed(&s,1,token));
    s.objects[0].in_limbo=true;
    s.objects[0].unique_id+=1;
    assert!(!completed(&s,1,token));
    state.reject(token,(1,1),120);
    state.attempts.get_mut(&token).unwrap().excluded.clear();
    state.ranked(None,token,130,Some((true,130)),vec![(1,1),(2,1)]);
    assert_eq!(state.offer(token),Some((2,1)));
}

#[test]
fn placement_only_obstacles_follow_live_catalog_rebind_and_deletion(){
    let mut w=expansion::tests::fixture_world();
    let t=14;
    let mut s=GameState::default();
    let coord=(12,21);
    w.types.insert(t,Type{r#type:7,pointer_self:t,name:"Unregistered object".into(),..Default::default()});
    s.objects.push(Object{pointer_self:3,unique_id:15,pointer_house:21,pointer_technotypeclass:t,
        health:100,object_type:6,on_map:true,coordinates:Some(xy((256*coord.0,256*coord.1))),..Default::default()});
    w.refresh_fields(&s);
    assert_eq!(w.placement_mask.as_ref().unwrap(),&HashSet::from([(12,21),(13,21),(12,22),(13,22)]));
    assert_eq!(w.size(t),Size{w:1,h:1,adj:1,base:false});
    assert!(!w.placement_size(t).base);
    w.types.get_mut(&t).unwrap().name="Soviet    War Factory".into();
    w.fields_dirty=true;w.refresh_fields(&s);
    assert_eq!(w.placement_mask.as_ref().unwrap().len(),12);
    w.specs.insert(t,Size{w:1,h:2,adj:3,base:true});
    w.fields_dirty=true;w.refresh_fields(&s);
    assert!(w.placement_mask.is_none());
    assert_eq!(w.placement_size(t),w.size(t));
    w.specs.remove(&t);
    w.fields_dirty=true;w.refresh_fields(&s);
    assert!(w.placement_mask.is_some());
    s.objects.clear();
    w.refresh_fields(&s);
    assert!(w.placement_mask.is_none());
}

#[test]
fn full_scan_preserves_hints_without_negative_proofs_across_revisions(){
    let mut w=expansion::tests::fixture_world();
    w.ground.terrain.retain(|&(x,y)|x<40&&y<32);
    w.seas.beaches.push(HashSet::new());
    w.seas.coast.push(vec![(1,2)]);
    let mut state=GameState{current_frame:200,houses:vec![
        House{self_:101,array_index:1,type_array_index:7,faction:"Arabs".into(),..Default::default()}],..Default::default()};
    let intel=Default::default();
    let mut l=Layout::default();
    let mut io=Oracle::default();
    io.valid.insert((1,(4,4)));
    let keys=[1];
    let refresh=|world:&World,state:&GameState,l:&mut Layout,io:&mut Oracle|{
        let snap=Snap::new(&intel,world,state,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&state.houses[0]);l.prepare(&v);
        assert!(l.engine_map(&v,&keys,io).unwrap());
        let cache=l.previous.as_ref().unwrap();
        assert_eq!(cache.allowed[&1],HashSet::from([(4,4)]));
        cache.current(&v,l.generation,&keys)
    };
    assert!(refresh(&w,&state,&mut l,&mut io));
    assert_eq!(io.calls.len(),2);
    assert_eq!(io.calls[0].3.len(),900);
    assert_eq!(io.calls[1].3.len(),240);
    assert_eq!(io.calls[0].2,true);
    state.current_frame=289;
    assert!(refresh(&w,&state,&mut l,&mut io));
    state.current_frame=290;
    assert!(!refresh(&w,&state,&mut l,&mut io));
    let old=l.previous.as_ref().unwrap();
    assert!(!old.needs_refresh(1999,w.placement_map(),&keys));
    assert!(old.needs_refresh(2000,w.placement_map(),&keys));
    assert!(old.needs_refresh(199,w.placement_map(),&keys));
    assert!(old.needs_refresh(291,w.placement_map(),&[1,2]));
    assert!(!old.covers(&[1,2]));
    state.current_frame=2000;
    assert!(!refresh(&w,&state,&mut l,&mut io));
    assert!(l.scan.is_some());
    state.current_frame=199;
    assert!(refresh(&w,&state,&mut l,&mut io));
    assert!(l.scan.is_none());
    assert_eq!(io.calls.len(),4);
    // A score revision alone cannot discard the expensive terrain survey.
    state.current_frame=200;
    let old_score=l.previous.as_mut().unwrap().scores[0].score;
    l.previous.as_mut().unwrap().scores[0].score=old_score+1.;
    assert!(!refresh(&w,&state,&mut l,&mut io));
    assert!(l.scan.is_none());
    l.previous.as_mut().unwrap().scores[0].score=old_score;
    w.buildings.push((777,888,101,1,(1,2)));
    assert!(!refresh(&w,&state,&mut l,&mut io));
    assert!(l.scan.is_none());
    assert_eq!(io.calls.len(),4);
    w.seas=sea::Seas::new(&NavalMapQuery::default());
    assert!(!refresh(&w,&state,&mut l,&mut io));
    assert!(l.scan.is_some());
    let drain=|l:&mut Layout,io:&mut Oracle,w:&World,state:&GameState|{
        let snap=Snap::new(&intel,w,state,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&state.houses[0]);
        while l.scan.is_some(){l.scan_step(&v,io).unwrap()}
    };
    drain(&mut l,&mut io,&w,&state);
    assert!(refresh(&w,&state,&mut l,&mut io));
    assert_eq!(io.calls.len(),6);
    let shape=MapData{width:40,height:32,cells:(0..1280).map(|i|Cell{index:i,land_type:1,..Default::default()}).collect(),..Default::default()};
    w.init_terrain(&shape);
    assert!(!refresh(&w,&state,&mut l,&mut io));
    assert!(l.scan.is_some());
    drain(&mut l,&mut io,&w,&state);
    assert!(refresh(&w,&state,&mut l,&mut io));
    assert_eq!(io.calls.len(),8);
}
#[test]
fn full_scan_pending_disconnect_and_retry_do_not_publish_partial_coverage(){
    let mut w=expansion::tests::fixture_world();
    w.ground.terrain.retain(|&(x,y)|x<8&&y<8);
    let state=GameState{current_frame:93,houses:vec![House{self_:101,array_index:1,type_array_index:7,faction:"Arabs".into(),..Default::default()}],..Default::default()};
    let intel=Default::default();
    let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
    let v=View::build(&snap,&state.houses[0]);
    let mut io=Oracle::default();
    let mut l=Layout::default();l.prepare(&v);
    let (tx,rx)=std::sync::mpsc::channel();
    l.scan=Some(FullScan{pending:Some(rx),..Default::default()});
    assert!(!l.engine_map(&v,&[1],&mut io).unwrap());
    assert!(l.previous.is_none()&&l.scan.is_some()&&io.calls.is_empty());
    drop(tx);
    assert!(l.scan_step(&v,&mut io).is_err());
    assert!(l.previous.is_none()&&l.scan.is_none());
    let (tx,rx)=std::sync::mpsc::channel();
    l.scan=Some(FullScan{pending:Some(rx),..Default::default()});
    tx.send(Err(anyhow::anyhow!("cancelled"))).unwrap();
    assert!(l.engine_map(&v,&[1],&mut io).is_err());
    assert!(l.previous.is_none()&&l.scan.is_none());
    assert!(l.engine_map(&v,&[1],&mut io).unwrap());
    assert_eq!(io.calls.len(),1);
    assert!(l.previous.as_ref().unwrap().current(&v,l.generation,&[1]));
    l.previous.as_mut().unwrap().start=v.f+1;
    assert!(!l.previous.as_ref().unwrap().current(&v,l.generation,&[1]));
}

#[test]
fn defense24_rank_all_candidates(){
    use prost::Message;
    fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{from_value(x.clone()).unwrap()}
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let room=root.join("rooms/valley-cash-corner24a");
    let folder=root.join("resume24/defense24/rank2");
    let fetch=|k:&str|std::fs::read(room.join(k)).unwrap();
    let data:Value=serde_json::from_slice(&std::fs::read(folder.join("matrix.json")).unwrap()).unwrap();
    let init=GameState::decode(&*fetch("initial.pb")).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*fetch("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(fetch("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&room,pid,&init);
    w.init_terrain(&MapData::decode(&*fetch("terrain.pb")).unwrap());
    let intel=Default::default();
    let mut errors=BTreeMap::new();let mut count=0;let mut positions=0;
    for (i,scene) in data["scenes"].as_array().unwrap().iter().enumerate(){
        let s=GameState::decode(&*std::fs::read(folder.join(scene["path"].as_str().unwrap())).unwrap()).unwrap();
        w.refresh_fields(&s);
        let h=s.houses.iter().find(|h|h.array_index==6).unwrap();
        let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let q=&scene["q"];
        if i==5{
            let v=View::build(&snap,h);
            let mut b=Brain::new(h.array_index,h.self_);
            let obj=v.own[0];
            let check=|b:&mut Brain,v:&View,reg:&str,expect:bool|{
                let mut p=Plan::default();let ty=&v.w.types[&v.w.ids[reg]];
                b.placement(v,ty,obj,&mut p);
                assert_eq!(p.placement_groups,expect,"{reg} late group request");
                assert_eq!(p.buildings.len(),1);
            };
            check(&mut b,&v,"ATESLA",true);
            for reg in ["GAREFN","NASAM","GAGAP","GACSPH","GTGCAN","GAPILL"]{check(&mut b,&v,reg,false);}
            let k=(obj.pointer_self,obj.unique_id,v.w.ids["ATESLA"]);
            b.layout.attempts.entry(k).or_default().last=Some(v.f);
            check(&mut b,&v,"ATESLA",false);
            let a=b.layout.attempts.get_mut(&k).unwrap();
            a.last=None;a.pending=Some((v.f-59,(0,0)));
            check(&mut b,&v,"ATESLA",false);
            b.layout.attempts.get_mut(&k).unwrap().pending=Some((v.f-60,(0,0)));
            check(&mut b,&v,"ATESLA",true);
            b.layout.flight.insert(k.2,(k,(0,0)));
            check(&mut b,&v,"ATESLA",false);
            let l=&mut b.layout;
            assert!(!l.needs_front(Some("FrontOrAntiAir"),false,false));
            l.front_pressure=true;
            assert!(l.needs_front(Some("FrontOrAntiAir"),false,false));
            assert!(!l.needs_front(Some("AntiInfiltrationOrFront"),true,false));
            assert!(l.needs_front(Some("AntiInfiltrationOrFront"),false,false));
            assert!(!l.needs_front(Some("Front"),true,true));
            assert!(l.needs_front(Some("Front"),true,false));
        }
        for g in q["groups"].as_array().unwrap(){
            snap.troops.list.push(units::Troop{id:dec(&g[0]),owner:dec(&g[1]),domain:dec(&g[2]),members:dec(&g[3])});
        }
        snap.troops.frame=Some(s.current_frame);snap.allies.ready=true;snap.allies.teams=dec(&q["teams"]);
        let mut v=View::build(&snap,h);v.populate(&w.nav.route(v.home,&[]));
        if i==5{
            let mut b=Brain::new(h.array_index,h.self_);let mut p=Plan::default();
            b.placement(&v,&w.types[&w.ids["ATESLA"]],v.own[0],&mut p);
            assert!(!p.placement_groups);
        }
        let mut layout=Layout::default();layout.walls=dec(&scene["wall"]);
        for row in data["rows"].as_array().unwrap().iter().filter(|r|r["scene"]==i){
            let reg=row["reg"].as_str().unwrap();let mode=row["mode"].as_str().unwrap();
            let ty=w.ids[reg];let size=w.size(ty);
            assert_eq!(json!([size.w,size.h]),row["size"],"{reg} size");
            layout.front_pressure=dec(&row["pressure"]);layout.defense_target=dec(&row["target"]);
            let mut pts:Vec<Pos>=dec(&scene["pts"]);count+=1;positions+=pts.len();
            layout.defense_rank(&v,ty,mode,dec(&row["held"]),&mut pts);
            let mut want:Vec<Pos>=dec(&row["expected"]);
            if mode=="AntiAir" || (mode=="FrontOrAntiAir" && !layout.front_pressure) {
                // The old recording deliberately preferred the smallest coordinate
                // and counted the protecting towers. Reprice the original candidate
                // set independently with the revised coverage and spacing rules.
                let rules=&v.w.cfg.rules;
                let radius=match reg {
                    "GAGAP"=>get(rules,reg,"GapRadiusInCells").parse().unwrap_or(10.),
                    "YAGGUN"=>number(get(rules,get(rules,reg,"Weapon2"),"Range")),
                    _=>["Primary","Secondary","ElitePrimary","EliteSecondary"].iter()
                        .map(|k|number(get(rules,get(rules,reg,k),"Range"))).fold(0.,f64::max),
                };
                let towers:Vec<_>=v.own.iter().filter(|o|o.object_type==6 && w.name(o)==reg).map(|o|ground::raw(o)).collect();
                let nearest=|p|towers.iter().map(|&a|ground::gap(p,a)).fold(f64::INFINITY,f64::min);
                want.sort_by_cached_key(|&(x,y)|{
                    let center=(x*256+128*size.w,y*256+128*size.h);
                    let mut score=0i64;
                    for &o in &v.own {
                        let pos=ground::raw(o);
                        if o.object_type==6 && w.name(o)!=reg && ground::gap(pos,center)<=radius {
                            score+=i64::from(w.price(o))*if nearest(pos)<=radius{1}else{2};
                        }
                    }
                    (-score,std::cmp::Reverse(nearest(center).to_bits()),x,y)
                });
            }
            if pts!=want{
                let offset=pts.iter().zip(&want).take_while(|(x,y)|x==y).count();
                let n=errors.entry((reg,mode)).or_insert(0usize);*n+=1;
                if *n<=3{eprintln!("scene {i} {} {mode} {reg} held {} target {} pressure {} at {offset} observed {:?}/{} expected {:?}/{}",
                    row["name"],row["held"],row["target"],row["pressure"],pts.get(offset),pts.len(),want.get(offset),want.len());}
            }
        }
    }
    eprintln!("placement groups {count} input cells {positions} errors {errors:?}");
    assert_eq!((count,positions),(1794,313950));assert!(errors.is_empty());
}

#[test]
fn refinery_spawn26_keeps_accessible_first_choice_and_barracks(){
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let path=root.join("双对话续工_20261227/A/03_矿车/sites1");
    let rows:Value=serde_json::from_slice(&std::fs::read(path.join("check.json")).unwrap()).unwrap();
    let (mut count,mut cells)=(0,0);
    let mut changed=vec![];
    let mut observations=vec![];
    for tag in ["cross24-valley-force-w1-a","cross24-eg-force-v2-a","cross24-eg-force-v2-b"]{
        let out=root.join("rooms").join(tag);
        let load=|n:&str|std::fs::read(out.join(n)).unwrap();
        let init=GameState::decode(&*load("initial.pb")).unwrap();
        let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
        let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&map).unwrap();
        let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
        w.refresh_specs(&out,pid,&init);
        w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
        let ore:Vec<u32>=std::fs::read_dir(&out).unwrap().filter_map(|e|{
            e.ok()?.file_name().to_str()?.strip_prefix("ore-")?.strip_suffix(".pb")?.parse().ok()
        }).collect();
        for row in rows["cases"].as_array().unwrap().iter().filter(|r|r["tag"]==tag){
            let s=GameState::decode(&*std::fs::read(path.join(row["name"].as_str().unwrap())).unwrap()).unwrap();
            let frame=ore.iter().filter(|&&f|f<=s.current_frame).max().unwrap();
            w.update_minerals(MapData::decode(&*load(&format!("ore-{frame}.pb"))).unwrap());
            w.refresh_fields(&s);
            let intel=Default::default();
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,s.houses.iter().find(|h|row["seat"]==h.array_index).unwrap());
            let ty=row["ty"].as_u64().unwrap()as u32;
            let uid=row["uid"].as_u64().unwrap()as u32;
            let prior:Vec<Pos>=from_value(row["sites"].clone()).unwrap();
            let mut rank=prior.clone();
            prefer_outlets(&v,ty,&mut rank);
            let mut all=rank.clone();all.sort_unstable();
            let mut old=prior.clone();old.sort_unstable();
            assert_eq!(all,old);
            let mut again=rank.clone();
            prefer_outlets(&v,ty,&mut again);
            assert_eq!(again,rank);
            let mut single=vec![prior[0]];
            prefer_outlets(&v,ty,&mut single);
            assert_eq!(single,[prior[0]]);
            if uid==1269185{
                assert_eq!(s.current_frame,20707);
                assert_eq!(prior[0],(163,174));
                let mut routes=BarracksRoutes::new(&v);
                let reachable:Vec<_>=prior.iter().map(|&p|routes.miner_outlets(&v,at(&w,ty,p))).collect();
                eprintln!("spawn {uid} {:?} -> {:?}, {:?}",prior,rank,reachable);
                assert_eq!(reachable,[false,false,true]);
                let mut constrained=prior[..2].to_vec();
                prefer_outlets(&v,ty,&mut constrained);
                assert_eq!(constrained,prior[..2]);
                assert_eq!(rank,[(151,164),(163,174),(163,173)]);
            }
            if rank!=prior{changed.push(uid);}
            count+=1;cells+=rank.len();
            observations.push(json!([tag,s.current_frame,uid,ty,prior[0],rank[0],rank.len()]));
        }
    }
    assert_eq!((count,cells),(34,4767));
    assert_eq!(changed,[1269185]);
    if let Some(dst)=std::env::var_os("NX_ORESPAWN26_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(dst).unwrap(),&observations).unwrap();
    }
}

#[test]
fn outlets24_rank_before_and_after_obstruction_check(){
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let out=root.join("rooms/valley-cash-entry24c");
    let load=|n:&str|std::fs::read(out.join(n)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&map).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&out,pid,&init);
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let mut n=0;let mut guns=0;let mut reranked=0;let mut cells=0;let mut failures=vec![];
    for seat in [3,4]{
        let rows:Value=serde_json::from_slice(&load(&format!("layout24-outlets-budget349-{seat}.json"))).unwrap();
        let path=root.join(format!("resume24/sites24-budget349-{seat}"));
        for row in rows["steps"].as_array().unwrap(){
            let f=row["f"].as_u64().unwrap();
            let raw=std::fs::read(path.join(format!("{f}.pb"))).unwrap();
            let s=GameState::decode(&*raw).unwrap();
            let ty=row["typ"].as_u64().unwrap()as u32;
            let reg=row["reg"].as_str().unwrap();
            let source:Vec<Pos>=from_value(row["source"].clone()).unwrap();
            let want:Vec<Pos>=from_value(row["final"].clone()).unwrap();
            assert_eq!(w.types[&ty].reg_id,reg);
            assert_eq!(row["chain"],true,"{seat} {f} {reg}");
            assert_eq!(row["errors"],json!([]));
            assert_eq!(row["needs_full_map"],false);
            let intel=Default::default();
            w.refresh_fields(&s);
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==seat).unwrap());
            if row["mode"]=="GrandCannon"{
                let mut ranked=source.clone();ranked.sort_unstable();
                Layout::default().defense_rank(&v,ty,"GrandCannon",false,&mut ranked);guns+=1;
                if ranked!=source{failures.push((seat,f,reg.to_owned(),"base cannon order"));}
            }
            let mut after=source.clone();
            prefer_outlets(&v,ty,&mut after);
            if source!=want{
                reranked+=1;
                eprintln!("h{seat} f{f} {reg} first difference at {:?} of {} first kept {}",
                    source.iter().zip(&want).position(|(a,b)|a!=b),source.len(),source.first()==want.first());
            }
            if after!=want{failures.push((seat,f,reg.to_owned(),"outlet order"));}
            let mut sorted=source.clone();sorted.sort_unstable();after.sort_unstable();
            assert_eq!(sorted,after);
            cells+=source.len();n+=1;
        }
    }
    eprintln!("{n} rankings {cells} cells {guns} cannon {reranked} reranked errors {failures:?}");
    assert_eq!(n,62);assert!(guns>4&&reranked>=6);assert!(failures.is_empty());
}

#[test]
fn anchor24_sale_precedes_placement_in_same_snapshot(){
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let room=root.join("rooms/valley-cash-entry24c");
    let out=root.join("resume24/anchor24a");
    let load=|n:&str|std::fs::read(room.join(n)).unwrap();
    let g=GameState::decode(&*load("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&g,&map).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&room,pid,&g);
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let s=GameState::decode(&*std::fs::read(out.join("before.pb")).unwrap()).unwrap();
    w.refresh_fields(&s);
    let data:Value=serde_json::from_slice(&std::fs::read(out.join("case.json")).unwrap()).unwrap();
    let points:Vec<Pos>=from_value(data["place"]["sites"].clone()).unwrap();
    let ty=data["place"]["type"].as_u64().unwrap()as u32;
    let who=data["sale"][2].as_i64().unwrap()as i32;
    let q=Order{seat:who,op:5,actor:data["sale"][9].as_u64().unwrap()as u32,x:data["sale"][7].as_i64().unwrap()as i32,..Default::default()};
    let f=s.current_frame;
    let intel=Default::default();
    let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    let h=s.houses.iter().find(|h|h.array_index==who).unwrap();
    let v=View::build(&snap,h);
    let mut b=Brain::new(who,h.self_);
    b.layout.prepare(&v);
    let prior=b.layout.frontier(&v,ty);
    let prior_n=b.layout.anchors.len();
    assert!(prior_n>1&&points.len()==14&&points.iter().all(|p|prior.contains(p)));
    let product=data["place"]["product"].as_u64().unwrap()as u32;
    let ptr=s.objects.iter().find(|o|o.unique_id==product).unwrap().pointer_self;
    let token=(ptr,product,ty);
    b.layout.attempts.insert(token,Attempt{cached:Some((f,points.clone())),batch:points.iter().copied().collect(),..Default::default()});
    let other=Order{seat:q.seat+1,..q};
    let reused=Order{x:q.x+1,..q};
    b.layout.prepare_orders(&v,&[other,reused]);
    assert_eq!(prior,b.layout.frontier(&v,ty));
    assert_eq!(b.layout.attempts[&token].batch.len(),points.len());
    b.sent(q,f);
    b.layout.prepare(&v);
    assert!(b.layout.attempts[&token].batch.is_empty()&&b.layout.attempts[&token].cached.is_none());
    let after=b.layout.frontier(&v,ty);
    assert_eq!(b.layout.anchors.len()+1,prior_n);
    let off=points.iter().filter(|p|after.contains(p)).count();
    eprintln!("live sale {f}: {} -> {} baseline options, {} stale gun positions still available",prior.len(),after.len(),off);
    assert_eq!(off,0);
    assert!(!after.is_empty()&&after.iter().all(|p|prior.contains(p)));
    assert!(after.iter().all(|&p|b.layout.anchors.iter().any(|&a|at(&w,ty,p).adjacent(a))));
    // The footprint remains occupied. A blocked sale must immediately restore
    // construction range. Stale receipts must not release a different sale.
    let sold=s.objects.iter().find(|o|o.unique_id==q.x as u32).unwrap();
    assert!(v.placement_cells().contains(&point(sold)));
    let rejection=|order,frame|Receipt{frame,order,status:2,code:-11,age:0.};
    for wrong in [rejection(q,f-1),rejection(reused,f),rejection(other,f)]{
        b.ack(f,&wrong,&w);b.layout.prepare(&v);
        assert_eq!(after,b.layout.frontier(&v,ty));
    }
    b.ack(f,&rejection(q,f),&w);b.layout.prepare(&v);
    assert_eq!(prior,b.layout.frontier(&v,ty));
    for kind in [0,1,2]{
        b.layout.prepare_orders(&v,&[Order{kind,..q}]);
        assert_eq!(after,b.layout.frontier(&v,ty));
        b.layout.prepare(&v);
        assert_eq!(prior,b.layout.frontier(&v,ty));
    }
    for (new_uid,mission)in [(false,19),(true,5)]{
        let mut state=s.clone();
        let o=state.objects.iter_mut().find(|o|o.pointer_self==q.actor).unwrap();
        if new_uid{o.unique_id+=1;b.sent(q,f);}
        o.current_mission=mission;
        let view=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
        let now=View::build(&view,h);
        b.layout.prepare(&now);
        assert_eq!(&b.layout.frontier(&now,ty),if new_uid{&prior}else{&after});
    }
}

#[test]
fn anchor24_task_admission_reaches_live_building_orders(){
    use prost::Message;
    struct Scan<'a>(&'a GameState);
    impl Engine for Scan<'_>{
        fn pending(&mut self,owner:u32,token:Token)->Result<Option<(bool,u32)>>{
            Ok(Some((completed(self.0,owner,token),self.0.current_frame)))
        }
        fn place(&mut self,q:PlaceQuery)->Result<PlaceQuery>{Ok(q)}
        fn probe(&mut self,_:ManeuverQuery)->Result<(ManeuverQuery,Option<GameState>)>{unreachable!()}
    }
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    for (room,case)in [("valley-cash-entry24c","anchor24a"),("valley-cash-anchor24b","anchor24b")]{
        let dir=root.join("rooms").join(room);
        let proof=root.join("resume24").join(case);
        let load=|n:&str|std::fs::read(dir.join(n)).unwrap();
        let g=GameState::decode(&*load("initial.pb")).unwrap();
        let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
        let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&g,&map).unwrap();
        let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
        w.refresh_specs(&dir,pid,&g);
        w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
        let s=GameState::decode(&*std::fs::read(proof.join("before.pb")).unwrap()).unwrap();
        w.refresh_fields(&s);
        let data:Value=serde_json::from_slice(&std::fs::read(proof.join("case.json")).unwrap()).unwrap();
        let points:Vec<Pos>=from_value(data["place"]["sites"].clone()).unwrap();
        let ty=data["place"]["type"].as_u64().unwrap()as u32;
        let seat=data["sale"][2].as_i64().unwrap()as i32;
        let q=Order{seat,op:5,actor:data["sale"][9].as_u64().unwrap()as u32,x:data["sale"][7].as_i64().unwrap()as i32,..Default::default()};
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let h=s.houses.iter().find(|h|h.array_index==seat).unwrap();
        let v=View::build(&snap,h);
        let mut b=Brain::new(seat,h.self_);
        b.settled=true;
        b.layout.prepare(&v);
        let prior=b.layout.frontier(&v,ty);
        assert!(prior.contains(&points[0]));
        let product=data["place"]["product"].as_u64().unwrap()as u32;
        let ptr=s.objects.iter().find(|o|o.unique_id==product).unwrap().pointer_self;
        let token=(ptr,product,ty);
        assert!(completed(&s,h.self_,token));
        b.layout.attempts.insert(token,Attempt{cached:Some((s.current_frame,points.clone())),batch:points.iter().copied().collect(),..Default::default()});
        let held=data["place"]["held"]==true;
        if held{
            let def:Value=serde_json::from_slice(&std::fs::read(proof.join("defense.json")).unwrap()).unwrap();
            let target=from_value(def["releases"][ty.to_string()].clone()).unwrap();
            b.defenses.replay_reserve(ty,from_value(def["identity"].clone()).unwrap(),target);
            assert_eq!(b.defenses.release(ty),Some(target));
        }
        let mut plan=Plan::default();
        plan.buildings.push(token);
        b.building_orders(&snap,&mut plan,&[q],&mut Scan(&s)).unwrap();
        assert_eq!(b.layout.leaving,[(q.actor,q.x as u32)]);
        let after=b.layout.frontier(&v,ty);
        assert!(!after.is_empty()&&!after.contains(&points[0]));
        let new_sites=plan.orders.iter().filter(|o|o.op==2).map(|o|(o.x/256,o.y/256)).collect::<Vec<_>>();
        if held{
            // Every in-range location needs the sold building. Do not drop
            // a reserved turret at an unrelated location across the map.
            let target=task_book::lookup(&v,b.defenses.release(ty).unwrap()).unwrap();
            let reach=number(get(&w.cfg.rules,get(&w.cfg.rules,w.name(snap.index[&ptr]),"Primary"),"Range"));
            assert!(reach>0.&&points.iter().all(|&p|ground::gap(ground::mid(p),ground::raw(target))<=reach));
            assert!(after.iter().all(|&p|ground::gap(ground::mid(p),ground::raw(target))>reach));
            assert!(new_sites.is_empty());
        }else{assert_eq!(new_sites.len(),1);}
        assert!(new_sites.iter().all(|p|after.contains(p)));
        eprintln!("{}: rejected {:?} excluded, chosen {:?}, retained {}/{} options",s.current_frame,points[0],new_sites,after.len(),prior.len());
        let mut no_admission=Plan::default();
        b.building_orders(&snap,&mut no_admission,&[],&mut Scan(&s)).unwrap();
        assert!(b.layout.leaving.is_empty());
        assert_eq!(b.layout.frontier(&v,ty),prior);
    }
}

#[test]
fn regular_ini_bypasses_held_defense_ranking(){
    let front=Some("Front");
    let guard=Some("AntiInfiltration");
    let ini=Some("Ini");
    for held in [false,true]{
        assert_eq!(Layout::placement_mode(ini,guard,held),None);
        assert_eq!(Layout::placement_mode(None,guard,held),guard);
        assert_eq!(Layout::placement_mode(front,guard,held),if held{guard}else{front});
        assert_eq!(Layout::placement_mode(front,ini,held),if held{None}else{front});
        assert_eq!(Layout::placement_mode(Some(""),None,held),front);
    }
}

#[test]
fn placement_defaults_follow_display_names_and_live_aliases(){
    for (name,expected) in [
        ("Soviet Ore Refinery",Role::Ore),("Allied Ore Refinery",Role::Extend),
        ("Allied Pill Box",Role::Extend),("Yuri Gattling Cannon",Role::Extend),
        ("Soviet Sentry Gun",Role::Guard),("Soviet Industrial Plant",Role::Center),
        ("Soviet Iron Curtain Device",Role::Center),("Soviet Shipyard",Role::Naval),
        ("Captured Soviet\tBattle   Lab II",Role::Center),("soviet Battle Lab",Role::Extend),
    ]{assert_eq!(default_role(name),expected);}
    let mut w=expansion::tests::fixture_world();
    let ty=77777;
    w.cfg.rules.entry("BASELAB".into()).or_default().insert("Name".into(),"Shared Lab".into());
    w.cfg.nx.insert("BuildingPlacement".into(),[("CenterBuildings".into(),"BASELAB".into())].into());
    w.types.insert(ty,Type{pointer_self:ty,reg_id:"LIVELAB".into(),name:"Shared Lab".into(),..Default::default()});
    assert_eq!(role(&w,ty),Role::Center);
    w.cfg.nx.remove("BuildingPlacement");
    assert_eq!(role(&w,ty),Role::Extend);
    w.types.get_mut(&ty).unwrap().naval=true;
    assert_eq!(role(&w,ty),Role::Naval);
}

#[test]
fn shipyard_closes_pockets_on_both_sides_of_a_launch(){
    // Only the shoreline around two neighbouring 4x4 yards is needed.
    let mut seas=sea::Seas::default();
    for (row,last) in [52,52,51,51,49,48,46,46,46,45,44,44,44,42,42,36].into_iter().enumerate(){
        for x in 35..=last{
            let p=(x,74+row as i32);
            seas.open_water.insert(p);seas.sea_at.insert(p,0);
        }
    }
    let rect=|p|Rect::new(1,Size{w:4,h:4,base:false,adj:12},p);
    let occupied=rect((43,79)).cells().collect::<HashSet<_>>();
    // From the old yard the launch at (45,83) is isolated in one or
    // five cells. The third choice isolates another exit to the east.
    for (pos,trapped) in [((41,83),true),((40,83),true),((46,75),true),
                          ((45,75),false),((44,75),false)]{
        assert_eq!(traps_ship(&seas,&occupied,0,rect(pos)),trapped,"{pos:?}");
    }
    assert!(!traps_ship(&seas,&HashSet::new(),0,rect((41,83))));
}

#[test]
fn shipyard_uses_bridge_links_and_requires_a_proven_cut(){
    let site=Rect::new(1,Size{w:4,h:4,base:false,adj:12},(0,0));
    let mut seas=sea::Seas::default();
    for p in site.cells().chain((-30..=20).map(|x|(x,0))){
        seas.open_water.insert(p);seas.sea_at.insert(p,4);
    }
    let empty=HashSet::new();
    assert!(!traps_ship(&seas,&empty,4,site)); // 17 cells, larger than this yard
    let blocked=HashSet::from([(20,0)]);
    assert!(traps_ship(&seas,&blocked,4,site)); // exactly one footprint
    assert!(!traps_ship(&seas,&blocked,1,site));
    seas.open_water.remove(&(0,2));
    assert!(!traps_ship(&seas,&blocked,4,site));
    seas.open_water.insert((0,2));
    // A dry bridge deck can connect to the wider sea but is not a launch cell.
    for x in -1..=4{seas.sea_at.insert((x,-1),4);}
    assert!(!traps_ship(&seas,&blocked,4,site));
    seas.sea_at.remove(&(2,-1));
    assert!(traps_ship(&seas,&blocked,4,site));
    assert!(!traps_ship(&seas,&HashSet::from([(4,0)]),4,site));
}

#[test]
fn shipyard_fallback_retains_retry_age_and_submission_budget(){
    let ordered=(0..32).map(|x|(x,1)).collect::<Vec<_>>();
    let mut calls=0;
    let batch=yard_batch(&ordered,&HashMap::new(),|p|{calls+=1;p.0<3});
    assert_eq!(calls,11);
    assert_eq!(batch,&ordered[3..11]);
    assert_eq!(yard_batch(&ordered,&HashMap::new(),|_|true),&ordered[..8]);
    assert_eq!(yard_batch(&ordered[..1],&HashMap::new(),|_|panic!()),&ordered[..1]);
    assert!(yard_batch(&[],&HashMap::new(),|_|panic!()).is_empty());
    let rejected=ordered.iter().skip(2).map(|&p|(p,if p.0<5{120}else{121})).collect();
    let batch=yard_batch(&ordered,&rejected,|p|p.0%2==0);
    assert_eq!(batch,[(1,1),(0,1),(3,1),(2,1),(4,1),(5,1),(7,1),(9,1)]);
}

#[test]
fn battle_lab_keeps_a_factory_door_free_when_possible(){
    let lab=[(0,0),(1,0),(2,0),(0,1),(1,1),(2,1)];
    let gate=[(156,154)];
    let original=[(156,153),(156,154),(154,151),(153,151),(154,156)];
    let mut pts=original;
    rank_factory_gates(&mut pts,&lab,&gate);
    assert_eq!(pts,[(154,151),(153,151),(154,156),(156,153),(156,154)]);
    rank_factory_gates(&mut pts,&lab,&[(156,154),(154,152)]);
    assert_eq!(pts[0],(154,156));
    let mut forced=original[..2].to_vec();
    rank_factory_gates(&mut forced,&lab,&gate);
    assert_eq!(forced,&original[..2]);
    let mut holes=original;
    rank_factory_gates(&mut holes,&[(1,1),(2,1)],&gate);
    assert_eq!(holes,original);
    rank_factory_gates(&mut holes,&lab,&[]);
    assert_eq!(holes,original);
}


#[test]
fn anti_air_one_discount_then_spread() {
    let size=Size{w:1,h:1,adj:2,base:false};
    let old=[ground::mid((9,10)),ground::mid((10,10))];
    for (price,best) in [(1999,(21,10)),(2000,(21,10)),(2001,(11,10))] {
        let mut pts=[(11,10),(21,10)];
        anti_air_sites(&mut pts,size,4.,&old,[(ground::mid((12,10)),price),(ground::mid((25,10)),1000)].into_iter());
        assert_eq!(pts[0],best);
    }
}
