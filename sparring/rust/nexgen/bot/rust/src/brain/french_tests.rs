use super::*;
use super::super::coordination::tests::state;
use super::super::desolator::tests::{fixture,record,equal};
use crate::brain::directions::tests::replay_setup;
use serde_json::{Value,json};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
fn water(w:&mut World,water:bool){
    let q=NavalMapQuery{cells:(0..75).flat_map(|x|(0..60).map(move|y|{
        let lake=y>=45||water&&(x==32||x==33);
        NavalTerrainCell{x,y,land:!lake,water:lake,land_edges:255,transport_edges:255,..Default::default()}
    })).collect(),..Default::default()};
    w.nav=Nav::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&q).unwrap();
    w.ground=ground::Ground::new(&q,&w.nav);w.seas=sea::Seas::new(&q);
}
#[test]
fn french_wings(){
    let Some((mut w,dir))=replay_setup()else{return};
    crate::brain::directions::tests::before_nest_column(&mut w);
    w.cfg.tactical.get_mut("Maneuver").unwrap().insert("TankPressureDistance".into(),"1".into());
    let file=std::fs::File::open(dir.parent().unwrap().join("fr-inputs.json.gz")).unwrap();
    let items:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut errors=BTreeMap::<String,usize>::new();
    let(mut frames,mut orders,mut mismatches,mut rosters)=(0,0,0,0);
    let mut terrain=None;
    for(i,seq)in items.iter().enumerate(){
        let mut d=Director::default();
        for row in seq{
            frames+=1;let label=row["case"].as_str().unwrap();
            let wet=row["water"]==true;
            if terrain!=Some(wet){water(&mut w,wet);terrain=Some(wet);}
            let mut s=state(&mut w,row);
            s.houses[0].faction=dec(&row["nation"]);s.houses[0].power_drain=i32::from(row["low"]==true);
            s.houses[2].faction=dec(&row["peer"]);
            let owners=dec::<Vec<Ptr>>(&row["controllers"]);
            for (o,extra) in s.objects.iter_mut().zip(row["extra"].as_array().unwrap()){
                o.current_weapon_number=dec(&extra[0]);o.transporter=dec(&extra[1]);o.in_limbo=dec(&extra[2]);o.on_map=!o.in_limbo;
                o.immune_radiation=dec(&extra[3]);
            }
            let intel=crate::special::Intel::default();let mut snap=fixture(&intel,&w,&s);
            if owners.len()>1{
                snap.allies.ready=true;snap.allies.teams=vec![owners.clone()];snap.allies.direct=vec![(1,3),(3,1)];
            }
            let groups=dec::<Vec<Vec<Ptr>>>(&row["groups"]);
            snap.troops.list=groups.into_iter().map(|members|{
                let o=snap.index[&members[0]];
                crate::brain::units::Troop{id:members[0],owner:o.pointer_house,domain:o.movement_domain,members}
            }).collect();
            snap.troops.index=snap.troops.list.iter().enumerate().flat_map(|(i,g)|g.members.iter().map(move|&p|(p,i))).collect();
            let v=View::build(&snap,&s.houses[0]);
            d.session=Some((s.economy_session_id,1));if d.roster.next==0{d.roster.next=1}
            d.awareness.scenario_grade=match row["forced"].as_str(){Some("小优")=>Some(1),Some("明显优势")=>Some(2),Some("接近")=>Some(0),None=>None,_=>panic!()};
            d.jobs=dec::<Vec<((Ptr,Ptr,u32),Pos,HashSet<Pos>)>>(&row["goals"]).into_iter().map(|((owner,unit,uid),goal,clear)|EscortObjective{owner,unit,uid,goal,clear}).collect();
            for (key,f,q)in dec::<Vec<(Key,u32,Pos)>>(&row["bad"]){d.french.failed.insert(key,(f,q));}
            let result=d.plan(&v,&owners,&dec(&row["excluded"]),&Default::default(),&Default::default(),&[]).unwrap();
            let got=json!(d.roster.squads.iter().map(|s|(s.id,&s.members,&s.rear,s.target,s.state.french)).collect::<Vec<_>>());
            if got!=row["squads"]{
                if rosters<10{eprintln!("roster {i} {label} f{} {got} -> {}",v.f,row["squads"]);}
                rosters+=1;
            }
            let expected=dec::<BTreeMap<Ptr,Value>>(&row["expected"]);
            let keys=result.orders.keys().chain(expected.keys()).copied().collect::<BTreeSet<_>>();
            for p in keys{
                orders+=1;
                let got=if let Some(a)=result.orders.get(&p){
                    let mut rec=record(a);
                    let(max,alts,exact)=if let Step::Move{max,alternatives,exact,..}=&a.step{(*max,alternatives.iter().copied().map(vector).collect(),*exact)}else{(0.,vec![],false)};
                    let alts=a.precise.as_ref().map_or(alts,|(_,p)|p.clone());
                    rec.as_array_mut().unwrap().extend([json!(max),json!(alts),json!(exact)]);
                    rec
                }else{Value::Null};
                let want=expected.get(&p).unwrap_or(&Value::Null);
                if !equal(want,&got){
                    mismatches+=1;
                    let field=(0..12).find(|&k|!equal(&want[k],&got[k]));
                    let key=format!("{} -> {} {field:?}",want[3],got[3]);
                    let n=errors.entry(key).or_default();
                    if *n<1{eprintln!("scene {i} {label} f{} actor {p} got {got} need {want}",v.f);}
                    *n+=1;
                }
            }
        }
    }
    eprintln!("{} tests {frames} frames {orders} orders {rosters} wrong teams {mismatches} differences {errors:?}",items.len());
    assert_eq!((items.len(),frames,orders,rosters,mismatches),(54,199,719,0,0));
}

#[test]
fn front23_armor_progress_and_shore() {
    let Some((mut w,dir))=replay_setup()else{return};
    let p=std::fs::File::open(dir.parent().unwrap().join("front23-french.json.gz")).unwrap();
    let (tracks,rows):(Vec<Value>,Vec<Value>)=serde_json::from_reader(flate2::read::GzDecoder::new(p)).unwrap();
    let mut errors=BTreeMap::<String,usize>::new();
    let mut counts=[0;5];
    let mut issue=|k:String,z:String|{let n=errors.entry(k.clone()).or_default();*n+=1;if *n<3{eprintln!("{k} {z}")}};
    let intel=crate::special::Intel::default();
    water(&mut w,false);
    for q in &tracks{
        let mut s=state(&mut w,&rows[0]);
        let ptr=dec::<Ptr>(&rows[0]["actor"]);
        let f=200+dec::<u32>(&q[0]);s.current_frame=f;
        let obj=s.objects.iter_mut().find(|o|o.pointer_self==ptr).unwrap();
        let mut a=Armor::default();
        let old=raw(obj);
        a.tracks.insert(id(obj),Track{pos:old,since:200,seen:200,goal:Some(vector(mid((36,21)))),
            bad:HashMap::from([((35,19),230),((32,22),245)]),recover:None});
        a.reject(f-dec::<u32>(&q[2]),obj,mid((36,22)));
        if q[3]==true{obj.unique_id+=1}
        let delta=dec::<i32>(&q[1]);
        // The probe starts at the center of (33,21).
        let start=mid((33,21));
        if let Some(track)=a.tracks.values_mut().next(){track.pos=start;}
        obj.coordinates=Some(ground::xy((start.0+delta,start.1)));
        let snap=fixture(&intel,&w,&s);
        let v=View::build(&snap,&s.houses[0]);
        let u=snap.index[&ptr];a.progress(&v,u);let tr=&a.tracks[&id(u)];
        let mut bad=tr.bad.iter().map(|(k,z)|(*k,*z)).collect::<Vec<_>>();bad.sort_unstable();
        let got=json!((tr.pos,tr.since,tr.seen,tr.goal.map(coordinates),bad,tr.recover));
        if got!=q[4]{issue("progress".into(),format!("{got} vs {q}"))}
        counts[0]+=1;
    }
    let mut previous=None;
    for row in &rows{
        let k=dec::<i32>(&row["terrain"]);
        if previous!=Some(k){
            let q=NavalMapQuery{cells:(0..75).flat_map(|x|(0..60).map(move|y|{
                let lake=y>=45||matches!(k,1..=4)&&x>=33;
                let bank=matches!(k,1..=4)&&x==32&&y==22;
                NavalTerrainCell{x,y,land:!lake&&!bank,water:lake,land_edges:if bank{0}else{255},
                    transport_edges:if bank&&k==2{0}else if bank&&k==3{244}else{255},..Default::default()}
            })).collect(),..Default::default()};
            w.nav=Nav::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&q).unwrap();
            w.ground=ground::Ground::new(&q,&w.nav);w.seas=sea::Seas::new(&q);
            previous=Some(k);
        }
        let mut s=state(&mut w,row);s.houses[0].faction="French".into();
        let immune=dec::<HashSet<Ptr>>(&row["immune"]);
        for o in &mut s.objects{o.immune_radiation=immune.contains(&o.pointer_self);}
        w.rad_frame=s.current_frame;
        w.radiation=dec::<Vec<(i32,i32,f64,i32,i32)>>(&row["zones"]).into_iter().map(|(x,y,radius,level,frames_left)|
            ManeuverRadiationSite{x,y,radius,level,frames_left,..Default::default()}).collect();
        for (i,step) in row["steps"].as_array().unwrap().iter().enumerate(){
            w.trees=dec(&step[2]);
            let snap=fixture(&intel,&w,&s);
            let v=View::build(&snap,&s.houses[0]);
            let u=snap.index[&dec::<Ptr>(&row["actor"])];let m=snap.index[&dec::<Ptr>(&row["mcv"])];
            let mut d=Director::default();d.awareness.owners=vec![1];d.french.lanes=dec(&step[1]);
            d.french.tracks.insert(id(u),Track{bad:dec::<Vec<(Pos,u32)>>(&step[3]).into_iter().collect(),..Default::default()});
            let clear=dec::<HashSet<Pos>>(&step[4]);
            let leg=d.short_leg(&v,u,dec(&step[0]),&d.french.lanes,(!clear.is_empty()).then_some((m,&clear)),dec(&step[5]));
            let mut out=Actions::new();
            let took=d.leave_bank(&v,u,&mut out);
            if took{
                let mut off=u.clone();off.coordinates=Some(ground::xy((-512,-512)));
                let mut blocked=Actions::new();
                assert!(!d.leave_bank(&v,&off,&mut blocked)&&blocked.is_empty());
            }
            let order=out.get(&u.pointer_self);
            let goal=d.french.tracks[&id(u)].goal.map(coordinates);
            let alts=order.map(|a|a.precise.as_ref().unwrap().1.iter().copied().map(coordinates).collect::<Vec<_>>()).unwrap_or_default();
            let x=json!((took,goal,order.and_then(|a|a.goal()).map(coordinates),order.is_some_and(|a|a.limits.egress),alts));
            let p=leg.map(coordinates);
            let label=format!("{} {k} safety {} index {i}",w.name(u),row["safety"]);
            if json!(p)!=step[6]{issue("short".into(),format!("{label} {p:?} vs {}",step[6]));}
            if x!=step[7]{issue("shore".into(),format!("{label} {x} vs {}",step[7]));}
            counts[1]+=1;counts[2]+=usize::from(leg.is_some());counts[3]+=usize::from(took);counts[4]+=usize::from(took&&order.unwrap().limits.egress);
        }
    }
    eprintln!("armor track and shore {counts:?} errors {errors:?}");
    assert!(errors.is_empty());assert_eq!(counts,[300,1920,280,450,450]);
}
