//! Compare a mine's first deposits to retaining the cash for a combat unit.
//! The finite stock belongs to the district, even with two unloading lanes.
use super::*;
use crate::{production::Production, rules::Book};
use serde_json::json;

mod circuit;

const WINDOWS: [i32; 3] = [2400, 4800, 7200];

#[derive(Clone, Copy, Debug)]
struct Fleet {
    workers: usize,
    docks: usize,
    target: usize,
    stock: i64,
    period: i32,
    payload: i32,
    service: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Offer {
    pub code: &'static str,
    price: i32,
    ready: i32,
    period: i32,
    depot: bool,
    value: i32,
    margin: [i64; 3],
}
impl Fleet {
    // Existing miners keep working through construction. Use the same
    // finite stock in all counterfactuals. Only completed trips pay.
    fn income(self, expansion: Option<Offer>, end: i32) -> i64 {
        self.receipts(expansion.as_slice(), end)
    }
    fn receipts(self, expansions: &[Offer], end: i32) -> i64 {
        if self.period <= 0 || self.service <= 0 || self.docks == 0 || self.payload <= 0 {
            return 0;
        }
        let trips = |t: i32, period: i32| i64::from(t.max(0) / period.max(1));
        let mut loads = trips(end, self.period) * self.workers as i64;
        let mut unloads = trips(end, self.service) * self.docks as i64;
        for o in expansions {
            let time = end.saturating_sub(o.ready);
            loads += trips(time, o.period);
            if o.depot
                || o.code
                    == crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri).worker
            {
                unloads += trips(time, self.service);
            }
        }
        (loads.min(unloads) * i64::from(self.payload)).min(self.stock.max(0))
    }
    /// A second mine is a distinct investment only if it has a different
    /// production queue and its extra completed loads pay for that queue.
    /// Cash is reserved up front for both purchases plus one replacement.
    fn companion(
        self,
        first: Offer,
        mut other: Offer,
        available: i32,
        replacement: i32,
    ) -> Option<Offer> {
        let yuri = crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri);
        let pair = (first.code, other.code);
        if !(pair == (yuri.refinery, yuri.worker) || pair == (yuri.worker, yuri.refinery))
            || first.depot == other.depot
            || self.target < self.workers + 2
            || replacement <= 0
            || i64::from(available)
                < i64::from(first.price) + i64::from(other.price) + i64::from(replacement)
        {
            return None;
        }
        self.price(first)?;
        self.price(other)?;
        other.margin = WINDOWS.map(|end| {
            self.receipts(&[first, other], end)
                - self.income(Some(first), end)
                - i64::from(other.price)
        });
        let [early, middle, late] = other.margin;
        let gain = (early + 2 * middle + 2 * late) / 5;
        if gain <= 0 || late <= 0 {
            return None;
        }
        other.value = gain.min(4500) as i32;
        Some(other)
    }
    fn price(self, bid: Offer) -> Option<Offer> {
        self.quote(bid, WINDOWS)
    }

    /// Compare the same observation dates with and without the purchase.
    /// On a long first route include at least two complete round trips for
    /// the incumbent before the first cut, up to four minutes overall.
    fn long_dates(self) -> [i32; 3] {
        [2, 3, 4].map(|k| {
            self.period
                .saturating_mul(k)
                .clamp(WINDOWS[(k - 2) as usize], 2700 * k)
        })
    }

    fn quote(self, mut bid: Offer, dates: [i32; 3]) -> Option<Offer> {
        if self.workers >= self.target
            || self.workers >= 10
            || self.workers == 0
            || !(1..=1_000_000).contains(&bid.price)
            || !(1..=WINDOWS[2]).contains(&bid.ready)
            || bid.period <= 0
            || self.stock < i64::from(bid.price)
        {
            return None;
        }
        bid.margin =
            dates.map(|f| self.income(Some(bid), f) - self.income(None, f) - i64::from(bid.price));
        // A deposit can buy an earlier combat unit even if the field
        // eventually empties either way. Penalize a negative end balance.
        let [early, middle, late] = bid.margin;
        let net = (early + middle * 2 + late * 2) / 5;
        if net <= 0 || middle <= 0 && late <= 0 {
            return None;
        }
        bid.value = net.min(4500) as i32;
        Some(bid)
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub(super) struct Budget {
    candidates: [Option<Offer>; 2],
    chosen: Option<Offer>,
    companion: Option<Offer>,
    fleet: Option<Fleet>,
    second: Option<circuit::Circuit>,
    primary: Option<Cell>,
    headroom: i32,
}
impl Budget {
    pub(super) fn diagnostic(self) -> Option<serde_json::Value> {
        let f = self.fleet?;
        Some(
            json!({"workers":f.workers,"goal":f.target,"docks":f.docks,"period":f.period,
            "stock":f.stock,"payload":f.payload,"longHaul":self.primary.map(|p|[p.0,p.1]),
            "second":self.second.map(|c|json!({"site":[c.site.0,c.site.1],"period":c.period,"stock":c.stock,"payload":c.payload})),"headroom":self.headroom,"windows":if self.primary.is_some(){f.long_dates()}else{WINDOWS},
            "selection":self.chosen.map(|o|o.code),
            "companion":self.companion.map(|o|json!({"code":o.code,"value":o.value,"incremental":o.margin})),
            "candidates":self.candidates.into_iter().flatten().map(|o|json!({"code":o.code,"price":o.price,"ready":o.ready,
            "period":o.period,"delta":o.margin,"value":o.value})).collect::<Vec<_>>()}),
        )
    }
}

fn horizon(period: i32, payload: i32, active: usize, stock: i64, ceiling: usize) -> usize {
    if period <= 0 || payload <= 0 || stock <= 0 || ceiling == 0 {
        return active;
    }
    let loads = stock / i64::from(payload);
    let useful = (loads / i64::from((3600 / period).max(2))).clamp(0, 10) as usize;
    useful.min(ceiling).max(active)
}

pub(super) fn truck_cycle(capacity: i32, gather: i32, road: i32, warp: bool) -> i32 {
    let load = capacity.clamp(1, 100) * gather.clamp(1, 901);
    let outbound = road.clamp(0, 5000);
    let inbound = if warp { outbound.min(96) } else { outbound };
    load + outbound + inbound + 96
}

fn mine(book: &Book, index: usize, distance: i32) -> Option<(i32, i32, i32)> {
    let worker = MINER[index];
    if index == 2 {
        // One deployed mobile refinery is one income source. Its workers
        // are neither another fleet nor ordinary trucks returning to a pad.
        let (payload, cycle) = book.mine_cycle(distance)?;
        return Some((payload, cycle, cycle));
    }
    let s = book.get(worker, "vehicle", 0, None);
    if s.speed <= 0 || s.storage <= 0 || !book.deposits_at(worker, REFINERY[index]) {
        return None;
    }
    let period = truck_cycle(
        s.storage,
        book.gather,
        distance.clamp(2, 45) * 256 / s.speed,
        book.teleporter(worker),
    );
    Some((s.storage.clamp(1, 100), period, 96))
}

impl Investment {
    pub fn income_order(&self) -> Option<&'static str> {
        self.growth.chosen.map(|o| o.code)
    }
    pub fn second_income_order(&self) -> Option<&'static str> {
        self.growth.companion.map(|o| o.code)
    }
    pub fn income_value(&self, code: &str) -> i32 {
        [self.growth.chosen, self.growth.companion]
            .into_iter()
            .flatten()
            .find(|o| o.code == code)
            .map_or(0, |o| o.value)
    }

    pub(super) fn review_income(&mut self, t: &Turn, a: &mut Activity, p: &Production) {
        self.growth = Budget::default();
        let w = t.w;
        if ![
            "economy",
            "map-budget",
            "income-search",
            "production-search",
        ]
        .iter()
        .all(|k| t.policy.knobs.on(k))
            || !a.outlook.known
            || a.outlook.local <= 0 && a.outlook.hauls.is_empty()
            || t.book.ore <= 0
            || self.active == 0
            || self.imminent
            || self.selling
            || self.transfer.is_some()
            || self.recovering().is_some()
            || self.capital() > 0
            || w.count(TANK) < 2
            || a.rear_alarm.is_some()
            || w.surplus.is_none_or(|q| q < 0)
            || w.cash.is_none()
            || t.intel.directive.trade.active()
            || w.bases.len() > 256
            || w.units.len() > 512
            || self.reserve.live.is_empty()
        {
            return;
        }
        let Some(i) = (0..3).find(|&i| {
            w.count(&[YARD[i]]) > 0 && w.count(&[FACTORY[i]]) > 0 && w.count(&[REFINERY[i]]) > 0
        }) else {
            return;
        };
        let worker = MINER[i];
        let depot = REFINERY[i];
        let docks = w.count(&[depot]);
        let independent = i == 2 && self.mines.enabled;
        if independent && (self.mines.ready > 0 || t.book.mines.work_radius == 0) {
            return;
        }
        let per = t.book.harvesters_per_refinery[i];
        if per == 0
            || self.active >= 10
            || list(w.view, "production").iter().any(|q| {
                let item = text(q, "type");
                t.book.has_role(item, Role::Miner) || t.book.kind(item) == Kind::Refinery
            })
        {
            return;
        }
        let close = self
            .reserve
            .live
            .iter()
            .filter_map(|f| {
                let d = w
                    .bases
                    .iter()
                    .filter(|b| b.code == depot)
                    .map(|b| cells(dock(*b), f.pos))
                    .min()?;
                if d > 20
                    || independent && d > t.book.mines.work_radius
                    || f.cells < 4
                    || danger(t, f.pos) > 0
                {
                    return None;
                }
                let (ore, gems) = volume(&t.map.atlas, *f);
                Some((
                    d,
                    ore * i64::from(t.book.ore) + gems * i64::from(t.book.gems),
                    ore + gems,
                ))
            })
            .reduce(|(x, a, n), (y, b, m)| (x.min(y), a.saturating_add(b), n + m));
        // The nearest meaningful patch can be beyond the local radius even
        // for the first refinery. Never charge its ore to a second route.
        let (primary, period, service, payload, stock) = if let Some((distance, local, bales)) =
            close
            && a.outlook.local > 0
        {
            let Some((load, period, service)) = mine(t.book, i, distance) else {
                return;
            };
            let payload = if independent {
                self.mines
                    .cycle
                    .map(|x| x.0)
                    .unwrap_or_else(|| load.saturating_mul(t.book.ore))
            } else {
                load.saturating_mul((local / bales.max(1)) as i32)
            }
            .clamp(1, 1_000_000);
            let stock = local.min(a.outlook.local).min(a.outlook.claim).max(0);
            (None, period, service, payload, stock)
        } else if let Some(c) = self.primary_circuit(t, a, i, docks) {
            (Some(c.site), c.period, 96, c.payload, c.stock)
        } else {
            return;
        };
        let cap =
            (if a.outlook.rich { 8 } else { 5 }).min(if i == 2 { 5 } else { per * (docks + 1) });
        let target = horizon(period, payload, self.active, stock, cap);
        let fleet = Fleet {
            workers: if independent {
                docks
            } else {
                self.active.saturating_sub(self.mines.installed)
            },
            docks,
            target,
            stock,
            period,
            payload,
            service,
        };
        let second = if primary.is_some() {
            None
        } else {
            self.next_circuit(t, a, i, fleet)
        };
        let target = if second.is_some() {
            target.max(cap)
        } else {
            target
        };
        let headroom = p.forecast(t, 384).free.min(w.cash.unwrap_or(0));
        self.growth = Budget {
            fleet: Some(Fleet { target, ..fleet }),
            second,
            primary,
            headroom,
            candidates: [None; 2],
            chosen: None,
            companion: None,
        };
        if target <= self.active || headroom < 350 {
            return;
        }
        let mut best: Option<(i32, Offer)> = None;
        for (code, category, refine) in [(depot, "building", true), (worker, "vehicle", false)] {
            if !p.can_request(category)
                || !w.offers.iter().any(|a| {
                    a["kind"] == "produce" && a["type"] == code && a["category"] == category
                })
                || refine && (docks >= 5 || i != 2 && t.book.free_unit(depot) != Some(worker))
                || !refine && !independent && (i == 2 || self.active >= docks * per)
                || refine && w.surplus.unwrap_or(0) + t.book.get(code, category, 0, None).power < 0
            {
                continue;
            }
            let Some(price) = p.quote(t, code, category) else {
                continue;
            };
            let (_, period) = p.billing(t, code, category);
            if period == 0 {
                continue;
            }
            let ready = (period.min(255) * 54) as i32
                + if refine {
                    t.book.builds.clamp(0, 3000) + 48
                } else if independent {
                    let Some(delay) = self.mobile_delay(t) else {
                        continue;
                    };
                    delay
                } else {
                    128
                };
            let bid = Offer {
                code,
                price,
                ready,
                period: fleet.period,
                depot: refine,
                ..Default::default()
            };
            let Some(offer) = second.map_or_else(
                || {
                    if primary.is_some() {
                        fleet.quote(bid, fleet.long_dates())
                    } else {
                        fleet.price(bid)
                    }
                },
                |c| c.marginal(Fleet { target, ..fleet }, bid),
            ) else {
                continue;
            };
            self.growth.candidates[usize::from(refine)] = Some(offer);
            let required = (price.clamp(1, 1_000_000) * 384 / ready.max(384)).max(350);
            if headroom < required {
                continue;
            }
            // A refinery leaves the vehicle queue free. Its gift is already
            // counted in the deposit projection and is never credited twice.
            let spare = if refine && i != 2 && docks * per <= self.active + 1 {
                a.outlook.unit_price.clamp(0, 1600)
            } else {
                0
            };
            let score = offer.value + spare;
            if best.is_none_or(|(old, _)| score > old) {
                best = Some((score, offer));
            }
        }
        if let Some((_, bid)) = best {
            self.growth.chosen = Some(bid);
            if independent
                && t.policy.knobs.on("slave-capacity")
                && primary.is_none()
                && second.is_none()
                && self.mines.installed == docks
                && self.active == docks
                && w.count(TANK) >= 4
                && !t.intel.directive.operation.recall
                && let Some(other) = self.growth.candidates[usize::from(!bid.depot)]
                && let Some(extra) = fleet.companion(bid, other, headroom, a.outlook.unit_price)
            {
                self.growth.companion = Some(extra);
                a.events.push("income_two_crews");
            }
            if primary.is_some() {
                a.events.push("income_long_haul");
            }
            if second.is_some() {
                a.events.push("income_second_field");
            }
            self.desired = self.desired.max(target);
            a.events.push(if bid.depot {
                "income_depot"
            } else {
                "income_worker"
            });
        }
    }
}

#[cfg(test)]
mod tests;
