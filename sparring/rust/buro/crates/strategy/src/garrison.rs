//! The engine's own player opens in one of two ways. In the first one he
//! builds factories and sends his men out, so his base is hollow for a while.
//! In the other one he puts up guns first, keeps half of his conscripts at
//! home and has no factory before frame 9,000. Nothing in public tells them
//! apart, but a single look at his base does.

/// What somebody has seen of his base so far.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    /// The last frame in which one of ours saw the middle of the base.
    pub at: Option<u32>,
    pub factories: usize,
    pub guns: usize,
}

/// From this frame on the first way shows its factory.
const TELLING: u32 = 3_800;
/// Chances of each finding for a crowded and for a hollow base. They were
/// counted in twelve matches without fog, and rounded towards one half.
const FACTORY: (f64, f64) = (0.04, 0.80);
const GUN: (f64, f64) = (0.80, 0.20);

/// The chance that his men stay at home and no tank comes for a long time.
pub fn crowded(look: Look) -> f64 {
    let odds = |p: (f64, f64), found: bool| {
        if found {
            p.0 / p.1
        } else {
            (1.0 - p.0) / (1.0 - p.1)
        }
    };
    let looked = look.at.is_some_and(|f| f >= TELLING);
    let mut ratio = 1.0;
    if look.factories > 0 || looked {
        ratio *= odds(FACTORY, look.factories > 0);
    }
    if look.guns > 0 || looked {
        ratio *= odds(GUN, look.guns > 0);
    }
    ratio / (1.0 + ratio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_that_comes_too_early_says_nothing() {
        let early = Look {
            at: Some(TELLING - 1),
            ..Look::default()
        };
        assert_eq!(crowded(early), 0.5);
        assert_eq!(crowded(Look::default()), 0.5, "nobody was there");
    }

    #[test]
    fn guns_without_a_factory_mean_a_crowd() {
        let look = Look {
            at: Some(4_100),
            factories: 0,
            guns: 2,
        };
        assert!(crowded(look) > 0.9);
        assert!(crowded(Look { guns: 0, ..look }) < 0.75, "not sure yet");
        let hollow = Look {
            factories: 2,
            ..look
        };
        assert!(crowded(hollow) < 0.25);
    }

    #[test]
    fn a_gun_seen_from_far_away_counts_too() {
        let far = Look {
            guns: 1,
            ..Look::default()
        };
        assert!(crowded(far) > 0.75);
        let both = Look {
            factories: 1,
            ..far
        };
        assert!(crowded(both) < 0.25, "a factory settles it");
    }
}
