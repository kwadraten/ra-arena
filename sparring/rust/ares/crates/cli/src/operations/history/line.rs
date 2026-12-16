//! One-frame lower bound on strength lost by the engaged column. This
//! uses interchangeable hulls, not identities: a nearby, same-type vehicle
//! can always explain a missing slot. Replacements in another district cannot.
use super::*;

#[derive(Debug, Default, Clone, Copy)]
pub(in crate::operations) struct Impact {
    pub peak: i32,
    pub checked: i32,
    pub lost: i32,
}

#[derive(Default)]
struct Hulls {
    origins: Vec<Cell>,
    limits: Vec<i32>,
    power: i32,
    /// Upper bound across the observed veterans of this type. Rounding up
    /// deliberately favors a plausible survivor over detecting a small loss.
    intact: i32,
    speed: i32,
}

#[derive(Default)]
pub(in crate::operations) struct Line {
    frame: u32,
    hulls: std::collections::BTreeMap<String, Hulls>,
}

impl Line {
    pub(in crate::operations) fn note(&mut self, t: &Turn, u: Object, amount: i32, goal: Cell) {
        if goal.d(u.pos) > 24 * 24 || amount <= 0 {
            return;
        }
        let Some(hp) = u.hp.filter(|h| *h > 0) else {
            return;
        };
        let s = t.book.profile(u);
        if s.deployer || s.speed <= 0 {
            return;
        }
        self.frame = t.w.frame;
        let row = self.hulls.entry(u.code.to_owned()).or_default();
        row.origins.push(u.pos);
        row.limits.push(amount);
        row.power += amount;
        row.intact = row.intact.max((amount * 100 + hp - 1) / hp);
        row.speed = row.speed.max(s.speed);
    }

    /// Consume the observation exactly once. A temporary reassignment,
    /// a repair claim, changed actor ids or a full order queue do not
    /// imply damage. A long observation gap makes the comparison unusable.
    pub(super) fn close(self, t: &Turn, goal: Cell, impact: &mut Impact) -> Self {
        let mut next = Self {
            frame: t.w.frame,
            ..Default::default()
        };
        let dt = t.w.frame.saturating_sub(self.frame);
        impact.checked = 0;
        if !(1..=48).contains(&dt) {
            return next;
        }
        for (code, mut row) in self.hulls {
            let reach = ((i64::from(row.speed) * i64::from(dt) + i64::from(SCALE) - 1)
                / i64::from(SCALE)
                + 3)
            .min(1000) as i32;
            let nearby = |u: Object, extra: i32| {
                row.origins
                    .iter()
                    .any(|p| p.d(u.pos) <= (reach + extra).pow(2))
            };
            // All own possible replacements count, even units which are
            // currently repairing, turning, rotating, or below the health
            // threshold for a *new* commitment.
            let mut origins = Vec::with_capacity(row.origins.len());
            let mut survivors =
                t.w.units
                    .iter()
                    .copied()
                    .filter(|u| u.code == code && nearby(*u, 0))
                    .map(|u| {
                        origins.push(u.pos);
                        (row.intact * u.hp.unwrap_or(100).clamp(0, 100) + 99) / 100
                    })
                    .collect::<Vec<_>>();
            // Each hull can explain at most one slot. The most generous
            // pairing of the two populations matches strongest with
            // strongest; surplus health on a different tank is unusable.
            let short = row.power - retained(&mut row.limits, &mut survivors);
            if short > 0 {
                // Loading into a transport or tank bunker can hide a
                // healthy chassis. Discard this class for this decision
                // if such a host is available in the area.
                let s = t.book.get(&code, "vehicle", 0, None);
                if t.w.units.iter().chain(t.w.bases.iter()).any(|&o| {
                    if !nearby(o, 6) {
                        return false;
                    }
                    let host = t.book.profile(o);
                    host.may_board(&s) || host.bunker && s.bunker_fit
                }) {
                    continue;
                }
                impact.lost = impact.lost.saturating_add(short);
            }
            impact.checked += row.power;
            // Tactical orders change to Withdraw/Intercept as the enemy
            // arrives. Follow the remaining strength through that short
            // transition. Do not charge later damage from another front or
            // guess which hull it was after new same-type vehicles arrive.
            if origins.is_empty()
                || origins.len() > row.origins.len()
                || origins.iter().any(|p| p.d(goal) > 24 * 24)
                || !t.intel.targets.iter().any(|e| {
                    e.enemy && e.danger > 0 && origins.iter().any(|p| p.d(e.center()) <= 16 * 16)
                })
            {
                continue;
            }
            row.origins = origins;
            row.limits = row
                .limits
                .iter()
                .rev()
                .zip(survivors.iter().rev())
                .map(|(&a, &b)| a.min(b))
                .collect();
            row.power -= short;
            if row.power > 0 {
                next.hulls.insert(code, row);
            }
        }
        next
    }
}

fn retained(slots: &mut [i32], survivors: &mut [i32]) -> i32 {
    slots.sort_unstable();
    survivors.sort_unstable();
    slots
        .iter()
        .rev()
        .zip(survivors.iter().rev())
        .map(|(&a, &b)| a.min(b))
        .sum()
}

#[test]
fn one_healthy_hull_cannot_explain_two_injured_hulls() {
    assert_eq!(retained(&mut [450, 450], &mut [900]), 450);
    assert_eq!(retained(&mut [630, 900, 450], &mut [900, 450, 630]), 1980);
    assert_eq!(retained(&mut [630, 900], &mut [610, 500, 890]), 1500);
}
