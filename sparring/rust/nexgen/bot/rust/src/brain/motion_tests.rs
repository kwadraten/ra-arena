use super::*;
use crate::brain::{directions::{tests::replay_setup,fixtures::{state,map}},task_book::{Book,example}};
use serde_json::{Value,json};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
#[derive(Default)]
struct Stub{fail:String,writes:Vec<Value>,probes:Vec<Value>,latest:Option<GameState>}
impl Native for Stub{
    fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
        let ok=self.fail!="probe";let mut row=vec![];
        for p in &mut q.probes{
            let c=p.goal.unwrap();
            row.push(json!([p.unit,p.unique_id,p.owner,c.x,c.y,p.max_cells]));
            p.waypoint=p.goal;p.reachable=ok;p.valid=ok;p.distance_cells=match self.fail.as_str(){"length"=>99.,"nan"=>f64::NAN,"negative"=>-1.,_=>0.};
            if self.fail=="different"{p.waypoint=Some(xy((c.x-256,c.y)))}
            if self.fail=="empty"{p.waypoint=None}
            if self.fail=="unreachable"{p.reachable=false}
        }
        self.probes.push(Value::Array(row));
        q.version=1;q.frame=self.latest.as_ref().map_or(0,|s|s.current_frame);Ok(q)
    }
    fn refreshed(&mut self,_f:u32)->Result<Option<GameState>>{Ok(self.latest.clone())}
    fn write(&mut self,q:Order,_why:&str)->bool{
        self.writes.push(if q.kind==7{json!([q.actor,q.kind,q.x,q.y,q.target,q.flag,q.heap])}
            else{json!([q.actor,q.kind,q.x,q.y,q.target,q.flag])});self.fail!="send"
    }
    fn hold_marker(&self)->bool{true}
}
#[test]
fn special_task_motion(){
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let file=std::fs::File::open(dir.parent().unwrap().join("motion.json.gz")).unwrap();
    let series:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut count=[0;4];let mut issues=BTreeMap::new();
    for (i,seq) in series.iter().enumerate(){
        let mut reaction=Reaction::default();count[0]+=1;
        let mut book=Book::default();
        let mut ops=missions::Operations::default();
        for (j,row) in seq.iter().enumerate(){
            let mut s=state(&mut w,row);count[1]+=1;
            let label=row["label"].as_str().unwrap();
            if j==0{
                let t=example(label,w.name(&s.objects[0]),id(&s.objects[0]),id(&s.objects[1]));
                book.tasks.insert(t.name.clone(),t);book.publish(&mut ops);
            }
            s.objects[0].transporter=dec(&row["transporter"]);
            if !row["dest"].is_null(){s.objects[0].destination=Some(xy(dec(&row["dest"])));}
            let mut intel=crate::special::Intel::default();
            intel.frame=dec(&row["native"]["frame"]);
            for (p,n,enabled,max,loaded,_)in dec::<Vec<(u32,u32,i32,i32,i32,i32)>>(&row["native"]["buildings"]){
                intel.buildings.insert(p,(n,if enabled==0{0}else{max-loaded},true));
            }
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let key=id(&s.objects[0]);
            reaction.active.clear();if row["reactive"]==true{reaction.active.insert(key);}
            let mut io=Stub{fail:dec(&row["fail"]),..Default::default()};
            if row["case"]=="recheck"{
                let mut later=s.clone();later.current_frame+=1;
                later.objects[2].coordinates.as_mut().unwrap().y=20*256+128;io.latest=Some(later);
            }
            reaction.clear_task_exits(&v,&ops,&mut io).unwrap();
            reaction.execute_tasks(&v,&mut book,&mut io,false).unwrap();book.publish(&mut ops);
            let t=&book.tasks[0];
            let mut reference=row.clone();reference["writes"]=super::tests::bound_entries(&row["writes"],&s);
            count[2]+=io.probes.len();count[3]+=io.writes.len();
            for (k,got)in [("writes",json!(io.writes)),("probes",json!(io.probes)),("done",json!(t.stage==task_book::Stage::Done)),
                ("exiting",json!(reaction.task_exits.contains_key(&key))),("held",json!(ops.members.contains(&key))),("returning",json!(t.requests[0].returning))]{
                if got!=reference[k]{
                    let n=issues.entry(format!("{}/{}",row["case"],k)).or_insert(0);
                    if *n<2{eprintln!("{i}/{j} {label} case={} fail={} {k} saw {got} want {}",row["case"],row["fail"],reference[k]);}
                    *n+=1;
                }
            }
        }
    }
    eprintln!("episodes views queries writes {count:?} errors {issues:?}");
    assert!(issues.is_empty());assert_eq!(count,[188,1216,598,718]);
}

#[test]
fn init24_native_long_prefix_with_threat_gone_on_refresh(){
    use prost::Message;
    struct Recorded{case:Value,fresh:GameState,writes:Vec<Value>}
    impl Native for Recorded{
        fn hold_marker(&self)->bool{true}
        fn write(&mut self,q:Order,_:&str)->bool{
            if q.op!=9{self.writes.push(json!([q.actor,q.heap,q.kind,q.x,q.y,0,q.target,q.flag]));}
            true
        }
        fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
            q.version=1;
            q.frame=dec(&self.case["observed"]);
            let answers=self.case["answers"].as_array().unwrap();
            assert_eq!(q.probes.len(),answers.len());
            for (p,row) in q.probes.iter_mut().zip(answers){
                let pt=p.goal.unwrap();
                assert_eq!(json!([p.unit,p.unique_id,[pt.x,pt.y],p.max_cells]),json!([row[0],row[1],row[4],row[6]]));
                p.valid=dec(&row[7]);p.reachable=dec(&row[8]);p.distance_cells=dec(&row[11]);
                if !row[10].is_null(){p.waypoint=Some(xy(dec(&row[10])));}
            }
            Ok(q)
        }
        fn refreshed(&mut self,observed:u32)->Result<Option<GameState>>{
            assert_eq!(observed,self.fresh.current_frame);
            Ok(Some(self.fresh.clone()))
        }
    }
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let dir=root.join("resume24/init24-prefix1");
    let case:Value=serde_json::from_slice(&std::fs::read(dir.join("case.json")).unwrap()).unwrap();
    let room=root.join("rooms").join(case["tag"].as_str().unwrap());
    let initial=GameState::decode(&*std::fs::read(room.join("initial.pb")).unwrap()).unwrap();
    let nav=NavalMapQuery::decode(&*std::fs::read(room.join("map.pb")).unwrap()).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&initial,&nav).unwrap();
    let meta=std::fs::read(room.join("nx_building_specs.txt")).unwrap();
    let pid=std::str::from_utf8(meta.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&room,pid,&initial);
    w.init_terrain(&MapData::decode(&*std::fs::read(room.join("terrain.pb")).unwrap()).unwrap());
    let s=GameState::decode(&*std::fs::read(dir.join("input.pb")).unwrap()).unwrap();
    let fresh=GameState::decode(&*std::fs::read(dir.join("fresh.pb")).unwrap()).unwrap();
    let h=s.houses.iter().find(|h|h.array_index==1).unwrap();
    let intel=crate::special::Intel::default();
    let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    let mut b=Brain::new(1,h.self_);b.reaction.last=Some(s.current_frame);
    let key=(dec(&case["expected"][0]),dec(&case["expected"][1]));
    b.tasks.tasks.insert("PrepareBrutes".into(),example("PrepareBrutes","INIT",key,(0,0)));
    b.tasks.publish(&mut b.operations);
    let mut io=Recorded{case,fresh,writes:Vec::new()};
    b.react(&snap,&mut io,true).unwrap();
    assert_eq!(io.writes,vec![io.case["expected"].clone()]);
    assert_ne!(io.writes[0],io.case["failed"]);
}

#[test]
fn lock24_allied_raid_keeps_the_pair(){
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let base=root.join("resume24/lock24");
    let room=root.join("rooms/valley-cash-advance24a");
    let load=|k:&str|std::fs::read(room.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&room,pid,&init);
    world.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let meta:Value=serde_json::from_slice(&load("lock24-check.json")).unwrap();
    let info=crate::special::Intel::default();
    let locked=meta["blocked_expected"].as_array().unwrap();assert_eq!(locked.len(),19);
    let mut cases=0;
    let mut held_ground=None;
    for row in meta["timeline"].as_array().unwrap(){
        let f=dec::<u32>(&row[0]);
        let mut s=GameState::decode(&*std::fs::read(base.join(format!("{f}.pb"))).unwrap()).unwrap();
        let actor=(dec::<u32>(&row[2]),dec::<u32>(&row[3]));
        let crew=id(s.objects.iter().find(|u|u.transporter==actor.0).unwrap());
        if held_ground.is_none(){held_ground=Some(s.clone());}
        let mut reaction=Reaction::default();
        let mut team=example("AlliedTheft","FV",actor,(0,0));
        team.requests.extend(example("AlliedTheft","ENGINEER",crew,(0,0)).requests);
        for r in &mut team.requests{r.target=None;}
        let is_locked=row[7]==1;
        for restored in [false,true]{
            if restored{
                if !is_locked{break}
                // Counterfactual survival, not a claim that the actual carrier lived.
                let car=s.objects.iter_mut().find(|o|id(o)==actor).unwrap();
                car.airborne=false;car.magnetic_motion=false;car.locomotor_source=0;
                s.current_frame+=1;
            }
            world.refresh_fields(&s);
            let snap=Snap::new(&info,&world,&s,&[],[0;4],0,vec![]);
            let h=s.houses.iter().find(|t|t.array_index==row[1]).unwrap();
            let v=View::build(&snap,h);let car=snap.index[&actor.0];
            let mut io=Stub::default();
            let blocked=is_locked&&!restored;
            assert_eq!(crate::brain::fire::magnetic_lock(&snap,car),blocked);
            assert_eq!(reaction.unavailable_for_crew(car),blocked);
            reaction.raid(&v,&mut team,&mut io).unwrap();
            eprintln!("carrier f{f} restored {restored} probes {} writes {}",io.probes.len(),io.writes.len());
            if blocked{
                cases+=1;
                assert!(io.writes.is_empty()&&io.probes.is_empty());
                assert!(team.stage==task_book::Stage::Active&&team.requests[0].unit==Some(actor)&&team.requests[1].unit==Some(crew));
                assert!(team.requests.iter().all(|r|!r.terminal()&&!r.returning&&r.target.is_none()));
                assert!(!reaction.task_orders.contains_key(&actor));
                let mut guard=TaskCommands{snap:&snap,inner:&mut io};
                for order in locked.iter().filter(|o|o[0]==f){
                    assert!(!guard.write(Order::unit(h.array_index,car,dec(&order[4])),order[5].as_str().unwrap()));
                }
                let another=v.own.iter().copied().find(|o|o.object_type==1&&id(o)!=actor&&!crate::brain::fire::magnetic_lock(&snap,o)).unwrap();
                assert!(guard.write(Order::unit(h.array_index,another,119),"move"));
                assert_eq!(io.writes.len(),1);
                assert!(io.writes[0][0]==another.pointer_self);
            }else if restored{
                // A physical drop may be inside a blocked cell. Require the
                // exact actions of a fresh, unlocked controller at that point.
                let mut clean=example("AlliedTheft","FV",actor,(0,0));
                clean.requests.extend(example("AlliedTheft","ENGINEER",crew,(0,0)).requests);
                for r in &mut clean.requests{r.target=None;}
                let mut control=Stub::default();
                let mut unlocked=Reaction::default();
                unlocked.raid(&v,&mut clean,&mut control).unwrap();
                assert_eq!(io.writes,control.writes);assert_eq!(io.probes,control.probes);
                assert_eq!(reaction.active,unlocked.active);
                eprintln!("f{f} after landing evade {} stamp {:?}",reaction.active.contains(&actor),reaction.task_orders.get(&actor));
                // Preserve assignment and order history. Replay the full
                // known traversable scene after ordinary order stamps expire,
                // including its obstacles and threats, not just the XY.
                let mut landed=held_ground.as_ref().unwrap().clone();
                landed.current_frame=s.current_frame+121;
                world.refresh_fields(&landed);
                let snap=Snap::new(&info,&world,&landed,&[],[0;4],0,vec![]);
                let v=View::build(&snap,landed.houses.iter().find(|o|o.self_==h.self_).unwrap());
                // As in plan -> react, recompute current hazards before
                // allowing the mission to run after an evasive maneuver.
                let mut ops=missions::Operations::default();
                ops.members.extend([actor,crew]);
                reaction.update(&v,&ops);
                let mut prior=Stub::default();
                reaction.clear_task_exits(&v,&ops,&mut prior).unwrap();
                reaction.flush(&v,&mut prior).unwrap();
                assert!(!reaction.unavailable_for_crew(snap.index[&actor.0]));
                let mut next=Stub::default();
                reaction.raid(&v,&mut team,&mut next).unwrap();
                assert!(next.writes.iter().any(|a|a[0]==actor.0),"f{f} {:?}",next.writes);
                assert!(next.probes.iter().any(|batch|batch.as_array().unwrap().iter().any(|a|a[0]==actor.0)));
            }else{assert!(!io.probes.is_empty()||!io.writes.is_empty());}
        }
    }
    assert_eq!(cases,6);
}

#[test]
fn power24_entry_after_the_front_closes(){
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let base=root.join("resume24/power24a");
    let room=root.join("rooms/cross24-valley-force-advance-a");
    let load=|k:&str|std::fs::read(room.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&room,pid,&init);
    world.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let meta:Value=serde_json::from_slice(&std::fs::read(base.join("capture.json")).unwrap()).unwrap();
    let intel=crate::special::Intel::default();
    let mut count=0;
    let mut stepped=0;
    for row in meta["shots"].as_array().unwrap(){
        let f=dec::<u32>(&row["f"]);
        let s=GameState::decode(&*std::fs::read(base.join(format!("{f}.pb"))).unwrap()).unwrap();
        world.refresh_fields(&s);
        let snap=Snap::new(&intel,&world,&s,&[],[0;4],0,vec![]);
        let h=s.houses.iter().find(|t|t.array_index==row["seat"]).unwrap();
        let v=View::build(&snap,h);
        let actor=dec::<Key>(&row["actor"]);let u=snap.index[&actor.0];
        assert_eq!(id(u),actor);
        let circles=task_motion::threats(&v,u);
        let pos=point(u);
        let k=march::domain(&v,u);
        let neighbors=world.nav.idx.get(&pos).map(|&i|march::neighbors(&world,i as usize,k,march::infantry(&v,u,k)).iter()
            .map(|&(j,_)|(world.nav.cells[j],march::allowed(&v,world.nav.cells[j],k))).collect::<Vec<_>>());
        let mut nearby=Vec::new();
        for dy in -3..=5{
            let mut line=String::new();
            for dx in -5..=5{
                let p=(pos.0+dx,pos.1+dy);
                line.push(if v.snap.footprint().contains(&p){'B'}else if !march::allowed(&v,p,k){'#'}else if p==pos{'@'}else{'.'});
            }
            nearby.push(line);
        }
        eprintln!("origin f{f} {pos:?} start {} foot {} {neighbors:?} {nearby:?}",march::start(&v,u),march::infantry(&v,u,k));
        for r in row["reactors"].as_array().unwrap(){
            let b=snap.index[&dec::<u32>(&r[0])];assert_eq!(b.unique_id,r[1]);
            let mut ops=missions::Operations::default();ops.members.insert(actor);
            let mut t=example("Power","INIT",actor,id(b));t.name="DefensePower".into();
            let mut book=Book::default();book.tasks.insert(t.name.clone(),t);
            let mut reaction=Reaction::default();let mut io=Stub::default();
            reaction.update(&v,&ops);
            reaction.clear_task_exits(&v,&ops,&mut io).unwrap();
            reaction.flush(&v,&mut io).unwrap();
            let ends=entries(&v,u,b);
            let probes=candidates(&v,u,vector(raw(b)),2.,&circles,Some(&ends));
            let unguarded=candidates(&v,u,vector(raw(b)),2.,&[],Some(&ends));
            let mut io=Stub::default();
            reaction.execute_tasks(&v,&mut book,&mut io,true).unwrap();
            eprintln!("entry f{f} {} dist {:.3} ends {} probes {} unguarded {} orders {:?}",
                b.unique_id,bounds_distance(raw(u),point(b),v.w.size(b.pointer_technotypeclass)),ends.len(),probes.len(),unguarded.len(),io.writes);
            count+=1;
            if f<19081{continue}
            assert!(probes.is_empty()&&unguarded.is_empty());
            assert_eq!(io.writes.len(),1,"step frame {f} {}",b.unique_id);
            let move_out=&io.writes[0];
            assert_eq!((move_out[0].as_u64(),move_out[1].as_u64()),(Some(actor.0 as u64),Some(121)));
            let at=(dec::<i32>(&move_out[2]),dec::<i32>(&move_out[3]));
            assert!(march::task_edge(&v,u,at));
            let base=march::task_foundation(&v,u).unwrap();
            let origin=snap.index[&base.0];assert_ne!(origin.pointer_house,u.pointer_house);
            assert!(safe(raw(u),at,&circles));
            let request=&book.tasks["DefensePower"].requests[0];
            assert!(!request.terminal()&&request.unit==Some(actor)&&request.target==Some(id(b)));
            stepped+=1;
            if f!=71989{continue}
            let mut pending=Stub::default();
            let mut emergency=Reaction::default();emergency.active.insert(actor);
            emergency.execute_tasks(&v,&mut book,&mut pending,true).unwrap();
            assert!(pending.writes.is_empty()&&pending.probes.is_empty());
            let mut failed=Stub{fail:"send".into(),..Default::default()};
            let mut retry=Reaction::default();
            retry.execute_tasks(&v,&mut book,&mut failed,true).unwrap();
            assert!(!failed.writes.is_empty()&&!retry.task_orders.contains_key(&actor));
            let mut resend=Stub::default();retry.execute_tasks(&v,&mut book,&mut resend,true).unwrap();
            assert_eq!(resend.writes,io.writes);
            for variant in ["probe","length","nan","negative","different","empty","unreachable","dead","other",
                            "enemy","changed","embarked","transfer","moved","moving","session","no_ally","locked","entry","hazard"]{
                let mut next=s.clone();next.current_frame+=1;
                let man=next.objects.iter_mut().find(|a|id(a)==actor).unwrap();
                match variant{
                    "dead"=>man.health=0, "other"=>man.unique_id+=1,
                    "embarked"=>man.transporter=b.pointer_self,
                    "moved"=>man.coordinates=Some(xy(at)),
                    "moving"=>{man.current_mission=2;man.destination=Some(xy(at));},
                    "entry"=>man.current_mission=8,
                    "locked"=>man.immobilized=true,
                    "session"=>next.economy_session_id+=1,
                    "no_ally"=>next.houses.iter_mut().find(|t|t.self_==origin.pointer_house).unwrap().allies_mask=0,
                    "hazard"=>{
                        // Enemies appear at every possible landing point while the native check is in flight.
                        for (i,probe) in io.probes[0].as_array().unwrap().iter().enumerate(){
                            let mut enemy=u.clone();
                            enemy.pointer_self=9000000+i as u32;enemy.unique_id=9200000+i as u32;
                            enemy.pointer_house=v.enemy[0].pointer_house;
                            enemy.pointer_technotypeclass=world.ids["DESO"];
                            enemy.coordinates=Some(xy((dec(&probe[3]),dec(&probe[4]))));
                            next.objects.push(enemy);
                        }
                    },
                    "enemy"=>next.objects.iter_mut().find(|t|id(t)==base).unwrap().pointer_house=v.enemy[0].pointer_house,
                    "changed"=>next.objects.iter_mut().find(|t|id(t)==base).unwrap().unique_id+=1,
                    "transfer"=>next.objects.iter_mut().find(|t|id(t)==id(b)).unwrap().pointer_house=v.enemy[0].pointer_house,
                    _=>{}
                }
                let mut reject=Stub{fail:variant.into(),latest:Some(next),..Default::default()};
                Reaction::default().execute_tasks(&v,&mut book,&mut reject,true).unwrap();
                assert!(reject.writes.is_empty()&&!reject.probes.is_empty(),"case {variant}");
            }
            let mut actual=s.clone();actual.current_frame+=32;
            let man=actual.objects.iter_mut().find(|o|id(o)==actor).unwrap();
            man.coordinates=Some(xy(at));man.current_mission=5;man.destination=None;
            let now=Snap::new(&intel,&world,&actual,&[],[0;4],0,vec![]);
            let scene=View::build(&now,h);
            let mut after=Stub::default();
            reaction.execute_tasks(&scene,&mut book,&mut after,true).unwrap();
            eprintln!("reactor {} step {:?} after {:?}",b.unique_id,at,after.writes);
            assert!(!after.writes.is_empty());
            if b.unique_id==row["reactors"][0][1]{
                assert!(after.writes[0][1]==7&&after.writes[0][4]==b.pointer_self&&after.writes[0][5]==b.unique_id);
            }
        }
    }
    assert_eq!((count,stepped),(24,18));
}

#[test]
fn power24_enter_detour_keeps_its_target_and_retries_on_a_stall(){
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let d=root.join("rooms/rank24b-reactorlane-r1");
    let base=root.join("resume24/power24lane1");
    let files=|k:&str|std::fs::read(d.join(k)).unwrap();
    let init=GameState::decode(&*files("initial.pb")).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*files("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(files("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&d,pid,&init);
    w.init_terrain(&MapData::decode(&*files("terrain.pb")).unwrap());
    let pair:Value=serde_json::from_slice(&std::fs::read(base.join("pair.json")).unwrap()).unwrap();
    let intel=crate::special::Intel::default();
    let frame=|n:&Value|GameState::decode(&*std::fs::read(base.join(format!("{n}.pb"))).unwrap()).unwrap();
    let s=frame(&pair[0][0]);let mut t=frame(&pair[1][0]);
    let actor=id(s.objects.iter().find(|o|pair[0][1]==o.unique_id).unwrap());
    let target=id(s.objects.iter().find(|o|pair[0][3]==o.unique_id).unwrap());
    let other=id(s.objects.iter().find(|o|id(o)!=target&&w.name(o)=="YAPOWR"&&live(o)).unwrap());
    let play=|g:&GameState,reaction:&mut Reaction,target:Key,failure:&str|{
        let snap=Snap::new(&intel,&w,g,&[],[0;4],0,vec![]);
        let v=View::build(&snap,g.houses.iter().find(|h|h.self_==snap.index[&actor.0].pointer_house).unwrap());
        let mut task=example("Power","INIT",actor,target);task.name="DefensePower".into();
        let mut book=Book::default();book.tasks.insert(task.name.clone(),task);
        let mut io=Stub{fail:failure.into(),..Default::default()};
        reaction.execute_tasks(&v,&mut book,&mut io,true).unwrap();
        io
    };
    let prior=|failure:&str|{
        let mut r=Reaction::default();
        let issued=play(&s,&mut r,target,failure);
        assert_eq!(&issued.writes[0][1],&json!(7));
        assert_eq!(issued.writes[0][4],target.0);
        r
    };
    let mut r=prior("");
    let moving=play(&t,&mut r,target,"");
    assert!(moving.writes.is_empty()&&moving.probes.is_empty());
    let mut wrong=prior("");
    play(&t,&mut wrong,other,"");
    assert!(wrong.power_entries.is_empty());
    let mut blocked=prior("");
    blocked.active.insert(actor);
    let avoid=play(&t,&mut blocked,target,"");
    assert!(avoid.writes.is_empty()&&avoid.probes.is_empty()&&blocked.power_entries.is_empty());
    let mut failed=prior("send");
    assert!(failed.power_entries.is_empty()&&!play(&t,&mut failed,target,"").probes.is_empty());
    for (m,link)in [(0,0),(2,0),(7,other.0)]{
        let mut g=t.clone();let man=g.objects.iter_mut().find(|o|id(o)==actor).unwrap();
        man.current_mission=m;man.first_radio_link=link;
        let mut old=prior("");
        assert!(!play(&g,&mut old,target,"").probes.is_empty());
        assert!(old.power_entries.is_empty());
    }
    t.current_frame+=119;
    assert!(play(&t,&mut r,target,"").probes.is_empty());
    t.current_frame+=1;
    let retry=play(&t,&mut r,target,"");
    assert!(!retry.probes.is_empty()&&!retry.writes.is_empty());
    assert_eq!(retry.writes[0][1],121);
    let mut released=prior("");
    let mut lost=t.clone();
    lost.objects.iter_mut().find(|o|id(o)==target).unwrap().pointer_house=0;
    let stop=play(&lost,&mut released,target,"");
    assert!(released.power_entries.is_empty()&&stop.writes.is_empty()&&stop.probes.is_empty());
}

// Actual consecutive decisions with their engine rechecks. An alternative
// waypoint can only be tested with a simulated answer on this old tape.
#[test]
fn loaded_raid_stalled_leg() {
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let base=root.join("resume25/raid-jam1");
    let meta:Value=serde_json::from_slice(&std::fs::read(base.join("cases.json")).unwrap()).unwrap();
    let room=root.join("rooms").join(meta["room"].as_str().unwrap());
    let load=|k:&str|std::fs::read(room.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&room,pid,&init);
    world.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let info=crate::special::Intel::default();
    let car:Key=dec(&meta["car"]);let rider:Key=dec(&meta["crew"]);let site:Key=dec(&meta["target"]);
    for sequence in meta["cases"].as_array().unwrap() {
        let steps=sequence.as_array().unwrap();
        let mut task=example("Theft","HTK",car,site);
        task.requests[0].target=None;
        task.requests.extend(example("Theft","SENGINEER",rider,site).requests);
        task.raid.approaches.insert(car,dec(&steps[0]["previous"]));
        let mut r=Reaction::default();
        let mut alternative=None;
        for step in steps {
            let f:u32=dec(&step["f"]);
            let load=|suffix:&str|std::fs::read(base.join(format!("{f}{suffix}.pb"))).unwrap();
            let s=GameState::decode(&*load("")).unwrap();
            let latest=GameState::decode(&*load("-now")).unwrap();
            let goal:Pos=dec(&step["goal"]);
            world.radiation(f,ManeuverQuery::decode(&*load("-trees")).unwrap(),true);
            world.radiation(f,ManeuverQuery::decode(&*load("-rad")).unwrap(),false);
            world.refresh_fields(&s);
            let snap=Snap::new(&info,&world,&s,&[],[0;4],0,vec![]);
            let h=s.houses.iter().find(|t|t.self_==snap.index[&car.0].pointer_house).unwrap();
            let v=View::build(&snap,h);
            assert_eq!(snap.index[&rider.0].transporter,car.0);
            let previous=task.raid.legs.get(&car).copied();
            let stamp=r.task_orders.get(&car).cloned();
            let prior_target=task.raid.approaches[&car];
            let mut io=Stub{latest:Some(latest.clone()),..Default::default()};
            r.theft(&v,&mut task,&mut io).unwrap();
            assert_eq!(io.writes.len(),1,"f{f} {:?}",io.probes);
            let order=&io.writes[0];assert_eq!(order[0],car.0);assert_eq!(order[1],119);
            assert_eq!(task.requests[1].target,Some(site));
            assert_eq!(task.requests[1].unit,Some(rider));assert!(!task.requests[1].returning);
            let sent:Pos=(dec(&order[2]),dec(&order[3]));
            eprintln!("f{f} expected {goal:?} actual {sent:?} blocked {:?}",step["occupants"]);
            if sent!=goal {
                assert!(f-dec::<u32>(&steps[0]["f"])>=90);
                assert!(!step["occupants"].as_array().unwrap().is_empty());
                assert_ne!(road::cell(sent),road::cell(goal));
                assert_eq!(r.task_orders[&car].1,"theft approach");
                let mut occupied=HashSet::new();occupied.insert(road::cell(goal));
                assert!(march::direct_to(&v,snap.index[&car.0],withdraw::vector(sent),Some(&occupied)));
                let leg=previous.unwrap();
                assert_eq!(leg.waypoint,goal);
                assert_eq!(task.raid.legs[&car].waypoint,sent);
                assert_eq!(task.raid.legs[&car].avoided,Some(road::cell(goal)));
                let blocker:u32=dec(&step["occupants"][0]);
                let check=|now:&GameState,after:GameState,stamped:bool,valid:bool|{
                    let ss=Snap::new(&info,&world,now,&[],[0;4],0,vec![]);
                    let view=View::build(&ss,h);
                    let mut t=example("Theft","HTK",car,site);
                    t.requests[0].target=None;
                    t.requests.extend(example("Theft","SENGINEER",rider,site).requests);
                    t.raid.approaches.insert(car,prior_target);
                    t.raid.legs.insert(car,leg);
                    let mut state=Reaction::default();
                    if stamped{state.task_orders.insert(car,stamp.clone().unwrap());}
                    let mut out=Stub{latest:Some(after),..Default::default()};
                    state.theft(&view,&mut t,&mut out).unwrap();
                    assert!(!out.probes.is_empty());
                    assert_eq!(t.requests[1].target,Some(site));assert!(!t.requests[1].returning);
                    if valid{
                        assert_eq!(out.writes.len(),1);
                        assert_eq!(out.writes[0][0],car.0);
                        assert_eq!(out.writes[0][2],goal.0);assert_eq!(out.writes[0][3],goal.1);
                    }else{
                        assert!(out.writes.is_empty(),"{f} {:?}",out.writes);
                        assert_eq!(t.raid.legs[&car].sent,leg.sent);
                        assert_eq!(state.task_orders.get(&car),stamp.as_ref());
                    }
                };
                check(&s,latest.clone(),false,true);
                for bridge in [false,true]{
                    let mut open=s.clone();
                    let o=open.objects.iter_mut().find(|o|o.unique_id==blocker).unwrap();
                    if bridge{o.on_bridge=!o.on_bridge;}else{o.on_map=false;}
                    check(&open,latest.clone(),true,true);
                }
                for change in 0..8 {
                    let mut next=latest.clone();
                    let u=next.objects.iter_mut().find(|o|id(o)==car).unwrap();
                    match change {
                        0=>u.pointer_house=0,
                        1=>u.magnetic_motion=true,
                        2=>u.target_object=site.0,
                        3=>u.current_mission=16,
                        4=>u.unique_id+=1,
                        5=>next.objects.iter_mut().find(|o|id(o)==rider).unwrap().transporter=0,
                        6=>next.objects.iter_mut().find(|o|id(o)==site).unwrap().health=0,
                        _=>next.economy_session_id+=1,
                    }
                    check(&s,next,true,false);
                }
                alternative=Some(f);
                break;
            }
            assert_eq!(task.raid.approaches.get(&car),Some(&dec::<Key>(&step["approach"])));
        }
        assert!(alternative.is_some(),"loaded carrier never left the blocked leg");
    }
}

#[test]
fn gas25_source_gate_does_not_change_targetability_or_boarding_identity(){
    use prost::Message;
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let mut s=state(&mut w,&json!({"frame":61,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
        [101,201,1,"FV",1,2688,2688,200,600,15,0,false,false],
        [102,202,1,"ENGINEER",1,2688,2688,75,500,7,0,false,false],
        [103,203,1,"MTNK",1,3968,2688,200,700,5,0,false,false],
        [104,204,2,"HTNK",1,5248,2688,400,900,5,0,false,false]
    ]}));
    s.objects[1].transporter=101;s.objects[1].in_limbo=true;s.objects[1].on_map=false;
    let info=crate::special::Intel::default();
    let mut reaction=Reaction::default();
    let mut team=example("AlliedTheft","FV",(101,201),(0,0));
    team.requests.extend(example("AlliedTheft","ENGINEER",(102,202),(0,0)).requests);
    for r in &mut team.requests{r.target=None;}
    for (gas,lift) in [(true,false),(true,true),(false,true),(false,false)]{
        s.current_frame+=1;
        s.objects[0].berserk=gas;s.objects[0].magnetic_motion=lift;
        let snapshot=GameState::decode(&*s.encode_to_vec()).unwrap();
        let snap=Snap::new(&info,&w,&snapshot,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&snapshot.houses[0]);
        let car=snap.index[&101];let other=snap.index[&103];
        assert_eq!(car.berserk,gas);
        assert_eq!(crate::brain::fire::lifted(car),lift);
        assert_eq!(crate::brain::fire::order_locked(&snap,car),gas||lift);
        assert_eq!(reaction.unavailable_for_crew(car),gas||lift);
        assert!(View::build(&snap,&snapshot.houses[1]).enemy.iter().any(|u|u.unique_id==201));
        let mut io=Stub::default();
        if gas||lift{
            reaction.raid(&v,&mut team,&mut io).unwrap();
            assert!(io.writes.is_empty()&&io.probes.is_empty());
            assert_eq!(team.requests[0].unit,Some((101,201)));
            assert_eq!(team.requests[1].unit,Some((102,202)));
            assert!(team.requests.iter().all(|r|!r.returning&&!r.terminal()));
        }
        let mut guard=TaskCommands{snap:&snap,inner:&mut io};
        for k in [1,2,7,16,119,121,126]{
            let order=Order::unit(1,car,k);
            assert_eq!(snap.berserk_actor(order),gas);
            assert_eq!(guard.write(order,"test"),!gas&&!lift);
        }
        let order=Order{op:3,seat:1,actor:101,heap:201,..Default::default()};
        assert_eq!(snap.berserk_actor(order),gas);
        assert_eq!(guard.write(order,"deploy"),!gas&&!lift);
        assert!(!snap.berserk_actor(Order{heap:301,..order}));
        assert!(!snap.berserk_actor(Order{op:1,..order}));
        assert!(guard.write(Order::unit(1,other,119),"other"));
    }
}
