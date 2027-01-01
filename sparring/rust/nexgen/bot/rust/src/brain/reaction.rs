use super::*;
use withdraw::{vector,coordinates};
use crate::brain::{clearance::bounds_distance,ground::xy,road::cell};
use std::f64::consts::PI;

#[path="captives.rs"]
mod captives;
#[path="iron.rs"]
mod iron;
#[path="utility.rs"]
mod utility;
#[path="task_motion.rs"]
mod task_motion;
#[path="boarding.rs"]
mod boarding;
#[path="island.rs"]
mod island;
#[path="chrono.rs"]
mod chrono;
#[path="raid.rs"]
mod raid;
#[path="ordinary_chrono.rs"]
mod ordinary_chrono;
type Key=(Ptr,u32);
type Circle=(Pos,f64);
fn id(u:&Object)->Key{(u.pointer_self,u.unique_id)}
fn enabled(v:&View,k:&str)->bool{
    v.task_settings().get("Settings").and_then(|x|x.get(k)).is_none_or(|z|z=="yes")
}
fn safe(a:Pos,b:Pos,circles:&[Circle])->bool{
    let dx=(b.0-a.0)as f64;let dy=(b.1-a.1)as f64;
    let den=dx*dx+dy*dy;
    circles.iter().all(|&(p,r)|{
        let dot=(a.0-p.0)as f64*dx+(a.1-p.1)as f64*dy;
        let t=if den>0.{(-dot/den).clamp(0.,1.)}else{0.};
        let nearest=d((a.0 as f64+t*dx,a.1 as f64+t*dy),p);
        nearest>=r||gap(a,p)<r&&dot>=0.&&gap(b,p)>gap(a,p)
    })
}
fn entries(v:&View,u:&Object,b:&Object)->HashSet<Pos>{
    let (x,y)=point(b);let s=v.w.size(b.pointer_technotypeclass);
    let k=march::domain(v,u);
    (x-2..x+s.w+2).flat_map(|i|(y-2..y+s.h+2).map(move|j|(i,j))).filter(|&(i,j)|
        (i<x||i>=x+s.w||j<y||j>=y+s.h)&&march::allowed(v,(i,j),k)).collect()
}
fn enter(v:&View,u:&Object,b:&Object)->Order{
    // Commander._enter_approach also uses the perimeter for passengers.
    // A transport without a published footprint uses FOOTPRINT_DEFAULT
    // for the approach only. Its real collision footprint stays unchanged.
    let (x,y)=point(b);
    let s=if b.object_type==6 {v.w.size(b.pointer_technotypeclass)}
        else {v.w.entry_sizes.get(&b.pointer_technotypeclass).copied()
            .unwrap_or(Size{w:2,h:2,adj:0,base:false})};
    let ring=(x..x+s.w).flat_map(|i|[(i,y-1),(i,y+s.h)]).chain((y..y+s.h).flat_map(|j|[(x-1,j),(x+s.w,j)]));
    let ring=point_order::ordered(ring);
    let passable=point_order::ordered(ring.iter().copied().filter(|q|v.w.ground.passable.contains(q)));
    let cells=if passable.is_empty(){ring}else{passable};
    let (i,j)=cells.into_iter().min_by_key(|&q|dist(point(u),q)).unwrap_or((x,y));
    let base=raw(b);
    Order::unit(v.h.array_index,u,7).aim(b).pos(base.0+(i-x)*256,base.1+(j-y)*256)
}
#[derive(Default)]
pub(in crate::brain) struct Reaction{
    session:Option<(u64,Ptr)>,last:Option<u32>,
    utility_failed:Option<u32>,
    // Configuration revisions have their own effective frames. A faster
    // production or combat pass must not commit a transient configuration
    // that none of the reference consumers would have read.
    unit_policy_at:Option<u32>,battle_policy_at:Option<u32>,
    pub(in crate::brain) production_refresh:Option<u32>,
    pub(in crate::brain) combat_refresh:Option<u32>,
    active:HashSet<Key>,repairs:HashMap<Key,Key>,
    ore_escapes:BTreeMap<Key,u32>,
    docking:HashMap<Key,Key>,
    miner_crew:HashSet<Key>,
    repaired:Vec<(Key,Key)>,
    health:HashMap<Key,(u32,i32,f64)>,
    work:Vec<Task>,
    prisoners:captives::Control,
    products:captives::mutants::Products,
    initiates:HashSet<Key>,
    task_exits:HashMap<Key,task_motion::Egress>,
    corners:corner::Escapes,
    power_entries:HashMap<Key,task_motion::Ingress>,
    garrison_starts:HashMap<Key,task_motion::GarrisonStart>,
    // One last accepted task order per generation, including emergency moves.
    // A successful escape supersedes e.g. boarding, even across task phases.
    task_orders:HashMap<Key,(u32,String)>,
    last_chrono:Option<u32>,raid_until:Option<u32>,
    iron_sent:Option<(u32,i32,u32,Pos)>,
}
struct Trip{
    stop:f64,paths:Vec<ManeuverProbe>,alternatives:Vec<Vector>,circles:Vec<Circle>,
}
struct Task{key:Key,order:Order,why:&'static str,trip:Option<Trip>,stamp:bool}

fn candidates(v:&View,u:&Object,goal:Vector,stop:f64,circles:&[Circle],goals:Option<&HashSet<Pos>>)->Vec<ManeuverProbe>{
    let from=raw(u);
    if circles.iter().any(|&(q,r)|gap(from,q)>=r&&d(goal,q)+stop+0.5<r){return vec![]}
    let Some(route)=march::vector_detour(v,u,goal,stop,&HashSet::new(),&[],goals,4096,f64::INFINITY,
        |a,b|safe(a,b,circles))else{return vec![]};
    let Some(&first)=route.first()else{return vec![]};
    let prefix=route.iter().take(12).take_while(|&&q|safe(from,q,circles)&&(circles.is_empty()||gap(from,q)<=8.)).count();
    let mut points=vec![if prefix>0{route[prefix-1]}else{first}];
    if !circles.is_empty()&&prefix>0{
        for p in [route[prefix/2],first]{if !points.contains(&p){points.push(p);}}
    }
    points.into_iter().map(|p|ManeuverProbe{unit:u.pointer_self,unique_id:u.unique_id,owner:u.pointer_house,goal:Some(xy(p)),max_cells:32.,..Default::default()}).collect()
}
fn move_code(u:&Object)->i32{if u.object_type==15{0x79}else{0x77}}
impl Reaction{
    pub(in crate::brain) fn owns(&self,u:&Object)->bool{self.active.contains(&id(u))||self.miner_crew.contains(&id(u))}
    fn emit(&mut self,u:&Object,order:Order,why:&'static str,stamp:bool){
        self.work.push(Task{key:id(u),order,why,trip:None,stamp});
    }
    fn go(&mut self,v:&View,u:&Object,goal:Pos,stop:f64,why:&'static str,b:Option<&Object>){
        self.route(v,u,vec![vector(goal)],stop,why,b,&[])
    }
    fn route(&mut self,v:&View,u:&Object,goals:Vec<Vector>,stop:f64,why:&'static str,b:Option<&Object>,circles:&[Circle]){
        let first=raw(u);let dest=contact::move_to(u);
        let continuing=dest!=(0,0)&&safe(first,dest,circles);
        if continuing&&u.current_mission==2&&self.stamped(id(u),v.f,why,30){return}
        let order=Order::unit(v.h.array_index,u,move_code(u));
        let ends=b.map(|b|entries(v,u,b));
        let mut rest=goals.into_iter();
        while let Some(goal)=rest.next(){
            if dest!=(0,0)&&!continuing&&!circles.is_empty(){
                self.emit(u,order.pos(first.0,first.1),"cancel unsafe task move",false);
            }
            if d(goal,first)<=stop{return}
            let paths=candidates(v,u,goal,stop,circles,ends.as_ref());
            if paths.is_empty(){continue}
            let trip=Trip{stop,paths,alternatives:rest.collect(),circles:circles.to_vec()};
            self.work.push(Task{key:id(u),order,why,trip:Some(trip),stamp:true});
            return
        }
    }
    fn escape(&mut self,v:&View,u:&Object,circles:&[Circle],why:&'static str)->bool{
        let a=raw(u);
        let close=circles.iter().copied().filter(|&(p,r)|gap(a,p)<=r+2.).collect::<Vec<_>>();
        if close.is_empty(){return false}
        self.active.insert(id(u));
        if why.starts_with("raid ") || why.starts_with("theft ") || why.starts_with("allied raid ") ||
            why=="capture evade" {
            if let Some(leg)=self.corners.next(v,u,why,circles){
                // Still require the live engine probe and validate its actual
                // returned waypoint against this turn's clearance limits.
                let mut paths=vec![];
                for q in [leg.goal,mid(cell(((a.0+leg.goal.0)/2,(a.1+leg.goal.1)/2)))] {
                    if cell(q)==point(u)||!safe(a,q,&leg.floors)||
                        !march::direct_to(v,u,vector(q),Some(&v.w.trees)){continue}
                    paths.push(ManeuverProbe{unit:u.pointer_self,unique_id:u.unique_id,owner:u.pointer_house,
                        goal:Some(xy(q)),max_cells:8.,..Default::default()});
                }
                if !paths.is_empty(){
                    let trip=Trip{stop:0.,paths,alternatives:vec![],circles:leg.floors};
                    let order=Order::unit(v.h.array_index,u,move_code(u));
                    self.work.push(Task{key:id(u),order,why:"raid corner exit",trip:Some(trip),stamp:true});
                    return true
                }
            }
        }
        let mut goals=vec![];let mut reach=0f64;
        for &(p,r) in &close{
            let m=gap(a,p);
            reach=reach.max(r-m+4.);
            goals.push(if m>0.1{escort::toward(vector(p),vector(a),r+4.)}else{(a.0 as f64+256.*(r+4.),a.1 as f64)});
        }
        for i in 0..16{
            let t=i as f64*PI/8.;
            goals.push((a.0 as f64+t.cos()*reach*256.,a.1 as f64+t.sin()*reach*256.));
        }
        goals.retain(|&g|march::allowed(v,cell(coordinates(g)),march::domain(v,u)));
        goals.sort_by_cached_key(|&g|{
            let cost=circles.iter().map(|&(p,r)|(r-d(g,p)).max(0.).powi(2)).sum::<f64>();
            let margin=close.iter().map(|&(p,r)|d(g,p)-r).fold(f64::INFINITY,f64::min);
            (cost.to_bits(),float_sort(-margin),d(g,a).to_bits())
        });
        self.route(v,u,goals,0.,why,None,circles);true
    }
}
fn float_sort(x:f64)->u64{let bits=x.to_bits();if x==0.{1<<63}else if x<0.{!bits}else{bits|(1<<63)}}

fn rule(w:&World,name:&str,key:&str,default:f64)->f64{
    get(&w.cfg.rules,name,key).parse().unwrap_or(default)
}
fn speed(w:&World,u:&Object,default:f64)->f64{(rule(w,w.name(u),"Speed",default)/60.).max(0.001)}
fn depot<'a>(v:&View<'a>,key:Key)->Option<&'a Object>{
    v.snap.index.get(&key.0).copied().filter(|b|id(b)==key&&available_depot(v,b))
}
fn available_depot(v:&View,b:&Object)->bool{
    b.object_type==6&&b.health>0&&!b.in_limbo&&(v.h.self_==b.pointer_house||
        v.snap.s.houses.iter().any(|h|h.self_==b.pointer_house&&!h.defeated&&
            (v.h.allies_mask&1u32.checked_shl(h.array_index as u32).unwrap_or(0))!=0))
}
impl Reaction{
    fn repair_car(&mut self,v:&View,u:&Object,ops:&missions::Operations,lifetime:f64,pace:f64,depot_eta:f64)->bool{
        let hosts=v.snap.s.objects.iter().filter(|x|x.health>0&&x.transporter!=0&&v.w.name(x)=="ENGINEER")
            .map(|x|x.transporter).collect::<HashSet<Ptr>>();
        if hosts.is_empty(){return false}
        let weapon=get(&v.w.cfg.rules,"FV","Weapon2");
        let reach=rule(v.w,if weapon.is_empty(){"RepairBullet"}else{weapon},"Range",4.);
        let best=v.own.iter().copied().filter(|&car|car.pointer_self!=u.pointer_self&&hosts.contains(&car.pointer_self)&&
            v.w.name(car)=="FV"&&!ops.claimed(car,v.f)&&!self.owns(car)&&car.parasite_eating_me==0)
            .filter_map(|car|{
                let length=march::distance(v,u,raw(car),1.,f64::INFINITY);
                let eta=(length-reach).max(0.)/(pace+speed(v.w,car,10.));
                (eta<depot_eta&&eta+30.<lifetime).then_some(((eta.to_bits(),car.pointer_self),car))
            }).min_by_key(|x|x.0);
        let Some((_,car))=best else{return false};
        self.active.insert(id(car));
        if gap(raw(u),raw(car))>1f64.max(reach-0.5){
            self.go(v,u,raw(car),1.,"meet repair IFV",None);
            self.go(v,car,raw(u),1.,"repair infested tank",None);
        }else{
            self.emit(u,Order::unit(v.h.array_index,u,13),"wait for repair IFV",false);
            self.emit(car,Order{op:7,seat:v.h.array_index,kind:1,actor:car.pointer_self,target:u.pointer_self,..Order::default()},"IFV repair",false);
        }
        true
    }
    // Terrain navigation correctly rejects a service depot's interior as an
    // ordinary route origin. That does not invalidate an actual admission.
    // Non-harvesters do not publish their radio partner in the normal snapshot.
    fn in_service(&mut self,v:&View,u:&Object)->bool{
        let key=id(u);
        let Some(&expected)=self.repairs.get(&key)else{return false};
        let Some(b)=depot(v,expected)else{return false};
        if u.on_bridge||!live(u)||!b.on_map||!v.w.depot(v.w.name(b))||
            !yes(get(&v.w.cfg.rules,v.w.name(b),"UnitRepair")){return false}
        let size=v.w.size(b.pointer_technotypeclass);let (x,y)=point(b);
        let inside=bounds_distance(raw(u),(x,y),size)==0.;
        if !inside{return false}
        let pad=(x+size.w/2,y+size.h/2);
        let linked=u.first_radio_link==b.pointer_self;
        let entered=self.docking.get(&key)==Some(&expected);
        let at_pad=point(u)==pad&&b.current_mission==20;
        let entering=entered&&u.current_mission==7;
        if !(entering||linked||at_pad){return false}
        self.docking.insert(key,expected);
        self.active.insert(key);
        true
    }
    fn parasite(&mut self,v:&View,u:&Object,ops:&missions::Operations){
        let key=id(u);let w=v.w;
        let reg=v.snap.index.get(&u.parasite_eating_me).map(|x|w.name(x)).filter(|s|!s.is_empty()).unwrap_or("DRON");
        let weapon=get(&w.cfg.rules,reg,"Primary");
        let period=rule(w,weapon,"ROF",60.).max(1.);
        let nominal=rule(w,weapon,"Damage",50.)/period;
        let (start,hp,_)=self.health.get(&key).copied().unwrap_or((v.f,u.health,0.));
        let elapsed=v.f.saturating_sub(start)as f64;
        let rate=nominal.max(if elapsed>=period{(hp-u.health)as f64/elapsed}else{0.});
        self.health.insert(key,(start,hp,rate));
        let left=u.health as f64/rate;let pace=speed(w,u,0.);
        let yuri=v.h.faction=="YuriCountry"||yes(get(v.task_settings(),"Settings","ParasiteGrinder"));
        let service=v.snap.s.objects.iter().filter(|b|available_depot(v,b)&&
            if yuri{b.pointer_house==v.h.self_&&w.name(b)=="YAGRND"}else{w.depot(w.name(b))})
            .map(|b|(march::distance(v,u,raw(b),2.,f64::INFINITY),b))
            .min_by_key(|(d,b)|(d.to_bits(),b.pointer_self));
        let eta=service.map_or(f64::INFINITY,|(d,_)|d/pace);
        if !yuri&&side(&v.h.faction)=="GDI"&&self.repair_car(v,u,ops,left,pace,eta){return}
        if let Some((_,b))=service.filter(|_|eta+30.<left){
            self.repairs.insert(key,id(b));
            if bounds_distance(raw(u),point(b),w.size(b.pointer_technotypeclass))<=3.{
                if !self.stamped(key,v.f,"parasite enter",120){
                    self.emit(u,enter(v,u,b),"parasite enter",true);
                }
            }else{self.go(v,u,raw(b),2.,"parasite repair",Some(b))}
            return
        }
        self.repairs.remove(&key);
        let distance=|b:&Object|gap(raw(u),raw(b)).to_bits();
        let near=v.enemy.iter().copied().filter(|e|gap(raw(u),raw(e))<=9.&&march::distance(v,u,raw(e),1.,8.)<=8.)
            .min_by_key(|t|distance(t));
        let foes=||v.snap.s.objects.iter().filter(|e|e.object_type!=6&&!e.in_limbo&&
            v.snap.s.houses.iter().any(|h|h.self_==e.pointer_house&&situation::economic_enemy(v.h,h)));
        let fighting=u.target_object!=0&&foes().any(|e|e.pointer_self==u.target_object);
        if near.is_some()||fighting||v.snap.intel.shield_time.get(&key).is_some_and(|&t|t>0){
            if let Some(t)=near.or_else(||foes().min_by_key(|e|distance(e))){
                self.go(v,u,raw(t),0.5,"parasite sacrifice",None);
            }
            return
        }
        let friend=v.own.iter().copied().filter(|x|x.object_type!=6&&x.pointer_self!=u.pointer_self&&x.parasite_eating_me==0&&
            gap(raw(x),raw(u))<=8.&&contact::arms(v,x,u,true).iter().any(|a|a.kind==Effect::Direct&&a.damage>0.))
            .min_by_key(|x|distance(x));
        if let Some(helper)=friend{
            self.active.insert(id(helper));
            self.emit(u,Order::unit(v.h.array_index,u,0x77).pos(raw(u).0,raw(u).1),"parasite stop",false);
            if w.in_range(helper,u){
                self.emit(helper,Order::unit(v.h.array_index,helper,0x75).aim(u),"parasite helper fire",false);
            }else{
                self.go(v,helper,raw(u),(contact::reach(v,helper,u,false)-0.5).max(0.5),"parasite helper",None);
            }
        }else if let Some(b)=v.own.iter().copied().filter(|o|o.object_type==6).min_by_key(|x|distance(x)){
            self.go(v,u,raw(b),3.,"parasite return",Some(b));
        }
    }
}

impl Reaction{
    fn bind_session(&mut self,v:&View){
        let session=Some((v.snap.s.economy_session_id,v.h.self_));
        if self.session!=session||self.last.is_some_and(|f|v.f<f){
            *self=Self{session,..Default::default()};
        }
    }
    pub(in crate::brain) fn begin_economy(&mut self,v:&View){
        self.bind_session(v);
        self.prisoners.economy=None;
    }
    pub(in crate::brain) fn plan(&mut self,v:&View,ops:&missions::Operations,drain:&mut super::drain::Drain,p:&mut Plan){
        self.work.clear();
        self.bind_session(v);
        self.miner_crew.clear();
        self.utility_failed=None;
        let reactive_drain=drain.prepare(v,p);
        let period=if drain.raid_until.is_some_and(|f|v.f<=f){5}else{15};
        if self.last.is_none_or(|f|v.f-f>=period)&&!v.w.nav.cells.is_empty(){
            // TaskConfig.enabled defaults to false for a missing key. A malformed
            // value aborts refresh before SpecialTasks advances last_tick.
            let setting=crate::brain::task_book::enabled_setting(v);
            if setting==Some(true){
                self.corners.prune(v.f);
                self.update(v,ops);
                // One SpecialTasks clock. An error in drain defense preserves
                // emergency work but skips utility orders and later tasks.
                let defense=if reactive_drain {
                    drain.respond(v,p,v.h.power_drain>v.h.power_output)
                } else {Ok(())};
                match defense.and_then(|()|utility::orders(v,p)) {
                    Ok(())=>self.last=Some(v.f),
                    Err(e)=>{
                        self.utility_failed=Some(v.f);
                        p.maneuver_error=Some(format!("drain or utility forecast f{} {e:#}",v.f));
                    }
                }
            }else if setting==Some(false){
                self.active.clear();
                self.last=Some(v.f);
            }else{
                p.maneuver_error=Some(format!("invalid SpecialTasks Settings.Enabled at f{}",v.f));
            }
        }
        if self.active.is_empty(){return}
        for &k in &self.active{p.cancel_existing(v,k);}
        p.orders.retain(|o|o.op!=7||!v.snap.index.get(&o.actor).is_some_and(|u|self.owns(u)));
    }
    // Commander._repair_parasited_miners runs every strategic turn, even
    // during a higher-priority mode or with the special task loop off.
    pub(in crate::brain) fn repair_miners(&mut self,v:&View,last:&HashMap<Ptr,(Order,u32)>,p:&mut Plan){
        let w=v.w;
        for &u in &v.own{
            if u.object_type!=1||!w.miner(w.name(u))||!live(u){continue}
            let key=id(u);
            if self.active.contains(&key){continue} // immediate escape or Yuri special task
            let prev=last.get(&u.pointer_self).filter(|(q,_)|q.heap==u.unique_id&&q.kind==7);
            let accepted=prev.and_then(|(q,at)|depot(v,(q.target,q.flag)).map(|b|(b,*at)));
            let link=v.snap.index.get(&u.first_radio_link).copied().filter(|b|
                b.pointer_house==v.h.self_&&w.depot(w.name(b)));
            let dock=link.or(accepted.map(|(b,_)|b)).filter(|b|!u.on_bridge&&
                bounds_distance(raw(u),point(b),w.size(b.pointer_technotypeclass))==0.&&
                (link.is_some()||b.current_mission==20||u.current_mission==7));
            if u.parasite_eating_me==0{
                if let Some(b)=dock{
                    if u.health<w.types[&u.pointer_technotypeclass].strength{self.miner_crew.insert(key);}
                    else if accepted.is_some(){self.repaired.push((key,id(b)));}
                }
                continue
            }
            self.miner_crew.insert(key);
            p.cancel_moves.push(u.pointer_self);
            p.orders.retain(|q|q.op!=7||q.actor!=u.pointer_self);
            if dock.is_some(){continue}
            // A placement already publishes the object while the depot is
            // still deploying (-1/Construction). Its first link is dropped
            // as it switches to Guard. While construction finishes, use
            // an accessible perimeter cell. Never start the Enter timer
            // against a foundation or a building being sold.
            let dest=v.own.iter().copied().filter(|b|live(b)&&!matches!(b.current_mission,-1|18|19)
                &&w.depot(w.name(b)))
                .min_by_key(|b|{
                    let (x,y)=raw(b);let (i,j)=raw(u);
                    i64::from(x-i).pow(2)+i64::from(y-j).pow(2)
                });
            let q=if let Some(b)=dest{
                // Entering a refinery also publishes Mission_Enter. Only a
                // submitted order to the same live depot starts this timer.
                if accepted.is_some_and(|(old,at)|id(old)==id(b)&&v.f.saturating_sub(at)<90){continue}
                let approach=enter(v,u,b);
                Order::unit(v.h.array_index,u,7).aim(b).pos(approach.x,approach.y)
            }else{
                let sites=v.own.iter().copied().filter(|b|live(b)&&matches!(b.current_mission,-1|18)
                    && w.depot(w.name(b)));
                let perimeter=sites.flat_map(|b|{
                    let (x,y)=point(b);let size=w.size(b.pointer_technotypeclass);
                    (x..x+size.w).flat_map(move|i|[(i,y-1),(i,y+size.h)])
                        .chain((y..y+size.h).flat_map(move|j|[(x-1,j),(x+size.w,j)]))
                });
                let staging=march::nearest(v,u,perimeter,f64::INFINITY).map(|(_,q)|ground::mid(q));
                let anchor=staging.or_else(||v.own.iter().copied().find(|o|w.yard(w.name(o)))
                    .or_else(||v.own.iter().copied().find(|o|w.mcv(w.name(o))&&!o.deployed)).map(raw))
                    .unwrap_or_default();
                Order::unit(v.h.array_index,u,2).pos(anchor.0,anchor.1)
            };
            p.orders.push(q);
        }
    }
    pub(in crate::brain) fn handoff(&mut self,v:&View,exits:&mut clearance::Exits){
        for (key,building) in self.repaired.drain(..){
            let Some(u)=v.snap.index.get(&key.0).filter(|u|id(u)==key)else{continue};
            if let Some(b)=depot(v,building){exits.repaired(v,u,b);}
        }
    }
    fn update(&mut self,v:&View,ops:&missions::Operations){
        let old=std::mem::take(&mut self.active);
        let intel=v.snap.intel;
        let hazards:Vec<_>=intel.hazards.iter().filter(|&&(owner,_,_,_,f)|f>=v.f&&
            v.snap.s.houses.iter().any(|h|h.array_index==owner&&situation::economic_enemy(v.h,h)))
            .map(|&(_,x,y,r,_)|((x,y),r+1.)).collect();
        let shielded=|u:&Object|intel.shields.get(&u.pointer_self)==Some(&u.unique_id);
        let iron=if intel.shields.is_empty(){vec![]}else{v.enemy.iter().copied().filter(|u|u.object_type!=6&&shielded(u)).collect()};
        let avoid_weapon=enabled(v,"ReactiveSuperweapon")&&!hazards.is_empty();
        let avoid_iron=enabled(v,"ReactiveIron")&&!iron.is_empty();
        let parasites=enabled(v,"ReactiveParasite");
        let yuri=v.h.faction=="YuriCountry"||yes(get(v.task_settings(),"Settings","ParasiteGrinder"));
        let own=||v.snap.s.objects.iter().filter(|u|u.pointer_house==v.h.self_&&u.object_type!=6&&!u.in_limbo&&v.w.types.contains_key(&u.pointer_technotypeclass));
        for u in own(){
            if u.object_type==1&&u.parasite_eating_me!=0&&self.in_service(v,u){continue}
            if avoid_weapon&&self.escape(v,u,&hazards,"superweapon escape"){continue}
            if avoid_iron{
                let zones=iron.iter().filter_map(|e|{
                    let r=contact::reach(v,e,u,false);(r>0.).then(||(raw(e),r+3.))
                }).collect::<Vec<_>>();
                if self.escape(v,u,&zones,"enemy iron escape"){continue}
            }
            let key=id(u);
            let infected=u.parasite_eating_me!=0;
            if !infected{
                if let Some(&building)=self.repairs.get(&key){
                    if depot(v,building).is_some()&&u.health<v.w.types[&u.pointer_technotypeclass].strength{
                        self.active.insert(key);continue
                    }
                    if u.health>=v.w.types[&u.pointer_technotypeclass].strength&&self.docking.get(&key)==Some(&building){
                        self.repaired.push((key,building));
                    }
                    self.repairs.remove(&key);
                }
            }
            if infected&&u.object_type==1&&(yuri||!(v.w.miner(v.w.name(u))||v.w.mcv(v.w.name(u))||matches!(v.w.name(u),"SMON")))&&parasites{
                self.active.insert(key);self.parasite(v,u,ops);
            }else if shielded(u)&&!ops.claimed(u,v.f){
                if let Some(t)=v.enemy.iter().copied().filter(|e|e.object_type!=6&&!contact::arms(v,u,e,true).is_empty()).min_by_key(|e|gap(raw(u),raw(e)).to_bits()){
                    self.active.insert(key);
                    self.emit(u,Order::unit(v.h.array_index,u,0x78).aim(t),"iron shield counterattack",false);
                }
            }
            if !infected{self.health.remove(&key);}
        }
        self.docking.retain(|key,b|self.repairs.get(key)==Some(b)&&self.active.contains(key));
        for key in old.difference(&self.active){
            let unit=own().find(|u|id(u)==*key);
            if !unit.is_some_and(|u|ops.claimed(u,v.f)){self.task_orders.remove(key);}
            if unit.is_none(){self.repairs.remove(key);self.health.remove(key);}
        }
    }
    fn send_task(&mut self,v:&View,u:&Object,io:&mut impl Native,order:Order,why:&str)->bool{
        let mut q=self.rally_order(order);
        if q.kind==0x77 && q.flag==0 && q.target==0 && q.z==0 && io.ore_escape() &&
           matches!(why,"enemy iron escape"|"superweapon escape"|"cancel unsafe task move") &&
           u.object_type==1 && u.is_harvester && matches!(v.w.behavior(v.w.name(u)),"HARV"|"CMIN") &&
           controlled(v.h) && u.pointer_house==v.h.self_ {
            let key=id(u);
            // Renewals and a preceding cancellation share one episode. A
            // failed enqueue must not create ownership of a native move.
            q.flag=self.ore_escapes.get(&key).copied().unwrap_or(ORE_ESCAPE_TAG|(v.f&(ORE_ESCAPE_TAG-1)));
            if !io.write(q,why){return false}
            self.ore_escapes.insert(key,q.flag);
            return true
        }
        io.write(q,why)
    }
    fn finish_ore_escapes(&mut self,s:&Snap,h:&House,io:&mut impl Native){
        if self.ore_escapes.is_empty(){return}
        self.ore_escapes.retain(|key,&mut token|{
            let Some(&u)=s.index.get(&key.0).filter(|u|id(u)==*key && u.pointer_house==h.self_)else{return false};
            if !controlled(h)||!io.ore_escape()||!u.is_harvester||u.health<=0{return false}
            if self.active.contains(key)||u.in_limbo||!u.on_map||fire::order_locked(s,u){return true}
            let mut end=Order::unit(h.array_index,u,ORE_ESCAPE_END);
            end.flag=token;
            !io.write(end,"miner escape ended")
        });
    }
    fn flush(&mut self,v:&View,io:&mut impl Native)->Result<()>{
        for job in std::mem::take(&mut self.work){
            let Some(&u)=v.snap.index.get(&job.key.0).filter(|u|id(u)==job.key&&u.pointer_house==v.h.self_)else{continue};
            if crate::brain::fire::order_locked(v.snap,u){continue}
            // Routes are prepared before clear_task_exits publishes this
            // tick's egress set. Match SpecialTasks._move before sending
            // either the route or its unsafe-leg cancellation.
            if self.task_exits.contains_key(&job.key)
                && (job.trip.is_some() || job.why=="cancel unsafe task move"){continue}
            let sent=if let Some(trip)=job.trip{
                let mut paths=trip.paths;let mut rest=trip.alternatives.into_iter();
                'attempt:loop{
                    if !paths.is_empty(){
                        let q=ManeuverQuery{probes:paths,..Default::default()};
                        let r=io.query(q.clone())?;
                        dispatch::validate(&q,&r)?;
                        // A failed route alone never cancels another direction.
                        // After a confirmed missing actor, don't keep issuing
                        // cancellation orders for its remaining escape points.
                        if rest.len()!=0 && r.probes.iter().all(|p|!p.valid && !p.reachable)
                            && io.stop_actor_gone(job.order) {
                            if let Some(now)=io.refreshed(r.frame)? {
                                if now.current_frame>v.f && now.current_frame>=r.frame
                                    && now.economy_session_id==v.snap.s.economy_session_id
                                    && now.houses.iter().any(|h|h.self_==v.h.self_ && h.array_index==v.h.array_index && !h.defeated)
                                    && !now.objects.iter().any(|o|o.unique_id==job.key.1){
                                    io.observe(serde_json::json!({"expired_escape":job.key,"remaining":rest.len(),
                                        "observed":r.frame,"confirmed":now.current_frame}));
                                    break false
                                }
                            }
                        }
                        for response in r.probes{
                            if !response.valid||!response.reachable{continue}
                            let Some(to)=response.waypoint else{continue};
                            let p=(to.x,to.y);
                            if !trip.circles.is_empty()&&response.distance_cells>gap(raw(u),p)+0.75||!safe(raw(u),p,&trip.circles){continue}
                            if self.send_task(v,u,io,job.order.pos(p.0,p.1),job.why){break 'attempt true}
                        }
                    }
                    let Some(goal)=rest.next()else{break false};
                    let dest=contact::move_to(u);
                    if dest!=(0,0)&&!trip.circles.is_empty()&&!safe(raw(u),dest,&trip.circles){
                        self.send_task(v,u,io,job.order.pos(raw(u).0,raw(u).1),"cancel unsafe task move");
                    }
                    if d(goal,raw(u))<=trip.stop{break false}
                    paths=candidates(v,u,goal,trip.stop,&trip.circles,None);
                }
            }else{self.send_task(v,u,io,job.order,job.why)};
            if sent&&job.stamp{
                self.task_orders.insert(job.key,(v.f,job.why.into()));
                if job.order.kind==7{
                    if let Some(b)=self.repairs.get(&job.key){self.docking.insert(job.key,*b);}
                }
            }
        }
        Ok(())
    }
}
impl Brain{
    // A successful parse becomes the fallback if a later edit is invalid.
    // Reading in a gap between every consumer would keep a transient file
    // that no unit, tactical or special-task decision ever observed.
    pub(crate) fn task_input_due(&self,s:&GameState)->bool{
        // Finishing an order still wakes the input poll. Delivery alone
        // never refreshes SpecialTasks in the unit or building controller.
        self.local_task_input_due(s)||self.delivery_ready(s)||self.maneuvers_due(s)||self.task_battle_due(s)||
            (self.due(12,0,s.current_frame)&&s.houses.iter().any(|h|h.self_==self.ptr&&controlled(h)))
    }
    fn task_unit_due(&self,f:u32)->bool{
        self.reaction.unit_policy_at.map_or_else(||self.due(12,0,f),|at|f>=at)
    }
    pub(crate) fn task_battle_due(&self,s:&GameState)->bool{
        let f=s.current_frame;
        self.reaction.battle_policy_at.map_or_else(||self.due(15,0,f),|at|f>=at)
            && s.houses.iter().any(|h|h.self_==self.ptr&&h.array_index==self.id&&controlled(h))
    }
    pub(in crate::brain) fn task_battle_ready(&self,snap:&Snap)->bool{
        self.task_battle_due(snap.s)&&snap.w.listener.issue.is_none()
            &&yes(get(&snap.w.books(self.ptr).cfg.tactical,"Maneuver","Enabled"))
            &&(snap.troops.ready(snap.s.current_frame)||
               (!self.maneuvers_due(snap.s)&&snap.allies.ready))
    }
    pub(in crate::brain) fn update_task_clocks(&mut self,v:&View,registered:&[u32]){
        let unit=self.task_unit_due(v.f);
        let battle=self.task_battle_ready(v.snap);
        if !unit&&!battle{return}
        let valid=crate::brain::task_book::enabled_setting(v).is_some();
        // The original unit and maneuver loops advance after a completed
        // update only. Invalid boolean values are retried on the next poll.
        // Actual Rust work keeps its independent 4- and 3-frame timers.
        if unit{self.reaction.unit_policy_at=Some(if valid{v.f.saturating_add(15)}else{v.f});}
        if battle{
            let leader=v.snap.allies.cohort(v.snap.s,v.h).into_iter().find(|p|registered.contains(p));
            if leader==Some(self.ptr){
                self.reaction.battle_policy_at=Some(if valid{v.f.saturating_add(6)}else{v.f});
            }
        }
    }
    pub(crate) fn local_task_input_due(&self,s:&GameState)->bool{
        let f=s.current_frame;
        if !s.houses.iter().any(|h|h.self_==self.ptr&&h.array_index==self.id&&controlled(h)){return false}
        if self.task_unit_due(f){return true}
        if self.reaction.session!=Some((s.economy_session_id,self.ptr)) ||
            self.reaction.last.is_none_or(|last|f<last||f-last>=if self.drain.raid_until.is_some_and(|t|f<=t){5}else{15}){return true}
        false
    }
    fn delivery_ready(&self,s:&GameState)->bool{
        s.houses.iter().any(|h|h.self_==self.ptr&&h.array_index==self.id&&controlled(h))&&
            s.factories.iter().any(|a|a.owner==self.ptr&&a.completed&&a.object!=0&&
            s.objects.iter().any(|o|o.pointer_self==a.object))
    }
    pub(crate) fn task_observation(&self,s:&GameState,info:&crate::special::Intel)->bool{
        (info.supers.iter().any(|q|q.seat==self.id&&q.ready&&q.kind==4)
          ||self.tasks.tasks.values().any(|t|t.action()=="Iron"&&matches!(t.stage,task_book::Stage::Active|task_book::Stage::Assault)))
            && (self.reaction.session!=Some((s.economy_session_id,self.ptr))
                ||self.reaction.last.is_none_or(|f|s.current_frame<f||s.current_frame-f>=if self.drain.raid_until.is_some_and(|t|s.current_frame<=t){5}else{15}))
    }
    pub(crate) fn task_tick(&self,f:u32)->bool{self.reaction.last==Some(f)}
    pub(crate) fn react(&mut self,s:&Snap,io:&mut impl Native,testing:bool)->Result<()>{
        let io=&mut TaskCommands{snap:s,inner:io};
        if testing&&self.reaction.last==Some(s.s.current_frame){
            let mut keys=self.reaction.active.iter().copied().collect::<Vec<_>>();keys.sort_unstable();
            io.observe(serde_json::json!({"emergency":keys,"prepared":self.reaction.work.len(),"supers":s.intel.supers.iter().map(|q|(q.seat,q.index,q.kind,q.ready,q.radius)).collect::<Vec<_>>(),"native_frame":s.intel.frame,"shields":s.intel.shield_time.iter().map(|(&(p,n),&remaining)|(p,n,remaining)).collect::<Vec<_>>()}));
        }
        let tick=self.reaction.last==Some(s.s.current_frame);
        let enabled=yes(get(s.tasks_for(self.ptr).0,"Settings","Enabled"));
        let Some(h)=s.s.houses.iter().find(|h|h.self_==self.ptr&&controlled(h))else{return Ok(())};
        let interrupted=self.reaction.utility_failed==Some(s.s.current_frame);
        // A successful refresh publishes before emergency / utility work.
        // Disabled refresh returns without publishing. A disabled production
        // selection still explicitly publishes the idle stage.
        let refreshed=tick || interrupted || self.reaction.combat_refresh==Some(s.s.current_frame);
        if (enabled && refreshed) || self.reaction.production_refresh==Some(s.s.current_frame){
            self.reaction.publish_iron(s,h,enabled.then_some(&self.tasks),io);
        }
        if tick || interrupted{self.reaction.finish_ore_escapes(s,h,io);}
        if (!tick && !interrupted)||!enabled{
            if self.reaction.economic_pending(){self.reaction.apply_economic_route(&View::build(s,h),io)?;}
            return Ok(())
        }
        let v=View::build(s,h);
        self.reaction.initiates.clear();
        for t in self.tasks.tasks.values().filter(|t|t.stage==task_book::Stage::Active&&t.action()=="PrepareBrutes"){
            self.reaction.initiates.extend(t.requests.iter().filter(|r|!r.terminal()).filter_map(|r|r.unit));
        }
        self.reaction.clear_task_exits(&v,&self.operations,io)?;
        self.reaction.flush(&v,io)?;
        self.reaction.apply_economic_route(&v,io)?;
        self.recognize_trucks(&v);
        // The reference handles exits and emergencies before utility supers.
        // A failed target selection ends only the remainder of this task tick.
        if interrupted {return Ok(())}
        self.reaction.apply_captives(&v,io,testing)?;
        self.reaction.apply_mutants(&v,io,testing)?;
        self.reaction.execute_tasks(&v,&mut self.tasks,io,testing)?;
        self.drain.raid_until=self.reaction.raid_until;
        self.tasks.publish(&mut self.operations);
        self.reaction.publish_iron(s,h,Some(&self.tasks),io);
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn task26_overlapping_reads(){
 use crate::brain::{directions::{campaign::fixtures::{map,state},tests::replay_setup}};
 use crate::special::Feed;
 use serde_json::{Value,json};
 use std::{fs,path::PathBuf};
 let dir=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("timing26_cases");


 let load=|k:&str|serde_json::from_slice::<Value>(&fs::read(dir.join(format!("{k}.json"))).unwrap()).unwrap();
 let (mut w,_)=replay_setup().unwrap();map(&mut w,false);
 let houses=json!([[1,1,false,2],[2,2,false,4],[3,3,false,10]]);
 let scenarios=load("late");let mut logs=vec![];let mut mismatch=vec![];let mut ticks=0;
 for ex in scenarios.as_array().unwrap(){
  let mut scene=vec![];
  let mut b=Brain::new(1,1);let ops=missions::Operations::default();
  let mut s=state(&mut w,&json!({"frame":100,"houses":houses,"units":ex["units"]}));
  s.houses[1].money=serde_json::from_value(ex["money"].clone()).unwrap();
  let hot=dir.join("hot");w.listener.update_tasks(&hot.join("base"),&mut w.cfg);let offset=w.listener.special_rev-1;
  let raid=ex["raid"].as_u64().map(|n|n as u32);
  for (j,step)in ex["steps"].as_array().unwrap().iter().enumerate(){
   ticks+=1;
   let f=step["f"].as_u64().unwrap()as u32;s.current_frame=f;
   let sub=step["v"].as_str().unwrap();
   // The source fixture polls production and combat at 101, both
   // skip. Only the paired variant also reads combat exclusions.
   b.timers.insert((12,0),f+1);
   b.timers.insert((15,0),if f==101 && ex["name"].as_str().unwrap().ends_with("-1"){f}else{f+1});
   b.drain.raid_until=raid;
   if j>0{
     let read=b.task_input_due(&s);
     w.listener.poll_special(&hot.join(format!("u{sub}")),&mut w.cfg,read);
   }
   let mut entries=step["feed"].clone();
   if ex["name"]=="prefixFix"&&f>=102{entries.as_array_mut().unwrap().retain(|x|x[1]!=3);}
   let intel=Feed::decode(f,123,&serde_json::to_vec(&json!({"pid":123,"frame":f,"supers":entries})).unwrap()).unwrap();
   let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
   snap.troops=units::Groups::upper_bound(&s);
   assert!(snap.troops.ready(f));
   let v=View::build(&snap,&s.houses[0]);let mut p=Plan::default();
   b.reaction.plan(&v,&ops,&mut b.drain,&mut p);
   let got=p.orders.iter().filter(|q|q.op==9&&q.kind==1).map(|q|json!([q.op,q.seat,q.kind,q.heap,q.x,q.y])).collect::<Vec<_>>();
   let last=b.reaction.last.map(|v|v as i64).unwrap_or(-1);
   if step["rev"]!=w.listener.special_rev-offset||step["orders"]!=json!(got)||step["last"]!=last||step["error"].is_null()!=p.maneuver_error.is_none(){mismatch.push((ex["name"].clone(),f));}
   scene.push(json!({"f":f,"orders":got,"last":last,"rev":w.listener.special_rev-offset,"error":p.maneuver_error,"enabled":get(&w.cfg.special,"Settings","Enabled")}));
  }
  logs.push(scene);
 }
 eprintln!("{ticks} ticks, mismatch {} first {:?}",mismatch.len(),mismatch.iter().take(6).collect::<Vec<_>>());
 if let Some(out)=std::env::var_os("NX_TS26_RESULTS"){
   fs::write(out,serde_json::to_vec(&logs).unwrap()).unwrap();
 }
 assert_eq!(ticks,1568);
 assert!(mismatch.is_empty());
}

// Special commands also bypass the combat dispatch queue (boarding, entry,
// unloading and emergency stops). Reject a locked actor without recording
// success for its task. The engine still rechecks at actual execution time.
struct TaskCommands<'a,'b,N>{snap:&'a Snap<'b>,inner:&'a mut N}
impl<N:Native> Native for TaskCommands<'_,'_,N>{
    fn query(&mut self,q:ManeuverQuery)->Result<ManeuverQuery>{self.inner.query(q)}
    fn watch_chrono(&mut self,u:&Object,sent:u32,dest:Pos){
        self.inner.watch_chrono(u,sent,dest);
    }
    fn chrono_arrived(&self,u:&Object,sent:u32,dest:Pos)->bool{
        self.inner.chrono_arrived(u,sent,dest)
    }
    fn chrono_snapshot(&mut self)->Result<Option<GameState>>{self.inner.chrono_snapshot()}
    fn refreshed(&mut self,f:u32)->Result<Option<GameState>>{self.inner.refreshed(f)}
    fn hold_marker(&self)->bool{self.inner.hold_marker()}
    fn ore_escape(&self)->bool{self.inner.ore_escape()}
    fn observe(&mut self,r:serde_json::Value){self.inner.observe(r);}
    fn write(&mut self,o:Order,why:&str)->bool{
        if matches!(o.op,3|7){
            if let Some(u)=self.snap.index.get(&o.actor){
                if (o.heap==0||o.heap==u.unique_id)&&crate::brain::fire::order_locked(self.snap,u){
                    self.inner.reject(u,why,if u.berserk{"berserk"}else{"magnetic control"},None);
                    return false
                }
            }
        }
        self.inner.write(o,why)
    }
}

#[cfg(test)]
#[path="reaction_tests.rs"]
mod tests;
#[cfg(test)]
#[path="motion_tests.rs"]
mod motion_tests;

#[cfg(test)]
#[test]
fn task26_seat_readers(){
 use crate::brain::{directions::{campaign::fixtures::{map,state},tests::replay_setup}};
 use crate::special::Feed;
 use serde_json::{Value,json};
 use std::{fs,path::PathBuf};
 let dir=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("timing26_cases");


 let load=|k:&str|serde_json::from_slice::<Value>(&fs::read(dir.join(format!("{k}.json"))).unwrap()).unwrap();
 let (mut w,_)=replay_setup().unwrap();map(&mut w,false);
 let scenarios=load("late");let mut logs=vec![];let mut mismatch=vec![];let mut ticks=0;
 for mode in ["peer","peer_human","follower","leader","both","apart","unit3","off3"]{
 let allied=!matches!(mode,"peer"|"peer_human");
 let other=if allied{3}else{2};
 let leader=matches!(mode,"leader"|"both");
 let houses=json!([[1,1,false,if allied{10}else{2}],[2,2,false,4],[3,3,false,10]]);
 for ex in scenarios.as_array().unwrap(){
  if ex["name"].as_str().unwrap().ends_with("-1")!=leader{continue;}
  let mut peer=Brain::new(other as i32,other);
  let mut scene=vec![];
  let mut b=Brain::new(1,1);let ops=missions::Operations::default();
  let mut s=state(&mut w,&json!({"frame":100,"houses":houses,"units":ex["units"]}));
  s.houses[1].money=serde_json::from_value(ex["money"].clone()).unwrap();
  // These variants contain only SpecialTasks.ini. Keep the original
  // model and navigation settings live while varying that one input.
  let hot=dir.join("hot");
  w.listener.poll_special(&hot.join("base"),&mut w.cfg,true);
  assert!(w.listener.issue.is_none());
  let offset=w.listener.special_rev-1;
  w.cfg.tactical.entry("Maneuver".into()).or_default().insert("Enabled".into(),"yes".into());
  let mut readers=TaskReaders::new(&w,[1,other].into_iter());
  let raid=ex["raid"].as_u64().map(|n|n as u32);
  for (j,step)in ex["steps"].as_array().unwrap().iter().enumerate(){
   ticks+=1;
   let f=step["f"].as_u64().unwrap()as u32;s.current_frame=f;
   let sub=step["v"].as_str().unwrap();
   // Combat is due on one seat, both seats or neither at 101.
   // Only a leader that actually plans reads the entire team's exclusions.
   let hit=f==101;
   b.timers.insert((12,0),f+4);
   b.timers.insert((15,0),if hit&&leader{f}else{f+3});
   b.drain.raid_until=raid;
   s.houses[1].is_human_player=mode=="peer_human";
   peer.timers.insert((12,0),if hit&&mode=="unit3"{f}else{f+4});
   peer.timers.insert((15,0),if hit&&matches!(mode,"follower"|"apart"|"both"|"peer"|"peer_human"){f}else{f+3});
   peer.reaction.session=Some((s.economy_session_id,other));peer.reaction.last=Some(100);
   let local=b.task_input_due(&s);
   let second=peer.task_input_due(&s);
   let read=local||second;
   if hit{
     assert_eq!(local,leader);
     assert_eq!(second,matches!(mode,"peer"|"both"|"apart"|"unit3"|"follower"));
   }
   if j>0{w.listener.poll_special(&hot.join(format!("u{sub}")),&mut w.cfg,read);}
   let mut entries=step["feed"].clone();
   if ex["name"]=="prefixFix"&&f>=102{entries.as_array_mut().unwrap().retain(|x|x[1]!=3);}
   let intel=Feed::decode(f,123,&serde_json::to_vec(&json!({"pid":123,"frame":f,"supers":entries})).unwrap()).unwrap();
   let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
   snap.troops=units::Groups::upper_bound(&s);
   assert!(snap.troops.ready(f));
   if allied{
    snap.allies.ready=true;
    snap.allies.teams=if mode=="apart"{vec![vec![1],vec![3]]}else{vec![vec![1,3]]};
   }
   readers.publish(&mut snap,[&b,&peer]);
   let (ini,_,version)=snap.tasks_for(1);
   if hit{
    if !leader{assert_eq!(version-offset,1,"inactive reader");}
    if matches!(mode,"peer"|"apart"|"leader"|"both"|"unit3"){
     assert_eq!(snap.tasks_for(other).0,&w.cfg.special);
    }else{
     assert_eq!(snap.tasks_for(other).2-offset,1,"inactive peer");
    }
   }
   let v=View::build(&snap,&s.houses[0]);let mut p=Plan::default();
   b.reaction.plan(&v,&ops,&mut b.drain,&mut p);
   let got=p.orders.iter().filter(|q|q.op==9&&q.kind==1).map(|q|json!([q.op,q.seat,q.kind,q.heap,q.x,q.y])).collect::<Vec<_>>();
   let last=b.reaction.last.map(|v|v as i64).unwrap_or(-1);
   if step["rev"]!=version-offset||step["orders"]!=json!(got)||step["last"]!=last||step["error"].is_null()!=p.maneuver_error.is_none(){mismatch.push((ex["name"].clone(),f));}
   let mut row=json!({"mode":mode,"case":ex["name"],"local":local,"peer":second,"f":f,"orders":got,"last":last,"rev":version-offset,"error":p.maneuver_error,"enabled":get(ini,"Settings","Enabled")});
   if allied{
    row["rev3"]=json!(snap.tasks_for(3).2-offset);
    row["team"]=json!(snap.allies.cohort(&s,&s.houses[2]));
   }
   scene.push(row);
  }
  logs.push(scene);
 }
 eprintln!("{ticks} ticks, mismatch {} first {:?}",mismatch.len(),mismatch.iter().take(6).collect::<Vec<_>>());

 }
 if let Some(out)=std::env::var_os("NX_READERS26_RESULTS"){
  serde_json::to_writer(fs::File::create_new(out).unwrap(),&logs[..224]).unwrap();
 }
 if let Some(out)=std::env::var_os("NX_LEAD26_RESULTS"){
  serde_json::to_writer(fs::File::create_new(out).unwrap(),&logs[224..]).unwrap();
 }
 assert_eq!((logs.len(),ticks),(896,6272));
 assert!(mismatch.is_empty());
}
#[cfg(test)]
#[test]
fn task26_natural_readers(){reader_history(false)}
#[cfg(test)]
#[test]
fn task26_factory_readers(){reader_history(true)}
#[cfg(test)]
fn reader_history(factory:bool){
 use crate::brain::directions::{campaign::fixtures::{map,state},tests::replay_setup};
 use crate::special::Feed;
 use serde_json::{Value,json};
 use std::{fs,path::PathBuf};
 let source=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("timing26_cases");

 let (mut w,_)=replay_setup().unwrap();map(&mut w,false);
 let cases:Value=serde_json::from_slice(&fs::read(source.parent().unwrap().join(if factory{"timing26_factory.json"}else{"timing26_natural.json"})).unwrap()).unwrap();
 let hot=source.join("hot");
 let mut rows=vec![];let mut delta=vec![];
 for (i,ex) in cases.as_array().unwrap().iter().enumerate(){
  let mut b=Brain::new(1,1);
  let mut s=state(&mut w,&json!({"frame":100,"houses":[[1,1,false,2],[2,2,false,4],[3,3,false,10]],"units":ex["units"]}));
  s.houses[1].money=400;
  // Bind the synthetic actor to its already-catalogued real type.
  for (o,row) in s.objects.iter_mut().zip(ex["units"].as_array().unwrap()){
   let name=row[3].as_str().unwrap();
   let p=w.ids[name];
   assert_eq!(w.types[&p].cost,w.types[&o.pointer_technotypeclass].cost);
   assert!(w.weapons.contains_key(&p));
   o.pointer_technotypeclass=p;
  }
  w.listener.poll_special(&hot.join("base"),&mut w.cfg,true);
  assert!(w.listener.issue.is_none());
  assert_eq!(get(&w.cfg.tactical,"Maneuver","Enabled").to_lowercase(),"yes");
  let off=w.listener.special_rev-1;
  let mut readers=TaskReaders::new(&w,[1].into_iter());
  let mut history=vec![];
  let actors=s.objects.len();
  for step in ex["steps"].as_array().unwrap(){
   let f=step["f"].as_u64().unwrap()as u32;
   s.current_frame=f;
   if factory{
    s.objects.truncate(actors);s.factories.clear();
    let mode=ex["mode"].as_str().unwrap();
    if ex["at"]==f && mode!="none"{
     let house=if mode=="other"{2}else{1};
     let made=!matches!(mode,"queued"|"construction");
     let ptr=if mode=="zero"{0}else{0x6ABCDE};
     s.factories.push(Factory{owner:house,completed:made,object:ptr,..Default::default()});
     if !matches!(mode,"zero"|"missing"){
      let type_ptr=w.ids[ex["reg"].as_str().unwrap()];
      assert_eq!(w.types[&type_ptr].r#type,ex["type"].as_i64().unwrap()as i32);
      s.objects.push(Object{pointer_self:ptr,unique_id:454544,pointer_house:house,health:100,
       object_type:ex["object_type"].as_i64().unwrap()as i32,pointer_technotypeclass:type_ptr,in_limbo:true,on_map:false,..Default::default()});
     }
     if made&&house==1&&ptr!=0&&mode!="missing"{assert!(b.task_input_due(&s));}
    }
   }
   let sub=step["v"].as_str().unwrap();
   let due=[b.due(12,0,f),b.due(15,0,f),b.local_task_input_due(&s),b.task_input_due(&s)];
   let path=if sub=="orig"{hot.join("base")}else{hot.join(format!("u{sub}"))};
   w.listener.poll_special(&path,&mut w.cfg,due[3]);
   let intel=Feed::decode(f,123,&serde_json::to_vec(&json!({"pid":123,"frame":f,"supers":[[1,3,6,if f==115{1}else{0},0.5]]})).unwrap()).unwrap();
   let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
   snap.troops=units::Groups::upper_bound(&s);
   readers.publish(&mut snap,[&b]);
   let (ini,_,rev)=snap.tasks_for(1);
   let p=b.plan(&snap,&snap,&[1]);
   let orders=p.orders.iter().filter(|q|q.op==9&&q.kind==1).map(|q|json!([q.op,q.seat,q.kind,q.heap,q.x,q.y])).collect::<Vec<_>>();
   let flag=ini.get("Settings").and_then(|m|m.get("Enabled"));
   if json!(orders)!=step["orders"] || json!(flag)!=step["flag"] || json!(rev-off)!=step["rev"] ||
      json!(b.reaction.last)!=step["last"] || step["error"].is_null()!=p.maneuver_error.is_none(){
     delta.push((i,f));
   }
   history.push(json!({"f":f,"orders":orders,"next":[b.timers.get(&(12,0)),b.timers.get(&(15,0))],"due":due,"rev":rev-off,
    "enabled":get(ini,"Settings","Enabled"),"last":b.reaction.last,"production":b.reaction.production_refresh,"combat":b.reaction.combat_refresh,"error":p.maneuver_error}));
  }
  rows.push(history);
 }
 assert_eq!(rows.len(),if factory{324}else{168});
 if let Some(out)=std::env::var_os(if factory{"NX_FACTORY26_RESULTS"}else{"NX_NATURAL26_RESULTS"}){
  serde_json::to_writer(fs::File::create_new(out).unwrap(),&rows).unwrap();
 }
 eprintln!("{} histories {} missed {:?}",rows.len(),delta.len(),delta.iter().take(8).collect::<Vec<_>>());
 assert!(delta.is_empty());
}

#[cfg(test)]
#[test]
fn task26_allied_reader(){
    use crate::brain::directions::{campaign::fixtures::{map,state},tests::replay_setup};
    use serde_json::json;
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let root=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("timing26_cases");
    let input:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("late.json")).unwrap()).unwrap();
    let ex=input.as_array().unwrap().iter().find(|row|row["name"]=="15-off-double-0").unwrap();
    let hot=root.join("hot");
    for (mutual,connected,human,enabled,lead,expect,other) in [
        (true,true,false,true,false,false,false),(true,true,false,true,true,true,true),
        (false,true,false,true,false,false,true),(true,false,false,true,false,false,true),
        (true,true,true,true,false,false,false),(true,true,false,false,false,false,false)
    ]{
        let mut s=state(&mut w,&json!({"frame":101,"houses":[[1,1,false,2],[2,2,false,4],[3,3,false,10]],"units":ex["units"]}));
        s.houses[0].allies_mask|=1<<2;
        if mutual{s.houses[1].allies_mask|=1<<1;}
        s.houses[1].is_human_player=human;
        w.listener.update_tasks(&hot.join("base"),&mut w.cfg);
        let mut readers=TaskReaders::new(&w,[1,2].into_iter());
        let rev=w.listener.special_rev;
        let mut brains=[Brain::new(1,1),Brain::new(2,2)];
        for brain in &mut brains{
            brain.timers.insert((12,0),102);
            brain.timers.insert((15,0),if (brain.id==1)==lead{101}else{102});
            brain.reaction.session=Some((s.economy_session_id,brain.ptr));
            brain.reaction.last=Some(100);
        }
        w.listener.update_tasks(&hot.join(format!("u{}",ex["steps"][1]["v"].as_str().unwrap())),&mut w.cfg);
        assert_eq!(get(&w.cfg.special,"Settings","Enabled"),"off");
        w.cfg.tactical.entry("Maneuver".into()).or_default().insert("Enabled".into(),if enabled{"yes"}else{"no"}.into());
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        snap.troops=units::Groups::upper_bound(&s);
        snap.allies.ready=connected;
        snap.allies.teams=vec![vec![1,2]];
        readers.publish(&mut snap,&brains);
        let (ini,_,curr)=snap.tasks_for(1);
        assert_eq!(curr,rev+u64::from(expect));
        assert_eq!(get(ini,"Settings","Enabled"),if expect{"off"}else{"yes"});
        assert_eq!(snap.tasks_for(2).2,rev+u64::from(other));
    }
}

#[cfg(test)]
impl Reaction{
 pub(in crate::brain) fn crew26_set_owner(&mut self,k:Key,mode:&str){
  if mode=="reactive"{self.active.insert(k);}
  if mode=="egress"{self.task_exits.insert(k,Default::default());}
 }
}

#[cfg(test)]
#[test]
fn chrono_task_keeps_the_visit_across_the_command_filter(){
    // Valley 27q, first trip. The next decision is outside the circle,
    // but a task refresh saw this very carrier inside it at 25317.
    #[derive(Default)]
    struct Tape{obs:crate::bridge::ChronoArrivals,frame:u32,orders:Vec<Order>}
    impl Native for Tape{
        fn watch_chrono(&mut self,u:&Object,sent:u32,dest:Pos){self.obs.watch(2,u,sent,dest);}
        fn chrono_arrived(&self,u:&Object,sent:u32,dest:Pos)->bool{self.obs.arrived(2,u,sent,dest,self.frame)}
        fn hold_marker(&self)->bool{true}
        fn query(&mut self,_:ManeuverQuery)->Result<ManeuverQuery>{panic!("unexpected probe")}
        fn write(&mut self,o:Order,_:&str)->bool{self.orders.push(o);true}
    }
    let mut w=crate::brain::expansion::tests::fixture_world();
    for (k,reg) in [(1,"GACSPH"),(2,"FV"),(4,"ENGINEER")]{
        w.types.get_mut(&k).unwrap().reg_id=reg.into();
        w.ids.insert(reg.into(),k);
    }
    let info=crate::special::Intel::default();
    let (house,truck,man,dest)=(430669864,(518089936,1267103),(526391088,1266858),(62592,45440));
    let unit=|(p,id),class,ty,at|Object{pointer_house:house,pointer_self:p,unique_id:id,object_type:class,
        pointer_technotypeclass:ty,health:200,on_map:true,current_mission:5,coordinates:Some(xy(at)),..Default::default()};
    let mut rider=unit(man,15,4,(38073,58439));
    rider.on_map=false;rider.in_limbo=true;rider.transporter=truck.0;rider.current_mission=7;
    let mut s=GameState{current_frame:25205,economy_session_id:160563255439414,
        houses:vec![House{self_:house,array_index:2,faction:"British".into(),..Default::default()}],
        objects:vec![unit(truck,1,2,(43392,58496)),rider,unit((800,801),6,1,(21000,12000))],
        ..Default::default()};
    let mut t=task_book::example("ChronoTeam","FV",truck,(0,0));
    t.requests.push(task_book::example("ChronoTeam","ENGINEER",man,(0,0)).requests.remove(0));
    t.rally=Some((169,228));t.raid.sent=Some((s.current_frame,dest));
    let mut io=Tape::default();io.obs.observe(&s);
    {
        let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
        let reg=snap.chrono_guard(2,&s.objects[0],25205,dest).unwrap();
        assert_eq!((reg.actor,reg.heap,reg.target,reg.z),(truck.0,truck.1,man.0,man.1 as i32));
        assert_eq!((reg.x,reg.y),(25205,244|(177<<16)));
        assert!(snap.chrono_guard(1,&s.objects[0],25205,dest).is_none());
        assert!(snap.chrono_guard(2,&s.objects[0],25204,dest).is_none());
        let mut b=Brain::new(2,house);
        assert!(!b.keeps_chrono_guard(&snap,reg));
        let name=t.name.clone();
        b.tasks.tasks.insert(name.clone(),t);
        assert!(b.keeps_chrono_guard(&snap,reg));
        for bad in [Order{x:25204,..reg},Order{y:reg.y+1,..reg},Order{actor:1,..reg},
            Order{target:1,..reg},Order{heap:1,..reg},Order{z:1,..reg},Order{seat:1,..reg}]{
            assert!(!b.keeps_chrono_guard(&snap,bad));
        }
        let mut other=s.clone();other.objects[1].unique_id+=1;
        assert!(!b.keeps_chrono_guard(&Snap::new(&info,&w,&other,&[],[0;4],0,vec![]),reg));
        other=s.clone();other.objects.push(other.objects[1].clone());
        assert!(!b.keeps_chrono_guard(&Snap::new(&info,&w,&other,&[],[0;4],0,vec![]),reg));
        other=s.clone();other.houses[0].is_human_player=true;
        assert!(!b.keeps_chrono_guard(&Snap::new(&info,&w,&other,&[],[0;4],0,vec![]),reg));
        other=s.clone();other.objects[0].current_mission=16;
        assert!(!b.keeps_chrono_guard(&Snap::new(&info,&w,&other,&[],[0;4],0,vec![]),reg));
        b.tasks.tasks.get_mut(&name).unwrap().stage=task_book::Stage::Assault;
        assert!(!b.keeps_chrono_guard(&snap,reg));
        t=b.tasks.tasks.shift_remove(&name).unwrap();t.stage=task_book::Stage::Active;
        TaskCommands{snap:&snap,inner:&mut io}.watch_chrono(&s.objects[0],s.current_frame,dest);
    }
    assert!(io.obs.active());
    s.current_frame=25273;io.obs.observe(&s);
    s.current_frame=25317;s.objects[0].current_mission=11;s.objects[0].coordinates=Some(xy((62364,45668)));
    io.obs.observe(&s);io.obs.finish(2,25273);
    s.current_frame=25361;s.objects[0].coordinates=Some(xy((61501,47043)));
    io.obs.observe(&s);io.frame=s.current_frame;
    let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
    let v=View::build(&snap,&s.houses[0]);
    let mut filtered=TaskCommands{snap:&snap,inner:&mut io};
    assert!(!filtered.chrono_arrived(&s.objects[0],25204,dest));
    assert!(filtered.chrono_arrived(&s.objects[0],25205,dest));
    Reaction::default().raid(&v,&mut t,&mut filtered).unwrap();
    assert_eq!(t.stage,task_book::Stage::Assault);
    assert_eq!(io.orders.len(),1);
    let q=io.orders[0];assert_eq!((q.seat,q.kind,q.actor,q.heap),(2,16,truck.0,truck.1));
    io.obs.finish(2,25361);assert!(!io.obs.active());
}

impl Snap<'_> {
    pub(crate) fn chrono_guard(&self,seat:i32,u:&Object,sent:u32,dest:Pos)->Option<Order>{
        let (x,y)=cell(dest);
        if !(0..32768).contains(&x)||!(0..32768).contains(&y)||sent!=self.s.current_frame||
            !self.s.houses.iter().any(|h|h.array_index==seat&&h.self_==u.pointer_house&&
                !h.defeated&&!h.current_player&&!h.is_human_player){return None}
        if self.index.get(&u.pointer_self).is_none_or(|o|id(o)!=id(u)||o.pointer_house!=u.pointer_house)||
            !live(u)||u.object_type!=1||u.mind_controlled||u.transporter!=0||u.current_mission==16||
            crate::brain::fire::order_locked(self,u){return None}
        let &[man]=self.crews.get(&u.pointer_self)?.as_slice()else{return None};
        if man.pointer_house!=u.pointer_house||man.object_type!=15||man.transporter!=u.pointer_self||
            man.mind_controlled||man.health<=0||crate::brain::fire::order_locked(self,man){return None}
        Some(Order{op:9,kind:3,seat,actor:u.pointer_self,heap:u.unique_id,target:man.pointer_self,
            z:man.unique_id as i32,x:sent as i32,y:x|(y<<16),..Default::default()})
    }
}
impl Brain {
    pub(crate) fn keeps_chrono_guard(&self,s:&Snap,q:Order)->bool{
        if q.seat!=self.id||q.kind!=3||q.op!=9||s.s.current_frame<q.x as u32{return false}
        let Some(&u)=s.index.get(&q.actor)else{return false};
        if self.ptr!=u.pointer_house||u.unique_id!=q.heap{return false}
        let dest=crate::brain::ground::mid((q.y&65535,q.y>>16));
        let Some(pair)=s.chrono_guard(q.seat,u,s.s.current_frame,dest)else{return false};
        if (pair.target,pair.z)!=(q.target,q.z)||!yes(get(s.tasks_for(self.ptr).0,"Settings","Enabled")){return false}
        self.tasks.tasks.values().any(|t|t.action()=="ChronoTeam"&&t.stage==task_book::Stage::Active&&
            t.raid.sent==Some((q.x as u32,dest))&&t.requests.chunks_exact(2).any(|r|
                r[0].state==task_book::State::Active&&r[1].state==task_book::State::Active&&
                r[0].unit==Some((q.actor,q.heap))&&r[1].unit==Some((q.target,q.z as u32))&&!r[1].returning))
    }
}

#[cfg(test)]
#[test]
fn settlement_precedes_the_first_task_tick() {
    use crate::brain::directions::{campaign::fixtures::{map,state},tests::replay_setup};
    use serde_json::json;
    let Some((mut w,_))=replay_setup() else {return};
    map(&mut w,false);
    w.ore_ready=false;
    let initial=json!({"frame":30,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
        [100,1100,1,"HTK",1,2688,2688,180,500,5,0,false,false],
        [101,1101,1,"DESO",1,2688,2688,150,600,5,0,false,false],
        [102,1102,2,"HTNK",1,3712,2688,400,900,5,0,false,false],
        [103,1103,1,"SMCV",1,1664,2688,1000,3000,5,0,false,false]
    ]});
    let mut s=state(&mut w,&initial);
    // Economic scoring reads the full weapon and building catalogs.
    // Use the real type addresses for this fixture's unmodified types.
    for (u,name) in s.objects.iter_mut().zip(["HTK","DESO","HTNK","SMCV"]) {
        u.pointer_technotypeclass=w.ids[name];
    }
    s.objects[1].transporter=100;
    s.objects[1].on_map=false;
    s.objects[1].in_limbo=true;
    let intel=crate::special::Intel::default();
    struct Recorder(Vec<Order>);
    impl Native for Recorder {
        fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery> {
            q.version=1;
            for p in &mut q.probes {p.valid=true;p.reachable=true;p.waypoint=p.goal;}
            Ok(q)
        }
        fn write(&mut self,q:Order,_:&str)->bool {self.0.push(q);true}
        fn hold_marker(&self)->bool {true}
    }
    let mut io=Recorder(vec![]);
    for mode in 0..5 {
        let mut inactive=s.clone();
        let h=&mut inactive.houses[0];
        match mode {
            0=>h.is_human_player=true,
            1=>h.current_player=true,
            2=>h.is_game_over=true,
            3=>h.defeated=true,
            _=>h.is_loser=true,
        }
        inactive.objects[3].object_type=6;
        inactive.objects[3].pointer_technotypeclass=w.ids["NACNST"];
        let snap=Snap::new(&intel,&w,&inactive,&[],[!0;4],0,vec![]);
        let mut b=Brain::new(1,1);
        b.plan(&snap,&snap,&[1]);
        b.react(&snap,&mut io,false).unwrap();
        assert!(b.reaction.last.is_none() && io.0.is_empty());
        assert!(!b.tasks.tasks.contains_key("DESOHTKMOV"));
    }
    let mut b=Brain::new(1,1);
    for f in [30,31,36,45,60] {
        s.current_frame=f;
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        b.plan(&snap,&snap,&[1]);
        b.react(&snap,&mut io,false).unwrap();
        assert!(io.0.is_empty());
        assert_eq!(b.reaction.last,None);
        assert!(!b.tasks.tasks.contains_key("DESOHTKMOV"));
    }
    // A visible yard enables the economic pass and the first task update,
    // without imposing another 15-frame wait.
    s.current_frame=61;
    s.objects[3].object_type=6;
    s.objects[3].pointer_technotypeclass=w.ids["NACNST"];
    let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
    b.plan(&snap,&snap,&[1]);
    assert_eq!(b.reaction.last,Some(61));
    b.react(&snap,&mut io,false).unwrap();
    assert!(b.tasks.tasks.contains_key("DESOHTKMOV"));
}
