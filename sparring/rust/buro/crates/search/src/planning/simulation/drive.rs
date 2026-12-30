//! Approximate hull rotation using public displacement and the current unit's
//! ROT. Facing is not an observation. Compare an aligned response with a
//! quarter-turn when the unit has not yet shown its direction.
use super::*;

pub(super) const UNKNOWN: i16 = -1;

/// Octants use 32 units each. The integer slope approximation is sufficient
/// at cell precision and keeps the rollout independent of floating point.
fn bearing(from: Point, to: Point) -> i16 {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let (x, y) = (dx.abs(), dy.abs());
    if x | y == 0 {
        return UNKNOWN;
    }
    let b = if x >= y {
        (y * 32 + x / 2) / x
    } else {
        64 - (x * 32 + y / 2) / y
    };
    let b = if dx < 0 { 128 - b } else { b };
    (if dy < 0 { 256 - b } else { b }) as i16 & 255
}

impl Sim {
    pub(super) fn observe_heading(&mut self, e: &Evidence) {
        for d in &e.c.drives {
            if let Some(from) = d.from {
                self.heading[d.actor] = bearing(from, self.pieces[d.actor].at);
            }
        }
    }

    /// Resolve against the same beginning-of-interval headings for every
    /// actor. A costly reversal can consume the entire interval and carry
    /// through to the next one. No progressive turn is assumed for aircraft.
    pub(super) fn steer(&self, e: &Evidence, model: Reply, i: usize, to: Point) -> (i16, i32) {
        let speed = e.drives[i].rot;
        let old = self.heading[i];
        if speed == 0 || self.pieces[i].at == to || e.flying & bit(i) != 0 {
            return (old, 0);
        }
        let dir = bearing(self.pieces[i].at, to);
        let current = if old == UNKNOWN {
            if model.adverse() != (self.side(i) == 0) {
                return (dir, 0);
            }
            (dir + 64) & 255
        } else {
            old
        };
        let delta = i32::from((dir - current + 128).rem_euclid(256) - 128);
        let cost = delta.abs() / speed;
        if cost <= STEP {
            (dir, cost)
        } else {
            (
                (i32::from(current) + delta.signum() * speed * STEP).rem_euclid(256) as i16,
                STEP,
            )
        }
    }
}
