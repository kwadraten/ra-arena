//! A task allocation and a live escort have different meanings. Recheck
//! surviving actors and their present location before crediting the convoy.
use super::*;
use buro_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const ESCORT_RADIUS2: i32 = 10 * 10;
pub(crate) const ESCORT_LIMIT: usize = 32;

/// A place in a group carries neither an action nor an observation alias.
pub(crate) struct Seat {
    code: String,
    pos: Cell,
}
impl Seat {
    pub(crate) fn new(u: Object) -> Self {
        Self {
            code: u.code.to_owned(),
            pos: u.pos,
        }
    }

    pub(crate) fn matches(&self, u: Object, radius: i32) -> bool {
        self.code == u.code && self.pos.d(u.pos) <= radius * radius
    }

    /// Keep known actors first. Only a missing track leaves a vacancy.
    /// An explicitly preempted actor cannot generate a second claim.
    pub(crate) fn resolve(
        t: &Turn,
        seats: &BTreeMap<Actor, Self>,
        radius: i32,
        allowed: impl Fn(Actor, Actor, Object) -> bool,
    ) -> BTreeSet<Actor> {
        let mut current = BTreeSet::new();
        for (&old, seat) in seats {
            if let Some(u) = t.ids.get(old) {
                if seat.matches(u, radius) && allowed(old, old, u) {
                    current.insert(old);
                }
                continue;
            }
            if !(1..=96).contains(&t.ids.elapsed) {
                continue;
            }
            let replacement = t
                .ids
                .units
                .iter()
                .filter(|&(&id, &u)| {
                    seat.matches(u, 4)
                        && t.ids.fresh(id)
                        && !seats.contains_key(&id)
                        && !current.contains(&id)
                        && allowed(old, id, u)
                })
                .min_by_key(|(id, u)| (u.pos.d(seat.pos), **id));
            if let Some((&id, _)) = replacement {
                current.insert(id);
            }
        }
        current
    }
}

pub(super) struct Detail {
    at: Cell,
    seats: BTreeMap<Actor, Seat>,
}
impl Detail {
    pub fn new(at: Cell) -> Self {
        Self {
            at,
            seats: BTreeMap::new(),
        }
    }
    pub fn allocate(&mut self, id: Actor, u: Object) {
        if self.seats.len() < ESCORT_LIMIT {
            self.seats.insert(id, Seat::new(u));
        }
    }
    pub fn present(&self, t: &Turn, a: &Activity, center: Cell, tank: Stats) -> (i32, i32) {
        if self.at.d(center) > 64 {
            return (0, 0);
        }
        let mut current = 0;
        let mut close = 0;
        for id in Seat::resolve(t, &self.seats, 8, |_, _, u| is_ours(t, u)) {
            let u = t.ids.units[&id];
            let weight = power(u, a.unit_profile(t, id, u), tank);
            current += weight;
            if center.d(u.pos) <= ESCORT_RADIUS2 {
                close += weight;
            }
        }
        (current, close)
    }
}
