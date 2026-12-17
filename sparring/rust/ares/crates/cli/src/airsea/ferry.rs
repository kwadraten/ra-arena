//! Multi-hovercraft coordinated amphibious ferry (LCRF / SAPC / YHVR).
//! Boarding uses offered `board` actions after stopping the transport;
//! unloading only issues offered `unload` actions once beached on dry land/shore.
use super::{FERRY_ARMOR, FERRY_SUPPORT, TRANSPORT, water};
use crate::{
    combat::{Activity, Turn},
    economy::{SCOUT, TANK},
    execute::{Intent, Plan},
    rules::{Kind, Stats},
    world::{Cell, Object, text},
};
use ares_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Staging,
    Boarding,
    WaitingConvoy,
    Crossing,
    Beaching,
    Unloading,
    Returning,
}

struct Boarding {
    rider: Actor,
    code: String,
    size: i32,
    last_pos: Cell,
    sent: Option<u32>,
    started: u32,
}

struct Boat {
    phase: Phase,
    passengers: Vec<String>,
    used_size: i32,
    boarding: Option<Boarding>,
    home_shore: Cell,
    target_beach: Cell,
    since: u32,
    last_order: Option<u32>,
    unload_sent: Option<u32>,
    failed_riders: BTreeSet<Actor>,
}

#[derive(Default)]
pub(super) struct Ferry {
    boats: BTreeMap<Actor, Boat>,
    cool: BTreeMap<Actor, u32>,
}

pub(super) fn is_transport(u: Object, s: Stats) -> bool {
    s.naval
        && s.amphibious
        && s.seats > 0
        && !s.building
        && (TRANSPORT.contains(&u.code) || u.category == "naval")
}

fn dry_beach(t: &Turn, p: Cell) -> bool {
    t.map.in_playfield(p)
        && !water(t.map, p)
        && t.map.surface(p).is_some_and(|(flags, _, land)| {
            flags & (4 | 8 | 16 | 32) == 0
                && land.is_none_or(|k| matches!(k, 0 | 1 | 5 | 6 | 7 | 9))
        })
        && (!t.map.visible(p) || t.map.walk(p))
}

fn adjacent_water(t: &Turn, land: Cell) -> Option<Cell> {
    for (ox, oy) in [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (-1, -1),
        (1, -1),
        (-1, 1),
    ] {
        let w = Cell(land.0 + ox, land.1 + oy);
        if t.map.in_playfield(w) && water(t.map, w) {
            return Some(w);
        }
    }
    None
}

fn find_home_shore(t: &Turn, near: Cell) -> Option<Cell> {
    let mut best: Option<(i32, Cell)> = None;
    for dy in -14..=14 {
        for dx in -14..=14 {
            let c = Cell(near.0 + dx, near.1 + dy);
            if !dry_beach(t, c) || adjacent_water(t, c).is_none() {
                continue;
            }
            if t.intel
                .targets
                .iter()
                .any(|e| e.enemy && e.danger > 0 && e.center().d(c) <= 100)
            {
                continue;
            }
            let score = c.d(t.w.home);
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, c));
            }
        }
    }
    best.map(|x| x.1)
}

fn find_target_beach(t: &Turn, boat_pos: Cell) -> Option<Cell> {
    let mut best: Option<(i32, Cell)> = None;
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && !e.stats.naval && !e.stats.air)
        .take(32)
    {
        let goal = e.center();
        for dy in -12..=12 {
            for dx in -12..=12 {
                let c = Cell(goal.0 + dx, goal.1 + dy);
                if !dry_beach(t, c) || adjacent_water(t, c).is_none() {
                    continue;
                }
                let threat: i32 = t
                    .intel
                    .targets
                    .iter()
                    .filter(|x| {
                        x.enemy
                            && x.stats.building
                            && x.stats.primary.base > 0
                            && x.center().d(c) <= 100
                    })
                    .count() as i32;
                let score = c.d(goal) + threat * 120 + c.d(boat_pos) / 8;
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, c));
                }
            }
        }
    }
    best.map(|x| x.1)
}

fn cargo_priority(t: &Turn, u: Object, s: Stats) -> Option<i32> {
    if s.building
        || s.air
        || s.aircraft
        || s.naval
        || s.engineer
        || s.spy
        || t.book.has_role(u.code, crate::rules::Role::Miner)
        || SCOUT.contains(&u.code)
        || t.book.kind(u.code) == Kind::ConYard
        || s.speed <= 0
    {
        return None;
    }
    let facts = t.book.facts(u.code);
    if TANK.contains(&u.code) || facts.is_crew_carrier || FERRY_ARMOR.contains(&u.code) {
        Some(100)
    } else if FERRY_SUPPORT.contains(&u.code) {
        Some(85)
    } else if u.category == "infantry" && s.primary.base > 0 {
        Some(65)
    } else {
        None
    }
}

impl Ferry {
    pub(super) fn observe(&mut self, t: &Turn, tasks: &mut Activity) {
        let now = t.w.frame;
        self.cool
            .retain(|id, until| now < *until && t.ids.get(*id).is_some());
        let cool = &mut self.cool;
        self.boats.retain(|&id, boat| {
            let Some(u) = t.ids.get(id) else {
                tasks.interrupted += 1;
                return false;
            };
            let has_unload = t.w.actions(u).any(|a| a["kind"] == "unload");
            if let Some(b) = &mut boat.boarding {
                if let Some(ro) = t.ids.get(b.rider) {
                    b.last_pos = ro.pos;
                    if now.saturating_sub(b.started) >= 256 {
                        boat.failed_riders.insert(b.rider);
                        boat.boarding = None;
                        tasks.interrupted += 1;
                        tasks.events.push("ferry_board_timeout");
                    }
                } else if b.sent.is_some_and(|f| now.saturating_sub(f) <= 224)
                    && (has_unload || b.last_pos.d(u.pos) <= 49)
                {
                    boat.passengers.push(b.code.clone());
                    boat.used_size += b.size.max(1);
                    boat.boarding = None;
                    tasks.verified += 1;
                    tasks.events.push("ferry_boarded");
                } else {
                    boat.boarding = None;
                    tasks.interrupted += 1;
                }
            }
            if boat.phase == Phase::Unloading
                && boat.unload_sent.is_some_and(|f| now > f)
                && !has_unload
            {
                boat.passengers.clear();
                boat.used_size = 0;
                boat.unload_sent = None;
                boat.phase = Phase::Returning;
                boat.since = now;
                tasks.verified += 1;
                tasks.events.push("ferry_unloaded");
            }
            if matches!(boat.phase, Phase::Crossing | Phase::Beaching)
                && now.saturating_sub(boat.since) >= 1600
            {
                boat.phase = Phase::Returning;
                boat.since = now;
                tasks.interrupted += 1;
                tasks.events.push("ferry_timeout");
            }
            if u.hp.is_some_and(|hp| hp <= 35)
                && matches!(
                    boat.phase,
                    Phase::Staging | Phase::Boarding | Phase::WaitingConvoy
                )
            {
                boat.boarding = None;
                if boat.passengers.is_empty() {
                    cool.insert(id, now + 240);
                    return false;
                }
                boat.phase = Phase::Unloading;
                boat.since = now;
            }
            true
        });
    }

    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        island: bool,
        cut_off: bool,
    ) {
        if !t.policy.knobs.on("amphibious") {
            self.boats.clear();
            self.cool.clear();
            return;
        }
        self.observe(t, tasks);
        let active_need = island || cut_off;
        if !active_need && self.boats.values().all(|b| b.passengers.is_empty()) {
            self.boats.clear();
            return;
        }

        let w = t.w;
        let now = w.frame;
        let mut claimed_riders: BTreeSet<Actor> = self
            .boats
            .values()
            .filter_map(|b| b.boarding.as_ref().map(|x| x.rider))
            .collect();

        if active_need {
            for (&id, &u) in &t.ids.units {
                if self.boats.contains_key(&id)
                    || self.cool.contains_key(&id)
                    || tasks.occupied.contains(&id)
                    || u.hp.is_some_and(|hp| hp <= 35)
                {
                    continue;
                }
                let s = t.book.profile(u);
                if !is_transport(u, s) {
                    continue;
                }
                let Some(home_shore) =
                    find_home_shore(t, u.pos).or_else(|| find_home_shore(t, w.home))
                else {
                    continue;
                };
                let target_beach = find_target_beach(t, u.pos).unwrap_or(home_shore);
                self.boats.insert(
                    id,
                    Boat {
                        phase: Phase::Staging,
                        passengers: Vec::new(),
                        used_size: 0,
                        boarding: None,
                        home_shore,
                        target_beach,
                        since: now,
                        last_order: None,
                        unload_sent: None,
                        failed_riders: BTreeSet::new(),
                    },
                );
                tasks.events.push("ferry_claim");
            }
        }

        // Check convoy readiness across all tracked boats.
        let total_loaded: usize = self.boats.values().map(|b| b.passengers.len()).sum();
        let any_still_boarding = self
            .boats
            .values()
            .any(|b| matches!(b.phase, Phase::Staging | Phase::Boarding));
        let launch_convoy = self.boats.values().any(|b| {
            b.phase == Phase::WaitingConvoy
                && (!any_still_boarding || total_loaded >= 4 || now.saturating_sub(b.since) >= 480)
        });

        let mut boat_ids: Vec<Actor> = self.boats.keys().copied().collect();
        boat_ids.sort_unstable();
        for id in boat_ids {
            let Some(u) = t.ids.get(id) else {
                continue;
            };
            let s = t.book.profile(u);
            tasks.occupied.insert(id);
            let Some(boat) = self.boats.get_mut(&id) else {
                continue;
            };
            if let Some(beach) = find_target_beach(t, u.pos)
                && matches!(
                    boat.phase,
                    Phase::Staging | Phase::Boarding | Phase::WaitingConvoy
                )
            {
                boat.target_beach = beach;
            }
            match boat.phase {
                Phase::Staging => {
                    let stage_pt = adjacent_water(t, boat.home_shore).unwrap_or(boat.home_shore);
                    if u.pos.d(boat.home_shore) <= 9 {
                        if u.can("stop") {
                            out.push((225, Intent::Stance(u, "stop")));
                        }
                        boat.phase = Phase::Boarding;
                        boat.since = now;
                    } else if boat.last_order.is_none_or(|f| now.saturating_sub(f) >= 64)
                        && u.can("march")
                    {
                        boat.last_order = Some(now);
                        out.push((220, Intent::Route(u, stage_pt, false)));
                    }
                }
                Phase::Boarding => {
                    if boat.boarding.is_none() {
                        let remaining = s.seats - boat.used_size;
                        let pick = if remaining > 0 {
                            t.ids
                                .units
                                .iter()
                                .filter_map(|(&rid, &rider)| {
                                    if rid == id
                                        || claimed_riders.contains(&rid)
                                        || tasks.occupied.contains(&rid)
                                        || tasks.riders.contains_key(&rid)
                                        || boat.failed_riders.contains(&rid)
                                        || t.book.has_role(rider.code, crate::rules::Role::Engineer)
                                        || rider.pos.d(u.pos) > 400
                                    {
                                        return None;
                                    }
                                    let rs = t.book.profile(rider);
                                    if !s.may_board(&rs) || rs.size > remaining {
                                        return None;
                                    }
                                    let prio = cargo_priority(t, rider, rs)?;
                                    let offer = w
                                        .actions(rider)
                                        .any(|a| a["kind"] == "board" && a["target"] == u.id);
                                    if !offer && !rider.can("march") {
                                        return None;
                                    }
                                    Some((
                                        prio * 16 - rider.pos.d(u.pos)
                                            + if offer { 300 } else { 0 },
                                        rid,
                                        rider,
                                        rs.size.max(1),
                                    ))
                                })
                                .max_by_key(|x| x.0)
                        } else {
                            None
                        };
                        if let Some((_, rid, rider, size)) = pick {
                            claimed_riders.insert(rid);
                            tasks.occupied.insert(rid);
                            boat.boarding = Some(Boarding {
                                rider: rid,
                                code: rider.code.to_owned(),
                                size,
                                last_pos: rider.pos,
                                sent: None,
                                started: now,
                            });
                        } else if !boat.passengers.is_empty() {
                            boat.phase = Phase::WaitingConvoy;
                            boat.since = now;
                        }
                    }
                    if let Some(b) = &mut boat.boarding
                        && let Some(rider) = t.ids.get(b.rider)
                    {
                        tasks.occupied.insert(b.rider);
                        if b.sent.is_some_and(|f| now.saturating_sub(f) < 64) {
                            continue;
                        }
                        if let Some(a) = w
                            .actions(rider)
                            .find(|a| a["kind"] == "board" && a["target"] == u.id)
                        {
                            out.push((234, Intent::Offered(a)));
                        } else if now.saturating_sub(b.started) % 64 < 16 {
                            if u.can("stop") {
                                out.push((225, Intent::Stance(u, "stop")));
                            }
                            if u.pos.d(rider.pos) > 1 && rider.can("march") {
                                out.push((228, Intent::Route(rider, u.pos, false)));
                            }
                        }
                    }
                }
                Phase::WaitingConvoy => {
                    if launch_convoy || boat.used_size >= s.seats {
                        boat.phase = Phase::Crossing;
                        boat.since = now;
                        tasks.events.push("ferry_launch");
                        let approach =
                            adjacent_water(t, boat.target_beach).unwrap_or(boat.target_beach);
                        if u.can("march") {
                            boat.last_order = Some(now);
                            out.push((226, Intent::Route(u, approach, false)));
                        } else {
                            boat.last_order = None;
                        }
                    }
                }
                Phase::Crossing => {
                    let approach =
                        adjacent_water(t, boat.target_beach).unwrap_or(boat.target_beach);
                    if u.pos.d(boat.target_beach) <= 9 {
                        boat.phase = Phase::Beaching;
                        boat.since = now;
                        if let Some(a) = w.actions(u).find(|a| a["kind"] == "unload") {
                            boat.phase = Phase::Unloading;
                            out.push((240, Intent::Offered(a)));
                        } else if water(t.map, u.pos) && u.can("march") {
                            boat.last_order = Some(now);
                            out.push((228, Intent::Route(u, boat.target_beach, false)));
                        } else {
                            boat.last_order = None;
                        }
                    } else if boat.last_order.is_none_or(|f| now.saturating_sub(f) >= 64)
                        && u.can("march")
                    {
                        boat.last_order = Some(now);
                        out.push((226, Intent::Route(u, approach, false)));
                    }
                }
                Phase::Beaching => {
                    if let Some(a) = w.actions(u).find(|a| a["kind"] == "unload") {
                        boat.phase = Phase::Unloading;
                        boat.since = now;
                        out.push((240, Intent::Offered(a)));
                    } else if !water(t.map, u.pos) {
                        boat.phase = Phase::Unloading;
                        boat.since = now;
                    } else if boat.last_order.is_none_or(|f| now.saturating_sub(f) >= 48)
                        && u.can("march")
                    {
                        boat.last_order = Some(now);
                        out.push((228, Intent::Route(u, boat.target_beach, false)));
                    }
                }
                Phase::Unloading => {
                    if let Some(a) = w.actions(u).find(|a| a["kind"] == "unload") {
                        if boat.unload_sent.is_none_or(|f| now.saturating_sub(f) >= 32) {
                            out.push((240, Intent::Offered(a)));
                        }
                    } else if boat.passengers.is_empty() || now.saturating_sub(boat.since) >= 128 {
                        boat.passengers.clear();
                        boat.used_size = 0;
                        boat.phase = Phase::Returning;
                        boat.since = now;
                    }
                }
                Phase::Returning => {
                    let home_water = adjacent_water(t, boat.home_shore).unwrap_or(boat.home_shore);
                    if u.pos.d(boat.home_shore) <= 9 {
                        boat.phase = Phase::Staging;
                        boat.since = now;
                        boat.last_order = None;
                    } else if boat.last_order.is_none_or(|f| now.saturating_sub(f) >= 64)
                        && u.can("march")
                    {
                        boat.last_order = Some(now);
                        out.push((218, Intent::Route(u, home_water, false)));
                    }
                }
            }
        }
    }

    pub(super) fn submitted(&mut self, t: &Turn, orders: &[String]) {
        let w = t.w;
        for (&id, boat) in &mut self.boats {
            let Some(u) = t.ids.get(id) else {
                continue;
            };
            if w.actions(u)
                .any(|a| a["kind"] == "unload" && orders.iter().any(|k| text(a, "id") == *k))
            {
                boat.unload_sent = Some(w.frame);
            }
            if let Some(b) = &mut boat.boarding
                && let Some(r) = t.ids.get(b.rider)
                && w.actions(r).any(|a| {
                    a["kind"] == "board"
                        && a["target"] == u.id
                        && orders.iter().any(|k| text(a, "id") == *k)
                })
            {
                b.sent = Some(w.frame);
            }
        }
    }
}
