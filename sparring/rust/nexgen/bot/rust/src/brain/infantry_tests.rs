use super::*;
use super::super::coordination::tests::{map,state};
use super::super::desolator::tests::{fixture,record,equal};
use crate::brain::directions::tests::replay_setup;
use serde_json::{Value,json};
fn dec<T:serde::de::DeserializeOwned>(x:&Value)->T{serde_json::from_value(x.clone()).unwrap()}
fn cases(w:&mut World,path:&std::path::Path,name:&str)->Vec<Vec<Value>>{
    map(w,false);
    for (section,key,value) in [("Maneuver","TankPressureDistance","1"),("Arabs","HTNK","T1TANK,5"),("Arabs","APOC","T1TANK,3"),("Arabs","SCHP","WUZHI,3")]{
        w.cfg.tactical.get_mut(section).unwrap().insert(key.into(),value.into());
    }
    let file=std::fs::File::open(path.parent().unwrap().join(format!("{name}.json.gz"))).unwrap();
    serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap()
}
fn snapshot(w:&mut World,r:&Value)->GameState{
    let mut s=state(w,r);
    if let Some(n)=r["nation"].as_str(){s.houses[0].faction=n.into();}
    for (o,immune)in s.objects.iter_mut().zip(dec::<Vec<bool>>(&r["immune"])){o.immune_radiation=immune;}
    s
}
fn neighborhood(s:&mut Snap,r:&Value){
    if !r["neighborhood"].is_null(){
        s.allies.teams=dec(&r["neighborhood"]);
        s.allies.ready=dec(&r["ready"]);
    }
}
#[test]
fn jj23_neighbor_permission(){permissions("jj23-neighbors",126)}
#[test]
fn jj23_neighbor_orders(){continuous("jj23-neighbors",126,924,false)}
fn grade(z:&Value)->Option<i32>{
    match z.as_str()?{"明显优势"=>Some(2),"小优"=>Some(1),"接近"=>Some(0),"小劣"=>Some(-1),"明显劣势"=>Some(-2),"大劣"=>Some(-3),"empty enemy base"=>None,x=>panic!("{x}")}
}
#[test]
fn infantry_route_and_permission(){permissions("infantry",300)}
#[test]
fn jj23_routes_and_permission(){permissions("jj23-routes",174)}
#[test]
fn jj23_multiple_objectives(){continuous("jj23-routes",174,999,false)}
fn permissions(name:&str,frames:usize){
    let Some((mut w,dir))=replay_setup()else{return};
    let cases=cases(&mut w,&dir,name);
    let mut cliff=false;
    let mut n=0;let mut bad=0;let mut calls=0;
    for (i,seq) in cases.iter().enumerate(){
        let mut d=Director::default();
        for r in seq{
            if cliff!=(r["cliff"]==true){cliff=!cliff;map(&mut w,cliff);}
            let s=snapshot(&mut w,r);let intel=crate::special::Intel::default();
            let mut snap=fixture(&intel,&w,&s);neighborhood(&mut snap,r);let v=View::build(&snap,&s.houses[0]);
            d.begin(&v,&[]);d.awareness.owners=vec![1];d.awareness.excluded=dec(&r["excluded"]);
            let units=s.objects.iter().filter(|o|o.pointer_house==1&&role(&v,o)=="JJ"&&!d.awareness.excluded.contains(&o.pointer_self)).collect::<Vec<_>>();
            if !r["committed"].is_null(){
                let (target,launched,retreat,members,rear)=dec(&r["committed"]);
                d.roster.squads=vec![Squad{id:1,target,launched,retreat,members,rear,..Default::default()}];
            }
            d.infantry_schedule(&v,&units).unwrap();
            if !r["forces"].is_null() && json!(d.infantry.forecast_parties)!=r["forces"]{
                bad+=1;
                if bad<18{eprintln!("force {i} {} {} got {:?} expected {}",r["case"],v.f,d.infantry.forecast_parties,r["forces"]);}
            }
            let inf=&d.infantry;
            let mut members=inf.members.iter().copied().collect::<Vec<_>>();members.sort_unstable();
            let got=json!([inf.routes.iter().collect::<Vec<_>>(),inf.target,members,inf.checked,inf.grade]);
            let expected=json!([r["routes"],r["push"],r["members"],r["checked"],grade(&r["verdict"]["grade"])]);
            if !equal(&got,&expected){bad+=1;if bad<15{eprintln!("permission {i} {} {} got {got} vs {expected}",r["case"],r["frame"]);}}
            n+=1;calls+=usize::from(inf.checked==v.f);d.awareness.observe(&v);
        }
    }
    eprintln!("{} sequences {n} frames {calls} strategic checks {bad} differences",cases.len());
    assert_eq!((n,bad),(frames,0));
}

fn action(a:&Action)->Value{
    let mut row=record(a);
    let max=if let Step::Move{max,..}=a.step{max}else{0.};
    let options=if let Some((_,q))=&a.precise{q.clone()}else if let Step::Move{alternatives,..}=&a.step{alternatives.iter().copied().map(vector).collect()}else{vec![]};
    let x=row.as_array_mut().unwrap();
    x.push(json!(max));x.push(json!(options));row
}
#[test]
fn infantry_continuous(){continuous("infantry",300,1699,false)}
#[test]
fn gi_personal_objectives(){continuous("gi-inputs",344,440,false)}
#[test]
fn infantry_in_contact(){continuous("infantry-contact",596,2185,true)}
fn continuous(name:&str,nf:usize,no:usize,fixed:bool){
    let Some((mut w,dir))=crate::brain::directions::tests::recorded_setup()else{return};
    let cases=cases(&mut w,&dir,name);
    let mut cliff=false;let mut errors=BTreeMap::new();let mut frames=0;let mut reports=0;let mut states=0;let mut n=0;
    for(i,seq)in cases.iter().enumerate(){
        let mut d=Director::default();
        for r in seq{
            if cliff!=(r["cliff"]==true){cliff=!cliff;map(&mut w,cliff);}
            let s=snapshot(&mut w,r);let intel=crate::special::Intel::default();
            let mut snap=fixture(&intel,&w,&s);
            neighborhood(&mut snap,r);
            if fixed{
                let ids=dec::<Vec<Ptr>>(&r["allies"]);
                if r["split"]!=true{
                    snap.troops.list.retain(|t|!ids.contains(&t.id));
                    snap.troops.list.insert(0,crate::brain::units::Troop{id:*ids.iter().min().unwrap(),owner:1,domain:1,members:ids});
                    snap.troops.index=snap.troops.list.iter().enumerate().flat_map(|(i,t)|t.members.iter().map(move|&p|(p,i))).collect();
                }
                d.session=Some((s.economy_session_id,1));d.infantry.fixed_sortie=true;
                d.infantry.members=dec(&r["members"]);d.infantry.target=dec(&r["push"]);
                if r["clear"]==true{d.awareness.previous.clear();}
            }
            let v=View::build(&snap,&s.houses[0]);
            let result=d.plan(&v,&[1],&dec(&r["excluded"]),&Default::default(),&Default::default(),&[]).unwrap();
            if !r["states"].is_null(){
                let actual=d.infantry.formations.iter().map(|(k,g)|{
                    let phase=match g.phase{Phase::Assemble=>"assemble",Phase::March=>"march",Phase::Wait=>"wait",Phase::Fight=>"fight",Phase::Return=>"return"};
                    let gathering=g.cohesion.as_ref().map(|c|if c.ready{"march"}else{"assemble"});
                    let assigned=g.support.iter().copied().collect::<BTreeSet<Ptr>>();
                    json!([k,phase,g.identity,gathering,assigned])
                }).collect::<Vec<_>>();
                if !equal(&json!(actual),&r["states"]){
                    if reports<16{eprintln!("cohort {i} {} frame {} got {} want {}",r["case"],v.f,json!(actual),r["states"]);reports+=1;}
                    *errors.entry("cohort state".to_string()).or_insert(0usize)+=1;
                }
            }
            if !r["gathering"].is_null(){
                let actual=d.infantry.formations.iter().filter_map(|(k,g)|g.cohesion.as_ref().map(|c|{
                    let slots=c.slots.iter().collect::<Vec<_>>();
                    json!([k,c.identity,slots,if c.ready{"march"}else{"assemble"},c.until,c.started,c.valid])
                })).collect::<Vec<_>>();
                if !equal(&json!(actual),&r["gathering"]){
                    if reports<16{eprintln!("gather {i} {} frame {} got {} want {}",r["case"],v.f,json!(actual),r["gathering"]);reports+=1;}
                    *errors.entry("gather state".to_string()).or_insert(0usize)+=1;
                }
                let held=d.infantry.held.iter().copied().collect::<BTreeSet<Ptr>>();
                assert_eq!(json!(held),r["held"]);
            }
            if !r["columns"].is_null(){
                let cols=d.infantry.formations.iter().map(|(k,g)|{
                    let phase=match g.phase{Phase::Assemble=>"assemble",Phase::March=>"march",Phase::Wait=>"wait",Phase::Fight=>"fight",Phase::Return=>"return"};
                    json!([k,g.identity,phase,g.until,g.step_until,g.target])
                }).collect::<Vec<_>>();
                if !equal(&json!(cols),&r["columns"]){
                    if reports<16{eprintln!("scene {i} {} frame {} got {} want {}",r["case"],v.f,json!(cols),r["columns"]);reports+=1;}
                    *errors.entry("march assignment".to_string()).or_insert(0usize)+=1;
                }
            }
            if !r["waiting"].is_null(){
                let free=d.infantry.formations.values().flat_map(|g|g.route_wait.iter().copied()).collect::<BTreeSet<Ptr>>();
                let slots=d.infantry.formations.values().map(|g|g.slots.iter().collect::<Vec<_>>()).collect::<Vec<_>>();
                if json!(free)!=r["waiting"]||!equal(&json!(slots),&r["slots"]){
                    if reports<16{eprintln!("scene {i} {} frame {} wait {:?} slots {:?} expected {} {}",r["case"],v.f,free,slots,r["waiting"],r["slots"]);reports+=1;}
                    *errors.entry("route wait or slots".to_string()).or_insert(0usize)+=1;
                }
            }
            if !r["gi"].is_null(){
                let expected=dec::<HashMap<Ptr,Ptr>>(&r["gi"]);
                assert_eq!(d.infantry.gi,expected,"scene {i}, {}",v.f);
            }
            let checked=result.orders.iter().filter(|(p,_)|matches!(role(&v,snap.index[p]),"JJ"|"FUSHE")).map(|(&p,a)|(p,action(a))).collect::<BTreeMap<_,_>>();
            let expected=dec::<BTreeMap<Ptr,Value>>(&r["expected"]);
            let keys=expected.keys().chain(checked.keys()).copied().collect::<BTreeSet<_>>();
            for p in keys{
                n+=1;
                let got=checked.get(&p).unwrap_or(&Value::Null);
                let want=expected.get(&p).unwrap_or(&Value::Null);
                if !equal(got,want){
                    let field=(0..11).find(|&k|!equal(&got[k],&want[k]));
                    let why=format!("{} -> {} {field:?}",want[3],got[3]);
                    let count=errors.entry(why).or_insert(0usize);
                    if *count<2&&reports<18{eprintln!("scene {i} {} frame {} unit {p} got {got} need {want}",r["case"],v.f);reports+=1;}
                    *count+=1;
                }
            }
            if dec::<Vec<(Ptr,u32)>>(&r["returns"]).into_iter().collect::<HashMap<_,_>>()!=d.infantry.returns{states+=1;}
            frames+=1;
        }
    }
    eprintln!("{} sequences {frames} frames {n} orders {states} return differences {errors:?}",cases.len());
    assert_eq!((frames,n,states,errors.len()),(nf,no,0,0));
}

#[test]
fn jj23_frozen_safety(){
    let Some((mut w,dir))=replay_setup()else{return};
    let scenes=cases(&mut w,&dir,"jj23-safety");
    let q=NavalMapQuery{cells:(0..75).flat_map(|x|(0..60).map(move|y|NavalTerrainCell{
        x,y,land:y<45,water:y>=45,level:if (29..33).contains(&x){3}else{0},
        land_edges:if (29..33).contains(&x){0}else{255},transport_edges:255,..Default::default()
    })).collect(),..Default::default()};
    w.nav=Nav::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&q).unwrap();
    w.ground=ground::Ground::new(&q,&w.nav);
    w.seas=sea::Seas::new(&q);
    let mut counts=[0;2];let mut bad=0;
    for r in scenes.iter().flatten(){
        let s=snapshot(&mut w,r);let intel=crate::special::Intel::default();
        let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
        let margin=dec::<f64>(&r["margin"]);
        for (i,field) in ["probes","corridors"].iter().enumerate(){
            for (id,(x,y),want) in dec::<Vec<(Ptr,(u64,u64),bool)>>(&r[*field]){
                let u=snap.index[&id];let p=(f64::from_bits(x),f64::from_bits(y));
                let got=if i==0{safe_with_margin(&v,u,p,margin)}
                    else{walk(vector(raw(u)),p).all(|q|safe_with_margin(&v,u,q,margin))};
                if margin==MARGIN{assert_eq!(got,if i==0{safe(&v,u,p)}else{segment(&v,u,p)});}
                counts[i]+=1;
                if got!=want{bad+=1;if bad<12{eprintln!("{field} f{} #{id} {p:?} need {want}",v.f);}}
            }
        }
    }
    eprintln!("{counts:?} {bad} different");
    assert_eq!((counts,bad),([1188,48],0));
}

#[test]
fn jj23_departure(){continuous("jj23-departure",303,1416,true)}

#[test]
fn jj23_support_rosters(){permissions("jj23-support",252)}

#[test]
fn jj23_rolling_columns(){
    // DepartureTests.force suppresses contact reactions to isolate exits.
    // Replay every original position with normal contact reactions enabled.
    continuous("jj23-rolllive",842,3238,true)
}
#[test]
fn jj23_local_firing_support(){permissions("jj23-range",48)}

#[test]
fn jj23_held_lanes(){
    let Some((mut w,dir))=replay_setup()else{return};
    let scenes=cases(&mut w,&dir,"jj23-lanes");
    let mut cliff=false;
    let (mut calls,mut blocked,mut bad)=(0,0,0);
    for (i,r) in scenes.iter().flatten().enumerate(){
        if cliff!=(r["cliff"]==true){cliff=!cliff;map(&mut w,cliff);}
        let s=snapshot(&mut w,r);let intel=crate::special::Intel::default();
        let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
        let target=snap.index[&dec::<Ptr>(&r["target"])];
        let held=dec::<Vec<Ptr>>(&r["held"]);
        let units=dec::<Vec<Ptr>>(&r["group"]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
        let way=units.iter().map(|u|(u.pointer_self,waypoint(&v,u,target,&held))).collect::<Vec<_>>();
        let expected=dec::<Vec<(Ptr,Option<Vector>)>>(&r["way"]);
        let slots=dec::<Vec<(Ptr,Vector)>>(&r["slots"]).into_iter().collect::<Slots>();
        let wait=dec::<HashSet<Ptr>>(&r["waiting"]);
        let mut group=Group::default();
        advance_slots(&v,&units,&mut group,target,&held);
        calls+=way.len();blocked+=wait.len();
        if way!=expected || slots!=group.slots || group.route_wait!=wait || group.step_until.map(f64::from)!=Some(dec::<f64>(&r["until"])){
            bad+=1;
            if bad<8{eprintln!("#{i} {} cliff={cliff} way {way:?} expected {expected:?} slots {:?} expected {slots:?} wait {:?} expected {wait:?}",r["case"],group.slots,group.route_wait);}
        }
    }
    eprintln!("held lanes: {} snapshots, {calls} waypoints, {blocked} waiting, {bad} different",scenes[0].len());
    assert_eq!((scenes[0].len(),calls,blocked,bad),(240,560,336,0));
}

#[test]
fn jj23_contact_and_physical_return(){
    continuous("jj23-cohorts",828,3909,true);
}

#[test]
fn jj23_fresh_identity_at_reused_address(){
    continuous("jj23-reuse",828,3909,true);
}

#[test]
fn jj23_cohesion_limits(){
    let Some((mut w,dir))=replay_setup()else{return};
    let scenes=cases(&mut w,&dir,"jj23-boundary");
    let mut errors=BTreeMap::new();
    let mut n=0usize;
    let mut cliff=false;
    let mut metrics=0;
    // Python computes the firing-lane marker in emit. Rust does it for
    // the whole batch after planning. Compare all fields after that pass.
    let orders=|v:&View,out:&Actions|{
        let mut out=out.clone();
        let mut d=Director::default();d.awareness.owners=vec![1];
        d.preview_towers(v,&mut out);
        let sorted=out.iter().map(|(&p,a)|(p,action(a))).collect::<BTreeMap<_,_>>();
        json!(sorted.into_iter().collect::<Vec<_>>())
    };
    for (i,r) in scenes.iter().flatten().enumerate(){
        let mut check=|name:&str,got:Value,want:&Value|{
            metrics+=1;
            if !equal(&got,want){
                let ct=errors.entry(name.to_owned()).or_insert(0usize);
                if *ct<4{eprintln!("limit {i} {name} {} {} at {} {got} expected {want}",r["case"],r["test"],r["frame"]);}
                *ct+=1;
            }
        };
        if cliff!=(r["cliff"]==true){cliff=!cliff;map(&mut w,cliff);}
        let s=snapshot(&mut w,r);let intel=crate::special::Intel::default();
        let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
        let objects=|name:&str|dec::<Vec<Ptr>>(&r[name]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
        let team=objects("group");
        match r["case"].as_str().unwrap(){
            "span"|"straggler"=>{
                let target=snap.index[&dec::<Ptr>(&r["target"])];
                let core=pressure::core(&v,&team);
                check("core",json!(core.pointer_self),&r["core"]);
                check("ready",json!(ready(&v,&team,target)),&r["ready"]);
                if r["case"]=="straggler"{
                    let mut out=Actions::default();
                    check("collect",json!(collect(&v,&team,&objects("body"),core,&mut out)),&r["found"]);
                    check("regroup",orders(&v,&out),&r["collect"]);
                    for name in ["follow","release"]{
                        let mut out=Actions::default();
                        let handled=recruits(&v,&team,&objects("body2"),name=="release",&mut out).into_iter().collect::<BTreeSet<_>>();
                        check(name,json!([handled,orders(&v,&out)]),&r[name]);
                    }
                }
            }
            "escape"=>{
                let u=team[0];let threats=objects("threats");
                check("wait",orders(&v,&Actions::from_iter([(u.pointer_self,wait_range(&v,u,&threats))])),&r["wait"]);
                for row in r["goals"].as_array().unwrap(){
                    let mut g=Gather::default();let mut out=Actions::default();
                    let goal=dec::<Option<Vector>>(&row[0]);
                    if let Some(q)=goal{g.slots.insert(u.pointer_self,q);}
                    check("recover",json!(goal.is_some_and(|q|recover(&v,u,q))),&row[1]);
                    protect(&v,&team,&g,&mut out);
                    check("protect",orders(&v,&out),&row[2]);
                    n+=1;
                }
            }
            "stalled"=>{
                let mut g=Gather{started:30,until:dec(&r["until"]),valid:dec(&r["valid"]),
                    slots:dec::<Vec<(Ptr,Vector)>>(&r["slots"]).into_iter().collect(),
                    progress:dec::<Vec<(Key,(f64,u32,Pos))>>(&r["old"]).into_iter().collect(),..Default::default()};
                check("stalled",json!(stalled(&v,&team,&mut g)),&r["stuck"]);
                let mut progress=g.progress.into_iter().collect::<Vec<_>>();progress.sort_by_key(|p|p.0);
                check("distance",json!(progress),&r["new"]);
            }
            kind=>panic!("{kind}")
        }
    }
    eprintln!("cohesion limits {} snapshots {n} goals {metrics} checks {errors:?}",scenes[0].len());
    assert_eq!((scenes[0].len(),n,metrics,errors.len()),(1178,2548,7606,0));
}

#[test]
fn jj23_switch_mid_sortie(){
    continuous("jj23-switch",256,1020,true)
}

#[test]
fn jj23_regroup_and_overrun(){
    let Some((mut w,dir))=replay_setup()else{return};
    let mut errors=BTreeMap::new();
    let mut metrics=0;
    for (name,count) in [("jj23-merge",360),("jj23-transitions",253)]{
        let scenes=cases(&mut w,&dir,name);
        assert_eq!(scenes[0].len(),count);
        let mut prior=(false,false);
        for (i,r)in scenes.iter().flatten().enumerate(){
            let mut check=|key:&str,got:Value,want:&Value|{
                metrics+=1;
                if !equal(&got,want){
                    let ct=errors.entry(key.to_owned()).or_insert(0usize);
                    if *ct<4{eprintln!("switch {name} #{i} {} {key}: {got} vs {want}",r["case"]);}
                    *ct+=1;
                }
            };
            let terrain=(r["cliff"]==true,r["terrain"]=="wall");
            if terrain!=prior{
                super::super::coordination::tests::terrain(&mut w,terrain.0,terrain.1);
                prior=terrain;
            }
            let s=snapshot(&mut w,r);let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
            let mut d=Director::default();d.begin(&v,&[]);d.awareness.owners=vec![1];
            let units=dec::<Vec<Ptr>>(&r["group"]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
            if name=="jj23-merge"{
                let mut old=IndexMap::new();
                for row in r["old"].as_array().unwrap(){
                    let phase=match row[2].as_str().unwrap(){
                        "march"=>Phase::March,"assemble"=>Phase::Assemble,"return"=>Phase::Return,x=>panic!("{x}"),
                    };
                    old.insert(dec::<Ptr>(&row[0]),Group{identity:dec(&row[1]),phase,until:dec(&row[3]),
                        response:(row[4]==true).then_some(Phase::Fight),..Default::default()});
                }
                let directions=[(0,2),(2,0)].map(|(a,b)|march::distance(&v,units[a],raw(units[b]),0.5,8.)<=8.);
                check("two-way",json!(directions),&r["directions"]);
                let groups=groups(&v,&d.awareness,&units,&old).into_iter().map(|(team,group)|{
                    let g=group.unwrap_or_default();
                    json!([team.iter().map(|o|o.pointer_self).collect::<Vec<_>>(),g.identity,g.until,g.reform])
                }).collect::<Vec<_>>();
                check("groups",json!(groups),&r["expected"]);
            }else{
                let mut group=Group::default();
                let old=&r["old"];
                if !old.is_null(){
                    group.cohesion=Some(Gather{identity:dec(&old[0]),slots:dec::<Vec<(Ptr,Vector)>>(&old[1]).into_iter().collect(),
                        valid:dec(&old[2]),until:dec(&old[3]),started:dec(&old[4]),ready:dec(&old[5]),..Default::default()});
                }
                let target=snap.index[&dec::<Ptr>(&r["target"])];
                let mut out=Actions::default();
                let ran=d.cohere(&v,&units,&mut group,target,dec(&r["advance"]),&mut out);
                check("handled",json!(ran),&r["ran"]);
                let fresh=group.cohesion.as_ref().map(|g|json!([g.identity,g.slots.iter().collect::<Vec<_>>(),g.valid,g.until,g.started,g.ready]));
                check("body",json!(fresh),&r["new"]);
                check("following",json!(group.followers.iter().collect::<BTreeSet<_>>()),&r["follow"]);
                d.preview_towers(&v,&mut out);
                let sorted=out.iter().map(|(&p,a)|(p,action(a))).collect::<BTreeMap<_,_>>();
                check("orders",json!(sorted.into_iter().collect::<Vec<_>>()),&r["actions"]);
            }
        }
    }
    eprintln!("regroup and overrun {metrics} checks {errors:?}");
    assert_eq!((metrics,errors.len()),(2*360+4*253,0));
}

#[test]
fn jj23_defense_and_reachable_forces(){
    let Some((mut w,dir))=replay_setup()else{return};
    let mut errors=BTreeMap::new();let mut checks=0;
    for (name,count) in [("jj23-published23",440),("jj23-local23",468)]{
        let scenes=cases(&mut w,&dir,name);
        assert_eq!(scenes[0].len(),count);
        let mut cliff=false;
        for (i,r)in scenes.iter().flatten().enumerate(){
            let mut check=|key:&str,got:Value,want:&Value|{
                checks+=1;
                if !equal(&got,want){
                    let ct=errors.entry(key.to_owned()).or_insert(0usize);
                    if *ct<6{eprintln!("roster {name} #{i} {} {key}: {got} vs {want}",r["case"]);}
                    *ct+=1;
                }
            };
            if cliff!=(r["cliff"]==true){cliff=!cliff;map(&mut w,cliff);}
            let s=snapshot(&mut w,r);let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
            let mut d=Director::default();d.begin(&v,&[]);
            let objects=|name:&str|dec::<Vec<Ptr>>(&r[name]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
            let units=objects("group");
            let t=snap.index[&dec::<Ptr>(&r["target"])];
            let mut out=Actions::default();
            if name=="jj23-local23"{
                d.awareness.owners=dec(&r["owners"]);
                d.awareness.excluded=dec(&r["excluded"]);
                d.infantry.members=dec(&r["members"]);
                d.infantry.prediction_returns=dec(&r["returning"]);
                let p=dec::<Ptr>(&r["candidate"]);
                let mode=r["case"][2].as_str().unwrap();
                if mode=="withdraw"{d.roster.squads.push(Squad{id:1,retreat:true,members:BTreeSet::from([p]),..Default::default()});}
                if matches!(mode,"safety"|"incoming"|"distant"){
                    let mut a=idle("T1TANK:defend");a.safety=mode=="safety";out.insert(p,a);
                }
                let sides=d.jj_local(&v,&units,&[t],t.pointer_self,&out);
                let rosters=sides.map(|side|side.iter().map(|u|u.pointer_self).collect::<Vec<_>>());
                check("forces",json!(rosters),&r["sides"]);
            }else{
                d.awareness.owners=vec![1];
                d.awareness.previous=dec::<Vec<(Ptr,(u32,Pos))>>(&r["prev"]).into_iter().collect();
                let active=objects("active");
                let tanks=objects("tank");
                d.infantry.target=dec(&r["push"]);
                d.infantry.members=dec(&r["active"]);
                d.infantry.returns.insert(units[1].pointer_self,units[1].unique_id+1);
                d.infantry.returns.insert(units[2].pointer_self,units[2].unique_id);
                let mut force=Squad{id:1, members:dec(&r["tank"]),rear:BTreeSet::from([tanks[1].pointer_self]),..Default::default()};
                force.state.task=Assignment::Pressure;d.roster.squads.push(force);
                let mut warning=vec![];
                for &u in &active{for &e in &v.enemy{
                    warning.push((u.pointer_self,e.pointer_self,guard::warning(&v,&d.awareness,u,e)));
                }}
                check("warning",json!(warning),&r["warning"]);
                for phase in ["before","after"]{
                    if phase=="after"{
                        d.infantry.formations.insert(active[0].pointer_self,Group{response:Some(Phase::Fight),identity:vec![key(active[0])],
                            contact:HashSet::from([key(t)]),..Default::default()});
                        out.insert(active[1].pointer_self,idle("JJ:avoid DESO"));
                        d.roster.squads[0].state.pressure.returning=true;
                    }
                    d.publish_infantry(&v,&units,&out,phase=="before");
                    let (front,back,zones)=d.watch.observed_pressure();
                    let mut returns=d.infantry.returns.iter().collect::<Vec<_>>();returns.sort_unstable();
                    check(phase,json!([front,back,zones,returns]),&r[phase]);
                }
                d.jj_response(&v,&active,&mut Group::default(),&mut Actions::default()).unwrap();
                check("threats",json!(d.infantry.observed_threats),&r["threats"]);
            }
        }
    }
    eprintln!("defense and reachable forces {checks} checks {errors:?}");
    assert_eq!((checks,errors.len()),(2228,0));
}

impl Infantry{
    // Old decision traces contain the immediate goal, not the campaign target.
    // Supply an actual enemy from the frame separately for each exercise.
    pub(in crate::brain) fn rehearse_march(&mut self,u:&Object,t:&Object,slot:Vector,stale:bool){
        let p=u.pointer_self;
        self.members.insert(p);
        self.target=t.pointer_self;
        let mut target=key(t);
        if stale{target.1=target.1.wrapping_add(1);}
        self.formations.insert(p,Group{identity:vec![key(u)],target,phase:Phase::March,
            slots:Slots::from([(p,slot)]),..Default::default()});
    }
    pub(in crate::brain) fn exercise_slot(&self,p:Ptr)->Vector{self.formations[&p].slots[&p]}
}

#[test]
fn returning_infantry_is_unavailable_until_cleanup_without_claiming_a_reused_slot(){
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let row=json!({"houses":[[1,1,false,0],[2,2,false,0]],"frame":30,
        "units":[[102,1102,1,"E2",1,8000,5248,110,100,5,0,false,false],
        [103,1103,1,"E2",1,8300,5248,110,100,5,0,false,false]]});
    let s=state(&mut w,&row);
    let intel=crate::special::Intel::default();
    let snap=fixture(&intel,&w,&s);
    let v=View::build(&snap,&s.houses[0]);
    let mut d=Director::default();
    d.begin(&v,&[]);
    d.awareness.owners=vec![1];
    d.infantry.returns.extend([(102,1102),(103,1203),(104,1104)]);
    d.awareness.returning.insert(105);
    d.infantry.forecast_returns(&v,&mut d.awareness.returning);
    assert_eq!(d.awareness.returning,HashSet::from([102]));
    d.publish_infantry(&v,&[],&Actions::new(),true);
    assert!(d.awareness.returning.is_empty());
    d.infantry.returns.insert(102,1102);
    d.publish_infantry(&v,&[snap.index[&102]],&Actions::new(),false);
    assert_eq!(d.awareness.returning,HashSet::from([102]));
    d.session=None;
    d.begin(&v,&[]);
    assert!(d.infantry.returns.is_empty()&&d.awareness.returning.is_empty());
}

#[test]
fn support_starts_each_round_with_only_recent_available_members(){
    let mut inf=Infantry::default();
    for p in 1..=6 {
        if p!=4 {inf.members.insert(p);}
        inf.identities.insert(p,if p==5{41}else{40});
        inf.support.insert((p,40),Support{hp:50,when:if p==2{69}else{70},engaged:true,attackers:HashSet::new()});
    }
    inf.returns.insert(3,40);
    inf.start_support_round(100);
    assert_eq!(inf.support.keys().copied().collect::<HashSet<_>>(),HashSet::from([(1,40),(6,40)]));
    // A member can be sent home, arrive and rejoin before the next sweep.
    inf.support.get_mut(&(1,40)).unwrap().when=100;
    inf.returns.insert(1,40);
    inf.returns.remove(&1);
    inf.start_support_round(108);
    assert_eq!(inf.support.keys().copied().collect::<Vec<_>>(),vec![(1,40)]);
}
