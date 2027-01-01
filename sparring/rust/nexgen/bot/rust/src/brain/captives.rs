//! Controller ownership is published by the engine. A slot, a change of
//! house or a residual attack destination alone does not establish a job.
use super::*;
use crate::brain::task_book::Book;
use crate::special::Controller;
#[cfg(test)]
mod captive26 {
 use super::*;
 use crate::brain::{directions::{fixtures::{map,state},tests::replay_setup},task_book::example,production,Brain,Plan};
 use crate::special::Intel;
 use serde_json::{Value,json,from_value};
 fn num(x:&Value)->u32{x.as_u64().unwrap()as u32}
 #[test]
 fn captive26_held_and_counted(){
  use std::{fs,path::PathBuf};
  let Some((mut w,_))=replay_setup()else{return};
  let d=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap());
  let cases:Vec<Value>=serde_json::from_slice(&fs::read(d.join("captive26_cases.json")).unwrap()).unwrap();
  map(&mut w,false);
  let mut episodes=vec![];
  let mut diffs=vec![];let mut frames=0;
  for (ix,x)in cases.iter().enumerate(){
   let mut b=Brain::new(1,1);
   let action=if x["action"]=="off"{"Off"}else{"ControlledCaptives"};
   b.tasks.tasks.insert("ControlledCaptives".into(),example(action,"YURI",(0,0),(0,0)));
   let mut results=vec![];
   for z in x["steps"].as_array().unwrap(){
    let mut s=state(&mut w,z);s.houses[0].faction="YuriCountry".into();
    s.economy_session_id=z["session"].as_u64().unwrap();
    s.objects[1].mind_controlled=z["controlled"]==true;
    let mut intel=Intel{frame:s.current_frame,..Default::default()};
    for c in z["controller"].as_array().unwrap(){
     intel.controllers.push(Controller{house:1i32*(num(&c[0])as i32),ptr:num(&c[1]),uid:num(&c[2]),count:1,red:0,owned:from_value(c[5].clone()).unwrap()});
    }
    let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    let v=View::build(&snap,&s.houses[0]);
    let tick=z["tick"]==true;
    b.captive_session(&v);
    b.operations.members.clear();b.reaction.active.clear();
    if !z["member"].is_null(){b.operations.members.insert(from_value(z["member"].clone()).unwrap());}
    if !z["reactive"].is_null(){b.reaction.active.insert(from_value(z["reactive"].clone()).unwrap());}
    b.operations.recycler=from_value(z["recycle"].clone()).unwrap();
    if z["emergency"]==true{b.operations.claim(&s.objects[1],v.f+70);}
    if tick{b.reaction.last=Some(v.f);}
    b.prepare_captives(&v,&mut Plan::default());
    let c=&b.reaction.prisoners;
    let mut jobs=c.jobs.iter().map(|(&u,&(what,key))|{assert_eq!(what,Duty::Follow);(u,"follow YURITANK",key)}).collect::<Vec<_>>();jobs.sort();
    let mut leases=b.operations.captives.iter().map(|(&(p,uid),&until)|(p,uid,until)).collect::<Vec<_>>();leases.sort();
    let mut combat=v.own.iter().filter(|o|b.operations.claimed(o,v.f)||b.reaction.owns(o)).map(|o|o.pointer_self).collect::<Vec<_>>();combat.sort();
    let counts=production::captive26_inventory(&v,&b);
    let mut production=vec![];
    for (i,name)in ["HTNK","LTNK","TELE","YURI"].into_iter().enumerate(){
     let own=v.own.iter().copied().filter(|o|w.name(o)==name).collect::<Vec<_>>();
     assert!(own.len()<=1);
     if !own.is_empty()&&counts[i]==0{production.push(own[0].pointer_self);}
    }
    production.sort();
    let mut moves=vec![];
    if tick{
     for q in &c.requests{
      match q{Action::Travel(key,p,stop,name)=>{assert_eq!(*stop,2.0);moves.push(json!([key.0,p,*stop as i32,name]));},_=>panic!("unexpected type")}
     }
    }
    frames+=1;
    results.push(json!({"frame":v.f,"jobs":jobs,"leases":leases,"combat":combat,"production":production,"counts":counts,"moves":moves}));
    for (name,expected)in z["expected"].as_object().unwrap(){
     if results.last().unwrap()[name]!=*expected{diffs.push((ix,v.f,name.clone()));}
    }
   }
   episodes.push(results);
  }
  if let Some(file)=std::env::var_os("NX_CAPTIVE26_RESULTS"){
   serde_json::to_writer(fs::File::create_new(file).unwrap(),&episodes).unwrap();
  }
  eprintln!("{} episodes {frames} frames {} differences {:?}",episodes.len(),diffs.len(),diffs.iter().take(5).collect::<Vec<_>>());
  assert_eq!((episodes.len(),frames,diffs.len()),(51,1530,0));
 }
}
#[cfg(test)]
mod captive26_full{
 use super::*;
 use crate::brain::{directions::{fixtures::{map,state},tests::replay_setup},production,task_book,Brain,TaskReaders};
 use crate::special::Intel;
 use serde_json::{Value,json,from_value};
 #[test]
 fn captive26_plan(){
  use std::{fs,path::PathBuf};
  let dir=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap());
  let inputs:Vec<Value>=serde_json::from_slice(&fs::read(dir.join("captive26_plan.json")).unwrap()).unwrap();
  let Some((mut w,_))=replay_setup()else{return};
  map(&mut w,false);
  let mut episodes=vec![];
  let (mut ticks,mut due_total,mut frames)=(0,0,0);
  for x in inputs{
   let mut b=Brain::new(1,1);let mut rows=vec![];
   let mut readers=TaskReaders::new(&w,[1].into_iter());
   for z in x["steps"].as_array().unwrap(){
    let mut s=state(&mut w,z);s.houses[0].faction="YuriCountry".into();s.houses[0].type_array_index=9;
    s.objects[1].mind_controlled=z["controlled"]==true;
    for (o,q)in s.objects.iter_mut().zip(z["units"].as_array().unwrap()){
     let reg=q[3].as_str().unwrap();o.pointer_technotypeclass=w.ids[reg];
     assert_eq!(w.name(o),reg);
    }
    let mut intel=Intel{frame:s.current_frame,..Default::default()};
    for c in z["controller"].as_array().unwrap(){
     intel.controllers.push(Controller{house:from_value(c[0].clone()).unwrap(),ptr:from_value(c[1].clone()).unwrap(),uid:from_value(c[2].clone()).unwrap(),count:1,red:0,owned:from_value(c[5].clone()).unwrap()});
    }
    let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    snap.troops=crate::brain::units::Groups::upper_bound(&s);
    readers.publish(&mut snap,[&b]);
    let v=View::build(&snap,&s.houses[0]);
    assert_eq!(task_book::enabled_setting(&v),Some(true));
    let before=production::captive26_inventory(&v,&b);
    let due=[b.due(12,0,v.f),b.due(15,0,v.f)];
    let p=b.plan(&snap,&snap,&[1]);
    let counts=production::captive26_inventory(&v,&b);
    let jobs=b.reaction.prisoners.jobs.get(&(101,1101)).map(|q|q.1);
    let mut combat=v.own.iter().filter(|o|b.operations.claimed(o,v.f)||b.reaction.owns(o)).map(|o|o.pointer_self).collect::<Vec<_>>();combat.sort();
    let orders=p.orders.iter().filter(|q|q.op==7&&q.actor==101).map(|q|json!([q.actor,q.heap,q.kind,q.target])).collect::<Vec<_>>();
    frames+=1;
    let expected=&z["expected"];
    let target=expected["jobs"].as_array().unwrap().iter().find(|row|row[0]==json!([101,1101])).map(|row|row[2].clone());
    assert_eq!(json!(jobs),json!(target));
    assert_eq!(json!(counts),expected["counts"],"post-plan {} {}",x["source"],v.f);
    assert_eq!(json!(combat),expected["combat"]);
    assert_eq!(b.reaction.last==Some(v.f),z["tick"]==true);
    assert!(orders.is_empty()&&p.schedule_error.is_none()&&p.maneuver_error.is_none());
    if x["source"]==7 && matches!(v.f,209|210|214){
     assert_eq!(before[0],0);assert_eq!(counts[0],0);
     assert!(!b.operations.captives.contains_key(&(101,1101)));
    }
    ticks+=usize::from(z["tick"]==true);due_total+=usize::from(due[0]);
    rows.push(json!({"f":v.f,"due":due,"last":b.reaction.last,"jobs":jobs,"reserve":b.operations.captives.get(&(101,1101)),"before":before,"counts":counts,"combat":combat,"orders":orders,"error":[p.maneuver_error,p.schedule_error]}));
   }
   episodes.push(rows);
  }
  assert_eq!((episodes.len(),frames,ticks,due_total),(10,300,70,190));
  if let Some(file)=std::env::var_os("NX_CAPPLAN26_RESULTS"){
   serde_json::to_writer(fs::File::create_new(file).unwrap(),&episodes).unwrap();
  }
 }
}
#[path="mutants.rs"]
pub(super) mod mutants;
type Pair = (Key, Key);
#[derive(Clone, Copy, PartialEq, Debug)]
enum Duty {
    Scrap,
    Follow,
    Victim,
    Cover,
}
pub(super) enum Action {
    Direct(Key, i32, Key, &'static str),
    Hold(Key),
    Approach(Key, Key, Option<Pos>),
    Travel(Key, Pos, f64, &'static str),
}
#[derive(Default)]
struct Approach {
    last: u32,
    distance: f64,
    goal: Option<Pos>,
    tried: HashSet<Pos>,
    retry: Option<(u32, HashSet<Pos>)>,
}
#[derive(Default)]
pub(super) struct Control {
    session:Option<(u64,u32)>,
    pairs: HashMap<Pair, Approach>,
    jobs: HashMap<Key, (Duty, Key)>,
    requests: Vec<Action>,
    pub(super) economy: Option<Action>,
    pub(super) admitted: HashMap<Key, (u32, Key)>,
}
fn owned<'a>(v: &View<'a>, key: Key) -> Option<&'a Object> {
    v.snap
        .index
        .get(&key.0)
        .copied()
        .filter(|u| id(u) == key && u.pointer_house == v.h.self_ && live(u))
}
fn fighting(v: &View, u: &Object) -> bool {
    v.enemy
        .iter()
        .any(|t| v.in_range(t, u) || u.target_object == t.pointer_self && v.in_range(u, t))
}
fn deadline(c: &Controller, age: u32) -> f64 {
    if c.red < 0 {
        f64::INFINITY
    } else {
        (c.red as u32).saturating_sub(age) as f64
    }
}
fn eta(road: f64, pace: f64) -> f64 {
    if pace > 0. && road.is_finite() {
        road * 60. / pace + 30.
    } else {
        f64::INFINITY
    }
}
fn outside(v: &View, u: &Object, b: &Object) -> f64 {
    bounds_distance(raw(u), point(b), v.w.size(b.pointer_technotypeclass))
}
impl Control {
    fn road(&mut self, v: &View, u: &Object, b: &Object, recovery: bool) -> f64 {
        let pair = (id(u), id(b));
        if let Some((until, blocked)) = self.pairs.get(&pair).and_then(|s| s.retry.as_ref()) {
            if (recovery || v.f < *until) && *blocked == entries(v, u, b) {
                return f64::INFINITY;
            }
            self.pairs.remove(&pair);
        }
        if outside(v, u, b) <= 3. {
            return 0.;
        }
        march::nearest(v, u, entries(v, u, b), f64::INFINITY).map_or(f64::INFINITY, |t| t.0)
    }
    fn route<'a>(
        &mut self,
        v: &View,
        u: &Object,
        stations: &[&'a Object],
        recovery: bool,
    ) -> Option<(f64, &'a Object)> {
        if !matches!(u.object_type, 1 | 15) || u.movement_domain != 1 {
            return None;
        }
        let pace = rule(v.w, v.w.name(u), "Speed", 0.);
        if pace <= 0. {
            return None;
        }
        stations
            .iter()
            .copied()
            .filter_map(|b| {
                let t = eta(self.road(v, u, b, recovery), pace);
                t.is_finite().then_some((t, b))
            })
            .min_by_key(|(t, b)| (t.to_bits(), b.pointer_self))
    }
    fn admission(&mut self, v: &View, u: &Object, b: &Object, captive: bool) -> Option<Action> {
        let pair = (id(u), id(b));
        let f = v.f;
        let st = self.pairs.entry(pair).or_insert_with(|| Approach {
            last: f,
            distance: f64::INFINITY,
            ..Default::default()
        });
        if st.retry.is_some() {
            return None;
        }
        let near = outside(v, u, b);
        let d = st.goal.map_or(near, |p| gap(raw(u), p));
        if d < st.distance - 0.5 {
            st.last = f;
            st.distance = d;
        }
        if f.saturating_sub(st.last) >= 210 {
            let (x, y) = point(b);
            let size = v.w.size(b.pointer_technotypeclass);
            let (r, bottom) = (x + size.w - 1, y + size.h - 1);
            let (cx, cy) = ((x + r) / 2, (y + bottom) / 2);
            let sides = [(cx, y - 2), (x - 2, cy), (cx, bottom + 2), (r + 2, cy)];
            let next = sides.into_iter().find_map(|cell| {
                if !st.tried.insert(cell) {
                    return None;
                }
                let q = (cell.0 * 256 + 128, cell.1 * 256 + 128);
                (gap(raw(u), q) > 1.5 && march::nearest(v, u, [cell], f64::INFINITY).is_some())
                    .then_some(q)
            });
            if next.is_none() {
                st.retry = Some((f.saturating_add(900), entries(v, u, b)));
                return None;
            }
            st.goal = next;
            st.last = f;
            st.distance = f64::INFINITY;
        }

        if let Some(q) = st.goal.filter(|&q| gap(raw(u), q) > 0.9) {
            Some(Action::Approach(pair.0, pair.1, Some(q)))
        } else if near <= 3. {
            if st.goal.take().is_some() {
                st.distance = f64::INFINITY;
                st.last = f;
            }
            Some(if captive {
                Action::Direct(pair.0, 0x73, pair.1, "captive grinder")
            } else {
                Action::Direct(pair.0, 7, pair.1, "enter grinder")
            })
        } else {
            Some(Action::Approach(pair.0, pair.1, None))
        }
    }
    fn approach(&mut self, v: &View, u: &Object, b: &Object) -> bool {
        let Some(a) = self.admission(v, u, b, true) else {
            return false;
        };
        self.requests.push(a);
        self.jobs.insert(id(u), (Duty::Scrap, id(b)));
        true
    }
    fn ordinary(
        &mut self,
        v: &View,
        source: &Object,
        units: &[&Object],
        stations: &[&Object],
        ctx: &Context,
    ) {
        for &u in units {
            if u.object_type == 6 {
                if v.w.name(source) == "YURIPR" {
                    self.requests
                        .push(Action::Direct(id(u), 0x72, id(source), "captive sale"));
                }
                continue;
            }
            if fighting(v, u) {
                continue;
            }
            if let Some((_, b)) = self.route(v, u, stations, ctx.recovery) {
                if self.approach(v, u, b) {
                    continue;
                }
            }
            let escort = v
                .own
                .iter()
                .copied()
                .filter(|t| {
                    t.object_type != 6
                        && id(t) != id(u)
                        && !t.mind_controlled
                        && !ctx.reactive.contains(&id(t))
                        && !ctx.members.contains(&id(t))
                        && ctx.recycled != Some(id(t))
                        && matches!(directions::role(v, t), "YURITANK"|"NESTMOV")
                })
                .filter_map(|t| {
                    let d = march::distance(v, u, raw(t), 2., f64::INFINITY);
                    d.is_finite().then_some((d, t))
                })
                .min_by_key(|(d, t)| (d.to_bits(), t.pointer_self));
            if let Some((_, t)) = escort {
                self.jobs.insert(id(u), (Duty::Follow, id(t)));
                self.requests
                    .push(Action::Travel(id(u), raw(t), 2., "follow YURITANK"));
            }
        }
    }
    fn relieve(
        &mut self,
        v: &View,
        source: &Object,
        units: &[&Object],
        stations: &[&Object],
        c: &Controller,
        ctx: &Context,
    ) {
        let limit = deadline(c, v.f.saturating_sub(v.snap.intel.frame));
        let excess = c.count.saturating_sub(3);
        let mut routes = units
            .iter()
            .copied()
            .filter_map(|u| {
                let (t, b) = self.route(v, u, stations, ctx.recovery)?;
                Some((t, b, u))
            })
            .collect::<Vec<_>>();
        let cost = |u: &Object| (v.w.price(u), u.health, id(u));
        routes.sort_by_key(|(t, _, u)| (t.to_bits(), cost(u)));
        let mut chosen = HashSet::new();
        for (t, b, u) in routes {
            if chosen.len() >= excess || t >= limit {
                break;
            }
            if self.approach(v, u, b) {
                chosen.insert(id(u));
            }
        }
        if chosen.len() >= excess {
            return;
        }
        let Some(target) = units
            .iter()
            .copied()
            .filter(|u| !chosen.contains(&id(u)))
            .min_by_key(|u| cost(u))
        else {
            return;
        };
        let key = id(target);
        for &u in &v.own {
            let me = id(u);
            if u.object_type == 6
                || me == key
                || me == id(source)
                || self.jobs.contains_key(&me)
                || ctx.reactive.contains(&me)
                || ctx.members.contains(&me)
                || gap(raw(u), raw(target)) > 8.
            {
                continue;
            }
            let weapons = contact::arms(v, u, target, true);
            if !weapons
                .iter()
                .any(|arm| arm.kind == Effect::Direct && arm.damage > 0.)
            {
                continue;
            }
            if !self.jobs.contains_key(&key) {
                let duty = (Duty::Victim, id(source));
                self.jobs.insert(key, duty);
                if (ctx.previous.get(&key) != Some(&duty)
                    || matches!(target.current_mission, 2 | 29))
                    && matches!(target.object_type, 1 | 15)
                {
                    self.requests.push(Action::Hold(key));
                }
            }
            self.jobs.insert(me, (Duty::Cover, key));
            if v.in_range(u, target) {
                self.requests
                    .push(Action::Direct(me, 0x74, key, "overload fire"));
            } else {
                let r = weapons.iter().map(|a| a.range).fold(0., f64::max);
                self.requests.push(Action::Travel(
                    me,
                    raw(target),
                    (r - 0.5).max(0.5),
                    "reach overloaded captive",
                ));
            }
        }
    }
    fn decide(&mut self, v: &View, book: &Book, ctx: &Context) {
        let stations = v
            .own
            .iter()
            .copied()
            .filter(|o| o.object_type == 6 && v.w.name(o) == "YAGRND")
            .collect::<Vec<_>>();
        let allowed = |name: &str| book.tasks.values().any(|t| t.action() == name);
        let overload = allowed("MastermindOverload");
        let normal = allowed("ControlledCaptives");
        for c in &v.snap.intel.controllers {
            if c.house != v.h.array_index {
                continue;
            }
            let Some(source) = owned(v, (c.ptr, c.uid)) else {
                continue;
            };
            let units = c
                .owned
                .iter()
                .filter_map(|&key| owned(v, key))
                .filter(|u| u.mind_controlled && !ctx.reactive.contains(&id(u)))
                .collect::<Vec<_>>();
            match v.w.behavior(v.w.name(source)) {
                "MIND" if overload && c.count > 3 => {
                    self.relieve(v, source, &units, &stations, c, ctx)
                }
                "YURI" | "YURIPR" | "YAPSYT" if normal => {
                    self.ordinary(v, source, &units, &stations, ctx)
                }
                _ => {}
            }
        }
    }
}
struct Context<'a> {
    previous: &'a HashMap<Key, (Duty, Key)>,
    reactive: &'a HashSet<Key>,
    members: &'a HashSet<Key>,
    recycled: Option<Key>,
    recovery: bool,
}
impl Brain {
    pub(in crate::brain) fn captive_session(&mut self,v:&View){
        self.operations.captive_frame=Some(v.f);
        let key=(v.snap.s.economy_session_id,v.h.self_);
        let state=&mut self.reaction.prisoners;
        if state.session==Some(key){return}
        if state.session.is_some(){
            *state=Control::default();
            self.operations.captives.clear();
            self.operations.captive_jobs.clear();
        }
        state.session=Some(key);
    }
    // Claim before ordinary maneuver planning, after emergency decisions.
    // Use the same 5/15-frame clock even when the production branch returns early.
    pub(in crate::brain) fn prepare_captives(&mut self, v: &View, p: &mut Plan) {
        let ops = &mut self.operations;
        ops.captive_frame=Some(v.f);
        let state = &mut self.reaction.prisoners;
        if self.reaction.last == Some(v.f) {
            state.requests.clear();
            if !state.jobs.is_empty()
                || !state.pairs.is_empty()
                || !ops.captives.is_empty()
                || v.psychic_control() && !v.snap.intel.controllers.is_empty()
            {
                let previous = std::mem::take(&mut state.jobs);
                ops.captives.clear();
                ops.captive_jobs.clear();
                state.pairs.retain(|&(unit, plant), _| {
                    owned(v, unit).is_some() && owned(v, plant).is_some()
                });
                state.admitted.retain(|&unit, (_, plant)| {
                    owned(v, unit).is_some() && owned(v, *plant).is_some()
                });
                if v.psychic_control()
                    && yes(get(v.task_settings(), "Settings", "Enabled"))
                    && v.snap
                        .intel
                        .controllers
                        .iter()
                        .any(|c| c.house == v.h.array_index)
                {
                    let recycled = ops.recycler;
                    let ctx = Context {
                        previous: &previous,
                        reactive: &self.reaction.active,
                        members: &ops.members,
                        recycled,
                        recovery: self.recover_by_grinding,
                    };
                    state.decide(v, &self.tasks, &ctx);
                    ops.captive_jobs.extend(state.jobs.keys().map(|&k|(v.h.self_,k)));
                    ops.captives
                        .extend(state.jobs.keys().map(|&k| (k, v.f.saturating_add(45))));
                }
            }
        }
        if !ops.captives.is_empty() {
            ops.captives.retain(|&k,until|*until>=v.f&&!ops.members.contains(&k)&&owned(v,k).is_some());
            for &k in ops.captives.keys(){p.cancel_existing(v,k);}
            p.orders
                .retain(|q| q.op != 7 || !ops.captives.contains_key(&(q.actor, q.heap)));
        }
    }
}
impl Reaction {
    pub(super) fn apply_captives(
        &mut self,
        v: &View,
        io: &mut impl Native,
        testing: bool,
    ) -> Result<()> {
        if !v.psychic_control() {
            return Ok(());
        }
        if testing && !v.snap.intel.controllers.is_empty() {
            let rows = v
                .snap
                .intel
                .controllers
                .iter()
                .filter(|c| c.house == v.h.array_index)
                .map(|c| (c.house, c.ptr, c.uid, c.count, c.red, &c.owned))
                .collect::<Vec<_>>();
            let mut jobs = self
                .prisoners
                .jobs
                .iter()
                .map(|(&unit, &(kind, target))| (unit, format!("{kind:?}"), target))
                .collect::<Vec<_>>();
            jobs.sort_unstable();
            io.observe(serde_json::json!({"captives":rows,"native_frame":v.snap.intel.frame,"assignments":jobs}));
        }
        for task in std::mem::take(&mut self.prisoners.requests) {
            match task {
                Action::Direct(key, opcode, to, why) => {
                    let (Some(u), Some(t)) = (owned(v, key), owned(v, to)) else {
                        continue;
                    };
                    if opcode == 0x73
                        && self.prisoners.admitted.get(&key).is_some_and(|&(f, who)| {
                            who == to
                                && v.f.saturating_sub(f) < 60
                                && self
                                    .task_orders
                                    .get(&key)
                                    .is_some_and(|x| x.0 == f && x.1 == why)
                        })
                    {
                        continue;
                    }
                    if io.write(Order::unit(v.h.array_index, u, opcode).aim(t), why)
                        && opcode == 0x73
                    {
                        self.task_orders.insert(key, (v.f, why.into()));
                        self.prisoners.admitted.insert(key, (v.f, to));
                    }
                }
                Action::Hold(key) => {
                    let Some(u) = owned(v, key) else { continue };
                    let q = if u.object_type == 15 {
                        raid::halt_inf(v, u)
                    } else {
                        raid::hold(v, u, io.hold_marker())
                    };
                    io.write(q, "overload target");
                }
                Action::Approach(key, to, side) => self.grinder_leg(v, key, to, side, io)?,
                Action::Travel(key, point, radius, why) => {
                    if let Some(u) = owned(v, key) {
                        self.task_path(v, u, point, radius, None, &[], why, io)?;
                    }
                }
            }
        }
        Ok(())
    }
}

impl Brain {
    // The economic task may be requested between two special ticks. Wait
    // for a reachable land vehicle or fall back to the configured sale list.
    pub(in crate::brain) fn recycle_for_income(&mut self, v: &View, p: &mut Plan) -> bool {
        let stations = v
            .own
            .iter()
            .copied()
            .filter(|b| b.object_type == 6 && v.w.name(b) == "YAGRND")
            .collect::<Vec<_>>();
        if stations.is_empty() {
            self.operations.recycler = None;
            return false;
        }
        let vehicles = v
            .own
            .iter()
            .copied()
            .filter(|u| strategy::recyclable(v.w, u))
            .collect::<Vec<_>>();
        if vehicles.is_empty() {
            self.operations.recycler = None;
            return false;
        }
        if v.w.nav.cells.is_empty() {
            return true;
        }
        let previous = self.operations.recycler;
        let ctl = &mut self.reaction.prisoners;
        let mut choices = vec![];
        for u in vehicles {
            let key = id(u);
            if previous != Some(key)
                && (self.operations.members.contains(&key)
                    || self.reaction.active.contains(&key)
                    || self.operations.captives.contains_key(&key)
                    || self.operations.captive_job(u))
            {
                continue;
            }
            for &b in &stations {
                let road = ctl.road(v, u, b, true);
                if road.is_finite() {
                    choices.push((previous != Some(key), road.to_bits(), u, b));
                }
            }
        }
        choices.sort_by_key(|&(new, road, u, b)| (new, road, u.pointer_self, b.pointer_self));
        for (_, _, u, b) in choices {
            self.operations.claim(u, v.f.saturating_add(120));
            if let Some(a) = ctl.admission(v, u, b, false) {
                ctl.economy = Some(a);
                self.operations.recycler = Some(id(u));
                p.cancel_moves.push(u.pointer_self);
                return true;
            }
        }
        self.operations.recycler = None;
        false
    }
}
impl Reaction {
    pub(super) fn apply_economic_route(&mut self, v: &View, io: &mut impl Native) -> Result<()> {
        let Some(a) = self.prisoners.economy.take() else {
            return Ok(());
        };
        match a {
            Action::Direct(k, 7, station, reason) => {
                let (Some(u), Some(b)) = (owned(v, k), owned(v, station)) else {
                    return Ok(());
                };
                if !self.owns(u)
                    && !self.stamped(k, v.f, reason, 120)
                    && io.write(Order::unit(v.h.array_index, u, 7).aim(b), reason)
                {
                    self.task_orders.insert(k, (v.f, reason.into()));
                }
            }
            Action::Approach(k, station, side) => {
                if !self.active.contains(&k) {
                    self.grinder_leg(v, k, station, side, io)?;
                }
            }
            _ => unreachable!("only grinder admissions and road approaches are economic orders"),
        }
        Ok(())
    }
    fn grinder_leg(
        &mut self,
        v: &View,
        key: Key,
        to: Key,
        side: Option<Pos>,
        io: &mut impl Native,
    ) -> Result<()> {
        let (Some(u), Some(b)) = (owned(v, key), owned(v, to)) else {
            return Ok(());
        };
        let threats = task_motion::threats(v, u);
        if let Some(point) = side {
            self.task_path(v, u, point, 0.5, None, &threats, "grinder approach", io)?;
        } else {
            self.approach_building(v, u, b, &threats, "to grinder", io)?;
        }
        Ok(())
    }
    pub(super) fn economic_pending(&self) -> bool {
        self.prisoners.economy.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_deadline_counts_every_elapsed_frame() {
        let mut c = Controller {
            house: 1,
            ptr: 4,
            uid: 7,
            count: 4,
            red: 120,
            owned: vec![],
        };
        assert_eq!(deadline(&c, 121), 0.);
        assert!(eta(9., 6.) < deadline(&c, 0) + 1.);
        assert_eq!(eta(9., 6.), deadline(&c, 0));
        assert_eq!(deadline(&c, 1), 119.);
        assert!(eta(0., 6.) >= deadline(&c, 90));
        assert!(eta(0., 0.).is_infinite());
        assert!(eta(f64::INFINITY, 7.).is_infinite());
        c.red = -1;
        assert!(deadline(&c, 510).is_infinite());
    }
    use crate::brain::{
        directions::{
            fixtures::{map, state},
            tests::replay_setup,
        },
        task_book::example,
    };
    use crate::special::Intel;
    use serde_json::json;

    include!("captive_tests.rs");

    fn scenario(w: &mut World, name: &str) -> (GameState, Intel, Brain) {
        map(w, false);
        let mut row = vec![json!([
            101, 201, 11, name, 1, 4224, 3968, 100, 1000, 5, 0, false, false
        ])];
        for (i, hp) in [80, 55, 90, 100].into_iter().enumerate() {
            row.push(json!([
                102 + i,
                202 + i,
                11,
                "E2",
                1,
                (14 + i) * 256 + 128,
                3712,
                hp,
                if i < 2 { 50 } else { 100 },
                5,
                0,
                false,
                false
            ]));
        }
        row.push(json!([
            106, 206, 11, "LTNK", 1, 3968, 4224, 300, 700, 5, 0, false, false
        ]));
        row.push(json!([
            107, 207, 11, "YAGRND", 1, 3712, 2944, 900, 600, 5, 0, false, false
        ]));
        row.push(json!([
            108, 208, 12, "HTNK", 1, 14720, 3456, 400, 900, 5, 0, false, false
        ]));
        let mut s = state(
            w,
            &json!({"frame":600,"houses":[[11,1,false,2],[12,2,false,4]],"units":row}),
        );
        s.houses[0].faction = "YuriCountry".into();
        s.objects[6].on_map = false;
        for u in &mut s.objects[1..5] {
            u.mind_controlled = true;
        }
        let mut b = Brain::new(1, 11);
        for name in ["ControlledCaptives", "MastermindOverload"] {
            b.tasks
                .tasks
                .insert(name.into(), example(name, "MIND", (0, 0), (0, 0)));
        }
        let c = Controller {
            house: 1,
            ptr: 101,
            uid: 201,
            count: 4,
            red: 120,
            owned: s.objects[1..5].iter().map(id).collect(),
        };
        (
            s,
            Intel {
                frame: 600,
                controllers: vec![c],
                ..Default::default()
            },
            b,
        )
    }
    fn step(b: &mut Brain, w: &World, s: &GameState, i: &Intel) {
        let snap = Snap::new(i, w, s, &[], [!0; 4], 0, vec![]);
        let v = View::build(&snap, &s.houses[0]);
        b.reaction.last = Some(v.f);
        b.prepare_captives(&v, &mut Plan::default());
    }
    #[test]
    fn cheapest_then_low_hp_and_release_at_three() {
        let Some((mut w, _)) = replay_setup() else {
            return;
        };
        let (s, mut info, mut b) = scenario(&mut w, "MIND");
        step(&mut b, &w, &s, &info);
        let state = &b.reaction.prisoners;
        assert_eq!(
            state.jobs.get(&(103, 203)),
            Some(&(Duty::Victim, (101, 201)))
        );
        assert!(state
            .requests
            .iter()
            .any(|a| matches!(a, Action::Hold((103, 203)))));
        assert!(state
            .requests
            .iter()
            .any(|a| matches!(a, Action::Direct((106, 206), 0x74, (103, 203), _))));
        info.controllers[0].count = 3;
        info.controllers[0].owned.pop();
        step(&mut b, &w, &s, &info);
        assert!(b.operations.captives.is_empty() && b.reaction.prisoners.requests.is_empty());
    }
    #[test]
    fn excess_only_with_strict_cutoff_and_no_stale_recycling() {
        let Some((mut w, _)) = replay_setup() else {
            return;
        };
        let (mut s, mut info, mut b) = scenario(&mut w, "MIND");
        s.objects[6].on_map = true;
        info.controllers[0].red = 31;
        step(&mut b, &w, &s, &info);
        assert_eq!(b.reaction.prisoners.jobs.len(), 1);
        assert_eq!(
            b.reaction.prisoners.jobs[&(103, 203)],
            (Duty::Scrap, (107, 207))
        );
        assert!(matches!(
            b.reaction.prisoners.requests.as_slice(),
            [Action::Direct(_, 0x73, _, _)]
        ));
        info.frame -= 1;
        step(&mut b, &w, &s, &info);
        assert!(b
            .reaction
            .prisoners
            .jobs
            .values()
            .all(|job| job.0 != Duty::Scrap));
        assert!(b
            .reaction
            .prisoners
            .jobs
            .values()
            .any(|job| job.0 == Duty::Victim));
    }
    #[test]
    fn fighting_foreign_released_and_reused_pointer() {
        let Some((mut w, _)) = replay_setup() else {
            return;
        };
        let (mut s, mut info, mut b) = scenario(&mut w, "YURI");
        info.controllers[0].owned.truncate(1);
        info.controllers[0].count = 1;
        s.objects[6].on_map = true;
        s.objects[1].target_object = 108;
        step(&mut b, &w, &s, &info);
        assert!(matches!(
            b.reaction.prisoners.requests.as_slice(),
            [Action::Direct((102, 202), 0x73, _, _)]
        ));
        s.objects[7].coordinates = Some(xy((3200, 3712)));
        s.objects[1].target_object = 0;
        step(&mut b, &w, &s, &info);
        assert!(b.operations.captives.is_empty());
        s.objects[7].on_map = false;
        for n in 0..5 {
            let mut other = s.clone();
            let mut native = info.clone();
            match n {
                0 => native.controllers[0].house = 2,
                1 => other.objects[1].mind_controlled = false,
                2 => other.objects[0].unique_id += 1,
                3 => other.objects[1].unique_id += 1,
                _ => other.objects[1].pointer_house = 12,
            }
            step(&mut b, &w, &other, &native);
            assert!(b.operations.captives.is_empty() && b.reaction.prisoners.requests.is_empty());
        }
    }

    #[test]
    fn emergency_income_admission_requires_free_ground_vehicle_and_open_road() {
        let Some((mut w, _)) = replay_setup() else {
            return;
        };
        let (mut s, mut intel, mut brain) = scenario(&mut w, "YURI");
        intel.controllers.clear();
        let test = |w: &World, s: &GameState, b: &mut Brain| {
            let snap = Snap::new(&intel, w, s, &[], [!0; 4], 0, vec![]);
            let v = View::build(&snap, &s.houses[0]);
            let mut p = Plan::default();
            b.reaction.begin_economy(&v);
            let ok = b.recycle_for_income(&v, &mut p);
            assert_eq!(b.reaction.economic_pending(), ok);
            if ok {
                assert_eq!(p.cancel_moves, vec![106]);
            }
            ok
        };
        assert!(!test(&w, &s, &mut brain));
        s.objects[6].on_map = true;
        brain.operations.members.insert((106, 206));
        assert!(!test(&w, &s, &mut brain));
        brain.operations.members.clear();
        s.objects[5].movement_domain = 2;
        assert!(!test(&w, &s, &mut brain));
        s.objects[5].movement_domain = 1;
        s.objects[5].coordinates = Some(xy((3712, 3200)));
        assert!(test(&w, &s, &mut brain));
        assert_eq!(brain.operations.recycler, Some((106, 206)));
        assert!(matches!(
            brain.reaction.prisoners.economy,
            Some(Action::Direct((106, 206), 7, (107, 207), _))
        ));
        assert!(brain.operations.claimed(&s.objects[5], 719));
        s.objects[5].unique_id += 1;
        assert!(!brain.operations.claimed(&s.objects[5], 601));
        s.objects[5].coordinates = Some(xy((55 * 256 + 128, 3200)));
        crate::brain::directions::fixtures::terrain(&mut w, true, true);
        assert!(!test(&w, &s, &mut brain));
        assert_eq!(brain.operations.recycler, None);
        map(&mut w, false);
        assert!(test(&w, &s, &mut brain));
        assert_eq!(brain.operations.recycler, Some((106, 207)));
    }
    #[test]
    fn rescue24_previous_vehicle_and_blocked_approaches() {
        let Some((mut w, _)) = replay_setup() else {return};
        let (mut s, mut intel, mut b)=scenario(&mut w,"YURI");
        intel.controllers.clear();
        s.objects[6].on_map=true;
        let mut closer=s.objects[5].clone();
        closer.pointer_self=109;closer.unique_id=210;
        closer.coordinates=Some(xy((3712,3200)));
        s.objects[5].coordinates=Some(xy((5376,3712)));
        s.objects.push(closer);
        let pick=|w:&World,s:&GameState,b:&mut Brain|{
            let snap=Snap::new(&intel,w,s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            b.reaction.begin_economy(&v);
            let mut p=Plan::default();
            let ok=b.recycle_for_income(&v,&mut p);
            (ok,p.cancel_moves)
        };
        let cells=std::mem::take(&mut w.nav.cells);
        assert_eq!(pick(&w,&s,&mut b),(true,vec![]));
        assert!(!b.reaction.economic_pending());
        w.nav.cells=cells;
        assert_eq!(pick(&w,&s,&mut b),(true,vec![109]));
        let unit=(106,206);let plant=(107,207);
        b.operations.recycler=Some(unit);
        b.operations.members.insert(unit);
        assert_eq!(pick(&w,&s,&mut b),(true,vec![106]));
        // No progress on the selected side. Every 210 frames try another
        // navigable face. Four exhausted sides suppress this pair only.
        let mut ctl=Control::default();
        let mut sides=HashSet::new();
        let mut stuck=0;
        for step in 0..=12{
            s.current_frame=600+step*210;
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let u=&s.objects[5];let g=&s.objects[6];
            assert!(ctl.road(&v,u,g,false).is_finite());
            match ctl.admission(&v,u,g,false){
                Some(Action::Approach(_,_,Some(pt)))=>{sides.insert(pt);}
                Some(Action::Approach(_,_,None))=>assert_eq!(step,0),
                None=>{stuck=v.f;break}
                _=>panic!("vehicle is not at the station"),
            }
        }
        assert_eq!(sides.len(),4);assert!(stuck>600);
        let key=(unit,plant);
        let until=ctl.pairs[&key].retry.as_ref().unwrap().0;
        assert_eq!(until,stuck+900);
        for (at,recovery) in [(until-1,false),(until,true),(until+3,true),(until+4,false)] {
            s.current_frame=at;
            let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            assert_eq!(ctl.road(&v,&s.objects[5],&s.objects[6],recovery).is_finite(),at==until+4);
        }
        assert!(!ctl.pairs.contains_key(&key));
        ctl.pairs.insert(key,Approach{retry:Some((until+500,HashSet::new())),..Default::default()});
        b.reaction.prisoners=ctl;
        assert_eq!(pick(&w,&s,&mut b),(true,vec![106]));
        assert!(b.reaction.prisoners.pairs[&key].retry.is_none());
        s.objects[5].unique_id+=1;
        assert_eq!(pick(&w,&s,&mut b),(true,vec![109]));
    }
    #[test]
    fn admission_stamp_survives_exit_inspection_for_this_identity_only() {
        #[derive(Default)]
        struct Log(Vec<Order>);
        impl Native for Log {
            fn query(&mut self, _: ManeuverQuery) -> Result<ManeuverQuery> {
                panic!("already at station")
            }
            fn hold_marker(&self) -> bool {
                true
            }
            fn write(&mut self, q: Order, _: &str) -> bool {
                self.0.push(q);
                true
            }
        }
        let Some((mut w, _)) = replay_setup() else {
            return;
        };
        let (mut s, mut intel, mut b) = scenario(&mut w, "YURI");
        intel.controllers[0].owned.truncate(1);
        intel.controllers[0].count = 1;
        s.objects[6].on_map = true;
        let mut log = Log::default();
        for (frame, n) in [(600, 1), (615, 1), (630, 1), (659, 1), (660, 2), (675, 3)] {
            if frame == 615 {
                intel.controllers[0].owned.clear();
            }
            if frame == 630 {
                intel.controllers[0].owned.push(id(&s.objects[1]));
            }
            if frame == 675 {
                s.objects[1].unique_id += 10;
                intel.controllers[0].owned[0] = id(&s.objects[1]);
            }
            s.current_frame = frame;
            intel.frame = frame;
            let snap = Snap::new(&intel, &w, &s, &[], [!0; 4], 0, vec![]);
            let v = View::build(&snap, &s.houses[0]);
            b.reaction.last = Some(v.f);
            b.prepare_captives(&v, &mut Plan::default());
            b.reaction
                .clear_task_exits(&v, &b.operations, &mut log)
                .unwrap();
            b.reaction.apply_captives(&v, &mut log, false).unwrap();
            assert_eq!(log.0.len(), n);
            let q = log.0.last().unwrap();
            assert_eq!(
                (q.kind, q.heap, q.flag),
                (0x73, s.objects[1].unique_id, 207)
            );
        }
    }
}
