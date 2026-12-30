//! The assault on a base full of guns. A front that has started once goes on
//! as long as the whole army is strong enough, wherever its tanks are. On a
//! long road they then arrive one by one, and ten prism towers kill them one
//! by one. Here everybody stops outside the reach of the guns first, and only
//! what has gathered there goes in.
use super::{
    expedition::{MAIN, weight},
    *,
};
use crate::operations::Directive;
use std::collections::BTreeSet;

/// Credits of known guns around the goal that make a fortress.
const FORTRESS: i32 = 4_000;
/// Cells around the goal in which guns belong to it.
const WALLS: i32 = 22;
/// Cells between the camp and the reach of any gun.
const CLEAR: i32 = 6;
/// Cells around the camp in which a unit has arrived.
const CAMP: i32 = 11;
/// Share of the army that has to stand in the camp, in percent.
const SHARE: i32 = 70;
/// The rival builds a gun in this time and a half. Nobody waits for longer.
const PATIENCE: u32 = 2_400;
/// Share of the first storm that ends it, in percent.
const SPENT: i32 = 30;

#[derive(Debug, Default)]
pub(super) struct Massing {
    siege: Option<Siege>,
}

#[derive(Debug)]
struct Siege {
    camp: Cell,
    goal: Cell,
    since: u32,
    seen: u32,
    /// Everybody who goes in, and the strength of the first of them.
    storm: BTreeSet<Actor>,
    force: i32,
}

/// What the army does in this frame.
pub(super) struct Order {
    pub camp: Cell,
    pub storm: BTreeSet<Actor>,
}

/// Whether enough of the army has gathered. `late` is the time spent here.
fn massed(near: i32, all: i32, costs: i32, late: u32) -> bool {
    let whole = near * 100 >= all * SHARE;
    whole && near >= costs || late >= PATIENCE && near * 2 >= all && near * 3 >= costs * 2
}

/// Whether those who come later are enough to go in as well.
fn relieved(near: i32, force: i32) -> bool {
    near > 0 && near * 3 >= force
}

/// Credits of remembered guns around the goal.
fn walls(t: &Turn, goal: Cell) -> i32 {
    t.intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| c.fixed && c.quality >= 20 && c.cell.d(goal) <= WALLS * WALLS)
        .filter(|c| crate::outpost::fortify::ground_gun(t, &c.code))
        .map(|c| t.book.get(&c.code, "building", 0, None))
        .map(|s| s.price.max(0))
        .sum()
}

/// Whether no remembered gun gets close to this cell.
fn clear(t: &Turn, p: Cell) -> bool {
    t.map.walk(p)
        && !t.map.obstruction(p)
        && !t.intel.knowledge.contacts.iter().any(|c| {
            c.fixed && c.quality >= 20 && {
                let s = t.book.get(&c.code, "building", 0, None);
                let reach = s.primary.range / SCALE + CLEAR;
                s.primary.base > 0 && c.cell.d(p) <= reach * reach
            }
        })
}

impl Massing {
    /// The camp and the units that may go on, or nothing if the usual front
    /// rules apply.
    pub(super) fn plan(
        &mut self,
        t: &Turn,
        network: &Network,
        members: &[Member],
        goal: Cell,
        costs: i32,
    ) -> Option<Order> {
        let op = &t.intel.directive.operation;
        if !t.policy.knobs.on("siege-mass")
            || !op.allocation.now.assault
            || op.recall
            || members.len() < 4
            || walls(t, goal) < FORTRESS
        {
            self.siege = None;
            return None;
        }
        let now = t.w.frame;
        // The goal wanders from house to house of one base.
        let kept = self.siege.take().filter(|s| {
            now.saturating_sub(s.seen) <= 256 && s.goal.d(goal) <= 30 * 30 && clear(t, s.camp)
        });
        let mut siege = match kept {
            Some(s) => s,
            None => Siege {
                camp: camp(t, network, goal)?,
                goal,
                since: now,
                seen: now,
                storm: BTreeSet::new(),
                force: 0,
            },
        };
        siege.seen = now;
        siege.step(members, op, costs, now);
        let order = Order {
            camp: siege.camp,
            storm: siege.storm.clone(),
        };
        self.siege = Some(siege);
        Some(order)
    }
}

/// The last cell of the main road that no gun reaches.
fn camp(t: &Turn, network: &Network, goal: Cell) -> Option<Cell> {
    let road = &network.lanes.first()?.cells;
    let end = road.last()?;
    if end.d(goal) >= 400 {
        return None;
    }
    let from = road.len() / 3;
    road[from..].iter().rev().copied().find(|&p| clear(t, p))
}

impl Siege {
    fn step(&mut self, members: &[Member], op: &Directive, costs: i32, now: u32) {
        let worth = |f: &dyn Fn(&&Member) -> bool| {
            members.iter().filter(f).map(|m| weight(m, op)).sum::<i32>()
        };
        let camp = self.camp;
        let here = |m: &&Member| m.u.pos.d(camp) <= CAMP * CAMP;
        self.storm.retain(|id| members.iter().any(|m| m.id == *id));
        if !self.storm.is_empty() {
            let alive = worth(&|m| self.storm.contains(&m.id));
            if alive * 100 < self.force * SPENT {
                self.storm.clear();
                self.since = now;
            } else {
                let fresh = worth(&|m| here(m) && !self.storm.contains(&m.id));
                if relieved(fresh, self.force) {
                    self.storm.extend(members.iter().filter(here).map(|m| m.id));
                }
                return;
            }
        }
        let near = worth(&|m| here(m));
        let all = worth(&|_| true);
        if massed(near, all, costs, now.saturating_sub(self.since)) {
            self.force = near;
            self.storm = members.iter().filter(here).map(|m| m.id).collect();
        }
    }
}

/// Everybody who does not go in stands in the camp.
pub(super) fn gather(a: &mut Activity, members: &[Member], order: &Order, goal: Cell) {
    let edge = order.camp.d(goal);
    for (i, m) in members.iter().enumerate() {
        if order.storm.contains(&m.id) || a.assignments.contains_key(&m.id) {
            continue;
        }
        // Somebody in front of the camp has to come back out of the fire.
        let ahead = m.u.pos.d(goal) < edge && m.u.pos.d(order.camp) > CAMP * CAMP;
        let role = if ahead { Role::Withdraw } else { Role::Rally };
        a.assignments
            .insert(m.id, Assignment::new(role, order.camp, i, MAIN));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_goes_in_before_the_army_has_gathered() {
        assert!(!massed(4_000, 14_000, 6_000, 0), "the head of the column");
        assert!(massed(10_000, 14_000, 6_000, 0));
        assert!(!massed(5_000, 7_000, 6_000, 0), "too weak for the guns");
    }

    #[test]
    fn a_long_wait_ends_with_half_the_army() {
        assert!(!massed(5_000, 9_000, 6_000, PATIENCE - 16));
        assert!(massed(5_000, 9_000, 6_000, PATIENCE));
        assert!(!massed(3_000, 9_000, 6_000, PATIENCE), "a third of it");
        assert!(!massed(3_000, 4_000, 6_000, PATIENCE), "hopeless");
    }

    #[test]
    fn reinforcements_go_in_as_a_body() {
        assert!(!relieved(700, 9_000), "one tank");
        assert!(relieved(3_000, 9_000));
        assert!(!relieved(0, 0));
    }
}
