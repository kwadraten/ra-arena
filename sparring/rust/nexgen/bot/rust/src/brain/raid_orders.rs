use super::*;
#[derive(Clone, Copy)]
pub(in crate::brain) struct RaidLeg {
    pub rider:Key, pub objective:Option<Key>, pub origin:Pos, pub waypoint:Pos,
    pub since:u32, pub sent:u32, pub avoided:Option<Pos>,
}
// One admission per receipt. A token only lives on this side of the command ring.
pub(in crate::brain) struct SalePass{
    pub token:u32,pub attempt:u32,pub session:u64,pub owner:u32,pub next:usize,
    pub ready:bool,pub assembled:Vec<usize>,pub started:u32,pub accepted:bool,
}
impl SalePass{
    pub fn token()->u32{
        use std::sync::atomic::{AtomicU32,Ordering};
        static LAST:AtomicU32=AtomicU32::new(1);
        loop{let n=LAST.fetch_add(1,Ordering::Relaxed);if n!=0{return n}}
    }
}
#[derive(Default)]
pub(in crate::brain) struct RaidState{
    pub legs:HashMap<Key,RaidLeg>,
    pub sent:Option<(u32,Pos)>,
    pub feints:HashMap<Key,(u32,Pos,Pos)>,
    pub approaches:HashMap<Key,Key>,
    pub exited:HashSet<Key>,
    pub entered:HashMap<Key,(Key,u32)>,
    pub lost_since:HashMap<Key,u32>,
    pub planted:HashMap<Key,(Key,u32)>,
    pub selling:Option<(usize,Key,u32)>,
    pub pass:Option<Box<SalePass>>,
}
impl Task{
    pub(super) fn chrono_trigger(v:&View,need_miner:bool)->bool{
        !need_miner&&v.own.iter().any(|o|o.object_type==6&&v.w.name(o)=="GACSPH")
    }
    fn crew_bound(&self,key:&str)->Result<Count>{
        self.integer_setting(key,1)
    }
    pub(super) fn passenger_orders(&self,session:u64,owner:u32,eligible:impl Fn(&str)->bool)->Result<Vec<Request>>{
        let mut draw=Draw::task(session,owner,&[],&self.name,self.action(),self.attempt);
        self.draw_passengers(&mut draw,eligible)
    }
    fn draw_passengers(&self,draw:&mut Draw,eligible:impl Fn(&str)->bool)->Result<Vec<Request>>{
        let transport=self.required("Transport")?;
        let from=self.crew_bound("MinCount")?;
        let to=self.crew_bound("MaxCount")?;
        // randint is inclusive, even when its lower bound is negative.
        // A nonpositive draw consumes the draw but produces no pairs.
        let mut count=draw.count(from,to).ok_or_else(||anyhow::anyhow!("ValueError {}.ChronoTeam: empty integer interval",self.name))?;
        let mut options=self.required("Passengers")?.split(',').filter(|n|eligible(n)).collect::<Vec<_>>();
        let mut requests=vec![];
        while count.take_one(){
            if options.is_empty(){return Ok(vec![])}
            let idx=draw.inclusive((options.len()-1)as u32) as usize;
            let name=options[idx];
            requests.push(Request::new(transport,None));
            requests.push(Request::new(name,None));
            if name=="TANY"{options.remove(idx);}
        }
        Ok(requests)
    }
    pub(super) fn schedule_transport(&mut self,v:&View,opening:Option<u32>,neighbors:&[u32],waiting:bool)->Result<()>{
        if !self.next_attempt(v)||!self.start_ready(v,opening)?{return Ok(())}
        if self.action()=="ChronoTeam"&&!Self::chrono_trigger(v,waiting){
            if self.stage==Stage::Scheduled&&self.due.is_some_and(|f|v.f>=f){self.close();}
            return Ok(())
        }
        if !self.due(v,neighbors)?||self.action()=="AlliedTheft"&&waiting{return Ok(())}
        self.requests=if self.action()=="Theft"{
            vec![Request::new(self.required("Transport")?,None),Request::new(self.required("Unit")?,None)]
        }else{
            self.passenger_orders(v.snap.s.economy_session_id,v.h.self_,|n|v.w.producible(n).is_some_and(|ty|v.unit_eligible(ty)))?
        };
        self.stage=if self.requests.is_empty(){Stage::Done}else{Stage::Active};
        Ok(())
    }
}
impl Brain{
    pub(in crate::brain) fn expire_chrono(&mut self,v:&View,miners_only:bool){
        if !enabled(v){return}
        for t in self.tasks.tasks.values_mut().filter(|t|t.action()=="ChronoTeam"&&t.stage==Stage::Scheduled&&t.due.is_some_and(|f|v.f>=f)){
            if !Task::chrono_trigger(v,miners_only||self.waiting_miner){t.close();}
        }
    }
    pub(in crate::brain) fn raid_sale_reply(&mut self,r:&Receipt){
        for t in self.tasks.tasks.values_mut(){
            if let Some((i,key,frame))=t.raid.selling{
                if r.order.seat!=self.id||r.order.op!=5||r.order.kind!=0||
                    key!=(r.order.actor,r.order.x as u32)||frame!=r.frame||
                    t.raid.pass.as_ref().map_or(0,|x|x.token)!=r.order.capture{continue}
                t.raid.selling=None;
                let mut pass=t.raid.pass.take();
                if !matches!(t.stage,Stage::Active|Stage::Assault)||r.status!=1||r.code!=0{continue}
                if pass.as_ref().is_some_and(|x|x.owner!=self.ptr||x.attempt!=t.attempt||x.next!=i+1){continue}
                if !t.requests.get(i).is_some_and(|x|x.target==Some(key)&&
                    (pass.is_none()||x.reg=="ENGINEER"&&x.returning)){continue}
                // Releasing an engineer leaves its existing membership in place
                // until the regular missing-object grace period or team closure.
                let req=&mut t.requests[i];
                if pass.is_some()&&req.unit.is_some()&&req.held(){req.retained=true;}
                req.state=State::Done;
                if t.action()=="Theft"{t.close();}
                if let Some(p)=pass.as_mut(){
                    p.accepted=true;
                    if p.next>=t.requests.len()&&p.ready&&p.assembled.is_empty(){t.close();}
                    else{t.raid.pass=pass;}
                }
            }
        }
        if r.order.capture!=0{self.tasks.publish(&mut self.operations);}
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::{json,Value};
    #[test]
    fn raid23_sale_receipt_rejects_stale_identity_and_preserves_other_pairs(){
        let key=(9001,0x8000000a);
        let send=Order{seat:2,op:5,kind:0,actor:key.0,x:key.1 as i32,..Default::default()};
        let reply=|order,frame,status,code|Receipt{frame,order,status,code,age:0.};
        for action in ["Theft","AlliedTheft","ChronoTeam"]{
            let mut b=Brain::new(2,2);
            let mut t=example(action,"FV",(100,1),key);
            t.requests.push(Request::new("ENGINEER",Some(key)));
            t.requests[1].state=State::Active;
            if action!="Theft"{
                t.requests.push(Request::new("FV",None));
                t.requests.push(Request::new("SPY",None));
            }
            t.raid.selling=Some((1,key,30));
            b.tasks.tasks.insert("raid".into(),t);
            for stale in [
                reply(send,29,1,0),
                reply(Order{x:0,..send},30,1,0),
                reply(Order{x:45,..send},30,1,0),
                reply(Order{actor:123,..send},30,1,0),
                reply(Order{kind:2,..send},30,1,0),
                reply(Order{seat:3,..send},30,1,0),
                reply(Order{op:7,..send},30,1,0),
            ]{
                b.raid_sale_reply(&stale);
                assert_eq!(b.tasks.tasks["raid"].raid.selling,Some((1,key,30)));
            }
            b.raid_sale_reply(&reply(send,30,2,-11));
            let t=b.tasks.tasks.get_mut("raid").unwrap();
            assert!(t.raid.selling.is_none());
            assert_eq!(t.requests[1].state,State::Active);
            t.raid.selling=Some((1,key,60));
            b.raid_sale_reply(&reply(send,30,1,0));
            assert_eq!(b.tasks.tasks["raid"].raid.selling,Some((1,key,60)));
            b.raid_sale_reply(&reply(send,60,1,0));
            let t=&b.tasks.tasks["raid"];
            assert!(t.raid.selling.is_none());
            assert_eq!(t.requests[1].state,State::Done);
            if action=="Theft"{assert_eq!(t.stage,Stage::Done);}
            else{
                assert_eq!(t.stage,Stage::Active);
                assert_eq!(t.requests[3].state,State::Waiting);
            }
        }
    }
    #[test]
    fn chrono26_large_intervals(){
        let Some((_,dir))=crate::brain::directions::tests::replay_setup()else{return};
        let root=dir.parent().unwrap().join("chrono26_cases");
        let data:Vec<Value>=serde_json::from_slice(&std::fs::read(root.join("beyond.json")).unwrap()).unwrap();
        assert_eq!(data.len(),6678);
        for (i,r) in data.iter().enumerate(){
            let task=Task::new(r["name"].as_str().unwrap().into(),serde_json::from_value(r["row"].clone()).unwrap());
            let seed=r["seed"].as_u64().unwrap();let mut draw=Draw::new(seed);
            let result=task.draw_passengers(&mut draw,|_|true);
            let want=&r["expected"];
            let names=match result{
                Ok(out)=>{assert!(want["error"].is_null(),"case {i}");out.into_iter().map(|q|q.reg).collect::<Vec<_>>()}
                Err(e)=>{assert_eq!(want["error"],"ValueError","case {i}");assert!(e.to_string().starts_with("ValueError"));vec![]}
            };
            assert_eq!(json!(names),want["orders"],"case {i}");
            assert_eq!(draw.unit().to_bits(),want["next"].as_u64().unwrap(),"case {i}");
            if let Some(n)=want["n"].as_str(){
                let actual=Draw::new(seed).count(task.crew_bound("MinCount").unwrap(),task.crew_bound("MaxCount").unwrap());
                assert_eq!(actual,Some(Count::parse(n).unwrap()),"case {i}");
            }
        }
        eprintln!("{} full integer, order, error and next draw comparisons",data.len());
    }
    #[test]
    fn chrono26_signed_pairs(){
        let Some((mut w,dir))=crate::brain::directions::tests::replay_setup()else{return};
        let root=dir.parent().unwrap().join("chrono26_cases");
        let a:Value=serde_json::from_slice(&std::fs::read(root.join("agenda.json")).unwrap()).unwrap();
        w.listener.update_tasks(&root.join("hot/0"),&mut w.cfg);
        let mut task=Task::new("ChronoTeam".into(),partitions(&w,"Alliance")["ChronoTeam"].clone());
        let seeds=a["seeds"].as_array().unwrap();
        assert_eq!(seeds.len(),50);
        for q in seeds{
            let mut draw=Draw::new(q["i"].as_u64().unwrap());
            let out=task.draw_passengers(&mut draw,|_|true).unwrap();
            let names=out.iter().map(|r|&r.reg).collect::<Vec<_>>();
            assert_eq!(json!(names),q["orders"]);
            assert!(matches!(names.len(),2|4|6));
            assert!(names.iter().step_by(2).all(|t|t.as_str()=="FV"));
            assert!(names.iter().filter(|t|t.as_str()=="TANY").count()<=1);
            assert_eq!(draw.unit().to_bits(),q["next"]);
        }
        for (text,expected) in [("-２_３",-23),(" +٠३ ",3),("0",0),("-0",0)]{
            task.row.insert("MinCount".into(),text.into());
            assert_eq!(task.crew_bound("MinCount").unwrap(),Count::Small(expected));
        }
        for text in ["","+","1.0","_3","3_","1__2","²","- 2"]{
            task.row.insert("MinCount".into(),text.into());
            assert!(task.crew_bound("MinCount").is_err());
        }
        let wide:Vec<(u64,i64,i64,i64,u64)>=serde_json::from_slice(&std::fs::read(root.join("wide.json")).unwrap()).unwrap();
        assert_eq!(wide.len(),320);
        for(seed,low,high,count,next)in wide{
            let mut d=Draw::new(seed);
            assert_eq!(d.between(low,high),count);
            assert_eq!(d.unit().to_bits(),next);
        }
    }
    #[test]
    fn chrono23_selection(){
        let Some((w,dir))=crate::brain::directions::tests::replay_setup()else{return};
        let cases:Vec<(u64,u32,u32,String,Vec<String>,Value)>=serde_json::from_slice(
            &std::fs::read(dir.parent().unwrap().join("chrono23-select.json")).unwrap()).unwrap();
        assert_eq!(cases.len(),2048);
        for(session,owner,attempt,action,allowed,want)in cases{
            let mut t=Task::new(action.clone(),w.cfg.special[&format!("GDI.{action}")].clone());
            t.attempt=attempt;
            let result=t.passenger_orders(session,owner,|reg|allowed.iter().any(|a|a==reg)).unwrap();
            assert_eq!(json!(result.iter().map(|r|&r.reg).collect::<Vec<_>>()),want,"{session} {owner} {attempt} {action}");
        }
    }
}
