use super::*;
use super::ground::*;
use super::strategy::{gems,parameter,opening_move};
use std::collections::HashSet;

#[derive(Default, Debug)]
pub(super) struct Opening {
    pub identity:(u32,u32),
    pub start:Pos,
    pub target:Option<Pos>,
    pub bad:HashMap<Pos,u32>,
    pub retry:u32,
    pub attempts:u32,
    last_move:Option<u32>,
    last_deploy:Option<u32>,
    pending:bool,
    best:f64,
    progress_pos:Option<Pos>,
    progress:u32,
    search:Option<Search>,
    last_here:Option<Pos>,
}
struct Candidate {goal:Pos,distance:f64}
#[derive(Debug)]
struct Search {
    ranked:Vec<(Pos,f64)>,
    cursor:usize,
    rich:bool,
    here:Pos,
}
#[derive(Clone,Copy,Debug)]
struct Rule {
    near:f64,far:f64,cost:f64,stand:f64,total:bool
}
impl Rule {
    fn read(text:&str)->Self{
        let val=|k,b|parameter(text,k).and_then(|x|x.parse::<f64>().ok()).unwrap_or(b);
        Self{near:val("RichMinDistance",21.),far:val("RichMaxDistance",38.),
             cost:val("RichMinValue",5000.),stand:val("RichStandOff",12.),
             total:parameter(text,"RichValueScope")==Some("RangeTotal")}
    }
}
#[derive(Debug)]
pub(crate) struct Survey {
    pub house:u32,pub actor:u32,pub uid:u32,pub yard:u32,
    pub offset:i32,pub batch:Vec<(Pos,f64)>,
}
impl Survey{
    pub fn placement(&self)->PlaceQuery {
        PlaceQuery{type_class:self.yard,house_class:self.house,terrain_only:true,
             coordinates:self.batch.iter().map(|&((x,y),_)|xy(((x-self.offset)*256,(y-self.offset)*256))).collect()}
    }
    pub fn goals(&self,q:&PlaceQuery)->Vec<(Pos,f64)>{
        let legal:HashSet<_>=q.coordinates.iter().map(|c|(c.x/256+self.offset,c.y/256+self.offset)).collect();
        self.batch.iter().copied().filter(|(p,_)|legal.contains(p)).collect()
    }
    pub fn probes(&self,legal:&[(Pos,f64)])->ManeuverQuery {
        ManeuverQuery{probes:legal.iter().map(|&(goal,d)|ManeuverProbe{unit:self.actor,unique_id:self.uid,
             owner:self.house,goal:Some(xy(mid(goal))),max_cells:d+8.,..Default::default()}).collect(),..Default::default()}
    }
    pub fn reachable(&self,legal:&[(Pos,f64)],answer:&ManeuverQuery)->Vec<Pos>{
        legal.iter().zip(&answer.probes).filter_map(|(&(pos,_),a)|
            (a.unit==self.actor&&a.unique_id==self.uid&&a.valid&&a.reachable).then_some(pos)).collect()
    }
}
fn fits(w:&World,meta:&Foundation,p:Pos,skip_ore:bool)->bool{
    meta.cells(meta.anchor(p)).all(|c|w.ground.terrain.contains(&c) && (skip_ore || !w.deposits.contains_key(&c)))
}
fn select_fields(w:&World,origin:&[f64],r:Rule)->Vec<Vec<Pos>> {
    if w.deposits.iter().any(|(&p,&value)|value>300 && w.nav.at(origin,p)<r.near){return vec![]}
    gems(&w.deposits,r.total).into_iter().filter_map(|(group,value)|{
        let closest=group.iter().map(|&p|w.nav.at(origin,p)).fold(f64::INFINITY,f64::min);
        ((r.near..=r.far).contains(&closest) && value as f64>=r.cost).then_some(group)
    }).collect()
}
#[derive(PartialEq,Eq,Debug)]
enum Step { Wait,Move,Deploy,Reject }
impl Opening{
    fn set(&mut self,target:Pos){
        self.target=Some(target);
        self.attempts=0;
        self.progress_pos=None;
        self.best=f64::INFINITY;
        self.search=None;
    }
    fn reject(&mut self,f:u32){
        if let Some(p)=self.target.take(){self.bad.insert(p,f+600);}
        self.retry=f+30;
        self.search=None;
    }
    fn track(&mut self,f:u32,pos:Pos,mission:i32)->Step{
        let Some(target)=self.target else{return Step::Wait};
        let d=gap(pos,mid(target));
        if d<self.best-0.25 || self.progress_pos.is_none_or(|p|gap(pos,p)>0.5){
            self.best=d;
            self.progress=f;
            self.progress_pos=Some(pos);
        }
        if (pos.0/256,pos.1/256)!=target{
            let wait=f.saturating_sub(self.progress);
            if wait>=180{return Step::Reject}
            if self.last_move.is_none_or(|t|f>=t+30) && (mission!=2||wait>=60){return Step::Move}
            return Step::Wait
        }
        if self.pending || self.last_deploy.is_some_and(|t|f<t+60){return Step::Wait}
        if self.attempts>=3{return Step::Reject}
        Step::Deploy
    }
    pub fn sent(&mut self,q:Order,f:u32){
        if (q.actor,q.heap)!=self.identity{return}
        if q.op==7 && q.kind==2{self.last_move=Some(f);}
        if q.op==3 && !self.pending {self.pending=true;}
    }
    pub fn ack(&mut self,q:Order,f:u32){
        if q.op==3 && (q.actor,q.heap)==self.identity && self.pending{
            self.pending=false;
            self.attempts+=1;
            self.last_deploy=Some(f);
        }
    }
    fn choose(&mut self,v:&View,here:Pos,meta:&Foundation,rich:bool,modes:&[Vec<String>]){
        let w=v.w;
        let nav=&w.nav;
        let rule=modes.iter().map(|row|cell(row,3))
            .find(|r|r.lines().next().is_some_and(|x|x.trim()=="InitialSettlement")).unwrap_or("");
        let r=Rule::read(rule);
        self.bad.retain(|_,until|*until>v.f);
        let groups=if rich && parameter(rule,"SearchRich").is_none_or(yes) {
            let origin=w.ground.distances(nav,&[self.start],&v.snap.blocked,r.far);
            select_fields(w,&origin,r)
        }else{vec![]};
        if groups.is_empty() && !self.bad.contains_key(&here) && fits(w,meta,here,true){self.set(here);return}
        let route=w.ground.distances(nav,&[here],&v.snap.blocked,f64::INFINITY);
        let mut sorted=vec![];
        for field in &groups{
            let near=w.ground.distances(nav,field,&v.snap.blocked,r.stand+2.);
            for (i,&p) in nav.cells.iter().enumerate(){
                let delta=(near[i]-r.stand).abs();
                if delta<=1. && route[i].is_finite(){sorted.push((delta,route[i],p))}
            }
        }
        if groups.is_empty(){
            for (i,&p) in nav.cells.iter().enumerate(){
                if route[i].is_finite(){sorted.push((0.,route[i],p));}
            }
        }
        sorted.sort_unstable_by(|a,b|a.partial_cmp(b).unwrap());
        let mut seen=HashSet::new();
        let ranked=sorted.into_iter().filter_map(|(_,distance,p)|
            (!self.bad.contains_key(&p) && seen.insert(p) && fits(w,meta,p,false)).then_some((p,distance))).collect();
        self.search=Some(Search{ranked,cursor:0,rich:!groups.is_empty(),here});
    }
    fn search(&mut self,v:&View,here:Pos,meta:&Foundation,yard:u32,modes:&[Vec<String>])->Option<Survey>{
        if self.search.is_none(){self.choose(v,here,meta,true,modes)}
        while let Some(s)=&mut self.search{
            if s.cursor<s.ranked.len(){
                let end=(s.cursor+64).min(s.ranked.len());
                let batch=s.ranked[s.cursor..end].to_vec();
                s.cursor=end;
                return Some(Survey{house:v.h.self_,actor:self.identity.0,uid:self.identity.1,yard,offset:meta.offset(),batch});
            }
            if s.rich{self.choose(v,here,meta,false,modes)}else{self.search=None;self.retry=v.f+90;break}
        }
        None
    }
}
impl Brain {
    pub fn survey_answer(&mut self,query:&Survey,result:Result<Option<Pos>>,f:u32){
        if self.opening.identity!=(query.actor,query.uid) || self.settled{return}
        match result {
            Ok(Some(p))=>self.opening.set(p),
            Err(_)=>{self.opening.search=None;self.opening.retry=f+60;}
            Ok(None)=>{}
        }
    }
    pub(super) fn expire_external(&mut self,s:&Snap){
        let owner=self.ptr;
        self.external.retain(|&(ptr,uid),until| {
            s.s.current_frame<=*until && s.index.get(&ptr).is_some_and(|o|
                o.unique_id==uid && o.pointer_house==owner && live(o))
        });
    }
    pub(crate) fn is_opening_trip(&self,q:Order)->bool{
        q.op==7 && q.kind==2 && !self.settled && self.opening.identity==(q.actor,q.heap)
            && self.opening.target.is_some_and(|p|mid(p)==(q.x,q.y))
    }
    pub(crate) fn opening_clock(&mut self,issued:u32,session:u64,fresh:&GameState){
        let seen=fresh.current_frame;
        if fresh.economy_session_id!=session || seen<=issued || self.opening.last_move!=Some(issued){return}
        self.opening.last_move=Some(seen);
        self.opening.progress=self.opening.progress.saturating_add(seen-issued);
    }
    pub fn cancel_stale_trip(&self,q:Order,s:&GameState)->bool{
        if q.op!=7 || q.kind!=2 || self.opening.identity!=(q.actor,q.heap){return false}
        self.settled || self.opening.target.is_none_or(|p|mid(p)!=(q.x,q.y) ||
            s.objects.iter().any(|o|o.pointer_self==q.actor && (point(o)==p || o.deploying)))
    }
    pub(super) fn yield_foundation(&mut self,v:&View,p:&mut Plan,car:&Object,zone:&HashSet<Pos>,target:Pos,expanding:bool)->bool{
        let mut blockers=false;
        let occupied:HashSet<_>=v.own.iter().filter(|o|o.object_type!=6).map(|o|point(o)).collect();
        let span=if expanding {9}else{6};
        let mut spots=Vec::new();
        for x in target.0-span..=target.0+span {for y in target.1-span..=target.1+span{
            let pt=(x,y);
            if v.w.ground.passable.contains(&pt) && !zone.contains(&pt) && !occupied.contains(&pt)
                && (!expanding || !v.snap.occupied.contains(&pt)) {spots.push(pt);}
        }}
        // Initial deployment picks the first nearest cell in tuple-set order.
        // Build that order only when a friendly land unit actually has to yield.
        let mut ordered=expanding;
        for &o in &v.own{
            if o.pointer_self==car.pointer_self || o.object_type==6{continue}
            let inside=zone.contains(&point(o));
            if expanding {
                if v.w.mcv(v.w.name(o)) || o.object_type==2 || !inside && gap(raw(o),raw(car))>=2. {continue}
            }else if !inside || o.movement_domain!=1{continue}
            blockers|=inside;
            if !expanding && spots.is_empty(){break}
            if !ordered{spots=super::point_order::ordered(spots);ordered=true;}
            let paths=expanding.then(||v.w.ground.distances(&v.w.nav,&[point(o)],&[],f64::INFINITY));
            let Some((i,&pt))=spots.iter().enumerate().filter(|(_,q)|paths.as_ref().is_none_or(|b|v.w.nav.at(b,**q).is_finite()))
                .min_by_key(|(_,q)| (if expanding {dist(point(o),**q) as u64}else{gap(raw(o),mid(**q)).to_bits()},if expanding{**q}else{(0,0)})) else {continue};
            if expanding{spots.swap_remove(i);}else{spots.remove(i);}
            let until=self.dispatch.external_order(o.pointer_self,v.f);
            self.external.insert((o.pointer_self,o.unique_id),until);
            self.last.remove(&o.pointer_self);
            p.cancel_moves.push(o.pointer_self);
            p.orders.push(opening_move(self.id,o,pt));
        }
        blockers
    }
    pub(super) fn settle(&mut self,v:&View,p:&mut Plan)->bool{
        if self.settled{return false}
        if v.own.iter().any(|o|v.w.yard(v.w.name(o))){
            self.settled=true;
            self.opening.target=None;
            self.opening.search=None;
            return false;
        }
        let mut cars=v.own.iter().copied().filter(|o|v.w.mcv(v.w.name(o)) && !o.deployed);
        let Some(o)=cars.clone().find(|o|(o.pointer_self,o.unique_id)==self.opening.identity).or_else(||cars.next()) else{return false};
        self.initial_cash.get_or_insert(v.h.money);
        if (o.pointer_self,o.unique_id)!=self.opening.identity{
            self.opening=Opening{identity:(o.pointer_self,o.unique_id),start:point(o),bad:std::mem::take(&mut self.opening.bad),..Default::default()};
        }
        if v.f<self.opening.retry || !v.w.ore_ready || v.w.ground.terrain.is_empty(){return true}
        let Some(&ptr)=v.w.ids.get(v.w.ident.choice(&v.h.faction,9)) else{return true};
        let Some(meta)=v.w.shapes.get(&ptr) else{return true};
        if self.opening.target.is_none(){
            let modes=self.active_books.modes(v.books,&v.h.faction);
            p.survey=self.opening.search(v,point(o),meta,ptr,modes);
        }
        let Some(target)=self.opening.target else{return true};
        if point(o)==target{
            self.yield_foundation(v,p,o,&meta.zone(target,1),target,false);
        }
        match self.opening.track(v.f,raw(o),o.current_mission){
            Step::Wait=>{},
            Step::Move=>p.orders.push(opening_move(self.id,o,target)),
            Step::Reject=>self.opening.reject(v.f),
            Step::Deploy=>p.orders.push(Order{op:3,seat:self.id,actor:o.pointer_self,heap:o.unique_id,..Default::default()}),
        }
        true
    }
}

#[cfg(test)]
#[path="opening_tests.rs"]
mod tests;

impl Snap<'_>{
    pub(crate) fn berserk_actor(&self,q:Order)->bool{
        matches!(q.op,3|7) && self.index.get(&q.actor).is_some_and(|u|
            u.berserk && (q.heap==0||q.heap==u.unique_id))
    }
}

impl Brain {
    // Validate again on every dispatch, including retries after a full ring.
    pub(crate) fn keep_deferred(&self, snap:&Snap, q:Order, at:u32)->bool {
        if q.seat != self.id || snap.s.current_frame.saturating_sub(at)>48 {return false}
        snap.s.houses.iter().any(|h| h.self_==self.ptr && h.array_index==q.seat && controlled(h))
            && snap.index.get(&q.actor).is_some_and(|o|
                o.unique_id==q.heap && o.pointer_house==self.ptr && live(o) && !fire::order_locked(snap,o))
            && !self.cancel_stale_trip(q,snap.s)
            && (q.target==0 || snap.index.get(&q.target).is_some_and(|o|o.unique_id==q.flag && live(o)))
    }
}
