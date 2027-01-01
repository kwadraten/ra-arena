use super::*;
use withdraw::{coordinates,vector};
// A last-bit change in segment cost can flip the native waypoint budget check.
use crate::brain::situation::cells as length;
use crate::brain::fire::nearest;
use std::collections::BinaryHeap;
use super::super::timing;
type Key=(Ptr,u32);
type Identity=(Ptr,u32,Ptr);
type Request=(Key,String,Vector);
fn id(u:&Object)->Key{(u.pointer_self,u.unique_id)}
fn key(u:&Object)->Identity{(u.pointer_self,u.unique_id,u.pointer_house)}
pub(super) fn cell(p:Vector)->Pos{road::cell(coordinates(p))}
fn at_cell(p:Pos)->Vector{vector(mid(p))}
#[derive(Clone,Copy,Debug,PartialEq)]
enum Source{Radiation,Approved,Tower}
#[derive(Clone,Copy,Debug,PartialEq)]
struct Circle{origin:Vector,r:f64,weight:f64,source:Source}
#[derive(Clone,Default,Debug,PartialEq)]
pub(in crate::brain) struct Limits{
    // Keep the obstacle identity when a tree attack becomes a move.
    // Rejected cells belong to this tree, but the move itself has no aim.
    tree_leg:Option<Key>,
    pub paused_range:f64,pub hold_probe_max:f64,
    pub toggle:Option<bool>,pub interdict:Option<(Ptr,u32)>,
    pub cycle:Option<Pos>,pub harvest:bool,pub fighter_return:bool,
    pub protected_cost:Option<f64>,pub objective:Option<Pos>,pub permit:Vec<Key>,pub cost:Option<f64>,pub escape:bool,pub radiation:bool,pub rerouted:bool,
    pub pressure:bool,pub sentry:bool,pub contact:bool,pub egress:bool,pub crush:bool,pub attack_move:bool,
    pub tower_exit:bool,pub guard_exit:bool,pub marked:bool,
    pub factory_gate:Option<(Ptr,u32)>,
    pub factory_source:Option<(Ptr,u32)>,
    pub refinery_source:Option<(Ptr,u32)>,
}
#[derive(Debug,Clone)]
struct Plan{
    identity:(u32,Ptr),request:Request,goal:Vector,path:Vec<Vector>,budget:f64,pos:Pos,progress:u32,escape:bool,target:Ptr,circles:Vec<Circle>
}
#[derive(Default,Clone)]
pub(super) struct Protection{
    pub(super) failed:HashMap<Identity,HashMap<Pos,u32>>,bad:HashMap<Ptr,((u32,Ptr,Key),HashMap<Pos,u32>)>,
    missed:HashMap<Ptr,(u32,Key,Pos,u32)>,plans:HashMap<Ptr,Plan>,pub(super) reserved:HashSet<Pos>,
    frame:Option<u32>,pub urgent:Actions,
}
pub(in crate::brain) struct Cost<'a>{
    pub exposure:Exposure<'a>,circles:Vec<Circle>,inf:bool,failed:HashSet<Pos>,at:Vector,
}
#[cfg(test)]
#[test]
fn deny26_approach_and_miss(){
    use prost::Message;
    use serde_json::{Value,json};
    use std::{fs,path::{Path,PathBuf}};
    fn dec<T:serde::de::DeserializeOwned>(value:&Value)->T{serde_json::from_value(value.clone()).unwrap()}
    fn form(action:&Action)->Value{
        let name=match action.step{Step::Attack=>"attack",Step::Move{..}=>"move",Step::Hold=>"hold",Step::Guard=>"guard",Step::Unreachable=>"unreachable"};
        json!([name,action.goal(),action.target,action.stop(),action.stationary,action.limits.rerouted,action.tower_safe])
    }
    fn matches(x:&Value,y:&Value)->bool{
        if x.is_array()&&y.is_array(){
            let a=x.as_array().unwrap();let b=y.as_array().unwrap();
            return a.len()==b.len()&&a.iter().zip(b).all(|(a,b)|matches(a,b))
        }
        x==y||x.is_number()&&y.is_number()&&x.as_f64()==y.as_f64()
    }
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let root=PathBuf::from(root);
    let dir=root.join("双对话续工_20261227/A/opening/valley-w1a");
    let history:Value=serde_json::from_slice(&fs::read(dir.join("miss-b.json")).unwrap()).unwrap();
    let room=root.join("rooms/cross24-valley-force-w1-a");
    let load=|name:&str|fs::read(room.join(name)).unwrap();
    let initial=GameState::decode(&*load("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&initial,&map).unwrap();
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let head=fs::read(dir.join("nx_building_specs.txt")).unwrap();
    let pid=std::str::from_utf8(head.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&dir,pid,&initial);
    let hazard=fs::read(dir.join("deny/hazards.bin")).unwrap();let mut bytes=hazard.as_slice();
    let read=|b:&[u8]|u32::from_le_bytes(b[..4].try_into().unwrap());
    let rows=history["actual"].as_array().unwrap();
    let mut bad=vec![];let mut checks=vec![];let mut full=vec![];
    for frame in rows.chunk_by(|x,y|x["f"]==y["f"]){
        let f=dec::<u32>(&frame[0]["f"]);
        while !bytes.is_empty()&&read(bytes)<=f{
            let n=read(&bytes[8..])as usize;
            w.radiation(read(bytes),ManeuverQuery::decode(&bytes[12..12+n]).unwrap(),read(&bytes[4..])!=0);
            bytes=&bytes[12+n..];
        }
        let state=GameState::decode(&*fs::read(dir.join(format!("deny/{f}.pb"))).unwrap()).unwrap();
        assert_eq!(state.current_frame,f);w.refresh_fields(&state);
        let intel=crate::special::Intel{frame:f,..Default::default()};
        let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
        let h=state.houses.iter().find(|h|frame[0]["seat"]==h.array_index).unwrap();
        let v=View::build(&snap,h);let mut director=Director::default();
        let mut out=Actions::new();
        for row in frame{
            let p:Ptr=dec(&row["ptr"]);let u=snap.index[&p];let target:Key=dec(&row["target"]);
            assert_eq!(id(snap.index[&target.0]),target);
            assert_eq!(row["uid"],u.unique_id);assert_eq!(h.self_,u.pointer_house);assert_eq!(json!(raw(u)),row["pos"]);
            let why="T1TANK:defend invasion";
            let miss=row["style"]=="miss";
            let mut a=if miss{Action::direct(Purpose::Fire,Step::Attack,target.0,why)}else{
                let end:Vector=dec(&row["early"][4]);escort::moving(u,end,target.0,why)
            };
            a.stationary=miss;a.tower_safe=dec(&row["initial"][6]);assert!(matches(&form(&a),&row["initial"]));
            if miss{director.protection.miss(f,u,target);}else{director.note_rejection(&v,u,&a);}
            out.insert(p,a.clone());
            for test in history["controls"].as_array().unwrap().iter().filter(|q|q[0]==f&&q[1]==u.unique_id){
                let k=&test[3];let mut source=a.clone();let mut policy=Director::default();
                source.safety=k=="safe";source.limits.egress=k=="egress";
                let mut prev=u.clone();let mut t=target;
                if k=="uid"{prev.unique_id+=10;}
                if k=="owner"{prev.pointer_house+=10;}
                if k=="target"{t.0+=10;}
                if k=="target_uid"{t.1+=10;}
                if k=="step255"||k=="step256"{prev.coordinates.as_mut().unwrap().x+=if k=="step255"{255}else{256};}
                let then=f-k.as_u64().unwrap_or_default() as u32;
                if miss{policy.protection.miss(then,&prev,t);}
                else if source.safety||source.limits.egress{policy.note_rejection(&v,u,&source);}
                else{policy.protection.rejection(then,&prev,t,source.goal().unwrap());}
                let mut one=Actions::new();one.insert(p,source);
                policy.protection.correct(&v,&[h.self_],&mut one);
                let got=form(&one[&p]);
                if !matches(&got,&test[4]){bad.push(json!([f,u.unique_id,k,got,test[4]]));}
                checks.push(json!([f,u.unique_id,k,got]));
            }
        }
        director.protection.correct(&v,&[h.self_],&mut out);
        for row in frame{
            let p:Ptr=dec(&row["ptr"]);let actual=form(&out[&p]);
            if !matches(&actual,&row["reference"]){bad.push(json!([f,row["uid"],"joint",actual,row["reference"]]));}
            full.push(json!([f,row["uid"],actual]));
        }
    }
    if let Some(path)=std::env::var_os("NX_DENY26_RESULT"){
        fs::write(path,serde_json::to_vec(&json!({"diff":bad,"cases":checks,"actual":full})).unwrap()).unwrap();
    }
    assert_eq!((checks.len(),full.len()),(166,14));
    assert!(bad.is_empty(),"{} mismatches {:?}",bad.len(),bad.first());
}

#[cfg(test)]
#[test]
fn circle26_limits_and_dispatch(){
    use prost::Message;
    use serde_json::{Value,json};
    use std::{fs,path::PathBuf};
    fn dec<T:serde::de::DeserializeOwned>(value:&Value)->T{serde_json::from_value(value.clone()).unwrap()}
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let (mut w,dir)=crate::brain::directions::tests::replay_setup().unwrap();
    let inputs:Value=serde_json::from_slice(&fs::read(PathBuf::from(root).join("双对话续工_20261227/A/circle26/base.json")).unwrap()).unwrap();
    let cases=inputs["cases"].as_array().unwrap();
    let mut counts=[0usize;7];let mut diff=vec![];let mut costs=vec![];let mut results=vec![];
    let fl=|x:&Value|f64::from_bits(dec(x));
    for (k,r) in cases.iter().enumerate(){
        let s=GameState::decode(&*fs::read(dir.join("tower_cases").join(r["part"].as_str().unwrap())).unwrap()).unwrap();
        w.rad_frame=s.current_frame;
        w.radiation=dec::<Vec<(i32,i32,f64,i32,i32)>>(&r["zones"]).into_iter().map(|(x,y,radius,level,frames_left)|
            ManeuverRadiationSite{x,y,radius,level,frames_left,..Default::default()}).collect();
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let h=s.houses.iter().find(|h|h.array_index==1).unwrap();
        let v=View::build(&snap,h);let actor:Ptr=dec(&r["ptr"]);let u=snap.index[&actor];
        assert_eq!(u.unique_id,dec::<u32>(&r["uid"]));
        let mut d=Director::default();d.awareness.owners=vec![h.self_];
        let mut cost=Cost::new(&v,u,&[],&d.protection);
        for (j,t) in r["budget"].as_array().unwrap().iter().enumerate(){
            let goal=dec(&t[0]);let limit=fl(&t[1]);
            let budget=cost.budget(goal,limit);
            let clear=limit>=0.6&&limit<=budget;
            if t[2]!=budget.to_bits()||t[3]!=clear{diff.push(json!(["budget",k,j,budget.to_bits(),t[2],clear,t[3]]));}
            counts[0]+=1;
        }
        cost.inf=true;assert_eq!(cost.budget(vector(raw(u)),999.),0.);
        for (i,t) in r["asks"].as_array().unwrap().iter().enumerate(){
            let permit:Vec<Key>=dec(&t[0]);
            let cost=Cost::new(&v,u,&permit,&d.protection);
            let circles=cost.circles.iter().map(|z|json!([coordinates(z.origin),z.r.to_bits(),z.weight.to_bits(),match z.source{
                Source::Tower=>"tower",Source::Approved=>"approved",Source::Radiation=>"radiation"}])).collect::<Vec<_>>();
            if t[1]!=json!(circles){diff.push(json!(["circles",k,i,circles,t[1]]));}
            counts[1]+=1;
            for (j,q) in t[2].as_array().unwrap().iter().enumerate(){
                let goal:Vector=dec(&q[0]);let p:Pos=dec(&q[1]);
                let value=cost.segment(vector(raw(u)),vector(p)).to_bits();
                if q[2]!=value{diff.push(json!(["segment",k,i,j,value,q[2]]));}
                costs.push(value);counts[2]+=1;
                let mut a=Action::direct(Purpose::Advance,Step::Hold,0,"budget check");
                a.move_leg(u,goal,0.,0.,vec![]);
                a.limits.radiation=true;a.limits.permit=permit.clone();
                for (m,g) in q[3].as_array().unwrap().iter().enumerate(){
                    let amount=fl(&g[0]);a.limits.cost=Some(amount);
                    let ok=d.allowed(&v,u,&a,p,false);
                    if g[1]!=ok{diff.push(json!(["waypoint",k,i,j,m,ok,g[1]]));}
                    results.push(ok);counts[3+usize::from(ok)]+=1;
                }
            }
        }
        let goal=vector(raw(u));let mut ctx=Protection::default();
        ctx.plans.insert(actor,Plan{identity:(u.unique_id,u.pointer_house),request:((0,0),String::new(),goal),goal,
            path:vec![goal],budget:1.,pos:raw(u),progress:v.f,escape:false,target:0,circles:vec![]});
        ctx.reject_circle(v.f,u,goal);
        assert!(!ctx.plans.contains_key(&actor));
        assert_eq!(ctx.failed[&key(u)][&cell(goal)],v.f);
        for age in [0,1,179,180,181]{
            *ctx.failed.get_mut(&key(u)).unwrap().get_mut(&cell(goal)).unwrap()=v.f-age;
            assert_eq!(Cost::new(&v,u,&[],&ctx).failed.contains(&cell(goal)),age<180);
            counts[5]+=1;
        }
        counts[6]+=1;
    }
    if let Some(path)=std::env::var_os("NX_CIRC26_RESULTS"){
        fs::write(path,serde_json::to_vec(&json!({"diff":diff,"counts":counts,"segments":costs,"out":results})).unwrap()).unwrap();
    }
    assert!(diff.is_empty(),"{} mismatches {:?}",diff.len(),diff.first());
    assert_eq!(counts,[3564,162,12474,34249,28121,270,54]);
}

fn span(a:Vector,b:Vector)->Vector{(b.0-a.0,b.1-a.1)}
fn path(a:Vector,delta:Vector,t:f64,n:f64)->Vector{(a.0+delta.0*t/n,a.1+delta.1*t/n)}
pub(super) fn samples(a:Vector,b:Vector)->impl Iterator<Item=Vector>{
    let step=span(a,b);let n=(length(a,b)*4.).ceil().max(1.)as usize;
    (0..=n).map(move|i|path(a,step,i as f64,n as f64))
}
impl<'a> Cost<'a>{
    pub(super) fn new(v:&View<'a>,u:&'a Object,permit:&[Key],protection:&Protection)->Self{
        let exposure=Exposure::new(v,u);
        let rad=if u.object_type==15{number_setting(v,"RadiationInfantryMoveCost",24.)}else{number_setting(v,"RadiationMoveCost",12.)};
        let tower=number_setting(v,"TowerMoveCost",8.);
        let mut circles:Vec<_>=exposure.radiation.iter().map(|&(p,r)|Circle{origin:p,r,weight:rad,source:Source::Radiation}).collect();
        let mut inf=false;
        for b in &exposure.towers{
            if !b.radius.is_finite(){inf=true;continue}
            if b.radius<=0.{continue}
            let approved=permit.contains(&id(b.tower));
            circles.push(Circle{origin:vector(b.origin),r:b.radius+0.25,weight:if approved{1.}else{tower},source:if approved{Source::Approved}else{Source::Tower}});
        }
        let failed=protection.failed.get(&key(u)).into_iter().flatten().filter_map(|(&p,&when)|(v.f.saturating_sub(when)<180).then_some(p)).collect();
        Self{exposure,circles,inf,failed,at:vector(raw(u))}
    }
    pub fn budget(&self,goal:Vector,limit:f64)->f64{
        if self.inf||!limit.is_finite()||limit<=0.{return 0.}
        self.circles.iter().map(|c|length(goal,c.origin)-c.r-2.).fold(limit.min(1024.),f64::min).max(0.)
    }
    pub(super) fn penalty(&self,p:Vector)->f64{
        self.circles.iter().map(|c|{
            let d=length(p,c.origin);if d>=c.r{0.}else{c.weight*(1.+2.*(1.-d/c.r))}
        }).sum()
    }
    pub fn segment(&self,a:Vector,b:Vector)->f64{
        let delta=span(a,b);let l=length(a,b);let n=(l*2.).ceil().max(1.)as usize;
        let cost=crate::brain::profiles::compensated((0..n).map(|i|self.penalty(path(a,delta,i as f64+0.5,n as f64))));
        l*(1.+cost/n as f64)
    }
    pub fn allowed(&self,v:&View,u:&Object,goal:Vector,end:Vector,budget:f64)->bool{
        if !march::direct_to(v,u,goal,None){return false}
        if length(end,goal)>=0.75{
            let (x,y)=span(self.at,end);let square=x*x+y*y;
            if square==0.{return false}
            let t=((goal.0-self.at.0)*x+(goal.1-self.at.1)*y)/square;
            if !(-0.01..=1.01).contains(&t)||length(goal,(self.at.0+t*x,self.at.1+t*y))>0.6{return false}
        }
        self.segment(self.at,goal)<=budget*1.15+1.
    }
    pub(super) fn risk(&self,q:Vector)->f64{
        self.exposure.radiation.iter().map(|&(p,r)|(r-length(q,p)).max(0.).powi(2)).sum()
    }
    fn clear(&self,q:Vector)->bool{self.exposure.radiation.iter().all(|&(p,r)|length(p,q)>=r)}
    pub(super) fn rad_safe(&self,a:Vector,b:Vector,escape:bool)->bool{
        self.exposure.radiation.iter().all(|&(p,r)|{
            let initial=length(a,p);let closest=nearest(a,b,p);
            if initial>=r||escape&&length(self.at,p)>=r{closest>=r-0.001}else{escape||closest>=initial-0.01}
        })
    }
    pub(super) fn defended(&self,a:Vector,b:Vector,permit:&[Key])->bool{
        self.exposure.towers.iter().all(|t|{
            let initial=d(a,t.origin);
            if permit.contains(&id(t.tower))||nearest(a,b,vector(t.origin))>t.radius+0.125{return true}
            let inside=self.exposure.covered(t,a,0.125);
            samples(a,b).all(|q|inside&&d(q,t.origin)>=initial-0.01||!self.exposure.covered(t,q,0.125))
        })
    }
    pub(super) fn route(&self,v:&View,u:&Object,goal:Vector,goals:Option<&HashSet<Pos>>,escape:bool,partial:bool,tower:bool,
                         reserved:&HashSet<Pos>)->Option<Vec<Vector>>{
        if !march::start(v,u){return None}
        let urgent=escape||tower;
        let hazards:Vec<_>=self.circles.iter().filter(|c|c.source==Source::Radiation||tower&&c.source==Source::Tower).collect();
        let safe=|q:Vector|hazards.iter().all(|c|length(c.origin,q)>=c.r+if urgent{0.75}else{0.});
        if !urgent&&goals.is_none(){
            if safe(goal){
                if self.circles.iter().all(|c|nearest(self.at,goal,c.origin)>=c.r)&&march::direct_to(v,u,goal,None){return Some(vec![goal])}
            }else if !partial{return None}
        }
        let n=length(self.at,goal);let limit=if urgent{32f64.max(2.*number_setting(v,"SortieRetreatDistance",16.))}
            else{(n.max(8.)*number_setting(v,"DetourRatio",2.)).min(n+number_setting(v,"DetourExtra",40.))};
        let bounds=goals.filter(|g|!g.is_empty()).map(|g|g.iter().fold((i32::MAX,i32::MIN,i32::MAX,i32::MIN),
            |(a,b,c,d),&(x,y)|(a.min(x),b.max(x),c.min(y),d.max(y))));
        let heuristic=|p:Pos|{
            if urgent{hazards.iter().map(|c|(c.r+0.75-length(at_cell(p),c.origin)).max(0.)).fold(0.,f64::max)}
            else if let Some((a,b,c,d))=bounds{((a-p.0).max(p.0-b).max(0)as f64).hypot((c-p.1).max(p.1-d).max(0)as f64)}
            else{length(at_cell(p),goal)}
        };
        let start=point(u);let mut closest=start;let initial=heuristic(start);
        let mut pending=BinaryHeap::from([Reverse((initial.to_bits(),0u64,start))]);
        let mut best=HashMap::from([(start,(0.,0.,start))]);let mut settled=HashSet::new();let mut penalties=HashMap::new();
        let mut penalty=|p|*penalties.entry(p).or_insert_with(||self.penalty(at_cell(p)));
        let kind=march::domain(v,u);let n=&v.w.nav;let mut reached=false;
        while let Some(Reverse((_,bits,p)))=pending.pop(){
            if settled.len()>=3500{break}
            let cost=f64::from_bits(bits);let (current,travel,_)=best[&p];if cost!=current||!settled.insert(p){continue}
            let pos=if p==start{self.at}else{at_cell(p)};
            if (urgent||safe(pos))&&heuristic(p)<heuristic(closest){closest=p}
            let arrived=if urgent{safe(pos)}else if let Some(g)=goals{g.contains(&p)}else{length(pos,goal)<=0.6};
            if arrived&&p!=start&&!reserved.contains(&p)&&!self.failed.contains(&p){closest=p;reached=true;break}
            if arrived&&p==start&&!urgent{return Some(vec![])}
            let &idx=n.idx.get(&p)?;
            let first=p==start&&march::infantry(v,u,kind);
            for &(j,step)in march::neighbors(v.w,idx as usize,kind,first){
                let q=n.cells[j];let traveled=travel+step;
                if step>2.||traveled>limit||kind!=3&&v.snap.footprint().contains(&q){continue}
                let added=step*(1.+(penalty(p)+penalty(q))*0.5)+if reserved.contains(&q){0.5}else{0.}+if self.failed.contains(&q){20.}else{0.};
                let total=cost+added;
                if best.get(&q).is_some_and(|e|total>=e.0){continue}
                best.insert(q,(total,traveled,p));pending.push(Reverse(((total+heuristic(q)).to_bits(),total.to_bits(),q)));
            }
        }
        if !reached&&(!partial||closest==start||initial-heuristic(closest)<0.5){return None}
        let mut route=vec![];let mut p=closest;
        while p!=start{route.push(at_cell(p));p=best[&p].2;}
        route.reverse();Some(route)
    }
    pub(super) fn leg(&self,v:&View,u:&Object,route:&[Vector],look:f64,permit:impl Fn(Vector)->bool)->Option<Vector>{
        let mut cost=0.;let mut a=self.at;let mut steps=vec![];
        for &b in route{
            // A one-node path uses this exact scaling order. Normalizing the
            // direction first can put the same 4.5-cell leg just outside its cap.
            let b=if route.len()==1&&length(self.at,b)>look{
                let scale=look/length(self.at,b);
                (self.at.0+(b.0-self.at.0)*scale,self.at.1+(b.1-self.at.1)*scale)
            }else{b};
            cost+=self.segment(a,b);steps.push((b,cost));a=b;
        }
        steps.into_iter().rev().find(|&(q,c)|{
            let n=length(self.at,q);!self.failed.contains(&cell(q))&&permit(q)&&n>0.6&&n<=look&&march::direct_to(v,u,q,None)&&self.segment(self.at,q)<=c*1.08+0.25
        }).map(|x|x.0)
    }
    fn firing(&self,v:&View,u:&Object,t:&Object,permit:&[Key],reserved:&HashSet<Pos>)->Option<Vec<Vector>>{
        let arms=v.eligible(u,t);if arms.is_empty(){return None}
        if self.clear(self.at)&&v.in_range(u,t){return Some(vec![])}
        let reach=arms.iter().map(|a|a.range).fold(0.,f64::max);
        if self.exposure.radiation.iter().any(|&(p,r)|d(p,raw(t))+reach<r){return None}
        let mut goals=HashSet::new();let (x,y)=point(t);let r=(reach+1.).ceil()as i32;
        for i in x-r..=x+r{for j in y-r..=y+r{
            let p=(i,j);let q=at_cell(p);
            if march::allowed(v,p,march::domain(v,u))&&self.clear(q)&&self.defended(q,q,permit)&&timing::permits(v.w,u,t,&arms,mid(p)){goals.insert(p);}
        }}
        if goals.is_empty(){return None}
        self.route(v,u,vector(raw(t)),Some(&goals),false,false,false,reserved)
    }
}

impl Action{
    pub(in crate::brain) fn goal(&self)->Option<Vector>{
        if let Step::Move{goal,..}=self.step{Some(self.precise.as_ref().map_or(vector(goal),|a|a.0))}else{None}
    }
    pub(super) fn stop(&self)->f64{if let Step::Move{stop,..}=self.step{stop}else{0.}}
    fn tree_leg(&self)->Option<Key>{self.limits.tree_leg.filter(|t|t.0==self.target)}
    pub(super) fn approach_identity(&self,v:&View)->Key{
        self.tree_leg().unwrap_or_else(||self.identity(v))
    }
    pub(super) fn identity(&self,v:&View)->Key{
        if self.purpose==Purpose::Tree{
            return v.w.tree_objects.iter().find(|t|t.pointer==self.target).map_or((0,0),|t|(t.pointer,t.unique_id))
        }
        v.snap.index.get(&self.target).map_or((0,0),|o|id(o))
    }
    pub(super) fn end(&self,v:&View,u:&Object,owners:&[Ptr])->Vector{
        let pos=vector(raw(u));let target=enemy(v,self.target);
        if self.limits.contact{if let Some(t)=target{return vector(raw(t))}}
        if let Some(q)=self.goal(){
            return if self.stop()>0.{escort::toward(q,pos,self.stop().min(length(q,pos)))}else{q}
        }
        if matches!(self.step,Step::Attack)&&self.purpose!=Purpose::Tree{
            if let Some(t)=target.filter(|t|!v.in_range(u,t)){
                if let Some(f)=timing::firing(v,u,t,owners){
                    let q=vector(f.goal);
                    return if f.stop==0.{q}else{escort::toward(q,pos,f.stop.min(length(q,pos)))}
                }
            }
        }
        pos
    }
    pub(super) fn move_leg(&mut self,u:&Object,q:Vector,stop:f64,bound:f64,options:Vec<Vector>){
        self.step=Step::Move{goal:coordinates(q),stop,exact:false,max:bound,alternatives:options.iter().copied().map(coordinates).collect()};
        self.precise=Some((q,options));self.limits.pressure=u.object_type==15;
        self.limits.sentry=false;self.limits.crush=false;self.limits.attack_move=false;
        if self.purpose==Purpose::Tree{self.purpose=Purpose::Advance}
    }
    pub(super) fn limit(&mut self,u:&Object,end:Vector,moving:bool){
        self.limits.attack_move=false;
        if matches!(self.step,Step::Move{..})&&!self.limits.crush&&u.object_type==15{self.limits.pressure=true;}
        if !matches!(self.step,Step::Attack)||self.purpose==Purpose::Tree||self.limits.sentry{return}
        if self.limits.contact{self.stationary=false;return}
        if moving{self.move_leg(u,end,0.,0.,vec![])}
        else if u.object_type==15{self.limits.sentry=true}else{self.stationary=true}
    }
}
impl Protection{
    pub(super) fn reset(&mut self,v:&View<'_>,ctx:&contact::Awareness){
        // Priority passes may change the controlled set within a frame.
        // Keep an absent batch member, but forget a released or replaced unit.
        let active=|&p:&Ptr|v.snap.index.get(&p).copied().filter(|o|live(o)&&ctx.owners.contains(&o.pointer_house)&&!ctx.excluded.contains(&p)&&role(v,o)!="NONE");
        self.plans.retain(|p,r|active(p).is_some_and(|o|r.identity==(o.unique_id,o.pointer_house)));
        self.missed.retain(|p,m|active(p).is_some_and(|o|o.unique_id==m.0&&v.f.saturating_sub(m.3)<=180));
        if self.frame==Some(v.f){return}
        self.frame=Some(v.f);self.reserved.clear();self.urgent.clear();
        self.failed.retain(|&(p,uid,owner),rows|{
            rows.retain(|_,f|v.f.saturating_sub(*f)<180);
            !rows.is_empty()&&v.snap.index.get(&p).is_some_and(|o|(o.unique_id,o.pointer_house)==(uid,owner))
        });
        self.bad.retain(|p,(k,rows)|{
            rows.retain(|_,f|v.f.saturating_sub(*f)<180);
            !rows.is_empty()&&active(p).is_some_and(|o|(o.unique_id,o.pointer_house)==(k.0,k.1))
        });
    }
    pub(super) fn reject_circle(&mut self,f:u32,u:&Object,q:Vector){
        self.failed.entry(key(u)).or_default().insert(cell(q),f);self.plans.remove(&u.pointer_self);
    }
    pub(super) fn miss(&mut self,f:u32,u:&Object,t:Key){
        self.missed.insert(u.pointer_self,(u.unique_id,t,raw(u),f));
    }
    pub(super) fn rejection(&mut self,f:u32,u:&Object,t:Key,q:Vector){
        let identity=(u.unique_id,u.pointer_house,t);
        let entry=self.bad.entry(u.pointer_self).or_default();
        if entry.0!=identity{*entry=(identity,Default::default());}
        entry.1.insert(cell(q),f);
    }
    pub(super) fn correct(&self,v:&View,owners:&[Ptr],out:&mut Actions)->bool{
        let mut slots=HashSet::new();let mut changed=false;
        for (&p,a)in out.iter_mut(){
            if a.safety||a.limits.egress||a.target==0{continue}
            let u=v.snap.index[&p];let pos=vector(raw(u));
            let tree=a.purpose==Purpose::Tree||a.tree_leg().is_some();
            let identity=a.approach_identity(v);
            let target=if tree{
                let Some(t)=v.w.tree_objects.iter().find(|t|(t.pointer,t.unique_id)==identity)else{continue};(t.x,t.y)
            }else if let Some(t)=enemy(v,a.target){raw(t)}else{continue};
            let failed=self.bad.get(&p).filter(|e|e.0==(u.unique_id,u.pointer_house,identity));
            let rejected=|q|failed.is_some_and(|e|e.1.get(&q).is_some_and(|&f|v.f.saturating_sub(f)<180));
            let blocked=a.goal().is_some_and(|g|rejected(cell(g)));
            let short=!tree&&a.stop()>0.&&length(pos,a.end(v,u,owners))<=1.&&!v.in_range(u,v.snap.index[&a.target]);
            let miss=self.missed.get(&p).is_some_and(|&(uid,t,q,f)|v.f.saturating_sub(f)<=180&&uid==u.unique_id&&t==identity&&
                gap(raw(u),q)<1.&&(matches!(a.step,Step::Attack)||a.limits.sentry||a.stop()>0.));
            if !blocked&&!short&&!miss{continue}
            let cost=Cost::new(v,u,&[],self);
            if !cost.clear(pos){continue}
            let mut occupied:HashSet<_>=v.snap.s.objects.iter().filter(|o|o.pointer_self!=p&&live(o)&&o.object_type!=6&&o.movement_domain==u.movement_domain&&
                v.snap.s.houses.iter().any(|h|h.self_==o.pointer_house&&!matches!(h.name.as_str(),"Neutral"|"Special"))).map(|o|point(o)).collect();
            occupied.extend(&slots);
            let distance=d(pos,target);let desired=escort::toward(pos,vector(target),1.5f64.min(distance));
            let (x,y)=point(u);let mut list=vec![];
            for i in x-3..=x+3{for j in y-3..=y+3{
                let q=(i,j);let b=at_cell(q);let step=length(pos,b);
                if occupied.contains(&q)||rejected(q)||step<=0.75||step>3.||d(b,target)>distance+if blocked{1.5}else{-0.5}||
                    !march::direct_to(v,u,b,None)||!cost.rad_safe(pos,b,false){continue}
                list.push((length(b,desired).to_bits(),d(b,target).to_bits(),q));
            }}
            let goal=list.into_iter().min().map_or(desired,|(_,_,q)|{slots.insert(q);at_cell(q)});
            let (exact,max,alts)=match &a.step{Step::Move{exact,max,alternatives,..}=>(*exact,*max,alternatives.clone()),_=>(false,0.,vec![])};
            let options=a.precise.as_ref().map(|x|x.1.clone()).unwrap_or_else(||alts.iter().copied().map(vector).collect());
            if tree{a.limits.tree_leg=Some(identity);}
            a.move_leg(u,goal,0.,max,options);
            if let Step::Move{exact:precise,..}=&mut a.step{*precise=exact;}
            a.stationary=false;a.limits.rerouted=true;a.tower_safe=false;a.limits.permit.clear();changed=true;
        }
        changed
    }
}

impl Protection{
    fn issue(&mut self,v:&View,u:&Object,source:&Action,cost:&Cost,q:Vector,path:Vec<Vector>,request:Request,escape:bool,target:Ptr)->Action{
        let p=u.pointer_self;let old=self.plans.get(&p);let at=cost.at;
        let amount=old.filter(|o|o.goal==q).map_or(length(q,at)+1.,|o|o.budget);
        let reason=source.reason.clone()+if escape{":radiation escape"}else{":radiation detour"};
        let mut a=Action::direct(Purpose::Advance,Step::Hold,target,&reason);a.squad=source.squad;
        a.safety=source.safety||escape;
        if !a.safety&&target==source.target{a.budget=source.budget}
        let l=&mut a.limits;l.radiation=true;l.escape=escape;l.permit=source.limits.permit.clone();l.rerouted=true;
        a.tower_safe=true;l.cost=Some(cost.segment(at,q));self.reserved.insert(cell(q));
        let points:Vec<_>=path.iter().copied().filter(|&b|length(at,b)>0.7&&length(at,b)<length(at,q)-0.5).collect();
        let options=points.iter().step_by((points.len()/4).max(1)).rev().copied()
            .filter(|&b|cost.leg(v,u,&[b],f64::INFINITY,|_|true).is_some()).take(4).collect();
        a.move_leg(u,q,0.,amount,options);
        let (pos,progress)=old.filter(|o|gap(o.pos,raw(u))<0.25).map_or((raw(u),v.f),|o|(o.pos,o.progress));
        self.plans.insert(p,Plan{identity:(u.unique_id,u.pointer_house),request,goal:q,path,budget:amount,pos,progress,escape,target,circles:cost.circles.clone()});
        a
    }
    fn protect<'a>(&mut self,v:&View<'a>,u:&'a Object,ctx:&contact::Awareness,watch:&guard::Watch,flank:&breakout::Flank,a:&mut Action,cost:Cost){
        if a.limits.egress{return}
        let p=u.pointer_self;let at=cost.at;
        let inside=!cost.clear(at);let permit=&a.limits.permit;
        let mut end=a.end(v,u,&ctx.owners);let mut target=a.target;
        if a.purpose==Purpose::Tree{
            if let Some(t)=v.w.tree_objects.iter().find(|t|t.pointer==a.target){
                let pos=(t.x,t.y);let len=d(at,pos);let advance=(len-(radius(v,u)-0.5).max(0.5)).max(0.);
                if len>0.{end=(at.0+(t.x as f64-at.0)*advance/len,at.1+(t.y as f64-at.1)*advance/len);}
            }
        }
        let moving=length(at,end)>0.6;a.limits.radiation=true;
        if !inside&&(!moving||cost.rad_safe(at,end,false)&&
            (march::direct_to(v,u,end,None)||a.dock_path(v,u,end))&&(!a.limits.rerouted||cost.defended(at,end,permit))){
            let keep=self.plans.get(&p).is_some_and(|o|moving&&a.limits.rerouted&&a.goal()==Some(o.goal)&&a.target==o.target&&o.circles==cost.circles);
            if !keep{self.plans.remove(&p);}
            a.limit(u,end,moving);
            if a.purpose==Purpose::Tree{
                if moving{
                    a.limits.tree_leg=Some(a.identity(v));
                    a.move_leg(u,end,0.,0.,vec![])
                }else{a.stationary=true}
            }
            return
        }
        let escape=flank.escapes.get(&p).filter(|_|inside);
        if let Some(&to)=escape{
            end=vector(to);a.reason=format!("T1TANK:turn direction {to:?}");
        }
        let request=(if a.purpose==Purpose::Tree{(0,0)}else{a.identity(v)},a.reason.clone(),end);
        if let Some(old)=self.plans.get(&p).filter(|o|o.request.0==request.0&&o.request.1==request.1&&length(o.request.2,end)<4.&&
            o.circles==cost.circles&&o.escape==inside&&(v.f.saturating_sub(o.progress)as f64)<number_setting(v,"OrderRefreshFrames",90.)&&
            length(at,o.goal)>1.&&cost.leg(v,u,&[o.goal],f64::INFINITY,|_|true).is_some()){
            let old_target=if v.snap.index.contains_key(&old.target){old.target}else{0};
            *a=self.issue(v,u,a,&cost,old.goal,old.path.clone(),request,inside,old_target);return
        }
        if escape.is_some(){
            let better=|b|cost.risk(b)<cost.risk(at)&&cost.rad_safe(at,b,false)&&cost.defended(at,b,permit);
            let direct=better(end)&&march::direct_to(v,u,end,None);
            let plan=if direct{Some(vec![end])}else{cost.route(v,u,end,None,false,true,false,&self.reserved)};
            if let Some(path)=plan{
                if let Some(goal)=if direct{Some(end)}else{cost.leg(v,u,&path,f64::INFINITY,better)}{
                    *a=self.issue(v,u,a,&cost,goal,path,request,true,0);return
                }
            }
        }
        let mut goals=None;
        let kind=march::domain(v,u);
        if let Some(q)=a.goal().filter(|_|!inside&&a.stop()>0.&&!march::allowed(v,cell(end),kind)){
            let (x,y)=cell(q);let r=(a.stop()+1.).ceil()as i32;
            let mut set=HashSet::new();
            for i in x-r..=x+r{for j in y-r..=y+r{
                let k=(i,j);let b=at_cell(k);
                if march::allowed(v,k,kind)&&length(b,q)<=a.stop()&&cost.clear(b){set.insert(k);}
            }}
            goals=Some(set);
        }
        let mut route=cost.route(v,u,end,goals.as_ref(),inside,inside,false,&self.reserved);
        if !inside&&route.is_none()&&!a.safety{
            let initial=enemy(v,target);
            let home=watch.defenders.contains(&p);
            let reach=number_setting(v,"EncounterRadius",12.)+radius(v,u);
            let mut others:Vec<_>=v.enemy.iter().copied().filter(|o|o.pointer_self!=target&&(!home||watch.actual.contains(&o.pointer_self))&&
                d(at,raw(o))<=reach).collect();
            others.sort_by_key(|o|d(at,raw(o)).to_bits());
            for t in initial.into_iter().chain(others.into_iter().take(6)){
                route=cost.firing(v,u,t,permit,&self.reserved);
                if route.is_some(){target=t.pointer_self;break}
            }
        }
        if route.is_none()&&!inside{route=cost.route(v,u,end,goals.as_ref(),false,true,false,&self.reserved);}
        if let Some(path)=route{
            if let Some(q)=cost.leg(v,u,&path,f64::INFINITY,|_|true){
                *a=self.issue(v,u,a,&cost,q,path,request,inside,target);return
            }
        }
        if inside&&a.safety&&moving&&march::direct_to(v,u,end,None)&&cost.risk(end)<cost.risk(at)&&cost.rad_safe(at,end,true){
            a.limits.escape=true;a.limit(u,end,true);return
        }
        let targets:Vec<_>=v.enemy.iter().copied().filter(|t|v.in_range(u,t)).collect();
        let shot=contact::best(v,u,&targets,"",f64::INFINITY,true,true,None);
        let mut replacement=Action::direct(Purpose::Fire,if shot.is_some(){Step::Attack}else{Step::Hold},shot.map_or(0,|t|t.pointer_self),
            &format!("{}:radiation perimeter",a.reason));
        replacement.limits.radiation=true;replacement.limits.sentry=u.object_type==15;replacement.stationary=shot.is_some();
        replacement.safety=inside||a.safety;replacement.squad=a.squad;
        *a=replacement;self.plans.remove(&p);
    }
}
impl Director{
    pub(super) fn radiation<'a>(&mut self,v:&View<'a>,available:&[&'a Object],safety_only:bool,out:&mut Actions){
        let state=&mut self.protection;
        state.reset(v,&self.awareness);
        for &u in available{
            let p=u.pointer_self;
            if role(v,u)=="NONE"||self.awareness.excluded.contains(&p){continue}
            if let Some(a)=state.urgent.get_mut(&p){
                if let Some(current)=out.get(&p){a.reason=format!("{}:radiation escape",current.reason.split(":radiation").next().unwrap());}
                out.insert(p,a.clone());continue
            }
            let permit=out.get(&p).map_or(&[][..],|a|&a.limits.permit);
            let cost=Cost::new(v,u,permit,state);
            if cost.exposure.radiation.is_empty(){state.plans.remove(&p);continue}
            let inside=!cost.clear(cost.at);
            if !inside&&(out.get(&p).is_none_or(|a|safety_only&&!a.safety)){continue}
            let a=out.entry(p).or_insert_with(||Action::direct(Purpose::Guard,Step::Hold,0,self.escorts.task(v,u)));
            state.protect(v,u,&self.awareness,&self.watch,&self.flank,a,cost);
        }
    }
    pub(super) fn first_escape<'a>(&mut self,v:&View<'a>,available:&[&'a Object],out:&mut Actions)->Result<()>{
        self.urgent(v,available)?;
        self.radiation(v,available,true,out);
        self.protection.urgent=out.iter().filter(|(_,a)|a.limits.escape).map(|(&p,a)|(p,a.clone())).collect();
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn partial_radiation_pass_forgets_released_units_only(){
    use super::super::tests::replay_setup;
    let Some((mut w,_))=replay_setup()else{return};
    coordination::tests::map(&mut w,false);
    let row=serde_json::json!({"frame":30,"houses":[[1,1,false,0],[2,2,false,0]],"units":[
        [100,1100,1,"HTNK",1,2688,5248,400,900,5,0,false,false],
        [101,1101,1,"HTNK",1,2688,4992,400,900,5,0,false,false],
        [102,1102,2,"DESO",1,7808,5248,150,600,5,0,false,false]]});
    let s=coordination::tests::state(&mut w,&row);
    let intel=crate::special::Intel::default();
    let snap=desolator::tests::fixture(&intel,&w,&s);
    let v=View::build(&snap,&s.houses[0]);
    let mut d=Director::default();d.awareness.owners=vec![1];
    let mut out=Actions::new();
    let units=[snap.index[&100],snap.index[&101]];
    for u in units{
        let a=Action::direct(Purpose::Advance,Step::Move{goal:(13440,5248),stop:0.,max:0.,alternatives:vec![],exact:false},0,"T1TANK:advance");
        out.insert(u.pointer_self,a);
    }
    d.radiation(&v,&units,false,&mut out);
    assert_eq!(d.protection.plans.len(),2);
    for u in units{d.protection.miss(v.f,u,(102,1102));}
    d.radiation(&v,&[],true,&mut Actions::new());
    assert_eq!((d.protection.plans.len(),d.protection.missed.len()),(2,2));
    d.awareness.excluded.insert(101);
    d.radiation(&v,&[],true,&mut Actions::new());
    assert_eq!(d.protection.plans.keys().copied().collect::<Vec<_>>(),vec![100]);
    assert_eq!(d.protection.missed.keys().copied().collect::<Vec<_>>(),vec![100]);
}

#[cfg(test)]
#[test]
fn circle_reservations_last_one_planning_turn_even_if_frame_repeats(){
    use super::super::tests::replay_setup;
    let Some((mut w,_))=replay_setup()else{return};
    coordination::tests::map(&mut w,false);
    let intel=crate::special::Intel::default();
    for reg in ["HTNK","E2"]{
        for fresh in [false,true]{
            let mut d=Director::default();
            for j in 0..3{
                let y=if j==2{5120}else{5248};
                let row=serde_json::json!({"frame":30,"houses":[[1,1,false,0],[2,2,false,0]],"units":[
                    [100,1100,1,reg,1,2688,y,400,900,5,0,false,false],
                    [101,1101,2,"DESO",1,7808,5248,150,600,5,0,false,false]]});
                let s=coordination::tests::state(&mut w,&row);
                let snap=desolator::tests::fixture(&intel,&w,&s);
                let v=View::build(&snap,&s.houses[0]);let u=snap.index[&100];
                if fresh||j==0{d.begin(&v,&[]);}
                d.awareness.owners=vec![1];
                let mut out=Actions::new();
                if j==1{
                    d.awareness.excluded.insert(100);
                    d.radiation(&v,&[],false,&mut out);
                    assert!(d.protection.plans.is_empty());
                    continue
                }
                d.awareness.excluded.clear();
                let mut a=Action::direct(Purpose::Advance,Step::Move{goal:(13440,5248),stop:0.,max:0.,alternatives:vec![],exact:false},0,"T1TANK:advance");
                a.limits.pressure=reg=="E2";out.insert(100,a);
                d.radiation(&v,&[u],false,&mut out);
                let i=&out[&100];
                assert_eq!(i.goal(),Some((7040.,if j==2&&!fresh{8064.}else{2432.})));
                if j==2{assert_eq!(d.protection.plans[&100].budget,if fresh{20.981241202688086}else{21.524375751773793});}
            }
        }
    }
}
