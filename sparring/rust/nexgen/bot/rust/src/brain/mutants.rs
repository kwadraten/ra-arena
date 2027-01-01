//! Genetic Mutator products only. A paid BRUTE follows ordinary maneuver rules.
use super::*;
use indexmap::IndexMap;

#[derive(Clone,Copy,PartialEq,Debug)]
enum Job { Choose, Attack, Grind }
#[derive(Default)]
pub(in crate::brain) struct Products {
    seen: HashSet<Key>,
    jobs: IndexMap<Key,Job>,
    orders: Vec<Action>,
    need_grinder: bool,
}

fn closest_allied_team(v:&View)->Option<bool>{
    let survey=&v.snap.allies;
    if !survey.ready{return None}
    let &from=survey.starts.get(&v.h.self_)?;
    let houses=&v.snap.s.houses;
    let side=|owner|houses.iter().find(|h|h.self_==owner);
    // The starting-land survey already groups neighboring allies. Distance
    // ties are broken by the sorted house pointers, never by faction.
    let mut groups=survey.teams.iter().filter(|g|g.iter().any(|&p|
        v.task_enemy(p)));
    let (_,nearest)=groups.by_ref().filter_map(|g|{
        let dist=g.iter().filter_map(|p|survey.starts.get(p)).map(|&end|
            v.w.ground.survey.distance(&v.w.nav,from,end,true)).min_by(f64::total_cmp)?;
        Some((dist.to_bits(),g))
    }).min()?;
    Some(nearest.iter().all(|&p|side(p).is_some_and(|h|
        v.w.catalog.countries.side(&h.faction)==Some("GDI"))))
}
fn nearest_building(u:&Object,objects:&[&Object])->f64{
    objects.iter().filter(|o|o.object_type==6).map(|o|gap(raw(o),raw(u)))
        .fold(f64::INFINITY,f64::min)
}
fn assignment(v:&View,u:&Object,team:&mut Option<Option<bool>>)->Option<Job>{
    if nearest_building(u,&v.enemy)<nearest_building(u,&v.own){return Some(Job::Attack)}
    match *team.get_or_insert_with(||closest_allied_team(v)){
        None=>Some(Job::Choose),
        Some(true)=>None,
        Some(false)=>Some(Job::Grind)
    }
}
impl Brain{
    pub(crate) fn needs_mutant_starts(&self,info:&crate::special::Intel)->bool{
        self.reaction.products.jobs.values().any(|j|*j==Job::Choose) ||
            info.mutations.iter().any(|m|m.2==self.id&&!m.5.is_empty())
    }
    #[cfg(test)]
    pub(in crate::brain) fn set_mutant_demand_for_test(&mut self,needed:bool){
        self.reaction.products.need_grinder=needed;
    }
    pub(in crate::brain) fn needs_mutant_grinder(&self)->bool{
        self.reaction.products.need_grinder
    }
    // A native birth can arrive between two special-task updates. Protect
    // just this planning pass, without deciding the task early or extending
    // the lease of a unit released to ordinary maneuver.
    pub(in crate::brain) fn reserve_new_mutants(&mut self,v:&View,p:&mut Plan){
        if v.snap.intel.mutations.is_empty() || !v.assign_mutants()
            || !yes(get(v.task_settings(),"Settings","Enabled"))
            || !self.tasks.tasks.values().any(|t|t.action()=="AssignBrutes"){return}
        for event in &v.snap.intel.mutations{
            if event.2!=v.h.array_index{continue}
            for &k in &event.5{
                if self.reaction.products.seen.contains(&k){continue}
                if let Some(u)=owned(v,k).filter(|u|v.w.name(u)=="BRUTE"){
                    self.operations.mutants.insert(k);
                    if !self.operations.claimed(u,v.f){
                        // This initial hold covers only the discovery frame.
                        self.operations.claim(u,v.f);
                    }
                    p.cancel_moves.push(k.0);
                }
            }
        }
    }
    pub(in crate::brain) fn prepare_mutants(&mut self,v:&View,p:&mut Plan){
        let r=&mut self.reaction;
        let ops=&mut self.operations;
        if r.last!=Some(v.f){return}
        let state=&mut r.products;
        state.orders.clear();
        if !v.assign_mutants(){
            *state=Products::default();
            ops.mutants.clear();
            return
        }
        // A disabled special tick does not release previous identities. On
        // resumption a one-shot native publication may have expired already.
        if !yes(get(v.task_settings(),"Settings","Enabled"))||
            !self.tasks.tasks.values().any(|t|t.action()=="AssignBrutes"){return}
        state.need_grinder=false;
        ops.mutants.clear();
        if v.snap.intel.mutations.is_empty()&&state.seen.is_empty()&&state.jobs.is_empty(){return}
        let brute=|k|owned(v,k).filter(|u|v.w.name(u)=="BRUTE");
        state.seen.retain(|&k|brute(k).is_some());
        for event in &v.snap.intel.mutations{
            if event.2!=v.h.array_index{continue}
            for &k in &event.5{
                if brute(k).is_some()&&state.seen.insert(k){state.jobs.insert(k,Job::Choose);}
            }
        }
        let mut nearest=None;
        let mut release=Vec::new();
        for (&k,job) in &mut state.jobs{
            let Some(u)=brute(k)else{release.push(k);continue};
            if r.active.contains(&k){continue}
            if *job==Job::Choose{
                let Some(next)=assignment(v,u,&mut nearest)else{release.push(k);continue};
                *job=next;
            }
            if *job==Job::Choose{continue}
            ops.claim(u,v.f.saturating_add(120));
            p.cancel_moves.push(k.0);
            if *job==Job::Attack{
                let target=v.enemy.iter().copied().filter(|t|!contact::arms(v,u,t,true).is_empty())
                    .min_by_key(|t|gap(raw(u),raw(t)).to_bits());
                if let Some(t)=target.filter(|t|t.pointer_self!=u.target_object){
                    state.orders.push(Action::Direct(k,1,id(t),"mutant attack"));
                }
                continue
            }
            let mut stations=v.own.iter().copied().filter(|b|v.w.name(b)=="YAGRND").peekable();
            if stations.peek().is_none(){state.need_grinder=true;continue}
            let chosen=stations.filter_map(|b|{
                let d=r.prisoners.road(v,u,b,self.recover_by_grinding);
                d.is_finite().then_some((d.to_bits(),b))
            }).min_by_key(|&(d,b)|(d,b.pointer_self));
            if let Some((_,b))=chosen{
                if let Some(step)=r.prisoners.admission(v,u,b,false){state.orders.push(step);}
            }
        }
        for k in release{state.jobs.shift_remove(&k);}
        ops.mutants.extend(state.jobs.keys().copied());
        if !ops.mutants.is_empty(){
            p.orders.retain(|q|q.op!=7||!ops.mutants.contains(&(q.actor,q.heap)));
        }
    }
}
impl Reaction{
    pub(in crate::brain) fn apply_mutants(&mut self,v:&View,io:&mut impl Native,testing:bool)->Result<()>{
        if !v.assign_mutants(){return Ok(())}
        if testing&&(!v.snap.intel.mutations.is_empty()||!self.products.jobs.is_empty()){
            let roles=self.products.jobs.iter().map(|(key,job)|(*key,format!("{job:?}"))).collect::<Vec<_>>();
            io.observe(serde_json::json!({"mutation_jobs":roles,"need_grinder":self.products.need_grinder,
                "products":v.snap.intel.mutations.iter().map(|m|(m.0,m.1,m.2,m.3,m.4,&m.5)).collect::<Vec<_>>() }));
        }
        for action in std::mem::take(&mut self.products.orders){
            match action{
                Action::Direct(k,1,to,why)=>{
                    if let (Some(u),Some(t))=(owned(v,k),v.enemy.iter().copied().find(|o|id(o)==to)){
                        if !self.owns(u)&&u.target_object!=to.0{io.write(Order::unit(v.h.array_index,u,1).aim(t),why);}
                    }
                }
                Action::Direct(k,7,to,why)=>{
                    if let (Some(u),Some(t))=(owned(v,k),owned(v,to)){
                        if !self.owns(u)&&!self.stamped(k,v.f,why,120)&&
                            io.write(Order::unit(v.h.array_index,u,7).aim(t),why){
                            self.task_orders.insert(k,(v.f,why.into()));
                        }
                    }
                }
                Action::Approach(k,to,side)=>self.grinder_leg(v,k,to,side,io)?,
                _=>unreachable!("mutator product admission"),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::{directions::{fixtures::{map,state},tests::replay_setup},task_book::example};
    use crate::special::Feed;
    use serde_json::{json,Value};
    #[derive(Default)]
    struct Trace(Vec<(u32,i32,u32)>);
    impl Native for Trace{
        fn query(&mut self,_:ManeuverQuery)->Result<ManeuverQuery>{panic!("all stations already in range")}
        fn hold_marker(&self)->bool{true}
        fn write(&mut self,q:Order,_why:&str)->bool{self.0.push((q.actor,q.kind,q.target));true}
    }
    #[test]
    fn mutant24_products_and_orders(){
        let Some((mut w,dir))=replay_setup()else{return};
        let file=dir.parent().unwrap().join("resume24/mutant24-inputs.json");
        let cases:Vec<Vec<Value>>=serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        map(&mut w,false);
        let mut count=0;let mut mismatches=0;
        for group in cases{
            let mut brain=Brain::new(1,1);
            if group[0]["case"]!="off"{
                brain.tasks.tasks.insert("AssignBrutes".into(),example("AssignBrutes","BRUTE",(0,0),(0,0)));
            }
            for row in group{
                let mut s=state(&mut w,&row);
                s.houses[0].faction="YuriCountry".into();
                s.houses[1].faction=row["faction"].as_str().unwrap().into();
                let mut native=row["native"].clone();
                native["frame"]=row["frame"].clone();native["pid"]=json!(43);
                let intel=Feed::decode(s.current_frame,43,&serde_json::to_vec(&native).unwrap()).unwrap();
                let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
                snap.allies.ready=row["ready"]==true;
                snap.allies.starts.extend([(1,(10,10)),(2,(40,10))]);
                if row["case"]=="mixed"{
                    snap.allies.starts.insert(3,(40,11));snap.allies.teams=vec![vec![1],vec![2,3]];
                }else{snap.allies.teams=vec![vec![1],vec![2]]}
                let v=View::build(&snap,&s.houses[0]);
                brain.reaction.last=Some(v.f);
                brain.reaction.active=serde_json::from_value(row["reactive"].clone()).unwrap();
                brain.prepare_mutants(&v,&mut Plan::default());
                let mut orders=Trace::default();
                brain.reaction.clear_task_exits(&v,&brain.operations,&mut orders).unwrap();
                brain.reaction.apply_mutants(&v,&mut orders,false).unwrap();
                let st=&brain.reaction.products;
                let jobs=st.jobs.iter().map(|(key,job)|(*key,format!("{job:?}").to_lowercase())).collect::<Vec<_>>();
                let mut seen=st.seen.iter().copied().collect::<Vec<_>>();seen.sort();
                let claimed=s.objects.iter().filter(|u|brain.operations.claimed(u,v.f+119))
                    .map(|u|(u.pointer_self,v.f+120)).collect::<Vec<_>>();
                assert_eq!(brain.operations.mutants,st.jobs.keys().copied().collect());
                let actual=json!([orders.0,st.need_grinder,seen,jobs,claimed]);
                let expected=json!([row["orders"],row["need"],row["seen"],row["jobs"],row["claimed"]]);
                if actual!=expected{
                    if mismatches<5{eprintln!("{} {} f{} got {} want {}",row["case"],row["offset"],v.f,actual,expected);}
                    mismatches+=1;
                }
                count+=1;
            }
        }
        eprintln!("mutant24 {count} decisions, mismatches {mismatches}");
        assert_eq!((count,mismatches),(420,0));
    }
}

#[test]
fn init24_mutant_starts_blocked_road_and_disable_resume(){
    use crate::brain::directions::{fixtures::{state,terrain},tests::replay_setup};
    use crate::brain::formula::Inputs;
    use serde_json::json;
    let Some((mut w,_))=replay_setup()else{return};
    terrain(&mut w,true,true);
    let mut s=state(&mut w,&json!({"frame":500,"houses":[[1,1,false,2],[2,2,false,4],[3,3,false,8]],"units":[
        [101,201,1,"BRUTE",1,10368,2688,200,500,5,0,false,false],
        [102,202,1,"BRUTE",1,10368,2944,200,500,5,0,false,false],
        [103,203,1,"YAGRND",1,13952,2688,900,600,5,0,false,false],
        [104,204,1,"YACNST",1,9600,3456,1000,3000,5,0,false,false]
    ]}));
    s.houses[0].faction="YuriCountry".into();
    s.houses[1].faction="Russians".into();
    s.houses[2].faction="Americans".into();
    let mut info=crate::special::Intel::default();
    info.mutations.push((1,500,1,40,10,vec![(101,201)]));
    let mut brain=Brain::new(1,1);
    brain.tasks.tasks.insert("AssignBrutes".into(),task_book::example("AssignBrutes","BRUTE",(0,0),(0,0)));
    {
        let mut snap=Snap::new(&info,&w,&s,&[],[!0;4],0,vec![]);
        snap.allies.ready=true;
        snap.allies.teams=vec![vec![1],vec![3],vec![2]];
        // A closer start across the cliff must not defeat a reachable one.
        snap.allies.starts.extend([(1,(41,10)),(2,(44,10)),(3,(20,10))]);
        let v=View::build(&snap,&s.houses[0]);
        assert_eq!(closest_allied_team(&v),Some(true));
        snap.allies.starts.insert(2,(20,10));
        let v=View::build(&snap,&s.houses[0]);
        assert_eq!(closest_allied_team(&v),Some(false));
        brain.reaction.last=Some(v.f);
        brain.prepare_mutants(&v,&mut Plan::default());
        let st=&brain.reaction.products;
        assert_eq!(st.jobs[&(101,201)],Job::Grind);
        assert!(!st.need_grinder&&st.orders.is_empty());
        let supply=production::Inventory::observe(&v,&brain,None);
        assert_eq!(supply.invoke("OwnCount",&[formula::Value::Text("BRUTE".into())]),Some(1.));
    }
    info.mutations.clear();
    s.objects[2].on_map=false;
    for (i,enabled) in [false,true,true].into_iter().enumerate(){
        s.current_frame+=15;
        if i==2{s.objects[0].unique_id+=1;}
        w.cfg.special.get_mut("Settings").unwrap().insert("Enabled".into(),if enabled{"yes"}else{"no"}.into());
        let snap=Snap::new(&info,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        brain.reaction.last=Some(v.f);
        brain.prepare_mutants(&v,&mut Plan::default());
        assert_eq!(brain.operations.mutants.contains(&(101,201)),i!=2);
        assert_eq!(brain.needs_mutant_grinder(),i==1);
        assert!(brain.reaction.products.orders.is_empty());
    }
}

#[test]
fn mutant24_early_lease_only_for_native_birth_while_enabled(){
    use crate::brain::directions::{fixtures::{state,map},tests::replay_setup};
    use serde_json::json;
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let mut s=state(&mut w,&json!({"frame":500,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
        [101,201,1,"BRUTE",1,2688,2688,200,500,5,0,false,false],
        [102,202,1,"BRUTE",1,2688,2944,200,500,5,0,false,false],
        [103,203,1,"INIT",1,2944,2688,100,200,5,0,false,false],
        [104,204,2,"BRUTE",1,3200,2688,200,500,5,0,false,false]
    ]}));
    s.houses[0].faction="YuriCountry".into();
    let mut info=crate::special::Intel::default();
    info.mutations.push((1,440,1,10,10,vec![(101,201),(102,222),(103,203),(104,204)]));
    info.mutations.push((2,440,2,10,10,vec![(102,202)]));
    for mode in 0..5{
        let mut b=Brain::new(1,1);
        if mode!=1{b.tasks.tasks.insert("AssignBrutes".into(),task_book::example("AssignBrutes","BRUTE",(0,0),(0,0)));}
        w.cfg.special.get_mut("Settings").unwrap().insert("Enabled".into(),if mode==2{"no"}else{"yes"}.into());
        if mode==3{b.reaction.products.seen.insert((101,201));}
        let snap=Snap::new(&info,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        if mode==4{b.operations.claim(&s.objects[0],590);}
        b.reaction.last=Some(497);
        let mut plan=Plan::default();
        b.reserve_new_mutants(&v,&mut plan);
        assert_eq!(plan.cancel_moves.contains(&101),matches!(mode,0|4));
        assert_eq!(b.operations.claimed(&s.objects[0],500),matches!(mode,0|4));
        assert_eq!(b.operations.claimed(&s.objects[0],501),mode==4);
        for o in &s.objects[1..]{assert!(!b.operations.claimed(o,500));}
        assert!(b.reaction.products.jobs.is_empty());
    }
}
