//! Retail area variant. Count only the exposed value of visible infantry.
//! A unit can leave, be immune or fail to generate a mutant. The estimate
//! includes no credit for an assumed conversion or a hypothetical sale.
use super::*;
use crate::strategic::Target;

fn eligible(t: &Turn, target: &Target, e: Effect) -> Option<(Cell, i64)> {
    let s = target.stats;
    let u = target.object;
    if !target.enemy
        || u.category != "infantry"
        || !s.infantry()
        || s.air
        || s.building
        || !t.book.known(u.code)
        || !s.cost_known
        || !s.body_known
        || s.full <= 0
        || s.price <= 0
        || !matches!(u.hp, Some(1..=100))
    {
        return None;
    }
    let rate = *e.versus.get(s.armor)?;
    if i64::from(e.damage) * i64::from(rate) / 100 < i64::from(s.full) {
        return None;
    }
    Some((
        u.pos,
        i64::from(s.price.min(100000)) * i64::from(u.hp?) / 100,
    ))
}

pub(super) fn choose(t: &Turn, e: Effect, out: &Plan) -> Option<(i64, Cell)> {
    let mut exposed: Vec<_> = t
        .intel
        .targets
        .iter()
        .filter_map(|o| eligible(t, o, e))
        .collect();
    exposed.sort_unstable_by_key(|&(p, price)| (std::cmp::Reverse(price), p));
    let mut points = std::collections::BTreeSet::new();
    for (i, &(p, _)) in exposed.iter().take(64).enumerate() {
        points.insert(p);
        // A cluster may straddle a road. The best center can be an empty cell.
        if i < 12 {
            for &(q, _) in exposed.iter().take(i) {
                if p.d(q) <= (2 * e.radius).pow(2) {
                    points.insert(Cell((p.0 + q.0) / 2, (p.1 + q.1) / 2));
                }
            }
        }
    }
    let mut best = None;
    for p in points {
        if !t.map.in_playfield(p)
            || !hostile_cell(t, p, e)
            || !commitments_clear(t, out, p, e.radius + 3)
        {
            continue;
        }
        let mut score = 0;
        let mut distance = 0i64;
        for &(q, amount) in &exposed {
            let d = p.d(q);
            if d <= e.radius.pow(2) {
                // Reserve the outermost cell for motion during command delivery.
                score += if d <= (e.radius - 1).pow(2) {
                    amount
                } else {
                    amount / 2
                };
                distance += i64::from(d);
            }
        }
        let rank = (score, std::cmp::Reverse(distance), p);
        if score >= 500 && best.is_none_or(|prev| rank > prev) {
            best = Some(rank);
        }
    }
    best.map(|(v, _, p)| (v, p))
}

/// Corroboration in the public view only. A production or transport
/// delivery can coincide with this window. Verify causality off-line.
pub(super) struct Watch {
    point: Cell,
    radius: i32,
    before: usize,
    until: u32,
}
impl Watch {
    pub(super) fn start(t: &Turn, p: Cell, radius: i32) -> Self {
        Self {
            point: p,
            radius,
            before: brutes(t).count(),
            until: t.w.frame.saturating_add(192),
        }
    }
    pub(super) fn observe(&self, t: &Turn, tasks: &mut Activity) -> bool {
        if t.w.frame > self.until {
            tasks.events.push("mutation_unconfirmed");
            return false;
        }
        if brutes(t).count() > self.before
            && brutes(t).any(|p| p.d(self.point) <= (self.radius + 1).pow(2))
        {
            tasks.events.push("mutation_arrival");
            return false;
        }
        true
    }
}
fn brutes<'a>(t: &'a Turn) -> impl Iterator<Item = Cell> + 'a {
    t.w.units
        .iter()
        .filter(|u| {
            crate::knowledge::contains_code(crate::knowledge::CodeSet::Brute, u.code)
                && u.category == "infantry"
        })
        .map(|u| u.pos)
}
