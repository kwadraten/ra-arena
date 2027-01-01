use super::*;
use std::{cmp::Reverse,collections::{VecDeque,BinaryHeap},time::{Instant,Duration}};

#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash,PartialOrd,Ord)]
pub(super) struct Rect{
    pub ty:u32,
    pub at:Pos,
    pub s:Size,
}
impl Rect{
    pub fn new(ty:u32,s:Size,at:Pos)->Self{Self{ty,s,at}}
    pub fn right(self)->i32{self.at.0+self.s.w-1}
    pub fn bottom(self)->i32{self.at.1+self.s.h-1}
    pub fn cells(self)->impl Iterator<Item=Pos>{
        (self.at.1..=self.bottom()).flat_map(move|y|(self.at.0..=self.right()).map(move|x|(x,y)))
    }
    pub fn grow(self,r:i32)->impl Iterator<Item=Pos>{
        (self.at.1-r..=self.bottom()+r).flat_map(move|y|(self.at.0-r..=self.right()+r).map(move|x|(x,y)))
    }
    pub fn delta(self,b:Self)->Pos{((self.at.0-b.right()).max(b.at.0-self.right()).max(0),
        (self.at.1-b.bottom()).max(b.at.1-self.bottom()).max(0))}
    pub fn distance(self,b:Self)->i32{let(a,b)=self.delta(b);a.max(b)}
    pub fn overlaps(self,b:Self)->bool{self.distance(b)==0}
    pub fn adjacent(self,anchor:Self)->bool{(1..=self.s.adj+1).contains(&self.distance(anchor))}
    pub fn overlap(self,b:Self,margin:i32)->Pos{
        ((self.right()+margin).min(b.right())-(self.at.0-margin).max(b.at.0)+1,
          (self.bottom()+margin).min(b.bottom())-(self.at.1-margin).max(b.at.1)+1)
    }
    pub fn around(self,ty:u32,s:Size)->impl Iterator<Item=Self>{
        let r=s.adj+1;
        (self.at.1-s.h+1-r..=self.bottom()+r).flat_map(move|y|
            (self.at.0-s.w+1-r..=self.right()+r).map(move|x|Self::new(ty,s,(x,y)))).filter(move|p|!p.overlaps(self))
    }
    pub fn fits(self,terrain:&HashSet<Pos>,blocked:&HashSet<Pos>)->bool{
        self.cells().all(|p|terrain.contains(&p)&&!blocked.contains(&p))
    }
    fn preference(self,anchor:Self,order:usize)->(i32,bool,i32,i32,i32,usize){
        let (x,y)=self.overlap(anchor,0);
        (-self.distance(anchor),x<=0&&y<=0,x.max(y).max(0),self.at.1,self.at.0,order)
    }
}
pub(super) type EngineMap=HashMap<u32,HashSet<Pos>>;
pub(super) type Rejected=HashMap<(u32,Pos),u32>;
#[cfg_attr(test,derive(Clone))]
pub(super) struct Options<'a>{
    pub anchors:&'a[Rect],
    pub blocked:&'a HashSet<Pos>,
    pub grid:&'a HashSet<Pos>,
    pub allowed:Option<&'a EngineMap>,
    pub forbidden:&'a Rejected,
    pub frame:u32,
    pub specs:&'a [(u32,Size)],
    pub future:&'a [u32],
    pub current:u32,
    pub roots:&'a [Pos],
    pub goal:u32,
    pub destinations:&'a [Pos],
    pub prefer_short:bool,
    pub progress:bool,
    pub budget:[usize;4],
}
#[derive(Debug,PartialEq,Clone,Copy)]
pub(super) enum Status{Found,NeedsSmaller,NeedsBuilding,Unreachable,Exhausted}
#[derive(Debug)]
pub(super) struct ResultPath{
    pub status:Status,
    pub path:Vec<Rect>,
    pub checked:usize,
    pub expanded:usize,
    pub relaxed:usize,
}
struct Bounds{
    distances:HashMap<Rect,usize>,floor:usize,complete:bool,expanded:usize,
}
// All legal origins are on the public, bounded tile grid. During the
// reverse flood each origin is removed once. Drain packed rows in ascending
// x order to preserve the predecessor order and the original proof bounds.
struct Origins {
    left: i32,
    top: i32,
    height: usize,
    stride: usize,
    bits: Vec<u64>,
}
impl Origins {
    fn ground(grid: &HashSet<Pos>, blocked: &HashSet<Pos>) -> Option<Self> {
        let &(x, y) = grid.iter().next()?;
        let (mut left, mut right, mut top, mut bottom) = (x, x, y, y);
        for &(x, y) in grid {
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
        }
        // Skip the optional lower bound on unbounded, non-map coordinates.
        if right.abs_diff(left) >= 512 || bottom.abs_diff(top) >= 512 {
            return None;
        }
        let stride = (right - left) as usize / 64 + 1;
        let mut free = Self {
            left,
            top,
            height: (bottom - top) as usize + 1,
            stride,
            bits: vec![0; stride * ((bottom - top) as usize + 1)],
        };
        for &p in grid {
            if !blocked.contains(&p) {
                free.insert(p)
            }
        }
        Some(free)
    }
    fn empty(&self) -> Self {
        Self {
            left: self.left,
            top: self.top,
            height: self.height,
            stride: self.stride,
            bits: vec![0; self.bits.len()],
        }
    }
    fn insert(&mut self, (x, y): Pos) {
        let x = (x - self.left) as usize;
        self.bits[(y - self.top) as usize * self.stride + x / 64] |= 1u64 << (x % 64);
    }
    fn contains(&self, (x, y): Pos) -> bool {
        let x = (x - self.left) as usize;
        let y = (y - self.top) as usize;
        x < self.stride * 64
            && y < self.height
            && self.bits[y * self.stride + x / 64] & (1u64 << (x % 64)) != 0
    }
    fn take(&mut self, y: i32, left: i32, right: i32, mut emit: impl FnMut(i32)) {
        let row = (y - self.top) as usize;
        let a = (left - self.left).max(0);
        let b = (right - self.left).min(self.stride as i32 * 64 - 1);
        if a > b || row >= self.height {
            return;
        }
        let (a, b) = (a as usize, b as usize);
        for word in a / 64..=b / 64 {
            let bits = &mut self.bits[row * self.stride + word];
            if *bits == 0 {
                continue;
            }
            let mut active = *bits;
            if word == a / 64 {
                active &= u64::MAX << (a % 64)
            }
            if word == b / 64 {
                active &= u64::MAX >> (63 - b % 64)
            }
            *bits ^= active;
            while active != 0 {
                emit(self.left + (word * 64) as i32 + active.trailing_zeros() as i32);
                active &= active - 1;
            }
        }
    }
}

struct Search<'a>{
    opt:Options<'a>,
    order:HashMap<u32,usize>,
    sizes:HashMap<u32,Size>,
    spent:usize,
    expanded:usize,
    until:Instant,
    limits:Pos,
    allowed:HashMap<Rect,bool>,
    targets:Vec<Rect>,
    relaxed:Option<Bounds>,
    cut:bool,
}
type Step=(i32,(i32,bool,i32,i32,i32,usize));
type State=(usize,bool,usize,Vec<Step>,u64,Vec<Rect>,Vec<usize>);
type Pending=BinaryHeap<Reverse<State>>;
type Check<T>=std::result::Result<T,()>;
impl<'a> Search<'a>{
    fn legal(&mut self,p:Rect)->Check<bool>{
        self.spent+=1;
        if self.spent>self.opt.budget[2]||self.spent%128==0&&now()>=self.until{return Err(())}
        if self.opt.forbidden.get(&(p.ty,p.at)).is_some_and(|&expiry|expiry>self.opt.frame){return Ok(false)}
        Ok(*self.allowed.entry(p).or_insert_with(||p.fits(self.opt.grid,self.opt.blocked)
            &&self.opt.allowed.and_then(|m|m.get(&p.ty)).is_none_or(|valid|valid.contains(&p.at))))
    }
    // The reverse search deliberately admits overlaps between hypothetical
    // nodes. It only supplies a lower bound, never a placement witness.
    fn relax(&self,roots:&HashSet<Rect>)->Check<Option<Bounds>>{
        let mut kinds=self.opt.future.to_vec();
        kinds.push(self.opt.current);
        kinds.sort_by_key(|key|self.order[key]);kinds.dedup();
        if self.opt.grid.len()*kinds.len()>250000{return Ok(None)}
        let Some(free)=Origins::ground(self.opt.grid,self.opt.blocked) else{return Ok(None)};
        let mut remaining=roots.clone();
        let mut distances=HashMap::new();
        let mut queue=VecDeque::new();
        for &g in &self.targets{distances.insert(g,0);queue.push_back((g,0usize));remaining.remove(&g);}
        let mut index=Vec::new();
        for ty in kinds{
            let s=self.sizes[&ty];
            let mut rows=free.empty();
            for &at in self.opt.grid{
                if now()>=self.until{return Err(())}
                let p=Rect::new(ty,s,at);
                if !distances.contains_key(&p)&&!self.opt.forbidden.get(&(ty,at)).is_some_and(|&expiry|expiry>self.opt.frame)
                    &&self.opt.allowed.and_then(|m|m.get(&ty)).is_none_or(|a|a.contains(&at))&&p.cells().all(|c|free.contains(c)){
                    rows.insert(at);
                }
            }
            index.push((ty,s,rows));
        }
        let mut expanded=0;
        let mut floor=0;
        while !queue.is_empty() && expanded<self.opt.budget[3]&&!remaining.is_empty(){
            if now()>=self.until{return Err(())}
            let (end,depth)=queue.pop_front().unwrap();
            expanded+=1;
            floor=depth+1;
            let r=end.s.adj+1;
            for (ty,s,rows) in &mut index{
                let left=end.at.0-s.w+1-r;
                let right=end.right()+r;
                for y in end.at.1-s.h+1-r..=end.bottom()+r{
                    rows.take(y,left,right,|x|{
                        let p=Rect::new(*ty,*s,(x,y));
                        distances.insert(p,floor);remaining.remove(&p);queue.push_back((p,floor));
                    });
                }
            }
        }
        Ok(Some(Bounds{distances,floor,expanded,complete:queue.is_empty()}))
    }
    fn free(&self,p:Rect,ids:&[usize])->Vec<usize>{
        ids.iter().copied().filter(|&i|!p.overlaps(self.targets[i])).collect()
    }
    fn estimate(&self,p:Rect,ids:&[usize])->Option<(usize,i32)>{
        if p.ty==self.opt.goal && self.targets.contains(&p){return Some((0,i32::MAX))}
        let mut distance=i32::MAX;let mut h=i32::MAX;
        let reach=self.sizes[&self.opt.goal].adj+1;
        for &idx in ids{
            let (x,y)=p.delta(self.targets[idx]);
            distance=distance.min(x.max(y));
            let steps=|v:i32,d:i32|((v-reach).max(0)+d-1)/d;
            h=h.min(1+steps(x,self.limits.0).max(steps(y,self.limits.1)));
        }
        if ids.is_empty(){return None}
        let mut h=h as usize;
        if let Some(r)=&self.relaxed{
            if let Some(&v)=r.distances.get(&p){h=h.max(v)}
            else if r.complete{return None}else{h=h.max(r.floor)}
        }
        Some((h,distance))
    }
    fn roots(&mut self,start:u32)->Check<HashSet<Rect>>{
        let mut roots=HashSet::new();
        if start==self.opt.current{
            let mut sorted=self.opt.roots.to_vec();
            sorted.sort_unstable();sorted.dedup();
            for at in sorted{
                let p=Rect::new(start,self.sizes[&start],at);
                if self.opt.anchors.iter().any(|&a|p.adjacent(a))&&self.legal(p)?{roots.insert(p);}
            }
        }
        for &ty in self.opt.future{
            if ty==self.opt.current || !self.opt.prefer_short && start!=ty{continue}
            for &a in self.opt.anchors{
                for p in a.around(ty,self.sizes[&ty]){
                    if !roots.contains(&p)&&self.legal(p)?{roots.insert(p);}
                }
            }
        }
        Ok(roots)
    }
    fn run(&mut self,validate:&mut impl FnMut(&[Rect])->bool)->Check<Option<Vec<Rect>>>{
        if self.opt.anchors.is_empty(){return Ok(None)}
        let mut dest=self.opt.destinations.to_vec();
        dest.sort_unstable();dest.dedup();
        for at in dest{
            let p=Rect::new(self.opt.goal,self.sizes[&self.opt.goal],at);
            if self.legal(p)?{self.targets.push(p)}
        }
        if self.targets.is_empty(){return Ok(None)}
        let route=self.search(self.opt.current,validate)?;
        if route.is_some()||self.opt.prefer_short{return Ok(route)}
        let mut alternatives=self.opt.future.to_vec();
        let s=self.sizes[&self.opt.current];
        alternatives.sort_by_key(|t|{let z=self.sizes[t];(z.w>s.w||z.h>s.h||z.w*z.h>=s.w*s.h,z.w*z.h,self.order[t])});
        for ty in alternatives{
            if ty==self.opt.current{continue}
            if let Some(p)=self.search(ty,validate)?{return Ok(Some(p))}
        }
        Ok(None)
    }
    fn search(&mut self,start:u32,validate:&mut impl FnMut(&[Rect])->bool)->Check<Option<Vec<Rect>>>{
        let roots=self.roots(start)?;
        let all:Vec<_>=(0..self.targets.len()).collect();
        let mut queue=Pending::new();
        let mut seen=HashSet::new();
        let mut serial=0;
        for &p in &roots{
            let other=p.ty!=self.opt.current;
            let goals=self.free(p,&all);
            let Some((h,dist))=self.estimate(p,&goals) else{continue};
            if h+1>self.opt.budget[1]{self.cut=true;continue}
            let support=*self.opt.anchors.iter().min_by_key(|&&b|(p.distance(b),self.order[&b.ty],b.at)).unwrap();
            let pref=(dist,p.preference(support,self.order[&p.ty]));
            queue.push(Reverse((other as usize+h,other,h,vec![pref],serial,vec![p],goals)));
            seen.insert((p,vec![p],other));
            serial+=1;
        }
        let mut attempted=false;
        while !queue.is_empty(){
            if now()>=self.until{return Err(())}
            if self.expanded>=32&&!attempted{
                attempted=true;self.relaxed=self.relax(&roots)?;
                if let Some(r)=&self.relaxed{
                    if r.complete&&!roots.iter().any(|p|r.distances.contains_key(p)){return Ok(None)}
                    let mut updated=Pending::new();
                    for Reverse((_,other,_,order,seq,path,ids)) in queue{
                        if let Some((h,_))=self.estimate(*path.last().unwrap(),&ids){
                            if path.len()+h>self.opt.budget[1]{self.cut=true;continue}
                            updated.push(Reverse((path.len()-usize::from(!other)+h,other,h,order,seq,path,ids)));
                        }
                    }
                    queue=updated;
                    if queue.is_empty(){break}
                }
            }
            // A complete reverse field can prove disconnection without
            // expanding another node. Charge the cap only before a pop.
            if self.expanded>=self.opt.budget[0]{return Err(())}
            let Reverse((_,other,_,order,_,mut path,ids))=queue.pop().unwrap();
            self.expanded+=1;
            let last=*path.last().unwrap();
            if last.ty==self.opt.goal&&self.targets.contains(&last){if validate(&path){return Ok(Some(path))}continue}
            if path.len()>=self.opt.budget[1]{self.cut=true;continue}
            let mut endings:Vec<_>=ids.iter().map(|&i|self.targets[i]).filter(|&g|g.adjacent(last)&&
                (!self.opt.progress||!self.opt.anchors.iter().any(|&a|g.adjacent(a)))).collect();
            endings.sort_by_key(|&g|g.preference(last,self.order[&g.ty]));
            for g in endings{
                path.push(g);
                if validate(&path){return Ok(Some(path))}
                path.pop();
            }
            for &ty in self.opt.future{
                for p in last.around(ty,self.sizes[&ty]){
                    if self.opt.progress&&self.opt.anchors.iter().any(|&a|p.adjacent(a))||!self.legal(p)?||path.iter().any(|&b|p.overlaps(b)){continue}
                    let mut set=path.clone();set.push(p);set.sort_unstable();
                    if !seen.insert((p,set,other)){continue}
                    let goals=self.free(p,&ids);
                    let Some((h,d))=self.estimate(p,&goals) else{continue};
                    if path.len()+1+h>self.opt.budget[1]{self.cut=true;continue}
                    let mut next=path.clone();next.push(p);
                    let mut rank=order.clone();rank.push((d,p.preference(last,self.order[&ty])));
                    queue.push(Reverse((next.len()-usize::from(!other)+h,other,h,rank,serial,next,goals)));
                    serial+=1;
                }
            }
        }
        if self.cut{Err(())}else{Ok(None)}
    }
}
pub(super) fn plan(opt:Options<'_>,mut validate:impl FnMut(&[Rect])->bool)->ResultPath{
    let order=opt.specs.iter().enumerate().map(|(i,x)|(x.0,i)).collect();
    let sizes:HashMap<_,_>=opt.specs.iter().copied().collect();
    let mut limits=(1,1);
    for t in opt.future{let s=sizes[t];limits=(limits.0.max(s.w+s.adj),limits.1.max(s.h+s.adj));}
    let mut search=Search{opt,order,sizes,spent:0,expanded:0,until:now()+Duration::from_millis(350),limits,allowed:Default::default(),
        targets:vec![],relaxed:None,cut:false};
    let (status,path)=match search.run(&mut validate){
        Ok(Some(p))=>{
            let s=p[0].s;let curr=search.sizes[&search.opt.current];
            let status=if p[0].ty==search.opt.current{Status::Found}
                else if s.w<=curr.w&&s.h<=curr.h&&s.w*s.h<curr.w*curr.h{Status::NeedsSmaller}
                else{Status::NeedsBuilding};
            (status,p)
        }
        Ok(None)=>(Status::Unreachable,vec![]),Err(())=>(Status::Exhausted,vec![]),
    };
    ResultPath{status,path,expanded:search.expanded,checked:search.spent,relaxed:search.relaxed.map_or(0,|r|r.expanded)}
}

#[cfg(test)]
#[path="chain_tests.rs"]
mod tests;

#[cfg(not(test))]
#[inline]
fn now()->Instant{Instant::now()}
#[cfg(test)]
thread_local!{
    static TEST_TIME:std::cell::Cell<Option<(Instant,u64)>>=const{std::cell::Cell::new(None)};
}
#[cfg(test)]
fn now()->Instant{
    TEST_TIME.with(|clock|match clock.get(){
        Some((t,delay))=>{clock.set(Some((t+Duration::from_millis(delay),0)));t}
        None=>Instant::now()
    })
}
