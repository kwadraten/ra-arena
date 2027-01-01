//! Reconcile public queue stages with submitted requests. This is an estimator,
//! never a source of command permissions.
use crate::{
    combat::Turn,
    world::{list, num, production_count, text, valid},
};
use buro_tasks::Actor;
use std::collections::{BTreeMap, VecDeque};
mod clock;
mod haul;
pub(crate) use crate::rules::period_for;
use clock::*;
const QUEUE_LIMIT: usize = 4;
/// Two observations for an order to reach its queue.
const RECEIPT_WINDOW: u32 = 32;
#[cfg(test)]
mod tests;

#[derive(Default, Debug)]
pub struct Forecast {
    pub committed: i32,
    pub due: i32,
    pub income: i32,
    pub free: i32,
    pub shortfall: i32,
    pub stalled: usize,
}

// Only one half of a recent credit stream is counted in the forecast.
const RECEIPT_DIVISOR: i64 = 2;
impl Forecast {
    /// Cash residuals include oil. A caller that budgets known periodic
    /// income separately must first remove its discounted contribution.
    pub(crate) fn variable_income(&self, recurring: i64) -> i64 {
        (i64::from(self.income) - recurring.max(0) / RECEIPT_DIVISOR).max(0)
    }
}
#[derive(Default)]
pub struct Production {
    pending: BTreeMap<String, VecDeque<Request>>,
    // One stamp per catalog product and production line. Observing the
    // same head a second time must not renew a recruitment cooldown.
    accepted: BTreeMap<String, BTreeMap<String, u32>>,
    depth: BTreeMap<String, usize>,
    // Events are tied to one submitted request, even if another player
    // gives us the same type, or a ready queue disappears on capture.
    finished: Vec<(String, u32, bool)>,
    heads: BTreeMap<String, Head>,
    receipts: VecDeque<(u32, i32)>,
    hauls: haul::Hauls,
    /// Credits that arrived in the last `SEASON` frames, sales left out.
    earned: VecDeque<(u32, i32)>,
    irregular_until: u32,
    defense_cancel: Option<u32>,
    previous: Option<(u32, i32)>,
    pub deliveries: Vec<Actor>,
    counts: [u32; 5],
}
/// Frames over which the harvest is judged.
const SEASON: u32 = 4_800;
/// Fewer credits than this in a season do not pay for two tanks.
const TRICKLE: i32 = 1_500;

struct Request {
    code: String,
    sent: u32,
    accepted: bool,
    price: Option<i32>,
    count: usize,
}
#[derive(Clone)]
struct Head {
    code: String,
    price: Option<i32>,
    step: u32,
    period: u32,
    pressure: u32,
    observed_since: u32,
    changed: u32,
    paused: bool,
}

fn owned(turn: &Turn, code: &str) -> usize {
    turn.w
        .bases
        .iter()
        .chain(&turn.w.units)
        .filter(|o| o.code == code)
        .count()
}

impl Production {
    pub fn submitted_at(&self, code: &str, frame: u32) -> bool {
        self.pending
            .values()
            .flatten()
            .any(|r| r.code == code && r.sent == frame)
    }
    pub fn accepted_at(&self, code: &str, start: u32) -> bool {
        self.pending
            .values()
            .flatten()
            .any(|r| r.code == code && r.sent == start && r.accepted)
    }
    /// Observation of a submitted item entering its queue, not delivery.
    pub(crate) fn last_accepted(&self, category: &str, code: &str) -> Option<u32> {
        self.accepted.get(category)?.get(code).copied()
    }
    /// Did a real order reclaim this slip immediately after our cancellation?
    /// Protect that head for at most one normal build. An unchanged head,
    /// an unrelated acquisition or an unaccepted request is no replacement.
    pub(crate) fn reordered_defense(&self, code: &str) -> bool {
        let (Some(cancel), Some((now, _)), Some(h), Some(q)) = (
            self.defense_cancel,
            self.previous,
            self.heads.get("defense"),
            self.pending.get("defense"),
        ) else {
            return false;
        };
        h.code == code
            && q.iter().any(|r| {
                r.accepted
                    && r.code == code
                    && r.sent > cancel
                    && r.sent - cancel <= RECEIPT_WINDOW
                    && r.sent < h.observed_since
                    && h.observed_since - r.sent <= RECEIPT_WINDOW
                    && now.saturating_sub(r.sent) < 54 * h.period
            })
    }
    pub fn receipt(&self, code: &str, start: u32) -> Option<bool> {
        self.finished
            .iter()
            .find(|(c, at, _)| c == code && *at == start)
            .map(|s| s.2)
    }
    pub fn counts(&self) -> [u32; 5] {
        self.counts
    }
    pub fn queued_this_frame(&self, category: &str, frame: u32) -> bool {
        self.pending
            .get(category)
            .is_some_and(|q| q.iter().any(|r| r.sent == frame))
    }

    /// True when the code is already observed as the current head or has a
    /// submitted request waiting in its category queue.
    pub fn requested(&self, code: &str) -> bool {
        self.heads.values().any(|h| h.code == code)
            || self.pending.values().flatten().any(|r| r.code == code)
    }

    pub fn can_request(&self, category: &str) -> bool {
        let observed = self.depth.get(category).copied().unwrap_or(0);
        let waiting = self
            .pending
            .get(category)
            .map_or(0, |q| q.iter().filter(|r| !r.accepted).count());
        observed + waiting < QUEUE_LIMIT
    }
    pub fn ready_in(&self, turn: &Turn, code: &str, category: &str) -> Option<u32> {
        if let Some(h) = self.heads.get(category) {
            if h.code != code
                || h.paused
                || h.period == 0
                || (h.step < 54
                    && turn.w.frame.saturating_sub(h.changed) > h.period.saturating_add(32))
            {
                return None;
            }
            return Some((54 - h.step) * h.period);
        }
        if self
            .pending
            .get(category)
            .and_then(|q| q.front())
            .is_some_and(|q| q.code != code)
        {
            return None;
        }
        let period = self.period(turn, code, category, 0);
        (period > 0).then_some(period * 54)
    }
    /// A delivered unit is assigned only once a command survives arbitration.
    pub fn assigned(&mut self, orders: &crate::execute::Dispatch) {
        let before = self.deliveries.len();
        self.deliveries.retain(|id| !orders.contains_key(id));
        self.counts[3] += (before - self.deliveries.len()) as u32;
    }
    pub fn balance_due(&self, category: &str, code: &str) -> Option<i32> {
        let h = self.heads.get(category).filter(|h| h.code == code)?;
        Some(debt(h.price?, h.step))
    }
    pub fn refundable(&self, t: &Turn, category: &str, code: &str) -> Option<i32> {
        let h = self.heads.get(category).filter(|h| h.code == code)?;
        let quoted = quote(t, code, category)?;
        if quoted != h.price? {
            return None;
        }
        Some(quoted - debt(quoted, h.step))
    }
    pub fn submitted(&mut self, turn: &Turn, orders: &[String]) {
        // Sales and cancellations are non-recurring. Do not project a
        // refund as sustained ore income over the following production run.
        for a in list(turn.w.view, "actions") {
            let delay = match text(a, "kind") {
                "sell" => 192,
                "cancel" => 32,
                _ => continue,
            };
            if orders.iter().any(|id| a["id"] == *id) {
                self.irregular_until = self.irregular_until.max(turn.w.frame.saturating_add(delay));
                if a["kind"] == "cancel"
                    && a["category"] == "defense"
                    && self
                        .heads
                        .get("defense")
                        .is_some_and(|h| h.code == text(a, "type"))
                {
                    self.defense_cancel = Some(turn.w.frame);
                }
            }
        }
        for &a in &turn.w.offers {
            if a["kind"] != "produce" || !orders.iter().any(|o| o == text(a, "id")) {
                continue;
            }
            let cat = text(a, "category");
            let code = text(a, "type");
            if !valid(code)
                || !matches!(
                    cat,
                    "building" | "vehicle" | "naval" | "aircraft" | "defense" | "infantry"
                )
                || !self.can_request(cat)
                || self
                    .pending
                    .get(cat)
                    .is_some_and(|q| q.iter().any(|r| r.sent == turn.w.frame))
            {
                continue;
            }
            self.pending
                .entry(cat.to_owned())
                .or_default()
                .push_back(Request {
                    code: code.to_owned(),
                    sent: turn.w.frame,
                    accepted: false,
                    price: quote(turn, code, cat),
                    count: owned(turn, code),
                });
            self.counts[0] += 1;
        }
    }

    pub fn period(&self, turn: &Turn, code: &str, category: &str, extra: usize) -> u32 {
        cycle(
            turn,
            turn.book.get(code, category, 0, None),
            category,
            extra,
            power(turn),
        )
    }

    // A new power plant can already be visible before generation is credited.
    // Keep the real stall clock, and budget the faster supported scenario.
    fn payment_period(&self, turn: &Turn, code: &str, category: &str, actual: u32) -> u32 {
        let (out, drain) = power(turn);
        if out >= drain || actual <= 1 {
            return actual;
        }
        let installed = turn
            .w
            .bases
            .iter()
            .filter(|o| turn.book.known(o.code) || turn.book.live.contains_key(o.code))
            .map(|o| turn.book.profile(*o).power.max(0))
            .fold(0i32, i32::saturating_add);
        // The 384-frame planning window can also contain placement of an
        // almost finished generator. Never accelerate its own construction.
        let pending = list(turn.w.view, "production")
            .iter()
            .filter(|q| {
                q["category"] == "building"
                    && matches!(text(q, "state"), "building" | "ready")
                    && text(q, "type") != code
                    && num(q, "progress").is_some_and(|percent| percent >= 80)
            })
            .map(|q| {
                turn.book
                    .get(text(q, "type"), "building", 0, None)
                    .power
                    .max(0)
            })
            .max()
            .unwrap_or(0);
        let installed = installed.max(out).saturating_add(pending);
        if installed <= out {
            return actual;
        }
        actual.min(cycle(
            turn,
            turn.book.get(code, category, 0, None),
            category,
            0,
            (installed, drain),
        ))
    }

    pub fn observe(&mut self, turn: &Turn) {
        let w = turn.w;
        let now = w.frame;
        if let Some((last, _)) = self.previous {
            if last == now {
                return;
            }
            if last > now {
                *self = Self::default();
            }
        }
        self.hauls.observe(turn);
        self.deliveries.clear();
        self.finished.clear();
        let old = std::mem::take(&mut self.heads);
        let mut spent = 0i32;
        let mut depth: BTreeMap<String, usize> = BTreeMap::new();
        let mut seen_counts: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
        for row in list(w.view, "production") {
            let cat = text(row, "category");
            let code = text(row, "type");
            if valid(code) && valid(cat) {
                let count = production_count(row);
                *depth.entry(cat.to_owned()).or_insert(0) += count;
                *seen_counts
                    .entry(cat.to_owned())
                    .or_default()
                    .entry(code.to_owned())
                    .or_insert(0) += count;
            }
            if !valid(code) || !valid(cat) || row["state"] == "queued" {
                continue;
            }
            let Some(step) = num(row, "progress").and_then(stage) else {
                continue;
            };
            let period = self.period(turn, code, cat, 0);
            let pressure = self.payment_period(turn, code, cat, period);
            let prior = old.get(cat).filter(|h| h.code == code && h.step <= step);
            let same = self
                .pending
                .get(cat)
                .and_then(|q| q.iter().find(|req| req.code == code));
            let price = prior
                .and_then(|h| h.price)
                .or_else(|| same.and_then(|r| r.price))
                .or_else(|| quote(turn, code, cat));
            let paused = row["state"] == "paused";
            let changed = prior
                .filter(|h| h.step == step && h.paused == paused && h.period == period)
                .map_or(now, |h| h.changed);
            if let (Some(before), Some(c)) = (prior, price) {
                spent = spent.saturating_add(debt(c, before.step) - debt(c, step));
            }
            self.heads.insert(
                cat.to_owned(),
                Head {
                    code: code.to_owned(),
                    price,
                    step,
                    period,
                    pressure,
                    observed_since: prior.map_or(now, |h| h.observed_since),
                    changed,
                    paused,
                },
            );
        }
        self.depth = depth;
        let elapsed = self
            .previous
            .map_or(u32::MAX, |(t, _)| now.saturating_sub(t));
        let mut accepted_new = 0u32;
        let mut delivered_count = 0u32;
        let mut lost_count = 0u32;
        let mut finished_new = Vec::new();
        let mut deliveries_new = Vec::new();
        let cats: Vec<String> = self.pending.keys().cloned().collect();
        for cat in cats {
            let old_h = old.get(&cat).cloned();
            let new_h = self.heads.get(&cat).cloned();
            let mut seen_rem = seen_counts.remove(&cat).unwrap_or_default();
            let Some(queue) = self.pending.get_mut(&cat) else {
                continue;
            };
            if let Some(oh) = &old_h {
                let ended = new_h
                    .as_ref()
                    .is_none_or(|nh| nh.code != oh.code || nh.step < oh.step);
                // Observations precede submission. Even a matching order sent on
                // the first visible frame of this head can only follow it.
                let owner = queue
                    .iter()
                    .position(|r| r.accepted && r.code == oh.code && r.sent < oh.observed_since);
                if !ended
                    && owner.is_none()
                    && let Some(n) = seen_rem.get_mut(&oh.code)
                {
                    // An inherited head contributes no evidence for a new order.
                    *n = n.saturating_sub(1);
                }
                if ended && let Some(pos) = owner {
                    let r = queue.remove(pos).unwrap();
                    let steps = 54 - oh.step;
                    let plausible =
                        steps == 0 || (!oh.paused && (steps - 1) * oh.period.max(1) < elapsed);
                    let delivered =
                        r.accepted && elapsed <= 32 && plausible && owned(turn, &r.code) > r.count;
                    if delivered {
                        delivered_count += 1;
                        let mut fresh = turn
                            .ids
                            .units
                            .iter()
                            .filter(|(id, o)| o.code == r.code && turn.ids.fresh(**id));
                        if let Some((&id, _)) = fresh.next()
                            && fresh.next().is_none()
                        {
                            deliveries_new.push(id);
                        }
                    } else {
                        lost_count += 1;
                    }
                    finished_new.push((r.code, r.sent, delivered));
                }
            }
            for r in queue.iter() {
                if r.accepted
                    && let Some(n) = seen_rem.get_mut(&r.code)
                    && *n > 0
                {
                    *n -= 1;
                }
            }
            let mut i = 0;
            while i < queue.len() {
                if !queue[i].accepted {
                    let available = seen_rem.get(&queue[i].code).copied().unwrap_or(0);
                    if available > 0 {
                        if let Some(n) = seen_rem.get_mut(&queue[i].code) {
                            *n -= 1;
                        }
                        queue[i].accepted = true;
                        queue[i].count = owned(turn, &queue[i].code);
                        if turn.book.known(&queue[i].code) {
                            self.accepted
                                .entry(cat.clone())
                                .or_default()
                                .insert(queue[i].code.clone(), now);
                        }
                        accepted_new += 1;
                        i += 1;
                    } else if now.saturating_sub(queue[i].sent) >= RECEIPT_WINDOW {
                        let r = queue.remove(i).unwrap();
                        lost_count += 1;
                        finished_new.push((r.code, r.sent, false));
                    } else {
                        i += 1;
                    }
                } else {
                    queue[i].count = owned(turn, &queue[i].code);
                    i += 1;
                }
            }
            if new_h.is_none() {
                let mut i = 0;
                while i < queue.len() {
                    if queue[i].accepted || now.saturating_sub(queue[i].sent) >= RECEIPT_WINDOW {
                        let r = queue.remove(i).unwrap();
                        lost_count += 1;
                        finished_new.push((r.code, r.sent, false));
                    } else {
                        i += 1;
                    }
                }
            }
        }
        self.counts[1] += accepted_new;
        self.counts[2] += delivered_count;
        self.counts[4] += lost_count;
        self.finished.extend(finished_new);
        self.deliveries.extend(deliveries_new);
        let cash = w.cash.unwrap_or(-1);
        if let Some((t, last)) = self.previous {
            let dt = now - t;
            if dt <= 32 && last >= 0 && cash >= 0 {
                // Wins, sales, gifts and repairs can contaminate the residual. Cap outliers.
                let received = if now <= self.irregular_until {
                    0
                } else {
                    cash.saturating_sub(last)
                        .saturating_add(spent)
                        .clamp(0, 2000)
                };
                self.receipts.push_back((dt, received));
                if received > 0 {
                    self.earned.push_back((now, received));
                }
                while self.receipts.len() > 64 {
                    self.receipts.pop_front();
                }
            } else {
                self.receipts.clear();
            }
        }
        while self.earned.front().is_some_and(|x| x.0 + SEASON < now) {
            self.earned.pop_front();
        }
        self.previous = Some((now, cash));
    }

    /// Whether the harvest has ended: less than two loads in a whole season,
    /// and long after the opening, when everybody is poor for a while.
    pub fn dry(&self, now: u32) -> bool {
        now >= 3 * SEASON && self.earned.iter().map(|x| x.1).sum::<i32>() < TRICKLE
    }

    /// Whether the last sale or cancellation has been carried out. A building
    /// on sale is still on the list of buildings for a while.
    pub fn settled(&self, now: u32) -> bool {
        now > self.irregular_until
    }

    /// Discounted receipt history used by `Forecast::income`. Callers
    /// pricing income alone do not need to rescan the queue for bills.
    pub(crate) fn receipt_estimate(&self, frames: u32) -> i32 {
        let dur: u32 = self.receipts.iter().map(|x| x.0).sum();
        if dur < 256 || self.receipts.iter().filter(|x| x.1 > 0).count() < 2 {
            return 0;
        }
        let total: i64 = self.receipts.iter().map(|x| i64::from(x.1)).sum();
        (total * i64::from(frames) / i64::from(dur) / RECEIPT_DIVISOR).min(i64::from(i32::MAX))
            as i32
    }

    pub fn quote(&self, turn: &Turn, code: &str, cat: &str) -> Option<i32> {
        clock::quote(turn, code, cat)
    }
    fn estimate(&self, turn: &Turn, code: &str, cat: &str) -> i32 {
        quote(turn, code, cat).unwrap_or_else(|| turn.book.get(code, cat, 0, None).price.max(0))
    }

    fn budget(&self, turn: &Turn, frames: u32) -> (i32, i32) {
        let mut owed = 0i32;
        let mut pay = 0i32;
        for row in list(turn.w.view, "production") {
            let cat = text(row, "category");
            let code = text(row, "type");
            let head = self.heads.get(cat);
            let fresh = || self.estimate(turn, code, cat);
            let same = head.filter(|h| h.code == code);
            if row["state"] != "queued" {
                let price = same.and_then(|h| h.price).unwrap_or_else(fresh);
                let step = num(row, "progress").and_then(stage).unwrap_or(0);
                let period = same.map_or_else(|| self.period(turn, code, cat, 0), |h| h.pressure);
                owed = owed.saturating_add(debt(price, step));
                pay = pay.saturating_add(due(price, step, period, frames, false));
            }
            // The public tail is grouped by type. Upper-bound each group as if it
            // went first after the current head. Never infer a FIFO order from it.
            let n = num(row, "queued").unwrap_or(0).clamp(0, 8192);
            if n > 0 {
                let fresh = fresh();
                let period = self.payment_period(turn, code, cat, self.period(turn, code, cat, 0));
                let wait = head.map_or(0, |h| {
                    if h.step == 54 || h.pressure == 0 {
                        0
                    } else {
                        1 + (53 - h.step) * h.pressure
                    }
                });
                let rest = frames.saturating_sub(wait);
                let entire = if period == 0 {
                    n
                } else {
                    (rest / (54 * period)).min(n as u32) as i32
                };
                let tail = if period == 0 || entire == n {
                    0
                } else {
                    due(fresh, 0, period, rest % (54 * period), true)
                };
                if rest > 0 {
                    pay = pay
                        .saturating_add(fresh.saturating_mul(entire))
                        .saturating_add(tail);
                }
                owed = owed.saturating_add(fresh.saturating_mul(n));
            }
        }
        for (cat, queue) in &self.pending {
            for request in queue {
                if request.accepted {
                    continue;
                }
                let c = request
                    .price
                    .unwrap_or_else(|| self.estimate(turn, &request.code, cat));
                let p = self.payment_period(
                    turn,
                    &request.code,
                    cat,
                    self.period(turn, &request.code, cat, 0),
                );
                owed = owed.saturating_add(c);
                pay = pay.saturating_add(due(c, 0, p, frames, request.sent == turn.w.frame));
            }
        }
        (owed, pay)
    }

    pub fn reserve(&self, turn: &Turn, code: &str, category: &str, horizon: u32) -> i32 {
        let current = self.budget(turn, horizon).1;
        if code.is_empty() {
            return current;
        }
        current.saturating_add(due(
            self.estimate(turn, code, category),
            0,
            self.payment_period(turn, code, category, self.period(turn, code, category, 0)),
            horizon,
            true,
        ))
    }

    pub fn arrivals(&self) -> Vec<(i32, i32, u32, i32)> {
        self.hauls.details()
    }
    pub fn schedule_bank(&self, t: &Turn, repair: i32, protect: bool) -> [i32; 8] {
        let cash = t.w.cash.unwrap_or(0).saturating_sub(repair).max(0);
        buro_strategy::production::DATES.map(|n| {
            // During a second MCV build, also require the other lanes to
            // survive one missed delivery window. Both the moving average and
            // cargo ETA refer to the same ore. Shift them together, never debt.
            let horizon = if protect { n.saturating_sub(384) } else { n };
            let expected = self
                .receipt_estimate(horizon)
                .max(self.hauls.estimate(t.w.frame, horizon));
            let receipts = if protect { expected / 2 } else { expected };
            cash.saturating_add(receipts)
                .saturating_sub(self.budget(t, n).1)
        })
    }
    pub fn billing(&self, t: &Turn, code: &str, category: &str) -> (u32, u32) {
        let real = self.period(t, code, category, 0);
        (self.payment_period(t, code, category, real), real)
    }
    pub fn forecast(&self, turn: &Turn, horizon: u32) -> Forecast {
        let cash = turn.w.cash.unwrap_or(0).max(0);
        let (committed, due) = self.budget(turn, horizon);
        let income = self.receipt_estimate(horizon);
        let free = cash.saturating_add(income).saturating_sub(due);
        let mut shortfall = (-free).max(0);
        // Probe early dates as well: a late return cannot repair a past missed payment.
        for t in [1, 16, 32, 64, 128, 256, 512, 1024] {
            if t >= horizon {
                break;
            }
            let shortage = self.budget(turn, t).1 - cash.saturating_add(self.receipt_estimate(t));
            shortfall = shortfall.max(shortage);
        }
        let stalled = self
            .heads
            .values()
            .filter(|h| {
                h.step < 54
                    && (h.paused
                        || h.period == 0
                        || turn.w.frame.saturating_sub(h.changed) > h.period.saturating_add(16))
            })
            .count();
        Forecast {
            committed,
            due,
            income,
            free,
            shortfall,
            stalled,
        }
    }

    /// Marginal replacement value for continuous demand for this one product.
    /// Requires an existing lane. Does not price unlocking a new category.
    pub fn investment(
        &self,
        turn: &Turn,
        building: &str,
        product: &str,
        category: &str,
        horizon: u32,
    ) -> i32 {
        let Some(cost) = quote(turn, building, "building") else {
            return i32::MIN;
        };
        let Some(price) = quote(turn, product, category) else {
            return i32::MIN;
        };
        let add = usize::from(factory(turn.book, building) == lane(category));
        let discount = if matches!(category, "vehicle" | "naval") {
            benefit(turn, building)
        } else {
            1000
        };
        let construction = self.period(turn, building, "building", 0);
        let before = self.period(turn, product, category, 0);
        if price <= 0 || before == 0 || construction == 0 || cost <= 0 || discount <= 0 {
            return i32::MIN;
        }
        let delay = self
            .heads
            .get("building")
            .map_or(0, |h| (54 - h.step) * h.period);
        let total = (construction * 54 + delay).saturating_add(turn.book.builds.max(0) as u32);
        let working = horizon.saturating_sub(total);
        if working == 0 {
            return -cost;
        }
        let s = turn.book.get(building, "building", 0, None);
        let (out, drain) = power(turn);
        let power_after = (
            out.saturating_add(s.power.max(0)),
            drain.saturating_add((-s.power).max(0)),
        );
        let after = cycle(
            turn,
            turn.book.get(product, category, 0, None),
            category,
            add,
            power_after,
        );
        if after == 0 {
            return i32::MIN;
        }
        let Some(future) = price
            .checked_mul(discount)
            .map(|v| v / 1000)
            .filter(|&v| v > 0)
        else {
            return i32::MIN;
        };
        let free = self.forecast(turn, horizon).free.max(0);
        let old = (working / (before * 54)).min((free / price) as u32);
        let new = (working / (after * 54)).min(((free - cost).max(0) / future) as u32);
        // Count added production at replacement value, savings only on shared orders.
        let benefit = (i64::from(new) - i64::from(old)) * i64::from(price)
            + i64::from(new.min(old)) * i64::from(price - future)
            - i64::from(cost);
        benefit.clamp(i64::from(i32::MIN) + 1, i64::from(i32::MAX)) as i32
    }
}

// Hypothetical uninterrupted repair opportunities in [start, start + dt).
// Damaged status, IQ, funds and actual toggles are not projected for opponents.
pub(crate) fn repair_window(
    book: &crate::rules::Book,
    s: crate::rules::Stats,
    start: u32,
    dt: u32,
) -> (i32, i32) {
    let (step, period) = (book.repair_step, book.repair_period);
    if !s.building || !s.click_repair || step <= 0 || period <= 0 || dt == 0 {
        return (0, 0);
    }
    let p = period as u32;
    let first = (p - start % p) % p;
    let n = dt.saturating_sub(first).div_ceil(p).min(100000) as i32;
    let cost = s.price / (s.full / step).max(1);
    let charge = ((i64::from(cost) * i64::from(book.repair_percent) / 1000).max(1)) as i32;
    (n.saturating_mul(step), n.saturating_mul(charge))
}
