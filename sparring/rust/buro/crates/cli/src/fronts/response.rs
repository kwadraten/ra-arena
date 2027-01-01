//! Defend clusters of productive buildings. The nearest units buy time,
//! other groups can keep their assignments while local coverage is sufficient.
use super::*;
#[derive(Clone, Copy)]
pub(super) struct Hub {
    pub pos: Cell,
    pub value: i32,
    pub support: i32,
    pub count: i32,
}
fn anchor(hubs: &mut Vec<Hub>, p: Cell, priority: i32) {
    if let Some(h) = hubs
        .iter_mut()
        .filter(|h| h.pos.d(p) <= 169)
        .min_by_key(|h| h.pos.d(p))
    {
        h.value += priority;
        h.count += 1;
    } else if hubs.len() < 16 {
        hubs.push(Hub {
            pos: p,
            value: priority,
            support: 0,
            count: 1,
        })
    }
}
pub(super) fn districts(t: &Turn, a: &Activity) -> Vec<Hub> {
    let mut hubs = Vec::new();
    let mut buildings =
        t.w.bases
            .iter()
            .filter_map(|&b| {
                let code = b.code;
                let value = match t.book.kind(code) {
                    Kind::ConYard => 3600,
                    Kind::Factory | Kind::Lab => 2750,
                    Kind::Refinery => 2450,
                    Kind::Power | Kind::Barracks => 780,
                    _ if TECH.contains(&code) => 1550,
                    _ => return None,
                };
                Some((Reverse(value), b.pos))
            })
            .collect::<Vec<_>>();
    buildings.sort_unstable();
    for (Reverse(v), p) in buildings {
        anchor(&mut hubs, p, v)
    }
    if let Some(p) = a.rear_alarm {
        anchor(&mut hubs, p, 2600)
    }
    if let Some(p) = a.bridgehead {
        anchor(&mut hubs, p, 2800)
    }
    for h in &mut hubs {
        for &b in t.w.bases.iter().filter(|b| b.pos.d(h.pos) <= 144).take(48) {
            let stats = a
                .positions
                .get(&b.pos)
                .copied()
                .unwrap_or_else(|| t.book.profile(b));
            if stats.primary.ground
                && stats.primary.base > 0
                && (!stats.powered || t.w.surplus.is_some_and(|v| v >= 0))
            {
                h.support += crate::valuation::strength(stats, b.hp.unwrap_or(100)).min(2400);
            }
        }
    }
    if hubs.is_empty() {
        anchor(&mut hubs, t.w.home, 1000)
    }
    hubs.sort_by_key(|h| (Reverse(h.value - h.support / 2), h.pos));
    hubs
}
pub(super) fn vulnerable(e: Target) -> bool {
    let s = e.stats;
    s.engineer
        || s.spy
        || s.demolition
        || s.seats > 0 && s.air
        || s.control_slots > 0
        || s.primary.spawner
        || s.secondary.spawner
        || s.primary.suicide
        || s.secondary.suicide
        || s.primary.effect == crate::rules::Effect::Parasite
        || s.secondary.effect == crate::rules::Effect::Parasite
        || s.air
        || s.naval
        || (s.organic && crate::valuation::range_cells(s, false) >= 5)
        || (s.full <= 220 && s.primary.base >= 100)
}
