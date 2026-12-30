//! How often the rival has come to the base in strength. Somebody who keeps
//! coming will come again, whatever name his style has, and a gun that never
//! leaves the base is worth its price only against him.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Raids {
    pub count: u32,
    last: Option<u32>,
}

/// Cells around the core in which a body counts as a visit.
const NEAR: i32 = 28;
/// Credits of fighters that make a raid. Two scouts and a dog do not.
const BODY: i64 = 2_000;
/// Frames without such a body between two raids.
const PAUSE: u32 = 900;

impl Raids {
    fn note(&mut self, now: u32, value: i64) {
        if value < BODY {
            return;
        }
        if self.last.is_none_or(|f| now.saturating_sub(f) >= PAUSE) {
            self.count += 1;
        }
        self.last = Some(now);
    }

    pub(super) fn observe(&mut self, t: &Turn) {
        let value = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && !e.stats.building && !e.miner && e.danger > 0)
            .filter(|e| e.center().d(t.w.home) <= NEAR * NEAR)
            .map(|e| i64::from(e.stats.price.max(0)) * i64::from(e.object.hp.unwrap_or(100)) / 100)
            .sum();
        self.note(t.w.frame, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_counts_once_until_it_has_left() {
        let mut r = Raids::default();
        r.note(5_000, 1_500);
        assert_eq!(r.count, 0, "a patrol");
        for f in (5_016..7_000).step_by(16) {
            r.note(f, 3_000);
        }
        assert_eq!(r.count, 1, "the same body");
        r.note(7_500, 0);
        r.note(7_600, 2_500);
        assert_eq!(r.count, 1, "stragglers of it");
        r.note(8_600, 2_500);
        assert_eq!(r.count, 2);
    }
}
