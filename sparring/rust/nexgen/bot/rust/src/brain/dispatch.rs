use super::*;
use withdraw::{vector,coordinates,length};
use circles::Cost;
use anyhow::{ensure,Context};
use std::collections::VecDeque;
#[path="traffic.rs"] mod traffic;
#[path="recovery.rs"] mod recovery;
use recovery::Window;

type Key=(Ptr,u32);
type Probe=ManeuverProbe;
type Query=ManeuverQuery;
type Checked=VecDeque<(Vec<Probe>,Vec<Probe>)>;
fn identity(u:&Object)->Key{(u.pointer_self,u.unique_id)}
fn weapon(q:&Probe)->Key{(q.target,q.target_id)}
fn point_of(c:Option<Coordinates>)->Pos{c.map_or((0,0),|p|(p.x,p.y))}
fn coords(p:Pos)->Coordinates{Coordinates{x:p.0,y:p.1,..Default::default()}}
// Elapsed time is integral. Pick the first frame at or above the
// configured duration, preserving both "<" and ">=" comparisons.
fn refresh_frames(value:f64)->u32{value.ceil() as u32}
pub(super) fn interval(v:&View)->u32{refresh_frames(number_setting(v,"OrderRefreshFrames",90.))}
#[cfg(test)]
#[test]
fn fractional_refresh_preserves_elapsed_comparisons(){
    for threshold in [0.0001,0.25,1.,5.,5.75,29.99,30.,30.01,89.99,90.,90.01,10_000.] {
        for cap in [30,90,u32::MAX] {
            for age in 0..=10_001 {
                assert_eq!(age>=refresh_frames(threshold).min(cap),
                           f64::from(age)>=threshold.min(f64::from(cap)));
            }
        }
    }
}
// Only the owner of an idle guard may yield. The ally keeps
// control of both its factory and its waiting vehicle.
fn blocked_gate(v:&View,u:&Object)->Option<Key>{
    if u.object_type!=1||u.movement_domain!=1||u.is_harvester||!live(u)||!idle(u)||
        v.h.is_human_player||v.h.current_player||u.pointer_house!=v.h.self_||
        u.on_bridge||u.transporter!=0||u.target_object!=0||u.immobilized||u.mind_controlled||
        u.parasite_eating_me!=0||u.first_radio_link!=0||u.deploying||u.undeploying||
        u.speed_percentage!=0.||point_of(u.destination)!=(0,0)||u.coordinates.is_none()||
        !(0..24).contains(&v.h.array_index)||crate::brain::fire::order_locked(v.snap,u){return None}
    let (x,y)=point(u);
    if !v.snap.footprint().contains(&(x,y)){return None}
    // GGIFV is a staffed anti-air weapon. A transport, sniper or repair
    // crew has its own task and must never be used for gate clearance.
    if let Some(crew)=v.snap.crews.get(&u.pointer_self){
        if v.w.name(u)!="FV"||crew.len()!=1||crew[0].pointer_house!=u.pointer_house||
            v.w.name(crew[0])!="GGI"||allied::role_for(v,u)!="MEIQIU1"{return None}
    }
    let b=v.snap.s.objects.iter().find(|o|o.object_type==6&&o.pointer_house!=u.pointer_house&&
        live(o)&&point(o)==(x-4,y-1)&&v.w.behavior(v.w.name(o))=="GAWEAP"&&
        v.w.shapes.get(&o.pointer_technotypeclass).is_some_and(|s|s.body.contains(&(4,1))))?;
    let host=v.snap.s.houses.iter().find(|h|h.self_==b.pointer_house&&!h.defeated&&
        (0..24).contains(&h.array_index)&&!matches!(h.name.as_str(),"Neutral"|"Special"))?;
    if v.h.allies_mask&(1<<host.array_index)==0||host.allies_mask&(1<<v.h.array_index)==0{return None}
    v.snap.s.objects.iter().any(|t|t.object_type==1&&t.pointer_house==b.pointer_house&&
        live(t)&&!t.on_bridge&&t.transporter==0&&t.movement_domain==1&&!t.deployed&&
        point(t)==(x-2,y)&&matches!(t.current_mission,0|2|5|13)).then(||identity(b))
}

// The engine can leave Move set after reaching a cell inside the factory.
// Only the tracked, motionless product may use this test (see factory_source).
fn stopped_product(u:&Object)->bool{
    let dest=point_of(u.destination);
    match u.current_mission{
        0|5=>dest==(0,0),
        2=>dest!=(0,0)&&road::cell(dest)==road::cell(raw(u))&&gap(raw(u),dest)<0.0625,
        _=>false,
    }
}

#[cfg(test)]
#[test]
fn product_exit_preserves_in_flight_moves(){
    let mut u=Object{current_mission:2,coordinates:Some(coords((1152,1152))),..Default::default()};
    for (x,y,allowed) in [(0,0,false),(1152,1152,true),(1167,1152,true),(1168,1152,false),(1164,1164,false),(1152,1408,false)]{
        u.destination=Some(coords((x,y)));
        assert_eq!(stopped_product(&u),allowed);
    }
    u.coordinates=Some(coords((1278,1152)));u.destination=Some(coords((1281,1152)));
    assert!(!stopped_product(&u));
    for m in [0,1,3,4,5,6,7,9,10,11,15,17]{
        u.current_mission=m;u.destination=u.coordinates;
        assert!(!stopped_product(&u));
        u.destination=None;
        assert_eq!(stopped_product(&u),matches!(m,0|5));
    }
}


// A native detour cannot borrow the straight segment's hazard checks.
fn product_leg(v:&View,u:&Object,a:&Action,p:Pos,q:&Probe,r:&Probe)->bool{
    if !a.limits.egress||a.kind()!=Move||a.purpose!=Purpose::Advance||a.safety||a.escaping||
        a.exact()||a.limits.escape||a.limits.rerouted||a.target!=0||u.target_object!=0||
        !direct_reply(u,p,q,r){return false}
    if !stopped_product(u){
        let Some((ptr,uid))=a.limits.factory_source else{return false};
        let Some(&b)=v.snap.index.get(&ptr)else{return false};
        if b.unique_id!=uid||crate::brain::clearance::stalled_lane(v,u,b)!=Some(p){return false}
    }
    (a.goal()==Some(vector(p))||a.candidates().contains(&vector(p)))&&march::factory_exit(v,u,p,a.limits.factory_source)
}
// The facility marker and UID are already preserved by the network
// transport. Never request the exit track for a detour or a stale reply.
pub(super) fn factory_order(v:&View,u:&Object,facility:Option<Key>,q:&Probe,r:&Probe,mut order:Order)->Order{
    let Some((building,uid))=facility else{return order};
    let Some(&b)=v.snap.index.get(&building)else{return order};
    let p=(order.x,order.y);
    if order.kind!=0x77||order.z!=0||order.flag!=0||order.target!=0||
        order.actor!=u.pointer_self||order.heap!=u.unique_id||b.unique_id!=uid||
        crate::brain::clearance::stalled_lane(v,u,b)!=Some(p)||
        !direct_reply(u,p,q,r)||!march::factory_exit(v,u,p,facility){return order}
    let cover=Exposure::new(v,u);
    if cover.point(p)&&cover.segment(raw(u),p)&&cover.rad_segment(raw(u),p)&&
        interrupt::spider_safe(raw(u),p,&avoidance::risk(v,u,Some(vector(p)),true)){
        order.z=crate::bridge::YARD_EXIT;
        order.flag=uid;
    }
    order
}

fn direct_reply(u:&Object,p:Pos,q:&Probe,r:&Probe)->bool{
    !(!r.valid||!r.reachable||r.search_exhausted||q.stop_cells!=0.||
        (q.unit,q.unique_id,q.owner)!=(u.pointer_self,u.unique_id,u.pointer_house)||
        (r.unit,r.unique_id)!=(q.unit,q.unique_id)||q.goal.is_none()||r.waypoint.is_none()||
        point_of(q.goal)!=p||point_of(r.waypoint)!=p||!r.distance_cells.is_finite()||
        r.distance_cells>q.max_cells+1e-6||(r.distance_cells-gap(raw(u),p)).abs()>1e-6)
}
impl Action{
    pub(super) fn dock_path(&self,v:&View,u:&Object,end:Vector)->bool{
        let Some(key)=self.limits.refinery_source else{return false};
        self.kind()==Move&&self.purpose==Purpose::Advance&&self.safety&&!self.escaping&&
            !self.exact()&&!self.limits.escape&&!self.limits.rerouted&&self.target==0&&
            !self.limits.egress&&!self.limits.crush&&!self.limits.pressure&&self.limits.cost.is_none()&&
            self.limits.factory_gate.is_none()&&self.limits.factory_source.is_none()&&
            self.reason=="T1TANK:clear refinery"&&(self.goal()==Some(end)||self.candidates().contains(&end))&&
            march::refinery_departure(v,u,coordinates(end))==Some(key)
    }
}

fn gate_step(v:&View,u:&Object,p:Pos)->bool{
    let (x,y)=point(u);let pos=road::cell(p);
    pos.0==x+1&&pos.1.abs_diff(y)==1&&free_side(v,u,p)
}

fn free_side(v:&View,u:&Object,p:Pos)->bool{
    let pos=road::cell(p);
    if p!=mid(pos)||!march::task_edge(v,u,p)||
        v.w.trees.contains(&pos)||v.snap.s.objects.iter().any(|o|o.pointer_self!=u.pointer_self&&
            live(o)&&!o.airborne&&o.transporter==0&&(point(o)==pos||gap(raw(o),p)<0.75)){return false}
    let cover=Exposure::new(v,u);
    cover.point(p)&&cover.segment(raw(u),p)&&cover.rad_segment(raw(u),p)&&
        interrupt::spider_safe(raw(u),p,&avoidance::risk(v,u,Some(vector(p)),true))
}

// A guard with no route can block the first cell out of an allied
// refinery. Require both the empty departing miner and a loaded miner
// linked to that refinery. The normal guard path always has priority.
fn dock_turn(v:&View,u:&Object,a:&Action)->Vec<Pos>{
    if a.purpose!=Purpose::Guard||a.kind()!=Move||a.safety||a.target!=0||a.squad!=0||
        a.escaping||a.stationary||a.limits.escape||a.limits.egress||a.limits.radiation||
        !a.threats.is_empty()||a.limits.interdict.is_some()||a.limits.cost.is_some()||
        a.budget.is_some()||!matches!(a.reason.as_str(),"await sufficient field force:frontier"|"await minimum:frontier")||
        v.h.current_player||v.h.is_human_player||v.h.defeated||!(0..24).contains(&v.h.array_index)||
        u.object_type!=1||u.movement_domain!=1||!live(u)||!idle(u)||u.is_harvester||u.on_bridge||
        u.pointer_house!=v.h.self_||u.speed_percentage!=0.||u.target_object!=0||u.transporter!=0||
        u.first_radio_link!=0||u.immobilized||u.deploying||u.undeploying||u.mind_controlled||
        u.parasite_eating_me!=0||point_of(u.destination)!=(0,0)||u.coordinates.is_none()||
        fire::order_locked(v.snap,u)||v.snap.crews.contains_key(&u.pointer_self)||allied::role_for(v,u)!="T1TANK"{return vec![]}
    let (x,y)=point(u);
    let Some(b)=v.snap.s.objects.iter().find(|b|b.object_type==6&&live(b)&&
        point(b)==(x-3,y-2)&&v.w.behavior(v.w.name(b))=="GAREFN"&&b.pointer_house!=v.h.self_)else{return vec![]};
    let allied=v.snap.s.houses.iter().any(|h|h.self_==b.pointer_house&&!h.defeated&&
        (0..24).contains(&h.array_index)&&!matches!(h.name.as_str(),"Neutral"|"Special")&&
        v.h.allies_mask&(1<<h.array_index)!=0&&h.allies_mask&(1<<v.h.array_index)!=0);
    if !allied{return vec![]}
    let miners=||v.snap.s.objects.iter().filter(|o|o.object_type==1&&o.is_harvester&&live(o)&&
        o.pointer_house==b.pointer_house&&o.transporter==0&&!o.on_bridge&&!o.unloading&&v.w.name(o)=="CMIN");
    if !miners().any(|o|point(o)==(x,y-1)&&o.current_mission==10&&o.stored_resource_units==0.&&
        o.speed_percentage==0.&&o.first_radio_link==0&&point_of(o.destination)!=(0,0))||
       !miners().any(|o|point(o)==(x,y-2)&&o.current_mission==7&&o.first_radio_link==b.pointer_self&&o.stored_resource_units>0.){
        return vec![]
    }
    [mid((x-1,y+1)),mid((x+1,y))].into_iter().filter(|&p|free_side(v,u,p)).collect()
}

fn yield_gate(v:&View,u:&Object,a:&Action)->Option<Action>{
    // An idle escort on the ally's exit tile can retain a distant post or
    // follow goal that has no legal first step. The existing gate probe
    // checks the blocked product and both sides before moving the escort.
    let escort=a.reason.starts_with("MEIQIU2:")&&matches!(a.purpose,Purpose::Screen|Purpose::Guard)&&
        !v.snap.crews.contains_key(&u.pointer_self)&&maneuver_enabled(v,"ReinforceField");
    let parked=(escort||a.reason.starts_with("MEIQIU1:")&&matches!(a.purpose,Purpose::Guard|Purpose::Join)&&
        maneuver_enabled(v,"ReinforceField"))&&a.kind()==Move&&a.budget.is_none()&&
        idle(u)&&u.speed_percentage==0.&&u.target_object==0&&v.snap.footprint().contains(&point(u))&&
        !march::start(v,u);
    // A returning support or French guard tank can have no reachable post while
    // standing on an allied loading lane. Preserve its return priority.
    // A real return route, shot or retreat is never redirected here.
    let returning=a.safety&&a.purpose==Purpose::Guard&&a.squad==0&&a.budget.is_none()&&
        matches!(a.reason.as_str(),"await sufficient field force:pressure return:no reachable guard point"|
            "await minimum:pressure return:no reachable guard point"|
            "FRMOV:return:no reachable guard point");
    let reason=if a.reason.starts_with("MEIQIU1:"){"MEIQIU1:yield allied factory gate"}
        else if escort{"MEIQIU2:yield allied factory gate"}
        else if a.reason.starts_with("FRMOV:"){"FRMOV:yield allied factory gate"}
        // An unassigned reserve with no legal guard point would otherwise
        // hold the ally's door indefinitely. Never interrupt a real order.
        // Radiation routing can turn this same reserve's frontier move
        // into a stationary perimeter hold when it has no shot. Recheck
        // both short exits against the current exposure before yielding.
        // A failed direction route has no move or shot. Keep the squad
        // assignment and limit the detour to the same checked side cell.
        else if (returning||a.purpose==Purpose::Advance&&a.squad!=0&&a.budget.is_none()&&
            a.reason=="T1TANK:direction route changed"||
            a.purpose==Purpose::Guard&&matches!(a.reason.as_str(),
                "await sufficient field force:no reachable guard point"|
                "await minimum:no reachable guard point")||
            a.purpose==Purpose::Fire&&a.limits.radiation&&a.squad==0&&matches!(a.reason.as_str(),
                "await sufficient field force:frontier:radiation perimeter"|
                "await minimum:frontier:radiation perimeter"))&&
            !v.snap.crews.contains_key(&u.pointer_self)&&allied::role_for(v,u)=="T1TANK"{
            "T1TANK:yield allied factory gate"
        }
        else{return None};
    if !parked&&(a.kind()!=Hold||!matches!(a.step,Step::Hold))||
        a.target!=0||(a.safety&&!returning)||a.escaping||a.stationary||a.limits.escape||a.limits.egress||
        !a.threats.is_empty()||a.limits.interdict.is_some()||a.limits.cost.is_some(){return None}
    let facility=blocked_gate(v,u)?;
    if facility.1==0||facility.1>i32::MAX as u32{return None}
    let (x,y)=point(u);
    let mut steps=[mid((x+1,y-1)),mid((x+1,y+1))].into_iter().filter(|&p|gate_step(v,u,p));
    let step=Step::Move{goal:steps.next()?,alternatives:steps.collect(),max:3.,stop:0.,exact:true};
    let mut order=Action::direct(Purpose::Advance,step,0,reason);
    order.safety=returning;
    order.limits.factory_gate=Some(facility);
    order.limits.egress=true;order.limits.radiation=true;order.tower_safe=true;
    Some(order)
}

fn idle(u:&Object)->bool{!u.deployed&&matches!(u.current_mission,0|5|13)}
fn scale(p:Pos)->Pos{(p.0.div_euclid(128),p.1.div_euclid(128))}
fn elapsed(f:u32,last:i64)->u32{(i64::from(f)-last).max(0) as u32}

/// A write means a real admission to the ring. Do not commit a rejected turn or fold an aim into its move.
pub(crate) trait Native{
    fn stop_actor_gone(&self,_q:Order)->bool{false}
    fn chrono_snapshot(&mut self)->Result<Option<GameState>>{Ok(None)}
    fn watch_chrono(&mut self,_unit:&Object,_sent:u32,_dest:Pos){}
    fn chrono_arrived(&self,_unit:&Object,_sent:u32,_dest:Pos)->bool{false}
    fn seat(&mut self,_id:i32,_owner:u32){}
    fn read_ready(&self,_slot:usize)->bool{false}
    fn start_read(&mut self,_slot:usize,q:&Query)->Result<Option<Query>>{self.query(q.clone()).map(Some)}
    fn take_read(&mut self,_slot:usize,_q:&Query)->Result<Query>{anyhow::bail!("missing deferred recovery") }
    fn refreshed(&mut self,_observed:u32)->Result<Option<GameState>>{Ok(None)}
    fn query(&mut self,q:Query)->Result<Query>;
    fn pair(&mut self,a:Query,b:Query)->Result<(Query,Query)>{Ok((self.query(a)?,self.query(b)?))}
    fn write(&mut self,order:Order,reason:&str)->bool;
    fn hold_marker(&self)->bool;
    fn ore_escape(&self)->bool{false}
    fn signals(&self)->Option<Vec<crate::bridge::Marker>>{None}
    fn reject(&mut self,_u:&Object,_reason:&str,_cause:&str,_goal:Option<Pos>){}
    fn stale_tree(&mut self,_key:Key){}
    fn observe(&mut self,_row:serde_json::Value){}
}

#[derive(Debug,Copy,Clone,PartialEq,Eq)]
enum Kind{Deploy,Undeploy,Move,Crush,AttackMove,Pressure,Sentry,Hold,Attack,Tree,Radiate,Harvest,FighterReturn}
use Kind::*;
impl Kind{
    fn route(self)->bool{matches!(self,Move|Crush|AttackMove|Pressure)}
    fn active(self,u:&Object)->bool{u.current_mission==2||self==AttackMove&&u.current_mission==29}
}
impl Action{
    fn kind(&self)->Kind{
        if self.limits.cycle.is_some(){return Radiate}
        if self.limits.harvest{return Harvest}
        if self.limits.fighter_return{return FighterReturn}
        if let Some(want)=self.limits.toggle{if want{Deploy}else{Undeploy}}else if self.limits.sentry{Sentry}else if self.limits.pressure{Pressure}else if self.limits.crush{Crush}
        else if self.limits.attack_move{AttackMove}else if self.purpose==Purpose::Tree{Tree}
        else{match self.step{Step::Move{..}=>Move,Step::Attack=>Attack,Step::Hold=>Hold,_=>unreachable!("unresolved tactical action")}}
    }
    fn exact(&self)->bool{matches!(self.step,Step::Move{exact:true,..})}
    fn max(&self)->f64{if let Step::Move{max,..}=self.step{max}else{0.}}
    fn redirect(&mut self,p:Pos,stop:f64,max:f64){
        if let Step::Move{goal,stop:s,max:m,..}=&mut self.step{*goal=p;*s=stop;*m=max;}
        if let Some(a)=&mut self.precise{a.0=vector(p);}
    }
    fn candidates(&self)->Vec<Vector>{
        if let Some(a)=&self.precise{return a.1.clone()}
        if let Step::Move{alternatives,..}=&self.step{return alternatives.iter().copied().map(vector).collect()}
        vec![]
    }
    // The guard fallback carries the same role prefix, but a tree cannot
    // acquire or renew the native lease reserved for an enemy building.
    fn focused_building(&self)->bool{
        self.purpose==Purpose::Fire&&self.reason=="HUANGGUA:nearest building"
    }
    fn protected(&self)->bool{self.limits.radiation||self.tower_safe}
    fn guarded(&self)->bool{self.limits.refinery_source.is_some()||self.protected()||self.escaping||!self.threats.is_empty()}
    fn direction(&self)->bool{self.reason.starts_with("T1TANK:advance direction (")&&!self.limits.rerouted}
    fn far(&self)->bool{self.reason=="T1TANK:advance far side"||self.direction()}
    fn formation(&self)->bool{
        (self.reason.starts_with("T1TANK:")||self.reason.starts_with("DOGTANK:"))&&
        (self.reason.contains(":formation assemble")||self.reason.contains(":formation support"))
    }
    fn support(&self)->bool{self.reason.contains(":formation support")&&!self.limits.rerouted}
    fn control(&self,v:&View,u:&Object)->bool{
        u.object_type!=6&&(self.protected()&&u.object_type!=15||matches!(role(v,u),"T1TANK"|"YURITANK"|"WUZHI")||
            ["T1TANK:","WUZHI:","DRON:","CLIFF:"].iter().any(|prefix|self.reason.starts_with(prefix))||
            self.reason=="DESO:priority focus"&&u.object_type!=15)
    }
    fn protected_hold(&self,v:&View,u:&Object)->bool{self.control(v,u)||u.object_type==15&&self.protected()}
    fn matches_destination(&self,u:&Object,goal:Pos)->bool{
        // A missing protobuf message still exposes a default coordinate.
        self.active_destination(u,goal,Some(point_of(u.destination)))
    }
    fn active_destination(&self,u:&Object,goal:Pos,observed:Option<Pos>)->bool{
        let Some(destination)=observed else{return true};
        let actual=road::cell(destination);let expected=road::cell(goal);
        actual==expected||self.kind()==Move&&self.reason.starts_with("WUZHI:")&&u.movement_domain==3&&u.current_mission==2&&
            (actual.0-expected.0).abs().max((actual.1-expected.1).abs())<=1
    }
}

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
struct Signature{uid:u32,kind:Kind,cell:Option<Pos>,target:Key,stationary:bool}
#[derive(Debug,Clone,Copy)]
struct Route{uid:u32,kind:Kind,goal:Vector,stop:f64,max:f64,actual:Pos,frame:u32,leg_since:u32}
struct TowerExit{unit:u32,issued:u32,cell:Pos,tower:Key}
#[derive(Default)]
pub(in crate::brain) struct Dispatch{
    tower_exits:HashMap<Ptr,Vec<TowerExit>>,
    session:Option<(u64,Ptr)>,frame:u32,sent:HashMap<Ptr,(i64,Signature)>,
    // The queue is ordered by the last accepted write to an address.
    // Keep only that timestamp when a different unit occupies the address.
    reused_at:HashMap<Ptr,i64>,
    posture_acks:HashMap<Ptr,(u32,Kind,u32)>,
    progress:HashMap<Ptr,(u32,Pos,u32)>,routes:HashMap<Ptr,Route>,aims:HashMap<Ptr,Key>,
    traffic:HashMap<Ptr,traffic::Traffic>,
    preview:HashMap<Ptr,(u32,Action,Signature)>,
}
impl Director{
    fn support_ok<'a>(&self,v:&View<'a>,u:&'a Object,goal:Pos)->bool{
        let Some(s)=self.roster.squads.iter().find(|s|self.awareness.formations.get(&s.id).is_some_and(|g|g.support.contains(&identity(u))))else{return false};
        let empty=HashSet::new();
        let blocked=if matches!(s.state.task,Assignment::Far|Assignment::Direction){&s.state.route.forbidden}else{&empty};
        formation::support_path(v,&self.awareness,u,vector(goal),blocked)
    }
    pub(super) fn allowed<'a>(&self,v:&View<'a>,u:&'a Object,a:&Action,p:Pos,terrain:bool)->bool{
self.checked_leg(v,u,a,p,terrain,None)
    }
    fn checked_leg<'a>(&self,v:&View<'a>,u:&'a Object,a:&Action,p:Pos,terrain:bool,route:Option<(&Probe,&Probe)>)->bool{
        if let Some(facility)=a.limits.factory_gate{
            if terrain||a.kind()!=Move||blocked_gate(v,u)!=Some(facility)||!gate_step(v,u,p)||
                !(a.goal()==Some(vector(p))||a.candidates().contains(&vector(p))){return false}
        }
        if !a.threats.is_empty(){
            let threats:Vec<_>=a.threats.iter().filter_map(|&(ptr,r)|v.snap.index.get(&ptr).map(|&t|(t,r))).collect();
            if threats.len()!=a.threats.len()||!interrupt::spider_safe(raw(u),p,&threats){return false}
        }
        if a.limits.refinery_source.is_some(){
            if terrain||!a.dock_path(v,u,vector(p))||!route.is_some_and(|(q,r)|q.max_cells.is_finite()&&direct_reply(u,p,q,r)){return false}
            let cost=Cost::new(v,u,&[],&self.protection);let here=vector(raw(u));let end=vector(p);
            return cost.rad_safe(here,end,false)&&cost.defended(here,end,&[])
        }
        if !a.protected()&&!a.escaping{return true}
        let cost=Cost::new(v,u,&a.limits.permit,&self.protection);let here=vector(raw(u));let end=vector(p);
        if terrain{
            return !a.safety&&!a.escaping&&a.threats.is_empty()&&!a.limits.escape&&a.budget.is_some_and(|(q,_)|
                road::cell(p)==road::cell(q)&&a.max()>=0.6&&a.max()<=cost.budget(vector(q),a.max()))
        }
        if let Some(limit)=a.limits.cost{return a.goal().is_some_and(|q|cost.allowed(v,u,end,q,limit))}
        let direct=||a.limits.factory_gate.is_some()||march::direct_to(v,u,end,None)||
            (u.pointer_house==v.h.self_||self.awareness.owners.contains(&u.pointer_house))&&route.is_some_and(|(q,r)|product_leg(v,u,a,p,q,r))||
            a.exact()&&(a.limits.egress&&a.kind()==Pressure||
                a.limits.guard_exit&&matches!(a.kind(),Move|Pressure)&&a.purpose==Purpose::Guard&&a.target==0&&u.target_object==0&&
                a.candidates().iter().any(|&q|road::cell(coordinates(q))==road::cell(p)))&&march::foundation_exit(v,u,p);
        if a.limits.radiation&&(!cost.rad_safe(here,end,a.limits.escape)||!direct()){return false}
        if a.tower_safe&&(!cost.defended(here,end,&a.limits.permit)||cost.exposure.defended()&&!direct()){return false}
        if a.escaping{
            let foes:Vec<_>=avoidance::pursuers(v,u).into_iter().map(|(t,_)|t).collect();
            let mut g=withdraw::Geometry::new(v,u,&foes);g.specialize(v,&foes);
            if !g.mobile(end){return false}
        }
        !(a.safety&&a.kind()==Move)||direct()
    }
    fn complete<'a>(&self,v:&View<'a>,u:&'a Object,a:&Action)->Option<Action>{
        let (q,limit)=a.budget?;
        if a.kind()!=Move||a.safety||a.limits.egress||a.escaping||!a.threats.is_empty()||a.limits.escape||!a.reason.starts_with("T1TANK:assemble"){return None}
        let budget=Cost::new(v,u,&[],&self.protection).budget(vector(q),limit);
        if budget<0.6||budget<limit&&(u.current_mission!=2||gap(point_of(u.destination),q)>budget){return None}
        let mut alt=a.clone();alt.step=Step::Move{goal:q,exact:a.exact(),stop:0.,max:budget,alternatives:vec![]};
        alt.precise=None;alt.limits.cost=None;alt.limits.permit.clear();alt.tower_safe=true;
        alt.limits.radiation=true;alt.limits.rerouted=false;
        Some(alt)
    }
    fn taken(&self,p:Ptr)->bool{
        // Flag commands own their selected actors. The exclusion there
        // applies to regular plans, not to the selected actor's own order.
        self.awareness.excluded.contains(&p)&&!self.flags.selected.contains_key(&p)
    }
    fn far_index(&self,v:&View,u:&Object,planned:Pos)->Option<usize>{
        let p=u.pointer_self;
        if self.identities.get(&p).is_some_and(|&id|id!=u.unique_id){return None}
        if self.awareness.excluded.contains(&p)||!matches!(role(v,u),"T1TANK"|"YURITANK"){return None}
        self.roster.squads.iter().position(|s|matches!(s.state.task,Assignment::Far|Assignment::Direction)&&
            !s.retreat&&!s.state.released&&s.members.contains(&p)&&!s.rear.contains(&p)&&s.state.route.goals.get(&p)==Some(&planned))
    }
    #[cfg(test)]
    pub(super) fn playback_vehicle_leg(&mut self,v:&View,u:&Object,a:&Action,actual:Pos,answers:&[(Pos,bool,bool,Option<Pos>)])->bool{
        if a.kind()!=Move||!matches!(role(v,u),"T1TANK"|"YURITANK"){return false}
        let Some(goal)=a.goal()else{return false};let planned=coordinates(goal);
        if a.safety{
            return self.accepted_leg(v.f,u.pointer_self,u.unique_id,planned,actual,&a.reason)
        }
        if !a.far()||!answers.iter().any(|&(q,valid,reach,_)|q==planned&&valid&&!reach){return false}
        for &(q,valid,reach,p) in answers{
            if valid&&reach&&p==Some(actual)&&self.far_ok(v,u,a,q,actual){
                let i=self.far_index(v,u,planned).unwrap();
                self.roster.squads[i].state.route.goals.insert(u.pointer_self,q);
                return true
            }
        }
        false
    }
    fn far_ok<'a>(&self,v:&View<'a>,u:&'a Object,a:&Action,requested:Pos,actual:Pos)->bool{
        let Some(i)=a.goal().and_then(|g|self.far_index(v,u,coordinates(g)))else{return false};
        let route=&self.roster.squads[i].state.route;
        !a.safety&&a.kind()==Move&&a.candidates().contains(&vector(requested))&&route.path.as_ref().is_some_and(|r|r.contains(&requested))&&
            !v.w.trees.contains(&road::cell(actual))&&march::direct(v,u,actual,&route.forbidden)&&Exposure::new(v,u).segment(raw(u),actual)
    }
}

struct Pending{
    p:Ptr,a:Action,terrain:bool,original:Option<Action>,kept:Option<Pos>,gun:Option<Key>,side:Option<usize>,q:Probe,
    stalled_post:Option<Pos>,short_turn:Option<Pos>,
    // A planner exclusion already present on admission is not a new task
    // takeover. The original route still has to be validated in that case.
    taken_before:bool,
}
fn probe(u:&Object,aim:Key)->Probe{
    Probe{unit:u.pointer_self,unique_id:u.unique_id,owner:u.pointer_house,target:aim.0,target_id:aim.1,..Default::default()}
}
fn with_goal(q:&Probe,a:&Action)->Probe{
    let mut r=q.clone();r.goal=a.goal().map(|g|coords(coordinates(g)));r.stop_cells=a.stop();r.max_cells=a.max();
    // This 2-D path probe alone carries the negative factory UID in Z.
    // The native query validates the live door and can only check one edge.
    if let (Some(g),Some((_,uid)))=(&mut r.goal,a.limits.factory_gate){g.z=-(uid as i32);}
    r
}
fn gun(v:&View,u:&Object,a:&Action)->Option<Key>{
    if !matches!(a.kind(),Move|Crush)||!u.opportunity_fire{return None}
    let disk=v.w.name(u)=="DISK";
    let valid=|t:&Object|(!disk||t.object_type!=6)&&v.in_range(u,t);
    if let Some(t)=v.snap.index.get(&a.target).filter(|t|valid(t)){return Some(identity(t))}
    let group:Vec<_>=v.enemy.iter().copied().filter(|t|valid(t)).collect();
    contact::best(v,u,&group,"",f64::INFINITY,true,true,None).map(identity)
}
impl Dispatch{
    pub(in crate::brain) fn posture_ack(&mut self,q:Order,issued:u32,received:u32){
        let kind=match q.kind{1=>Kind::Deploy,2=>Kind::Undeploy,_=>return};
        if self.sent.get(&q.actor).is_some_and(|(at,s)|*at==i64::from(issued)&&s.kind==kind&&s.uid==q.heap){
            self.posture_acks.insert(q.actor,(q.heap,kind,received));
        }
    }
    // Event 9 is asynchronous. Let the current planner request a retry only
    // after observing that the acknowledged transition has not taken effect.
    fn posture_missing(&self,u:&Object,kind:Kind,frame:u32)->bool{
        matches!(kind,Kind::Deploy|Kind::Undeploy)&&u.object_type==15&&
            self.posture_acks.get(&u.pointer_self).is_some_and(|&(uid,k,ack)|
                u.unique_id==uid&&k==kind&&frame>ack)&&u.current_mission!=16&&
            !u.deploying&&!u.undeploying&&u.deployed!=(kind==Kind::Deploy)
    }
    pub(in crate::brain) fn retry_posture(&mut self,order:Order,frame:u32){
        let kind=match order.kind{1=>Kind::Deploy,2=>Kind::Undeploy,_=>return};
        // Forget only this rejected attempt. A newer mission, including
        // another posture request or a new occupant, keeps its full state.
        if self.sent.get(&order.actor).is_some_and(|(at,s)|
            *at==i64::from(frame)&&s.kind==kind&&s.uid==order.heap){
            self.sent.remove(&order.actor);
        }
    }
    fn last(&self,p:Ptr)->i64{self.sent.get(&p).map_or(-10000,|a|a.0)}
    fn queue_time(&self,p:Ptr)->i64{
        self.sent.get(&p).map(|a|a.0).or_else(||self.reused_at.get(&p).copied()).unwrap_or(-10000)
    }
    fn retain_queue(&mut self,occupant:impl Fn(&Ptr)->Option<u32>){
        if !self.reused_at.is_empty(){self.reused_at.retain(|p,_|occupant(p).is_some());}
        self.sent.retain(|p,(time,s)|match occupant(p){
            Some(uid) if uid==s.uid=>true,
            Some(_)=>{self.reused_at.insert(*p,*time);false}
            None=>false,
        });
    }
    fn active<'a>(&self,v:&View<'a>,ctx:&Director,u:&'a Object,a:&Action,terrain:bool)->Option<Pos>{
        let id=u.pointer_self;let r=self.routes.get(&id)?;let goal=a.goal()?;
        if (r.uid,r.kind)!=(u.unique_id,a.kind())||!r.kind.route()||r.stop!=a.stop()||length(goal,r.goal)>1.||!r.kind.active(u)||
            !a.matches_destination(u,r.actual){return None}
        if r.max!=a.max()&&!((a.far()||a.reason=="reinforce squad"&&a.tower_safe&&!a.safety&&!a.limits.rerouted&&a.limits.cost.is_none()&&a.stop()==0.)&&
            r.kind==Move&&goal==r.goal&&a.max()==d(goal,raw(u))+1.){return None}
        let age=v.f.saturating_sub(self.progress[&id].2);let refresh=interval(v);
        if age>=refresh&&(elapsed(v.f,self.last(id))>=refresh||r.kind==Pressure&&v.f.saturating_sub(r.frame)>=refresh){return None}
        if a.support()&&!ctx.support_ok(v,u,r.actual)||a.guarded()&&!ctx.allowed(v,u,a,r.actual,terrain){return None}
        Some(r.actual)
    }
    // Another controller can change both the mission and the destination
    // while combat planning is suspended. Do not reuse the pre-claim route.
    pub(in crate::brain) fn external_order(&mut self, p:Ptr, frame:u32)->u32 {
        self.sent.remove(&p);
        self.reused_at.remove(&p);
        self.posture_acks.remove(&p);
        self.tower_exits.remove(&p);
        self.progress.remove(&p);
        self.aims.remove(&p);
        self.routes.remove(&p);
        self.traffic.remove(&p);
        self.preview.remove(&p);
        self.frame.max(frame).saturating_add(150)
    }
    // Deployment interrupts walking even if the last escape was accepted.
    // Follow the observed destination, which can lag a newer order on the wire.
    fn leaving_tower(&self,v:&View,u:&Object)->bool{
        let Some(legs)=self.tower_exits.get(&u.pointer_self)else{return false};
        let Some(q)=u.destination else{return false};
        if u.current_mission!=2||u.deployed||u.transporter!=0||!live(u)||u.pointer_house!=v.h.self_||
            self.progress.get(&u.pointer_self).is_none_or(|&(id,_,f)|id!=u.unique_id||v.f.saturating_sub(f)>=interval(v)){return false}
        let cell=road::cell((q.x,q.y));
        let cover=Exposure::new(v,u);
        cover.towers.iter().any(|t|legs.iter().any(|leg|
            leg.unit==u.unique_id&&leg.cell==cell&&leg.tower==identity(t.tower))&&cover.covered(t,vector(raw(u)),0.))
    }
    fn prepare(&mut self,v:&View,ctx:&Director,orders:Actions,excluded:&HashSet<Ptr>)->Vec<Pending>{
        self.preview.retain(|_,(f,_,_)|*f==v.f);
        let mut pending=vec![];let mut occ=traffic::Occupants::default();
        for (p,mut a)in orders{
            let Some(&u)=v.snap.index.get(&p)else{continue};
            // A previously planned order may outlive the pickup.
            if u.pointer_house!=v.h.self_||excluded.contains(&p)||crate::brain::fire::order_locked(v.snap,u){continue}
            if self.preview.get(&p).is_some_and(|(_,intent,s)|intent==&a&&self.sent.get(&p)==Some(&(i64::from(v.f),*s))){continue}
            if let Some(step)=yield_gate(v,u,&a){a=step;}
            let uid=u.unique_id;let mut original=None;
            if let Some(alt)=ctx.complete(v,u,&a){original=Some(std::mem::replace(&mut a,alt));}
            let terrain=original.is_some();let kind=a.kind();
            // Until the director has bound a battlefield, an explicit
            // crush target is the only target supplied by the caller.
            let gun=if kind==Crush && ctx.session.is_none(){None}else{gun(v,u,&a)};
            let aim=if kind==Move&&u.opportunity_fire{gun.unwrap_or_default()}else if v.can_aim(u,a.target){a.identity(v)}else{(0,0)};
            if self.progress.get(&p).is_none_or(|&(id,last,_)|id!=uid||gap(last,raw(u))>=0.0625){self.progress.insert(p,(uid,raw(u),v.f));}
            if a.limits.guard_exit&&!a.safety&&matches!(kind,Move|Pressure)&&u.current_mission==2&&u.speed_percentage>0.&&
                u.destination.is_some_and(|g|(g.x,g.y)!=(0,0)&&march::open(v,road::cell((g.x,g.y))))&&
                v.f.saturating_sub(self.progress[&p].2)<interval(v){continue}
            if kind==Deploy&&u.object_type==15&&!a.safety&&!a.limits.egress&&self.leaving_tower(v,u){continue}
            if let Some(alt)=self.detour(v,u,&a,ctx,&mut occ){original=Some(std::mem::replace(&mut a,alt));}
            let short_turn=occ.short_turn.take();
            let kept=self.active(v,ctx,u,&a,terrain);
            if kept.is_some(){
                if !matches!(kind,Crush|Pressure){
                    let clear=kind==Move&&a.control(v,u)&&aim.0==0&&self.aims.contains_key(&p);
                    if !clear&&(aim.0==0||!u.opportunity_fire||self.aims.get(&p)==Some(&aim)&&u.target_object==aim.0){continue}
                }
            }else if kind==Hold&&idle(u)&&(!a.protected_hold(v,u)||self.sent.get(&p).is_some_and(|(_,s)|s.uid==uid&&s.kind==Hold)){continue}
            let mut q=probe(u,aim);
            if a.goal().is_some()&&kept.is_none(){q=with_goal(&q,&a);}
            else if kind==Hold&&a.limits.hold_probe_max>0.&&a.safety{
                if let Some((point,_))=&a.precise{
                    q.goal=Some(coords(coordinates(*point)));q.max_cells=a.limits.hold_probe_max;
                }
            }
            let stalled_post=if kind==Pressure&&a.purpose==Purpose::Guard&&a.reason.ends_with(":frontier")&&
                idle(u)&&u.speed_percentage==0.&&u.target_object==0&&u.destination.is_none_or(|q|(q.x,q.y)==(0,0)){
                self.routes.get(&p).filter(|r|r.kind==Pressure&&r.uid==uid&&Some(r.goal)==a.goal()&&
                    v.f.saturating_sub(r.leg_since.max(self.progress[&p].2))>=interval(v)).map(|r|road::cell(r.actual))
            }else{None};
            pending.push(Pending{p,taken_before:ctx.taken(p),a,terrain,original,kept,gun,side:None,q,stalled_post,short_turn});
        }
        pending.sort_by_key(|i|(!i.a.safety,!i.a.reason.starts_with("COORD:"),self.queue_time(i.p),i.p));
        pending
    }
}
fn backup(q:&Probe,goal:Vector,start:Pos,limited:bool)->Probe{
    let mut other=q.clone();let mut pos=coords(coordinates(goal));
    if let Some(g)=q.goal.filter(|g|g.z<0){pos.z=g.z;}
    other.goal=Some(pos);
    other.max_cells=if limited{q.max_cells.min(d(goal,start)+1.)}else{2f64.max(d(goal,start)*1.5)};other
}
fn independent(a:&Action)->bool{
    let escape=a.safety&&(a.reason=="T1TANK:formation point under fire"||a.limits.rerouted&&matches!(a.reason.as_str(),
        "T1TANK:formation point under fire:radiation detour"|"T1TANK:formation point under fire:radiation escape"));
    !a.limits.egress&&a.budget.is_none()&&a.threats.is_empty()&&(!a.reason.contains(":formation")||escape||!a.safety&&a.formation())&&
        !a.reason.contains("far side")
}
fn first(i:&Pending,u:&Object,index:usize)->Option<ManeuverInitialRecovery>{
    let a=&i.a;
    if i.q.goal.is_none()||!matches!(a.kind(),Move|Pressure)||u.movement_domain!=1||
        !(a.limits.radiation||a.limits.cost.is_some())||i.terrain||!independent(a){return None}
    let mut alts:Vec<_>=a.candidates().into_iter().take(4).map(|p|backup(&i.q,p,raw(u),a.tower_safe)).collect();
    let valid=|p:&Probe|p.max_cells>0.&&p.max_cells<=12.&&(0.0..=1.).contains(&p.stop_cells);
    let mut following=alts.split_off(2.min(alts.len()));
    if alts.is_empty()||!alts.iter().all(valid){return None}
    if !following.iter().all(valid){following.clear();}
    Some(ManeuverInitialRecovery{primary_index:index as u32,probes:alts,following})
}
impl Pending{
    fn split(pending:Vec<Self>)->Vec<(Vec<Self>,Query)>{
        let mut result=vec![];let mut batch:Vec<Self>=vec![];let(mut n,mut paths)=(0,0);
        for i in pending{
            let path=usize::from(i.q.goal.is_some());
            let cost=1+usize::from(i.side_shot().is_some());
            if paths+path>4||n+cost>24||batch.last().is_some_and(|prev|prev.a.safety!=i.a.safety){
                result.push((std::mem::take(&mut batch),Query::default()));n=0;paths=0;
            }
            batch.push(i);paths+=path;n+=cost;
        }
        if !batch.is_empty(){result.push((batch,Query::default()));}
        result
    }
    fn side_shot(&self)->Option<Key>{self.gun.filter(|&t|self.a.kind()==Crush&&t!=weapon(&self.q))}
}
fn request(v:&View,batch:&mut [Pending])->Query{
    let mut q=Query::default();
    for (index,i)in batch.iter().enumerate(){
        q.probes.push(i.q.clone());
        if q.initial_recovery.len()<4{
            if let Some(group)=first(i,v.snap.index[&i.p],index){q.initial_recovery.push(group);}
        }
    }
    for i in batch{
        if let Some(key)=i.side_shot(){i.side=Some(q.probes.len());q.probes.push(probe(v.snap.index[&i.p],key));}
    }
    q
}
pub(super) fn validate(input:&Query,reply:&Query)->Result<HashMap<Ptr,Checked>>{
    ensure!(reply.version==1&&input.probes.len()==reply.probes.len(),"ManeuverQuery version/count mismatch");
    let matches=|qs:&[Probe],rs:&[Probe]|qs.len()==rs.len()&&qs.iter().zip(rs).all(|(q,r)|(q.unit,q.unique_id,q.target)==(r.unit,r.unique_id,r.target));
    ensure!(matches(&input.probes,&reply.probes),"unmatched movement reply");
    let mut checked=HashMap::new();
    for group in &reply.initial_recovery{
        let prop=input.initial_recovery.iter().find(|p|p.primary_index==group.primary_index).context("unsolicited route recovery")?;
        let index=group.primary_index as usize;let r=reply.probes.get(index).context("recovery index")?;
        ensure!(r.valid&&!r.reachable&&!checked.contains_key(&r.unit)&&matches(&prop.probes,&group.probes),"invalid primary for recovery");
        let mut cache=VecDeque::from([(prop.probes.clone(),group.probes.clone())]);
        if !group.following.is_empty(){
            ensure!(prop.probes.len()==2&&group.probes.iter().all(|p|p.valid&&!p.reachable)&&matches(&prop.following,&group.following),"invalid recovery continuation");
            cache.push_back((prop.following.clone(),group.following.clone()));
        }
        checked.insert(r.unit,cache);
    }
    Ok(checked)
}
fn ask(io:&mut impl Native,probes:&[Probe],checked:&mut Checked)->Result<Vec<Probe>>{
    if let Some((requests,response))=checked.pop_front(){
        if requests==probes{return Ok(response)}
        checked.clear();
    }
    let q=Query{probes:probes.to_vec(),..Default::default()};
    let r=io.query(q.clone())?;validate(&q,&r)?;Ok(r.probes)
}

fn shorter(a:&Action,u:&Object,q:&Probe)->Vec<Probe>{
    let reinforce=u.object_type==1&&a.kind()==Move&&a.reason=="reinforce squad"&&!a.safety;
    let returning=u.object_type==15&&a.purpose==Purpose::Guard&&a.safety&&a.reason.ends_with(":frontier")&&
        a.kind()==Pressure&&!a.limits.guard_exit&&!u.deployed&&!u.deploying&&!u.undeploying&&u.target_object==0&&a.target==0;
    if !(reinforce||returning)||!a.tower_safe||a.escaping||a.limits.egress||!a.threats.is_empty()||
        a.limits.radiation||a.limits.rerouted||a.limits.escape||a.limits.cost.is_some()||a.budget.is_some()||a.exact()||
        !a.candidates().is_empty()||q.max_cells<=0.||u.movement_domain!=1{return vec![]}
    let Some(goal)=a.goal()else{return vec![]};let dist=d(goal,raw(u));let remaining=dist-a.stop();if remaining<3.{return vec![]}
    let mut result=vec![];
    for step in [8f64.min(remaining*0.6),3f64.min(remaining*0.3)]{
        let p=mid(circles::cell(escort::toward(vector(raw(u)),goal,step)));
        if d(goal,p)<dist-0.6{
            let mut r=backup(q,vector(p),raw(u),true);r.stop_cells=0.;
            if !result.contains(&r){result.push(r);}
        }
    }
    result
}

fn circle_fan<'a>(v:&View<'a>,ctx:&Director,u:&'a Object,a:&Action,q:&Probe)->Vec<Probe>{
    let cost=Cost::new(v,u,&a.limits.permit,&ctx.protection);let src=vector(raw(u));let mut sorted=vec![];
    for r in [2.,4.]{
        for n in 0..8{
            let angle=n as f64*std::f64::consts::PI/4.;
            let p=mid(((src.0/256.+r*angle.cos())as i32,(src.1/256.+r*angle.sin())as i32));
            if !march::direct_to(v,u,vector(p),None){continue}
            let score=cost.penalty(vector(p))+cost.segment(src,vector(p))+2.*d(a.goal().unwrap(),p);
            sorted.push((score.to_bits(),p));
        }
    }
    sorted.sort_unstable();
    sorted.iter().take(12).map(|&(_,p)|{
        let mut r=q.clone();r.goal=Some(coords(p));r.stop_cells=0.;r.max_cells=gap(raw(u),p)+1.;r
    }).collect()
}

struct Outcome{kind:Kind,actual:Option<Pos>,far:Option<Pos>}
impl Director{
    pub(super) fn note_rejection(&mut self,v:&View,u:&Object,a:&Action){
        if !a.safety&&!a.limits.egress&&a.target!=0{
            if let Some(goal)=a.goal(){self.protection.rejection(v.f,u,a.approach_identity(v),goal);}
        }
    }
    fn resolve<'a>(&mut self,v:&View<'a>,u:&'a Object,i:&mut Pending,r:&mut Probe,io:&mut impl Native,window:&mut Window)->Result<Option<Outcome>>{
        let a=&mut i.a;let q=&mut i.q;let mut kind=a.kind();let mut actual=i.kept;let mut far=None;
        let reject=|io:&mut _,cause:&str|Native::reject(io,u,&a.reason,cause,q.goal.map(|c|(c.x,c.y)));
        if !r.valid{reject(io,"stale unit");return Ok(None)}
        if kind==Crush&&!r.can_crush{
            reject(io,"cannot crush");kind=if r.can_attack{Attack}else{Hold};actual=None;q.goal=None;
        }
        if let Some(requested)=q.goal{
            let goal=(requested.x,requested.y);
            let unsafe_leg=r.reachable&&!self.checked_leg(v,u,a,point_of(r.waypoint),i.terrain,Some((q,r)));
            if unsafe_leg{r.reachable=false;}
            if !r.reachable{
                io.reject(u,&a.reason,if unsafe_leg{"tower waypoint rejected"}else if r.search_exhausted{"route budget"}else{"no route"},Some(goal));
                if a.reason.starts_with("FRMOV:")&&!a.limits.rerouted{self.french.reject(v.f,u,goal);}
                if !r.search_exhausted{
                    if a.reason.starts_with("DOGTANK:screen"){self.rejected_escort(v,u,goal);}
                    self.note_rejection(v,u,a);
                    if a.limits.cost.is_some(){self.protection.reject_circle(v.f,u,a.goal().unwrap_or_else(||vector(goal)));}
                }
                let alts=a.candidates();
                let exterior=!a.safety&&kind==Move&&a.far()&&!alts.is_empty();
                let formation=!a.limits.rerouted&&kind==Move&&a.formation();
                if formation{self.reject_slot(v,u,goal,r.search_exhausted);}
                let mut retry=if !unsafe_leg&&!r.search_exhausted{shorter(a,u,q)}else{vec![]};
                let shortened=!retry.is_empty();
                if kind==Pressure{kind=Sentry}
                else if kind==Crush{kind=if r.can_attack{Attack}else{Hold}}
                else if formation{
                    kind=Hold;
                    io.reject(u,&a.reason,"formation advance cancelled",Some(goal));
                }
                else if (unsafe_leg||a.limits.radiation||a.limits.cost.is_some())&&!a.safety{kind=Hold;}
                else if !a.safety&&!exterior&&!a.limits.egress&&!shortened{
                    if r.search_exhausted||unsafe_leg||i.terrain||!alts.is_empty(){return Ok(None)}
                    let turns=dock_turn(v,u,a).into_iter().map(|p|{
                        let mut alt=backup(q,vector(p),raw(u),true);
                        alt.stop_cells=0.;alt.max_cells=gap(raw(u),p)+0.75;alt
                    }).collect::<Vec<_>>();
                    if turns.is_empty(){return Ok(None)}
                    let answers=window.query(io,i.p,&turns)?;
                    if !i.taken_before&&self.taken(i.p){return Ok(None)}
                    for (alt,res)in turns.iter().zip(answers){
                        let at=point_of(alt.goal);
                        if !res.valid||!res.reachable||point_of(res.waypoint)!=at||
                            !res.distance_cells.is_finite()||res.distance_cells<0.||res.distance_cells>alt.max_cells||
                            !self.checked_leg(v,u,a,at,false,Some((alt,&res))){continue}
                        if let Step::Move{exact,..}=&mut a.step{*exact=true;}
                        io.observe(serde_json::json!({"dock_turn":u.unique_id,"actor":i.p,"original":goal,"actual":at}));
                        *q=alt.clone();*r=res;break
                    }
                    if !r.reachable{return Ok(None)}
                }
                if !shortened{retry=alts.into_iter().map(|p|backup(q,p,raw(u),exterior||a.tower_safe)).collect();}
                'attempt:for group in retry.chunks(2){
                    let answers=window.query(io,i.p,group)?;
                    if !i.taken_before&&self.taken(i.p){return Ok(None)}
                    for (alt,res)in group.iter().zip(answers){
                        let p=point_of(res.waypoint);let start=raw(u);let aim=a.goal().unwrap_or_else(||vector(goal));
                        if !(res.valid&&res.reachable&&gap(start,p)>=0.6&&(!shortened||res.distance_cells<=alt.max_cells+1e-6&&d(aim,p)<d(aim,start)-0.6)&&
                            self.checked_leg(v,u,a,p,i.terrain,Some((alt,&res)))&&(!exterior||self.far_ok(v,u,a,point_of(alt.goal),p))){continue}
                        *q=alt.clone();*r=res;
                        if unsafe_leg||a.limits.radiation{kind=a.kind();}
                        if exterior{far=Some(point_of(q.goal));}
                        // Report the replacement separately from the original rejection.
                        // The new waypoint is still subject to the normal checks and queue admission.
                        io.reject(u,&a.reason,if exterior{"far route shortened"}else if shortened{"reinforcement shortened"}else{"escape rerouted"},Some(p));
                        break 'attempt
                    }
                }
                if !r.reachable&&!r.search_exhausted&&!i.terrain&&a.kind()==Pressure&&!a.exact()&&q.max_cells>0.{
                    if let Some(legs)=self.infantry.retry_march(v,u,a,a.goal().unwrap()){
                        let retry=legs.into_iter().filter(|&leg|leg!=goal&&!retry.iter().any(|alt|point_of(alt.goal)==leg))
                            .map(|leg|backup(q,vector(leg),raw(u),true)).collect::<Vec<_>>();
                        'march:for group in retry.chunks(2){
                            let answers=window.query(io,i.p,group)?;
                            if !i.taken_before&&self.taken(i.p){return Ok(None)}
                            for (alt,res)in group.iter().zip(answers){
                                let at=point_of(alt.goal);
                                if !res.valid||!res.reachable||point_of(res.waypoint)!=at||
                                    !(res.distance_cells<=alt.max_cells+1e-6)||!self.allowed(v,u,a,at,false){continue}
                                if let Step::Move{exact,..}=&mut a.step{*exact=true;}
                                io.observe(serde_json::json!({"march_turn":u.unique_id,"actor":i.p,"original":goal,"actual":at}));
                                *q=alt.clone();*r=res;break 'march
                            }
                        }
                    }
                }
                let dropped=i.stalled_post.filter(|&cell|r.reachable&&road::cell(point_of(r.waypoint))==cell);
                if (!r.reachable||dropped.is_some())&&!r.search_exhausted&&!i.terrain&&a.kind()==Pressure&&a.purpose==Purpose::Guard{
                    let legs=guard::post_turn(v,u,a,goal,i.stalled_post);
                    let turns=legs.into_iter().filter(|&leg|!retry.iter().any(|alt|point_of(alt.goal)==leg)).map(|leg|{
                        let mut alt=backup(q,vector(leg),raw(u),true);
                        if q.max_cells==0.{alt.max_cells=gap(leg,raw(u))+1.;}
                        alt.stop_cells=0.;alt
                    }).collect::<Vec<_>>();
                    'post:for group in turns.chunks(2){
                        let answers=window.query(io,i.p,group)?;
                        if !i.taken_before&&self.taken(i.p){return Ok(None)}
                        for (alt,res)in group.iter().zip(answers){
                            let at=point_of(alt.goal);
                            if !res.valid||!res.reachable||point_of(res.waypoint)!=at||
                                !(res.distance_cells<=alt.max_cells+1e-6)||!self.allowed(v,u,a,at,false){continue}
                            if let Step::Move{exact,..}=&mut a.step{*exact=true;}
                            io.observe(serde_json::json!({"post_turn":u.unique_id,"actor":i.p,"original":goal,"actual":at,"stalled":i.stalled_post}));
                            *q=alt.clone();*r=res;break 'post
                        }
                    }
                }
                if shortened&&!r.reachable{return Ok(None)}
                if !r.reachable&&!a.limits.egress&&u.movement_domain==1&&(a.limits.cost.is_some()||a.limits.radiation){
                    'circle:for group in circle_fan(v,self,u,a,q).chunks(4){
                        let answers=window.query(io,i.p,group)?;
                        if !i.taken_before&&self.taken(i.p){return Ok(None)}
                        for (alt,res)in group.iter().zip(answers){
                            let p=point_of(res.waypoint);
                            if !res.valid||!res.reachable||gap(raw(u),p)<0.7||!march::direct_to(v,u,vector(p),None){continue}
                            a.redirect(p,0.,alt.max_cells);
                            a.limits.cost=Some(Cost::new(v,u,&a.limits.permit,&self.protection).segment(vector(raw(u)),vector(p)));
                            if let Some(turn)=self.current.as_mut(){
                                if let Some(order)=turn.out.get_mut(&i.p){*order=a.clone();}
                                if let Some(order)=turn.priority.get_mut(&i.p){*order=a.clone();}
                                if let Some(order)=self.protection.urgent.get_mut(&i.p){*order=a.clone();}
                            }
                            *q=alt.clone();*r=res;kind=a.kind();
                            io.reject(u,&a.reason,"circle recovery",Some(p));
                            break 'circle
                        }
                    }
                }
                if !r.reachable{
                    if exterior{if !unsafe_leg{return Ok(None)}kind=Hold;}
                    if a.limits.egress||a.limits.refinery_source.is_some(){return Ok(None)}
                    if !r.search_exhausted{self.note_rejection(v,u,a);}
                    if a.safety{kind=Hold;io.reject(u,&a.reason,"unsafe advance cancelled",Some(goal));}
                }
            }
            if r.reachable{
                actual=Some(point_of(r.waypoint));if a.kind()==Pressure{kind=Pressure;}
            }
        }
        if let Some(p)=actual{
            if a.support()&&!self.support_ok(v,u,p){
                self.reject_slot(v,u,coordinates(a.goal().unwrap()),false);
                io.reject(u,&a.reason,"support waypoint rejected",Some(p));kind=Hold;actual=None;
            }else if a.guarded()&&!self.checked_leg(v,u,a,p,i.terrain,Some((q,r))){
                io.reject(u,&a.reason,"tower waypoint rejected",Some(p));kind=if kind==Pressure{Sentry}else{Hold};actual=None;
            }
        }
        if matches!(a.kind(),Attack|Tree)&&!r.can_attack{
            if a.stationary{kind=Hold;actual=None;io.reject(u,&a.reason,"stationary target lost",None);}
            else{
                if a.kind()==Tree{io.stale_tree(weapon(q));}
                io.reject(u,&a.reason,"invalid target",None);return Ok(None)
            }
        }
        if kind==Attack&&a.protected(){
            if u.object_type==15{kind=Sentry}else{a.stationary=!a.limits.contact;}
        }
        if (matches!(kind,Attack|Tree)&&a.stationary||kind==Sentry&&a.limits.radiation&&a.target!=0)&&!r.in_range{
            if q.target==a.target&&a.target!=0{self.protection.miss(v.f,u,a.identity(v));}
            kind=Hold;actual=None;io.reject(u,&a.reason,"stationary target out of range",None);
        }
        if actual.is_some_and(|p|gap(raw(u),p)<0.6&&(!a.exact()||point(u)==road::cell(p))){
            if a.limits.radiation&&a.stop()>0.&&!a.safety&&a.target!=0&&r.can_attack&&!r.in_range&&q.target==a.target{
                self.protection.miss(v.f,u,a.identity(v));
            }
            kind=if kind==Pressure{Sentry}else{Hold};
        }
        Ok(Some(Outcome{kind,actual,far}))
    }
}

impl Dispatch{
    fn needed(&self,v:&View,u:&Object,i:&Pending,r:&Probe,s:Signature,actual:Option<Pos>)->bool{
        let a=&i.a;let p=i.p;let elapsed=elapsed(v.f,self.last(p));let old=self.sent.get(&p).map(|o|o.1);
        let refresh=if matches!(s.kind,Pressure|Sentry|Radiate){30}else{interval(v)};
        let mut needs=old!=Some(s)||elapsed>=refresh||self.posture_missing(u,s.kind,v.f);
        let turn=self.traffic.get(&p).and_then(|t|t.waypoints.front()).is_some_and(|&goal|
            a.goal()==Some(vector(goal))&&actual.is_some()&&self.routes.get(&p).map(|r|r.actual)!=actual);
        if let Some(prev)=old.filter(|prev|!turn&&matches!(s.kind,Move|AttackMove|Crush)&&Signature{cell:s.cell,..*prev}==s){
            if let (Some(x),Some(y))=(prev.cell,s.cell){
                if (x.0-y.0).abs().max((x.1-y.1).abs())<=2{
                    let active=s.kind.active(u)&&a.matches_destination(u,(x.0*128,x.1*128));
                    if active&&(elapsed<refresh||v.f.saturating_sub(self.progress[&p].2)<refresh){needs=false;}
                    if !active{needs=true;}
                }
            }
        }
        if matches!(s.kind,Attack|Tree)&&old==Some(s){
            needs=u.target_object!=i.q.target||if a.focused_building(){
                u.current_mission!=1||elapsed>=refresh.min(90)
            }else{a.control(v,u)&&!matches!(u.current_mission,1|2)};
        }
        if s.kind==Hold&&idle(u)&&(!a.protected_hold(v,u)||old==Some(s)){needs=false;}
        needs||s.kind==Move&&a.control(v,u)&&self.aims.contains_key(&p)&&(i.q.target==0||!r.can_attack)
    }
    fn deliver(&mut self,v:&View,ctx:&mut Director,io:&mut impl Native,i:Pending,r:&Probe,o:Outcome,side:Option<(&Probe,&Probe)>,preview:Option<Action>)->Result<()>{
        let p=i.p;let u=v.snap.index[&p];let uid=u.unique_id;let q=&i.q;let a=&i.a;let kind=o.kind;
        let s=Signature{uid,kind,cell:o.actual.map(scale),target:if matches!(kind,Move|Crush){(0,0)}else{weapon(q)},stationary:a.stationary};
        let mut accepted=false;
        let unit=|k|Order::unit(v.h.array_index,u,k);
        let aim=|mut order:Order,key:Key|{order.target=key.0;order.flag=key.1;order};
        if self.needed(v,u,&i,r,s,o.actual){
            if !a.safety&&ctx.check_markers(io){return Ok(())}
            let order=match kind{
                Deploy|Undeploy=>{
                    if u.deployed==(kind==Deploy){return Ok(())}
                    Order::posture(v.h.array_index,u,kind==Deploy)
                }
                Attack|Tree=>{
                    let code=if a.stationary{0x76}else if a.focused_building(){0x7b}else if kind==Attack&&a.control(v,u){0x78}else{1};
                    aim(unit(code),weapon(q))
                }
                Move|Crush|AttackMove|Pressure=>{
                    let code=if kind==AttackMove{29}else if kind==Pressure{0x79}
                        else if (kind==Move||kind==Crush&&a.tower_safe)&&a.control(v,u){0x77}else{2};
                    let (x,y)=o.actual.context("missing validated route")?;
                    let order=unit(code).pos(x,y);
                    if a.limits.egress && a.limits.factory_source.is_some() && kind==Move{
                        factory_order(v,u,a.limits.factory_source,q,r,order)
                    }else{order}
                }
                Radiate=>{
                    let (x,y)=a.limits.cycle.context("missing radiation target")?;
                    unit(0x7d).pos(x,y)
                }
                Harvest=>unit(10),
                FighterReturn=>aim(unit(7),weapon(q)),
                Sentry=>if r.can_attack{aim(unit(0x7a),weapon(q))}else{unit(0x7a)},
                Hold if a.protected()&&u.object_type==15=>unit(0x7a),
                Hold if a.control(v,u)=>{
                    let (x,y)=raw(u);let mut h=unit(0x77).pos(x,y);if io.hold_marker(){h.z=0x484f4c44;}h
                }
                Hold=>unit(13),
            };
            accepted=io.write(order,&a.reason);
            if accepted||matches!(kind,Sentry|Pressure|Hold){self.aims.remove(&p);}
            if accepted{
                if !self.posture_acks.is_empty(){self.posture_acks.remove(&p);}
                if !self.reused_at.is_empty(){self.reused_at.remove(&p);}
                let previous=self.sent.insert(p,(i64::from(v.f),s));
                if let Some(request)=preview.filter(|request|request.kind()==kind){
                    self.preview.insert(p,(v.f,request,s));
                }else{self.preview.remove(&p);}
                if a.limits.tower_exit&&kind==Pressure&&u.object_type==15{
                    if let Some(end)=o.actual{
                        let cell=road::cell(end);
                        let legs=self.tower_exits.entry(p).or_default();
                        legs.retain(|l|l.cell!=cell);
                        let cover=Exposure::new(v,u);
                        for t in &cover.towers{
                            if cover.covered(t,vector(raw(u)),0.){
                                legs.push(TowerExit{unit:uid,issued:v.f,cell,tower:identity(t.tower)});
                            }
                        }
                    }
                }else if !self.tower_exits.is_empty(){self.tower_exits.remove(&p);}
                let prior=self.routes.get(&p).copied();
                let drive=kind==Move&&u.object_type==1&&u.movement_domain==1&&prior.is_some_and(|r|r.uid==uid&&r.kind==kind);
                if !drive&&(kind!=Pressure||previous.map(|o|o.1)!=Some(s)){self.progress.insert(p,(uid,raw(u),v.f));}
                if kind.route(){
                    let actual=o.actual.unwrap();let planned=a.goal().context("missing planned endpoint")?;
                    // Only tank sorties take a native detour as their new retreat anchor.
                    // Other roles keep the precise intended endpoint across temporary bypasses.
                    if kind==Pressure{ctx.infantry.confirm(p,planned,vector(actual));}
                    let retreat=kind==Move&&a.safety&&matches!(role(v,u),"T1TANK"|"YURITANK")&&ctx.accepted_leg(v.f,p,uid,coordinates(planned),actual,&a.reason);
                    if let Some(new)=o.far{
                        if let Some(n)=ctx.far_index(v,u,coordinates(planned)){ctx.roster.squads[n].state.route.goals.insert(p,new);}
                    }
                    let route=Route{uid,kind,goal:if retreat{vector(actual)}else{o.far.map(vector).unwrap_or(planned)},
                        stop:a.stop(),max:if o.far.is_some(){q.max_cells}else{a.max()},actual,
                        // A fresh waypoint starts its own progress window. A
                        // repeated move to the same cell does not.
                        leg_since:prior.filter(|r|r.uid==uid&&r.kind==kind&&road::cell(r.actual)==road::cell(actual))
                            .map_or(v.f,|r|r.leg_since),
                        frame:if q.goal.is_some(){v.f}else{prior.map_or(v.f,|r|r.frame)}};
                    if let Some(primary)=i.original.as_ref().filter(|a|a.exact()&&a.direction()){
                        io.observe(serde_json::json!({"direction_bypass":uid,"original":primary.goal(),"actual":actual,"wing":primary.squad,"physical":self.traffic.get(&p).is_some_and(|t|t.physical)}));
                    }
                    self.routes.insert(p,route);
                }else{self.routes.remove(&p);}
            }else{io.reject(u,&a.reason,"queue or route unavailable",o.actual);}
        }
        if matches!(kind,Move|Crush)&&u.opportunity_fire{
            // Planned charges have an independent firing solution and
            // must recheck its range. A direct order has just the caller's
            // validated probe and still requires native attack permission.
            let (gun,result)=if kind==Crush && ctx.session.is_some(){
                if i.gun.is_none(){return Ok(())}
                let pair=side.unwrap_or((q,r));if !pair.1.valid||!pair.1.in_range{return Ok(())}pair
            }else{(q,r)};
            let key=weapon(gun);
            if key.0!=0&&result.can_attack&&(u.current_mission==2||accepted&&a.control(v,u))&&
                (self.aims.get(&p)!=Some(&key)||u.target_object!=key.0)&&io.write(aim(unit(0x7e),key),&a.reason){
                self.aims.insert(p,key);
            }
        }
        Ok(())
    }
    fn restore_turns(&mut self,v:&View,ctx:&Director,io:&mut impl Native,batch:&mut [Pending],result:&mut Query,window:&mut Window)->Result<()>{
        let mut restore=vec![];let mut requests=vec![];
        for (n,(i,r))in batch.iter().zip(&result.probes).enumerate(){
            let Some(original)=i.original.as_ref()else{continue};
            if i.q.goal.is_some()&&r.valid&&(!r.reachable||!r.distance_cells.is_finite()||r.distance_cells>i.a.max()+1e-6||
                original.exact()&&original.direction()&&i.a.goal()!=Some(vector(point_of(r.waypoint)))||
                !ctx.allowed(v,v.snap.index[&i.p],&i.a,point_of(r.waypoint),i.terrain)){
                let mut extra=None;
                if let Some(step)=i.short_turn.filter(|_|!i.terrain&&!r.reachable&&!r.search_exhausted){
                    let mut first=i.a.clone();
                    first.redirect(step,0.,gap(raw(v.snap.index[&i.p]),step)+1.);
                    extra=Some((first,step));
                }
                restore.push((n,extra));requests.push(with_goal(&i.q,original));
            }
        }
        if !requests.is_empty(){
            // Keep the complete original retry in its normal order. Share
            // the same read when the four-path window still has capacity.
            for (n,extra) in restore.iter().rev(){
                if let Some((first,_))=extra{requests.push(with_goal(&batch[*n].q,first));}
            }
            let mut replies=window.query(io,0,&requests[..requests.len().min(4)])?;
            if requests.len()>4{replies.extend(window.query(io,0,&requests[4..])?);}
            let mut results=requests.into_iter().zip(replies);
            for (n,extra) in restore{
                let i=&mut batch[n];let (base,reply)=results.next().unwrap();
                let failed=&result.probes[n];
                let mut rejected=!i.terrain&&failed.valid&&!failed.reachable&&!failed.search_exhausted;
                if let Some((first,step))=extra{
                    let (q,r)=results.next_back().unwrap();
                    rejected &= r.valid&&!r.reachable&&!r.search_exhausted;
                    if r.valid&&r.reachable&&!r.search_exhausted&&r.distance_cells.is_finite()&&
                        r.distance_cells<=first.max()+1e-6&&point_of(r.waypoint)==step&&
                        ctx.allowed(v,v.snap.index[&i.p],&first,step,false){
                        if let Some(t)=self.traffic.get_mut(&i.p).filter(|t|t.uid==i.q.unique_id&&
                            t.waypoints.front().is_some_and(|&p|i.a.goal()==Some(vector(p)))){
                            t.waypoints.push_front(step);t.frame=v.f;
                            i.a=first;i.q=q;result.probes[n]=r;
                            continue;
                        }
                    }
                }
                if let Some(t)=self.traffic.get_mut(&i.p){
                    // A valid negative for a turn into a neutral foundation is
                    // distinct from a timeout, an expired owner or a bad probe.
                    if rejected&&i.a.exact()&&i.a.direction()&&t.uid==i.q.unique_id&&
                        !v.snap.index[&i.p].on_bridge&&t.waypoints.front().is_some_and(|&leg|{
                            let cell=road::cell(leg);
                            i.a.goal()==Some(vector(leg))&&v.snap.occupied.contains(&cell)&&!v.snap.footprint().contains(&cell)
                        }){
                        if !t.physical{io.observe(serde_json::json!({"direction_foundation":i.q.unique_id,"requested":i.a.goal(),"wing":i.a.squad}));}
                        t.physical=true;
                    }
                    t.waypoints.clear();t.frame=v.f;
                }
                i.a=i.original.take().unwrap();i.terrain=false;i.q=base;result.probes[n]=reply;
            }
        }
        Ok(())
    }
    fn batch(&mut self,v:&View,ctx:&mut Director,io:&mut impl Native,mut batch:Vec<Pending>,q:Query,mut result:Query,window:&mut Window)->Result<()>{
        self.restore_turns(v,ctx,io,&mut batch,&mut result,window)?;
        let size=batch.len();let (primary,shots)=result.probes.split_at_mut(size);
        for (mut i,r)in batch.into_iter().zip(primary.iter_mut()){
            // Match the planner's request to its receipt, even if traffic
            // or an emergency fallback changes the waypoint sent to the game.
            let preview=ctx.preview().then(||i.original.as_ref().unwrap_or(&i.a).clone());
            let out=if !i.taken_before&&ctx.taken(i.p){None}else{ctx.resolve(v,v.snap.index[&i.p],&mut i,r,io,window)?};
            if !i.taken_before&&ctx.taken(i.p){
                // A new task may change both the mission and the destination.
                let p=&i.p;
                self.sent.remove(p);self.aims.remove(p);self.progress.remove(p);
                self.routes.remove(p);self.traffic.remove(p);
                continue
            }
            let Some(out)=out else{continue};
            let side=i.side.map(|slot|(&q.probes[slot],&shots[slot-size]));
            self.deliver(v,ctx,io,i,r,out,side,preview)?;
        }
        Ok(())
    }
    // A guard already knows how to leave an unmarked bank. A wing which
    // reached one while manoeuvring needs the same checked exit, but only
    // once idle with no target, movement, emergency or competing owner.
    pub(super) fn leave_stalled_bank(v:&View,ctx:&mut Director,actions:&mut Actions,excluded:&HashSet<Ptr>){
        for n in 0..actions.len(){
            let Some((&p,a))=actions.get_index(n)else{continue};
            if !matches!(a.step,Step::Hold)||a.kind()!=Hold||a.target!=0||a.safety||a.escaping||a.stationary||
                a.limits.escape||a.limits.egress||!a.threats.is_empty()||!a.reason.starts_with("T1TANK:")||excluded.contains(&p){continue}
            let Some(&u)=v.snap.index.get(&p)else{continue};
            if u.pointer_house!=v.h.self_||u.object_type!=1||!live(u)||!idle(u)||u.target_object!=0||
                crate::brain::fire::order_locked(v.snap,u){continue}
            ctx.stalled_wing(v,u,actions);
        }
    }
    fn execute(&mut self,v:&View,ctx:&mut Director,io:&mut impl Native,mut actions:Actions,excluded:&HashSet<Ptr>)->Result<()>{
        Self::leave_stalled_bank(v,ctx,&mut actions,excluded);
        let pending=self.prepare(v,ctx,actions,excluded);
        let mut queue=Pending::split(pending).into_iter().peekable();
        while let Some((mut first,_))=queue.next(){
            if !first[0].a.safety&&ctx.check_markers(io){break}
            let q=request(v,&mut first);let mut window=Window::default();
            let result=(||->Result<()>{
                if queue.peek().is_some_and(|(next,_)|next[0].a.safety==first[0].a.safety){
                    let (mut second,_)=queue.next().unwrap();let q2=request(v,&mut second);
                    let (a,b)=io.pair(q.clone(),q2.clone())?;
                    window.prepare(v,ctx,&first,&q,&a)?;window.prepare(v,ctx,&second,&q2,&b)?;
                    window.start(io)?;
                    self.batch(v,ctx,io,first,q,a,&mut window)?;self.batch(v,ctx,io,second,q2,b,&mut window)?;
                }else{
                    let a=io.query(q.clone())?;window.prepare(v,ctx,&first,&q,&a)?;window.start(io)?;
                    self.batch(v,ctx,io,first,q,a,&mut window)?;
                }
                Ok(())
            })();
            // Always finish submitted reads before reusing the slots.
            // An error from the operation takes precedence over cleanup.
            result.and(window.close(io))?;
        }
        self.traffic.retain(|p,t|self.routes.get(p).is_some_and(|r|r.uid==t.uid&&r.kind==Move));
        Ok(())
    }
    pub(in crate::brain) fn submit(&mut self,v:&View,ctx:&mut Director,io:&mut impl Native,commands:Commands,excluded:&HashSet<Ptr>)->Result<()>{
        self.consume(v,ctx,io,commands,excluded,true)
    }
    fn consume(&mut self,v:&View,ctx:&mut Director,io:&mut impl Native,mut commands:Commands,excluded:&HashSet<Ptr>,team_loop:bool)->Result<()>{
        let key=(v.snap.s.economy_session_id,v.h.self_);
        if self.session!=Some(key)||v.f<self.frame{*self=Self::default();self.session=Some(key);}
        self.frame=v.f;
        let occupant=|p:&Ptr|{
            if excluded.contains(p){return None}
            v.snap.index.get(p).filter(|u|!crate::brain::fire::order_locked(v.snap,u)&&
                (if team_loop{u.object_type!=6&&v.w.types.contains_key(&u.pointer_technotypeclass)}else{live(u)})&&
                u.pointer_house==v.h.self_).map(|u|u.unique_id)
        };
        let owned=|p:&Ptr,uid:u32|occupant(p)==Some(uid);
        self.posture_acks.retain(|p,(uid,_,_)|owned(p,*uid));
        if !self.tower_exits.is_empty(){
            let refresh=interval(v);
            self.tower_exits.retain(|p,legs|{
                legs.retain(|l|owned(p,l.unit)&&(v.f.saturating_sub(l.issued)<refresh||
                    v.snap.index[p].destination.is_some_and(|d|road::cell((d.x,d.y))==l.cell)&&
                    self.progress.get(p).is_some_and(|s|v.f.saturating_sub(s.2)<refresh)));
                !legs.is_empty()
            });
        }
        self.retain_queue(occupant);self.progress.retain(|p,s|owned(p,s.0));
        self.aims.retain(|p,_|self.progress.contains_key(p));self.routes.retain(|p,r|owned(p,r.uid));self.traffic.retain(|p,t|owned(p,t.uid));
        // A published urgent order consumes its actor even when the native queue was full.
        // Preview orders use a separate receipt lease and do not unconditionally consume it.
        let mut already=HashSet::new();
        for mut batch in commands.early{
            if team_loop{batch.retain(|p,_|already.insert(*p));}
            if !batch.is_empty(){self.execute(v,ctx,io,batch,excluded)?;}
        }
        commands.orders.retain(|p,_|!already.contains(p));
        self.execute(v,ctx,io,commands.orders,excluded)
    }
}

#[cfg(test)]
#[path="dispatch_tests.rs"] mod tests;

#[test]
fn reversing_magnetron_already_in_formation_does_not_request_an_empty_route() {
    let goal=mid((150,180));
    let mut a=Action::direct(Purpose::Fire,
        Step::Move{goal,stop:0.,exact:false,max:0.,alternatives:vec![]},0,
        "YURITANK:magnetron reverse");
    a.limits.attack_move=true;
    let mut travelling=a.clone();
    travelling.formation_slot("assemble",vector(goal),10.,false);
    assert_eq!(travelling.kind(),AttackMove);
    assert_eq!(travelling.goal(),Some(vector(goal)));
    // This was the contradictory state that interrupted the unit batch.
    let mut stale=a.clone();
    stale.step=Step::Hold;
    assert!(stale.kind().route() && stale.goal().is_none());
    for prior in [AttackMove,Pressure,Crush] {
        let mut member=a.clone();
        member.limits.attack_move=prior==AttackMove;
        member.limits.pressure=prior==Pressure;
        member.limits.crush=prior==Crush;
        member.formation_slot("assemble",vector(goal),10.,true);
        assert_eq!(member.kind(),Hold);
        assert!(member.goal().is_none());
        assert_eq!(member.limits.paused_range,10.);
    }
}
