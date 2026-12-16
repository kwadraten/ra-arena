//! A small deterministic beam over simultaneous queue starts. Only actions
//! due now can be sent; all future starts are hypotheses repriced next tick.
use std::cmp::Reverse;
pub const DATES: [u32; 8] = [16, 64, 192, 384, 768, 1152, 1536, 2304];
pub const LANES: usize = 6;
const WIDTH: usize = 12;
const PER_LANE: usize = 4;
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ledger {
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
fn rank(s: &State) -> (Reverse<i64>, Reverse<i64>, [Option<Pick>; LANES]) {
    (Reverse(s.score), Reverse(s.balance[3]), s.action)
}
/// Input order within a queue is a deterministic admission ranking. Preserve
/// one urgent choice, otherwise compare up to four distinct products per lane.
pub fn schedule(ledger: Ledger, items: &[Item]) -> Option<Plan> {
    if items.is_empty()
        || items.len() > LANES * PER_LANE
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
    let root = State {
        balance: ledger.cash.map(i64::from),
        deposits: [0; DATES.len()],
        action: [None; LANES],
        reserve: i64::from(ledger.reserve),
        floor: 0,
        gain: 0,
        score: 0,
    };
    let mut beam = vec![root];
    let mut out = Plan::default();
    for lane in order {
        let mut children = Vec::with_capacity(beam.len() * (1 + lanes[lane].len() * START.len()));
        let forced = lanes[lane].iter().copied().find(|&i| items[i].required);
        for s in &beam {
            if forced.is_none() {
                children.push(*s);
            }
            for &number in &lanes[lane] {
                if forced.is_some_and(|i| i != number) {
                    continue;
                }
                for start in START {
                    if forced.is_some() && start != 0 {
                        continue;
                    }
                    out.evaluations += 1;
                    if let Some(child) = s.add(ledger, Pick { number, start }, items[number]) {
                        children.push(child);
                    } else {
                        out.pruned += 1;
                    }
                }
            }
        }
        children.sort_by_key(rank);
        out.pruned += children.len().saturating_sub(WIDTH);
        children.truncate(WIDTH);
        beam = children;
    }
    let best = beam.first()?;
    out.actions = best.action.iter().flatten().copied().collect();
    out.value = best.score;
    out.net = best.balance;
    Some(out)
}
#[cfg(test)]
mod tests;
