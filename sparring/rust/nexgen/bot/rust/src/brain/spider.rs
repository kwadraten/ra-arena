//! Terror drone hunting, grouped standoff and checked contact attacks.
use super::*;
use crate::brain::fire::{target_domain,nearest};
use escort::toward;
use withdraw::{coordinates,length,vector};
use std::f64::consts::PI;
type Rings<'a>=Vec<(&'a Object,f64)>;

struct Field<'a>{
    threats:Vec<&'a Object>,lone:Vec<&'a Object>,standoff:f64,margin:f64,
}
impl<'a> Field<'a>{
    fn new(v:&View<'a>)->Self{
        let standoff=number_setting(v,"SpiderStandoff",10.);
        let visible:HashSet<_>=v.enemy.iter().map(|o|o.pointer_self).collect();
        let mut grouped=HashSet::new();let mut lone=vec![];
        for g in &v.snap.troops.list{
            let mut units=g.members.iter().copied().filter(|p|visible.contains(p));
            let Some(first)=units.next()else{continue};
            if let Some(second)=units.next(){
                grouped.insert(first);grouped.insert(second);grouped.extend(units);
            }else if g.domain==1{lone.push(v.snap.index[&first]);}
        }
        let ground:Vec<_>=v.enemy.iter().copied().filter(|o|o.object_type!=6&&target_domain(o)==1).collect();
        // Units across a connectivity break can still cover each other.
        let threats=ground.iter().copied().filter(|u|grouped.contains(&u.pointer_self)||ground.iter().any(|o|
            o.pointer_self!=u.pointer_self&&gap(raw(o),raw(u))<=standoff)).collect();
        Self{threats,lone,standoff,margin:number_setting(v,"AvoidMargin",3.)}
    }
    fn rings(&self,v:&View,u:&Object)->Rings<'a>{
        self.threats.iter().map(|&o|(o,self.standoff.max(contact::reach(v,o,u,false)+self.margin))).collect()
    }
    fn targets(&self,v:&View,u:&Object,rings:&[(&Object,f64)])->Vec<&'a Object>{
        self.lone.iter().copied().filter(|t|{
            if rings.iter().any(|&(a,r)|gap(raw(t),raw(a))<=r){return false}
            match v.w.name(t){
                "ENGINEER"|"SENGINEER"|"YENGINEER"|"DOG"|"ADOG"|"HTNK"|"APOC"|"HTK"=>true,
                "HARV"=>{
                    let theta=t.turret_facing as f64/65536.*2.*PI;
                    let (a,b)=raw(u);let (x,y)=raw(t);let dx=(a-x)as f64;let dy=(b-y)as f64;
                    -theta.sin()*dx-theta.cos()*dy< -0.5*dx.hypot(dy)
                }
                _=>false
            }
        }).collect()
    }
}
fn clear(u:&Object,end:Vector,rings:&[(&Object,f64)])->bool{
    let from=vector(raw(u));
    rings.iter().all(|&(t,r)|{
        let q=vector(raw(t));let initial=length(from,q);
        nearest(from,end,q)>=initial.min(r)-0.01&&!(initial<r&&length(end,q)<=initial&&length(from,end)>0.1)
    })
}
fn leg(v:&View,u:&Object,goal:Vector,rings:&[(&Object,f64)],stop:f64)->Option<Vector>{
    let end=toward(vector(raw(u)),goal,(d(goal,raw(u))-stop).clamp(0.,12.));
    if march::direct_to(v,u,end,None)&&clear(u,end,rings){return Some(end)}
    let path=march::vector_detour(v,u,goal,stop,&HashSet::new(),&[],None,2048,80.,
        |a,b|interrupt::spider_safe(a,b,rings))?;
    path.into_iter().rev().map(vector).find(|&q|d(q,raw(u))<=12.&&march::direct_to(v,u,q,None)&&clear(u,q,rings))
}
fn go<'a>(v:&View<'a>,u:&'a Object,q:Vector,target:Ptr,reason:&str)->Action{
    if d(q,raw(u))<=0.6{return Action::direct(Purpose::Advance,Step::Hold,0,reason)}
    let mut a=Action::direct(Purpose::Advance,Step::Move{goal:coordinates(q),stop:0.,max:0.,exact:false,alternatives:vec![]},target,reason);
    a.precise=Some((q,vec![]));let guard=Exposure::new(v,u);
    a.tower_safe=guard.defended()&&guard.to_point(raw(u),q);a
}
#[derive(Default)]
pub(super) struct Hunters{
    pub(super) patrols:BTreeMap<Ptr,(u32,Ptr,Vector)>,
}
impl Director{
    pub(super) fn hunt<'a>(&mut self,v:&View<'a>,available:&[&'a Object],out:&mut Actions){
        let mut field=None;
        for &u in available{
            let p=u.pointer_self;
            if role(v,u)!="SPIDER"{continue}
            let f=field.get_or_insert_with(||Field::new(v));
            let rings=f.rings(v,u);
            let danger:Vec<_>=rings.iter().copied().filter(|&(t,r)|gap(raw(t),raw(u))<=r).collect();
            if !danger.is_empty(){
                self.fallback.individual(v,&[u],&danger,"SPIDER:avoid group",false,out);
                continue
            }
            let candidates=f.targets(v,u,&rings);
            if let Some(t)=contact::best(v,u,&candidates,"",f64::INFINITY,true,false,None)
                .filter(|t|march::distance(v,u,raw(t),1.,f64::INFINITY).is_finite()){
                let reason="SPIDER:isolated target";
                if gap(raw(u),raw(t))<=2.&&clear(u,vector(raw(t)),&rings){
                    let mut order=Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,reason);
                    order.limits.contact=true;
                    out.insert(p,order);continue
                }
                if let Some(q)=leg(v,u,vector(raw(t)),&rings,0.3){
                    out.insert(p,go(v,u,q,t.pointer_self,reason));continue
                }
            }
            let Some(base)=v.enemy.iter().copied().filter(|b|b.object_type==6)
                .min_by_key(|b|march::distance(v,u,raw(b),12.,f64::INFINITY).to_bits())else{
                out.insert(p,self.watch.guard(v,&self.awareness,u,"SPIDER:no base",false,false));continue
            };
            let radius=number_setting(v,"SpiderPatrolRadius",14.);
            let angle=(p%97)as f64*2.399963229728653;
            let old=self.hunters.patrols.get(&p).copied().filter(|&(uid,b,q)|uid==u.unique_id&&b==base.pointer_self&&d(q,raw(u))>2.);
            let goals=old.map(|(_,_,g)|g).into_iter().chain((0..8).map(|i|{
                let a=angle+i as f64*PI/4.;withdraw::shift(vector(raw(base)),(a.cos(),a.sin()),radius)
            }));
            let found=goals.filter(|&g|!rings.iter().any(|&(o,r)|d(g,raw(o))<r)).find_map(|g|{
                leg(v,u,g,&rings,0.).filter(|&q|d(q,raw(u))>0.6).map(|q|(g,q))
            });
            if let Some((g,q))=found{
                self.hunters.patrols.insert(p,(u.unique_id,base.pointer_self,g));
                out.insert(p,go(v,u,q,0,"SPIDER:patrol"));
            }else{out.insert(p,Action::direct(Purpose::Guard,Step::Hold,0,"SPIDER:no safe patrol"));}
        }
    }
}
pub(super) fn protect(v:&View,out:&mut Actions){
    let mut field=None;
    for (&p,a)in out{
        let Some(&u)=v.snap.index.get(&p)else{continue};
        if role(v,u)!="SPIDER"||a.limits.egress{continue}
        let rings=field.get_or_insert_with(||Field::new(v)).rings(v,u);
        a.threats=rings.iter().map(|&(t,r)|(t.pointer_self,r)).collect();
        let end=a.goal().or_else(||if matches!(a.step,Step::Attack){v.snap.index.get(&a.target).map(|o|vector(raw(o)))}else{None}).unwrap_or_else(||vector(raw(u)));
        if clear(u,end,&rings){continue}
        let q=leg(v,u,end,&rings,0.);
        if let Some(q)=q{
            let (max,alternatives)=if let Step::Move{max,alternatives,..}=&a.step{(*max,alternatives.clone())}else{(0.,vec![])};
            a.step=Step::Move{goal:coordinates(q),exact:false,stop:0.,max,alternatives};
            a.precise=Some((q,a.precise.take().map_or_else(Vec::new,|(_,alt)|alt)));
        }else{
            // A failed safe leg cancels the destination, but the retreat's
            // alternatives and budget remain in the intent. Holds send no route.
            if let Step::Move{max,..}=a.step{a.limits.paused_range=max;}
            a.step=Step::Hold;
        }
        // A marker can request attack-move. An escape replaces that mode, too.
        a.limits.attack_move=false;
        a.target=0;a.reason="SPIDER:route avoids group".into();a.safety=true;
    }
}
