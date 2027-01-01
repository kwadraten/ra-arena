//! Assembly tickets correspond to real factory products, never to a synthetic recipe ID.
use super::*;
use crate::brain::clearance::bounds_distance;

impl Book {
    fn has_pending(&self,name:&str)->bool {
        self.tasks.get_index_of(name).is_some_and(|i| {
            self.awaiting.values().any(|&(k,_,_,_)|i==k)
                || self.follow.contains_key(&i)
                // close() keeps the last observed state for diagnostics. A
                // finished ticket owns only replies or partners still in flight.
                || (self.tasks[i].stage!=Stage::Done && self.tasks[i].requests.iter()
                    .any(|r|matches!(r.state,State::Ordered|State::Producing)))
        })
    }
    fn queue_assembly(
        &mut self,f:u32,selected:Option<&str>,counter:Option<&str>,miner:bool,
        recipes:&BTreeMap<String,Recipe>,own:&HashMap<String,i32>,targets:&IndexMap<String,i32>,
        pending:&HashMap<String,i32>,eligible:impl Fn(&str)->bool,free:impl Fn(&str)->Vec<Key>,
    ) {
        let balance=|n:&str|targets.get(n).copied().unwrap_or_default()-own.get(n).copied().unwrap_or_default();
        let mut requested=HashMap::<String,i32>::new();
        for t in self.tasks.values_mut().filter(|t|t.stage==Stage::Active&&t.action()=="Loadout"){
            let left=requested.entry(t.get("Product").into()).or_insert_with(||balance(t.get("Product")));
            if *left>0 {
                t.row.insert("Counter".into(),"yes".into());*left-=1;
            }else{t.row.remove("Counter");}
            if counter.is_none(){return}
        }
        let name=if let Some(id)=counter{
            if requested.get(id).copied().unwrap_or_else(||balance(id))<=0{return}
            if self.tasks.values().any(|t|t.stage==Stage::Active&&t.action()=="Loadout"&&!t.get("Counter").is_empty()
                &&t.requests.iter().any(|r|matches!(r.state,State::Waiting|State::Ordered|State::Producing))){return}
            (0..).map(|i|format!("CounterAssembly{i}")).find(|n|self.tasks.get(n).is_none_or(|t|t.stage!=Stage::Active)).unwrap()
        }else{"Assembly".into()};
        let Some(product)=selected else{return};
        if self.tasks.get(&name).is_some_and(|t|t.stage==Stage::Active)||self.has_pending(&name)
            ||miner&&counter.is_none()
            ||self.tasks.values().any(|t|t.stage==Stage::Active&&matches!(t.action(),"AlliedTheft"|"IslandCapture"|"ChronoTeam")
              &&t.requests.iter().any(|r|r.state==State::Waiting)){return}
        let Some(recipe)=recipes.get(product)else{return};
        if pending.get(&recipe.vehicle).is_some_and(|&n|n>0){return}
        let mut available=HashMap::<&str,Vec<Key>>::new();
        for reg in &recipe.crew{
            let q=available.entry(reg).or_insert_with(||free(reg));
            if q.len()<recipe.crew.iter().filter(|n|*n==reg).count()&&!eligible(reg){return}
        }
        let mut row=Row::from([("Action".into(),"Loadout".into()),("Transport".into(),recipe.vehicle.clone()),("Product".into(),product.into())]);
        if counter.is_some(){row.insert("Counter".into(),"yes".into());}
        let mut task=Task::new(name.clone(),row);
        task.due=Some(f);task.stage=Stage::Active;
        task.requests.push(Request::new(&recipe.vehicle,None));
        for n in &recipe.crew{
            let mut r=Request::new(n,None);
            if let Some(key)=available.get_mut(n.as_str()).and_then(|c|c.pop()){
                r.state=State::Active;r.unit=Some(key);
            }
            task.requests.push(r);
        }
        self.tasks.insert(name,task);
    }
}

impl Brain {
    pub(super) fn idle_riders(&self,v:&View,reg:&str)->Vec<Key>{
        // Home-only borrowing needs a published map. Keep the production
        // requests active even if there is no safe source of existing crew.
        if !v.w.defense_map_ready{return vec![]}
        let base=get(&v.books.cfg.tactical,"Maneuver","BaseRadius").parse::<f64>().unwrap_or(6.);
        let owners=v.snap.allies.cohort(v.snap.s,v.h);
        let buildings=v.snap.s.objects.iter().filter(|b|b.object_type==6&&live(b)&&owners.contains(&b.pointer_house)).collect::<Vec<_>>();
        let at_base=|u:&Object,my:bool|buildings.iter().any(|b|
            (!my||b.pointer_house==self.ptr)&&bounds_distance(crate::brain::ground::raw(u),point(b),v.w.size(b.pointer_technotypeclass))<=base);
        let occupied:HashSet<_>=v.snap.s.objects.iter().filter(|u|u.health>0&&u.transporter!=0).map(|u|u.transporter).collect();
        v.snap.s.objects.iter().filter(|u|{
            if u.pointer_house!=self.ptr || u.object_type==6 || u.health<=0 || u.in_limbo || u.transporter!=0
                || v.w.name(u)!=reg || occupied.contains(&u.pointer_self)||self.operations.claimed(u,v.f)
                ||self.reaction.reserved_for_other_task(u){return false}
            if at_base(u,true){return true}
            self.tasks.home_groups.contains(&id(u))||
                v.snap.troops.index.get(&u.pointer_self).and_then(|i|v.snap.troops.list.get(*i)).is_some_and(|g|
                    g.owner==self.ptr&&g.members.iter().filter_map(|p|v.snap.index.get(p)).any(|o|at_base(o,false)))
        }).map(id).collect()
    }
    pub(in crate::brain) fn queue_assembly(&mut self,v:&View){
        if v.w.catalog.countries.side(&v.h.faction)!=Some("GDI"){return}
        let p=&self.production;
        if p.loadout.is_none()&&!self.tasks.tasks.values().any(|t|t.action()=="Loadout"&&t.stage==Stage::Active){return}
        let available=p.loadout.as_ref().and_then(|n|v.books.cfg.passengers.get(n)).map(|recipe|{
            let mut pool=HashMap::new();
            for reg in &recipe.crew{pool.entry(reg.as_str()).or_insert_with(||self.idle_riders(v,reg));}
            pool
        }).unwrap_or_default();
        self.tasks.queue_assembly(v.f,p.loadout.as_deref(),p.counter_loadout.as_deref(),self.waiting_miner,
            &v.books.cfg.passengers,&p.own_recipes,&self.counter_targets,&p.pending_recipes,
            |n|p.permits(n)&&v.w.producible(n).is_some_and(|t|v.unit_eligible(t)),
            |n|available.get(n).cloned().unwrap_or_default());
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::{Value,json};
    #[test]
    fn assembly26_denied_request_can_be_proposed_again() {
        let Some((w,_))=crate::brain::directions::tests::replay_setup()else{return};
        for counter in [false,true] {
            let name=if counter{"CounterAssembly0"}else{"Assembly"};
            for failed in [0,1] {
                let mut book=Book::default();
                let offer=|book:&mut Book,f,blocked| {
                    book.queue_assembly(f,Some("GGIFV"),counter.then_some("GGIFV"),false,
                        &w.cfg.passengers,&HashMap::new(),&IndexMap::from([("GGIFV".into(),i32::from(counter))]),
                        &HashMap::from([("FV".into(),i32::from(blocked))]),|_|true,|_|vec![]);
                };
                offer(&mut book,100,false);
                let i=book.tasks.get_index_of(name).unwrap();
                for j in 0..=failed {
                    let ptr=w.ids[&book.tasks[i].requests[j].reg];
                    book.proposed.insert(ptr,(i,j,HashSet::new()));
                    book.sent(ptr,100);
                    assert!(book.has_pending(name));
                    if j==failed {
                        book.receipt(ptr,99,2,-5);
                        assert!(book.has_pending(name));
                        book.receipt(ptr,100,2,-5);
                    }else{
                        book.receipt(ptr,100,1,0);
                        book.tasks[i].requests[j].state=State::Producing;
                    }
                }
                assert_eq!(book.tasks[i].stage,Stage::Done);
                assert_eq!(book.tasks[i].requests[failed].state,State::Ordered);
                assert!(!book.has_pending(name));
                let ptr=w.ids["FV"];
                book.awaiting.insert(ptr,(i,0,101,std::time::Instant::now()));
                assert!(book.has_pending(name));
                offer(&mut book,101,false);
                assert_eq!(book.tasks[i].stage,Stage::Done);
                book.awaiting.remove(&ptr);
                book.follow.insert(i,vec![(0,101,Order::factory(1,w.by("FV").unwrap(),1),std::time::Instant::now(),HashSet::new())]);
                assert!(book.has_pending(name));
                offer(&mut book,102,false);
                assert_eq!(book.tasks[i].stage,Stage::Done);
                book.follow.remove(&i);
                offer(&mut book,103,true);
                assert_eq!(book.tasks[i].stage,Stage::Done);
                offer(&mut book,104,false);
                assert_eq!(book.tasks[i].stage,Stage::Active);
                assert_eq!(book.tasks[i].due,Some(104));
                assert!(book.tasks[i].requests.iter().all(|r|r.state==State::Waiting));
            }
        }
    }
    #[test]
    fn load23_original_assembly_requests(){
        let Some((w,dir))=crate::brain::directions::tests::replay_setup()else{return};
        let cases:Vec<(String,u32,bool,u32,u32,bool,bool,Value)>=serde_json::from_slice(
            &std::fs::read(dir.parent().unwrap().join("load23-cases.json")).unwrap()).unwrap();
        let mut checked=0;
        for (product,kind,miner,parts,stock,eligible,blocked,expect)in cases{
            let mut book=Book::default();
            let recipe=&w.cfg.passengers[&product];
            let mut target=IndexMap::new();target.insert(product.clone(),kind as i32);
            let mut own=HashMap::new();own.insert(product.clone(),i32::from(parts==4));
            let mut pending=HashMap::new();pending.insert(recipe.vehicle.clone(),i32::from(blocked));
            if parts==1||parts==2{
                let mut t=Task::new("Assembly".into(),Row::from([("Action".into(),"Loadout".into()),("Product".into(),product.clone())]));
                t.stage=Stage::Active;
                for n in std::iter::once(&recipe.vehicle).chain(&recipe.crew){
                    let mut r=Request::new(n,None);r.state=if parts==1{State::Active}else{State::Ordered};t.requests.push(r);
                }
                book.tasks.insert(t.name.clone(),t);
            }
            if parts==3{
                let mut t=Task::new("Raid".into(),Row::from([("Action".into(),"ChronoTeam".into())]));
                t.stage=Stage::Active;t.requests.push(Request::new(&recipe.vehicle,None));book.tasks.insert(t.name.clone(),t);
            }
            book.queue_assembly(123,Some(&product),(kind>0).then_some(product.as_str()),miner,
                &w.cfg.passengers,&own,&target,&pending,|_|eligible,|name|{
                    (0..stock).flat_map(|_|recipe.crew.iter()).enumerate().filter_map(|(i,n)|(name==n).then_some((100+i as u32,30+i as u32))).collect()
                });
            let seen=book.tasks.values().filter(|t|t.action()=="Loadout").map(|t|json!([t.name,!t.get("Counter").is_empty(),
                t.requests.iter().map(|r|json!([r.reg,r.unit,format!("{:?}",r.state).to_lowercase()])).collect::<Vec<_>>()])).collect::<Vec<_>>();
            assert_eq!(json!(seen),expect,"{product} {kind} {miner} {parts} {stock} {eligible} {blocked}");
            checked+=1;
        }
        assert_eq!(checked,2160);
    }
}

#[cfg(test)]
#[test]
fn crew26_crew_pool(){
 use prost::Message;
 use std::{fs,path::PathBuf};
 use serde_json::{json,Value};
 let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
 let dir=PathBuf::from(root).join("loan26_cases");
 let room=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("rooms/valley-cash-gas25a");
 let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
 let init=GameState::decode(&*fs::read(room.join("initial.pb")).unwrap()).unwrap();
 let map=NavalMapQuery::decode(&*fs::read(room.join("map.pb")).unwrap()).unwrap();
 let mut w=World::new(&game,&init,&map).unwrap();
 let meta=fs::read(room.join("nx_building_specs.txt")).unwrap();
 let pid=std::str::from_utf8(meta.split(|&b|b==9).nth(2).unwrap()).unwrap().parse().unwrap();
 w.refresh_specs(&room,pid,&init);w.listener.task_names.clear();
 let cases:Vec<Value>=serde_json::from_slice(&fs::read(dir.join("cases.json")).unwrap()).unwrap();
 let file=fs::read(dir.join("states.bin")).unwrap();let mut buf=&file[..];
 let mut out=vec![];let mut bad=vec![];
 let trace:Value=serde_json::from_slice(&fs::read(dir.join("phase.json")).unwrap()).unwrap();
 let mut original=vec![];
 for _ in 0..cases.len(){
    let n=u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize;
    original.push(GameState::decode(&buf[4..4+n]).unwrap());buf=&buf[4+n..];
 }
 assert!(buf.is_empty());
 let mut runs=cases.iter().enumerate().map(|(i,x)|(i,100u32,x["mode"]!="worldNone",&x["want"])).collect::<Vec<_>>();
 for step in trace["rows"].as_array().unwrap(){
    runs.push((step[0].as_u64().unwrap()as usize,step[1][0].as_u64().unwrap()as u32,step[1][1].as_bool().unwrap(),&step[3]));
 }
 let attach=|b:&mut Book,name:&str,prod:&str,unit:Key,reg:&str,load:bool|{
  let mut t=Task::new(name.into(),Row::from([("Action".into(),if load{"Loadout"}else{"Busy"}.into()),("Product".into(),prod.into()),("Transport".into(),reg.into())]));
  t.stage=Stage::Active;t.due=Some(75);
  let mut r=Request::new(reg,None);r.state=State::Active;r.unit=Some(unit);t.requests.push(r);
  b.tasks.insert(name.into(),t);
 };
 for (i,frame,ready,want) in runs{
  let x=&cases[i];let mut s=original[i].clone();s.current_frame=frame;
  w.defense_map_ready=ready;w.map_failed=matches!(frame,403|404);
  let h=&s.houses[0];let mut b=Brain::new(h.array_index,h.self_);
  let old=x["old"].as_u64().unwrap()as u32;
  let k:Key=serde_json::from_value(x["focus"].clone()).unwrap();
  let f=s.current_frame;assert_eq!(f,frame);
  let mode=x["mode"].as_str().unwrap();let product=x["product"].as_str().unwrap();
  let name=x["name"].as_str().unwrap();let recipe=&w.cfg.passengers[product];
  let intel=Default::default();let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
  if !x["group"].as_array().unwrap().is_empty(){
   let members:Vec<u32>=serde_json::from_value(x["group"].clone()).unwrap();
   snap.troops.frame=Some(f);
   snap.troops.index=members.iter().map(|&p|(p,0)).collect();
   snap.troops.list=vec![units::Troop{id:members[0],owner:h.self_,domain:1,members}];
  }
  let v=View::build(&snap,h);
  for reg in std::iter::once(&recipe.vehicle).chain(recipe.crew.iter()){assert!(v.unit_eligible(w.producible(reg).unwrap()));}
  b.tasks.refresh(&v,&mut b.operations);
  let focus=s.objects.iter().find(|o|id(o)==k).unwrap();
  assert_eq!((focus.berserk,focus.magnetic_motion),(mode=="berserk",mode=="magnet"));
  if mode=="member"{attach(&mut b.tasks,"Busy",product,k,w.name(focus),false);}
  b.reaction.crew26_set_owner(k,mode);
  for j in 0..old{attach(&mut b.tasks,&format!("CounterAssembly{j}"),product,(8100+j,15100+j),&recipe.vehicle,true);}
  b.tasks.publish(&mut b.operations);
  match mode{
   "equal"=>b.operations.claim(focus,100),"prior"=>b.operations.claim(focus,99),
   "future"=>b.operations.claim(focus,101),"indef"=>b.operations.claim(focus,u32::MAX),
   "otherUID"=>{let mut o=focus.clone();o.unique_id+=1;b.operations.claim(&o,120);},
   _=>()
  }
  b.operations.expire(f);
  let before=b.operations.claimed(focus,f);
  b.production.loadout=Some(product.into());
  if x["counter"]==true{b.production.counter_loadout=Some(product.into());b.counter_targets.insert(product.into(),(old+1)as i32);}
  let mut p=Plan::default();let mut busy=b.busy_queues(&v);
  b.order_tasks(&v,&mut p,&mut busy);
  let mut choices=b.production.budget.iter().filter_map(|v|v.first().map(|c|c.reg.clone())).collect::<Vec<_>>();choices.sort();
  let tasks=b.tasks.tasks.values().filter(|t|t.action()=="Loadout").map(|t|json!([t.name,!t.get("Counter").is_empty()])).collect::<Vec<_>>();
  let t=&b.tasks.tasks[name];assert_eq!(t.stage,Stage::Active);
  let req=t.requests.iter().map(|r|json!([r.reg,r.unit,format!("{:?}",r.state).to_lowercase()])).collect::<Vec<_>>();
  let mut claims=t.requests.iter().filter_map(|r|r.unit).collect::<Vec<_>>();claims.sort();
  assert!(claims.iter().all(|k|b.operations.members.contains(k)));
  if focus.berserk||focus.magnetic_motion{
   assert!(claims.contains(&k));
   assert!(b.reaction.unavailable_for_crew(focus));
   assert!(!b.reaction.reserved_for_other_task(focus));
  }
  if mode=="handoff"&&!claims.is_empty(){attach(&mut b.tasks,"Busy",product,claims[0],&recipe.crew[0],false);}
  b.tasks.tasks.get_mut(name).unwrap().close();b.tasks.publish(&mut b.operations);
  let after=claims.iter().filter(|k|b.operations.members.contains(*k)).collect::<Vec<_>>();
  let got=json!({"tasks":tasks,"req":req,"choices":choices,"claims":claims,"after":after,"finished":format!("{:?}",b.tasks.tasks[name].stage).to_lowercase()});
  if got!=*want{bad.push((i,mode,frame));}
  out.push(json!({"got":got,"before":before,"flags":[focus.berserk,focus.magnetic_motion]}));
 }
 eprintln!("{} pool decisions, {} mismatches {:?}",out.len(),bad.len(),&bad[..bad.len().min(4)]);
 assert_eq!(out.len(),700);
 assert!(bad.is_empty());
 if let Some(path)=std::env::var_os("NX_LOAN26_RESULTS"){
    fs::write(path,serde_json::to_vec(&out).unwrap()).unwrap();
 }
}
