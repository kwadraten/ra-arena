use super::*;
use super::ground::{mid,gap,raw};
use super::sites::{self,SearchInput,Search};
use super::road::Hazards;
use super::travel::{Travel,Action};
use serde_json::json;

pub(crate) trait Engine{
    // A protocol seat has no native AI exemption from the house build radius.
    fn requires_placeable(&self)->bool{false}
    fn place(&mut self,q:PlaceQuery)->Result<PlaceQuery>;
    fn terrain_batch(&mut self,requests:Vec<PlaceQuery>)->Result<Vec<PlaceQuery>>{
        requests.into_iter().map(|q|self.place(q)).collect()
    }
    fn probe(&mut self,q:ManeuverQuery)->Result<(ManeuverQuery,Option<GameState>)>;
    fn trace(&mut self,_row:serde_json::Value){}
    fn recording(&self)->bool{false}
    fn scan(&self)->Option<&scan::Worker>{None}
    fn pending(&mut self,_owner:u32,_job:(u32,u32,u32))->Result<Option<(bool,u32)>>{Ok(None)}
}
type Identity=(u32,u32);
fn identity(o:&Object)->Identity{(o.pointer_self,o.unique_id)}
fn car(v:&View,o:&Object)->bool{v.w.mcv(v.w.name(o))&&!o.deployed}
fn deploy(v:&View,o:&Object)->Order{
    Order{op:3,seat:v.h.array_index,actor:o.pointer_self,heap:o.unique_id,..Default::default()}
}
#[derive(Default)]
pub(super) struct Expansion{
    pub planned:Option<Pos>,
    pub enabled:bool,
    pub cooldown:u32,
    prepare_at:u32,
    bad:HashMap<Pos,u32>,
    pack:Option<Pack>,
    primary:Option<Identity>,
    jobs:Vec<Lane>,
}
struct Pack{
    base:Identity,
    origin:Pos,
    before:HashSet<u32>,
    start:u32,
    next:u32,
    accepted:bool,
    goal:Pos,
    yard:u32,
}
struct Deploy{
    old:HashSet<u32>,
    pos:Pos,
    start:u32,
    next:u32,
    attempts:u8,
    accepted:bool,
    observed:bool,
}
struct Lane{
    id:Identity,
    yard:u32,
    goal:Option<Pos>,
    deploying:Option<Deploy>,
    bad:HashMap<Pos,u32>,
    started:u32,
    retry:u32,
    clear_at:u32,
    best:f64,
    near:Option<u32>,
    travel:Travel,
}
fn pending_production<'a>(s:&GameState,h:i32,world:&'a World)->Vec<&'a Type>{
    let mut pending=Vec::new();
    for event in s.out_list.iter().chain(&s.do_list).chain(&s.megamission_list){
        if event.house_index!=h||event.is_executed||event.event_type!=14{continue}
        if let Some(event::Data::Production(prod))=&event.data{
            if let Some(t)=world.types.values().find(|t|t.r#type==prod.rtti_id&&t.array_index==prod.heap_id&&t.naval==(prod.is_naval!=0)){
                if !pending.contains(&t){pending.push(t)}
            }
        }
    }
    pending
}
impl View<'_>{
    pub(super) fn pending(&self)->Vec<&Type>{pending_production(self.snap.s,self.h.array_index,self.w)}
    fn building_busy(&self,p:&Plan)->bool{
        self.factories.iter().any(|(_,_,t)|t.r#type==7)|| self.pending().iter().any(|t|t.r#type==7) ||
            p.orders.iter().any(|o|o.op==1&&o.kind==7)
    }
    fn yards(&self)->impl Iterator<Item=&Object>{
        self.own.iter().copied().filter(|o|self.w.yard(self.w.name(o)))
    }
}
impl Pack{
    fn accept_car<'a>(&self,candidates:impl Iterator<Item=&'a Object>)->Option<&'a Object>{
        if !self.accepted{return None}
        candidates.filter(|o|!self.before.contains(&o.pointer_self)&&gap(raw(o),self.origin)<=8.)
            .min_by_key(|o|gap(raw(o),self.origin).to_bits())
    }
}
impl Deploy{
    fn landed<'a>(&self,missing:bool,mut yards:impl Iterator<Item=&'a Object>)->bool{
        missing&&yards.any(|b|!self.old.contains(&b.pointer_self)&&gap(raw(b),self.pos)<=4.)
    }
}
impl Expansion{
    pub fn relocating(&self)->bool{self.pack.is_some()||self.primary.is_some()}
    // A mobile base has no building queue. Packing reserves only the
    // source yard, even during a frame where that object has disappeared.
    pub fn has_production_yard(&self,v:&View)->bool{
        v.yards().any(|b|self.pack.as_ref().is_none_or(|p|p.base.0!=b.pointer_self))
    }
    pub fn packing_last(&self,v:&View)->bool{self.pack.is_some()&&!self.has_production_yard(v)}
    fn finish(&mut self,f:u32){
        self.pack=None;
        self.primary=None;
        self.cooldown=f+450;
        self.prepare_at=0;
        self.planned=None;
    }
    fn occupied(&self)->Vec<Pos>{
        self.jobs.iter().filter_map(|l|l.goal).chain(self.pack.iter().map(|p|p.goal)).collect()
    }
    fn search(&mut self,v:&View,io:&mut impl Engine)->Result<()>{
        self.planned=None;
        self.prepare_at=v.f+180;
        self.bad.retain(|_,until|*until>v.f);
        if !v.w.ore_ready||v.w.ground.terrain.is_empty(){return Ok(())}
        if let Some(yard)=sites::yard_type(v){
            self.planned=sites::pick(v,SearchInput{mobile:None,others:&self.occupied(),excluded:&self.bad,kind:Search::Mineral,yard},io)?;
            if io.recording(){
                io.trace(json!({"event":"prepare","seat":v.h.array_index,"f":v.f,"yard":yard,"target":self.planned,"home":sites::base(v),
                  "fields":v.w.fields.iter().map(|field|(field.centroid,field.total,field.rich,field.owner_for(v.h,v.snap.s),field.served.iter().copied().collect::<Vec<_>>(),field.refinery.get(&v.h.self_))).collect::<Vec<_>>() }));
            }
        }
        Ok(())
    }
    pub fn ack(&mut self,q:Order,status:u8){
        if q.op==3 {
            if let Some(b)=&mut self.pack{
                if b.base==(q.actor,q.heap)&&status==1{b.accepted=true}
            }
        }
        if let Some(job)=self.jobs.iter_mut().find(|l|l.id==(q.actor,q.heap)){
            if q.op==3{
                if let Some(d)=&mut job.deploying{d.accepted=status==1}
            }else if q.op==7&&status!=1{job.travel.rejected_order(q)}
        }
    }
    fn start_pack(&mut self,v:&View,io:&mut impl Engine)->Result<()>{
        if !self.enabled||self.cooldown>v.f||self.relocating()||!self.jobs.is_empty(){return Ok(())}
        let Some(base)=v.yards().min_by_key(|b|gap(raw(b),sites::base(v)).to_bits()) else{return Ok(())};
        // A stale preflight can never authorize packing.
        self.search(v,io)?;
        let Some(goal)=self.planned else{return Ok(())};
        self.pack=Some(Pack{base:identity(base),origin:raw(base),before:v.own.iter().filter(|o|car(v,o)).map(|o|o.pointer_self).collect(),
            start:v.f,next:0,accepted:false,goal,yard:base.pointer_technotypeclass});
        Ok(())
    }
    fn packing(&mut self,v:&View,p:&mut Plan){
        let Some(b)=&mut self.pack else{return};
        let base=v.yards().find(|o|identity(o)==b.base);
        if base.is_none(){
            if !b.accepted{self.finish(v.f);return}
            if let Some(o)=b.accept_car(v.own.iter().copied().filter(|o|car(v,o))){
                let mut lane=Lane::new(o,b.yard,v.f);
                lane.bad=std::mem::take(&mut self.bad);
                lane.start(o,b.goal,v.f);
                self.primary=Some(identity(o));
                self.jobs.insert(0,lane);
                self.pack=None;
                return
            }
        }
        if v.f.saturating_sub(b.start)>2700{self.finish(v.f);return}
        let Some(base)=base else{return};
        if v.f<b.next||v.yards().count()<=1&&v.building_busy(p){return}
        b.next=v.f+90;
        p.orders.push(deploy(v,base));
    }
    fn unreserved(v:&View,brain:&Brain,o:&Object)->bool{
        !brain.special_owns(o)&&!brain.operations.claimed(o,v.f)
    }
    fn mobile_role(v:&View,o:&Object)->bool{
        yes(get(&v.books.cfg.tactical,"Maneuver","Enabled"))&&directions::role(v,o)=="MCVMOV"
    }
    fn tick(&mut self,v:&View,p:&mut Plan,brain:&mut Brain,io:&mut impl Engine)->Result<()>{
        if !self.relocating()&&self.jobs.is_empty(){
            let existing=v.own.iter().copied().filter(|o|car(v,o)).min_by_key(|o|gap(raw(o),sites::base(v)).to_bits());
            if let Some(o)=existing{
                if Self::unreserved(v,brain,o)&&(Self::mobile_role(v,o)||self.enabled&&v.f>=self.cooldown){
                    if let Some(yard)=sites::yard_type(v){
                        self.primary=Some(identity(o));
                        let mut lane=Lane::new(o,yard,v.f);
                        lane.bad=std::mem::take(&mut self.bad);
                        // The primary manager selects its site before handling a factory
                        // exit. Extra vehicles still wait until their own first clear turn.
                        lane.retry=v.f+180;
                        lane.choose(v,o,&[],Search::Mineral,io)?;
                        self.jobs.push(lane);
                    }
                }
            }else{self.start_pack(v,io)?}
        }
        let pack=self.pack.as_ref().map(|b|(b.base,b.origin,b.goal,b.accepted,b.next));
        self.packing(v,p);
        // A completed packing transition only acquires this vehicle.
        // Its first moving update belongs to the next decision. Other
        // free vehicles and already active lanes still run this turn.
        let acquired=if pack.is_some()&&self.pack.is_none(){self.primary}else{None};
        if io.recording()&&(self.pack.is_some()||pack.is_some()){
            io.trace(json!({"event":"pack","seat":v.h.array_index,"f":v.f,"before":pack,"vehicle":self.primary,
                "enabled":self.enabled,"queue":v.building_busy(p),"issued":p.orders.iter().any(|q|q.op==3)}));
        }
        if self.pack.is_none(){
            for &o in &v.own{
                if !car(v,o)||self.jobs.iter().any(|j|j.id==identity(o))||!Self::unreserved(v,brain,o)||!Self::mobile_role(v,o){continue}
                if let Some(yard)=sites::yard_type(v){self.jobs.push(Lane::new(o,yard,v.f));}
            }
        }
        let mut i=0;
        while i<self.jobs.len(){
            if Some(self.jobs[i].id)==acquired{i+=1;continue}
            let others:Vec<_>=self.jobs.iter().enumerate().filter(|&(j,_)|i!=j).filter_map(|(_,job)|job.goal).collect();
            let job=&mut self.jobs[i];
            let was=(job.goal,job.deploying.is_some());
            let outcome=job.update(v,p,brain,&others,io)?;
            if io.recording()&&(outcome.is_some()||was!=(job.goal,job.deploying.is_some())||p.orders.iter().any(|q|q.actor==job.id.0)){
                io.trace(json!({"event":"mobile","seat":v.h.array_index,"f":v.f,"identity":job.id,"target":job.goal,
                    "old":was,"outcome":outcome,"deploy":job.deploying.as_ref().map(|x|(x.attempts,x.accepted)),"bad":job.bad.keys().collect::<Vec<_>>()}));
            }
            if outcome.is_some(){
                let done=self.jobs.remove(i);
                p.cancel_existing(v,done.id);
                if self.primary==Some(done.id){self.bad=done.bad;self.finish(v.f)}
            }else{i+=1;}
        }
        Ok(())
    }
}
impl Lane{
    fn new(o:&Object,yard:u32,f:u32)->Self{
        Self{id:identity(o),yard,goal:None,deploying:None,bad:Default::default(),started:f,retry:0,
              clear_at:0,best:f64::INFINITY,near:None,travel:Travel::start(o,f)}
    }
    fn start(&mut self,o:&Object,goal:Pos,f:u32){
        self.goal=Some(goal);self.deploying=None;self.best=f64::INFINITY;
        self.near=None;self.clear_at=0;self.started=f;
        self.travel=Travel::start(o,f);
    }
    fn choose(&mut self,v:&View,o:&Object,others:&[Pos],kind:Search,io:&mut impl Engine)->Result<bool>{
        self.bad.retain(|_,until|*until>v.f);
        let Some(yard)=sites::yard_type(v) else{return Ok(false)};
        self.yard=yard;
        if let Some(pos)=sites::pick(v,SearchInput{mobile:Some(o),others,kind,excluded:&self.bad,yard},io)?{
            self.start(o,pos,v.f);
            if kind!=Search::Mineral{self.travel.shelter=true;self.travel.local=true;}
            return Ok(true)
        }
        Ok(false)
    }
    fn replan(&mut self,v:&View,o:&Object,others:&[Pos],p:&mut Plan,io:&mut impl Engine)->Result<()>{
        if let Some(old)=self.goal.take(){self.bad.entry(old).or_insert(v.f+2700);}
        self.deploying=None;
        self.retry=v.f+180;
        self.started=v.f;
        p.cancel_moves.push(o.pointer_self);
        self.choose(v,o,others,Search::Mineral,io)?;
        Ok(())
    }
    fn progress(&mut self,f:u32,d:f64){
        if d<=3.{self.near.get_or_insert(f);}else{self.near=None}
        if d<self.best-2.{self.started=f;self.best=d;}
    }
    fn update(&mut self,v:&View,p:&mut Plan,brain:&mut Brain,others:&[Pos],io:&mut impl Engine)->Result<Option<&'static str>>{
        let f=v.f;
        let mobile=v.own.iter().copied().find(|o|identity(o)==self.id&&car(v,o));
        if let Some(d)=&self.deploying{
            if d.landed(mobile.is_none(),v.yards()){return Ok(Some(if d.observed{"native_landed"}else{"landed"}))}
            if f.saturating_sub(d.start)>2700{
                if let Some(o)=mobile{self.replan(v,o,others,p,io)?;return Ok(None)}
                return Ok(Some("unconfirmed"))
            }
            if mobile.is_none(){return Ok(None)}
        }
        let Some(o)=mobile else{return Ok(Some("lost"))};
        let pos=raw(o);
        if self.deploying.is_none() && (o.deploying||o.current_mission==16){
            // The engine can initiate another conversion during handoff.
            // Observe the specific car and the pre-existing yards without
            // claiming an order, or granting success on disappearance.
            self.goal=Some(point(o));self.deploying=Some(Deploy{old:v.yards().map(|b|b.pointer_self).collect(),pos,start:f,
                 next:f+90,attempts:0,accepted:false,observed:true});
            p.cancel_moves.push(o.pointer_self);return Ok(None)
        }
        if self.deploying.as_ref().is_some_and(|d|d.observed) {
            if o.deploying||o.current_mission==16{return Ok(None)}
            self.deploying=None;self.goal=None;self.retry=0;
        }
        if self.goal==Some(point(o)){self.travel.local=true}
        let mut hazard=Hazards::new(v,o,self.travel.local,self.travel.shelter);
        if self.deploying.is_none()||!o.deploying&&o.current_mission!=16{
            let action=self.travel.respond(v,p,o,&hazard,self.goal.map(mid),io)?;
            if action!=Action::Proceed{
                self.near=None;
                if action==Action::Cornered{
                    if f<self.travel.search_at{return Ok(None)}
                    self.travel.search_at=f+90;
                    if !self.choose(v,o,others,Search::Shelter,io)?&&!self.choose(v,o,others,Search::Local,io)?{return Ok(None)}
                    if self.goal!=Some(point(o)){return Ok(None)}
                    hazard=Hazards::new(v,o,true,true);
                }else{
                    if self.travel.local{self.travel.local=false}else{self.started=f;}
                    if !self.travel.shelter{self.deploying=None}
                    return Ok(None)
                }
            }
        }
        if self.goal.is_none(){
            if f<self.retry{return Ok(None)}
            self.retry=f+180;
            if !self.choose(v,o,others,Search::Mineral,io)?{return Ok(None)}
        }
        let Some(goal)=self.goal else{return Ok(None)};
        let Some(meta)=v.w.shapes.get(&self.yard) else{return Ok(None)};
        let target=mid(goal);
        let d=gap(pos,target);
        if self.deploying.is_none(){
            if !self.travel.shelter && road::margin(target,&hazard.zones)<0.{
                self.travel.stop_unsafe(v,p,o,&hazard);
                self.replan(v,o,others,p,io)?;
                return Ok(None)
            }
            self.progress(f,d);
            if point(o)==goal&&d<=0.6{
                self.deploying=Some(Deploy{old:v.yards().map(|b|b.pointer_self).collect(),pos,start:f,next:0,attempts:0,accepted:false,observed:false});
                p.cancel_moves.push(o.pointer_self);
            }else if self.near.is_some_and(|t|f-t>=270)||f-self.started>5400{
                self.replan(v,o,others,p,io)?;return Ok(None)
            }else{
                if d<=12.&&f>=self.clear_at{self.clear_at=f+90;brain.yield_foundation(v,p,o,&meta.zone(goal,2),goal,true);}
                if !self.travel.advance(v,p,o,&hazard,target,io)?||f.saturating_sub(self.travel.since)>=270{
                    self.replan(v,o,others,p,io)?;
                }
                return Ok(None)
            }
        }
        let Some(dep)=&mut self.deploying else{return Ok(None)};
        if f<dep.next{return Ok(None)}
        dep.next=f+90;
        let blocked=brain.yield_foundation(v,p,o,&meta.zone(goal,2),goal,true);
        if dep.attempts>=3{self.replan(v,o,others,p,io)?;return Ok(None)}
        if blocked{dep.attempts+=1;return Ok(None)}
        if point(o)!=goal{
            self.start(o,goal,f);
            return self.update(v,p,brain,others,io)
        }
        dep.pos=pos;dep.attempts+=1;
        p.orders.push(deploy(v,o));
        Ok(None)
    }
}
impl Brain{
    pub(crate) fn prepare_expansion(&mut self,s:&Snap,io:&mut impl Engine)->Result<()>{
        if !self.settled||self.expansion.relocating()||s.s.current_frame<self.expansion.prepare_at{return Ok(())}
        let Some(h)=s.s.houses.iter().find(|h|controlled(h)&&h.self_==self.ptr) else{return Ok(())};
        self.expansion.search(&View::build(s,h),io)
    }
    pub(crate) fn run_expansion(&mut self,s:&Snap,p:&mut Plan,io:&mut impl Engine)->Result<()>{
        if !self.settled || !self.expansion.enabled && self.expansion.jobs.is_empty()&& self.expansion.pack.is_none() &&
            !s.s.objects.iter().any(|o|o.pointer_house==self.ptr&&live(o)&&s.w.mcv(s.w.name(o))) {return Ok(())}
        let Some(h)=s.s.houses.iter().find(|h|controlled(h)&&h.self_==self.ptr)else{return Ok(())};
        let mut exp=std::mem::take(&mut self.expansion);
        let result=exp.tick(&View::build(s,h),p,self,io);
        self.expansion=exp;
        result
    }
}

#[cfg(test)]
#[path="expansion_tests.rs"]
pub(super) mod tests;

pub(in crate::brain) struct EscortObjective{
    pub owner:u32,pub unit:u32,pub uid:u32,pub goal:Pos,pub clear:HashSet<Pos>
}
impl Expansion{
    pub(super) fn escort_jobs(&self,s:&Snap,owner:u32)->Vec<EscortObjective>{
        self.jobs.iter().filter_map(|job|{
            let at=job.goal?;
            if job.travel.local{return None}
            let goal=mid(at);
            if !s.w.fields.iter().any(|field|field.unowned()&&field.cells.iter().any(|&c|gap(goal,mid(c))<=8.)){return None}
            let clear=s.w.shapes.get(&job.yard).map(|meta|meta.zone(at,2)).unwrap_or_default();
            Some(EscortObjective{owner,unit:job.id.0,uid:job.id.1,goal,clear})
        }).collect()
    }
}
