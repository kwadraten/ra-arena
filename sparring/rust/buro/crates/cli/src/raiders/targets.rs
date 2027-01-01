//! Avoid competing with our guns for a building about to fall. The
//! approach estimate is deliberately short. Shots outside the present
//! firing line and opponents' hidden cash are not observations.
use super::*;
use buro_search::SCALE;

fn survives(t: &Turn, x: Target, from: Cell, speed: i32, spy: bool) -> bool {
    let health = x.stats.hp(x.object);
    if x.object.hp.is_none() || health <= 0 {
        return true;
    }
    let travel = gap(x.center(), x.stats.footprint, from)
        .saturating_sub(2)
        .max(0)
        * SCALE
        / speed.max(1);
    let horizon = (travel + if spy { 64 } else { 192 }).min(320);
    let mut incoming = 0_i64;
    for &u in &t.w.units {
        if u.raw["targetInRange"] != true || u.hp == Some(0) || text(u.raw, "target") != x.object.id
        {
            continue;
        }
        let shot = t.book.profile(u).hit(&x.stats);
        if shot.reload <= 0 || shot.damage <= 0 {
            continue;
        }
        // Count only complete cycles. One visible hit does not imply
        // that a distant group can keep shooting for our entire trip.
        incoming += i64::from(shot.damage) * i64::from(horizon / shot.reload);
        if incoming >= i64::from(health) {
            return false;
        }
    }
    true
}

pub(super) fn spy_target(
    t: &Turn,
    a: &Activity,
    base: Cell,
    from: Cell,
    speed: i32,
    keep: Option<Cell>,
) -> Option<(Cell, i32)> {
    t.intel
        .targets
        .iter()
        .copied()
        .filter_map(|x| {
            let p = x.center();
            if far(p, base, BASE) || a.assault_sites.contains(&p) {
                return None;
            }
            let value = crate::infiltration::quote(t, x)?;
            if !exposed(t, p, true) || !survives(t, x, from, speed, true) {
                return None;
            }
            let distance = gap(p, x.stats.footprint, from);
            let score = value - distance * 12 + if keep == Some(p) { 160 } else { 0 };
            Some((score, std::cmp::Reverse(p), value))
        })
        .max()
        .map(|(_, p, v)| (p.0, v))
}

pub(super) fn capture(
    t: &Turn,
    a: &Activity,
    goals: &[Goal],
    car: Object,
    keep: Cell,
) -> Option<Cell> {
    let speed = t.book.profile(car).speed;
    goals
        .iter()
        .filter_map(|g| {
            if a.assault_sites.contains(&g.at) {
                return None;
            }
            let x = t.intel.by_id(g.id)?;
            if !survives(t, x, car.pos, speed, false) {
                return None;
            }
            let priority = worth(g.kind)
                + if t.policy.raid.mass && g.kind == Kind::Barracks {
                    48
                } else {
                    0
                }
                + if g.at == keep { 10 } else { 0 };
            Some((gap(g.at, g.shape, car.pos) - priority, g.at))
        })
        .min()
        .map(|(_, p)| p)
}

// The driver's door check is performed again at disembarkation.
pub(crate) fn enterable(t: &Turn, x: Target, spy: bool) -> bool {
    if spy {
        crate::infiltration::quote(t, x).is_some()
    } else {
        x.stats.capturable && t.book.single_engineer(x.object.hp)
    }
}
