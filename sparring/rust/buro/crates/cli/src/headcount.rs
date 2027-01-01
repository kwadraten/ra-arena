//! How many soldiers the rival still has. Single contacts expire within
//! seconds once they leave sight, yet a crowd does not dissolve on the road.
//! Only deaths that were watched and a slow doubt lower the number.

/// Frames in which an unconfirmed number loses about two thirds.
const FADE: i64 = 6_000;
/// Fine enough that a fraction of one soldier still fades between two frames.
const UNIT: i64 = 100_000;

#[derive(Default, Clone, Copy, Debug)]
pub struct Headcount {
    parts: i64,
    frame: u32,
}

impl Headcount {
    /// `seen` soldiers are known right now, `fallen` died in sight since then.
    pub fn update(&mut self, now: u32, seen: usize, fallen: usize) -> usize {
        let dt = i64::from(now.saturating_sub(self.frame)).min(FADE);
        self.frame = now;
        let left = (self.parts - fallen as i64 * UNIT).max(0);
        self.parts = (left - left * dt / FADE).max(seen as i64 * UNIT);
        ((self.parts + UNIT / 2) / UNIT) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(h: &mut Headcount, from: u32, to: u32) -> usize {
        (from / 16 + 1..=to / 16).fold(0, |_, i| h.update(i * 16, 0, 0))
    }

    #[test]
    fn a_crowd_outlasts_its_last_sighting() {
        let mut h = Headcount::default();
        assert_eq!(h.update(3_840, 28, 0), 28);
        let later = walk(&mut h, 3_840, 5_840);
        assert!((18..=22).contains(&later), "{later}");
        assert!(walk(&mut h, 5_840, 33_840) <= 1, "old news");
    }

    #[test]
    fn watched_deaths_count_at_once() {
        let mut h = Headcount::default();
        h.update(100, 40, 0);
        assert_eq!(h.update(116, 0, 35), 5);
        assert_eq!(h.update(132, 0, 35), 0, "never below zero");
        assert_eq!(h.update(148, 9, 0), 9, "a new sighting raises it again");
    }

    #[test]
    fn a_long_gap_forgets_but_never_underflows() {
        let mut h = Headcount::default();
        h.update(0, 50, 0);
        assert_eq!(h.update(u32::MAX, 0, 0), 0);
    }
}
