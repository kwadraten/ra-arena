//! Multi-hovercraft and air-transport coordinated amphibious ferry (LCRF / SAPC / YHVR / SHAD).
//! Boarding uses offered `board` actions after stopping the transport;
//! unloading only issues offered `unload` actions once beached on dry land/shore or over a drop zone.
use super::{AIR_TRANSPORT, FERRY_ARMOR, FERRY_SUPPORT, TRANSPORT, water};
use crate::{
    combat::{Activity, Turn},
    economy::{SCOUT, TANK},
    execute::{Intent, Plan},
    rules::{Kind, Stats},
    world::{Cell, Object, text},
};
use buro_tasks::Actor;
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

/// Both pilots look for the same offered action after arbitration.
/// The actors are stable tracks. Aliases are read only from this view.
#[derive(Clone, Copy)]
pub(super) enum PassengerOrder {
    Board { boat: Actor, rider: Actor },
    Unload(Actor),
}
impl PassengerOrder {
    pub(super) fn sent(self, t: &Turn, orders: &[String]) -> bool {
        let dispatched = |a: &serde_json::Value| orders.iter().any(|v| v == text(a, "id"));
        match self {
            Self::Board { boat, rider } => {
                let (Some(b), Some(r)) = (t.ids.get(boat), t.ids.get(rider)) else {
                    return false;
                };
                t.w.actions(r)
                    .any(|a| a["kind"] == "board" && a["target"] == b.id && dispatched(a))
            }
            Self::Unload(boat) => t.ids.get(boat).is_some_and(|b| {
                t.w.actions(b)
                    .any(|a| a["kind"] == "unload" && dispatched(a))
            }),
        }
    }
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
    /// Frame when the last destination was visible.
    charted: u32,
    since: u32,
    last_order: Option<u32>,
    unload_sent: Option<u32>,
    failed_riders: BTreeSet<Actor>,
}

impl Boat {
    fn at_home(&self, u: Object, air: bool) -> bool {
        u.pos.d(self.home_shore) <= if air { 25 } else { 9 }
    }
}

#[derive(Default)]
pub(super) struct Ferry {
    boats: BTreeMap<Actor, Boat>,
    cool: BTreeMap<Actor, u32>,
}

pub(super) fn is_air_transport(u: Object, s: Stats) -> bool {
    (s.air || s.aircraft) && s.seats > 0 && !s.building && AIR_TRANSPORT.contains(&u.code)
}

fn is_transport(t: &Turn, u: Object, s: Stats) -> bool {
    (t.policy.maritime() && is_air_transport(u, s))
        || (s.naval
            && s.amphibious
            && s.seats > 0
            && !s.building
            && (TRANSPORT.contains(&u.code) || u.category == "naval"))
}

/// The first rider may be on his way with no target alias in the view.
/// A missing manifest is not an empty boat.
pub(super) fn empty(t: &Turn, boat: Object) -> bool {
    free_except(t, boat, None)
}

/// A pilot may continue to help its own confirmed rider, but may
/// never pull the ship out from under a different boarding party.
pub(super) fn free_except(t: &Turn, boat: Object, rider: Option<&str>) -> bool {
    boat.occupants() == Some(0)
        && !t.w.loaded(boat)
        && !t.w.units.iter().any(|r| {
            Some(r.id) != rider
                && text(r.raw, "mission") == "Enter"
                && (text(r.raw, "target") == boat.id || r.pos.d(boat.pos) <= 8 * 8)
        })
}

/// Evidence that last turn's ferry is still free for a fresh passenger.
pub(super) fn ready<'a>(
    t: &Turn<'_, 'a>,
    id: Actor,
    tasks: &Activity,
    out: &Plan,
) -> Option<Object<'a>> {
    let u = t.ids.get(id)?;
    (t.ids.previous.get(&id).is_some_and(|(p, ..)| *p == u.pos)
        && super::available(id, u, tasks, out)
        && u.can("march")
        && u.raw["moving"] != true
        && u.hp.is_none_or(|hp| hp > 35)
        && empty(t, u))
    .then_some(u)
}

fn find_oil_target(t: &Turn, from: Cell) -> Option<Cell> {
    if !t.policy.maritime() {
        return None;
    }
    t.w.targets
        .values()
        .filter(|e| !t.w.enemy(e.id) && t.book.kind(e.code) == Kind::Oil)
        .filter(|e| !t.map.land_reachable(e.pos) || e.pos.d(t.w.home) > 625)
        .map(|e| e.pos)
        .min_by_key(|p| (p.d(from), p.0, p.1))
}

fn find_air_recon_point(t: &Turn, from: Cell, visited: &BTreeSet<(i32, i32)>) -> Option<Cell> {
    super::explored_air_frontiers(t, from, visited)
        .into_iter()
        .next()
}

fn find_beach_near(t: &Turn, goal: Cell, boat_pos: Cell) -> Option<Cell> {
    let mut best: Option<(i32, Cell)> = None;
    for dy in -14..=14 {
        for dx in -14..=14 {
            let c = Cell(goal.0 + dx, goal.1 + dy);
            if !dry_beach(t, c) || adjacent_water(t, c).is_none() {
                continue;
            }
            let score = c.d(goal) + c.d(boat_pos) / 16;
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, c));
            }
        }
    }
    best.map(|x| x.1)
}

fn find_drop_near(t: &Turn, goal: Cell) -> Option<Cell> {
    let mut best: Option<(i32, Cell)> = None;
    for dy in -4..=4 {
        for dx in -4..=4 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let c = Cell(goal.0 + dx, goal.1 + dy);
            if dry_beach(t, c) {
                let d = c.d(goal);
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, c));
                }
            }
        }
    }
    best.map(|x| x.1)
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

/// A surveyed stretch of the home shore on the line of an approaching
/// transport. Unlike a rendezvous it need not be safe from the enemy.
/// Missing coastline data leaves the ordinary defence plan in charge.
pub(crate) fn entry_beach(t: &Turn, boat: Cell) -> Option<Cell> {
    let home = t.w.home;
    let (dx, dy) = (boat.0 - home.0, boat.1 - home.1);
    let span = dx.abs().max(dy.abs());
    let mut best = None;
    for i in 1..=span.min(14) {
        let x = home.0 + dx * i / span;
        let y = home.1 + dy * i / span;
        for side in -3_i32..=3 {
            let cell = if dx.abs() >= dy.abs() {
                Cell(x, y + side)
            } else {
                Cell(x + side, y)
            };
            if cell.d(boat) >= home.d(boat)
                || !dry_beach(t, cell)
                || !t.map.land_reachable(cell)
                || t.map.obstruction(cell)
                || adjacent_water(t, cell).is_none()
            {
                continue;
            }
            let key = (side.abs(), cell.d(boat), cell);
            best = Some(best.map_or(key, |old| key.min(old)));
        }
    }
    best.map(|(_, _, cell)| cell)
}

pub(super) fn find_home_shore(t: &Turn, near: Cell) -> Option<Cell> {
    find_free_shore(t, near, |_| false)
}

/// The same without the cells that somebody else holds.
pub(super) fn find_free_shore(t: &Turn, near: Cell, taken: impl Fn(Cell) -> bool) -> Option<Cell> {
    find_meeting(t, near, taken, |_| false)
}

/// An amphibious ferry may also collect its passengers inland, but
/// only on a cell they can walk to. Prefer every safe beach over that
/// fallback. The same search excludes danger and occupied cells.
pub(super) fn find_meeting(
    t: &Turn,
    near: Cell,
    taken: impl Fn(Cell) -> bool,
    inland: impl Fn(Cell) -> bool,
) -> Option<Cell> {
    let mut best: Option<((bool, i32), Cell)> = None;
    for dy in -14..=14 {
        for dx in -14..=14 {
            let c = Cell(near.0 + dx, near.1 + dy);
            if !dry_beach(t, c) {
                continue;
            }
            let behind = adjacent_water(t, c).is_none();
            if behind && !inland(c) || taken(c) {
                continue;
            }
            if t.intel
                .targets
                .iter()
                .any(|e| e.enemy && e.danger > 0 && e.center().d(c) <= 100)
            {
                continue;
            }
            let score = (behind, c.d(t.w.home));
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
        .filter(|e| {
            let g = e.center();
            !t.policy.maritime() || (!t.map.land_reachable(g) && g.d(t.w.home) > 25 * 25)
        })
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

fn cargo_priority(t: &Turn, u: Object, s: Stats, for_oil: bool, air_only: bool) -> Option<i32> {
    if s.building
        || s.air
        || s.aircraft
        || s.naval
        || s.spy
        || t.book.has_role(u.code, crate::rules::Role::Miner)
        || SCOUT.contains(&u.code)
        || t.book.kind(u.code) == Kind::ConYard
        || s.speed <= 0
    {
        return None;
    }
    if air_only && u.category != "infantry" {
        return None;
    }
    if s.engineer {
        return for_oil.then_some(140);
    }
    if air_only && for_oil && t.w.count_codes(t.book.codes_of_kind(Kind::Oil)) < 2 {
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
    pub(super) fn oil_lift(&self, t: &Turn, tasks: &Activity, out: &Plan) -> Option<Cell> {
        use crate::campaign::island::assault;
        if self.boats.is_empty()
            || !t.policy.knobs.on("amphibious")
            || assault::home_claims(t)
            || assault::mission(t).is_some()
        {
            return None;
        }
        self.boats.iter().find_map(|(&id, boat)| {
            if boat.phase != Phase::Boarding
                || boat.boarding.is_some()
                || !boat.passengers.is_empty()
            {
                return None;
            }
            let u = ready(t, id, tasks, out)?;
            let s = t.book.profile(u);
            let air = is_air_transport(u, s);
            if !is_transport(t, u, s)
                || !boat.at_home(u, air)
                || !air && !t.map.land_reachable(boat.home_shore)
            {
                return None;
            }
            let goal = find_oil_target(t, u.pos)?;
            (air || find_beach_near(t, goal, u.pos).is_some()).then_some(goal)
        })
    }

    fn observe(
        &mut self,
        t: &Turn,
        tasks: &mut Activity,
        out: &Plan,
        screen: &super::beach::Screen,
    ) {
        let now = t.w.frame;
        self.cool
            .retain(|id, until| now < *until && t.ids.get(*id).is_some());
        let cool = &mut self.cool;
        self.boats.retain(|&id, boat| {
            let Some(u) = t
                .ids
                .get(id)
                .filter(|&u| super::available(id, u, tasks, out))
            else {
                tasks.interrupted += 1;
                return false;
            };
            let has_unload = t.w.loaded(u);
            if let Some(b) = &mut boat.boarding {
                if let Some(ro) = t.ids.get(b.rider) {
                    b.last_pos = ro.pos;
                    if !screen.passenger(b.rider, ro, tasks, out) {
                        // It is still visible and another job took it. Only
                        // failure to board should put a rider on the blacklist.
                        boat.boarding = None;
                        tasks.interrupted += 1;
                        tasks.events.push("ferry_rider_released");
                    } else if now.saturating_sub(b.started)
                        >= if t.policy.maritime() { 384 } else { 256 }
                    {
                        boat.failed_riders.insert(b.rider);
                        boat.boarding = None;
                        tasks.interrupted += 1;
                        tasks.events.push("ferry_board_timeout");
                    }
                } else if b.sent.is_some_and(|f| now.saturating_sub(f) <= 224)
                    && match u.occupants() {
                        _ if !t.policy.maritime() || is_air_transport(u, t.book.profile(u)) => {
                            has_unload || b.last_pos.d(u.pos) <= 49
                        }
                        Some(n) => {
                            n as usize == boat.passengers.len() + 1
                                && t.ids.previous.contains_key(&id)
                                && b.last_pos.d(u.pos) <= 49
                        }
                        None => {
                            u.raw["occupants"].is_null()
                                && (has_unload || b.last_pos.d(u.pos) <= 49)
                        }
                    }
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
            // A cancelled crossing still belongs to its pilot until the
            // manifest confirms the unload. Losing a menu is not a receipt.
            if (boat.phase == Phase::Unloading || u.occupants() == Some(0))
                && boat.unload_sent.is_some_and(|f| {
                    let elapsed = now.saturating_sub(f);
                    if is_air_transport(u, t.book.profile(u)) {
                        let landed_near = t.w.units.iter().any(|r| {
                            r.id != u.id
                                && r.pos.d(u.pos) <= 25
                                && boat.passengers.iter().any(|c| c == r.code)
                        });
                        (landed_near && elapsed >= 16) || elapsed >= 144
                    } else {
                        now > f
                    }
                })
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
        crossing: bool,
        visited: &BTreeSet<(i32, i32)>,
        screen: &super::beach::Screen,
    ) {
        if !t.policy.knobs.on("amphibious") {
            self.boats.clear();
            self.cool.clear();
            return;
        }
        self.observe(t, tasks, out, screen);
        let mw = t.policy.megawealth();
        let oil_goal = find_oil_target(t, t.w.home);
        let active_need = crossing || oil_goal.is_some() || mw;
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
                    || !super::available(id, u, tasks, out)
                    || u.hp.is_some_and(|hp| hp <= 35)
                {
                    continue;
                }
                let s = t.book.profile(u);
                if !is_transport(t, u, s) {
                    continue;
                }
                let air = is_air_transport(u, s);
                let sea = t.policy.maritime() && !air;
                let destination = if air {
                    oil_goal
                        .and_then(|g| find_drop_near(t, g))
                        .or_else(|| find_target_beach(t, u.pos))
                        .or(oil_goal)
                } else {
                    oil_goal
                        .and_then(|g| find_beach_near(t, g, u.pos))
                        .or_else(|| find_target_beach(t, u.pos))
                };
                // A maritime convoy cannot launch for its own rendezvous.
                // Do not take a crew (or somebody else's loaded ferry) for
                // that placeholder, or scan for an unused berth every turn.
                if sea
                    && (destination.is_none()
                        || w.loaded(u)
                        || u.occupants().is_some() && !empty(t, u))
                {
                    continue;
                }
                let Some(home_shore) = (if air {
                    Some(w.home)
                } else {
                    find_home_shore(t, u.pos).or_else(|| find_home_shore(t, w.home))
                }) else {
                    continue;
                };
                let target_beach = destination.unwrap_or(home_shore);
                if sea && target_beach == home_shore {
                    continue;
                }
                self.boats.insert(
                    id,
                    Boat {
                        phase: Phase::Staging,
                        passengers: Vec::new(),
                        used_size: 0,
                        boarding: None,
                        home_shore,
                        target_beach,
                        charted: now,
                        since: now,
                        last_order: None,
                        unload_sent: None,
                        failed_riders: BTreeSet::new(),
                    },
                );
                tasks.events.push(if air {
                    "air_ferry_claim"
                } else {
                    "ferry_claim"
                });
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
            let air = is_air_transport(u, s);
            let Some(boat) = self.boats.get_mut(&id) else {
                continue;
            };
            let has_eng = boat
                .passengers
                .iter()
                .any(|c| t.book.has_role(c, crate::rules::Role::Engineer));
            let boat_oil = find_oil_target(t, u.pos);
            let real_dest = if has_eng {
                if air {
                    boat_oil.and_then(|g| find_drop_near(t, g)).or(boat_oil)
                } else {
                    boat_oil.and_then(|g| find_beach_near(t, g, u.pos))
                }
            } else if air && boat_oil.is_some() {
                boat_oil
                    .and_then(|g| find_drop_near(t, g))
                    .or(boat_oil)
                    .or_else(|| find_target_beach(t, u.pos))
            } else {
                find_target_beach(t, u.pos).or_else(|| {
                    boat_oil.and_then(|g| {
                        if air {
                            find_drop_near(t, g).or(Some(g))
                        } else {
                            find_beach_near(t, g, u.pos)
                        }
                    })
                })
            };
            let is_recon_only = air && real_dest.is_none();
            let sea = t.policy.maritime() && !air;
            let staging = matches!(
                boat.phase,
                Phase::Staging | Phase::Boarding | Phase::WaitingConvoy
            );
            let real_dest = real_dest.filter(|p| !sea || *p != boat.home_shore);
            if sea
                && staging
                && !has_eng
                && !boat
                    .boarding
                    .as_ref()
                    .is_some_and(|b| t.book.has_role(&b.code, crate::rules::Role::Engineer))
                && (real_dest.is_none() || boat.unload_sent.is_some())
            {
                // Do not repeat Enter into fog. Allow a sent rider to
                // arrive, or the usual owner/timeout checks to release him.
                if boat.boarding.as_ref().is_some_and(|b| b.sent.is_none()) {
                    boat.boarding = None;
                }
                // One move interval tolerates a brief loss of sight.
                if now.saturating_sub(boat.charted) >= 64 && boat.boarding.is_none() {
                    if boat.passengers.is_empty() {
                        self.boats.remove(&id);
                        continue;
                    }
                    if boat.at_home(u, false)
                        && t.ids.previous.contains_key(&id)
                        && t.map.land_reachable(u.pos)
                        && u.occupants() == Some(boat.passengers.len() as i32)
                        && boat.unload_sent.is_none_or(|f| now.saturating_sub(f) >= 32)
                        && let Some(a) = w.actions(u).find(|a| a["kind"] == "unload")
                    {
                        out.push((240, Intent::Offered(a)));
                    }
                }
                tasks.occupied.insert(id);
                continue;
            }
            tasks.occupied.insert(id);
            if let Some(beach) = real_dest
                && (staging || t.policy.maritime() && boat.phase == Phase::Crossing)
            {
                boat.target_beach = beach;
                boat.charted = now;
            }
            match boat.phase {
                Phase::Staging => {
                    let stage_pt = if air {
                        boat.home_shore
                    } else {
                        adjacent_water(t, boat.home_shore).unwrap_or(boat.home_shore)
                    };
                    if boat.at_home(u, air) {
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
                    if has_eng && boat.boarding.is_none() {
                        boat.phase = Phase::WaitingConvoy;
                        boat.since = now;
                    } else if boat.boarding.is_none() {
                        let remaining = s.seats - boat.used_size;
                        let own_oils = w.count_codes(t.book.codes_of_kind(Kind::Oil));
                        let for_oil = boat_oil.is_some() || (mw && own_oils < 6);
                        let pick = if remaining > 0 {
                            t.ids
                                .units
                                .iter()
                                .filter_map(|(&rid, &rider)| {
                                    if rid == id
                                        || claimed_riders.contains(&rid)
                                        || screen.cover.holds(rid)
                                        || !screen.passenger(rid, rider, tasks, out)
                                        || boat.failed_riders.contains(&rid)
                                        || (!for_oil
                                            && t.book
                                                .has_role(rider.code, crate::rules::Role::Engineer))
                                        || rider.pos.d(u.pos) > if air { 625 } else { 400 }
                                    {
                                        return None;
                                    }
                                    let rs = t.book.profile(rider);
                                    if !s.may_board(&rs) || rs.size > remaining {
                                        return None;
                                    }
                                    let prio = cargo_priority(t, rider, rs, for_oil, air)?;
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
                        } else if t.policy.maritime()
                            && !boat.failed_riders.is_empty()
                            && now.saturating_sub(boat.since) >= 128
                        {
                            boat.failed_riders.clear();
                            boat.since = now;
                        } else if air
                            && is_recon_only
                            && now.saturating_sub(boat.since) >= 64
                            && boat.last_order.is_none_or(|f| now.saturating_sub(f) >= 96)
                            && u.can("march")
                            && let Some(pt) = find_air_recon_point(t, u.pos, visited)
                        {
                            boat.last_order = Some(now);
                            tasks.events.push("air_ferry_recon");
                            out.push((216, Intent::Route(u, pt, false)));
                        }
                    }
                    if let Some(b) = &mut boat.boarding
                        && let Some(rider) = t.ids.get(b.rider)
                    {
                        tasks.occupied.insert(b.rider);
                        if air {
                            if u.pos.d(rider.pos) > 4
                                && boat.last_order.is_none_or(|f| now.saturating_sub(f) >= 48)
                                && u.can("march")
                            {
                                boat.last_order = Some(now);
                                out.push((230, Intent::Route(u, rider.pos, false)));
                            } else if u.pos.d(rider.pos) <= 4
                                && boat.last_order.is_none_or(|f| now.saturating_sub(f) >= 48)
                                && u.can("stop")
                            {
                                boat.last_order = Some(now);
                                out.push((225, Intent::Stance(u, "stop")));
                            }
                        }
                        if b.sent.is_some_and(|f| now.saturating_sub(f) < 64) {
                            continue;
                        }
                        if let Some(a) = w
                            .actions(rider)
                            .find(|a| a["kind"] == "board" && a["target"] == u.id)
                        {
                            out.push((234, Intent::Offered(a)));
                        } else if now.saturating_sub(b.started) % 64 < 16 {
                            if !air && u.can("stop") {
                                out.push((225, Intent::Stance(u, "stop")));
                            }
                            if u.pos.d(rider.pos) > 1 && rider.can("march") {
                                out.push((228, Intent::Route(rider, u.pos, false)));
                            }
                        }
                    }
                }
                Phase::WaitingConvoy => {
                    if has_eng || launch_convoy || boat.used_size >= s.seats {
                        if is_recon_only {
                            if let Some(pt) = find_air_recon_point(t, u.pos, visited) {
                                boat.target_beach = pt;
                            } else {
                                continue;
                            }
                        } else if t.policy.maritime() && boat.target_beach == boat.home_shore {
                            continue;
                        }
                        boat.phase = Phase::Crossing;
                        boat.since = now;
                        tasks.events.push(if air {
                            "air_ferry_launch"
                        } else {
                            "ferry_launch"
                        });
                        let approach = if air {
                            boat.target_beach
                        } else {
                            adjacent_water(t, boat.target_beach).unwrap_or(boat.target_beach)
                        };
                        if u.can("march") {
                            boat.last_order = Some(now);
                            out.push((226, Intent::Route(u, approach, false)));
                        } else {
                            boat.last_order = None;
                        }
                    }
                }
                Phase::Crossing => {
                    if is_recon_only {
                        let need_new = u.pos.d(boat.target_beach) <= 36
                            || boat.target_beach == boat.home_shore
                            || now.saturating_sub(boat.since) >= 480;
                        if need_new && let Some(pt) = find_air_recon_point(t, u.pos, visited) {
                            boat.target_beach = pt;
                            boat.since = now;
                            boat.last_order = None;
                        }
                        if boat.last_order.is_none_or(|f| now.saturating_sub(f) >= 64)
                            && u.pos.d(boat.target_beach) > 16
                            && u.can("march")
                        {
                            boat.last_order = Some(now);
                            tasks.events.push("air_ferry_recon");
                            out.push((222, Intent::Route(u, boat.target_beach, false)));
                        }
                        continue;
                    }
                    let approach = if air {
                        boat.target_beach
                    } else {
                        adjacent_water(t, boat.target_beach).unwrap_or(boat.target_beach)
                    };
                    if u.pos.d(boat.target_beach) <= 9 {
                        boat.phase = Phase::Beaching;
                        boat.since = now;
                        if let Some(a) = w.actions(u).find(|a| a["kind"] == "unload") {
                            boat.phase = Phase::Unloading;
                            out.push((240, Intent::Offered(a)));
                        } else if (air || water(t.map, u.pos)) && u.can("march") {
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
                    } else if !air && !water(t.map, u.pos) {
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
                    let home_water = if air {
                        boat.home_shore
                    } else {
                        adjacent_water(t, boat.home_shore).unwrap_or(boat.home_shore)
                    };
                    if u.pos.d(boat.home_shore) <= if air { 25 } else { 9 } {
                        boat.phase = Phase::Staging;
                        boat.since = now;
                        boat.last_order = None;
                        if t.policy.maritime() {
                            boat.failed_riders.clear();
                        }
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
        for (&id, boat) in &mut self.boats {
            if PassengerOrder::Unload(id).sent(t, orders) {
                boat.unload_sent = Some(t.w.frame);
            }
            if let Some(b) = &mut boat.boarding
                && (PassengerOrder::Board {
                    boat: id,
                    rider: b.rider,
                })
                .sent(t, orders)
            {
                b.sent = Some(t.w.frame);
            }
        }
    }
}
