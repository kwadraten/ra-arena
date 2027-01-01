//! Rolling two-delivery lookahead for one contested objective. Compare the
//! time integral of usable strength, including time spent unlocking it.
//! Only observed first steps compete in the scheduler. The caller regenerates
//! continuations from the next observation after every delivery or change.
use super::*;

pub const MAX_PATHS: usize = 16;
const HORIZON: u32 = DATES[DATES.len() - 1];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Continuation {
    /// Index of the first, legally offered product. The caller must account
    /// for existing queues before proposing new capacity on a lane.
    pub root: usize,
    /// A named urgent slot may have multiple equally funded answers.
    /// Only a direct alternative with the same lane and billing can fill it.
    pub replaces: Option<usize>,
    /// A plain, optional follow-up quotation. No emergency credit, income
    /// or release of a second reservation can be earned here.
    pub follow: Option<Item>,
    /// From final delivery to useful effect, including travel and engagement.
    pub lag: u32,
    /// Marginal value if the objective were covered for the whole horizon.
    /// Net of expected losses and the cost of the contingent purchase.
    pub value: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delivery {
    pub path: usize,
    pub next_start: Option<u32>,
    pub effective: u32,
    pub value: i64,
}

impl Continuation {
    pub(super) fn valid(&self, items: &[Item]) -> bool {
        self.root < items.len()
            && self.replaces.is_none_or(|n| {
                n != self.root
                    && self.follow.is_none()
                    && items
                        .get(n)
                        .is_some_and(|&old| old.required && items[self.root] == old)
            })
            && self.lag <= 30000
            && (1..=5_000_000).contains(&self.value)
            && self.follow.is_none_or(|q| {
                q.valid()
                    && !q.required
                    && q.worth == 0
                    && q.income == 0
                    && q.stock == 0
                    && q.release == 0
                    && q.floor == 0
            })
    }
}

impl Item {
    /// Policy may share the incumbent's bid only if all other terms match.
    pub fn same_claim(self, other: Self) -> bool {
        self.required
            && self
                == Self {
                    worth: self.worth,
                    ..other
                }
    }
}

fn delivery_frame(request: Pick, item: Item) -> u32 {
    (request.start + item.duration).div_ceil(DATES[0]) * DATES[0]
}

impl Problem<'_> {
    /// A compulsory queue stays compulsory, including after the solver
    /// returns. An unrelated earlier claim always wins.
    pub(super) fn admits(&self, forced: Option<usize>, number: usize) -> bool {
        forced.is_none_or(|n| {
            n == number
                || self.ledger.terms == Terms::Forecast
                    && self
                        .paths
                        .iter()
                        .any(|p| p.root == number && p.replaces == Some(n))
        })
    }

    /// The privilege to fill an urgent slot lasts only as long as that
    /// intervention earns the forecast. Its fallback has exactly the same
    /// bill and intrinsic value, so changing the index preserves the state.
    pub(super) fn confirm(&self, s: &mut State) -> Option<Delivery> {
        let mut result = self.delivery(s);
        if !self.paths.iter().any(|p| p.replaces.is_some()) {
            return result;
        }
        let mut reverted = false;
        for &lane in &self.order {
            let Some(pick) = &mut s.action[lane] else {
                continue;
            };
            if let Some(old) = self.forced(lane)
                && old != pick.number
                && !result.is_some_and(|d| {
                    let bid = self.paths[d.path];
                    bid.root == pick.number && bid.replaces == Some(old)
                })
            {
                pick.number = old;
                reverted = true;
            }
        }
        if reverted {
            result = self.delivery(s)
        }
        result
    }

    /// Permission to start a job despite a cash stall does not establish its
    /// delivery time. Check the quote alone without changing that permission.
    fn funded(&self, orders: &State, start: u32, end: u32, extra: Option<(Item, &State)>) -> bool {
        let quoted = extra.map_or(orders, |(_, after)| after);
        let protected = |date| {
            if extra.is_none() {
                return 0;
            }
            let mut held = orders.reserve;
            if held < i64::from(self.ledger.reserve) && date <= START[START.len() - 1] {
                // A deferred purchase cannot release its reserve retroactively.
                held = i64::from(self.ledger.reserve);
                for k in orders.action.iter().flatten().filter(|k| k.start < date) {
                    held -= i64::from(self.items[k.number].release);
                }
            }
            held.max(i64::from(orders.floor))
        };
        let mut last = 0;
        let mut income = 0;
        for (i, date) in DATES.into_iter().enumerate() {
            let mut cash = quoted.balance[i];
            if date <= end {
                // New harvest estimates within this interval may arrive after
                // a payment. Only the previous sample can fund it for sure.
                cash -= orders.deposits[i] - income;
                income = orders.deposits[i];
                last = i;
            } else if extra.is_none() {
                break;
            }
            if date > start && cash < protected(date) {
                return false;
            }
        }
        // Delivery can fall between two samples. Charge the intervening
        // stages on all active lanes before using the next sample's cash.
        let prev = DATES[last];
        if prev == end {
            return true;
        }
        let due = |q: Item, at| q.paid(end.saturating_sub(at)) - q.paid(prev.saturating_sub(at));
        let mut cash = quoted.balance[last];
        for k in orders.action.iter().flatten() {
            cash -= due(self.items[k.number], k.start);
        }
        if let Some((q, _)) = extra {
            cash -= due(q, start);
        }
        cash >= protected(end)
    }

    /// One threat is credited once. A second unit in the same queue starts
    /// after the first finishes. With a different producer, an independent
    /// purchase in that lane can delay or displace a follow-up.
    pub(super) fn delivery(&self, s: &State) -> Option<Delivery> {
        if self.paths.is_empty() || self.ledger.terms != Terms::Forecast {
            return None;
        }
        let mut best = None;
        for (path, p) in self.paths.iter().enumerate() {
            let root = self.items[p.root];
            let Some(first) = s.action[root.lane].filter(|pick| pick.number == p.root) else {
                continue;
            };
            let mut end = delivery_frame(first, root);
            if end + p.lag >= HORIZON || !self.funded(s, first.start, end, None) {
                continue;
            }
            let mut next_start = None;
            if let Some(q) = p.follow {
                if let Some(other) = s.action[q.lane]
                    && other != first
                {
                    let free = delivery_frame(other, self.items[other.number]);
                    if free >= HORIZON || !self.funded(s, other.start, free, None) {
                        continue;
                    }
                    end = end.max(free);
                }
                let start = end;
                // The transient index is never exposed as an executable pick.
                let pick = Pick {
                    number: p.root,
                    start,
                };
                end = delivery_frame(pick, q);
                if end + p.lag >= HORIZON {
                    continue;
                }
                let Some(after) = s.add(self.ledger, pick, q) else {
                    continue;
                };
                if !self.funded(s, start, end, Some((q, &after))) {
                    continue;
                }
                next_start = Some(start);
            }
            let effective = end + p.lag;
            let value = i64::from(HORIZON.saturating_sub(effective)) * i64::from(p.value)
                / i64::from(HORIZON);
            if value > 0
                && best.is_none_or(|d: Delivery| {
                    (d.value, std::cmp::Reverse(d.effective))
                        < (value, std::cmp::Reverse(effective))
                })
            {
                best = Some(Delivery {
                    path,
                    next_start,
                    effective,
                    value,
                });
            }
        }
        best
    }
}
