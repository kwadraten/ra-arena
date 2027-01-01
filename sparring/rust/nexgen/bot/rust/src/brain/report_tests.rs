use super::*;
use crate::brain::{directions::tests::replay_setup,units::Groups};
use std::fs;
fn number(v:&Value)->u32{v.as_u64().unwrap()as u32}
fn integrate(w:&World,r:&Value)->(GameState,Groups){
    let mut s=GameState{current_frame:number(&r["frame"]),..Default::default()};
    for a in r["houses"].as_array().unwrap(){
        // Shift both seats and alliance bits together past the reserved human seat.
        s.houses.push(House{self_:number(&a[0]),array_index:number(&a[1])as i32+1,
            allies_mask:number(&a[2])<<1,defeated:a[3]==true,faction:a[4].as_str().unwrap().to_string(),
            type_array_index:6,..Default::default()});
    }
    let mut g=Groups{frame:Some(number(&r["groups"])),terrain:number(&r["terrain"]),..Default::default()};
    for group in r["units"].as_array().unwrap(){
        let mut t=Troop{id:number(&group["id"]),owner:number(&group["owner"]),domain:number(&group["domain"])as i32,members:vec![]};
        for u in group["units"].as_array().unwrap(){
            let ptr=number(&u[0]);let ty=w.ids[u[1].as_str().unwrap()];
            assert_eq!((w.types[&ty].strength,w.types[&ty].cost),(number(&u[5])as i32,number(&u[6])as i32));
            s.objects.push(Object{pointer_house:t.owner,pointer_self:ptr,unique_id:ptr,pointer_technotypeclass:ty,
                current_mission:number(&u[7])as i32,object_type:number(&u[8])as i32,movement_domain:t.domain,
                health:number(&u[4])as i32,on_map:true,combat_telemetry_version:1,firepower_multiplier:1.,armor_multiplier:1.,
                coordinates:Some(crate::brain::ground::xy((number(&u[2])as i32+512,number(&u[3])as i32+512))),..Default::default()});
            g.index.insert(ptr,g.list.len());t.members.push(ptr);
        }
        g.list.push(t);
    }
    (s,g)
}
fn fixture<'a>(intel:&'a crate::special::Intel,w:&'a World,s:&'a GameState,g:&Groups)->Snap<'a>{
    let mut a=Snap::new(intel,w,s,&[],[!0;4],0,vec![]);a.troops=g.clone();a
}
#[test]
fn assessment_turnover(){
    use std::time::{SystemTime,UNIX_EPOCH};
    let Some((mut w,dir))=replay_setup()else{return};
    let root=dir.parent().unwrap();
    let scripts:Value=serde_json::from_slice(&fs::read(root.join("resume24/int24a/data.json")).unwrap()).unwrap();
    let tmp=root.join("reload-receipts").join(format!("reports-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    let game=tmp.join("YURI");fs::create_dir_all(&game).unwrap();fs::create_dir(tmp.join("data")).unwrap();
    fs::copy(root.join("reference/data/rulesmd.ini"),tmp.join("data/rulesmd.ini")).unwrap();
    let save=|layer:&Value|{
        for (i,n) in ["spawnmap.ini","CombatEstimate.ini"].into_iter().enumerate(){
            let path=game.join(n);
            if let Some(text)=layer["files"][i].as_str(){fs::write(path,text).unwrap()}
            else if path.exists(){fs::remove_file(path).unwrap()}
        }
    };
    let (listener,baseline)=crate::brain::reload::Listener::open(&game,&mut w.cfg).unwrap();
    w.listener=listener;w.catalog=baseline.clone();
    let mut layers=vec![];
    let sample=|w:&World|{
        let profile=|reg:&str,kind|w.profile(&Object{pointer_technotypeclass:w.ids[reg],object_type:kind,health:100,on_map:true,..Default::default()}).unwrap();
        json!({"damage":profile("HTNK",1).weapons[0].damage,"high":w.catalog.settings.high,"dog":profile("DOG",15).receive})
    };
    for x in scripts["layers"].as_array().unwrap(){
        save(x);w.refresh_combat(&game);assert_eq!(w.listener.issue,None);
        let got=sample(&w);for key in ["high","damage","dog"]{assert_eq!(got[key],x[key]);}
        layers.push(got);
    }
    assert_eq!(baseline.get("120mm","Damage"),"90");
    assert_eq!(baseline.settings.high,0.1);
    let real=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut map=NavalMapQuery{width:108,height:6,..Default::default()};
    for x in 0..107{for y in 0..5{
        map.cells.push(NavalTerrainCell{x,y,land:true,land_edges:255,transport_edges:255,..Default::default()});
    }}
    let map=Arc::new(map);
    w.nav=crate::brain::Nav::new(&real,&map).unwrap();
    let initial=GameState::decode(&*fs::read(dir.join("types.pb")).unwrap()).unwrap();
    let mut log=fs::File::create(tmp.join("reports.log")).unwrap();
    let mut calc=Estimator::default();let mut prior=None;let mut last=None;
    let mut live=None;let mut rows=vec![];let mut previous=None;
    let intel=crate::special::Intel::default();
    let mut stale=vec![];
    for (i,r) in scripts["rows"].as_array().unwrap().iter().enumerate(){
        save(r);w.refresh_combat(&game);
        let fresh=prior!=Some(&r["case"]);
        let owner=number(&r["owner"]);
        if fresh{
            calc=Estimator::default();
            live=Some(Live::new(&real,initial.clone(),map.clone(),&[Brain::new(1,owner)],&w.cfg,None).unwrap());
        }
        let (s,g)=integrate(&w,r);
        let snap=fixture(&intel,&w,&s,&g);
        let q=live.as_mut().unwrap();
        let offset=log.metadata().unwrap().len()as usize;
        q.publish(Some(&snap),&mut log).unwrap();
        if !fresh&&w.listener.issue.is_some(){
            let text=fs::read(tmp.join("reports.log")).unwrap();
            if std::str::from_utf8(&text[offset..]).unwrap().contains("部队战力 h"){stale.push(i);}
        }
        q.publish(None,&mut log).unwrap();
        let slot=&q.workers[0].2;
        let (key,report)=slot.latest.as_ref().unwrap();
        assert!(std::ptr::eq(slot.current(s.current_frame,key).unwrap(),report));
        assert!(slot.current(s.current_frame+1,key).is_none());
        for other in [Version{topology:key.topology+1,..key.clone()},Version{revision:key.revision+1,..key.clone()},
            Version{issue:Some("invalid".into()),..key.clone()}]{
            assert!(slot.current(s.current_frame,&other).is_none());
        }
        let actual=report.value();
        if w.listener.issue.is_none(){
            let direct=calc.assess(&snap,owner);
            assert_eq!(direct.value(),actual,"sync versus background {i}");
        }
        if let Some((ref old,i0))=previous{assert_eq!(old,&scripts["rows"][i0]["value"]);}
        let expected=&r["value"];
        assert_eq!(actual,*expected,"trial {i}");
        rows.push(actual.clone());
        previous=Some((actual,i));
        if r["mode"]=="locked"{last=Some((s,g));}
        prior=Some(&r["case"]);
    }
    let (s,g)=last.unwrap();
    let mut q=Live::new(&real,initial.clone(),map.clone(),&[Brain::new(1,1)],&w.cfg,None).unwrap();
    Arc::get_mut(&mut q.generation).unwrap().revision=w.listener.model_rev;
    let generation=q.generation.clone();
    let (entered,wait)=mpsc::sync_channel(1);let (release,stop)=mpsc::sync_channel(1);
    let cfg=w.cfg.clone();let catalog=w.catalog.clone();
    std::thread::scope(|scope|{
        let locked=generation.clone();
        scope.spawn(move||{locked.model.get_or_init(||{
            entered.send(()).unwrap();stop.recv().unwrap();
            World::with_policy(&real,&initial,&locked.map,cfg,Default::default(),catalog).map_err(|e|e.to_string())
        });});
        wait.recv().unwrap();
        let snap=fixture(&intel,&w,&s,&g);
        q.publish(Some(&snap),&mut log).unwrap();
        assert!(q.workers[0].2.latest.is_none());
        q.update_map(map.clone());
        let mut newer=s.clone();newer.current_frame+=30;
        let next=fixture(&intel,&w,&newer,&g);
        q.publish(Some(&next),&mut log).unwrap();
        assert!(q.workers[0].2.latest.is_none());
        assert_ne!(q.generation.topology,generation.topology);
        release.send(()).unwrap();
        q.publish(None,&mut log).unwrap();
        let before=q.workers[0].2.latest.as_ref().unwrap().1.value();
        assert_eq!(before["frame"],s.current_frame);assert_eq!(before["ready"],true);
        assert_ne!(before["frame"],newer.current_frame);
        q.publish(Some(&next),&mut log).unwrap();
        q.publish(None,&mut log).unwrap();
        let after=q.workers[0].2.latest.as_ref().unwrap().1.value();
        assert_eq!(after["frame"],newer.current_frame);assert_eq!(after["ready"],false);
        assert_eq!(before["ready"],true);
    });
    if let Some(path)=std::env::var_os("NX_COMBAT_RESULTS"){fs::write(path,json!({"rows":rows,"layers":layers}).to_string()).unwrap();}
    eprintln!("assessment samples {}, overrides {}, stale after failure {stale:?}, evidence {tmp:?}",rows.len(),layers.len());
    assert!(stale.is_empty());assert_eq!(rows.len(),14);
}

#[test]
fn published_terrain_crossings(){
    use crate::brain::Nav;
    let Some((mut w,dir))=replay_setup()else{return};
    let root=dir.parent().unwrap();
    let input:Value=serde_json::from_slice(&fs::read(root.join("resume24/terrain24a/data.json")).unwrap()).unwrap();
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut current=None;
    let mut issues=Vec::new();let mut counts=[0u32;8];let mut answer=vec![];
    let mut old=None;
    for (k,row) in input["rows"].as_array().unwrap().iter().enumerate(){
        let i=number(&row[0])as usize;
        if current!=Some(i){
            let m=&input["maps"][i];
            let map=if let Some(room)=m["room"].as_str(){
                NavalMapQuery::decode(&*fs::read(root.join("rooms").join(room).join("map.pb")).unwrap()).unwrap()
            }else{
                let mut v=NavalMapQuery{width:266,height:69,..Default::default()};
                for a in m["cells"].as_array().unwrap(){
                    v.cells.push(NavalTerrainCell{x:number(&a[0])as i32,y:number(&a[1])as i32,level:a[2].as_i64().unwrap()as i32,
                        bridge:a[3]==true,bridge_level:number(&a[4])as i32,land:true,land_edges:number(&a[5]),
                        transport_edges:number(&a[6]),..Default::default()});
                }
                v
            };
            let retired=std::mem::replace(&mut w.nav,Nav::new(&game,&map).unwrap());
            if let Some((a,b,aa,bb,fx))=old{
                let owning=Arc::new(retired);
                let worker=owning.clone();let weak=Arc::downgrade(&owning);
                drop(owning);
                assert!(weak.upgrade().is_some());
                assert_eq!(worker.effect(a,b,aa,bb),fx);
                drop(worker);assert!(weak.upgrade().is_none());
            }
            current=Some(i)
        }
        let unit=|v:&Value|{
            let o=Object{coordinates:Some(crate::brain::ground::xy((v[0].as_i64().unwrap()as i32,v[1].as_i64().unwrap()as i32))),
                movement_domain:number(&v[2])as i32,combat_telemetry_version:if v[3]==true||v[3]==1{1}else{0},
                airborne:v[4]==true,on_bridge:v[5]==true,..Default::default()};
            assert_eq!(target_domain(&o),number(&v[6])as i32);o
        };
        let (u,v)=(unit(&row[1]),unit(&row[2]));
        let actual=effect(&w,&u,&v,true);
        if row[3]!=actual{
            if issues.len()<6{eprintln!("terrain {k} {row} got {actual}");}
            issues.push(k);
        }
        if target_domain(&u)!=3&&target_domain(&v)!=3{
            old=Some((point(&u),point(&v),u.on_bridge,v.on_bridge,actual));
            assert_eq!(effect(&w,&u,&v,false),0);
        }else{
            assert_eq!(effect(&w,&u,&v,false),4);
            old=None;
        }
        counts[actual as usize]+=1;answer.push(actual);
    }
    if let Some(path)=std::env::var_os("NX_TERRAIN_RESULTS"){fs::write(path,serde_json::to_vec(&answer).unwrap()).unwrap();}
    eprintln!("rays {} results {counts:?} differences {}",answer.len(),issues.len());
    assert!(issues.is_empty()&&counts.iter().all(|&n|n!=0));assert_eq!(answer.len(),87162);
}

#[test]
fn armed_economy_forms_and_tied_forces(){
    let Some((mut w,dir))=replay_setup()else{return};
    let root=dir.parent().unwrap();
    let data:Value=serde_json::from_slice(&fs::read(root.join("resume24/part24-edges1.json")).unwrap()).unwrap();
    let map=NavalMapQuery{width:75,height:60,cells:(0..75).flat_map(|x|(0..60).map(move|y|NavalTerrainCell{x,y,
        land:y<45,water:y>=45,land_edges:255,transport_edges:255,..Default::default()})).collect(),..Default::default()};
    w.nav=crate::brain::Nav::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&map).unwrap();
    let intel=crate::special::Intel::default();
    let object=|row:&Value|{
        let n=|i:usize|row[i].as_i64().unwrap()as i32;
        Object{pointer_self:number(&row[0]),unique_id:number(&row[0]),pointer_technotypeclass:w.ids[row[1].as_str().unwrap()],
            object_type:n(2),pointer_house:number(&row[3]),coordinates:Some(crate::brain::ground::xy((n(4),n(5)))),
            health:n(6),current_mission:n(7),movement_domain:n(8),airborne:row[9]==true,opportunity_fire:row[10]==true,
            target_object:number(&row[11]),on_map:true,combat_telemetry_version:1,maneuver_telemetry_version:1,
            firepower_multiplier:1.,armor_multiplier:1.,..Default::default()}
    };
    let foe=object(&data["foe"]);
    let mut errors=vec![];let mut distinct=HashSet::new();
    let base=GameState{houses:(1..=2).map(|i|House{self_:i,array_index:i as i32,faction:"Arabs".into(),type_array_index:6,..Default::default()}).collect(),..Default::default()};
    let mut normal=0;
    for (i,r)in data["cases"].as_array().unwrap().iter().enumerate(){
        let mut s=base.clone();s.objects=vec![object(&r[0]),foe.clone()];
        let flag=r[1].as_str().unwrap();
        let side=usize::from(flag.starts_with("target_"));
        match flag.trim_start_matches("target_").trim_start_matches("self_"){
            "normal"=>normal+=1,
            "dead"=>s.objects[side].health=0,
            "off"=>s.objects[side].on_map=false,
            "limbo"=>s.objects[side].in_limbo=true,
            "carried"=>s.objects[side].transporter=33,
            "defeat"=>s.houses[side].defeated=true,
            "allied"=>s.houses[side].allies_mask|=1<<(2-side),
            "no_owner"=>{s.houses.remove(0);},
            "no_other"=>{s.houses.remove(1);},
            _=>panic!(),
        }
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let u=&s.objects[0];let v=&s.objects[1];
        let observed=json!([lifted(u),snap.participant(u),r[4].is_boolean().then(||in_range(&w,u,v))]);
        if observed.as_array().unwrap()[..]!=r.as_array().unwrap()[2..]{
            if errors.len()<6{eprintln!("economy {i} {r} got {observed}");}
            errors.push(i);
        }
        distinct.insert(w.name(u).to_string());
    }
    let mut bad=vec![];
    for (i,r)in data["groups"].as_array().unwrap().iter().enumerate(){
        let mut s=base.clone();s.objects=r[0].as_array().unwrap().iter().map(object).collect();
        s.objects.push(foe.clone());
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let team=s.objects[..s.objects.len()-1].iter().collect::<Vec<_>>();
        for filter in [false,true]{
            let actual=match Force::new(&snap,&team,filter){
                Ok(z)=>json!(z.units.iter().map(|u|(u.obj.pointer_self,&u.p.reg,u.p.weapons.len())).collect::<Vec<_>>()),
                Err(e)=>json!(e.to_string())
            };
            if actual!=r[1][filter as usize]{
                if bad.len()<4{eprintln!("force {i} {filter} got {actual} expected {}",r[1][filter as usize]);}
                bad.push(i);
            }
        }
    }
    eprintln!("{} conditions, {normal} direct range checks, {} raw & filtered forces, {} errors/{} ordering issues",data["cases"].as_array().unwrap().len(),data["groups"].as_array().unwrap().len(),errors.len(),bad.len());
    assert_eq!(distinct.len(),7);assert_eq!(normal,1848);assert!(errors.is_empty()&&bad.is_empty());
}

#[test]
fn damaged_weapons_and_range_boundaries(){
    use crate::brain::directions::tests::replay_setup;
    use crate::brain::profiles::Catalog;
    let Some((mut w,dir))=replay_setup()else{return};
    let path=dir.parent().unwrap().join("resume25/range-cap2.json");
    let data:Vec<serde_json::Value>=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let game=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let map=NavalMapQuery{width:32,height:32,cells:(0..32).flat_map(|x|(0..32).map(move|y|NavalTerrainCell{x,y,
        land:true,land_edges:255,transport_edges:255,..Default::default()})).collect(),..Default::default()};
    w.nav=crate::brain::Nav::new(&game,&map).unwrap();
    let mut n=0;let mut bad=0;
    for row in &data{
        w.catalog=std::sync::Arc::new(Catalog::estimate_fixture(&game,serde_json::from_value(row["edits"].clone()).unwrap(),9000));
        let object=|reg:&str,id:u32,kind:i32,offset:i32|Object{
            pointer_self:id,unique_id:id,pointer_house:id,pointer_technotypeclass:w.ids[reg],object_type:kind,
            coordinates:Some(crate::brain::ground::xy((2688+offset,4736))),
            health:100,combat_telemetry_version:1,firepower_multiplier:1.,armor_multiplier:1.,
            on_map:true,movement_domain:1,..Default::default()};
        let a=object(row["reg"].as_str().unwrap(),1,1,0);
        let b=object("DOG",2,15,256);
        for (i,(tactical,u)) in [(true,&a),(true,&b),(false,&a),(false,&b)].into_iter().enumerate(){
            let p=w.catalog.profile(&w.types[&u.pointer_technotypeclass],u,tactical,None);
            if p.is_none(){bad+=1}
            let weapons=p.as_ref().map(|p|p.weapons.iter().map(|v|&v.name).collect::<Vec<_>>());
            assert_eq!(serde_json::json!(weapons),row["weapons"][i],"{} {} {i}",row["reg"],row["edits"]);
        }
        for pair in row["result"].as_array().unwrap(){
            let b=object("DOG",2,15,pair[0].as_i64().unwrap()as i32);
            let want=pair[1].as_bool().unwrap();
            assert_eq!(in_range(&w,&a,&b),want,"{} {} {pair}",row["reg"],row["edits"]);
            assert_eq!(w.in_range(&a,&b),want,"fire {} {} {pair}",row["reg"],row["edits"]);
            n+=1;
        }
    }
    assert_eq!((data.len(),n,bad),(32,416,14));
    println!("32 catalogs, 128 profiles including 14 errors, {n} range and fire gates");
}

#[test]
fn four_matrix_terrains_and_seed_representations(){
    use std::io::Write;
    let Some((mut w,dir))=replay_setup()else{return};
    let data:Value=serde_json::from_slice(&fs::read(dir.parent().unwrap().join("resume25/matrix-cap1-data.json")).unwrap()).unwrap();
    let army=data["armies"][0].as_array().unwrap();
    assert_eq!(army.len(),29);
    let object=|r:&Value|{
        let n=|i:usize|number(&r[i]) as i32;
        Object{pointer_self:number(&r[1]),unique_id:number(&r[2]),pointer_technotypeclass:w.ids[r[0].as_str().unwrap()],
            object_type:n(3),pointer_house:number(&r[8]),movement_domain:n(4),
            coordinates:Some(crate::brain::ground::xy((n(5),n(6)))),health:n(7),
            on_map:true,current_mission:5,deployed:r[9]==true,airborne:r[10]==true,immune_psionics:r[11]==true,
            combat_telemetry_version:1,maneuver_telemetry_version:1,firepower_multiplier:1.,armor_multiplier:1.,..Default::default()}
    };
    let objects=army.iter().map(object).collect::<Vec<_>>();
    let mut hp=Vec::new();
    // Live health is an integer. This fixture also distinguishes 1 from
    // 1.0, 0 from 0.0, and both floating-point signs of zero in seed bytes.
    for r in army{
        let x=&r[12];
        hp.push(match x[0].as_str().unwrap(){
            "i"=>x[1].as_i64().unwrap().to_string(),
            "f"=>draws::float(f64::from_bits(x[1].as_u64().unwrap())),
            _=>panic!("unknown HP representation")
        });
    }
    let units=objects.iter().zip(army).map(|(o,row)|{
        let p=w.profile(o).unwrap();
        assert_eq!(&p.reg,row[0].as_str().unwrap());
        Unit{obj:o,p,max:number(&row[7])as f64,cost:number(&row[14])as f64}
    }).collect::<Vec<_>>();
    let seed=draws::seed(units.iter().zip(&hp).map(|(u,h)|(&*u.p,h.as_str())));
    let empty=draws::seed(std::iter::empty::<(&Profile,i32)>());
    let seeds=[seed,empty];
    assert_eq!(draws::seed(units[..11].iter().map(|u|(&*u.p,u.obj.health))),
        draws::seed(units[..11].iter().zip(&hp).map(|(u,h)|(&*u.p,h.as_str()))));
    let names=units.iter().enumerate().map(|(i,u)|(u.p.reg.as_str(),i as i32)).collect::<BTreeMap<_,_>>();
    let force=Force{missing:vec![],units:units.clone(),passive:false,seed};
    let mut cases=vec![];
    for item in data["cases"].as_array().unwrap(){
        // Supply the fixture's synthetic effects through the existing
        // geometry cache. No pair may fall through to the physical map.
        let mut g=Geometry{places:HashMap::new(),cache:HashMap::new()};
        for (i,u) in units.iter().enumerate(){
            let a=Place::of(u.obj);
            g.places.insert(u.obj.pointer_self,a);
            for (j,v) in units.iter().enumerate(){
                let e=number(&item["grid"][i][j])as i32;
                if let Some(old)=g.cache.insert((a,Place::of(v.obj)),e){assert_eq!(e,old)}
            }
        }
        assert_eq!(g.cache.len(),121);
        let table=make_table(&w,&force,&force,true,&names,Some(&mut g)).unwrap();
        let mut reasons=BTreeSet::new();
        for u in &force.units{notes(&w,u,&mut reasons);}
        terrain_note(table.missing,&mut reasons);
        let cols=table.values.map(|row|row.into_iter().map(f64::to_bits).collect::<Vec<_>>());
        cases.push(json!({"values":cols,"rows":table.completed_rows,"notes":reasons,
            "blocked":table.blocked,"high":table.high,"missing":table.missing}));
    }
    let map=NavalMapQuery{width:32,height:32,cells:(0..32).flat_map(|x|(0..32).map(move|y|NavalTerrainCell{x,y,
        land:true,land_edges:255,transport_edges:255,..Default::default()})).collect(),..Default::default()};
    w.nav=crate::brain::Nav::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&map).unwrap();
    let mut ranges=vec![];
    for row in data["ranges"].as_array().unwrap(){
        let pair=|i:usize|{
            let reg=row[i].as_str().unwrap();
            let mut o=objects.iter().find(|o|w.name(o)==reg).unwrap_or(&objects[0]).clone();
            o.pointer_technotypeclass=if number(&row[2])==i as u32+1{u32::MAX}else{w.ids[reg]};
            o.coordinates=Some(crate::brain::ground::xy(((10+i as i32)*256+128,18*256+128)));
            o.pointer_house=i as u32+1;o.pointer_self=i as u32+1;
            o
        };
        let (u,v)=(pair(0),pair(1));
        let actual=in_range(&w,&u,&v);
        assert_eq!(w.in_range(&u,&v),actual,"tactical gate {row}");
        assert_eq!(json!(actual),row[3],"range {row}");
        ranges.push(actual);
    }
    let result=json!({"seeds":seeds,"cases":cases,"ranges":ranges});
    if let Some(file)=std::env::var_os("NX_MATRIX_RESULTS"){
        fs::OpenOptions::new().create_new(true).write(true).open(file).unwrap()
            .write_all(serde_json::to_string(&result).unwrap().as_bytes()).unwrap();
    }
    assert_eq!(json!(seeds),data["seeds"]);
    for (i,actual) in cases.iter().enumerate(){
        let expected=&data["cases"][i]["result"];
        for field in ["rows","notes","blocked","high","missing"]{assert_eq!(actual[field],expected[field],"{i} {field}");}
        for j in 0..5{
            let a=actual["values"][j].as_array().unwrap();
            let b=expected["values"][j].as_array().unwrap();
            assert_eq!(a.len(),b.len());
            for (k,(x,y))in a.iter().zip(b).enumerate(){assert_eq!(x,y,"terrain {i} column {j} ({},{})",k/29,k%29);}
        }
    }
    eprintln!("4 x 29 x 29 x 5 values, 2 seeds, 9 range cases verified");
}
