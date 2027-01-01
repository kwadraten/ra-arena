use super::*;
use prost::Message;
fn equal(a:&[Probe],b:&[Probe])->bool{
    a.len()==b.len()&&a.iter().zip(b).all(|(x,y)|x.encode_to_vec()==y.encode_to_vec())
}

// One priority portion, one issuing owner, one immutable snapshot. Entries own
// copies because serial feedback can change a probe's target or endpoint.
#[derive(Default)]
pub(super) struct Window{
    inflight:VecDeque<(usize,Slice,Query,Option<Query>)>,
    waiting:VecDeque<(Ptr,Vec<Probe>)>,
    remaining:HashMap<Ptr,VecDeque<Vec<Probe>>>,
    checked:HashMap<Ptr,Checked>,
    ready:HashMap<Ptr,Checked>,
}
type Slice=Vec<(Ptr,Vec<Probe>)>;
fn short(group:&[Probe])->bool{
    group.iter().all(|p|p.max_cells>0.&&p.max_cells<=6.&&(0.0..=1.).contains(&p.stop_cells))
}
impl Window{
    pub(super) fn prepare(&mut self,v:&View,ctx:&Director,batch:&[Pending],q:&Query,reply:&Query)->Result<()>{
        self.checked.extend(validate(q,reply)?);
        for (i,r) in batch.iter().zip(&reply.probes){
            if !r.valid||r.reachable||i.q.goal.is_none()||i.terrain{continue}
            let a=&i.a;let u=v.snap.index[&i.p];
            if !matches!(a.kind(),Move|Pressure)||u.movement_domain!=1||
                !(a.limits.radiation||a.limits.cost.is_some())||!independent(a){continue}
            let choices:Vec<_>=a.candidates().into_iter().map(|p|backup(&i.q,p,raw(u),a.tower_safe)).collect();
            let fan=circle_fan(v,ctx,u,a,&i.q);
            let mut steps=choices.chunks(2).chain(fan.chunks(4)).map(|s|s.to_vec());
            if let Some(first)=steps.next(){
                self.waiting.push_back((i.p,first));
                self.remaining.insert(i.p,steps.collect());
            }
        }
        Ok(())
    }
    pub(super) fn start(&mut self,io:&mut impl Native)->Result<()>{
        if self.waiting.len()<2{
            self.remaining.clear();
            if self.checked.is_empty(){self.waiting.clear();}
        }
        self.pump(io)
    }
    fn revoke(&mut self,p:Ptr){
        self.waiting.retain(|(k,_)|*k!=p);
        self.remaining.remove(&p);self.checked.remove(&p);self.ready.remove(&p);
    }
    fn complete(&mut self,p:Ptr,requests:Vec<Probe>,answers:Vec<Probe>){
        if answers.iter().any(|a|a.valid&&a.reachable){self.remaining.remove(&p);}
        else if let Some(group)=self.remaining.get_mut(&p).and_then(|g|g.pop_front()){
            self.waiting.push_back((p,group));
        }
        self.ready.entry(p).or_default().push_back((requests,answers));
    }
    fn chunk(&mut self)->Result<Slice>{
        let mut jobs=vec![];let mut local=true;let mut count=0;
        while let Some((_,q))=self.waiting.front(){
            ensure!((1..=4).contains(&q.len()),"recovery reads must have one to four paths");
            local&=short(q);
            if count+q.len()>if local{8}else{4}{break}
            count+=q.len();jobs.push(self.waiting.pop_front().unwrap());
        }
        let mut live=vec![];
        for (p,probes) in jobs{
            if let Some((request,answers))=self.checked.get_mut(&p).and_then(Checked::pop_front){
                if equal(&request,&probes){self.complete(p,probes,answers);continue}
                self.checked.remove(&p);
            }
            live.push((p,probes));
        }
        Ok(live)
    }
    fn finish(&mut self,group:Slice,q:Query,r:Query)->Result<()>{
        validate(&q,&r)?;
        let mut answers=r.probes.into_iter();
        for (p,probes)in group{
            let reply=answers.by_ref().take(probes.len()).collect();
            self.complete(p,probes,reply);
        }
        Ok(())
    }
    fn pump(&mut self,io:&mut impl Native)->Result<()>{
        while !self.waiting.is_empty()&&self.inflight.len()<2{
            let group=self.chunk()?;
            if group.is_empty(){continue}
            let q=Query{probes:group.iter().flat_map(|(_,v)|v.iter().cloned()).collect(),..Default::default()};
            let slot=usize::from(self.inflight.iter().any(|x|x.0==0));
            let r=io.start_read(slot,&q)?;
            self.inflight.push_back((slot,group,q,r));
        }
        Ok(())
    }
    fn collect(&mut self,io:&mut impl Native,index:usize)->Result<()>{
        let (slot,group,q,r)=self.inflight.remove(index).unwrap();
        let reply=match r{Some(t)=>t,None=>io.take_read(slot,&q)?};
        self.finish(group,q,reply)
    }
    pub(super) fn query(&mut self,io:&mut impl Native,p:Ptr,probes:&[Probe])->Result<Vec<Probe>>{
        if self.waiting.is_empty()&&self.inflight.is_empty()&&self.ready.is_empty(){
            return ask(io,probes,&mut Checked::new())
        }
        loop{
            if let Some((request,result))=self.ready.get_mut(&p).and_then(Checked::pop_front){
                if equal(&request,&probes){return Ok(result)}
                self.revoke(p);
            }
            if let Some(i)=self.inflight.iter().position(|(_,jobs,_,_)|jobs.iter().any(|e|e.0==p)){
                // Other ready groups publish in submission order. A completed
                // earlier callback can fill its free slot before this waiter
                // wakes; a later blocked callback cannot hold up the head.
                let mut earlier=false;
                let (slot,jobs,q,result)=self.inflight.remove(i).unwrap();
                let reply=match result{Some(t)=>t,None=>io.take_read(slot,&q)?};
                if i>0&&self.inflight.front().is_some_and(|x|x.3.is_some()||io.read_ready(x.0)){
                    self.collect(io,0)?;earlier=true;
                }
                self.finish(jobs,q,reply)?;
                if self.inflight.front().is_some_and(|x|x.3.is_some()||io.read_ready(x.0)){self.collect(io,0)?;}
                if earlier{self.pump(io)?;}
                continue
            }
            if !self.waiting.iter().any(|(k,_)|*k==p){
                // The serial head can require another group after rejecting a
                // raw reachable point. Its new request precedes later seeds.
                self.waiting.push_front((p,probes.to_vec()));
            }
            if self.inflight.len()==2{
                self.collect(io,0)?;
                if self.inflight.front().is_some_and(|x|x.3.is_some()||io.read_ready(x.0)){self.collect(io,0)?;}
            }
            self.pump(io)?;
        }
    }
    pub(super) fn close(&mut self,io:&mut impl Native)->Result<()>{
        self.remaining.clear();self.waiting.clear();
        let mut result=Ok(());
        while !self.inflight.is_empty(){
            let next=self.collect(io,0);
            if result.is_ok(){result=next;}
        }
        result
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[derive(Default)]
    struct IO{
        active:[bool;2],submitted:Vec<Vec<(Ptr,i32)>>,received:Vec<usize>,failed:HashSet<i32>,
    }
    impl Native for IO{
        fn query(&mut self,_:Query)->Result<Query>{panic!("expected bounded read")}
        fn start_read(&mut self,slot:usize,q:&Query)->Result<Option<Query>>{
            assert!(!self.active[slot]);self.active[slot]=true;
            self.submitted.push(q.probes.iter().map(|p|(p.unit,p.goal.unwrap().x)).collect());Ok(None)
        }
        fn take_read(&mut self,slot:usize,q:&Query)->Result<Query>{
            assert!(self.active[slot]);self.active[slot]=false;self.received.push(slot);
            let mut r=q.clone();r.version=1;
            for p in &mut r.probes{p.valid=true;p.reachable=!self.failed.contains(&p.goal.unwrap().x);p.waypoint=p.goal;}
            Ok(r)
        }
        fn hold_marker(&self)->bool{true}
        fn write(&mut self,_:Order,_:&str)->bool{panic!("read window must never write")}
    }
    fn probes(p:u32,x:i32,n:i32,limit:f64,stop:f64)->Vec<Probe>{
        (0..n).map(|i|Probe{unit:p,unique_id:p+100,owner:1,max_cells:limit,stop_cells:stop,
            goal:Some(coords((x+i*256,128))),..Default::default()}).collect()
    }
    fn consume(jobs:Vec<(Ptr,Vec<Probe>)>)->Vec<Vec<Ptr>>{
        let mut io=IO::default();let mut w=Window{waiting:jobs.clone().into(),..Default::default()};
        w.start(&mut io).unwrap();
        for (unit,req) in jobs{
            let parts=w.query(&mut io,unit,&req).unwrap();
            assert_eq!(parts.iter().map(|t|t.waypoint).collect::<Vec<_>>(),req.iter().map(|t|t.goal).collect::<Vec<_>>());
        }
        w.close(&mut io).unwrap();assert_eq!(io.active,[false;2]);
        io.submitted.iter().map(|row|row.iter().map(|x|x.0).collect()).collect()
    }
    #[test]
    fn native_search_bounds_keep_long_and_unknown_groups_small(){
        for (limit,stop) in [(0.,0.),(-1.,0.),(6.001,0.),(f64::NAN,0.),(f64::INFINITY,0.),(5.,1.001),(5.,-1.),(5.,f64::NAN)]{
            let chunks=consume((1..=8).map(|p|(p,probes(p,1000,4,limit,stop))).collect());
            assert_eq!(chunks.iter().map(Vec::len).collect::<Vec<_>>(),vec![4;8]);
        }
    }
    #[test]
    fn mixed_groups_preserve_fifo_and_exact_response_partition(){
        let jobs=[(1,3,6.),(2,4,5.),(3,1,20.),(4,4,6.),(5,4,6.)].into_iter().map(|(p,n,limit)|(p,probes(p,1000,n,limit,1.))).collect();
        assert_eq!(consume(jobs),vec![vec![1,1,1,2,2,2,2],vec![3],vec![4,4,4,4,5,5,5,5]]);
    }
    #[test]
    fn ready_head_and_changed_request(){
        let mut io=IO::default();let mut w=Window::default();
        for p in 1..=3{w.waiting.push_back((p,probes(p,1000,4,20.,0.)));}
        w.start(&mut io).unwrap();
        assert_eq!(io.active,[true,true]);assert_eq!(io.submitted.len(),2);
        w.query(&mut io,1,&probes(1,1000,4,20.,0.)).unwrap();
        assert_eq!(io.received,[0]);
        w.query(&mut io,1,&probes(1,9000,4,20.,0.)).unwrap();
        assert_eq!(io.submitted[2][0],(1,9000));assert_eq!(io.received,[0,0]);
        let r=w.query(&mut io,2,&probes(2,8000,4,20.,0.)).unwrap();
        assert_eq!(r[0].waypoint.unwrap().x,8000);
        w.close(&mut io).unwrap();assert_eq!(io.active,[false;2]);
    }
    #[test]
    fn only_wholly_unreachable_groups_advance(){
        let mut io=IO::default();let mut w=Window::default();
        let mut groups:VecDeque<_>=(0..4).map(|i|probes(1,1000+i*100,1,20.,0.)).collect();
        let first=groups.pop_front().unwrap();
        w.waiting.push_back((1,first));w.remaining.insert(1,groups);
        io.failed.extend([1000,1100]);w.pump(&mut io).unwrap();
        for i in 0..3{
            w.query(&mut io,1,&probes(1,1000+i*100,1,20.,0.)).unwrap();
            w.pump(&mut io).unwrap();
        }
        assert_eq!(io.submitted,vec![vec![(1,1000)],vec![(1,1100)],vec![(1,1200)]]);
        w.query(&mut io,1,&probes(1,1300,1,20.,0.)).unwrap();
        assert_eq!(io.submitted[3],[(1,1300)]);w.close(&mut io).unwrap();
    }
}

#[cfg(test)]
#[test]
fn failed_cleanup_still_retires_the_second_read(){
    #[derive(Default)]
    struct Pair{active:[bool;2],finished:Vec<usize>}
    impl Native for Pair{
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,_:Query)->Result<Query>{unreachable!()}
        fn write(&mut self,_:Order,_:&str)->bool{unreachable!()}
        fn start_read(&mut self,k:usize,_:&Query)->Result<Option<Query>>{
            assert!(!self.active[k]);self.active[k]=true;Ok(None)
        }
        fn take_read(&mut self,k:usize,_:&Query)->Result<Query>{
            assert!(self.active[k]);self.active[k]=false;self.finished.push(k);
            anyhow::bail!("failed read {k}")
        }
    }
    let mut pair=Pair::default();
    for _ in 0..2{
        let mut window=Window::default();
        for unit in 1..=3{
            window.waiting.push_back((unit,vec![Probe{unit,max_cells:12.,..Default::default()};4]));
        }
        window.start(&mut pair).unwrap();
        assert_eq!(pair.active,[true,true]);
        assert_eq!(window.close(&mut pair).unwrap_err().to_string(),"failed read 0");
        assert_eq!(pair.active,[false,false]);
        assert!(window.waiting.is_empty()&&window.inflight.is_empty());
    }
    assert_eq!(pair.finished,[0,1,0,1]);
}
