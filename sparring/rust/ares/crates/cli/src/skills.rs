//! Multi-step, actor-scoped skills. Every submission is separate from its observed outcome.
use crate::{
    combat::{Activity, Turn},
    economy::*,
    execute::{Intent, Plan},
    rules::{Book, Effect, Kind, Role as UnitRole, Stats},
    strategic::point,
    world::*,
};
use ares_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};
mod crew;
mod depot;
mod field;
#[cfg(test)]
mod tests;
pub(crate) use crew::open_seats;

#[derive(Default)]
pub struct Manager {
    pub cover: crate::shelters::Shelters,
    field: Option<field::Visit>,
    crew: crew::Crew,
    rides: BTreeMap<Actor, Ride>,
    healing: BTreeMap<Actor, Service>,
    bay: BTreeMap<Actor, depot::Job>,
    risk: BTreeMap<Actor, Damage>,
    spiders: Vec<Cell>,
    cool: BTreeMap<Actor, u32>,
    last_spy: Option<(u32, &'static str)>,
}
struct Ride {
    rider: Actor,
    code: String,
    until: u32,
    goal: Option<Cell>,
    sent: Option<u32>,
    loaded: bool,
    unload: Option<u32>,
}
struct Service {
    initial: i32,
    until: u32,
    sent: Option<u32>,
    medic: Option<Actor>,
    station: Option<Cell>,
}
#[derive(Clone, Copy)]
struct Damage {
    near: u32,
    hits: u8,
    last: Option<u32>,
}
fn vehicle(book: &Book, o: Object) -> bool {
    o.category == "vehicle" || TANK.contains(&o.code) || book.has_role(o.code, UnitRole::Miner)
}
fn bomb(code: &str) -> bool {
    crate::knowledge::contains_code(crate::knowledge::CodeSet::Bomb, code)
}
fn marksman(code: &str) -> bool {
    crate::knowledge::contains_code(crate::knowledge::CodeSet::Marksman, code)
}
fn medic(turn: &Turn, o: Object) -> bool {
    text(o.raw, "mode") == "repair" || turn.w.actions(o).any(|a| a["kind"] == "repair_vehicle")
}
fn role_ok(s: Stats, role: &str) -> bool {
    if bomb(role) {
        s.primary.suicide && s.explodes && s.death.base > 0
    } else {
        marksman(role) && s.primary.effect == Effect::Damage && s.primary.base > 0
    }
}
fn away_from_fire(turn: &Turn, p: Cell) -> bool {
    turn.intel
        .targets
        .iter()
        .all(|t| !t.enemy || t.danger == 0 || p.d(t.center()) > 81)
}
fn pay_gain(turn: &Turn, p: Cell, weapon: Stats) -> i64 {
    let mut gain = 0;
    for t in &turn.intel.targets {
        if !t.enemy {
            continue;
        }
        let d = point(p).distance(point(t.center()));
        let blast = weapon.blast(&t.stats).at(d);
        gain += i64::from(t.value) * i64::from(blast.min(t.stats.hp(t.object)))
            / i64::from(t.stats.full);
    }
    for &u in turn.w.units.iter().chain(&turn.w.bases) {
        let s = turn.book.profile(u);
        let blast = weapon.blast(&s).at(point(p).distance(point(u.pos)));
        gain -= i64::from(crate::valuation::strength(s, 100)) * i64::from(blast.min(s.hp(u)))
            / i64::from(s.full.max(1));
    }
    gain
}

impl Manager {
    fn observe(&mut self, turn: &Turn, tasks: &mut Activity) {
        let w = turn.w;
        self.cool
            .retain(|id, t| w.frame < *t && turn.ids.get(*id).is_some());
        self.risk
            .retain(|id, d| turn.ids.get(*id).is_some() && w.frame.saturating_sub(d.near) < 720);
        let mut found = Vec::new();
        for t in &turn.intel.targets {
            if t.enemy && t.stats.primary.effect == Effect::Parasite {
                found.push(t.center());
            }
        }
        let drone = turn
            .book
            .get(crate::knowledge::DRONE_CODE, "vehicle", 0, None);
        for (&id, &o) in &turn.ids.units {
            let s = turn.book.profile(o);
            if let Some(&(old, hp, rank)) = turn.ids.previous.get(&id) {
                if num(o.raw, "veterancy").unwrap_or(0) > rank {
                    tasks.events.push("rank_increased");
                    tasks.verified += 1;
                }
                if !vehicle(turn.book, o) || turn.ids.elapsed > 48 || !drone.can_parasite(&s) {
                    continue;
                }
                if self
                    .spiders
                    .iter()
                    .any(|&p| p.d(old) <= 9 && found.iter().all(|&q| p.d(q) > 16))
                {
                    self.risk.insert(
                        id,
                        Damage {
                            near: w.frame,
                            hits: 0,
                            last: None,
                        },
                    );
                    tasks.events.push("drone_contact_lost");
                }
                let Some(d) = self.risk.get_mut(&id) else {
                    continue;
                };
                if let Some((before, after)) = hp.zip(o.hp) {
                    if after > before {
                        self.risk.remove(&id);
                        continue;
                    }
                    if before > after {
                        let amount = (before - after) * s.full / 100;
                        let expected = drone.primary.damage(&s);
                        let delay = drone.primary.reload;
                        let silent = turn.intel.targets.iter().all(|t| {
                            !t.enemy
                                || t.danger == 0
                                || point(o.pos).distance(point(t.center()))
                                    > t.stats.hit(&s).range + 768
                        });
                        let consistent = (amount - expected).abs() <= s.full / 20 + 1
                            && d.last.is_none_or(|last| {
                                let diff = (w.frame - last) as i32;
                                (diff - delay).abs() <= 20
                            });
                        if silent && consistent {
                            d.hits += 1;
                            d.last = Some(w.frame);
                        } else {
                            self.risk.remove(&id);
                        }
                    }
                }
            } else if let Some((start, category)) = self.last_spy
                && w.frame > start
                && w.frame - start <= 2400
                && o.category == category
                && s.veteran > 0
                && s.trainable
            {
                tasks.events.push("ranked_arrival_after_spy");
                self.last_spy = None;
            }
        }
        self.spiders = found;
    }
    fn rides<'a>(&mut self, turn: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = turn.w;
        self.rides.retain(|&carrier, m| {
            let Some(u) = turn.ids.get(carrier) else {
                tasks.interrupted += 1;
                return false;
            };
            let passenger = turn.ids.get(m.rider);
            let seat = turn.w.loaded(u);
            if let Some(f) = m.unload
                && passenger.is_none()
                && !seat
                && w.frame - f <= 96
                && w.units
                    .iter()
                    .any(|r| r.code == m.code && r.pos.d(u.pos) <= 16)
            {
                tasks.events.push("unloaded_nearby");
                tasks.verified += 1;
                self.cool.insert(carrier, w.frame + 480);
                return false;
            }
            if !m.loaded && passenger.is_none() && seat && m.sent.is_some_and(|f| w.frame - f < 224)
            {
                m.loaded = true;
                tasks.events.push(if medic(turn, u) {
                    "repair_mode_observed"
                } else {
                    "board_inferred"
                });
                if medic(turn, u) {
                    tasks.verified += 1;
                }
            }
            if w.frame >= m.until
                || !m.loaded && passenger.is_none()
                || m.loaded && !seat && m.unload.is_none()
                || !m.loaded && passenger.is_some_and(|o| o.pos.d(u.pos) > 576)
            {
                self.cool.insert(carrier, w.frame + 240);
                tasks.interrupted += 1;
                tasks.events.push("ride_interrupted");
                return false;
            }
            true
        });
        let mut waiting = self
            .rides
            .values()
            .map(|r| r.rider)
            .collect::<BTreeSet<_>>();
        for (&cid, &u) in &turn.ids.units {
            if self.rides.contains_key(&cid)
                || self.cool.contains_key(&cid)
                || self.healing.contains_key(&cid)
                || turn.w.loaded(u)
                || tasks.occupied.contains(&cid)
            {
                continue;
            }
            let carrier = turn.book.profile(u);
            if carrier.seats <= 0 || !away_from_fire(turn, u.pos) {
                continue;
            }
            let option = turn
                .ids
                .units
                .iter()
                .filter_map(|(&id, &rider)| {
                    if id == cid
                        || waiting.contains(&id)
                        || tasks.occupied.contains(&id)
                        || rider.pos.d(u.pos) > 196
                    {
                        return None;
                    }
                    let s = turn.book.profile(rider);
                    if !carrier.may_board(&s) {
                        return None;
                    }
                    if !marksman(rider.code) && !bomb(rider.code) {
                        return None;
                    }
                    let in_car = turn.book.get(u.code, u.category, 0, Some(rider.code));
                    if carrier.gunner && !role_ok(in_car, rider.code)
                        || !carrier.gunner && !bomb(rider.code)
                    {
                        return None;
                    }
                    let goal = if bomb(rider.code) {
                        let payload = if carrier.gunner { in_car } else { s };
                        turn.intel
                            .targets
                            .iter()
                            .filter(|t| t.enemy && t.stats.building)
                            .max_by_key(|t| {
                                pay_gain(turn, t.center(), payload) + i64::from(t.value)
                            })
                            .map(|t| t.center())
                    } else {
                        None
                    };
                    if bomb(rider.code) && goal.is_none() {
                        return None;
                    }
                    let offer = w
                        .actions(rider)
                        .any(|a| a["kind"] == "board" && a["target"] == u.id);
                    if !offer && !rider.can("march") {
                        return None;
                    }
                    let score = if marksman(rider.code) { 600 } else { 400 };
                    Some((
                        score - rider.pos.d(u.pos) + if offer { 200 } else { 0 },
                        id,
                        rider,
                        goal,
                    ))
                })
                .max_by_key(|c| c.0);
            if let Some((_, id, rider, goal)) = option {
                waiting.insert(id);
                self.rides.insert(
                    cid,
                    Ride {
                        rider: id,
                        code: rider.code.to_owned(),
                        goal,
                        until: w.frame + 640,
                        sent: None,
                        loaded: false,
                        unload: None,
                    },
                );
                tasks.events.push("ride_claim");
                tasks.opportunities += 1;
            }
        }

        for (&id, m) in &mut self.rides {
            let Some(u) = turn.ids.get(id) else {
                continue;
            };
            if m.loaded {
                if turn.book.profile(u).gunner {
                    tasks.riders.insert(id, m.code.clone());
                    if medic(turn, u) {
                        tasks.occupied.insert(id);
                    }
                    if bomb(&m.code)
                        && let Some(p) = m.goal
                        && u.pos.d(p) > 100
                        && w.frame % 96 < 16
                        && u.can("march")
                    {
                        tasks.occupied.insert(id);
                        out.push((184, Intent::Route(u, p, false)));
                    }
                    continue;
                }
                tasks.occupied.insert(id);
                if let Some(mut p) = m.goal {
                    if let Some(t) = turn
                        .intel
                        .targets
                        .iter()
                        .filter(|t| t.enemy && t.stats.building)
                        .min_by_key(|t| u.pos.d(t.center()))
                    {
                        p = t.center();
                        m.goal = Some(p);
                    }
                    if u.pos.d(p) <= 49 && m.unload.is_none_or(|at| w.frame - at >= 96) {
                        if let Some(a) = w.actions(u).find(|a| a["kind"] == "unload") {
                            out.push((228, Intent::Offered(a)));
                        }
                    } else if w.frame % 96 < 16 && m.unload.is_none() {
                        out.push((184, Intent::Route(u, p, false)));
                    }
                }
            } else if let Some(r) = turn.ids.get(m.rider) {
                tasks.occupied.insert(id);
                tasks.occupied.insert(m.rider);
                if m.sent.is_some_and(|f| w.frame - f < 96) {
                    continue;
                }
                if let Some(a) = w
                    .actions(r)
                    .find(|a| a["kind"] == "board" && a["target"] == u.id)
                {
                    out.push((236, Intent::Offered(a)));
                } else if w.frame % 96 < 16 {
                    if u.can("stop") {
                        out.push((226, Intent::Stance(u, "stop")));
                    }
                    if u.pos.d(r.pos) > 1 {
                        out.push((230, Intent::Route(r, u.pos, false)));
                    }
                }
            }
        }
    }
    fn service<'a>(&mut self, turn: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = turn.w;
        self.healing.retain(|&car, m| {
            let Some(u) = turn.ids.get(car) else {
                tasks.interrupted += 1;
                return false;
            };
            let hp = u.hp.unwrap_or(m.initial);
            if m.sent.is_some() && hp > m.initial {
                tasks.events.push("repair_hp_up");
                tasks.verified += 1;
                self.cool.insert(car, w.frame + 64);
                return false;
            }
            let alive = m
                .medic
                .is_none_or(|k| turn.ids.get(k).is_some_and(|o| medic(turn, o)))
                && m.station.is_none_or(|p| {
                    w.bases
                        .iter()
                        .any(|b| b.pos == p && turn.book.profile(*b).repair)
                });
            if !alive || w.frame >= m.until || tasks.occupied.contains(&car) {
                self.cool.insert(car, w.frame + 160);
                tasks.interrupted += 1;
                tasks.events.push("service_interrupted");
                return false;
            }
            true
        });
        let mut queue = turn
            .ids
            .units
            .iter()
            .filter_map(|(&id, &o)| {
                let hp = o.hp?;
                if hp >= 100
                    || !vehicle(turn.book, o)
                    || self.cool.contains_key(&id)
                    || self.healing.contains_key(&id)
                    || tasks.occupied.contains(&id)
                    || medic(turn, o)
                {
                    return None;
                }
                let s = turn.book.profile(o);
                let contact = self.risk.contains_key(&id);
                let importance = if contact { 1500 } else { 0 } + s.veteran as i32 * 300 + 100 - hp;
                if !contact && s.veteran == 0 && hp > 50 {
                    return None;
                }
                Some((importance, id, o))
            })
            .collect::<Vec<_>>();
        queue.sort_by_key(|v| std::cmp::Reverse(v.0));
        for (_, id, o) in queue {
            let doctor = turn
                .ids
                .units
                .iter()
                .filter(|(k, u)| {
                    **k != id
                        && medic(turn, **u)
                        && !tasks.occupied.contains(k)
                        && !self.healing.values().any(|m| m.medic == Some(**k))
                        && o.pos.d(u.pos) <= 625
                })
                .min_by_key(|(_, u)| o.pos.d(u.pos))
                .map(|(&k, _)| k);
            let base =
                w.bases
                    .iter()
                    .filter(|&&b| {
                        turn.policy.experimental_entry
                            && b.category == "building"
                            && turn.book.profile(b).repair
                            && b.hp.is_some_and(|h| h > 50)
                            && o.pos.d(b.pos) <= 625
                            && w.cash.unwrap_or(0) > 150
                            && self.healing.values().all(|m| m.station != Some(b.pos))
                            && o.can("enter")
                            && !w.units.iter().any(|u| {
                                u.id != o.id && vehicle(turn.book, *u) && u.pos.d(b.pos) <= 9
                            })
                    })
                    .min_by_key(|u| u.pos.d(o.pos))
                    .map(|u| u.pos);
            if doctor.is_none() && base.is_none() {
                continue;
            }
            self.healing.insert(
                id,
                Service {
                    initial: o.hp.unwrap(),
                    until: w.frame + 640,
                    sent: None,
                    medic: doctor,
                    station: base.filter(|_| doctor.is_none()),
                },
            );
            tasks.opportunities += 1;
            tasks.events.push("service_claim");
        }
        for (&id, m) in &self.healing {
            let Some(u) = turn.ids.get(id) else {
                continue;
            };
            tasks.occupied.insert(id);
            if let Some(k) = m.medic {
                tasks.occupied.insert(k);
            }
            if m.sent.is_some_and(|f| w.frame - f < 112) {
                continue;
            }
            if let Some(medic) = m.medic.and_then(|k| turn.ids.get(k)) {
                if let Some(a) = w
                    .actions(medic)
                    .find(|a| a["kind"] == "repair_vehicle" && a["target"] == u.id)
                {
                    out.push((243, Intent::Offered(a)));
                } else if w.frame % 64 < 16 && medic.pos.d(u.pos) > 4 {
                    if away_from_fire(turn, u.pos) {
                        out.push((213, Intent::Route(medic, u.pos, false)));
                    } else {
                        out.push((214, Intent::Route(u, medic.pos, false)));
                    }
                }
            } else if let Some(b) = w.bases.iter().find(|b| Some(b.pos) == m.station) {
                let d = b.pos.d(u.pos);
                if d > 36 {
                    if w.frame % 64 < 16 {
                        out.push((222, Intent::Route(u, b.pos, false)));
                    }
                } else if m.sent.is_none()
                    && w.surplus.is_some_and(|x| x >= 0)
                    && turn.map.visible(b.pos)
                    && w.units
                        .iter()
                        .all(|x| x.id == u.id || !vehicle(turn.book, *x) || x.pos.d(b.pos) > 16)
                {
                    out.push((239, Intent::Interact(u, "enter", *b)));
                }
            }
        }
    }
    fn quarantine<'a>(&self, turn: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let drone = turn
            .book
            .get(crate::knowledge::DRONE_CODE, "vehicle", 0, None);
        let w = turn.w;
        for (&id, d) in &self.risk {
            let Some(u) = turn.ids.get(id) else {
                continue;
            };
            if tasks.occupied.contains(&id) || d.hits < 2 || d.last.is_none_or(|t| w.frame - t > 64)
            {
                continue;
            }
            let s = turn.book.profile(u);
            let neighbors = w
                .units
                .iter()
                .filter(|v| v.id != u.id && vehicle(turn.book, **v) && u.pos.d(v.pos) < 36)
                .count();
            if neighbors == 0 {
                continue;
            }
            let hp = u.hp.unwrap_or(100);
            let lethal = (hp + 5).min(100) * s.full / 100;
            let no_support = !w.units.iter().any(|&o| medic(turn, o))
                && !w.bases.iter().any(|&o| turn.book.profile(o).repair);
            if hp <= 15
                && d.hits >= 3
                && neighbors >= 2
                && no_support
                && s.veteran == 0
                && !turn.book.has_role(u.code, UnitRole::Miner)
                && !s.explodes
            {
                for (&shooter, &a) in &turn.ids.units {
                    if shooter == id
                        || tasks.occupied.contains(&shooter)
                        || turn.book.has_role(a.code, UnitRole::Miner)
                    {
                        continue;
                    }
                    let profile = turn.book.profile(a);
                    let gun = profile.primary;
                    if gun.effect != Effect::Damage
                        || gun.sonic
                        || gun.base <= drone.suppression
                        || gun.suicide
                        || gun.radius > 0
                        || gun.damage(&s) < lethal
                        || point(a.pos).distance(point(u.pos)) > gun.range
                    {
                        continue;
                    }
                    if let Some(offer) = w
                        .actions(a)
                        .find(|a| a["kind"] == "force_attack" && a["target"] == u.id)
                    {
                        tasks.occupied.insert(shooter);
                        tasks.occupied.insert(id);
                        tasks.events.push("isolation_last_resort");
                        out.push((234, Intent::Offered(offer)));
                        break;
                    }
                }
            }
            if !tasks.occupied.contains(&id) && u.can("march") && w.frame % 64 < 16 {
                let safe = w
                    .actions(u)
                    .filter(|a| a["kind"] == "move")
                    .filter_map(|a| Some((a, Cell::at(a)?)))
                    .max_by_key(|(_, p)| {
                        w.units
                            .iter()
                            .filter(|v| v.id != u.id && vehicle(turn.book, **v))
                            .map(|v| p.d(v.pos))
                            .min()
                    });
                if let Some((a, _)) = safe {
                    tasks.occupied.insert(id);
                    tasks.events.push("isolate");
                    out.push((218, Intent::Offered(a)));
                }
            }
        }
    }

    fn special<'a>(&self, turn: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = turn.w;
        for (&k, &u) in &turn.ids.units {
            if tasks.occupied.contains(&k) {
                continue;
            }
            let s = turn.book.profile(u);
            if s.primary.effect == Effect::Parasite {
                continue;
            }
            if turn.policy.experimental_entry
                && u.can("recycle")
                && self.risk.get(&k).is_some_and(|d| d.hits >= 2)
                && u.hp.is_some_and(|v| v < 20)
                && !turn.book.has_role(u.code, UnitRole::Miner)
                && let Some(&b) = w.bases.iter().find(|&&o| {
                    turn.book.profile(o).grinder
                        && o.category == "building"
                        && turn.map.visible(o.pos)
                        && o.pos.d(u.pos) <= 16
                })
            {
                tasks.occupied.insert(k);
                out.push((226, Intent::Interact(u, "recycle", b)));
            }
        }
        for &a in &w.offers {
            if a["kind"] == "detonate"
                && let Some(t) = turn.intel.by_id(text(a, "target"))
                && t.enemy
                && turn.w.units.iter().all(|o| o.pos.d(t.center()) > 16)
            {
                out.push((239, Intent::Offered(a)));
            }
        }
    }
    pub fn plan<'a>(&mut self, turn: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        self.observe(turn, tasks);
        self.crew.observe(turn, tasks);
        if turn.policy.knobs.on("field-repair") {
            self.field_plan(turn, tasks, out);
        } else {
            self.field = None;
        }
        self.rides(turn, tasks, out);
        self.crew.plan(turn, tasks, out);
        if turn.policy.knobs.on("depot-repair") {
            self.depot(turn, tasks, out);
        } else {
            self.bay.clear();
        }
        self.service(turn, tasks, out);
        self.quarantine(turn, tasks, out);
        self.cover
            .plan(turn, &self.risk.keys().copied().collect(), tasks, out);
        self.special(turn, tasks, out);
    }
    pub fn submitted(&mut self, turn: &Turn, orders: &[String]) {
        self.cover.submitted(turn, orders);
        if let Some(m) = &mut self.field {
            m.submitted(turn, orders);
        }
        self.crew.submitted(turn, orders);
        let w = turn.w;
        for (&id, m) in &mut self.rides {
            if let Some(r) = turn.ids.get(m.rider)
                && let Some(car) = turn.ids.get(id)
                && w.actions(r).any(|a| {
                    a["kind"] == "board"
                        && a["target"] == car.id
                        && orders.iter().any(|k| a["id"] == *k)
                })
            {
                m.sent = Some(w.frame);
            }
            if let Some(u) = turn.ids.get(id)
                && w.actions(u)
                    .any(|a| a["kind"] == "unload" && orders.iter().any(|k| a["id"] == *k))
            {
                m.unload = Some(w.frame);
            }
            if m.loaded && m.sent.is_some_and(|f| w.frame - f < 224) {
                m.until = w.frame + 2600;
            }
        }
        for (&id, m) in &mut self.healing {
            let Some(u) = turn.ids.get(id) else {
                continue;
            };
            if let Some(medic) = m.medic.and_then(|k| turn.ids.get(k)) {
                if w.actions(medic).any(|a| {
                    a["kind"] == "repair_vehicle"
                        && a["target"] == u.id
                        && orders.iter().any(|s| a["id"] == *s)
                }) {
                    m.sent = Some(w.frame);
                }
            } else if orders.iter().any(|o| {
                o.starts_with("r:")
                    && o.split(':').nth(2) == Some("enter")
                    && o.split(':').nth(3) == Some(u.id)
            }) {
                m.sent = Some(w.frame);
            }
        }
        for &u in &w.units {
            if !turn.book.has_role(u.code, UnitRole::Spy) {
                continue;
            }
            for a in w
                .actions(u)
                .filter(|a| a["kind"] == "infiltrate" && orders.iter().any(|s| a["id"] == *s))
            {
                if let Some(t) = w.targets.get(text(a, "target")) {
                    let kind = turn.book.kind(t.code);
                    let category = if kind == Kind::Barracks {
                        "infantry"
                    } else if kind == Kind::Factory {
                        "vehicle"
                    } else {
                        continue;
                    };
                    self.last_spy = Some((w.frame, category));
                }
            }
        }
    }
}
