//! A short local reserve can hide a second viable harvest circuit.
//! Compare both fleets against the same remaining ore, routes and docks.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct Circuit {
    pub site: Cell,
    pub period: i32,
    pub payload: i32,
    pub stock: i64,
}

impl Circuit {
    fn receipts(self, f: Fleet, bid: Option<Offer>, end: i32) -> i64 {
        if f.period <= 0
            || f.service <= 0
            || f.payload <= 0
            || self.period <= 0
            || self.payload <= 0
        {
            return 0;
        }
        let time = bid.map_or(0, |o| end.saturating_sub(o.ready).max(0));
        let space = i64::from(end.max(0) / f.service) * f.docks as i64
            + if bid.is_some_and(|o| o.depot) {
                i64::from(time / f.service)
            } else {
                0
            };
        let mut best = 0;
        // A truck has one assignment for the horizon, with the gift or
        // new worker arriving only after production and deployment.
        for remote in 0..=f.workers {
            for farther in [false, true]
                .into_iter()
                .take(1 + usize::from(bid.is_some()))
            {
                let near = i64::from(end / f.period) * (f.workers - remote) as i64
                    + if farther {
                        0
                    } else {
                        i64::from(time / f.period)
                    };
                let far = i64::from(end / self.period) * remote as i64
                    + if farther {
                        i64::from(time / self.period)
                    } else {
                        0
                    };
                let local = near.min(f.stock / i64::from(f.payload)).min(space).max(0);
                let extra = far
                    .min(self.stock / i64::from(self.payload))
                    .min(space - local)
                    .max(0);
                best = best.max(local * i64::from(f.payload) + extra * i64::from(self.payload));
            }
        }
        best
    }

    pub(super) fn marginal(self, f: Fleet, mut bid: Offer) -> Option<Offer> {
        if f.workers >= f.target
            || f.workers >= 10
            || f.workers == 0
            || f.docks == 0
            || !(1..=1_000_000).contains(&bid.price)
            || !(1..=WINDOWS[2]).contains(&bid.ready)
            || self.stock < i64::from(bid.price)
        {
            return None;
        }
        bid.margin = WINDOWS.map(|end| {
            self.receipts(f, Some(bid), end) - self.receipts(f, None, end) - i64::from(bid.price)
        });
        let [early, middle, late] = bid.margin;
        let gain = (early + 2 * middle + 2 * late) / 5;
        if gain <= 0 || late <= 0 {
            return None;
        }
        bid.value = gain.min(4500) as i32;
        Some(bid)
    }
}

fn primary_distance(start: Cell, pad: Cell, site: Cell, travel: u32) -> Option<i32> {
    let direct = cells(pad, site);
    // Preserve the extra cost for terrain and detours estimated from spawn.
    let overhead = i32::try_from(travel.div_ceil(10))
        .ok()?
        .saturating_sub(cells(start, site))
        .max(0);
    let length = direct.saturating_add(overhead);
    ((21..=45).contains(&direct) && length <= 45 && travel > 0).then_some(length)
}

impl Investment {
    pub(super) fn primary_circuit(
        &self,
        t: &Turn,
        a: &Activity,
        i: usize,
        docks: usize,
    ) -> Option<Circuit> {
        if !t.policy.knobs.on("long-haul")
            || !t.policy.knobs.on("expansion")
            || i >= 2
            || docks != 1
            || !(1..=2).contains(&self.active)
            || !t.map.has_terrain()
            || t.intel.directive.operation.recall
        {
            return None;
        }
        let pad = dock(*t.w.bases.iter().find(|b| b.code == REFINERY[i])?);
        // The cached route starts at the original base. Do not price a remote
        // expansion or a captured refinery on the basis of that route.
        let start = *t.map.atlas.starts.iter().min_by_key(|p| p.d(pad))?;
        if start.d(pad) > 12 * 12 || start.d(t.w.home) > 12 * 12 {
            return None;
        }
        a.outlook
            .hauls
            .iter()
            .filter_map(|h| {
                let site = h.site;
                let distance = primary_distance(start, pad, site, h.travel)?;
                if self.safety.unsafe_field(site)
                    || danger(t, site) > 0
                    || t.intel.knowledge.hazards.iter().any(|h| h.contains(site))
                    || !t.intel.directive.operation.connected(pad, site)
                    || t.intel.knowledge.avoid(pad, site)
                    || !self
                        .reserve
                        .live
                        .iter()
                        .any(|f| f.pos == site && f.cells >= 4)
                {
                    return None;
                }
                let (capacity, period, _) = mine(t.book, i, distance)?;
                let payload = capacity.saturating_mul(h.price).clamp(0, 1_000_000);
                let stock = h.stock.min(a.outlook.claim);
                if payload <= 0 || period <= 0 || stock < 4 * i64::from(payload) {
                    return None;
                }
                Some(Circuit {
                    site,
                    period,
                    payload,
                    stock,
                })
            })
            .max_by_key(|c| {
                (
                    i64::from(c.payload) * 1000 / i64::from(c.period),
                    c.stock,
                    std::cmp::Reverse(c.site),
                )
            })
    }
    pub(super) fn next_circuit(
        &self,
        t: &Turn,
        a: &Activity,
        i: usize,
        f: Fleet,
    ) -> Option<Circuit> {
        if !t.policy.knobs.on("mining-range")
            || !t.policy.knobs.on("expansion")
            || i >= 2
            || f.docks < 2
            || f.workers < 3
            || f.workers >= 8
            || !a.outlook.rich
            || a.outlook.claim <= f.stock
            || !t.map.has_terrain()
            || t.intel.directive.operation.recall
            || t.w.count(TANK) < 4
        {
            return None;
        }
        let op = &t.intel.directive.operation;
        self.reserve
            .live
            .iter()
            .take(64)
            .filter_map(|field| {
                let site = field.pos;
                if field.cells < 12
                    || self.safety.unsafe_field(site)
                    || danger(t, site) > 0
                    || t.intel.knowledge.hazards.iter().any(|h| h.contains(site))
                {
                    return None;
                }
                let (distance, pad) =
                    t.w.bases
                        .iter()
                        .filter(|b| b.code == REFINERY[i])
                        .map(|&b| (cells(dock(b), site), dock(b)))
                        .min()?;
                if !(21..=45).contains(&distance)
                    || !op.connected(pad, site)
                    || t.intel.knowledge.avoid(pad, site)
                {
                    return None;
                }
                let secured = op
                    .ownership(site)
                    .is_some_and(|(ours, risk)| ours && risk <= 0);
                let share = t
                    .intel
                    .directive
                    .position
                    .ratings
                    .get(&site)
                    .map_or(0, |r| i64::from(r.rating.share))
                    .clamp(0, 100);
                if !secured && share < 55 {
                    return None;
                }
                let (ore, gems) = volume(&t.map.atlas, *field);
                let value = ore * i64::from(t.book.ore) + gems * i64::from(t.book.gems);
                let stock = (value * share.max(if secured { 60 } else { 0 }) / 100)
                    .min(a.outlook.claim - f.stock);
                let (load, period, _) = mine(t.book, i, distance)?;
                let payload =
                    (i64::from(load) * value / (ore + gems).max(1)).clamp(0, 1_000_000) as i32;
                if period <= 0 || payload <= 0 || stock < i64::from(payload) * 3 {
                    return None;
                }
                Some(Circuit {
                    site,
                    payload,
                    period,
                    stock,
                })
            })
            .max_by_key(|c| {
                (
                    i64::from(c.payload) * 1000 / i64::from(c.period),
                    c.stock,
                    std::cmp::Reverse(c.site),
                )
            })
    }
}
