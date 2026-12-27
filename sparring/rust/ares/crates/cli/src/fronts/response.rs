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
        || (s.organic && crate::valuation::range(s, false) >= 5)
        || (s.full <= 220 && s.primary.base >= 100)
}
pub(super) fn needed(
    t: &Turn,
    a: &mut Activity,
    members: &[Member],
    previous: &BTreeMap<Actor, Route>,
) -> usize {
    let important = assets(t);
    let mut danger = Vec::new();
    for &e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && !e.stats.building)
        .take(256)
    {
        let special = vulnerable(e);
        if !special && (e.danger <= 0 || e.miner) {
            continue;
        }
        let p = e.center();
        let future = lead(t, e);
        let (d, site) = important
            .iter()
            .copied()
            .map(|q| (q.d(p), q))
            .min()
            .unwrap_or((i32::MAX, t.w.home));
        let toward = site.d(future) < d;
        let reach = e.stats.primary.range.max(e.stats.secondary.range) / SCALE;
        let warning = (reach + if toward || special { 15 } else { 9 }).clamp(10, 32);
        if d > warning * warning && !a.rear_alarm.is_some_and(|q| p.d(q) <= 400) {
            continue;
        }
        let eta = (point(p).distance(point(site)) - reach * SCALE).max(0) / e.stats.speed.max(1);
        let weight = i32::from(special) * 5200
            + i32::from(d < 49) * 4000
            + e.danger.min(1200)
            + crate::valuation::strength(e.stats, e.object.hp.unwrap_or(100)).min(3000)
            + i32::from(toward) * 420
            - eta.min(800);
        danger.push((Reverse(weight), p, site, e));
    }
    danger.sort_by_key(|&(s, p, q, _)| (s, p, q));
    let mut lines = Vec::new();
    for (_, p, site, e) in danger {
        if lines.iter().any(|(q, _, s): &(Cell, Cell, Target)| {
            q.d(p) <= 25 && s.stats.air == e.stats.air && vulnerable(*s) == vulnerable(e)
        }) {
            continue;
        }
        lines.push((p, site, e));
        if lines.len() >= 6 {
            break;
        }
    }
    let mut demand = vec![];
    for &(p, site, e) in &lines {
        let mut hp = 0;
        let mut value = 0;
        let mut count = 0;
        for f in t
            .intel
            .targets
            .iter()
            .filter(|f| {
                f.enemy
                    && f.center().d(p) <= 49
                    && !f.stats.building
                    && f.stats.air == e.stats.air
                    && (f.danger > 0 || vulnerable(**f))
            })
            .take(24)
        {
            hp += f.stats.hp(f.object).min(10000);
            value += crate::valuation::strength(f.stats, f.object.hp.unwrap_or(100)).min(6000);
            count += 1;
        }
        let mut need = ((value + 749) / 750).max((hp + 399) / 400).clamp(1, 14) as usize;
        if vulnerable(e) {
            need = need.max(2)
        }
        if count <= 1 && !vulnerable(e) && e.object.category == "infantry" {
            need = 1
        }
        let local = members
            .iter()
            .filter(|m| m.u.pos.d(site) < 196)
            .map(Member::strength)
            .sum::<i32>();
        let guns =
            t.w.bases
                .iter()
                .filter(|b| b.pos.d(site) < 144)
                .map(|&b| {
                    let s = t.book.profile(b);
                    let h = s.hit(&e.stats);
                    if h.damage > 0
                        && h.range + SCALE * 4 >= point(b.pos).distance(point(p))
                        && (!s.powered || t.w.surplus.is_some_and(|v| v >= 0))
                    {
                        crate::valuation::strength(s, b.hp.unwrap_or(100)).min(6000)
                    } else {
                        0
                    }
                })
                .sum::<i32>();
        // Stay inside supporting range if the group would otherwise trickle out.
        let hold = p.d(site) > 49 && local + guns < value && !vulnerable(e);
        // Local groups get the first call. Only count members that can
        // actually respond in this sector and against this target class.
        if t.policy.knobs.on("squads") {
            let covering = members
                .iter()
                .filter(|m| {
                    a.assignments.get(&m.id).is_some_and(|o| {
                        o.group.is_some()
                            && o.role == Role::Intercept
                            && o.focus.is_some_and(|q| p.d(q) <= 100)
                    }) && (m.s.hit(&e.stats).damage > 0 || m.s.can_control(&e.stats))
                        && m.u.pos.d(p) <= 24 * 24
                })
                .count();
            need = need.saturating_sub(covering);
        }
        demand.push((need, hold));
    }
    // One response per front before any front can claim additional units.
    for first in [true, false] {
        for (&(p, site, e), &(need, hold)) in lines.iter().zip(&demand) {
            let n = if first {
                need.min(1)
            } else {
                need.saturating_sub(1)
            };
            if n == 0 {
                continue;
            }
            if hold {
                let mut close = members
                    .iter()
                    .filter(|m| !a.assignments.contains_key(&m.id) && m.s.hit(&e.stats).damage > 0)
                    .collect::<Vec<_>>();
                close.sort_by_key(|m| (m.u.pos.d(site), m.id));
                for (j, m) in close.into_iter().take(n).enumerate() {
                    let goal = Cell(
                        site.0 + 3 * (p.0 - site.0).signum(),
                        site.1 + 3 * (p.1 - site.1).signum(),
                    );
                    a.assignments
                        .insert(m.id, Assignment::new(Role::Cover, goal, j, 0));
                }
            } else {
                send(
                    t,
                    members,
                    &mut a.assignments,
                    Sortie::Intercept,
                    e,
                    n,
                    previous,
                );
            }
        }
    }
    lines.len()
}
