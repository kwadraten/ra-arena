//! Hovering aircraft. Flight membership, objective and accepted legs have
//! independent lifetimes. The immutable early pass works on a private copy.
use super::*;
use crate::brain::profiles::compensated;
use escort::toward;
use withdraw::{coordinates,forward,length,shift,vector};
use std::f64::consts::PI;
use std::collections::BinaryHeap;

type Key=(Ptr,u32);
type Party<'a>=Vec<&'a Object>;
type Rings<'a>=Vec<(&'a Object,f64)>;
fn id(u:&Object)->Key{(u.pointer_self,u.unique_id)}
fn loc(u:&Object)->Vector{vector(raw(u))}
fn valid(v:&View,q:Vector)->bool{v.w.nav.idx.contains_key(&road::cell(coordinates(q)))}
fn cruise(v:&View)->f64{number_setting(v,"HelicopterMoveDistance",16.)}
fn radius(v:&View)->f64{number_setting(v,"AssemblyRadius",5.)}
fn aa(v:&View,u:&Object)->Option<f64>{
    v.w.profile(u)?.weapons.iter().filter(|a|a.aa).map(|a|a.range.max(0.)).reduce(f64::max)
}
fn value(u:&Object,party:&[&Object])->f64{compensated(party.iter().map(|v|gap(raw(u),raw(v))))}
fn medoid<'a>(party:&[&'a Object])->&'a Object{
    party.iter().copied().min_by_key(|u|value(u,party).to_bits()).unwrap()
}
fn together(party:&[&Object],anchor:&Object,r:f64)->bool{
    party.iter().all(|u|gap(raw(u),raw(anchor))<=r)
}
fn keys(party:&[&Object])->Vec<Key>{
    let mut ids:Vec<_>=party.iter().map(|u|id(u)).collect();ids.sort_unstable();ids
}

pub(super) struct Coverage(Vec<(Ptr,f64,f64)>);
impl Coverage{
    fn new(v:&View)->Self{
        let guns:Vec<_>=v.enemy.iter().filter_map(|&u|Some((u,aa(v,u)?))).collect();
        Self(guns.iter().map(|&(t,r)|{
            let cover=guns.iter().filter(|&&(u,k)|u.object_type!=6&&gap(raw(t),raw(u))<=k+r)
                .map(|&(u,_)|v.w.price(u) as f64).sum();
            (t.pointer_self,r,cover)
        }).collect())
    }
    fn rings<'a>(&self,v:&View<'a>,ctx:&contact::Awareness,u:&Object,units:&[&Object])->Rings<'a>{
        let threshold=number_setting(v,"AirDefenseValueRatio",0.25);
        let local=radius(v);
        let value=compensated(units.iter().filter(|t|gap(raw(t),raw(u))<=local).map(|t|{
            let health=v.w.types[&t.pointer_technotypeclass].strength.max(1);
            v.w.price(t) as f64*(t.health as f64/health as f64).clamp(0.,1.)
        }));
        let margin=number_setting(v,"AvoidMargin",3.);
        let mut rings=vec![];let mut smaller=vec![];
        for &(ptr,r,total)in &self.0{
            let t=v.snap.index[&ptr];
            if t.object_type==6||t.target_object==u.pointer_self||total>=value*threshold{
                let lead=ctx.previous.get(&t.pointer_self).filter(|(f,_)|t.object_type!=6&&v.f>*f)
                    .map_or(0.,|&(f,p)|(gap(raw(t),p)*45./(v.f-f)as f64).min(3.));
                rings.push((t,r+margin+lead));
            }else if r>0.{smaller.push((t,r+1.5));}
        }
        rings.extend(smaller);rings
    }
}

#[derive(Clone,Copy,PartialEq)]
enum LegKey{Objective(Key),Personal(&'static str),Guard(&'static str)}
#[derive(Clone,Copy)]
struct Leg{uid:u32,key:LegKey,goal:Vector,end:Vector}
#[derive(Clone,Default)]
pub(super) struct Flight{
    pub(super) body:BTreeMap<Ptr,u32>,
    pub(super) objectives:BTreeMap<Ptr,(u32,Ptr,u32)>,
    legs:HashMap<Ptr,Leg>,escapes:HashMap<Ptr,(u32,Vector,bool)>,
    common:Option<(Vec<Key>,Leg)>,patrol:Option<(&'static str,Vec<Key>,Vector)>,
}
impl Flight{
    fn assemble<'a>(&mut self,v:&View,members:&[&'a Object],minimum:usize)->Party<'a>{
        let r=radius(v);
        let mut body:Vec<_>=members.iter().copied().filter(|u|self.body.get(&u.pointer_self)==Some(&u.unique_id)).collect();
        if body.is_empty(){
            let best=members.iter().min_by_key(|u|{
                let n=members.iter().filter(|o|gap(raw(o),raw(u))<=r).count();
                (Reverse(n),value(u,members).to_bits(),u.pointer_self)
            }).unwrap();
            body=members.iter().copied().filter(|u|gap(raw(u),raw(best))<=r).collect();
            if body.len()<minimum{self.body.clear();return members.to_vec()}
        }else{
            let anchor=medoid(&body);
            if together(&body,anchor,r){
                let mut arrivals:Vec<_>=members.iter().copied().filter(|u|
                    self.body.get(&u.pointer_self)!=Some(&u.unique_id)&&gap(raw(u),raw(anchor))<=r).collect();
                arrivals.sort_by_key(|u|(gap(raw(u),raw(anchor)).to_bits(),u.pointer_self));
                for u in arrivals{
                    body.push(u);
                    if !together(&body,medoid(&body),r){body.pop();}
                }
            }
        }
        self.body=body.iter().map(|u|id(u)).collect();body
    }
}
use crate::brain::fire::nearest;
fn safe(v:&View,u:&Object,q:Vector,rings:&[(&Object,f64)])->bool{
    if !valid(v,q){return false}
    let a=loc(u);let (x,y)=(q.0-a.0,q.1-a.1);let norm=(x*x+y*y).max(1.);
    rings.iter().all(|&(t,r)|{
        let p=loc(t);let start=length(a,p);
        let k=(((p.0-a.0)*x+(p.1-a.1)*y)/norm).clamp(0.,1.);
        let nearest=(a.0+k*x,a.1+k*y);
        // Re-evaluate only a near tie, keeping the exact original strictness.
        let at_limit=|q,limit:f64|{
            let dist=length(q,p);
            if (dist-limit).abs()<=f64::EPSILON*4.*limit.abs(){precise(q,p)}else{dist}
        };
        if start<r{
            let limit=start-0.01;
            at_limit(nearest,limit)>=limit&&at_limit(q,start)>start
        }else{!(at_limit(nearest,r)<r)}
    })
}
fn visible(v:&View,party:&[&Object],q:Vector,rings:&[(&Object,f64)])->bool{
    party.iter().all(|u|safe(v,u,q,rings))
}
fn detour(v:&View,u:&Object,goal:Vector,rings:&[(&Object,f64)],party:&[&Object])->Option<Vector>{
    if rings.is_empty()||visible(v,party,goal,rings)||party.iter().any(|o|
            rings.iter().any(|&(t,r)|gap(raw(o),raw(t))<r)){return None}
    let a=loc(u);let cap=cruise(v);
    let mut circles:Vec<_>=rings.iter().filter(|(_,r)|*r>0.).map(|&(t,r)|{
        let c=loc(t);let r=r+0.35;(nearest(a,goal,c)-r,c,r)
    }).collect();
    circles.sort_by(|x,y|x.0.total_cmp(&y.0));
    let clear=|x:Vector,y:Vector|circles.iter().all(|&(_,c,r)|{
        let w=r*256.;
        c.0+w<x.0.min(y.0)||c.0-w>x.0.max(y.0)||c.1+w<x.1.min(y.1)||c.1-w>x.1.max(y.1)||nearest(x,y,c)>=r-0.005
    });
    let mut vertices=Vec::new();
    for &(gap,c,r)in circles.iter().take(8){
        if gap>12.{break}
        let radius=(r+1.75)/(PI/12.).cos();
        for k in 0..12{
            let theta=k as f64*PI/6.;
            let p=mid(((c.0/256.+radius*theta.cos())as i32,(c.1/256.+radius*theta.sin())as i32));
            if valid(v,vector(p))&&circles.iter().all(|&(_,q,rad)|d(q,p)>=rad)&&!vertices.contains(&p){vertices.push(p);}
        }
    }
    let mut heap=BinaryHeap::new();let mut best=HashMap::new();
    for &p in &vertices{
        if !visible(v,party,vector(p),rings){continue}
        let initial=d(a,p);if initial<=2.5{continue}
        let cost=initial+(cap.min(10.)-initial).max(0.)*0.8;
        best.insert(p,cost);
        heap.push(Reverse(((cost+d(goal,p)).to_bits(),cost.to_bits(),p,p)));
    }
    for _ in 0..36{
        let Reverse((_,bits,p,first))=heap.pop()?;
        let cost=f64::from_bits(bits);
        if cost>best[&p]{continue}
        if clear(vector(p),goal){
            let q=toward(a,vector(first),cap.min(d(a,first)));
            if length(a,q)>2.5&&visible(v,party,q,rings){return Some(q)}
            continue
        }
        for &q in &vertices{
            let next=cost+gap(p,q)+0.5;
            if best.get(&q).is_some_and(|&b|next>=b)||!clear(vector(p),vector(q)){continue}
            best.insert(q,next);
            heap.push(Reverse(((next+d(goal,q)).to_bits(),next.to_bits(),q,first)));
        }
    }
    None
}

const TURNS:[i32;16]=[0,-1,1,-2,2,-3,3,-4,4,-5,5,-6,6,-7,7,8];
fn steps(n:f64)->impl Iterator<Item=f64>{
    std::iter::once(n).chain([8.,4.,2.].into_iter().filter(move|x|*x<n))
}
fn angle(a:Vector,b:Vector)->f64{(b.1-a.1).atan2(b.0-a.0)}
// Opposite patrol arcs are often tied to one ulp. Recover the low bits
// of both squares and the sum before comparing their change of distance.
fn precise(a:Vector,b:Vector)->f64{
    let mut x=(a.0-b.0).abs();let mut y=(a.1-b.1).abs();
    if x<y{std::mem::swap(&mut x,&mut y)}
    if y==0.{return x/256.}
    let xx=x*x;let yy=y*y;let sum=xx+yy;
    let low=(xx-sum)+yy+x.mul_add(x,-xx)+y.mul_add(y,-yy);
    let r=sum.sqrt();
    (r+(r.mul_add(-r,sum)+low)/(2.*r))/256.
}
fn polar(a:Vector,theta:f64,r:f64)->Vector{shift(a,(theta.cos(),theta.sin()),r)}
fn consistent(l:&Leg,key:LegKey,goal:Vector)->bool{
    l.key==key&&(matches!(key,LegKey::Objective(_))||length(l.goal,goal)<=4.)
}
impl Flight{
    fn waypoint<'a>(&mut self,v:&View<'a>,u:&'a Object,goal:Vector,rings:&[(&Object,f64)],key:Option<LegKey>,party:&[&Object],escape:bool)->Vector{
        let (ptr,uid)=id(u);let a=loc(u);
        if let (Some(k),Some(old))=(key,self.legs.get(&ptr)){
            if old.uid==uid&&consistent(old,k,goal)&&length(a,old.end)>2.5&&visible(v,party,old.end,rings){return old.end}
        }
        let max=cruise(v).min(precise(a,goal));
        if max<0.6{return a}
        let end=if let Some(q)=(!escape).then(||detour(v,u,goal,rings,party)).flatten(){q}else{
            let mut good=vec![];let dir=angle(a,goal);
            for step in steps(max){
                for &turn in &TURNS[..9]{
                    let q=polar(a,dir+turn as f64*PI/8.,step);
                    if visible(v,party,q,rings){good.push(q)}
                }
                if !escape&&!good.is_empty(){break}
            }
            if escape&&!good.is_empty(){
                let geometry=withdraw::Geometry::flight(v,u,rings);
                good.into_iter().min_by_key(|&q|{
                    let (exit,n)=geometry.room(v,q,forward(a,q));
                    (!exit,Reverse(n.min(80)),Reverse((length(a,q)*1e4).round_ties_even() as i64),precise(q,goal).to_bits())
                }).unwrap()
            }else{good.into_iter().min_by_key(|&q|precise(q,goal).to_bits()).unwrap_or(a)}
        };
        if let Some(key)=key{self.legs.insert(ptr,Leg{uid,key,goal,end});}
        end
    }
    fn shared<'a>(&mut self,v:&View<'a>,u:&'a Object,goal:Vector,rings:&[(&Object,f64)],key:LegKey,party:&[&'a Object])->Vector{
        if party.len()<2||!together(party,medoid(party),radius(v)){
            return self.waypoint(v,u,goal,rings,Some(key),&[u],false)
        }
        let ids=keys(party);
        if let Some((old,l))=&self.common{
            if *old==ids&&consistent(l,key,goal)&&party.iter().all(|t|d(l.end,raw(t))>2.5)&&visible(v,party,l.end,rings){return l.end}
        }
        let anchor=medoid(party);
        let end=self.waypoint(v,anchor,goal,rings,None,party,false);
        self.common=Some((ids,Leg{uid:anchor.unique_id,key,goal,end}));end
    }
    fn issue<'a>(&mut self,v:&View<'a>,u:&'a Object,goal:Vector,rings:&[(&Object,f64)],party:&[&'a Object],
             reason:&'static str,target:Option<&Object>,stop:f64,safety:bool,out:&mut Actions)->bool{
        let key=target.map_or(LegKey::Personal(reason),|t|LegKey::Objective(id(t)));
        let mut q=if target.is_some(){self.shared(v,u,goal,rings,key,party)}
            else{self.waypoint(v,u,goal,rings,Some(key),&[u],false)};
        if !safe(v,u,q,rings){q=self.waypoint(v,u,goal,rings,Some(key),&[u],false);}
        if safety&&rings.iter().any(|&(t,r)|{
            let before=gap(raw(t),raw(u));before<r&&d(q,raw(t))<(r+1.).min(before+2.)
        }){return false}
        fly(v,u,q,reason,target.map_or(0,|t|t.pointer_self),stop,safety,out);
        d(q,raw(u))>=0.6
    }
}
fn fly<'a>(v:&View<'a>,u:&'a Object,q:Vector,reason:&str,target:Ptr,stop:f64,safety:bool,out:&mut Actions){
    let mut action=if d(q,raw(u))<=stop.max(0.6){Action::direct(Purpose::Advance,Step::Hold,0,reason)}
    else{
        let step=Step::Move{goal:coordinates(q),exact:false,stop,max:0.,alternatives:vec![]};
        let mut a=Action::direct(Purpose::Advance,step,target,reason);a.precise=Some((q,vec![]));a
    };
    if action.goal().is_some(){
        let guard=Exposure::new(v,u);
        if guard.defended(){
            let end=if stop>0.{toward(q,loc(u),stop.min(d(q,raw(u))))}else{q};
            action.tower_safe=guard.to_point(raw(u),end);
        }
    }
    action.safety=safety;out.insert(u.pointer_self,action);
}
fn encode(rings:&[(&Object,f64)])->Vec<(Ptr,f64)>{rings.iter().map(|&(t,r)|(t.pointer_self,r)).collect()}

impl Flight{
    fn exit<'a>(&mut self,v:&View<'a>,u:&'a Object,q:Vector,rings:&[(&Object,f64)],out:&mut Actions)->bool{
        self.escapes.insert(u.pointer_self,(u.unique_id,q,true));self.legs.remove(&u.pointer_self);
        fly(v,u,q,"WUZHI:avoid AA",0,0.,true,out);
        out[&u.pointer_self].threats=encode(rings);true
    }
    fn crossfire<'a>(&mut self,v:&View<'a>,u:&'a Object,danger:&[(&Object,f64)],rings:&[(&Object,f64)],resume:bool,out:&mut Actions)->bool{
        let old=self.escapes.get(&u.pointer_self).copied().filter(|&(uid,q,kind)|uid==u.unique_id&&kind&&d(q,raw(u))>3.);
        if old.is_none()&&(resume||danger.len()<2){return false}
        let firing:Vec<_>=danger.iter().filter_map(|&(t,_)|{
            let r=aa(v,t).unwrap_or(0.);(gap(raw(t),raw(u))<=r).then_some((t,r))
        }).collect();
        if old.is_none(){
            if firing.len()==1&&v.w.name(u)=="DISK"{
                let t=firing[0].0;
                if t.object_type!=6&&u.target_object==t.pointer_self&&v.in_range(u,t){return false}
            }
            let (x,y)=loc(u);
            if !firing.iter().any(|&(t,_)|danger.iter().any(|&(o,_)|{
                let (a,b)=loc(t);let (c,e)=loc(o);(a-x)*(c-x)+(b-y)*(e-y)<0.
            })){return false}
        }
        let tight=||rings.iter().map(|&(t,r)|(t,if t.object_type==6{r}else{r.min(aa(v,t).unwrap_or(0.)+1.5)})).collect::<Vec<_>>();
        if let Some((_,q,_))=old{
            if safe(v,u,q,rings){return self.exit(v,u,q,rings,out)}
            let limits=tight();
            if safe(v,u,q,&limits){return self.exit(v,u,q,&limits,out)}
        }
        let cap=cruise(v).min(16.);
        if resume||firing.is_empty()||danger.len()<2||cap<4.{return false}
        // Enumerate native cell centers, including narrow gaps between two
        // opposing warnings that a fixed angular fan would miss.
        let (a,b)=point(u);let n=cap.ceil()as i32;let mut candidates=vec![];
        for x in a-n..=a+n{for y in b-n..=b+n{
            let q=mid((x,y));let leg=gap(q,raw(u));
            if !(3.5..=cap).contains(&leg){continue}
            let margin=firing.iter().map(|&(t,r)|gap(q,raw(t))-r).fold(f64::INFINITY,f64::min);
            if margin>=0.5{candidates.push((margin,leg,vector(q)));}
        }}
        candidates.sort_by_key(|&(m,l,_)|Reverse((m.to_bits(),l.to_bits())));
        for limits in [rings,&tight()]{
            for &(_,_,q)in &candidates{
                if safe(v,u,q,limits){return self.exit(v,u,q,limits,out)}
            }
        }
        false
    }
    fn escape<'a>(&mut self,v:&View<'a>,u:&'a Object,danger:&[(&Object,f64)],rings:&[(&Object,f64)],out:&mut Actions)->bool{
        let (p,uid)=id(u);let a=loc(u);
        let q=if let Some(&(_,q,_))=self.escapes.get(&p).filter(|&&(n,q,_)|n==uid&&length(a,q)>3.&&safe(v,u,q,rings)){q}
        else if let Some(c)=center(danger.iter().map(|&(t,_)|raw(t))){
            let goal=if length(c,a)<0.01{withdraw::home(v,u).map_or((a.0+cruise(v)*256.,a.1),loc)}
                else{toward(c,a,length(c,a)+cruise(v))};
            let q=self.waypoint(v,u,goal,rings,None,&[u],true);
            self.escapes.insert(p,(uid,q,false));q
        }else{self.escapes.remove(&p);return false};
        fly(v,u,q,"WUZHI:avoid AA",0,0.,true,out);true
    }
}
fn drain(v:&View,u:&Object,t:&Object)->Option<f64>{
    if t.object_type!=6||v.w.name(u)!="DISK"{return None}
    let c=&v.w.catalog;
    if !yes(c.get(v.w.name(t),"Drainable")){return None}
    let w=c.get("DISK","Secondary");
    if w.is_empty()||!yes(c.get(w,"DrainWeapon")){return None}
    Some(c.get(w,"Range").trim().parse::<f64>().ok().filter(|r|r.is_finite()).unwrap_or(1.5))
}
fn keep(v:&View,u:&Object,t:&Object)->bool{
    let dist=gap(raw(u),raw(t));
    if let Some(r)=drain(v,u,t){return dist<=r&&!contact::arms(v,u,t,true).is_empty()}
    if v.in_range(u,t){return true}
    if u.target_object!=t.pointer_self{return false}
    let options=contact::arms(v,u,t,true);
    !options.is_empty()&&dist<=options.iter().map(|a|a.range).fold(0.,f64::max)+1.
}

impl Flight{
    fn goal(&self,v:&View,u:&Object,t:&Object,rings:&[(&Object,f64)])->Option<Vector>{
        let arms=contact::arms(v,u,t,true);
        if arms.is_empty(){return None}
        let clear=|q|rings.iter().all(|&(o,r)|d(q,raw(o))>r);
        let a=loc(u);let b=loc(t);
        if clear(a)&&keep(v,u,t){return Some(a)}
        if drain(v,u,t).is_some(){return clear(b).then_some(b)}
        let range=arms.iter().map(|a|a.range).fold(0.,f64::max)-0.5;
        if range<0.6{return None}
        let options=contact::arms(v,u,t,false);
        let fires=|q|options.iter().any(|arm|(arm.range<0.||length(q,b)<=arm.range)&&v.w.clear_shot(u,coordinates(q),t,raw(t),arm));
        if let Some(l)=self.legs.get(&u.pointer_self){
            if t.object_type==6&&l.uid==u.unique_id&&l.key==LegKey::Objective(id(t))&&clear(l.goal)&&fires(l.goal){return Some(l.goal)}
        }
        let dir=angle(b,a);
        TURNS.iter().map(|&k|polar(b,dir+k as f64*PI/8.,range))
            .filter(|&q|clear(q)&&valid(v,q)&&fires(q)).min_by_key(|&q|precise(a,q).to_bits())
    }
    fn guard<'a>(&mut self,v:&View<'a>,u:&'a Object,party:&[&'a Object],rings:&[(&Object,f64)],why:&'static str)->Vector{
        let own=[u];let party=if party.iter().any(|o|id(o)==id(u)){party}else{&own};
        let anchor=medoid(party);let ids=keys(party);
        if let Some((reason,old,q))=&self.patrol{
            if *reason==why&&*old==ids&&party.iter().all(|t|d(*q,raw(t))>2.5)&&visible(v,party,*q,rings){return *q}
        }
        let waiting=self.body.is_empty();
        let origin=if waiting{withdraw::home(v,u).map_or(loc(anchor),loc)}else{loc(anchor)};
        let enemy=v.enemy.iter().min_by_key(|t|(gap(raw(anchor),raw(t)).to_bits(),t.pointer_self));
        let facing=enemy.map_or((origin.0+256.,origin.1),|t|loc(t));
        let angle=angle(origin,facing);
        let max=if waiting{number_setting(v,"GuardRadius",6.)}else{cruise(v)};
        for step in steps(max){
            let best=TURNS.iter().map(|&k|polar(origin,angle+(if k==8{k}else{-k})as f64*PI/8.,step))
                .filter(|&q|d(q,raw(anchor))>2.5&&visible(v,party,q,rings))
                .min_by_key(|&q|((precise(q,facing)-precise(origin,facing)).abs().to_bits(),Reverse(precise(q,loc(anchor)).to_bits())));
            if let Some(q)=best{self.patrol=Some((why,ids,q));return q}
        }
        self.waypoint(v,u,origin,rings,Some(LegKey::Guard(why)),&[u],false)
    }
    fn attack(&mut self,u:&Object,t:&Object,reason:&str,out:&mut Actions){
        let p=u.pointer_self;
        self.legs.remove(&p);self.escapes.remove(&p);
        out.insert(p,Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,reason));
    }
    fn run<'a>(&mut self,v:&View<'a>,members:&[&'a Object],invaders:&[Ptr],ctx:&contact::Awareness,coverage:&Coverage,
        preview:Option<(usize,&HashSet<Ptr>)>,out:&mut Actions){
        let live:HashMap<_,_>=members.iter().map(|o|id(o)).collect();
        self.legs.retain(|p,l|live.get(p)==Some(&l.uid));
        self.escapes.retain(|p,l|live.get(p)==Some(&l.0));
        self.objectives.retain(|p,l|live.get(p)==Some(&l.0));
        if members.is_empty(){self.body.clear();return}
        let minimum=members.iter().map(|o|Minimum::from_rule(assignment(v,o)).roster_limit()).max().unwrap_or(3);
        let body=self.assemble(v,members,minimum);
        let launched=!self.body.is_empty();
        let anchor=medoid(&body);
        let assembling=!launched&&(body.len()<minimum||!together(&body,anchor,radius(v)));
        let mut targets=v.enemy.clone();
        targets.sort_by_key(|o|(o.object_type!=6,gap(raw(o),raw(anchor)).to_bits(),o.pointer_self));
        'pilot:for (i,&u)in members.iter().enumerate(){
            let (p,uid)=id(u);
            let recruit=launched&&!self.body.contains_key(&p);
            if let Some((last,urgent))=preview{
                if i>last{break}
                if !urgent.contains(&p)&&invaders.is_empty()&&(assembling||recruit){continue}
            }
            let rings=coverage.rings(v,ctx,u,members);
            let danger:Vec<_>=rings.iter().copied().filter(|&(o,r)|gap(raw(u),raw(o))<=r).collect();
            let mut threats:Vec<_>=invaders.iter().filter_map(|p|v.snap.index.get(p).copied()).collect();
            threats.sort_by_key(|t|(!v.in_range(u,t),gap(raw(u),raw(t)).to_bits(),t.pointer_self));
            for t in threats{
                let Some(goal)=self.goal(v,u,t,&rings)else{continue};
                let label="WUZHI:defend invasion";
                if danger.is_empty()&&keep(v,u,t){self.attack(u,t,label,out);}
                else if !self.issue(v,u,goal,&rings,&body,label,Some(t),0.,!danger.is_empty(),out){continue}
                self.escapes.remove(&p);continue 'pilot
            }
            if self.crossfire(v,u,&danger,&rings,true,out){continue}
            let mut checked=false;
            if !danger.is_empty()&&!recruit&&launched{
                let mut tried=false;
                for &t in &targets{
                    if t.object_type!=6&&tried&&!checked&&danger.len()>=3{
                        checked=true;
                        if self.crossfire(v,u,&danger,&rings,false,out){continue 'pilot}
                    }
                    let Some(goal)=self.goal(v,u,t,&rings)else{continue};
                    tried=true;
                    if !self.issue(v,u,goal,&rings,&body,"WUZHI:evade pursuit to other target",Some(t),0.,true,out){continue}
                    self.escapes.remove(&p);self.objectives.insert(p,(uid,t.pointer_self,t.unique_id));continue 'pilot
                }
            }
            if !checked&&self.crossfire(v,u,&danger,&rings,false,out){continue}
            if self.escape(v,u,&danger,&rings,out){continue}
            if !launched||recruit{
                let mut nearby=v.enemy.clone();
                nearby.sort_by_key(|o|(o.object_type!=6,gap(raw(o),raw(u)).to_bits(),o.pointer_self));
                if let Some(t)=nearby.into_iter().find(|t|keep(v,u,t)&&self.goal(v,u,t,&rings)==Some(loc(u))){
                    self.attack(u,t,"WUZHI:nearby opportunity",out);continue
                }
            }
            if recruit||assembling&&body.len()>=minimum{
                let goal=withdraw::safe_point(v,u,loc(anchor),&rings,0.,f64::INFINITY);
                let why=if recruit{"WUZHI:reinforce flight"}else{"WUZHI:assemble"};
                self.issue(v,u,goal,&rings,&body,why,None,2.,false,out);continue
            }
            if !assembling{
                let prior=self.objectives.get(&p).copied();
                let mut ordered=targets.clone();
                if let Some(old)=prior{ordered.sort_by_key(|o|(o.object_type!=6,(o.pointer_self,o.unique_id)!=(old.1,old.2)));}
                for t in ordered{
                    let Some(goal)=self.goal(v,u,t,&rings)else{continue};
                    self.objectives.insert(p,(uid,t.pointer_self,t.unique_id));
                    if keep(v,u,t){self.attack(u,t,"WUZHI:air attack",out);}
                    else{self.issue(v,u,goal,&rings,&body,"WUZHI:air attack",Some(t),0.,false,out);}
                    continue 'pilot
                }
            }
            let reason=if assembling{"WUZHI:below minimum"}else{"WUZHI:no safe target"};
            let goal=self.guard(v,u,&body,&rings,reason);
            self.issue(v,u,goal,&rings,&body,reason,None,0.,false,out);
        }
    }
}

pub(super) fn pilots<'a>(v:&View,available:&[&'a Object])->Party<'a>{
    available.iter().copied().filter(|u|role(v,u)=="WUZHI").collect()
}
impl Director{
    pub(super) fn first_flight<'a>(&mut self,v:&View<'a>,available:&[&'a Object],turn:&Turn)->Actions{
        let mut orders=Actions::new();
        let units=pilots(v,available);
        if units.is_empty()||units.iter().any(|u|u.movement_domain!=3||u.unique_id==0){return orders}
        let coverage=turn.coverage.get_or_init(||Coverage::new(v));
        let mut urgent=HashSet::new();let mut last=None;
        for (i,&u)in units.iter().enumerate(){
            let p=u.pointer_self;
            let moving=self.rotor.escapes.get(&p).is_some_and(|o|o.0==u.unique_id);
            if !moving&&!coverage.0.iter().any(|&(t,r,_)|gap(raw(u),raw(v.snap.index[&t]))<=r+number_setting(v,"AvoidMargin",3.)+3.){continue}
            if moving||coverage.rings(v,&self.awareness,u,&units).iter().any(|&(t,r)|gap(raw(u),raw(t))<=r){
                urgent.insert(p);last=Some(i);
            }
        }
        let Some(last)=last else{return orders};
        self.watch.update(v,&self.awareness);
        let mut preview=self.rotor.clone();
        preview.run(v,&units,&self.watch.actual,&self.awareness,coverage,Some((last,&urgent)),&mut orders);
        orders.retain(|&p,a|{
            let u=v.snap.index[&p];
            if !a.safety||a.limits.pressure||turn.out.contains_key(&p)||self.awareness.priority.contains(&p)||
                self.awareness.excluded.contains(&p)||turn.exits.claimed(u)||
                !matches!(a.reason.as_str(),"WUZHI:avoid AA"|"WUZHI:evade pursuit to other target"){return false}
            let Some(goal)=a.goal()else{return false};
            let t=Exposure::new(v,u);
            if !t.radiation.is_empty(){return false}
            let rings=if a.threats.is_empty(){coverage.rings(v,&self.awareness,u,&units)}
                else{a.threats.iter().map(|&(p,r)|(v.snap.index[&p],r)).collect()};
            if !safe(v,u,goal,&rings){return false}
            a.threats=encode(&rings);
            if t.defended(){
                let end=a.end(v,u,&self.awareness.owners);
                if d(end,raw(u))<=0.01||!t.to_point(raw(u),end)||!march::direct_to(v,u,end,None){return false}
                a.tower_safe=true;a.limit(u,end,true);
            }
            true
        });
        orders
    }
    pub(super) fn helicopters<'a>(&mut self,v:&View<'a>,units:&[&'a Object],turn:&Turn,out:&mut Actions){
        if units.is_empty(){
            self.rotor.run(v,units,&[],&self.awareness,&Coverage(vec![]),None,out);return
        }
        let coverage=turn.coverage.get_or_init(||Coverage::new(v));
        self.rotor.run(v,units,&self.watch.actual,&self.awareness,coverage,None,out);
    }
    pub(super) fn finish_flight<'a>(&self,v:&View<'a>,units:&[&'a Object],turn:&Turn,out:&mut Actions){
        if units.is_empty(){return}
        let coverage=turn.coverage.get_or_init(||Coverage::new(v));
        for &u in units{
            let Some(a)=out.get_mut(&u.pointer_self)else{continue};
            if a.threats.is_empty(){a.threats=encode(&coverage.rings(v,&self.awareness,u,units));}
            if matches!(a.step,Step::Attack)&&!a.limits.sentry{
                a.limits.contact=v.snap.index.get(&a.target).is_some_and(|&t|{
                    drain(v,u,t).is_some()&&safe(v,u,loc(t),&a.threats.iter().map(|&(p,r)|(v.snap.index[&p],r)).collect::<Vec<_>>())
                });
                a.stationary=!a.limits.contact;
            }
        }
    }
}
#[cfg(test)] #[path="rotor_edges.rs"] mod tests;
