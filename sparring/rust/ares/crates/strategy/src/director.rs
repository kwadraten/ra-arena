//! Unified strategic director coordinating campaign and economy proposals.
//! Evaluates Attack, Harass, Expand, Develop, Defend, Wait, and BaseTrade
//! postures jointly using Bayesian enemy belief, Lanchester predictions, and timing windows.

use crate::{
    belief::BeliefSummary,
    lanchester::{BattlePrediction, Outcome},
    timing::TimingReport,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum StrategicPosture {
    Attack,
    Harass,
    Expand,
    Develop,
    Defend,
    #[default]
    Wait,
    BaseTrade,
}

impl StrategicPosture {
    pub const ALL: [Self; 7] = [
        Self::Attack,
        Self::Harass,
        Self::Expand,
        Self::Develop,
        Self::Defend,
        Self::Wait,
        Self::BaseTrade,
    ];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TechPivot {
    #[default]
    None,
    AntiAir,
    Siege,
    HeavyArmor,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CampaignProposal {
    pub can_attack: bool,
    pub can_harass: bool,
    pub can_base_trade: bool,
    pub required_force: i64,
    pub available_force: i64,
    pub home_threat: i64,
    pub home_defense: i64,
    pub target_value: i64,
    pub travel_frames: u32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct EconomyProposal {
    pub can_expand: bool,
    pub expand_cost: i32,
    pub expand_income_gain: i64,
    pub can_develop_tech: bool,
    pub tech_cost: i32,
    pub tech_counter_gain: i64,
    pub free_cash: i32,
}

#[derive(Debug, Clone, Default)]
pub struct DirectorInput {
    pub frame: u32,
    pub campaign: CampaignProposal,
    pub economy: EconomyProposal,
    pub belief: BeliefSummary,
    pub prediction: BattlePrediction,
    pub timing: TimingReport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostureScore {
    pub posture: StrategicPosture,
    pub score: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StrategicAllocation {
    pub posture: StrategicPosture,
    pub economy_cash_budget: i32,
    pub assault_force_share_bps: u32,
    pub reserve_force_share_bps: u32,
    pub task_deadline_frame: u32,
    pub muster_gate_scale_bps: u32,
    pub expansion_pace_bps: u32,
    pub tech_pivot: TechPivot,
    pub scores: Vec<PostureScore>,
}

/// Hand-picked director weights. Multiplicative terms share denominator 60;
/// `*_bps` fields are basis points and `*_n60` numerators over 60.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Weights {
    pub attack_odds_pivot_bps: i64,
    pub attack_odds_n60: i64,
    pub attack_target_n60: i64,
    pub attack_target_cap: i64,
    pub attack_urgency_n60: i64,
    pub attack_wait_cost_n60: i64,
    pub attack_home_gap_n60: i64,
    pub harass_min_force: i64,
    pub harass_base: i64,
    pub harass_eco_n60: i64,
    pub harass_anti_boom_n60: i64,
    pub harass_home_gap_n60: i64,
    pub expand_gain_n60: i64,
    pub expand_cost_n60: i64,
    pub expand_urgency_n60: i64,
    pub expand_home_gap_n60: i64,
    pub develop_deficit_bonus: i64,
    pub develop_base_bonus: i64,
    pub develop_gain_n60: i64,
    pub develop_cost_n60: i64,
    pub develop_rush_n60: i64,
    pub develop_home_gap_n60: i64,
    pub defend_gap_base: i64,
    pub defend_gap_n60: i64,
    pub defend_threat_base: i64,
    pub defend_threat_n60: i64,
    pub defend_idle: i64,
    pub wait_growth_bonus: i64,
    pub wait_decline_n60: i64,
    pub wait_cost_n60: i64,
    pub wait_urgency_n60: i64,
    pub wait_loss_bonus: i64,
    pub trade_min_force: i64,
    pub trade_min_odds_bps: i64,
    pub trade_base: i64,
    pub trade_target_n60: i64,
    pub trade_target_cap: i64,
    pub trade_home_gap_n60: i64,
    pub trade_threat_n60: i64,
    pub trade_idle: i64,
    pub pivot_aa_gap: i64,
    pub pivot_tech_bps: i64,
    pub pivot_siege_gap: i64,
    pub pivot_armor_aggression_bps: i64,
    pub gate_urgent_threshold_bps: i64,
    pub gate_urgent_bps: i64,
    pub gate_pressing_threshold_bps: i64,
    pub gate_pressing_bps: i64,
    pub gate_cautious_growth: i64,
    pub gate_cautious_bps: i64,
    pub share_attack_bps: i64,
    pub share_harass_bps: i64,
    pub share_defend_bps: i64,
    pub share_idle_bps: i64,
    pub cash_combat_n60: i64,
    pub cash_idle_n60: i64,
    pub pace_expand_bps: i64,
    pub pace_slow_bps: i64,
    pub pace_decline_growth: i64,
    pub deadline_min_frames: i64,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            attack_odds_pivot_bps: 5_000,
            attack_odds_n60: 30,
            attack_target_n60: 10,
            attack_target_cap: 3_000,
            attack_urgency_n60: 15,
            attack_wait_cost_n60: 30,
            attack_home_gap_n60: 120,
            harass_min_force: 1_000,
            harass_base: 900,
            harass_eco_n60: 30,
            harass_anti_boom_n60: 10,
            harass_home_gap_n60: 60,
            expand_gain_n60: 90,
            expand_cost_n60: 20,
            expand_urgency_n60: 12,
            expand_home_gap_n60: 60,
            develop_deficit_bonus: 2_400,
            develop_base_bonus: 600,
            develop_gain_n60: 60,
            develop_cost_n60: 20,
            develop_rush_n60: 10,
            develop_home_gap_n60: 60,
            defend_gap_base: 2_500,
            defend_gap_n60: 180,
            defend_threat_base: 800,
            defend_threat_n60: 30,
            defend_idle: -1_500,
            wait_growth_bonus: 900,
            wait_decline_n60: 60,
            wait_cost_n60: 60,
            wait_urgency_n60: 20,
            wait_loss_bonus: 1_200,
            trade_min_force: 2_500,
            trade_min_odds_bps: 5_500,
            trade_base: 1_800,
            trade_target_n60: 12,
            trade_target_cap: 3_500,
            trade_home_gap_n60: 60,
            trade_threat_n60: 20,
            trade_idle: -10_000,
            pivot_aa_gap: 400,
            pivot_tech_bps: 7_000,
            pivot_siege_gap: 600,
            pivot_armor_aggression_bps: 6_500,
            gate_urgent_threshold_bps: 7_000,
            gate_urgent_bps: 7_800,
            gate_pressing_threshold_bps: 4_500,
            gate_pressing_bps: 8_800,
            gate_cautious_growth: 300,
            gate_cautious_bps: 11_200,
            share_attack_bps: 8_200,
            share_harass_bps: 4_000,
            share_defend_bps: 1_500,
            share_idle_bps: 2_500,
            cash_combat_n60: 20,
            cash_idle_n60: 40,
            pace_expand_bps: 12_500,
            pace_slow_bps: 6_500,
            pace_decline_growth: -400,
            deadline_min_frames: 900,
        }
    }
}

fn compute_scores(input: &DirectorInput, w: &Weights) -> Vec<PostureScore> {
    let c = &input.campaign;
    let e = &input.economy;
    let p = &input.prediction;
    let t = &input.timing;

    let mut scores = Vec::with_capacity(StrategicPosture::ALL.len());
    let home_gap = (c.home_threat - c.home_defense).max(0);
    let net_growth = t.net_growth_delta_900;
    let win_prob = i64::from(p.win_prob_bps);

    for posture in StrategicPosture::ALL {
        let score = match posture {
            StrategicPosture::Attack => {
                if !c.can_attack || c.available_force <= 0 {
                    -50_000
                } else {
                    let odds_term = (win_prob - w.attack_odds_pivot_bps) * w.attack_odds_n60 / 60;
                    let target_term =
                        (c.target_value * w.attack_target_n60 / 60).min(w.attack_target_cap);
                    let timing_term = i64::from(t.urgency_bps) * w.attack_urgency_n60 / 60
                        + t.wait_cost_per_900 * w.attack_wait_cost_n60 / 60;
                    let home_pen = home_gap * w.attack_home_gap_n60 / 60;
                    odds_term + target_term + timing_term - home_pen
                }
            }
            StrategicPosture::Harass => {
                if !c.can_harass || c.available_force < w.harass_min_force {
                    -40_000
                } else {
                    let eco_pressure = (-net_growth).max(0) * w.harass_eco_n60 / 60;
                    let anti_boom = i64::from(input.belief.inferred_expansion_bps)
                        * w.harass_anti_boom_n60
                        / 60;
                    w.harass_base + eco_pressure + anti_boom - home_gap * w.harass_home_gap_n60 / 60
                }
            }
            StrategicPosture::Expand => {
                if !e.can_expand {
                    -40_000
                } else {
                    let roi = e.expand_income_gain * w.expand_gain_n60 / 60
                        - i64::from(e.expand_cost) * w.expand_cost_n60 / 60;
                    let urgency_pen = i64::from(t.urgency_bps) * w.expand_urgency_n60 / 60;
                    roi - home_gap * w.expand_home_gap_n60 / 60 - urgency_pen
                }
            }
            StrategicPosture::Develop => {
                if !e.can_develop_tech {
                    -40_000
                } else {
                    let deficit_bonus = if p.deficits.anti_air_gap > 0 || p.deficits.siege_gap > 0 {
                        w.develop_deficit_bonus
                    } else {
                        w.develop_base_bonus
                    };
                    let counter = e.tech_counter_gain * w.develop_gain_n60 / 60 + deficit_bonus
                        - i64::from(e.tech_cost) * w.develop_cost_n60 / 60;
                    let rush_pen =
                        i64::from(input.belief.inferred_aggression_bps) * w.develop_rush_n60 / 60;
                    counter - home_gap * w.develop_home_gap_n60 / 60 - rush_pen
                }
            }
            StrategicPosture::Defend => {
                if home_gap > 0 {
                    w.defend_gap_base + home_gap * w.defend_gap_n60 / 60
                } else if c.home_threat > 0 {
                    w.defend_threat_base + c.home_threat * w.defend_threat_n60 / 60
                } else {
                    w.defend_idle
                }
            }
            StrategicPosture::Wait => {
                let growth_ok = if net_growth >= 0 {
                    w.wait_growth_bonus
                } else {
                    -net_growth * w.wait_decline_n60 / 60
                };
                let wait_pen = t.wait_cost_per_900 * w.wait_cost_n60 / 60
                    + i64::from(t.urgency_bps) * w.wait_urgency_n60 / 60;
                let loss_bonus = if p.outcome == Outcome::Loss && home_gap == 0 {
                    w.wait_loss_bonus
                } else {
                    0
                };
                growth_ok + loss_bonus - wait_pen
            }
            StrategicPosture::BaseTrade => {
                if !c.can_base_trade || c.available_force < w.trade_min_force {
                    -60_000
                } else if home_gap > 0 && win_prob >= w.trade_min_odds_bps {
                    w.trade_base
                        + (c.target_value * w.trade_target_n60 / 60).min(w.trade_target_cap)
                        + home_gap * w.trade_home_gap_n60 / 60
                        - c.home_threat * w.trade_threat_n60 / 60
                } else {
                    w.trade_idle
                }
            }
        };
        scores.push(PostureScore { posture, score });
    }
    scores
}

fn build_allocation(
    input: &DirectorInput,
    w: &Weights,
    best: StrategicPosture,
    scores: Vec<PostureScore>,
) -> StrategicAllocation {
    let c = &input.campaign;
    let e = &input.economy;
    let p = &input.prediction;
    let t = &input.timing;
    let net_growth = t.net_growth_delta_900;

    // Dynamic tech pivot driven by Lanchester deficits & enemy posture, replacing fixed frame thresholds.
    let tech_pivot = if p.deficits.anti_air_gap > w.pivot_aa_gap
        || i64::from(input.belief.inferred_tech_bps) > w.pivot_tech_bps
            && p.deficits.anti_air_gap > 0
    {
        TechPivot::AntiAir
    } else if p.deficits.siege_gap > w.pivot_siege_gap || p.outcome == Outcome::Stalemate {
        TechPivot::Siege
    } else if i64::from(input.belief.inferred_aggression_bps) > w.pivot_armor_aggression_bps {
        TechPivot::HeavyArmor
    } else {
        TechPivot::None
    };

    // Dynamic muster gate scaling: lower when timing urgency or economic deficit demands action,
    // raise when recent battle prediction is unfavorable and growth is positive.
    let base_gate = if i64::from(t.urgency_bps) >= w.gate_urgent_threshold_bps {
        w.gate_urgent_bps
    } else if i64::from(t.urgency_bps) >= w.gate_pressing_threshold_bps {
        w.gate_pressing_bps
    } else if net_growth >= w.gate_cautious_growth && p.outcome == Outcome::Loss {
        w.gate_cautious_bps
    } else {
        10_000
    };
    let muster_gate_scale_bps = base_gate.clamp(7_200, 12_000) as u32;

    let assault_share = match best {
        StrategicPosture::Attack | StrategicPosture::BaseTrade => w.share_attack_bps,
        StrategicPosture::Harass => w.share_harass_bps,
        StrategicPosture::Defend => w.share_defend_bps,
        StrategicPosture::Expand | StrategicPosture::Develop | StrategicPosture::Wait => {
            w.share_idle_bps
        }
    };
    let reserve_share = 10_000 - assault_share;

    let economy_cash_budget = match best {
        StrategicPosture::Expand => e.expand_cost.min(e.free_cash).max(0),
        StrategicPosture::Develop => e.tech_cost.min(e.free_cash).max(0),
        StrategicPosture::Defend | StrategicPosture::Attack => {
            (i64::from(e.free_cash) * w.cash_combat_n60 / 60).max(0) as i32
        }
        _ => (i64::from(e.free_cash) * w.cash_idle_n60 / 60).max(0) as i32,
    };

    let expansion_pace_bps = if matches!(best, StrategicPosture::Expand) {
        w.pace_expand_bps
    } else if net_growth < w.pace_decline_growth || matches!(best, StrategicPosture::Defend) {
        w.pace_slow_bps
    } else {
        10_000
    } as u32;

    let task_deadline_frame = t.earliest_close_frame.unwrap_or_else(|| {
        input
            .frame
            .saturating_add(c.travel_frames.max(w.deadline_min_frames as u32))
    });

    StrategicAllocation {
        posture: best,
        economy_cash_budget,
        assault_force_share_bps: assault_share as u32,
        reserve_force_share_bps: reserve_share as u32,
        task_deadline_frame,
        muster_gate_scale_bps,
        expansion_pace_bps,
        tech_pivot,
        scores,
    }
}

pub fn decide(input: &DirectorInput, w: &Weights) -> StrategicAllocation {
    let scores = compute_scores(input, w);
    let best = scores
        .iter()
        .max_by_key(|s| s.score)
        .map_or(StrategicPosture::Wait, |s| s.posture);
    build_allocation(input, w, best, scores)
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
}

/// Evaluates director postures with optional softmax exploration over the 7 posture scores.
/// When `tau == 0`, returns `(decide(input, w), 1.0)` identically.
pub fn decide_with_exploration(
    input: &DirectorInput,
    w: &Weights,
    tau: u32,
    seed: u64,
) -> (StrategicAllocation, f64) {
    if tau == 0 {
        return (decide(input, w), 1.0);
    }
    let scores = compute_scores(input, w);
    let max_s = scores.iter().map(|s| s.score).max().unwrap_or(0);
    let tau_f = f64::from(tau);
    let mut weights = [0.0_f64; 7];
    let mut sum_w = 0.0_f64;
    for (i, s) in scores.iter().enumerate() {
        let wi = ((s.score - max_s) as f64 / tau_f).exp();
        weights[i] = wi;
        sum_w += wi;
    }
    let mut probs = [0.0_f64; 7];
    for i in 0..scores.len() {
        probs[i] = weights[i] / sum_w;
    }
    let mut rng = SplitMix64(seed ^ u64::from(input.frame).wrapping_mul(0x517cc1b727220a95));
    let u = (rng.next_u64() >> 11) as f64 / ((1u64 << 53) as f64);
    let mut cdf = 0.0_f64;
    let mut chosen_idx = None;
    let mut last_positive = 0_usize;
    for (i, &p) in probs.iter().enumerate() {
        if p > 0.0 {
            last_positive = i;
        }
        cdf += p;
        if chosen_idx.is_none() && u < cdf {
            chosen_idx = Some(i);
        }
    }
    let chosen_idx = chosen_idx.unwrap_or(last_positive);
    let chosen_posture = scores[chosen_idx].posture;
    let propensity = probs[chosen_idx];
    (
        build_allocation(input, w, chosen_posture, scores),
        propensity,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timing::TimingInput;

    #[test]
    fn urgent_economic_deficit_shifts_from_wait_to_attack_or_harass_and_lowers_gate() {
        let timing = crate::timing::analyze(&TimingInput {
            frame: 5000,
            travel_frames: 400,
            own_field: 5000,
            own_income900: 1100,
            own_capacity900: 1400,
            enemy_field: 3500,
            enemy_income900: 2500,
            enemy_capacity900: 2500,
            ..Default::default()
        });
        let alloc = decide(
            &DirectorInput {
                frame: 5000,
                campaign: CampaignProposal {
                    can_attack: true,
                    can_harass: true,
                    available_force: 5000,
                    target_value: 6000,
                    travel_frames: 400,
                    ..Default::default()
                },
                economy: EconomyProposal {
                    free_cash: 2500,
                    ..Default::default()
                },
                prediction: BattlePrediction {
                    outcome: Outcome::Win,
                    win_prob_bps: 7200,
                    ..Default::default()
                },
                timing,
                ..Default::default()
            },
            &Weights::default(),
        );
        assert!(matches!(
            alloc.posture,
            StrategicPosture::Attack | StrategicPosture::Harass
        ));
        assert!(alloc.muster_gate_scale_bps < 10_000);
    }

    #[test]
    fn anti_air_deficit_triggers_develop_and_aa_tech_pivot() {
        let mut pred = BattlePrediction {
            outcome: Outcome::Loss,
            win_prob_bps: 2000,
            ..Default::default()
        };
        pred.deficits.anti_air_gap = 1800;

        let alloc = decide(
            &DirectorInput {
                frame: 4200,
                economy: EconomyProposal {
                    can_develop_tech: true,
                    tech_cost: 1000,
                    tech_counter_gain: 1500,
                    free_cash: 1500,
                    ..Default::default()
                },
                prediction: pred,
                ..Default::default()
            },
            &Weights::default(),
        );
        assert_eq!(alloc.posture, StrategicPosture::Develop);
        assert_eq!(alloc.tech_pivot, TechPivot::AntiAir);
    }

    /// Pre-registry implementation, kept verbatim as an independent oracle.
    fn legacy_decide(input: &DirectorInput) -> StrategicAllocation {
        let c = &input.campaign;
        let e = &input.economy;
        let p = &input.prediction;
        let t = &input.timing;

        let mut scores = Vec::with_capacity(StrategicPosture::ALL.len());
        let home_gap = (c.home_threat - c.home_defense).max(0);
        let net_growth = t.net_growth_delta_900;
        let win_prob = i64::from(p.win_prob_bps);

        for posture in StrategicPosture::ALL {
            let score = match posture {
                StrategicPosture::Attack => {
                    if !c.can_attack || c.available_force <= 0 {
                        -50_000
                    } else {
                        let odds_term = (win_prob - 5_000) / 2;
                        let target_term = (c.target_value / 6).min(3_000);
                        let timing_term = i64::from(t.urgency_bps) / 4 + t.wait_cost_per_900 / 2;
                        let home_pen = home_gap * 2;
                        odds_term + target_term + timing_term - home_pen
                    }
                }
                StrategicPosture::Harass => {
                    if !c.can_harass || c.available_force < 1_000 {
                        -40_000
                    } else {
                        let eco_pressure = (-net_growth).max(0) / 2;
                        let anti_boom = i64::from(input.belief.inferred_expansion_bps) / 6;
                        900 + eco_pressure + anti_boom - home_gap
                    }
                }
                StrategicPosture::Expand => {
                    if !e.can_expand {
                        -40_000
                    } else {
                        let roi = e.expand_income_gain * 3 / 2 - i64::from(e.expand_cost) / 3;
                        let urgency_pen = i64::from(t.urgency_bps) / 5;
                        roi - home_gap - urgency_pen
                    }
                }
                StrategicPosture::Develop => {
                    if !e.can_develop_tech {
                        -40_000
                    } else {
                        let deficit_bonus =
                            if p.deficits.anti_air_gap > 0 || p.deficits.siege_gap > 0 {
                                2_400
                            } else {
                                600
                            };
                        let counter =
                            e.tech_counter_gain + deficit_bonus - i64::from(e.tech_cost) / 3;
                        let rush_pen = i64::from(input.belief.inferred_aggression_bps) / 6;
                        counter - home_gap - rush_pen
                    }
                }
                StrategicPosture::Defend => {
                    if home_gap > 0 {
                        2_500 + home_gap * 3
                    } else if c.home_threat > 0 {
                        800 + c.home_threat / 2
                    } else {
                        -1_500
                    }
                }
                StrategicPosture::Wait => {
                    let growth_ok = if net_growth >= 0 { 900 } else { -net_growth };
                    let wait_pen = t.wait_cost_per_900 + i64::from(t.urgency_bps) / 3;
                    let loss_bonus = if p.outcome == Outcome::Loss && home_gap == 0 {
                        1_200
                    } else {
                        0
                    };
                    growth_ok + loss_bonus - wait_pen
                }
                StrategicPosture::BaseTrade => {
                    if !c.can_base_trade || c.available_force < 2_500 {
                        -60_000
                    } else if home_gap > 0 && win_prob >= 5_500 {
                        1_800 + (c.target_value / 5).min(3_500) + home_gap - (c.home_threat / 3)
                    } else {
                        -10_000
                    }
                }
            };
            scores.push(PostureScore { posture, score });
        }

        let best = scores
            .iter()
            .max_by_key(|s| s.score)
            .map_or(StrategicPosture::Wait, |s| s.posture);

        let tech_pivot = if p.deficits.anti_air_gap > 400
            || input.belief.inferred_tech_bps > 7_000 && p.deficits.anti_air_gap > 0
        {
            TechPivot::AntiAir
        } else if p.deficits.siege_gap > 600 || p.outcome == Outcome::Stalemate {
            TechPivot::Siege
        } else if input.belief.inferred_aggression_bps > 6_500 {
            TechPivot::HeavyArmor
        } else {
            TechPivot::None
        };

        let base_gate = if t.urgency_bps >= 7_000 {
            7_800
        } else if t.urgency_bps >= 4_500 {
            8_800
        } else if net_growth >= 300 && p.outcome == Outcome::Loss {
            11_200
        } else {
            10_000
        };
        let muster_gate_scale_bps = base_gate.clamp(7_200, 12_000);

        let (assault_share, reserve_share) = match best {
            StrategicPosture::Attack | StrategicPosture::BaseTrade => (8_200, 1_800),
            StrategicPosture::Harass => (4_000, 6_000),
            StrategicPosture::Defend => (1_500, 8_500),
            StrategicPosture::Expand | StrategicPosture::Develop | StrategicPosture::Wait => {
                (2_500, 7_500)
            }
        };

        let economy_cash_budget = match best {
            StrategicPosture::Expand => e.expand_cost.min(e.free_cash).max(0),
            StrategicPosture::Develop => e.tech_cost.min(e.free_cash).max(0),
            StrategicPosture::Defend | StrategicPosture::Attack => (e.free_cash / 3).max(0),
            _ => (e.free_cash * 2 / 3).max(0),
        };

        let expansion_pace_bps = if matches!(best, StrategicPosture::Expand) {
            12_500
        } else if net_growth < -400 || matches!(best, StrategicPosture::Defend) {
            6_500
        } else {
            10_000
        };

        let task_deadline_frame = t
            .earliest_close_frame
            .unwrap_or_else(|| input.frame.saturating_add(c.travel_frames.max(900)));

        StrategicAllocation {
            posture: best,
            economy_cash_budget,
            assault_force_share_bps: assault_share,
            reserve_force_share_bps: reserve_share,
            task_deadline_frame,
            muster_gate_scale_bps,
            expansion_pace_bps,
            tech_pivot,
            scores,
        }
    }

    fn sample(i: u64) -> DirectorInput {
        // Deterministic xorshift grid covering every posture branch, both sides
        // of each threshold, negative growth, empty force and large values.
        let mut x = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut pick = |m: i64| (next() % (m.max(1) as u64)) as i64;
        DirectorInput {
            frame: pick(200_000) as u32,
            campaign: CampaignProposal {
                can_attack: i.is_multiple_of(2),
                can_harass: i.is_multiple_of(3),
                can_base_trade: i.is_multiple_of(5),
                required_force: pick(9_000),
                available_force: [0, 500, 999, 1_000, 2_500, 6_000, 60_000][pick(7) as usize],
                home_threat: [0, 200, 800, 3_000, 40_000][pick(5) as usize],
                home_defense: [0, 300, 1_200, 5_000][pick(4) as usize],
                target_value: [0, 900, 6_000, 18_000, 120_000][pick(5) as usize],
                travel_frames: pick(6_000) as u32,
            },
            economy: EconomyProposal {
                can_expand: i.is_multiple_of(4),
                expand_cost: pick(9_000) as i32,
                expand_income_gain: pick(9_000),
                can_develop_tech: i.is_multiple_of(6),
                tech_cost: pick(6_000) as i32,
                tech_counter_gain: pick(6_000),
                free_cash: pick(20_000) as i32 - 2_000,
            },
            belief: crate::belief::BeliefSummary {
                inferred_expansion_bps: pick(10_001) as u32,
                inferred_aggression_bps: pick(10_001) as u32,
                inferred_tech_bps: pick(10_001) as u32,
                ..Default::default()
            },
            prediction: BattlePrediction {
                outcome: [Outcome::Win, Outcome::Loss, Outcome::Stalemate][pick(3) as usize],
                win_prob_bps: pick(10_001) as u32,
                deficits: crate::lanchester::FrontDeficits {
                    anti_air_gap: pick(3_000) - 100,
                    siege_gap: pick(3_000) - 100,
                    ..Default::default()
                },
                ..Default::default()
            },
            timing: crate::timing::TimingReport {
                net_growth_delta_900: pick(6_000) - 3_000,
                urgency_bps: pick(10_001) as u32,
                wait_cost_per_900: pick(4_000),
                earliest_close_frame: if i.is_multiple_of(7) {
                    Some(pick(200_000) as u32)
                } else {
                    None
                },
                ..Default::default()
            },
        }
    }

    #[test]
    fn default_weights_reproduce_the_legacy_director() {
        let w = Weights::default();
        for i in 0..20_000_u64 {
            let input = sample(i);
            assert_eq!(
                decide(&input, &w),
                legacy_decide(&input),
                "input {i}: {input:?}"
            );
        }
    }

    #[test]
    fn exploration_tau_zero_matches_decide_exactly() {
        let w = Weights::default();
        for i in 0..1_000_u64 {
            let input = sample(i);
            let expected = decide(&input, &w);
            let (actual, propensity) = decide_with_exploration(&input, &w, 0, i.wrapping_mul(17));
            assert_eq!(actual, expected, "input {i}");
            assert_eq!(propensity, 1.0, "input {i}");
        }
    }

    #[test]
    fn exploration_softmax_determinism_and_empirical_distribution() {
        let w = Weights::default();
        let input = sample(7);
        let tau = 2_000_u32;

        // Deterministic for fixed (seed, frame).
        let a = decide_with_exploration(&input, &w, tau, 12345);
        let b = decide_with_exploration(&input, &w, tau, 12345);
        assert_eq!(a.0, b.0);
        assert_eq!(a.1.to_bits(), b.1.to_bits());
        assert!(a.1 > 0.0 && a.1 <= 1.0);

        // Compute theoretical softmax probabilities independently.
        let scores = &a.0.scores;
        let max_s = scores.iter().map(|s| s.score).max().unwrap();
        let weights: Vec<f64> = scores
            .iter()
            .map(|s| ((s.score - max_s) as f64 / f64::from(tau)).exp())
            .collect();
        let sum_w: f64 = weights.iter().sum();
        let probs: Vec<f64> = weights.iter().map(|wi| wi / sum_w).collect();

        let trials = 10_000_usize;
        let mut counts = [0_usize; 7];
        for seed in 0..trials as u64 {
            let (alloc, p) = decide_with_exploration(&input, &w, tau, seed);
            assert!(p > 0.0 && p <= 1.0);
            let idx = StrategicPosture::ALL
                .iter()
                .position(|&pos| pos == alloc.posture)
                .unwrap();
            assert!((p - probs[idx]).abs() < 1e-12);
            counts[idx] += 1;
        }
        for (i, (&c, &p)) in counts.iter().zip(probs.iter()).enumerate() {
            let emp = c as f64 / trials as f64;
            assert!(
                (emp - p).abs() < 0.03,
                "posture {i}: empirical {emp:.4} vs theoretical {p:.4}"
            );
        }
    }
}
