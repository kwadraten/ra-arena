//! Capability-derived unit valuation shared by planners.
//! Values come from weapon profiles and durability when the rule entry is
//! complete; cost is only a fallback for rule-less/special entries.
use crate::rules::Stats;
use crate::strategic::price;
use buro_search::SCALE;

const K: i64 = 140; // scale sqrt(dps * hp) into price-like magnitude

fn dense(s: Stats, air: bool) -> i32 {
    let p = s.lanchester_profile(0);
    let row = if air { p.vs_air_dps } else { p.vs_ground_dps };
    let sum: i32 = row.iter().take(6).sum();
    sum / 6
}

pub fn ground_dps(s: Stats) -> i32 {
    dense(s, false)
}

pub fn air_dps(s: Stats) -> i32 {
    dense(s, true)
}

/// Maximum weapon reach rounded to whole map cells.
pub fn range_cells(s: Stats, air: bool) -> i32 {
    s.guns(air)
        .map(|w| (w.range + SCALE / 2) / SCALE)
        .max()
        .unwrap_or(0)
}

/// Full-health strength derived from offensive output and durability.
/// Support/special entries without direct damage keep a cost-based fallback.
pub fn intrinsic(s: Stats) -> i64 {
    let offense = ground_dps(s).max(0) as f64 + air_dps(s).max(0) as f64 * 0.35;
    if s.body_known && s.full > 1 && offense > 0.0 {
        let raw = (offense * f64::from(s.full)).sqrt();
        return (raw * K as f64 / 100.0).round().max(1.0) as i64;
    }
    i64::from(price(s))
}

pub fn strength(s: Stats, health: i32) -> i32 {
    let h = health.clamp(0, 100);
    (intrinsic(s) * i64::from(h) / 100).clamp(0, 100_000) as i32
}

/// Mobile combatant that belongs on the main line rather than a specialist
/// screen, transport, worker or support role.
pub fn line(s: Stats, category: &str) -> bool {
    if s.building
        || s.naval && !s.amphibious
        || s.spy
        || s.engineer
        || s.demolition
        || s.organic
        || s.primary.suicide
        || s.secondary.suicide
    {
        return false;
    }
    if category == "infantry" {
        return false;
    }
    if s.air || s.aircraft {
        return false;
    }
    // An omni crusher can anchor the armoured line even with no
    // passenger weapon or when a mobile gunner has only AA fire.
    if s.fortress() {
        return s.body_known && s.speed > 0;
    }
    if s.seats > 0 && !s.gunner {
        return false;
    }
    let p = s.lanchester_profile(0);
    if p.can_hit_ground {
        return true;
    }
    s.primary.spawner
        || s.secondary.spawner
        || s.control_slots > 0
        || (s.speed > 0
            && s.primary.range == 0
            && s.secondary.range == 0
            && s.full > 1
            && s.body_known)
}

/// Damage per 1000 frames against a concrete target, including burst spacing.
pub fn output(s: Stats, target: &Stats) -> i64 {
    let h = s.hit(target);
    if h.damage <= 0 || h.reload <= 0 {
        return 0;
    }
    let shots = i64::from(h.burst.max(1));
    i64::from(h.damage) * shots * 1000 / (i64::from(h.reload) + (shots - 1) * 4)
}

pub fn anti_air(s: Stats) -> (i32, i32) {
    (air_dps(s), range_cells(s, true))
}

#[cfg(test)]
mod tests;
