//! Opponent reaction classification, EVPI valuation, tactical ploy advice,
//! and CVaR risk bounds.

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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReactionReport {
    pub recommended_ploy: TacticalPloy,
    pub evpi: i64,
    pub cvar_penalty: i64,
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

pub fn analyze(
    our_posture: StrategicPosture,
    belief: &BeliefSummary,
    enemy_knows_our_push: bool,
    enemy_army_far: bool,
    risk_lambda_bps: u32,
) -> ReactionReport {
    let predicted_reaction =
        predict_reaction(our_posture, belief, enemy_knows_our_push, enemy_army_far);
    let evpi = compute_evpi(belief);
    let cvar_penalty = cvar_tail_penalty(our_posture, belief, risk_lambda_bps);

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

    ReactionReport {
        recommended_ploy,
        evpi,
        cvar_penalty,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::belief::{BeliefFilter, Observation};

    #[test]
    fn high_uncertainty_yields_positive_evpi() {
        let filter = BeliefFilter::new(true);
        let uncertain = filter.summarize();
        let evpi = compute_evpi(&uncertain);
        assert!(evpi > 200);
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
        let uncertain_rep = analyze(StrategicPosture::Attack, &uncertain, true, false, 4_000);
        let rep = analyze(StrategicPosture::Attack, &belief, true, false, 4_000);
        assert_eq!(rep.recommended_ploy, TacticalPloy::FeintAndDrawRecall);
        assert!(rep.cvar_penalty < uncertain_rep.cvar_penalty);
    }
}
