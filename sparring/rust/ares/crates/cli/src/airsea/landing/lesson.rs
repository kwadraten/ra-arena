//! What the last landing met. Moving units drop out of the list of contacts
//! after a while, so a shore that has just wiped out a group looked empty when
//! the next one was ready. A game was drawn that way: five groups of ten robots
//! each drove into the same forty conscripts and ten tanks.

/// Frames until a lost landing is forgotten. An army that stands idle does not
/// shrink, but it may sail and die on our own shore.
const MEMORY: u32 = 30_000;
/// Lead of the shore, in tenths of the group, from which one defeat settles
/// that robots alone will not take it.
const CRUSHED: i64 = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Lesson {
    /// Robots and strength at the start of this voyage.
    crew: usize,
    own: i64,
    /// The strongest defence that this voyage has met.
    peak: i64,
    sailing: bool,
    met: Option<(u32, i64)>,
    lost: usize,
    crushed: bool,
    /// The most riflemen that were in view at one time.
    crowd: Option<(u32, usize)>,
}

/// What is left of an old sighting.
fn fade(strength: i64, age: u32) -> i64 {
    strength * i64::from(MEMORY.saturating_sub(age)) / i64::from(MEMORY)
}

impl Lesson {
    /// Follows the voyage. Returns true when it has just ended in a defeat.
    pub(super) fn follow(
        &mut self,
        sailing: bool,
        robots: usize,
        own: i64,
        foe: i64,
        now: u32,
    ) -> bool {
        if self.met.is_some_and(|x| now.saturating_sub(x.0) >= MEMORY) {
            self.met = None;
            self.lost = 0;
            self.crushed = false;
        }
        if sailing {
            if !self.sailing {
                (self.crew, self.own, self.peak) = (robots, own, 0);
            }
            self.crew = self.crew.max(robots);
            self.own = self.own.max(own);
            self.peak = self.peak.max(foe);
        }
        let ended = self.sailing && !sailing;
        self.sailing = sailing;
        // A group that comes home whole has lost nothing and learned nothing.
        let beaten = ended && self.peak > 0 && robots * 2 <= self.crew;
        if beaten {
            let old = self.met.map_or(0, |(f, s)| fade(s, now.saturating_sub(f)));
            self.met = Some((now, self.peak.max(old)));
            self.lost += 1;
            self.crushed |= self.peak * 10 >= self.own * CRUSHED;
        }
        beaten
    }

    /// The defence to reckon with: what is seen now, or what was met last time.
    pub(super) fn opposition(&self, foe: i64, now: u32) -> i64 {
        let old = self.met.map(|(f, s)| fade(s, now.saturating_sub(f)));
        foe.max(old.unwrap_or(0))
    }

    /// Counts the riflemen in view.
    pub(super) fn count(&mut self, seen: usize, now: u32) {
        if seen > 0 && seen >= self.crowd(now) {
            self.crowd = Some((now, seen));
        }
    }

    /// Riflemen to reckon with over there.
    pub(super) fn crowd(&self, now: u32) -> usize {
        self.crowd
            .map_or(0, |(f, n)| fade(n as i64, now.saturating_sub(f)) as usize)
    }

    /// Groups that did not come back.
    pub(super) fn lost(&self) -> usize {
        self.lost
    }

    /// Whether the shore needs something heavier than robots.
    pub(super) fn repelled(&self) -> bool {
        self.lost >= 2 || self.crushed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wiped_out_group_is_remembered() {
        let mut l = Lesson::default();
        assert!(!l.follow(true, 12, 1_200, 0, 1_000));
        assert!(!l.follow(true, 9, 900, 2_000, 2_000));
        assert!(l.follow(false, 3, 300, 2_000, 2_500));
        assert_eq!(l.opposition(0, 2_500), 2_000, "out of sight, still there");
        assert_eq!(l.opposition(5_000, 2_500), 5_000);
        assert_eq!(l.opposition(0, 2_500 + MEMORY / 2), 1_000);
        assert!(!l.repelled(), "it may have been bad luck");
        l.follow(true, 14, 1_400, 1_000, 6_000);
        assert!(l.follow(false, 2, 200, 1_000, 7_000));
        assert!(l.repelled() && l.lost() == 2);
        l.follow(false, 2, 200, 0, 7_000 + MEMORY);
        assert_eq!((l.repelled(), l.opposition(0, 7_000 + MEMORY)), (false, 0));
    }

    #[test]
    fn a_crowd_is_forgotten_slowly() {
        let mut l = Lesson::default();
        l.count(0, 100);
        assert_eq!(l.crowd(100), 0);
        l.count(40, 1_000);
        l.count(3, 2_000);
        assert!(l.crowd(2_000) >= 38, "three of them are only the first");
        assert_eq!(l.crowd(1_000 + MEMORY / 2), 20);
        l.count(25, 1_000 + MEMORY / 2);
        assert_eq!(l.crowd(1_000 + MEMORY / 2), 25);
        assert_eq!(l.crowd(90_000), 0);
    }

    #[test]
    fn one_crushing_defeat_is_enough() {
        let mut l = Lesson::default();
        l.follow(true, 10, 1_000, 2_500, 0);
        assert!(l.follow(false, 1, 100, 2_500, 500) && l.repelled());
    }

    #[test]
    fn a_group_that_comes_home_or_meets_nobody_teaches_nothing() {
        let mut l = Lesson::default();
        l.follow(true, 10, 1_000, 3_000, 0);
        assert!(!l.follow(false, 8, 800, 3_000, 500) && !l.repelled());
        l.follow(true, 10, 1_000, 0, 1_000);
        assert!(!l.follow(false, 0, 0, 0, 1_500), "nobody shot at it");
        assert!(!l.follow(false, 0, 0, 900, 2_000), "it is over already");
        assert_eq!(l.opposition(0, 2_000), 0);
    }
}
