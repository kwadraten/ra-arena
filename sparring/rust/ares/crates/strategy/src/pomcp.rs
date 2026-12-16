//! Contingent multi-stage incomplete-information strategic search (bounded POMCP)
//! with observation-conditioned branching, rolling-horizon reuse, and event-triggered replanning.

use crate::belief::{BeliefSummary, EconomyTier, Posture, SCALE_BPS};
use crate::director::StrategicPosture;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ObsToken {
    Quiet,
    RushDetected,
    TechDetected,
    ExpansionDetected,
}

impl ObsToken {
    pub const ALL: [Self; 4] = [
        Self::Quiet,
        Self::RushDetected,
        Self::TechDetected,
        Self::ExpansionDetected,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventTrigger {
    None,
    NewEnemyTech,
    BaseUnderAttack,
    MajorBattleLoss,
    WindowOpened,
    BeliefShift,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContingentBranch {
    pub observation: ObsToken,
    pub follow_up: StrategicPosture,
    pub expected_value: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PomcpPlan {
    pub best_root: StrategicPosture,
    pub root_value: i64,
    pub simulations: u32,
    pub reused_prior: bool,
    pub trigger: Option<EventTrigger>,
    pub branches: Vec<ContingentBranch>,
}

#[derive(Debug, Clone, Copy)]
pub struct SearchInput {
    pub frame: u32,
    pub seed: u64,
    pub simulations: u32,
    pub own_field: i64,
    pub own_cash: i32,
    pub own_income900: i64,
    pub enemy_field: i64,
    pub home_threat: i64,
    pub urgency_bps: u32,
    pub trigger: EventTrigger,
}

const ACTIONS: [StrategicPosture; 6] = [
    StrategicPosture::Attack,
    StrategicPosture::Harass,
    StrategicPosture::Expand,
    StrategicPosture::Develop,
    StrategicPosture::Defend,
    StrategicPosture::Wait,
];

#[derive(Debug, Clone, Default)]
pub struct RollingPlanner {
    last_frame: u32,
    last_best: StrategicPosture,
    cached_values: [i64; 6],
    cached_visits: [u32; 6],
    last_dominant_posture: Option<Posture>,
}

struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn gen_bps(&mut self) -> u32 {
        (self.next_u64() % u64::from(SCALE_BPS)) as u32
    }
}

fn sample_particle(belief: &BeliefSummary, rng: &mut Rng) -> (EconomyTier, Posture, i64) {
    if belief.hypotheses.is_empty() {
        return (EconomyTier::Standard, Posture::MassMacro, 1_000);
    }
    let pick = rng.gen_bps();
    let mut acc = 0_u32;
    for h in &belief.hypotheses {
        acc += h.prob_bps;
        if pick < acc {
            return (h.tier, h.posture, h.constrained_hidden_army);
        }
    }
    let last = belief.hypotheses.last().unwrap();
    (last.tier, last.posture, last.constrained_hidden_army)
}

fn sample_observation(posture: Posture, rng: &mut Rng) -> ObsToken {
    let r = rng.gen_bps();
    match posture {
        Posture::EarlyRush => {
            if r < 6_500 {
                ObsToken::RushDetected
            } else {
                ObsToken::Quiet
            }
        }
        Posture::TechPush => {
            if r < 6_500 {
                ObsToken::TechDetected
            } else {
                ObsToken::Quiet
            }
        }
        Posture::BoomExpand => {
            if r < 6_500 {
                ObsToken::ExpansionDetected
            } else {
                ObsToken::Quiet
            }
        }
        Posture::MassMacro => {
            if r < 3_500 {
                ObsToken::RushDetected
            } else if r < 6_000 {
                ObsToken::ExpansionDetected
            } else {
                ObsToken::Quiet
            }
        }
    }
}

fn stage_reward(
    act: StrategicPosture,
    input: &SearchInput,
    tier: EconomyTier,
    posture: Posture,
    hidden_army: i64,
) -> i64 {
    let enemy_total = input.enemy_field + hidden_army;
    let tier_eco_pressure = match tier {
        EconomyTier::Standard => 0,
        EconomyTier::Boosted => 400,
        EconomyTier::Abundant => 900,
    };
    let urgency = i64::from(input.urgency_bps) / 5;
    match act {
        StrategicPosture::Attack => {
            let advantage = input.own_field - enemy_total;
            advantage / 2 + urgency - input.home_threat
        }
        StrategicPosture::Harass => {
            let bonus = if matches!(posture, Posture::BoomExpand | Posture::TechPush) {
                1_200
            } else {
                400
            };
            bonus + tier_eco_pressure - input.home_threat / 2
        }
        StrategicPosture::Expand => {
            if input.own_cash < 1_000 {
                -900
            } else if posture == Posture::EarlyRush {
                -1_400
            } else {
                1_100 + input.own_income900 / 3 - urgency / 2
            }
        }
        StrategicPosture::Develop => {
            if input.own_cash < 1_000 {
                -800
            } else if posture == Posture::EarlyRush {
                -1_000
            } else {
                1_000 + tier_eco_pressure / 2
            }
        }
        StrategicPosture::Defend => {
            if input.home_threat > 0 {
                1_600 + input.home_threat
            } else if posture == Posture::EarlyRush {
                900
            } else {
                -500 - tier_eco_pressure
            }
        }
        StrategicPosture::Wait => {
            if tier == EconomyTier::Abundant {
                -900 - urgency
            } else {
                200 - urgency / 2
            }
        }
        StrategicPosture::BaseTrade => -500,
    }
}

fn best_contingent_follow_up(
    obs: ObsToken,
    input: &SearchInput,
    hidden_army: i64,
) -> (StrategicPosture, i64) {
    let candidates = [
        StrategicPosture::Attack,
        StrategicPosture::Defend,
        StrategicPosture::Expand,
        StrategicPosture::Develop,
        StrategicPosture::Harass,
    ];
    let inferred_posture = match obs {
        ObsToken::RushDetected => Posture::EarlyRush,
        ObsToken::TechDetected => Posture::TechPush,
        ObsToken::ExpansionDetected => Posture::BoomExpand,
        ObsToken::Quiet => Posture::MassMacro,
    };
    candidates
        .into_iter()
        .map(|a| {
            let val = stage_reward(
                a,
                input,
                EconomyTier::Standard,
                inferred_posture,
                hidden_army,
            ) * 3
                / 4;
            (a, val)
        })
        .max_by_key(|&(_, v)| v)
        .unwrap_or((StrategicPosture::Wait, 0))
}

impl RollingPlanner {
    pub fn search(&mut self, input: &SearchInput, belief: &BeliefSummary) -> PomcpPlan {
        let posture_changed = self
            .last_dominant_posture
            .is_some_and(|p| p != belief.dominant_posture);
        let event_replan = input.trigger != EventTrigger::None
            || posture_changed
            || input.frame.saturating_sub(self.last_frame) >= 256;

        let mut values = [0_i64; 6];
        let mut visits = [0_u32; 6];
        let mut reused_prior = false;

        if !event_replan && self.cached_visits.iter().sum::<u32>() > 0 {
            reused_prior = true;
            for i in 0..6 {
                // Decay prior visits by half for rolling-horizon adaptation.
                visits[i] = (self.cached_visits[i] / 2).max(1);
                values[i] = self.cached_values[i];
            }
        }

        let sims = input.simulations.clamp(16, 256);
        let mut rng = Rng(input.seed ^ u64::from(input.frame).wrapping_mul(0x517cc1b727220a95));

        // Track contingent second-stage statistics per (action_idx, obs_idx).
        let mut branch_sum = [[0_i64; 4]; 6];
        let mut branch_cnt = [[0_u32; 4]; 6];
        let mut branch_best_act = [[StrategicPosture::Wait; 4]; 6];

        for sim in 0..sims {
            let (tier, posture, hidden_army) = sample_particle(belief, &mut rng);

            // UCB1 root action selection (explore unvisited first).
            let act_idx = if let Some(unvisited) = visits.iter().position(|&v| v == 0) {
                unvisited
            } else {
                let total_v = i64::from(sim + visits.iter().sum::<u32>()).max(1);
                (0..6)
                    .max_by_key(|&i| {
                        let q = values[i];
                        let bonus = 1_400 * ((total_v * 100 / i64::from(visits[i])).isqrt()) / 10;
                        q + bonus
                    })
                    .unwrap_or(0)
            };

            let act = ACTIONS[act_idx];
            let r1 = stage_reward(act, input, tier, posture, hidden_army);
            let obs = sample_observation(posture, &mut rng);
            let (follow, r2) = best_contingent_follow_up(obs, input, hidden_army);
            let total_ret = r1 + r2;

            let v = visits[act_idx] + 1;
            visits[act_idx] = v;
            values[act_idx] = (values[act_idx] * i64::from(v - 1) + total_ret) / i64::from(v);

            let obs_idx = ObsToken::ALL.iter().position(|&o| o == obs).unwrap_or(0);
            let bc = branch_cnt[act_idx][obs_idx] + 1;
            branch_cnt[act_idx][obs_idx] = bc;
            branch_sum[act_idx][obs_idx] += total_ret;
            branch_best_act[act_idx][obs_idx] = follow;
        }

        let best_idx = (0..6)
            .filter(|&i| visits[i] > 0)
            .max_by_key(|&i| values[i])
            .unwrap_or(5);
        let best_root = ACTIONS[best_idx];

        self.last_frame = input.frame;
        self.last_best = best_root;
        self.cached_values = values;
        self.cached_visits = visits;
        self.last_dominant_posture = Some(belief.dominant_posture);

        let branches = ObsToken::ALL
            .iter()
            .enumerate()
            .filter_map(|(oi, &obs)| {
                let cnt = branch_cnt[best_idx][oi];
                (cnt > 0).then(|| ContingentBranch {
                    observation: obs,
                    follow_up: branch_best_act[best_idx][oi],
                    expected_value: branch_sum[best_idx][oi] / i64::from(cnt),
                })
            })
            .collect();

        PomcpPlan {
            best_root,
            root_value: values[best_idx],
            simulations: sims,
            reused_prior,
            trigger: (input.trigger != EventTrigger::None).then_some(input.trigger),
            branches,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::belief::{BeliefFilter, Observation};

    #[test]
    fn pomcp_produces_contingent_branches_and_reuses_rolling_prior_until_event() {
        let mut filter = BeliefFilter::new(true);
        let belief = filter.update(&Observation {
            frame: 2400,
            dt: 16,
            observed_buildings: 4_000,
            observed_field: 2_000,
            raw_income900: 1_200,
            is_computer: true,
            ..Default::default()
        });

        let mut planner = RollingPlanner::default();
        let p1 = planner.search(
            &SearchInput {
                frame: 2400,
                seed: 42,
                simulations: 72,
                own_field: 4_500,
                own_cash: 2_200,
                own_income900: 1_400,
                enemy_field: 2_000,
                home_threat: 0,
                urgency_bps: 6_000,
                trigger: EventTrigger::None,
            },
            &belief,
        );
        assert!(!p1.reused_prior);
        assert!(!p1.branches.is_empty());

        // Next decision tick reuses prior.
        let p2 = planner.search(
            &SearchInput {
                frame: 2416,
                seed: 42,
                simulations: 72,
                own_field: 4_600,
                own_cash: 2_300,
                own_income900: 1_400,
                enemy_field: 2_000,
                home_threat: 0,
                urgency_bps: 6_000,
                trigger: EventTrigger::None,
            },
            &belief,
        );
        assert!(p2.reused_prior);

        // Event trigger forces fresh replanning.
        let p3 = planner.search(
            &SearchInput {
                frame: 2432,
                seed: 42,
                simulations: 72,
                own_field: 4_600,
                own_cash: 2_300,
                own_income900: 1_400,
                enemy_field: 2_000,
                home_threat: 3_500,
                urgency_bps: 8_500,
                trigger: EventTrigger::BaseUnderAttack,
            },
            &belief,
        );
        assert!(!p3.reused_prior);
        assert_eq!(p3.trigger, Some(EventTrigger::BaseUnderAttack));
        assert_eq!(p3.best_root, StrategicPosture::Defend);
    }
}
