//! A small deterministic beam over simultaneous queue starts. Only actions
//! due now can be sent; all future starts are hypotheses repriced next tick.
mod beam;
mod sequence;
pub use beam::beam;
pub use sequence::{Continuation, Delivery, MAX_PATHS};
pub const DATES: [u32; 8] = [16, 64, 192, 384, 768, 1152, 1536, 2304];
pub const LANES: usize = 6;
pub const PER_LANE: usize = 4;
const START: [u32; 3] = [0, 384, 768];

/// Incremental payments use the native 53 charged stages plus a delivery
/// stage. The remainder is charged at the end, not the beginning.
pub fn unpaid(price: i32, stage: u32) -> i32 {
    let n = 53_u32.saturating_sub(stage) as i32;
    n * (price / 53) + n.min(price % 53)
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub lane: usize,
    pub cost: i32,
    pub cycle: u32,    // fastest plausible billing period
    pub duration: u32, // actual estimated service, placement, and haul
    pub worth: i32,    // forecast marginal utility above retaining the cash
    pub income: i32,   // extra revenue per 1200f, only after delivery
    pub stock: i32,    // upper bound on that income
    pub release: i32,  // which part of the named reserve this spends
    pub required: bool,
    pub floor: i32, // safety reserve on the strongest credible response
}
/// One queue solver. Funding rules determine the legal starts, not a second allocator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Terms {
    #[default]
    Forecast,
    Immediate,
    Cash,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ledger {
    pub terms: Terms,
    /// Pre-existing queues and repair commitments are already included.
    pub cash: [i32; DATES.len()],
    pub reserve: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pick {
    pub number: usize,
    pub start: u32,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub actions: Vec<Pick>,
    pub value: i64,
    pub net: [i64; DATES.len()],
    pub evaluations: usize,
    pub pruned: usize,
    /// Best contingent response, never an additional executable order.
    pub delivery: Option<Delivery>,
}
#[derive(Clone, Copy)]
struct State {
    balance: [i64; DATES.len()],
    // All projected deposits come from the same marginal patch. Without
    // evidence of a second seam, two requests cannot sell that load twice.
    deposits: [i64; DATES.len()],
    action: [Option<Pick>; LANES],
    reserve: i64,
    floor: i32,
    gain: i64,
    score: i64,
}
impl Item {
    pub fn valid(self) -> bool {
        self.lane < LANES
            && (1..=1_000_000).contains(&self.cost)
            && (1..=255).contains(&self.cycle)
            && (1..=30000).contains(&self.duration)
            && self.duration >= self.cycle * 54
            && (-5_000_000..=5_000_000).contains(&self.worth)
            && [self.income, self.stock, self.release, self.floor]
                .iter()
                .all(|x| (0..=1_000_000).contains(x))
    }
    fn paid(self, t: u32) -> i64 {
        i64::from(self.cost - unpaid(self.cost, t / self.cycle))
    }
    fn earned(self, t: u32) -> i64 {
        (i64::from(t.saturating_sub(self.duration)) * i64::from(self.income) / 1200)
            .min(self.stock.into())
    }
}
impl State {
    fn add(self, l: Ledger, k: Pick, x: Item) -> Option<Self> {
        let mut next = self;
        next.action[x.lane] = Some(k);
        next.floor = self.floor.max(x.floor);
        next.reserve = (self.reserve - i64::from(x.release)).max(0);
        let mut penalty = 0;
        for (i, date) in DATES.iter().enumerate() {
            let t = date.saturating_sub(k.start);
            if l.terms == Terms::Cash {
                next.balance[i] -= i64::from(x.cost);
                if next.balance[i] < next.reserve {
                    return None;
                }
                continue;
            }
            next.deposits[i] = self.deposits[i].max(x.earned(t));
            next.balance[i] += next.deposits[i] - self.deposits[i] - x.paid(t);
            let before = i64::from(l.cash[i]).min(0);
            let extra = (before - next.balance[i]).max(0);
            // Do not sell future ore to pay a past bill. Emergency and
            // recovery orders are still permitted to take a cash stall.
            if !x.required && *date <= 384 && extra > 0 && next.balance[i] < self.balance[i] {
                return None;
            }
            let coverage =
                (next.reserve * (i64::from(*date).min(768)) / 768).max(i64::from(next.floor));
            let unmet = coverage.min(i64::from(l.cash[i]).max(0)) - next.balance[i].max(0);
            penalty = penalty.max(extra * 4 + unmet.max(0) * 2);
        }
        let wait = i64::from(k.start);
        let lag = i64::from(x.duration).min(3000);
        let benefit = i64::from(x.worth) * (4608 - wait * 2 - lag / 2).max(0) / 4608;
        let last = DATES.len() - 1;
        next.gain += benefit + next.deposits[last] / 2 - self.deposits[last] / 2;
        next.score = next.gain - penalty;
        Some(next)
    }
}
/// The policy ranks offers. Only the host owns action IDs and commits orders.
pub type Scheduler = fn(&Problem<'_>) -> Option<Plan>;

#[non_exhaustive]
pub struct Problem<'a> {
    pub ledger: Ledger,
    pub items: &'a [Item],
    pub lanes: [Vec<usize>; LANES],
    pub order: Vec<usize>,
    paths: &'a [Continuation],
}

impl Ledger {
    pub fn solve(self, scheduler: Scheduler, items: &[Item]) -> Option<Plan> {
        self.solve_with(scheduler, items, &[])
    }

    /// The same admission rules, beam and ledger apply to current orders.
    /// Future completions explain a bid but cannot authorize its second leg.
    pub fn solve_with(
        self,
        scheduler: Scheduler,
        items: &[Item],
        paths: &[Continuation],
    ) -> Option<Plan> {
        let ledger = self;
        if items.is_empty()
            || items.len() > LANES * PER_LANE
            || paths.len() > MAX_PATHS
            || paths.iter().any(|step| !step.valid(items))
            || !(0..=1_000_000).contains(&ledger.reserve)
            || items.iter().any(|q| !q.valid())
        {
            return None;
        }
        let mut lanes: [Vec<usize>; LANES] = Default::default();
        for (i, q) in items.iter().enumerate() {
            lanes[q.lane].push(i);
        }
        if lanes.iter().any(|q| q.len() > PER_LANE) {
            return None;
        }
        let mut order = (0..LANES)
            .filter(|&l| !lanes[l].is_empty())
            .collect::<Vec<_>>();
        order.sort_by_key(|&l| (!lanes[l].iter().any(|&i| items[i].required), l));
        let problem = Problem {
            ledger,
            items,
            lanes,
            order,
            paths,
        };
        let mut plan = scheduler(&problem)?;
        let selected = problem.settle(&plan.actions)?;
        plan.net = selected.balance;
        plan.delivery = problem.delivery(&selected);
        Some(plan)
    }
}

impl Problem<'_> {
    /// Price a complete proposal in canonical lane order. Search algorithms can
    /// reuse settlement without knowing the beam's ranking or keeping a ledger.
    pub fn evaluate(&self, picks: &[Pick]) -> Option<[i64; DATES.len()]> {
        self.settle(picks).map(|s| s.balance)
    }

    fn settle(&self, picks: &[Pick]) -> Option<State> {
        if picks.len() > LANES {
            return None;
        }
        let mut selected = [None; LANES];
        for &pick in picks {
            let lane = self.items.get(pick.number)?.lane;
            if selected[lane].replace(pick).is_some() {
                return None;
            }
        }
        let mut state = self.initial();
        for &lane in &self.order {
            let forced = self.forced(lane);
            if let Some(pick) = selected[lane] {
                if !self.admits(forced, pick.number) || !self.starts(forced).contains(&pick.start) {
                    return None;
                }
                state = state.add(self.ledger, pick, self.items[pick.number])?;
            } else if forced.is_some() && self.ledger.terms != Terms::Cash {
                return None;
            }
        }
        if !self.paths.is_empty() {
            let sent = state.action;
            self.confirm(&mut state);
            if sent != state.action {
                return None;
            }
        }
        Some(state)
    }

    pub fn forced(&self, lane: usize) -> Option<usize> {
        self.lanes
            .get(lane)?
            .iter()
            .copied()
            .find(|&n| self.items[n].required)
    }
    pub fn starts(&self, forced: Option<usize>) -> &'static [u32] {
        if forced.is_none() && self.ledger.terms == Terms::Forecast {
            &START
        } else {
            &START[..1]
        }
    }
    fn initial(&self) -> State {
        let ledger = self.ledger;
        State {
            balance: ledger.cash.map(i64::from),
            deposits: [0; DATES.len()],
            action: [None; LANES],
            reserve: i64::from(ledger.reserve),
            floor: 0,
            gain: 0,
            score: 0,
        }
    }
}

/// Convenience entry for testing the stock solver with domain fixtures.
pub fn schedule(ledger: Ledger, items: &[Item]) -> Option<Plan> {
    ledger.solve(beam, items)
}

#[cfg(test)]
mod tests;
