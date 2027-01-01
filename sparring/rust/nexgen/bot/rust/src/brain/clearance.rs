use super::*;
use super::ground::{gap,raw,mid,xy};
#[derive(Default,Clone)]
pub(super) struct Exits {
    active:HashMap<u32,Exit>,
}
#[derive(Clone)]
struct Exit {
    identity:(u32,u32,u32,u32),
    progress:u32,
    born:u32,
    pos:Pos,
    z:i32,
    goal:Option<Pos>,
    yard_pending:Option<(u32,Pos)>,
    yard_applied:Option<(u32,Pos)>,
    rejected:Vec<Pos>,
}
impl Exit {
    // The receipt can reach us after the map snapshot for that same frame.
    // Use the next observation to decide whether a retry is still necessary.
    fn yard_reservation(&self,frame:u32)->Option<Pos>{
        self.yard_pending.or_else(||self.yard_applied.filter(|&(at,_)|frame==at)).map(|(_,p)|p)
    }
    fn select_yard_goal(&mut self,ranked:impl Iterator<Item=Pos>,assigned:&mut HashSet<Pos>)->Option<Pos>{
        // Negative receipts advance to the next safe destination. Never
        // blacklist a goal permanently if the obstruction is transient.
        let mut first=None;
        for pt in ranked.filter(|pt|!assigned.contains(pt)){
            first.get_or_insert(pt);
            if !self.rejected.contains(&pt){
                first=Some(pt);
                break
            }
        }
        let pt=first?;
        if self.rejected.contains(&pt){self.rejected.clear();}
        assigned.insert(pt);
        Some(pt)
    }
    fn observe(&mut self,o:&Object,f:u32,inf:bool,native:Option<Pos>)->bool{
        let z=o.coordinates.map_or(0,|a|a.z);
        if gap(raw(o),self.pos)>=0.0625 || o.movement_domain==3 && (z-self.z).abs()>=16{
            self.progress=f;self.pos=raw(o);self.z=z;
            self.rejected.clear();
        }
        if let Some(dest)=native {self.goal=Some(dest);}
        (matches!(o.current_mission,2|5|16) && native.is_some() && f-self.progress<120)
            || o.current_mission==5 && f-self.born<if inf{30}else{120}
    }
}

// A drive leaving a 5x3 vehicle plant uses a short native production
// track before ordinary pathfinding can take over at the door. Restrict
// this to an observed stall at its original loading position.
pub(super) fn loading_lane(v:&View,o:&Object,b:&Object)->Option<Pos>{
    if !matches!(o.current_mission,0|5){return None}
    checked_lane(v,o,b)
}
// This second entry is for a tracked, motionless product after 120 frames.
// A regular exit order can leave AreaGuard or Move set with no destination.
// Neither state is a general licence to pass through an occupied foundation.
pub(super) fn stalled_lane(v:&View,o:&Object,b:&Object)->Option<Pos>{
    if !matches!(o.current_mission,2|11){return loading_lane(v,o,b)}
    if o.speed_percentage!=0.||o.pointer_self==0||o.coordinates.is_none()||
        fire::order_locked(v.snap,o)||v.snap.crews.contains_key(&o.pointer_self)||
        !v.snap.index.get(&o.pointer_self).is_some_and(|&t|std::ptr::eq(o,t)){return None}
    checked_lane(v,o,b)
}
fn checked_lane(v:&View,o:&Object,b:&Object)->Option<Pos>{
    let s=v.w.size(b.pointer_technotypeclass);
    if o.object_type!=1||o.movement_domain!=1||o.is_harvester||o.on_bridge||o.airborne||
        o.first_radio_link!=0||o.transporter!=0||o.target_object!=0||
        o.deployed||o.deploying||o.undeploying||o.immobilized||o.berserk||o.mind_controlled||
        o.parasite_eating_me!=0||!live(o)||!live(b)||o.unique_id==0||b.unique_id==0||
        v.h.defeated||v.h.current_player||v.h.is_human_player||v.h.self_!=o.pointer_house||
        b.pointer_house!=o.pointer_house||b.object_type!=6||(s.w,s.h)!=(5,3)||
        o.destination.is_some_and(|p|p.x!=0||p.y!=0)||
        !v.w.catalog.get(v.w.name(b),"Factory").eq_ignore_ascii_case("UnitType"){return None}
    let (x,y)=point(b);
    if raw(o)!=mid((x+2,y+1)){return None}
    for j in 3..=7{
        let tile=(x+j,y+1);
        if v.w.trees.contains(&tile)||v.snap.s.objects.iter().any(|t|live(t)&&t.pointer_self!=o.pointer_self&&
            t.object_type!=6&&!t.airborne&&t.transporter==0&&(point(t)==tile||gap(raw(t),mid(tile))<0.75)){return None}
    }
    Some(mid((x+7,y+1)))
}

pub(super) fn bounds_distance(p:Pos,base:Pos,s:Size)->f64{
    let x=p.0 as f64/256.;
    let y=p.1 as f64/256.;
    (base.0 as f64-x).max(x-(base.0+s.w) as f64).max(0.)
        .hypot((base.1 as f64-y).max(y-(base.1+s.h) as f64).max(0.))
}
pub(super) fn circular(pos:Pos,radii:&[f64],n:i32)->Vec<Pos>{
    let mut pts=vec![];
    for &length in radii{
        for i in 0..n {
            let angle=i as f64*std::f64::consts::TAU/n as f64;
            let goal=mid((((pos.0 as f64+angle.cos()*length*256.) as i32).div_euclid(256),
                          ((pos.1 as f64+angle.sin()*length*256.) as i32).div_euclid(256)));
            if !pts.contains(&goal){pts.push(goal)}
        }
    }
    pts
}
#[derive(Clone)]
pub(crate) struct Leg {
    pub order:Order,
    pub probes:Vec<ManeuverProbe>,
    pub corner_exit:bool,
}
impl Leg {
    pub(super) fn new(v:&View,o:&Object,kind:i32,goals:impl Iterator<Item=Pos>,limit:f64)->Self{
        let order=Order::unit(v.h.array_index,o,kind);
        Self{order,corner_exit:false,probes:goals.map(|p|ManeuverProbe{unit:o.pointer_self,unique_id:o.unique_id,owner:o.pointer_house,goal:Some(xy(p)),max_cells:limit,..Default::default()}).collect()}
    }
}
impl Exits {
    pub(super) fn yard_sent(&mut self,q:Order,f:u32){
        if let Some(e)=self.active.get_mut(&q.actor){
            if e.identity.0==q.heap && e.identity.3==q.flag {
                e.yard_pending=Some((f,(q.x,q.y)));
                e.yard_applied=None;
            }
        }
    }
    pub(super) fn yard_reply(&mut self,q:Order,f:u32,now:u32,ok:bool){
        let Some(e)=self.active.get_mut(&q.actor)else{return};
        if e.identity.0!=q.heap || e.identity.3!=q.flag ||
           e.yard_pending!=Some((f,(q.x,q.y))){return}
        e.yard_pending=None;
        if ok{e.yard_applied=Some((now,(q.x,q.y)));e.rejected.clear();}
        else if !e.rejected.contains(&(q.x,q.y)){e.rejected.push((q.x,q.y));}
    }
    pub(super) fn repaired(&mut self,v:&View,u:&Object,b:&Object){
        if !live(u)||!live(b)||u.on_bridge||u.pointer_house!=v.h.self_||u.object_type!=1||
            !v.w.depot(v.w.name(b))||
            bounds_distance(raw(u),point(b),v.w.size(b.pointer_technotypeclass))>0.{return}
        let identity=(u.unique_id,u.pointer_house,b.pointer_self,b.unique_id);
        self.active.insert(u.pointer_self,Exit{identity,born:v.f,progress:v.f,pos:raw(u),z:u.coordinates.map_or(0,|c|c.z),goal:None,yard_pending:None,yard_applied:None,rejected:vec![]});
    }
    pub(super) fn include(&mut self,other:&Exits){self.active.extend(other.active.iter().map(|(&p,e)|(p,e.clone())));}
// Some hover vehicles report full speed while motionless. Use the
    // observed progress of this owner, product and factory, not that flag.
    pub(in crate::brain) fn stalled_product(&self,o:&Object,f:u32)->Option<(u32,u32)>{
        let e=self.active.get(&o.pointer_self)?;
        (o.object_type==1&&e.identity.0==o.unique_id&&e.identity.1==o.pointer_house&&
            f.saturating_sub(e.born)>=120&&f.saturating_sub(e.progress)>=120&&
            gap(raw(o),e.pos)<0.0625).then_some((e.identity.2,e.identity.3))
    }
    pub fn claimed(&self,o:&Object)->bool{
        self.active.get(&o.pointer_self).is_some_and(|e|e.identity.0==o.unique_id&&e.identity.1==o.pointer_house)
    }
    pub fn inspect(&mut self,v:&View,p:&mut Plan,external:&HashMap<(u32,u32),u32>,ops:&missions::Operations){
        self.inspect_arrivals(v,p,external,ops,&HashSet::new())
    }
    pub fn inspect_arrivals(&mut self,v:&View,p:&mut Plan,external:&HashMap<(u32,u32),u32>,ops:&missions::Operations,born:&HashSet<(u32,u32)>){
        let w=v.w;
        let mut current=HashMap::new();
        let facilities:Vec<_>=v.own.iter().copied().filter_map(|b|{
            if b.object_type!=6{return None}
            let class=w.catalog.get(w.name(b),"Factory");
            (class.eq_ignore_ascii_case("UnitType")||class.eq_ignore_ascii_case("InfantryType"))
                .then_some((b,class.eq_ignore_ascii_case("InfantryType"),point(b),w.size(b.pointer_technotypeclass)))
        }).collect();
        // A scenario can deliver vehicles directly inside a construction
        // yard. Ordinary path probes correctly reject the solid initial cell.
        // Reserve only the actual occupant and let the DLL check a private
        // exit from this exact yard. Never change the shared passability map.
        let yards=v.own.iter().copied().filter(|b|b.object_type==6 && live(b) &&
            yes(w.catalog.get(w.name(b),"ConstructionYard"))).collect::<Vec<_>>();
        // A through route can end on a passable tile of an otherwise
        // blocked foundation. Do not treat these as newly produced units.
        let pads=v.own.iter().copied().filter(|b|b.object_type==6&&live(b)&&
            w.depot(w.name(b))&&
            yes(w.catalog.get(w.name(b),"UnitRepair"))).collect::<Vec<_>>();
        let mut assigned=HashSet::new();
        for &o in &v.own{
            let n=w.name(o);
            if !matches!(o.object_type,1|15) || o.is_harvester || o.transporter!=0 || o.immobilized || fire::order_locked(v.snap,o)
                || v.w.mcv(n) || v.w.miner(n) || n=="SLAV" || external.contains_key(&(o.pointer_self,o.unique_id)) || ops.claimed(o,v.f)
                || directions::role(v,o)=="NONE" {continue}
            let inf=o.object_type==15;
            let old=self.active.remove(&o.pointer_self);
            let uid=|b:&Object|(o.unique_id,o.pointer_house,b.pointer_self,b.unique_id);
            // Only rescue stationary, task-free occupants. Walking across
            // a corner is normal. Never interrupt an admission or live order.
            let idle=!v.h.current_player&&!v.h.is_human_player&&!v.h.defeated&&
                o.pointer_house==v.h.self_&&live(o)&&o.movement_domain==1&&o.coordinates.is_some()&&
                o.unique_id!=0&&!o.airborne&&!o.on_bridge&&!o.deployed&&!o.deploying&&!o.undeploying&&
                !o.mind_controlled&&o.parasite_eating_me==0&&o.first_radio_link==0&&
                matches!(o.current_mission,0|5)&&o.target_object==0&&o.speed_percentage==0.&&
                o.destination.is_none_or(|g|g.x==0&&g.y==0);
            let at=point(o);
            let overlap=|b:&Object|{
                let org=point(b);
                b.pointer_house==o.pointer_house&&b.unique_id!=0&&
                    w.shapes.get(&b.pointer_technotypeclass).is_some_and(|s|
                        s.body.contains(&(at.0-org.0,at.1-org.1)))
            };
            let pad=if idle&&!inf&&!pads.is_empty()&&!v.snap.crews.contains_key(&o.pointer_self)&&
                w.types.get(&o.pointer_technotypeclass).is_some_and(|t|t.strength>0&&o.health>=t.strength){
                pads.iter().copied().find(|b|b.current_mission==5&&overlap(b))
            }else{None};
            // A foundation can be placed on two idle soldiers already sharing
            // a cell. The production exit below only knows about barracks.
            // Use a one-step checked edge, never a route through a building.
            let trapped=if idle&&inf&&v.snap.footprint().contains(&at)&&directions::maneuver_enabled(v,"SpreadInfantry"){
                v.own.iter().copied().find(|b|b.object_type==6&&live(b)&&overlap(b)&&
                    !w.catalog.get(w.name(b),"Factory").eq_ignore_ascii_case("InfantryType"))
            }else{None};
            if let Some(b)=pad.or(trapped){
                let id=uid(b);
                let mut e=old.filter(|e|e.identity==id).unwrap_or(Exit{identity:id,born:v.f,progress:v.f,
                    pos:raw(o),z:o.coordinates.map_or(0,|a|a.z),goal:None,yard_pending:None,yard_applied:None,rejected:vec![]});
                if let Some(q)=e.yard_reservation(v.f){
                    assigned.insert(q);
                    current.insert(o.pointer_self,e);
                    continue
                }
                let shape=&w.shapes[&b.pointer_technotypeclass];
                let (x,y)=point(b);
                let cover=fire::Exposure::new(v,o);
                let mut goals=vec![];
                for i in x-2..=x+shape.size.w+1{for j in y-2..=y+shape.size.h+1{
                    let cell=(i,j);
                    if shape.body.contains(&(i-x,j-y))||w.trees.contains(&cell)||v.snap.occupied.contains(&cell)||
                        !directions::accessible(v,o,cell){continue}
                    let q=mid(cell);
                    if gap(raw(o),q)>6.||assigned.contains(&q)||!cover.point(q)||!cover.segment(raw(o),q)||
                        !cover.rad_segment(raw(o),q){continue}
                    if inf{
                        if !directions::infantry_step(v,o,q){continue}
                    }else if !directions::pad_step(v,o,b,q){continue}
                    let occupied=v.snap.s.objects.iter().any(|u|live(u)&&u.object_type!=6&&u.pointer_self!=o.pointer_self&&
                        !u.airborne&&u.transporter==0&&point(u)==cell);
                    if occupied{continue}
                    goals.push((gap(raw(o),q).to_bits(),q));
                }}
                goals.sort_unstable();
                if inf{
                    // An infantry subcell can be shared. Spread the first
                    // steps, then let the normal probe select a legal edge.
                    if let Some(&(_,first))=goals.first(){
                        assigned.insert(first);
                        let mut leg=Leg::new(v,o,0x79,goals.into_iter().map(|t|t.1),3.); leg.corner_exit=true; p.legs.push(leg);
                        current.insert(o.pointer_self,e);
                    }
                }else if let Some(q)=e.select_yard_goal(goals.into_iter().map(|t|t.1),&mut assigned){
                    let mut order=Order::unit(v.h.array_index,o,0x77).pos(q.0,q.1);
                    order.flag=b.unique_id;
                    order.z=crate::bridge::YARD_EXIT;
                    p.orders.push(order);
                    current.insert(o.pointer_self,e);
                }
                continue
            }
            // A tank reaches full HP before finishing the native exit leg.
            // Only an identity carried over from a completed repair qualifies.
            let discharge=old.as_ref().and_then(|a|v.snap.index.get(&a.identity.2).copied()).filter(|b|
                live(b)&&old.as_ref().is_some_and(|a|a.identity==uid(b))&&
                w.depot(w.name(b))&&
                bounds_distance(raw(o),point(b),w.size(b.pointer_technotypeclass))==0.)
                .map(|b|(b,false,point(b),w.size(b.pointer_technotypeclass)));
            let yard=if !inf && !v.h.current_player && !v.h.is_human_player &&
                o.movement_domain==1 && !o.on_bridge && live(o) && o.target_object==0 &&
                (matches!(o.current_mission,0|5) || old.is_some()) {
                let at=point(o);
                yards.iter().copied().find_map(|b|{
                    let pos=point(b);
                    let shape=w.shapes.get(&b.pointer_technotypeclass)?;
                    if b.pointer_house!=o.pointer_house || b.unique_id==0 ||
                       !shape.body.contains(&(at.0-pos.0,at.1-pos.1)){return None}
                    let active=old.as_ref().is_some_and(|e|e.identity==uid(b));
                    if !active && (!matches!(o.current_mission,0|5) ||
                       o.destination.is_some_and(|d|d.x!=0||d.y!=0)){return None}
                    Some((b,false,pos,shape.size))
                })
            }else{None};
            let Some((b,_,base,size))=discharge.or(yard).or_else(||facilities.iter().copied().find(|&(b,is_inf,base,size)|{
                if is_inf!=inf{return false}
                let dist=bounds_distance(raw(o),base,size);
                // A ship can first appear in open water just outside its shipyard.
                // Keep a real exit until one cell clear. Only land deliveries
                // need a new claim when the first snapshot missed the doorway.
                dist==0. || dist<1. && (old.as_ref().is_some_and(|s|s.identity==uid(b))
                    || born.contains(&task_book::id(o)) && (inf
                        || !w.types.get(&o.pointer_technotypeclass).is_some_and(|t|t.naval)
                        || !w.types.get(&b.pointer_technotypeclass).is_some_and(|t|t.naval)))
            })) else{continue};
            let id=uid(b);
            let mut e=old.filter(|e|e.identity==id).unwrap_or(Exit{identity:id,born:v.f,progress:v.f,pos:raw(o),z:o.coordinates.map_or(0,|a|a.z),goal:None,yard_pending:None,yard_applied:None,rejected:vec![]});
            let dest=o.destination.map(|c|(c.x,c.y)).filter(|&x|x!=(0,0)&&bounds_distance(x,base,size)>0.);
            let native=e.observe(o,v.f,inf,dest);
            let previous=e.goal;
            current.insert(o.pointer_self,e);
            if native {continue}
            let threats:Vec<_>=v.enemy.iter().filter_map(|t|{
                let weapons=w.eligible(t,o);
                (!weapons.is_empty()).then(||(raw(t),weapons.iter().map(|a|a.range).fold(0.,f64::max)+1.))
            }).collect();
            // A jointly commanded ally can occupy the rally cell. A passive
            // ally cannot contribute to the planner's own-unit count.
            let nearby=v.snap.s.objects.iter().filter(|u|live(u)&&u.object_type!=6&&u.pointer_self!=o.pointer_self&&
                (u.pointer_house==v.h.self_||p.peers.contains(&u.pointer_house))).map(raw).collect::<Vec<_>>();
            let mut ranked=vec![];
            for goal in previous.into_iter().chain(circular(raw(o),&[3.,5.,2.],16)){
                let pt=road::cell(goal);
                if !directions::accessible(v,o,pt)||bounds_distance(goal,base,size)<1.||gap(raw(o),goal)<1.{continue}
                let exposure=profiles::compensated(threats.iter().map(|&(p,r)|(r-gap(p,goal)).max(0.)));
                let occupied=nearby.iter().filter(|&&pos|gap(goal,pos)<0.75).count();
                ranked.push((exposure,occupied,Some(goal)!=previous,gap(raw(o),goal),goal));
            }
            ranked.sort_by(|a,b|a.partial_cmp(b).unwrap());
            ranked.dedup_by_key(|x|x.4);
            if yard.is_none() && current.get(&o.pointer_self).is_some_and(|e|v.f.saturating_sub(e.progress)>=120){
                if let Some(door)=stalled_lane(v,o,b){
                    if let Some(i)=ranked.iter().position(|r|r.0==0. && r.1==0 && r.4==door){
                        ranked[..=i].rotate_right(1);
                    }
                }
            }
            if yard.is_some(){
                if !matches!(o.current_mission,0|5) || o.destination.is_some_and(|d|d.x!=0||d.y!=0){continue}
                let exit=current.get_mut(&o.pointer_self).unwrap();
                if let Some(pt)=exit.yard_reservation(v.f){
                    assigned.insert(pt);
                    continue
                }
                if let Some(goal)=exit.select_yard_goal(ranked.into_iter().map(|x|x.4),&mut assigned){
                    let mut order=Order::unit(v.h.array_index,o,0x77).pos(goal.0,goal.1);
                    order.flag=b.unique_id;
                    order.z=crate::bridge::YARD_EXIT;
                    p.orders.push(order);
                }
                continue
            }
            if !ranked.is_empty(){
                p.legs.push(Leg::new(v,o,if inf{0x79}else{0x77},ranked.into_iter().take(5).map(|x|x.4),24.));
            }
        }
        self.active=current;
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn opening_door_grace_and_progress(){
        let mut unit=Object{current_mission:5,coordinates:Some(xy((1000,1000))),..Default::default()};
        for (inf,grace) in [(true,30),(false,120)]{
            let mut e=Exit{identity:(11,22,33,44),born:7,progress:7,pos:raw(&unit),z:0,goal:None,yard_pending:None,yard_applied:None,rejected:vec![]};
            assert!(e.observe(&unit,6+grace,inf,None));
            assert!(!e.observe(&unit,7+grace,inf,None));
            unit.coordinates.as_mut().unwrap().x+=16;
            assert!(e.observe(&unit,200,inf,Some((2500,2500))));
            assert!(e.observe(&unit,319,inf,Some((2500,2500))));
            assert!(!e.observe(&unit,320,inf,Some((2500,2500))));
        }
    }
}

#[cfg(test)]
#[test]
fn barracks_exit_leaves_slave_workers_to_the_mine() {
    use super::directions::{fixtures::state, tests::replay_setup};
    use serde_json::json;
    let Some((mut world, _)) = replay_setup() else { return };
    let info = crate::special::Intel::default();
    let mut exits = Exits::default();
    let mut frame=900;
    for (reg,id) in [("INIT",30),("SLAV",31),("SLAV",32),("INIT",33)] {
        for (fresh,mission) in [(true,5),(false,10),(false,2),(false,5)] {
            frame+=40;
            let mut s=state(&mut world,&json!({"frame":frame,"houses":[[1,1,false,0],[2,2,false,0],[3,3,false,2]],"units":[
                [100,10,1,"YABRCK",1,2688,2688,1000,2000,5,0,false,false],
                [101,id,1,reg,1,12*256,11*256,100,900,mission,0,false,false]]}));
            s.objects[1].is_harvester=false;
            world.specs.insert(s.objects[0].pointer_technotypeclass,Size{w:2,h:2,base:true,adj:2});
            let snap=Snap::new(&info,&world,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let mut born=HashSet::new();
            if fresh { born.insert((101,id)); }
            exits.inspect_arrivals(&v,&mut Plan::default(),&HashMap::new(),&Default::default(),&born);
            assert_eq!(exits.claimed(&s.objects[1]),reg=="INIT","{reg}, mission {mission}");
        }
    }
}


#[cfg(test)]
#[test]
fn delivery_margin_distinguishes_ship_launches_and_active_exits() {
    use super::directions::{fixtures::state, tests::replay_setup};
    use serde_json::json;
    let Some((mut world, _)) = replay_setup() else { return };
    let info = crate::special::Intel::default();
    for (base, reg, sea) in [
        ("NAYARD","SUB",true), ("NAYARD","DRED",true), ("GAYARD","DEST",true),
        ("NAWEAP","HTNK",false), ("NAHAND","E2",false),
    ] {
        let mut exits = Exits::default();
        for (step,(offset, fresh, unit_id, base_id, claim)) in [
            (128, true, 11, 10, !sea),
            (256, false, 11, 10, false),
            (0, false, 11, 10, true),
            (1, false, 11, 10, true),
            (128, true, 11, 10, true),
            (255, false, 11, 10, true),
            (256, false, 11, 10, false),
            (-1, false, 11, 10, true),
            (128, false, 12, 10, false),
            (0, false, 12, 10, true),
            (128, false, 12, 20, false),
        ].into_iter().enumerate() {
            let domain=if sea {2} else {1};
            let s=state(&mut world,&json!({"frame":100+step,"houses":[[1,1,false,0],[2,2,false,0],[3,3,false,2]],"units":[
                [100,base_id,1,base,1,2688,2688,1000,2000,5,0,false,false],
                [101,unit_id,1,reg,domain,14*256+offset,11*256,100,900,5,0,false,false]]}));
            world.specs.insert(s.objects[0].pointer_technotypeclass,Size{w:4,h:4,base:true,adj:2});
            let snap=Snap::new(&info,&world,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let mut born=HashSet::new();
            if fresh { born.insert((101,unit_id)); }
            exits.inspect_arrivals(&v,&mut Plan::default(),&HashMap::new(),&Default::default(),&born);
            assert_eq!(exits.claimed(&s.objects[1]),claim,"{reg}, step {step}");
        }
    }
}

#[cfg(test)]
#[test]
fn production_door_continuous(){
    use prost::Message;
    use serde_json::from_value;
    use super::directions::tests::{march_data,replay_setup};
    let Some((world,dir))=replay_setup()else{return};
    let rows=march_data(&dir,"facilities");
    let mut exits=Exits::default();
    let mut mismatches=0;let mut tally=[0;3];
    for row in &rows{
        let name=row["name"].as_str().unwrap();
        if row["step"]==0{exits=Exits::default();}
        let state=GameState::decode(&*std::fs::read(dir.join(format!("facilities/{name}.pb"))).unwrap()).unwrap();
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,h);
        let ptr=from_value::<u32>(row["actor"].clone()).unwrap();
        let mut p=Plan::default();
        p.peers=from_value(row["owners"].clone()).unwrap();
        exits.inspect(&v,&mut p,&HashMap::new(),&missions::Operations::default());
        assert_eq!(row["active"],exits.claimed(snap.index[&ptr]),"{name}");
        let goals=p.legs.iter().filter(|l|l.order.actor==ptr).flat_map(|l|{
            assert_eq!(l.order.kind,if row["inf"]==true{0x79}else{0x77});
            l.probes.iter().map(|probe|{
                assert_eq!(probe.max_cells,24.);
                let q=probe.goal.unwrap();(q.x as f64,q.y as f64)
            })
        }).collect::<Vec<_>>();
        let targets=from_value::<Vec<(f64,f64)>>(row["goals"].clone()).unwrap();
        if goals!=targets{
            mismatches+=1;
            if mismatches<=3{println!("{name} owners={} goals {goals:?} vs {targets:?}",p.peers.len());}
        }
        tally[if targets.is_empty(){0}else if row["inf"]==true{1}else{2}]+=1;
    }
    println!("{} frames {tally:?} mismatches={mismatches}",rows.len());
    assert_eq!(tally,[143,57,40]);
    assert_eq!(mismatches,0);
}

#[cfg(test)]
impl Exits{
    pub(super) fn origin(&self,p:u32)->Option<u32>{self.active.get(&p).map(|e|e.born)}
}

#[cfg(test)]
#[test]
fn yard_receipts_require_same_actor_facility_and_generation(){
    let mut exits=Exits::default();
    let q=Order{op:7,kind:0x77,z:crate::bridge::YARD_EXIT,actor:4,heap:13,flag:16,x:320,y:448,..Default::default()};
    exits.active.insert(4,Exit{identity:(13,14,15,16),born:0,progress:0,pos:(0,0),z:0,goal:None,yard_pending:None,yard_applied:None,rejected:vec![]});
    exits.yard_sent(q,35);
    for bad in [Order{actor:5,..q},Order{heap:14,..q},Order{flag:2,..q},Order{x:0,..q}]{
        exits.yard_reply(bad,35,40,true);
    }
    exits.yard_reply(q,32,43,false);
    assert_eq!(exits.active[&4].yard_pending,Some((35,(320,448))));
    exits.yard_reply(q,35,48,false);
    assert_eq!(exits.active[&4].yard_reservation(48),None);
    let e=exits.active.get_mut(&4).unwrap();
    assert!(e.yard_pending.is_none());
    let mut assigned=HashSet::from([(1,1)]);
    assert_eq!(e.select_yard_goal([(320,448),(1,1),(2,2)].into_iter(),&mut assigned),Some((2,2)));
    assert_eq!(e.select_yard_goal([(320,448)].into_iter(),&mut assigned),Some((320,448)));
    assert!(e.rejected.is_empty());
    exits.yard_sent(q,36);
    exits.yard_reply(q,36,49,true);
    assert!(exits.active[&4].yard_pending.is_none());
}

#[cfg(test)]
#[test]
fn clearance_matches_reference_height_identity_and_claims(){
    use prost::Message;
    use serde_json::Value;
    let Some((world,root))=super::directions::tests::replay_setup() else{return};
    let dir=root.parent().unwrap().join("exit23air-b");
    let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.join("expected.json")).unwrap()).unwrap();
    let mut exits=Exits::default();
    let mut tally=[0;4];
    let mut errors=vec![];
    for row in &rows{
        let name=row["name"].as_str().unwrap();
        if row["step"]==0{exits=Exits::default();}
        let state=GameState::decode(&*std::fs::read(dir.join(format!("{name}.pb"))).unwrap()).unwrap();
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();
        let intel=Default::default();
        let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,h);
        let ptr=row["actor"].as_u64().unwrap() as u32;
        let unit=snap.index[&ptr];
        let mut p=Plan::default();
        let mut external=HashMap::new();
        if row["claimed"]==true{external.insert((ptr,unit.unique_id),v.f+150);}
        exits.inspect(&v,&mut p,&external,&missions::Operations::default());
        let prev=exits.active.get(&ptr).map(|e|serde_json::json!({"identity":e.identity,"born":e.born,
            "progress":e.progress,"pos":e.pos,"z":e.z,"goal":e.goal})).unwrap_or(Value::Null);
        let active=exits.claimed(unit);
        let goals=p.legs.iter().filter(|l|l.order.actor==ptr).flat_map(|l|{
            assert_eq!(l.order.kind,if row["inf"]==true{0x79}else{0x77});
            l.probes.iter().map(|probe|{
                assert_eq!(probe.max_cells,24.);
                let q=probe.goal.unwrap();(q.x as f64,q.y as f64)
            })
        }).collect::<Vec<_>>();
        let desired:Vec<(f64,f64)>=serde_json::from_value(row["goals"].clone()).unwrap();
        directions::Director::default().verify_door_actions(&v,unit,&exits,&p.legs,row["active"]==true,!desired.is_empty());
        let jj=active&&directions::role(&v,unit)=="JJ";
        if row["active"]!=active || row["old"]!=prev || goals!=desired || !row["jj"].is_null()!=jj{
            if errors.len()<4{println!("{name} {prev} != {} jj={jj} goal={goals:?} expected {desired:?}",row["old"]);}
            errors.push(name);
        }
        tally[0]+=active as usize;
        tally[1]+=jj as usize;
        tally[2]+=(!goals.is_empty())as usize;
        tally[3]+=usize::from(row["claimed"]==true);
    }
    println!("{} cases, counts {tally:?}, {} deviations",rows.len(),errors.len());
    assert!(errors.is_empty());
    assert_eq!(rows.len(),480);
    assert_eq!(tally,[420,140,78,12]);
}

#[cfg(test)]
#[test]
fn yard_reply_cannot_repeat_against_the_pre_execution_snapshot(){
    let mut exits=Exits::default();
    let q=Order{op:7,kind:0x77,z:crate::bridge::YARD_EXIT,actor:437494904,heap:1038011,
        flag:1037883,x:10368,y:23168,..Default::default()};
    exits.active.insert(q.actor,Exit{identity:(q.heap,2,43331,q.flag),born:60,progress:60,
        pos:(10624,23680),z:0,goal:None,yard_pending:None,yard_applied:None,rejected:vec![]});
    exits.yard_sent(q,180);
    let reserved=Some((q.x,q.y));
    assert_eq!(exits.active[&q.actor].yard_reservation(195),reserved);
    exits.yard_reply(q,180,198,true);
    assert!(exits.active[&q.actor].yard_pending.is_none());
    assert_eq!(exits.active[&q.actor].yard_reservation(198),reserved);
    assert_eq!(exits.active[&q.actor].yard_reservation(199),None);
    exits.yard_sent(q,199);
    exits.yard_reply(q,180,201,true);
    assert_eq!(exits.active[&q.actor].yard_pending,Some((199,(q.x,q.y))));
    exits.yard_reply(q,199,204,false);
    assert_eq!(exits.active[&q.actor].yard_reservation(204),None);
    assert_eq!(exits.active[&q.actor].rejected,vec![(q.x,q.y)]);
}

#[cfg(test)]
#[test]
fn stalled_product_needs_same_vehicle_owner_and_stationary_window(){
    let mut unit=Object{object_type:1,pointer_self:71,unique_id:72,pointer_house:73,
        coordinates:Some(xy((56448,43136))),current_mission:5,speed_percentage:1.,..Default::default()};
    let mut book=Exits::default();
    book.active.insert(71,Exit{identity:(72,73,74,75),born:100,progress:100,pos:raw(&unit),z:0,
        goal:None,yard_pending:None,yard_applied:None,rejected:vec![]});
    assert_eq!(book.stalled_product(&unit,219),None);
    assert_eq!(book.stalled_product(&unit,220),Some((74,75)));
    unit.unique_id+=1;
    assert_eq!(book.stalled_product(&unit,221),None);
    unit.unique_id-=1;
    unit.pointer_house+=1;
    assert_eq!(book.stalled_product(&unit,221),None);
    unit.pointer_house-=1;
    unit.coordinates.as_mut().unwrap().x+=16;
    assert_eq!(book.stalled_product(&unit,221),None);
    book.active.get_mut(&71).unwrap().observe(&unit,221,false,None);
    assert_eq!(book.stalled_product(&unit,340),None);
    assert_eq!(book.stalled_product(&unit,341),Some((74,75)));
}
