//! Bayesian opponent state inference and resource-conserving economy ledger.
//! Maintains a discrete posterior over (EconomyTier x Posture) hypotheses using
//! resource/production conservation, negative evidence, and behavioral signals.

pub const SCALE_BPS: u32 = 10_000;
const HYPOTHESIS_COUNT: usize = 12;
const MIN_LOG_SCORE: i64 = -12_000;
const MAX_LOG_SCORE: i64 = 12_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum EconomyTier {
    /// Human-like starting funds and 1.0x mining multiplier.
    #[default]
    Standard,
    /// Moderate bonus (e.g. VERA AI +25% virtual purifier).
    Boosted,
    /// Large starting grant and ~2.0x+ mining / near-infinite cash (e.g. Brutal).
    Abundant,
}

impl EconomyTier {
    pub const ALL: [Self; 3] = [Self::Standard, Self::Boosted, Self::Abundant];

    pub const fn income_mult_bps(self) -> i64 {
        match self {
            Self::Standard => 10_000,
            Self::Boosted => 12_500,
            Self::Abundant => 20_000,
        }
    }

    pub const fn starting_cash(self) -> i64 {
        match self {
            Self::Standard => 10_000,
            Self::Boosted => 10_000,
            Self::Abundant => 45_000,
        }
    }

    pub const fn max_parallel_lanes(self) -> i64 {
        match self {
            Self::Standard => 1,
            Self::Boosted => 1,
            Self::Abundant => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Posture {
    #[default]
    EarlyRush,
    BoomExpand,
    TechPush,
    MassMacro,
}

impl Posture {
    pub const ALL: [Self; 4] = [
        Self::EarlyRush,
        Self::BoomExpand,
        Self::TechPush,
        Self::MassMacro,
    ];

    const fn army_share_bps(self) -> i64 {
        match self {
            Self::EarlyRush => 8_500,
            Self::BoomExpand => 4_500,
            Self::TechPush => 5_000,
            Self::MassMacro => 7_200,
        }
    }

    const fn aggression_bps(self) -> u32 {
        match self {
            Self::EarlyRush => 9_000,
            Self::BoomExpand => 3_000,
            Self::TechPush => 4_500,
            Self::MassMacro => 7_000,
        }
    }

    const fn tech_affinity_bps(self) -> u32 {
        match self {
            Self::EarlyRush => 1_500,
            Self::BoomExpand => 4_000,
            Self::TechPush => 9_000,
            Self::MassMacro => 5_500,
        }
    }

    const fn expansion_affinity_bps(self) -> u32 {
        match self {
            Self::EarlyRush => 2_000,
            Self::BoomExpand => 9_000,
            Self::TechPush => 5_000,
            Self::MassMacro => 6_500,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Observation {
    pub frame: u32,
    pub dt: u32,
    pub observed_buildings: i64,
    pub observed_tech: i64,
    pub observed_field: i64,
    pub observed_pressure: i64,
    pub observed_factories: usize,
    pub observed_workers: usize,
    pub observed_labs: usize,
    pub observed_air: usize,
    pub observed_supers: usize,
    pub raw_income900: i64,
    pub raw_production900: i64,
    pub destroyed_value_delta: i64,
    pub hidden_building_value: i64,
    pub scout_coverage_bps: u32,
    pub base_seen_recently: bool,
    pub is_computer: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HypothesisSnapshot {
    pub tier: EconomyTier,
    pub posture: Posture,
    pub prob_bps: u32,
    pub estimated_cash: i64,
    pub constrained_hidden_army: i64,
    pub income900: i64,
    pub capacity900: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BeliefSummary {
    pub expected_hidden_army: i64,
    pub p90_hidden_army: i64,
    pub expected_income900: i64,
    pub expected_capacity900: i64,
    pub expected_cash: i64,
    pub dominant_tier: EconomyTier,
    pub dominant_posture: Posture,
    pub economy_scale_bps: u32,
    pub inferred_aggression_bps: u32,
    pub inferred_tech_bps: u32,
    pub inferred_expansion_bps: u32,
    pub world_weights: [u8; 3],
    pub entropy_bps: u32,
    pub hypotheses: Vec<HypothesisSnapshot>,
}

#[derive(Debug, Clone, Copy)]
struct Hypothesis {
    tier: EconomyTier,
    posture: Posture,
    log_score: i64,
    prob_bps: u32,
    cum_income: i64,
    estimated_cash: i64,
    constrained_hidden_army: i64,
    income900: i64,
    capacity900: i64,
}

#[derive(Debug, Clone)]
pub struct BeliefFilter {
    hypotheses: [Hypothesis; HYPOTHESIS_COUNT],
    cum_losses: i64,
    last_frame: u32,
    first_pressure_frame: Option<u32>,
    peak_observed_total: i64,
    initialized: bool,
}

impl Default for BeliefFilter {
    fn default() -> Self {
        Self::new(true)
    }
}

impl BeliefFilter {
    pub fn new(is_computer: bool) -> Self {
        let mut hypotheses = [Hypothesis {
            tier: EconomyTier::Standard,
            posture: Posture::EarlyRush,
            log_score: 0,
            prob_bps: 0,
            cum_income: 0,
            estimated_cash: 0,
            constrained_hidden_army: 0,
            income900: 0,
            capacity900: 0,
        }; HYPOTHESIS_COUNT];

        let mut idx = 0;
        for tier in EconomyTier::ALL {
            for posture in Posture::ALL {
                let prior = match (is_computer, tier, posture) {
                    (false, EconomyTier::Standard, _) => 1_200,
                    (false, EconomyTier::Boosted, _) => -400,
                    (false, EconomyTier::Abundant, _) => -1_400,
                    (true, EconomyTier::Standard, Posture::MassMacro) => 300,
                    (true, EconomyTier::Boosted, Posture::MassMacro) => 250,
                    (true, EconomyTier::Abundant, _) => -100,
                    _ => 0,
                };
                hypotheses[idx] = Hypothesis {
                    tier,
                    posture,
                    log_score: prior,
                    prob_bps: SCALE_BPS / HYPOTHESIS_COUNT as u32,
                    cum_income: 0,
                    estimated_cash: tier.starting_cash(),
                    constrained_hidden_army: 0,
                    income900: 0,
                    capacity900: 0,
                };
                idx += 1;
            }
        }

        let mut filter = Self {
            hypotheses,
            cum_losses: 0,
            last_frame: 0,
            first_pressure_frame: None,
            peak_observed_total: 0,
            initialized: false,
        };
        filter.normalize();
        filter
    }

    pub fn update(&mut self, obs: &Observation) -> BeliefSummary {
        if !self.initialized {
            *self = Self::new(obs.is_computer);
            self.initialized = true;
            self.last_frame = obs.frame;
        }
        let dt = if obs.dt > 0 {
            obs.dt.min(900)
        } else {
            obs.frame.saturating_sub(self.last_frame).min(900)
        };
        self.last_frame = obs.frame;

        if obs.destroyed_value_delta > 0 {
            self.cum_losses = (self.cum_losses + obs.destroyed_value_delta).min(5_000_000);
        }
        if obs.observed_pressure >= 600 && self.first_pressure_frame.is_none() {
            self.first_pressure_frame = Some(obs.frame);
        }

        let observed_total =
            (obs.observed_buildings + obs.observed_field + obs.hidden_building_value)
                .clamp(0, 5_000_000);
        self.peak_observed_total = self.peak_observed_total.max(observed_total);

        let base_income900 = if obs.raw_income900 > 0 {
            obs.raw_income900
        } else {
            // Unscouted baseline: assume at least ~1 refinery/harvester equivalence.
            700
        }
        .clamp(300, 15_000);

        let base_prod900 = if obs.raw_production900 > 0 {
            obs.raw_production900
        } else if obs.frame > 1800 {
            1_400
        } else {
            900
        }
        .clamp(400, 20_000);

        let coverage = obs.scout_coverage_bps.min(SCALE_BPS);
        let dark_share_bps = i64::from(SCALE_BPS - coverage * 70 / 100);

        for h in &mut self.hypotheses {
            let tier_income = (base_income900 * h.tier.income_mult_bps() / i64::from(SCALE_BPS))
                .clamp(200, 30_000);
            let posture_econ_tilt = match h.posture {
                Posture::BoomExpand => 11_500,
                Posture::EarlyRush => 8_500,
                Posture::TechPush => 9_500,
                Posture::MassMacro => 10_500,
            };
            let est_income900 = tier_income * posture_econ_tilt / i64::from(SCALE_BPS);
            if dt > 0 {
                h.cum_income = (h.cum_income + est_income900 * i64::from(dt) / 900).min(10_000_000);
            }

            let total_budget = h.tier.starting_cash() + h.cum_income;
            let accounted = observed_total + self.cum_losses;
            let raw_unspent = (total_budget - accounted).max(0);
            h.estimated_cash = raw_unspent;
            h.income900 = est_income900;

            let lanes = if obs.is_computer {
                h.tier
                    .max_parallel_lanes()
                    .max(obs.observed_factories.min(4) as i64)
            } else {
                1
            };
            let tier_prod_cap = (base_prod900 * lanes).clamp(400, 40_000);
            h.capacity900 = if h.tier == EconomyTier::Abundant {
                tier_prod_cap
            } else {
                tier_prod_cap.min(est_income900.max(600) * 3 / 2)
            };

            // Constrain hidden army by BOTH remaining unspent cash AND feasible production time.
            let cash_cap = raw_unspent * h.posture.army_share_bps() / i64::from(SCALE_BPS);
            let active_prod_frames = i64::from(obs.frame.clamp(0, 3_600));
            let time_prod_cap = (h.capacity900 * active_prod_frames / 900
                - obs.observed_field
                - self.cum_losses / 2)
                .max(0);
            let raw_hidden = cash_cap.min(time_prod_cap);
            h.constrained_hidden_army = (raw_hidden * dark_share_bps / i64::from(SCALE_BPS)).max(0);

            // Likelihood update (only when dt > 0 so repeated calls on same frame stay idempotent).
            if dt > 0 {
                let delta_ll = Self::step_log_likelihood(
                    h,
                    obs,
                    total_budget,
                    accounted,
                    coverage,
                    dt,
                    self.first_pressure_frame,
                );
                h.log_score = (h.log_score + delta_ll).clamp(MIN_LOG_SCORE, MAX_LOG_SCORE);
            }
        }

        self.normalize();
        self.summarize()
    }

    fn step_log_likelihood(
        h: &Hypothesis,
        obs: &Observation,
        total_budget: i64,
        accounted: i64,
        coverage: u32,
        dt: u32,
        first_pressure_frame: Option<u32>,
    ) -> i64 {
        let step_scale = i64::from(dt).clamp(1, 64);
        let mut ll = 0_i64;

        // 1. Resource conservation: if observed spending + losses exceed a tier's budget,
        //    sharply penalize that tier; if it fits comfortably under Standard, mildly favor Standard.
        let deficit = accounted - total_budget;
        if deficit > 1_500 {
            ll -= (deficit / 400).min(180) * step_scale / 16;
        } else if h.tier == EconomyTier::Standard && obs.frame > 3000 && deficit < 0 {
            ll += 4 * step_scale / 16;
        }

        // 2. Tech & Expansion signals vs Posture.
        let has_tech =
            obs.observed_labs > 0 || obs.observed_supers > 0 || obs.observed_tech >= 1500;
        let has_boom = obs.observed_workers >= 3;
        let has_early_rush =
            obs.frame <= 7200 && (obs.observed_pressure >= 700 || first_pressure_frame.is_some());
        let has_mass = obs.observed_factories >= 2 || obs.observed_field >= 4_500;

        match h.posture {
            Posture::TechPush => {
                if has_tech {
                    ll += 28 * step_scale / 16;
                } else if obs.base_seen_recently && obs.frame > 6500 {
                    // Negative evidence: we saw their base late and no tech exists.
                    ll -= 14 * step_scale / 16;
                }
            }
            Posture::BoomExpand => {
                if has_boom {
                    ll += 22 * step_scale / 16;
                } else if obs.base_seen_recently && obs.frame > 5500 {
                    ll -= 12 * step_scale / 16;
                }
                if has_early_rush {
                    ll -= 14 * step_scale / 16;
                }
            }
            Posture::EarlyRush => {
                if has_early_rush {
                    ll += 26 * step_scale / 16;
                } else if obs.frame > 7200 && coverage >= 5_000 && obs.observed_pressure == 0 {
                    // Negative evidence: scouted well and no rush arrived on time.
                    ll -= 16 * step_scale / 16;
                }
            }
            Posture::MassMacro => {
                if has_mass {
                    ll += 20 * step_scale / 16;
                } else if obs.base_seen_recently && obs.frame > 8000 && obs.observed_factories <= 1
                {
                    ll -= 8 * step_scale / 16;
                }
            }
        }

        // 3. Negative evidence on hidden army under high scout coverage:
        //    if we have high coverage and see very little field army, penalize abundant/high-army hypotheses.
        if coverage >= 6_500 && obs.frame > 4000 {
            let gap = h.constrained_hidden_army - obs.observed_field;
            if gap > 3_500 && h.tier == EconomyTier::Abundant {
                ll -= 10 * step_scale / 16;
            }
        }

        ll
    }

    fn normalize(&mut self) {
        let max_score = self
            .hypotheses
            .iter()
            .map(|h| h.log_score)
            .max()
            .unwrap_or(0);
        // Piecewise deterministic exp approximation: 2^((score - max) / 400) scaled to 1_000_000.
        let mut weights = [0_u64; HYPOTHESIS_COUNT];
        let mut sum = 0_u64;
        for (i, h) in self.hypotheses.iter().enumerate() {
            let diff = (max_score - h.log_score).clamp(0, 8_000) as u32;
            let shift = diff / 400;
            let rem = diff % 400;
            // Linear interpolation between 2^-shift and 2^-(shift+1)
            let base = if shift >= 20 {
                1
            } else {
                1_000_000_u64 >> shift
            };
            let next = base >> 1;
            let w = (base - (base - next) * u64::from(rem) / 400).max(100);
            weights[i] = w;
            sum += w;
        }
        let mut assigned = 0_u32;
        let mut best_i = 0_usize;
        let mut best_p = 0_u32;
        for (i, h) in self.hypotheses.iter_mut().enumerate() {
            let p = ((weights[i] * u64::from(SCALE_BPS)) / sum.max(1)) as u32;
            h.prob_bps = p;
            assigned += p;
            if p >= best_p {
                best_p = p;
                best_i = i;
            }
        }
        if assigned < SCALE_BPS {
            self.hypotheses[best_i].prob_bps += SCALE_BPS - assigned;
        }
    }

    pub fn summarize(&self) -> BeliefSummary {
        let mut expected_hidden = 0_i64;
        let mut expected_income = 0_i64;
        let mut expected_cap = 0_i64;
        let mut expected_cash = 0_i64;
        let mut scale_acc = 0_u64;
        let mut aggr_acc = 0_u64;
        let mut tech_acc = 0_u64;
        let mut exp_acc = 0_u64;

        let mut best = &self.hypotheses[0];
        let mut sorted_hidden: Vec<(i64, u32)> = Vec::with_capacity(HYPOTHESIS_COUNT);

        // World weight buckets for outlook: [Optimistic/Low-hidden, High-threat/Abundant, Nominal]
        let mut w_opt = 0_u32;
        let mut w_high = 0_u32;
        let mut w_nom = 0_u32;

        for h in &self.hypotheses {
            let p = i64::from(h.prob_bps);
            expected_hidden += h.constrained_hidden_army * p / i64::from(SCALE_BPS);
            expected_income += h.income900 * p / i64::from(SCALE_BPS);
            expected_cap += h.capacity900 * p / i64::from(SCALE_BPS);
            expected_cash += h.estimated_cash * p / i64::from(SCALE_BPS);

            let pu = u64::from(h.prob_bps);
            scale_acc += pu * (h.tier.income_mult_bps() as u64);
            aggr_acc += pu * u64::from(h.posture.aggression_bps());
            tech_acc += pu * u64::from(h.posture.tech_affinity_bps());
            exp_acc += pu * u64::from(h.posture.expansion_affinity_bps());

            if h.prob_bps > best.prob_bps {
                best = h;
            }
            sorted_hidden.push((h.constrained_hidden_army, h.prob_bps));

            match (h.tier, h.posture) {
                (EconomyTier::Abundant, _) | (_, Posture::EarlyRush) => w_high += h.prob_bps,
                (EconomyTier::Standard, Posture::BoomExpand | Posture::TechPush) => {
                    w_opt += h.prob_bps
                }
                _ => w_nom += h.prob_bps,
            }
        }

        sorted_hidden.sort_unstable_by_key(|&(v, _)| v);
        let mut cdf = 0_u32;
        let mut p90_hidden = expected_hidden;
        for (v, p) in sorted_hidden {
            cdf += p;
            if cdf >= 9_000 {
                p90_hidden = v;
                break;
            }
        }

        // Normalized uncertainty proxy: 10000 when uniform, drops as dominant prob rises.
        let max_p = self
            .hypotheses
            .iter()
            .map(|h| h.prob_bps)
            .max()
            .unwrap_or(0);
        let uniform = SCALE_BPS / HYPOTHESIS_COUNT as u32;
        let entropy_bps = ((SCALE_BPS.saturating_sub(max_p)) * SCALE_BPS
            / (SCALE_BPS - uniform).max(1))
        .min(SCALE_BPS);

        let to_u8 = |w: u32| -> u8 { ((w + 500) / 1000).clamp(1, 10) as u8 };

        BeliefSummary {
            expected_hidden_army: expected_hidden.max(0),
            p90_hidden_army: p90_hidden.max(expected_hidden).max(0),
            expected_income900: expected_income.max(0),
            expected_capacity900: expected_cap.max(0),
            expected_cash: expected_cash.max(0),
            dominant_tier: best.tier,
            dominant_posture: best.posture,
            economy_scale_bps: (scale_acc / u64::from(SCALE_BPS)) as u32,
            inferred_aggression_bps: (aggr_acc / u64::from(SCALE_BPS)) as u32,
            inferred_tech_bps: (tech_acc / u64::from(SCALE_BPS)) as u32,
            inferred_expansion_bps: (exp_acc / u64::from(SCALE_BPS)) as u32,
            world_weights: [to_u8(w_opt), to_u8(w_high), to_u8(w_nom)],
            entropy_bps,
            hypotheses: self
                .hypotheses
                .iter()
                .map(|h| HypothesisSnapshot {
                    tier: h.tier,
                    posture: h.posture,
                    prob_bps: h.prob_bps,
                    estimated_cash: h.estimated_cash,
                    constrained_hidden_army: h.constrained_hidden_army,
                    income900: h.income900,
                    capacity900: h.capacity900,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maintains_12_normalized_hypotheses_and_distinguishes_economy_tiers() {
        let mut filter = BeliefFilter::new(true);
        let mut summary = filter.summarize();
        assert_eq!(summary.hypotheses.len(), 12);
        assert_eq!(
            summary.hypotheses.iter().map(|h| h.prob_bps).sum::<u32>(),
            SCALE_BPS
        );

        // Simulate an abundant opponent that already fielded 38,000 in assets+losses by frame 1600.
        for step in 1..=20 {
            summary = filter.update(&Observation {
                frame: step * 16,
                dt: 16,
                observed_buildings: 12_000,
                observed_field: 22_000,
                observed_factories: 3,
                observed_workers: 2,
                raw_income900: 1_200,
                raw_production900: 2_000,
                destroyed_value_delta: if step == 1 { 6_000 } else { 0 },
                is_computer: true,
                ..Default::default()
            });
        }
        assert_eq!(summary.dominant_tier, EconomyTier::Abundant);
        assert!(summary.economy_scale_bps > 15_000);
        assert_eq!(
            summary.hypotheses.iter().map(|h| h.prob_bps).sum::<u32>(),
            SCALE_BPS
        );
    }

    #[test]
    fn tech_investment_constrains_standard_hidden_army_and_identifies_posture() {
        let mut filter = BeliefFilter::new(false);
        let mut summary = BeliefSummary::default();
        for step in 1..=30 {
            summary = filter.update(&Observation {
                frame: 3000 + step * 16,
                dt: 16,
                observed_buildings: 8_000,
                observed_tech: 4_500,
                observed_field: 900,
                observed_labs: 1,
                observed_factories: 1,
                observed_workers: 2,
                raw_income900: 1_000,
                raw_production900: 1_200,
                base_seen_recently: true,
                scout_coverage_bps: 7_500,
                is_computer: false,
                ..Default::default()
            });
        }
        assert_eq!(summary.dominant_tier, EconomyTier::Standard);
        assert_eq!(summary.dominant_posture, Posture::TechPush);
        assert!(summary.inferred_tech_bps > 6_500);
        // Under high scout coverage and heavy tech spend, hidden army must stay tightly bounded.
        assert!(summary.expected_hidden_army < 3_500);
    }

    #[test]
    fn negative_evidence_suppresses_early_rush_when_scouted_and_quiet() {
        let mut filter = BeliefFilter::new(true);
        let mut summary = BeliefSummary::default();
        for step in 1..=40 {
            summary = filter.update(&Observation {
                frame: 7400 + step * 16,
                dt: 16,
                observed_buildings: 5_000,
                observed_field: 1_500,
                observed_pressure: 0,
                observed_workers: 3,
                observed_factories: 1,
                raw_income900: 1_400,
                raw_production900: 1_200,
                scout_coverage_bps: 8_000,
                base_seen_recently: true,
                is_computer: true,
                ..Default::default()
            });
        }
        assert_ne!(summary.dominant_posture, Posture::EarlyRush);
        assert_eq!(summary.dominant_posture, Posture::BoomExpand);
        assert!(summary.inferred_expansion_bps > summary.inferred_aggression_bps);
    }
}
