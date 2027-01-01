//! Short, local response to a small tank group attacking an undefended base.
use super::*;
use crate::brain::{ground::{raw,gap},clearance::bounds_distance};

#[derive(Default)]
pub(super) struct Rush {
    victims: HashMap<Key, i32>,
    contacts: Vec<Key>,
    miner: Option<Key>,
    paid: bool,
    initial: HashSet<Key>,
    route: Option<(TruckMap,f64)>,
}
fn protected(v:&View,u:&Object)->bool {
    u.pointer_house==v.h.self_ && live(u) && (u.object_type==6 || v.w.miner(v.w.name(u)))
}
fn close_to(v:&View,t:&Object,asset:&Object,radius:f64)->bool{
    if asset.object_type==6 {
        bounds_distance(raw(t), point(asset), v.w.size(asset.pointer_technotypeclass))<=radius
    }else{gap(raw(t),raw(asset))<=radius}
}
fn far_enough(distance:f64,minimum:f64)->bool{distance.is_finite() && distance>=minimum}
fn approach(v:&View,state:&mut Rush)->f64 {
    let own=v.own.iter().copied().filter(|o|o.object_type==6&&live(o)).collect::<Vec<_>>();
    let other=v.snap.s.objects.iter().filter(|o|o.object_type==6&&live(o)&&
        v.snap.s.houses.iter().any(|h|h.self_==o.pointer_house&&opponent(v.h,h))).collect::<Vec<_>>();
    if !v.w.defense_map_ready||own.is_empty()||other.is_empty(){return f64::INFINITY}
    let key=(v.w.ground.revision,own.iter().chain(&other).map(|o|(o.pointer_house,o.pointer_self,o.unique_id,raw(o))).collect());
    if let Some((_,distance))=state.route.as_ref().filter(|(old,_)|*old==key){return *distance}
    let distance=directions::fighter_routes(v,&own,&other).into_values().fold(f64::INFINITY,f64::min);
    state.route=Some((key,distance));
    distance
}
fn check_value(value:i64,limit:f64)->bool{(value as f64)<limit}
impl Task{
    fn observe_rush(&mut self,v:&View,can_restart:bool)->Result<()> {
        if self.stage==Stage::Done && (!can_restart||!self.next_attempt(v)){return Ok(())}
        let radius=self.setting("Radius",15.)?;
        let max=self.setting("MaxValue",5000.)?;
        let minimum=self.setting("MinRoute",60.)?;
        let types=self.required("Types")?;
        let tank=|o:&Object| o.object_type==1 && live(o) &&
            types.split(',').any(|n|n.trim()==v.w.name(o));
        let ongoing=matches!(self.stage,Stage::WaitingHarv|Stage::Active);
        if !ongoing && v.own.iter().any(|o|tank(o)){return Ok(())}
        let assets:Vec<_>=v.own.iter().copied().filter(|o|protected(v,o)).collect();
        let prev=self.rush.as_deref();
        let attacking=|t:&Object| {
            let Some(&u)=v.snap.index.get(&t.target_object)else{return false};
            protected(v,u) && (matches!(t.current_mission,1|15|29) ||
                prev.and_then(|s|s.victims.get(&id(u))).is_some_and(|&hp|u.health<hp)) && v.in_range(t,u)
        };
        let local=v.enemy.iter().copied().filter(|t|tank(t)&&t.parasite_eating_me==0 && !t.airborne)
            .filter_map(|t|{
                let hit=attacking(t);
                (hit||assets.iter().any(|a|close_to(v,t,a,radius))).then_some((id(t),hit))
            }).collect::<Vec<_>>();
        // Count each attacking ground group once, including the escort. Do not
        // turn a missing link reply into an artificially cheap solo attacker.
        let mut start=false;
        if !ongoing && v.snap.troops.frame==Some(v.f) && local.iter().any(|(_,hit)|*hit) {
            let troops=&v.snap.troops;
            let mut seen=HashSet::new();
            let mut value=0i64;
            for &((ptr,_),_) in local.iter().filter(|(_,hit)|*hit){
                let Some(&i)=troops.index.get(&ptr) else{return Ok(())};
                if !seen.insert(i){continue}
                for p in &troops.list[i].members {
                    if troops.unavailable.contains(p){return Ok(())}
                    if let Some(o)=v.snap.index.get(p){value+=i64::from(v.w.price(o));}
                }
            }
            start=check_value(value,max);
        }
        let state=self.rush.get_or_insert_with(Default::default);
        state.victims.clear();
        state.victims.extend(assets.iter().map(|o|(id(o),o.health)));
        if !ongoing{
            if !start||!far_enough(approach(v,state),minimum){return Ok(())}
            self.stage=Stage::WaitingHarv;
            state.paid=false;state.miner=None;
            state.initial=v.own.iter().copied().filter(|o|v.w.miner(v.w.name(o))).map(id).collect();
        }
        state.contacts=local.into_iter().map(|(key,_)|key).collect();
        if state.contacts.is_empty(){
            self.close();
        }
        Ok(())
    }
    pub(in crate::brain) fn rush_targets(&self)->&[Key]{
        self.rush.as_deref().map_or(&[],|r|&r.contacts)
    }
    fn prepare_rush(&mut self,v:&View,selected:bool,submitted:bool)->Result<()>{
        if !matches!(self.stage,Stage::WaitingHarv|Stage::Active){return Ok(())}
        let unit=self.required("Unit")?.to_owned();
        let Some(r)=self.rush.as_deref_mut()else{return Ok(())};
        if self.stage==Stage::WaitingHarv{
            let production=v.factories.iter().find(|(_,_,t)|v.w.miner(&t.reg_id)).map(|(_,u,_)|id(u));
            let pending=submitted || v.pending().into_iter().any(|t|v.w.miner(&t.reg_id));
            let delivered=v.own.iter().copied().any(|u|live(u)&&v.w.miner(v.w.name(u))&&!r.initial.contains(&id(u)));
            // Wait for one particular HARV, never for the entire miner quota.
            if !delivered && !r.paid && (production.is_some()||pending||selected){
                r.miner=production;
                r.paid=production.is_some()||pending;
                return Ok(())
            }
            if !delivered && r.paid && (r.miner.map_or_else(||pending||production.is_some(),|key|production==Some(key))){
                if r.miner.is_none(){r.miner=production;}
                return Ok(())
            }
            self.stage=Stage::Active;
        }
        // Do not renumber requests. The native acknowledgement carries an
        // index that can outlive the first snapshot of a delivered drone.
        if !self.requests.iter().any(|u|matches!(u.state,State::Waiting|State::Ordered|State::Producing)){
            if let Some(ty)=v.w.producible(&unit).filter(|t|queue(t)==3&&v.unit_eligible(t)){
                self.requests.push(Request::new(&ty.reg_id,None));
            }
        }
        Ok(())
    }
}
impl Book{
    pub(super) fn observe_rush(&mut self,v:&View) {
        for (index,t) in self.tasks.values_mut().enumerate().filter(|(_,t)|t.action()=="AntiRush"){
            let available=!self.follow.contains_key(&index)&&!self.awaiting.values().any(|q|q.0==index);
            if let Err(e)=t.observe_rush(v,available){t.close();self.rush_error=Some(e.to_string());}
        }
    }
    pub(in crate::brain) fn rush_target(&self,v:&View,reg:&str)->Option<Key>{
        if !enabled(v){return None}
        self.tasks.values().find(|t|t.action()=="AntiRush"&&t.stage==Stage::Active&&t.get("Product")==reg)?
            .rush_targets().iter().copied().filter_map(|k|lookup(v,k))
            .min_by_key(|u|(u.target_object==0,u.health,u.unique_id)).map(id)
    }
}
impl Brain{
    pub(in crate::brain) fn rush_order(&mut self,v:&View,p:&mut Plan)->bool{
        if !enabled(v){return false}
        let selected=self.production.orders[3].as_ref().is_some_and(|c|v.w.miner(&c.reg));
        let submitted=self.producing.keys().any(|k|v.w.types.get(k).is_some_and(|t|v.w.miner(&t.reg_id)));
        for t in self.tasks.tasks.values_mut().filter(|t|t.action()=="AntiRush"){
            if let Err(e)=t.prepare_rush(v,selected,submitted){p.schedule_error=Some(e.to_string());return false}
            if t.stage==Stage::Active{return true}
        }
        false
    }
    pub(in crate::brain) fn rush_tower(&mut self,v:&View,p:&mut Plan)->bool{
        if !enabled(v){return false}
        let Some(t)=self.tasks.tasks.values().find(|t|t.action()=="AntiRush" && t.stage==Stage::Active)else{return false};
        let Some(ty)=v.w.by(t.get("Product")).filter(|ty|defense(ty)&&v.buildable(ty))else{return false};
        if !v.own.iter().any(|o|o.object_type==6&&v.w.yard(v.w.name(o))){return false}
        self.start(v,ty,p);
        true
    }
}

#[cfg(test)]
#[path="anti_rush_tests.rs"]
mod tests;
