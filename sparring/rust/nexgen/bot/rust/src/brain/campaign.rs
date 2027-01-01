#[path="reaction.rs"] pub(in crate::brain) mod reaction;
#[path="drain.rs"] pub(in crate::brain) mod drain;
#[path="avoidance.rs"] mod avoidance;
#[path="corner.rs"] mod corner;
#[path="coordination.rs"] mod coordination;
#[cfg(test)] pub(in crate::brain) use coordination::tests as fixtures;
#[path="crush.rs"] mod crush;
#[path="infantry.rs"] mod infantry;
#[path="allied.rs"] mod allied;
#[path="fleet.rs"] mod fleet;
#[path="jets.rs"] mod jets;
#[path="rotor.rs"] mod rotor;
#[path="spider.rs"] mod spider;
#[cfg(test)] #[path="bunker_tests.rs"] mod bunker_tests;
#[cfg(test)] #[path="spider_tests.rs"] mod spider_tests;
#[cfg(test)] #[path="rotor_tests.rs"] mod rotor_tests;
#[cfg(test)] #[path="fleet_tests.rs"] mod fleet_tests;
#[cfg(test)] #[path="jet_tests.rs"] mod jet_tests;
#[path="french.rs"] mod french;
#[path="desolator.rs"] mod desolator;
#[path="yuri.rs"] mod yuri;
#[path="dispatch.rs"] mod dispatch;
pub(crate) use dispatch::Native;
pub(in crate::brain) use dispatch::Dispatch;
#[path="pressure.rs"] mod pressure;
#[path="approach.rs"] mod approach;
#[path="tower.rs"] mod tower;
#[path="circles.rs"] mod circles;
#[path="breakout.rs"] mod breakout;
#[path="escort.rs"] mod escort;
#[path="guard.rs"] mod guard;
#[path="allocation.rs"] mod allocation;
#[path="formation.rs"] mod formation;
#[path="clash.rs"] mod clash;
#[path="withdraw.rs"] mod withdraw;
#[path="interrupt.rs"] mod interrupt;
#[path="contact.rs"] mod contact;
pub(in crate::brain) use contact::hostile;
use super::*;
use super::super::{ground::raw,fire::Exposure,profiles::Effect};
use march::{Step,d};
use std::cmp::Reverse;
use super::role as innate;
pub(in crate::brain) use allied::active_role;

// Configuration remains literal. Aliases only apply inside the combat planner.
fn role<'a>(v:&View<'a>,o:&Object)->&'a str{
    allied::role_for(v,o)
}

#[derive(Default,Debug,Clone,Copy,PartialEq,Eq)]
pub(super) enum Assignment{#[default] Direction,Field,Near,Far,Pressure}
#[derive(Default,Debug,Clone)]
pub(super) struct State{
    pub task:Assignment,pub front:Option<Front>,identity:Option<(Ptr,u32,Ptr,Pos)>,
    pub assembly:march::Assembly,pub route:march::Route,
    pressure:pressure::March,path:approach::Approach,denied:tower::Denied,assigned:BTreeSet<Ptr>,layout:formation::Layout,exit:withdraw::Departure,battle:Option<contact::Encounter>,commitment:Option<contact::Commitment>,pub engaged:bool,pub encounter:bool,pub regroup:bool,pub escape:bool,pub released:bool,pub bypass:bool,pub french:bool,
    left:Option<Pos>,turned:Option<u32>,reason:String,foes:BTreeSet<(Ptr,u32)>,
    avoid:Vec<(Ptr,u32,Pos,f64,u32)>,pub radiation:bool,
}
fn at(o:&Object)->(Ptr,u32,Ptr,Pos){(o.pointer_self,o.unique_id,o.pointer_house,raw(o))}
fn strength(v:&View,units:&[&Object])->i64{units.iter().map(|o|i64::from(v.w.price(o).max(100))).sum()}
fn origin(units:&[&Object])->Vector{center(units.iter().map(|o|raw(o))).unwrap()}
fn radius(v:&View,o:&Object)->f64{v.w.profile(o).map_or(0.,|p|p.reach())}
fn special(v:&View,o:&Object)->bool{
    if o.maneuver_telemetry_version>0{return o.has_mind_control||o.has_locomotor_attack}
    v.w.profile(o).is_some_and(|p|p.weapons.iter().any(|a|matches!(a.kind,Effect::Magnetic|Effect::Control)))
}
fn zones(v:&View,units:&[&Object])->Vec<(Vector,f64)>{
    units.iter().map(|&u|Exposure::new(v,u).radiation).find(|z|!z.is_empty()).unwrap_or_default()
}
fn active(s:&Squad)->bool{s.launched&&!s.retreat&&!s.state.released&&s.state.task==Assignment::Direction}
fn body<'a>(v:&View<'a>,s:&Squad,busy:&HashSet<Ptr>)->Vec<&'a Object>{
    s.members.iter().filter(|p|!busy.contains(p)).filter_map(|p|v.snap.index.get(p).copied()).collect()
}
fn enemy<'a>(v:&View<'a>,ptr:Ptr)->Option<&'a Object>{v.enemy.iter().copied().find(|u|u.pointer_self==ptr)}
fn age(s:&Squad,f:u32)->u32{s.state.turned.map_or(u32::MAX,|t|f.saturating_sub(t))}
fn commit(v:&View,s:&mut Squad,o:&Objective,f:&Front,reason:&str){
    let old=s.gate;
    s.gate=o.gate;s.target=o.target;
    let a=&mut s.state;
    a.task=Assignment::Direction;a.front=Some(f.clone());a.identity=v.snap.index.get(&s.target).map(|u|at(u));
    // A contact can interrupt the new route before its first search.
    // The wing still needs the last exclusion mask when gathering there.
    a.route=march::Route{forbidden:std::mem::take(&mut a.route.forbidden),..Default::default()};
    a.reason=reason.to_owned();
    if reason!="assign"{
        a.battle=None;a.engaged=false;a.encounter=false;a.regroup=false;a.escape=false;
        a.layout=Default::default();
        a.left=Some(old);a.turned=Some(v.f);
    }
}
fn avoid(v:&View,s:&mut Squad,foes:&[&Object],from:Vector,limit:usize){
    let mut nearest=foes.to_vec();nearest.sort_by_key(|o|d(from,raw(o)).to_bits());
    for &o in nearest.iter().take(limit){
        let id=o.pointer_self;let uid=o.unique_id;let expiry=v.f+360;
        let i=s.state.avoid.iter().position(|a|a.0==id);
        if let Some(i)=i{
            let old=&mut s.state.avoid[i];
            if old.1==uid&&gap(old.2,raw(o))<3.{old.4=expiry;continue}
        }
        let r=radius(v,o)+number_setting(v,"AvoidMargin",3.);
        let r=if special(v,o){r}else{r.min(12.)};
        let item=(id,uid,raw(o),r.max(7.),expiry);
        if let Some(i)=i{s.state.avoid[i]=item}else{s.state.avoid.push(item)}
        s.state.route.stamp=None;
    }
}
#[derive(Default,PartialEq,Eq)]
struct Allocation{
    // A newly opened crossing invalidates a failed formation even if its roster is unchanged.
    ground:u64,
    roster:Vec<(Ptr,u32,i32)>,fields:Vec<(Ptr,Vec<(Ptr,i32)>)>,sites:Vec<(Ptr,Pos)>,owners:Vec<Ptr>,
    locked:Vec<(u32,BTreeSet<Ptr>)>,home:Vec<(Ptr,Pos,i32,i32)>,
}
#[derive(Default)]
pub(in crate::brain) struct Director{
    infantry:infantry::Infantry,
    french:french::Armor,
    pub(in crate::brain) jobs:Vec<crate::brain::expansion::EscortObjective>,
    deso:desolator::Agents,
    docks:refinery::Docks,
    ranks:formation::Ranks,
    flags:coordination::Orders,
    mobile:avoidance::Mobile,
    fleet:fleet::Fleet,
    air:jets::Wings,
    rotor:rotor::Flight,
    hunters:spider::Hunters,
    current:Option<Box<Turn>>,
    body_forecasts:formation::BodyForecasts,
    runs:crush::Charges,push:pressure::Push,checks:Vec<tower::Check>,protection:circles::Protection,flank:breakout::Flank,escorts:escort::Screen,watch:guard::Watch,routes:allocation::Fields,followers:HashMap<Ptr,u32>,fallback:withdraw::Fallback,interrupts:interrupt::Escape,awareness:contact::Awareness,pub(super) env:Theater,pub(super) roster:Roster,
    previous:Option<Allocation>,allocation:allocation::Recruits,attempt:u32,identities:HashMap<Ptr,u32>,
    session:Option<(u64,Ptr)>,frame:u32,paths:Paths,
    last_report:Option<u32>,report:Option<serde_json::Value>,
    contacts_at_start:std::sync::Arc<ManeuverContacts>,
    rendezvous:HashMap<Ptr,(u32,u32,bool,Vector)>,
    pub(super) options:Vec<Objective>,closed:BTreeSet<Pos>,
    // The contact pass can run before this turn's allocation. Remember
    // which set of fronts was published, including amphibious additions.
    options_at:Option<(u32,bool)>,
    signature:Option<(BTreeSet<Pos>,Vec<(Pos,Ptr)>)>,
}
impl Director{
    // A wire snapshot can arrive between plans, including just before a
    // desolator stops. Use the same previous turn as contact prediction.
    fn capture_contacts(&mut self,v:&View,owners:&[Ptr]){
        let contacts=std::sync::Arc::make_mut(&mut self.contacts_at_start);
        contacts.owners.clear();
        contacts.owners.extend_from_slice(owners);
        contacts.previous.clear();
        if !self.awareness.previous.is_empty(){
            for unit in &v.enemy{
                if v.w.name(unit)=="DESO"{
                    if let Some(&last)=self.awareness.previous.get(&unit.pointer_self){
                        contacts.previous.insert(unit.pointer_self,last);
                    }
                }
            }
        }
        self.share_contacts(v);
    }
    pub(super) fn share_contacts(&self,v:&View){
        v.maneuver_contacts.replace(Some(self.contacts_at_start.clone()));
    }
    pub(super) fn begin(&mut self,v:&View,tanks:&[&Object]) {
        let key=(v.snap.s.economy_session_id,v.h.self_);
        if self.session!=Some(key)||v.f<self.frame{
            let jobs=std::mem::take(&mut self.jobs);
            *self=Self::default();self.session=Some(key);self.roster.next=1;
            self.jobs=jobs;
        }
        // The marker preview, urgent batches and final guard share one set
        // of landing cells. A new plan can start on the same game frame.
        self.body_forecasts.clear();
        self.protection.reserved.clear();
        self.protection.urgent.clear();
        self.frame=v.f;
        // Mobile intercepts also live in the original retreat_goals table. Prune before the unit-specific continuation check.
        self.mobile.corners.prune(v.f);
        self.fallback.corners.prune(v.f);
        self.mobile.last.retain(|p,(_,_,_,at)|v.f.saturating_sub(*at)<=90||self.roster.squads.iter().any(|s|s.retreat&&s.members.contains(p)));
        self.fallback.goals.retain(|p,g|v.f.saturating_sub(g.3)<=90||self.roster.squads.iter().any(|s|s.retreat&&s.members.contains(p)));
        let now:HashMap<_,_>=tanks.iter().map(|u|(u.pointer_self,u.unique_id)).collect();
        // A new ally, a defeat or a book reload can move a French tank
        // between the wing and the shared roster without changing its UID.
        for squad in &mut self.roster.squads {
            squad.members.retain(|p|v.snap.index.get(p).is_some_and(|u|allied::french(v,u)==squad.state.french));
        }
        self.retain_tank_roster(now);
    }
    fn retain_tank_roster(&mut self,now:HashMap<Ptr,u32>){
        for s in &mut self.roster.squads{
            // An explicitly assigned recruit can enter between observations.
            // A previously observed slot must still belong to the same unit.
            s.members.retain(|p|now.get(p).is_some_and(|uid|self.identities.get(p).is_none_or(|old|old==uid)));
            s.rear.retain(|p|s.members.contains(p));
        }
        self.prune_recruits(false);
        self.rendezvous.retain(|p,t|now.get(p)==Some(&t.0));
        self.identities=now;
    }
    fn prune_recruits(&mut self,after_defense:bool){
        // Invasion handling needs the previous expedition membership. A
        // defense can begin or end on the very tick its last core tank dies.
        // French wings leave the regular roster before this defense phase.
        self.roster.squads.retain(|s|{
            if s.members.is_empty(){return false}
            if (after_defense||s.state.french)&&s.state.task==Assignment::Direction&&s.members==s.rear&&!s.retreat&&!s.home{
                self.previous=None;
                for p in &s.members{self.rendezvous.remove(p);}
                return false
            }
            true
        });
    }
    pub(super) fn prepare(&mut self,v:&View,tanks:&[&Object],owners:&[Ptr],busy:&HashSet<Ptr>)->bool{
        self.options.clear();self.closed.clear();
        if tanks.is_empty()||!yes(get(&v.books.cfg.tactical,"Maneuver","UseDirections")){return false}
        let mut opts=self.env.prepare(v,owners);
        if opts.is_empty(){return false}
        self.flank.filter(v,tanks,&self.env,&mut opts,&mut self.closed);
        if self.env.land.fronts.len()==1&&self.closed.is_empty()&&
            !self.roster.squads.iter().any(|s|s.state.task==Assignment::Direction){return false}
        self.options=opts;
        self.options_at=Some((v.f,false));
        self.refresh_routes(v,busy);
        true
    }
    fn refresh_routes(&mut self,v:&View,busy:&HashSet<Ptr>){
        let signature=(self.closed.clone(),self.options.iter().map(|o|(o.gate,o.target)).collect());
        if self.signature.as_ref()!=Some(&signature){self.previous=None;self.signature=Some(signature);}
        self.retain(v,busy);
    }
    fn retain(&mut self,v:&View,busy:&HashSet<Ptr>){
        let mut held=BTreeSet::new();let mut occupied=BTreeSet::new();
        let mut rank:Vec<_>=self.roster.squads.iter().collect();
        rank.sort_by_cached_key(|s|{
            let remaining=if active(s){body(v,s,busy).into_iter().filter(|u|!s.rear.contains(&u.pointer_self))
                .map(|u|gap(raw(u),mid(s.gate))).fold(f64::INFINITY,f64::min)}else{f64::INFINITY};
            (s.state.reason.contains("DESO")&&age(s,v.f)<300,remaining.to_bits())
        });
        for s in rank{
            if s.state.released || !(active(s)||s.state.task==Assignment::Direction&&!s.launched&&!s.retreat&&!s.home)||
                self.closed.contains(&s.gate)||occupied.contains(&s.gate){continue}
            let Some(t)=enemy(v,s.target)else{continue};
            if s.state.identity==Some(at(t))&&march::open(v,s.gate)&&!self.env.land.inner.contains(&s.gate)&&!v.w.trees.contains(&s.gate){
                held.insert(s.id);occupied.insert(s.gate);
                occupied.extend(self.options.iter().filter(|o|o.target==s.target).map(|o|o.gate));
            }
        }
        for s in &mut self.roster.squads{
            // A new approach cannot interrupt a physical return. The pressure
            // controller releases the survivors only after they reach home.
            if held.contains(&s.id) || s.state.task==Assignment::Field || s.retreat || s.home ||
                s.state.released || (s.state.task==Assignment::Pressure && s.state.pressure.returning) ||
                self.options.is_empty() {continue}
            let units=body(v,s,busy);
            if units.is_empty(){continue}
            let from=origin(&units);let total=strength(v,&units);
            let closed=s.state.front.is_some()&&self.closed.contains(&s.gate);
            let mut offers:Vec<_>=self.options.iter().filter(|o|!occupied.contains(&o.gate)).collect();
            let pick=if closed{
                self.options.iter().filter(|o|o.defense<total)
                    .min_by_key(|o|(occupied.contains(&o.gate),Reverse(o.merit(from).to_bits()),o.gate))
            }else{
                if s.state.front.is_some()&&occupied.contains(&s.gate)&&active(s)&&enemy(v,s.target).is_some(){
                    if s.state.encounter&&s.state.engaged{continue}
                    offers.retain(|o|o.defense<=total&&(Some(o.gate)!=s.state.left||age(s,v.f)>=300)&&
                        self.env.reach.from_unit(v,units[0],o.gate));
                    if offers.is_empty(){continue}
                }
                if offers.is_empty(){offers.extend(self.options.iter());}
                if !self.closed.is_empty(){offers.retain(|o|o.funded(total,true));}
                offers.into_iter().min_by_key(|o|(s.state.front.is_none()||s.gate!=o.gate||s.target!=o.target,
                    s.target!=o.target,Reverse(o.merit(from).to_bits()),o.gate))
            };
            let Some(o)=pick else{continue};
            let Some(front)=self.env.land.fronts.iter().chain(self.env.hover.iter().flat_map(|a|&a.fronts)).chain(self.flank.added.iter()).find(|f|f.gate==o.gate)else{continue};
            if closed||s.state.task!=Assignment::Direction||s.state.front.as_ref()!=Some(front)||s.target!=o.target{
                if closed&&s.launched{self.awareness.formations.remove(&s.id);}
                commit(v,s,o,front,if closed&&s.launched{"blocked DESO"}else{"assign"})
            }
            occupied.insert(o.gate);
        }
    }
}

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub(in crate::brain) enum Purpose{Tree,Rally,Assemble,Advance,Guard,Join,Withdrawal,Fire,Screen}
#[derive(Clone,Debug,PartialEq)]
pub(in crate::brain) struct Action{
    pub step:Step,pub squad:u32,pub purpose:Purpose,pub target:Ptr,
    pub budget:Option<(Pos,f64)>,pub safety:bool,pub stationary:bool,
    pub limits:circles::Limits,pub reason:String,pub threats:Vec<(Ptr,f64)>,pub precise:Option<(Vector,Vec<Vector>)>,pub escaping:bool,pub tower_safe:bool,
}
// Later safety passes consume planned slots in dispatch order.
pub(in crate::brain) type Actions=indexmap::IndexMap<Ptr,Action>;
impl Action{
    fn new(s:&Squad,purpose:Purpose,step:Step)->Self{
        Self{step,squad:s.id,purpose,limits:Default::default(),target:0,budget:None,safety:false,stationary:false,reason:match purpose{
            Purpose::Advance=>format!("T1TANK:advance direction {:?}",s.gate),
            Purpose::Assemble=>"T1TANK:assemble".into(),_=>String::new()},threats:vec![],precise:None,escaping:false,tower_safe:false}
    }
}
impl Director{
    pub(super) fn turn<'a>(&mut self,v:&View<'a>,index:usize,units:&[&'a Object],reason:&str,foes:&[&Object],urgent:bool)->Result<bool>{
        let s=&self.roster.squads[index];
        if !active(s)||units.is_empty()||!yes(get(&v.books.cfg.tactical,"Maneuver","UseDirections")){return Ok(false)}
        let age=age(s,v.f);if age==0{return Ok(true)}
        let mut occupied=BTreeSet::new();let mut claimed=BTreeSet::new();
        for other in &self.roster.squads{
            if other.id==s.id||other.state.task!=Assignment::Direction||other.retreat||other.state.released||other.home{continue}
            occupied.insert(other.gate);claimed.insert(other.target);
        }
        let s=&mut self.roster.squads[index];
        let from=origin(units);let total=strength(v,units);let radiation=zones(v,units);
        let current:BTreeSet<_>=foes.iter().map(|o|(o.pointer_self,o.unique_id)).collect();
        let covered=|p|foes.iter().any(|u|gap(p,raw(u))<8f64.max(radius(v,u)+3.));
        if !current.is_disjoint(&s.state.foes){
            if age<150{return Ok(true)}
            if age<450&&!covered(mid(s.gate)){
                avoid(v,s,foes,from,5);return Ok(true)
            }
        }
        let require=reason.contains("DESO")||!radiation.is_empty()&&!self.closed.is_empty();
        // Before prepare(), geometry still belongs to the previous plan.
        // Evaluate those entrances against the forces present now. Leave
        // the actual allocation and its filtered options untouched.
        let fresh=self.options_at.filter(|&(frame,_)|frame!=v.f).map(|(_,hover)|{
            if hover{self.env.water_scores(v)}
            else{self.env.scores(v,&self.env.land.fronts,number_setting(v,"BaseRadius",6.))}
        });
        let mut choices=vec![];
        for o in fresh.as_ref().unwrap_or(&self.options){
            if o.gate==s.gate||require&&o.defense>=total||covered(mid(o.gate))||
                radiation.iter().any(|&(p,r)|d(p,mid(o.gate))<r+0.5){continue}
            // The original pool may have included other wings' amphibious
            // units or guns. Recheck the actual team for this gate.
            if s.state.french&&!self.french.openings.test(v,&self.awareness,o,units)?{continue}
            choices.push(o);
        }
        if !current.is_empty()&&!choices.iter().any(|o|!occupied.contains(&o.gate)&&!claimed.contains(&o.target)&&o.defense<=total)&&
            !covered(mid(s.gate))&&enemy(v,s.target).is_some(){
            avoid(v,s,foes,from,5);
            let a=&mut s.state;
            a.foes=current;a.turned=Some(v.f);a.battle=None;a.engaged=false;a.encounter=false;a.escape=false;
            a.route.done.clear();a.route.stamp=None;
            a.layout=Default::default();self.awareness.formations.remove(&s.id);
            return Ok(true)
        }
        let priority=|o:&Objective|{
            let mut penalty=1.;
            if occupied.contains(&o.gate){penalty*=0.5}
            if s.state.left==Some(o.gate)&&age<240{penalty*=0.25}
            if foes.iter().any(|u|gap(mid(o.gate),raw(u))<10.){penalty*=0.15}
            o.merit(from)*penalty
        };
        let top=choices.iter().map(|o|priority(o)).fold(0.,f64::max);
        choices.sort_by_cached_key(|o|(o.defense>total,occupied.contains(&o.gate),claimed.contains(&o.target),
            s.state.left==Some(o.gate)&&age<360,priority(o)<top*0.68,d(from,mid(o.gate)).to_bits(),Reverse(priority(o).to_bits()),o.gate));
        let spot=*units.iter().min_by_key(|o|d(from,raw(o)).to_bits()).unwrap();
        for o in choices.into_iter().take(4){
            if !urgent{
                let reachable=if fresh.is_some(){
                    march::distance(v,spot,mid(o.gate),0.5,f64::INFINITY).is_finite()
                }else{self.env.reach.from_unit(v,spot,o.gate)};
                if !reachable{continue}
            }
            let Some(front)=self.env.land.fronts.iter().chain(self.env.hover.iter().flat_map(|a|&a.fronts)).chain(self.flank.added.iter()).find(|f|f.gate==o.gate)else{continue};
            if !foes.is_empty(){avoid(v,s,foes,from,5)}
            s.state.foes=current;self.awareness.formations.remove(&s.id);commit(v,s,o,front,reason);return Ok(true)
        }
        Ok(false)
    }
    pub(super) fn surplus(&mut self,v:&View,all:&Members,blocked:&HashSet<Ptr>){
        let free:Vec<_>=self.options.iter().filter(|o|!self.roster.squads.iter().any(|s|
            s.state.task==Assignment::Direction&&!s.retreat&&(s.target==o.target||s.gate==o.gate))).collect();
        if free.is_empty(){return}
        for s in &mut self.roster.squads{
            if s.state.task!=Assignment::Direction||s.members.len()<6||s.retreat||s.home||s.state.encounter||!s.rear.is_empty()||
                s.members.iter().any(|p|blocked.contains(p)||!all.contains_key(p)){continue}
            let mut team:Vec<_>=s.members.iter().copied().collect();
            team.sort_by_key(|p|(gap(all[p].at,mid(s.gate)).to_bits(),*p));
            let need=self.options.iter().find(|o|o.gate==s.gate).map_or(0,|o|o.defense);
            for split in 3..team.len()-2{
                let (core,tail)=team.split_at(split);
                if power(core.iter().copied(),all)<need||!ready(core.iter().map(|p|&all[p]))||
                    !ready(tail.iter().map(|p|&all[p]))||!tail.iter().all(|p|march::start(v,v.snap.index[p])){continue}
                if !free.iter().any(|o|o.funded(power(tail.iter().copied(),all),!self.closed.is_empty())&&
                    tail.iter().all(|p|self.env.reach.from_unit(v,v.snap.index[p],o.gate))){continue}
                for p in tail{s.members.remove(p);}
                s.state.assembly.goal=None;self.previous=None;return
            }
        }
    }
    fn reinforce(&mut self,v:&View,i:usize,u:&Object,core:&[&Object],out:&mut Actions){
        if core.is_empty(){return}
        let s=&self.roster.squads[i];let p=u.pointer_self;
        if s.state.task==Assignment::Pressure&&!s.state.pressure.returning{
            let lead=pressure::core(v,core);
            out.insert(p,pressure::move_member(v,u,withdraw::vector(raw(lead)),"T1TANK:pressure join body",0,&self.protection));
            return
        }
        let retreat=s.retreat||s.state.escape;
        let intercepted=retreat&&s.state.battle.as_ref().is_some_and(|e|e.intercepted);
        let mut points=vec![];
        if intercepted{
            self.rendezvous.remove(&p);
            let threats=contact::opponents(v,s.state.battle.as_ref());
            let margin=number_setting(v,"AvoidMargin",3.);
            let mut safe=withdraw::Geometry::new(v,u,&threats);safe.specialize(v,&threats);
            for &o in core{
                if let Some(g)=self.fallback.goals.get(&o.pointer_self){
                    if g.0==o.unique_id&&g.1==s.state.exit.reason&&safe.mobile(g.2)&&march::vector_distance(v,u,g.2,2.,f64::INFINITY).is_finite(){points.push(g.2);}
                }
            }
            if points.is_empty(){
                if threats.iter().any(|t|gap(raw(t),raw(u))<=contact::reach(v,t,u,false)+margin){
                    self.fallback.single(v,&[u],&threats,"T1TANK:recruit under interception",false,out);
                }else{withdraw::stop(s,u,"T1TANK:wait for safe rendezvous",out);}
                return
            }
        }else if retreat{points.extend(core.iter().filter_map(|o|self.fallback.goals.get(&o.pointer_self).map(|g|g.2)));}
        if points.is_empty(){points.extend(core.iter().map(|o|withdraw::vector(raw(o))));}
        let anchor=withdraw::mean(&points);
        let prior=self.rendezvous.get(&p).filter(|&&(uid,id,back,g)|uid==u.unique_id&&id==s.id&&back==retreat&&d(g,raw(u))>3.&&withdraw::length(anchor,g)<=8.);
        let goal=prior.map(|&(_,_,_,g)|g).or_else(||{
            points.sort_by_key(|&p|withdraw::length(anchor,p).to_bits());
            points.into_iter().find(|&p|intercepted||march::vector_distance(v,u,p,2.,f64::INFINITY).is_finite())
        });
        if let Some(g)=goal{
            self.rendezvous.insert(p,(u.unique_id,s.id,retreat,g));
            let q=withdraw::coordinates(g);
            let (leg,stop)=if retreat{withdraw::defense_goal(v,u,q,2.)}else{(q,2.)};
            let mut cmd=Action::new(s,Purpose::Rally,Step::toward(u,leg,stop,false,0.));cmd.target=0;
            if q==leg&&g!=withdraw::vector(q){cmd.precise=Some((g,vec![]));}
            cmd.reason="reinforce squad".into();cmd.safety=retreat;out.insert(p,cmd);
        }
    }
    pub(super) fn members<'a>(&mut self,v:&View<'a>,i:usize,busy:&HashSet<Ptr>,out:&mut Actions)->Vec<&'a Object>{
        let s=&mut self.roster.squads[i];
        let members=body(v,s,busy);
        let mut core:Vec<_>=members.iter().copied().filter(|o|!s.rear.contains(&o.pointer_self)).collect();
        if core.is_empty(){return core}
        let from=origin(&core);
        if !s.retreat&&!s.state.escape&&!s.rear.is_empty(){
            let limit=number_setting(v,"AssemblyRadius",5.);
            for &u in &members{
                if s.rear.contains(&u.pointer_self)&&d(from,raw(u))<=limit&&march::vector_distance(v,u,from,0.,limit)<=limit{
                    s.rear.remove(&u.pointer_self);core.push(u);
                }
            }
        }
        if !s.retreat&&!s.state.released{
            for u in members{
                if self.roster.squads[i].rear.contains(&u.pointer_self){self.reinforce(v,i,u,&core,out);}
            }
        }
        core
    }
}

impl Director{
    fn signature(v:&View,tanks:&[&Object],fields:&[(Ptr,Vec<Ptr>)],owners:&[Ptr],squads:&[Squad])->Allocation{
        let band=|u:&Object|u.health/(v.w.types[&u.pointer_technotypeclass].strength/4).max(1);
        let mut keys=owners.to_vec();keys.sort_unstable();
        Allocation{
            ground:v.w.ground.revision,
            roster:tanks.iter().map(|u|(u.pointer_self,u.unique_id,band(u))).collect(),
            fields:fields.iter().map(|(g,m)|(*g,m.iter().map(|&p|(p,band(v.snap.index[&p]))).collect())).collect(),
            sites:v.enemy.iter().filter(|u|u.object_type==6).map(|u|(u.pointer_self,raw(u))).collect(),
            owners:keys,
            locked:squads.iter().map(|s|(s.id,s.members.clone())).collect(),
            home:v.snap.s.objects.iter().filter(|u|live(u)&&u.object_type==6).map(|u|{
                let size=v.w.size(u.pointer_technotypeclass);
                (u.pointer_self,raw(u),size.w,if owners.contains(&u.pointer_house){size.h}else{-size.h})
            }).collect(),
        }
    }
    #[cfg(test)]
    pub(super) fn assign(&mut self,v:&View,tanks:&[&Object],all:&Members,owners:&[Ptr],blocked:&HashSet<Ptr>,
                           fields:&[(Ptr,Vec<Ptr>)],out:&mut Actions)->bool{
        let pool:Vec<_>=tanks.iter().map(|u|u.pointer_self).filter(|p|!blocked.contains(p)&&!out.contains_key(p)&&
            !self.roster.squads.iter().any(|s|s.members.contains(p))).collect();
        if pool.is_empty(){return false}
        let key=Self::signature(v,tanks,fields,owners,&self.roster.squads);
        if self.previous.as_ref()==Some(&key)&&v.f.saturating_sub(self.attempt)<90{return false}
        self.attempt=v.f;self.previous=Some(key);
        self.distribute(v,all,blocked,pool,out);
        true
    }
    fn distribute(&mut self,v:&View,all:&Members,blocked:&HashSet<Ptr>,pool:Vec<Ptr>,out:&mut Actions)->Vec<Ptr>{
        self.distribute_checked(v,all,blocked,pool,out,|_,_,_|true)
    }
    fn distribute_checked(&mut self,v:&View,all:&Members,blocked:&HashSet<Ptr>,mut pool:Vec<Ptr>,out:&mut Actions,
            mut check:impl FnMut(&contact::Awareness,&Objective,&[Ptr])->bool)->Vec<Ptr>{
        let ctx=Batch{frame:v.f,assembly:number_setting(v,"AssemblyRadius",5.),encounter:number_setting(v,"EncounterRadius",12.),
                   wait:number_setting(v,"FormationWaitFrames",90.),detour:!self.closed.is_empty(),members:all,options:&self.options};
        let first=self.roster.squads.len();
        let incoming=pool.clone();
        pool=self.roster.allocate(&ctx,pool,|p,to|{
            let q=match to{To::Gate(g)=>g,To::Peer(u)=>point(v.snap.index[&u])};
            self.env.reach.from_unit(v,v.snap.index[&p],q)
        },|o,team|check(&self.awareness,o,team));
        for s in &mut self.roster.squads[first..]{
            let Some(o)=self.options.iter().find(|o|o.gate==s.gate)else{continue};
            if let Some(f)=self.env.land.fronts.iter().chain(self.env.hover.iter().flat_map(|a|&a.fronts)).chain(self.flank.added.iter()).find(|f|f.gate==s.gate){commit(v,s,o,f,"assign");}
        }
        for p in incoming{
            if pool.contains(&p){continue}
            if let Some(i)=self.roster.squads[..first].iter().position(|s|s.rear.contains(&p)){
                let s=&self.roster.squads[i];
                let core=body(v,s,blocked).into_iter().filter(|u|!s.rear.contains(&u.pointer_self)).collect::<Vec<_>>();
                self.reinforce(v,i,v.snap.index[&p],&core,out);
            }
        }
        pool
    }
    pub(super) fn launch<'a>(&mut self,v:&View<'a>,i:usize,all:&Members,units:Vec<&'a Object>,out:&mut Actions,
                             field:impl FnMut(&[Ptr])->bool)->Vec<&'a Object>{
        if self.roster.squads[i].launched||units.is_empty(){return units}
        let s=&mut self.roster.squads[i];
        let g=s.state.assembly.gather(v,self.env.revision,&units,all,field);
        for (id,step,budget)in g.steps{
            let mut action=if matches!(step,Step::Guard){
                self.watch.guard(v,&self.awareness,v.snap.index[&id],"T1TANK:await reachable assembly",false,false)
            }else{Action::new(s,Purpose::Assemble,step)};
            action.budget=budget;out.insert(id,action);
        }
        if g.launched.is_empty(){return vec![]}
        s.launched=true;s.rear.extend(g.reinforcements.iter().copied());
        let team:Vec<_>=g.launched.iter().map(|p|v.snap.index[p]).collect();
        for p in g.reinforcements{self.reinforce(v,i,v.snap.index[&p],&team,out);}
        team
    }
    fn route(&mut self,v:&View,index:usize,units:&[&Object],radio:&[(Vector,f64)])->bool{
        let s=&mut self.roster.squads[index];
        let Some(front)=&s.state.front else{return false};
        s.state.avoid.retain(|&(p,id,old,_,end)|end>v.f&&enemy(v,p).is_some_and(|o|o.unique_id==id&&gap(raw(o),old)<5.));
        let danger:Vec<_>=s.state.avoid.iter().map(|&(_,_,p,r,_)|(p,r)).collect();
        s.state.route.find(v,&self.env,&self.options,units,s.gate,front.arrival,&danger,radio,s.state.radiation)
    }
    pub(super) fn advance<'a>(&mut self,v:&View<'a>,i:usize,units:&[&'a Object],out:&mut Actions)->Result<Advance>{
        let s=&self.roster.squads[i];
        if !active(s)||units.is_empty(){return Ok(Advance::None)}
        let radio=zones(v,units);
        if !radio.is_empty()&&self.closed.contains(&s.gate){return Ok(Advance::Stage)}
        if self.options.is_empty()||enemy(v,s.target).is_none(){return Ok(Advance::None)}
        let target=s.target;
        if tower::blocked(v,&mut self.roster.squads[i],target,units)&&!self.turn(v,i,units,"tower",&[],false)?{return Ok(Advance::None)}
        let first=self.roster.squads[i].gate;
        if !self.route(v,i,units,&radio){
            let a=origin(units);
            let affected=radio.iter().any(|&(p,r)|crate::brain::fire::nearest(a,withdraw::vector(mid(first)),p)<=r+3.);
            if !self.turn(v,i,units,if affected{"blocked DESO"}else{"route blocked"},&[],false)?||!self.route(v,i,units,&radio){
                return Ok(if affected||self.roster.squads[i].state.radiation{Advance::Stage}else{Advance::Withdraw})
            }
        }
        let s=&mut self.roster.squads[i];
        let Some(target)=enemy(v,s.target)else{return Ok(Advance::None)};
        let stalled=breakout::follow(v,s,units,target,&self.awareness.owners,out);
        if stalled{
            let f=*s.state.route.stalled.get_or_insert(v.f);
            if v.f.saturating_sub(f)>=45{self.turn(v,i,units,"no progress",&[],false)?;}
        }else{s.state.route.stalled=None}
        Ok(Advance::Handled)
    }
}
#[derive(Debug,PartialEq)]
pub(super) enum Advance{None,Handled,Stage,Withdraw}

#[cfg(test)]
#[path="campaign_tests.rs"]
mod regression;

#[derive(Default)]
pub(in crate::brain) struct Commands{
    pub early:Vec<Actions>,pub orders:Actions,pub owned:HashSet<Ptr>,
}
#[derive(Copy,Clone,PartialEq,Eq)]
enum Phase{Preview,Escape,Focus,Intercept,AirDefense,DesoAvoid,Flight,Defend,Deploy,Finished}
struct Turn{
    provisional:bool,coverage:std::cell::OnceCell<rotor::Coverage>,
    jets:Vec<Ptr>,wings:Vec<Squad>,
    phase:Phase,out:Actions,priority:Actions,focus:Actions,
    exits:crate::brain::clearance::Exits,legs:Vec<crate::brain::clearance::Leg>,
}
impl Director{
    fn exits(&self,v:&View,exits:&crate::brain::clearance::Exits,legs:&[crate::brain::clearance::Leg],out:&mut Actions){
        out.retain(|p,_|v.snap.index.get(p).is_some_and(|u|!exits.claimed(u)));
        for infantry in [true,false]{
            for leg in legs{
                let p=leg.order.actor;let Some(&u)=v.snap.index.get(&p)else{continue};
                if infantry!=(u.object_type==15)||self.awareness.excluded.contains(&p){continue}
                let mut points=leg.probes.iter().filter_map(|p|p.goal.map(|q|(q.x,q.y)));
                let Some(goal)=points.next()else{continue};
                let corner=leg.corner_exit;
                let facility=if corner{"foundation"}else if infantry{"barracks"}else{"warfactory"};
                let reason=format!("{}:clear {facility}",self.escorts.task(v,u));
                let step=Step::Move{goal,exact:corner,stop:0.,max:if corner{3.}else{24.},alternatives:points.collect()};
                let mut a=Action::direct(Purpose::Advance,step,0,&reason);a.limits.egress=true;a.limits.pressure=infantry;
                if !infantry{a.limits.factory_source=exits.stalled_product(u,v.f);}
                out.insert(p,a);
            }
        }
    }
    #[cfg(test)]
    pub(in crate::brain) fn plan<'a>(&mut self,v:&View<'a>,owners:&[Ptr],excluded:&HashSet<Ptr>,goals:&HashMap<(Ptr,String),i32>,
        exits:&crate::brain::clearance::Exits,legs:&[crate::brain::clearance::Leg])->Result<Commands>{
        let mut cmd=self.start(v,owners,excluded,goals,exits,legs)?;
        let mut early=Vec::new();
        while self.waiting(){
            early.push(cmd.orders);
            cmd=self.resume(v)?;
        }
        cmd.early=early;Ok(cmd)
    }
    pub(in crate::brain) fn waiting(&self)->bool{self.current.is_some()}
    pub(in crate::brain) fn start<'a>(&mut self,v:&View<'a>,owners:&[Ptr],excluded:&HashSet<Ptr>,goals:&HashMap<(Ptr,String),i32>,
        exits:&crate::brain::clearance::Exits,legs:&[crate::brain::clearance::Leg])->Result<Commands>{
        let mut available=interrupt::available(v,owners,excluded);
        let mut tanks:Vec<_>=available.iter().copied().filter(|u|matches!(role(v,u),"T1TANK"|"YURITANK")).collect();
        self.current=None;self.begin(v,&tanks);self.capture_contacts(v,owners);self.paths.bind(v.snap);
        self.awareness.owners=owners.to_vec();self.awareness.priority.clear();self.awareness.commitments.clear();
        self.awareness.excluded=excluded.clone();
        // Early contacts precede infantry cleanup. Carry the previous return
        // orders only while the original units still occupy these slots.
        self.infantry.forecast_returns(v,&mut self.awareness.returning);
        self.escorts.refresh_identities(v,owners,excluded,&mut self.followers);
        self.escorts.assign(v,&available,goals);
        v.paths.replace(std::mem::take(&mut self.paths));
        // Keep a temporarily immobilized escort, but never carry a release
        // order across removal from the controlled roster.
        self.air.escorted.retain(|&(p,n,_)|!excluded.contains(&p)&&v.snap.index.get(&p).is_some_and(|u|
            u.unique_id==n&&live(u)&&u.object_type!=6&&owners.contains(&u.pointer_house)));
        let mut jets=vec![];
        available.retain(|&u|if role(v,u)=="FTRMOV"{jets.push(u);false}else{true});
        if jets.is_empty(){self.flags.reset(v,owners,&available);}
        else{
            let mut by_role=available.clone();by_role.extend_from_slice(&jets);
            self.flags.reset(v,owners,&by_role);
        }
        self.paths=v.paths.take();
        if self.flags.stale{
            return Ok(Commands{owned:available.iter().map(|u|u.pointer_self).collect(),..Default::default()})
        }
        self.awareness.excluded.extend(self.flags.selected.keys().copied());
        available.retain(|u|!self.flags.selected.contains_key(&u.pointer_self));
        let jets=jets.iter().filter(|u|!self.flags.selected.contains_key(&u.pointer_self)).map(|u|u.pointer_self).collect();
        tanks.retain(|u|!self.flags.selected.contains_key(&u.pointer_self));
        self.watch.field_units(v,&tanks,&self.roster.squads);
        if maneuver_enabled(v,"ReinforceField"){
            self.watch.foot_support(self.infantry.column(v,&self.awareness.excluded));
        }
        let preview=!self.flags.rows.is_empty()&&self.flags.rows!=self.flags.acknowledged;
        if !preview{self.flags.acknowledged.clone_from(&self.flags.rows);}
        let turn=Turn{provisional:false,coverage:Default::default(),jets,wings:vec![],phase:if preview{Phase::Preview}else{Phase::Escape},out:Actions::new(),priority:Actions::new(),focus:Actions::new(),exits:exits.clone(),legs:legs.to_vec()};
        self.advance_turn(v,owners,&available,&tanks,turn)
    }
    pub(in crate::brain) fn resume(&mut self,v:&View)->Result<Commands>{
        let turn=self.current.take().expect("no suspended tactical turn");
        anyhow::ensure!(self.frame==v.f&&self.session==Some((v.snap.s.economy_session_id,v.h.self_)),"stale tactical continuation");
        if self.flags.serving{
            self.flags.acknowledged.clone_from(&self.flags.rows);
            self.flags.serving=false;
        }
        self.share_contacts(v);
        let owners=self.awareness.owners.clone();
        let mut available=interrupt::available(v,&owners,&self.awareness.excluded);
        available.retain(|u|role(v,u)!="FTRMOV");
        let tanks:Vec<_>=available.iter().copied().filter(|u|matches!(role(v,u),"T1TANK"|"YURITANK")).collect();
        self.advance_turn(v,&owners,&available,&tanks,*turn)
    }
    fn advance_turn<'a>(&mut self,v:&View<'a>,owners:&[Ptr],available:&[&'a Object],tanks:&[&'a Object],mut turn:Turn)->Result<Commands>{
        v.paths.replace(std::mem::take(&mut self.paths));
        let result=self.actions(v,owners,available,tanks,&mut turn);
        self.paths=v.paths.take();
        if result.is_ok()&&turn.phase!=Phase::Finished{self.current=Some(Box::new(turn));}
        else{self.awareness.observe(v);self.paths.retain();}
        result
    }
    fn actions<'a>(&mut self,v:&View<'a>,owners:&[Ptr],available:&[&'a Object],tanks:&[&'a Object],turn:&mut Turn)->Result<Commands>{
        let mut delivery=Commands::default();
        turn.provisional=false;
        let exits=&turn.exits;let legs=&turn.legs;
        if turn.phase==Phase::Preview{
            turn.phase=Phase::Escape;
            self.flags.serving=true;
            let members=self.flags.orders(v,&mut delivery.orders,&mut self.air);
            self.avoid(v,&members,&mut delivery.orders);
            let saved=self.awareness.excluded.clone();
            self.awareness.excluded=available.iter().map(|u|u.pointer_self).collect();
            let guards=self.protection.clone();
            let mut docks=self.docks.clone();
            docks.clear(v,&self.awareness,&members,&mut delivery.orders);
            self.exits(v,exits,legs,&mut delivery.orders);
            delivery.orders.retain(|p,_|self.flags.selected.contains_key(p));
            let outcome=self.protect_orders(v,&members,false,&mut delivery.orders);
            self.protection=guards;
            self.awareness.excluded=saved;
            outcome?;
            spider::protect(v,&mut delivery.orders);
            if members.iter().any(|o|role(v,o)=="WUZHI"){
                let mut peers=rotor::pilots(v,available);
                peers.extend(rotor::pilots(v,&members));
                self.finish_flight(v,&peers,turn,&mut delivery.orders);
            }
            return Ok(delivery)
        }
        if turn.phase==Phase::Escape{
            self.refresh(&turn.out);self.first_escape(v,available,&mut turn.out)?;
            self.exits(v,exits,legs,&mut turn.out);
            // An exit leg can replace escape under the same actor key.
            self.protection.urgent.retain(|p,_|turn.out.get(p).is_some_and(|a|a.limits.escape));
            turn.phase=Phase::Focus;
            if !self.protection.urgent.is_empty(){
                delivery.orders=self.protection.urgent.clone();return Ok(delivery)
            }
        }
        if turn.phase==Phase::Focus{
            self.focus_early(v,turn)?;
            turn.phase=Phase::Intercept;
            if !turn.focus.is_empty(){delivery.orders=turn.focus.clone();return Ok(delivery)}
        }
        let exits=&turn.exits;let legs=&turn.legs;
        if turn.phase==Phase::Intercept{
            let busy=turn.out.keys().copied().collect();
            self.interrupt(v,available,&busy,&mut turn.out);
            turn.priority=turn.out.iter().filter(|(p,_)|self.awareness.priority.contains(p)&&!turn.focus.contains_key(*p)).map(|(&p,a)|(p,a.clone())).collect();
            turn.phase=Phase::AirDefense;
            if !turn.priority.is_empty(){delivery.orders=turn.priority.clone();return Ok(delivery)}
        }
        if turn.phase==Phase::AirDefense{
            turn.phase=Phase::DesoAvoid;
            let gunners=available.iter().copied().filter(|u|self.escorts.task(v,u)=="MEIQIU1"&&!turn.out.contains_key(&u.pointer_self)).collect::<Vec<_>>();
            if !gunners.is_empty(){
                for &u in &gunners{self.anti_air(v,u,&mut delivery.orders);}
                self.protect_orders(v,&gunners,false,&mut delivery.orders)?;
                self.avoid(v,&gunners,&mut delivery.orders);
                turn.out.extend(delivery.orders.clone());
                if !delivery.orders.is_empty(){return Ok(delivery)}
            }
        }
        if turn.phase==Phase::DesoAvoid{
            turn.phase=Phase::Flight;
            delivery.orders=self.deso_escape(v,available,turn);
            if !delivery.orders.is_empty(){turn.provisional=true;return Ok(delivery)}
        }
        if turn.phase==Phase::Flight{
            turn.phase=Phase::Defend;
            delivery.orders=self.first_flight(v,available,turn);
            if !delivery.orders.is_empty(){turn.provisional=true;return Ok(delivery)}
        }
        let (wing,ordinary):(Vec<_>,Vec<_>)=tanks.iter().copied().partition(|o|allied::french(v,o));
        let combined_tanks=tanks;
        let tanks=&ordinary[..];
        let mut all:Members=tanks.iter().map(|&o|(o.pointer_self,member(v,o,&self.env.reach))).collect();
        if turn.phase==Phase::Defend{
            // The marker preview can be cancelled. Only a resumed turn hands
            // the selected tanks over, before the old squad can order a retreat.
            if !self.flags.selected.is_empty(){
                let mut now=std::mem::take(&mut self.identities);
                now.retain(|p,_|!self.flags.selected.contains_key(p));
                self.retain_tank_roster(now);
            }
            let (old,regular)=self.roster.squads.drain(..).partition(|s|s.state.french);
            turn.wings=old;self.roster.squads=regular;
            self.defend(v,tanks,&mut turn.out)?;
            self.prune_recruits(true);
            self.contacts(v,&all,&mut turn.out)?;
            if !self.watch.defenders.is_empty(){
                let home=tanks.iter().copied().filter(|o|self.watch.defenders.contains(&o.pointer_self)).collect::<Vec<_>>();
                yuri::magnetrons(v,&home,&mut turn.out);
                yuri::contacts(v,&home,&self.awareness.priority,&mut turn.out);
                self.allied_contact(v,&home,&mut turn.out);
            }
            self.docks.clear_deferred(v,&self.awareness,combined_tanks,&mut turn.out,&self.flags.selected);
            self.protect_orders(v,available,self.watch.defenders.is_empty(),&mut turn.out)?;
            self.exits(v,exits,legs,&mut turn.out);
            turn.phase=Phase::Deploy;
            delivery.orders=turn.out.iter().filter(|(p,a)|!self.protection.urgent.contains_key(*p)&&(a.safety||self.watch.defenders.contains(p)))
                .map(|(&p,a)|(p,a.clone())).collect();
            if !delivery.orders.is_empty(){return Ok(delivery)}
        }
        let mut out=std::mem::take(&mut turn.out);let priority=std::mem::take(&mut turn.priority);
        turn.phase=Phase::Finished;
        out.retain(|_,a|!a.limits.egress);
        let infantry=available.iter().copied().filter(|o|role(v,o)=="JJ").collect::<Vec<_>>();
        self.infantry_schedule(v,&infantry)?;
        self.infantry.near_bases(v,&infantry);
        self.publish_infantry(v,&infantry,&out,true);
        let locked=self.awareness.priority.clone();
        let old=self.env.revision;
        // For the hive, a reachable nearby yard takes precedence even
        // when multiple direction gates are open. Keep the usual strength,
        // minimum-size and physical-return checks in pressure().
        let near=tanks.iter().any(|u|active_role(v,u)=="NESTMOV") && self.push.target(v,owners).is_some();
        let fronts=if near {self.options.clear();self.closed.clear();false} else {self.prepare(v,tanks,owners,&locked)};
        if self.env.revision!=old{
            for u in tanks{all.insert(u.pointer_self,member(v,u,&self.env.reach));}
        }
        if fronts||!self.pressure(v,tanks,&all,&mut out)?{
            self.allocate(v,tanks,&all,fronts,&mut out)?;
            for i in 0..self.roster.squads.len(){self.command(v,i,&all,&mut out)?;}
        }
        if !wing.is_empty(){self.french_plan(v,&wing,std::mem::take(&mut turn.wings),&mut out)?;}
        let tanks=combined_tanks;
        yuri::magnetrons(v,tanks,&mut out);
        self.deso_combat(v,available,&mut out);
        let flight=rotor::pilots(v,available);
        self.helicopters(v,&flight,turn,&mut out);
        self.plan_infantry(v,&infantry,&mut out)?;
        self.refresh_guards(v,&mut out);
        self.fleet_orders(v,available,&mut out)?;
        self.escorts(v,available,&mut out);
        self.allied_orders(v,available,&mut out);
        self.hunt(v,available,&mut out);
        self.special_weapons(v,available,&mut out);
        self.compact(v,&mut out)?;
        self.runs.apply(v,&self.awareness,&mut out);
        yuri::contacts(v,tanks,&self.awareness.priority,&mut out);
        self.allied_contact(v,available,&mut out);
        self.rejoin_stalled(v,tanks,&mut out);
        infantry::separate(v,&infantry,&mut out);
        self.deso_follow(v,available,&mut out);
        let mut extra=vec![];
        let mut combined=vec![];
        let mut service=vec![];
        if !self.flags.selected.is_empty(){
            for p in self.flags.selected.keys(){self.awareness.excluded.remove(p);out.shift_remove(p);}
            extra=self.flags.orders(v,&mut out,&mut self.air);
            self.avoid(v,&extra,&mut out);
            combined.extend_from_slice(available);combined.extend_from_slice(&extra);
            service.extend_from_slice(tanks);service.extend_from_slice(&extra);
        }
        self.docks.clear(v,&self.awareness,if extra.is_empty(){tanks}else{&service},&mut out);
        self.exits(v,exits,legs,&mut out);
        self.focus_desolators(v,&mut out);
        out.extend(std::mem::take(&mut turn.focus));
        out.extend(priority);
        self.protect_orders(v,if extra.is_empty(){available}else{&combined},false,&mut out)?;
        out.extend(self.protection.urgent.clone());
        spider::protect(v,&mut out);
        for &u in if extra.is_empty(){available}else{&combined}{
            let role=self.escorts.task(v,u);
            if matches!(role,"T1NAVI"|"WUWEI"|"LEIMING"){self.mobile.protect(v,u,role,&mut out);}
        }
        if extra.is_empty(){self.finish_flight(v,&flight,turn,&mut out);}
        else{self.finish_flight(v,&rotor::pilots(v,&combined),turn,&mut out);}
        delivery.owned=available.iter().filter(|u|self.escorts.task(v,u)!="NONE").map(|u|u.pointer_self).collect();
        if !turn.jets.is_empty(){
            let jets=turn.jets.iter().filter_map(|p|v.snap.index.get(p).copied()).collect::<Vec<_>>();
            self.air.plan(v,&jets,&mut out);
            delivery.owned.extend(turn.jets.iter().copied());
        }
        delivery.owned.extend(self.flags.selected.keys().copied());
        delivery.owned.extend(out.keys().copied());
        self.report_turn(v,available,&out);
        delivery.orders=out;
        Ok(delivery)
    }
}

// Only the completed pass owns the maneuver report. Never rescore a
// battle, issue a query or change the scheduling of a turn for logging.
impl Director{
    fn report_turn(&mut self,v:&View,available:&[&Object],orders:&Actions){
        let interval=number_setting(v,"LogIntervalFrames",300.);
        if self.last_report.is_some_and(|at|v.f>=at&&f64::from(v.f-at)<interval){return}
        let mut roles=BTreeMap::new();
        for &u in available{
            let r=match active_role(v,u){
                r @ ("NESTMOV"|"NESTDOGMOV"|"YAOKONG")=>r,
                _=>self.escorts.task(v,u)
            };
            *roles.entry(r).or_insert(0usize)+=1;
        }
        let mut actions=BTreeMap::new();
        for a in orders.values(){*actions.entry(a.reason.as_str()).or_insert(0usize)+=1;}
        let squads=self.roster.squads.iter().map(|s|{
            let e=s.state.battle.as_ref();
            (s.id,s.members.len(),s.target,e.and_then(|q|q.grade))
        }).collect::<Vec<_>>();
        let contacts=self.roster.squads.iter().filter_map(|s|{
            let e=s.state.battle.as_ref()?;
            let [lo,hi]=e.score?;
            Some(serde_json::json!({"squad":s.id,"grade":e.grade,"lo":lo,"hi":hi,
                "ours":e.ours,"theirs":e.theirs,"checked":e.checked,"fight":e.fight}))
        }).collect::<Vec<_>>();
        self.report=Some(serde_json::json!({"roles":roles,"squads":squads,"actions":actions,"contacts":contacts}));
        self.last_report=Some(v.f);
    }
}
impl Brain{
    pub(crate) fn take_maneuver_report(&mut self)->Option<serde_json::Value>{self.director.report.take()}
}

#[path="refinery.rs"] mod refinery;
#[cfg(test)] #[path="role_tests.rs"] mod role_tests;
pub(in crate::brain) fn defense_forecast<'a>(v:&View<'a>,ours:Vec<&'a Object>,foes:Vec<&'a Object>)->Result<Option<i32>>{
    let verdict=contact::predict(v,&contact::Awareness::default(),&[ours,foes],false,None,&contact::Plan::default())?;
    Ok(verdict.and_then(|p|p.grade))
}

pub(in crate::brain) fn fighter_routes(v:&View,from:&[&Object],to:&[&Object])->indexmap::IndexMap<u32,f64>{
    pressure::distances(v,from,to,f64::INFINITY)
}
pub(in crate::brain) fn same_neighborhood(v:&View,owner:u32,other:u32)->bool{
    contact::shared(v,owner,other)
}
pub(in crate::brain) fn tower_distance(v:&View,limit:f64)->bool{
    let mut own=vec![];
    let mut enemy=vec![];
    let hostile=v.snap.s.houses.iter().filter(|h|!matches!(h.name.as_str(),"Neutral"|"Special")
        &&!matches!(h.faction.as_str(),"Neutral"|"Special")&&contact::hostile(v.h,h)).map(|h|h.self_).collect::<HashSet<_>>();
    for b in v.snap.s.objects.iter().filter(|o|live(o)&&o.object_type==6){
        if b.pointer_house==v.h.self_{own.push(b)}
        else if hostile.contains(&b.pointer_house){enemy.push(b)}
    }
    !pressure::routes(v,&own,&enemy,limit,true).is_empty()
}

#[cfg(test)]
impl Director{
    pub(in crate::brain) fn map24_probe(&mut self,v:&View,rev:u64,changed:bool){
        let owners=[v.h.self_];
        let _=self.env.prepare(v,&owners);
        assert_eq!(self.env.revision,rev);
        assert_eq!(self.env.previous.as_ref().unwrap().ground,v.w.ground.revision);
        assert_eq!(self.env.hover.is_none(),changed);
        let _=self.env.water(v,&owners);
        self.watch.update(v,&self.awareness);
        assert_eq!(self.watch.positions(v,1).0,rev);
        self.paths.map24_probe(v.snap,changed);
    }
}

#[cfg(test)]
#[test]
fn gate26_radius(){
 use std::{fs,path::PathBuf};
 use crate::brain::{reload,directions::{fixtures::{state,map},tests::replay_setup}};
 use serde_json::{Value,json};
 let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
 let dir=PathBuf::from(root).join("双对话续工_20261227/A/direct/reload");

 let cases:Vec<Value>=serde_json::from_slice(&fs::read(dir.join("cases.json")).unwrap()).unwrap();
 let (mut w,_)=replay_setup().unwrap();map(&mut w,false);
 let mut listener=reload::Listener::default();
 listener.test_apply_policy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&mut w.cfg);
 assert_eq!(listener.policy_rev,1);let mut result=vec![];
 for z in cases{
  let folder=dir.join("cfg").join(z["name"].as_str().unwrap());
  let prev=listener.policy_rev;
  listener.test_apply_policy(&folder,&mut w.cfg);
  let rev=listener.policy_rev;
  listener.test_apply_policy(&folder,&mut w.cfg);assert_eq!(listener.policy_rev,rev);
  let mut units=vec![];let mut settings=std::collections::BTreeSet::new();
  for x in z["units"].as_array().unwrap(){
   let s=state(&mut w,x);let intel=crate::special::Intel{frame:s.current_frame,..Default::default()};
   let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);let v=View::build(&snap,&s.houses[0]);
   settings.insert(number_setting(&v,"AssemblyRadius",5.).to_bits());
   let mut planner=Director::default();let mut out=Actions::new();
   let mut squad=Squad{id:1,launched:true,members:s.objects.iter().map(|u|u.pointer_self).collect(),..Default::default()};
   squad.rear.insert(102);squad.state.task=Assignment::Direction;planner.roster.squads.push(squad);
   let members=planner.members(&v,0,&HashSet::new(),&mut out).into_iter().map(|u|u.pointer_self).collect::<Vec<_>>();
   let intent=out.get(&102).map(|a|match &a.step{
    Step::Move{goal,stop,..}=>json!([a.reason,goal,stop,a.safety,"move"]),Step::Hold=>json!([a.reason,null,0,a.safety,"hold"]),_=>panic!("unexpected action")
   });
   units.push(json!({"members":members,"rear":planner.roster.squads[0].rear,"intent":intent}));
  }
  assert_eq!(settings.len(),1);
  result.push(json!({"name":z["name"],"setting":settings.first().unwrap(),"revision":rev-1,"changed":rev!=prev,"units":units}));
 }
 if let Some(path)=std::env::var_os("NX_RADIUS26_RESULTS"){
  fs::write(path,serde_json::to_vec(&result).unwrap()).unwrap();
 }
 let prior:Vec<Value>=serde_json::from_slice(&fs::read(dir.join("full-out.json")).unwrap()).unwrap();
 assert_eq!((result.len(),prior.len()),(27,27));
 for (ours,expected) in result.iter().zip(prior){assert_eq!(ours,&expected);}
}

#[cfg(test)]
#[test]
fn gate26_members(){
    use crate::brain::directions::{fixtures::{state,map},tests::replay_setup};
    use std::{fs,path::PathBuf};
    use serde_json::{Value,json};
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let dir=PathBuf::from(root).join("双对话续工_20261227/A/direct");
    let data:Value=serde_json::from_slice(&fs::read(dir.join("controls.json")).unwrap()).unwrap();
    let template:Vec<Value>=serde_json::from_slice(&fs::read(dir.join("rear-inputs.json")).unwrap()).unwrap();
    let (mut w,_)=replay_setup().unwrap();map(&mut w,false);
    let mut diff=vec![];let mut results=vec![];
    for (idx,c) in data["cases"].as_array().unwrap().iter().enumerate(){
        let sample=&template[c[0].as_u64().unwrap()as usize];
        let s=state(&mut w,sample);
        w.cfg.tactical.get_mut("Maneuver").unwrap().insert("AssemblyRadius".into(),c[1].as_str().unwrap().into());
        let intel=crate::special::Intel{frame:s.current_frame,..Default::default()};
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut team=Squad{id:1,launched:true,members:s.objects.iter().map(|o|o.pointer_self).collect(),..Default::default()};
        if c[4]==true{team.rear.extend(team.members.iter().copied());}
        else{team.rear.insert(s.objects.last().unwrap().pointer_self);}
        team.state.task=Assignment::Direction;
        team.retreat=c[2]=="retreating";team.state.escape=c[3]==true;team.state.released=c[2]=="released";
        let mut planner=Director::default();planner.roster.squads.push(team);
        let mut out=Actions::new();
        let body=planner.members(&v,0,&HashSet::new(),&mut out).into_iter().map(|o|o.pointer_self).collect::<Vec<_>>();
        let mut orders=vec![];
        for o in &s.objects{
            if let Some(a)=out.get(&o.pointer_self){
                if let Step::Move{goal,stop,..}=a.step{
                    orders.push(json!([o.pointer_self,a.reason,goal,stop,a.safety]));
                }else{panic!("unexpected order");}
            }
        }
        let row=json!([body,planner.roster.squads[0].rear,orders]);
        if row!=json!([c[5],c[6],c[7]]){diff.push(idx);}
        results.push(row);
    }
    if let Some(path)=std::env::var_os("NX_REAR26_CONTROL"){
        fs::write(path,serde_json::to_vec(&json!({"rows":results,"diff":diff})).unwrap()).unwrap();
    }
    assert_eq!(results.len(),240);
    assert!(diff.is_empty(),"{} differences, first {:?}",diff.len(),diff.first());
}

#[cfg(test)]
#[test]
fn direct26_regroup(){
 use std::{fs,path::PathBuf};
 use crate::brain::directions::{fixtures::{state,map},tests::replay_setup};
 use serde_json::{json,Value,from_value};
 let Some(base)=std::env::var_os("NX_EVIDENCE")else{return};
 let dir=PathBuf::from(base).join("双对话续工_20261227/A/direct");
 let mut gaps=vec![];
 let samples:Vec<Value>=serde_json::from_slice(&fs::read(dir.join("rear-inputs.json")).unwrap()).unwrap();
 let (mut w,_)=replay_setup().unwrap();map(&mut w,false);let mut results=vec![];
 for r in samples{
  let mut s=state(&mut w,&r);
  let n=s.objects.len()-1;
  let p=s.objects[n].pointer_self;
  let mut planner=Director::default();
  let mut team=Squad{id:1,launched:true,members:s.objects.iter().map(|o|o.pointer_self).collect(),..Default::default()};
  team.rear.insert(p);team.state.task=Assignment::Direction;
  planner.roster.squads.push(team);
  let mut seq=vec![];
  for (j,input)in r["states"].as_array().unwrap().iter().enumerate(){
   s.objects[n].coordinates=Some(ground::xy(from_value(input["source"].clone()).unwrap()));
   s.current_frame=from_value(input["frame"].clone()).unwrap();
   let intel=crate::special::Intel{frame:s.current_frame,..Default::default()};
   let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);let v=View::build(&snap,&s.houses[0]);
   assert_eq!(number_setting(&v,"AssemblyRadius",5.),5.);
   let pre=planner.roster.squads[0].rear.contains(&p);
   let from=origin(&s.objects[..n].iter().collect::<Vec<_>>());
   assert_eq!(json!([from.0.to_bits(),from.1.to_bits()]),r["origin"]);
   let direct=d(from,raw(&s.objects[n]));
   planner.roster.squads[0].retreat=r["mode"]=="retreat"&&j==0;
   planner.roster.squads[0].state.escape=r["mode"]=="escape"&&j==0;
   let mut out=Actions::new();
   let members=planner.members(&v,0,&HashSet::new(),&mut out).into_iter().map(|o|o.pointer_self).collect::<Vec<_>>();
   let order=out.get(&p).map(|a|match &a.step{
    Step::Move{goal,stop,..}=>json!([a.reason,goal,stop,a.safety]),_=>panic!("unexpected action")
   });
   let cost=march::vector_distance(&v,&s.objects[n],from,0.,5.);
   seq.push(json!({"pre":pre,"distance":direct.to_bits(),"nav":cost.to_bits(),"members":members,"rear":planner.roster.squads[0].rear,"order":order}));
  }
  for (idx,row)in seq.iter().enumerate(){
   let expected=&r["states"][idx];
   for key in ["members","rear","order","distance"]{
    let mut want=expected[key].clone();
    if key=="order"&&want.is_array(){
     // The Python stop value is an integer. Compare its exact float value.
     want[2]=json!(want[2].as_f64().unwrap());
    }
    if row[key]!=want{gaps.push(json!([results.len(),idx,key]));}
   }
  }
  results.push(seq);
 }
 if let Some(path)=std::env::var_os("NX_REAR26_RESULTS"){
  fs::write(path,serde_json::to_vec(&json!({"cases":results,"diff":gaps})).unwrap()).unwrap();
 }
 assert_eq!(results.len(),204);
 assert!(gaps.is_empty(),"{} differences, first {:?}",gaps.len(),gaps.first());
}
#[cfg(test)]
#[test]
fn assigned_recruit_survives_first_sighting_but_never_slot_reuse(){
    use crate::brain::directions::{fixtures::{state,map},tests::replay_setup};
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    let s=state(&mut w,&serde_json::json!({"houses":[[1,1,false,0],[2,2,false,0]],"frame":60,
        "units":[[100,1100,1,"HTNK",1,2688,2688,400,900,5,0,false,false],
                 [101,1101,1,"HTNK",1,3968,2688,400,900,5,0,false,false]]}));
    let intel=crate::special::Intel{frame:s.current_frame,..Default::default()};
    let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    let v=View::build(&snap,&s.houses[0]);
    let tanks=[snap.index[&100],snap.index[&101]];
    for previous in [None,Some(1101),Some(9901)]{
        for present in [false,true]{
            let mut planner=Director::default();
            planner.session=Some((s.economy_session_id,v.h.self_));
            planner.identities.insert(100,1100);
            if let Some(uid)=previous{planner.identities.insert(101,uid);}
            let mut team=Squad{id:1,launched:true,retreat:true,..Default::default()};
            team.members.extend([100,101]);
            team.rear.insert(101);
            planner.roster.squads.push(team);
            for _ in 0..2{
                planner.begin(&v,if present{&tanks}else{&tanks[..1]});
                let retained=present&&previous!=Some(9901);
                let team=&planner.roster.squads[0];
                assert!(team.members.contains(&100));
                assert_eq!(team.members.contains(&101),retained);
                assert_eq!(team.rear.contains(&101),retained);
            }
        }
    }
}
