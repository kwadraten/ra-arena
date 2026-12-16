//! Purchase opportunities are bounded scenarios, never refunds or estimates
//! of an opponent's hidden balance. Production uses only the current offer.
use super::*;
use crate::{
    combat::Turn,
    economy::{FACTORY, MINER, TANK, YARD},
    production::Production,
    rules::Status,
    strategic::{Target, point, price},
    world::{Cell, list, text},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod opportunities;
const CAP: usize = 16;
const LINE: &[&str] = &["MTNK", "HTNK", "LTNK", "APOC", "MGTK", "TTNK", "TNKD"];
const SPECIAL: &[&str] = &[
    "V3", "DRED", "CARRIER", "BSUB", "SQD", "DRON", "TELE", "MIND", "YURI", "YURIPR", "PTROOP",
    "SREF", "DISK", "CLEG", "CAOS", "DTRUCK", "SHK", "IVAN", "CIVAN", "TERROR", "DESO", "JUMPJET",
    "VIRUS", "SNIPE", "BORIS", "TANY", "GHOST", "CCOMAND",
];
#[derive(Default, Clone, Debug)]
pub struct Review {
    pub reason: &'static str,
    pub targets: usize,
    pub scenarios: usize,
    pub benefit: i32,
    pub cost: i32,
    pub timing: i32,
    pub conservative: i32,
    pub admitted: bool,
}
impl Review {
    fn conditional(&mut self, kind: &'static str, value: i32, count: usize) {
        self.targets = self.targets.max(count);
        if value > self.benefit {
            self.reason = kind;
            self.benefit = value;
        }
    }
    pub fn rate(&self) -> i32 {
        (i64::from(self.benefit) * 1000 / i64::from(self.cost.max(1))).min(10000) as i32
    }
}
#[derive(Default)]
pub struct Table {
    pub rows: BTreeMap<String, Review>,
    active: bool,
}

fn relevant<'a>(t: &Turn<'_, 'a>) -> Vec<Target<'a>> {
    let mut candidates = t
        .intel
        .targets
        .iter()
        .copied()
        .filter(|c| c.enemy && c.stats.body_known && c.stats.cost_known && price(c.stats) > 0)
        .filter(|c| !matches!(c.object.code, "PDPLANE" | "V3ROCKET" | "CMISL" | "DMISL"))
        .take(256)
        .collect::<Vec<_>>();
    candidates.sort_by_cached_key(|e| {
        let d = e.center().d(t.w.home).isqrt();
        let key = (price(e.stats).min(4000)
            + e.danger.min(1200)
            + if e.stats.building { 0 } else { 400 })
            * 32
            / (d + 16);
        (std::cmp::Reverse(key), e.center(), e.object.code)
    });
    let mut counts = BTreeMap::new();
    candidates.retain(|e| {
        let n = counts.entry(e.object.code).or_insert(0usize);
        *n += 1;
        *n <= 3
    });
    candidates.truncate(CAP);
    candidates
}

fn asset(e: &Target) -> i32 {
    price(e.stats).min(100000) * e.object.hp.unwrap_or(100).clamp(1, 100) / 100
}

// Evaluate actual HP and replacement prices under closing and lateral
// responses. A price is used only if both sides of the simulation are known.
fn conventional(t: &Turn, code: &str, s: &Stats, enemies: &[Target], r: &mut Review) {
    let a = Profile::new(t.book, code, s);
    let mut gains = Vec::new();
    let mut lower = Vec::new();
    for e in enemies.iter().take(10) {
        let mut d = Profile::new(t.book, e.object.code, &e.stats);
        d.health = e.stats.hp(e.object);
        let pair = Pair::new(a, d);
        if !pair.direct() || !matches!(pair.arms[0].model, Model::Direct | Model::Crush) {
            continue;
        }
        let mut results = vec![];
        for (range, answer) in [
            (6, Stance::Close),
            (
                10,
                if e.stats.building {
                    Stance::Hold
                } else {
                    Stance::Cross
                },
            ),
        ] {
            let mut trial = scenario(range, answer);
            trial.duration = 256;
            let Some(loss) = pair.run(trial) else {
                continue;
            };
            let [Some(own), Some(other)] = pair.debits(loss) else {
                continue;
            };
            r.scenarios += 1;
            // The unit may survive the exchange and retain its unmet value.
            // Self-destruction by an opposing unit is never our firepower.
            // A detonation cannot prove that even one of our shots arrived.
            let earned = if pair.arms[1].actor.hit.suicide && loss[1].fired != 0 {
                0
            } else {
                other.min(asset(e))
            };
            let net = earned.saturating_sub(own);
            results.push(net.clamp(-100000, 100000));
        }
        if results.len() != 2 {
            continue;
        }
        let low = results[0].min(results[1]);
        lower.push(low);
        gains.push((2 * results[0] + results[1] + low) / 4);
    }
    if gains.is_empty() {
        return;
    }
    let n = gains.len() as i32;
    r.conservative = lower.iter().sum::<i32>() / n;
    let mean = gains.iter().sum::<i32>() / n;
    let best = gains.iter().copied().max().unwrap_or(0);
    r.conditional("exchange", (2 * mean + best).max(0) / 3, gains.len());
}

impl Table {
    pub fn assess(t: &Turn, prod: &Production) -> Self {
        let flags = t.policy.knobs;
        if !flags.on("exchange")
            || !flags.on("economy")
            || !flags.on("procurement")
            || t.book.registered.is_empty()
        {
            return Self::default();
        }
        let mut table = Self {
            active: true,
            ..Default::default()
        };
        let busy = list(t.w.view, "production")
            .iter()
            .map(|a| text(a, "category"))
            .collect::<BTreeSet<_>>();
        let mut observed = None;
        for a in &t.w.offers {
            if a["kind"] != "produce" {
                continue;
            }
            let code = text(a, "type");
            if !(SPECIAL.contains(&code) || LINE.contains(&code)) || table.rows.contains_key(code) {
                continue;
            }
            let cat = text(a, "category");
            if busy.contains(cat) || !prod.can_request(cat) {
                continue;
            }
            let s = t.book.get(code, cat, 0, None);
            let mut review = Review {
                reason: "unknown_rules",
                cost: prod.quote(t, code, cat).unwrap_or(0),
                timing: prod.period(t, code, cat, 0).saturating_mul(54).min(1000000) as i32,
                ..Review::default()
            };
            if s.body_known && review.cost > 0 && s.cost_known {
                review.reason = "no_opportunity";
                let enemies = observed.get_or_insert_with(|| relevant(t));
                opportunities::assess(t, code, s, enemies, &mut review);
                // Compare the scenario's credit with the actual queue quote.
                // A reversible or interceptable action must clear a higher bar.
                let minimum = match review.reason {
                    "exposed_site" => 1000,
                    "reversible_control" => 800,
                    "attachment" | "erase" | "lift_with_aa" | "confusion" | "demolition"
                    | "airstrike" | "power_drain" => 600,
                    "siege_break" => 450,
                    "exchange" => 160,
                    _ => i32::MAX,
                };
                review.admitted = review.benefit > 0 && review.rate() >= minimum;
            }
            table.rows.insert(code.to_string(), review);
        }
        table
    }

    /// Requiring evidence is limited to specialty purchases. Line units,
    /// situational services and emergency production keep their own gates.
    pub fn permit(&self, code: &str) -> bool {
        !self.active || !SPECIAL.contains(&code) || self.proven(code)
    }
    pub fn proven(&self, code: &str) -> bool {
        self.rows.get(code).is_some_and(|r| r.admitted)
    }
    pub fn best(&self, group: &[&'static str]) -> Option<&'static str> {
        group
            .iter()
            .copied()
            .filter_map(|code| {
                let r = self.rows.get(code)?;
                if !r.admitted {
                    return None;
                }
                let score = i64::from(r.rate()) * 1024 / (512 + i64::from(r.timing))
                    + i64::from(r.conservative.clamp(-r.cost, r.cost)) * 250
                        / i64::from(r.cost.max(1));
                (score > 0).then_some((score, code))
            })
            .max_by_key(|x| x.0)
            .map(|(_, code)| code)
    }
    pub fn best_line(&self) -> Option<&'static str> {
        self.best(LINE)
    }
    pub fn diagnostic(&self) -> Option<Value> {
        if self.rows.is_empty() {
            return None;
        }
        let mut rows = serde_json::Map::new();
        for (code, r) in &self.rows {
            rows.insert(
                code.clone(),
                json!({"basis":r.reason,"targets":r.targets,"trials":r.scenarios,
                "benefit":r.benefit,"cost":r.cost,"frames":r.timing,"floor":r.conservative,
                "supported":r.admitted,"permitted":self.permit(code)}),
            );
        }
        Some(rows.into())
    }
}
