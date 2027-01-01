// Differential checks using the isolated commander's requests and leases.
use serde_json::Value;
fn capt24_rows(key:&str)->Vec<Value>{
    let dir=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("resume24/capt24b");
    serde_json::from_slice(&std::fs::read(dir.join(format!("{key}.json"))).unwrap()).unwrap()
}
#[derive(Default)]
struct Capt24Log(Vec<Order>);
impl Native for Capt24Log{
    fn query(&mut self,_:ManeuverQuery)->Result<ManeuverQuery>{panic!("unexpected route request")}
    fn hold_marker(&self)->bool{true}
    fn write(&mut self,q:Order,_:&str)->bool{self.0.push(q);true}
}
#[test]
fn capt24_routes_and_ties(){
    let Some((mut w,_))=replay_setup()else{return};
    let rows=capt24_rows("route");assert_eq!(rows.len(),288);
    let i=Intel::default();
    let mut issues=vec![];
    for cliff in [false,true]{
        map(&mut w,cliff);
        for row in rows.iter().filter(|r|r["cliff"]==cliff){
            let mut s=state(&mut w,&row["state"]);s.houses[0].faction="YuriCountry".into();
            let snap=Snap::new(&i,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let order:Vec<u32>=serde_json::from_value(row["stations"].clone()).unwrap();
            let stations=order.iter().map(|n|snap.index[n]).collect::<Vec<_>>();
            let got=Control::default().route(&v,&s.objects[0],&stations,false);
            let expected=&row["result"];
            let ok=if let Some((t,b))=got{
                expected[0].as_f64().is_some_and(|n|(n-t).abs()<1e-6)&&expected[1]==b.pointer_self
            }else{expected[0].is_null()&&expected[1].is_null()};
            if !ok{issues.push(format!("{} cliff={cliff} {order:?} want {expected} got {:?}",row["state"]["units"][0][3],got.map(|(t,b)|(t,b.pointer_self))));}
        }
    }
    assert!(issues.is_empty(),"{} {:?}",issues.len(),&issues[..issues.len().min(8)]);
}

#[test]
fn capt24_actual_hold_helper_and_approach(){
    let Some((mut w,_))=replay_setup()else{return};
    let rows=capt24_rows("overload");assert_eq!(rows.len(),238);
    let(_,template,_)=scenario(&mut w,"MIND");
    let mut issues=vec![];
    for r in &rows{
        let mut s=state(&mut w,&r["state"]);
        s.houses[0].faction="YuriCountry".into();
        for u in &mut s.objects[1..5]{u.mind_controlled=true;}
        let c=&r["captives"][0];
        let mut intel=Intel{frame:s.current_frame,..Default::default()};
        let mut row=template.controllers[0].clone();row.house=s.houses[0].array_index;
        row.ptr=c[1].as_u64().unwrap() as u32;row.uid=c[2].as_u64().unwrap()as u32;
        row.owned=serde_json::from_value(c[5].clone()).unwrap();
        intel.controllers.push(row);
        let mut b=Brain::new(s.houses[0].array_index,s.houses[0].self_);
        b.tasks.tasks.insert("MastermindOverload".into(),example("MastermindOverload","MIND",(0,0),(0,0)));
        let helper=id(&s.objects[5]);
        if r["block"]=="member"{b.operations.members.insert(helper);}
        if r["block"]=="reactive"{b.reaction.active.insert(helper);}
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);let v=View::build(&snap,&s.houses[0]);
        b.reaction.last=Some(v.f);
        b.prepare_captives(&v,&mut Plan::default());
        let mut keys=vec![];
        for (&actor,&(task,dest)) in &b.reaction.prisoners.jobs{
            let duty=match task{Duty::Victim=>"overload target",Duty::Cover=>"overload fire",_=>"unexpected"};
            keys.push((actor,duty,dest));
            assert_eq!(b.operations.captives.get(&actor),Some(&(v.f+45)));
        }
        keys.sort();
        let mut actions=vec![];
        let mut log=Capt24Log::default();
        for a in std::mem::take(&mut b.reaction.prisoners.requests){
            match a{
                Action::Travel(k,goal,stop,why)=>actions.push(json!(["travel",k.0,goal,stop,why])),
                command=>{
                    b.reaction.prisoners.requests.push(command);
                    b.reaction.apply_captives(&v,&mut log,false).unwrap();
                    let q=log.0.pop().unwrap();
                    if q.kind==0x7a{
                        actions.push(json!(["order",q.actor,q.kind,null,null,q.flag==0x5146]));
                    }else{
                        actions.push(json!(["order",q.actor,q.kind,q.target,q.flag,false]));
                    }
                }
            }
        }
        if r["expected"]!=json!(actions)||r["jobs"]!=json!(keys){
            issues.push(format!("{} {} {} want {} got {actions:?} {keys:?}",r["helper"],r["dist"],r["block"],r["expected"]));
        }
    }
    assert!(issues.is_empty(),"{} {:?}",issues.len(),&issues[..issues.len().min(4)]);
}

#[test]
fn capt24_sides_entry_retry_and_stamps(){
    let Some((mut w,_))=replay_setup()else{return};
    let rows=capt24_rows("approach");
    let mut mismatches=vec![];
    let mut decisions=0;
    for (n,r)in rows.iter().enumerate(){
        map(&mut w,r["cliff"]==true);
        let mut s=state(&mut w,&r["state"]);
        s.houses[0].faction="YuriCountry".into();s.objects[0].mind_controlled=true;
        let mut b=Brain::new(1,s.houses[0].self_);
        let info=Intel::default();
        let mut log=Capt24Log::default();
        for row in r["steps"].as_array().unwrap(){
            s.current_frame=row[0].as_u64().unwrap() as u32;
            let snap=Snap::new(&info,&w,&s,&[],[!0;4],0,vec![]);let v=View::build(&snap,&s.houses[0]);
            let (u,site)=(&s.objects[0],&s.objects[1]);
            let prisoner=&mut b.reaction.prisoners;
            let admitted=prisoner.route(&v,u,&[site],false).is_some()&&prisoner.approach(&v,u,site);
            let mut events=vec![];
            for a in std::mem::take(&mut prisoner.requests){
                match a{
                    Action::Approach(k,to,q)=>{
                        assert_eq!((k,to),(id(u),id(site)));
                        if let Some(dest)=q{events.push(json!(["travel",k.0,dest,0.5,"grinder approach"]));}
                        else{events.push(json!(["travel",k.0,raw(site),2,"to grinder"]));}
                    }
                    Action::Direct(..)=>{
                        b.reaction.prisoners.requests.push(a);
                        b.reaction.apply_captives(&v,&mut log,false).unwrap();
                        if let Some(q)=log.0.pop(){events.push(json!(["order",q.actor,q.kind,q.target,q.flag,false]));}
                    }
                    _=>panic!("unexpected duty")
                }
            }
            let a=b.reaction.prisoners.pairs.get(&(id(u),id(site)));
            let mut sides:Vec<_>=a.into_iter().flat_map(|p|p.tried.iter().copied()).collect();
            sides.sort();
            let got=json!([s.current_frame,admitted,events,a.map(|p|p.last),a.and_then(|p|p.goal),
                a.and_then(|p|p.retry.as_ref()).map_or(0,|p|p.0),sides]);
            if got!=*row{mismatches.push(format!("{n} {got} want {row}"));}
            decisions+=1;
        }
    }
    assert_eq!(decisions,288);
    assert!(mismatches.is_empty(),"{} {:?}",mismatches.len(),&mismatches[..mismatches.len().min(5)]);
}

#[test]
fn capt24_lease_and_emergency_wins(){
    let Some((mut w,_))=replay_setup()else{return};
    let (mut s,mut source,mut b)=scenario(&mut w,"YURI");
    let owner=id(&s.objects[1]);
    source.controllers[0].owned.truncate(1);source.controllers[0].count=1;
    s.objects[6].on_map=true;
    let turn=|s:&GameState,b:&mut Brain,w:&World,i:&Intel,scheduled:bool|{
        let snap=Snap::new(i,w,s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        if scheduled{b.reaction.last=Some(v.f);}
        let mut p=Plan::default();
        p.orders.push(Order::unit(v.h.array_index,&s.objects[1],2));
        b.prepare_captives(&v,&mut p);
        p
    };
    let p=turn(&s,&mut b,&w,&source,true);
    assert!(p.orders.is_empty()&&p.cancel_moves.contains(&owner.0));
    assert!(b.operations.claimed(&s.objects[1],644));
    // maneuver_execution.excluded holds through the recorded end frame.
    assert!(b.operations.claimed(&s.objects[1],645));
    assert!(!b.operations.claimed(&s.objects[1],646));
    let mut changed=s.objects[1].clone();changed.unique_id+=1;
    assert!(!b.operations.claimed(&changed,645));
    let mut next=s.clone();next.current_frame+=1;
    next.objects[1].unique_id+=123;
    let p=turn(&next,&mut b,&w,&source,false);
    assert!(!p.cancel_moves.contains(&owner.0)&&p.orders.len()==1,"replacement vehicle must keep its own queued move");
    s.current_frame=615;source.frame=615;
    let _=turn(&s,&mut b,&w,&source,true);
    b.operations.claim(&s.objects[1],800);
    b.reaction.active.insert(owner);
    let p=turn(&s,&mut b,&w,&source,true);
    assert!(!p.cancel_moves.contains(&owner.0)&&p.orders.len()==1);
    assert!(b.reaction.prisoners.jobs.is_empty()&&b.reaction.prisoners.requests.is_empty());
    assert!(b.operations.captives.is_empty()&&b.operations.claimed(&s.objects[1],799));
    assert!(b.operations.claimed(&s.objects[1],800));
    assert!(!b.operations.claimed(&s.objects[1],801));
    assert!(!b.operations.claimed(&changed,800));
    b.reaction.active.clear();
    for (i,enabled)in [false,true,false,true].into_iter().enumerate(){
        w.cfg.special.get_mut("Settings").unwrap().insert("Enabled".into(),if enabled{"yes"}else{"no"}.into());
        s.current_frame=825+15*i as u32;source.frame=s.current_frame;
        let p=turn(&s,&mut b,&w,&source,true);
        assert_eq!(b.operations.claimed(&s.objects[1],s.current_frame),enabled);
        assert_eq!(p.cancel_moves.contains(&owner.0),enabled);
        assert_eq!(b.reaction.prisoners.requests.is_empty(),!enabled);
    }
    let tasks=std::mem::take(&mut b.tasks.tasks);
    s.current_frame+=15;source.frame=s.current_frame;
    let _=turn(&s,&mut b,&w,&source,true);
    assert!(!b.operations.claimed(&s.objects[1],s.current_frame));
    b.tasks.tasks=tasks;
    s.current_frame+=15;source.frame=s.current_frame;
    let _=turn(&s,&mut b,&w,&source,true);
    assert!(b.operations.claimed(&s.objects[1],s.current_frame));
    source.controllers.clear();
    s.current_frame+=15;source.frame=s.current_frame;
    let _=turn(&s,&mut b,&w,&source,true);
    assert!(b.operations.captives.is_empty()&&b.reaction.prisoners.requests.is_empty());
}

#[test]
fn capt24_deferred_cancellation_only_for_current_unit(){
    let Some((mut w,_))=replay_setup()else{return};
    let (mut s,intel,mut b)=scenario(&mut w,"YURI");
    let unit=id(&s.objects[1]);
    for test in 0..5{
        s.current_frame=601;
        s.objects[1].unique_id=if test==1{999}else{unit.1};
        s.objects[1].pointer_house=if test==2{12}else{11};
        s.objects[1].health=if test==3{0}else{55};
        s.objects[1].in_limbo=test==4;
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        b.reaction.bind_session(&v);
        b.reaction.last=Some(600);b.reaction.active.insert(unit);
        let mut plan=Plan::default();b.reaction.plan(&v,&b.operations,&mut b.drain,&mut plan);
        assert_eq!(plan.cancel_moves.contains(&unit.0),test==0);
        let mut plan=Plan::default();plan.cancel_existing(&v,unit);
        assert_eq!(plan.cancel_moves.contains(&unit.0),test==0);
    }
}
