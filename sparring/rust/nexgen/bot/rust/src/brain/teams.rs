use super::*;
use rayon::prelude::*;
use std::time::Instant;

#[derive(Default)]
struct TeamInput{
    jobs:Vec<expansion::EscortObjective>,
    goals:HashMap<(u32,String),i32>,
    locks:HashSet<u32>,exits:clearance::Exits,legs:Vec<clearance::Leg>,
}

impl Brain{
    // Only the elected loop retains the joint squad history. Every member keeps
    // its own production, claims and native execution history across elections.
    pub(crate) fn plan_teams(brains:&mut [Self],s:&Snap,plans:&mut [(Plan,u64)]){
        if !plans.iter().any(|x|!x.0.peers.is_empty()){return}
        let indices:HashMap<_,_>=brains.iter().enumerate().map(|(i,b)|(b.ptr,i)).collect();
        let order:HashMap<_,_>=s.s.objects.iter().enumerate().map(|(i,u)|(u.pointer_self,i)).collect();
        let inputs:Vec<_>=brains.iter().zip(plans.iter()).map(|(b,(p,_))|{
            if p.peers.first()!=Some(&b.ptr){return None}
            let mut t=TeamInput::default();
            for h in &p.peers{
                let j=indices[h];
                t.goals.extend(brains[j].air_goals());
                t.jobs.extend(brains[j].expansion.escort_jobs(s,*h));
                t.locks.extend(plans[j].0.reserved.iter().copied());
                t.exits.include(&brains[j].exits);
                t.legs.extend(plans[j].0.legs.iter().cloned());
            }
            t.legs.sort_by_key(|x|order.get(&x.order.actor).copied());
            Some(t)
        }).collect();
        brains.par_iter_mut().zip(plans.par_iter_mut()).zip(inputs).for_each(|((b,(p,cost)),input)|{
            let Some(t)=input else{return};
            let now=Instant::now();
            let Some(h)=s.s.houses.iter().find(|h|h.self_==b.ptr&&controlled(h))else{return};
            let v=View::team(s,h,&p.peers);
            p.reserved=t.locks;b.director.jobs=t.jobs;
            match b.director.start(&v,&p.peers,&p.reserved,&t.goals,&t.exits,&t.legs){
                Ok(cmd)=>p.maneuver=Some(cmd),
                Err(e)=>p.maneuver_error=Some(format!("{e:#}")),
            }
            *cost+=now.elapsed().as_nanos() as u64;
        });
    }
    // Only the main thread touches native command queues. Between priority
    // yields all independent directors can keep planning on the Rayon pool.
    pub(crate) fn finish_tactics<R>(brains:&mut [Self],s:&Snap,plans:&mut [(Plan,u64)],
        source:&mut R,watch:impl Fn(&R)->Option<crate::bridge::MarkerView<'_>>,
        mut execute:impl FnMut(&mut R,&mut [Self],usize,&mut Plan)->Result<()>)->Result<()>{
        while brains.iter().zip(plans.iter()).any(|(b,(p,_))|p.maneuver.is_some()&&b.director.waiting()){
            for (i,(p,_))in plans.iter_mut().enumerate(){
                if p.maneuver.is_some()&&brains[i].director.waiting(){
                    execute(source,brains,i,p)?;
                    anyhow::ensure!(p.maneuver.is_none(),"early batch was not consumed");
                }
            }
            let signals=watch(source);
            brains.par_iter_mut().zip(plans.par_iter_mut()).for_each(|(b,(p,cost))|{
                if !b.director.waiting()||p.maneuver.is_some()||p.maneuver_error.is_some(){return}
                let now=Instant::now();
                let Some(h)=s.s.houses.iter().find(|h|h.self_==b.ptr&&controlled(h))else{return};
                // The first preview remains immediate. A later step may have
                // waited behind other houses or another job on this worker.
                if b.director.markers_changed(||signals.as_ref()?.rows()){p.legs.clear();return}
                match b.director.resume(&View::team(s,h,&p.peers)){
                    Ok(cmd)=>p.maneuver=Some(cmd),
                    Err(e)=>p.maneuver_error=Some(format!("{e:#}")),
                }
                *cost+=now.elapsed().as_nanos()as u64;
            });
        }
        if !plans.iter().any(|(p,_)|p.resumed||!p.peers.is_empty()){return Ok(())}
        let indices:HashMap<_,_>=brains.iter().enumerate().map(|(i,b)|(b.ptr,i)).collect();
        let mut joined=vec![false;brains.len()];
        let mut handled=vec![HashSet::new();brains.len()];
        for (i,(p,_)) in plans.iter().enumerate().filter(|(_, (p,_))|p.resumed||!p.peers.is_empty()){
            let Some(cmd)=p.maneuver.as_ref() else{continue};
            joined[i]=true;
            for owner in &p.peers{joined[indices[owner]]=true;}
            for ptr in &cmd.owned{
                if let Some(i)=s.index.get(ptr).and_then(|u|indices.get(&u.pointer_house)){handled[*i].insert(*ptr);}
            }
        }
        brains.par_iter_mut().zip(plans.par_iter_mut()).zip(handled).enumerate().for_each(|(i,((b,(p,cost)),handled))|{
            if !joined[i]{return}
            let now=Instant::now();
            p.cancel_moves.extend(handled);
            p.legs.clear();
            b.rank(p);
            *cost+=now.elapsed().as_nanos() as u64;
        });
        Ok(())
    }
}
