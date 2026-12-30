//! Bayesian opponent state inference and resource-conserving economy ledger.
//! Maintains a discrete posterior over (EconomyTier x Funding x Posture) hypotheses
//! using resource/production conservation, negative evidence, and behavioral signals.

pub const SCALE_BPS: u32 = 10_000;
const HYPOTHESIS_COUNT: usize = 24;
const MIN_LOG_SCORE: i64 = -12_000;
const MAX_LOG_SCORE: i64 = 12_000;

/// Tunable weights, thresholds and unscouted priors for the belief filter.
/// Defaults reproduce the original hand-tuned constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeliefConfig {
    pub w_lab: i64,
    pub w_super: i64,
    pub w_tech_value: i64,
    pub w_boom: i64,
    pub w_mass: i64,
    pub w_rush: i64,
    pub w_tech_absent: i64,
    pub w_boom_absent: i64,
    pub w_rush_absent: i64,
    pub w_mass_absent: i64,
    pub w_rush_conflict: i64,
    pub tech_value_threshold: i64,
    pub boom_workers: usize,
    pub early_rush_frame: u32,
    pub early_rush_pressure: i64,
    pub early_rush_field: i64,
    pub early_rush_foot: usize,
    pub default_income900: i64,
    pub default_production_early900: i64,
    pub default_production_late900: i64,
    pub production_split_frame: u32,
    pub coverage_dark_pct: u32,
    /// Frames of production that can stand at home unseen, at most.
    pub hoard_frames: u32,
}

impl BeliefConfig {
    pub const DEFAULT: Self = Self {
        w_lab: 800,
        w_super: 800,
        w_tech_value: 400,
        w_boom: 640,
        w_mass: 560,
        w_rush: 800,
        w_tech_absent: 320,
        w_boom_absent: 280,
        w_rush_absent: 360,
        w_mass_absent: 200,
        w_rush_conflict: 560,
        tech_value_threshold: 1_500,
        boom_workers: 3,
        early_rush_frame: 7_200,
        early_rush_pressure: 700,
        early_rush_field: 1_800,
        early_rush_foot: 6,
        default_income900: 700,
        default_production_early900: 900,
        default_production_late900: 1_400,
        production_split_frame: 1_800,
        coverage_dark_pct: 70,
        hoard_frames: BUILD_UP,
    };
}

impl Default for BeliefConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Frames until a house owns its first war factory and a barracks.
const BUILD_UP: u32 = 3_600;

/// Frames of production that an unseen army is made of. Somebody who gathers
/// his tanks at home owns those of all the time since his factory stands: a
/// house was expected to own four of them for ever, and met eleven.
fn production_window(frame: u32, hoard: u32) -> u32 {
    let steady = frame.min(BUILD_UP);
    steady.max(frame.saturating_sub(BUILD_UP).min(hoard))
}

/// Income axis. Starting funds are a separate axis (see [`Funding`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum EconomyTier {
    /// Human-like 1.0x mining multiplier.
    #[default]
    Standard,
    /// Moderate bonus (e.g. VERA AI +25% virtual purifier).
    Boosted,
    /// ~2.0x mining multiplier.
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
}

/// Initial-funds axis, independent of the income multiplier.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Funding {
    /// Human-like starting funds.
    #[default]
    Standard,
    /// Large starting grant (e.g. VERA native/bonus start), normal income.
    Grant,
}

impl Funding {
    pub const ALL: [Self; 2] = [Self::Standard, Self::Grant];

    pub const fn starting_cash(self) -> i64 {
        match self {
            Self::Standard => 10_000,
            Self::Grant => 45_000,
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
    pub observed_foot: usize,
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
    pub funding: Funding,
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
    pub expected_unspent: i64,
    pub dominant_tier: EconomyTier,
    pub dominant_funding: Funding,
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
    funding: Funding,
    posture: Posture,
    log_score: i64,
    prob_bps: u32,
    cum_income: i64,
    raw_unspent: i64,
    estimated_cash: i64,
    constrained_hidden_army: i64,
    income900: i64,
    capacity900: i64,
}

// Evidence already credited to the posterior, so remembered or repeated
// signals are scored once instead of once per step.
#[derive(Debug, Clone, Copy, Default)]
struct Credited {
    labs: usize,
    supers: usize,
    tech_value: bool,
    boom: bool,
    mass: bool,
    rush: bool,
    rush_conflict: bool,
    tech_absent: bool,
    boom_absent: bool,
    rush_absent: bool,
    mass_absent: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct Fresh {
    tech: i64,
    boom: i64,
    mass: i64,
    rush: i64,
    rush_conflict: bool,
    tech_absent: bool,
    boom_absent: bool,
    rush_absent: bool,
    mass_absent: bool,
}

#[derive(Debug, Clone)]
pub struct BeliefFilter {
    hypotheses: [Hypothesis; HYPOTHESIS_COUNT],
    cum_losses: i64,
    last_frame: u32,
    first_pressure_frame: Option<u32>,
    peak_observed_total: i64,
    credited: Credited,
    initialized: bool,
    config: BeliefConfig,
}

impl Default for BeliefFilter {
    fn default() -> Self {
        Self::new(true)
    }
}

impl BeliefFilter {
    pub fn new(is_computer: bool) -> Self {
        Self::with_config(is_computer, BeliefConfig::default())
    }

    pub fn with_config(is_computer: bool, config: BeliefConfig) -> Self {
        let mut hypotheses = [Hypothesis {
            tier: EconomyTier::Standard,
            funding: Funding::Standard,
            posture: Posture::EarlyRush,
            log_score: 0,
            prob_bps: 0,
            cum_income: 0,
            raw_unspent: 0,
            estimated_cash: 0,
            constrained_hidden_army: 0,
            income900: 0,
            capacity900: 0,
        }; HYPOTHESIS_COUNT];

        let mut idx = 0;
        for tier in EconomyTier::ALL {
            for funding in Funding::ALL {
                for posture in Posture::ALL {
                    let prior = match (is_computer, tier, posture) {
                        (false, EconomyTier::Standard, _) => 1_200,
                        (false, EconomyTier::Boosted, _) => -400,
                        (false, EconomyTier::Abundant, _) => -1_400,
                        (true, EconomyTier::Standard, Posture::MassMacro) => 300,
                        (true, EconomyTier::Boosted, Posture::MassMacro) => 250,
                        (true, EconomyTier::Abundant, _) => -100,
                        _ => 0,
                    } + match (is_computer, funding) {
                        (true, Funding::Grant) => -300,
                        (false, Funding::Grant) => -2_400,
                        _ => 0,
                    };
                    hypotheses[idx] = Hypothesis {
                        tier,
                        funding,
                        posture,
                        log_score: prior,
                        prob_bps: SCALE_BPS / HYPOTHESIS_COUNT as u32,
                        cum_income: 0,
                        raw_unspent: 0,
                        estimated_cash: funding.starting_cash(),
                        constrained_hidden_army: 0,
                        income900: 0,
                        capacity900: 0,
                    };
                    idx += 1;
                }
            }
        }

        let mut filter = Self {
            hypotheses,
            cum_losses: 0,
            last_frame: 0,
            first_pressure_frame: None,
            peak_observed_total: 0,
            credited: Credited::default(),
            initialized: false,
            config,
        };
        filter.normalize();
        filter
    }

    pub fn update(&mut self, obs: &Observation) -> BeliefSummary {
        if !self.initialized {
            let config = self.config;
            *self = Self::with_config(obs.is_computer, config);
            self.initialized = true;
            self.last_frame = obs.frame;
        }
        let config = self.config;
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
            config.default_income900
        }
        .clamp(300, 15_000);

        let base_prod900 = if obs.raw_production900 > 0 {
            obs.raw_production900
        } else if obs.frame > config.production_split_frame {
            config.default_production_late900
        } else {
            config.default_production_early900
        }
        .clamp(400, 20_000);

        let coverage = obs.scout_coverage_bps.min(SCALE_BPS);
        let dark_share_bps = i64::from(SCALE_BPS - coverage * config.coverage_dark_pct / 100);

        let fresh = if dt > 0 {
            self.credit_evidence(obs)
        } else {
            Fresh::default()
        };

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

            let total_budget = h.funding.starting_cash() + h.cum_income;
            let accounted = observed_total + self.cum_losses;
            let raw_unspent = (total_budget - accounted).max(0);
            h.raw_unspent = raw_unspent;
            h.income900 = est_income900;

            // raw_production900 already reflects the observed parallel lanes, so it is a cap.
            let prod_cap = base_prod900.clamp(400, 40_000);
            h.capacity900 = if h.funding == Funding::Standard {
                prod_cap.min(est_income900.max(600) * 3 / 2)
            } else {
                prod_cap
            };

            // Constrain hidden army by BOTH remaining unspent cash AND feasible production time.
            let cash_cap = raw_unspent * h.posture.army_share_bps() / i64::from(SCALE_BPS);
            let active_prod_frames = i64::from(production_window(obs.frame, config.hoard_frames));
            let time_prod_cap = (h.capacity900 * active_prod_frames / 900
                - obs.observed_field
                - self.cum_losses / 2)
                .max(0);
            let raw_hidden = cash_cap.min(time_prod_cap);
            let hidden = (raw_hidden * dark_share_bps / i64::from(SCALE_BPS)).max(0);
            h.constrained_hidden_army = hidden;
            // Hidden army and liquid cash are drawn from the same unexplained budget.
            h.estimated_cash = (raw_unspent - hidden).max(0);

            // Likelihood update (only when dt > 0 so repeated calls on same frame stay idempotent).
            if dt > 0 {
                let delta_ll =
                    Self::step_log_likelihood(h, obs, total_budget, accounted, &fresh, dt, &config);
                h.log_score = (h.log_score + delta_ll).clamp(MIN_LOG_SCORE, MAX_LOG_SCORE);
            }
        }

        self.normalize();
        self.summarize()
    }

    fn credit_evidence(&mut self, obs: &Observation) -> Fresh {
        let config = self.config;
        let mut fresh = Fresh::default();
        if obs.observed_labs > self.credited.labs {
            let gain = obs.observed_labs - self.credited.labs;
            self.credited.labs = obs.observed_labs;
            fresh.tech += config.w_lab * gain as i64;
        }
        if obs.observed_supers > self.credited.supers {
            let gain = obs.observed_supers - self.credited.supers;
            self.credited.supers = obs.observed_supers;
            fresh.tech += config.w_super * gain as i64;
        }
        if !self.credited.tech_value && obs.observed_tech >= config.tech_value_threshold {
            self.credited.tech_value = true;
            // A visible lab already carries its own price inside observed_tech;
            // credit the spend only when it is the sole tech evidence.
            if fresh.tech == 0 {
                fresh.tech += config.w_tech_value;
            }
        }
        if !self.credited.boom && obs.observed_workers >= config.boom_workers {
            self.credited.boom = true;
            fresh.boom += config.w_boom;
        }
        if !self.credited.mass && (obs.observed_factories >= 2 || obs.observed_field >= 4_500) {
            self.credited.mass = true;
            fresh.mass += config.w_mass;
        }
        let has_tech = obs.observed_labs > 0
            || obs.observed_supers > 0
            || obs.observed_tech >= config.tech_value_threshold;
        let has_boom = obs.observed_workers >= config.boom_workers;
        let has_early_rush = obs.frame <= config.early_rush_frame
            && (obs.observed_pressure >= config.early_rush_pressure
                || self.first_pressure_frame.is_some()
                || obs.observed_field >= config.early_rush_field
                || obs.observed_foot >= config.early_rush_foot);
        let coverage = obs.scout_coverage_bps.min(SCALE_BPS);
        if !self.credited.rush && has_early_rush {
            self.credited.rush = true;
            fresh.rush += config.w_rush;
        }
        if !self.credited.rush_conflict && has_early_rush {
            self.credited.rush_conflict = true;
            fresh.rush_conflict = true;
        }
        if !self.credited.tech_absent && !has_tech && obs.base_seen_recently && obs.frame > 6_500 {
            self.credited.tech_absent = true;
            fresh.tech_absent = true;
        }
        if !self.credited.boom_absent && !has_boom && obs.base_seen_recently && obs.frame > 5_500 {
            self.credited.boom_absent = true;
            fresh.boom_absent = true;
        }
        if !self.credited.rush_absent
            && obs.frame > 7_200
            && coverage >= 5_000
            && obs.observed_pressure == 0
        {
            self.credited.rush_absent = true;
            fresh.rush_absent = true;
        }
        if !self.credited.mass_absent
            && obs.base_seen_recently
            && obs.frame > 8_000
            && obs.observed_factories <= 1
        {
            self.credited.mass_absent = true;
            fresh.mass_absent = true;
        }
        fresh
    }

    fn step_log_likelihood(
        h: &Hypothesis,
        obs: &Observation,
        total_budget: i64,
        accounted: i64,
        fresh: &Fresh,
        dt: u32,
        config: &BeliefConfig,
    ) -> i64 {
        let step_scale = i64::from(dt).clamp(1, 64);
        let mut ll = 0_i64;

        // 1. Resource conservation: if observed spending + losses exceed a hypothesis's budget,
        //    sharply penalize it; if it fits comfortably under a standard economy, mildly favor it.
        let deficit = accounted - total_budget;
        if deficit > 1_500 {
            ll -= (deficit / 400).min(180) * step_scale / 16;
        } else if h.tier == EconomyTier::Standard && obs.frame > 3_000 && deficit < 0 {
            ll += 4 * step_scale / 16;
        }

        // 2. Tech & expansion signals vs Posture, each credited once per novel event.
        match h.posture {
            Posture::TechPush => {
                ll += fresh.tech;
                if fresh.tech_absent {
                    ll -= config.w_tech_absent;
                }
                if fresh.rush_conflict {
                    ll -= config.w_rush_conflict / 2;
                }
            }
            Posture::BoomExpand => {
                ll += fresh.boom;
                if fresh.boom_absent {
                    ll -= config.w_boom_absent;
                }
                if fresh.rush_conflict {
                    ll -= config.w_rush_conflict;
                }
            }
            Posture::EarlyRush => {
                ll += fresh.rush;
                if fresh.rush_absent {
                    ll -= config.w_rush_absent;
                }
            }
            Posture::MassMacro => {
                ll += fresh.mass;
                if fresh.mass_absent {
                    ll -= config.w_mass_absent;
                }
                if fresh.rush_conflict {
                    ll -= config.w_rush_conflict;
                }
            }
        }

        // 3. Negative evidence on hidden army under high scout coverage:
        //    if we have high coverage and see very little field army, penalize high-resource hypotheses.
        if obs.scout_coverage_bps.min(SCALE_BPS) >= 6_500 && obs.frame > 4_000 {
            let gap = h.constrained_hidden_army - obs.observed_field;
            if gap > 3_500 && (h.tier == EconomyTier::Abundant || h.funding == Funding::Grant) {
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
        let mut expected_unspent = 0_i64;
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
            expected_unspent += h.raw_unspent * p / i64::from(SCALE_BPS);

            let pu = u64::from(h.prob_bps);
            scale_acc += pu * (h.tier.income_mult_bps() as u64);
            aggr_acc += pu * u64::from(h.posture.aggression_bps());
            tech_acc += pu * u64::from(h.posture.tech_affinity_bps());
            exp_acc += pu * u64::from(h.posture.expansion_affinity_bps());

            if h.prob_bps > best.prob_bps {
                best = h;
            }
            sorted_hidden.push((h.constrained_hidden_army, h.prob_bps));

            match (h.tier, h.funding, h.posture) {
                (_, Funding::Grant, _) | (_, _, Posture::EarlyRush) => w_high += h.prob_bps,
                (
                    EconomyTier::Standard,
                    Funding::Standard,
                    Posture::BoomExpand | Posture::TechPush,
                ) => w_opt += h.prob_bps,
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
            expected_unspent: expected_unspent.max(0),
            dominant_tier: best.tier,
            dominant_funding: best.funding,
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
                    funding: h.funding,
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
    fn computer_capacity_does_not_multiply_observed_lanes_twice() {
        let mut filter = BeliefFilter::new(true);
        let mut summary = filter.summarize();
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
        // raw_production900 already reflects the observed parallel lanes.
        assert!(
            summary.expected_capacity900 <= 2_000,
            "capacity {} multiplied observed lanes twice",
            summary.expected_capacity900
        );
    }

    #[test]
    fn stale_remembered_tech_evidence_is_credited_once() {
        let mut filter = BeliefFilter::new(false);
        let mut summary = BeliefSummary::default();
        for step in 1..=100 {
            summary = filter.update(&Observation {
                frame: 3000 + step * 16,
                dt: 16,
                observed_buildings: 8_000,
                observed_tech: 0,
                observed_field: 900,
                observed_labs: 1,
                observed_factories: 1,
                observed_workers: 2,
                raw_income900: 1_000,
                raw_production900: 1_200,
                is_computer: false,
                ..Default::default()
            });
        }
        assert!(
            summary.inferred_tech_bps < 7_500,
            "stale tech evidence accumulated to {}",
            summary.inferred_tech_bps
        );
    }

    #[test]
    fn maintains_24_normalized_hypotheses_and_separates_funding_from_income() {
        let mut filter = BeliefFilter::new(true);
        let mut summary = filter.summarize();
        assert_eq!(summary.hypotheses.len(), 24);
        assert_eq!(
            summary.hypotheses.iter().map(|h| h.prob_bps).sum::<u32>(),
            SCALE_BPS
        );
        assert!(
            summary
                .hypotheses
                .iter()
                .any(|h| h.funding == Funding::Grant && h.tier == EconomyTier::Standard)
        );
        assert!(
            summary
                .hypotheses
                .iter()
                .any(|h| h.funding == Funding::Standard && h.tier == EconomyTier::Abundant)
        );

        // Simulate an opponent that already fielded 38,000 in assets+losses by frame 1600
        // without boosted mining income.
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
        assert_eq!(summary.dominant_funding, Funding::Grant);
        assert_eq!(
            summary.hypotheses.iter().map(|h| h.prob_bps).sum::<u32>(),
            SCALE_BPS
        );
    }

    #[test]
    fn an_army_that_nobody_meets_keeps_growing_up_to_a_limit() {
        assert_eq!(production_window(1_600, 9_000), 1_600);
        assert_eq!(production_window(7_200, 9_000), 3_600, "as before");
        assert_eq!(production_window(10_800, 9_000), 7_200);
        assert_eq!(production_window(40_000, 9_000), 9_000);
        assert_eq!(production_window(40_000, BUILD_UP), 3_600, "off");
    }

    #[test]
    fn hidden_army_and_cash_share_the_same_unexplained_budget() {
        let mut filter = BeliefFilter::new(false);
        let summary = filter.update(&Observation {
            frame: 3_600,
            dt: 0,
            observed_buildings: 0,
            observed_field: 0,
            raw_income900: 1_000,
            raw_production900: 1_000,
            is_computer: false,
            ..Default::default()
        });
        for h in &summary.hypotheses {
            assert!(
                h.estimated_cash + h.constrained_hidden_army <= h.funding.starting_cash(),
                "cash {} + hidden {} exceeds {} starting cash",
                h.estimated_cash,
                h.constrained_hidden_army,
                h.funding.starting_cash()
            );
        }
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

    #[test]
    fn early_field_or_infantry_mass_credits_rush_away_from_home() {
        let mut filter = BeliefFilter::new(false);
        let summary = filter.update(&Observation {
            frame: 4_352,
            dt: 4_352,
            observed_buildings: 2_400,
            observed_field: 1_900,
            observed_foot: 10,
            observed_pressure: 0,
            observed_factories: 1,
            raw_income900: 900,
            raw_production900: 900,
            ..Default::default()
        });
        assert_eq!(summary.dominant_posture, Posture::EarlyRush);
        assert!(summary.inferred_aggression_bps >= 6_000);
        let mut calm = BeliefFilter::new(false);
        let quiet = calm.update(&Observation {
            frame: 4_352,
            dt: 4_352,
            observed_buildings: 2_400,
            observed_field: 900,
            observed_foot: 2,
            observed_pressure: 0,
            observed_factories: 1,
            raw_income900: 900,
            raw_production900: 900,
            ..Default::default()
        });
        assert_ne!(quiet.dominant_posture, Posture::EarlyRush);
    }

    #[test]
    fn belief_config_defaults_match_original_knobs() {
        let c = BeliefConfig::default();
        assert_eq!(c.w_lab, 800);
        assert_eq!(c.w_super, 800);
        assert_eq!(c.w_tech_value, 400);
        assert_eq!(c.w_boom, 640);
        assert_eq!(c.w_mass, 560);
        assert_eq!(c.w_rush, 800);
        assert_eq!(c.early_rush_frame, 7_200);
        assert_eq!(c.early_rush_pressure, 700);
        assert_eq!(c.early_rush_field, 1_800);
        assert_eq!(c.early_rush_foot, 6);
        assert_eq!(c.boom_workers, 3);
        assert_eq!(c.default_income900, 700);
        assert_eq!(c.default_production_early900, 900);
        assert_eq!(c.default_production_late900, 1_400);
        assert_eq!(c.production_split_frame, 1_800);
        assert_eq!(c.coverage_dark_pct, 70);
    }

    fn tech_scenario(cfg: BeliefConfig) -> BeliefSummary {
        let mut filter = BeliefFilter::with_config(false, cfg);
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
        summary
    }

    #[test]
    fn default_belief_config_reproduces_new_filter_outcomes() {
        let mut legacy = BeliefFilter::new(false);
        let mut configured = BeliefFilter::with_config(false, BeliefConfig::default());
        for step in 1..=30 {
            let obs = Observation {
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
            };
            assert_eq!(legacy.update(&obs), configured.update(&obs), "step {step}");
        }
    }

    #[test]
    fn belief_config_weights_drive_tech_inference() {
        let default = tech_scenario(BeliefConfig::default());
        let muted = tech_scenario(BeliefConfig {
            w_lab: 0,
            w_super: 0,
            w_tech_value: 0,
            ..Default::default()
        });
        assert_eq!(default.dominant_posture, Posture::TechPush);
        assert!(default.inferred_tech_bps > muted.inferred_tech_bps);
    }
}
