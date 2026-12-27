//! Derricks on the islets between the seats. The ore of a home island ends at
//! thirty thousand frames, and from then on nobody can replace a loss. A boat
//! with engineers opens a second purse: every capture pays its engineer back
//! twice, and one derrick earns half of what a miner brings, without end.
use super::{TRANSPORT, busy, ferry, landing::afar, water};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::{Kind, Role},
    world::{Cell, Object, text},
};
use ares_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};

/// Engineers that one boat takes along.
const CREW: usize = 3;
/// Cells within which derricks belong to one trip.
const GROUP: i32 = 12;
/// Cells around a derrick in which the boat may land.
const DOOR: i32 = 5;
/// Frames that the boat waits for the rest of its crew.
const PATIENCE: u32 = 900;
/// Cells around the enemy base in which no boat lands for oil.
const SEAT: i32 = 30;
/// Frames without a step after which a trip counts as stuck.
const STUCK: u32 = 480;
/// Frames after which the boat drives to a man who cannot reach it.
const HAIL: u32 = 320;
/// Guns this close to a derrick shoot the engineers.
const GUNS: i32 = 9;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Load,
    Sail,
    Land,
}

#[derive(Default)]
pub(super) struct Outing {
    phase: Phase,
    since: u32,
    /// Last cell of the boat and the frame in which it got there.
    step: Option<(Cell, u32)>,
    aboard: usize,
    /// Riders that were told to board, and when.
    boarding: BTreeMap<Actor, u32>,
    /// Since when somebody tries to board in vain.
    hail: Option<u32>,
    goal: Option<Cell>,
    /// Derricks that no boat could reach.
    lost: BTreeSet<Cell>,
}

/// Listed derricks on other islets that nobody holds and no gun covers.
fn open(t: &Turn) -> Vec<Cell> {
    t.map
        .atlas
        .islets
        .iter()
        .copied()
        .filter(|&p| !t.w.bases.iter().any(|b| b.pos == p))
        // Not under the eyes of the enemy, wherever he lives or seems to live.
        .filter(|&p| t.map.atlas.opposite.is_none_or(|q| afar(p, q, SEAT)))
        .filter(|&p| !t.w.targets.values().any(|e| e.pos == p && t.w.enemy(e.id)))
        .filter(|&p| {
            !t.intel.knowledge.contacts.iter().any(|c| {
                c.fixed
                    && !afar(c.cell, p, GUNS)
                    && t.book.get(&c.code, &c.category, 0, None).primary.base > 0
            })
        })
        .collect()
}

/// The derricks of the next trip. Three in one place are worth a longer way.
fn next(open: &[Cell], home: Cell) -> Vec<Cell> {
    let group = |s: Cell| {
        let mut g: Vec<Cell> = open
            .iter()
            .copied()
            .filter(|&q| !afar(q, s, GROUP))
            .collect();
        g.sort_unstable_by_key(|&q| (q.d(s), q));
        g.truncate(CREW);
        g
    };
    open.iter()
        .map(|&s| (s, group(s)))
        .min_by_key(|(s, g)| (s.d(home).isqrt() - 14 * (g.len() as i32 - 1), *s))
        .map_or(vec![], |x| x.1)
}

/// Engineers that the next trip needs. Zero when there is nothing to fetch.
pub(crate) fn crew(t: &Turn) -> usize {
    if !t.policy.knobs.on("sea-oil") {
        return 0;
    }
    next(&open(t), t.w.home).len()
}

/// Whether the boat may leave.
fn full(aboard: usize, want: usize, waited: u32) -> bool {
    aboard > 0 && (aboard >= want || waited >= PATIENCE)
}

/// Whether the boat drives to the man. A wall of houses or a cliff can lie
/// between him and the beach, and the hovercraft is at home on both sides.
fn meets(hail: Option<u32>, now: u32) -> bool {
    hail.is_some_and(|at| now.saturating_sub(at) >= HAIL)
}

impl Outing {
    pub(super) fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("sea-oil")
            || t.map.atlas.islets.is_empty()
            || !crate::economy::harbour::active(t)
        {
            return;
        }
        let now = t.w.frame;
        let sites = open(t);
        let home = t.w.home;
        let men: Vec<(Actor, Object<'a>)> = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| {
                t.book.has_role(u.code, Role::Engineer) && !busy(**id, **u, tasks, out)
            })
            .map(|(&id, &u)| (id, u))
            .collect();
        let mut taken: Vec<Cell> = vec![];
        let mut waiting: Vec<(Actor, Object<'a>)> = vec![];
        for (id, u) in men {
            let site = sites
                .iter()
                .copied()
                .filter(|p| !taken.contains(p) && !afar(*p, u.pos, GROUP + DOOR))
                .min_by_key(|&p| (p.d(u.pos), p));
            let Some(site) = site.filter(|_| !t.map.land_reachable(u.pos)) else {
                if t.map.land_reachable(u.pos) {
                    waiting.push((id, u));
                }
                continue;
            };
            taken.push(site);
            tasks.occupied.insert(id);
            let take = t.w.actions(u).find(|a| {
                a["kind"] == "capture"
                    && t.w
                        .targets
                        .get(text(a, "target"))
                        .is_some_and(|e| e.pos == site && t.book.kind(e.code) == Kind::Oil)
            });
            tasks.events.push("outing_take");
            out.push(match take {
                Some(a) => (238, Intent::Offered(a)),
                None => (220, Intent::Route(u, door(t, site, u.pos), false)),
            });
        }
        let boat = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| TRANSPORT.contains(&u.code) && !tasks.occupied.contains(*id))
            .map(|(&id, &u)| (id, u))
            .min_by_key(|x| x.0);
        let Some((id, boat)) = boat else {
            *self = Self {
                lost: std::mem::take(&mut self.lost),
                since: now,
                ..Self::default()
            };
            return;
        };
        tasks.occupied.insert(id);
        if self.step.is_none_or(|s| s.0 != boat.pos) {
            self.step = Some((boat.pos, now));
        }
        let still = self.step.map_or(0, |s| now.saturating_sub(s.1));
        let reach: Vec<Cell> = sites
            .into_iter()
            .filter(|p| !self.lost.contains(p))
            .collect();
        // Whoever was told to board and is gone sits inside.
        let ids = &t.ids;
        let before = self.boarding.len();
        self.boarding
            .retain(|&r, at| ids.get(r).is_some() && now.saturating_sub(*at) < 256);
        let gone = before - self.boarding.len();
        if gone > 0 || waiting.is_empty() {
            self.hail = None;
        }
        if self.phase == Phase::Load && t.w.loaded(boat) {
            self.aboard = (self.aboard + gone).max(1);
        }
        match self.phase {
            Phase::Load => {
                let trip = next(&reach, home);
                let meet = waiting
                    .first()
                    .filter(|_| meets(self.hail, now))
                    .map(|(_, r)| berth(t, r.pos, boat.pos));
                let (shore, room) = match meet {
                    Some(c) => (c, 1),
                    None => (
                        ferry::find_home_shore(t, home).unwrap_or(boat.pos),
                        if self.hail.is_some() { 6 } else { 3 },
                    ),
                };
                if afar(boat.pos, shore, room) && still < STUCK {
                    if meet.is_some() {
                        tasks.events.push("outing_meet");
                    } else {
                        self.since = now;
                    }
                    out.push((219, Intent::Route(boat, shore, false)));
                    return;
                }
                if trip.is_empty() {
                    return;
                }
                if full(self.aboard, trip.len(), now.saturating_sub(self.since)) {
                    self.phase = Phase::Sail;
                    self.goal = trip.first().copied();
                    self.since = now;
                    self.step = Some((boat.pos, now));
                    tasks.events.push("outing_sail");
                    return;
                }
                for (rid, r) in waiting.into_iter().take(trip.len() - self.aboard.min(2)) {
                    tasks.occupied.insert(rid);
                    if self.boarding.get(&rid).is_some_and(|at| now - at < 64) {
                        continue;
                    }
                    let offer =
                        t.w.actions(r)
                            .find(|a| a["kind"] == "board" && a["target"] == boat.id);
                    if let Some(a) = offer {
                        self.boarding.insert(rid, now);
                        self.hail.get_or_insert(now);
                        tasks.events.push("outing_board");
                        out.push((234, Intent::Offered(a)));
                    } else if afar(r.pos, boat.pos, 1) {
                        out.push((221, Intent::Route(r, berth(t, boat.pos, r.pos), false)));
                    }
                }
            }
            Phase::Sail => {
                let Some(goal) = self
                    .goal
                    .filter(|g| reach.contains(g))
                    .or_else(|| next(&reach, boat.pos).first().copied())
                else {
                    self.phase = Phase::Land;
                    self.since = now;
                    return;
                };
                self.goal = Some(goal);
                let drop = t.w.actions(boat).find(|a| a["kind"] == "unload");
                let ashore = !water(t.map, boat.pos);
                let near = !afar(boat.pos, goal, DOOR) || still >= STUCK / 2;
                if ashore
                    && near
                    && !afar(boat.pos, goal, GROUP)
                    && let Some(a) = drop
                {
                    self.phase = Phase::Land;
                    self.since = now;
                    tasks.events.push("outing_land");
                    out.push((240, Intent::Offered(a)));
                } else if still >= STUCK {
                    tasks.events.push("outing_stuck");
                    self.lost.insert(goal);
                    self.goal = None;
                    self.step = Some((boat.pos, now));
                } else {
                    out.push((226, Intent::Route(boat, door(t, goal, boat.pos), false)));
                }
            }
            Phase::Land => {
                if let Some(a) = t.w.actions(boat).find(|a| a["kind"] == "unload")
                    && !water(t.map, boat.pos)
                    && now.saturating_sub(self.since) < 256
                {
                    out.push((240, Intent::Offered(a)));
                } else {
                    self.phase = Phase::Load;
                    self.aboard = 0;
                    self.goal = None;
                    self.since = now;
                    self.step = Some((boat.pos, now));
                }
            }
        }
    }
}

/// A free cell beside the derrick, or the derrick itself while it is unseen.
fn door(t: &Turn, site: Cell, from: Cell) -> Cell {
    (-2..=3)
        .flat_map(|x| (-2..=3).map(move |y| Cell(site.0 + x, site.1 + y)))
        .filter(|&c| t.map.in_playfield(c) && t.map.visible(c) && t.map.walk(c))
        .min_by_key(|&c| (c.d(site) * 4 + c.d(from).isqrt(), c))
        .unwrap_or(site)
}

/// Dry ground next to the boat where a man can wait.
fn berth(t: &Turn, boat: Cell, from: Cell) -> Cell {
    (-2..=2)
        .flat_map(|x| (-2..=2).map(move |y| Cell(boat.0 + x, boat.1 + y)))
        .filter(|&c| c != boat && t.map.land_reachable(c))
        .min_by_key(|&c| (c.d(boat) * 4 + c.d(from).isqrt(), c))
        .unwrap_or(boat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_derricks_in_one_place_beat_a_closer_single_one() {
        let home = Cell(125, 81);
        let near = Cell(112, 60);
        let middle = [Cell(96, 95), Cell(90, 96), Cell(97, 90)];
        let mut all = vec![near];
        all.extend(middle);
        let trip = next(&all, home);
        assert_eq!(trip.len(), 3);
        assert!(!trip.contains(&near));
        // Without them the single one is good enough.
        assert_eq!(next(&[near], home), [near]);
        assert!(next(&[], home).is_empty());
    }

    #[test]
    fn the_boat_meets_a_man_only_after_he_tried() {
        assert!(!meets(None, 50_000));
        assert!(!meets(Some(1_000), 1_000 + HAIL - 1));
        assert!(meets(Some(1_000), 1_000 + HAIL));
    }

    #[test]
    fn a_crowded_field_fills_one_boat_only() {
        let field: Vec<Cell> = (0..6).map(|i| Cell(50 + i, 50)).collect();
        assert_eq!(next(&field, Cell(20, 50)).len(), CREW);
    }

    #[test]
    fn the_boat_leaves_full_or_after_a_while_but_never_empty() {
        assert!(full(3, 3, 0));
        assert!(!full(2, 3, PATIENCE - 1));
        assert!(full(2, 3, PATIENCE));
        assert!(!full(0, 1, 10 * PATIENCE));
    }
}
