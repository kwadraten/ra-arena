
// Uses the original snapshots, local map capture and player markers.
// No external command is issued by this comparison.
#[test]
fn marker_replay_dec30() {
    use prost::Message; use std::{fs,path::PathBuf};
    use withdraw::{coordinates,vector};
    let Some(root)=std::env::var_os("NX_FIVE").map(PathBuf::from) else{return};
    let bytes=|k:&str|fs::read(root.join(k)).unwrap();
    let initial=GameState::decode(&*bytes("initial3.pb")).unwrap();
    let map=NavalMapQuery::decode(&*bytes("rooms/map-3/map.pb")).unwrap();
    let game=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut w=World::new(&game,&initial,&map).unwrap();
    w.init_terrain(&MapData::decode(&*bytes("rooms/map-3/terrain.pb")).unwrap());
    let specs=bytes("original3/nx_building_specs.txt");
    let pid=std::str::from_utf8(specs.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&root.join("original3"),pid,&initial);
    assert!(w.shapes.len()>300);
    let mut rows=vec![];
    for frame in (27000..=35400).step_by(600){
        let st=GameState::decode(&*bytes(&format!("s3-{frame}.pb"))).unwrap();
        let intel=crate::special::Intel::default();
        let marker=if frame<29182{(0,6,71,100,0)}else{(0,7,71,95,0)};
        let previous=if frame<29182{(0,5,68,93,0)}else{(0,6,71,100,0)};
        let snap=Snap::new(&intel,&w,&st,&[],[!0;4],0,vec![previous,marker]);
        let group=st.houses.iter().filter(|h|matches!(h.array_index,1..=3)).map(|h|h.self_).collect::<Vec<_>>();
        let v=View::build(&snap,&st.houses[1]);
        let cars=interrupt::available(&v,&group,&HashSet::new()).into_iter().filter(|u|
            matches!(w.name(u),"FV"|"HTK")&&w.ground.bridge_deck.contains(&point(u))).collect::<Vec<_>>();
        let mut flags=Orders::default();
        flags.assign(&v,&group,&cars,1.);
        let mut orders=Actions::new();
        flags.orders(&v,&mut orders,&mut Default::default());
        for &u in &cars{
            let ptr=u.pointer_self;
            let Some(a)=orders.get(&ptr)else{continue};
            let mut prior=a.clone();prior.limits.marked=false;
            let mut before=Actions::from([(ptr,prior)]);
            let mut after=Actions::from([(ptr,a.clone())]);
            let mut plan=Director::default();
            plan.mobile.protect(&v,u,"MEIQIU1",&mut before);
            plan.mobile.protect(&v,u,"MEIQIU1",&mut after);
            let old=&before[&ptr];let new=&after[&ptr];
            let changed=old.step!=new.step;
            if changed {
                assert!(old.reason.ends_with(":blocked"));
                let end=coordinates(new.goal().unwrap());
                let zones=avoidance::risk(&v,u,a.goal(),true);
                assert!(march::direct_to(&v,u,vector(end),None));
                assert!(interrupt::spider_safe(raw(u),end,&zones));
                assert!(plan.allowed(&v,u,new,end,false));
            }
            rows.push(serde_json::json!([frame,u.unique_id,w.name(u),point(u),marker,old.reason,new.reason,
                new.goal().map(|p|road::cell(coordinates(p))),changed]));
        }
    }
    fs::write(root.join("marker-check.json"),serde_json::to_vec_pretty(&rows).unwrap()).unwrap();
    println!("Bridge samples {}, previously blocked {}, now moving {}",rows.len(),
        rows.iter().filter(|r|r[5]=="MEIQIU1:avoid ground:blocked").count(),
        rows.iter().filter(|r|r[8]==true).count());
    assert_eq!(rows.len(),52);
    assert_eq!(rows.iter().filter(|r|r[8]==true).count(),42);
    assert_eq!(rows.iter().filter(|r|r[8]==true && r[2]=="FV").count(),17);
}




#[test]
fn partial_route_needs_a_mark_and_must_clear_the_deck(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let intel=crate::special::Intel::default();
    let st=state(&mut w,&serde_json::json!({"frame":1700,"houses":[[1,1,false,0],[2,2,false,0]],"units":[
        [100,10,1,"FV",1,2688,2688,200,600,5,0,false,false]]}));
    for x in 9..=14{for y in 0..45{w.ground.bridge_deck.insert((x,y));}}
    let snap=Snap::new(&intel,&w,&st,&[],[!0;4],0,vec![]);
    let v=View::build(&snap,&st.houses[0]);
    let u=&st.objects[0];
    let goal=withdraw::vector(ground::mid((30,10)));
    let forward=|_:Pos,p:Pos|p.0<20*256;
    let intact=march::vector_detour(&v,u,goal,0.,&HashSet::new(),&[],None,2048,80.,forward);
    assert!(intact.is_none());
    let marked=march::marked_detour(&v,u,goal,0.,forward).unwrap();
    assert_eq!(marked.last(),Some(&ground::mid((19,10))));
    let back=march::marked_detour(&v,u,goal,0.,|_,p|p.0<14*256).unwrap();
    assert_eq!(back.last(),Some(&ground::mid((8,10))));
    assert!(march::marked_detour(&v,u,goal,0.,|_,_|false).is_none());
}

#[test]
fn parked_units_leave_their_own_foundation_but_active_orders_are_not_claimed(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let intel=crate::special::Intel::default();
    for (building,unit,width) in [("NADEPT","HTNK",4),("NAWEAP","DOG",5)]{
        let mut st=state(&mut w,&serde_json::json!({"frame":1760,"houses":[[1,1,false,0],[2,2,false,0]],"units":[
            [110,11,1,building,1,2688,2688,1000,1000,5,0,false,false],
            [120,12,1,unit,1,2688,2688,400,600,5,0,false,false]]}));
        let ty=st.objects[0].pointer_technotypeclass;
        let size=Size{w:width,h:3,base:true,adj:2};
        w.specs.insert(ty,size);
        let body=(0..width).flat_map(|x|(0..3).map(move |y|(x,y))).collect();
        w.shapes.insert(ty,ground::Foundation{size,body,placement:vec![],naval:false,refinery:false,exit:(0,0,0)});
        let full=w.types[&st.objects[1].pointer_technotypeclass].strength;
        st.objects[1].health=full;
        for case in 0..8 {
            let mut s=st.clone();
            match case{
                1=>s.objects[1].first_radio_link=110,
                2=>s.objects[1].target_object=110,
                3=>s.objects[1].current_mission=2,
                4=>s.houses[0].is_human_player=true,
                5=>s.objects[0].pointer_house=2,
                6=>s.objects[1].destination=Some(ground::xy((8192,8192))),
                7=>s.objects[1].health-=1,
                _=>{}
            }
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let mut plan=crate::brain::Plan::default();
            let mut exits=crate::brain::clearance::Exits::default();
            exits.inspect(&v,&mut plan,&HashMap::new(),&Default::default());
            let found=if unit=="HTNK"{plan.orders.iter().any(|o|o.actor==120&&o.z==crate::bridge::YARD_EXIT&&o.flag==11)}
                else{plan.legs.iter().any(|l|l.corner_exit&&l.order.actor==120)};
            assert_eq!(found,case==0||(case==7&&unit=="DOG"),"{unit} case {case}");
        }
    }
}

// Fresh evaluations isolate the country-specific sortie condition. These are
// not a reconstruction of the previous orders, paths or squad histories.
#[test]
fn french_gate_replay_dec30() {
    use prost::Message;
    use std::{fs,path::PathBuf};
    let Some(root)=std::env::var_os("NX_FIVE").map(PathBuf::from) else{return};
    let bytes=|k:&str|fs::read(root.join(k)).unwrap();
    let initial=GameState::decode(&*bytes("initial4.pb")).unwrap();
    let map=NavalMapQuery::decode(&*bytes("rooms/map-4/map.pb")).unwrap();
    let game=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut w=World::new(&game,&initial,&map).unwrap();
    w.init_terrain(&MapData::decode(&*bytes("rooms/map-4/terrain.pb")).unwrap());
    let specs=bytes("original4/nx_building_specs.txt");
    let pid=std::str::from_utf8(specs.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&root.join("original4"),pid,&initial);
    assert!(w.shapes.len()>300);
    let mut rows=vec![];
    for frame in [18954,19278,19581,19893,20223,20546,20849,21178,21484,21801]{
        let st=GameState::decode(&*bytes(&format!("last{frame}.pb"))).unwrap();
        let intel=crate::special::Intel::default();
        let owners=vec![st.houses[1].self_,st.houses[2].self_];
        let mut snap=Snap::new(&intel,&w,&st,&[],[!0;4],0,vec![]);
        snap.allies.ready=true;
        snap.allies.teams=vec![owners.clone()];
        snap.allies.direct=vec![(owners[0],owners[1]),(owners[1],owners[0])];
        let v=View::build(&snap,&st.houses[1]);
        let mut d=Director::default();
        d.awareness.owners=owners.clone();
        let available=interrupt::available(&v,&owners,&HashSet::new());
        let armor=available.iter().copied().filter(|u|matches!(w.name(u),"MTNK"|"MGTK"|"HTNK"|"APOC")).collect::<Vec<_>>();
        let fr=armor.iter().copied().filter(|o|o.pointer_house==owners[0]).collect::<Vec<_>>();
        let local=fr.iter().copied().filter(|u|contact::home(&v,v.h.self_,raw(u))).collect::<Vec<_>>();
        let opts=d.env.prepare(&v,&owners);
        let mut checks=french::Openings::default();
        let mut evaluated=vec![];
        for o in &opts{
            let a=checks.test(&v,&d.awareness,o,&fr).unwrap();
            let b=checks.test(&v,&d.awareness,o,&armor).unwrap();
            let c=checks.test(&v,&d.awareness,o,&local).unwrap();
            evaluated.push(serde_json::json!([o.gate,o.target,a,b,c]));
        }
        let solo=evaluated.iter().filter(|e|e[2]==true).count();
        let both=evaluated.iter().filter(|e|e[3]==true).count();
        let home_ok=evaluated.iter().filter(|e|e[4]==true).count();
        let mut probe=Director::default();
        probe.session=Some((st.economy_session_id,1));
        probe.roster.next=1;
        let commands=probe.plan(&v,&owners,&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
        let mut reasons=BTreeMap::new();
        for u in &fr{
            let name=commands.orders.get(&u.pointer_self).map_or("early or unassigned",|a|a.reason.as_str());
            *reasons.entry(name).or_insert(0u32)+=1;
        }
        rows.push(serde_json::json!({"frame":frame,"home_french":local.len(),"home_ok":home_ok,"fresh_plan":reasons,"french":fr.len(),"both":armor.len(),"options":opts.len(),"solo_ok":solo,"together_ok":both,"detail":evaluated}));
    }
    fs::write(root.join("sortie-check.json"),serde_json::to_vec_pretty(&rows).unwrap()).unwrap();
    assert!(rows.iter().any(|r|r["options"].as_u64().unwrap()>0));
}
