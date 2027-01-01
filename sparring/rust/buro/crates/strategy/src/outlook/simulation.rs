//! Read-only policy comparison on the current development model.
//! Worlds are weighted estimates of hidden forces, not enemy choices.
//! Columns are complete response rules. They cannot read an unseen order.
pub use super::duel::Solution;
use super::{Alternative, DEPTH, Goal, Input, PERIOD, Plan, STEPS, State, WORLDS, duel};
use crate::reactions::OpponentReaction;

pub const REPLIES: [OpponentReaction; 4] = [
    OpponentReaction::HoldAndMacro,
    OpponentReaction::FullRecall,
    OpponentReaction::PartialIntercept,
    OpponentReaction::CounterPush,
];
const ROWS: usize = 4;
pub const LIMIT: usize = ROWS * REPLIES.len() * WORLDS * DEPTH;
pub const SCALE: i64 = duel::SCALE;

#[derive(Clone, Copy)]
pub(super) struct Response {
    policy: OpponentReaction,
    contact: bool,
}
impl Response {
    // A recall and an intercept have the same prior deployment. The
    // previous interval's contact is the earliest available observation.
    pub(super) fn dispatch(self, force: i64) -> (i64, bool) {
        use OpponentReaction::*;
        match self.policy {
            HoldAndMacro | TechCounter => (0, false),
            FullRecall if self.contact => (0, false),
            PartialIntercept if self.contact => (force / 3, true),
            FullRecall | PartialIntercept => (force * 2 / 3, true),
            CounterPush => (force, true),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Skip {
    Invalid,
    ThirdParty,
    NoChoice,
    NoContact,
    Horizon,
    Budget,
    Uncertified,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Trial {
    /// Indices into the same Plan.roots. Index zero always refers to the baseline.
    pub rows: Vec<usize>,
    /// Changes in replacement credits from the common starting position.
    pub payoff: Vec<Vec<i64>>,
    pub equilibrium: Solution,
    pub steps: usize,
    pub contingencies: usize,
}

fn shortlist(plan: &Plan) -> Result<Vec<usize>, Skip> {
    let p = &plan.origin;
    if !p.valid() || plan.roots.len() > Goal::ALL.len() || plan.roots.first() != Some(&plan.best) {
        return Err(Skip::Invalid);
    }
    if p.third_party > 0 {
        return Err(Skip::ThirdParty);
    }
    if p.enemy_field == 0 && p.enemy_guard == 0 && p.pressure == 0 {
        return Err(Skip::NoContact);
    }
    let mut rows = Vec::<usize>::new();
    // Preserve the incumbent, then alternatives with a different military
    // objective. Fill remaining places with different investment choices.
    for diverse in [true, false] {
        for (i, alt) in plan.roots.iter().enumerate() {
            if rows.len() == ROWS {
                break;
            }
            if rows.iter().any(|&j| {
                let old = &plan.roots[j];
                old.maneuvers[0] == alt.maneuvers[0] && (diverse || old.path[0] == alt.path[0])
            }) {
                continue;
            }
            let travel = match alt.maneuvers[0] {
                Goal::Attack => p.travel,
                Goal::Contain => p.control_travel.unwrap_or(p.travel),
                _ => 0,
            };
            // Never publish a matrix with only the costs of marching.
            // A whole reinforcement interval must fit after first contact.
            if travel >= PERIOD * (DEPTH as i32 - 1) {
                return Err(Skip::Horizon);
            }
            rows.push(i);
        }
    }
    if rows.len() < 2 {
        return Err(Skip::NoChoice);
    }
    Ok(rows)
}

#[derive(Default)]
struct Work {
    steps: usize,
    contingencies: usize,
}

fn rollout(
    p: &Input,
    path: &Alternative,
    policy: OpponentReaction,
    work: &mut Work,
) -> Result<i64, Skip> {
    let mut sum = 0;
    let mut total = 0;
    for (world, &weight) in p.weights.iter().enumerate() {
        if weight == 0 {
            continue;
        }
        let mut state = State::start(p, world);
        let initial = state.value();
        let mut response = Response {
            policy,
            contact: false,
        };
        for turn in 0..DEPTH {
            let mut order = path.path[turn];
            let mut goal = path.maneuvers[turn];
            if !STEPS.contains(&(order, goal)) {
                return Err(Skip::Invalid);
            }
            if !state.can(p, goal) || !state.can(p, order) {
                if turn == 0 {
                    return Err(Skip::Invalid);
                }
                // A later loss can invalidate a planned investment or
                // attack. Never spend unavailable cash or use lost troops.
                work.contingencies += 1;
                if !state.can(p, goal) {
                    goal = Goal::Secure;
                }
                if order.project().is_none() || !state.can(p, order) {
                    order = goal;
                }
            }
            response.contact = state.step(p, order, goal, turn, world, Some(response));
            work.steps += 1;
        }
        let w = i64::from(weight);
        sum += (state.value() - initial) * w;
        total += w;
    }
    Ok(sum / total)
}

impl Plan {
    /// Optional analysis only. No random draws, state mutation or change
    /// to best. A partial game has no security guarantee and is discarded.
    pub fn compare(&self, budget: usize) -> Result<Trial, Skip> {
        let rows = shortlist(self)?;
        let p = &self.origin;
        let worlds = p.weights.iter().filter(|&&v| v > 0).count();
        if rows.len() * REPLIES.len() * worlds * DEPTH > budget {
            return Err(Skip::Budget);
        }
        let mut work = Work::default();
        let mut payoff = Vec::with_capacity(rows.len());
        for &i in &rows {
            let mut scores = Vec::with_capacity(REPLIES.len());
            for policy in REPLIES {
                scores.push(rollout(p, &self.roots[i], policy, &mut work)?);
            }
            payoff.push(scores);
        }
        let equilibrium = duel::solve(&payoff).ok_or(Skip::Uncertified)?;
        Ok(Trial {
            rows,
            payoff,
            equilibrium,
            steps: work.steps,
            contingencies: work.contingencies,
        })
    }
}

#[cfg(test)]
mod tests;
