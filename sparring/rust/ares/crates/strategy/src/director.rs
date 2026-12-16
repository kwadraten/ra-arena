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

pub fn decide(input: &DirectorInput) -> StrategicAllocation {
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
                    let deficit_bonus = if p.deficits.anti_air_gap > 0 || p.deficits.siege_gap > 0 {
                        2_400
                    } else {
                        600
                    };
                    let counter = e.tech_counter_gain + deficit_bonus - i64::from(e.tech_cost) / 3;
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

    // Dynamic tech pivot driven by Lanchester deficits & enemy posture, replacing fixed frame thresholds.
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

    // Dynamic muster gate scaling: lower when timing urgency or economic deficit demands action,
    // raise when recent battle prediction is unfavorable and growth is positive.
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
        let alloc = decide(&DirectorInput {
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
        });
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

        let alloc = decide(&DirectorInput {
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
        });
        assert_eq!(alloc.posture, StrategicPosture::Develop);
        assert_eq!(alloc.tech_pivot, TechPivot::AntiAir);
    }
}
