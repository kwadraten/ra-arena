use super::*;
use ground::xy;

const HOUSE:u32=11;
fn obj(ptr:u32,id:u32,at:Pos)->Object{
    Object{pointer_house:HOUSE,pointer_self:ptr,pointer_technotypeclass:id,unique_id:ptr+1,
        object_type:match id{1|3=>6,4=>15,_=>1},coordinates:Some(xy(at)),on_map:true,health:1000,
        movement_domain:1,..Default::default()}
}
pub(in crate::brain) fn fixture_world()->World{Case::new().world}
fn yard()->Object{obj(0x1234,1,(10000,10000))}
fn car()->Object{obj(0xabcd,2,(10000,10000))}

#[test]
fn expansion26_only_packing_source_loses_its_building_queue(){
    let mut c=Case::new();
    let check=|c:&Case,ready:bool,packing_last:bool|{
        let intel=Default::default();
        let s=Snap::new(&intel,&c.world,&c.s,&[],[0;4],0,vec![]);
        let v=View::build(&s,&c.s.houses[0]);
        assert_eq!(c.b.expansion.has_production_yard(&v),ready);
        assert_eq!(c.b.expansion.packing_last(&v),packing_last);
    };
    c.s.objects=vec![car()];check(&c,false,false);
    c.s.objects.push(yard());check(&c,true,false);
    c.b.expansion.pack=Some(Pack{base:identity(&yard()),origin:(10000,10000),before:HashSet::new(),
        start:1,next:30,accepted:true,goal:(20000,10000),yard:1});
    check(&c,false,true);
    c.s.objects.push(obj(0x2222,1,(30000,10000)));check(&c,true,false);
    c.s.objects.remove(1);check(&c,true,false);
    c.s.objects[1].in_limbo=true;check(&c,false,true);
    c.s.objects[1].in_limbo=false;c.s.objects[1].health=0;check(&c,false,true);
    c.s.objects[1].health=1000;c.s.objects[1].pointer_house=HOUSE+1;check(&c,false,true);
}
#[derive(Default)]
struct Sim{
    requested:Vec<Vec<Pos>>,legal:Option<Vec<Pos>>,probes:usize,
    update:Option<GameState>,divert:Option<Pos>,extra:f64,
}
impl Engine for Sim{
    fn place(&mut self,mut q:PlaceQuery)->Result<PlaceQuery>{
        assert!(q.terrain_only&&q.coordinates.len()<=900);
        self.requested.push(q.coordinates.iter().map(|c|(c.x/256,c.y/256)).collect());
        if let Some(ok)=&self.legal{q.coordinates.retain(|c|ok.contains(&(c.x/256,c.y/256)))}
        Ok(q)
    }
    fn probe(&mut self,mut q:ManeuverQuery)->Result<(ManeuverQuery,Option<GameState>)>{
        self.probes+=1;
        assert!((1..=8).contains(&q.probes.len()));
        for p in &mut q.probes{
            assert_eq!(p.max_cells,32.);
            assert_eq!(p.owner,HOUSE);
            *p=ManeuverProbe{unit:p.unit,unique_id:p.unique_id,target:p.target,valid:true,reachable:true,
                waypoint:self.divert.map(xy).or(p.goal),distance_cells:self.extra,..Default::default()};
        }
        Ok((q,self.update.take()))
    }
}
struct Case{
    world:World, s:GameState, b:Brain, engine:Sim,
}
impl Case{
    fn new()->Self{
        let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
        let cfg=Config::read(&game).unwrap();
        let map=NavalMapQuery{width:230,height:100,cells:(0..230).flat_map(|x|(0..100).map(move|y|NavalTerrainCell{x,y,land:true,land_edges:255,..Default::default()})).collect(),..Default::default()};
        let nav=Nav::new(&game,&map).unwrap();
        let mut ground=ground::Ground::new(&map,&nav);
        ground.terrain=nav.cells.iter().copied().collect();
        ground.passable=ground.terrain.clone();ground.geo=geometry::Geometry::new(&ground.passable);
        let meta=ground::Foundation::parse(&["B","1","0","3","3","2","1","0","0","0","0","0","NACNST","Yard","-","-"]).unwrap();
        let ids:HashMap<_,_>=["NACNST","SMCV","NAWEAP","E2","AMCV","PCV","NADEPT","HTNK","HARV"].iter().enumerate().map(|(i,&s)|(s.to_owned(),(i+1) as u32)).collect();
        let types=ids.iter().map(|(n,&id)|(id,Type{reg_id:n.clone(),pointer_self:id,array_index:id as i32,r#type:match id{1|3|7=>7,4=>16,_=>40},..Default::default()})).collect();
        let weapons=ids.iter().map(|(n,&id)|(id,tactics::weapon(&cfg,n))).collect();
        let mut world=World{difficulties:Default::default(),ident:identity::Registry::new(&cfg,&profiles::Catalog::load(&game).unwrap(),&types,&Default::default()),map_failed:false,defense_map_ready:map.version==1&&!map.cells.is_empty(),entry_sizes:Default::default(),registrations:Default::default(),flyers:Default::default(),aa_types:Default::default(),armies:situation::army_types(&types),listener:Default::default(),catalog:profiles::Catalog::load(&game).unwrap().into(),source:Default::default(),spec_revision:0,deposits:Default::default(),ore_margin:Default::default(),battle:battle::Battle::open(&game).unwrap(),types,ids,groups:Default::default(),
            specs:[(1,meta.size)].into(),shapes:[(1,meta)].into(),ground,seas:sea::Seas::new(&map),ore_ready:true,fields:vec![],fields_dirty:false,placement_mask:None,buildings:vec![],cfg,nav,weapons,tree_objects:vec![],trees:Default::default(),
            radiation:vec![],rad_frame:0,contacts:Default::default()};
        world.update_minerals(ore(&[(195,39)]));
        let s=GameState{houses:vec![House{array_index:3,self_:HOUSE,faction:"Arabs".to_string(),type_array_index:6,..Default::default()}],objects:vec![yard()],..Default::default()};
        let mut b=Brain::new(3,HOUSE);b.settled=true;b.expansion.enabled=true;
        Self{b,world,s,engine:Sim::default()}
    }
    fn tick(&mut self,f:u32)->Plan{self.with_orders(f,vec![])}
    fn with_orders(&mut self,f:u32,orders:Vec<Order>)->Plan{
        self.s.current_frame=f;
        let intel=Default::default();
        let s=Snap::new(&intel,&self.world,&self.s,&[],[0;4],0,vec![]);
        let mut p=Plan{orders,..Default::default()};
        self.b.run_expansion(&s,&mut p,&mut self.engine).unwrap();
        assert!(!p.orders.iter().any(|q|q.op==1&&q.kind==40),"must not request MCV");
        p
    }
    fn goal(&self)->Pos{self.b.expansion.jobs[0].goal.unwrap()}
    fn moving(&mut self){
        self.s.objects[0].coordinates=Some(xy((8000,10000)));
        self.s.objects.push(car());
        let p=self.tick(1000);
        assert!(self.b.expansion.pack.is_none());
        assert!(p.orders.iter().any(|q|q.actor==0xabcd&&q.kind==0x77));
        assert!(!p.orders.iter().any(|q|q.op==3));
    }
    fn arrive(&mut self)->Order{
        self.moving();
        self.s.objects[1].coordinates=Some(xy(mid(self.goal())));
        self.tick(1100).orders.into_iter().find(|q|q.op==3).unwrap()
    }
}
fn ore(cells:&[Pos])->MapData{
    MapData{width:230,height:100,cells:cells.iter().map(|&(x,y)|Cell{index:x+y*230,tiberium_value:5000,..Default::default()}).collect(),..Default::default()}
}
#[test]
fn test_expansion_sites_all_four_queries(){
    let mut c=Case::new();
    c.s.objects[0].coordinates=Some(xy((10*256,30*256)));
    c.world.update_minerals(ore(&[(30,30)]));
    c.engine.legal=Some(vec![(26,29)]);
    c.tick(1000);
    assert_eq!(c.b.expansion.pack.take().unwrap().goal,(27,30));
    let q=&c.engine.requested[0];
    assert!(q.contains(&(26,29)));assert!(!q.contains(&(29,29)));
    c.engine.legal=Some(vec![]);
    assert!(c.tick(1100).orders.is_empty());assert!(c.b.expansion.pack.is_none());
    c.world.update_minerals(ore(&[(30,30),(55,30)]));
    c.engine.legal=Some(vec![(51,29)]);c.engine.requested.clear();
    c.tick(1200);assert_eq!(c.engine.requested.len(),2);
    assert_eq!(c.b.expansion.pack.take().unwrap().goal,(52,30));
    c.world.update_minerals(ore(&[(30,30)]));c.world.ground.terrain.remove(&(28,31));
    c.engine.requested.clear();c.tick(1300);
    assert!(!c.engine.requested[0].contains(&(26,29)));assert!(c.b.expansion.pack.is_none());
}
#[test]
fn test_two_conversions_follow_snapshots_and_survive_mode_change(){
    let mut c=Case::new();
    let cmd=c.tick(1000).orders[0];
    assert_eq!((cmd.actor,cmd.op),(0x1234,3));
    c.b.expansion.ack(cmd,1);
    c.b.expansion.enabled=false;
    assert!(c.tick(1030).orders.is_empty());assert!(c.b.expansion.pack.is_some());
    c.s.objects.clear();c.tick(1060);assert!(c.b.expansion.pack.is_some());
    c.s.objects.push(car());c.tick(1090);
    assert_eq!(c.b.expansion.primary,Some(identity(&car())));
    assert!(c.b.expansion.pack.is_none());
    let pos=mid(c.goal());
    c.s.objects[0].coordinates=Some(xy(pos));
    let request=c.tick(1150).orders[0];
    assert_eq!((request.op,request.actor),(3,0xabcd));c.b.expansion.ack(request,1);
    c.s.objects.clear();c.tick(1180);
    assert!(c.b.expansion.jobs[0].deploying.is_some());
    c.s.objects.push(obj(0x9876,1,pos));c.tick(1210);
    assert!(!c.b.expansion.relocating());assert_eq!(c.b.expansion.cooldown,1660);
}
#[test]
fn test_pack_busy_unplaced_and_pending_events(){
    let mut c=Case::new();
    let mut pending=Event{house_index:3,event_type:14,data:Some(event::Data::Production(event::Production{rtti_id:7,heap_id:3,..Default::default()})),..Default::default()};
    c.s.out_list.push(pending.clone());assert!(c.tick(1000).orders.is_empty());
    c.s.out_list.clear();c.s.do_list.push(pending.clone());assert!(c.tick(1001).orders.is_empty());
    c.s.do_list.clear();c.s.megamission_list.push(pending.clone());assert!(c.tick(1002).orders.is_empty());
    pending.is_executed=true;
    c.s.megamission_list[0]=pending;
    c.s.objects.push(Object{in_limbo:true,..obj(0x100,3,(0,0))});
    c.s.factories.push(Factory{owner:HOUSE,object:0x100,completed:false,..Default::default()});
    assert!(c.tick(1100).orders.is_empty());
    c.s.factories[0].completed=true;assert!(c.tick(1200).orders.is_empty());
    c.s.factories.clear();
    assert_eq!(c.with_orders(1201,vec![Order{op:1,kind:7,..Default::default()}]).orders.len(),1);
    assert_eq!(c.tick(1202).orders[0].actor,0x1234);
}
#[test]
fn test_pack_retry_timeout_lost_yard_and_distant_vehicle(){
    let mut c=Case::new();c.b.expansion.enabled=false;
    assert!(c.tick(999).orders.is_empty());assert!(!c.b.expansion.relocating());
    c.b.expansion.enabled=true;
    let q=c.tick(1000).orders[0];c.b.expansion.ack(q,0);
    assert!(c.tick(1001).orders.is_empty());assert_eq!(c.tick(1090).orders.len(),1);
    c.tick(3701);assert!(!c.b.expansion.relocating());
    c.tick(4200);c.s.objects.clear();c.tick(4220);assert!(!c.b.expansion.relocating());
    assert!(c.tick(4800).orders.is_empty());c.s.objects.push(yard());
    let q=c.tick(4900).orders[0];c.b.expansion.ack(q,1);
    c.s.objects=vec![obj(0xbbbb,2,(50000,10000))];c.tick(5000);assert!(c.b.expansion.pack.is_some());
    c.tick(7601);assert!(!c.b.expansion.relocating());
}
#[test]
fn test_not_arrived_near_site_stuck_270_replans(){
    let mut c=Case::new();c.moving();let target=c.goal();
    for (f,n) in [(1060,4),(1100,1),(1180,2),(1260,1),(1340,2),(1369,1),(1370,1)]{
        c.s.objects[1].coordinates=Some(xy(mid((target.0-n,target.1))));
        assert!(c.tick(f).orders.iter().all(|q|q.op!=3));
        if f<1370{assert_eq!(c.goal(),target);}
    }
    assert_ne!(c.goal(),target);
    assert_eq!(c.b.expansion.jobs[0].bad[&target],4070);
}
#[test]
fn test_owned_infantry_yields_before_deploy(){
    let mut c=Case::new();c.moving();
    let target=c.goal();
    c.s.objects[1].coordinates=Some(xy(mid(target)));
    c.s.objects.push(obj(0x5555,4,mid((target.0+1,target.1))));
    let p=c.tick(1100);
    assert_eq!(p.orders.len(),1);
    let cmd=p.orders[0];assert_eq!((cmd.actor,cmd.kind),(0x5555,2));
    assert!(!c.world.shapes[&1].zone(target,2).contains(&(cmd.x/256,cmd.y/256)));
    c.s.objects[2].coordinates=Some(xy((cmd.x,cmd.y)));
    assert_eq!(c.tick(1190).orders[0].op,3);
}
#[test]
fn test_deploy_rejection_and_incomplete_conversion_wait_for_alternative(){
    let mut c=Case::new();let q=c.arrive();let goal=c.goal();
    c.b.expansion.ack(q,0);assert!(c.tick(1101).orders.is_empty());
    c.b.expansion.ack(q,1);assert_eq!(c.tick(1190).orders[0].op,3);
    assert_eq!(c.tick(1280).orders[0].op,3);
    c.engine.legal=Some(vec![]);assert!(c.tick(1370).orders.is_empty());
    assert!(c.b.expansion.jobs[0].goal.is_none());
    c.engine.legal=None;c.tick(1549);assert!(c.b.expansion.jobs[0].goal.is_none());
    c.tick(1550);assert_ne!(c.goal(),goal);
}
#[test]
fn test_disappearance_requires_new_yard_at_target(){
    let mut c=Case::new();let q=c.arrive();c.b.expansion.ack(q,1);
    c.s.objects.pop();c.s.objects[0].coordinates=Some(xy(mid(c.goal())));
    c.s.objects.push(obj(0x888,1,(1000,1000)));c.tick(1200);
    assert!(c.b.expansion.jobs[0].deploying.is_some());assert_eq!(c.b.expansion.cooldown,0);
    c.tick(3801);assert!(!c.b.expansion.relocating());
}
#[test]
fn test_concurrent_free_vehicles_reserve_separate_sites_and_keep_identity(){
    let mut c=Case::new();c.world.update_minerals(ore(&[(195,39),(130,51),(163,70)]));
    c.s.objects[0].coordinates=Some(xy((8000,10000)));
    c.s.objects.extend([car(),obj(0xbbbb,2,(11000,10000)),obj(0xcccc,2,(12000,10000))]);
    c.b.expansion.enabled=false;c.tick(1000);
    let goals=|c:&Case|c.b.expansion.jobs.iter().map(|l|(l.id,l.goal.unwrap())).collect::<BTreeMap<_,_>>();
    let before=goals(&c);assert_eq!(before.len(),3);
    assert_eq!(before.values().collect::<HashSet<_>>().len(),3);
    c.s.objects.swap(1,2);c.tick(1002);assert_eq!(before,goals(&c));
}

#[test]
fn test_no_other_waypoint_when_immediate_neighbor_rejected_after_90(){
    let mut c=Case::new();c.moving();let target=c.goal();
    c.s.objects[1].coordinates=Some(xy(mid((target.0-1,target.1))));
    c.tick(1100);c.tick(1189);assert_eq!(c.goal(),target);
    let p=c.tick(1190);
    assert_ne!(c.goal(),target);
    assert!(p.orders.iter().all(|q|q.op!=3));
    assert_eq!(c.b.expansion.jobs[0].bad[&target],3890);
}
#[test]
fn test_recheck_waypoint_detour_identity_and_distance(){
    for fault in 0..3{
        let mut c=Case::new();
        c.s.objects[0].coordinates=Some(xy((8000,10000)));
        c.s.objects.push(car());
        match fault{
            0=>c.engine.divert=Some(raw(&car())),
            1=>c.engine.extra=35.,
            _=>{
                let mut state=c.s.clone();state.current_frame=1010;
                state.objects[1].unique_id+=1;
                c.engine.update=Some(state);
            }
        }
        let p=c.tick(1000);assert!(p.orders.is_empty());assert!(c.engine.probes>0);
        assert_eq!(c.b.expansion.jobs[0].bad.len(),1);
    }
}
#[test]
fn test_prepack_nearby_old_pointer_and_distance_boundaries(){
    let mut c=Case::new();
    c.tick(1000);
    let b=c.b.expansion.pack.as_mut().unwrap();
    let old=car();b.before.insert(old.pointer_self);
    let inside=obj(3,2,(12048,10000));let outside=obj(4,2,(12049,10000));
    assert!(b.accept_car([&old,&inside].into_iter()).is_none());
    b.accepted=true;
    assert!(b.accept_car([&old,&outside].into_iter()).is_none());
    assert_eq!(b.accept_car([&old,&inside,&outside].into_iter()),Some(&inside));
}
#[test]
fn test_multiple_yards_do_not_freeze_the_shared_queue(){
    let mut c=Case::new();
    for i in 0..4{c.s.objects.push(obj(0x2000+i,1,(15000+i as i32*1000,10000)));}
    let p=c.with_orders(1000,vec![Order{op:1,kind:7,..Default::default()}]);
    assert_eq!((p.orders[1].actor,p.orders[1].op),(0x1234,3));
}

#[test]
fn test_crossing_during_probe_is_progress_not_a_bad_foundation(){
    let mut c=Case::new();c.moving();let goal=c.goal();
    c.s.objects[1].coordinates=Some(xy((goal.0*256-8,goal.1*256+128)));
    let mut later=c.s.clone();later.current_frame=1102;
    later.objects[1].coordinates=Some(xy((goal.0*256+4,goal.1*256+128)));
    c.engine.update=Some(later.clone());
    let p=c.tick(1100);assert!(p.orders.is_empty());
    assert_eq!(c.goal(),goal);assert!(c.b.expansion.jobs[0].bad.is_empty());
    c.s=later;
    let p=c.tick(1102);assert_eq!(p.orders[0].op,3);
}
#[test]
fn test_near_cell_in_flight_revalidation_will_not_turn_into_hold(){
    let mut c=Case::new();c.moving();let goal=c.goal();
    let at=(goal.0*256-64,goal.1*256+128);
    c.s.objects[1].coordinates=Some(xy(at));
    let p=c.tick(1100);assert_eq!(p.orders[0].kind,0x77);
    c.s.objects[1].current_mission=2;
    c.s.objects[1].destination=Some(xy(mid(goal)));
    c.s.objects[1].coordinates=Some(xy((at.0+20,at.1)));
    let before=c.engine.probes;
    let p=c.tick(1102);assert!(c.engine.probes>before&&p.orders.is_empty());
    c.s.objects[1].coordinates=Some(xy(mid(goal)));assert_eq!(c.tick(1110).orders[0].op,3);
}

#[test]
fn test_uncommanded_unload_has_its_own_confirmation(){
    let mut c=Case::new();c.moving();
    c.s.objects[1].current_mission=16;
    assert!(c.tick(1100).orders.is_empty());
    let d=c.b.expansion.jobs[0].deploying.as_ref().unwrap();
    assert!(d.observed && !d.accepted && d.attempts==0);
    c.s.objects.pop();c.tick(1101);assert!(c.b.expansion.relocating());
    c.s.objects.push(obj(0xaaaa,1,(9744,9744)));c.tick(1102);
    assert!(!c.b.expansion.relocating());
}

#[test]
fn test_real_mode_workbook_requires_three_factories_a_field_and_depot(){
    let mut c=Case::new();
    c.b.opened=true;
    c.s.objects.push(obj(0x2000,7,(2048,2048)));
    c.s.current_frame=1000;
    c.s.houses[0].available_money=10000;
    for (n,found,expand) in [(2,true,false),(3,false,false),(3,true,true)]{
        c.s.objects.truncate(2);
        for i in 0..n{c.s.objects.push(obj(0x3000+i,3,(i as i32*2048,5120)));}
        c.b.expansion.planned=found.then_some((180,39));
        let intel=Default::default();
        let snap=Snap::new(&intel,&c.world,&c.s,&[],[0;4],0,vec![]);
        let mut v=View::build(&snap,&c.s.houses[0]);
        c.b.apply_mode(&mut v,&mut Plan::default(),&[false;6],1);
        assert_eq!(c.b.expansion.enabled,expand);
    }
}

#[test]
fn original_sea_maps_and_score_updates(){
    use serde_json::Value;
    let inputs:Vec<Value>=serde_json::from_str(include_str!("sea_scenarios.json")).unwrap();
    assert_eq!(inputs.len(),18);
    assert_eq!(check_seas(inputs),21);
}

#[test]
fn map24_sea_policy_updates(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let bytes=std::fs::read(std::path::PathBuf::from(root).join("resume24/sea24a/sea.json")).unwrap();
    let inputs:Vec<serde_json::Value>=serde_json::from_slice(&bytes).unwrap();
    assert_eq!(inputs.len(),26);
    assert_eq!(check_seas(inputs),101);
}

fn check_seas(inputs:Vec<serde_json::Value>)->usize{
    use serde_json::{from_value,json};
    let mut case=Case::new();let mut updates=0;
    for scene in inputs{
        let name=scene["name"].as_str().unwrap();
        let grid=from_value::<Vec<[i32;13]>>(scene["grid"].clone()).unwrap();
        let map=NavalMapQuery{cells:grid.into_iter().map(|[x,y,w,b,l,z,bz,e,t,r,tu,tx,ty]|NavalTerrainCell{
            x,y,water:w!=0,bridge:b!=0,land:l!=0,level:z,bridge_level:bz,land_edges:e as _,transport_edges:t as _,
            resource_spawner:r!=0,tunnel:tu!=0,tunnel_x:tx,tunnel_y:ty,..Default::default()
        }).collect(),..Default::default()};
        let seas=sea::Seas::new(&map);
        for (k,actual) in [("land",&seas.land),("water",&seas.water),("repaired",&seas.repaired)]{
            let expected:HashMap<_,_>=from_value::<Vec<(Pos,usize)>>(scene[k].clone()).unwrap().into_iter().collect();
            assert_eq!(actual.len(),expected.len(),"{name} {k}");
            for(p,num)in expected{assert_eq!(actual.get(&p),Some(&num),"{name} {k} {p:?}")}
        }
        if let Some(labels)=scene.get("sea"){
            let reference=from_value::<Vec<(Pos,usize)>>(labels.clone()).unwrap();
            assert_eq!(seas.sea_at,reference.into_iter().collect(),"{name} airspace");
        }
        case.world.seas=seas;
        for t in scene["cases"].as_array().unwrap(){
            updates+=1;
            let data=from_value::<Vec<[u32;4]>>(t["players"].clone()).unwrap();
            case.s.houses=data.into_iter().map(|[ptr,i,allies,d]|House{self_:ptr,array_index:i as i32,allies_mask:allies,
                type_array_index:6,faction:"Arabs".into(),defeated:d!=0,..Default::default()}).collect();
            case.s.objects.clear();case.world.types.clear();case.world.shapes.clear();case.world.specs.clear();
            for u in t["units"].as_array().unwrap(){
                let n=|i:usize|u[i].as_i64().unwrap() as i32;
                let id=n(0) as u32;
                let reg=u[13].as_str().unwrap();
                let reg=if reg=="MCV"{"SMCV"}else{reg};
                case.world.types.insert(id,Type{pointer_self:id,reg_id:reg.into(),cost:n(5),naval:n(8)!=0,r#type:if n(6)==6{7}else{40},..Default::default()});
                let size=Size{w:n(9),h:n(10),adj:2,base:n(11)!=0};
                case.world.specs.insert(id,size);
                case.world.shapes.insert(id,ground::Foundation{size,naval:n(12)!=0,body:vec![],placement:vec![],refinery:false,exit:(0,0,0)});
                case.s.objects.push(Object{pointer_self:id,pointer_technotypeclass:id,unique_id:id,health:n(4),object_type:n(6),
                    pointer_house:n(1) as u32,coordinates:Some(xy((n(2),n(3)))),on_map:true,in_limbo:n(7)!=0,
                    deployed:t["deployed"].as_array().is_some_and(|ids|ids.contains(&json!(id))),..Default::default()});
            }
            let config=["ConnectionDistance","EnemyPoints","DisconnectedPoints","IslandPoints","BridgePoints","ResourceIslandPoints"];
            case.world.cfg.dev.insert("SeaScoring".into(),config.into_iter().zip(t["config"].as_array().unwrap()).map(|(k,v)|vec![k.into(),v.to_string()]).collect());
            let intel=Default::default();let snap=Snap::new(&intel,&case.world,&case.s,&[],[0;4],0,vec![]);
            let view=View::build(&snap,&case.s.houses[0]);
            let ranking=case.world.seas.rank(&view);
            let actual=ranking.areas.iter().map(|a|json!([a.number,a.score,a.linked,a.enemies,a.resources,a.island,a.bridge,a.yards])).collect::<Vec<_>>();
            assert_eq!(json!(actual),t["expected"],"{name} update {updates}");
            assert_eq!(json!([ranking.own_value,ranking.enemy_value]),t["values"],"{name}");
            assert_eq!(ranking.air_islands,from_value::<HashSet<usize>>(t["air"].clone()).unwrap(),"{name}");
            assert_eq!(json!(ranking.disconnected),t["disconnected"],"{name}");
            if t.get("maximum").is_some(){
                assert_eq!(ranking.best().is_some(),t["has"].as_bool().unwrap());
                assert_eq!(ranking.areas.iter().map(|a|a.score).max_by(f64::total_cmp).unwrap_or(0.),t["maximum"].as_f64().unwrap());
            }
        }
    }
    updates
}

impl Case{
    fn opener()->Self{
        let mut e=Self::new();
        e.b=Brain::new(3,HOUSE);
        e.s.objects=vec![car()];
        e.world.deposits.clear();
        e.world.cfg.mode.insert("Arabs".into(),vec![vec![String::new(),String::new(),String::new(),
            "InitialSettlement\nRichMinDistance=21\nRichMaxDistance=38\nRichMinValue=5000\nRichStandOff=12\nRichValueScope=Connected".into()]]);
        e
    }
    fn opening_tick(&mut self,f:u32)->(bool,Plan){
        self.s.current_frame=f;
        let intel=Default::default();
        let s=Snap::new(&intel,&self.world,&self.s,&[],[0;4],0,vec![]);
        let v=View::build(&s,&self.s.houses[0]);
        let mut p=Plan::default();
        let claimed=self.b.settle(&v,&mut p);
        (claimed,p)
    }
}
#[test]
fn no_car_reused_pointer_delayed_ore_and_missing_specs(){
    let mut c=Case::opener();
    c.s.objects[0].pointer_house=22;
    assert!(!c.opening_tick(5).0);assert!(!c.b.settled);
    c.s.objects[0].pointer_house=HOUSE;
    c.world.ore_ready=false;
    let(wait,p)=c.opening_tick(8);assert!(wait&&p.orders.is_empty()&&p.survey.is_none());
    assert_eq!(c.b.opening.start,(39,39));
    c.world.ore_ready=true;
    let meta=c.world.shapes.remove(&1).unwrap();
    assert!(c.opening_tick(9).1.orders.is_empty());
    c.world.shapes.insert(1,meta);
    c.world.deposits.insert((66,39),5500);
    let old=c.opening_tick(10).1.survey.unwrap();
    c.s.objects[0].unique_id+=1;c.s.objects[0].coordinates=Some(xy(mid((40,40))));
    let fresh=c.opening_tick(11).1.survey.unwrap();
    assert_ne!(old.uid,fresh.uid);
    c.b.survey_answer(&old,Ok(Some((11,11))),11);
    assert!(c.b.opening.target.is_none());assert_eq!(c.b.opening.start,(40,40));
    c.b.survey_answer(&fresh,Err(anyhow::anyhow!("probe failed")),12);
    assert!(c.opening_tick(71).1.survey.is_none());
    assert!(c.opening_tick(72).1.survey.is_some());
    c.s.objects.push(yard());
    assert!(!c.opening_tick(73).0&&c.b.settled);
    c.b.survey_answer(&fresh,Ok(Some((70,70))),74);
    assert!(c.b.opening.target.is_none());
}
#[test]
fn near_veto_threshold_range_total_and_exact_boundaries(){
    let mut c=Case::opener();
    let probe=|c:&mut Case,ores:&[(Pos,i32)]|{
        c.b=Brain::new(3,HOUSE);
        c.world.deposits=ores.iter().copied().collect();
        let(_,plan)=c.opening_tick(50);
        if plan.survey.is_none(){assert_eq!(plan.orders.iter().filter(|q|q.op==3).count(),1)}
        plan.survey.map(|r|r.batch[0].0)
    };
    assert_eq!(probe(&mut c,&[((59,39),301),((70,39),5000)]),None);
    assert_eq!(probe(&mut c,&[((59,39),300),((60,39),5000)]),Some((48,39)));
    assert_eq!(probe(&mut c,&[((77,39),3000),((78,40),2000)]),Some((65,39)));
    assert_eq!(probe(&mut c,&[((78,39),5000)]),None);
    assert_eq!(probe(&mut c,&[((77,39),4999)]),None);
    assert_eq!(probe(&mut c,&[((60,39),2500),((69,39),2500)]),None);
    c.world.cfg.mode.get_mut("Arabs").unwrap()[0][3]="InitialSettlement\nRichValueScope=RangeTotal\nRichStandOff=10".into();
    assert_eq!(probe(&mut c,&[((60,39),2500),((69,39),2500)]),Some((50,39)));
    c.world.cfg.mode.get_mut("Arabs").unwrap()[0][3]="InitialSettlement\nRichMinValue=4500".into();
    assert_eq!(probe(&mut c,&[((77,39),4500)]),Some((65,39)));
    assert_eq!(probe(&mut c,&[((65,39),5000),((13,39),5000)]),Some((25,39)));
}
#[test]
fn exhausted_rich_retries_far_only_site_and_expires_at_600(){
    let mut c=Case::opener();
    c.world.deposits.insert((68,39),6000);
    let wanted=(180,68);
    c.world.ground.terrain=c.world.shapes[&1].cells(c.world.shapes[&1].anchor(wanted)).collect();
    let q=c.opening_tick(70).1.survey.unwrap();
    assert_eq!(q.batch.len(),1);assert_eq!(q.batch[0].0,wanted);
    c.b.survey_answer(&q,Ok(Some(wanted)),70);
    let m=c.opening_tick(71).1.orders[0];assert_eq!((m.op,m.kind),(7,2));
    c.b.sent(m,71);
    assert!(c.opening_tick(251).1.orders.is_empty());
    assert_eq!(c.b.opening.bad.get(&wanted),Some(&851));
    assert!(c.opening_tick(850).1.survey.is_none());
    assert_eq!(c.b.opening.retry,940);
    assert!(c.opening_tick(939).1.survey.is_none());
    assert_eq!(c.opening_tick(940).1.survey.unwrap().batch[0].0,wanted);
    c.b=Brain::new(3,HOUSE);c.b.opening.bad.insert(wanted,851);
    assert_eq!(c.opening_tick(851).1.survey.unwrap().batch[0].0,wanted);
}
#[test]
fn clearance_excludes_allies_player_air_and_outside(){
    let mut c=Case::opener();
    let a=obj(12,4,mid((39,40)));let b=obj(13,4,mid((40,39)));
    let mut friendly=a.clone();friendly.pointer_house=33;friendly.pointer_self=14;
    let mut air=b.clone();air.pointer_self=15;air.movement_domain=3;
    let mut user=b.clone();user.pointer_self=16;user.pointer_house=1;
    c.s.objects.extend([a,b,friendly,air,user,obj(17,4,mid((46,46)))]);
    let p=c.opening_tick(25).1;
    let yielded:Vec<_>=p.orders.iter().filter(|q|q.op==7).collect();
    assert_eq!(yielded.iter().map(|q|q.actor).collect::<Vec<_>>(),[12,13]);
    assert!(yielded.iter().all(|q|q.kind==2&&q.seat==3));
    assert_ne!((yielded[0].x,yielded[0].y),(yielded[1].x,yielded[1].y));
    assert_eq!(c.b.external.len(),2);
    assert!(p.orders.iter().any(|q|q.op==3));
    let order=p.orders.iter().find(|q|q.op==3).unwrap();
    assert!(c.opening_tick(26).1.orders.iter().any(|q|q.op==3));
    c.b.sent(*order,26);
    assert!(c.opening_tick(230).1.orders.iter().all(|q|q.op!=3));
}

impl Case{
    fn respond(&mut self,t:&mut Travel,f:u32,h:&Hazards,goal:Option<Pos>)->(Action,Plan){
        self.s.current_frame=f;
        let intel=Default::default();let s=Snap::new(&intel,&self.world,&self.s,&[],[0;4],0,vec![]);
        let v=View::build(&s,&self.s.houses[0]);let mut p=Plan::default();
        let action=t.respond(&v,&mut p,&self.s.objects[1],h,goal,&mut self.engine).unwrap();
        (action,p)
    }
}
#[test]
fn exit_animation_must_finish_then_recheck_at_180_and_90(){
    let mut c=Case::new();c.s.objects.push(car());
    c.s.objects[1].coordinates=Some(xy(mid((72,39))));
    c.s.objects.push(obj(333,3,mid((70,38))));
    c.world.specs.insert(3,Size{w:5,h:3,adj:2,base:true});
    c.world.cfg.rules.entry("NAWEAP".into()).or_default().insert("Factory".into(),"UnitType".into());
    let mut t=Travel::start(&c.s.objects[1],100);
    let no=Hazards::default();
    let (a,p)=c.respond(&mut t,279,&no,None);
    assert_eq!(a,Action::Handled);assert!(p.orders.is_empty());assert_eq!(c.engine.probes,0);
    let (a,p)=c.respond(&mut t,280,&no,None);
    assert_eq!(a,Action::Handled);assert_eq!(p.orders.len(),1);
    let q=p.orders[0];assert_eq!(q.kind,0x77);
    assert!(q.x/256>=75);assert_eq!(c.engine.probes,1);
    assert!(c.respond(&mut t,369,&no,None).1.orders.is_empty());
    let retry=c.respond(&mut t,370,&no,None).1.orders[0];
    assert_ne!((q.x,q.y),(retry.x,retry.y));
    c.s.objects[1].coordinates=Some(xy(mid((77,39))));
    assert_eq!(c.respond(&mut t,371,&no,None).0,Action::Proceed);
}
#[test]
fn intercept_turns_away_and_bad_radiation_waypoint_stops(){
    let mut c=Case::new();let a=mid((75,40));let dest=mid((82,40));
    let mut m=car();m.coordinates=Some(xy(a));m.destination=Some(xy(dest));c.s.objects.push(m);
    let mut t=Travel::start(&c.s.objects[1],100);
    let danger=Hazards{zones:vec![(dest,5.5)],radiation:vec![]};
    let (action,p)=c.respond(&mut t,101,&danger,Some(dest));
    assert_eq!(action,Action::Handled);
    let q=p.orders[0];assert_eq!(q.kind,0x77);assert!(q.x<a.0);
    assert!(super::super::road::safe(a,(q.x,q.y),&danger.zones));
    let mut t=Travel::start(&c.s.objects[1],100);
    c.engine.divert=Some(mid((70,40)));
    let mut blocked=danger;blocked.radiation.push((mid((71,40)),1.));
    let (action,p)=c.respond(&mut t,102,&blocked,Some(dest));
    assert_eq!(action,Action::Cornered);assert_eq!(p.orders.len(),1);
    let stop=p.orders[0];assert_eq!((stop.kind,stop.z),(0x77,0x484f4c44));
    assert_eq!((stop.x,stop.y),a);
    assert_eq!(c.respond(&mut t,103,&Hazards::default(),Some(dest)).0,Action::Proceed);
}
#[test]
fn trapped_vehicle_lands_in_place_or_waits_90_frames_for_shelter(){
    let mut c=Case::new();c.moving();
    let center=(71,39);let a=mid(center);
    c.s.objects[1].coordinates=Some(xy(a));
    c.s.houses.push(House{self_:100,array_index:1,type_array_index:6,faction:"Arabs".into(),..Default::default()});
    for (j,(x,y)) in [(3,0),(-3,0),(0,3),(0,-3)].into_iter().enumerate(){
        let mut e=obj(200+j as u32,8,mid((center.0+x,center.1+y)));e.pointer_house=100;
        c.s.objects.push(e);
    }
    c.world.weapons.get_mut(&8).unwrap().ag=true;
    c.world.weapons.get_mut(&8).unwrap().range=6;
    c.engine.legal=Some(vec![]);
    c.engine.divert=Some(a);
    let p=c.tick(1200);
    assert!(p.orders.iter().all(|q|q.op!=3));
    let calls=c.engine.requested.len();
    assert_eq!(c.b.expansion.jobs[0].travel.search_at,1290);
    c.engine.legal=Some(vec![(70,38)]);
    assert!(c.tick(1289).orders.iter().all(|q|q.op!=3));
    assert_eq!(calls,c.engine.requested.len());
    let p=c.tick(1290);
    assert!(p.orders.iter().any(|q|q.op==3&&q.actor==0xabcd));
    assert!(c.b.expansion.jobs[0].travel.shelter);
}
#[test]
fn progress_restarts_5400_but_lateral_displacement_does_not(){
    let mut c=Case::new();c.moving();
    let original=c.goal();
    c.s.objects[1].coordinates=Some(xy(mid((60,39))));
    c.tick(6400);
    assert_eq!(c.goal(),original);
    c.s.objects[1].coordinates=Some(xy(mid((61,39))));
    c.tick(6401);
    assert_eq!(c.goal(),original);assert_eq!(c.b.expansion.jobs[0].started,6400);
    // A vehicle advancing more than two cells received a fresh interval.
    // Lateral oscillation resets only the independent displacement watchdog.
    for j in 1..=27{
        let at=if j%2==0{(61,39)}else{(61,40)};
        c.s.objects[1].coordinates=Some(xy(mid(at)));
        c.tick(6400+j*200);
        assert_eq!(c.goal(),original);
        assert_eq!(c.b.expansion.jobs[0].started,6400);
    }
    c.tick(11801);
    assert_ne!(c.b.expansion.jobs[0].goal,Some(original));
    assert_eq!(c.b.expansion.jobs[0].bad[&original],14501);
}
#[test]
fn expansion_yields_only_own_mobile_blockers_and_not_aircraft(){
    let mut c=Case::new();c.moving();let g=c.goal();
    c.s.objects[1].coordinates=Some(xy(mid(g)));
    let mut ally=obj(101,4,mid((g.0+1,g.1)));ally.pointer_house=77;
    let mut airplane=obj(102,4,mid((g.0,g.1+1)));airplane.object_type=2;
    let own=obj(103,4,mid((g.0,g.1-1)));
    c.s.objects.extend([ally,airplane,own]);
    let p=c.tick(1090);
    assert_eq!(p.orders.len(),1);assert_eq!((p.orders[0].actor,p.orders[0].kind),(103,2));
    c.s.objects[4].coordinates=Some(xy((p.orders[0].x,p.orders[0].y)));
    assert!(c.tick(1180).orders.iter().any(|q|q.op==3));
}


#[test]
fn external_order_matches_foundation_claims_through_the_last_frame() {
    let Some(root)=std::env::var_os("NX_EVIDENCE") else{return};
    let bytes=std::fs::read(std::path::PathBuf::from(root).join("s14-ref.json")).unwrap();
    let cases:Vec<(u32,u32,u32,u32,u32,bool,bool)>=serde_json::from_slice(&bytes).unwrap();
    assert_eq!(cases.len(),48);
    let mut c=Case::opener();
    let intel=Default::default();
    for (frame,combat,now,p,u,present,want) in cases {
        c.s.current_frame=now;
        c.s.objects.truncate(1);
        c.b.external.clear();
        c.b.external.insert((12,13),frame.max(combat)+150);
        if present {
            let mut unit=obj(p,4,mid((39,40)));
            unit.unique_id=u;
            c.s.objects.push(unit);
        }
        let snap=Snap::new(&intel,&c.world,&c.s,&[],[0;4],0,vec![]);
        c.b.expire_external(&snap);
        assert_eq!(c.b.external.contains_key(&(p,u)),want);
    }
    c.s.objects.truncate(1);
    c.s.objects.push(obj(12,4,mid((39,40))));
    c.b.last.insert(12,(Order::default(),1));
    let plan=c.opening_tick(25).1;
    assert_eq!(c.b.external.get(&(12,13)),Some(&175));
    assert!(plan.cancel_moves.contains(&12)&&!c.b.last.contains_key(&12));
    c.s.objects[1].pointer_house=500;
    let snap=Snap::new(&intel,&c.world,&c.s,&[],[0;4],0,vec![]);
    c.b.expire_external(&snap);
    assert!(c.b.external.is_empty());
}
#[test]
fn delayed_moves_check_actor_house_target_and_current_deployment() {
    let mut c=Case::opener();
    let intel=Default::default();
    c.s.objects.push(obj(12,4,mid((39,40))));
    c.s.current_frame=73;
    let u=&c.s.objects[1];
    let q=Order::unit(3,u,2).pos(12000,12000);
    let keep=|c:&Case,q,at| {
        let snap=Snap::new(&intel,&c.world,&c.s,&[],[0;4],0,vec![]);
        c.b.keep_deferred(&snap,q,at)
    };
    assert!(keep(&c,q,25));
    assert!(!keep(&c,q,24));
    assert!(!keep(&c,Order{seat:2,..q},25));
    assert!(!keep(&c,Order{heap:999,..q},25));
    assert!(!keep(&c,Order{actor:999,..q},25));
    let target=&c.s.objects[0];
    let aim=Order{target:target.pointer_self,flag:target.unique_id,..q};
    assert!(keep(&c,aim,25));
    assert!(!keep(&c,Order{flag:3,..aim},25));
    c.s.houses[0].is_human_player=true;
    assert!(!keep(&c,q,25));
    c.s.houses[0].is_human_player=false;
    c.s.objects[1].pointer_house=90;
    assert!(!keep(&c,q,25));
    c.s.objects[1].pointer_house=HOUSE;
    c.s.objects[1].health=0;
    assert!(!keep(&c,q,25));
    c.s.objects[1].health=100;
    c.s.objects[1].in_limbo=true;
    assert!(!keep(&c,q,25));
    let goal=(41,41);
    let car=&c.s.objects[0];
    let trip=Order::unit(3,car,2).pos(mid(goal).0,mid(goal).1);
    c.b.opening.identity=(car.pointer_self,car.unique_id);
    c.b.opening.target=Some(goal);
    assert!(keep(&c,trip,25));
    c.b.opening.target=Some((42,41));
    assert!(!keep(&c,trip,25));
    c.b.opening.target=Some(goal);
    c.s.objects[0].deploying=true;
    assert!(!keep(&c,trip,25));
    c.s.objects[0].deploying=false;
    c.s.objects[0].coordinates=Some(xy(mid(goal)));
    assert!(!keep(&c,trip,25));
    c.b.settled=true;
    c.s.objects[0].coordinates=Some(xy(mid((40,40))));
    assert!(!keep(&c,trip,25));
}


#[test]
fn construction_vehicle_threats_and_cannon_rims_match_reference() {
    use prost::Message;
    use serde_json::{Value,from_value};
    let Some((mut w,dir))=directions::tests::replay_setup() else{return};
    w.historical_inputs();
    let root=dir.parent().unwrap();
    w.init_terrain(&MapData::decode(&*std::fs::read(root.join("rooms/heck-terrain/terrain.pb")).unwrap()).unwrap());
    let read=|name:&str|->Vec<Value>{serde_json::from_slice(&std::fs::read(root.join(name)).unwrap()).unwrap()};
    let sample=|r:&Value| {
        let data=r["snapshot"].as_str().unwrap();
        let raw:Vec<_>=(0..data.len()).step_by(2).map(|i|u8::from_str_radix(&data[i..i+2],16).unwrap()).collect();
        GameState::decode(&*raw).unwrap()
    };
    let intel=Default::default();
    let mut wrong=[0usize;3];
    let mut zones=0;
    let data=read("e08-travel.json");
    assert_eq!(data.len(),120);
    for r in &data {
        let s=sample(r);
        let h=s.houses.iter().find(|h|h.array_index==1).unwrap();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,h);
        let unit=v.own.iter().find(|u|w.mcv(w.name(u))).unwrap();
        for (i,(local,shelter)) in [(false,false),(true,false),(true,true)].into_iter().enumerate(){
            let expected:Vec<(Pos,f64)>=from_value(r["modes"][i].clone()).unwrap();
            let actual=Hazards::new(&v,unit,local,shelter).zones;
            zones+=expected.len();
            if actual.len()!=expected.len()||actual.iter().zip(&expected).any(|((a,x),(b,y))|a!=b||(x-y).abs()>1e-8) {
                if wrong[0]<3 { eprintln!("{} {i} expected {:?} got {:?}",r["label"],expected,actual); }
                wrong[0]+=1;
            }
        }
    }
    assert_eq!(zones,4680);
    let data=read("e07-rims.json");
    assert_eq!(data.len(),90);
    let mut total=0;
    for r in &data {
        let s=sample(r);
        let h=s.houses.iter().find(|h|h.array_index==1).unwrap();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,h);
        let unit=v.own.iter().find(|u|w.mcv(w.name(u))).unwrap();
        let mut engine=Sim{legal:Some(from_value(r["legal"].clone()).unwrap()),..Default::default()};
        let excluded:HashMap<Pos,u32>=from_value::<Vec<Pos>>(r["excluded"].clone()).unwrap().into_iter().map(|p|(p,v.f+1)).collect();
        let got=sites::pick(&v,SearchInput{mobile:Some(unit),others:&[],excluded:&excluded,kind:Search::Mineral,yard:w.ids["NACNST"]},&mut engine).unwrap();
        let asked:Vec<Pos>=from_value(r["asked"].clone()).unwrap();
        let want:Option<Pos>=from_value(r["goal"].clone()).unwrap();
        let raw=engine.requested.concat();
        total+=asked.len();
        if raw!=asked {
            if wrong[1]<5 {
                let a:HashSet<_>=asked.iter().collect();let b:HashSet<_>=raw.iter().collect();
                eprintln!("{} queries {} vs {}, missing {:?}, extras {:?}",r["label"],raw.len(),asked.len(),a.difference(&b).take(4).collect::<Vec<_>>(),b.difference(&a).take(4).collect::<Vec<_>>());
            }
            wrong[1]+=1;
        }
        if got!=want {
            if wrong[2]<6{eprintln!("{} want {want:?}, got {got:?}",r["label"]);}
            wrong[2]+=1;
        }
    }
    assert_eq!(total,61395);
    assert_eq!(wrong,[0,0,0]);
}

#[test]
fn packing_acquires_the_new_vehicle_before_its_first_leg(){
    let mut c=Case::new();
    let pack=c.tick(1000).orders[0];
    c.b.expansion.ack(pack,1);
    c.s.objects.clear();
    c.tick(1060);
    c.s.objects.push(car());
    let acquire=c.tick(1090);
    assert_eq!(c.b.expansion.primary,Some(identity(&car())));
    assert!(!acquire.orders.iter().any(|q|q.actor==0xabcd));
    let moving=c.tick(1120);
    assert!(moving.orders.iter().any(|q|q.actor==0xabcd&&q.kind==0x77));
    let mut free=Case::new();
    free.moving();
}

#[test]
fn site26_neutral_foundation_requires_native_decision(){
    let mut c=Case::new();
    c.world.update_minerals(ore(&[(30,30)]));
    let anchor=(26,29);
    for mode in 0..4{
        let mut obstacle=obj(0x8001,3,mid(anchor));
        obstacle.pointer_house=if mode==1{HOUSE}else{77};
        c.s.objects=vec![car(),obstacle];
        c.world.trees.clear();
        if mode==2{c.world.trees.insert(anchor);}
        let intel=Default::default();
        let snap=Snap::new(&intel,&c.world,&c.s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&c.s.houses[0]);
        let mut engine=Sim{legal:Some(vec![]),..Default::default()};
        let reserved=if mode==3{vec![(27,30)]}else{vec![]};
        let got=sites::pick(&v,SearchInput{mobile:Some(&c.s.objects[0]),others:&reserved,excluded:&Default::default(),
            kind:Search::Mineral,yard:1},&mut engine).unwrap();
        assert_eq!(engine.requested.iter().any(|q|q.contains(&anchor)),mode==0);
        assert!(got.is_none(),"no site is legal without a positive engine reply");
    }
}


#[test]
fn expansion_waits_for_unassigned_vehicles() {
    for enabled in [false,true] {
        for mode in ["reactive","active","stale","free","mutant","recycle","assigned"] {
            let mut c=Case::new();
            // Test the release on legal ground. The companion case keeps the overlapping yard.
            c.s.objects[0].coordinates=Some(xy((8000,10000)));
            c.b.expansion.enabled=enabled;
            let x=car();
            let k=identity(&x);
            c.s.objects.push(x);
            match mode {
                "reactive"=>c.b.reaction.crew26_set_owner(k,mode),
                "active"=>{c.b.operations.members.insert(k);},
                "mutant"=>{c.b.operations.mutants.insert(k);},
                "recycle"=>c.b.operations.recycler=Some(k),
                "stale"=>c.b.reaction.crew26_set_owner((k.0,k.1+1),"reactive"),
                "assigned"=>c.b.operations.claim(&c.s.objects[1],1000),
                _=>()
            }
            let p=c.tick(1000);
            let available=matches!(mode,"stale"|"free");
            assert_eq!(c.b.expansion.jobs.len(),usize::from(available),"{mode}");
            assert_eq!(p.orders.iter().any(|q|q.actor==k.0&&q.kind==0x77),available,"{mode}");
            if !available {
                assert!(!p.orders.iter().any(|q|q.actor==k.0));
                c.b.reaction=Default::default();
                c.b.operations=Default::default();
                assert!(c.tick(1001).orders.iter().any(|q|q.actor==k.0&&q.kind==0x77));
            }
        }
    }
}

#[test]
fn expansion_keeps_ownership_on_blocked_start() {
    for enabled in [false,true] {
        for mode in ["reactive","active","stale","free","mutant","recycle","assigned"] {
            let mut c=Case::new();
            c.b.expansion.enabled=enabled;
            let x=car();
            let k=identity(&x);
            c.s.objects.push(x);
            match mode {
                "reactive"=>c.b.reaction.crew26_set_owner(k,mode),
                "active"=>{c.b.operations.members.insert(k);},
                "mutant"=>{c.b.operations.mutants.insert(k);},
                "recycle"=>c.b.operations.recycler=Some(k),
                "stale"=>c.b.reaction.crew26_set_owner((k.0,k.1+1),"reactive"),
                "assigned"=>c.b.operations.claim(&c.s.objects[1],1000),
                _=>()
            }
            let p=c.tick(1000);
            let available=matches!(mode,"stale"|"free");
            assert_eq!(c.b.expansion.jobs.len(),usize::from(available),"{mode}");
            let moving=|p:&Plan|p.orders.iter().any(|q|q.actor==k.0&&q.kind==0x77);
            assert_eq!(raw(&c.s.objects[0]),raw(&c.s.objects[1]));
            assert!(!moving(&p));
            assert_eq!(c.engine.probes,0);
            if !available {
                assert!(c.engine.requested.is_empty());
                assert!(!p.orders.iter().any(|q|q.actor==k.0));
                c.b.reaction=Default::default();
                c.b.operations=Default::default();
                assert!(!moving(&c.tick(1001)));
            }
            assert_eq!(c.b.expansion.jobs.len(),1);
            assert_eq!(c.b.expansion.jobs[0].id,k);
            assert_eq!(c.b.expansion.jobs[0].bad.len(),1);
            assert_eq!(c.engine.probes,0);
            let goal=c.goal();
            c.s.objects[0].coordinates=Some(xy((8000,10000)));
            assert!(moving(&c.tick(1002)),"{mode}");
            assert_eq!(goal,c.goal());
        }
    }
}



#[test]
fn crossing_backup_keeps_higher_priority_checked_leg(){
    for (offset,extra,issue) in [(1,0.,true),(4,0.,true),(7,0.,true),(4,32.,false),(8,0.,false)]{
        let mut c=Case::new();c.moving();
        let goal=c.goal();let start=(goal.0-8,goal.1);
        c.s.objects[1].coordinates=Some(xy(mid(start)));
        let mut later=c.s.clone();later.current_frame=1102;
        later.objects[1].coordinates=Some(xy(mid((start.0+offset,start.1))));
        c.engine.update=Some(later);c.engine.extra=extra;
        let before=c.engine.probes;
        let p=c.tick(1100);
        assert_eq!(c.engine.probes,before+1);
        assert_eq!(c.goal(),goal);
        assert!(c.b.expansion.jobs[0].bad.is_empty());
        let cmds=p.orders.iter().filter(|q|q.actor==0xabcd&&q.kind==0x77).collect::<Vec<_>>();
        assert_eq!(cmds.len(),usize::from(issue),"offset {} length {}",offset,extra);
        if issue{assert_eq!((cmds[0].x,cmds[0].y),mid(goal));}
    }
}


#[test]
fn expansion_site_uses_world_model_enemies_for_clearance_only(){
    let mut c=Case::new();
    c.world.update_minerals(ore(&[(30,30)]));
    let target=mid((27,30));
    let anchor=(26,29);
    for (scenario,skip) in [
        ("falling",true),("gone",false),("defeated",true),("not_on_map",true),
        ("ally_theirs",false),("ally_ours",false),("neutral",false),("special",false),
        ("unknown_type",false),("building",false),("self",false),("unknown_owner",false),
        ("x_limit",false),("y_limit",false),("diagonal",true),("negative",true),
        ("visible",true),("limbo_live",false),("preparation",false)
    ]{
        let mut enemy=House{array_index:4,self_:99,name:"Computer".into(),faction:"Russians".into(),..Default::default()};
        let mut foe=obj(0x1010,9,(target.0+2047,target.1));
        foe.pointer_house=enemy.self_;
        foe.health=0;
        c.s.houses.truncate(1);c.s.houses[0].allies_mask=0;
        match scenario{
            "gone"=>foe.in_limbo=true,
            "defeated"=>enemy.defeated=true,
            "not_on_map"=>foe.on_map=false,
            "ally_theirs"=>enemy.allies_mask=1<<3,
            "ally_ours"=>c.s.houses[0].allies_mask=1<<4,
            "neutral"=>enemy.name="Neutral".into(),
            "special"=>enemy.faction="Special".into(),
            "unknown_type"=>foe.pointer_technotypeclass=1020,
            "building"=>foe.object_type=6,
            "self"=>foe.pointer_house=HOUSE,
            "unknown_owner"=>foe.pointer_house=101,
            "x_limit"=>foe.coordinates=Some(xy((target.0+2048,target.1))),
            "y_limit"=>foe.coordinates=Some(xy((target.0,target.1-2048))),
            "diagonal"=>foe.coordinates=Some(xy((target.0+2047,target.1+2047))),
            "negative"=>foe.coordinates=Some(xy((target.0-2047,target.1-2047))),
            "visible"=>foe.health=500,
            "limbo_live"=>{foe.health=500;foe.in_limbo=true;}
            "preparation"|"falling"=>(),
            _=>unreachable!(),
        }
        c.s.houses.push(enemy);
        let mut mobile=car();mobile.coordinates=Some(xy(mid((13,30))));
        c.s.objects=vec![mobile,foe];
        let intel=Default::default();
        let snap=Snap::new(&intel,&c.world,&c.s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&c.s.houses[0]);
        assert_eq!(v.enemy.len(),usize::from(scenario=="visible"),"{scenario}");
        let mut engine=Sim{legal:Some(vec![anchor,(23,29)]),..Default::default()};
        let car=if scenario=="preparation"{None}else{Some(&c.s.objects[0])};
        let got=sites::pick(&v,SearchInput{mobile:car,others:&[],excluded:&Default::default(),
            kind:Search::Mineral,yard:1},&mut engine).unwrap();
        assert_eq!(engine.requested.iter().any(|q|q.contains(&anchor)),!skip,"{scenario}");
        if !skip{assert_eq!(got,Some((27,30)),"{scenario}");}
        if scenario=="falling"{assert_eq!(got,Some((24,30)));}
    }
}


#[test]
fn occupied_mcv_start_replans_while_blocked_then_uses_the_new_site(){
    for extra in [false,true]{
        let mut c=Case::new();
        c.world.update_minerals(ore(&[(195,39),(130,51),(163,70)]));
        c.s.objects.push(car());
        if extra{
            c.s.objects.extend([obj(0xbbbb,2,(11000,10000)),obj(0xcccc,2,(12000,10000))]);
            c.b.expansion.enabled=false;
        }
        assert_eq!(raw(&c.s.objects[0]),raw(&c.s.objects[1]));
        let p=c.tick(1000);
        let moving=|p:&Plan|p.orders.iter().filter(|q|q.kind==0x77).map(|q|q.actor).collect::<Vec<_>>();
        let moves=moving(&p);
        assert!(!moves.contains(&0xabcd));
        assert_eq!(moves.len(),if extra{2}else{0});
        let mut goal=c.goal();
        let mut requested=c.engine.requested.len();
        assert_eq!(c.b.expansion.jobs[0].bad.len(),1);
        assert!(c.b.expansion.jobs[0].bad.values().all(|&due|due==3700));
        assert!(requested>0);
        if !extra{
            assert_eq!(c.engine.probes,0);
            assert!(!moving(&c.tick(1001)).contains(&0xabcd));
            assert_eq!(c.engine.probes,0);
            // Like ExpansionManager._replan, reject a blocked leg and look
            // up a fresh site immediately. Only the probe must be absent.
            assert_eq!(requested+1,c.engine.requested.len());
            assert_eq!(c.b.expansion.jobs[0].bad.get(&goal),Some(&3701));
            assert_eq!(c.b.expansion.jobs[0].bad.len(),2);
            assert_ne!(goal,c.goal());
            goal=c.goal();
        }
        let probes=c.engine.probes;
        c.s.objects[0].coordinates=Some(xy((8000,10000)));
        requested=c.engine.requested.len();
        let p=c.tick(1003);
        assert_eq!(moving(&p).iter().filter(|&&a|a==0xabcd).count(),1);
        assert!(c.engine.probes>probes);
        assert_eq!(goal,c.goal());
        assert_eq!(c.engine.requested.len(),requested);
    }
}

#[test]
fn recheck_mcv_start_in_snapshot_before_sending_the_command(){
    let mut c=Case::new();
    c.s.objects[0].coordinates=Some(xy((8000,10000)));
    c.s.objects.push(car());
    let mut updated=c.s.clone();updated.current_frame=1002;
    updated.objects[0].coordinates=Some(xy(raw(&car())));
    c.engine.update=Some(updated);
    let p=c.tick(1000);
    assert!(c.engine.probes>0);
    assert!(!p.orders.iter().any(|q|q.actor==0xabcd&&q.kind==0x77));
    let goal=c.goal();
    let p=c.tick(1006);
    assert!(p.orders.iter().any(|q|q.actor==0xabcd&&q.kind==0x77));
    assert_eq!(goal,c.goal());
}
