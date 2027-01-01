//! Project the next T from observed payments, retained orders and mining trips.
//! Every queue has two independent states: payable work and unconstrained demand.
use super::*;
use crate::brain::profiles::compensated;
use std::collections::VecDeque;
const HISTORY: u32 = 1800;
const STEP: f64 = 30.;
const STAGES: i32 = 54;
const EPS: f64 = 1e-8;

#[derive(Clone, Debug, Default)]
struct Batch {
    cost: f64,
    rate: f64,
    delay: f64,
    count: Option<i64>,
    pointer: u32,
}
#[derive(Default, Debug)]
struct Lane {
    balance: f64,
    rate: f64,
    wait: f64,
    pending: bool,
    sequence: Vec<Batch>,
}
#[derive(Clone)]
struct Work {
    debt: f64,
    delay: f64,
    pending: bool,
    count: Option<i64>,
    rate: f64,
    index: usize,
}
impl Work {
    fn new(l: &Lane) -> Self {
        Self {
            debt: l.balance.max(0.),
            delay: l.wait.max(0.),
            pending: l.pending,
            count: l.sequence.first().map_or(Some(0), |b| b.count),
            rate: l.rate,
            index: 0,
        }
    }
    fn wait(&mut self, time: &mut f64) {
        let wait = self.delay.min(*time);
        *time -= wait;
        self.delay -= wait;
    }
    fn advance(&mut self, seq: &[Batch], mut dt: f64, mut available: f64) -> (f64, f64) {
        let (mut paid, mut unmet) = (0., 0f64);
        // Cross each finite batch at most once. An unbounded sequence of
        // identical orders is paid arithmetically, independent of its size.
        loop {
            let next = seq.get(self.index);
            self.wait(&mut dt);
            let rate = self.rate.max(0.);
            if dt > 0. && self.debt > 0. && !self.pending && rate > 0. {
                let debit = self.debt.min(rate * dt);
                let taken = available.min(debit);
                paid += taken;
                available -= taken;
                unmet = unmet.max(debit - taken);
                self.debt -= taken;
                dt = (dt - (taken / rate - 1e-9).ceil()).max(0.);
                if self.debt > EPS {
                    break;
                }
                self.debt = 0.;
                self.delay = next.map_or(0., |n| n.delay);
                self.wait(&mut dt);
                self.pending = next.is_some();
            }
            if let Some(n) = next.filter(|_| self.count != Some(0)) {
                if dt > 0. && self.debt <= EPS {
                    self.pending = true;
                }
                if dt > 0. && self.pending && n.rate > 0. && n.cost > 0. {
                    self.rate = n.rate;
                    let duration = n.cost / n.rate;
                    let delay = n.delay.max(0.);
                    let whole = (((dt + delay) / (duration + delay)) as i32)
                        .min(self.count.and_then(|n| i32::try_from(n).ok()).unwrap_or(i32::MAX))
                        .min((available / n.cost).max(0.) as i32);
                    if whole > 0 {
                        let value = f64::from(whole) * n.cost;
                        paid += value;
                        available -= value;
                        dt -= f64::from(whole) * duration + f64::from(whole - 1) * delay;
                        if let Some(count) = &mut self.count {
                            *count -= i64::from(whole);
                        }
                        self.delay = delay;
                        self.wait(&mut dt);
                    }
                    self.pending = self.count != Some(0);
                    if dt > EPS && self.pending {
                        self.pending = false;
                        self.debt = n.cost;
                        if let Some(count) = &mut self.count {
                            *count -= 1;
                        }
                        let debit = self.debt.min(n.rate * dt);
                        let taken = available.max(0.).min(debit);
                        self.debt -= taken;
                        paid += taken;
                        available -= taken;
                        dt -= taken / n.rate;
                        unmet = unmet.max(debit - taken);
                        if self.debt <= EPS {
                            self.debt = 0.;
                            self.delay = delay;
                            self.pending = self.count != Some(0);
                        }
                    }
                }
            }
            if self.debt > EPS || self.count != Some(0) || self.index + 1 >= seq.len() {
                break;
            }
            self.index += 1;
            self.count = seq[self.index].count;
            self.pending = true;
            if dt <= EPS {
                break;
            }
        }
        (paid, unmet)
    }
}
fn project(
    money: f64,
    receipts: &[f64],
    lanes: &[Lane],
    step: f64,
) -> (f64, f64, Option<f64>, f64, f64, f64) {
    let mut actual = lanes.iter().map(Work::new).collect::<Vec<_>>();
    let mut planned = actual.clone();
    let mut cash = money.max(0.);
    let mut low = cash;
    let mut balance = cash;
    let (mut gap, mut desired, mut paid) = (0f64, 0., 0.);
    let mut first = None;
    for (i, income) in receipts.iter().enumerate() {
        for (j, l) in lanes.iter().enumerate() {
            let (wanted, _) = planned[j].advance(&l.sequence, step, f64::INFINITY);
            let (spent, unmet) = actual[j].advance(&l.sequence, step, cash);
            desired += wanted;
            paid += spent;
            balance -= wanted;
            cash -= spent;
            low = low.min(cash);
            gap = gap.max(-balance).max(unmet);
            if first.is_none() && (unmet > 1e-6 || balance < -1e-6) {
                first = Some(i as f64 * step);
            }
        }
        cash += income.max(0.);
        balance += income.max(0.);
    }
    (cash, low.max(0.), first, gap.max(0.), desired, paid)
}

#[derive(Debug, Default)]
struct Budget {
    passive: f64,
    continued: Vec<usize>,
    orders: HashMap<usize, Vec<Batch>>,
    pointers: HashMap<usize, u32>,
}
#[derive(Default, Debug)]
struct Job {
    queue: usize,
    object: u32,
    product: u32,
    progress: i32,
    completed: bool,
    cost: f64,
    balance: f64,
    original: f64,
    total: f64,
    manual: bool,
    suspended: bool,
    rate: i32,
    step: i32,
    time: i32,
}
impl Job {
    fn full(&self) -> f64 {
        if self.total != 0. {
            self.total
        } else if self.original != 0. {
            self.original
        } else {
            self.cost
        }
    }
    fn duration(&self) -> f64 {
        (f64::from(STAGES) / f64::from(self.step.max(1))).ceil() * f64::from(self.rate.max(0))
    }
}
#[derive(Default, Debug)]
struct Building {
    ptr: u32,
    name: String,
    mission: i32,
    hp: i32,
    strength: i32,
    cost: i32,
    slave_mine: bool,
    refinery:bool,
    yard:bool,
}
#[derive(Default, Debug)]
struct Miner {
    ptr: u32,
    uid: u32,
    kind: u32,
    cargo: f64,
    unloading: bool,
    harvesting: bool,
    capacity: f64,
    amount: f64,
}
type Key = (u32, u32, u32);
impl Miner {
    fn key(&self) -> Key {
        (self.ptr, self.uid, self.kind)
    }
}
#[derive(Default, Debug)]
struct Sample {
    house: u32,
    frame: u32,
    session: u64,
    native: bool,
    money: f64,
    spent: u32,
    signature: [f64; 4],
    present: HashSet<u32>,
    slaves: bool,
    buildings: Vec<Building>,
    miners: Vec<Miner>,
    jobs: Vec<Job>,
}
#[derive(Debug, Clone, Default)]
struct Trip {
    stored: f64,
    last: u32,
    peak: f64,
    dump: Option<u32>,
    drop: Option<u32>,
    cycle: f64,
    cycles: u32,
    fill: f64,
    unload: f64,
    full: Option<u32>,
    return_time: f64,
    haul: f64,
    harvesting: bool,
    delivered: bool,
}
impl Trip {
    fn update(&mut self, m: &Miner, frame: u32) -> f64 {
        let cargo = m.cargo.max(0.);
        let dt = f64::from(frame - self.last);
        let change = cargo - self.stored;
        if dt > 0. && change >= 0. && (change > 0. || m.harvesting || self.harvesting) {
            let sample = change / dt;
            let a = 1. - (-dt / 180.).exp();
            self.fill = if self.fill == 0. {
                sample
            } else {
                self.fill * (1. - a) + sample * a
            };
            if change > 0. {
                if self.delivered {
                    self.peak = cargo;
                    self.delivered = false;
                }
                self.peak = self.peak.max(cargo);
            }
        } else if dt > 0. && change < 0. {
            self.unload = self.unload.max(-change / dt);
            if self.drop.is_none_or(|t| frame - t > 120) {
                self.haul = self.peak;
                self.delivered = true;
                if let Some(t) = self.dump {
                    let period = f64::from(frame - t);
                    self.cycle = if self.cycle == 0. {
                        period
                    } else {
                        (self.cycle + period) / 2.
                    };
                    self.cycles += 1;
                }
                self.dump = Some(frame);
                if let Some(t) = self.full.take() {
                    self.return_time = f64::from(frame - t).max(30.);
                }
            }
            self.drop = Some(frame);
        }
        self.stored = cargo;
        self.last = frame;
        self.harvesting = m.harvesting;
        if m.capacity > 0. && m.amount >= m.capacity * 0.95 && self.full.is_none() {
            self.full = Some(frame);
        }
        (-change).max(0.)
    }
    fn predict(
        &self,
        m: &Miner,
        frame: u32,
        scale: f64,
        average: f64,
        step: f64,
        receipts: &mut [f64],
    ) {
        let recent = self.cycles != 0
            && self.cycle > 0.
            && self.haul > 0.
            && self.dump.is_some_and(|f| {
                f64::from(frame - f) <= self.cycle + 120f64.max(self.cycle * 0.25)
            });
        let rate = if recent {
            self.haul * scale / self.cycle
        } else {
            average
        };
        let full = if m.capacity > 0. && m.amount > 0. {
            self.stored * m.capacity / m.amount
        } else {
            self.peak.max(self.haul)
        };
        let mut haul = full * scale;
        let eta = if m.unloading && self.unload > 0. && self.stored > 0. {
            haul = self.stored * scale;
            Some(self.stored / self.unload)
        } else if recent && self.cycles >= 2 && self.return_time > 0. {
            if let Some(t) = self.full {
                Some(step.max(self.return_time - f64::from(frame - t)))
            } else if m.harvesting && self.fill > 0. {
                Some((full - self.stored).max(0.) / self.fill + self.return_time)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(arrival) = eta.filter(|_| haul > 0.) {
            let width = if m.unloading {
                step
            } else {
                step.max(0.25 * self.cycle)
            };
            let start = (arrival - width).max(0.);
            let end = (arrival + width).max(step);
            if start >= receipts.len() as f64 * step {
                return;
            }
            for (i, v) in receipts.iter_mut().enumerate() {
                let a = i as f64 * step;
                let b = (i + 1) as f64 * step;
                *v += haul * (b.min(end) - a.max(start)).max(0.) / (end - start);
                *v += rate * (b - a.max(end)).max(0.);
            }
        } else {
            for v in receipts {
                *v += rate * step;
            }
        }
    }
}

#[derive(Default, Debug, Clone, PartialEq)]
struct Signature([f64; 4], Vec<(u32, String)>);
#[derive(Default, Debug, Clone)]
pub(super) struct Forecast {
    pub money: f64,
    pub after: f64,
    pub low: f64,
    pub first: Option<u32>,
    pub gap: f64,
    pub income: f64,
    pub desired: f64,
    pub income_rate: f64,
    pub spend_rate: f64,
    pub confidence: f64,
    pub source: &'static str,
    pub actual: f64,
    pub observed_income: f64,
    pub observed_spend: f64,
    pub unexplained: f64,
    pub provisional: [bool; 6],
    pub parallel: bool,
}
type History = VecDeque<(u32, u32, f64, u64)>;
fn trim(history: &mut History, frame: u32) {
    while history.len() > 64 || history.front().is_some_and(|h| frame - h.0 >= HISTORY) {
        history.pop_front();
    }
}
// ModeDirector uses observed unloads. This measure is independent of the
// forecast, which also tracks partial loads and future production payments.
struct Deposit {
    name: String,
    peak: f64,
    armed: bool,
    seen: u32,
}

#[derive(Default)]
struct ModeIncome {
    miners: HashMap<u32, Deposit>,
    smoothed: Option<f64>,
    oil: u32,
    domestic: i32,
}
impl ModeIncome {
    fn cargo(&mut self, frame: u32, ptr: u32, name: &str, stored: f64) -> f64 {
        const ARM: f64 = 400.;
        const DROP: f64 = 300.;
        let m = self.miners.entry(ptr).or_insert_with(|| Deposit {
            name: name.to_owned(), peak: stored, armed: stored >= ARM, seen: frame,
        });
        m.seen = frame;
        if m.name != name {
            m.name = name.to_owned();
            m.peak = stored;
            m.armed = stored >= ARM;
        } else if stored > m.peak {
            m.peak = stored;
            if stored >= ARM { m.armed = true; }
        } else if m.armed && stored <= m.peak - DROP {
            m.armed = false;
            return std::mem::replace(&mut m.peak, stored);
        }
        0.
    }
    fn publish(&mut self, frame: u32, elapsed: u32, deposits: f64, transferred: impl Fn(u32) -> bool) {
        // Limbo alone is not a transfer. A miner returning from a different
        // house, even at the same address, must start a new load.
        self.miners.retain(|&ptr, m| m.seen == frame ||
            (frame.saturating_sub(m.seen) <= 180 && !transferred(ptr)));
        if elapsed > 0 {
            let dt = f64::from(elapsed);
            let a = 1. - (-dt / 900.).exp();
            let rate = deposits / dt;
            self.smoothed = Some(self.smoothed.unwrap_or(rate) * (1. - a) + rate * a);
        }
    }
    fn value(&self) -> f64 {
        self.smoothed.unwrap_or_default() + f64::from(self.oil) * 0.20
    }
}

#[derive(Default)]
pub(super) struct Model {
    mode_income: ModeIncome,
    session: Option<(u64, u32)>,
    last: Option<u32>,
    money: f64,
    spent: u32,
    trips: HashMap<Key, Trip>,
    history: History,
    expenses: History,
    previous: HashMap<u32, (i32, f64)>,
    buildings: HashSet<u32>,
    selling: Option<u32>,
    rates: [Option<(f64, f64)>; 6],
    types: HashMap<u32, f64>,
    signatures: [Option<std::sync::Arc<Signature>>; 6],
    signature: Option<std::sync::Arc<Signature>>,
    scale: f64,
    pub forecast: Forecast,
    runtime_us: f64,
    building: Option<(u32, bool)>,
    alternate: Option<u32>,
    scoring: bool,
    policy_owner: Option<(u32,i32)>,
    used: Option<(u32, bool)>,
    order: [usize; 6],
}
impl Model {
    fn resolve(&self, q: usize, budget: &Budget, provisional: &mut [bool; 6]) -> Vec<Batch> {
        let mut seq = budget.orders.get(&q).cloned().unwrap_or_default();
        for (i, item) in seq.iter_mut().enumerate() {
            let ptr = if i == 0 && item.pointer == 0 {
                budget.pointers.get(&q).copied().unwrap_or(0)
            } else {
                item.pointer
            };
            if let Some(&rate) = self.types.get(&ptr) {
                item.rate = rate;
            } else if item.rate <= 0. {
                if let Some((_, rate)) = self.rates[q] {
                    item.rate = rate;
                    provisional[q] |= self.signatures[q] != self.signature;
                }
            }
        }
        seq
    }
    fn update(&mut self, x: &Sample, budget: &Budget, horizon: u32) -> &Forecast {
        let (frame, native, money) = (x.frame, x.native, x.money);
        let session = (x.session, x.house);
        if self.session != Some(session) || self.last.is_some_and(|f| frame < f) {
            *self = Self {
                session: Some(session),
                scale: 1.,
                ..Default::default()
            };
        }
        if self.last == Some(frame) {
            return &self.forecast;
        }
        let df = self.last.map_or(0, |f| frame - f);
        let jobs = &x.jobs;
        let signature = Signature(
            x.signature,
            x.buildings
                .iter()
                .map(|b| (b.ptr, b.name.clone()))
                .collect(),
        );
        if self.signature.as_deref() != Some(&signature) {
            self.types.clear();
            self.signature = Some(signature.into());
        }
        let buildings = x.buildings.iter().map(|b| b.ptr).collect::<HashSet<_>>();
        let refinery = x.buildings.iter().any(|b| b.refinery);
        if x.buildings.iter().any(|b| b.mission == 19) {
            self.selling = Some(frame.saturating_add(180));
        }
        let refund = !self.buildings.is_subset(&buildings)
            || self.selling.is_some_and(|t| frame <= t)
            || self.previous.iter().any(|(id, (progress, _))| {
                *progress < STAGES
                    && !x.present.contains(id)
                    && !jobs.iter().any(|j| j.object == *id)
            });
        let mut unloading = false;
        let mut drop = 0.;
        for m in &x.miners {
            let trip = self.trips.entry(m.key()).or_insert_with(|| Trip {
                stored: m.cargo.max(0.),
                last: frame,
                peak: m.cargo.max(0.),
                ..Default::default()
            });
            let lost = trip.update(m, frame);
            drop += lost;
            unloading |= m.unloading || lost > 0.;
        }
        self.trips.retain(|_, t| t.last == frame);
        let mines = x.buildings.iter().filter(|b| b.slave_mine).count();
        let slaves = mines != 0 && x.slaves;
        let n = (mines + x.miners.len()) as u64;
        let (mut income, mut spent, mut unexplained) = (0., 0., 0.);
        let mut valid = native && df > 0;
        if valid {
            let delta = x.spent.wrapping_sub(self.spent);
            if delta > 100_000_000 {
                valid = false;
            } else {
                spent = f64::from(delta);
                income = money - self.money + spent;
                if income < -1. {
                    valid = false;
                }
                income = income.max(0.);
            }
        }
        let passive = budget.passive.max(0.);
        let damaged = x
            .buildings
            .iter()
            .filter(|b| b.strength > 0 && b.hp < b.strength)
            .collect::<Vec<_>>();
        if damaged.is_empty() {
            self.expenses.clear();
        } else if valid && !refund {
            let mut paid = 0.;
            for j in jobs.iter().filter(|j| j.object != 0) {
                let price = self
                    .previous
                    .get(&j.object)
                    .map_or_else(|| j.full(), |e| e.1);
                paid += (price - j.balance.max(0.)).max(0.);
            }
            for (ptr, (_, debt)) in &self.previous {
                if x.present.contains(ptr) && !jobs.iter().any(|j| j.object == *ptr) {
                    paid += debt;
                }
            }
            self.expenses
                .push_back((frame, df, (spent - paid).max(0.), 0));
        }
        trim(&mut self.expenses, frame);
        if df > 0 {
            let mut recurring = 0.;
            if valid {
                let mined = (income - passive * f64::from(df)).max(0.);
                if slaves && !refund {
                    recurring = mined;
                }
                if n > 0 && refinery && unloading {
                    if drop > 0. && !refund {
                        let ratio = mined / drop;
                        if (0.1..=10.).contains(&ratio) {
                            self.scale = 0.8 * self.scale + 0.2 * ratio;
                        }
                    }
                    recurring = if refund {
                        mined.min((drop * self.scale).max(0.))
                    } else {
                        mined
                    };
                }
                unexplained = (income - recurring - passive * f64::from(df)).max(0.);
            } else if !native {
                recurring = drop;
            }
            self.history
                .push_back((frame, df, recurring, n.max(1) * u64::from(df)));
        }
        trim(&mut self.history, frame);
        let exposure = self
            .history
            .iter()
            .map(|h| h.3)
            .sum::<u64>()
            .max(n * u64::from(HISTORY));
        let average = if exposure > 0 {
            compensated(self.history.iter().map(|h| h.2)) / exposure as f64
        } else {
            0.
        };
        let horizon = horizon.clamp(30, 2520);
        let count = horizon.div_ceil(30) as usize;
        let step = f64::from(horizon) / count as f64;
        let mut receipts =
            vec![(passive + if slaves { mines as f64 * average } else { 0. }) * step; count];
        if refinery {
            for m in &x.miners {
                self.trips[&m.key()].predict(m, frame, self.scale, average, step, &mut receipts);
            }
        }
        let mut lanes = vec![];
        let mut occupied = [0; 6];
        let mut provisional = [false; 6];
        for job in jobs {
            if job.queue != 1 {
                occupied[job.queue] += 1;
            }
        }
        for j in jobs {
            let q = j.queue;
            if q == 1 {
                continue;
            }
            let stages = (STAGES - j.progress).max(1);
            let left = (f64::from(stages) / f64::from(j.step.max(1))).ceil();
            let duration = j.duration().max(1.);
            let balance = if native {
                j.balance
            } else {
                j.cost * f64::from(stages) / f64::from(STAGES)
            }
            .max(0.);
            let full = j.full().max(0.);
            let time = f64::from(j.time.max(0)) + (left - 1.).max(0.) * f64::from(j.rate.max(0));
            let rate = if j.rate > 0 {
                balance / time.max(1.)
            } else {
                0.
            };
            if j.rate > 0 && full > 0. {
                self.rates[q] = Some((full, full / duration));
                self.signatures[q] = self.signature.clone();
                self.types.insert(j.product, full / duration);
            }
            if j.completed && q == 0 || !j.completed && j.manual && j.suspended {
                continue;
            }
            let mut seq = self.resolve(q, budget, &mut provisional);
            if seq.is_empty() && budget.continued.contains(&q) && j.rate > 0 && full > 0. {
                seq.push(Batch {
                    cost: full,
                    rate: full / duration,
                    delay: STEP,
                    ..Default::default()
                });
            }
            if occupied[q] > 1 {
                seq.clear();
            }
            if balance > 0. && rate > 0. {
                lanes.push(Lane {
                    balance,
                    rate,
                    sequence: seq,
                    ..Default::default()
                });
            } else if let Some(first) = seq.first().filter(|b| b.rate > 0.) {
                lanes.push(Lane {
                    balance: 0.,
                    rate: first.rate,
                    wait: if j.completed { STEP } else { STEP.max(time) },
                    sequence: seq,
                    pending: true,
                });
            }
        }
        for &q in &budget.continued {
            if occupied[q] != 0 {
                continue;
            }
            let mut seq = self.resolve(q, budget, &mut provisional);
            if seq.is_empty() {
                if let Some((cost, rate)) = self.rates[q] {
                    seq.push(Batch {
                        cost,
                        rate,
                        delay: STEP,
                        ..Default::default()
                    });
                    provisional[q] |= self.signatures[q] != self.signature;
                }
            }
            if let Some(first) = seq.first() {
                lanes.push(Lane {
                    rate: first.rate,
                    pending: true,
                    sequence: seq,
                    ..Default::default()
                });
            }
        }
        if !damaged.is_empty() && !self.expenses.is_empty() {
            let elapsed = self.expenses.iter().map(|e| e.1).sum::<u32>();
            let rate = compensated(self.expenses.iter().map(|h| h.2)) / f64::from(elapsed.max(180));
            let balance = compensated(damaged.iter().map(|b| {
                f64::from(b.cost.max(0))
                    * (1. - f64::from(b.hp) / f64::from(b.strength)).max(0.)
            }));
            if rate > 0. && balance > 0. {
                lanes.push(Lane {
                    rate,
                    balance,
                    ..Default::default()
                });
            }
        }
        let (after, low, first, gap, desired, actual) = project(money, &receipts, &lanes, step);
        let mut confidence =
            (self.history.iter().fold(0., |total, h| total + f64::from(h.1)) / f64::from(HISTORY)).min(1.);
        if !native {
            confidence *= 0.25;
        }
        if unexplained > 1. {
            confidence *= 0.5;
        }
        if provisional.contains(&true) {
            confidence = confidence.min(0.49);
        }
        let source = if !native {
            "degraded"
        } else if confidence >= 0.5 {
            "budget"
        } else {
            "warming"
        };
        // Match the reference sum over income bins without changing the order of payments.
        let total = compensated(receipts.iter().copied());
        let h = f64::from(horizon);
        self.last = Some(frame);
        self.money = money;
        self.spent = x.spent;
        self.buildings = buildings;
        self.previous = jobs
            .iter()
            .filter(|j| j.object != 0)
            .map(|j| (j.object, (j.progress, j.balance)))
            .collect();
        self.forecast = Forecast {
            money,
            after,
            low,
            first: first.map(|t| (f64::from(frame) + t) as u32),
            gap,
            income: total,
            desired,
            income_rate: total / h,
            spend_rate: desired / h,
            confidence,
            source,
            actual,
            observed_income: income,
            observed_spend: spent,
            unexplained,
            provisional,
            parallel: occupied.iter().any(|&k| k > 1),
        };
        &self.forecast
    }
}

impl Sample {
    #[cfg(test)]
    fn current(v: &View) -> Self {
        Self::collect(v, &mut ModeIncome::default(), 0)
    }
    fn collect(v: &View, income: &mut ModeIncome, elapsed: u32) -> Self {
        let mut deposits = 0.;
        income.oil = 0;
        income.domestic = 0;
        let mobile = v.roles()[6];
        let h = v.h;
        let world = v.w;
        let s = v.snap.s;
        let native = h.economy_telemetry_version >= 1;
        let mut x = Self {
            session: s.economy_session_id,
            frame: v.f,
            house: h.self_,
            native,
            money: f64::from(if native { h.available_money } else { h.money }),
            spent: h.credits_spent,
            signature: [
                h.cost_multiplier,
                h.build_time_multiplier,
                f64::from(h.power_output),
                f64::from(h.power_drain),
            ],
            ..Default::default()
        };
        for f in s.factories.iter().filter(|f| f.owner == h.self_) {
            let object = v.snap.index.get(&f.object);
            let ptr = object.map_or(0, |o| o.pointer_technotypeclass);
            let ty = world.types.get(&ptr);
            let q = match object.map(|o| o.object_type) {
                Some(6) => 0,
                Some(15) => 2,
                Some(1) => {
                    if ty.is_some_and(|t| t.naval) {
                        4
                    } else {
                        3
                    }
                }
                Some(2) => 5,
                _ => 1,
            };
            x.jobs.push(Job {
                queue: q,
                object: f.object,
                product: ptr,
                progress: f.progress_timer,
                completed: f.completed,
                cost: f64::from(ty.map_or(0, |t| t.cost)),
                balance: f64::from(f.balance),
                original: f64::from(f.original_balance),
                total: f64::from(f.total_cost),
                manual: f.is_manual,
                suspended: f.is_suspended,
                rate: f.production_rate,
                step: f.production_step,
                time: f.production_time_left,
            });
        }
        for o in &s.objects {
            let Some(t) = world.types.get(&o.pointer_technotypeclass) else {
                continue;
            };
            let ptr = o.pointer_self;
            x.present.insert(ptr);
            if o.pointer_house != h.self_ {
                continue;
            }
            // EconomyManager counts the faction's own miner type. A deployed
            // slave mine also occupies one miner slot for Yuri.
            if !o.in_limbo && (if o.object_type == 6 {
                world.ident.mobile.get(&t.reg_id).is_some_and(|m|m==mobile)
            } else { !mobile.is_empty()&&t.reg_id == mobile }) {
                income.domestic += 1;
            }
            if o.object_type == 6 && !o.in_limbo {
                if t.name.contains("Oil Derrick") { income.oil += 1; }
                x.buildings.push(Building {
                    ptr,
                    name: t.name.clone(),
                    mission: o.current_mission,
                    hp: o.health,
                    strength: t.strength,
                    cost: t.cost,
                    slave_mine: world.ident.mobile.contains_key(&t.reg_id),
                    refinery:world.refn(&t.reg_id)||t.name.contains("Refinery"),
                    yard:world.yard(&t.reg_id)||t.name.contains("Construction Yard"),
                });
            }
            if o.object_type != 6 && !o.in_limbo && t.reg_id == "SLAV" {
                x.slaves = true;
            }
            let named_miner = (world.miner(&t.reg_id)&&o.object_type!=6) || t.name.contains("Miner") || t.name.contains("Harvester");
            if o.object_type != 6 && !o.in_limbo && named_miner {
                deposits += income.cargo(v.f, ptr, &t.name, f64::from(o.stored_tiberium));
            }
            if o.health > 0
                && (o.is_harvester || named_miner)
                && !x.jobs.iter().any(|j| j.object == ptr)
            {
                x.miners.push(Miner {
                    ptr,
                    uid: o.unique_id,
                    kind: t.pointer_self,
                    cargo: f64::from(o.stored_tiberium),
                    unloading: o.unloading,
                    harvesting: o.is_harvesting,
                    capacity: f64::from(o.cargo_capacity_units),
                    amount: f64::from(o.stored_resource_units),
                });
            }
        }
        income.publish(v.f, elapsed, deposits, |ptr| {
            let Some(o) = v.snap.index.get(&ptr) else { return false };
            if o.pointer_house == h.self_ || o.in_limbo || o.object_type == 6 { return false; }
            let Some(t) = world.types.get(&o.pointer_technotypeclass) else { return false };
            ((world.miner(&t.reg_id)&&o.object_type!=6) || t.name.contains("Miner") || t.name.contains("Harvester"))
                && s.houses.iter().any(|a| a.self_ == o.pointer_house
                    && !matches!(a.name.as_str(), "Neutral" | "Special")
                    && !matches!(a.faction.as_str(), "Neutral" | "Special"))
        });
        x
    }
    fn batch(&self, q: usize, t: &Type, count: Option<i64>) -> Batch {
        // Zero in an old replay can mean absent telemetry. A real zero
        // cost multiplier published by the game means no purchase debt.
        if self.native && self.signature[0]==0. {
            return Batch{cost:0.,rate:0.,delay:STEP,count,pointer:t.pointer_self};
        }
        let mut cost = (f64::from(t.cost)
            * if self.signature[0].is_finite() && self.signature[0] > 0. {
                self.signature[0]
            } else {
                1.
            })
        .round_ties_even()
        .max(1.);
        let ptr = t.pointer_self;
        let matching = || self.jobs.iter().filter(|j| j.product == ptr);
        let actual = |j: &Job| {
            if j.total > 0. {
                j.total
            } else {
                j.original.max(0.)
            }
        };
        if let Some(real) = matching().map(actual).find(|&n| n > 0.) {
            cost = real;
        }
        let rate = matching()
            .chain(
                self.jobs
                    .iter()
                    .filter(|j| j.queue == q && j.product != ptr),
            )
            .find(|j| j.rate > 0 && actual(j) > 0.)
            .map_or(0., |j| actual(j) / j.duration().max(1.));
        Batch {
            cost,
            rate,
            delay: STEP,
            count,
            pointer: ptr,
        }
    }
}
impl Budget {
    fn can_plan(v:&View,t:&Type)->bool{
        Self::can_plan_with_access(v,t,production::all_tech(v))
    }
    fn can_plan_with_access(v:&View,t:&Type,all_tech:bool)->bool{
        t.cost > 0
            && if all_tech {
                if v.h.current_player {
                    t.tech_level >= 0 && v.prerequisites(t)
                } else {
                    t.tech_level >= 0
                        && t.tech_level <= v.snap.s.tech_level
                        && t.build_limit != 0
                        && (t.r#type != 7
                            || t.build_limit < 0
                            || v.facts.count(&t.reg_id) < t.build_limit)
                }
            } else {
                v.prerequisites(t)
            }
    }
    fn build(
        x: &Sample,
        v: &View,
        building: Option<(u32, bool)>,
        selection: &production::Selection,
    ) -> Self {
        let mut result = Self::default();
        let can_plan = |t:&Type| Self::can_plan(v,t);
        result.passive = 0.2 * f64::from(v.facts.count("CAOILD").max(0));
        if let Some((ptr, once)) = building {
            if let Some(t) = v.w.types.get(&ptr).filter(|t| can_plan(t)) {
                result
                    .orders
                    .insert(0, vec![x.batch(0, t, once.then_some(1))]);
                result.continued.push(0);
            }
        }
        for q in [3, 2, 4, 5] {
            let batches = selection.budget[q]
                .iter()
                .filter_map(|item| {
                    let t = v.w.by(&item.reg).filter(|t| can_plan(t))?;
                    Some(x.batch(q, t, item.count))
                })
                .collect::<Vec<_>>();
            if !batches.is_empty() {
                result.orders.insert(q, batches);
                result.continued.push(q);
            }
        }
        // Use the arena match seed for the forecast's set traversal. A
        // process restart must not change the order of simulated spending.
        // Already-running jobs keep their original order.
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        let state = BuildHasherDefault::<DefaultHasher>::default();
        result.continued.sort_by_key(|&q| state.hash_one((v.snap.s.economy_session_id, q)));
        result
    }
}
impl Model {
    pub(super) fn mode_miners(&self, v: &View) -> i32 {
        // At a strategy sample use the exact non-limbo roster. Queue passes
        // in between still react to arrivals and losses on the current frame.
        if self.last == Some(v.f) && self.session == Some((v.snap.s.economy_session_id, v.h.self_)) {
            return self.mode_income.domestic;
        }
        let mobile = v.facts.count(v.roles()[6]);
        mobile+v.w.ident.deployed(v.roles()[6]).map_or(0,|s|v.facts.count(s))
    }
    pub fn predict(&mut self, v: &mut View, selection: &production::Selection, packing: bool) {
        // The strategic snapshot runs every 30 native frames. Queue workers
        // between strategy ticks read its last result and continue to select.
        if self.session != Some((v.snap.s.economy_session_id, v.h.self_))
            || self.last.is_none_or(|f| v.f < f || v.f - f >= 30)
        {
            let start = std::time::Instant::now();
            let same = self.session == Some((v.snap.s.economy_session_id, v.h.self_))
                && self.last.is_none_or(|f| f <= v.f);
            let elapsed = if same { self.last.map_or(0, |f| v.f - f) } else { 0 };
            let mut income = if same { std::mem::take(&mut self.mode_income) } else { ModeIncome::default() };
            let sample = Sample::collect(v, &mut income, elapsed);
            let yard = !packing
                && sample
                    .buildings
                    .iter()
                    .any(|b| b.hp > 0 && b.yard);
            let owner=(v.h.self_,v.h.type_array_index);
            let mut building = self.building.filter(|_| yard && same && self.policy_owner==Some(owner));
            if let (Some((first,once)),Some(second))=(building,self.alternate){
                if !v.w.types.get(&first).is_some_and(|t|Budget::can_plan(v,t)){
                    building=Some((second,once));
                }
            }
            let budget = Budget::build(&sample, v, building, selection);
            self.update(&sample, &budget, 1260);
            self.mode_income = income;
            self.runtime_us = start.elapsed().as_secs_f64() * 1e6;
            self.used = building;
            self.order.fill(1);
            self.order[..budget.continued.len()].copy_from_slice(&budget.continued);
        }
        let owner=(v.h.self_,v.h.type_array_index);
        if self.policy_owner!=Some(owner){
            self.policy_owner=Some(owner);
            self.scoring=false;
            self.building=None;
            self.alternate=None;
        }
        let result = &self.forecast;
        let facts = &mut v.facts;
        facts.vars.extend([
            ("Income", self.mode_income.value()),
            ("CashAfterT", result.after),
            ("CashMinT", result.low),
            ("CashGapT", result.gap),
            (
                "CashShortfallFrames",
                result
                    .first
                    .map_or(f64::INFINITY, |t| f64::from(t.saturating_sub(v.f))),
            ),
        ]);
    }
    pub fn inputs(&self) -> (Option<u32>, Option<(u32, bool)>, [usize; 6]) {
        (self.last, self.used, self.order)
    }
    // Keep the director's policy, including a prerequisite and its target.
    // The next forecast checks them against its own snapshot. It never
    // draws a candidate or changes the dispatch queue.
    pub(super) fn keep(&mut self, policy:economy::BuildPolicy, selected:[Option<u32>;2], busy:bool, power:Option<u32>){
        use economy::BuildPolicy::*;
        let previous=self.scoring;
        self.scoring=matches!(policy,Score|ExpandDepot(..));
        let (first,second,once)=match policy{
            Score if busy=>{
                if let Some(ptr)=power{(Some(ptr),Option::None,false)}
                else if previous{return}
                else{(Option::None,Option::None,false)}
            }
            Score=>(selected[0],selected[1],false),
            Fixed(ptr)=>(Some(ptr),Option::None,false),
            RepairDepot(next,goal)|ExpandDepot(next,goal)=>{
                let first=next.unwrap_or(goal);
                (Some(first),(first!=goal).then_some(goal),matches!(policy,RepairDepot(..)))
            }
            None=>(Option::None,Option::None,false),
        };
        self.building=first.map(|p|(p,once));
        self.alternate=second;
    }
}
#[cfg(test)]
#[path = "cash_tests.rs"]
mod tests;
