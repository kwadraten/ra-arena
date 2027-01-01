use super::*;
use serde_json::{json,Value,from_value};

fn data()->Value{
    serde_json::from_reader(flate2::read::GzDecoder::new(&include_bytes!("direction_scenarios.json.gz")[..])).unwrap()
}
#[test]
fn mixed_sortie_limits_stay_exact(){
    let met=|last:&str|{
        let mut mins=vec![2,3,7,43,1807,3263443].into_iter().map(Minimum::Count).collect::<Vec<_>>();
        mins.push(Minimum::from_rule(last));
        let members=mins.into_iter().map(|min|Member{min,uid:0,at:(0,0),cost:100,mobile:true,hover:false}).collect::<Vec<_>>();
        ready(members.iter())
    };
    // The first six unit fractions leave exactly 1 / 10650056950806.
    assert!(met("T1TANK,10650056950805"));
    assert!(met("T1TANK,10650056950806"));
    assert!(!met("T1TANK,10650056950807"));
    assert!(!met(&format!("T1TANK,{}","9".repeat(4300))));
    assert!(Minimum::from_rule("WUZHI,4294967296").roster_limit()>1_000_000);
    assert_eq!(Minimum::from_rule("WUZHI,18446744073709551616").roster_limit(),usize::MAX);
}

#[test]
fn objective_rankings(){
    let d=data();let rows=d["options"].as_array().unwrap();
    assert_eq!(rows.len(),81);
    for c in rows{
        let mut foes=vec![];
        for r in c["enemies"].as_array().unwrap(){
            let (ptr,_,at,cost,building,domain,miner,range)=from_value::<(u32,String,Pos,i32,bool,i32,bool,f64)>(r.clone()).unwrap();
            foes.push(Enemy{ptr,reg:r[1].as_str().unwrap(),at,cost,building,domain,miner,range});
        }
        let mut fronts=vec![];
        for (gate,primary,sites)in from_value::<Vec<(Pos,Ptr,Vec<Ptr>)>>(c["fronts"].clone()).unwrap(){
            fronts.push(Front{gate,primary,sites,line:vec![],samples:vec![],arrival:0.});
        }
        let (r,e)=from_value(c["settings"].clone()).unwrap();
        let opts=options(&foes,&fronts,r,e);
        let actual=opts.iter().map(|o|(o.gate,o.target,o.value,o.defense,o.guards)).collect::<Vec<_>>();
        let expected=from_value::<Vec<(Pos,Ptr,i64,i64,Option<Vector>)>>(c["expected"].clone()).unwrap();
        assert_eq!(actual,expected,"{} {}",c["name"],c["f"]);
    }
}
#[test]
fn allocation_replays(){
    let d=data();let rows=d["allocate"].as_array().unwrap();
    assert_eq!(rows.len(),80);
    for c in rows{
        let mut roster=Roster{next:from_value(c["next"].clone()).unwrap(),..Default::default()};
        for(p,uid,f)in from_value::<Vec<(u32,u32,u32)>>(c["before"].clone()).unwrap(){roster.wait.insert((p,uid),f);}
        for(id,target,gate,members,rear,launched,home,retreat)in from_value::<Vec<(u32,Ptr,Pos,BTreeSet<Ptr>,BTreeSet<Ptr>,bool,bool,bool)>>(c["locked"].clone()).unwrap(){
            roster.squads.push(Squad{id,target,gate,members,rear,launched,home,retreat,..Default::default()});
        }
        let mut all=Members::new();
        for(p,uid,at,cost,min,mobile)in from_value::<Vec<(Ptr,u32,Pos,i32,u32,bool)>>(c["all"].clone()).unwrap(){
            all.insert(p,Member{uid,at,cost,min:Minimum::Count(min),mobile,hover:false});
        }
        let mut choices=vec![];
        for(gate,target,value,defense)in from_value::<Vec<(Pos,Ptr,i64,i64)>>(c["choices"].clone()).unwrap(){
            choices.push(Objective{gate,target,value,defense,guards:None,hover:false});
        }
        let (assembly,encounter,wait)=from_value(c["settings"].clone()).unwrap();
        let frame=from_value(c["f"].clone()).unwrap();
        let ctx=Batch{frame,assembly,encounter,wait,detour:c["detour"]==true,members:&all,options:&choices};
        let paths=from_value::<HashSet<(Ptr,Pos)>>(c["paths"].clone()).unwrap();
        let contacts=from_value::<HashSet<(Ptr,Ptr)>>(c["contacts"].clone()).unwrap();
        let pool=from_value(c["pool"].clone()).unwrap();
        let left=roster.allocate(&ctx,pool,|p,t|match t{
            To::Gate(g)=>paths.contains(&(p,g)),To::Peer(q)=>contacts.contains(&(p,q))
        },|_,_|true);
        let actual=roster.squads.iter().map(|s|(s.id,s.target,s.gate,&s.members,&s.rear,s.launched,s.home,s.retreat)).collect::<Vec<_>>();
        let waiting=roster.wait.iter().map(|(&(p,u),&f)|(p,u,f)).collect::<Vec<_>>();
        assert_eq!(json!(actual),c["result"],"{} {frame}",c["name"]);
        assert_eq!(json!(left),c["remaining"],"{} {frame}",c["name"]);
        assert_eq!(json!(waiting),c["after"],"{} {frame}",c["name"]);
        assert_eq!(roster.next,c["end"]);
    }
}
#[test]
fn mixed_thresholds(){
    let r=|a:&[u32]|ready(a.iter().map(|&min|Member{min:Minimum::Count(min),cost:9999,uid:0,at:(0,0),mobile:true,hover:false}).collect::<Vec<_>>().iter());
    assert!(!r(&[]));assert!(r(&[0]));assert!(r(&[2,3,6]));assert!(!r(&[2,3,7]));
    assert!(r(&[6,6,6,6,6,6]));assert!(!r(&[3,2]));
    assert!(!r(&[2,3,7,43,1807,3263443]));assert!(r(&[2,3,7,43,1807,3263443,4294967291]));
}

use prost::Message;
pub(in crate::brain) fn project_for_duel(s:&Snap,groups:[&[&Object];2],row:&Value)
    ->crate::brain::battle::forecast::Opening{
    let home=s.s.houses.iter().find(|h|h.array_index==1).unwrap();
    let view=View::build(s,home);
    let motion:timing::Motion=from_value::<Vec<(u32,u32,i32,i32)>>(row["motion"].clone()).unwrap()
        .into_iter().map(|(p,f,x,y)|(p,(f,(x,y)))).collect();
    let assault=from_value::<Option<HashSet<u32>>>(row["assault"].clone()).unwrap();
    timing::projection(&view,groups,&[home.self_],&motion,assault.as_ref())
}

// These recordings specify exact orders, including French patrol routes
// for allied AIs, from a workbook with no NestRole column. The current
// two-column rules are exercised separately in the nest_* tests.
pub(in crate::brain) fn before_nest_column(w:&mut World){
    for (sheet,rows) in &mut w.cfg.tactical{
        if sheet=="Maneuver"{continue}
        for line in rows.values_mut(){
            if let Some(i)=line.find('|'){line.truncate(i);}
        }
    }
}

// Frozen Python traces include exact slots, individual path requests and
// their recorded engine replies. They must use the corresponding rules.
// replay_setup itself always loads current defaults.
pub(in crate::brain) fn recorded_maneuver(w:&mut World){
    let settings=w.cfg.tactical.entry("Maneuver".into()).or_default();
    for name in ["SpreadInfantry","ReinforceField","PressAdvantage"]{
        settings.insert(name.into(),"no".into());
    }
}
pub(in crate::brain) fn recorded_setup()->Option<(World,std::path::PathBuf)>{
    let (mut w,dir)=replay_setup()?;
    recorded_maneuver(&mut w);
    Some((w,dir))
}
pub(in crate::brain) fn replay_setup()->Option<(World,std::path::PathBuf)>{
    let root=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)?;
    let dir=root.join("original40064");
    let map=NavalMapQuery::decode(&*std::fs::read(root.join("rooms/heck-terrain/map.pb")).unwrap()).unwrap();
    let t=GameState::decode(&*std::fs::read(dir.join("types.pb")).unwrap()).unwrap();
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut w=World::new(&game,&t,&map).unwrap();
    let src=dir.join("inputs");
    let meta=std::fs::read(src.join("nx_building_specs.txt")).unwrap();
    let pid=std::str::from_utf8(&meta.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&src,pid,&t);
    let expected:Vec<u32>=serde_json::from_slice(&std::fs::read(src.join("matched-specs.json")).unwrap()).unwrap();
    assert_eq!(expected.len(),386);
    let mut actual:Vec<_>=w.shapes.keys().copied().collect();actual.sort_unstable();assert_eq!(actual,expected);
    Some((w,dir))
}

#[test]
fn heck_map_and_live_objects(){
    let Some((world,dir))=replay_setup()else{return};
    let d=data();let mut env=Theater::default();
    let mut failures=vec![];let mut scores=0;let mut reach=0;let mut ratings=0;
    for row in d["options"].as_array().unwrap().iter().chain(d["allocate"].as_array().unwrap()).filter(|x|x["name"]=="heck"){
        let frame=row["f"].as_u64().unwrap();
        let s=GameState::decode(&*std::fs::read(dir.join(format!("{frame}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&world,&s,&[],[!0;4],0,vec![]);
        let h=s.houses.iter().find(|a|a.array_index==1).unwrap();let v=View::build(&snap,h);
        let opts=env.prepare(&v,&[h.self_]);
        let generation=env.revision;
        env.prepare(&v,&[h.self_]);assert_eq!(generation,env.revision);
        if !row["fronts"].is_null(){
            scores+=1;
            let actual=json!(env.land.fronts.iter().map(|t|(t.gate,t.primary,&t.sites)).collect::<Vec<_>>());
            if actual!=row["fronts"]{failures.push(format!("gates {frame} {actual} ref {}",row["fronts"]));}
            let actual=opts.iter().map(|o|(o.gate,o.target,o.value,o.defense,o.guards)).collect::<Vec<_>>();
            let expected=from_value::<Vec<(Pos,Ptr,i64,i64,Option<Vector>)>>(row["expected"].clone()).unwrap();
            if actual!=expected{failures.push(format!("scores {frame} {actual:?} ref {expected:?}"));}
        }else{
            ratings+=1;
            let mut all=Members::new();
            for(p,uid,at,cost,min,mobile)in from_value::<Vec<(Ptr,u32,Pos,i32,u32,bool)>>(row["all"].clone()).unwrap(){
                let a=member(&v,snap.index[&p],&env.reach);
                if (uid,at,cost,min,mobile)!=(a.uid,a.at,a.cost,a.min.roster_limit().max(1) as u32,a.mobile){failures.push(format!("roster {frame} {p}: {:?} vs {a:?}",(uid,at,cost,min,mobile)));}
                all.insert(p,a);
            }
            let paths=from_value::<HashSet<(Ptr,Pos)>>(row["paths"].clone()).unwrap();
            let contacts=from_value::<HashSet<(Ptr,Ptr)>>(row["contacts"].clone()).unwrap();
            for p in from_value::<Vec<Ptr>>(row["pool"].clone()).unwrap(){
                for g in row["choices"].as_array().unwrap(){
                    let point:Pos=from_value(g[0].clone()).unwrap();
                    let ok=env.reach.from_unit(&v,snap.index[&p],point);
                    reach+=1;if ok!=paths.contains(&(p,point)){failures.push(format!("path {frame} {p} {point:?} {ok}"));}
                }
                for (&q,b)in &all{
                    let ok=env.reach.from_unit(&v,snap.index[&p],road::cell(b.at));
                    reach+=1;if ok!=contacts.contains(&(p,q)){failures.push(format!("peer {frame} {p} {q} {ok}"));}
                }
            }
        }
    }
    println!("original Heck: {scores} ratings snapshots, {ratings} membership snapshots, {reach} reachability answers, {} revisions",env.revision);
    for e in failures.iter().take(50){println!("{e}")}
    assert_eq!(ratings,62);assert!(scores>0);assert_eq!(failures.len(),0);
}

pub(in crate::brain) fn march_data(dir:&Path,stem:&str)->Vec<Value>{
    let f=std::fs::File::open(dir.join(format!("{stem}.json.gz"))).unwrap();
    serde_json::from_reader(flate2::read::GzDecoder::new(f)).unwrap()
}
fn matches_step(m:&march::Step,x:&Value)->bool{
    match m{
        march::Step::Move{goal,exact,stop,max,alternatives}=>
            x[1]=="move"&&json!(goal)==x[2]&&x[3].as_f64()==Some(*stop)&&x[4]==*exact&&json!(alternatives)==x[5]&&
                (x[6].as_f64().unwrap()-max).abs()<1e-12,
        march::Step::Hold=>x[1]=="hold",march::Step::Guard=>x[1]=="guard",march::Step::Attack=>x[1]=="attack",
        march::Step::Unreachable=>false,
    }
}
#[test]
fn heck_march(){
    let Some((world,dir))=replay_setup()else{return};
    let rows=march_data(&dir,"march");assert_eq!(rows.len(),874);
    let mut routes=BTreeMap::<u32,march::Route>::new();let mut env=Theater::default();
    let mut failures=vec![];let(mut plans,mut orders)=(0,0);
    for r in rows{
        let f=r["f"].as_u64().unwrap()as u32;
        let id=r["s"].as_u64().unwrap()as u32;
        let s=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&world,&s,&[],[!0;4],0,vec![]);
        let h=s.houses.iter().find(|a|a.array_index==1).unwrap();let v=View::build(&snap,h);
        let opts=env.prepare(&v,&[h.self_]);
        let route=routes.entry(id).or_default();
        let team=from_value::<Vec<Ptr>>(r["team"].clone()).unwrap();
        let members:Vec<_>=team.iter().map(|p|snap.index[p]).collect();
        let gate:Pos=from_value(r["gate"].clone()).unwrap();
        let danger:Vec<_>=from_value::<Vec<(Ptr,(u32,Pos,f64,u32))>>(r["danger"].clone()).unwrap().into_iter().map(|(_,(_,p,r,_))|(p,r)).collect();
        route.stalled=from_value(r["stalled"].clone()).unwrap();
        let ok=route.find(&v,&env,&opts,&members,gate,r["arrival"].as_f64().unwrap(),&danger,&[],r["turning"].as_bool().unwrap());
        let expected=from_value::<Option<Vec<Pos>>>(r["path"].clone()).unwrap();
        let mask=from_value::<HashSet<Pos>>(r["blocked"].clone()).unwrap();
        if route.since==f{plans+=1;}
        if ok!=r["ready"]||route.since!=r["selected"]||route.path!=expected||route.forbidden!=mask{
            let a=route.path.as_deref().unwrap_or(&[]);let b=expected.as_deref().unwrap_or(&[]);
            failures.push(format!("route {id} {f} since {} vs {} path {} vs {} first {:?} mask {} vs {} diff {}",route.since,r["selected"],a.len(),b.len(),a.iter().zip(b).find(|(x,y)|x!=y),route.forbidden.len(),mask.len(),route.forbidden.symmetric_difference(&mask).count()));
        }
        if !ok||r["orders"].is_null(){continue}
        let goals=from_value::<Vec<(Ptr,Pos)>>(r["goals"].clone()).unwrap().into_iter().collect::<BTreeMap<_,_>>();
        if goals!=route.goals{failures.push(format!("prev goals {id} {f}"))}
        for u in members{
            let exp=super::super::fire::Exposure::new(&v,u);
            let step=route.follow(&v,u,&exp,true);
            let x=r["orders"].as_array().unwrap().iter().find(|x|x[0]==u.pointer_self).unwrap();
            orders+=1;
            if !matches_step(&step,x){failures.push(format!("step {id} {f} {} {step:?} vs {x}",u.pointer_self));}
        }
        if json!(route.done)!=r["reached"]{failures.push(format!("reached {id} {f}"))}
    }
    println!("routes {plans} orders {orders} mismatches {}",failures.len());
    for e in failures.iter().take(25){println!("{e}")}
    assert_eq!(failures.len(),0);assert_eq!(plans,74);assert_eq!(orders,2589);
}

#[test]
fn heck_assemble(){
    let Some((world,dir))=replay_setup()else{return};
    let rows=march_data(&dir,"assemble");assert_eq!(rows.len(),22);
    let mut meetings=BTreeMap::<u32,march::Assembly>::new();let mut env=Theater::default();
    let mut failures=vec![];let(mut plans,mut orders)=(0,0);
    let mut previous=None;
    for r in rows{
        let f=r["f"].as_u64().unwrap()as u32;
        let id=r["s"].as_u64().unwrap()as u32;
        let s=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&world,&s,&[],[!0;4],0,vec![]);
        let h=s.houses.iter().find(|a|a.array_index==1).unwrap();let v=View::build(&snap,h);
        env.prepare(&v,&[h.self_]);
        let meeting=meetings.entry(id).or_default();
        let team=from_value::<Vec<Ptr>>(r["team"].clone()).unwrap();
        let members:Vec<_>=team.iter().map(|p|snap.index[p]).collect();
        let all:Members=team.iter().map(|&p|(p,member(&v,snap.index[&p],&env.reach))).collect();
        // The observer records the inner retry first. Both calls return the same orders.
        if previous==Some((f,id)){continue}
        previous=Some((f,id));plans+=1;
        let out=meeting.gather(&v,env.revision,&members,&all,|_|true);
        let b=&r["after"];let best=b["best"].as_f64().unwrap();
        if json!(meeting.goal)!=b["goal"]||meeting.anchor!=b["anchor"]||meeting.two!=b["two"]||
            (meeting.best.unwrap_or_default()-best).abs()>1e-10||json!(meeting.failed)!=b["failed"]||
            json!(meeting.progress)!=b["progress"]||json!(meeting.since)!=b["start"]||
            json!(out.reinforcements)!=b["rear"]||json!((!out.launched.is_empty()).then_some(&out.launched))!=r["launched"]{
            failures.push(format!("state {id} {f} {meeting:?} {:?} vs {b}",out.launched));
        }
        if out.steps.len()!=r["orders"].as_array().unwrap().len(){failures.push(format!("count {id} {f}"))}
        for (p,step,_)in out.steps{
            let Some(x)=r["orders"].as_array().unwrap().iter().find(|x|x[0]==p)else{continue};
            orders+=1;
            if !matches_step(&step,x){failures.push(format!("step {id} {f} {p} {step:?} vs {x}"))}
        }
    }
    println!("assemblies {plans} orders {orders} mismatches {}",failures.len());
    for e in failures.iter().take(25){println!("{e}")}
    assert_eq!(failures.len(),0);assert_eq!(plans,20);assert_eq!(orders,54);
}

#[test]
fn direction23_mixed_assignments() {
    let Some(root)=std::env::var_os("NX_EVIDENCE") else {return};
    let file=std::fs::File::open(Path::new(&root).join("direction23-mixed.json.gz")).unwrap();
    let cases:Vec<Value>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    assert_eq!(cases.len(),1680);
    use super::campaign::Assignment;
    let mut failures=BTreeMap::new();
    let mut first=true;
    for c in &cases {
        let mut roster=Roster{next:from_value(c["next"].clone()).unwrap(),..Default::default()};
        for(p,u,f)in from_value::<Vec<(Ptr,u32,u32)>>(c["before"].clone()).unwrap(){roster.wait.insert((p,u),f);}
        for(id,target,gate,members,rear,launched,home,retreat,mode)in from_value::<Vec<(u32,Ptr,Pos,BTreeSet<Ptr>,BTreeSet<Ptr>,bool,bool,bool,String)>>(c["locked"].clone()).unwrap(){
            let task=match mode.as_str(){
                "field"=>Assignment::Field,"near"=>Assignment::Near,"far"=>Assignment::Far,"pressure"=>Assignment::Pressure,
                "direction"=>Assignment::Direction,_=>panic!("unknown task"),
            };
            let mut s=Squad{id,target,gate,members,rear,launched,home,retreat,..Default::default()};
            s.state.task=task;
            roster.squads.push(s);
        }
        let hover=from_value::<HashSet<Ptr>>(c["hover"].clone()).unwrap();
        let hgate=from_value::<HashSet<Pos>>(c["hgate"].clone()).unwrap();
        let mut all=Members::new();
        for(p,uid,at,cost,min,mobile)in from_value::<Vec<(Ptr,u32,Pos,i32,u32,bool)>>(c["all"].clone()).unwrap(){
            all.insert(p,Member{uid,at,cost,min:Minimum::Count(min),mobile,hover:hover.contains(&p)});
        }
        let mut opts=vec![];
        for(gate,target,value,defense)in from_value::<Vec<(Pos,Ptr,i64,i64)>>(c["choices"].clone()).unwrap(){
            opts.push(Objective{gate,target,value,defense,guards:None,hover:hgate.contains(&gate)});
        }
        let (assembly,encounter,wait)=from_value(c["settings"].clone()).unwrap();
        let frame=from_value(c["f"].clone()).unwrap();
        let ctx=Batch{frame,assembly,encounter,wait,detour:c["detour"]==true,members:&all,options:&opts};
        let paths=from_value::<HashSet<(Ptr,Pos)>>(c["paths"].clone()).unwrap();
        let contacts=from_value::<HashSet<(Ptr,Ptr)>>(c["contacts"].clone()).unwrap();
        let left=roster.allocate(&ctx,from_value(c["pool"].clone()).unwrap(),|p,t|match t{
            To::Gate(g)=>paths.contains(&(p,g)),To::Peer(q)=>contacts.contains(&(p,q))
        },|_,_|true);
        let actual=roster.squads.iter().map(|s|(s.id,s.target,s.gate,&s.members,&s.rear,s.launched,s.home,s.retreat,
            format!("{:?}",s.state.task).to_lowercase())).collect::<Vec<_>>();
        let waiting=roster.wait.iter().map(|(&(p,u),&f)|(p,u,f)).collect::<Vec<_>>();
        if json!(actual)!=c["result"] || json!(left)!=c["remaining"] || json!(waiting)!=c["after"] || roster.next!=c["end"] {
            if first {
                eprintln!("first {} {} {} at {} expected {} {} actual {} {}",c["origin"],c["name"],c["scenario"],frame,c["result"],c["remaining"],json!(actual),json!(left));
                first=false;
            }
            *failures.entry(c["scenario"].as_str().unwrap()).or_insert(0usize)+=1;
        }
    }
    eprintln!("mixed roster {} cases {} differences {:?}",cases.len(),failures.values().sum::<usize>(),failures);
    assert!(failures.is_empty());
}

#[test]
fn front23_geography_ratings_and_cache() {
    let Some((mut world,dir))=replay_setup() else {return};
    for (source,published) in [("front23-geography.json.gz",false),("front23-published.json.gz",true)] {
    let input=std::fs::File::open(dir.parent().unwrap().join(source)).unwrap();
    let scenarios:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(input)).unwrap();
    assert_eq!(scenarios.len(),36);
    let mut count=[0;5];let mut diff=BTreeMap::new();
    for series in scenarios {
        let kind=series[0]["kind"].as_i64().unwrap();
        let q=NavalMapQuery{cells:(0..75).flat_map(|x|(0..60).map(move|y|{
            let barrier=matches!(x,32|33) && y<45 && kind!=0;
            let pass=(kind==2 && matches!(y,22|23)) || (kind==3 && matches!(y,7|8|30|31));
            let land=y<45 && (!barrier || pass || (kind==5 && y==17));
            let water=y>=45 || (barrier && !pass && matches!(kind,1|2|3));
            NavalTerrainCell{x,y,land,water,land_edges:if kind==5&&x==32&&y==17{0}else{255},transport_edges:255,..Default::default()}
        })).collect(),..Default::default()};
        world.nav=Nav::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&q).unwrap();
        world.ground=ground::Ground::new(&q,&world.nav);
        world.seas=sea::Seas::new(&q);
        let mut env=Theater::default();
        for row in series {
            let s=campaign::fixtures::state(&mut world,&row);
            world.trees=from_value(row["trees"].clone()).unwrap();
            for (k,field) in [("BaseRadius","base"),("DirectionSupport","support"),("EncounterRadius","reach")] {
                world.cfg.tactical.get_mut("Maneuver").unwrap().insert(k.into(),row[field].to_string());
            }
            let intel=Default::default();
            let snap=Snap::new(&intel,&world,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let owners:Vec<Ptr>=from_value(row["owners"].clone()).unwrap();
            let before=env.revision;
            env.prepare(&v,&owners);
            assert_eq!(env.revision,before+u64::from(row["step"]!=1));
            let stamp=env.revision;
            env.water(&v,&owners);
            env.prepare(&v,&owners);
            assert_eq!(stamp,env.revision);
            assert!(env.hover.is_some());
            let mut local=Theater::default();
            let env=if published {
                &mut env
            } else {
                // The reference's unpublished fixtures use search parents for
                // both domains. Keep this separate from live land navigation.
                let targets=v.enemy.iter().copied().filter(|o|o.object_type==6&&!ignored(world.name(o))).collect();
                let bases:Vec<_>=s.objects.iter().filter(|o|o.object_type==6&&owners.contains(&o.pointer_house)&&!ignored(world.name(o))).collect();
                let factories:Vec<_>=bases.iter().copied().filter(|o|matches!(world.name(o),"GAWEAP"|"NAWEAP"|"YAWEAP"|"GACNST"|"NACNST"|"YACNST")).collect();
                local.land=fronts::Map::land(&v,true).geometry_with_paths(&v,targets,if factories.is_empty(){bases}else{factories},false);
                &mut local
            };
            let score=env.water(&v,&owners);
            let water=env.hover.as_ref().unwrap();
            count[0]+=1;count[1]+=env.land.fronts.len();count[2]+=water.fronts.len();
            count[3]+=env.land.inner.len();count[4]+=water.inner.len();
            let record=|label:&str,detail:String,errs:&mut BTreeMap<String,usize>|{
                let n=errs.entry(label.to_owned()).or_default();
                if *n<2{eprintln!("{label} terrain {kind} layout {} step {} {detail}",row["combo"],row["step"]);}
                *n+=1;
            };
            for (a,which,inside) in [(&env.land,"land","inner"),(water,"extra","hoverinner")] {
                let expected:HashSet<Pos>=from_value(row[inside].clone()).unwrap();
                if expected!=a.inner {
                    record(inside,format!("expected {} got {} missing {:?} extra {:?}",expected.len(),a.inner.len(),
                        expected.difference(&a.inner).take(2).collect::<Vec<_>>(),a.inner.difference(&expected).take(2).collect::<Vec<_>>()),&mut diff);
                }
                let fronts=row[which].as_array().unwrap();
                if fronts.len()!=a.fronts.len(){
                    record(which,format!("{} expected {} actual",fronts.len(),a.fronts.len()),&mut diff);
                }
                for (f,e) in a.fronts.iter().zip(fronts){
                    for (field,t) in [("gate",json!(f.gate)),("primary",json!(f.primary)),("sites",json!(f.sites)),
                            ("samples",json!(f.samples)),("line",json!(f.line))] {
                        if t!=e[field]{record(field,format!("expected {} actual {}",e[field],t),&mut diff);}
                    }
                    if (f.arrival-e["arrival"].as_f64().unwrap()).abs()>1e-10{
                        record("arrival",format!("{} vs {}",e["arrival"],f.arrival),&mut diff);
                    }
                }
            }
            let opts=score.iter().map(|o|(o.gate,o.target,o.value,o.defense,o.guards,o.hover)).collect::<Vec<_>>();
            let expected:Vec<(Pos,Ptr,i64,i64,Option<Vector>,bool)>=from_value(row["opts"].clone()).unwrap();
            if opts!=expected{record("score",format!("expected {expected:?} actual {opts:?}"),&mut diff);}
        }
    }
    eprintln!("{source} fronts {count:?} errors {diff:?}");
    assert_eq!(count[0],288);
    assert!(diff.is_empty());
    }
}
