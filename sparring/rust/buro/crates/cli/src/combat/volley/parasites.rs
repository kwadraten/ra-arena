//! Intercept a visible parasite before it can jump. The selected attack must
//! already be in the fighter's legal, assignment-filtered menu. After a jump
//! the target vanishes and only the repair controller handles the host.
use super::*;

/// Time to reach jump range of the closest susceptible vehicle. A remote
/// parasite must not stop a column. No hidden contact can create a deadline.
pub(super) fn incoming<'a>(t: &Turn<'_, 'a>, timing: bool) -> Vec<(i32, &'a str)> {
    if !timing || !t.policy.knobs.on("parasite-fire") || t.w.limit == 0 {
        return Vec::new();
    }
    let mut threats = Vec::new();
    for enemy in t
        .intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && !e.stats.naval
                && !e.stats.explodes
                && [e.stats.primary, e.stats.secondary]
                    .iter()
                    .any(|slot| slot.effect == Effect::Parasite && !slot.grapple)
                && t.w.enemy(e.object.id)
        })
        .take(32)
    {
        let Some(deadline) =
            t.w.units
                .iter()
                .filter(|u| {
                    u.category == "vehicle"
                        && u.raw["parasite"] != true
                        && u.pos.d(enemy.center()) <= 16 * 16
                })
                .filter_map(|&u| {
                    let vehicle = t.book.profile(u);
                    if !enemy.stats.can_parasite(&vehicle) {
                        return None;
                    }
                    let jump = enemy.stats.selected(&vehicle)?;
                    let gap = point(u.pos).distance(point(enemy.center()));
                    let eta = (gap - jump.range).max(0) / enemy.stats.speed.max(1);
                    (!jump.grapple && eta <= jump.reload.clamp(32, 96)).then_some(eta)
                })
                .min()
        else {
            continue;
        };
        threats.push((deadline, enemy.object.id));
    }
    threats.sort_by_key(|&(eta, _)| eta);
    threats
}

/// Preserve committed shots, special moves, and atomic pairs. Only exchange
/// ordinary movement for a complete volley that can arrive by the deadline.
pub(super) fn screen<'a>(
    t: &Turn,
    fighters: &[Fighter<'a>],
    threats: &[(i32, &str)],
    plan: &mut BTreeMap<Actor, Intent<'a>>,
    budget: &Budget,
    tasks: &mut Activity,
    report: &Report,
) {
    let mut slots = t.w.limit;
    for &(deadline, alias) in threats {
        if slots == 0 {
            break;
        }
        let Some(target) = t.intel.by_id(alias) else {
            continue;
        };
        let mut safe = t.impact_filter(target.object);
        let mut shots = Vec::new();
        for f in fighters.iter().take(192) {
            let Some(movement) = plan.get(&f.id) else {
                continue;
            };
            if !(matches!(movement, Intent::Route(..))
                || matches!(movement, Intent::Offered(o) if o["kind"]=="move"))
                || f.ready > 0
                || f.u.raw["weaponReady"] != true
                || f.stats.air
                || f.stats.naval
                || report.crossings.contains_key(&f.id)
                || report.forecast.paired(f.id)
                || tasks.occupied.contains(&f.id)
                || tasks.psychic.contains_key(&f.id)
                || tasks.assignments.get(&f.id).is_some_and(|o| {
                    o.hard_trade || o.bypass || o.role == crate::fronts::Role::Withdraw
                })
            {
                continue;
            }
            let Some(&c) = f.targets.iter().find(|c| c.t.object.id == alias) else {
                continue;
            };
            if c.d > c.h.range
                || c.t.stats.explodes
                || f.stats.selected(&c.t.stats).is_none_or(|w| !safe(w))
            {
                continue;
            }
            let Some(s) = shot(f, c, true) else {
                continue;
            };
            let timely: i32 = s
                .impacts()
                .filter(|(at, _)| *at <= deadline)
                .map(|(_, amount)| amount)
                .sum();
            if timely > 0 {
                shots.push((f.id, s, timely));
            }
        }
        let Some((_, first, _)) = shots.first() else {
            continue;
        };
        let need = first.hp - budget.by(alias, deadline);
        if need <= 0 {
            continue;
        }
        shots.sort_by_key(|&(id, s, damage)| (Reverse(damage.min(need)), s.time, id));
        let mut total = 0;
        for (i, &(_, _, damage)) in shots.iter().take(slots).enumerate() {
            total += damage;
            if total >= need {
                for &(id, s, _) in &shots[..=i] {
                    plan.insert(id, s.target.intent);
                }
                slots -= i + 1;
                tasks.events.push("parasite_intercept");
                break;
            }
        }
    }
}
