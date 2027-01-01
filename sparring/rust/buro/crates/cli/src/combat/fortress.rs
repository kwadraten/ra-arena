//! Close vehicle passes by open-topped omni crushers. Distant contacts
//! stay with the formation. The common pass ledger owns the command.
use super::*;

const HORIZON: i32 = 112;

fn travel(s: Stats, from: Cell, to: Cell) -> i32 {
    let rate = s.speed.max(1);
    (point(from).distance(point(to)) + rate - 1) / rate
}

fn entry_time(s: Stats, from: Cell, to: Cell) -> i32 {
    // An observed position is cell-centred. We need entry into the
    // occupied cell, not arrival at its centre. Keep at least a tick.
    (travel(s, from, to) - SCALE / s.speed.max(1)).max(16)
}

fn clear(t: &Turn, from: Cell, to: Cell) -> bool {
    if !t.map.can_cross(from, to) || t.intel.knowledge.avoid(from, to) {
        return false;
    }
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let n = dx.abs().max(dy.abs());
    (1..n).all(|i| {
        let p = Cell(from.0 + dx * i / n, from.1 + dy * i / n);
        t.map.can_cross(from, p)
            && !t.map.obstruction(p)
            && !t
                .w
                .units
                .iter()
                .any(|u| u.category == "vehicle" && u.pos == p)
    })
}

fn escaping(t: &Turn, from: Cell, s: Stats, x: Target, eta: i32) -> bool {
    let to = x.center();
    // An adjacent target can be crossed before its next turn. Avoid a
    // tail chase when a track places the next intercept outside reach.
    if from.d(to) <= 2 {
        return false;
    }
    let prediction = t
        .intel
        .knowledge
        .contacts
        .iter()
        .find(|c| {
            c.cell == to
                && c.seen == t.w.frame
                && c.code == x.object.code
                && c.owner == text(x.object.raw, "owner")
        })
        .and_then(|c| crate::memory::projected_after(c, t.w.frame, x.stats.speed, eta as u32));
    if let Some(p) = prediction {
        travel(s, from, p) > eta + 16 || p.d(to) > 4 && p.d(from) >= to.d(from)
    } else {
        x.stats.speed > s.speed && x.object.raw["moving"] == true
    }
}

/// A small conventional death blast fits inside the hull margin. A
/// collision need not detonate it. Never rely on that for a sizeable
/// blast, a self-destruct weapon or an unknown warhead.
fn collision_margin(hull: &Stats, target: &Stats) -> Option<i32> {
    if target.primary.suicide || target.secondary.suicide {
        return None;
    }
    if !target.explodes {
        return Some(0);
    }
    let death = target.death;
    let blast = target.blast(hull);
    (death.conventional_damage()
        && (1..=SCALE / 2).contains(&blast.radius)
        && (1..=hull.full / 5).contains(&blast.damage))
    .then_some(blast.damage)
}

fn cost(t: &Turn, v: Object, s: Stats, victim: Target, eta: i32) -> Option<i32> {
    let to = victim.center();
    let hp = s.hp(v);
    let cargo = v
        .occupants()
        .unwrap_or_else(|| i32::from(t.w.loaded(v)))
        .clamp(0, 5);
    let blast = collision_margin(&s, &victim.stats)?;
    let reserve = (s.full / 4).max(blast + s.full / 12) + s.full * cargo / 20;
    if hp <= reserve {
        return None;
    }
    let mut incoming = 0_i64;
    for x in &t.intel.targets {
        if !x.enemy || x.object.hp == Some(0) || x.center().d(to) > 24 * 24 {
            continue;
        }
        let h = x.stats.hit(&s);
        if h.damage <= 0 || h.range <= 0 {
            continue;
        }
        let d = point(x.center())
            .distance(point(v.pos))
            .min(point(x.center()).distance(point(to)));
        // Allow a nearby mobile defender to join the line. Do not
        // extrapolate an entire army converging from the fog.
        if d > h.range + (x.stats.speed.max(0) * eta).min(2 * SCALE) {
            continue;
        }
        // Always allow a first volley. Burst shots take time. The
        // intended victim fires up to entry, its escorts can keep
        // firing for the short interval of overlap.
        let fire = crate::ballistics::sustained(h, 0);
        let horizon = eta
            + if x.object.id == victim.object.id {
                0
            } else {
                8
            };
        let cycles = 1 + horizon as u32 / fire.reload.max(1);
        incoming += i64::from(fire.damage) * i64::from(cycles);
        if incoming >= i64::from(hp - reserve) {
            return None;
        }
    }
    Some((incoming * i64::from(s.price.max(1)) / i64::from(s.full.max(1))).min(100_000) as i32)
}

fn bid(t: &Turn, v: Object, s: Stats, x: Target) -> Option<i32> {
    let from = v.pos;
    let to = x.center();
    let reach = t.policy.knobs.get(P::CrushReachCells).clamp(0, 20);
    if !x.enemy
        || x.object.category != "vehicle"
        || x.stats.aircraft
        || x.stats.naval
        || !x.stats.body_known
        || x.stats.omni_crush_resistant
        || x.object.hp.is_none_or(|p| p <= 0)
        || !s.definitely_crushes(&x.stats)
        || !(1..=reach * reach).contains(&from.d(to))
    {
        return None;
    }
    let eta = entry_time(s, from, to);
    if eta > HORIZON || !clear(t, from, to) || escaping(t, from, s, x, eta) {
        return None;
    }
    let gun = s.hit(&x.stats);
    let hp = x.stats.hp(x.object);
    if gun.damage >= hp && gun.range >= point(from).distance(point(to)) {
        return None;
    }
    let loss = cost(t, v, s, x, eta)?;
    let value = x.stats.price.clamp(0, 10_000) * x.object.hp.unwrap_or(0).clamp(0, 100) / 100;
    // At point blank the exchange also removes an active weapon.
    let pressure = x.stats.hit(&s).damage.clamp(0, 200);
    let gain = value + pressure - loss - eta * 2;
    (gain > 0).then_some(gain)
}

pub(super) fn hold(t: &Turn, v: Object, x: Target, age: u32) -> bool {
    let s = t.book.profile(v);
    if !s.fortress() || x.object.category != "vehicle" {
        return age < 64;
    }
    age < HORIZON as u32 + 32
        && t.policy.knobs.on("micro")
        && s.speed > 0
        && t.intel.targets.len() <= 256
        && t.w.units.len() <= 512
        && v.hp.is_some_and(|p| p > t.policy.knobs.get(P::CrushMinHp))
        && bid(t, v, s, x).is_some()
}

/// move_target steers towards the cell at issue time. A late correction
/// can spend the remaining approach time but cannot buy a new horizon.
pub(super) fn correct(t: &Turn, v: Object, x: Target, p: &Pass) -> bool {
    let age = t.w.frame.saturating_sub(p.at);
    let s = t.book.profile(v);
    let from = v.pos;
    let goal = x.center();
    // A one-cell lateral step increases squared distance even when
    // the target has not retreated along the approach. Only a positive
    // projection on the original approach can start a tail chase.
    let receding =
        (goal.0 - p.goal.0) * (p.goal.0 - from.0) + (goal.1 - p.goal.1) * (p.goal.1 - from.1) > 0;
    v.can("move_target")
        && age.saturating_add(entry_time(s, from, goal) as u32) <= HORIZON as u32 + 32
        && !(x.stats.speed > s.speed && receding && goal.d(from) > 2)
}

pub(super) fn choose<'a>(
    t: &Turn<'_, 'a>,
    v: Object<'a>,
    s: Stats,
    report: &Report,
    passes: &BTreeMap<Actor, Pass>,
) -> Option<Target<'a>> {
    if !t.policy.knobs.on("micro")
        || !s.fortress()
        || !v.can("move_target")
        || s.speed <= 0
        || v.hp.is_none_or(|p| p <= t.policy.knobs.get(P::CrushMinHp))
        || t.intel.targets.len() > 256
        || t.w.units.len() > 512
    {
        return None;
    }
    t.intel
        .targets
        .iter()
        .copied()
        .filter_map(|x| {
            let score = bid(t, v, s, x)?;
            if passes
                .values()
                .chain(report.crossings.values().map(|(_, p)| p))
                .any(|p| p.goal == x.center())
            {
                return None;
            }
            Some((score, Reverse(v.pos.d(x.center())), Reverse(x.center()), x))
        })
        .max_by_key(|(value, d, p, _)| (*value, *d, *p))
        .map(|(_, _, _, x)| x)
}

#[cfg(test)]
mod tests;
