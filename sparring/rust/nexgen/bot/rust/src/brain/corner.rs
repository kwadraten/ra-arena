//! A short way out for an individual unit wedged into a pocket.
//! Ordinary avoidance still gets the first try. Only real displacement
//! counts as progress. An accepted but unexecuted order does not.
use super::*;
use std::collections::BinaryHeap;
use withdraw::vector;

type Ring = (Pos,f64);
#[derive(Default,Clone)]
pub(super) struct Escapes(HashMap<Ptr,Trace>);
#[derive(Clone)]
struct Trace {
    uid:u32, why:String, seen:u32, since:u32, at:Pos,
    path:Vec<Pos>, origin:Pos, started:u32, tried:Option<u32>,
}
pub(super) struct Leg {
    pub goal:Pos, pub floors:Vec<Ring>,
}
impl Leg {
    pub fn action(&self, foes:&[(&Object,f64)], target:Ptr, why:&str)->Action {
        let mut a=Action::direct(Purpose::Withdrawal,Step::Move{
            goal:self.goal,exact:false,stop:0.,max:8.,alternatives:vec![]
        },target,&format!("{why}:corner exit"));
        a.safety=true;
        a.tower_safe=true;
        a.precise=Some((vector(self.goal),vec![]));
        a.threats=foes.iter().zip(&self.floors).map(|(&(t,_),&(_,r))|(t.pointer_self,r)).collect();
        a
    }
}

const STALL:u32=36;
impl Escapes {
    pub fn prune(&mut self,f:u32) {
        self.0.retain(|_,t|f.saturating_sub(t.seen)<=120);
    }
    pub fn next(&mut self,v:&View,u:&Object,why:&str,rings:&[Ring])->Option<Leg> {
        if rings.is_empty()||u.airborne||u.movement_domain==3||u.immobilized||u.transporter!=0||
            u.deployed||u.deploying||u.undeploying||!live(u){return None}
        let a=raw(u);
        let new=||Trace{uid:u.unique_id,why:why.into(),at:a,since:v.f,seen:v.f,
            path:vec![],origin:a,started:v.f,tried:None};
        let t=self.0.entry(u.pointer_self).or_insert_with(new);
        if t.uid!=u.unique_id||t.why!=why||v.f<t.seen||v.f-t.seen>90 { *t=new(); }
        t.seen=v.f;
        if gap(t.at,a)>=0.7 {t.at=a;t.since=v.f;}
        let stalled=v.f-t.since>=STALL;
        if t.path.is_empty() && (!stalled || t.tried.is_some_and(|f|v.f-f<24)) {return None}
        if !march::start(v,u){return None}
        // Observe a physical restriction as well as a lack of progress.
        // A stationary gun on an open plain may be waiting to fire.
        if t.path.is_empty() {
            let (x,y)=point(u);
            let room=[(-1,0),(1,0),(0,-1),(0,1),(-1,-1),(-1,1),(1,-1),(1,1)]
                .into_iter().all(|(i,j)|march::direct_to(v,u,vector(mid((x+2*i,y+2*j))),Some(&v.w.trees)));
            if room {t.tried=Some(v.f);return None}
        }
        let mut blocked=HashSet::new();
        for o in &v.snap.s.objects {
            if o.pointer_self!=u.pointer_self&&live(o)&&!o.airborne&&o.on_bridge==u.on_bridge&&
                o.object_type!=6&&gap(raw(o),a)<=19. {blocked.insert(point(o));}
        }
        blocked.extend(v.w.trees.iter().copied().filter(|&(x,y)|{
            let p=point(u);x.abs_diff(p.0)<=7 && y.abs_diff(p.1)<=7
        }));
        blocked.remove(&point(u));
        let cover=Exposure::new(v,u);
        // Keep the original clearance throughout the turn. Walking a little
        // towards the exit must not renew the allowance on each new frame.
        if t.path.is_empty() {t.origin=a;}
        let floors=rings.iter().map(|&(p,r)|{
            let initial=gap(t.origin,p);
            let floor=if initial<r {
                (initial-2.5).max(initial*0.6).max(1.5).min(initial)
            } else {r};
            (p,floor.min(gap(a,p)))
        }).collect::<Vec<_>>();
        let clear=|x:Pos,y:Pos|cover.segment(x,y)&&cover.rad_segment(x,y)&&
            floors.iter().all(|&(p,r)|road::nearest(x,y,p)+1e-6>=r);
        if !t.path.is_empty() {
            if let Some(i)=t.path.iter().rposition(|&p|road::cell(p)==point(u)) {
                t.path.drain(..=i);
            }
            if t.path.is_empty() || v.f-t.started>180 {
                *t=new();return None
            }
            if stalled {
                blocked.insert(road::cell(t.path[0]));
                t.path.clear();
            }
        }
        if t.path.is_empty() {
            t.tried=Some(v.f);
            let path=search(v,u,rings,&blocked,&clear)?;
            t.started=v.f;t.since=v.f;t.at=a;t.path=path;
        }
        // Never ask the engine to cut across a bend or an occupied cell.
        // Re-check against the current positions, tower fire and radiation.
        let tip=t.path.iter().take(6).take_while(|&&p|!blocked.contains(&road::cell(p)))
            .copied().filter(|&p|gap(a,p)>0.55&&gap(a,p)<=6.5&&clear(a,p)&&
                 march::direct_to(v,u,vector(p),Some(&blocked))).last();
        if let Some(goal)=tip {Some(Leg{goal,floors})}
        else {t.path.clear();t.tried=None;None}
    }
}

fn search(v:&View,u:&Object,rings:&[Ring],blocked:&HashSet<Pos>,clear:impl Fn(Pos,Pos)->bool)->Option<Vec<Pos>> {
    let a=raw(u);let w=v.w;let kind=march::domain(v,u);
    let start=*w.nav.idx.get(&point(u))? as usize;
    let margin=|q:Pos|rings.iter().map(|&(p,r)|gap(q,p)-r).fold(f64::INFINITY,f64::min);
    let base=margin(a);
    let mut best=HashMap::from([(start,0u64)]);
    let mut prev=HashMap::new();
    let mut open=BinaryHeap::from([Reverse((0u64,start))]);
    let mut visited=0;
    while let Some(Reverse((bits,mut i)))=open.pop(){
        if best[&i]!=bits {continue}
        visited+=1;
        if visited>640 {break}
        let here=if i==start{a}else{mid(w.nav.cells[i])};
        if i!=start && margin(here)>=0.65f64.max(base+1.) {
            let mut path=vec![];
            while i!=start {path.push(mid(w.nav.cells[i]));i=prev[&i];}
            path.reverse();return Some(path)
        }
        for &(j,len) in march::neighbors(w,i,kind,false) {
            let cell=w.nav.cells[j];
            if w.trees.contains(&cell)||blocked.contains(&cell)||v.snap.footprint().contains(&cell){continue}
            let next=mid(cell);
            let dist=f64::from_bits(bits)+len;
            if dist>22.||best.get(&j).is_some_and(|&n|n<=dist.to_bits())||!clear(here,next){continue}
            // Prefer a longer exit over needless exposure in front of a gun.
            let score=dist+1.75*(base-margin(next)).max(0.);
            if score>22.||best.get(&j).is_some_and(|&n|n<=score.to_bits()){continue}
            best.insert(j,score.to_bits());prev.insert(j,i);
            open.push(Reverse((score.to_bits(),j)));
        }
    }
    None
}
