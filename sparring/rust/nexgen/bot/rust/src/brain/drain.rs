use super::*;
use crate::brain::clearance::bounds_distance;
type Id=(Ptr,u32);
fn id(o:&Object)->Id{(o.pointer_self,o.unique_id)}
#[derive(Clone,Copy)]
pub(super) struct Cover{
    pub blocked:bool,pub target:Option<Id>,
}
#[derive(Default)]
pub(in crate::brain) struct Drain{
    pub(super) frame:Option<u32>,
    pub(super) goals:HashMap<Id,Cover>,
    pub(super) accepted:HashMap<Id,u32>,
    waiting:HashSet<Id>,retry:Vec<Order>,
    pub(in crate::brain) raid_until:Option<u32>,
}

impl Drain{
    // Keep final intents even when an early dispatch consumed the unit. An
    // unrelated replacement order has no interception identity.
    pub(in crate::brain) fn observe(&mut self,s:&Snap,owner:Ptr,out:&Actions){
        self.frame=Some(s.s.current_frame);
        self.goals.clear();
        for (&p,a)in out{
            let Some(&u)=s.index.get(&p).filter(|u|u.pointer_house==owner)else{continue};
            let blocked=a.safety||a.limits.egress;
            let target=a.limits.interdict.or_else(||if matches!(a.step,Step::Attack){s.index.get(&a.target).map(|t|id(t))}else{None});
            if blocked||target.is_some(){self.goals.insert(id(u),Cover{blocked,target});}
        }
    }
    fn protected(&self,v:&View,disks:&[&Object],low:bool)->HashSet<Ptr>{
        let mut covered=HashSet::new();
        let mut damage=vec![0.;disks.len()];
        let recent=self.frame.and_then(|f|v.f.checked_sub(f)).is_some_and(|n|n as f64<=number_setting(v,"EncounterRecheckFrames",12.)+15.);
        for &u in &v.own{
            if u.health<=0||matches!(u.current_mission,18|19)||u.immobilized||
                !v.w.profile(u).is_some_and(|p|p.weapons.iter().any(|a|a.aa)){continue}
            let mut target=u.target_object;
            if u.object_type==6{
                // The live binding has no deactivated field. The reference
                // falls back to false, with house power checked separately.
                if low{continue}
                for (i,&d)in disks.iter().enumerate(){
                    if (target!=0&&target!=d.pointer_self)||damage[i]>=d.health as f64||covered.contains(&d.pointer_self){continue}
                    if v.in_range(u,d){
                        let shot=contact::salvo(v,u,d);
                        if shot>0.{damage[i]+=shot;break}
                    }
                }
                continue
            }
            if let Some(order)=self.goals.get(&id(u)).filter(|_|recent){
                if order.blocked{continue}
                if let Some(k)=order.target{
                    if !disks.iter().any(|d|id(d)==k){continue}
                    target=k.0;
                }
            }
            let mut priority=disks.to_vec();
            priority.sort_by_key(|d|gap(raw(u),raw(d)).to_bits());
            for d in priority{
                if target!=0&&target!=d.pointer_self{continue}
                let reach=v.eligible(u,d).iter().map(|a|a.range).fold(0.,f64::max);
                if reach<=0.{continue}
                if target==d.pointer_self||matches!(u.current_mission,2|29)&&u.destination.is_some_and(|p|{
                    let dist=gap((p.x,p.y),raw(d));
                    dist<=reach&&dist<gap(raw(u),raw(d))
                }){
                    covered.insert(d.pointer_self);break
                }
            }
        }
        covered.extend(disks.iter().zip(damage).filter(|(u,h)|*h>=u.health as f64).map(|(u,_)|u.pointer_self));
        covered
    }
    pub(in crate::brain) fn sent(&mut self,q:Order){
        if let Some((uid,_,_))=q.drain{self.waiting.insert((q.actor,uid));}
    }
    pub(in crate::brain) fn reply(&mut self,mut q:Order,ok:bool){
        let Some((uid,f,left))=q.drain else{return};
        let k=(q.actor,uid);
        self.waiting.remove(&k);
        if ok{self.accepted.insert(k,f.saturating_add(90));}
        else if left>1{q.drain=Some((uid,f,left-1));self.retry.push(q);}
    }
    pub(super) fn enabled(v:&View)->bool{
        !v.h.current_player && yes(get(v.task_settings(),"Settings","Enabled")) &&
            v.task_settings().get("Settings").and_then(|s|s.get("ReactiveDrain"))
                .is_none_or(|s|s.eq_ignore_ascii_case("yes"))
    }
    // Replies for a previous sale may still be pending between two task ticks.
    pub(super) fn prepare(&mut self,v:&View,p:&mut Plan)->bool{
        if !Self::enabled(v){self.retry.clear();return false}
        self.retries(v,p);
        true
    }
    pub(in crate::brain) fn take_retry(&mut self,q:Order)->Option<Order>{
        let (uid,f,left)=q.drain?;
        let n=left.checked_sub(1)?;
        let i=self.retry.iter().position(|r|r.seat==q.seat&&r.actor==q.actor&&r.drain==Some((uid,f,n)))?;
        Some(self.retry.remove(i))
    }
    pub(super) fn retries(&mut self,v:&View,p:&mut Plan){
        for q in self.retry.drain(..){
            if v.snap.index.get(&q.actor).is_some_and(|o|o.pointer_house==v.h.self_&&live(o)&&o.unique_id==q.drain.unwrap().0)
                &&!p.orders.iter().any(|t|t.op==5&&t.actor==q.actor){p.orders.push(q)}
        }
    }
    pub(super) fn respond(&mut self,v:&View,p:&mut Plan,low:bool)->Result<()>{
        if v.h.current_player{return Ok(())}
        let disks=v.enemy.iter().copied().filter(|u|u.health>0&&v.w.name(u)=="DISK").collect::<Vec<_>>();
        if disks.is_empty(){self.accepted.clear();return Ok(())}
        let me=v.h;
        let section=v.task_settings().get("Settings");
        let opt=|key:&str|section.and_then(|s|s.get(key)).map(String::as_str);
        let allowed=opt("DrainPlants").unwrap_or("GAPOWR,NAPOWR,YAPOWR").split(',').map(|x|x.trim().to_ascii_uppercase()).collect::<HashSet<_>>();
        // A book that explicitly lists the nuclear plant elects to use
        // the full list across countries. Require positive spare power.
        let all_plants=allowed.contains("NANRCT");
        if (all_plants||me.faction!="YuriCountry")&&me.power_output<=me.power_drain{return Ok(())}
        let soviet=matches!(me.faction.as_str(),"Arabs"|"Russians"|"Confederation"|"Africans");
        let radius=crate::config::config_float(opt("DrainRadius").unwrap_or("2"))?;
        let plants=v.own.iter().copied().filter(|b|{
            let n=v.w.name(b);
            b.object_type==6&&b.health>0&&!matches!(b.current_mission,18|19)&&(all_plants||n!="NANRCT"&&(!soviet||n=="NAPOWR"))&&allowed.contains(n)
        }).collect::<Vec<_>>();
        self.accepted.retain(|k,expiry|*expiry>=v.f&&plants.iter().any(|b|id(b)==*k));
        let mut threats=Vec::new();
        let mut pairs=Vec::new();
        for b in plants{
            let size=v.w.size(b.pointer_technotypeclass);
            for &d in &disks{
                if bounds_distance(raw(d),point(b),size)<=radius{
                    pairs.push((b,d.pointer_self));threats.push(d);
                }
            }
        }
        if pairs.is_empty(){return Ok(())}
        threats.sort_by_key(|o|(o.health,o.pointer_self));threats.dedup_by_key(|o|o.pointer_self);
        let covered=self.protected(v,&threats,low);
        let mut attempts=indexmap::IndexMap::new();
        for (b,d)in pairs{
            if !covered.contains(&d)&&!self.accepted.contains_key(&id(b))&&!self.waiting.contains(&id(b)){
                *attempts.entry(id(b)).or_insert(0usize)+=1;
            }
        }
        for ((actor,uid),count)in attempts{
            if p.orders.iter().any(|q|q.op==5&&q.actor==actor){continue}
            p.orders.push(Order{seat:me.array_index,op:5,actor,x:uid as i32,drain:Some((uid,v.f,count)),..Default::default()});
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn drain26_live_sequence(){
 use crate::brain::{directions::{tests::replay_setup,fixtures::{map,state}},reload};
 use std::{fs,path::PathBuf};
 use serde_json::{json,Value};
 #[derive(Default)]
 struct Log(Vec<Value>);
 impl Native for Log{
  fn hold_marker(&self)->bool{true}
  fn query(&mut self,_:ManeuverQuery)->Result<ManeuverQuery>{panic!("unexpected path request")}
  fn write(&mut self,q:Order,why:&str)->bool{
    assert_eq!((q.op,q.kind),(9,0),"unexpected {why}");
    self.0.push(json!([q.op,q.seat,q.kind,q.heap,q.x,q.y]));true
  }
 }
 let home=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("drain26_cases");

 let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
 let rows:Vec<Value>=serde_json::from_slice(&fs::read(home.join("events.json")).unwrap()).unwrap();
 let (mut w,_)=replay_setup().unwrap();
 map(&mut w,false);w.listener.task_names.clear();
 let mut data=vec![];let mut bad=vec![];let mut ticks=0;
 for (i,x)in rows.iter().enumerate(){
   let mut l=reload::Listener::default();l.update_tasks(&game,&mut w.cfg);
   let mut s=state(&mut w,x);
   s.houses[0].faction="French".into();s.houses[1].money=400;
   s.houses[0].power_output=200;s.houses[0].power_drain=50;
   let mut b=Brain::new(1,1);let mut last=-1i64;let mut tries=0;
   let mut results=vec![];
   for a in x["steps"].as_array().unwrap(){
    let f=a["f"].as_u64().unwrap()as u32;s.current_frame=f;
    let part=a["cfg"].as_str().unwrap();
    let folder=if part.is_empty(){game.clone()}else{home.join("cfg").join(part)};
    l.update_tasks(&folder,&mut w.cfg);
    let intel=crate::special::Feed::decode(f,123,&serde_json::to_vec(&json!({"pid":123,"frame":f,"supers":a["supers"]})).unwrap()).unwrap();
    let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
    snap.troops=units::Groups::upper_bound(&s);let v=View::build(&snap,&s.houses[0]);
    b.tasks.refresh(&v,&mut b.operations);
    let mut p=Plan::default();
    b.drain.raid_until=x["raid"].as_u64().map(|u|u as u32);
    b.reaction.plan(&v,&b.operations,&mut b.drain,&mut p);
    if b.task_tick(f){last=f as i64;}
    b.rank(&mut p);
    let mut io=Log(vec![json!([1,1,999])]);
    b.react(&snap,&mut io,false).unwrap();
    let mut series=crate::live::DrainSales::default();
    let mut replies=std::collections::VecDeque::new();
    let start=std::time::Instant::now();
    for q in p.orders{
     if series.defer(q,None,start){continue}
     b.sent(q,f);series.submitted(q,start);replies.push_back(q);
    }
    while let Some(q)=replies.pop_front(){
     let ok=match q.op{
       9=>{io.0.push(json!([q.op,q.seat,q.kind,q.heap,q.x,q.y]));true}
       5=>{
        let ok=x["reply"]=="ok"||(x["reply"]=="retry"&&tries>0);
        tries+=1;io.0.push(json!([q.op,q.seat,q.actor,ok]));ok
       }
       _=>panic!("unexpected {}",q.op),
     };
     b.ack(f,&Receipt{order:q,frame:f,status:if ok{1}else{2},code:if ok{0}else{-5},age:0.},&w);
     if q.drain.is_some(){
       series.resume(q,&mut b,|b,next,_,_|{
         b.sent(next,f);replies.push_back(next);true
       });
     }
    }
    let mut kept=b.drain.accepted.iter().map(|(&(p,n),&exp)|(p,n,exp)).collect::<Vec<_>>();kept.sort_unstable();
    let r=json!({"f":f,"error":p.maneuver_error,"orders":io.0,"last":last,"keep":kept});
    if ["f","orders","last","keep"].into_iter().any(|k|a[k]!=r[k])||a["error"].is_null()!=r["error"].is_null(){bad.push((i,f));}
    ticks+=1;results.push(r);
   }
   data.push(results);
 }
 if let Some(p)=std::env::var_os("NX_DRAIN26_RESULTS"){
   fs::write(p,serde_json::to_vec(&data).unwrap()).unwrap();
 }
 eprintln!("{} schedules, {ticks} steps, {} mismatches {:?}",data.len(),bad.len(),bad.iter().take(10).collect::<Vec<_>>());
 assert_eq!((data.len(),ticks),(196,2940));assert!(bad.is_empty());
}
