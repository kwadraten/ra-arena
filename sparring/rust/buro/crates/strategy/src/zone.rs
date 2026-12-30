//! What a detached part of the map is worth, and what it costs to lose it.
//! Enemy visits arrive as a Poisson stream with an unknown rate. A visit ends
//! with the loss of the wells with an unknown chance. Both start from recorded
//! games and follow what this game shows, so quiet ground stays unguarded and
//! a contested field earns its guns.

/// Frames in one unit of time.
const SPAN: f64 = 10_000.0;
/// Visits per span at a site between the two bases before anything was seen,
/// and the spans that this experience is worth.
const RATE: (f64, f64) = (0.4, 1.0);
/// Wells lost and kept after a visit in the recorded games, at a fifth of
/// their weight: a new rival may well behave differently.
const FALL: (f64, f64) = (2.6, 13.6);
/// Share of the visits that still end in a loss behind one gun, and behind
/// two or more.
const LEAK: [f64; 3] = [1.0, 0.45, 0.25];

/// What this game has shown of a zone so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Record {
    /// Frames since the zone is held.
    pub held: u32,
    pub visits: u32,
    pub losses: u32,
}

impl Record {
    /// Expected visits per span.
    pub fn rate(self) -> f64 {
        (RATE.0 * RATE.1 + f64::from(self.visits)) / (RATE.1 + f64::from(self.held) / SPAN)
    }

    /// Chance that a visit without guns in the way costs the wells.
    pub fn fall(self) -> f64 {
        let lost = f64::from(self.losses.min(self.visits));
        (FALL.0 + lost) / (FALL.0 + FALL.1 + f64::from(self.visits))
    }
}

/// What stands in a zone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Assets {
    /// Credits per span from the wells.
    pub income: i32,
    /// Credits that burn along with the wells: houses within the blast.
    pub burns: i32,
    /// Guns that cover the wells.
    pub guns: usize,
}

/// Losses per span with this many guns.
fn hazard(r: Record, guns: usize) -> f64 {
    r.rate() * r.fall() * LEAK[guns.min(LEAK.len() - 1)]
}

/// Chance that the wells are gone within these frames.
pub fn doom(r: Record, guns: usize, frames: u32) -> f64 {
    1.0 - (-hazard(r, guns) * f64::from(frames) / SPAN).exp()
}

/// Credits that the zone still yields if nobody ever comes.
pub fn worth(a: Assets, frames: u32) -> f64 {
    f64::from(a.income) * f64::from(frames) / SPAN
}

/// Credits lost on average to raids: income that stops and houses that burn.
pub fn loss(a: Assets, r: Record, frames: u32) -> f64 {
    let (h, t) = (hazard(r, a.guns), f64::from(frames) / SPAN);
    if h <= f64::EPSILON || t <= 0.0 {
        return 0.0;
    }
    // Mean time of survival within the horizon.
    let alive = (1.0 - (-h * t).exp()) / h;
    f64::from(a.income) * (t - alive) + f64::from(a.burns) * (1.0 - (-h * t).exp())
}

/// Credits that one more gun saves on average, before its price.
pub fn relief(a: Assets, r: Record, frames: u32) -> f64 {
    let more = Assets {
        guns: a.guns + 1,
        ..a
    };
    loss(a, r, frames) - loss(more, r, frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WELL: i32 = 2_000;
    const LEFT: u32 = 15_000;

    #[test]
    fn a_quiet_well_is_not_worth_a_gun() {
        let one = Assets {
            income: WELL,
            ..Assets::default()
        };
        let quiet = Record {
            held: 10_000,
            ..Record::default()
        };
        assert!(relief(one, quiet, LEFT) < 100.0);
        assert!(relief(one, Record::default(), LEFT) < 250.0, "a new one");
    }

    #[test]
    fn a_contested_pair_pays_for_a_gun_and_then_no_more() {
        let pair = Assets {
            income: 2 * WELL,
            burns: 500,
            guns: 0,
        };
        let busy = Record {
            held: 6_000,
            visits: 3,
            losses: 0,
        };
        let first = relief(pair, busy, LEFT);
        assert!(first > 600.0, "{first}");
        let guarded = Assets { guns: 1, ..pair };
        assert!(relief(guarded, busy, LEFT) < first / 2.0);
        let full = Assets { guns: 2, ..pair };
        assert!(relief(full, busy, LEFT).abs() < 1.0);
    }

    #[test]
    fn nothing_is_saved_without_income_or_time() {
        let busy = Record {
            held: 6_000,
            visits: 3,
            losses: 0,
        };
        assert!(relief(Assets::default(), busy, LEFT).abs() < f64::EPSILON);
        let pair = Assets {
            income: 2 * WELL,
            ..Assets::default()
        };
        assert!(loss(pair, busy, 0).abs() < f64::EPSILON);
        assert!(doom(busy, 0, 0).abs() < f64::EPSILON);
    }

    #[test]
    fn what_happens_in_the_game_moves_the_estimate() {
        let old = Record {
            held: 20_000,
            ..Record::default()
        };
        assert!(old.rate() < Record::default().rate());
        let raided = Record { visits: 4, ..old };
        assert!(raided.rate() > 3.0 * old.rate());
        let lost = Record {
            losses: 2,
            ..raided
        };
        assert!(lost.fall() > raided.fall());
        assert!(doom(lost, 0, LEFT) > doom(raided, 0, LEFT));
        assert!(doom(lost, 2, LEFT) < doom(lost, 0, LEFT) && doom(lost, 0, LEFT) < 1.0);
        // More losses than visits cannot push the chance above one.
        let odd = Record {
            visits: 1,
            losses: 9,
            ..old
        };
        assert!(odd.fall() < 1.0);
    }

    #[test]
    fn the_loss_never_exceeds_what_is_there() {
        let a = Assets {
            income: WELL,
            burns: 800,
            guns: 0,
        };
        let storm = Record {
            held: 1_000,
            visits: 40,
            losses: 20,
        };
        let all = worth(a, LEFT) + 800.0;
        let gone = loss(a, storm, LEFT);
        assert!(gone > all * 0.8 && gone < all);
    }
}
