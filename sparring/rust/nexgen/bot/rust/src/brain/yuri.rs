use super::*;
use withdraw::vector;
use crate::brain::fire::{nearest,target_domain};
use std::f64::consts::PI;

fn station(t:&Object,why:&str)->Action{
    let mut action=Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,why);
    action.stationary=true;
    action
}
fn reposition<'a>(v:&View<'a>,u:&'a Object,goal:Vector,stop:f64,target:Ptr,why:&str)->Action{
    let dist=d(goal,raw(u));
    if dist<=stop.max(0.6){return Action::direct(Purpose::Fire,Step::Hold,0,why)}
    let mut a=escort::moving(u,goal,target,why);
    if let Step::Move{stop:s,..}=&mut a.step{*s=stop}
    let risk=Exposure::new(v,u);
    if risk.defended(){
        let end=if stop>0.{escort::toward(goal,vector(raw(u)),stop.min(dist))}else{goal};
        a.tower_safe=risk.to_point(raw(u),end)
    }
    a
}
fn reserved(a:&Action)->bool{
    a.safety||a.limits.egress||a.limits.sentry||a.limits.pressure||a.limits.toggle.is_some()||a.purpose==Purpose::Tree
}
fn can_shoot(v:&View,u:&Object,t:&Object)->bool{!contact::arms(v,u,t,true).is_empty()}

// This pass comes after tank assignment. Do not give generic escorts a
// magnetron's stand-off, or a fresh combat order to a unit leaving its factory.
pub(super) fn magnetrons<'a>(v:&View<'a>,tanks:&[&'a Object],out:&mut Actions){
    for &u in tanks{
        if role(v,u)!="YURITANK"||!fire::magnetic(v.w,u){continue}
        let Some(a)=out.get_mut(&u.pointer_self)else{continue};
        // A defender can already have sent this move in the early pass.
        // It has no target pointer, so selecting again could reverse course
        // relative to a different tank within the very same decision.
        if a.reason=="YURITANK:magnetron reverse"{continue}
        if reserved(a)||a.limits.crush||!matches!(a.step,Step::Attack|Step::Move{..}){continue}
        // A parked plane can depart before a generic building order ends.
        // The real magnetic weapon must be able to fire from this position.
        let plane=v.enemy.iter().copied().filter(|t|t.object_type==2 && !t.airborne &&
            target_domain(t)==1 && contact::arms(v,u,t,true).iter().any(|a|
                a.kind==crate::brain::profiles::Effect::Magnetic && gap(raw(u),raw(t))<=a.range))
            .min_by_key(|t|gap(raw(u),raw(t)).to_bits());
        let Some(t)=plane.or_else(||enemy(v,a.target).filter(|&t|can_shoot(v,u,t))).or_else(||{
            let pool=v.enemy.iter().copied().filter(|t|t.object_type!=6).collect::<Vec<_>>();
            contact::best(v,u,&pool,"",radius(v,u)+1.,true,false,None)
        })else{continue};
        let reach=if t.object_type==1 {
            contact::arms(v,u,t,true).iter().filter(|a|a.kind==Effect::Magnetic).map(|a|a.range).fold(0.,f64::max)
        }else{contact::reach(v,u,t,false)};
        let dist=gap(raw(u),raw(t));
        if reach<=0.||dist>reach+1.{continue}
        if t.object_type==1&&dist<reach-2.{
            let desired=escort::toward(vector(raw(t)),vector(raw(u)),reach-1.);
            let q=withdraw::safe_point(v,u,desired,&[],0.,f64::INFINITY);
            let after=d(q,raw(t));
            if dist+0.75<after&&after<=reach&&march::direct_to(v,u,q,None){
                *a=reposition(v,u,q,0.,0,"YURITANK:magnetron reverse");
                a.limits.attack_move=matches!(a.step,Step::Move{..});
                continue
            }
        }
        if v.in_range(u,t){*a=station(t,"YURITANK:magnetron stationary");}
    }
}

pub(super) fn range_point<'a>(v:&View<'a>,u:&'a Object,t:&Object,reach:f64,flank:bool)->Option<Vector>{
    let (x,y)=raw(u);let (tx,ty)=raw(t);
    let angle=((y-ty)as f64).atan2((x-tx)as f64);
    let turns=if flank{[2,-2,3,-3,1,-1,0]}else{[0,1,-1,2,-2,3,-3]};
    let risk=Exposure::new(v,u);
    for turn in turns{
        let a=angle+(turn as f64)*PI/12.;
        for inset in [0.18,0.65,1.1]{
            let r=(reach-inset)*256.;
            let q=(((tx as f64+r*a.cos())/256.).floor()*256.+128.,((ty as f64+r*a.sin())/256.).floor()*256.+128.);
            let dist=d(q,(tx,ty));
            if dist<reach-1.2||dist>reach||d(q,(x,y))<0.7||!march::direct_to(v,u,q,None){continue}
            if !risk.defended()||risk.to_point((x,y),q){return Some(q)}
        }
    }
    None
}
fn mind<'a>(v:&View<'a>,u:&'a Object,a:&mut Action){
    let reach=radius(v,u);
    if reach<=0.{return}
    let near=v.enemy.iter().copied().filter(|t|t.object_type!=6).filter_map(|t|{
        let d=gap(raw(u),raw(t));
        (d<=reach+7.&&can_shoot(v,u,t)).then_some((d,t))
    }).collect::<Vec<_>>();
    let Some(&(dist,t))=near.iter().min_by_key(|(d,t)|(d.to_bits(),t.pointer_self))else{return};
    let inside=near.iter().filter_map(|&(d,t)|(d<=reach&&v.in_range(u,t)).then_some(t)).collect::<Vec<_>>();
    let aim=contact::best(v,u,&inside,"",f64::INFINITY,true,false,None).unwrap_or(t);
    let reach=contact::reach(v,u,t,false);
    if dist>=reach-1.&&dist<=reach&&!inside.is_empty(){
        *a=station(aim,"YURITANK:mind control edge");return
    }
    if dist>reach{
        if a.step==Step::Hold{return}
        if a.target!=t.pointer_self&&a.goal().is_some_and(|q|nearest(vector(raw(u)),q,vector(raw(t)))>reach){return}
    }
    if let Some(q)=range_point(v,u,t,reach,false).filter(|&q|dist>=reach||d(q,raw(t))>dist+0.35){
        *a=reposition(v,u,q,0.,aim.pointer_self,"YURITANK:mind control range");
    }else if !inside.is_empty(){
        *a=station(aim,"YURITANK:mind control blocked");
    }else if a.step==Step::Attack&&a.target==t.pointer_self{
        *a=reposition(v,u,vector(raw(t)),(reach-0.4).max(1.),t.pointer_self,"YURITANK:mind control approach");
    }
}
fn gattling<'a>(v:&View<'a>,u:&'a Object,a:&mut Action,air:&[&Object]){
    let reach=v.w.profile(u).map_or(0.,|p|p.weapons.iter().filter(|w|w.aa).map(|w|w.range).fold(0.,f64::max));
    if reach<=0.{return}
    let Some(t)=air.iter().copied().filter(|t|gap(raw(t),raw(u))<=reach+4.&&can_shoot(v,u,t))
        .min_by_key(|t|(!v.in_range(u,t),u.target_object!=t.pointer_self,gap(raw(u),raw(t)).to_bits(),t.pointer_self))else{return};
    let reach=contact::reach(v,u,t,false);
    let inside=v.in_range(u,t);
    if inside&&!a.limits.crush&&!a.limits.attack_move&&a.goal().is_some_and(|q|d(q,raw(u))>1.5&&d(q,raw(t))<=reach){
        a.target=t.pointer_self;
    }else if let Some(q)=range_point(v,u,t,reach,inside){
        *a=reposition(v,u,q,0.,t.pointer_self,"YURITANK:gattling mobile AA");
    }else if inside{
        *a=station(t,"YURITANK:gattling AA blocked");
    }
}
pub(super) fn contacts<'a>(v:&View<'a>,tanks:&[&'a Object],priority:&HashSet<Ptr>,out:&mut Actions){
    let mut air=None;
    for &u in tanks{
        if role(v,u)!="YURITANK"||priority.contains(&u.pointer_self){continue}
        let Some(a)=out.get_mut(&u.pointer_self)else{continue};
        if reserved(a)||!matches!(a.step,Step::Move{..}|Step::Attack|Step::Hold){continue}
        match v.w.behavior(v.w.name(u)){
            "MIND"=>mind(v,u,a),
            "YTNK"=>gattling(v,u,a,air.get_or_insert_with(||v.enemy.iter().copied()
                .filter(|t|t.object_type!=6&&target_domain(t)==3).collect::<Vec<_>>())),
            _=>{}
        }
    }
}


// Scheduling sees WorldModel.enemy_units, while field tactics use the
// perception-filtered battlefield. The transport and passenger rules are shared.
fn raid_role(role:&str,vehicle:Option<&str>)->Option<usize>{
    if role=="DESO"&&matches!(vehicle,None|Some("HTK")){return Some(0)}
    if matches!(role,"ENGINEER"|"SENGINEER"|"YENGINEER"|"SPY")||
        matches!(role,"GHOST"|"TANY")&&matches!(vehicle,None|Some("FV"|"BFRT")){return Some(1)}
    None
}
impl View<'_>{
    pub(in crate::brain) fn chaos_target_present(&self)->bool{
        self.snap.s.objects.iter().any(|u|{
            let role=self.w.name(u);
            if raid_role(role,None).is_none(){return false}
            let exposed=|o:&Object|o.object_type!=6&&live(o)&&self.task_enemy(o.pointer_house);
            let vehicle=self.snap.index.get(&u.transporter).copied().filter(|o|exposed(o));
            (vehicle.is_some()||exposed(u))&&raid_role(role,vehicle.map(|o|self.w.name(o))).is_some()
        })
    }
}
fn raid_targets(v:&View)->[HashSet<Ptr>;2]{
    let mut targets=[HashSet::new(),HashSet::new()];
    let enemy=v.enemy.iter().copied().map(|e|(e.pointer_self,e)).collect::<HashMap<_,_>>();
    for u in &v.snap.s.objects{
        let host=enemy.get(&u.transporter).copied();
        let Some(t)=host.or_else(||enemy.get(&u.pointer_self).copied())else{continue};
        let role=v.w.name(u);let vehicle=host.map(|o|v.w.name(o));
        if let Some(category)=raid_role(role,vehicle){targets[category].insert(t.pointer_self);}
    }
    targets
}
// Terrain arrival admits the outer half-cell. If that produces an
// empty leg outside weapon range, finish at an actual firing cell.
#[cfg(test)]
fn raid_leg(v:&View,u:&Object,t:&Object,others:&[(&Object,f64)])->Option<Pos>{
    raid_destination(v,u,t,others,&HashSet::new())
}
fn raid_destination(v:&View,u:&Object,t:&Object,others:&[(&Object,f64)],reserved:&HashSet<Pos>)->Option<Pos>{
    let goal=raw(t);
    let reach=contact::reach(v,u,t,false);
    let stop=reach.max(1.);
    let normal=allied::leg(v,u,goal,stop,others);
    if normal.is_some() || reach<=0. || gap(mid(point(u)),goal)>stop+0.5{return normal}
    let circles=others.iter().map(|(e,r)|(raw(e),*r)).collect::<Vec<_>>();
    // A firing cell belongs to a single ground vehicle. The other raider
    // might already be firing there, or be approaching on this same tick.
    let mut blocked=reserved.clone();
    for other in interrupt::friendly(v).into_iter().chain(v.enemy.iter().copied()){
        if other.object_type!=6 && other.movement_domain==1 && !other.airborne && other.on_bridge==u.on_bridge{
            blocked.insert(point(other));
        }
    }
    blocked.remove(&point(u));
    let mut ends=HashSet::new();
    let domain=march::domain(v,u);
    let weapons=v.eligible(u,t);
    let (x,y)=point(t);
    let width=reach.ceil()as i32;
    let mut test=|p:Pos|{
        if p==point(u)||blocked.contains(&p)||!march::allowed(v,p,domain){return}
        let q=mid(p);
        let dist=gap(q,goal);
        if weapons.iter().any(|a|dist<=a.range&&v.w.clear_shot(u,q,t,goal,a)){
            ends.insert(p);
        }
    };
    if (2.*width as f64+1.).powi(2)>v.w.nav.cells.len()as f64{
        for &p in &v.w.nav.cells{test(p)}
    }else{
        for i in x-width..=x+width{for j in y-width..=y+width{test((i,j))}}
    }
    if ends.is_empty(){return None}
    let path=march::detour(v,u,goal,stop,&blocked,&circles,Some(&ends),12000,f64::INFINITY,|_,_|true)?;
    path.into_iter().take(12).rev().find(|&q|march::direct_to(v,u,vector(q),Some(&blocked))&&
        circles.iter().all(|&(p,r)|escort::nearest(raw(u),vector(q),p)>=r))
}

impl Director{
    fn chaos<'a>(&mut self,v:&View<'a>,u:&'a Object,targets:&[HashSet<Ptr>;2],reserved:&mut [HashSet<Pos>;2],out:&mut Actions){
        let p=u.pointer_self;
        let others=v.enemy.iter().copied().filter(|e|e.movement_domain==1&&e.object_type!=6&&
            targets.iter().all(|set|!set.contains(&e.pointer_self))&&!contact::arms(v,e,u,true).is_empty())
            .map(|t|(t,contact::reach(v,t,u,false).max(2.)+2.)).collect::<Vec<_>>();
        if others.iter().any(|&(t,r)|gap(raw(u),raw(t))<=r){
            self.fallback.individual(v,&[u],&others,"GANKDESO:avoid ground troops",false,out);return
        }
        for wanted in targets{
            let group=v.enemy.iter().copied().filter(|e|wanted.contains(&e.pointer_self)).collect::<Vec<_>>();
            if let Some(target)=contact::best(v,u,&group,"",f64::INFINITY,true,false,None){
                if v.in_range(u,target){
                    out.insert(p,clash::engage(v,u,target,&self.awareness.owners,"GANKDESO:attack"));
                }else if let Some(q)=raid_destination(v,u,target,&others,&reserved[u.on_bridge as usize]){
                    reserved[u.on_bridge as usize].insert(crate::brain::road::cell(q));
                    out.insert(p,allied::march_to(u,vector(q),0.,false,"GANKDESO:approach"));
                }
                return
            }
        }
        out.insert(p,self.watch.guard(v,&self.awareness,u,"GANKDESO",false,false));
    }
    fn brute<'a>(&mut self,v:&View<'a>,u:&'a Object,units:&[&'a Object],out:&mut Actions){
        let mut tanks=units.iter().copied().filter(|t|u.pointer_house==t.pointer_house&&role(v,t)=="YURITANK").collect::<Vec<_>>();
        tanks.sort_by_key(|t|(gap(raw(u),raw(t)).to_bits(),t.pointer_self));
        let p=u.pointer_self;
        for t in tanks{
            if !march::distance(v,u,raw(t),2.,f64::INFINITY).is_finite(){continue}
            let e=v.enemy.iter().copied().min_by_key(|e|gap(raw(t),raw(e)).to_bits());
            let reason="SHOUREN:screen tank";
            let a=if let Some(enemy)=e.filter(|e|v.in_range(u,e)){
                clash::engage(v,u,enemy,&self.awareness.owners,reason)
            }else{
                let q=e.map_or(vector(raw(t)),|e|escort::toward(vector(raw(t)),vector(raw(e)),2.));
                allied::march_to(u,q,1.,false,reason)
            };
            out.insert(p,a);return
        }
        out.insert(p,self.watch.guard(v,&self.awareness,u,"SHOUREN:return home",false,false));
    }
    pub(super) fn special_weapons<'a>(&mut self,v:&View<'a>,units:&[&'a Object],out:&mut Actions){
        let mut objectives=None;
        let mut raid_cells=Default::default();
        for &u in units{
            let p=u.pointer_self;
            let r=role(v,u);
            if matches!(r,"GANKDESO"|"SHOUREN")&&out.get(&p).is_some_and(|a|a.safety||a.limits.egress){continue}
            match r{
                "GANKDESO"=>self.chaos(v,u,objectives.get_or_insert_with(||raid_targets(v)),&mut raid_cells,out),
                "SHOUREN"=>self.brute(v,u,units,out),
                "HUANGGUA"=>{
                    let target=v.enemy.iter().copied().filter(|t|t.object_type==6&&!contact::arms(v,u,t,true).is_empty())
                        .min_by_key(|t|gap(raw(u),raw(t)).to_bits());
                    let action=if let Some(b)=target{Action::direct(Purpose::Fire,Step::Attack,b.pointer_self,"HUANGGUA:nearest building")}
                        else{self.watch.guard(v,&self.awareness,u,r,false,false)};
                    out.insert(p,action);
                }
                _=>{}
            }
        }
    }
}

#[test]
fn init24_raid_target_passenger_identity_and_category(){
    use crate::brain::directions::{fixtures::{map,state},tests::replay_setup};
    use serde_json::json;
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    for (cargo,carrier,category) in [
        ("DESO","HTK",Some(0)),("YENGINEER","YHVR",Some(1)),("TANY","BFRT",Some(1)),("GHOST","SAPC",None),
        ("DESO","BFRT",None),("GHOST","FV",Some(1)),("TANY","SAPC",None),("SPY","HTK",Some(1))
    ]{
        let mut s=state(&mut w,&json!({"frame":55,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
            [11,31,2,carrier,1,2688,2944,200,800,5,0,false,false],
            [12,32,2,cargo,1,2688,2944,100,100,5,0,false,false]
        ]}));
        s.objects[1].transporter=11;s.objects[1].in_limbo=true;s.objects[1].on_map=false;
        let intel=crate::special::Intel::default();
        for own in [false,true]{
            if own{s.objects[0].pointer_house=1;}
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let mut wanted=[HashSet::new(),HashSet::new()];
            if let Some(index)=category.filter(|_|!own){wanted[index].insert(11);}
            assert_eq!(raid_targets(&v),wanted,"{cargo} inside {carrier}, own={own}");
            assert_eq!(v.chaos_target_present(),!own&&category.is_some());
        }
    }
}

#[test]
fn init24_chaos_last_cell_respects_arms_and_threats(){
    use crate::brain::directions::{fixtures::{map,state},tests::replay_setup};
    use serde_json::json;
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let info=crate::special::Intel::default();
    for (dx,dy) in [(1,3),(-1,-3),(3,1),(-3,1),(0,6)]{
        let s=state(&mut w,&json!({"frame":50,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
            [101,201,1,"CAOS",1,2688,2688,130,800,5,0,false,false],
            [102,202,2,"SENGINEER",1,2688+256*dx,2688+256*dy,75,500,5,0,false,false]
        ]}));
        let snap=Snap::new(&info,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let u=&s.objects[0];let t=&s.objects[1];
        assert!(!w.in_range(u,t));
        let reach=contact::reach(&v,u,t,false);
        assert_eq!(reach,3.);
        let normal=allied::leg(&v,u,raw(t),reach,&[]);
        let to=raid_leg(&v,u,t,&[]).unwrap();
        if dy==6{assert_eq!(normal,Some(to));continue}
        assert!(normal.is_none());
        let mut arrived=u.clone();arrived.coordinates=Some(crate::brain::ground::xy(to));
        assert!(w.in_range(&arrived,t));
        assert!(raid_leg(&v,u,t,&[(t,reach+0.01)]).is_none());
    }
}

#[test]
fn raid24_two_cars_do_not_share_a_firing_cell(){
    use crate::brain::directions::{fixtures::{map,state},tests::replay_setup};
    use serde_json::json;
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let info=crate::special::Intel::default();
    for (dx,dy) in [(1,-3),(-1,3),(3,-1),(-3,1)]{
        let mut s=state(&mut w,&json!({"frame":50,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
            [101,201,1,"CAOS",1,2688,2688,130,800,5,0,false,false],
            [102,202,2,"SENGINEER",1,2688+256*dx,2688+256*dy,75,500,5,0,false,false],
            [103,203,1,"CAOS",1,5248,5248,130,800,1,0,false,false]
        ]}));
        let get=|s:&GameState|{
            let snap=Snap::new(&info,&w,s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let u=&s.objects[0];let t=&s.objects[1];
            let to=raid_leg(&v,u,t,&[]).expect("at least two legal firing cells");
            let mut arrived=u.clone();arrived.coordinates=Some(crate::brain::ground::xy(to));
            assert!(w.in_range(&arrived,t));
            assert!(raid_leg(&v,u,t,&[(t,3.01)]).is_none());
            to
        };
        let first=get(&s);
        s.objects[2].coordinates=Some(crate::brain::ground::xy(first));
        let other=get(&s);
        assert_ne!(other,first);
        s.objects[2].airborne=true;
        assert_eq!(get(&s),first);
        s.objects[2].airborne=false;s.objects[2].on_bridge=true;
        assert_eq!(get(&s),first);
        s.objects[2].on_bridge=false;s.objects[2].on_map=false;
        assert_eq!(get(&s),first);
    }
}

#[cfg(test)]
#[path="yuri_raid_tests.rs"]
mod raid_regression;
