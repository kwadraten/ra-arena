//! Keeps the guards of a travelling construction yard at their work.
//!
//! An alarm at the old base, a rush or a recall used to take the whole escort
//! at once, while the vehicle drove on. Here the escort is a task with a
//! number of its own. Whoever wants its members gets those that the vehicle
//! can spare on the next stretch, and nobody else. What is left is weighed
//! against the enemies that reach the vehicle, and only with the guns that
//! are there in time and can hurt them.
use super::*;
use crate::{
    investment::Leg,
    operations::{Seat, balance::Force, is_ours},
};
use ares_tasks::{Desk, Task};
use std::{cell::RefCell, rc::Rc};

/// Enemies that need longer than this do not count yet.
const HORIZON: i32 = 480;
/// Guards may open fire this much later than the enemy.
const LATE: i32 = 64;
/// Odds in basis points at which the escort is large enough.
const SAFE: u32 = 6_000;
/// Below this the vehicle has to look after itself.
const LOST: u32 = 3_000;
/// A claim that nobody renews ends after this time.
const LEASE: u32 = 64;
/// How far a guard may have strayed and still belong to the escort.
const STRAY: i32 = 12;

#[derive(Default)]
pub(super) struct Custody {
    pub desk: Rc<RefCell<Desk>>,
    task: Option<Task>,
    seats: BTreeMap<Actor, Seat>,
}

struct Foe {
    code: String,
    stats: Stats,
    hp: i32,
    eta: i32,
}

fn eta(from: Cell, to: Cell, s: &Stats) -> i32 {
    let reach = s.primary.range.max(s.secondary.range);
    let way = (point(from).distance(point(to)) - reach).max(0);
    if way == 0 {
        0
    } else if s.speed <= 0 {
        i32::MAX
    } else {
        way / s.speed
    }
}

/// Enemies in view that can shoot at the vehicle before long.
fn foes(t: &Turn, at: Cell) -> Vec<Foe> {
    let mut list = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.danger > 0 && !e.stats.building && !e.stats.air && !e.stats.naval)
        .map(|e| Foe {
            code: e.object.code.to_owned(),
            stats: e.stats,
            hp: e.object.hp.unwrap_or(100),
            eta: eta(e.center(), at, &e.stats),
        })
        .filter(|f| f.eta <= HORIZON)
        .collect::<Vec<_>>();
    list.sort_by_key(|f| f.eta);
    list.truncate(64);
    list
}

/// How many of the guards, nearest first, the vehicle needs, and the odds
/// with all of them.
fn needed(t: &Turn, crew: &[Member], at: Cell, foes: &[Foe], floor: i32) -> (usize, u32) {
    let op = &t.intel.directive.operation;
    let mut value = 0;
    let base = crew
        .iter()
        .position(|m| {
            value += expedition::weight(m, op);
            value >= floor
        })
        .map_or(crew.len(), |i| i + 1);
    let Some(first) = foes.first().map(|f| f.eta) else {
        return (base, 10_000);
    };
    let mut foe = Force::default();
    for f in foes {
        foe.add(&f.code, f.stats, f.hp, 100, 1);
    }
    let mut own = Force::default();
    let mut odds = 0;
    for (i, m) in crew.iter().enumerate() {
        if eta(m.u.pos, at, &m.s) <= first + LATE
            && foes.iter().any(|f| m.s.hit(&f.stats).damage > 0)
        {
            own.add(m.u.code, m.s, m.u.hp.unwrap_or(100), 100, 1);
            odds = own.against(&foe).0;
        }
        if odds >= SAFE && i + 1 >= base {
            return (i + 1, odds);
        }
    }
    (crew.len(), odds)
}

/// A place `gap` cells or a little more in front of `at`, on the side of the
/// enemy. Behind a cliff the ring around `at` has other free cells. Never `at`
/// itself: nine riflemen once waited where the yard was to stand, and it
/// needed three hundred and fifty frames more to unpack. Known ground first.
pub(super) fn screen(t: &Turn, at: Cell, toward: Cell, gap: i32) -> Option<Cell> {
    let far = gap + 2;
    (-far..=far)
        .flat_map(|x| (-far..=far).map(move |y| Cell(at.0 + x, at.1 + y)))
        .filter(|q| (gap * gap..=far * far).contains(&q.d(at)))
        .filter(|q| t.map.atlas.inside(*q) && !t.map.obstruction(*q))
        .filter_map(|q| {
            // Nobody has been there yet at the start of a match. The order is
            // legal all the same, and the ground shows itself on the way.
            let dark = !t.map.has_terrain() && !t.map.has_observed_terrain(q);
            let open = t.map.walk(q) && t.intel.directive.operation.connected(at, q);
            (open || dark).then_some((!open, q.d(toward), q.d(at), q))
        })
        .min()
        .map(|x| x.3)
}

/// Clear of the vehicle on the road, and of a yard with its slots around it.
const ROAD: i32 = 4;
pub(super) const YARD: i32 = 7;

impl Commander {
    /// Runs before anybody else picks from `members`.
    pub(super) fn hold(&mut self, t: &Turn, a: &mut Activity, members: &mut Vec<Member>) {
        a.peril = None;
        let Some(haul) = a.haul.filter(|_| t.policy.knobs.on("convoy-hold")) else {
            self.custody.dismiss();
            return;
        };
        let now = t.w.frame;
        let desk = Rc::clone(&self.custody.desk);
        let mut desk = desk.borrow_mut();
        desk.advance(now);
        let task = *self.custody.task.get_or_insert_with(|| desk.open());
        let kept = Seat::resolve(t, &self.custody.seats, STRAY, |_, id, u| {
            is_ours(t, u) && desk.owner(id).is_none_or(|o| o == task)
        });
        let mut crew = members
            .iter()
            .filter(|m| kept.contains(&m.id) && a.free_for_front(m.id))
            .copied()
            .collect::<Vec<_>>();
        crew.sort_by_key(|m| (eta(m.u.pos, haul.at, &m.s), m.id));
        let foes = foes(t, haul.at);
        let op = &t.intel.directive.operation;
        let (enough, odds) = needed(t, &crew, haul.at, &foes, op.unit_price());
        if odds < LOST
            && haul.leg != Leg::Settle
            && let Some(f) = foes.first()
        {
            a.peril = Some(f.eta);
            a.events.push("convoy_in_peril");
        }
        // Without another call the whole escort stays together.
        let called = a.rear_alarm.is_some()
            || op.recall
            || op.rush_defense.is_some()
            || t.intel.directive.trade.active()
            || self.rung.is_some_and(|f| now.saturating_sub(f) <= 160);
        let keep = if called { enough } else { crew.len() };
        let toward = foes_center(t, &foes, haul.at)
            .or(t.map.atlas.opposite)
            .unwrap_or(t.w.rally);
        let place = |at, gap| screen(t, at, toward, gap).unwrap_or(at);
        let (post, meet) = match haul.leg {
            Leg::Travel => (place(haul.at, ROAD), place(haul.goal, YARD)),
            Leg::Unpack => (place(haul.goal, YARD), place(haul.goal, YARD)),
            Leg::Settle => (place(haul.at, YARD), place(haul.at, YARD)),
        };
        for (i, m) in crew.iter().enumerate() {
            if i >= keep {
                desk.release(m.id, task);
                continue;
            }
            if desk.claim(m.id, task, now + LEASE).is_err() {
                continue;
            }
            // Nobody on foot catches up with the vehicle. They meet it.
            let walks = expedition::foot(m) && t.policy.knobs.on("vanguard");
            let dest = if walks { meet } else { post };
            let mut order = Assignment::new(Role::Patrol, dest, i, expedition::ESCORT);
            order.focus = a.field_escort().and_then(|r| r.focus);
            a.assignments.insert(m.id, order);
        }
        if keep < crew.len() {
            a.events.push("convoy_guard_released");
        }
        members.retain(|m| !a.assignments.contains_key(&m.id));
    }

    /// Remembers who guards the vehicle after this turn's assignment.
    pub(super) fn enlist(&mut self, t: &Turn, a: &Activity) {
        let travelling = a.haul.is_some();
        let launching = a.race.is_some_and(|r| r.escort.is_some());
        if !travelling && !launching {
            return;
        }
        self.custody.seats = a
            .assignments
            .iter()
            .filter(|(_, o)| o.escort())
            .filter_map(|(&id, _)| Some((id, Seat::new(t.ids.get(id)?))))
            .take(crate::operations::ESCORT_LIMIT)
            .collect();
    }
}

fn foes_center(t: &Turn, foes: &[Foe], at: Cell) -> Option<Cell> {
    let first = foes.first()?;
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.object.code == first.code && e.center() != at)
        .map(|e| e.center())
        .min_by_key(|p| (p.d(at), *p))
}

impl Custody {
    /// The claims run out by themselves. The seats of an escort that still
    /// gathers around the standing yard stay.
    fn dismiss(&mut self) {
        if let Some(task) = self.task.take() {
            let mut desk = self.desk.borrow_mut();
            for &id in self.seats.keys() {
                desk.release(id, task);
            }
            self.seats.clear();
        }
    }
}

#[cfg(test)]
mod tests;
