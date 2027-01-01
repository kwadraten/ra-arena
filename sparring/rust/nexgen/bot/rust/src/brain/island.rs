use super::*;
use crate::brain::{ground::mid,clearance::bounds_distance,task_book::{self,Task as Team,State,Trip}};
use task_motion::friendly;

// Match chrono_targets.nearby_sites. Capture targets can be neutral objects,
// so the additional exclusion set is the player's actual combat buildings.
pub(super) fn nearby(v:&View,b:&Object,offsets:&[Pos],claimed:&HashSet<Pos>)->Option<Pos>{
    let(x,y)=point(b);let size=v.w.size(b.pointer_technotypeclass);
    let mut blocked=HashSet::new();
    for u in v.snap.s.objects.iter().filter(|o|o.object_type==6&&live(o)){
        let (i,j)=raw(u);let (a,c)=raw(b);
        if i.abs_diff(a)>=4096||j.abs_diff(c)>=4096{continue}
        if !v.snap.s.houses.iter().any(|h|h.self_==u.pointer_house&&!matches!(h.name.as_str(),"Neutral"|"Special")){continue}
        let (left,top)=point(u);let s=v.w.size(u.pointer_technotypeclass);
        for px in left..left+s.w{for py in top..top+s.h{blocked.insert((px,py));}}
    }
    (x-5..x+size.w+5).flat_map(|i|(y-5..y+size.h+5).map(move|j|(i,j)))
        .filter(|&(i,j)|offsets.iter().all(|&(dx,dy)|{
            let q=(i+dx,j+dy);
            v.w.ground.passable.contains(&q)&&!blocked.contains(&q)&&!claimed.contains(&q)
        })).min_by_key(|&p|(bounds_distance(mid(p),(x,y),size).to_bits(),p))
}
impl Reaction{
    pub(super) fn unload_transport(&mut self,v:&View,truck:&Object,io:&mut impl Native)->bool{
        let key=id(truck);
        if truck.current_mission==16||self.stamped(key,v.f,"unload",30){return false}
        if !io.write(Order::unit(v.h.array_index,truck,16),"unload"){return false}
        self.task_orders.insert(key,(v.f,"unload".into()));true
    }
    pub(super) fn island(&mut self,v:&View,t:&mut Team,io:&mut impl Native,testing:bool)->Result<()>{
        let Some(flight)=t.requests.first()else{return Ok(())};
        if flight.state==State::Lost{t.close();return Ok(())}
        if flight.state!=State::Active{return Ok(())}
        let owner=|k|task_book::lookup(v,k).filter(|o|o.pointer_house==v.h.self_);
        let Some(heli)=flight.unit.and_then(owner)else{return Ok(())};
        if self.unavailable_for_crew(heli){return Ok(())}
        let mut remaining=vec![];
        for(i,r)in t.requests.iter_mut().enumerate().skip(1){
            if r.terminal(){continue}
            if !r.returning{remaining.push(i);continue}
            let Some(u)=r.unit.and_then(owner).filter(|u|live(u))else{continue};
            let b=r.target.and_then(|key|task_book::lookup(v,key)).filter(|o|live(o));
            let Some(b)=b.filter(|o|!friendly(v,o))else{self.release(r);continue};
            if self.unavailable_for_crew(u){continue}
            if bounds_distance(raw(u),point(b),v.w.size(b.pointer_technotypeclass))<=3.{
                let k=id(u);
                if !self.stamped(k,v.f,"island capture",120)&&io.write(enter(v,u,b),"island capture"){
                    self.task_orders.insert(k,(v.f,"island capture".into()));
                }
            }else{self.approach_building(v,u,b,&[],"island capture",io)?;}
        }
        if matches!(t.sortie.trip,Trip::Load)&&!remaining.is_empty(){
            let batch=remaining.iter().take(t.sortie.capacity).copied().collect::<Vec<_>>();
            let Some(crew)=batch.iter().map(|&k|{
                let r=&t.requests[k];if r.state!=State::Active{return None}
                r.unit.and_then(owner)
            }).collect::<Option<Vec<_>>>()else{return Ok(())};
            let mut nav=v.snap.combat_snapshot(v.snap.s);
            iron::block_trees(&mut nav);
            if !self.board(&View::build(&nav,v.h),heli,&crew,io)?{return Ok(())}
            if testing{io.observe(serde_json::json!({"island":"aboard","heli":id(heli),"crew":crew.iter().map(|u|id(u)).collect::<Vec<_>>()}));}
            t.sortie.trip=Trip::Out(batch);
        }
        if let Trip::Out(batch)=&t.sortie.trip{
            if batch.iter().all(|&i|t.requests[i].unit.and_then(owner).is_none_or(|o|o.transporter!=heli.pointer_self)){
                for &i in batch{t.requests[i].returning=true;}
                t.sortie.trip=Trip::Home;return Ok(())
            }
            let target=v.snap.s.objects.iter().find(|b|b.object_type==6&&batch.iter().any(|&i|t.requests[i].target==Some(id(b))));
            if let Some(b)=target{
                let dest=nearby(v,b,&[(0,0)],&HashSet::new()).map(mid).unwrap_or_else(||raw(b));
                if gap(raw(heli),dest)>1.5{
                    self.task_path(v,heli,dest,1.,None,&[],"island flight",io)?;
                    return Ok(())
                }
            }
            self.unload_transport(v,heli,io);return Ok(())
        }
        if matches!(t.sortie.trip,Trip::Home)||remaining.is_empty(){
            let radius=get(&v.books.cfg.tactical,"Maneuver","BaseRadius").parse::<f64>().unwrap_or(6.);
            let near=v.own.iter().any(|b|b.object_type==6&&bounds_distance(raw(heli),point(b),v.w.size(b.pointer_technotypeclass))<=radius);
            if !near&&gap(raw(heli),t.sortie.home)>4.{
                self.task_path(v,heli,t.sortie.home,3.,None,&[],"island return",io)?;
            }else if !remaining.is_empty(){t.sortie.trip=Trip::Load;}
            else if t.requests.iter().skip(1).all(|r|r.terminal()){
                for r in &mut t.requests{if !r.terminal(){self.release(r);}}
                t.close();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::directions::{campaign::fixtures::{map,state},tests::replay_setup};
    use serde_json::{json,Value};
    #[derive(Default)]
    struct Trace{pos:HashMap<u32,Pos>,calls:Vec<Value>,fail:bool}
    impl Native for Trace{
        fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
            self.calls.push(json!(["Q",q.probes.iter().map(|p|{let g=p.goal.unwrap();json!([p.unit,p.unique_id,g.x,g.y,p.max_cells])}).collect::<Vec<_>>()]));
            for p in &mut q.probes{p.valid=true;p.reachable=true;p.waypoint=p.goal;
                let g=p.goal.unwrap();p.distance_cells=gap(self.pos[&p.unit],(g.x,g.y));}
            q.version=1;Ok(q)
        }
        fn hold_marker(&self)->bool{true}
        fn write(&mut self,q:Order,_:&str)->bool{
            self.calls.push(json!(["W",q.actor,q.kind,[q.x,q.y],q.target]));
            !(self.fail&&q.kind==16)
        }
    }
    #[test]
    fn island23_sorties(){
        let Some((mut w,dir))=replay_setup()else{return};
        map(&mut w,false);
        w.ground.passable=(0..75).flat_map(|x|(0..45).map(move|y|(x,y))).collect();
        let data:Vec<Vec<Value>>=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("island23-frames.json")).unwrap()).unwrap();
        let(mut frames,mut errors,mut calls)=(0,0,0);
        for(i,episode)in data.iter().enumerate(){
            let mut r=Reaction::default();
            let mut t=task_book::example("IslandCapture","SHAD",(101,1101),(0,0));
            t.sortie.home=(6*256+128,14*256+128);
            t.sortie.capacity=episode[0]["capacity"].as_u64().unwrap() as usize;
            for k in 0..7{t.requests.push(task_book::example("IslandCapture","ENGINEER",(102+k,1102+k),(109+k,1109+k)).requests.remove(0));}
            for row in episode{
                let mut s=state(&mut w,row);
                for(k,u)in s.objects.iter_mut().enumerate(){u.transporter=row["units"][k][13].as_u64().unwrap()as u32;}
                let intel=crate::special::Intel::default();
                let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
                let v=View::build(&snap,&s.houses[0]);
                r.active.clear();if row["reactive"]==true{r.active.insert((101,1101));}
                for (idx,req)in t.requests.iter_mut().enumerate().skip(1){
                    if row["wait"]==idx{req.state=State::Waiting;}else if req.state==State::Waiting{req.state=State::Active;}
                }
                let mut io=Trace{pos:s.objects.iter().map(|u|(u.pointer_self,raw(u))).collect(),fail:row["refuse"]==true,..Default::default()};
                r.island(&v,&mut t,&mut io,false).unwrap();
                let got=json!([match t.sortie.trip{Trip::Home=>"home",Trip::Out(_)=>"out",Trip::Load=>"load"},
                    format!("{:?}",t.stage).to_lowercase(),t.requests.iter().map(|r|r.returning).collect::<Vec<_>>()]);
                let want=json!([row["stage"],row["status"],row["returning"]]);
                let expected=row["calls"].as_array().unwrap();
                if got!=want||io.calls!=*expected{
                    if errors<6{let k=io.calls.iter().zip(expected).take_while(|(a,b)|a==b).count();
                        eprintln!("{i} {} {} {} at {k}: {} vs {}",v.f,got,want,json!(io.calls.get(k)),json!(expected.get(k)));}
                    errors+=1;
                }
                frames+=1;calls+=expected.len();
            }
        }
        eprintln!("island {frames} states {calls} events {errors} differences");
        assert_eq!((frames,calls,errors),(350,395,0));
    }
}
