//! Conditional opponent reaction prediction, EVPI/EVSI scouting valuation,
//! tactical ploys (feint, hidden expansion, multi-prong, draw-recall), and CVaR risk bounds.

use crate::belief::{BeliefSummary, EconomyTier, Posture, SCALE_BPS};
use crate::director::StrategicPosture;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OpponentReaction {
    #[default]
    HoldAndMacro,
    FullRecall,
    PartialIntercept,
    CounterPush,
    TechCounter,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TacticalPloy {
    #[default]
    Standard,
    FeintAndDrawRecall,
    HiddenExpansion,
    MultiProngHarass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconTargetKind {
    TechSite,
    ExpansionSite,
    ApproachLane,
    RearBase,
}

#[derive(Debug, Clone, Copy)]
pub struct ReconCandidate {
    pub kind: ReconTargetKind,
    pub scout_cost: i64,
    pub survival_prob_bps: u32,
    pub info_gain_bps: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconValuation {
    pub kind: ReconTargetKind,
    pub evsi: i64,
    pub expected_cost: i64,
    pub net_value: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReactionReport {
    pub predicted_reaction: OpponentReaction,
    pub recommended_ploy: TacticalPloy,
    pub evpi: i64,
    pub best_recon: Option<ReconValuation>,
    pub cvar_penalty: i64,
    pub safe_exploitation_bonus: i64,
}

/// Predicts how the opponent will react to our current posture given what they likely know.
pub fn predict_reaction(
    our_posture: StrategicPosture,
    belief: &BeliefSummary,
    enemy_knows_our_push: bool,
    enemy_army_far: bool,
) -> OpponentReaction {
    match our_posture {
        StrategicPosture::Attack | StrategicPosture::BaseTrade => {
            if enemy_knows_our_push && enemy_army_far && belief.inferred_aggression_bps >= 5_500 {
                OpponentReaction::CounterPush
            } else if enemy_knows_our_push && belief.dominant_posture == Posture::BoomExpand {
                OpponentReaction::FullRecall
            } else if enemy_knows_our_push {
                OpponentReaction::PartialIntercept
            } else {
                OpponentReaction::HoldAndMacro
            }
        }
        StrategicPosture::Harass => {
            if belief.dominant_posture == Posture::BoomExpand {
                OpponentReaction::FullRecall
            } else {
                OpponentReaction::PartialIntercept
            }
        }
        StrategicPosture::Develop => {
            if belief.inferred_tech_bps >= 6_000 {
                OpponentReaction::TechCounter
            } else if belief.inferred_aggression_bps >= 6_500 {
                OpponentReaction::CounterPush
            } else {
                OpponentReaction::HoldAndMacro
            }
        }
        _ => OpponentReaction::HoldAndMacro,
    }
}

/// Payoff matrix V(action, hypothesis) used for EVPI and CVaR risk-constrained evaluation.
fn hypothesis_payoff(action: StrategicPosture, tier: EconomyTier, posture: Posture) -> i64 {
    let tier_shift = match tier {
        EconomyTier::Standard => 0,
        EconomyTier::Boosted => -400,
        EconomyTier::Abundant => -900,
    };
    let match_bonus = match (action, posture) {
        (StrategicPosture::Attack, Posture::BoomExpand | Posture::TechPush) => 2_600,
        (StrategicPosture::Attack, Posture::EarlyRush) => -1_200,
        (StrategicPosture::Defend, Posture::EarlyRush) => 2_200,
        (StrategicPosture::Defend, Posture::BoomExpand) => -1_400,
        (StrategicPosture::Expand, Posture::BoomExpand) => 1_800,
        (StrategicPosture::Expand, Posture::EarlyRush) => -2_200,
        (StrategicPosture::Develop, Posture::MassMacro | Posture::TechPush) => 1_900,
        (StrategicPosture::Harass, Posture::BoomExpand | Posture::TechPush) => 2_000,
        (StrategicPosture::BaseTrade, Posture::MassMacro) => 1_100,
        _ => 400,
    };
    match_bonus + tier_shift
}

/// Computes Expected Value of Perfect Information (EVPI) over the Bayesian posterior.
pub fn compute_evpi(belief: &BeliefSummary) -> i64 {
    if belief.hypotheses.is_empty() {
        return 0;
    }
    let actions = [
        StrategicPosture::Attack,
        StrategicPosture::Defend,
        StrategicPosture::Expand,
        StrategicPosture::Develop,
        StrategicPosture::Harass,
    ];
    let mut expected_best_with_info = 0_i64;
    let mut action_expected = [0_i64; 5];

    for h in &belief.hypotheses {
        let p = i64::from(h.prob_bps);
        let mut best_for_h = i64::MIN;
        for (idx, &act) in actions.iter().enumerate() {
            let v = hypothesis_payoff(act, h.tier, h.posture);
            action_expected[idx] += v * p / i64::from(SCALE_BPS);
            best_for_h = best_for_h.max(v);
        }
        expected_best_with_info += best_for_h * p / i64::from(SCALE_BPS);
    }

    let best_without_info = action_expected.into_iter().max().unwrap_or(0);
    (expected_best_with_info - best_without_info).max(0)
}

/// Computes CVaR-style downside penalty (bottom 15% tail loss) to prevent reckless over-exploitation.
pub fn cvar_tail_penalty(
    action: StrategicPosture,
    belief: &BeliefSummary,
    risk_lambda_bps: u32,
) -> i64 {
    if belief.hypotheses.is_empty() {
        return 0;
    }
    let mut outcomes: Vec<(i64, u32)> = belief
        .hypotheses
        .iter()
        .map(|h| (hypothesis_payoff(action, h.tier, h.posture), h.prob_bps))
        .collect();
    outcomes.sort_unstable_by_key(|&(v, _)| v);

    let alpha = 1_500_u32; // Worst 15% tail.
    let mut covered = 0_u32;
    let mut tail_loss_sum = 0_i64;
    for (v, p) in outcomes {
        if covered >= alpha {
            break;
        }
        let take = p.min(alpha - covered);
        let downside = (-v).max(0);
        tail_loss_sum += downside * i64::from(take);
        covered += take;
    }
    let cvar = tail_loss_sum / i64::from(alpha.max(1));
    cvar * i64::from(risk_lambda_bps) / i64::from(SCALE_BPS)
}

/// Evaluates candidate reconnaissance tasks using EVSI minus expected scout loss.
pub fn evaluate_recon_tasks(evpi: i64, candidates: &[ReconCandidate]) -> Option<ReconValuation> {
    candidates
        .iter()
        .map(|c| {
            let evsi = evpi * i64::from(c.info_gain_bps.min(SCALE_BPS)) / i64::from(SCALE_BPS);
            let loss_prob = i64::from(SCALE_BPS.saturating_sub(c.survival_prob_bps.min(SCALE_BPS)));
            let expected_cost = c.scout_cost.max(0) * loss_prob / i64::from(SCALE_BPS);
            ReconValuation {
                kind: c.kind,
                evsi,
                expected_cost,
                net_value: evsi - expected_cost,
            }
        })
        .max_by_key(|v| v.net_value)
}

pub fn analyze(
    our_posture: StrategicPosture,
    belief: &BeliefSummary,
    enemy_knows_our_push: bool,
    enemy_army_far: bool,
    candidates: &[ReconCandidate],
) -> ReactionReport {
    let predicted_reaction =
        predict_reaction(our_posture, belief, enemy_knows_our_push, enemy_army_far);
    let evpi = compute_evpi(belief);
    let best_recon = evaluate_recon_tasks(evpi, candidates).filter(|v| v.net_value > 0);
    let cvar_penalty = cvar_tail_penalty(our_posture, belief, 4_000);

    let recommended_ploy = match (our_posture, predicted_reaction) {
        (StrategicPosture::Attack, OpponentReaction::FullRecall)
        | (StrategicPosture::Harass, OpponentReaction::FullRecall) => {
            TacticalPloy::FeintAndDrawRecall
        }
        (StrategicPosture::Expand, _) if !enemy_knows_our_push => TacticalPloy::HiddenExpansion,
        (_, OpponentReaction::PartialIntercept | OpponentReaction::CounterPush) => {
            TacticalPloy::MultiProngHarass
        }
        _ => TacticalPloy::Standard,
    };

    // Exploitation bonus is high only when posterior uncertainty (entropy) is low and CVaR is small.
    let confidence = i64::from(SCALE_BPS.saturating_sub(belief.entropy_bps));
    let safe_exploitation_bonus = (confidence / 4 - cvar_penalty).max(0);

    ReactionReport {
        predicted_reaction,
        recommended_ploy,
        evpi,
        best_recon,
        cvar_penalty,
        safe_exploitation_bonus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::belief::{BeliefFilter, Observation};

    #[test]
    fn high_uncertainty_yields_positive_evpi_and_positive_net_evsi_for_cheap_scout() {
        let filter = BeliefFilter::new(true);
        let uncertain = filter.summarize();
        let evpi = compute_evpi(&uncertain);
        assert!(evpi > 200);

        let best = evaluate_recon_tasks(
            evpi,
            &[
                ReconCandidate {
                    kind: ReconTargetKind::TechSite,
                    scout_cost: 200,
                    survival_prob_bps: 7_000,
                    info_gain_bps: 6_500,
                },
                ReconCandidate {
                    kind: ReconTargetKind::RearBase,
                    scout_cost: 1_500,
                    survival_prob_bps: 2_000,
                    info_gain_bps: 8_000,
                },
            ],
        )
        .unwrap();
        assert_eq!(best.kind, ReconTargetKind::TechSite);
        assert!(best.net_value > 0);
    }

    #[test]
    fn confident_posterior_reduces_cvar_and_triggers_draw_recall_ploy() {
        let mut filter = BeliefFilter::new(true);
        let mut belief = BeliefSummary::default();
        for step in 1..=35 {
            belief = filter.update(&Observation {
                frame: 5000 + step * 16,
                dt: 16,
                observed_buildings: 6_000,
                observed_field: 1_500,
                observed_workers: 4,
                raw_income900: 1_600,
                base_seen_recently: true,
                scout_coverage_bps: 8_000,
                is_computer: true,
                ..Default::default()
            });
        }
        let uncertain = BeliefFilter::new(true).summarize();
        let uncertain_rep = analyze(StrategicPosture::Attack, &uncertain, true, false, &[]);
        let rep = analyze(StrategicPosture::Attack, &belief, true, false, &[]);
        assert_eq!(rep.predicted_reaction, OpponentReaction::FullRecall);
        assert_eq!(rep.recommended_ploy, TacticalPloy::FeintAndDrawRecall);
        assert!(rep.cvar_penalty < uncertain_rep.cvar_penalty);
    }
}
