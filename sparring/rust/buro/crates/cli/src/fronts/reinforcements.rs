//! Keep a newly landed platoon on its local objective. Response, evacuation,
//! specialty tasks and immediate legal shots always have first refusal.
use super::*;

pub(super) fn deploy(t: &Turn, members: &[Member], a: &mut Activity) {
    if a.drops.landed.is_empty() {
        return;
    }
    let mut zones = BTreeMap::<_, Vec<_>>::new();
    for m in members {
        if let Some(&zone) = a.drops.landed.get(&m.id)
            && !a.assignments.contains_key(&m.id)
        {
            zones.entry(zone).or_default().push(m);
        }
    }
    for (zone, group) in zones {
        let armor: Vec<_> = members
            .iter()
            .copied()
            .filter(|m| m.core() && m.u.pos.d(zone) <= 144)
            .take(24)
            .collect();
        let sheltered = t.w.bases.iter().any(|b| zone.d(b.pos) <= 144);
        let target = t
            .intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy
                    && e.stats.building
                    && e.center().d(zone) <= 144
                    && !t.intel.knowledge.avoid(zone, e.center())
                    && group.iter().any(|m| m.s.hit(&e.stats).damage > 0)
            })
            .max_by_key(|e| {
                (
                    e.priority().clamp(0, 5000) - zone.d(e.center()).isqrt() * 100,
                    Reverse(e.center()),
                )
            });
        let (role, goal, tag) = if sheltered {
            (Role::Cover, zone, "drop_guard")
        } else if armor.len() >= 2 {
            let center = formation::center(&armor);
            let p = Cell((2 * zone.0 + center.0) / 3, (2 * zone.1 + center.1) / 3);
            let goal = if t.map.walk(p) && !t.intel.knowledge.avoid(zone, p) {
                p
            } else {
                zone
            };
            (Role::Cover, goal, "drop_screen")
        } else if group.len() >= 2
            && let Some(e) = target
        {
            (Role::Raid, e.center(), "drop_local_raid")
        } else {
            continue;
        };
        for (j, m) in group.iter().enumerate() {
            let mut job = Assignment::new(role, goal, j, 0);
            if role == Role::Raid {
                job.focus = Some(goal)
            }
            a.assignments.insert(m.id, job);
        }
        a.events.push(tag);
    }
}
