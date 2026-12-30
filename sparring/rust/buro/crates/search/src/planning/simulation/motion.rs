//! Geometric obstruction within a local observation. Authoritative terrain
//! gates come from the caller. A projected sidestep is an opponent hypothesis,
//! never a new command or an invented reachable map tile for our own actors.
use super::*;
use crate::planning::{evidence::CYCLES, formation::intersects};

const CLEARANCE: i32 = SCALE * 3 / 4;

impl Sim {
    /// Check actual first-interval geometry after both sides moved. A
    /// blocked replacement and a failed kite are not execution evidence.
    pub(super) fn opening(&mut self, e: &Evidence, frozen: u64, kites: &[u8]) {
        for (i, &target) in kites.iter().enumerate().take(e.b.menus.len()) {
            if !self.active(e, i) || (frozen | self.hostile) & bit(i) != 0 {
                continue;
            }
            let a = self.pieces[i];
            if e.squads[i] != 0 {
                let in_place = match a.order {
                    Act::Pursue(j) => {
                        let h = e.b.hit(i, j);
                        let d = e.b.actors[i].pos.distance(e.b.actors[j].pos);
                        h.damage > 0 && (h.min..=h.range).contains(&d)
                    }
                    _ => false,
                };
                if a.at != e.b.actors[i].pos || in_place {
                    self.exchange.engaged |= bit(i);
                }
            }
            if target == u8::MAX {
                continue;
            }
            let j = usize::from(target);
            let h = self.hit(e, i, j);
            let d = a.at.distance(self.pieces[j].at);
            if self.active(e, j)
                && !self.same(i, j)
                && d > self.hit(e, j, i).range
                && (h.min..=h.range).contains(&d)
            {
                self.events.kites += 1;
            }
        }
    }

    fn clear(&self, e: &Evidence, model: Reply, i: usize, to: Point, order: Act) -> bool {
        let mut blockers = self.alive & !(self.hidden | self.aloft | e.flying | bit(i));
        if let Act::Pursue(j) | Act::Cross(j, _) = order {
            blockers &= !bit(j);
        }
        let at = self.pieces[i].at;
        while blockers != 0 {
            let k = blockers.trailing_zeros() as usize;
            blockers &= blockers - 1;
            if matches!(order, Act::Cross(..)) && e.b.can_crush(i, k) {
                continue;
            }
            let from = self.pieces[k].at;
            // A formation can deliberately use a space its partner vacates.
            // No analogous assumption is made about a different owner.
            let end = if self.side(i) == 0
                && self.same(i, k)
                && e.squads[i] & bit(k) != 0
                && let Act::Move(dest) = self.pieces[k].order
            {
                let (_, wait) = self.steer(e, model, k, dest);
                from.toward(dest, e.b.actors[k].speed * (STEP - wait))
            } else {
                from
            };
            if to.0.max(at.0) + CLEARANCE < from.0.min(end.0)
                || to.0.min(at.0) - CLEARANCE > from.0.max(end.0)
                || to.1.max(at.1) + CLEARANCE < from.1.min(end.1)
                || to.1.min(at.1) - CLEARANCE > from.1.max(end.1)
            {
                continue;
            }
            if distance_sq(at, from) < sq(CLEARANCE) && distance_sq(to, end) > distance_sq(at, from)
            {
                continue;
            }
            if intersects(at, to, from, end, CLEARANCE) {
                return false;
            }
        }
        true
    }

    pub(super) fn project(
        &self,
        e: &Evidence,
        model: Reply,
        i: usize,
        to: Point,
        order: Act,
    ) -> Point {
        let from = self.pieces[i].at;
        if from == to || e.flying & bit(i) != 0 || self.clear(e, model, i, to, order) {
            return to;
        }
        // One response waits behind traffic, another tries a lateral step.
        // A sidestep never deals the immediate locked approach shot.
        if self.side(i) == 1 && model.adverse() {
            let step = e.b.actors[i].speed * STEP;
            let clamp = |x: i32| x.clamp(0, 512 * SCALE - 1);
            for dir in [1, -1] {
                let side = Point(
                    clamp(from.0 + (to.1 - from.1) * dir),
                    clamp(from.1 - (to.0 - from.0) * dir),
                );
                let next = from.toward(side, step.min(SCALE));
                if next != from && self.clear(e, model, i, next, order) {
                    return next;
                }
            }
        }
        from
    }

    /// Unresolved shots just beyond the horizon receive a small, diminishing
    /// risk charge. They cannot award kills, projected relief or splash.
    pub(super) fn brink(&self, e: &Evidence) -> i64 {
        let mut threats = self.hostile & self.alive & !(self.aloft | self.warped | self.hidden);
        let last = STEP * (CYCLES - 1) as i32;
        let mut cost = [0i64; MAX_ACTORS];
        // A shot beyond the horizon remains a risk even if the shooter is
        // gone. Keep the largest single risk per target, without counting
        // conjectural kills or granting equal credit for outgoing damage.
        for p in &self.pending {
            let j = p.target;
            let wait = p.due - (last + STEP - 1);
            if (1..=2 * STEP).contains(&wait)
                && self.alive & !(self.hostile | self.warped | self.aloft | self.hidden) & bit(j)
                    != 0
            {
                let hp = self.pieces[j].hp;
                let stake = i64::from(p.damage.min(hp)) * 10 / i64::from(hp);
                cost[j] = cost[j].max(
                    i64::from(e.b.actors[j].value) * stake * i64::from(2 * STEP + 1 - wait)
                        / i64::from(2 * STEP),
                );
            }
        }
        while threats != 0 {
            let i = threats.trailing_zeros() as usize;
            threats &= threats - 1;
            let a = self.pieces[i];
            let wait = a.ready - last;
            if !(1..=2 * STEP).contains(&wait) || !self.active(e, i) {
                continue;
            }
            let Act::Pursue(j) = a.order else {
                continue;
            };
            if self.alive & bit(j) == 0
                || self.same(i, j)
                || !self.available(e, i, j)
                || e.ability(i, j).is_some()
            {
                continue;
            }
            let target = self.pieces[j];
            let h = self.hit(e, i, j);
            let d = distance_sq(a.at, target.at);
            let damage = e.b.payload(i, j, h, d.isqrt() as i32);
            if damage == 0 || d < sq(h.min) || d > sq(h.range) || target.hp > damage * 2 {
                continue;
            }
            let counter = self.hit(e, j, i);
            if !counter.suicide
                && target.ready + e.flight(j, i, d.isqrt() as i32) < a.ready
                && counter.damage >= a.hp
                && d >= sq(counter.min)
                && d <= sq(counter.range)
            {
                continue;
            }
            let stake = if damage >= target.hp { 10 } else { 3 };
            cost[j] = cost[j].max(
                i64::from(e.b.actors[j].value) * stake * i64::from(2 * STEP + 1 - wait)
                    / i64::from(2 * STEP),
            );
        }
        cost[..e.n].iter().sum()
    }
}
