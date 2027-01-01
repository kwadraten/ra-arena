use super::*;
use crate::brain::fire::target_domain;
use withdraw::{vector,coordinates};
use std::f64::consts::PI;
type Threats<'a>=Vec<(&'a Object,f64)>;

#[derive(Default)]
pub(super) struct Mobile{
    pub(super) corners:corner::Escapes,
    pub(super) last:HashMap<Ptr,(u32,String,Pos,u32)>,
}

pub(super) fn pursuers<'a>(v:&View<'a>,u:&Object)->Threats<'a>{
    let limit=number_setting(v,"SortieRetreatDistance",16.);
    v.enemy.iter().copied().filter(|t|t.object_type!=6&&gap(raw(u),raw(t))<=limit+radius(v,t))
        .filter_map(|t|formation::weapon(v,t,u).map(|range|(t,range))).collect()
}
pub(super) fn risk<'a>(v:&View<'a>,u:&Object,goal:Option<Vector>,aa:bool)->Threats<'a>{
    let margin=number_setting(v,"AvoidMargin",3.);
    if !aa{
        return v.enemy.iter().copied().filter(|t|v.w.behavior(v.w.name(t))=="TELE"&&radius(v,t)>0.)
            .map(|t|(t,radius(v,t)+margin)).collect()
    }
    let span=number_setting(v,"RetreatDistance",8.).max(12.)*256.;
    let (a,b)=vector(raw(u));let (x,y)=goal.unwrap_or((a,b));
    v.enemy.iter().copied().filter(|t|{
        if t.object_type==6||target_domain(t)!=1{return false}
        let extent=2f64.max(radius(v,t)+margin)*256.;
        let (i,j)=vector(raw(t));
        (a-span).min(x)-extent<=i&&i<=(a+span).max(x)+extent&&
        (b-span).min(y)-extent<=j&&j<=(b+span).max(y)+extent
    }).map(|t|{
        let reach=formation::weapon(v,t,u).unwrap_or(0.);
        (t,if reach==0.{2.}else{reach+margin})
    }).collect()
}
fn straight(a:Pos,b:Vector,threats:&[(&Object,f64)])->bool{
    let delta=(b.0-a.0 as f64,b.1-a.1 as f64);
    let denom=(delta.0*delta.0+delta.1*delta.1).max(1.);
    threats.iter().all(|&(u,r)|{
        let (x,y)=raw(u);
        let k=((f64::from(x-a.0)*delta.0+f64::from(y-a.1)*delta.1)/denom).clamp(0.,1.);
        let nearest=(a.0 as f64+k*delta.0,a.1 as f64+k*delta.1);
        let initial=gap(a,(x,y));
        d(nearest,(x,y))>=initial.min(r)-0.01&&!(initial<r&&d(b,(x,y))<=initial&&d(b,a)>0.1)
    })
}
pub(super) fn short_route(v:&View,u:&Object,goal:Vector,stop:f64,zones:&[(&Object,f64)])->Option<Vector>{
    let from=raw(u);
    let safe=|p:Vector|march::direct_to(v,u,p,None)&&straight(from,p,zones);
    let end=escort::toward(vector(from),goal,(d(goal,from)-stop).clamp(0.,12.));
    if safe(end){return Some(end)}
    march::vector_detour(v,u,goal,stop,&HashSet::new(),&[],None,2048,80.,|a,b|interrupt::spider_safe(a,b,zones))?
        .into_iter().rev().map(vector).find(|&p|d(p,from)<=12.&&safe(p))
}
// Preserve local evasion and fire orders. This fallback is only for a
// coordinated anti-air vehicle with a blocked long segment. A short clear
// leg is useful even when no safe path reaches the marker's exact cell.
fn marked_approach(v:&View,u:&Object,goal:Vector,stop:f64,zones:&[(&Object,f64)])->Option<Vector>{
    let at=raw(u);
    let safe=|p:Vector|march::direct_to(v,u,p,None)&&straight(at,p,zones);
    let end=escort::toward(vector(at),goal,(d(goal,at)-stop).clamp(0.,12.));
    if safe(end)&&!v.w.ground.bridge_deck.contains(&road::cell(coordinates(end))){return Some(end)}
    let path=march::marked_detour(v,u,goal,stop,|a,b|interrupt::spider_safe(a,b,zones))?;
    path.into_iter().rev().map(vector).find(|&p|d(p,at)<=12.&&safe(p))
}
fn incoming(a:&mut Action,zones:&[(&Object,f64)]){
    a.threats=zones.iter().map(|(o,r)|(o.pointer_self,*r)).collect();
}
fn movement(u:&Object,p:Vector,reason:&str,attack_move:bool)->Action{
    let mut a=Action::direct(Purpose::Advance,Step::Hold,0,reason);
    if d(p,raw(u))>0.6{
        a.step=Step::Move{goal:coordinates(p),stop:0.,max:0.,exact:false,alternatives:vec![]};
        a.precise=Some((p,vec![]));a.limits.attack_move=attack_move;
    }
    a
}
impl Mobile{
    pub(super) fn separate(&mut self,v:&View,u:&Object,threats:&[&Object],reason:&str,avoid:&[(&Object,f64)],fire:Ptr)->Option<Action>{
        // Keep firing when moving away from a threat. Ships avoiding
        // pursuers may also have a separate list of magnetic exclusions.
        let mut risks=avoid.to_vec();
        for &t in threats {
            if !risks.iter().any(|(o,_)|o.pointer_self==t.pointer_self){
                risks.push((t,contact::reach(v,t,u,false).max(2.)+1.5));
            }
        }
        let rings=risks.iter().map(|&(o,r)|(raw(o),r)).collect::<Vec<_>>();
        if let Some(leg)=self.corners.next(v,u,reason,&rings){
            self.last.remove(&u.pointer_self);
            return Some(leg.action(&risks,fire,reason))
        }
        let here=raw(u);let cover=Exposure::new(v,u);
        let clear=|p|interrupt::spider_safe(here,p,avoid)&&march::direct_to(v,u,vector(p),None)
            &&cover.segment(here,p)&&cover.rad_segment(here,p);
        let mut dx=0.;let mut dy=0.;
        for &t in threats{
            let at=raw(t);let factor=1./gap(at,here).max(1.).powi(2);
            dx+=f64::from(here.0-at.0)*factor;dy+=f64::from(here.1-at.1)*factor;
        }
        if dx.hypot(dy)<0.01{
            if let Some(base)=withdraw::home_with_port(v,u,u.movement_domain!=1){
                let p=raw(base);dx=f64::from(p.0-here.0);dy=f64::from(p.1-here.1);
            }
        }
        let heading=dy.atan2(dx);let mut options=vec![];
        if let Some((uid,old,q,_))=self.last.get(&u.pointer_self){
            if *uid==u.unique_id&&old==reason&&gap(*q,here)>1.5&&
                f64::from(q.0-here.0)*dx+f64::from(q.1-here.1)*dy>=0.&&clear(*q){options.push(*q)}
        }
        let leg=number_setting(v,"RetreatDistance",8.);
        'distance:for r in [leg,leg*0.5,2.,1.]{
            for change in [0,1,-1,2,-2,3,-3,4,-4]{
                let theta=heading+f64::from(change)*PI/8.;
                let q=mid(road::cell(((here.0 as f64+theta.cos()*r*256.)as i32,(here.1 as f64+theta.sin()*r*256.)as i32)));
                if options.contains(&q)||gap(here,q)<0.7{continue}
                if clear(q){options.push(q)}
                if options.len()>=4{break 'distance}
            }
        }
        let &goal=options.first()?;
        let step=Step::Move{goal,exact:false,stop:0.,max:leg*2.,alternatives:options[1..].to_vec()};
        let mut a=Action::direct(Purpose::Withdrawal,step,fire,reason);
        a.safety=true;a.tower_safe=true;
        incoming(&mut a,avoid);
        self.last.insert(u.pointer_self,(u.unique_id,reason.to_owned(),goal,v.f));
        Some(a)
    }
    pub(super) fn protect(&mut self,v:&View,u:&Object,task:&str,out:&mut Actions){
        if !matches!(task,"MEIQIU1"|"T1NAVI"|"WUWEI"|"LEIMING"){return}
        let aa=task=="MEIQIU1";let ptr=u.pointer_self;
        let order=out.get(&ptr);
        if order.is_some_and(|a|a.limits.egress||a.limits.escape){return}
        let zones=risk(v,u,order.and_then(Action::goal),aa);
        if zones.is_empty(){return}
        let near=zones.iter().filter(|&&(t,r)|gap(raw(u),raw(t))<=r).map(|&(t,_)|t).collect::<Vec<_>>();
        let reason=format!("{task}:avoid {}",if aa{"ground"}else{"magnetron"});
        if !near.is_empty(){
            let fire=order.and_then(|a|v.snap.index.get(&a.target).copied()).filter(|t|aa&&target_domain(t)==3);
            let a=self.separate(v,u,&near,&reason,&zones,fire.map_or(0,|t|t.pointer_self)).unwrap_or_else(||{
                let mut a=if let Some(t)=fire.filter(|t|v.in_range(u,t)){
                    let mut a=Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,&reason);a.stationary=true;a
                }else{Action::direct(Purpose::Withdrawal,Step::Hold,0,&reason)};
                a.safety=true;a
            });
            out.insert(ptr,a);return
        }
        let Some(a)=out.get_mut(&ptr)else{return};
        let mut goal=a.goal();
        if matches!(a.step,Step::Attack)&&a.target!=0{
            if let Some(&t)=v.snap.index.get(&a.target){
                if v.in_range(u,t){a.stationary=true;return}
                goal=Some(vector(raw(t)));
            }
        }
        let Some(goal)=goal else{return};
        let start=raw(u);
        let end=escort::toward(vector(start),goal,(d(goal,start)-a.stop()).max(0.));
        if straight(start,end,&zones){incoming(a,&zones);return}
        let cover=Exposure::new(v,u);
        let leg=if aa&&a.limits.marked{marked_approach(v,u,goal,a.stop(),&zones)}
            else{short_route(v,u,goal,a.stop(),&zones)};
        *a=if let Some(p)=leg.filter(|&p|cover.to_point(start,p)&&cover.rad_to(start,p)){
            let mut leg=movement(u,p,&format!("{reason}:detour"),false);
            if aa&&a.limits.marked&&(u.on_bridge||v.w.ground.bridge_deck.contains(&point(u))){
                // A low bridge can be open on the grid while its bank rejects
                // a long engine probe. Retry shorter safe cells on this leg.
                if let Some((_,choices))=&mut leg.precise{
                    for len in [8.,4.,2.,1.]{
                        if d(p,start)<=len+0.5{continue}
                        let cell=road::cell(coordinates(escort::toward(vector(start),p,len)));
                        let q=vector(mid(cell));
                        if cell==point(u)||choices.contains(&q)||d(p,mid(cell))>=d(p,start)-0.5{continue}
                        if march::direct_to(v,u,q,None)&&straight(start,q,&zones)&&
                            cover.to_point(start,q)&&cover.rad_to(start,q){choices.push(q);}
                    }
                }
            }
            leg
        }else{Action::direct(Purpose::Withdrawal,Step::Hold,0,&format!("{reason}:blocked"))};
        if a.step==Step::Hold && zones.iter().any(|&(t,r)|gap(start,raw(t))<=r+2.) {
            let rings=zones.iter().map(|&(o,r)|(raw(o),r)).collect::<Vec<_>>();
            if let Some(leg)=self.corners.next(v,u,&reason,&rings){
                *a=leg.action(&zones,0,&reason);return
            }
        }
        incoming(a,&zones);a.safety=true;a.tower_safe=true;
    }
}

// The asset list is canonical and ordered within a single house view.
// Only the primary distances are shared. The truck decides all ties.
fn air_index<'m>(memo:&'m mut Option<Box<crate::brain::AirAssetMemo>>,index:Option<&HashMap<Ptr,&Object>>,assets:&[&Object])
    ->Option<&'m mut crate::brain::AirNearest>{
    let index=index?;
    if assets.iter().any(|&a|!index.get(&a.pointer_self).is_some_and(|&b|std::ptr::eq(a,b))){return None}
    let key=assets.iter().map(|a|a.pointer_self).collect::<Vec<_>>();
    let groups=memo.get_or_insert_with(Default::default);
    if groups.len()>=16&&!groups.contains_key(&key){groups.clear()}
    Some(groups.entry(key).or_default())
}
fn nearest_asset<'a>(u:&Object,plane:&Object,assets:&[&'a Object],index:Option<&mut crate::brain::AirNearest>)->Option<(f64,f64,&'a Object)>{
    let from=raw(plane);
    let Some(index)=index else{
        return assets.iter().copied().map(|a|(gap(raw(a),from),gap(raw(u),raw(a)),a))
            .min_by_key(|q|(q.0.to_bits(),q.1.to_bits()))
    };
    let (length,ties)=index.entry((plane.pointer_self,from)).or_insert_with(||{
        let mut nearest=f64::INFINITY;
        let mut ties=vec![];
        for (i,a) in assets.iter().enumerate(){
            let distance=gap(raw(a),from);
            if distance<nearest{nearest=distance;ties.clear();ties.push(i)}
            else if distance==nearest{ties.push(i)}
        }
        (nearest,ties)
    });
    ties.iter().map(|&i|(*length,gap(raw(u),raw(assets[i])),assets[i])).min_by_key(|q|q.1.to_bits())
}

impl Director{
    pub(super) fn anti_air<'a>(&mut self,v:&View<'a>,u:&'a Object,out:&mut Actions){
        let ptr=u.pointer_self;
        let aircraft=v.enemy.iter().copied().filter(|t|t.object_type!=6&&target_domain(t)==3).collect::<Vec<_>>();
        let shot=aircraft.iter().copied().filter(|t|v.in_range(u,t)).collect::<Vec<_>>();
        if let Some(t)=contact::best(v,u,&shot,"",f64::INFINITY,true,false,None){
            out.insert(ptr,Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,"MEIQIU1:air fire"));return
        }
        let reach=v.w.profile(u).map_or(0.,|p|p.weapons.iter().filter(|a|a.aa).map(|a|a.range).fold(0.,f64::max));
        let mut winner=None;
        let mut best=(u64::MAX,u64::MAX,u64::MAX);
        if !aircraft.is_empty(){
            let assets=v.snap.s.objects.iter().filter(|t|live(t)&&contact::shared(v,u.pointer_house,t.pointer_house)).collect::<Vec<_>>();
            let mut memo=v.air_assets.borrow_mut();
            let mut index=air_index(&mut memo,Some(&v.snap.index),&assets);
            for &plane in &aircraft{
                let from=raw(plane);
                let nearest=nearest_asset(u,plane,&assets,index.as_deref_mut());
                if let Some((pair,access,asset))=nearest{
                    let rank=((gap(raw(u),from)-reach).max(0.).to_bits(),pair.to_bits(),access.to_bits());
                    if pair<=number_setting(v,"EncounterRadius",12.)+reach&&rank<best{
                        best=rank;winner=Some((asset,plane));
                    }
                }
            }
        }
        if let Some((asset,plane))=winner{
            let mut predicted=vector(raw(plane));
            if let Some(&(stamp,prev))=self.awareness.previous.get(&plane.pointer_self).filter(|(f,_)|*f<v.f){
                let tick=f64::from(v.f-stamp);
                let lead=number_setting(v,"AirInterceptLeadFrames",30.);
                predicted.0+=(predicted.0-f64::from(prev.0))/tick*lead;
                predicted.1+=(predicted.1-f64::from(prev.1))/tick*lead;
            }
            let cut=(d(predicted,raw(asset))-(reach-1.).max(1.)).max(0.);
            let desired=escort::toward(vector(raw(asset)),predicted,cut);
            let goal=withdraw::safe_point(v,u,desired,&[],0.,f64::INFINITY);
            let mut a=movement(u,goal,"MEIQIU1:inner interception",true);
            if a.limits.attack_move&&v.w.name(plane)=="DISK"{
                a.limits.interdict=Some((plane.pointer_self,plane.unique_id));
            }
            out.insert(ptr,a);return
        }
        let near=v.enemy.iter().copied().filter(|t|target_domain(t)!=3&&v.in_range(u,t)).collect::<Vec<_>>();
        let order=if let Some(t)=contact::best(v,u,&near,"",f64::INFINITY,true,false,None){
            Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,"MEIQIU1:nearby fire")
        }else{
            let reason=if aircraft.is_empty(){"MEIQIU1"}else{"MEIQIU1:no nearby air"};
            self.watch.update(v,&self.awareness);
            self.watch.guard(v,&self.awareness,u,reason,false,false)
        };
        out.insert(ptr,order);
    }
    pub(super) fn avoid(&mut self,v:&View,units:&[&Object],out:&mut Actions){
        for &u in units{self.mobile.protect(v,u,self.escorts.task(v,u),out);}
    }
}
