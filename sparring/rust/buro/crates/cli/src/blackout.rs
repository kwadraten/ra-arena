//! Estimate a temporary zero-output interval from public production only.
//! Actual power still controls readiness and throughput. No hidden identity,
//! infiltrator, passenger count or source of an outage is inferred.
use crate::{
    combat::{Activity, Turn},
    world::{Cell, num},
};
use std::collections::BTreeSet;

const STEP: u32 = 16;

#[derive(Default, Clone, Copy)]
pub struct Grid {
    estimate: Option<i32>,
    pub unexplained: bool,
}

impl Grid {
    /// Only for deciding whether to order *another* generator.
    pub fn expansion_slack(self, real: i32) -> i32 {
        real.max(self.estimate.unwrap_or(real))
    }
}

#[derive(Default)]
pub struct Blackout {
    last: Option<u32>,
    shield: Option<u32>,
    until: Option<u32>,
    grid: Grid,
    producing: i32,
    sources: BTreeSet<(Cell, String)>,
}

// Own health is rounded to nearest 5% in NativeView.cs. Subtract 2.5%
// before truncating nominal output. Native production scales
// Power plus absorber cargo by actual health. Cargo of a bio reactor
// is not public: use only base Power, never the occupants of a garrison.
fn base_output(power: i32, hp: Option<i32>) -> i32 {
    let lower = (hp.unwrap_or(0).clamp(0, 100) * 2 - 5).max(0);
    (i64::from(power.max(0)) * i64::from(lower) / 200) as i32
}

impl Blackout {
    pub fn observe(&mut self, t: &Turn, a: &mut Activity) -> Grid {
        let w = t.w;
        let now = w.frame;
        if self.last == Some(now) {
            return self.grid;
        }
        if self.last.is_some_and(|f| now < f || now - f > 2 * STEP) {
            *self = Self::default();
        }
        self.last = Some(now);
        let economy = &w.view["economy"];
        let output = num(economy, "powerOutput").filter(|&p| p >= 0);
        let drain = num(economy, "powerDrain").filter(|&p| p >= 0);
        let (Some(output), Some(drain)) = (output, drain) else {
            *self = Self::default();
            return Grid::default();
        };
        let mut retained = 0_i32;
        let mut added = 0_i32;
        let mut sources = BTreeSet::new();
        if w.bases.len() <= 256 {
            for &b in &w.bases {
                let power = base_output(t.book.profile(b).power, b.hp);
                if power <= 0 || !t.book.known(b.code) {
                    continue;
                }
                let key = (b.pos, b.code.to_owned());
                if !sources.insert(key.clone()) {
                    continue;
                }
                if self.sources.contains(&key) {
                    retained = retained.saturating_add(power);
                } else {
                    added = added.saturating_add(power);
                }
            }
        }
        if output > 0 {
            if self.until.is_some() {
                a.events.push("grid_output_restored");
            }
            self.sources = sources;
            self.producing = output;
            self.until = None;
            self.grid = Grid::default();
            return self.grid;
        }
        // Losing all previously observed generators is a real rebuild signal.
        // A late first sighting with zero output also has no reliable baseline.
        if retained == 0 || drain == 0 || self.producing <= 0 {
            *self = Self::default();
            return Grid::default();
        }
        if self.until.is_none() {
            let shield = self
                .shield
                .is_some_and(|at| now >= at && now - at <= 2 * STEP);
            // Both durations bound a hypothesis. An unexplained drop could
            // equally be sabotage, a shutdown or an effect of custom rules.
            let span = if shield {
                t.book.shield_blackout
            } else {
                t.book.spy_blackout
            };
            self.until = Some(now.saturating_add(span.min(3600)));
            self.grid.unexplained = !shield;
            a.events.push(if shield {
                "grid_after_shield_order"
            } else {
                "grid_zero_unexplained"
            });
        }
        if self.until.is_some_and(|end| now >= end) {
            a.events.push("grid_wait_expired");
            *self = Self::default();
            return Grid::default();
        }
        let supply = self.producing.min(retained).saturating_add(added);
        self.grid.estimate = Some(supply.saturating_sub(drain));
        self.grid
    }

    pub fn submitted(&mut self, t: &Turn, orders: &[String]) {
        let prefix = format!("r:{}:superweapon:ForceShieldSpecial:", t.w.tick);
        if orders.iter().any(|s| {
            s.strip_prefix(&prefix).is_some_and(|p| {
                p.split_once(':').is_some_and(|(x, y)| {
                    [x, y]
                        .iter()
                        .all(|v| v.parse::<u16>().is_ok_and(|n| n < 512))
                })
            })
        }) {
            self.shield = Some(t.w.frame);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::base_output;
    #[test]
    fn displayed_damage_is_a_lower_bound() {
        for (power, full, half) in [(150, 146, 71), (200, 195, 95), (2000, 1950, 950)] {
            assert_eq!(base_output(power, Some(100)), full);
            assert_eq!(base_output(power, Some(50)), half);
            assert_eq!(base_output(power, None), 0);
            assert_eq!(base_output(power, Some(0)), 0);
        }
        assert_eq!(base_output(-50, Some(100)), 0);
    }
}
