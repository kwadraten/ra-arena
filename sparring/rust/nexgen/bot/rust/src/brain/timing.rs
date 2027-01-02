use super::*;
use super::super::{battle::forecast::Opening,profiles::{Arm},ground::raw,fire::Exposure};
use std::f64::consts::PI;
const INF:f64=f64::INFINITY;
pub(super) type Motion=HashMap<Ptr,(u32,Pos)>;
#[derive(Debug,Clone)]
pub(super) struct Firing{pub cost:f64,pub goal:Pos,pub stop:f64,pub route:Vec<Pos>}
pub(super) fn approach_point(a:Pos,b:Pos,stop:f64)->Vector{
    let n=gap(a,b);let t=if n>0.{(n-stop).max(0.)/n}else{0.};
    (a.0 as f64+(b.0-a.0)as f64*t,a.1 as f64+(b.1-a.1)as f64*t)
}
fn location(u:&Object)->Vector{
    let p=raw(u);(p.0 as f64,p.1 as f64)
}
fn speed(v:&View,u:&Object,at:Vector,motion:&Motion)->f64{
    if u.object_type==6||u.immobilized{return 0.}
    let m=if u.speed_multiplier==0.{1.}else{u.speed_multiplier as f64};
    let rate=number(v.w.catalog.get(v.w.name(u),"Speed")).max(0.)/60.*m.max(0.01);
    if let Some(&(f,p))=motion.get(&u.pointer_self){
        let elapsed=v.f.saturating_sub(f);
        if (1..=60).contains(&elapsed){
            let seen=march::d(at,p)/elapsed as f64;
            if seen>0.01{return (rate*1.5).min((rate*0.5).max(seen))}
        }
    }
    rate
}
fn closing(v:&View,u:&Object,t:&Object,(x,y):Vector,(p,q):Vector,rate:f64,owners:&[Ptr],motion:&Motion,assault:Option<&HashSet<Ptr>>)->f64{
    if rate==0.||owners.contains(&u.pointer_house)&&assault.is_none_or(|a|a.contains(&u.pointer_self)){return rate}
    let dx=p-x;let dy=q-y;
    if let Some(&(f,(a,b)))=motion.get(&u.pointer_self){
        let dt=v.f.saturating_sub(f);
        if (1..=60).contains(&dt){
            let speed=((x-a as f64)*dx+(y-b as f64)*dy)/dx.hypot(dy).max(1.)/256./dt as f64;
            if speed>0.01{return rate.min(speed)}
        }
    }
    // Python's protobuf message accessor yields zero coordinates even for an absent destination.
    // The original closing predicate checks the message, not HasField. Only mirror this here.
    let dest=u.destination.unwrap_or_default();
    if u.current_mission==1&&u.target_object==t.pointer_self||u.current_mission==2&&
        (dest.x as f64-x)*dx+(dest.y as f64-y)*dy>0.{rate}else{0.}
}
fn reach(options:&[Arm])->f64{options.iter().map(|a|a.range).fold(0.,f64::max)}
pub(super) fn permits(w:&World,u:&Object,t:&Object,options:&[Arm],point:Pos)->bool{
    permits_at(w,u,t,options,point,(point.0 as f64,point.1 as f64),location(t))
}
fn permits_at(w:&World,u:&Object,t:&Object,options:&[Arm],point:Pos,at:Vector,to:Vector)->bool{
    let gun=w.catalog.origin(u,w.name(u));
    let origin=if raw(u)==gun{at}else{(gun.0 as f64,gun.1 as f64)};
    let length=super::super::situation::cells(origin,to);
    options.iter().any(|arm|(arm.range<0.||length<=arm.range)&&w.clear_shot(u,point,t,raw(t),arm))
}
// Equal mobile firing profiles may share goals. A route belongs only to
// the exact shooter and target within the current immutable house view.
type GoalKey=(Ptr,Ptr,i32,i32,i32,bool);
type SharedCells=std::sync::Arc<HashSet<Pos>>;
type Shooter=std::sync::Arc<super::super::profiles::Profile>;
type FiringKey=(GoalKey,Pos,Ptr,i32,bool,bool,u64);
#[derive(Default)]
pub(in crate::brain) struct FiringMemo {
    ordinary: HashMap<FiringKey, Vec<(Shooter, Vec<Arm>, SharedCells)>>,
    defended: HashMap<GoalKey, Vec<(Shooter, SharedCells)>>,
    pairs: HashMap<(Ptr, Ptr, bool), Option<Firing>>,
}
#[cfg(test)]
impl FiringMemo {
    pub(in crate::brain) fn counts(v: &View) -> (usize, usize) {
        v.firing.borrow().as_ref().map_or((0, 0), |m| {
            (m.defended.values().map(Vec::len).sum(), m.pairs.len())
        })
    }
}
fn canonical(v: &View, o: &Object) -> bool {
    v.snap.index.get(&o.pointer_self).is_some_and(|&base| std::ptr::eq(base, o))
}
fn firing_cells(v:&View,u:&Object,t:&Object,options:&[Arm],stop:f64,memo:&mut FiringMemo)->SharedCells{
    let w=v.w;let target=raw(t);let kind=march::domain(v,u);
    let collect=||{
        let mut goals=HashSet::new();
        for r in [stop,(stop*0.65).max(0.5),(stop*0.3).max(0.5)]{
            for i in 0..24{
                let a=i as f64*PI/12.;
                let p=((target.0 as f64/256.+a.cos()*r)as i32,(target.1 as f64/256.+a.sin()*r)as i32);
                if march::allowed(v,p,kind)&&permits(w,u,t,options,mid(p)){goals.insert(p);}
            }
        }
        SharedCells::new(goals)
    };
    if u.object_type==6||w.catalog.origin(u,w.name(u))!=raw(u){return collect()}
    let Some(profile)=w.profile(u)else{return collect()};
    let base=(t.pointer_self,u.pointer_house,kind,super::super::fire::target_domain(u),u.object_type as i32,u.on_bridge);
    let key=(base,target,t.pointer_house,super::super::fire::target_domain(t),t.on_bridge,u.deployed,stop.to_bits());
    let bucket=memo.ordinary.entry(key).or_default();
    for (prior,arms,cells)in bucket.iter(){
        if (Shooter::ptr_eq(prior,&profile)||prior==&profile)&&arms.as_slice()==options{return cells.clone()}
    }
    let cells=collect();
    bucket.push((profile,options.to_vec(),cells.clone()));
    cells
}
fn ordinary(v:&View,u:&Object,t:&Object,options:&[Arm],memo:&mut FiringMemo)->Option<Firing>{
    let w=v.w;let pos=raw(u);let target=raw(t);
    if permits(w,u,t,options,pos){return Some(Firing{cost:0.,goal:pos,stop:0.,route:vec![]})}
    let r=reach(options);if r<=0.{return None}
    let stop=(r-0.5).max(0.5);
    if options.iter().any(|a|w.clear_shot(u,pos,t,target,a)){
        let cost=march::distance(v,u,target,stop,INF);
        if cost.is_finite(){return Some(Firing{cost,goal:target,stop,route:vec![]})}
    }
    let goals=firing_cells(v,u,t,options,stop,memo);
    let (cost,p)=march::nearest(v,u,goals.iter().copied(),INF)?;
    Some(Firing{cost,goal:mid(p),stop:0.5,route:vec![]})
}
pub(super) fn firing(v:&View,u:&Object,t:&Object,owners:&[Ptr])->Option<Firing>{
    // Projected objects retain their IDs when moved or deployed. Never let
    // them read or populate a real pair's result. Owners affect only whether
    // the shooter's route must avoid hostile batteries.
    let real = canonical(v, u) && canonical(v, t);
    let ours = owners.contains(&u.pointer_house);
    let key = (u.pointer_self, t.pointer_self, ours);
    let mut slot = v.firing.borrow_mut();
    let memo = slot.get_or_insert_with(Default::default);
    if real {
        if let Some(result) = memo.pairs.get(&key) { return result.clone() }
    }
    let result = plan_firing(v, u, t, ours, real, memo);
    // Bound retained routes in mass battles. A full cache changes only
    // the amount of work. Negative results are reusable too.
    if real && memo.pairs.len() < 1024 && result.as_ref().is_none_or(|r| r.route.len() <= 512) {
        memo.pairs.insert(key, result.clone());
    }
    result
}
fn plan_firing(v:&View,u:&Object,t:&Object,ours:bool,real:bool,memo:&mut FiringMemo)->Option<Firing>{
    let w=v.w;let options=v.eligible(u,t);let mut r=ordinary(v,u,t,&options,memo)?;
    if !ours{return Some(r)}
    let exposure=Exposure::new(v,u);if !exposure.defended(){return Some(r)}
    let a=raw(u);let end=approach_point(a,r.goal,r.stop);
    let point=(end.0 as i32,end.1 as i32);
    if exposure.clear(end)&&exposure.segment(a,point)&&march::direct_to(v,u,end,None){r.route.push(point);return Some(r)}
    let (x,y)=super::point(t);let reach=reach(&options);let bound=(reach+1.).ceil()as i32;
    let kind=march::domain(v,u);
    let collect=||{
        let mut cells=HashSet::new();
        for i in x-bound..=x+bound{for j in y-bound..=y+bound{
            let p=(i,j);let q=mid(p);
            if march::allowed(v,p,kind)&&permits(w,u,t,&options,q)&&exposure.clear((q.0 as f64,q.1 as f64)){cells.insert(p);}
        }}
        SharedCells::new(cells)
    };
    let cacheable=u.object_type!=6&&real&&w.catalog.origin(u,w.name(u))==a;
    let shooter=cacheable.then(||w.profile(u)).flatten().filter(|p|p.reg==w.name(u));
    let goals=if let Some(profile)=shooter{
        let key=(t.pointer_self,u.pointer_house,kind,super::super::fire::target_domain(u),u.object_type as i32,u.on_bridge);
        let entries=memo.defended.entry(key).or_default();
        if let Some((_,cells))=entries.iter().find(|(prior,_)|Shooter::ptr_eq(prior,&profile)||prior==&profile){
            cells.clone()
        }else{
            let cells=collect();
            entries.push((profile,cells.clone()));
            cells
        }
    }else{collect()};
    let max=(r.cost.max(4.)*number_setting(v,"DetourRatio",2.)).min(r.cost+number_setting(v,"DetourExtra",40.));
    if !goals.is_empty(){
        if let Some(path)=march::firing_route(v,u,raw(t),reach,Some(&goals),Some(&exposure),max){
            if let Some(&last)=path.last(){
                let cost=super::super::profiles::compensated(std::iter::once(&a).chain(path.iter()).zip(&path).map(|(&a,&b)|gap(a,b)));
                return Some(Firing{cost,goal:last,stop:0.,route:path})
            }
        }
    }
    if let Some(mut path)=march::firing_route(v,u,r.goal,r.stop,None,None,INF){
        if path.last().is_none_or(|&p|march::d(end,p)>0.01){path.push(point)}
        r.route=path
    }else{
        let n=(march::d(end,a)*4.).ceil().max(1.)as usize;
        r.route=(0..=n).map(|i|((a.0 as f64+(end.0-a.0 as f64)*i as f64/n as f64)as i32,
            (a.1 as f64+(end.1-a.1 as f64)*i as f64/n as f64)as i32)).collect();
    }
    Some(r)
}

type Directed=(Ptr,Option<(u32,Pos)>,u64,bool);
#[derive(Default)]
pub(in crate::brain) struct OpeningMemo{
    owners:Vec<Ptr>,pairs:HashMap<(Directed,Directed),Option<(f64,bool)>>,
    #[cfg(test)] hits:usize,
}
// Only canonical pairs admit this shortcut. Distances for ordinary routes
// start at the cell center. Tower-safe routes start at the actual position.
fn over_firing_budget(u:&Object,t:&Object,canonical:bool,lower:f64,reach:f64,limit:f64,unlimited:bool)->bool{
    canonical&&u.object_type!=6&&!unlimited&&u.coordinates.is_some()&&t.coordinates.is_some()&&
    limit.is_finite()&&limit>=0.&&reach.is_finite()&&lower.is_finite()&&
    lower>limit+1e-7&&gap(mid(point(u)),raw(t))-reach>limit+1e-7
}

#[cfg(test)]
#[test]
fn opening27_budget_requires_both_origins(){
    let mut u=Object{object_type:1,coordinates:Some(ground::xy((2688,5248))),..Default::default()};
    let mut t=Object{object_type:1,coordinates:Some(ground::xy((7808,5248))),..Default::default()};
    let over=|u:&Object,t:&Object,canonical,r:f64,n,unlimited|
        over_firing_budget(u,t,canonical,(gap(raw(u),raw(t))-r).max(0.),r,n,unlimited);
    assert!(over(&u,&t,true,6.,13.,false));
    assert!(!over(&u,&t,true,6.,14.,false));
    assert!(!over(&u,&t,true,6.,14.-1e-8,false));
    u.coordinates=Some(ground::xy((2560,5248)));t.coordinates=Some(ground::xy((7680,5248)));
    assert!(!over(&u,&t,true,6.,13.75,false));
    assert!(over(&u,&t,true,6.,13.,false));
    assert!(over(&u,&t,true,0.,1.,false));
    assert!(!over(&u,&t,false,0.,1.,false));
    assert!(!over(&u,&t,true,0.,1.,true));
    for (reach,limit)in [(INF,1.),(0.,INF),(f64::NAN,1.),(0.,f64::NAN),(0.,-1.)]{
        assert!(!over(&u,&t,true,reach,limit,false));
    }
    u.object_type=6;
    assert!(!over(&u,&t,true,0.,1.,false));
    u.object_type=1;u.coordinates=None;
    assert!(!over(&u,&t,true,0.,1.,false));
}


// This cache is tied to an immutable View. New commands, projected copies,
// other houses and any change of snapshot must never inherit a contact time.
pub(super) fn projection(v:&View,teams:[&[&Object];2],owners:&[Ptr],motion:&Motion,assault:Option<&HashSet<Ptr>>)->Opening{
    projection_at(v,teams,owners,motion,assault,location,true)
}
// A projected copy keeps its cell and identity, but motion, closing speed
// and distance to range use its exact position inside the cell.
pub(super) fn projection_at(v:&View,teams:[&[&Object];2],owners:&[Ptr],motion:&Motion,
    assault:Option<&HashSet<Ptr>>,position:impl Fn(&Object)->Vector,immutable:bool)->Opening{
    let w=v.w;
    let rates:HashMap<_,_>=teams.iter().flat_map(|a|a.iter()).map(|u|(u.pointer_self,speed(v,u,position(u),motion))).collect();
    let limit=number_setting(v,"EncounterRadius",12.)+number_setting(v,"ReinforcementRadius",12.);
    let mut cache=v.opening_pairs.borrow_mut();
    if cache.owners!=owners{cache.owners=owners.to_vec();cache.pairs.clear();}
    let tag=|u:&Object|{
        if !immutable||position(u)!=location(u){return None}
        let p=u.pointer_self;
        canonical(v,u).then(||(p,motion.get(&p).copied(),rates[&p].to_bits(),assault.is_none_or(|a|a.contains(&p))))
    };
    let mut r=Opening::default();
    for side in 0..2{for &u in teams[side]{for &t in teams[1-side]{
        let key=(u.pointer_self,t.pointer_self);
        let pair=tag(u).zip(tag(t));
        let value=if let Some(cached)=pair.and_then(|key|cache.pairs.get(&key).copied()){
            #[cfg(test)] {cache.hits+=1;}
            cached
        }else{
          let found=(||{
        let options=v.eligible(u,t);if options.is_empty(){return None}
        let a=position(u);let b=position(t);
        if permits_at(w,u,t,&options,raw(u),a,b){
            return Some((0.,matches!(u.current_mission,1|2|5|13)&&u.target_object==t.pointer_self))
        }
        let distance=reach(&options);let lower=(super::super::situation::cells(a,b)-distance).max(0.);
        let x=closing(v,u,t,a,b,rates[&key.0],owners,motion,assault);
        let y=closing(v,t,u,b,a,rates[&key.1],owners,motion,assault);
        let mut cost=INF;let mut speed=0.;
        if options.iter().any(|a0|w.clear_shot(u,raw(u),t,raw(t),a0)){
            for (o,from,goal,rate)in [(u,a,b,x),(t,b,a,y)]{
                if rate==0.{continue}
                let path=march::distance_from(v,o,from,goal,distance,limit);
                if path.is_finite(){cost=cost.min(path.max(lower));speed+=rate;}
            }
        }else if x>0.&&!over_firing_budget(u,t,pair.is_some(),lower,distance,limit,options.iter().any(|a|a.range<0.)){
            if let Some(p)=firing(v,u,t,owners).filter(|p|p.cost<=limit){cost=p.cost.max(lower);speed=x}
        }
        Some((if speed>0.{cost/speed}else{INF},false))
          })();
          if let Some(key)=pair.filter(|_|cache.pairs.len()<65536){cache.pairs.insert(key,found);}
          found
        };
        if let Some((time,aim))=value{
            r.at.insert(key,time);if aim{r.aims.insert(key,1.75);}
        }
    }}}
    r
}

#[cfg(test)]
mod checks{
    use super::*;
    use super::super::tests::{march_data,replay_setup};
    use prost::Message;
    use serde_json::{from_value,Value};
    #[test]
    fn opening_clock(){
        let Some((world,dir))=replay_setup()else{return};
        let mut errors=vec![];let mut tally=[0;5];
        let mut text=String::new();use std::io::Read;
        let file=std::fs::File::open(dir.join("timeline.json.gz")).unwrap();
        flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
        let rows:Vec<Value>=serde_json::from_str(&text.replace(",Infinity]",",\"Infinity\"]")).unwrap();
        for (i,r)in rows.into_iter().enumerate(){
            let f=r["f"].as_u64().unwrap();
            let state=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
            let intel=crate::special::Intel::default();
            let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
            let h=state.houses.iter().find(|a|a.array_index==1).unwrap();let v=View::build(&snap,h);
            let units=|k:&str|from_value::<Vec<Ptr>>(r[k].clone()).unwrap().into_iter().map(|p|snap.index[&p]).collect::<Vec<_>>();
            let motion:Motion=from_value::<Vec<(Ptr,u32,i32,i32)>>(r["motion"].clone()).unwrap().into_iter().map(|(p,t,x,y)|(p,(t,(x,y)))).collect();
            let attacking=from_value::<Option<HashSet<Ptr>>>(r["assault"].clone()).unwrap();
            let ours=units("ours");let foes=units("foes");
            let proj=|v:&View,m:&Motion,a|projection(v,[&ours,&foes],&[h.self_],m,a);
            let actual=proj(&v,&motion,attacking.as_ref());
            let next=proj(&v,&motion,attacking.as_ref());
            assert_eq!(actual.at,next.at);assert_eq!(actual.aims,next.aims);
            assert_eq!(v.opening_pairs.borrow().hits,2*ours.len()*foes.len());
            if i==0{
                let hits=v.opening_pairs.borrow().hits;
                let check=|scene:&View,immutable|projection_at(scene,[&ours,&foes],&[h.self_],
                    &motion,attacking.as_ref(),|u|{let(x,y)=location(u);(x+0.25,y)},immutable);
                let warm=check(&v,true);
                let cold=check(&View::build(&snap,h),false);
                assert_eq!(warm.at,cold.at);assert_eq!(warm.aims,cold.aims);
                assert_eq!(v.opening_pairs.borrow().hits,hits);
                let live=projection_at(&v,[&ours,&foes],&[h.self_],&motion,attacking.as_ref(),location,false);
                assert_eq!(live.at,actual.at);assert_eq!(live.aims,actual.aims);
                assert_eq!(v.opening_pairs.borrow().hits,hits);
            }

            let mut alternate=motion.clone();
            if let Some(u)=ours.first(){alternate.insert(u.pointer_self,(v.f.saturating_sub(2),(raw(u).0+180,raw(u).1)));}
            let force=HashSet::new();
            let shifted=proj(&v,&alternate,Some(&force));
            let fresh=proj(&View::build(&snap,h),&alternate,Some(&force));
            assert_eq!(shifted.at,fresh.at);assert_eq!(shifted.aims,fresh.aims);
            if let Some(u)=ours.first(){
                let mut copy=(*u).clone();copy.coordinates=Some(ground::xy((raw(u).0+512,raw(u).1)));
                let k=v.opening_pairs.borrow().hits;
                let p=projection(&v,[&[&copy],&foes],&[h.self_],&motion,None);
                assert_eq!(v.opening_pairs.borrow().hits,k);
                let b=projection(&View::build(&snap,h),[&[&copy],&foes],&[h.self_],&motion,None);
                assert_eq!(p.at,b.at);
            }
            let aims=from_value::<Vec<((u32,u32),f64)>>(r["aim"].clone()).unwrap().into_iter().collect::<HashMap<_,_>>();
            if aims!=actual.aims{errors.push(format!("{i} {f} aims {aims:?} vs {:?}",actual.aims));}
            let pairs=from_value::<Vec<((u32,u32),Value)>>(r["ready"].clone()).unwrap();
            tally[0]+=1;tally[1]+=pairs.len();tally[2]+=aims.len();
            if actual.at.len()!=pairs.len(){errors.push(format!("{i} {f} count {} vs {}",actual.at.len(),pairs.len()))}
            for (key,x)in pairs{
                let t=x.as_f64().unwrap_or(INF);if t.is_infinite(){tally[3]+=1}
                let a=actual.at.get(&key).copied().unwrap_or(-1.);
                if a!=t&&((a-t).abs()>1e-10||a.is_nan()){
                    errors.push(format!("{i} {f} {} {} {key:?} {a} vs {t}",world.name(snap.index[&key.0]),world.name(snap.index[&key.1])));
                }
            }
        }
        for row in march_data(&dir,"firing"){
            let (f,p,q,cost,goal,stop)=from_value::<(u32,u32,u32,Option<f64>,Option<Pos>,f64)>(row).unwrap();
            let state=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
            let intel=crate::special::Intel::default();
            let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
            let h=state.houses.iter().find(|a|a.array_index==1).unwrap();let v=View::build(&snap,h);
            let result=firing(&v,snap.index[&p],snap.index[&q],&[h.self_]);
            if result.as_ref().map(|a|a.goal)!=goal||result.as_ref().is_some_and(|a|a.stop!=stop||(a.cost-cost.unwrap_or(INF)).abs()>1e-10){
                errors.push(format!("{f} firing {p}/{q} {result:?} vs {cost:?} {goal:?} {stop}"));
            }
            tally[4]+=1;
        }
        println!("calls, pairs, aims, infinite, positions {tally:?}, {} discrepancies",errors.len());
        for e in errors.iter().take(25){println!("{e}")}
        assert_eq!(errors.len(),0);assert_eq!(tally[1],13025);assert_eq!(tally[4],60)
    }
}
