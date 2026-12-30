//! Multi-stage development paths against several consistent opponent worlds.
//! Values are relative replacement credits. A period is 1,200 simulation frames.
//! Only the first objective is binding and all production requests remain proposals.
use std::cmp::Reverse;
mod duel;
pub mod simulation;
pub const PERIOD: i32 = 1200;
const DEPTH: usize = 3;
const WIDTH: usize = 4;
const WORLDS: usize = 3;
// Each order pairs one production decision with one military posture.
// The three economic roots may share a period with containment or attack.
const STEPS: [(Goal, Goal); 12] = [
    (Goal::Secure, Goal::Secure),
    (Goal::Contain, Goal::Contain),
    (Goal::Attack, Goal::Attack),
    (Goal::Expand, Goal::Secure),
    (Goal::Expand, Goal::Contain),
    (Goal::Expand, Goal::Attack),
    (Goal::Industry, Goal::Secure),
    (Goal::Industry, Goal::Contain),
    (Goal::Industry, Goal::Attack),
    (Goal::Technology, Goal::Secure),
    (Goal::Technology, Goal::Contain),
    (Goal::Technology, Goal::Attack),
];

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Goal {
    #[default]
    Secure,
    Expand,
    Industry,
    Technology,
    Contain,
    Attack,
}
impl Goal {
    pub const ALL: [Self; 6] = [
        Self::Secure,
        Self::Expand,
        Self::Industry,
        Self::Technology,
        Self::Contain,
        Self::Attack,
    ];
    fn project(self) -> Option<usize> {
        match self {
            Self::Expand => Some(0),
            Self::Industry => Some(1),
            Self::Technology => Some(2),
            _ => None,
        }
    }
}

/// A single specific purchase or commitment, not a technology tree unlock
/// inferred from the faction name. Each project may be consumed at most once.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Project {
    pub cost: i32,
    pub build: i32,
    pub extra_income: i32,
    pub extra_capacity: i32,
    pub extra_stock: i32,
    pub queue_cost: i32,
    /// Effective counter-unit benefit for the relevant opponent, per mille.
    pub counter: i32,
    pub exposure: i32,
}
impl Project {
    fn valid(self) -> bool {
        (1..=50000).contains(&self.cost)
            && (1..=PERIOD * 3).contains(&self.build)
            && [
                self.extra_income,
                self.extra_capacity,
                self.queue_cost,
                self.exposure,
            ]
            .iter()
            .all(|n| (0..=50000).contains(n))
            && (0..=1_000_000).contains(&self.extra_stock)
            && (0..=500).contains(&self.counter)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Input {
    pub cash: i32,
    pub stock: i32,
    pub mining: i32,
    pub recurring: i32,
    pub capacity: i32,
    pub field: i32,
    pub pressure: i32,
    pub enemy_field: i32,
    pub enemy_reserve: i32,
    pub enemy_capacity: i32,
    pub enemy_income: i32,
    pub enemy_guard: i32,
    pub target_value: i32,
    pub relief: i32,
    pub travel: i32,
    pub control_travel: Option<i32>,
    pub escort: i32,
    pub contest: i32,
    pub protected: i32,
    pub third_party: i32,
    pub projects: [Option<Project>; 3],
    pub prior: Option<Goal>,
    pub switch_cost: i32,
    pub stalled: bool,
    pub can_attack: bool,
    pub can_contain: bool,
    pub urgency: i32,
    pub weights: [u8; WORLDS],
}
impl Input {
    fn valid(&self) -> bool {
        [
            self.cash,
            self.stock,
            self.mining,
            self.recurring,
            self.capacity,
            self.field,
            self.pressure,
            self.enemy_field,
            self.enemy_reserve,
            self.enemy_capacity,
            self.enemy_income,
            self.enemy_guard,
            self.target_value,
            self.relief,
            self.travel,
            self.control_travel.unwrap_or(0),
            self.escort,
            self.contest,
            self.protected,
            self.third_party,
            self.switch_cost,
            self.urgency,
        ]
        .into_iter()
        .all(|v| (0..=1_000_000).contains(&v))
            && self.projects.iter().flatten().all(|p| p.valid())
            && self.weights.iter().any(|&w| w > 0)
    }
}
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Alternative {
    pub path: [Goal; DEPTH],
    pub maneuvers: [Goal; DEPTH],
    pub value: i64,
    pub outcomes: [i64; WORLDS],
    pub low: i64,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    // The diagnostic comparison starts from exactly the same estimates.
    origin: Input,
    pub best: Alternative,
    pub roots: Vec<Alternative>,
    pub nodes: usize,
    pub pruned: usize,
}

#[derive(Clone, Copy)]
struct State {
    cash: i64,
    stock: i64,
    income: i64,
    capacity: i64,
    force: i64,
    rival: i64,
    resources: i64,
    industry: i64,
    benefit: i64,
    damage: i64,
    tech: i64,
    used: u8,
    project: Option<(usize, i32)>,
    last: Goal,
    remaining: i64,
    exhausted: bool,
    control: i64,
}
impl State {
    fn start(p: &Input, world: usize) -> Self {
        let reserve = i64::from(p.enemy_reserve);
        let extra = match world {
            0 => reserve / 4,
            1 => reserve,
            _ => reserve / 2,
        };
        Self {
            cash: p.cash.into(),
            stock: p.stock.into(),
            income: p.mining.into(),
            capacity: p.capacity.into(),
            force: p.field.into(),
            rival: i64::from(p.enemy_field) + extra,
            resources: p.enemy_income.into(),
            industry: p.enemy_capacity.into(),
            benefit: 0,
            damage: 0,
            tech: 0,
            used: 0,
            project: None,
            last: Goal::Secure,
            remaining: 0,
            exhausted: false,
            control: 0,
        }
    }
    fn can(self, p: &Input, goal: Goal) -> bool {
        match goal {
            Goal::Attack => {
                p.can_attack
                    && self.force - i64::from(p.escort) >= 600
                    && self.damage < i64::from(p.target_value)
                    && !self.exhausted
            }
            Goal::Contain => {
                p.can_contain && self.force - i64::from(p.escort) >= 500 && !self.exhausted
            }
            _ => {
                if let Some(i) = goal.project() {
                    p.projects[i].is_some_and(|v| {
                        self.used & (1 << i) == 0
                            && self.project.is_none()
                            && i64::from(v.cost)
                                <= self.cash
                                    + self.income.min(self.stock) / 2
                                    + i64::from(p.recurring) / 2
                    })
                } else {
                    true
                }
            }
        }
    }
    fn advance(&mut self, p: &Input, order: Goal, goal: Goal, period: usize, world: usize) {
        self.step(p, order, goal, period, world, None);
    }
    fn step(
        &mut self,
        p: &Input,
        order: Goal,
        goal: Goal,
        period: usize,
        world: usize,
        reply: Option<simulation::Response>,
    ) -> bool {
        let duration = i64::from(PERIOD);
        let invested = order.project();
        let mined = self.income.min(self.stock);
        self.stock -= mined;
        self.cash += mined + i64::from(p.recurring);
        let mut capacity = self.capacity;
        if let Some(i) = invested {
            let item = p.projects[i].expect("checked project");
            self.used |= 1 << i;
            self.cash -= i64::from(item.cost);
            self.project = Some((i, item.build));
            capacity = (capacity - i64::from(item.queue_cost)).max(0);
            self.benefit -= i64::from(item.exposure) * if world == 1 { 2 } else { 1 };
        }
        if let Some((i, remaining)) = self.project {
            let item = p.projects[i].expect("active project");
            if remaining <= PERIOD {
                let active = i64::from(PERIOD - remaining);
                self.project = None;
                self.income += i64::from(item.extra_income);
                self.stock += i64::from(item.extra_stock);
                self.capacity += i64::from(item.extra_capacity);
                self.tech += i64::from(item.counter);
                let extra = (i64::from(item.extra_income) * active / duration).min(self.stock);
                self.cash += extra;
                self.stock -= extra;
                capacity += i64::from(item.extra_capacity) * active / duration;
                // Only part of a project is recoverable if the line collapses.
                self.benefit += i64::from(item.cost) / 4;
            } else {
                self.project = Some((i, remaining - PERIOD));
            }
        }
        let deploy = capacity.min(self.cash).max(0);
        self.cash -= deploy;
        let reinforcements = deploy * (1000 + self.tech) / 1000;
        let recruitment = self.resources.min(self.industry).max(0);
        self.rival += recruitment / 2;
        let troop_share = if period == 0 {
            i64::from(p.pressure).min(self.rival)
        } else {
            0
        };
        let (outbound, attacker) = match reply {
            Some(r) => r.dispatch(self.rival),
            None if world == 1 => (self.rival * 2 / 3, true),
            None => (self.rival / 8, false),
        };
        let invasion = outbound.max(troop_share);
        let spare = i64::from(p.third_party);
        let home_risk = invasion + spare;
        let aggressive = matches!(goal, Goal::Attack | Goal::Contain);
        let assigned = i64::from(p.escort).min(self.force);
        let available = self.force - assigned;
        let deployed = if goal == Goal::Attack {
            available * 4 / 5
        } else if goal == Goal::Contain {
            available * 3 / 5
        } else {
            0
        };
        let home = (available - deployed) * 5 / 4 + i64::from(p.protected) + reinforcements / 3;
        let gap = (home_risk - home).max(0);
        if gap > 0 {
            let lost = gap.min(5000);
            self.benefit -= lost * 2;
            self.income = (self.income - lost / 5).max(0);
            self.capacity = (self.capacity - lost / 8).max(0);
        }
        if invasion > 0 && !aggressive && (attacker || troop_share > 0) {
            let intercepted = home.min(invasion);
            self.rival = (self.rival - intercepted / 2).max(0);
            self.force = (self.force - (intercepted - i64::from(p.protected)).max(0) / 4).max(0);
        }
        let travel = if self.last == goal {
            self.remaining
        } else if goal == Goal::Contain {
            i64::from(p.control_travel.unwrap_or(p.travel))
        } else if goal == Goal::Attack {
            i64::from(p.travel)
        } else {
            0
        };
        let speed = (duration - travel).max(0);
        self.remaining = (travel - duration).max(0);
        let defense = (self.rival - invasion).max(0)
            + i64::from(p.enemy_guard)
            + if world == 0 { i64::from(p.relief) } else { 0 };
        let arriving = deployed * speed / duration;
        self.exhausted = false;
        if goal == Goal::Attack && arriving > 0 {
            let fight = (arriving + reinforcements / 5).min(defense);
            let superior = (arriving - defense).max(0);
            let own_loss = (fight * 3 / 5 + (defense - arriving).max(0) / 4).min(deployed);
            self.force = (self.force - own_loss).max(0);
            self.rival = (self.rival - fight * 2 / 5).max(0);
            let damage = (superior * 3 / 4 + fight / 6)
                .min((i64::from(p.target_value) - self.damage).max(0));
            self.damage += damage;
            self.benefit += damage + i64::from(p.urgency).min(damage) / 2;
            // Attrition also removes capacity to protect the next deposit.
            let exposure = i64::from(p.contest).min(4800);
            self.benefit -= own_loss * exposure / 12000;
            self.resources = (self.resources - damage / 6).max(0);
            self.industry = (self.industry - damage / 5).max(0);
            self.exhausted = own_loss * 2 > deployed;
        } else if goal == Goal::Contain && arriving > 0 {
            // Pressure can deny access without treating the enemy base as destroyed.
            let exposed = (defense - arriving).max(0);
            let cost = (arriving / 18 + exposed / 16).min(deployed / 3);
            self.force -= cost;
            let coverage = arriving
                .min(i64::from(p.contest))
                .min((self.resources + 500) * 2);
            let denied = (coverage / 3).min((i64::from(p.contest) - self.control).max(0));
            self.control += denied;
            self.benefit += denied;
            self.resources = (self.resources - denied / 5).max(0);
            self.exhausted = cost * 4 > deployed;
        }
        if period == 0 && p.stalled && aggressive {
            self.benefit -= 450;
        }
        if period == 0 && p.prior.is_some_and(|x| x != goal) {
            self.benefit -= i64::from(p.switch_cost);
        }
        let unopposed = reply.map_or(!aggressive, |_| arriving == 0);
        if world == 2 && unopposed {
            self.resources += self.resources.min(2000) / 4;
            self.industry += self.industry.min(2400) / 8;
        }
        self.last = goal;
        self.force += reinforcements;
        self.rival += recruitment / 2;
        aggressive && arriving > 0
    }
    fn value(self) -> i64 {
        // Reserve that can be turned into units next period retains more
        // value than a stockpile stranded behind a saturated factory. Do
        // not credit the same cash as future income, or upgrade old units.
        let liquid = self.cash.min(self.capacity);
        let sustain = self
            .income
            .min(self.stock)
            .min((self.capacity - liquid).max(0));
        self.force + liquid * 3 / 4 + (self.cash - liquid) * 2 / 5 - self.rival
            + self.benefit
            + sustain / 2
            + self.tech * (liquid + sustain) / 2000
            - self.resources.min(self.industry) / 3
    }
}

#[derive(Clone)]
struct Path {
    state: [State; WORLDS],
    alt: Alternative,
    depth: usize,
    // A rolling planner executes only the first step. Equal terminal returns
    // must not defer the same payoff on every subsequent observation.
    cumulative: i64,
}
impl Path {
    fn extend(&self, order: Goal, goal: Goal, p: &Input) -> Option<Self> {
        if !self.state.iter().all(|s| s.can(p, order) && s.can(p, goal)) {
            return None;
        }
        let mut next = self.clone();
        let mut mean = 0;
        let mut weight = 0;
        let mut low = i64::MAX;
        for (i, state) in next.state.iter_mut().enumerate() {
            state.advance(p, order, goal, self.depth, i);
            let score = state.value();
            next.alt.outcomes[i] = score;
            let n = i64::from(p.weights[i]);
            if n != 0 {
                low = low.min(score);
            }
            mean += score * n;
            weight += n;
        }
        next.alt.path[next.depth] = order;
        next.alt.maneuvers[next.depth] = goal;
        next.depth += 1;
        next.alt.low = low;
        next.alt.value = (mean / weight * 3 + low) / 4;
        next.cumulative += next.alt.value;
        Some(next)
    }
}
fn rank(x: &Path) -> impl Ord + use<> {
    (
        Reverse(x.alt.value),
        Reverse(x.alt.low),
        Reverse(x.cumulative),
        x.alt.path,
    )
}
/// Each legal root gets an independent beam and a complete three-period
/// evaluation. The same path is tested in every world (no hindsight choices).
pub fn plan(p: &Input) -> Option<Plan> {
    if !p.valid() {
        return None;
    }
    let origin = Path {
        state: std::array::from_fn(|i| State::start(p, i)),
        alt: Default::default(),
        depth: 0,
        cumulative: 0,
    };
    let mut result = Plan {
        origin: *p,
        ..Default::default()
    };
    let mut finalists = Vec::with_capacity(Goal::ALL.len());
    for root in Goal::ALL {
        let mut beam = Vec::with_capacity(WIDTH);
        for (order, task) in STEPS {
            if order == root {
                if let Some(first) = origin.extend(order, task, p) {
                    beam.push(first);
                    result.nodes += 1;
                } else {
                    result.pruned += 1;
                }
            }
        }
        if beam.is_empty() {
            continue;
        }
        for _ in 1..DEPTH {
            let mut children = Vec::with_capacity(beam.len() * STEPS.len());
            for path in beam {
                for (next, task) in STEPS {
                    if let Some(step) = path.extend(next, task, p) {
                        children.push(step);
                        result.nodes += 1;
                    } else {
                        result.pruned += 1;
                    }
                }
            }
            children.sort_by_key(rank);
            result.pruned += children.len().saturating_sub(WIDTH);
            children.truncate(WIDTH);
            beam = children;
        }
        finalists.push(beam.into_iter().next()?);
    }
    finalists.sort_by_key(rank);
    result.roots = finalists.into_iter().map(|p| p.alt).collect();
    result.best = result.roots.first()?.clone();
    Some(result)
}

#[cfg(test)]
mod tests;
