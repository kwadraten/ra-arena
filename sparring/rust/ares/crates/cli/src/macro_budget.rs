//! A field budget is a planning prior. It cannot reveal who has mined in
//! the dark. New growth and recurring income do not enter the authored stock.
use crate::campaign::Country;
use crate::{
    atlas::Field,
    combat::Turn,
    economy::{FACTORY, MINER, REFINERY},
    investment::Investment,
    navigation::corridors::distances,
    production::{Production, period_for},
    rules::Kind,
    world::*,
};
use serde_json::{Value, json};
use std::cmp::Reverse;

#[derive(Clone, Debug)]
struct Region {
    field: Field,
    bales: (i32, i32),
    ours: Option<u32>,
    other: Option<u32>,
    known: bool,
}
impl Region {
    fn credits(&self, ore: i32, gems: i32) -> i64 {
        i64::from(ore) * i64::from(self.bales.0) + i64::from(gems) * i64::from(self.bales.1)
    }
    fn share(&self) -> i64 {
        match (self.ours, self.other) {
            (None, _) => 0,
            (Some(_), None) => 100,
            (Some(a), Some(b)) => {
                let lead = i64::from(b) - i64::from(a);
                // From even access to a clear travel advantage over 25 cells.
                (50 + lead / 6).clamp(5, 95)
            }
        }
    }
}
#[derive(Default)]
pub struct Ledger {
    regions: Vec<Region>,
    prepared: bool,
}
/// A truck route from the authored start. Distances use tenths of a
/// terrain-weighted cell, and stock is the estimated share still accessible.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Haul {
    pub site: Cell,
    pub travel: u32,
    pub stock: i64,
    pub price: i32,
}

#[derive(Default, Clone, Debug)]
pub struct Outlook {
    pub(crate) hauls: Vec<Haul>,
    pub authored: i64,
    pub reachable: i64,
    pub claim: i64,
    pub frontier: Option<Cell>,
    pub support: Option<Cell>,
    pub blockade: Option<Cell>,
    pub workers: usize,
    pub replacement: i32,
    pub army_target: usize,
    pub rich: bool,
    pub known: bool,
    unit: &'static str,
    pub(crate) unit_price: i32,
    reserve: i64,
    purchase_limit: i64,
    pub(crate) queue_limit: i64,
    produced: i64,
    pub(crate) income: i64,
    pub(crate) oils: i64,
    pub(crate) local: i64,
    estimated: bool,
    active: usize,
}
impl Outlook {
    pub fn diagnostic(&self) -> Value {
        let coords = |x: Option<Cell>| x.map(|p| [p.0, p.1]);
        json!({"authored":self.authored,"reachable":self.reachable,"claimEstimate":self.claim,
        "densityKnown":self.known,"terrainApprox":self.estimated,"frontier":coords(self.frontier),
        "support":coords(self.support),"blockade":coords(self.blockade),"workers":self.workers,
        "active":self.active,"reference":self.unit,"price":self.unit_price,"reserve":self.reserve,
        "capacity3600":self.queue_limit,"stockUnits":self.purchase_limit,"income3600":self.income,
        "localEstimate":self.local,"oil3600":self.oils,"affordable3600":self.produced,"replacement":self.replacement,"group":self.army_target})
    }
}

const HORIZON: i64 = 3600;
fn family(t: &Turn) -> usize {
    use Country::*;
    if let Some(n) = t
        .book
        .codes_of_kind(Kind::ConYard)
        .iter()
        .position(|k| t.w.count(&[k.as_str()]) > 0)
        && n < 3
    {
        return n;
    }
    match t.intel.directive.country {
        America | Korea | Germany | France | Britain => 0,
        Yuri => 2,
        _ => 1,
    }
}

impl Ledger {
    fn prepare(&mut self, t: &Turn) {
        if self.prepared {
            return;
        }
        self.prepared = true;
        let g = t.map;
        if g.atlas.fields.is_empty() {
            return;
        }
        let home = g
            .atlas
            .starts
            .iter()
            .min_by_key(|p| p.d(t.w.home))
            .copied()
            .unwrap_or(t.w.home);
        let opponents = g
            .atlas
            .starts
            .iter()
            .copied()
            .filter(|p| *p != home)
            .collect::<Vec<_>>();
        let positions = g.atlas.fields.iter().map(|f| f.pos).collect::<Vec<_>>();
        let ours = distances(g, &[home], &positions);
        let rival = distances(g, &opponents, &positions);
        for (i, &field) in g.atlas.fields.iter().enumerate() {
            let density = g.atlas.bales(field.pos);
            let bales = density.unwrap_or(((field.cells - field.gems) * 6, field.gems * 6));
            self.regions.push(Region {
                field,
                bales,
                ours: ours[i],
                other: rival[i],
                known: density.is_some(),
            });
        }
    }
    pub fn estimate(&mut self, t: &Turn, market: &Investment, production: &Production) -> Outlook {
        self.prepare(t);
        let w = t.w;
        let mut o = Outlook {
            estimated: !t.map.has_terrain(),
            known: !self.regions.is_empty(),
            ..Default::default()
        };
        if self.regions.is_empty() {
            return o;
        }
        let mut frontier = vec![];
        let mut support = vec![];
        let mut enemy = vec![];
        let mut local = 0;
        let mut docks = Vec::new();
        for b in &w.bases {
            if t.book.kind(b.code) == Kind::Refinery {
                docks.push(b.pos)
            }
            if t.book.kind(b.code) == Kind::Oil {
                let stats = t.book.profile(*b);
                if stats.frequency > 0 {
                    o.oils += i64::from(stats.income) * HORIZON / i64::from(stats.frequency);
                }
            }
        }
        for r in &self.regions {
            let f = r.field;
            let amount = r.credits(t.book.ore, t.book.gems);
            o.known &= r.known;
            o.authored += amount;
            let Some(d) = r.ours else { continue };
            o.reachable += amount;
            let left = market
                .remaining(f.pos)
                .map_or(f.cells, |v| v.0.clamp(0, f.cells));
            let funds = amount * i64::from(left) / i64::from(f.cells);
            if funds == 0 {
                continue;
            }
            let held = docks.iter().any(|p| p.d(f.pos) <= 256);
            let direction = &t.intel.directive.position;
            let estimate = direction
                .ratings
                .get(&f.pos)
                .map_or_else(|| r.share(), |s| i64::from(s.rating.share));
            let share = if held { estimate.max(75) } else { estimate };
            o.claim += funds * share / 100;
            if t.policy.knobs.on("long-haul")
                && !o.estimated
                && market.active <= 2
                && r.known
                && left >= 4
                && share >= 55
                && d <= 450
                && o.hauls.len() < 64
            {
                let bales = (i64::from(r.bales.0) + i64::from(r.bales.1)).max(1);
                o.hauls.push(Haul {
                    site: f.pos,
                    travel: d,
                    stock: funds * share.min(100) / 100,
                    price: (amount / bales).clamp(0, 10000) as i32,
                });
            }
            if held || d <= 175 {
                local += funds
            }
            let distance = i64::from(d);
            let value = funds.min(150000);
            if !held && share >= 56 {
                support.push((
                    Reverse(direction.expansion(f.pos, value * share / (distance + 100))),
                    f.pos,
                ));
            }
            if (22..=78).contains(&share) && !held {
                frontier.push((
                    Reverse(
                        direction
                            .control(f.pos, value * (100 - (50 - share).abs()) / (distance + 240)),
                    ),
                    f.pos,
                ));
            }
            if share <= 45
                && let Some(other) = r.other
                && other > 115
            {
                enemy.push((
                    Reverse(direction.control(f.pos, value * 100 / (i64::from(other) + 150))),
                    f.pos,
                ));
            }
        }
        o.local = local.min(o.claim);
        let richest = |v: Vec<(Reverse<i64>, Cell)>| v.into_iter().min().map(|(_, p)| p);
        o.support = richest(support);
        o.frontier = richest(frontier);
        o.blockade = richest(enemy);
        let i = family(t);
        o.unit = crate::knowledge::FACTION_TANKS[i];
        let sample = t.book.get(o.unit, "vehicle", 0, None);
        let miner = t.book.get(MINER[i], "vehicle", 0, None);
        if !sample.cost_known || sample.price <= 0 {
            return o;
        }
        o.unit_price = sample.price;
        let price = i64::from(sample.price);
        // A replacement equivalent is a scale for planning. A factory does
        // not instantly convert an entire field into a real army.
        let cash = i64::from(w.cash.unwrap_or(0).max(0));
        let active = market.active.max(w.count(&MINER[..2]));
        o.active = active;
        o.rich = o.claim >= price * 60;
        let cap = if o.rich { 6 } else { 4 };
        let cash_load = i64::from(miner.storage.max(1)) * i64::from(t.book.ore.max(1));
        let travel = if i == 0 { 8 * 256 } else { 16 * 256 } / miner.speed.max(1);
        let cycle = i64::from(miner.storage.clamp(1, 100)) * i64::from(t.book.gather)
            + i64::from(travel)
            + 48;
        let independent = if i == 2 { market.slave_budget(t) } else { None };
        let per_car = independent
            .map_or(HORIZON * cash_load / cycle.max(1), |(_, yield_per_mine)| {
                yield_per_mine
            })
            .max(1);
        let factories = w.count_codes(t.book.codes_of_kind(Kind::Factory));
        let installed = num(&w.view["economy"], "powerOutput").unwrap_or(0).max(0);
        let drain = num(&w.view["economy"], "powerDrain").unwrap_or(0).max(0);
        let period = i64::from(period_for(
            t.book,
            sample,
            factories.max(1),
            (installed, drain),
        ))
        .max(1)
            * 54;
        let useful = (local / per_car).min(cap).max(i64::from(o.claim > 0));
        let required =
            ((HORIZON * price / period + HORIZON / 2 + per_car - 1) / per_car).clamp(1, cap);
        o.workers = useful
            .min(required)
            .max(if o.rich && local > per_car * 3 { 3 } else { 0 }) as usize;
        let mut setup = 0i64;
        for (kind, k) in [
            (Kind::Refinery, REFINERY[i]),
            (Kind::Factory, FACTORY[i]),
            (Kind::Barracks, crate::economy::BARRACKS[i]),
            (Kind::Power, crate::knowledge::POWER_CODES[i]),
        ] {
            if w.count_codes(t.book.codes_of_kind(kind)) > 0
                || k == crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri).refinery
                    && market.procurement_sites(t) > 0
            {
                continue;
            }
            let s = t.book.get(k, "building", 0, None);
            if !s.cost_known {
                continue;
            }
            o.reserve += i64::from(s.price.max(0));
            setup += i64::from(period_for(t.book, s, 1, (1, 0))) * 54 + i64::from(t.book.builds);
        }
        if factories > 0 {
            setup = 0
        }
        let forecast = production.forecast(t, 384);
        o.reserve += i64::from(forecast.committed.max(0)) + price;
        let planned = if active == 0 && docks.is_empty() {
            1
        } else {
            active
        };
        let rate = per_car
            * independent.map_or_else(
                || (planned as i64).min(docks.len().max(1) as i64 * 3),
                |(deployed, _)| deployed as i64,
            );
        let estimate = rate * (HORIZON - setup / 2).max(0) / HORIZON;
        let recent = i64::from(forecast.income.max(0)) * HORIZON / 384;
        let realizable = if recent > 0 && w.frame > 2400 {
            (2 * estimate + recent.min(estimate * 2)) / 3
        } else {
            estimate
        };
        o.income = realizable.min(local).min(o.claim) + o.oils;
        o.purchase_limit = (cash + o.claim - o.reserve).max(0) / price;
        o.queue_limit = (HORIZON - setup).max(0) / period;
        o.produced = ((cash + o.income - o.reserve).max(0) / price).min(o.queue_limit);
        o.replacement = (period.max(price * HORIZON / o.income.max(1)).min(50000)) as i32;
        o.army_target = (o.purchase_limit / 16).clamp(2, 8) as usize;
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn region(a: Option<u32>, b: Option<u32>) -> Region {
        Region {
            field: Field {
                pos: Cell(9, 10),
                cells: 4,
                gems: 1,
            },
            bales: (24, 8),
            known: true,
            ours: a,
            other: b,
        }
    }
    #[test]
    fn authored_value_distinguishes_mixed_density_and_rule_overrides() {
        assert_eq!(region(None, None).credits(25, 50), 1000);
        assert_eq!(region(None, None).credits(50, 10), 1280);
    }
    #[test]
    fn race_shares_and_inaccessible_cells() {
        assert_eq!(region(None, Some(20)).share(), 0);
        assert_eq!(region(Some(30), None).share(), 100);
        assert_eq!(region(Some(70), Some(70)).share(), 50);
        for d in 0..1000 {
            assert_eq!(
                region(Some(10), Some(d)).share() + region(Some(d), Some(10)).share(),
                100
            );
        }
    }
}
