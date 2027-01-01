use super::*;
use std::collections::VecDeque;

#[derive(Debug)]
pub(super) struct Traffic{
    pub uid:u32,reason:String,objective:Vector,pub waypoints:VecDeque<Pos>,pub frame:u32,
    // After an engine rejection at a neutral building, use real foundations
    // on this route. An ordinary primary or short turn keeps first refusal.
    pub(super) physical:bool,
}

fn occupied(a:Pos,b:Pos,blocked:&HashSet<Pos>)->bool{
    let n=(gap(a,b)*3.).ceil().max(1.)as i32;
    let mut from=road::cell(a);
    for i in 1..=n{
        let axis=|p:i32,q:i32|((p as f64+(q-p)as f64*i as f64/n as f64)as i32).div_euclid(256);
        let to=(axis(a.0,b.0),axis(a.1,b.1));
        if from!=to&&(blocked.contains(&to)||corner(from,to,blocked)){return true}
        from=to;
    }
    false
}
fn corner(a:Pos,b:Pos,blocked:&HashSet<Pos>)->bool{
    a.0!=b.0&&a.1!=b.1&&(blocked.contains(&(a.0,b.1))||blocked.contains(&(b.0,a.1)))
}
fn reach(a:Pos,b:Pos)->i32{(a.0-b.0).abs().max((a.1-b.1).abs())}

fn free_path(v:&View,u:&Object,goal:Vector,blocked:&HashSet<Pos>,physical:bool)->VecDeque<Pos>{
    let start=point(u);let kind=march::domain(v,u);
    let buildings=if physical{&v.snap.occupied}else{v.snap.footprint()};
    let mut queue=VecDeque::from([start]);let mut parent=HashMap::from([(start,start)]);
    let mut best=start;let mut shortest=d(goal,raw(u));
    while let Some(p)=queue.pop_front(){
        let i=v.w.nav.idx[&p]as usize;
        for &(j,_)in march::neighbors(v.w,i,kind,p==start&&march::infantry(v,u,kind)){
            let q=v.w.nav.cells[j];
            if parent.contains_key(&q)||blocked.contains(&q)||reach(start,q)>7||reach(p,q)!=1||
                buildings.contains(&q)||v.w.trees.contains(&q)||corner(p,q,blocked)||physical&&corner(p,q,buildings){continue}
            parent.insert(q,p);
            let remaining=d(goal,mid(q));
            if remaining<shortest{best=q;shortest=remaining;}
            queue.push_back(q);
        }
    }
    if best==start{
        let crowd=|(x,y):Pos|(-2..=2).map(|dx|(-2..=2).filter(|&dy|blocked.contains(&(x+dx,y+dy))).count()).sum::<usize>();
        let density=crowd(start);if density<4{return VecDeque::new()}
        let Some(&p)=parent.keys().filter(|&&p|p!=start&&reach(p,start)<=4)
            .min_by_key(|&&p|(crowd(p),d(goal,mid(p)).to_bits(),p))else{return VecDeque::new()};
        if crowd(p)>=density-1{return VecDeque::new()}
        best=p;
    }
    // Keep every turn until the vehicle has passed the queue.
    let mut legs=VecDeque::new();let mut heading=None;
    while best!=start{
        let prev=parent[&best];let turn=(best.0-prev.0,best.1-prev.1);
        if Some(turn)!=heading{legs.push_front(mid(best));}
        heading=Some(turn);best=prev;
    }
    legs
}

#[derive(Default)]
pub(super) struct Occupants{
    cars:Option<[HashSet<Pos>;2]>,parked:Option<[HashSet<Pos>;2]>,reserved:HashSet<Pos>,pub short_turn:Option<Pos>,
}
// Neutral map vehicles are neither wing members nor enemies. Only use a
// stationary, exposed ground vehicle as geometry for an already stuck wing.
fn parked_vehicle(o:&Object)->bool{
    live(o)&&o.object_type==1&&o.movement_domain==1&&o.coordinates.is_some()&&
        !o.airborne&&!o.disguised&&o.cloak_state==0&&o.transporter==0&&
        o.current_mission==0&&o.speed_percentage==0.
}
impl Occupants{
    fn parked(&mut self,v:&View,u:&Object)->&HashSet<Pos>{
        &self.parked.get_or_insert_with(||{
            let mut layers=[HashSet::new(),HashSet::new()];
            for h in v.snap.s.houses.iter().filter(|h|h.name=="Neutral"){
                for o in &v.snap.s.objects{
                    if o.pointer_house==h.self_&&parked_vehicle(o){layers[o.on_bridge as usize].insert(point(o));}
                }
            }
            layers
        })[u.on_bridge as usize]
    }
    fn blocked(&mut self,v:&View,u:&Object)->HashSet<Pos>{
        let cars=self.cars.get_or_insert_with(||{
            let mut layers=[HashSet::new(),HashSet::new()];
            for o in interrupt::friendly(v).into_iter().chain(v.enemy.iter().copied()){
                if o.object_type!=6&&o.movement_domain==1&&!o.airborne{layers[o.on_bridge as usize].insert(point(o));}
            }
            layers
        });
        cars[u.on_bridge as usize].union(&self.reserved).copied().collect()
    }
}

impl Dispatch{
    pub(super) fn detour<'a>(&mut self,v:&View<'a>,u:&'a Object,a:&Action,ctx:&Director,occ:&mut Occupants)->Option<Action>{
        let id=u.pointer_self;let route=self.routes.get(&id)?;
        if a.kind()!=Kind::Move||route.uid!=u.unique_id||route.kind!=Kind::Move||u.movement_domain!=1||u.object_type!=1||
            a.safety||a.limits.egress||a.budget.is_some()||a.escaping||!a.threats.is_empty()||a.exact()&&!a.direction()||
            a.reason.contains(":formation ")||a.reason.contains("far side"){return None}
        let goal=a.goal()?;let since=self.progress[&id].2;let refresh=interval(v);
        let objective=a.limits.objective.map(vector).unwrap_or(goal);
        if let Some(t)=self.traffic.get(&id){
            if t.uid!=u.unique_id||t.reason!=a.reason||length(objective,t.objective)>1.{self.traffic.remove(&id);}
            else if t.waypoints.is_empty()&&v.f.saturating_sub(t.frame)<refresh.min(30){return None}
        }
        if !self.traffic.contains_key(&id)&&(v.f.saturating_sub(since)<refresh||d(goal,raw(u))<=a.stop()+0.6){return None}
        let mut blocked=occ.blocked(v,u);
        // Exact direction orders must keep their corridor. An occupied short
        // fallback is not a new objective. Stay with the same wing and test
        // each temporary turn against its current exclusions and exposure.
        let mut wing=None;let mut beside_parked=false;
        if a.exact(){
            // Only displace a Move or a return to Guard after a failed
            // drive. Sleep can be a protected native hold. In that case the
            // current primary intent gets the first probe, as before.
            if !matches!(u.current_mission,2|5)||a.target!=0||u.target_object!=0||a.purpose!=Purpose::Advance||a.limits.escape||a.limits.cost.is_some()||
                u.immobilized||u.transporter!=0||u.deployed||!live(u)||ctx.awareness.priority.contains(&id)||
                ctx.flags.selected.contains_key(&id)||!march::allowed(v,point(u),march::domain(v,u)){return None}
            let squad=&ctx.roster.squads[ctx.far_index(v,u,coordinates(goal))?];
            if !active(squad)||squad.id!=a.squad||squad.home||squad.state.escape||squad.state.route.path.is_none(){return None}
            // A passing vehicle on the straight line to a distant gate
            // does not imply congestion at the assigned waypoint.
            let endpoint=road::cell(route.actual);
            let starting=!self.traffic.contains_key(&id);
            if starting&&(v.f.saturating_sub(route.leg_since)<refresh||endpoint==point(u)){return None}
            let parked=occ.parked(v,u);
            beside_parked=reach(point(u),endpoint)==1&&parked.contains(&endpoint);
            blocked.extend(parked.iter().copied());
            if starting&&!blocked.contains(&endpoint){return None}
            blocked.extend(squad.state.route.forbidden.iter().copied());
            wing=Some(squad);
        }
        if let Some(t)=self.traffic.get_mut(&id).filter(|t|!t.waypoints.is_empty()){
            while t.waypoints.front().is_some_and(|&p|road::cell(p)==point(u)){t.waypoints.pop_front();t.frame=v.f;}
            let Some(&leg)=t.waypoints.front()else{self.traffic.remove(&id);return None};
            if v.f.saturating_sub(since.max(t.frame))>=refresh||occupied(raw(u),leg,&blocked){t.waypoints.clear();}
        }
        if !self.traffic.contains_key(&id)&&!occupied(raw(u),route.actual,&blocked){return None}
        let state=self.traffic.entry(id).or_insert_with(||Traffic{uid:u.unique_id,reason:a.reason.clone(),frame:v.f,objective,physical:false,waypoints:VecDeque::new()});
        if state.waypoints.is_empty(){
            state.frame=v.f;state.objective=objective;
            if !march::start(v,u)||v.w.trees.contains(&point(u))&&!can_exit(v,u){return None}
            let guide=a.limits.objective.and_then(|p|march::detour(v,u,p,0.,&v.w.trees,&[],None,2048,f64::INFINITY,|_,_|true))
                .and_then(|path|path.get(11).or_else(||path.last()).copied()).map(vector).unwrap_or(goal);
            state.waypoints=free_path(v,u,guide,&blocked,state.physical);
        }
        let &leg=state.waypoints.front()?;
        let cost=circles::Cost::new(v,u,&[],&ctx.protection);
        let origin=vector(raw(u));let end=vector(leg);
        if occupied(raw(u),leg,&blocked)||state.physical&&occupied(raw(u),leg,&v.snap.occupied)||!cost.defended(origin,end,&[])||!cost.rad_safe(origin,end,false){
            state.waypoints.clear();state.frame=v.f;return None
        }
        if let Some(wing)=wing{
            let route=&wing.state.route;
            if !march::direct(v,u,leg,&route.forbidden)||!cost.exposure.segment(raw(u),leg)||
                !cost.exposure.rad_segment(raw(u),leg)||ctx.jobs.iter().any(|job|job.clear.contains(&road::cell(leg)))||
                wing.state.avoid.iter().any(|&(_,_,p,r,until)|until>v.f&&escort::nearest(raw(u),end,p)<r){
                state.waypoints.clear();state.frame=v.f;return None
            }
        }
        let mut alt=a.clone();alt.redirect(leg,0.,gap(raw(u),leg)+1.);
        if a.exact(){
            // An alternate belongs to the old direction order, never to
            // the short turn. Restore the original on a failed native probe.
            if let Step::Move{alternatives,..}=&mut alt.step{alternatives.clear()}
            alt.precise=None;
        }
        if !ctx.allowed(v,u,&alt,leg,false){return None}
        // A neutral vehicle may jam the bend even though a closer cell on
        // the same straight leg is reachable. Keep the full leg as primary.
        if let Some(squad)=wing.filter(|_|beside_parked){
            let (x,y)=point(u);let (gx,gy)=road::cell(leg);
            let (dx,dy)=(gx-x,gy-y);
            if reach((x,y),(gx,gy))>1&&(dx==0||dy==0||dx.abs()==dy.abs()){
                let cell=(x+dx.signum(),y+dy.signum());let step=mid(cell);let to=vector(step);
                let mut first=alt.clone();first.redirect(step,0.,gap(raw(u),step)+1.);
                if !occupied(raw(u),step,&blocked)&&cost.defended(origin,to,&[])&&cost.rad_safe(origin,to,false)&&
                    march::direct(v,u,step,&squad.state.route.forbidden)&&cost.exposure.segment(raw(u),step)&&
                    cost.exposure.rad_segment(raw(u),step)&&!ctx.jobs.iter().any(|job|job.clear.contains(&cell))&&
                    !squad.state.avoid.iter().any(|&(_,_,p,r,until)|until>v.f&&escort::nearest(raw(u),to,p)<r)&&
                    ctx.allowed(v,u,&first,step,false){
                    occ.short_turn=Some(step);occ.reserved.insert(cell);
                }
            }
        }
        occ.reserved.insert(road::cell(leg));
        Some(alt)
    }
}

#[test]
fn parked_terrain_requires_exposed_stationary_vehicle(){
    let jeep=Object{on_map:true,health:100,coordinates:Some(coords((53632,52352))),
        object_type:1,movement_domain:1,..Default::default()};
    assert!(parked_vehicle(&jeep));
    for change in 0..12{
        let mut o=jeep.clone();
        match change{
            0=>o.on_map=false,1=>o.health=0,2=>o.in_limbo=true,3=>o.coordinates=None,
            4=>o.object_type=15,5=>o.movement_domain=2,6=>o.airborne=true,7=>o.disguised=true,
            8=>o.cloak_state=2,9=>o.transporter=1,10=>o.current_mission=2,_=>o.speed_percentage=0.5,
        }
        assert!(!parked_vehicle(&o));
    }
}
