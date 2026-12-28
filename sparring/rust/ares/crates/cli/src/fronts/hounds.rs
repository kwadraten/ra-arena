//! Vehicles that go for a desolator before he reaches the men in the trench.
//! He shoots one cell farther than a rifleman who lies down, kills one man
//! with every shot and walks ahead of the tanks. Two of them emptied a trench
//! of six men. His beam hardly scratches a vehicle, and two light ones with
//! missiles kill him while he aims for the second time.
use super::*;
use crate::{
    execute::{Intent, Plan},
    world::text,
};

/// Cells from an own house or a man in his trench within which he is met.
const MEET: i32 = 18;
/// Cells from which vehicles come.
const CALL: i32 = 26;
/// Tanks around him that would shoot the hounds first, and in which circle.
const GUARD: (usize, i32) = (3, 7);
/// Frames in which he should be dead, and vehicles at most for that.
const QUICK: i32 = 120;
const PACK: usize = 4;
/// Share of the health that his weapon may take from a hound with each shot.
const SCRATCH: i32 = 8;

/// The best vehicles against one of them: everybody who comes in time, those
/// first who hurt him most. `rates` are frames until each alone has killed him
/// and squared cells to him.
fn pack(rates: &[(i32, i32)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rates.len())
        .filter(|&i| rates[i].0 > 0 && rates[i].1 <= CALL * CALL)
        .collect();
    // A cell of the way costs a light vehicle about ten frames.
    order.sort_by_key(|&i| (rates[i].0 + 10 * rates[i].1.isqrt(), i));
    let mut speed = 0.0;
    let mut out = Vec::new();
    for i in order {
        if out.len() == PACK || speed * f64::from(QUICK) >= 1.0 {
            break;
        }
        speed += 1.0 / f64::from(rates[i].0);
        out.push(i);
    }
    out
}

/// Frames that this weapon needs for him alone, or nothing if it is useless.
fn frames(own: &Stats, foe: &Stats, hp: i32) -> i32 {
    let hit = own.primary.damage(foe);
    if hit <= 0 || own.primary.reload <= 0 || own.primary.range < 4 * 256 {
        return 0;
    }
    let left = (foe.full * hp / 100).max(1);
    (left + hit - 1) / hit * own.primary.reload
}

impl Commander {
    /// Runs before the men get their orders, so nobody else sends them away.
    pub fn hound<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("hounds") || t.policy.maritime() {
            return;
        }
        let men: Vec<Cell> = (t.ids.units.values())
            .filter(|u| self.trench.holds(u.id))
            .map(|u| u.pos)
            .collect();
        let close = |p: Cell| {
            let mut places = t.w.bases.iter().map(|b| b.pos).chain(men.iter().copied());
            places.any(|q| q.d(p) <= MEET * MEET)
        };
        let mut prey: Vec<&crate::strategic::Target> = (t.intel.targets.iter())
            .filter(|e| e.enemy && e.object.category == "infantry")
            .filter(|e| eruption::erupts(&e.stats) && close(e.center()))
            .filter(|e| {
                let guards = t.intel.targets.iter().filter(|g| {
                    g.enemy
                        && g.object.category == "vehicle"
                        && !g.miner
                        && g.danger > 0
                        && g.center().d(e.center()) <= GUARD.1 * GUARD.1
                });
                guards.count() < GUARD.0
            })
            .collect();
        let way = |p: Cell| men.iter().map(|m| m.d(p)).min().unwrap_or(i32::MAX);
        prey.sort_by_key(|e| (way(e.center()), e.object.id));
        for e in prey {
            let mut free: Vec<(Actor, Object, Stats)> = Vec::new();
            for (&id, &u) in &t.ids.units {
                if u.category != "vehicle"
                    || a.occupied.contains(&id)
                    || t.ids.slot_only(id)
                    || t.book.has_role(u.code, crate::rules::Role::Miner)
                    || t.book.has_role(u.code, crate::rules::Role::Mcv)
                    || u.hp.unwrap_or(100) < 40
                {
                    continue;
                }
                let s = a.unit_profile(t, id, u);
                let harm = e.stats.primary.damage(&s).max(0) * SCRATCH;
                if !s.air && s.primary.ground && harm <= 2 * s.full.max(1) {
                    free.push((id, u, s));
                }
            }
            let hp = e.object.hp.unwrap_or(100).max(1);
            let rates: Vec<(i32, i32)> = (free.iter())
                .map(|(_, u, s)| (frames(s, &e.stats, hp), u.pos.d(e.center())))
                .collect();
            for i in pack(&rates) {
                let (id, u, _) = free[i];
                a.occupied.insert(id);
                a.events.push("hound");
                if text(u.raw, "target") == e.object.id && t.w.frame % 64 >= 16 {
                    continue;
                }
                let shot = (t.w.actions(u))
                    .find(|x| text(x, "kind") == "attack" && text(x, "target") == e.object.id);
                if let Some(x) = shot {
                    out.push((205, Intent::Offered(x)));
                } else if u.raw["moving"] != true || t.w.frame % 48 < 16 {
                    out.push((205, Intent::Route(u, e.center(), true)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_quick_vehicles_are_enough_and_slow_ones_come_together() {
        let missile = (150, 25);
        let tank = (900, 25);
        assert_eq!(pack(&[tank, missile, tank, missile]), [1, 3]);
        assert_eq!(pack(&[tank; 6]).len(), PACK, "nobody else is here");
        assert_eq!(pack(&[(50, 25), missile]), [0], "a gunner does it alone");
        assert!(pack(&[(150, (CALL + 1) * (CALL + 1)), (0, 9)]).is_empty());
        // One beside him is worth more than a faster one far away.
        assert_eq!(pack(&[(80, 400), (120, 4)]), [1]);
    }
}
