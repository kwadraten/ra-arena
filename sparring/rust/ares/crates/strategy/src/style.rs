//! Bayesian recognition of the rival's play style from counted sightings.
//! Every style predicts how many units of each arm exist at a given time. A
//! sighting is a lower bound on the truth, so it is scored by the chance that
//! the style owns at least that many. Forty soldiers thus say far more than
//! six, and seeing little says nothing unless the base itself was inspected.
//! A small switching rate lets the verdict follow a rival who changes plans.

/// Styles that call for different answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Style {
    Flood,
    Armor,
    Air,
    Boom,
    Tech,
    Turtle,
    #[default]
    Balanced,
}
pub const STYLES: [Style; 7] = [
    Style::Flood,
    Style::Armor,
    Style::Air,
    Style::Boom,
    Style::Tech,
    Style::Turtle,
    Style::Balanced,
];
const ARMS: usize = 6;
/// Frames between two updates. Sightings of one moment are not independent.
const PERIOD: u32 = 256;
/// Chance per update that the rival changes the plan.
const SWITCH: f64 = 0.02;
/// No single arm may decide everything, since the models are rough.
const CAP: f64 = 4.0;
/// The soldiers among the arms.
const FOOT: usize = 0;
/// Limit of what a few soldiers at an inspected base say against a style.
const MUSTER: f64 = 3.0;
/// What another look at an army already counted is worth.
const SHARE: f64 = 0.25;

/// Units and structures known to be alive, by arm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sighting {
    pub frame: u32,
    pub foot: usize,
    pub armor: usize,
    pub air: usize,
    pub workers: usize,
    pub labs: usize,
    pub guns: usize,
    /// The rival base has been looked at recently.
    pub inspected: bool,
    /// Whether that look also counts the soldiers. A rush gathers next to its
    /// barracks, so a base with a handful of them is not preparing one.
    pub mustered: bool,
}
impl Sighting {
    fn arms(&self) -> [usize; ARMS] {
        [
            self.foot,
            self.armor,
            self.air,
            self.workers,
            self.labs,
            self.guns,
        ]
    }
}

/// Expected number of living units per arm. `t` counts thousands of frames.
fn expected(style: Style, t: f64) -> [f64; ARMS] {
    // Growth from a starting time, limited by losses and by the bank.
    let ramp = |from: f64, rate: f64, top: f64| ((t - from).max(0.0) * rate).min(top);
    match style {
        Style::Flood => [
            ramp(0.8, 14.0, 50.0),
            ramp(6.0, 0.5, 6.0),
            ramp(9.0, 0.2, 2.0),
            1.0 + ramp(2.0, 0.2, 3.0),
            ramp(14.0, 0.1, 1.0),
            ramp(4.0, 0.3, 3.0),
        ],
        Style::Armor => [
            ramp(1.5, 1.0, 8.0),
            ramp(3.0, 2.2, 24.0),
            ramp(9.0, 0.2, 2.0),
            1.0 + ramp(2.0, 0.3, 4.0),
            ramp(12.0, 0.1, 1.0),
            ramp(4.0, 0.3, 3.0),
        ],
        Style::Air => [
            ramp(1.5, 1.0, 6.0),
            ramp(4.0, 0.6, 6.0),
            ramp(5.0, 1.1, 14.0),
            1.0 + ramp(2.0, 0.4, 5.0),
            ramp(9.0, 0.2, 1.0),
            ramp(4.0, 0.4, 4.0),
        ],
        Style::Boom => [
            ramp(1.5, 0.7, 5.0),
            ramp(5.0, 0.8, 14.0),
            ramp(9.0, 0.2, 2.0),
            1.0 + ramp(1.5, 1.0, 12.0),
            ramp(12.0, 0.15, 1.0),
            ramp(4.0, 0.4, 4.0),
        ],
        Style::Tech => [
            ramp(1.5, 0.8, 5.0),
            ramp(4.5, 0.7, 8.0),
            ramp(8.0, 0.3, 4.0),
            1.0 + ramp(2.0, 0.4, 5.0),
            ramp(6.5, 0.5, 2.0),
            ramp(4.0, 0.5, 5.0),
        ],
        Style::Turtle => [
            ramp(1.5, 1.0, 8.0),
            ramp(4.0, 0.7, 8.0),
            ramp(9.0, 0.2, 2.0),
            1.0 + ramp(2.0, 0.4, 5.0),
            ramp(9.0, 0.2, 1.0),
            ramp(2.5, 1.3, 14.0),
        ],
        Style::Balanced => [
            // Ordinary openings show up to a dozen soldiers by frame 4,000.
            ramp(0.8, 4.0, 14.0),
            ramp(3.5, 1.2, 14.0),
            ramp(8.0, 0.4, 4.0),
            1.0 + ramp(2.0, 0.5, 6.0),
            ramp(9.0, 0.2, 1.0),
            ramp(4.0, 0.5, 5.0),
        ],
    }
}

/// Logarithms of P(X >= n) and P(X <= n) for a count with the given mean. The
/// distribution is wider than a plain Poisson, which suits a rough model:
/// production speed itself is uncertain by about a third.
fn tails(n: usize, mean: f64) -> (f64, f64) {
    let mean = mean.max(0.15);
    // Negative binomial with nine pseudo-counts.
    let shape = 9.0_f64;
    let p = shape / (shape + mean);
    let n = n.min(200);
    let mut term = p.powi(9);
    let (mut most, mut least) = (0.0, 0.0);
    // Both sums run over their own terms. A difference from one would lose
    // the tiny tails that tell a crowd from an even larger crowd.
    for k in 0..n + 120 {
        if k <= n {
            most += term;
        }
        if k >= n {
            least += term;
        }
        term *= (shape + k as f64) * (1.0 - p) / (k as f64 + 1.0);
    }
    (least.clamp(1e-300, 1.0).ln(), most.clamp(1e-300, 1.0).ln())
}

/// Limits what one arm may say against a style, relative to the style that
/// explains the sighting best. An absolute limit would level all styles as
/// soon as a crowd exceeds every expectation.
fn relative(mut scores: [f64; STYLES.len()], cap: f64) -> [f64; STYLES.len()] {
    let best = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    for s in &mut scores {
        *s = (*s - best).max(-cap);
    }
    scores
}

#[derive(Clone, Debug)]
pub struct StyleBelief {
    mass: [f64; STYLES.len()],
    last: Option<u32>,
    /// Largest count per arm that has already been weighed.
    known: [usize; ARMS],
    /// Largest count per arm since the last update. A crowd that walks out
    /// of sight a moment later is still there.
    peak: [usize; ARMS],
}
impl Default for StyleBelief {
    fn default() -> Self {
        // Most rivals mix arms. Extremes are rarer but never excluded.
        Self {
            mass: [0.12, 0.14, 0.08, 0.12, 0.10, 0.09, 0.35],
            last: None,
            known: [0; ARMS],
            peak: [0; ARMS],
        }
    }
}
impl StyleBelief {
    pub fn update(&mut self, s: &Sighting) {
        for (peak, n) in self.peak.iter_mut().zip(s.arms()) {
            *peak = (*peak).max(n);
        }
        if self
            .last
            .is_some_and(|f| s.frame >= f && s.frame - f < PERIOD)
        {
            return;
        }
        self.last = Some(s.frame);
        let even = SWITCH / STYLES.len() as f64;
        let t = f64::from(s.frame) / 1000.0;
        let means = STYLES.map(|style| expected(style, t));
        let mut score = [0.0_f64; STYLES.len()];
        let peak = std::mem::take(&mut self.peak);
        for (arm, n) in peak.into_iter().enumerate() {
            let tail = means.map(|m| tails(n, m[arm]));
            if n > 0 {
                // The same army is counted again next time, so a repeated
                // look adds only a share. Units never counted before are new.
                let news = n.saturating_sub(self.known[arm]) as f64 / n as f64;
                self.known[arm] = self.known[arm].max(n);
                let weight = SHARE + (1.0 - SHARE) * news;
                for (sum, x) in score.iter_mut().zip(relative(tail.map(|x| x.0), CAP)) {
                    *sum += x * weight;
                }
            }
            if s.inspected {
                // A glance at the base misses whatever is in the field.
                let part = tail.map(|x| x.1 / 4.0);
                for (sum, x) in score.iter_mut().zip(relative(part, CAP / 4.0)) {
                    *sum += x * SHARE;
                }
            }
        }
        if s.inspected && s.mustered {
            // A crowd that has left its base is still remembered.
            let most = means.map(|m| tails(self.known[FOOT], m[FOOT]).1);
            for (sum, x) in score.iter_mut().zip(relative(most, MUSTER)) {
                *sum += x * SHARE;
            }
        }
        let mut sum = 0.0;
        for (mass, score) in self.mass.iter_mut().zip(score) {
            *mass = (*mass * (1.0 - SWITCH) + even) * score.exp();
            sum += *mass;
        }
        for mass in &mut self.mass {
            *mass /= sum;
        }
    }
    /// Probability of a style in basis points.
    pub fn odds(&self, style: Style) -> i32 {
        STYLES
            .iter()
            .position(|s| *s == style)
            .map_or(0, |i| (self.mass[i] * 10_000.0) as i32)
    }
    pub fn best(&self) -> Style {
        let mut best = (0.0, Style::Balanced);
        for (mass, style) in self.mass.iter().zip(STYLES) {
            if *mass > best.0 {
                best = (*mass, style);
            }
        }
        best.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(belief: &mut StyleBelief, from: u32, to: u32, s: Sighting) {
        for frame in (from..to).step_by(PERIOD as usize) {
            belief.update(&Sighting { frame, ..s });
        }
    }

    #[test]
    fn a_larger_crowd_is_stronger_evidence() {
        let odds = |foot| {
            let mut b = StyleBelief::default();
            watch(
                &mut b,
                2560,
                3600,
                Sighting {
                    foot,
                    ..Default::default()
                },
            );
            b.odds(Style::Flood)
        };
        // Consumers act from 6000 on, so a patrol must stay far below.
        let patrol = odds(3);
        assert!(patrol < 4_500, "{patrol}");
        let ladder = [6, 12, 20, 28, 40, 55, 90].map(odds);
        // Ten soldiers belong to many openings, twenty only to a rush.
        assert!(patrol < ladder[0] && ladder[0] < 6_000, "{ladder:?}");
        assert!(ladder[2] > 8_000, "{ladder:?}");
        assert!(ladder.windows(2).all(|w| w[0] <= w[1] + 50), "{ladder:?}");
        assert!(ladder[6] > 9_000, "{ladder:?}");
    }

    #[test]
    fn the_first_look_at_a_crowd_is_enough() {
        let look = |foot, times: usize| {
            let mut b = StyleBelief::default();
            for i in 0..times {
                b.update(&Sighting {
                    frame: 3_300 + i as u32 * PERIOD,
                    foot,
                    ..Default::default()
                });
            }
            b.odds(Style::Flood)
        };
        assert!(look(17, 1) > 7_000, "{}", look(17, 1));
        assert!(look(4, 1) < 4_000, "{}", look(4, 1));
        // Looking at the same patrol for long does not turn it into a crowd.
        assert!(look(4, 6) < 5_500, "{}", look(4, 6));
    }

    #[test]
    fn a_crowd_seen_between_two_updates_counts() {
        let mut b = StyleBelief::default();
        for (frame, foot) in [(3_264, 3), (3_328, 17), (3_520, 6)] {
            b.update(&Sighting {
                frame,
                foot,
                ..Default::default()
            });
        }
        assert!(b.odds(Style::Flood) > 6_000, "{}", b.odds(Style::Flood));
    }

    #[test]
    fn unseen_is_not_absent_until_the_base_was_inspected() {
        let mut dark = StyleBelief::default();
        watch(&mut dark, 0, 5_000, Sighting::default());
        assert!(dark.odds(Style::Flood) > 700);
        let mut lit = StyleBelief::default();
        let calm = Sighting {
            workers: 2,
            inspected: true,
            ..Default::default()
        };
        watch(&mut lit, 2_000, 5_000, calm);
        // An empty base takes at least two thirds of the prior away.
        assert!(lit.odds(Style::Flood) < 400, "{}", lit.odds(Style::Flood));
    }

    #[test]
    fn a_handful_of_soldiers_at_an_inspected_base_is_no_rush() {
        let look = |seen: &[usize], inspected| {
            let mut b = StyleBelief::default();
            for (i, foot) in seen.iter().enumerate() {
                b.update(&Sighting {
                    frame: 1_536 + i as u32 * PERIOD,
                    foot: *foot,
                    workers: 1,
                    inspected,
                    mustered: true,
                    ..Default::default()
                });
            }
            b.odds(Style::Flood)
        };
        // Counts recorded in ordinary openings, up to frame 3,300.
        for calm in [
            [1, 3, 5, 1, 1, 1, 0, 0],
            [2, 4, 5, 5, 6, 7, 8, 5],
            [0, 0, 0, 0, 1, 1, 2, 3],
        ] {
            assert!(look(&calm, true) < 600, "{calm:?} {}", look(&calm, true));
        }
        // And of two rushes, one of which has already left.
        for rush in [
            [13, 18, 21, 24, 27, 30, 33, 36],
            [1, 19, 24, 28, 33, 20, 5, 0],
        ] {
            assert!(look(&rush, true) > 8_000, "{rush:?} {}", look(&rush, true));
        }
        // Nobody has been there, so the crowd may still exist.
        assert!(look(&[0; 8], false) > 900, "{}", look(&[0; 8], false));
    }

    #[test]
    fn a_change_of_plan_is_followed() {
        let mut b = StyleBelief::default();
        let lab = Sighting {
            labs: 1,
            ..Default::default()
        };
        watch(&mut b, 7_000, 9_000, lab);
        assert_eq!(b.best(), Style::Tech);
        let crowd = Sighting {
            labs: 1,
            foot: 40,
            ..Default::default()
        };
        watch(&mut b, 9_000, 11_500, crowd);
        assert_eq!(b.best(), Style::Flood);
    }

    #[test]
    fn each_arm_points_to_its_own_style() {
        let base = Sighting::default();
        for (s, style) in [
            (Sighting { armor: 18, ..base }, Style::Armor),
            (Sighting { air: 9, ..base }, Style::Air),
            (Sighting { workers: 9, ..base }, Style::Boom),
            (Sighting { guns: 11, ..base }, Style::Turtle),
        ] {
            let mut b = StyleBelief::default();
            watch(&mut b, 9_500, 12_500, s);
            assert_eq!(b.best(), style, "{:?}", b.mass);
        }
    }

    #[test]
    fn repeated_calls_within_one_period_change_nothing() {
        let mut b = StyleBelief::default();
        let s = Sighting {
            frame: 3_000,
            foot: 30,
            ..Default::default()
        };
        b.update(&s);
        let once = b.odds(Style::Flood);
        b.update(&s);
        assert_eq!(b.odds(Style::Flood), once);
        assert!((b.mass.iter().sum::<f64>() - 1.0).abs() < 1e-9);
    }
}
