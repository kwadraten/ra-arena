use super::*;
use contact::{arms,reach,Awareness};
use crate::brain::fire::{target_domain,order_locked};
use std::f64::consts::PI;

type Key=(Ptr,u32,Ptr,u32);
type Warnings<'a>=Vec<(&'a Object,f64)>;
#[derive(Default)]
pub(super) struct Escape{pub legs:HashMap<Key,Pos>}
fn key(u:&Object,t:&Object)->Key{(u.pointer_self,u.unique_id,t.pointer_self,t.unique_id)}
fn shooting(v:&View,u:&Object,t:&Object)->bool{!arms(v,u,t,true).is_empty()}
fn unlimited(v:&View,u:&Object,t:&Object)->f64{v.eligible(u,t).iter().map(|a|a.range).fold(0.,f64::max)}
pub(super) fn friendly<'a>(v:&View<'a>)->Vec<&'a Object>{
    let houses:HashSet<_>=v.snap.s.houses.iter().filter(|h|!contact::hostile(v.h,h)&&!matches!(h.name.as_str(),"Neutral"|"Special")).map(|h|h.self_).collect();
    v.snap.s.objects.iter().filter(|o|live(o)&&houses.contains(&o.pointer_house)).collect()
}
pub(super) fn available<'a>(v:&View<'a>,owners:&[Ptr],excluded:&HashSet<Ptr>)->Vec<&'a Object>{
    v.snap.s.objects.iter().filter(|u|live(u)&&owners.contains(&u.pointer_house)&&u.object_type!=6&&!excluded.contains(&u.pointer_self)&&
        !order_locked(v.snap,u)&&!u.is_harvester&&!u.immobilized&&!matches!(v.w.name(u),"SLAV"|"SMIN")&&!yes(v.w.catalog.get(v.w.name(u),"Spawned"))).collect()
}
fn exposure(v:&View,ctx:&Awareness,friends:&[&Object],old:&Escape,u:&Object,t:&Object,length:f64,isolated:bool)->f64{
    let margin=number_setting(v,"FormationTriggerMargin",6.);let release=number_setting(v,"EncounterReleaseRadius",22.);
    if length>release.max(radius(v,t)+margin){return 0.}
    let range=reach(v,t,u,true);
    if range<=0.||v.in_range(u,t){return 0.}
    let chase=t.target_object==u.pointer_self||old.legs.contains_key(&key(u,t));
    if !chase&&!isolated&&shooting(v,u,t)&&friends.iter().any(|a|a.pointer_self!=u.pointer_self&&ctx.owners.contains(&a.pointer_house)&&
        a.object_type==1&&target_domain(a)==1&&gap(raw(a),raw(u))<=number_setting(v,"AssemblyRadius",5.)&&shooting(v,a,t)){return 0.}
    if friends.iter().any(|a|a.pointer_self!=u.pointer_self&&!ctx.excluded.contains(&a.pointer_self)&&gap(raw(a),raw(t))<=radius(v,a)&&v.in_range(a,t)){return 0.}
    let approaching=|a:&Object,b:&Object|matches!(a.current_mission,1|2)&&contact::move_to(a)!=(0,0)&&contact::toward(a,contact::move_to(a),b)>0.;
    let mut r=range+number_setting(v,"AvoidMargin",3.);
    if chase{r=r.max(release)}else if approaching(u,t)||approaching(t,u){r=range+margin}
    if length<=r{r}else{0.}
}
pub(super) fn spider_safe(a:Pos,b:Pos,threats:&[(&Object,f64)])->bool{
    threats.iter().all(|&(t,r)|{
        let p=raw(t);let initial=gap(a,p);
        road::nearest(a,b,p)>=initial.min(r)-0.01&&!(initial<r&&gap(b,p)<=initial&&gap(a,b)>0.1)
    })
}
fn valid(v:&View,u:&Object,q:Pos,t:&Exposure)->bool{
    march::direct_to(v,u,(q.0 as f64,q.1 as f64),None)&&t.segment(raw(u),q)&&t.rad_segment(raw(u),q)
}
fn angle(a:Pos,b:Pos)->f64{((a.1-b.1)as f64).atan2((a.0-b.0)as f64)}
fn polar(a:Pos,theta:f64,len:f64)->Pos{
    ((a.0 as f64+len*256.*theta.cos())as i32,(a.1 as f64+len*256.*theta.sin())as i32)
}
fn legs(v:&View,u:&Object,threats:&[(&Object,f64)],escort:Option<&Object>)->Vec<Pos>{
    let main=threats[0].0;let a=raw(u);let mut heading=angle(a,raw(main));
    if let Some(e)=escort{
        let mut change=angle(raw(e),a)-heading;
        if change>PI{change-=2.*PI}else if change< -PI{change+=2.*PI}
        if change.abs()<PI*0.7{heading+=change.clamp(-0.75,0.75);}
    }
    let mut lengths=if v.w.name(main)=="DRON"{vec![15.,10.,6.,3.,1.5]}else{vec![6.,3.,1.5]};
    if special(v,main){lengths=vec![number_setting(v,"SortieRetreatDistance",16.),number_setting(v,"RetreatDistance",8.),6.,3.,1.5];}
    let mut options=vec![];
    for len in lengths{for offset in [0,1,-1,2,-2,3,-3,4,-4]{
        options.push(polar(a,heading+offset as f64*PI/8.,len));
    }}
    options
}
impl Action{
    pub(super) fn direct(purpose:Purpose,step:Step,target:Ptr,reason:&str)->Self{
        Self{purpose,step,squad:0,limits:Default::default(),target,budget:None,safety:false,stationary:false,reason:reason.into(),threats:vec![],precise:None,escaping:false,tower_safe:false}
    }
}
struct Packet<'a>{
    drones:Vec<(bool,f64,&'a Object,Option<&'a Object>)>,
    blocked:Vec<(f64,&'a Object,f64)>,answer:Vec<(bool,f64,&'a Object)>,
}
fn candidates<'a>(v:&View<'a>,ctx:&Awareness,old:&Escape,friends:&[&Object],targets:&[(bool,&'a Object,Option<&'a Object>,bool)],
        u:&Object,detached:bool,wide:bool)->Packet<'a>{
    let mut group=Packet{drones:vec![],blocked:vec![],answer:vec![]};
    let a=raw(u);let w=v.w;let cell=13*256;let bound=if wide{2}else{1};
    for &(drone,t,ally,controller)in targets{
        let b=raw(t);
        if (a.0.div_euclid(cell)-b.0.div_euclid(cell)).abs()>bound||(a.1.div_euclid(cell)-b.1.div_euclid(cell)).abs()>bound{continue}
        let length=gap(a,b);
        if drone{
            if length>24.{continue}
            let chase=ally.is_some_and(|p|p.pointer_self==u.pointer_self);
            let assisting=!chase&&ally.is_some_and(|p|p.object_type==1&&gap(raw(p),a)<=10.&&gap(raw(p),b)<=18.&&unlimited(v,u,t)>0.);
            if !assisting&&length>12.&&!(chase&&t.target_object==u.pointer_self){continue}
            if !march::direct_to(v,t,(a.0 as f64,a.1 as f64),None)&&!march::distance(v,t,a,1.,length+3.).is_finite(){continue}
            group.drones.push((!chase,length,t,ally));continue
        }
        if controller&&matches!(role(v,u),"T1TANK"|"YURITANK"){
            let danger=exposure(v,ctx,friends,old,u,t,length,detached);
            if danger>0.{group.blocked.push((length-danger,t,danger));continue}
        }
        if length>13.||!matches!((w.nav.level(point(u)),w.nav.level(point(t))),(Some(lo),Some(hi))if hi>lo)||
            !w.nav.cliff(point(u),point(t),u.on_bridge,t.on_bridge){continue}
        let r=reach(v,t,u,false);
        if r<=0.||length>r+2.{continue}
        if w.in_range(u,t){group.answer.push((t.target_object!=u.pointer_self,length,t))}
        else if !shooting(v,u,t)||length<=r+0.75{group.blocked.push((length-r,t,r+2.5));}
    }
    group.drones.sort_by_key(|&(p,g,t,_)|(p,g.to_bits(),t.pointer_self));
    group.blocked.sort_by(|a,b|a.0.total_cmp(&b.0).then(a.1.pointer_self.cmp(&b.1.pointer_self)));
    group.answer.sort_by_key(|&(p,g,t)|(p,g.to_bits(),t.pointer_self));group
}
impl Director{
    pub(super) fn interrupt<'a>(&mut self,v:&View<'a>,units:&[&'a Object],busy:&HashSet<Ptr>,out:&mut Actions){
        let w=v.w;let ctx=&self.awareness;
        let eligible:Vec<_>=units.iter().copied().filter(|u|!busy.contains(&u.pointer_self)&&!out.contains_key(&u.pointer_self)&&
            matches!(role(v,u),"T1TANK"|"YURITANK"|"COUNTER_AA"|"MEIQIU1"|"MEIQIU2"|"REPAIR"|"GANKDESO")).collect();
        if eligible.is_empty(){return}
        let friends=friendly(v);
        let mut targets=vec![];let mut wide=false;
        for &t in &v.enemy{
            if t.object_type==6||target_domain(t)!=1{continue}
            let drone=w.name(t)=="DRON";
            if !drone&&!matches!(t.object_type,1|15){continue}
            let controller=t.object_type==1&&special(v,t);
            let ally=if drone{
                v.snap.index.get(&t.target_object).copied().filter(|o|o.object_type==1&&live(o)&&enemy(v,o.pointer_self).is_none()).or_else(||{
                    eligible.iter().copied().filter(|u|u.object_type==1&&gap(raw(u),raw(t))<=12.)
                        .min_by_key(|u|(gap(raw(u),raw(t)).to_bits(),u.pointer_self))
                })
            }else{None};
            wide|=controller||drone;
            targets.push((drone,t,ally,controller));
        }
        let mut legs_next=HashMap::new();
        for &u in &eligible{
            if u.object_type!=1||target_domain(u)!=1||u.parasite_eating_me!=0{continue}
            let ptr=u.pointer_self;let a=raw(u);
            let detached=self.roster.squads.iter().any(|s|if s.retreat{s.members.contains(&ptr)}else{s.rear.contains(&ptr)});
            let group=candidates(v,ctx,&self.interrupts,&friends,&targets,u,detached,wide);
            if group.drones.is_empty()&&group.blocked.is_empty()&&group.answer.is_empty(){continue}
            let exposure=Exposure::new(v,u);
            let mut threats:Warnings=vec![];let mut target=None;let mut support=None;
            let order=|step:Step,t:Ptr,reason:&str|Action::direct(Purpose::Screen,step,t,reason);
            let mut action=None;
            if let Some(&(passive,length,t,ally))=group.drones.first(){
                let b=raw(t);let reached=w.in_range(u,t);let enemy=t.pointer_self;
                let covering=passive&&ally.is_some_and(|o|o.object_type==1);
                if reached&&covering&&(length>=3.||ally.is_some_and(|p|p.pointer_self==t.target_object)){
                    action=Some(order(Step::Attack,enemy,"DRON:cover"));
                }else if covering&&length>4.{
                    let pos=raw(ally.unwrap());let q=angle(b,pos);let (dx,dy)=(q.cos(),q.sin());
                    let side=if (a.1-pos.1)as f64*dx>=(a.0-pos.0)as f64*dy{1.}else{-1.};
                    let goal=((pos.0 as f64+(dx-2.*side*dy)*256.)as i32,(pos.1 as f64+(dy+2.*side*dx)*256.)as i32);
                    let step=if gap(goal,a)<1.||!march::direct_to(v,u,(goal.0 as f64,goal.1 as f64),None)||gap(goal,b)<3.{Step::Hold}
                             else{Step::toward(u,goal,0.5,false,0.)};
                    action=Some(order(step,0,"DRON:screen"));
                }else if reached&&!u.opportunity_fire&&w.types.get(&t.pointer_technotypeclass).is_some_and(|ty|t.health*4<=ty.strength){
                    action=Some(order(Step::Attack,enemy,"DRON:fire"));
                }else if t.target_object==0&&length>8.5{
                    let q=angle(a,b);
                    action=Some([1.,-1.].into_iter().map(|sign|polar(a,q+sign*PI/2.,6.)).find(|&p|valid(v,u,p,&exposure))
                        .map_or_else(||order(Step::Hold,0,"DRON:screen"),|p|order(Step::toward(u,p,0.,false,0.),0,"DRON:skirt")));
                }else{
                    if reached&&u.opportunity_fire{target=Some(t)}
                    threats.extend(group.drones.iter().take(3).map(|a|(a.2,9.)));
                    support=eligible.iter().copied().filter(|o|o.pointer_self!=ptr&&gap(raw(o),a)<12.&&gap(raw(o),b)>length&&shooting(v,o,t))
                        .min_by_key(|o|gap(raw(o),a).to_bits()).or_else(||friends.iter().copied().filter(|o|matches!(o.object_type,6|15)&&
                            gap(raw(o),a)<=22.&&gap(raw(o),b)>length&&unlimited(v,o,t)>1.).min_by_key(|o|gap(raw(o),a).to_bits()));
                }
            }
            if !group.blocked.is_empty(){
                let foe:Vec<_>=group.blocked.iter().map(|t|t.1).collect();
                for s in &mut self.roster.squads{
                    if s.members.contains(&ptr){avoid(v,s,&foe,(a.0 as f64,a.1 as f64),5);}
                }
                threats.extend(group.blocked.iter().take(3).map(|b|(b.1,b.2)));
                if target.is_none(){target=group.answer.first().map(|t|t.2);}
            }else if group.drones.is_empty(){
                if let Some(t)=group.answer.first(){action=Some(order(Step::Attack,t.2.pointer_self,"CLIFF:counterfire"));}
            }
            if let Some(&(t,_))=threats.first(){
                let key=key(u,t);let drone=!group.drones.is_empty();
                let mut options=legs(v,u,&threats,support).into_iter().filter(|&p|spider_safe(a,p,&threats)&&valid(v,u,p,&exposure));
                let goal=self.interrupts.legs.get(&key).copied().filter(|&p|
                    gap(a,p)>=if drone{5.}else{2.}&&spider_safe(a,p,&threats)&&valid(v,u,p,&exposure)).or_else(||options.next());
                if let Some(q)=goal{
                    legs_next.insert(key,q);
                    let reason=if drone{"DRON:kite"}else if special(v,t){"CONTROL:break exposure"}else{"CLIFF:break exposure"};
                    let mut step=Step::toward(u,q,0.,false,0.);
                    if let Step::Move{alternatives,..}=&mut step{alternatives.extend(options.filter(|&p|gap(p,q)>1.).take(4));}
                    let mut cmd=order(step,target.map_or(0,|e|e.pointer_self),reason);
                    cmd.threats=threats.iter().map(|(o,r)|(o.pointer_self,*r)).collect();action=Some(cmd);
                }else if let Some(t)=target{
                    action=Some(order(Step::Attack,t.pointer_self,if drone{"DRON:cornered"}else{"CLIFF:counterfire"}));
                }else if action.is_none(){action=Some(order(Step::Hold,0,if drone{"DRON:blocked"}else{"CLIFF:blocked"}));}
            }
            if let Some(mut a)=action{
                a.safety=true;a.stationary=matches!(a.step,Step::Attack);
                out.insert(ptr,a);
            }
        }
        self.interrupts.legs=legs_next;
        for (&p,a)in out.iter().filter(|(_,a)|a.purpose==Purpose::Screen){
            self.awareness.priority.insert(p);self.awareness.safety.insert(p);
            if let Step::Move{goal,..}=a.step{self.awareness.goals.insert(p,goal);}
        }
    }
}
