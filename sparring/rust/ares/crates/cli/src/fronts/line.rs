//! Respond to a compact armored contact before it overruns a local post.
//! Only visible vehicles of one owner contribute. Never pool distant lanes.
use super::*;
use crate::params::P;
pub(super) const LINE: usize = expedition::ESCORT + 8;

pub(super) fn assign(t: &Turn, members: &[Member], a: &mut Activity) {
    let k = t.policy.knobs;
    if !k.on("armor-line") || !k.on("formation") || !k.on("micro") || a.race.is_some() {
        return;
    }
    let threshold = k.get(P::ArmorLinePackCount) as usize;
    let radius = k.get(P::ArmorLinePackRadius);
    let support = k.get(P::ArmorLineSupportRadius);
    let visible = t
        .intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && crate::valuation::line(e.stats, e.object.category)
                && !e.stats.air
                && !e.stats.naval
                && e.stats.speed > 0
                && e.stats.primary.base > 0
        })
        .take(96)
        .collect::<Vec<_>>();
    if visible.len() < threshold {
        return;
    }
    let mut clusters = Vec::new();
    for e in &visible {
        let center = e.center();
        let count = visible
            .iter()
            .filter(|p| {
                text(p.object.raw, "owner") == text(e.object.raw, "owner")
                    && p.center().d(center) <= radius * radius
            })
            .count();
        if count >= threshold {
            clusters.push((Reverse(count), center));
        }
    }
    clusters.sort_unstable();
    let mut handled = Vec::<Cell>::new();
    for (_, enemy) in clusters {
        if handled.len() >= 4 {
            break;
        }
        if handled.iter().any(|p| p.d(enemy) <= 4 * radius * radius) {
            continue;
        }
        handled.push(enemy);
        // Prefer cover that can contribute to this contact. A lone distant
        // turret cannot pull a field army away from its own engagement.
        let posts =
            t.w.bases
                .iter()
                .filter(|b| b.pos.d(enemy) <= (support + 10).pow(2))
                .take(96)
                .filter_map(|&b| {
                    let s = t.book.profile(b);
                    let gun = s.primary.ground
                        && s.primary.base > 0
                        && (!s.powered || t.w.surplus.is_some_and(|p| p >= 0));
                    let cover = gun || s.can_occupy && s.occupy_fire || s.bunker;
                    (cover
                        || matches!(
                            t.book.kind(b.code),
                            Kind::ConYard | Kind::Factory | Kind::Refinery
                        ))
                    .then_some((b.pos.d(enemy).isqrt() - if cover { 6 } else { 0 }, b.pos))
                });
        let post = posts.min().map(|(_, p)| p);
        let eligible = |m: &&Member| {
            !a.occupied.contains(&m.id)
                && !a.braced.contains(&m.id)
                && !a.riders.contains_key(&m.id)
                && !a.psychic.contains_key(&m.id)
                && !a.breaking.contains(&m.id)
                && m.u.hp.unwrap_or(100) > 35
                && !t.intel.directive.trade.force.contains(&m.id)
                && !a.assignments.get(&m.id).is_some_and(|o| {
                    o.escort()
                        || matches!(o.role, Role::Withdraw | Role::Scout | Role::Raid)
                        || o.role == Role::Intercept
                            && o.focus
                                .is_some_and(|p| p.d(enemy) > 144 && p.d(m.u.pos) < 100)
                })
        };
        let candidates = members.iter().filter(eligible).copied().collect::<Vec<_>>();
        let armor = candidates
            .iter()
            .copied()
            .filter(|m| {
                crate::valuation::line(m.s, m.u.category)
                    && m.s.primary.base > 0
                    && (m.u.pos.d(enemy) <= support * support
                        || post.is_some_and(|p| m.u.pos.d(p) <= support * support))
            })
            .collect::<Vec<_>>();
        if armor.len() < 2 {
            continue;
        }
        let middle = formation::center(&armor);
        let center = if let Some(p) = post.filter(|p| p.d(middle) <= support * support) {
            let d = p.d(enemy).isqrt().max(1);
            Cell(p.0 + 2 * (enemy.0 - p.0) / d, p.1 + 2 * (enemy.1 - p.1) / d)
        } else {
            // A distant enemy parked at its own base is not a charge.
            if middle.d(enemy) > 144 {
                continue;
            }
            middle
        };
        if !t.map.in_playfield(center) {
            continue;
        }
        let mut line = armor
            .into_iter()
            .filter(|m| m.u.pos.d(center) <= support * support)
            .collect::<Vec<_>>();
        if line.len() < 2 {
            continue;
        }
        line.sort_by_key(|m| (m.u.pos.d(center), m.id));
        line.truncate(18);
        let screens = candidates
            .iter()
            .filter(|m| {
                m.u.category == "infantry"
                    && combatant(t.book, m.u.code)
                    && m.s.primary.base > 0
                    && m.s.speed > 0
                    && m.u.pos.d(center) <= support.min(14).pow(2)
            })
            .take(6);
        for (i, m) in line.iter().chain(screens).enumerate() {
            let mut order = Assignment::new(Role::Cover, center, i, LINE);
            // Keep the emergency responders' role and group identity so the
            // coordinated exit planner can still pull out a losing column.
            if let Some(prior) = a.assignments.get(&m.id) {
                order.group = prior.group;
                if prior.role == Role::Intercept {
                    order.role = Role::Intercept;
                }
            }
            order.focus = Some(enemy);
            a.assignments.insert(m.id, order);
            a.braced.insert(m.id);
        }
        a.events.push("armor_line");
    }
}
