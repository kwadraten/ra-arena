//! Target selection uses the air-accessible islands from the same sea survey.
use super::*;
use crate::brain::ground::raw;

#[derive(Default)]
pub(in crate::brain) enum Trip{
    #[default]
    Load,
    Out(Vec<usize>),
    Home,
}
#[derive(Default)]
pub(in crate::brain) struct Sortie{
    pub home:Pos,
    pub capacity:usize,
    pub trip:Trip,
    borrow:bool,
}
fn base(v:&View)->Pos{
    let find=|kind:&str|v.own.iter().copied().find(|u|v.w.types.get(&u.pointer_technotypeclass).is_some_and(|t|t.name.contains(kind)));
    find("Construction Yard").or_else(||find("Construction Vehicle")).map(raw).unwrap_or_default()
}
fn island_targets(v:&View)->Vec<Key>{
    if v.air_islands.is_empty(){return vec![]}
    let mut groups=IndexMap::<usize,Vec<&Object>>::new();
    for b in v.snap.s.objects.iter().filter(|o|o.object_type==6&&live(o)){
        if v.snap.s.houses.iter().any(|h|h.self_==b.pointer_house&&!matches!(h.name.as_str(),"Neutral"|"Special")){continue}
        let intel=v.snap.intel;
        let allowed=intel.buildings.get(&b.pointer_self)
            .filter(|row|row.0==b.unique_id&&v.f.abs_diff(intel.frame)<=150)
            .map_or_else(||yes(get(&v.w.cfg.rules,v.w.name(b),"Capturable")),|entry|entry.2);
        if !allowed{continue}
        if let Some(n)=v.w.seas.air_target(point(b),&v.air_islands){groups.entry(n).or_default().push(b);}
    }
    let home=base(v);
    groups.into_values().min_by_key(|row|row.iter().map(|b|{
        let q=raw(b);(q.0-home.0)as i64*(q.0-home.0)as i64+(q.1-home.1)as i64*(q.1-home.1)as i64
    }).min().unwrap()).unwrap_or_default().into_iter().map(id).collect()
}
impl Task{
    pub(super) fn schedule_island(&mut self,v:&View,opening:Option<u32>,neighbors:&[u32])->Result<()>{
        if !self.next_attempt(v)||!self.start_ready(v,opening)?{return Ok(())}
        let targets=island_targets(v);
        if targets.is_empty(){
            if self.stage==Stage::Scheduled&&self.due.is_some_and(|d|v.f>=d){self.close();}
            return Ok(())
        }
        if !self.due(v,neighbors)?{return Ok(())}
        let transport=self.required("Transport")?;
        let capacity=get(&v.w.cfg.rules,transport,"Passengers").parse::<usize>().unwrap_or(5).max(1);
        let unit=self.required("Unit")?;
        let mut orders=vec![Request::new(transport,None)];
        orders.extend(targets.into_iter().map(|target|Request::new(unit,Some(target))));
        self.sortie=Sortie{home:base(v),capacity,trip:Trip::Load,borrow:true};
        self.requests=orders;self.stage=Stage::Active;
        Ok(())
    }
}
impl Brain{
    pub(in crate::brain) fn expire_island(&mut self,v:&View){
        if enabled(v)&&self.tasks.tasks.values().any(|t|t.action()=="IslandCapture"&&t.stage==Stage::Scheduled
            &&t.due.is_some_and(|d|v.f>=d))&&island_targets(v).is_empty(){
            for t in self.tasks.tasks.values_mut().filter(|t|t.action()=="IslandCapture"&&t.stage==Stage::Scheduled
                &&t.due.is_some_and(|d|v.f>=d)){t.close();}
        }
    }
    pub(in crate::brain) fn bind_flight(&mut self,v:&View){
        if !self.tasks.tasks.values().any(|t|t.sortie.borrow){return}
        let occupied:HashSet<_>=v.snap.s.objects.iter().filter(|u|u.health>0&&u.transporter!=0).map(|u|u.transporter).collect();
        for t in self.tasks.tasks.values_mut(){
            if !std::mem::take(&mut t.sortie.borrow){continue}
            for r in &mut t.requests{
                if let Some(u)=v.snap.s.objects.iter().find(|u|u.pointer_house==self.ptr&&live(u)&&u.object_type!=6
                    &&u.transporter==0&&v.w.name(u)==r.reg&&!occupied.contains(&u.pointer_self)
                    &&!self.operations.claimed(u,v.f)&&!self.reaction.reserved_for_other_task(u)){
                    self.operations.members.insert(id(u));r.unit=Some(id(u));r.state=State::Active;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::directions::{fixtures::{map,state},tests::replay_setup};
    use serde_json::Value;
    #[test]
    fn island23_target_identity_and_due(){
        let Some((mut w,dir))=replay_setup()else{return};
        map(&mut w,false);
        let sample:Value=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("island23-frames.json")).unwrap()).unwrap();
        let mut s=state(&mut w,&sample[0][0]);
        let mut rules=w.cfg.special["GDI.IslandCapture"].clone();
        rules.insert("WindowT".into(),"0".into());
        rules.insert("Probability".into(),"1".into());
        rules.insert("Uses".into(),"2".into());
        s.current_frame=500;
        s.objects[11].pointer_house=2;
        s.objects[12].pointer_house=1;
        s.objects[3].transporter=333;
        for (i,o) in s.objects[9..].iter().enumerate(){w.seas.land.insert(point(o),if i<5{10}else{8});}
        let mut intel=crate::special::Intel::default();
        intel.buildings.insert(109,(1109,1,false));
        intel.buildings.insert(110,(1111,1,false));
        intel.buildings.insert(113,(1113,0,true));
        for delay in [0,150,151]{
            intel.frame=s.current_frame-delay;
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let mut v=View::build(&snap,&s.houses[0]);
            let mut t=Task::new("IslandCapture".into(),rules.clone());
            t.schedule_island(&v,None,&[]).unwrap();
            assert_eq!(t.stage,Stage::New);
            v.air_islands.insert(8);
            assert_eq!(island_targets(&v),[(114,1114),(115,1115)]);
            v.air_islands.insert(10);
            let mut want=vec![(110,1110),(113,1113)];
            if delay>150{want.insert(0,(109,1109));}
            assert_eq!(island_targets(&v),want);
            t.stage=Stage::Scheduled;t.due=Some(v.f+1);
            v.air_islands.clear();t.schedule_island(&v,None,&[]).unwrap();
            assert_eq!(t.stage,Stage::Scheduled);
            t.due=Some(v.f);t.schedule_island(&v,None,&[]).unwrap();
            assert_eq!(t.stage,Stage::Done);
            v.air_islands.insert(10);
            t.schedule_island(&v,None,&[]).unwrap();
            assert_eq!(t.attempt,1);
            t.due=Some(v.f-1);t.schedule_island(&v,None,&[]).unwrap();
            assert_eq!(t.attempt,2);assert_eq!(t.stage,Stage::Active);
            assert_eq!(t.requests.len(),1+want.len());
            assert_eq!(t.sortie.home,raw(&s.objects[0]));
            assert_eq!(t.sortie.capacity,5);
            assert_eq!(t.requests.iter().filter_map(|r|r.target).collect::<Vec<_>>(),want);
            let mut b=Brain::new(1,1);
            b.operations.claim(&s.objects[2],v.f+100);
            b.tasks.tasks.insert(t.name.clone(),t);
            b.bind_flight(&v);
            let t=&mut b.tasks.tasks[0];
            assert_eq!(t.requests[0].unit,Some((101,1101)));
            for (i,request)in t.requests.iter().skip(1).enumerate(){
                assert_eq!(request.unit,Some((104+i as u32,1104+i as u32)));
            }
            t.close();t.due=Some(0);t.schedule_island(&v,None,&[]).unwrap();
            assert_eq!(t.stage,Stage::Done);assert_eq!(t.attempt,2);
        }
    }
}

#[cfg(test)]
#[test]
fn island26_schedule(){
 use crate::brain::directions::{fixtures::{map,state},tests::replay_setup};
 use serde_json::{Value as V,json};
 use std::fs;
 let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
 let dir=std::path::PathBuf::from(root).join("island26_cases");
 let (mut w,_)=replay_setup().unwrap();map(&mut w,false);
 let read=|n:&str|serde_json::from_slice::<V>(&fs::read(dir.join(n)).unwrap()).unwrap();
 let input=read("cases.json");let edits=read("edits.json");
 let mut out=vec![];let mut diff=vec![];let mut protected=vec![];let mut errors=0;let mut steps=0;
 let mut last="";let mut listener=reload::Listener::default();
 for (ix,c)in input.as_array().unwrap().iter().enumerate(){
  let folder=c["variant"].as_str().unwrap();
  if folder!=last{
   listener.update_tasks(&dir.join("edits").join(folder),&mut w.cfg);
   assert_eq!(json!(w.cfg.special["GDI.IslandCapture"]),edits[folder]["row"]);
   last=folder;
  }
  let mut b=Brain::new(1,1);let mut s=state(&mut w,c);
  s.houses[0].faction="French".into();s.houses[1].name="enemy".into();
  for k in [4,5]{s.houses.push(House{self_:k,name:if k==4{"Neutral"}else{"Special"}.to_string(),array_index:k as i32,type_array_index:13,..Default::default()});}
  s.economy_session_id=serde_json::from_value(c["seed"].clone()).unwrap();
  let claim=c["claim"].as_str().unwrap();
  for (j,u)in s.objects.iter_mut().enumerate(){
   u.transporter=c["units"][j][13].as_u64().unwrap()as u32;u.in_limbo=c["units"][j][14].as_bool().unwrap();
   if u.pointer_self==101{
    match claim{
     "reserved"=>{b.operations.members.insert(id(u));},
     "foreign"=>{let mut old=u.clone();old.unique_id-=1;b.operations.claim(&old,u32::MAX);},
     "forever"=>b.operations.claim(u,u32::MAX),
     "boundary"=>b.operations.claim(u,500),
     "expired"=>b.operations.claim(u,499),
     "berserk"=>u.berserk=true,
     "magnetic"=>u.magnetic_motion=true,
     _=>{}
    }
   }
  }
  w.seas.land.clear();
  for (at,k)in serde_json::from_value::<Vec<(Pos,usize)>>(c["terrain"].clone()).unwrap(){w.seas.land.insert(at,k);}
  let mut intel=crate::special::Intel::default();
  intel.frame=c["native"]["frame"].as_u64().unwrap()as u32;
  for r in c["native"]["buildings"].as_array().unwrap(){
   intel.buildings.insert(r[0].as_u64().unwrap()as u32,(r[1].as_u64().unwrap()as u32,1,r[5].as_bool().unwrap()));
  }
  let mut t=Task::new("IslandCapture".into(),w.cfg.special["GDI.IslandCapture"].clone());
  if c["start"]["stage"]=="scheduled"{t.stage=Stage::Scheduled;t.due=Some(c["start"]["due"].as_u64().unwrap()as u32);}
  b.tasks.tasks.insert(t.name.clone(),t);
  let mut history=vec![];
  for a in c["at"].as_array().unwrap(){
   s.current_frame=a["f"].as_u64().unwrap()as u32;
   b.tasks.awaiting.clear();
   if a["pending"]==true{b.tasks.awaiting.insert(w.ids["ENGINEER"],(0,1,s.current_frame,std::time::Instant::now()));}
   let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
   let mut v=View::build(&snap,&s.houses[0]);
   v.air_islands.clear();if a["no"]!=true{v.air_islands.insert(3);}
   let err=b.tasks.schedule(&v,false).err().map(|e|e.to_string());
   if err.is_none(){b.bind_flight(&v);}else{errors+=1;}
   let matches_error=err.as_ref().map_or(a["error"].is_null(),|msg|{
    let Some((kind,cause))=msg.split_once(' ') else{return false};
    a["error"][0]==kind && match kind{
     "KeyError"=>a["error"][1].as_str().is_some_and(|name|
        cause.strip_prefix("IslandCapture.")==Some(name.trim_matches('\''))),
     "ValueError"=>matches!(cause.split(':').next(),Some("IslandCapture.WindowT"|"IslandCapture.Probability")),
     _=>false,
    }
   });
   let t=&b.tasks.tasks[0];
   let got=json!({"error":err,"f":v.f,"stage":format!("{:?}",t.stage).to_lowercase(),"attempt":t.attempt,"due":t.due.map(i64::from).unwrap_or(-1),"capacity":t.sortie.capacity,
     "orders":t.requests.iter().map(|r|json!([r.reg,r.unit,r.target,format!("{:?}",r.state).to_lowercase()])).collect::<Vec<_>>()});
   let same=matches_error&&["stage","attempt","due","capacity"].iter().all(|k|got[*k]==a[*k]);
   if !same||got["orders"]!=a["orders"]{diff.push((ix,v.f));}
   if matches!(claim,"magnetic"|"berserk")&&a["orders"][0][1]==json!([101,201]){
    assert_eq!(got["orders"][0],json!(["SHAD",[101,201],null,"active"]));
    assert!(b.reaction.unavailable_for_crew(snap.index[&101]));
    protected.push((ix,v.f));
   }
   history.push(got);steps+=1;
  }
  out.push(history);
 }
 if let Some(path)=std::env::var_os("NX_ISLAND26_RESULTS"){
  let mut f=fs::File::create_new(path).unwrap();
  serde_json::to_writer(&mut f,&json!({"steps":steps,"errors":errors,"differences":diff,"protected":protected,"observed":out})).unwrap();
 }
 eprintln!("{} histories {steps} steps. diffs={} first={:?}",out.len(),diff.len(),diff.iter().take(8).collect::<Vec<_>>());
 assert_eq!((out.len(),steps,errors),(821,6786,105));
 assert_eq!(protected,[(19,500),(20,500)]);
 assert!(diff.is_empty());
}
