//! One public queue per category. Rates describe installed capacity, whereas
//! tech access requires an actual current offer. See research/rules/CAPACITY.md.
use crate::{
    combat::Turn,
    production::{Production, period_for},
    rules::Kind,
    world::{list, num, text},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const HORIZON: i64 = 9750;
const WATCH: u32 = 384;

#[derive(Default, Debug)]
pub struct Advice {
    pub schedule: Option<Value>,
    pub extension: Option<String>,
    pub expand: Option<String>,
    pub strained: bool,
    // Per family [yard, barracks, factory, offered barracks/works/infantry/vehicle bits].
    lines: [[usize; 4]; 3],
    // Per lane [count, installed period, remove one, add one, demand per 1024f].
    clocks: [[i32; 5]; 3],
    products: [String; 3],
    // Lane x family. None if absent, 0 if no lane or missing direct requirement.
    after_loss: [[Option<u32>; 3]; 3],
    cash: [i32; 4],
    // Vehicle then infantry. No continuous demand assumption for buildings.
    output: [[i32; 2]; 2],
}
impl Advice {
    pub fn diagnostic(&self) -> Value {
        json!({"extension":self.extension,"expand":self.expand,"strained":self.strained,
            "lines":self.lines,"products":self.products,"clocks":self.clocks,
            "afterLoss":self.after_loss,"cash":self.cash,"output":self.output})
    }
}

// Escrow whole orders against a conservative linear income curve. The queue
// already running has its own debt deducted once and is not counted as new.
// Forecasting is at order boundaries; production::forecast handles the near-term
// stage-by-stage bills and phase uncertainty separately.
#[derive(Clone, Copy, Default)]
struct Flow {
    bank: i64,
    income: i64,
    first: i64,
    period: i64,
    price: i64,
}

impl Flow {
    fn count(self, setup: i64, opens: i64, accelerated: i64) -> i32 {
        if self.price <= 0 || self.period <= 0 || accelerated <= 0 {
            return 0;
        }
        let mut t = self.first;
        let mut n = 0;
        while t < HORIZON {
            let gap = setup + (n + 1) * self.price - self.bank;
            if gap > self.income {
                break;
            }
            if gap > 0 {
                t = t.max((gap * HORIZON + self.income - 1) / self.income);
            }
            // No retroactive acceleration of a head already in flight.
            t += 54 * if t >= opens { accelerated } else { self.period };
            if t > HORIZON {
                break;
            }
            n += 1;
            t += 16; // next public decision and resubmission
        }
        n as i32
    }
}

fn line_counts(turn: &Turn, offers: &BTreeSet<&str>) -> [[usize; 4]; 3] {
    // Catalog kind lists are sorted; the knowledge family order supplies INF/VEH.
    let yards = turn.book.codes_of_kind(Kind::ConYard);
    let barracks = turn.book.codes_of_kind(Kind::Barracks);
    let factories = turn.book.codes_of_kind(Kind::Factory);
    std::array::from_fn(|i| {
        let yard = yards.get(i).map_or("", String::as_str);
        let bar = barracks.get(i).map_or("", String::as_str);
        let fac = factories.get(i).map_or("", String::as_str);
        let fields = [
            bar,
            fac,
            crate::knowledge::code_set(crate::knowledge::CodeSet::BasicInfantry)[i],
            crate::knowledge::FACTION_TANKS[i],
        ];
        let bits = fields.iter().enumerate().fold(0, |v, (bit, code)| {
            v | (usize::from(offers.contains(code)) << bit)
        });
        [
            turn.w.count(&[yard]),
            turn.w.count(&[bar]),
            turn.w.count(&[fac]),
            bits,
        ]
    })
}

fn lane_count(t: &Turn, category: &str, kind: Kind) -> usize {
    t.w.bases
        .iter()
        .filter(|o| {
            if t.book.known(o.code) {
                t.book.profile(**o).factory == category
            } else {
                t.book.kind(o.code) == kind
            }
        })
        .count()
}

fn held(turn: &Turn, production: &Production, category: &str) -> (&'static str, i64) {
    let mut sample = "";
    let mut delay = 0;
    for q in list(turn.w.view, "production")
        .iter()
        .filter(|q| text(q, "category") == category)
    {
        let code = text(q, "type");
        if category == "infantry"
            && let Some(&name) =
                crate::knowledge::code_set(crate::knowledge::CodeSet::BasicInfantry)
                    .iter()
                    .find(|&&u| u == code)
        {
            sample = name;
        }
        let pct = num(q, "progress").unwrap_or(0).clamp(0, 100);
        let p = (54 * pct + 99) / 100;
        let extra = num(q, "queued").unwrap_or(0).clamp(0, 8192);
        let stages = 54 * extra + if q["state"] == "queued" { 0 } else { 54 - p };
        delay += i64::from(stages) * i64::from(production.period(turn, code, category, 0));
        if q["state"] != "queued" {
            delay += 16;
        }
    }
    (sample, delay)
}

fn new_price(t: &Turn, p: &Production, code: &str, category: &str) -> i32 {
    if !t.book.get(code, category, 0, None).cost_known {
        return 0;
    }
    // A 255-frame stage is the slowest allowed by the engine.
    p.reserve(t, code, category, 54 * 255)
        .saturating_sub(p.reserve(t, "", "", 54 * 255))
}

fn extension(t: &Turn, a: &Advice, reserve: i64, budget: i64, slack: i32) -> Option<String> {
    // At least one works already exists. A captured plant can outlive its
    // original yard. A remaining foreign yard can therefore still add a line.
    let funds = budget - reserve;
    let factories = t.book.codes_of_kind(Kind::Factory);
    let barracks_codes = t.book.codes_of_kind(Kind::Barracks);
    let mut best = None;
    for (i, [yard, infantry, works, bits]) in a.lines.iter().copied().enumerate() {
        if yard == 0 || works != 0 || bits & 8 != 0 {
            continue;
        }
        let direct = bits & 2 != 0;
        let next = if direct {
            factories.get(i).map(String::as_str)
        } else if infantry == 0 && bits & 1 != 0 {
            barracks_codes.get(i).map(String::as_str)
        } else {
            None
        };
        let Some(next) = next else {
            continue;
        };
        let Some(works_code) = factories.get(i).map(String::as_str) else {
            continue;
        };
        let item = t.book.get(next, "building", 0, None);
        let factory = t.book.get(works_code, "building", 0, None);
        // A legal building offer can survive omission of both private rules
        // and vehicle offers. Stock reserves are used only for liquidity,
        // never for tech rights or a quantified gain from a duplicate plant.
        let cost = |s: crate::rules::Stats, fallback| {
            if s.cost_known { s.price } else { fallback }
        };
        let works_cost = cost(factory, 2000);
        let next_cost = cost(item, if direct { 2000 } else { 500 });
        if next_cost <= 0 || works_cost <= 0 {
            continue;
        }
        let bill = i64::from(works_cost) + if direct { 0 } else { i64::from(next_cost) };
        if funds < bill || slack.saturating_add(item.power) < 0 {
            continue;
        }
        let score = (direct, -bill, std::cmp::Reverse(i));
        if best.is_none_or(|(old, _)| score > old) {
            best = Some((score, next));
        }
    }
    best.map(|(_, code)| code.to_owned())
}

pub fn assess(t: &Turn, p: &Production, primary: Option<&str>, reserve: i32) -> Advice {
    let w = t.w;
    let offers = w
        .offers
        .iter()
        .filter(|a| a["kind"] == "produce")
        .map(|a| text(a, "type"))
        .collect::<BTreeSet<_>>();
    let mut a = Advice {
        lines: line_counts(t, &offers),
        ..Advice::default()
    };
    let counts = [
        lane_count(t, "building", Kind::ConYard),
        lane_count(t, "infantry", Kind::Barracks),
        lane_count(t, "vehicle", Kind::Factory),
    ];
    let e = &w.view["economy"];
    let power = (
        num(e, "powerOutput").unwrap_or(0).max(0),
        num(e, "powerDrain").unwrap_or(0).max(0),
    );
    let slack = power.0 - power.1;
    let near = p.forecast(t, WATCH);
    let cash = w.cash.unwrap_or(0).max(0);
    let bank = i64::from(cash) - i64::from(near.committed);
    let reserve = i64::from(reserve.max(0));
    let income = i64::from(near.income) * HORIZON / i64::from(WATCH);
    a.cash = [cash, near.committed, near.income, near.shortfall];
    let (soldier, inf_delay) = held(t, p, "infantry");
    let (_, vehicle_delay) = held(t, p, "vehicle");
    let preferred = |set: &[&'static str]| {
        set.iter()
            .copied()
            .find(|u| offers.contains(u))
            .unwrap_or("")
    };
    let unit = primary
        .filter(|u| offers.contains(u))
        .unwrap_or_else(|| preferred(crate::knowledge::FACTION_TANKS));
    let foot = if soldier.is_empty() {
        preferred(crate::knowledge::code_set(
            crate::knowledge::CodeSet::BasicInfantry,
        ))
    } else {
        soldier
    };
    let structure = list(w.view, "production")
        .iter()
        .find(|q| q["category"] == "building" && q["state"] != "queued")
        .map_or_else(
            || {
                t.book
                    .codes_of_kind(Kind::Refinery)
                    .iter()
                    .chain(t.book.codes_of_kind(Kind::Factory))
                    .map(String::as_str)
                    .find(|u| offers.contains(u))
                    .unwrap_or("")
            },
            |q| text(q, "type"),
        );
    let floor = if unit.is_empty() {
        0
    } else {
        let frames = WATCH.saturating_sub(vehicle_delay.min(i64::from(WATCH)) as u32);
        p.reserve(t, unit, "vehicle", frames)
            .saturating_sub(p.reserve(t, "", "", frames))
    };
    a.strained =
        counts[2] > 0 && (near.shortfall > 0 || near.free < floor || near.stalled > 0 || slack < 0);
    let admitted = counts[0] > 0
        && counts[2] > 0
        && !a.strained
        && p.can_request("building")
        && w.surplus.is_some()
        && w.cash.is_some();
    if admitted {
        // Guard the follow-up factory and one normal vehicle while the line opens.
        let product = if unit.is_empty() {
            0
        } else {
            new_price(t, p, unit, "vehicle")
        };
        let escrow = if product > 0 { product } else { 900 };
        a.extension = extension(
            t,
            &a,
            reserve,
            bank + income * 2048 / HORIZON - i64::from(escrow),
            slack,
        );
    }
    let mut max_gain = 0;
    for (i, (cat, code, delay)) in [
        ("building", structure, 0),
        ("infantry", foot, inf_delay),
        ("vehicle", unit, vehicle_delay),
    ]
    .into_iter()
    .enumerate()
    {
        let n = counts[i];
        a.clocks[i][0] = n as i32;
        if code.is_empty() || n == 0 {
            continue;
        }
        a.products[i] = code.to_owned();
        let s = t.book.get(code, cat, 0, None);
        let period = |k| period_for(t.book, s, k, power) as i32;
        let now = period(n);
        let price = new_price(t, p, code, cat);
        if now <= 0 || price <= 0 {
            continue;
        }
        let demand = (i64::from(price) * 1024 / (54 * i64::from(now))) as i32;
        a.clocks[i] = [n as i32, now, period(n - 1), period(n + 1), demand];
        let group = t.book.codes_of_kind(match i {
            0 => Kind::ConYard,
            1 => Kind::Barracks,
            _ => Kind::Factory,
        });
        for (j, site) in group.iter().enumerate() {
            let Some(copies) = a.lines.get(j).map(|row| row[i]) else {
                continue;
            };
            if copies == 0 || !t.book.known(site) || !t.book.known(code) {
                continue;
            }
            let producer = t.book.get(site, "building", 0, None);
            if producer.factory != cat {
                continue;
            }
            // New orders only. A pre-existing paid head may survive losing
            // a prerequisite, and the power change needs a house refresh.
            let out = power.0.saturating_sub(producer.power.max(0)).max(0);
            let drain = power.1.saturating_add(producer.power.min(0)).max(0);
            a.after_loss[i][j] = Some(if copies == 1 && t.book.requires(code, site) {
                0
            } else {
                period_for(t.book, s, n - 1, (out, drain))
            });
        }
        if i == 0 || !admitted || !offers.contains(code) || n >= 8 || period(n + 1) >= now {
            continue;
        }
        let Some(building) = group
            .iter()
            .find(|u| w.count(&[u.as_str()]) > 0 && offers.contains(u.as_str()))
        else {
            continue;
        };
        let b = t.book.get(building, "building", 0, None);
        if !b.cost_known || b.price <= 0 || slack.saturating_add(b.power) < 0 {
            continue;
        }
        let build = p.period(t, building, "building", 0);
        if build == 0 {
            continue;
        }
        let opens = i64::from(build) * 54 + i64::from(t.book.builds.max(0)) + 16;
        let setup = i64::from(b.price);
        let mut flow = Flow {
            bank: bank - reserve,
            income,
            first: delay,
            period: i64::from(now),
            price: i64::from(price),
        };
        if i == 1 {
            // Do not infer an infantry rush from an incidental scout order.
            if soldier.is_empty() || w.count(&[code]) < 6 || unit.is_empty() {
                continue;
            }
            let armor = p.period(t, unit, "vehicle", 0);
            if armor == 0 {
                continue;
            }
            let armor_price = new_price(t, p, unit, "vehicle");
            if armor_price <= 0 {
                continue;
            }
            let upkeep = i64::from(armor_price) * HORIZON / (54 * i64::from(armor) + 16);
            flow.income -= upkeep;
            if flow.income < 0 {
                continue;
            }
        }
        let before = flow.count(0, 0, flow.period);
        let after = flow.count(setup, opens, i64::from(period(n + 1)));
        a.output[2 - i] = [before, after];
        let gain = i64::from(after - before) * flow.price - setup;
        if gain > max_gain && flow.bank >= setup {
            a.expand = Some(building.clone());
            max_gain = gain;
        }
    }
    a
}

#[cfg(test)]
mod tests;
