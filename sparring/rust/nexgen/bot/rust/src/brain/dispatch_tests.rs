use super::*;
use super::super::super::tests::{march_data,replay_setup};
use serde_json::{Value,json,from_value};
use prost::Message;
fn read<T:serde::de::DeserializeOwned>(v:&Value)->T{from_value(v.clone()).unwrap_or_else(|e|panic!("{e}: {v}"))}
fn values(v:&Value)->&[Value]{v.as_array().unwrap()}
fn close(a:&Value,b:&Value)->bool{
    if let(Some(x),Some(y))=(a.as_array(),b.as_array()){
        x.len()==y.len()&&x.iter().zip(y).all(|(a,b)|close(a,b))
    }else if let (Some(x),Some(y))=(a.as_f64(),b.as_f64()){(x-y).abs()<1e-8}else{a==b}
}
fn params(q:&Probe)->Value{
    json!([q.unit,q.unique_id,q.owner,q.target,q.target_id,q.goal.map(|p|(p.x,p.y)),q.stop_cells,q.max_cells])
}
fn request_data(q:&Query)->Value{
    let all=|probes:&[Probe]|probes.iter().map(params).collect::<Vec<_>>();
    json!([all(&q.probes),q.initial_recovery.iter().map(|r|(r.primary_index,all(&r.probes),all(&r.following))).collect::<Vec<_>>()])
}
fn answer(queries:&[Probe],replies:&Value)->Vec<Probe>{
    assert_eq!(queries.len(),values(replies).len());
    queries.iter().zip(values(replies)).map(|(q,r)|Probe{unit:q.unit,unique_id:q.unique_id,target:q.target,
        valid:read(&r[0]),reachable:read(&r[1]),search_exhausted:read(&r[2]),can_attack:read(&r[3]),in_range:read(&r[4]),can_crush:read(&r[5]),
        waypoint:read::<Option<Pos>>(&r[6]).map(coords),distance_cells:read(&r[7]),..Default::default()}).collect()
}
struct Check<'a>{row:&'a Value,queries:Vec<&'a Value>,n:usize,pairs:usize,alternate:usize,variance:usize}
impl Native for Check<'_>{
    fn hold_marker(&self)->bool{true}
    fn query(&mut self,q:Query)->Result<Query>{
        let request=request_data(&q);
        let f:u32=read(&self.row["f"]);
        let index=self.queries.iter().position(|r|close(&request,&r[0])).unwrap_or_else(||{
            panic!("f{f} request mismatch at {}. Rust {request}, expected {}",self.n,self.queries.first().map_or(&Value::Null,|r|&r[0]))
        });
        self.variance+=usize::from(index!=0);
        let result=&self.queries.remove(index)[1];
        let mut reply=Query{version:1,frame:f,probes:answer(&q.probes,&result[0]),..Default::default()};
        for b in values(&result[1]){
            let primary_index=read(&b[0]);
            let original=q.initial_recovery.iter().find(|g|g.primary_index==primary_index).unwrap();
            self.alternate+=1;
            reply.initial_recovery.push(ManeuverInitialRecovery{primary_index,probes:answer(&original.probes,&b[1]),
                following:if values(&b[2]).is_empty(){vec![]}else{answer(&original.following,&b[2])}});
        }
        Ok(reply)
    }
    fn pair(&mut self,a:Query,b:Query)->Result<(Query,Query)>{self.pairs+=1;Ok((self.query(a)?,self.query(b)?))}
    fn write(&mut self,q:Order,reason:&str)->bool{
        let expected=&self.row["orders"][self.n];
        let got=json!([q.actor,q.heap,q.kind,(q.x!=0||q.y!=0).then_some((q.x,q.y)),q.target,q.flag,q.z==0x484f4c44]);
        assert_eq!(Some(values(&got)),expected.as_array().map(|a|&a[..7]),"f{} order {} {reason}",self.row["f"],self.n);
        self.n+=1;read(&expected[7])
    }
}
fn replay(name:&str){
    let Some((mut world,dir))=crate::brain::directions::tests::recorded_setup()else{return};
    let rows=march_data(&dir,name);let mut dispatch=Dispatch::default();
    let mut planner=Director::default();let mut exits=crate::brain::clearance::Exits::default();
    let mut tally=[0usize;8];
    let dogs=(name=="execution1").then(||march_data(dir.parent().unwrap(),"dog26-denied"));
    if let Some(ref trace)=dogs { assert_eq!(trace.len(),rows.len()); }
    for r in &rows{
        let f:u32=read(&r["f"]);
        let state=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
        if name=="window"{
            println!("window f{f} depth={} zones={}",r["depth"],r["zones"]);
            planner=Director::default();dispatch=Dispatch::default();exits=Default::default();
            world.rad_frame=f;world.radiation=read::<Vec<(i32,i32,f64,i32,i32)>>(&r["zones"]).into_iter().enumerate().map(|(i,(x,y,radius,level,frames_left))|
                ManeuverRadiationSite{x,y,radius,level,frames_left,pointer:i as u32+1,unique_id:i as u32+200}).collect();
        }
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);snap.troops=crate::brain::units::Groups::upper_bound(&state);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let mut plan=Plan::default();exits.inspect(&v,&mut plan,&HashMap::new(),&Default::default());
        let mut io=Check{row:r,queries:values(&r["queries"]).iter().collect(),n:0,pairs:0,alternate:0,variance:0};
        if name.starts_with("complete")||name=="window"{
            let mut cmd=planner.start(&v,&[h.self_],&HashSet::new(),&HashMap::new(),&exits,&plan.legs).unwrap();
            loop{
                cmd.orders.retain(|p,_|plan.committed.insert(*p));
                dispatch.submit(&v,&mut planner,&mut io,cmd,&HashSet::new()).unwrap();
                if !planner.waiting(){break}
                cmd=planner.resume(&v).unwrap();
            }
        }else{
            let commands=planner.plan(&v,&[h.self_],&HashSet::new(),&HashMap::new(),&exits,&plan.legs).unwrap();
            dispatch.consume(&v,&mut planner,&mut io,commands,&HashSet::new(),false).unwrap();
        }
        if let Some(ref trace)=dogs {
            let expected=&trace[tally[0]];
            assert_eq!(expected[0],f);
            assert_eq!(planner.dog_trace(),expected[1],"f{f} dog rejections");
        }
        assert_eq!(io.n,values(&r["orders"]).len(),"f{f} outputs");
        assert_eq!(dispatch.routes.len(),values(&r["routes"]).len(),"f{f} routes");
        for x in values(&r["routes"]){
            let id=read(&x[0]);let route=dispatch.routes[&id];
            let kind=match route.kind{Move=>"move",Crush=>"crush",AttackMove=>"attack_move",Pressure=>"pressure_move",_=>panic!()};
            let got=json!([id,route.uid,kind,route.goal,route.stop,route.max,route.actual,route.frame]);
            assert!(close(&got,x),"f{f} route {got} vs {x}");
        }
        let mut aims:Vec<_>=dispatch.aims.iter().collect();aims.sort_unstable();
        assert_eq!(json!(aims),r["aims"],"f{f} aims");
        tally[0]+=1;tally[1]+=values(&r["queries"]).len();tally[2]+=io.pairs;tally[3]+=io.n;
        tally[4]+=dispatch.routes.len();tally[5]+=io.alternate;tally[6]+=io.queries.len();tally[7]+=io.variance;
    }
    println!("{name} frames, requests, pairs, writes, routes, initial, extra, reorder {tally:?}");
    assert_eq!(&tally[6..],&[0,0]);
}
#[test]
fn heck_window(){replay("window");}
#[test]
fn heck_delivery(){replay("execution0");}
#[test]
fn heck_denials(){replay("execution1");}

#[test]
fn heck_full_delivery(){replay("complete0");}
#[test]
fn heck_full_denials(){replay("complete1");}

struct Allied<'a>{
    seat:i32,
    actors:HashMap<i32,u32>,
    owners:HashMap<Ptr,i32>,
    inner:Check<'a>,
}
impl Native for Allied<'_>{
    fn seat(&mut self,id:i32,owner:u32){assert_eq!(self.actors[&id],owner);self.seat=id;}
    fn hold_marker(&self)->bool{true}
    fn query(&mut self,q:Query)->Result<Query>{
        for p in &q.probes{assert_eq!(self.owners[&p.unit],self.seat);}
        self.inner.query(q)
    }
    fn write(&mut self,q:Order,reason:&str)->bool{
        assert_eq!(q.seat,self.seat);assert_eq!(q.seat,self.owners[&q.actor]);
        self.inner.write(q,reason)
    }
}
fn team(name:&str){
    let Some((mut world,dir))=crate::brain::directions::tests::recorded_setup()else{return};
    crate::brain::directions::tests::before_nest_column(&mut world);
    let rows=march_data(&dir,name);let mut brains=Vec::<Brain>::new();
    let mut tally=[0;6];
    for r in &rows{
        let f:u32=read(&r["f"]);
        let state=GameState::decode(&*std::fs::read(dir.join(format!("allied/{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);snap.troops=crate::brain::units::Groups::upper_bound(&state);
        let groups:Vec<_>=[1,4].into_iter().map(|i|state.houses.iter().find(|h|h.array_index==i).unwrap()).collect();
        if brains.is_empty(){brains=groups.iter().map(|h|Brain::new(h.array_index,h.self_)).collect();}
        let ptrs:Vec<_>=groups.iter().map(|h|h.self_).collect();
        snap.allies.ready=true;snap.allies.teams=vec![ptrs.clone()];
        let mut plans:Vec<_>=brains.iter_mut().zip(&groups).map(|(b,h)|{
            // The oracle explicitly invokes _update on consecutive captures, including one-frame gaps.
            b.timers.remove(&(15,0));
            let v=View::build(&snap,h);let mut p=Plan::default();b.tactics(&v,&mut p,&ptrs);
            assert_eq!(p.peers,ptrs,"{f}");
            (p,0)
        }).collect();
        Brain::plan_teams(&mut brains,&snap,&mut plans);
        assert!(plans[1].0.maneuver.is_none());
        assert!(plans[0].0.maneuver.is_some(),"{:?}",plans[0].0.maneuver_error);
        let inner=Check{row:r,queries:values(&r["queries"]).iter().collect(),n:0,pairs:0,alternate:0,variance:0};
        let owners=state.objects.iter().filter_map(|u|groups.iter().find(|h|h.self_==u.pointer_house).map(|h|(u.pointer_self,h.array_index))).collect();
        let mut io=Allied{seat:0,inner,owners,actors:groups.iter().map(|h|(h.array_index,h.self_)).collect()};
        Brain::finish_tactics(&mut brains,&snap,&mut plans,&mut (),|_|None,|_,bs,j,p|Brain::maneuvers(bs,j,&snap,p,&mut io,false)).unwrap();
        let squads=json!(brains[0].director.roster.squads.iter().map(|s|(s.id,s.target,&s.members)).collect::<Vec<_>>());
        assert_eq!(&squads,&r["squads"],"f{f} squads");
        Brain::maneuvers(&mut brains,0,&snap,&mut plans[0].0,&mut io,false).unwrap();
        let check=io.inner;
        assert_eq!(check.n,values(&r["orders"]).len(),"f{f} outputs");
        assert!(check.queries.is_empty(),"f{f} queries");
        let mut routes=vec![];let mut aims=vec![];
        for b in &brains{
            let mut keys:Vec<_>=b.dispatch.routes.keys().copied().collect();keys.sort_unstable();
            for p in keys{
                assert_eq!(io.owners[&p],b.id);let a=b.dispatch.routes[&p];
                let k=match a.kind{Move=>"move",Crush=>"crush",AttackMove=>"attack_move",Pressure=>"pressure_move",_=>panic!()};
                routes.push(json!([p,a.uid,k,a.goal,a.stop,a.max,a.actual,a.frame]));
            }
            let mut entries:Vec<_>=b.dispatch.aims.iter().collect();entries.sort_unstable();aims.extend(entries);
        }
        assert!(close(&json!(routes),&r["routes"]),"f{f} routes {} vs {}",json!(routes),r["routes"]);
        assert_eq!(json!(aims),r["aims"],"f{f} aims");
        tally[0]+=1;tally[1]+=values(&r["queries"]).len();tally[2]+=check.n;tally[3]+=routes.len();tally[4]+=aims.len();tally[5]+=check.variance;
    }
    println!("{name} frames, queries, writes, routes, aims, reorder {tally:?}");assert_eq!(tally[5],0);
}
#[test]
fn heck_allied(){team("allied0");}
#[test]
fn heck_allied_denials(){team("allied1");}

#[test]
fn selected_targets_keep_and_recover(){
    use crate::brain::directions::campaign::coordination::tests::{state,map};
    use crate::brain::directions::campaign::desolator::tests::fixture;
    struct Out{written:Vec<Order>}
    impl Native for Out{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            q.version=1;
            for probe in &mut q.probes{probe.valid=true;probe.can_attack=true;probe.in_range=false}
            Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{self.written.push(o);true}
    }
    let Some((mut w,dir))=crate::brain::directions::tests::replay_setup()else{return};
    map(&mut w,false);
    let file=std::fs::File::open(dir.parent().unwrap().join("target-inputs.json.gz")).unwrap();
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    for seq in cases.iter().filter(|r|r[0]["role"]=="HUANGGUA"){
        let mut dispatch=Dispatch::default();let mut d=Director::default();let mut io=Out{written:vec![]};
        for (j,r)in seq.iter().take(4).enumerate(){
            let s=state(&mut w,r);
            let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
            let cmds=d.plan(&v,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
            dispatch.submit(&v,&mut d,&mut io,cmds,&Default::default()).unwrap();
            assert_eq!(io.written.len(),[1,1,2,3][j],"frame {}",v.f);
            let o=io.written.last().unwrap();
            let target=read::<u32>(&r["expected"][2]);
            assert_eq!(o.kind,0x7b);assert_eq!(o.target,target);assert_eq!(o.flag,snap.index[&target].unique_id);
        }
    }
}

#[test]
fn dog26_original_native_rejection(){
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    struct Reject(Vec<Order>,usize);
    impl Native for Reject{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            q.version=1;
            for p in &mut q.probes{p.valid=true;p.reachable=false;self.1+=1;}
            Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{self.0.push(o);true}
    }
    let Some((mut w,dir))=replay_setup()else{return};
    let data:Value=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("dog26-original.json")).unwrap()).unwrap();
    map(&mut w,false);
    let s=state(&mut w,&super::super::escort::original_fixture(&data["595"]));
    let intel=crate::special::Intel::default();
    let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
    let mut d=Director::default();
    let mut io=Reject(vec![],0);let mut actions=Actions::new();
    let u=snap.index[&102];let target=(5248.,2688.);
    let mut action=super::super::escort::moving(u,target,0,"DOGTANK:screen");
    // The original fixture sends pressure_move. Convert the infantry move as the planner does.
    action.limit(u,target,true);
    assert_eq!(action.kind(),Kind::Pressure);
    actions.insert(102,action);
    Dispatch::default().execute(&v,&mut d,&mut io,actions,&Default::default()).unwrap();
    assert!(io.1>0);
    assert_eq!(d.dog_trace()[0][5],json!([[[20,10],30]]));
    assert_eq!(io.0.last().unwrap().kind,0x7a);
    assert_eq!(json!(io.0.iter().map(|o|o.kind).collect::<Vec<_>>()),data["595"]["sent"]);
    eprintln!("original 595 native rejected, failed slot 20,10, hold 122");
}

#[test]
fn jet_enter_own_pad_even_with_attack_disallowed(){
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    struct Return(Vec<Order>);
    impl Native for Return{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            for check in &mut q.probes{check.valid=true;check.can_attack=false;}
            q.version=1;Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{self.0.push(o);true}
    }
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let file=std::fs::File::open(dir.parent().unwrap().join("jets.json.gz")).unwrap();
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let seq=cases.iter().find(|s|s[0]["case"]=="test_abort_unsafe_flight_not_empty_return").unwrap();
    let mut dispatch=Dispatch::default();let mut d=Director::default();let mut io=Return(vec![]);
    for (i,r)in seq.iter().enumerate(){
        let mut s=state(&mut w,r);s.houses[0].faction=read(&r["nation"]);
        let intel=crate::special::Intel::default();
        let mut snap=fixture(&intel,&w,&s);snap.ammo=read(&r["ammo"]);
        let v=View::build(&snap,&s.houses[0]);
        let cmds=d.plan(&v,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
        if i==1{assert!(cmds.orders.is_empty());}
        dispatch.submit(&v,&mut d,&mut io,cmds,&Default::default()).unwrap();
        assert_eq!(io.0.len(),1);
        assert_eq!((io.0[0].kind,io.0[0].target,io.0[0].flag),(7,100,snap.index[&100].unique_id));
    }
}

#[test]
fn rotor_idle_route_and_native_offsets(){
    use crate::brain::directions::campaign::coordination::tests::{state,map};
    use crate::brain::directions::campaign::desolator::tests::fixture;
    struct Capture{writes:Vec<Order>,queries:usize}
    impl Native for Capture{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            q.version=1;
            self.queries+=q.probes.len();
            for a in &mut q.probes{a.valid=true;a.reachable=true;a.waypoint=a.goal;}
            Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{self.writes.push(o);true}
    }
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    for (reg,off,steps) in [("SCHP",0,25),("SCHP",1,26),("HTNK",1,2)]{
        let mut io=Capture{writes:vec![],queries:0};
        let mut d=Director::default();let mut dispatch=Dispatch::default();
        let air=reg=="SCHP";
        let k=if air{3}else{1};
        let goal=(25*256+128+4096,20*256+128);
        for i in 0..steps{
            let row=json!({"houses":[[1,1,false,0],[2,2,false,0]],"frame":30+i*6,
                "units":[[111,1234,1,reg,k,25*256+128+i*64,goal.1,100,1000,if i==0{5}else{2},0,false,false]]});
            let mut s=state(&mut w,&row);
            if i>0{s.objects[0].destination=Some(coords((goal.0-256*if i==25{3}else{off},goal.1+256*if air{off}else{0})));}
            let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
            let a=Action::direct(Purpose::Advance,Step::Move{goal,stop:0.,max:0.,exact:false,alternatives:vec![]},0,
                if air{"WUZHI:air attack"}else{"T1TANK:advance"});
            let mut cmd=Commands::default();cmd.orders.insert(111,a);
            dispatch.submit(&v,&mut d,&mut io,cmd,&Default::default()).unwrap();
            let n=if i==25||(!air&&i==1){2}else{1};
            assert_eq!(io.writes.len(),n,"{reg} off {off} at {i}");
            assert_eq!(io.queries,n,"{reg} off {off} at {i}");
            assert_eq!(io.writes.last().unwrap().kind,0x77);
        }
    }
}

#[test]
fn rotor_early_acceptance_and_retry(){
    use crate::brain::directions::campaign::coordination::tests::{state,map};
    use crate::brain::directions::campaign::desolator::tests::fixture;
    struct Queue{count:usize,miss:bool,last:Option<Pos>,kind:i32}
    impl Native for Queue{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            q.version=1;
            for a in &mut q.probes{a.valid=true;a.reachable=true;a.waypoint=a.goal;a.can_attack=true;}
            Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{
            assert_eq!((o.actor,o.kind),(100,self.kind));
            self.count+=1;self.last=Some((o.x,o.y));!self.miss||self.count>1
        }
    }
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    w.cfg.tactical.get_mut("Arabs").unwrap().insert("SCHP".into(),"WUZHI,3".into());
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(
        std::fs::File::open(dir.parent().unwrap().join("rotor.json.gz")).unwrap())).unwrap();
    let row=&cases.iter().find(|seq|seq[0]["case"]=="test_new_aa_can_interrupt_committed_escape").unwrap()[0];
    let mixed:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(
        std::fs::File::open(dir.parent().unwrap().join("combined.json.gz")).unwrap())).unwrap();
    let body=&mixed.iter().find(|seq|seq[0]["case"]=="rush"&&seq[0]["mode"]=="off").unwrap()[0];
    for (r,kind,reason)in [(row,0x77,"WUZHI:avoid AA"),(body,2,"FUSHE:avoid")]{
    let mut s=state(&mut w,r);
    if r["case"]=="rush"{s.objects[0].immune_radiation=true;}
    let intel=crate::special::Intel::default();
    let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
    for miss in [false,true]{
        let mut io=Queue{count:0,miss,last:None,kind};
        let mut d=Director::default();let mut dispatch=Dispatch::default();
        let mut cmd=d.start(&v,&[1],&HashSet::new(),&Default::default(),&Default::default(),&[]).unwrap();
        assert!(d.waiting()&&d.preview());
        assert_eq!(cmd.orders[&100].reason,reason);
        let goal=cmd.orders[&100].goal().unwrap();
        loop{
            dispatch.submit(&v,&mut d,&mut io,cmd,&HashSet::new()).unwrap();
            if !d.waiting(){break}
            cmd=d.resume(&v).unwrap();
        }
        assert_eq!(io.count,1+usize::from(miss));
        assert_eq!(io.last,Some(coordinates(goal)));
    }
    }
}

#[test]
fn zeppelin_guard_tree_is_not_a_building(){
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    struct Out(Vec<Order>);
    impl Native for Out{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            q.version=1;
            for r in &mut q.probes{
                assert_eq!((r.target,r.target_id),(4321,7321));
                r.valid=true;r.can_attack=true;r.in_range=true;
            }
            Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{self.0.push(o);true}
    }
    let Some((mut w,dir))=replay_setup()else{return};
    map(&mut w,false);
    let file=std::fs::File::open(dir.parent().unwrap().join("target-inputs.json.gz")).unwrap();
    let cases:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let seq=cases.iter().find(|r|r[0]["role"]=="HUANGGUA").unwrap();
    let mut s=state(&mut w,&seq[0]);
    s.objects.retain(|u|u.pointer_house==s.houses[0].self_);
    let p=s.objects[0].pointer_self;
    w.tree_objects.push(ManeuverTree{pointer:4321,unique_id:7321,..Default::default()});
    let intel=crate::special::Intel::default();
    let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
    let action=Action::direct(Purpose::Tree,Step::Attack,4321,"HUANGGUA:clear tree");
    let cmds=Commands{early:vec![],orders:[(p,action)].into(),owned:Default::default()};
    let mut out=Out(vec![]);
    Dispatch::default().submit(&v,&mut Director::default(),&mut out,cmds,&Default::default()).unwrap();
    assert_eq!(out.0.len(),1);
    assert_eq!((out.0[0].kind,out.0[0].target,out.0[0].flag),(1,4321,7321));
}


#[test]
fn external_order_forgets_previous_progress_and_keeps_other_actors() {
    let mut d=Dispatch{frame:33,..Default::default()};
    d.progress.insert(12,(13,(0,0),1));
    d.progress.insert(14,(15,(0,0),1));
    d.aims.insert(12,(41,42));
    d.aims.insert(14,(43,44));
    assert_eq!(d.external_order(12,25),183);
    assert!(!d.progress.contains_key(&12)&&!d.aims.contains_key(&12));
    assert!(d.progress.contains_key(&14)&&d.aims.contains_key(&14));
    assert_eq!(d.external_order(12,40),190);
}


// NativeControlExecution. The shooter and its path have distinct lifetimes.
// A rejected write must leave the outstanding aim available for a later retry.
#[test]
fn moving_aim_reject_clear_and_refresh(){
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    struct Driver { allow:bool, refuse_move:bool, accepted:Vec<Order>, attempts:Vec<Order> }
    impl Native for Driver {
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            q.version=1;
            for a in &mut q.probes {
                a.valid=true;a.can_attack=self.allow&&a.target!=0;
                a.in_range=a.target!=0;a.reachable=true;a.waypoint=a.goal;
            }
            Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{
            self.attempts.push(o.clone());
            if self.refuse_move&&o.kind==0x77 { self.refuse_move=false;return false; }
            self.accepted.push(o);true
        }
    }
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let init=25*256+128;
    let y=20*256+128;
    let goal=(init-4096,y);
    for rejected in [false,true] {
        let mut io=Driver{allow:true,refuse_move:false,accepted:vec![],attempts:vec![]};
        let mut ctx=Director::default();let mut dispatch=Dispatch::default();
        for i in 0..if rejected{3}else{4}{
            let mut row=json!({"houses":[[1,1,false,0],[2,2,false,0]],"frame":30+i.min(1)*6,
                "units":[[111,1234,1,"HTNK",1,init-64*i.min(1),y,400,900,if i==0{5}else{2},if i==0{0}else{222},false,false]]});
            let enemy=if i<2{222}else if rejected{333}else{0};
            if enemy!=0{row["units"].as_array_mut().unwrap().push(json!([enemy,3000+enemy,2,"HTNK",1,init+512,y,400,900,5,0,false,false]));}
            let mut s=state(&mut w,&row);
            s.objects[0].opportunity_fire=true;
            if i>0{s.objects[0].destination=Some(coords(goal));}
            let intel=crate::special::Intel::default();
            let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
            let mut a=Action::direct(Purpose::Withdrawal,Step::Move{goal,stop:0.,max:0.,exact:false,alternatives:vec![]},enemy,"T1TANK:retreat");
            a.safety=true;
            let mut cmd=Commands::default();cmd.orders.insert(111,a);
            io.refuse_move=i==2&&!rejected;
            io.allow=i<2;
            dispatch.submit(&v,&mut ctx,&mut io,cmd,&Default::default()).unwrap();
            let kept=i<2||(!rejected&&i==2);
            assert_eq!(dispatch.aims.get(&111).copied(),kept.then_some((222,3222)),"step {i}, rejected {rejected}");
            assert_eq!(io.accepted.iter().map(|o|o.kind).collect::<Vec<_>>(),
                if kept{vec![0x77,0x7e]}else{vec![0x77,0x7e,0x77]});
            assert_eq!((io.accepted[1].target,io.accepted[1].flag),(222,3222));
        }
        assert_eq!(io.attempts.len(),if rejected{3}else{4});
        for o in &io.attempts { if o.kind==0x77 {assert_eq!((o.x,o.y),goal);} }
    }
}

#[test]
fn failed_retreat_reports_the_actual_followup(){
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    #[derive(Default)]
    struct Recovery{causes:Vec<String>,orders:Vec<Order>,allow:bool,queries:usize}
    impl Native for Recovery{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            self.queries+=1;
            q.version=1;
            for (j,p) in q.probes.iter_mut().enumerate(){
                p.valid=true;
                p.reachable=self.queries>1;
                p.waypoint=if j==0{Some(coords((2688,2688)))}else{p.goal};
            }
            Ok(q)
        }
        fn reject(&mut self,_:&Object,_:&str,cause:&str,_:Option<Pos>){self.causes.push(cause.to_owned());}
        fn write(&mut self,q:Order,_:&str)->bool{self.orders.push(q);self.allow}
    }
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let s=state(&mut w,&json!({"houses":[[1,1,false,0],[2,2,false,0]],"frame":30,
        "units":[[100,1100,1,"HTNK",1,2688,2688,400,900,1,101,false,false],[101,1101,2,"HTNK",1,3968,2688,400,900,5,0,false,false]]}));
    let intel=crate::special::Intel::default();
    let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
    for n in 0..=2{
        for allow in [true,false]{
            let mut io=Recovery{allow,..Default::default()};
            let mut ctx=Director::default();let mut dispatch=Dispatch::default();
            let alternatives=vec![(2432,2688),(2176,2688)][..n].to_vec();
            let mut a=Action::direct(Purpose::Withdrawal,Step::Move{goal:(640,2688),stop:0.,max:0.,exact:false,alternatives},0,"T1TANK:retreat");
            a.safety=true;
            let mut cmd=Commands::default();cmd.orders.insert(100,a);
            dispatch.submit(&v,&mut ctx,&mut io,cmd,&Default::default()).unwrap();
            let mut expected=vec!["no route",if n==2{"escape rerouted"}else{"unsafe advance cancelled"}];
            if !allow{expected.push("queue or route unavailable");}
            assert_eq!(io.causes,expected);
            assert_eq!(io.orders.len(),1);
            let o=io.orders[0];
            assert_eq!((o.actor,o.heap,o.kind),(100,1100,0x77));
            assert_eq!((o.x,o.y,o.z),if n==2{(2176,2688,0)}else{(2688,2688,0x484f4c44)});
            assert_eq!(dispatch.sent.contains_key(&100),allow);
            assert_eq!(dispatch.routes.contains_key(&100),allow&&n==2);
        }
    }
}

#[test]
fn jj23_sentry_and_pressure_refresh(){
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    #[derive(Default)]
    struct Record{batches:Vec<usize>,lookups:Vec<bool>,out:Vec<Order>,blocked:bool,refuse:bool,attack:bool}
    impl Native for Record{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            self.batches.push(q.probes.len());q.version=1;
            for a in &mut q.probes{
                self.lookups.push(a.goal.is_some());
                a.valid=true;a.reachable=!self.blocked;a.waypoint=a.goal;
                a.can_attack=self.attack&&a.target!=0;a.in_range=a.can_attack;
            }
            Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{self.out.push(o);!self.refuse}
    }
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let goal=(25*256+128,20*256+128);
    let mut issue=|f:u32,num:u32,phase:i32,march:bool,target:Ptr,disp:&mut Dispatch,d:&mut Director,io:&mut Record|{
        let mut units=vec![];let mut cmd=Commands::default();
        for i in 0..num{
            let id=111+i;
            let start=21*256+128+if phase==2 {128}else{0};
            units.push(json!([id,1000+id,1,"E2",1,start+(i%10)*256,goal.1+(i/10)as i32*256,100,100,phase,0,false,false]));
            let mut a=if march{
                Action::direct(Purpose::Advance,Step::Move{goal,stop:0.,max:18.,exact:false,alternatives:vec![]},target,"JJ:advance march")
            }else{Action::direct(Purpose::Guard,Step::Hold,target,"JJ:wait")};
            a.limits.pressure=march;a.limits.sentry=!march;
            cmd.orders.insert(id,a);
        }
        if target!=0{units.push(json!([target,2700,2,"E2",1,22*256+128,20*256+128,100,100,5,0,false,false]));}
        let row=json!({"houses":[[1,1,false,0],[2,2,false,0]],"frame":f,"units":units});
        let mut s=state(&mut w,&row);
        if phase==2{s.objects[0].destination=Some(coords(goal));}
        let intel=crate::special::Intel::default();let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
        disp.submit(&v,d,io,cmd,&Default::default()).unwrap();
    };
    let mut disp=Dispatch::default();let mut director=Director::default();let mut io=Record::default();
    for (f,phase) in [(30,5),(66,2),(102,0)]{
        issue(f,1,phase,true,0,&mut disp,&mut director,&mut io);
    }
    assert_eq!(io.lookups,[true,false,true]);
    assert_eq!(io.out.iter().map(|o|o.kind).collect::<Vec<_>>(),[0x79,0x79,0x79]);
    let mut io=Record::default();let mut disp=Dispatch::default();
    issue(200,60,5,false,0,&mut disp,&mut director,&mut io);
    assert_eq!(io.batches,[24,24,12]);
    assert_eq!(io.out.iter().map(|o|o.actor).collect::<HashSet<_>>(),(111..171).collect());
    assert!(io.out.iter().all(|o|o.kind==0x7a && o.target==0));
    for (f,n)in [(229,60),(230,120)]{
        issue(f,60,5,false,0,&mut disp,&mut director,&mut io);
        assert_eq!(io.out.len(),n,"at {f}");
    }
    for attack in [true,false]{
        let mut out=Record{blocked:true,refuse:true,attack,..Default::default()};
        let mut disp=Dispatch::default();
        for f in 300..=302{
            out.refuse=f==300;
            issue(f,1,0,true,700,&mut disp,&mut director,&mut out);
            assert_eq!(disp.sent.contains_key(&111),f>300);
            assert_eq!(out.out.len(),if f==300{1}else{2});
            let goal=out.out.last().unwrap();
            assert_eq!(goal.kind,0x7a);
            assert_eq!((goal.target,goal.flag),if attack{(700,2700)}else{(0,0)});
            assert!(disp.routes.is_empty());
        }
    }
}

fn front24_case(room:&str,f:u32,uid:u32,mut test:impl FnMut(&mut Director,&mut World,&GameState,Ptr,Option<Action>)) {
    use std::{path::{Path,PathBuf},io::Read};
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let dir=PathBuf::from(root).join("rooms").join(room);
    let bytes=|name:&str|std::fs::read(dir.join(name)).unwrap();
    let types=GameState::decode(&*bytes("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*bytes("map.pb")).unwrap();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&types,&map).unwrap();
    w.init_terrain(&MapData::decode(&*bytes("terrain.pb")).unwrap());
    let specs=bytes("nx_building_specs.txt");
    let pid=std::str::from_utf8(specs.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&dir,pid,&types);
    let mut fp=std::io::BufReader::new(std::fs::File::open(dir.join("decisions.bin")).unwrap());
    let state=loop {
        let mut head=[0;4];fp.read_exact(&mut head).unwrap();
        let mut data=vec![0;u32::from_le_bytes(head)as usize];fp.read_exact(&mut data).unwrap();
        let s=GameState::decode(data.as_slice()).unwrap();
        assert!(s.current_frame<=f);
        if s.current_frame==f{break s}
    };
    let hazard=bytes("hazards.bin");let mut at=hazard.as_slice();
    let head=|s:&[u8]|u32::from_le_bytes(s[..4].try_into().unwrap());
    while !at.is_empty()&&head(at)<=f{
        let n=head(&at[8..])as usize;
        w.radiation(head(at),Query::decode(&at[12..12+n]).unwrap(),head(&at[4..])!=0);
        at=&at[12+n..];
    }
    w.refresh_fields(&state);
    let u=state.objects.iter().find(|o|o.unique_id==uid).unwrap();let p=u.pointer_self;
    let rows=march_data(&dir,"front23-play-4600");
    let row=rows.iter().find(|r|r["f"]==f).unwrap();
    let team=values(&row["teams"]).iter().find(|a|values(&a[4]).contains(&json!(p))).unwrap();
    let mut s=Squad{id:read(&team[0]),gate:read(&team[2]),target:read(&team[3]),members:read(&team[4]),rear:read(&team[5]),
        home:read(&team[6]),retreat:read(&team[7]),launched:read(&team[8]),..Default::default()};
    assert_eq!(team[1],"direction");
    s.state.french=true;
    let action=values(&row["paths"]).iter().find(|q|q["s"]==s.id&&values(&q["team"]).contains(&json!(p))).map(|path|{
        let step=values(&path["steps"]).iter().find(|z|z[0]==p).unwrap();
        let old=rows.iter().find(|z|z["f"]==path["selected"]).unwrap();
        let mask=values(&old["paths"]).iter().find(|q|q["s"]==s.id).unwrap();
        s.state.route.forbidden=read(&mask["blocked"]);s.state.route.path=read(&path["path"]);
        let goal=read(&step[2]);
        s.state.route.goals.insert(p,goal);
        let a=Action::new(&s,Purpose::Advance,Step::Move{goal,exact:read(&step[4]),stop:read(&step[3]),max:read(&step[6]),alternatives:read(&step[5])});
        assert_eq!(a.reason,step[7]);a
    });
    let mut ctx=Director::default();ctx.awareness.owners=vec![u.pointer_house];ctx.roster.squads.push(s);
    test(&mut ctx,&mut w,&state,p,action);
}

#[test]
fn front24_blocked_exact_route_retains_exclusions(){
    for (tag,f,id,cell)in [("direction23e-frontmixed-r2",1121,1092093,(62,183)),("direction23d-frontmixed",1230,1092107,(58,136))]{
        front24_case(tag,f,id,|ctx,w,s,p,order|{
            let intel=crate::special::Intel::default();
            let snap=Snap::new(&intel,w,s,&[],[!0;4],0,vec![]);
            let u=snap.index[&p];let h=s.houses.iter().find(|h|h.self_==u.pointer_house).unwrap();let v=View::build(&snap,h);
            let a=order.unwrap();let g=a.goal().unwrap();assert!(a.exact());
            let actual=mid(cell);let elapsed=interval(&v);
            let try_route=|ctx:&Director,action:&Action,age:u32|{
                let mut dispatch=Dispatch::default();
                dispatch.progress.insert(p,(id,raw(u),f-age));
                dispatch.routes.insert(p,Route{uid:id,kind:Move,goal:g,actual,frame:f-1,leg_since:f-age,stop:0.,max:a.max()});
                dispatch.detour(&v,u,action,ctx,&mut Default::default())
            };
            assert!(try_route(ctx,&a,elapsed-1).is_none());
            let mut held=u.clone();held.current_mission=0;
            let mut d=Dispatch::default();
            d.progress.insert(p,(id,raw(u),f-elapsed));
            d.routes.insert(p,Route{uid:id,kind:Move,goal:g,actual,frame:f-1,leg_since:f-elapsed,stop:0.,max:a.max()});
            assert!(d.detour(&v,&held,&a,ctx,&mut Default::default()).is_none());
            let mut urgent=a.clone();urgent.safety=true;
            assert!(try_route(ctx,&urgent,elapsed).is_none());
            ctx.awareness.priority.insert(p);assert!(try_route(ctx,&a,elapsed).is_none());ctx.awareness.priority.remove(&p);
            let old=ctx.roster.squads[0].state.route.goals.clone();
            let next=try_route(ctx,&a,elapsed);
            eprintln!("front24 {tag} {f} blocked={cell:?} unit={id} safe turn={:?}",next.as_ref().and_then(Action::goal));
            assert!(next.is_some());
            if let Some(alt)=next{
                let b=coordinates(alt.goal().unwrap());let c=road::cell(b);
                assert_ne!(cell,c);assert_ne!(point(u),c);
                assert!(alt.exact()&&alt.candidates().is_empty()&&alt.reason==a.reason&&alt.squad==a.squad);
                assert!(march::direct(&v,u,b,&ctx.roster.squads[0].state.route.forbidden));
                assert!(!v.own.iter().any(|t|t.object_type==1&&point(t)==c));
            }
            ctx.roster.squads[0].state.route.forbidden.extend(w.nav.cells.iter().copied());
            assert!(try_route(ctx,&a,elapsed).is_none());
            assert_eq!(ctx.roster.squads[0].state.route.goals,old);
        });
    }
}

#[test]
fn front24_recruit_never_displaces_a_claim_or_aim(){
    front24_case("direction23e-frontmixed-r2",659,1092092,|ctx,w,base,p,order|{
        assert!(order.is_none());
        for mode in 0..16{
            let mut s=base.clone();let u=s.objects.iter_mut().find(|o|o.pointer_self==p).unwrap();
            let owner=u.pointer_house;let mut cmd=Commands::default();cmd.owned.insert(p);
            let mut reserved=HashSet::new();let mut committed=HashSet::new();
            let mut urgent=Action::new(&ctx.roster.squads[0],Purpose::Withdrawal,Step::Hold);urgent.safety=true;
            let mut wing=ctx.roster.squads[0].clone();
            match mode{
                0=>(),1=>{u.target_object=wing.target},2=>{u.magnetic_motion=true},3=>{u.immobilized=true},
                4=>{u.transporter=p},5=>{u.current_mission=2},6=>{cmd.early.push(Actions::from([(p,urgent.clone())]))},
                7=>{cmd.orders.insert(p,urgent);},8=>{reserved.insert(p);},9=>{committed.insert(p);},
                10=>{cmd.owned.clear()},11=>{ctx.awareness.priority.insert(p);},12=>{ctx.awareness.excluded.insert(p);},
                13=>{wing.retreat=true},14=>{wing.state.escape=true},15=>{u.pointer_house=0},_=>unreachable!()
            }
            let intel=crate::special::Intel::default();let snap=Snap::new(&intel,w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,s.houses.iter().find(|h|h.self_==owner).unwrap());
            let old=cmd.orders.clone();let prior=cmd.early.clone();
            std::mem::swap(&mut wing,&mut ctx.roster.squads[0]);
            ctx.stranded_recruits(&v,&mut cmd,&reserved,&committed);
            std::mem::swap(&mut wing,&mut ctx.roster.squads[0]);
            assert_eq!(cmd.early,prior);
            if mode==0{assert!(cmd.orders[&p].limits.egress)}else{assert_eq!(old,cmd.orders,"case {mode}")}
            ctx.awareness.priority.clear();ctx.awareness.excluded.clear();
        }
    });
}

#[test]
fn stance24_matching_failure_only(){
    let mut d=Dispatch::default();
    let order=Order{op:3,actor:99,heap:501,kind:1,..Order::default()};
    for (frame,uid,kind) in [(69,501,Kind::Deploy),(71,501,Kind::Deploy),(70,506,Kind::Deploy),
            (70,501,Kind::Undeploy),(70,501,Kind::Move),(70,501,Kind::Deploy)]{
        let key=Signature{uid,kind,cell:None,target:(0,0),stationary:false};
        d.sent.insert(99,(frame,key));
        d.retry_posture(order,70);
        assert_eq!(d.sent.contains_key(&99),!(frame==70&&uid==501&&kind==Kind::Deploy));
    }
}

#[test]
fn stance24_accepted_does_not_imply_animation(){
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let frames:Vec<(u32,i32,bool,bool,bool)>=serde_json::from_slice(&std::fs::read(
        root.join("resume24/stance-exit/missed68.json")).unwrap()).unwrap();
    let mut d=Dispatch::default();
    let mut u=Object{pointer_self:437989104,unique_id:1039832,object_type:15,..Object::default()};
    let q=Order::posture(3,&u,true);
    let s=Signature{uid:u.unique_id,kind:Kind::Deploy,cell:None,target:(0,0),stationary:false};
    d.sent.insert(q.actor,(1771,s));
    d.posture_ack(q,1768,1783);
    assert!(!d.posture_missing(&u,Kind::Deploy,1799));
    for (f,m,dep,ing,leaving)in frames{
        u.current_mission=m;u.deployed=dep;u.deploying=ing;u.undeploying=leaving;
        if f==1783{d.posture_ack(q,1771,1783);}
        assert_eq!(d.posture_missing(&u,Kind::Deploy,f),f>1783,"frame {f}");
        assert!(!d.posture_missing(&u,Kind::Undeploy,f));
    }
    for x in [Object{current_mission:16,..u.clone()},Object{unique_id:1039833,..u.clone()},
        Object{deployed:true,..u.clone()},Object{deploying:true,..u.clone()},
        Object{undeploying:true,..u.clone()},Object{object_type:1,..u.clone()}]{
        assert!(!d.posture_missing(&x,Kind::Deploy,1810));
    }
    d.external_order(q.actor,1811);
    assert!(!d.posture_missing(&u,Kind::Deploy,1812));
}

#[test]
fn tower24_do_not_deploy_mid_escape(){
    use super::super::desolator::tests::fixture;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let dir=root.join("rooms/lan24-exit69d");
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("p0/nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&dir.join("p0"),pid,&init);
    world.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let intel=crate::special::Intel::default();
    let state=|f:u32|GameState::decode(&*std::fs::read(root.join(format!("resume24/tower24/{f}.pb"))).unwrap()).unwrap();
    #[derive(Default)]
    struct Reply{writes:Vec<Order>}
    impl Native for Reply{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            q.version=1;
            for r in &mut q.probes{
                r.valid=true;
                if let Some(to)=r.goal{
                    assert_eq!((to.x,to.y),(14610,21260));r.reachable=true;
                    r.waypoint=Some(to);r.distance_cells=3.9985138993531475;
                }
            }
            Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{self.writes.push(o);true}
    }
    let mut ctx=Director::default();
    let mut d=Dispatch::default();
    let mut io=Reply::default();
    let p=437158152;
    let s=state(784);
    let snap=fixture(&intel,&world,&s);
    let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==3).unwrap());
    let u=snap.index[&p];
    ctx.awareness.owners=vec![v.h.self_];
    let mut esc=Action::direct(Purpose::Withdrawal,Step::Hold,0,"GI:deployed:tower escape");
    esc.move_leg(u,(14610.867834741852,21260.052641291557),0.,4.999999999999997,vec![]);
    esc.safety=true;esc.tower_safe=true;esc.limits.tower_exit=true;
    let mut first=Commands::default();first.orders.insert(p,esc);
    d.submit(&v,&mut ctx,&mut io,first,&Default::default()).unwrap();
    assert_eq!(io.writes.len(),1);assert_eq!(io.writes[0].kind,121);
    for f in [797,802,808]{
        let s=state(f);let snap=fixture(&intel,&world,&s);
        let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==3).unwrap());
        let u=snap.index[&p];
        let mut next=Commands::default();ctx.allied_contact(&v,&[u],&mut next.orders);
        assert_eq!(next.orders[&p].kind(),Deploy);
        d.submit(&v,&mut ctx,&mut io,next,&Default::default()).unwrap();
        assert_eq!(io.writes.len(),1,"interrupted escape at {f}");
        assert!(d.leaving_tower(&v,u));
        for wrong in [Object{destination:None,..u.clone()},Object{unique_id:0,..u.clone()},
                      Object{current_mission:5,..u.clone()},Object{pointer_house:0,..u.clone()},
                      Object{destination:Some(coords((1024,1024))),..u.clone()}]{
            assert!(!d.leaving_tower(&v,&wrong));
        }
        let mut changed=s.clone();
        for b in &mut changed.objects{
            if b.object_type==6{b.unique_id=b.unique_id.wrapping_add(99);}
        }
        let alt=fixture(&intel,&world,&changed);
        let view=View::build(&alt,changed.houses.iter().find(|h|h.array_index==3).unwrap());
        assert!(!d.leaving_tower(&view,alt.index[&p]));
        let mut gone=s.clone();gone.objects.retain(|b|b.object_type!=6||b.pointer_house==u.pointer_house);
        let alt=fixture(&intel,&world,&gone);
        let view=View::build(&alt,gone.houses.iter().find(|h|h.array_index==3).unwrap());
        assert!(!d.leaving_tower(&view,alt.index[&p]));
        if f==808{
            let progress=d.progress[&p];
            d.progress.get_mut(&p).unwrap().2=f-interval(&v);
            assert!(!d.leaving_tower(&v,u));
            d.progress.insert(p,progress);
            d.external_order(p,f);
            assert!(!d.leaving_tower(&v,u));
            let mut fresh=Commands::default();ctx.allied_contact(&v,&[u],&mut fresh.orders);
            d.submit(&v,&mut ctx,&mut io,fresh,&Default::default()).unwrap();
            assert_eq!(io.writes.len(),2);
        }
    }
}

#[test]
fn entry24_after_leaving_the_tower(){
    use super::super::desolator::tests::fixture;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let dir=root.join("rooms/lan24-exit69f-r2");
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("p0/nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&dir.join("p0"),pid,&init);
    world.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let intel=crate::special::Intel::default();
    let mut d=Dispatch::default();
    let p=437420296;
    for f in [767,865]{
        let s=GameState::decode(&*std::fs::read(root.join(format!("resume24/entry24/tower{f}.pb"))).unwrap()).unwrap();
        let snap=fixture(&intel,&world,&s);
        let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==3).unwrap());
        let u=snap.index[&p];
        let cover=Exposure::new(&v,u);
        let threats=cover.towers.iter().filter(|t|cover.covered(t,vector(raw(u)),0.)).map(|t|identity(t.tower)).collect::<Vec<_>>();
        eprintln!("f={f} covers {threats:?}");
        if f==767{
            assert!(!threats.is_empty());
            d.tower_exits.insert(p,threats.into_iter().map(|tower|TowerExit{unit:u.unique_id,issued:f,cell:(53,83),tower}).collect());
        }else{
            d.progress.insert(p,(u.unique_id,raw(u),f));
            assert_eq!(u.current_mission,2);
            assert!(!d.leaving_tower(&v,u));
            let mut ctx=Director::default();ctx.awareness.owners=vec![v.h.self_];
            let mut next=Commands::default();ctx.allied_contact(&v,&[u],&mut next.orders);
            assert_eq!(next.orders[&p].reason,"GI:deploy on contact");
        }
    }
}

#[test]
fn corner24_post_keeps_the_verified_first_leg(){
    use super::super::desolator::tests::fixture;
    struct Verify{mode:u32,goal:Pos,calls:usize,issued:Vec<Order>}
    impl Native for Verify{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            self.calls+=1;
            q.version=1;
            for r in &mut q.probes{
                r.valid=true;
                r.reachable=self.calls==1||self.mode!=1;
                r.waypoint=if self.calls!=1&&self.mode==2{Some(coords(self.goal))}else{r.goal};
            }
            Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{self.issued.push(o);true}
    }
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let dir=root.join("rooms/cross24-valley-forcea");
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&dir,pid,&init);
    world.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let intel=crate::special::Intel::default();
    let base=root.join("resume24/corner24");
    let cases:Vec<(u32,i32,u32,u32,String,Pos)>=serde_json::from_slice(&std::fs::read(base.join("steps.json")).unwrap()).unwrap();
    let mut legs=0;
    for (f,h,p,uid,why,goal) in cases{
        let s=GameState::decode(&*std::fs::read(base.join(format!("{f}.pb"))).unwrap()).unwrap();
        world.refresh_fields(&s);
        let snap=fixture(&intel,&world,&s);
        let v=View::build(&snap,s.houses.iter().find(|x|x.array_index==h).unwrap());
        let u=snap.index[&p];
        assert_eq!(u.unique_id,uid);
        let mut a=Action::direct(Purpose::Guard,Step::toward(u,goal,0.,true,0.),0,&why);
        let t=Exposure::new(&v,u);
        a.tower_safe=t.defended()&&t.segment(raw(u),goal);
        a.safety=why.contains("return home");
        let ctx=Director::default();
        let path=march::detour(&v,u,goal,0.,&HashSet::new(),&[],None,12000,f64::INFINITY,|_,_|true).unwrap_or_default();
        eprintln!("f {f} start {} terrain {:?} end {:?} foundation {} here {:?} nav {} goal {:?} towers {:?} move {} dist {}",
            march::start(&v,u),march::open(&v,point(u)),march::open(&v,road::cell(goal)),march::on_own_foundation(&v,u),point(u),world.nav.cells.len(),road::cell(goal),
            t.towers.iter().map(|b|world.name(b.tower)).collect::<Vec<_>>(),u.movement_domain,march::distance(&v,u,goal,0.,f64::INFINITY));
        let old=a.clone();
        for i in -1..=1{for j in -1..=1{
            let at=(point(u).0+i,point(u).1+j);let p=mid(at);
            eprintln!("{f} {at:?} open {} tree {} seg {} direct {} exit {} gap {:.3}",march::open(&v,at),world.trees.contains(&at),t.segment(raw(u),p),march::direct_to(&v,u,vector(p),None),march::foundation_exit(&v,u,p),gap(raw(u),p));
        }}
        guard::guard_approach(&v,u,&t,&mut a,&path);
        eprintln!("f {f} uid {uid} exposure {:?} radio {} direct {} allowed {} safety {} path {:?} options {:?}",t.towers.len(),t.radiation.len(),march::direct_to(&v,u,vector(goal),None),ctx.allowed(&v,u,&a,goal,false),a.safety,path,a.candidates());
        assert_eq!(old.goal(),a.goal());
        assert!(old.candidates().is_empty());
        if let Some(&q)=a.candidates().first(){
            let step=coordinates(q);
            assert!(!ctx.allowed(&v,u,&a,goal,false)&&ctx.allowed(&v,u,&a,step,false));
            assert!(t.segment(raw(u),step)&&t.point(step));
            if a.limits.guard_exit{
                assert!(march::foundation_exit(&v,u,step));
                let mut dis=Dispatch::default();
                let orders=Actions::from([(u.pointer_self,a.clone())]);
                assert!(dis.prepare(&v,&ctx,orders.clone(),&HashSet::new()).is_empty());
                dis.progress.get_mut(&p).unwrap().2=f-interval(&v);
                assert_eq!(dis.prepare(&v,&ctx,orders,&HashSet::new()).len(),1);
            }else if !path.contains(&step){
                let mut actor=u.clone();actor.coordinates=Some(ground::xy(step));
                assert!(march::direct_to(&v,&actor,vector(path[0]),None));
                assert!(t.segment(step,path[0]));
            }
            for mode in 0..3{
                let mut io=Verify{mode,goal,calls:0,issued:vec![]};
                let mut ctx=Director::default();
                let mut dis=Dispatch::default();
                dis.progress.insert(p,(uid,raw(u),f-interval(&v)));
                dis.execute(&v,&mut ctx,&mut io,Actions::from([(p,a.clone())]),&HashSet::new()).unwrap();
                assert!(io.calls>1);
                let moves=io.issued.iter().filter(|o|o.kind==2).collect::<Vec<_>>();
                if mode==0{
                    assert_eq!(moves.len(),1,"{f}");
                    assert_eq!((moves[0].actor,moves[0].heap,moves[0].x,moves[0].y),(p,uid,step.0,step.1));
                }else{assert!(moves.is_empty())}
            }
            for choice in 0..5{
                let mut test=old.clone();
                let mut actor=u.clone();
                match choice{
                    0=>actor.target_object=123,
                    1=>test.target=123,
                    2=>actor.deployed=true,
                    3=>actor.deploying=true,
                    _=>actor.undeploying=true,
                }
                guard::guard_approach(&v,&actor,&t,&mut test,&path);
                assert!(test.candidates().is_empty());
            }
            legs+=1;
        }
    }
    assert_eq!(legs,4);
}

#[test]
fn corner24_after_protection_and_native_reply(){
    use super::super::desolator::tests::fixture;
    struct NativeTurn{reply:Vec<Probe>,count:usize,deny:bool,issued:Vec<Order>}
    impl Native for NativeTurn{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            q.version=1;
            for r in &mut q.probes{
                let p=point_of(r.goal);
                if let Some(probe)=self.reply.iter().find(|a|point_of(a.goal)==p){
                    assert!((probe.max_cells-r.max_cells).abs()<1e-6);
                    r.valid=probe.valid;r.reachable=probe.reachable;r.waypoint=probe.waypoint;r.distance_cells=probe.distance_cells;
                }else{
                    assert!(self.count>0);
                    r.valid=true;r.reachable=true;r.waypoint=r.goal;r.distance_cells=r.max_cells-1.;
                }
                if self.count>0&&self.deny{r.reachable=false;}
                self.count+=1;
            }
            Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{self.issued.push(o);true}
    }
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let base=root.join("resume24/corner24val1");
    let dir=root.join("rooms/valley-cash-corner24a");
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&dir,pid,&init);
    world.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let intel=crate::special::Intel::default();
    let cases:Vec<(u32,i32,u32,u32,String,Pos)>=serde_json::from_slice(&std::fs::read(base.join("steps.json")).unwrap()).unwrap();
    let trials:Value=serde_json::from_slice(&std::fs::read(base.join("orders.json")).unwrap()).unwrap();
    let mut totals=[0;2];
    for (f,h,p,uid,why,goal)in cases{
        let s=GameState::decode(&*std::fs::read(base.join(format!("{f}.pb"))).unwrap()).unwrap();
        world.refresh_fields(&s);
        let snap=fixture(&intel,&world,&s);
        let v=View::build(&snap,s.houses.iter().find(|x|x.array_index==h).unwrap());
        let u=snap.index[&p];assert_eq!(u.unique_id,uid);
        let rows=values(&trials[uid.to_string()]);
        let queries=rows.iter().filter(|x|x[0]=="probes").map(|x|{
            let z=&x[1];assert_eq!(z[1],uid);
            Probe{goal:Some(coords(read(&z[4]))),max_cells:read(&z[6]),valid:read(&z[7]),reachable:read(&z[8]),waypoint:read::<Option<Pos>>(&z[10]).map(coords),distance_cells:read(&z[11]),..Default::default()}
        }).collect::<Vec<_>>();
        let first=&queries[0];
        let t=Exposure::new(&v,u);
        let mut a=Action::direct(Purpose::Guard,Step::toward(u,goal,0.,true,0.),0,&why);
        a.tower_safe=t.defended()&&t.segment(raw(u),goal);
        a.safety=why.contains("return home");
        if first.reachable{
            assert!(march::on_own_foundation(&v,u));
            guard::guard_approach(&v,u,&t,&mut a,&[]);
            assert!(a.limits.guard_exit);
            let mut orders=Actions::from([(p,a)]);
            Director::default().towers(&v,false,&mut orders).unwrap();
            a=orders.shift_remove(&p).unwrap();
        }else{
            // The original primary probe is the finite leg emitted by the
            // tower planner. Only the retry responses are hypothetical.
            a.move_leg(u,vector(goal),first.stop_cells,first.max_cells,vec![]);
            assert!(a.tower_safe);
            assert!(march::direct_to(&v,u,vector(goal),None));
            assert_eq!(shorter(&a,u,first).len(),2);
            let mut with_aim=a.clone();with_aim.target=17;
            assert!(shorter(&with_aim,u,first).is_empty());
            let mut busy=u.clone();busy.target_object=17;
            assert!(shorter(&a,&busy,first).is_empty());
            let mut urgent=a.clone();urgent.escaping=true;
            assert!(shorter(&urgent,u,first).is_empty());
        }
        assert_eq!(a.kind(),Pressure);
        for deny in [false,true]{
            let mut io=NativeTurn{reply:queries.clone(),count:0,deny,issued:vec![]};
            let mut ctx=Director::default();let mut dis=Dispatch::default();
            dis.execute(&v,&mut ctx,&mut io,Actions::from([(p,a.clone())]),&HashSet::new()).unwrap();
            let legs=io.issued.iter().filter(|o|o.kind==121).collect::<Vec<_>>();
            eprintln!("guard pressure f={f} id={uid} original {} probes {} deny {deny} legs {:?}",first.reachable,io.count,legs.iter().map(|o|(o.x,o.y)).collect::<Vec<_>>());
            if deny{assert!(legs.is_empty());continue}
            assert_eq!(legs.len(),1);
            let o=legs[0];assert_eq!((o.actor,o.heap),(p,uid));
            let at=(o.x,o.y);
            assert!(ctx.allowed(&v,u,&a,at,false)&&t.segment(raw(u),at)&&t.point(at));
            if first.reachable{
                assert!(queries.iter().skip(1).any(|q|q.reachable&&point_of(q.waypoint)==at));
                assert!(march::foundation_exit(&v,u,at));
            }else{
                assert!(gap(goal,at)<gap(goal,raw(u))-0.6);
            }
            totals[first.reachable as usize]+=1;
        }
    }
    assert_eq!(totals,[2,2]);
}

    struct Recheck{recorded:Vec<Probe>,seen:Vec<Pos>,mode:u8,issued:Vec<Order>}
    impl Native for Recheck{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            q.version=1;
            for r in &mut q.probes{
                let pt=point_of(r.goal);
                if let Some(prev)=self.recorded.iter().find(|a|point_of(a.goal)==pt){
                    assert!((prev.max_cells-r.max_cells).abs()<1e-6);
                    r.valid=prev.valid;r.reachable=prev.reachable;r.waypoint=prev.waypoint;r.distance_cells=prev.distance_cells;
                }else{
                    assert!(self.seen.len()>=self.recorded.len());
                    r.valid=self.mode!=4;r.reachable=self.mode!=1;r.waypoint=if self.mode==2{self.recorded[0].goal}else{r.goal};
                    r.distance_cells=r.max_cells+if self.mode==3{0.25}else{-0.25};
                }
                self.seen.push(pt);
            }
            Ok(q)
        }
        fn write(&mut self,o:Order,_:&str)->bool{self.issued.push(o);true}
    }
#[test]
fn advance24_native_dead_end(){
    use super::super::desolator::tests::fixture;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let base=root.join("resume24/advance24");
    let dir=root.join("rooms/cross24-valley-force-corner-a");
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&dir,pid,&init);
    world.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let intel=crate::special::Intel::default();
    let cases:BTreeMap<u32,Value>=serde_json::from_slice(&std::fs::read(base.join("data.json")).unwrap()).unwrap();
    assert_eq!(cases.len(),3);
    let mut solved=vec![];
    for (f,row)in cases{
        let s=GameState::decode(&*std::fs::read(base.join(format!("{f}.pb"))).unwrap()).unwrap();
        world.refresh_fields(&s);
        let snap=fixture(&intel,&world,&s);
        let v=View::build(&snap,s.houses.iter().find(|x|x.array_index==read::<i32>(&row["h"])).unwrap());
        let p=read::<u32>(&row["actor"]);let u=snap.index[&p];assert_eq!(u.unique_id,read::<u32>(&row["uid"]));
        let probes=values(&row["probes"]).iter().map(|z|Probe{
            goal:Some(coords(read(&z[4]))),max_cells:read(&z[6]),valid:read(&z[7]),reachable:read(&z[8]),
            waypoint:read::<Option<Pos>>(&z[10]).map(coords),distance_cells:read(&z[11]),..Default::default()
        }).collect::<Vec<_>>();
        let goal=point_of(probes[0].goal);
        let mut a=Action::direct(Purpose::Advance,Step::Move{goal,stop:0.,max:probes[0].max_cells,exact:false,
            alternatives:probes.iter().skip(1).map(|z|point_of(z.goal)).collect()},0,"JJ:advance march");
        a.limits.pressure=true;
        let cover=Exposure::new(&v,u);a.tower_safe=cover.defended()&&cover.segment(raw(u),goal);
        let mut targets=v.enemy.iter().copied().filter(|o|o.object_type==6&&live(o)).collect::<Vec<_>>();
        targets.sort_by_key(|t|(gap(raw(t),raw(u)).to_bits(),t.unique_id));
        let mut count=0;
        for t in targets.into_iter().take(3){
            let mut ctx=Director::default();
            ctx.infantry.rehearse_march(u,t,vector(goal),false);
            let legs=ctx.infantry.retry_march(&v,u,&a,vector(goal)).unwrap_or_default();
            eprintln!("march f{f} unit {} target {} direct={} defended={} legs {legs:?}",u.unique_id,t.unique_id,
                march::direct_to(&v,u,vector(goal),Some(&snap.occupied)),a.tower_safe);
            if legs.is_empty(){
                let mut mask=snap.occupied.clone();mask.extend(&v.w.trees);
                let stop=(contact::reach(&v,u,t,false)+1.5).max(1.);
                let path=march::detour(&v,u,raw(t),stop,&mask,&[],None,12000,f64::INFINITY,|a,b|cover.segment(a,b)&&cover.rad_segment(a,b));
                eprintln!("origin {:?} occupied {} terrain {} paths {:?} aim {:?}",point(u),mask.contains(&point(u)),march::start(&v,u),
                    path.as_ref().map(|r|r.iter().take(6).map(|&q|(road::cell(q),gap(raw(u),q),march::direct_to(&v,u,vector(q),Some(&mask)),cover.point(q))).collect::<Vec<_>>()),point(t));
                continue
            }
            for test in 0..5{
                let mut denied=a.clone();
                match test{0=>denied.safety=true,1=>denied.target=t.pointer_self,2=>denied.limits.radiation=true,
                    3=>denied.reason="JJ:advance assemble".into(),_=>denied.escaping=true}
                assert!(ctx.infantry.retry_march(&v,u,&denied,vector(goal)).is_none());
            }
            for mode in 0..=5{
                let mut io=Recheck{recorded:probes.clone(),seen:vec![],mode,issued:vec![]};
                let mut dis=Dispatch::default();
                ctx.infantry.rehearse_march(u,t,vector(goal),mode==5);
                dis.execute(&v,&mut ctx,&mut io,Actions::from([(p,a.clone())]),&HashSet::new()).unwrap();
                assert!(io.seen.starts_with(&probes.iter().map(|z|point_of(z.goal)).collect::<Vec<_>>()));
                let accepted=io.issued.iter().filter(|o|o.kind==121).collect::<Vec<_>>();
                if mode==5{assert_eq!(io.seen.len(),probes.len());}
                if mode!=0{assert!(accepted.is_empty());assert_eq!(ctx.infantry.exercise_slot(p),vector(goal));continue}
                assert_eq!(accepted.len(),1);
                let o=accepted[0];let pt=(o.x,o.y);assert_eq!((o.actor,o.heap),(p,u.unique_id));
                assert!(legs.contains(&pt)&&!snap.occupied.contains(&road::cell(pt)));
                assert!(cover.point(pt)&&cover.segment(raw(u),pt)&&cover.rad_segment(raw(u),pt));
                assert!(march::direct_to(&v,u,vector(pt),Some(&snap.occupied)));
                assert_eq!(ctx.infantry.exercise_slot(p),vector(pt));
            }
            count+=1;
        }
        if count>0{solved.push(f);}
    }
    assert_eq!(solved.len(),3,"{solved:?}");
}

#[test]
fn allied_gate_uses_only_an_idle_own_guard(){
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let dir=root.join("rooms/cross24-valley-force-w1-a");
    let frames=root.join("双对话续工_20261227/A/03_矿车/map1");
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&dir,pid,&init);
    world.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let intel=crate::special::Intel::default();
    let mut accepted=0;let mut locked=0;
    for f in [47696,47810,51623,54116,55310,55622,64008,78007,80607,82598]{
        let s=GameState::decode(&*std::fs::read(frames.join(format!("{f}.pb"))).unwrap()).unwrap();
        let snap=Snap::new(&intel,&world,&s,&[],[!0;4],0,vec![]);
        let h=s.houses.iter().find(|h|h.array_index==5).unwrap();let v=View::build(&snap,h);
        let u=snap.index[&514452512];assert_eq!(u.unique_id,1272848);
        let crew=&snap.crews[&u.pointer_self];
        assert_eq!((crew.len(),crew[0].unique_id,allied::role_for(&v,u)),(1,1272733,"MEIQIU1"));
        let hold=Action::direct(Purpose::Advance,Step::Hold,0,"MEIQIU1:inner interception");
        let chosen=yield_gate(&v,u,&hold);
        println!("gate {f} {:?} {:?} speed={} radio={} mission={} target={} owner={}/{} accepted={:?}",
            point(u),blocked_gate(&v,u),u.speed_percentage,u.first_radio_link,u.current_mission,u.target_object,
            h.is_human_player,h.current_player,chosen.as_ref().and_then(Action::goal));
        assert!(yield_gate(&v,snap.index[&514573896],&hold).is_none());
        assert!(yield_gate(&v,u,&Action::direct(Purpose::Fire,Step::Attack,505872144,"MEIQIU1:air fire")).is_none());
        if f==51623||f==54116{assert!(chosen.is_none());locked+=1;}
        let Some(order)=chosen else{continue};
        assert_eq!(order.limits.factory_gate,Some((513231464,1264240)));
        // An empty follower can be on the same gate while still assigned
        // to a distant squad. Never divert an actual shot or a staffed ride.
        let mut follower=Action::direct(Purpose::Screen,Step::Move{goal:mid((190,158)),
            stop:0.,exact:false,max:0.,alternatives:vec![]},0,"MEIQIU2:follow");
        assert!(yield_gate(&v,u,&follower).is_none());
        let mut empty=Snap::new(&intel,&world,&s,&[],[!0;4],0,vec![]);
        empty.crews.remove(&u.pointer_self);
        let other=View::build(&empty,h);
        let turn=yield_gate(&other,u,&follower).unwrap();
        assert_eq!(turn.limits.factory_gate,order.limits.factory_gate);
        assert_eq!(turn.goal(),order.goal());
        follower.target=505872144;
        assert!(yield_gate(&other,u,&follower).is_none());
        follower.target=0;follower.safety=true;
        assert!(yield_gate(&other,u,&follower).is_none());
        let ctx=Director::default();let mut q=Dispatch::default();
        let intent=||Actions::from([(u.pointer_self,hold.clone())]);
        assert!(q.prepare(&v,&ctx,intent(),&HashSet::from([u.pointer_self])).is_empty());
        let entries=q.prepare(&v,&ctx,intent(),&HashSet::new());
        assert_eq!(entries.len(),1);assert_eq!(entries[0].a,order);
        let goal=point_of(entries[0].q.goal);assert_eq!(Some(vector(goal)),order.goal());
        assert!(ctx.allowed(&v,u,&order,goal,false));
        for bad in [mid((181,160)),mid((179,160)),mid((182,159)),raw(u)]{
            assert!(!ctx.allowed(&v,u,&order,bad,false));
        }
        for k in 0..13{
            let mut z=s.clone();let owner=z.houses.iter_mut().find(|h|h.array_index==5).unwrap();
            let x=z.objects.iter_mut().find(|x|x.unique_id==u.unique_id).unwrap();
            match k{
                0=>owner.is_human_player=true,1=>owner.current_player=true,2=>owner.allies_mask=0,
                3=>x.target_object=1,4=>x.current_mission=2,5=>x.parasite_eating_me=1,
                6=>x.first_radio_link=1,7=>x.mind_controlled=true,8=>z.objects.retain(|x|x.unique_id!=1301452),
                9=>z.houses.iter_mut().find(|h|h.array_index==4).unwrap().allies_mask=0,
                10=>z.objects.iter_mut().find(|o|o.unique_id==1272733).unwrap().pointer_house=438682232,
                _=>z.objects.iter_mut().find(|o|o.unique_id==1272733).unwrap().pointer_technotypeclass=
                    world.ids[if k==11{"SNIPE"}else{"ENGINEER"}],
            }
            let back=Snap::new(&intel,&world,&z,&[],[!0;4],0,vec![]);
            let view=View::build(&back,z.houses.iter().find(|h|h.array_index==5).unwrap());
            assert!(yield_gate(&view,back.index[&u.pointer_self],&hold).is_none(),"veto {k}");
        }
        accepted+=1;
    }
    assert_eq!((accepted,locked),(8,2));
}

#[test]
fn gate_query_carries_the_waiting_factory_for_both_guard_roles(){
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let dir=root.join("rooms/valley-cash-27a-ore8");
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&dir,pid,&init);
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let intel=crate::special::Intel::default();
    let bytes=load("decisions.bin");let mut stream=bytes.as_slice();
    let mut totals=[0,0];
    while !stream.is_empty(){
        let n=u32::from_le_bytes(stream[..4].try_into().unwrap()) as usize;
        let s=GameState::decode(&stream[4..4+n]).unwrap();stream=&stream[4+n..];
        if !matches!(s.current_frame,21236|35441|41908){continue}
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        for (id,seat,guard,building,waiting,why) in [
            (0,3,1261999,1263408,1267824,"FRMOV:frontier:radiation perimeter"),
            (1,4,1268816,1261841,1281667,"MEIQIU1:inner interception")
        ]{
            if id==1&&s.current_frame<35344{continue}
            let h=s.houses.iter().find(|x|x.array_index==seat).unwrap();
            let v=View::build(&snap,h);
            let u=s.objects.iter().find(|o|o.unique_id==guard).unwrap();
            let mut hold=Action::direct(Purpose::Fire,Step::Hold,0,why);
            hold.limits.radiation=id==0;
            let ctx=Director::default();let mut dispatch=Dispatch::default();
            let run=|a|Actions::from([(u.pointer_self,a)]);
            let mut danger=hold.clone();danger.safety=true;
            assert!(yield_gate(&v,u,&danger).is_none());
            let mut aiming=hold.clone();aiming.target=1;
            assert!(yield_gate(&v,u,&aiming).is_none());
            assert!(dispatch.prepare(&v,&ctx,run(hold.clone()),&HashSet::from([u.pointer_self])).is_empty());
            let mut gone=s.clone();gone.objects.retain(|o|o.unique_id!=waiting);
            let free=Snap::new(&intel,&w,&gone,&[],[!0;4],0,vec![]);
            assert!(yield_gate(&View::build(&free,h),u,&hold).is_none());
            let items=dispatch.prepare(&v,&ctx,run(hold),&HashSet::new());
            assert_eq!(items.len(),1,"frame {}, actor {guard}",s.current_frame);
            let i=&items[0];let q=&i.q;
            assert_eq!(i.a.limits.factory_gate.map(|k|k.1),Some(building));
            let goal=q.goal.unwrap();
            assert_eq!(goal.z,-(building as i32));
            assert!(ctx.allowed(&v,u,&i.a,(goal.x,goal.y),false));
            assert!(!ctx.allowed(&v,u,&i.a,raw(u),false));
            for other in i.a.candidates(){
                assert_eq!(backup(q,other,raw(u),true).goal.unwrap().z,goal.z);
            }
            let ordinary=Action::direct(Purpose::Advance,i.a.step.clone(),0,"T1TANK:advance");
            assert_eq!(with_goal(q,&ordinary).goal.unwrap().z,0);
            totals[id]+=1;
        }
    }
    assert_eq!(totals,[3,2]);
}

#[test]
fn advance24_guard_exits(){
    use super::super::desolator::tests::fixture;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let base=root.join("resume24/advance24guard");
    let dir=root.join("rooms/valley-cash-corner24c");
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&dir,pid,&init);
    world.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let intel=crate::special::Intel::default();
    let cases:BTreeMap<u32,Value>=serde_json::from_slice(&std::fs::read(base.join("data.json")).unwrap()).unwrap();
    assert_eq!(cases.len(),4);
    let map=load("spawnmap.ini");
    let map=String::from_utf8_lossy(&map);
    let trees=map.split("[Terrain]").nth(1).unwrap().split('[').next().unwrap();
    world.trees=trees.lines().filter_map(|line|line.split_once('=')).filter_map(|(pos,kind)|{
        let n=pos.trim().parse::<i32>().ok()?;
        kind.trim().starts_with("TREE").then_some((n%1000,n/1000))
    }).collect();
    for (f,row)in cases{
        let s=GameState::decode(&*std::fs::read(base.join(format!("{f}.pb"))).unwrap()).unwrap();
        world.refresh_fields(&s);
        let snap=fixture(&intel,&world,&s);
        let v=View::build(&snap,s.houses.iter().find(|x|x.array_index==read::<i32>(&row["h"])).unwrap());
        let p=read::<u32>(&row["actor"]);let u=snap.index[&p];assert_eq!(u.unique_id,read::<u32>(&row["uid"]));
        let probes=values(&row["probes"]).iter().map(|z|Probe{
            goal:Some(coords(read(&z[4]))),max_cells:read(&z[6]),valid:read(&z[7]),reachable:read(&z[8]),
            waypoint:read::<Option<Pos>>(&z[10]).map(coords),distance_cells:read(&z[11]),..Default::default()
        }).collect::<Vec<_>>();
        let goal=point_of(probes[0].goal);
        let t=Exposure::new(&v,u);
        let path=march::detour(&v,u,goal,0.,&HashSet::new(),&[],None,12000,f64::INFINITY,|_,_|true).unwrap_or_default();
        let mut a=Action::direct(Purpose::Guard,Step::toward(u,goal,0.,true,0.),0,row["action"][3].as_str().unwrap());
        a.tower_safe=t.defended()&&t.segment(raw(u),goal);a.safety=read(&row["action"][6]);
        guard::guard_approach(&v,u,&t,&mut a,&path);
        eprintln!("guard f{f} from {:?} to {:?} type {} defended {} rad {} path {} direct {} first {:?} candidates {:?}",point(u),road::cell(goal),v.w.name(u),a.tower_safe,t.radiation.len(),path.len(),march::direct_to(&v,u,vector(goal),None),
            path.iter().take(4).map(|&q|(road::cell(q),gap(raw(u),q),march::direct_to(&v,u,vector(q),Some(&snap.occupied)),t.point(q))).collect::<Vec<_>>(),a.candidates());
        let mut mask=snap.occupied.clone();
        mask.extend(&v.w.trees);
        if let Some(z)=probes.get(2){mask.insert(road::cell(point_of(z.goal)));}
        let path=march::detour(&v,u,goal,0.,&mask,&[],None,12000,f64::INFINITY,|a,b|t.segment(a,b)&&t.rad_segment(a,b)).unwrap_or_default();
        eprintln!("alt f{f} paths {} first {:?}",path.len(),path.iter().take(4).map(|&q|(road::cell(q),gap(raw(u),q),march::direct_to(&v,u,vector(q),Some(&mask)),t.point(q))).collect::<Vec<_>>());
        if u.object_type!=15{
            assert!(guard::post_turn(&v,u,&a,goal,None).is_empty());continue
        }
        let stalled=probes.get(2).map(|pr|road::cell(point_of(pr.goal)));
        // The recorded guard goal is already the finite leg from protection.
        if probes[0].max_cells>0.{a.move_leg(u,vector(goal),0.,probes[0].max_cells,vec![]);}
        let mut ctx=Director::default();let mut out=Actions::from([(p,a)]);
        ctx.towers(&v,false,&mut out).unwrap();let a=&out[&p];
        let turns=guard::post_turn(&v,u,a,goal,stalled);
        eprintln!("recheck f{f} stalled {stalled:?} turns {turns:?}");
        assert!(!turns.is_empty());
        assert!(turns.iter().all(|&pt|t.point(pt)&&t.segment(raw(u),pt)&&t.rad_segment(raw(u),pt)&&
            march::direct_to(&v,u,vector(pt),Some(&mask))));
        let mut aimed=a.clone();aimed.target=1;assert!(guard::post_turn(&v,u,&aimed,goal,stalled).is_empty());
        let mut urgent=a.clone();urgent.escaping=true;assert!(guard::post_turn(&v,u,&urgent,goal,stalled).is_empty());
        for mode in 0..=4{
            let mut io=Recheck{recorded:probes.clone(),seen:vec![],mode,issued:vec![]};
            let mut dis=Dispatch::default();
            if let Some(cell)=stalled{
                let stale=v.f-interval(&v);
                dis.progress.insert(p,(u.unique_id,raw(u),stale));
                dis.routes.insert(p,Route{uid:u.unique_id,kind:Pressure,goal:vector(goal),stop:0.,max:a.max(),
                    actual:mid(cell),leg_since:stale,frame:stale});
            }
            dis.execute(&v,&mut ctx,&mut io,out.clone(),&HashSet::new()).unwrap();
            let writes=io.issued.iter().filter(|o|o.kind==121).map(|o|(o.x,o.y)).collect::<Vec<_>>();
            eprintln!("guard f{f} mode {mode} seen {:?} writes {writes:?}",io.seen);
            assert!(io.seen.starts_with(&probes.iter().map(|z|point_of(z.goal)).collect::<Vec<_>>()));
            if mode==0{assert_eq!(writes.len(),1);assert!(turns.contains(&writes[0]));}
            else if let Some(cell)=stalled{assert_eq!(writes,[mid(cell)]);}
            else{assert!(writes.is_empty());}
        }
    }
}

#[test]
fn visibility24_owner_and_team() {
    let Some(dir)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let folder=dir.join("resume24/defense24/see1");
    let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(folder.join("cases.json")).unwrap()).unwrap();
    assert_eq!(rows.len(),210);
    let room=dir.join("rooms/valley-cash-corner24a");
    let init=GameState::decode(&*std::fs::read(room.join("initial.pb")).unwrap()).unwrap();
    let nav=NavalMapQuery::decode(&*std::fs::read(room.join("map.pb")).unwrap()).unwrap();
    let world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&nav).unwrap();
    let intel=Default::default();
    let mut check=[0;4];let mut bad=vec![];
    for r in rows{
        let name=r["name"].as_str().unwrap();
        let mut s=GameState::decode(&*std::fs::read(folder.join(r["path"].as_str().unwrap())).unwrap()).unwrap();
        let peers:Vec<u32>=read(&r["owners"]);
        for u in &mut s.objects{if peers.contains(&u.pointer_house){u.opportunity_fire=true;}}
        let mut snap=Snap::new(&intel,&world,&s,&[],read(&r["masks"]),0,vec![]);
        snap.allies.ready=true;snap.allies.teams=read(&r["q"]["teams"]);
        for g in values(&r["q"]["groups"]){
            snap.troops.list.push(crate::brain::units::Troop{
                id:read(&g[0]),owner:read(&g[1]),domain:read(&g[2]),members:read(&g[3])});
        }
        snap.troops.frame=Some(s.current_frame);
        let house=|p|s.houses.iter().find(|h|h.self_==p).unwrap();
        let v=View::team(&snap,house(peers[0]),&peers);
        let objects=|list:&[&Object]|json!(list.iter().map(|o|o.pointer_self).collect::<Vec<_>>());
        if objects(&v.enemy)!=r["foes"]{bad.push(format!("{name} enemies {} need {}",objects(&v.enemy),r["foes"]));}
        let groups=snap.troops.list.iter().map(|g|g.members.iter().filter(|&&p|enemy(&v,p).is_some()).copied().collect::<Vec<_>>())
            .filter(|g|!g.is_empty()).collect::<Vec<_>>();
        if json!(groups)!=r["groups"]{bad.push(format!("{name} groups {groups:?}"));}
        let friendly=s.objects.iter().filter(|o|!contact::hostile(v.h,house(o.pointer_house))).map(|o|o.pointer_self).collect::<Vec<_>>();
        assert_eq!(json!(friendly),r["friendly"],"{name}");
        for x in values(&r["visibility"]){
            let owner=read(&x[0]);let target:u32=read(&x[1]);let expected:bool=read(&x[2]);
            let alone=View::build(&snap,house(owner));
            let actor=s.objects.iter().find(|u|u.pointer_house==owner).unwrap();
            if expected!=v.can_aim(actor,target)||expected!=enemy(&alone,target).is_some(){
                bad.push(format!("{name} target {target} owner {owner} expected {expected}"));
            }
            check[0]+=1;
        }
        for x in values(&r["aims"]){
            let actor=snap.index[&read::<u32>(&x[0])];let t=snap.index[&read::<u32>(&x[1])];
            let ok:bool=read(&x[2]);
            let separate=View::build(&snap,house(actor.pointer_house));
            if ok!=!contact::arms(&v,actor,t,false).is_empty()||ok!=!separate.eligible(actor,t).is_empty(){
                bad.push(format!("{name} actor {} attack {ok}",actor.pointer_self));
            }
            let a=Action::direct(Purpose::Advance,Step::Move{goal:raw(t),stop:0.,max:0.,exact:false,alternatives:vec![]},t.pointer_self,"move");
            let got=gun(&separate,actor,&a);
            if got.is_some()&&(!ok||got!=Some(identity(t))){bad.push(format!("{name} wrong gun {got:?}"));}
            if ok&&separate.w.in_range(actor,t){assert_eq!(got,Some(identity(t)));check[2]+=1;}
            check[1]+=1;
        }
        if name=="reinforce"{
            let reserve=contact::Reserve::new(&v);
            let ab=contact::nearby(&v,&reserve,&Default::default(),&v.own,&v.enemy,12.,&Default::default(),0,&HashSet::new(),&HashSet::new());
            assert_eq!(objects(&ab[1]),r["near"]);
            check[3]+=1;
        }
    }
    for line in bad.iter().take(24){eprintln!("{line}");}
    eprintln!("visibility: permissions weapons moving-aim reinforcement {check:?}, errors {}",bad.len());
    assert!(bad.is_empty());assert!(check[0]==429&&check[1]==400&&check[2]>0&&check[3]==1);
}

#[test]
fn parked_wing_checks_first_cell_only_after_reject(){
    use std::{path::PathBuf,fs};
    let Some(base)=std::env::var_os("NX_EVIDENCE").map(PathBuf::from)else{return};
    let dir=base.join("rooms/cross24-valley-force-w1-a");
    let src=base.join("双对话续工_20261227/A/nav26/s1");
    let bytes=|name:&str|fs::read(dir.join(name)).unwrap();
    let types=GameState::decode(&*bytes("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*bytes("map.pb")).unwrap();
    let mut w=World::new(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&types,&map).unwrap();
    w.init_terrain(&MapData::decode(&*bytes("terrain.pb")).unwrap());
    let specs=bytes("nx_building_specs.txt");
    let pid=std::str::from_utf8(specs.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&dir,pid,&types);
    let hazard=bytes("hazards.bin");let mut at=hazard.as_slice();
    let head=|s:&[u8]|u32::from_le_bytes(s[..4].try_into().unwrap());
    let inputs:Value=serde_json::from_slice(&fs::read(src.join("wings.json")).unwrap()).unwrap();
    let mut out=vec![];
    for row in values(&inputs["rows"]){
        let f:u32=read(&row["f"]);let p:Ptr=read(&row["p"]);let uid:u32=read(&row["uid"]);
        let state=GameState::decode(&*fs::read(src.join(format!("{f}.pb"))).unwrap()).unwrap();
        assert_eq!(f,state.current_frame);
        while !at.is_empty()&&head(at)<=f{
            let n=head(&at[8..])as usize;
            w.radiation(head(at),Query::decode(&at[12..12+n]).unwrap(),head(&at[4..])!=0);
            at=&at[12+n..];
        }
        w.refresh_fields(&state);
        let team=&row["squad"];let goal:Pos=read(&row["goal"]);let actual:Pos=read(&row["selected"]);
        let mut s=Squad{id:read(&team[0]),gate:read(&team[2]),target:read(&team[3]),members:read(&team[4]),rear:read(&team[5]),
            home:read(&team[6]),retreat:read(&team[7]),launched:read(&team[8]),..Default::default()};
        // Only the terminal behavior is isolated. The room did not log the wing's complete exclusion map.
        s.state.route.path=Some(vec![actual,goal]);s.state.route.goals.insert(p,goal);
        let mut a=Action::new(&s,Purpose::Advance,Step::Move{goal,exact:true,stop:0.,max:read(&row["request"][6]),alternatives:vec![actual]});
        a.tower_safe=true;a.limits.radiation=true;
        assert_eq!(a.reason,row["reason"]);
        let mut ctx=Director::default();ctx.roster.squads.push(s);
        let intel=crate::special::Intel::default();let snap=Snap::new(&intel,&w,&state,&[],[!0;4],0,vec![]);
        let u=snap.index[&p];assert_eq!(uid,u.unique_id);ctx.awareness.owners=vec![u.pointer_house];
        let h=state.houses.iter().find(|h|h.self_==u.pointer_house).unwrap();let v=View::build(&snap,h);
        let refresh=interval(&v);
        let try_turn=|ctx:&Director,action:&Action,age:u32,unit:&Object|{
            let mut disp=Dispatch::default();
            disp.progress.insert(p,(uid,raw(u),f-age));
            disp.routes.insert(p,Route{uid,kind:Move,goal:vector(actual),actual,frame:f-1,leg_since:f-age,stop:0.,max:a.max()});
            disp.detour(&v,unit,action,ctx,&mut Default::default()).map(|alt|{
                let leg=coordinates(alt.goal().unwrap());
                assert_eq!((&a.reason,a.squad),(&alt.reason,alt.squad));
                assert!(alt.exact()&&alt.candidates().is_empty()&&ctx.allowed(&v,unit,&alt,leg,false));
                assert!(march::direct(&v,unit,leg,&ctx.roster.squads[0].state.route.forbidden));
                assert_ne!(road::cell(leg),road::cell(actual));assert_ne!(point(unit),road::cell(leg));
                leg
            })
        };
        let old=ctx.roster.squads[0].state.route.goals.clone();
        let turned=try_turn(&ctx,&a,refresh,u);
struct Retry{mode:u32,reads:usize}
        impl Native for Retry {
            fn write(&mut self,_:Order,_:&str)->bool{panic!()}
            fn hold_marker(&self)->bool{true}
            fn query(&mut self,mut q:Query)->Result<Query>{
                assert!(q.probes.len()<=4);
                q.version=1;
                for (i,r) in q.probes.iter_mut().enumerate(){
                    self.reads+=1;r.valid=true;r.reachable=true;r.distance_cells=1.;
                    r.waypoint=r.goal;
                    if i>0{match self.mode{
                        1=>r.reachable=false,
                        2=>r.search_exhausted=true,
                        3=>r.valid=false,
                        4=>r.waypoint=None,
                        5=>r.distance_cells=100.,
                        6=>r.distance_cells=f64::NAN,
                        _=>(),
                    }}
                }
                Ok(q)
            }
        }
        let mut runs=vec![];
        for mode in 0..10 {
            let mut disp=Dispatch::default();let mut occ=Default::default();
            disp.progress.insert(p,(uid,raw(u),f-refresh));
            disp.routes.insert(p,Route{uid,kind:Move,goal:vector(actual),actual,frame:f-1,leg_since:f-refresh,stop:0.,max:a.max()});
            let alt=disp.detour(&v,u,&a,&ctx,&mut occ).unwrap();
            let leg=coordinates(alt.goal().unwrap());
            assert_eq!(Some(leg),turned);
            let short=occ.short_turn;
            let q=with_goal(&probe(u,(0,0)),&alt);
            let mut answer=q.clone();answer.valid=mode!=9;answer.reachable=mode==7;answer.search_exhausted=mode==8;
            if mode==7{answer.waypoint=q.goal;answer.distance_cells=1.;}
            let mut result=Query{version:1,frame:f,probes:vec![answer],..Default::default()};
            let mut batch=[Pending{p,taken_before:false,a:alt,terrain:false,original:Some(a.clone()),kept:None,gun:None,side:None,q,stalled_post:None,short_turn:short}];
            let mut io=Retry{mode,reads:0};
            disp.restore_turns(&v,&ctx,&mut io,&mut batch,&mut result,&mut Window::default()).unwrap();
            let dest=coordinates(batch[0].a.goal().unwrap());
            let way=&disp.traffic[&p].waypoints;
            if let Some(step)=short.filter(|_|mode==0){
                assert_eq!(dest,step);assert_eq!(way[0],step);assert_eq!(way[1],leg);
                assert_eq!(io.reads,2);
                assert_eq!(point_of(result.probes[0].waypoint),step);
                assert!(batch[0].original.is_some());
                assert_eq!(road::cell(step).0.abs_diff(point(u).0).max(road::cell(step).1.abs_diff(point(u).1)),1);
            }else if mode==7||mode==9{
                assert_eq!(io.reads,0);assert_eq!(dest,leg);assert_eq!(way[0],leg);
            }else{
                assert_eq!(io.reads,1+usize::from(short.is_some()&&mode!=8));
                assert_eq!(Some(vector(dest)),a.goal());assert!(way.is_empty());assert!(batch[0].original.is_none());
            }
            let cell=road::cell(leg);
            let denied=mode<7&&(short.is_none()||mode==1);
            let neutral=v.snap.occupied.contains(&cell)&&!v.snap.footprint().contains(&cell);
            assert_eq!(disp.traffic[&p].physical,denied&&neutral&&!u.on_bridge);
            if disp.traffic[&p].physical{
                let wait=refresh.min(30);
                disp.traffic.get_mut(&p).unwrap().frame=f-wait+1;
                assert!(disp.detour(&v,u,&a,&ctx,&mut Default::default()).is_none());
                disp.traffic.get_mut(&p).unwrap().frame=f-wait;
                if let Some(retry)=disp.detour(&v,u,&a,&ctx,&mut Default::default()){
                    let next=coordinates(retry.goal().unwrap());
                    assert_ne!(next,leg);
                    assert!(!v.snap.occupied.contains(&road::cell(next)));
                    assert!(retry.exact()&&retry.squad==a.squad&&retry.reason==a.reason);
                    assert!(ctx.allowed(&v,u,&retry,next,false));
                }
            }
            runs.push(json!([mode,leg,short,dest,io.reads]));
        }

        assert!(try_turn(&ctx,&a,refresh-1,u).is_none());
        let mut held=u.clone();held.current_mission=0;
        assert!(try_turn(&ctx,&a,refresh,&held).is_none());
        let mut urgent=a.clone();urgent.safety=true;assert!(try_turn(&ctx,&urgent,refresh,u).is_none());
        ctx.awareness.priority.insert(p);assert!(try_turn(&ctx,&a,refresh,u).is_none());ctx.awareness.priority.remove(&p);
        ctx.roster.squads[0].state.route.forbidden.extend(w.nav.cells.iter().copied());
        assert!(try_turn(&ctx,&a,refresh,u).is_none());assert_eq!(old,ctx.roster.squads[0].state.route.goals);
        out.push(json!([row["k"],uid,f,refresh,turned,role(&v,u),row["prior"].as_array().unwrap().len(),runs]));
    }
    assert_eq!(out.len(),22);
    assert_eq!(out.iter().filter(|r|!r[7][0][2].is_null()).count(),21);
    assert_eq!(out.iter().filter(|r|r[4]==json!([53888,52608])&&r[7][0][3]==json!([53632,52608])).count(),11);
}

#[test]
fn reused_address_retains_only_admission_time_until_a_new_order(){
    let mut d=Dispatch::default();
    for (p,uid,f)in [(11,91,60),(12,92,30),(13,93,61)]{
        d.sent.insert(p,(f,Signature{uid,kind:Kind::Move,cell:Some((41,7)),target:(0,0),stationary:false}));
    }
    let current=|p:&Ptr|match *p{11=>Some(191),12=>Some(92),_=>None};
    for _ in 0..2{
        d.retain_queue(current);
        assert_eq!(d.last(11),-10000);assert!(!d.sent.contains_key(&11));
        assert_eq!(d.queue_time(11),60);assert_eq!(d.queue_time(13),-10000);
        let mut batch=[11,12,14];batch.sort_by_key(|&p|(d.queue_time(p),p));
        assert_eq!(batch,[14,12,11]);assert_eq!(d.last(12),30);
    }
    d.external_order(11,90);assert_eq!(d.queue_time(11),-10000);
    d.retain_queue(|p|(*p==12).then_some(192));assert_eq!(d.queue_time(12),30);
    d.retain_queue(|_|None);assert_eq!(d.queue_time(12),-10000);
}

#[test]
fn exposed_front_rechecks_the_newly_assigned_screen(){
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    w.cfg.tactical.get_mut("Maneuver").unwrap().insert("TankPressureDistance".into(),"1".into());
    w.cfg.tactical.entry("Arabs".into()).or_default().insert("HTNK".into(),"T1TANK,3".into());
    let intel=crate::special::Intel::default();
    let row=json!({"houses":[[1,1,false,0],[2,2,false,0],[3,3,false,2]],"frame":30,
        "units":[[100,1100,1,"NACNST",1,1152,1152,1000,3000,5,0,false,false],
        [101,1101,2,"NACNST",1,17536,5248,1000,3000,5,0,false,false],
        [102,1102,1,"HTNK",1,6272,5248,400,900,5,0,false,false],
        [103,1103,1,"HTNK",1,6528,5248,400,900,5,0,false,false],
        [104,1104,1,"HTNK",1,7808,5248,400,900,1,105,false,false],
        [105,1105,2,"HTNK",1,9088,5248,400,900,5,0,false,false],
        [106,1106,1,"DOG",1,5504,5248,100,200,5,0,false,false]]});
    let mut s=state(&mut w,&row);
    for o in &mut s.objects{o.opportunity_fire=(102..=105).contains(&o.pointer_self);}
    let mut snap=fixture(&intel,&w,&s);
    snap.troops.list[0].members=vec![102,103,104];
    snap.troops.list.drain(1..3);
    snap.troops.index=snap.troops.list.iter().enumerate().flat_map(|(i,g)|g.members.iter().map(move|&p|(p,i))).collect();
    let v=View::build(&snap,&s.houses[0]);
    for (grade,retreat)in [(0,true),(1,false)]{
        let mut d=Director::default();
        d.session=Some((s.economy_session_id,1));d.roster.next=2;
        d.awareness.scenario_grade=Some(grade);
        let mut q=Squad{id:1,members:(102..=104).collect(),target:105,launched:true,..Default::default()};
        q.state.task=Assignment::Field;
        for p in &q.members{d.identities.insert(*p,snap.index[p].unique_id);}
        d.roster.squads.push(q);
        let commands=d.plan(&v,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
        let lead=&commands.orders[&104];
        assert_eq!(lead.safety,retreat);
        if retreat{
            assert_eq!(lead.reason,"T1TANK:formation point under fire");
            assert!(lead.goal().unwrap().0<raw(snap.index[&104]).0 as f64);
            assert_eq!(commands.orders[&106].reason,"DOGTANK:follow retreat");
            assert!(commands.orders[&106].safety);
        }
    }
}

#[test]
fn defense27_reuse_safe_cells_only_for_equivalent_shooters(){
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    use crate::brain::directions::timing;
    // This regression must also exercise the cache without upstream recordings.
    let mut w = replay_setup().map(|p| p.0).unwrap_or_else(|| {
        let mut w = crate::brain::expansion::tests::fixture_world();
        let tower = 0x4000;
        w.ids.insert("NALASR".into(), tower);
        w.types.insert(tower, Type {
            pointer_self: tower, reg_id: "NALASR".into(), r#type: 7, ..Default::default()
        });
        w
    });
    map(&mut w,false);
    let mut units:Vec<_>=(0..7).map(|i|json!([100+i,1100+i,1,"HTNK",1,3968+i*25,5248,400,900,5,0,false,false])).collect();
    units.push(json!([110,1110,2,"HTNK",1,12416,5248,400,900,5,0,false,false]));
    units.push(json!([111,1111,2,"NALASR",1,8064,5248,400,500,5,0,false,false]));
    let mut s=state(&mut w,&json!({"frame":30,"houses":[[1,1,false,0],[2,2,false,0]],"units":units}));
    s.objects[6].on_bridge=true;
    let intel=crate::special::Intel::default();
    let snap=fixture(&intel,&w,&s);
    let v=View::build(&snap,&s.houses[0]);
    let target=snap.index[&110];
    let count=timing::FiringMemo::counts;
    let size=||count(&v).0;
    for p in 100..107{
        let u=snap.index[&p];
        let cold=View::build(&snap,&s.houses[0]);
        assert_eq!(count(&cold),(0,0));
        let warm=timing::firing(&v,u,target,&[1]).unwrap();
        let baseline=timing::firing(&cold,u,target,&[1]).unwrap();
        assert_eq!((warm.goal,warm.cost,warm.stop,warm.route),(baseline.goal,baseline.cost,baseline.stop,baseline.route));
        assert_eq!(size(),if p==106{2}else{1});
    }
    let mut differently_armed=snap.index[&100].clone();
    differently_armed.deployed=true;
    let _=timing::firing(&v,&differently_armed,target,&[1]);
    assert_eq!(size(),2);
    let mut copy=target.clone();
    copy.coordinates=Some(crate::brain::ground::xy((12416,5760)));
    let cold=View::build(&snap,&s.houses[0]);
    let probe=|view:&View|timing::firing(view,snap.index[&100],&copy,&[1]).unwrap();
    assert_eq!(probe(&v).route,probe(&cold).route);
    assert_eq!(count(&v),(2,7));assert_eq!(count(&cold),(0,0));
    // A different owner's hypothetical attack has no friendly detour.
    let first=snap.index[&100];
    let plain=timing::firing(&v,first,target,&[]).unwrap();
    assert!(plain.route.is_empty());
    assert_eq!(count(&v),(2,8));
    // A caller can consume a returned route without corrupting the memo.
    let mut shot=timing::firing(&v,first,target,&[1]).unwrap();
    let expected=shot.route.clone();
    assert!(!expected.is_empty());
    shot.route.clear();
    assert_eq!(timing::firing(&v,first,target,&[2,1]).unwrap().route,expected);
    assert_eq!(count(&v),(2,8));
}

#[test]
fn reserve_gate_only_when_the_reserve_is_really_idle(){
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let dir=root.join("rooms/valley-cash-27q-ore15");
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&dir,pid,&init);
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let intel=crate::special::Intel::default();
    let bytes=load("decisions.bin");let mut stream=bytes.as_slice();
    let mut tally=[0;5];
    let mut last=0;
    while !stream.is_empty(){
        let n=u32::from_le_bytes(stream[..4].try_into().unwrap()) as usize;
        let s=GameState::decode(&stream[4..4+n]).unwrap();stream=&stream[4+n..];
        let f=s.current_frame;if f<12223{continue}if f>=17372{break}
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let h=s.houses.iter().find(|x|x.array_index==5).unwrap();
        let v=View::build(&snap,h);
        let u=s.objects.iter().find(|o|o.unique_id==1259319).unwrap();
        let new=|reason|Action::direct(Purpose::Guard,Step::Hold,0,reason);
        let hold=new("await sufficient field force:no reachable guard point");
        assert!(f>last);last=f;
        let plan=yield_gate(&v,u,&hold);
        tally[0]+=1;
        let idle_guard=idle(u)&&u.target_object==0;
        if idle_guard{tally[1]+=1;}
        if blocked_gate(&v,u).is_some(){tally[2]+=1;}
        let safe=[mid((182,168)),mid((182,170))].into_iter().filter(|&g|gate_step(&v,u,g)).collect::<Vec<_>>();
        let expected=blocked_gate(&v,u).is_some()&&!safe.is_empty();
        if expected{tally[3]+=1;}
        assert_eq!(plan.is_some(),expected,"f={f} role={}",allied::role_for(&v,u));
        assert_eq!(yield_gate(&v,u,&new("await minimum:no reachable guard point")).is_some(),expected);
        for why in ["await sufficient field force:frontier:radiation perimeter","await minimum:frontier:radiation perimeter"] {
            let mut perimeter=Action::direct(Purpose::Fire,Step::Hold,0,why);
            assert!(yield_gate(&v,u,&perimeter).is_none());
            perimeter.limits.radiation=true;
            assert_eq!(yield_gate(&v,u,&perimeter).is_some(),expected);
            perimeter.squad=1;
            assert!(yield_gate(&v,u,&perimeter).is_none());
            perimeter.squad=0;
            perimeter.target=1;
            assert!(yield_gate(&v,u,&perimeter).is_none());
        }
        assert!(yield_gate(&v,u,&new("await minimum:defend pressure")).is_none());
        assert!(yield_gate(&v,u,&new("withdraw:no reachable guard point")).is_none());
        let mut route=Action::direct(Purpose::Advance,Step::Hold,0,"T1TANK:direction route changed");
        assert!(yield_gate(&v,u,&route).is_none());
        route.squad=1;
        assert_eq!(yield_gate(&v,u,&route).is_some(),expected);
        route.safety=true;
        assert!(yield_gate(&v,u,&route).is_none());
        route.safety=false;route.target=u.pointer_self;
        assert!(yield_gate(&v,u,&route).is_none());
        route.target=0;route.step=Step::Attack;
        assert!(yield_gate(&v,u,&route).is_none());
        route.step=Step::Hold;route.reason="T1TANK:formation point under fire".into();
        assert!(yield_gate(&v,u,&route).is_none());
        let mut french=new("FRMOV:return:no reachable guard point");
        french.safety=true;
        let step=yield_gate(&v,u,&french);
        assert_eq!(step.is_some(),expected);
        if let Some(step)=step{
            assert_eq!(step.reason,"FRMOV:yield allied factory gate");
            assert!(step.safety&&step.limits.egress&&step.exact());
            assert_eq!(coordinates(step.goal().unwrap()),safe[0]);
            assert_eq!(step.limits.factory_gate,blocked_gate(&v,u));
        }
        for k in 0..11{
            let mut busy=french.clone();
            match k{
                0=>busy.escaping=true,1=>busy.stationary=true,2=>busy.limits.egress=true,
                3=>busy.limits.escape=true,4=>busy.squad=2,5=>busy.target=1,
                6=>busy.purpose=Purpose::Fire,7=>busy.reason="FRMOV:return".into(),
                8=>busy.reason="FRMOV:retreat:no reachable guard point".into(),
                9=>busy.reason="FRMOV:hold line".into(),
                _=>busy.step=Step::Move{goal:(10,10),alternatives:vec![],max:1.,stop:0.,exact:true},
            }
            assert!(yield_gate(&v,u,&busy).is_none());
        }
        let mut retreat=hold.clone();retreat.safety=true;
        assert!(yield_gate(&v,u,&retreat).is_none());
        let mut shot=hold.clone();shot.target=1;assert!(yield_gate(&v,u,&shot).is_none());
        for why in ["await sufficient field force:pressure return:no reachable guard point",
                    "await minimum:pressure return:no reachable guard point"]{
            let mut back=new(why);
            assert!(yield_gate(&v,u,&back).is_none());
            back.safety=true;
            let step=yield_gate(&v,u,&back);
            assert_eq!(step.is_some(),expected);
            if let Some(step)=step{
                assert!(step.safety&&step.limits.egress&&step.limits.radiation&&step.exact());
                assert_eq!(coordinates(step.goal().unwrap()),safe[0]);
                assert_eq!(step.limits.factory_gate,blocked_gate(&v,u));
            }
            for k in 0..8{
                let mut busy=back.clone();
                match k{
                    0=>busy.escaping=true,1=>busy.stationary=true,2=>busy.limits.egress=true,
                    3=>busy.limits.escape=true,4=>busy.squad=2,5=>busy.target=1,
                    6=>busy.purpose=Purpose::Fire,_=>busy.step=Step::Move{goal:(10,10),alternatives:vec![],max:1.,stop:0.,exact:true}
                }
                assert!(yield_gate(&v,u,&busy).is_none());
            }
        }
        if matches!(f,13542|14553|15799){assert!(plan.is_none()&&!idle_guard);}
        let ctx=Director::default();
        let mut dispatch=Dispatch::default();
        let act=||Actions::from([(u.pointer_self,hold.clone())]);
        assert!(dispatch.prepare(&v,&ctx,act(),&HashSet::from([u.pointer_self])).is_empty());
        if !expected{continue}
        assert!(idle_guard);
        let items=dispatch.prepare(&v,&ctx,act(),&HashSet::new());
        assert_eq!(items.len(),1,"f={f}");
        let i=&items[0];let q=&i.q;
        assert_eq!(i.a.limits.factory_gate.map(|x|x.1),Some(1255949));
        assert_eq!(q.goal.unwrap().z,-1255949);
        assert_eq!(point_of(q.goal),safe[0]);
        assert!(ctx.allowed(&v,u,&i.a,safe[0],false));
        assert!(!ctx.allowed(&v,u,&i.a,raw(u),false));
        tally[4]+=1;
    }
    println!("reserve gate {tally:?}");
    assert_eq!(tally[0],111);assert!(tally[3]>0);assert_eq!(tally[3],tally[4]);
}


// Keep the gun probe independent of the driving probe. Assigning a target
// to the turret must never replace the vehicle's destination.
#[test]
fn charge_gun_and_short_reinforcement_legs() {
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    let Some((mut w,_))=replay_setup() else {return};
    map(&mut w,false);
    let intel=crate::special::Intel::default();
    struct Driver {n:usize,queries:Vec<Vec<Probe>>,orders:Vec<Order>,lost:bool}
    impl Native for Driver {
        fn hold_marker(&self)->bool{true}
        fn write(&mut self,q:Order,_:&str)->bool{self.orders.push(q);true}
        fn reject(&mut self,_:&Object,_:&str,cause:&str,_:Option<Pos>){self.lost|=cause=="cannot crush";}
        fn query(&mut self,mut q:Query)->Result<Query>{
            self.queries.push(q.probes.clone());q.version=1;
            for r in &mut q.probes {
                r.valid=true;r.waypoint=r.goal;
                if self.n<4 {
                    r.reachable=true;r.can_attack=true;
                    r.can_crush=self.n!=3&&(r.target,r.target_id)==(102,1102);
                    r.in_range=self.n!=2&&r.target==101;
                }else{r.reachable=self.queries.len()>1;}
            }
            Ok(q)
        }
    }
    for n in 0..6 {
        let mut q=json!({"frame":30,"houses":[[1,1,false,0],[2,2,false,0],[3,3,false,2]],"units":[
            [100,1100,1,"HTNK",1,2688,2688,400,900,5,0,false,false],
            [101,1101,2,"HTNK",1,3968,2688,400,900,5,0,false,false]]});
        if n<4{q["units"].as_array_mut().unwrap().push(json!([102,1102,2,"DOG",1,5248,2688,100,200,5,0,false,false]));}
        let mut s=state(&mut w,&q);
        s.objects[0].opportunity_fire=true;
        let snap=fixture(&intel,&w,&s);
        let mut v=View::build(&snap,&s.houses[0]);
        // No alternative fighter can be selected in this variant.
        if n==0{v.enemy.clear();}
        let mut ctx=Director::default();ctx.begin(&v,&[]);
        let mut dispatch=Dispatch::default();
        let mut io=Driver{n,queries:vec![],orders:vec![],lost:false};
        let (goal,max,target,why)=if n<4{((5632,2688),15.,102,"")}else{((10880,8832),41.,0,"reinforce squad")};
        let mut a=Action::direct(Purpose::Advance,Step::Move{goal,stop:0.,max,alternatives:vec![],exact:false},target,why);
        a.limits.crush=n<4;a.tower_safe=true;
        if n==4{
            let r=Probe{max_cells:max,..Default::default()};
            assert_eq!(shorter(&a,&s.objects[0],&r).len(),2);
            for flag in 0..14 {
                let mut guarded=a.clone();
                match flag {
                    0=>guarded.safety=true,
                    1=>guarded.limits.egress=true,
                    2=>guarded.budget=Some((goal,41.)),
                    3=>if let Step::Move{exact,..}=&mut guarded.step{*exact=true},
                    4=>guarded.limits.radiation=true,
                    5=>guarded.limits.cost=Some(1.),
                    6=>guarded.escaping=true,
                    7=>guarded.limits.escape=true,
                    8=>guarded.limits.rerouted=true,
                    9=>guarded.threats.push((101,6.)),
                    10=>guarded.tower_safe=false,
                    11=>guarded.reason="advance".into(),
                    12=>guarded.limits.crush=true,
                    _=>if let Step::Move{alternatives,..}=&mut guarded.step{alternatives.push(goal)},
                }
                assert!(shorter(&guarded,&s.objects[0],&r).is_empty());
            }
        }
        let mut cmd=Commands::default();cmd.orders.insert(100,a);
        let excluded=if n==5{HashSet::from([100])}else{HashSet::new()};
        dispatch.submit(&v,&mut ctx,&mut io,cmd,&excluded).unwrap();
        let codes=io.orders.iter().map(|o|o.kind).collect::<Vec<_>>();
        if n<4 {
            let probes=&io.queries[0];
            assert_eq!((probes[0].target,probes[0].target_id),(102,1102));
            assert_eq!(io.lost,n==3);
            if n!=0 {
                assert_eq!(probes.iter().map(|p|p.target).collect::<Vec<_>>(),[102,101]);
                assert!(probes[1].goal.is_none());
            }
            if n==3 {assert!(io.orders.iter().all(|o|(o.x,o.y)!=goal));}
            else if n==1 {
                assert_eq!(codes,[0x77,0x7e]);
                assert_eq!((io.orders[1].target,io.orders[1].flag),(101,1101));
            }else{assert_eq!(codes,[0x77]);}
        } else if n==4 {
            assert_eq!(io.queries.iter().map(Vec::len).collect::<Vec<_>>(),[1,2]);
            assert!(io.queries[1].iter().all(|q|q.max_cells<=10.&&q.unique_id==1100));
            assert_eq!(codes,[0x77]);
            assert!(d(vector(goal),(io.orders[0].x,io.orders[0].y))<d(vector(goal),raw(&s.objects[0])));
            assert_eq!(dispatch.routes[&100].goal,vector(goal));
        } else{assert!(codes.is_empty());}
    }
}

#[test]
fn moving_gun_respects_the_disks_building_exclusion() {
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    let Some((mut w,_))=replay_setup() else {return};
    map(&mut w,false);
    let intel=crate::special::Intel::default();
    for name in ["DISK","HTNK"] {
        let mut s=state(&mut w,&json!({"frame":30,"houses":[[1,1,false,0],[2,2,false,0]],"units":[
            [100,1100,1,name,if name=="DISK"{3}else{1},2688,2688,400,900,5,0,false,false],
            [101,1101,2,"HTNK",1,3200,2688,400,900,5,0,false,false],
            [102,1102,2,"NACNST",1,2688,3200,1000,3000,5,0,false,false]]}));
        s.objects[0].opportunity_fire=true;
        let snap=fixture(&intel,&w,&s);
        let mut v=View::build(&snap,&s.houses[0]);
        let (u,t,b)=(&s.objects[0],&s.objects[1],&s.objects[2]);
        assert!(v.in_range(u,t)&&v.in_range(u,b));
        let mut a=Action::direct(Purpose::Advance,Step::Move{goal:(4700,5500),stop:0.,max:30.,alternatives:vec![],exact:false},102,"advance");
        assert_eq!(gun(&v,u,&a),Some(if name=="DISK"{identity(t)}else{identity(b)}));
        a.target=101;
        assert_eq!(gun(&v,u,&a),Some(identity(t)));
        a.target=0;
        v.enemy.retain(|o|o.object_type==6);
        assert_eq!(gun(&v,u,&a),if name=="DISK"{None}else{Some(identity(b))});
    }
}


#[test]
fn early_desolator_uses_the_checked_infantry_order() {
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    let Some((mut w,_))=replay_setup() else {return};
    map(&mut w,false);
    let intel=crate::special::Intel::default();
    #[derive(Default)]
    struct Receipt {orders:Vec<Order>,reads:usize,reject:bool}
    impl Native for Receipt {
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query> {
            self.reads+=1;q.version=1;
            for p in &mut q.probes{p.valid=true;p.reachable=true;p.waypoint=p.goal;}
            Ok(q)
        }
        fn write(&mut self,q:Order,_:&str)->bool{
            self.orders.push(q);
            !self.reject||self.orders.len()>1
        }
    }
    for tower in [true,false] {
        let mut input=json!({"frame":30,"houses":[[1,1,false,8],[2,2,false,0],[3,3,false,2]],
            "units":[[100,1100,1,"NACNST",1,1408,5248,1000,3000,5,0,false,false],
            [101,1101,1,"DESO",1,4736,5248,150,600,5,0,false,false],
            [102,1102,2,"DISK",3,12416,5248,600,1750,5,0,false,false]]});
        if tower {input["units"].as_array_mut().unwrap().push(json!([103,1103,2,"YAGGUN",1,11648,3712,810,1000,5,0,false,false]));}
        let mut s=state(&mut w,&input);
        s.objects[1].immune_radiation=true;
        let snap=fixture(&intel,&w,&s);
        let v=View::build(&snap,&s.houses[0]);
        for reject in [false,true] {
            let mut ctx=Director::default();
            let mut dispatch=Dispatch::default();
            let mut io=Receipt{reject,..Default::default()};
            let mut cmd=ctx.start(&v,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
            let mut emitted=vec![];
            loop {
                let more=ctx.waiting();
                cmd.orders.retain(|p,_|*p==101);
                if let Some(a)=cmd.orders.get(&101){
                    assert_eq!(a.reason,"FUSHE:avoid");
                    assert_eq!(a.goal(),Some((2688.,5248.)));
                    assert_eq!(a.tower_safe,tower);
                    assert_eq!(a.limits.pressure,tower);
                    emitted.push(a.clone());
                }
                dispatch.submit(&v,&mut ctx,&mut io,cmd,&Default::default()).unwrap();
                if !more{break}
                cmd=ctx.resume(&v).unwrap();
            }
            assert_eq!(emitted.len(),2);
            assert!(emitted[0]==emitted[1]);
            assert_eq!(io.orders.len(),if reject{2}else{1});
            assert_eq!(io.reads,io.orders.len());
            assert!(io.orders.iter().all(|o|o.heap==1101&&o.kind==if tower{0x79}else{2}));
        }
    }
}


#[test]
fn regression28_spare_flak_tracks_join_an_unassigned_column(){
    use super::super::{coordination::tests::{map,state},desolator::tests::fixture,escort};
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let country=w.cfg.tactical.entry("Arabs".into()).or_default();
    country.insert("HTK".into(),"COUNTER_AA,0".into());
    country.insert("HTNK".into(),"T1TANK,3".into());
    let s=state(&mut w,&json!({"houses":[[1,1,false,0],[2,2,false,0]],"frame":100,"units":[
        [100,1100,1,"NACNST",1,1152,5248,1000,3000,5,0,false,false],
        [101,1101,1,"HTNK",1,5760,5248,400,900,5,0,false,false],
        [102,1102,1,"HTNK",1,5248,5248,400,900,5,0,false,false],
        [103,1103,1,"HTK",1,4736,5248,180,500,5,0,false,false],
        [104,1104,2,"HTNK",1,7552,5248,400,900,5,0,false,false]]}));
    let intel=crate::special::Intel::default();
    let mut snap=fixture(&intel,&w,&s);
    snap.troops.list.clear();snap.troops.index.clear();
    for (owner,members)in [(1,vec![101,102,103]),(2,vec![104])]{
        for &p in &members{snap.troops.index.insert(p,snap.troops.list.len());}
        snap.troops.list.push(crate::brain::units::Troop{id:members[0],owner,domain:1,members});
    }
    let v=View::build(&snap,&s.houses[0]);
    let team=(101..=103).map(|p|snap.index[&p]).collect::<Vec<_>>();
    for (required,excluded,join)in [(0,false,true),(1,false,false),(0,true,false)]{
        let mut d=Director::default();d.awareness.owners=vec![1];
        if excluded{d.awareness.excluded.insert(103);}
        d.escorts.assign(&v,&team,&HashMap::from([((1,"HTK".to_string()),required)]));
        let mut orders=Actions::new();
        for &u in &team{
            let why=if u.pointer_self==103{"MEIQIU2:follow"}else{"T1TANK:advance"};
            orders.insert(u.pointer_self,escort::moving(u,(10880.,5248.),0,why));
        }
        d.compact(&v,&mut orders).unwrap();
        assert_eq!(orders.values().filter(|a|a.reason.ends_with(":formation assemble")).count(),if join{3}else{0});
        assert_eq!(orders[&103].goal(),Some(if join{(5248.,5555.2)}else{(10880.,5248.)}));
    }
}

#[test]
fn regression28_blocked_short_retreat_checks_the_stationary_destination(){
    use super::super::{coordination::tests::{map,state},desolator::tests::fixture};
    #[derive(Default)]
    struct Blocked{marker:bool,probes:Vec<Probe>,reasons:Vec<String>,orders:Vec<Order>}
    impl Native for Blocked{
        fn hold_marker(&self)->bool{self.marker}
        fn query(&mut self,mut q:Query)->Result<Query>{
            self.probes.extend(q.probes.iter().cloned());q.version=1;
            for p in &mut q.probes{p.valid=true;p.reachable=false;p.can_attack=true;p.in_range=true;}
            Ok(q)
        }
        fn reject(&mut self,_:&Object,_:&str,cause:&str,_:Option<Pos>){self.reasons.push(cause.into());}
        fn write(&mut self,q:Order,_:&str)->bool{self.orders.push(q);true}
    }
    let Some((mut w,_))=replay_setup()else{return};map(&mut w,false);
    let s=state(&mut w,&json!({"houses":[[1,1,false,0],[2,2,false,0]],"frame":30,"units":[
        [100,1100,1,"HTNK",1,2688,2688,400,900,1,101,false,false],
        [101,1101,2,"HTNK",1,3968,2688,400,900,5,0,false,false]]}));
    let intel=crate::special::Intel::default();
    let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);
    for marker in [true,false]{
        for blocked in [true,false]{
            let mut d=Director::default();let mut io=Blocked{marker,..Default::default()};
            let mut cmd=Commands::default();
            let mut a=Action::direct(Purpose::Withdrawal,Step::Hold,101,"T1TANK:screen disengage");
            a.safety=true;
            if blocked{a.precise=Some(((2688.,2688.),vec![]));a.limits.hold_probe_max=32.;}
            cmd.orders.insert(100,a);
            Dispatch::default().submit(&v,&mut d,&mut io,cmd,&Default::default()).unwrap();
            assert_eq!((io.probes.len(),io.orders.len()),(1,1));
            let q=&io.probes[0];
            if blocked{
                assert_eq!(q.goal.map(|p|(p.x,p.y)),Some((2688,2688)));
                assert_eq!(q.max_cells,32.);
                assert_eq!(io.reasons,["no route","unsafe advance cancelled"]);
            }else{assert!(q.goal.is_none()&&io.reasons.is_empty());}
            let o=io.orders[0];
            assert_eq!((o.actor,o.heap,o.kind,o.x,o.y,o.z),(100,1100,0x77,2688,2688,if marker{0x484f4c44}else{0}));
        }
    }
}


#[test]
fn regression28_move_destination_validates_known_zero_and_missing_observation_separately(){
    let goal=(6784,2688);
    let u=Object{current_mission:2,movement_domain:1,..Default::default()};
    let mut a=Action::direct(Purpose::Advance,Step::Move{goal,stop:0.,max:0.,exact:false,alternatives:vec![]},0,"T1TANK:advance");
    assert!(a.active_destination(&u,goal,None));
    assert!(!a.matches_destination(&u,goal));
    assert!(!a.active_destination(&u,goal,Some((0,0))));
    assert!(a.active_destination(&u,goal,Some((6784+65,2688-12))));
    assert!(!a.active_destination(&u,goal,Some((6784+256,2688))));
    a.reason="WUZHI:hover".into();
    let u=Object{movement_domain:3,..u};
    assert!(a.active_destination(&u,goal,Some((6784+256,2688-256))));
    assert!(!a.active_destination(&u,goal,Some((6784+512,2688))));
}

#[test]
fn regression28_far_move_rechecks_assignment_identity_and_retreat(){
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    let Some((mut w,_))=replay_setup()else{return};map(&mut w,false);
    let s=state(&mut w,&json!({"houses":[[1,1,false,0],[2,2,false,0]],"frame":30,"units":[
        [100,1100,1,"HTNK",1,2688,2688,400,900,5,0,false,false],
        [102,1102,2,"HTNK",1,18048,2688,400,900,5,0,false,false]]}));
    let intel=crate::special::Intel::default();
    let snap=fixture(&intel,&w,&s);let v=View::build(&snap,&s.houses[0]);let u=snap.index[&100];
    let goal=(14976,2688);let leg=(8832,2688);
    for cause in 0..=4{
        let mut d=Director::default();d.awareness.owners=vec![1];
        let mut team=Squad{id:2,target:102,members:[100].into(),launched:true,..Default::default()};
        team.state.task=Assignment::Far;team.state.route.goals.insert(100,goal);
        team.state.route.path=Some((10..=58).map(|i|(i*256+128,2688)).collect());
        d.roster.squads.push(team);
        d.identities.insert(100,1100);
        assert_eq!(d.far_index(&v,u,goal),Some(0));
        match cause{
            1=>{d.awareness.excluded.insert(100);assert!(d.taken(100));}
            2=>{d.identities.insert(100,1101);}
            3=>d.roster.squads[0].retreat=true,
            4=>d.roster.squads[0].state.released=true,
            _=>{}
        }
        let a=Action::direct(Purpose::Advance,Step::Move{goal,stop:0.5,max:49.,exact:false,alternatives:vec![leg]},0,"T1TANK:advance far side");
        let accepted=d.playback_vehicle_leg(&v,u,&a,leg,&[(goal,true,false,None),(leg,true,true,Some(leg))]);
        assert_eq!(accepted,cause==0);
        assert_eq!(d.roster.squads[0].state.route.goals[&100],if cause==0{leg}else{goal});
    }
}


#[test]
fn preview_deduplicates_the_request_before_a_traffic_detour(){
    use super::super::coordination::tests::{state,map};
    #[derive(Default)]
    struct Count{reads:Vec<Pos>,sent:Vec<Order>,fail:bool}
    impl Native for Count{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,mut q:Query)->Result<Query>{
            q.version=1;
            for p in &mut q.probes{
                self.reads.push(point_of(p.goal));p.valid=true;p.reachable=true;p.waypoint=p.goal;
            }
            Ok(q)
        }
        fn write(&mut self,q:Order,_:&str)->bool{self.sent.push(q);!std::mem::take(&mut self.fail)}
    }
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let game=state(&mut w,&json!({"frame":300,"houses":[[1,1,false,0],[2,2,false,0]],"units":[
        [100,1100,1,"HTNK",1,2688,2688,400,900,5,0,false,false],
        [101,1101,1,"HTNK",1,2944,2688,400,900,5,0,false,false]]}));
    let intel=crate::special::Intel::default();
    let snap=Snap::new(&intel,&w,&game,&[],[!0;4],0,vec![]);
    let v=View::build(&snap,&game.houses[0]);
    for mode in 0..4{
        let mut ctx=Director::default();ctx.awareness.owners=vec![1];ctx.flags.serving=true;
        let mut disp=Dispatch::default();let mut io=Count{fail:mode==1,..Default::default()};
        let goal=mid((36,10));let order=|dest|Action::direct(Purpose::Advance,
            Step::Move{goal:dest,stop:0.,max:0.,exact:false,alternatives:vec![]},0,"COORD:gather");
        disp.progress.insert(100,(1100,mid((10,10)),1));
        disp.routes.insert(100,Route{uid:1100,kind:Move,goal:vector(goal),actual:goal,frame:1,leg_since:1,stop:0.,max:0.});
        let batch=|g|[(100,order(g))].into_iter().collect::<Actions>();
        disp.execute(&v,&mut ctx,&mut io,batch(goal),&HashSet::new()).unwrap();
        assert_eq!(io.sent.len(),1);
        assert_ne!(io.reads[0],goal);
        assert_eq!((io.sent[0].x,io.sent[0].y),io.reads[0]);
        ctx.flags.serving=false;
        let calls=io.reads.len();
        if mode==3{disp.sent.remove(&100);}
        let next=if mode==2{mid((15,35))}else{goal};
        disp.execute(&v,&mut ctx,&mut io,batch(next),&HashSet::new()).unwrap();
        if mode==0{
            assert_eq!(io.reads.len(),calls);assert_eq!(io.sent.len(),1);
        }else{
            assert!(io.reads.len()>calls,"lost a live request {mode}");
            if mode==1{assert_eq!(io.sent.len(),2);}
        }
    }
}


#[test]
fn temporary_radiation_escape_preserves_the_assembling_wing() {
    use super::super::coordination::tests::{map,state};
    use super::super::desolator::tests::fixture;
    use crate::brain::directions::{member,Squad};
    let Some((mut w,_))=replay_setup() else{return};
    map(&mut w,false);
    w.cfg.tactical.entry("Arabs".into()).or_default().insert("HTNK".into(),"T1TANK,3".into());
    let input=json!({"frame":30,"houses":[[1,1,false,0],[2,2,false,0],[3,3,false,2]],
        "units":[[100,1100,1,"NACNST",1,1664,5760,1000,3000,5,0,false,false],
        [102,1102,2,"GAREFN",1,14208,1152,1000,2000,5,0,false,false],
        [116,1116,1,"HTNK",1,3200,5760,400,900,5,0,false,false],
        [117,1117,1,"HTNK",1,3251,5760,400,900,5,0,false,false],
        [118,1118,1,"HTNK",1,3302,5760,400,900,5,0,false,false]]});
    let s=state(&mut w,&input);
    let intel=crate::special::Intel::default();
    let snap=fixture(&intel,&w,&s);
    let v=View::build(&snap,&s.houses[0]);
    for intact in [true,false] {
        let mut d=Director::default();
        d.awareness.owners=vec![1];
        let mut g=Squad::default();
        g.id=1;g.target=102;g.state.task=super::super::Assignment::Direction;
        let team:Vec<_>=(if intact{116..=118}else{117..=118}).map(|p|snap.index[&p]).collect();
        for u in &team {g.members.insert(u.pointer_self);d.identities.insert(u.pointer_self,u.unique_id);}
        d.roster.squads.push(g);
        d.prepare(&v,&team,&[1],&Default::default());
        let all=team.iter().map(|&o|(o.pointer_self,member(&v,o,&d.env.reach))).collect();
        let mut steps=Actions::new();
        for u in &team {
            if u.pointer_self==118 {continue}
            let mut a=Action::direct(Purpose::Guard,Step::Move{goal:(3584,4608),stop:0.,exact:false,max:0.,alternatives:vec![]},0,"T1TANK:radiation escape");
            a.safety=true;a.limits.escape=true;
            d.protection.urgent.insert(u.pointer_self,a.clone());
            steps.insert(u.pointer_self,a);
        }
        d.command(&v,0,&all,&mut steps).unwrap();
        let g=&d.roster.squads[0];
        assert_eq!(g.retreat||g.state.released,!intact);
        if intact {
            assert_eq!(g.members.len(),3);
            assert!(!g.launched);
            assert_eq!(steps[&118].reason,"T1TANK:DESO regroup");
            for p in [116,117] {assert_eq!(steps[&p].goal(),Some((3584.,4608.)));}
        }
    }
}

#[test]
fn factory_track_requires_an_idle_stalled_product_and_clear_door(){
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let dir=root.join("rooms/egypt-28q-ex130-a");
    if !dir.join("decisions.bin").exists(){return}
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&dir,pid,&init);
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let intel=crate::special::Intel::default();
    let bytes=load("decisions.bin");let mut stream=bytes.as_slice();
    let initial=loop{
        let n=u32::from_le_bytes(stream[..4].try_into().unwrap()) as usize;
        let s=GameState::decode(&stream[4..4+n]).unwrap();stream=&stream[4+n..];
        if s.current_frame>=120{break s}
    };
    let mut tested=0;
    for case in 0..25{
        let mut s=initial.clone();
        let k=s.objects.iter().position(|u|u.unique_id==1039190).unwrap();
        let j=s.objects.iter().position(|u|u.unique_id==1039221).unwrap();
        let truck=&mut s.objects[k];
        match case {
            1=>truck.first_radio_link=1,2=>truck.coordinates.as_mut().unwrap().x+=2,
            3=>truck.destination=Some(coords(mid((106,73)))),4=>truck.current_mission=2,
            5=>truck.transporter=1,6=>truck.is_harvester=true,7=>truck.target_object=1,
            8=>truck.berserk=true,9=>truck.mind_controlled=true,10=>truck.parasite_eating_me=1,
            11=>truck.pointer_house=5,12=>s.objects[j].pointer_house=5,
            13|14|15=>{
                let mut block=truck.clone();block.unique_id+=100000;block.pointer_self+=100000;
                block.coordinates=Some(coords(mid((106+case-13,73))));s.objects.push(block);
            }
            16=>truck.deployed=true,17=>truck.health=0,18=>truck.on_bridge=true,_=>{}
        }
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let h=s.houses.iter().find(|x|x.array_index==1).unwrap();
        let v=View::build(&snap,h);
        let u=&s.objects[k];let b=&s.objects[j];
        let p=mid((110,73));
        if (1..=18).contains(&case){assert_eq!(crate::brain::clearance::loading_lane(&v,u,b),None,"case {case}");tested+=1;continue}
        let g=crate::brain::clearance::loading_lane(&v,u,b);assert_eq!(g,Some(p));
        let mut reply=Probe{unit:u.pointer_self,unique_id:u.unique_id,waypoint:Some(coords(p)),reachable:true,valid:true,distance_cells:5.,..Default::default()};
        let query=Probe{unit:u.pointer_self,unique_id:u.unique_id,owner:h.self_,goal:Some(coords(p)),max_cells:24.,..Default::default()};
        let mut key=Some(identity(b));
        match case{
            19=>reply.waypoint=Some(coords(mid((109,73)))),20=>reply.distance_cells=6.,21=>reply.reachable=false,
            22=>key=Some((b.pointer_self,b.unique_id+1)),23=>key=None,24=>reply.unique_id+=1,_=>{}
        }
        let o=Order::unit(1,u,0x77).pos(p.0,p.1);
        let z=factory_order(&v,u,key,&query,&reply,o);
        assert_eq!(z.z==crate::bridge::YARD_EXIT,case==0,"case {case}");
        assert_eq!(z.flag,if case==0{b.unique_id}else{0});
        tested+=1;
    }
    assert_eq!(tested,25);
}

#[test]
fn interrupted_factory_order_needs_an_empty_checked_lane_and_a_stall(){
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let dir=root.join("rooms/egypt-29-eg16-a");
    if !dir.join("decisions.bin").exists(){return}
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,
        &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&x|x==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&dir,pid,&init);
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let intel=crate::special::Intel::default();
    let bytes=load("decisions.bin");let mut stream=bytes.as_slice();
    let mut good=0;
    let mut covered=0;
    let mut saved=None;
    while !stream.is_empty(){
        let n=u32::from_le_bytes(stream[..4].try_into().unwrap()) as usize;
        let s=GameState::decode(&stream[4..4+n]).unwrap();stream=&stream[4+n..];
        if s.current_frame<120 {continue}
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,s.houses.iter().find(|x|x.array_index==1).unwrap());
        for (uid,id) in [(1039194,1039245),(1039193,1039228)]{
            let u=s.objects.iter().find(|u|u.unique_id==uid).unwrap();
            let b=s.objects.iter().find(|o|o.unique_id==id).unwrap();
            let dest=point_of(u.destination);
            let lane=crate::brain::clearance::stalled_lane(&v,u,b);
            if dest!=(0,0){assert_eq!(lane,None);covered+=1;}
            if u.current_mission!=11{continue}
            assert_eq!(crate::brain::clearance::loading_lane(&v,u,b),None);
            if let Some(p)=lane{
                assert_eq!(p,(raw(u).0+1280,raw(u).1));
                good+=1;
                if uid==1039194 && saved.is_none(){saved=Some(s.clone())}
            }
        }
    }
    println!("factory stalled {good} active {covered}");
    assert!(good>0);
    let initial=saved.unwrap();
    for mission in [2,11]{
        for fault in 0..27{
            let mut s=initial.clone();
            let k=s.objects.iter().position(|u|u.unique_id==1039194).unwrap();
            let j=s.objects.iter().position(|u|u.unique_id==1039245).unwrap();
            let car=&mut s.objects[k];
            car.current_mission=mission;
            let goal=mid((110,73));
            match fault{
                1=>car.first_radio_link=1,2=>car.coordinates.as_mut().unwrap().x+=1,
                3=>car.destination=Some(coords(goal)),4=>car.speed_percentage=0.25,
                5=>car.transporter=1,6=>car.is_harvester=true,7=>car.target_object=777,
                8=>car.berserk=true,9=>car.mind_controlled=true,10=>car.parasite_eating_me=1,
                11=>car.pointer_house=9,12=>s.objects[j].pointer_house=9,
                13..=17=>{
                    let mut block=car.clone();block.unique_id+=100000;block.pointer_self+=100000;
                    block.coordinates=Some(coords(mid((106+fault-13,73))));s.objects.push(block);
                }
                18=>car.current_mission=1,19=>car.deployed=true,20=>car.on_bridge=true,
                21=>car.destination=Some(coords(raw(car))),_=>{}
            }
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,s.houses.iter().find(|x|x.array_index==1).unwrap());
            let u=&s.objects[k];let b=&s.objects[j];
            let lane=crate::brain::clearance::stalled_lane(&v,u,b);
            if (1..=21).contains(&fault){assert!(lane.is_none(),"case {fault}");continue}
            assert_eq!(lane,Some(goal));
            let query=Probe{unit:u.pointer_self,unique_id:u.unique_id,owner:v.h.self_,goal:Some(coords(goal)),max_cells:24.,..Default::default()};
            let mut reply=Probe{unit:u.pointer_self,unique_id:u.unique_id,waypoint:Some(coords(goal)),reachable:true,valid:true,distance_cells:5.,..Default::default()};
            let mut key=Some(identity(b));
            match fault{
                22=>key=None,23=>key=Some((b.pointer_self,b.unique_id+1)),24=>reply.unique_id+=1,
                25=>reply.distance_cells=6.,26=>reply.waypoint=Some(coords(mid((109,73)))),_=>{}
            }
            let mut a=Action::direct(Purpose::Advance,Step::Move{goal,exact:false,stop:0.,max:24.,alternatives:vec![]},0,"T1TANK:clear warfactory");
            a.limits.egress=true;a.limits.factory_source=key;
            assert_eq!(product_leg(&v,u,&a,goal,&query,&reply),fault==0,"product {mission} {fault}");
            let order=Order::unit(1,u,0x77).pos(goal.0,goal.1);
            let out=factory_order(&v,u,key,&query,&reply,order);
            assert_eq!(out.z==crate::bridge::YARD_EXIT,fault==0,"order {mission} {fault}");
            assert_eq!(out.flag,if fault==0{b.unique_id}else{0});
        }
    }
}
