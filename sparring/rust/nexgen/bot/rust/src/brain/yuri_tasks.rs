//! Orders for the two Yuri production tasks. Field control is handed over
//! separately, after an identity has been observed in the native snapshot.
use super::*;

impl View<'_> {
    pub(in crate::brain) fn task_enemy(&self, owner: u32) -> bool {
        owner != self.h.self_ && self.snap.s.houses.iter().any(|h| {
            h.self_ == owner && !matches!(h.name.as_str(),"Neutral"|"Special")
                && !matches!(h.faction.as_str(),"Neutral"|"Special")
                && self.h.allies_mask & 1u32.checked_shl(h.array_index as u32).unwrap_or(0)==0
                && h.allies_mask & 1u32.checked_shl(self.h.array_index as u32).unwrap_or(0)==0
        })
    }
    pub(super) fn prepare_initiates(&self) -> bool {
        let vars = &self.facts.vars;
        vars.get("SurvivalPressure").is_some_and(|p|*p <= -1.)
            && vars.get("CashAfterT").is_some_and(|c|*c > 3000.)
            && !self.snap.s.houses.iter().any(|h|h.faction=="YuriCountry" && self.task_enemy(h.self_))
            && ["NACLON","YAGNTC"].iter().all(|&reg|
                self.own.iter().any(|b|b.object_type==6 && self.w.name(b)==reg))
    }
}
impl Task {
    pub(super) fn chaos_expired(&self,f:u32)->Result<bool>{
        Ok(self.action()=="ChaosRaid" && f as f64 >= self.setting("BeforeT",5.)? * 1260.)
    }
    pub(super) fn schedule_yuri(&mut self,v:&View,opening:Option<u32>,neighbors:&[u32],miner:bool)->Result<()>{
        if self.stage==Stage::Done && (!self.repeatable()||self.due.is_some_and(|d|v.f<=d)||self.chaos_expired(v.f)?){return Ok(())}
        if !self.next_attempt(v)||!self.start_ready(v,opening)?{return Ok(())}
        if self.action()=="ChaosRaid"{
            if self.chaos_expired(v.f)?{self.close();return Ok(())}
            if miner || !v.chaos_target_present(){return Ok(())}
        }else if !v.prepare_initiates(){return Ok(())}
        if self.due(v,neighbors)?{
            self.requests=vec![Request::new(self.required("Unit")?,None)];
            self.stage=Stage::Active;
        }
        Ok(())
    }
    pub(super) fn queue_yuri(&mut self,v:&View,miner:bool,awaiting:bool)->Result<bool>{
        if self.action()=="ChaosRaid" && self.requests.iter().all(|r|r.state==State::Waiting){
            if self.chaos_expired(v.f)?{self.close();return Ok(false)}
            if miner{return Ok(false)}
        }
        if self.action()=="PrepareBrutes"{
            if !v.prepare_initiates(){return Ok(false)}
            // An outstanding receipt refers to a request by index.
            if !awaiting{self.requests.retain(|r|r.state!=State::Lost);}
            if !self.requests.iter().any(|r|matches!(r.state,State::Waiting|State::Ordered|State::Producing)){
                self.requests.push(Request::new(self.required("Unit")?,None));
            }
        }
        Ok(true)
    }
}
impl Request {
    pub(super) fn bind_clones(&self,v:&View,claimed:&HashSet<Key>,extra:&mut Vec<Request>){
        for u in &v.snap.s.objects{
            let k=id(u);
            if u.pointer_house!=v.h.self_ || u.health<=0 || self.unit==Some(k)
                || self.baseline.contains(&k) || claimed.contains(&k)
                || v.w.name(u)!=self.reg || extra.iter().any(|r|r.unit==Some(k)){continue}
            if v.own.iter().any(|b|b.object_type==6 && v.w.name(b)=="NACLON"
                && ground::gap(ground::raw(u),ground::raw(b))<=5.){
                let mut copy=Request::new(&self.reg,None);
                copy.unit=Some(k);
                copy.state=State::Active;
                extra.push(copy);
            }
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::directions::{fixtures::{state,map},tests::replay_setup};
    use serde_json::{Value,json};
    use crate::special::Intel;
    fn fixture(w:&mut World,x:&Value)->GameState{
        let mut s=state(w,x);
        s.tech_level=10;
        s.economy_session_id=x["seed"].as_u64().unwrap();
        s.houses[0].faction="YuriCountry".into();
        s.houses[0].type_array_index=9;
        s.houses[1].faction=x["enemy"].as_str().unwrap().into();
        s.houses[2].faction="British".into();
        s.houses[0].allies_mask|=8;
        s.houses[2].allies_mask|=2;
        for pair in x["carried"].as_array().unwrap(){
            let o=s.objects.iter_mut().find(|u|u.pointer_self==pair[0].as_u64().unwrap()as u32).unwrap();
            o.transporter=pair[1].as_u64().unwrap()as u32;o.on_map=false;o.in_limbo=true;
        }
        for name in ["INIT","CAOS"]{
            let ty=w.types.get_mut(&w.ids[name]).unwrap();
            ty.prerequisites.clear();ty.tech_level=1;ty.required_houses= -1;ty.forbidden_houses= -1;
        }
        s
    }
    #[test]
    fn init24_schedules_and_time_limits(){
        let Some((mut w,dir))=replay_setup()else{return};
        map(&mut w,false);
        let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("resume24/init24-cases1.json")).unwrap()).unwrap();
        let mut errors=0;let mut checks=0;
        for row in &rows{
            let mut s=fixture(&mut w,row);
            let name=row["action"].as_str().unwrap();
            let mut b=Brain::new(1,1);
            b.tasks.tasks.insert(name.into(),Task::new(name.into(),serde_json::from_value(row["settings"].clone()).unwrap()));
            for expected in row["samples"].as_array().unwrap(){
                s.current_frame=expected[0].as_u64().unwrap()as u32;
                b.waiting_miner=expected[1]==true;
                let info=Intel::default();
                let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
                let mut v=View::build(&snap,&s.houses[0]);
                v.facts.vars.insert("CashAfterT",expected[2].as_f64().unwrap());
                if let Some(p)=expected[3].as_f64(){v.facts.vars.insert("SurvivalPressure",p);}
                let mut plan=Plan::default();let mut busy=[false;6];
                b.order_tasks(&v,&mut plan,&mut busy);
                let entries=plan.orders.iter().filter(|o|o.op==1).map(|o|&w.types[&o.target].reg_id).collect::<Vec<_>>();
                let t=&b.tasks.tasks[name];
                let actual=json!([v.f,b.waiting_miner,expected[2],expected[3],v.prepare_initiates(),v.chaos_target_present(),
                    format!("{:?}",t.stage).to_lowercase(),t.due.map_or(-1,|d|d as i64),t.attempt,entries]);
                if actual!=*expected{
                    if errors<6{eprintln!("{} {} {} want {expected} got {actual}",name,row["seed"],row["case"]);}
                    errors+=1;
                }
                checks+=1;
            }
        }
        eprintln!("init24 schedules {checks} errors {errors}");
        assert_eq!((checks,errors),(3240,0));
    }
}

#[cfg(test)]
mod products_tests{
    use super::*;
    use crate::brain::directions::{fixtures::map,tests::replay_setup};
    use crate::special::Intel;
    use crate::brain::formula::Inputs;
    #[test]
    fn init24_baseline_factory_clone_and_slot_reuse(){
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        let mut s=GameState{current_frame:500,tech_level:10,economy_session_id:19,
            houses:vec![House{self_:1,array_index:1,type_array_index:9,faction:"YuriCountry".into(),..Default::default()}],..Default::default()};
        let ty=w.types.get_mut(&w.ids["INIT"]).unwrap();
        ty.prerequisites.clear();ty.tech_level=1;ty.required_houses= -1;ty.forbidden_houses= -1;
        let obj=|p:u32,reg:&str,x:i32,y:i32|Object{pointer_self:p,unique_id:p+1000,pointer_house:1,
            pointer_technotypeclass:w.ids[reg],object_type:if reg=="INIT"{15}else{6},on_map:true,health:100,
            coordinates:Some(ground::xy((x*256+128,y*256+128))),..Default::default()};
        s.objects=vec![obj(20,"NACLON",20,20),obj(21,"YAGNTC",12,15),obj(22,"YABRCK",14,17),
            obj(23,"YAWEAP",7,9),obj(24,"INIT",21,21)];
        let mut b=Brain::new(1,1);
        let intel=Intel::default();
        let check=|b:&mut Brain,s:&GameState,cash:f64|{
            let snap=Snap::new(&intel,&w,s,&[],[0;4],0,vec![]);
            let mut v=View::build(&snap,&s.houses[0]);
            b.tasks.refresh(&v,&mut b.operations);
            b.tasks.tasks.retain(|_,t|t.action()=="PrepareBrutes");
            v.facts.vars.extend([("SurvivalPressure",-1.),("CashAfterT",cash)]);
            let mut p=Plan::default();let mut busy=[false;6];
            b.order_tasks(&v,&mut p,&mut busy);
            let stock=production::Inventory::observe(&v,b,Some(cash));
            (p.orders.iter().filter(|q|q.op==1).map(|q|q.target).collect::<Vec<_>>(),
             stock.invoke("OwnCount",&[formula::Value::Text("INIT".into())]).unwrap())
        };
        let init=w.ids["INIT"];
        assert_eq!(check(&mut b,&s,3001.),(vec![init],1.));
        b.tasks.sent(init,500);
        s.current_frame+=1;
        s.objects.extend([obj(30,"INIT",25,20),obj(31,"INIT",26,20),obj(32,"INIT",16,16),obj(33,"INIT",14,17)]);
        s.objects.last_mut().unwrap().in_limbo=true;
        s.objects.last_mut().unwrap().on_map=false;
        let mut other=obj(34,"INIT",21,21);other.pointer_house=2;s.objects.push(other);
        let mut assigned=obj(35,"INIT",21,20);assigned.unique_id=5000;s.objects.push(assigned);
        b.operations.members.insert((35,5000));
        s.factories.push(Factory{owner:1,object:33,..Default::default()});
        let (orders,_)=check(&mut b,&s,3001.);
        assert!(orders.is_empty());
        let t=&b.tasks.tasks["PrepareBrutes"];
        assert_eq!(t.requests.len(),2);
        assert_eq!(t.requests[0].unit,Some((33,1033)));
        assert_eq!(t.requests[0].state,State::Producing);
        assert_eq!(t.requests[1].unit,Some((30,1030)));
        assert_eq!(b.operations.members,HashSet::from([(30,1030),(33,1033)]));
        b.tasks.test_ack(init,true);
        s.objects.retain(|x|x.pointer_self!=35);
        let u=s.objects.iter_mut().find(|o|o.pointer_self==33).unwrap();
        u.in_limbo=false;u.on_map=true;
        s.current_frame+=4;
        s.factories.clear();
        assert_eq!(check(&mut b,&s,3000.),(vec![],3.));
        s.current_frame+=4;
        assert_eq!(check(&mut b,&s,3001.),(vec![init],3.));
        b.tasks.sent(init,s.current_frame);
        s.objects.retain(|o|o.pointer_self!=33);
        s.current_frame+=4;
        assert!(check(&mut b,&s,3001.).0.is_empty());
        b.tasks.test_ack(init,true);
        let mut next=obj(33,"INIT",14,17);next.unique_id=2100;s.objects.push(next);
        s.current_frame+=4;
        assert_eq!(check(&mut b,&s,3001.),(vec![init],3.));
        assert_eq!(b.operations.members,HashSet::from([(30,1030),(33,2100)]));
        assert_eq!(b.tasks.tasks["PrepareBrutes"].requests.len(),3);
    }
}
