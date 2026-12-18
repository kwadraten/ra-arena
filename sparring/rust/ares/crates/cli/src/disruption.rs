//! Opportunity loss in three funding scenarios, not an enemy balance estimate.
use crate::{
    options::{Policy, Style},
    production::period_for,
    rules::{Book, Kind, Stats},
    strategic::{Intel, Target, building, output},
    world::{World, list, text, valid},
};
use std::collections::{BTreeMap, BTreeSet};

mod siege;
const HORIZON: i32 = 900;
const MAX_CASES: usize = 32;
#[derive(Clone, Copy, Debug, Default)]
pub struct Loss {
    pub eta: Option<u32>,
    pub sources: usize,
    pub denial: i32,
    pub switch: i32,
    pub scenario: [i32; 3],
    pub confidence: i32,
    pub adjustment: i32,
}

#[derive(Default, Clone, Copy)]
struct Industry {
    supply: i32,
    drain: i32,
    sites: usize,
    visible_factories: i32,
    known: usize,
    recent: usize,
    parallel: bool,
    oil_period: i32,
    oil: i32,
    other: i32,
    product: &'static str,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Delta {
    power: i32,
    site: bool,
    oil: i32,
}

fn periodic(s: Stats) -> i32 {
    if s.frequency < 2 {
        return 0;
    }
    s.income.saturating_mul(HORIZON / (s.frequency - 1))
}

impl Industry {
    fn add(&mut self, code: &str, s: Stats, power: i32, visible: bool, kind: Kind) {
        if visible {
            self.known += 1;
        } else {
            self.recent += 1;
        }
        self.supply = self.supply.saturating_add(power.max(0));
        self.drain = self.drain.saturating_add((-power).max(0));
        if periodic(s) > 0 {
            let p = s.frequency - 1;
            self.oil_period = match self.oil_period {
                0 => p,
                old if old == p => old,
                _ => 1,
            };
            self.oil = self.oil.saturating_add(periodic(s));
        }
        if s.factory == "vehicle" {
            self.sites += 1;
            if visible && kind == Kind::Factory {
                self.visible_factories += 1;
            }
            if self.product.is_empty() {
                self.product =
                    crate::knowledge::yard_links_by_factory(code).map_or("", |links| links.tank);
            }
        }
    }
    fn minus(mut self, d: Delta) -> Self {
        self.sites = self.sites.saturating_sub(usize::from(d.site));
        self.supply = (self.supply - d.power.max(0)).max(0);
        self.drain = (self.drain + d.power.min(0)).max(0);
        self.oil = (self.oil - d.oil).max(0);
        self
    }

    fn deliver(self, b: &Book, s: Stats) -> [i32; 3] {
        let n = self.sites.min(6);
        let period = period_for(b, s, n, (self.supply, self.drain)) as i32;
        if period == 0 || s.price <= 0 || !s.cost_known {
            return [0; 3];
        }
        let lanes = if self.parallel { n } else { 1 };
        let attempts = HORIZON / period;
        let saturated = attempts / 54 * (lanes as i32);
        let mut result = [0, 0, saturated];
        let oil_period = self.oil_period.clamp(1, HORIZON);
        let batches = i64::from(HORIZON / oil_period);
        // Finite lower scenarios. Unobserved production requests, exits and competition
        // for other queues can only be represented as assumptions here.
        for (j, seed) in [0, s.price * 6 / 7].into_iter().enumerate() {
            let mut steps = [0; 6];
            let mut cash = seed;
            let mut prev = 0;
            for due in 1..=attempts {
                let t = due * period;
                let deposits = (i64::from(self.other) * i64::from(t) / i64::from(HORIZON)
                    + i64::from(self.oil) * i64::from(t / oil_period) / batches)
                    .min(10_000_000) as i32;
                cash += deposits - prev;
                prev = deposits;
                for step in &mut steps[..lanes] {
                    let bill = if *step == 53 {
                        0
                    } else {
                        s.price / 53 + i32::from(*step >= 53 - s.price % 53)
                    };
                    if cash >= bill {
                        cash -= bill;
                        *step += 1;
                        if *step == 54 {
                            *step = 0;
                            result[j] += 1;
                        }
                    }
                }
            }
        }
        result
    }
}

fn evaluate(b: &Book, industry: Industry, item: Stats, base: [i32; 3], d: Delta) -> Loss {
    let next = industry.minus(d).deliver(b, item);
    let scenario = std::array::from_fn(|i| ((base[i] - next[i]) * item.price).max(d.oil));
    let recent = industry.recent.min(4) as i32;
    let confidence = (if industry.sites == 0 || industry.product.is_empty() || !item.cost_known {
        0
    } else if industry.supply == 0 || industry.drain == 0 {
        22
    } else if industry.known >= 4 {
        60
    } else {
        40
    }) - recent * 6;
    Loss {
        scenario,
        confidence: confidence.max(0),
        adjustment: 0,
        ..Loss::default()
    }
}

fn correct(b: &Book, t: &mut Target, industry: Industry, mut loss: Loss, style: Style) {
    // Replace only the corresponding heuristic component, not the entire target
    // price. Existing blackout scores represent disabled defenses, not production.
    let kind = b.kind(t.object.code);
    let previous = if kind == Kind::Factory {
        1550 / industry.visible_factories.max(1)
    } else if kind == Kind::Oil {
        if matches!(style, Style::Economy | Style::Control) {
            1250
        } else {
            760
        }
    } else {
        0
    };
    let [a, b, c] = loss.scenario;
    let raw = (i64::from(a) + 2 * i64::from(b) + i64::from(c)) / 4;
    let term = ((raw - i64::from(previous)) * i64::from(loss.confidence) / 100)
        .clamp(-i64::from(previous / 3), 1200) as i32;
    let updated = (t.value + term).clamp(0, 100000);
    loss.adjustment = updated - t.value;
    t.value = updated;
    t.disruption = loss;
}

pub fn apply(w: &World, b: &Book, intel: &mut Intel, policy: Policy) {
    if !policy.knobs.on("opponent") || !policy.knobs.on("disruption") {
        return;
    }
    for t in &mut intel.targets {
        t.value -= t.disruption.adjustment;
        t.disruption = Loss::default();
    }
    let mut owners = BTreeMap::<&str, Industry>::new();
    let mut seen = BTreeSet::new();
    for t in &intel.targets {
        if !(t.enemy && (building(t.object) || t.stats.building)) {
            continue;
        }
        let owner = text(t.object.raw, "owner");
        if !valid(owner) || (!owners.contains_key(owner) && owners.len() >= 8) {
            continue;
        }
        seen.insert((owner, t.object.pos));
        owners.entry(owner).or_default().add(
            t.object.code,
            t.stats,
            output(t.stats, t.object),
            true,
            b.kind(t.object.code),
        );
    }
    for c in intel.knowledge.contacts.iter().take(512) {
        if !c.fixed
            || c.quality < 75
            || c.seen >= w.frame
            || w.frame - c.seen > 192
            || !seen.insert((&c.owner, c.cell))
        {
            continue;
        }
        let Some(g) = owners.get_mut(c.owner.as_str()) else {
            continue;
        };
        let s = b.get(&c.code, "building", 0, None);
        let generation = if s.power > 0 {
            s.power * c.health.clamp(0, 100) / 100
        } else {
            s.power
        };
        g.add(&c.code, s, generation, false, b.kind(&c.code));
    }
    let mut scenarios = BTreeMap::new();
    for (owner, g) in &mut owners {
        g.parallel = list(w.view, "players")
            .iter()
            .take(16)
            .any(|v| text(v, "name") == *owner && v["human"] == false);
        if let Some(model) = intel.knowledge.enemies.get(*owner) {
            g.other = (model.income900_estimate() - i64::from(g.oil)).clamp(0, 10000) as i32;
        }
        let unit = b.get(g.product, "vehicle", 0, None);
        if g.product.is_empty() || !unit.cost_known || unit.price <= 0 || b.build_speed <= 0 {
            continue;
        }
        scenarios.insert(*owner, (*g, unit, g.deliver(b, unit)));
    }
    let mut cache = BTreeMap::new();
    for t in &mut intel.targets {
        if !(t.enemy && (building(t.object) || t.stats.building)) {
            continue;
        }
        let owner = text(t.object.raw, "owner");
        let Some(&(g, item, base)) = scenarios.get(owner) else {
            continue;
        };
        let d = Delta {
            power: output(t.stats, t.object),
            site: t.stats.factory == "vehicle",
            oil: periodic(t.stats),
        };
        if !d.site && d.power <= 0 && d.oil == 0 {
            continue;
        }
        if cache.len() >= MAX_CASES && !cache.contains_key(&(owner, d)) {
            continue;
        }
        let loss = *cache
            .entry((owner, d))
            .or_insert_with(|| evaluate(b, g, item, base, d));

        correct(b, t, g, loss, policy.style);
    }
    if siege::rank(w, b, intel, &owners) || !cache.is_empty() {
        intel.objective = intel
            .targets
            .iter()
            .filter(|t| t.enemy && (building(t.object) || t.stats.building))
            .max_by_key(|t| t.priority())
            .map(|t| t.center());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{options::Options, rules::tests::compile};
    use serde_json::{Value, json};

    fn rules() -> Book {
        compile(
            "[General]\nBuildSpeed=.7\nMultipleFactory=.8\n[BuildingTypes]\n3=GAWEAP\n4=GAPOWR\n5=CAOILD\n6=DRAIN\n[VehicleTypes]\n8=MTNK\n[MTNK]\nCost=700\nBuildTimeMultiplier=1.5\n[GAWEAP]\nCost=2000\nPower=-25\nFactory=UnitType\n[GAPOWR]\nCost=800\nPower=200\n[CAOILD]\nProduceCashDelay=100\nProduceCashAmount=20\nCapturable=yes\n[DRAIN]\nPower=-305\n",
        )
    }
    fn view() -> Value {
        let mut v = json!({"tick":1,"frame":16,"rally":[2,5],"units":[],"buildings":[],"actions":[],"production":[],
 "terrain":[],"neutralBuildings":[],"enemies":[],"players":[{"name":"Enemy","human":true}]});
        for (x, c) in [
            "GAWEAP", "GAWEAP", "GAWEAP", "GAPOWR", "GAPOWR", "CAOILD", "DRAIN",
        ]
        .iter()
        .enumerate()
        {
            v["enemies"].as_array_mut().unwrap().push(json!({"id":format!("t{x}"),"owner":"Enemy","type":c,"category":"building","x":x,"y":10,"health":100}));
        }
        v
    }
    fn evaluate_view(v: &Value, p: Policy) -> [Loss; 3] {
        let b = rules();
        let w = World::read(v).unwrap();
        let mut intel = Intel::read(&w, &b, p);
        let before = intel.by_id("t0").unwrap().value;
        apply(&w, &b, &mut intel, p);
        let after = intel.by_id("t0").unwrap();
        assert_eq!(after.value, before + after.disruption.adjustment);
        apply(&w, &b, &mut intel, p);
        assert_eq!(after.value, intel.by_id("t0").unwrap().value);
        ["t0", "t3", "t5"].map(|id| intel.by_id(id).unwrap().disruption)
    }

    #[test]
    fn factory_power_oil_never_sum_cash_and_output() {
        let mut v = view();
        let [factory, power, oil] = evaluate_view(&v, Policy::default());
        assert_eq!(factory.scenario, [0, 0, 700]);
        assert_eq!(power.scenario, [0, 0, 700]);
        assert_eq!(oil.scenario, [180, 700, 180]);
        assert!(factory.adjustment < 0 && power.adjustment > 0 && oil.adjustment < 0);
        v["players"][0]["human"] = json!(false);
        let [f, p, _] = evaluate_view(&v, Policy::default());
        assert_eq!(f.scenario[2], 2800);
        assert_eq!(p.scenario[2], 2100);
    }

    #[test]
    fn opponent_balance_is_never_an_input() {
        let mut v = view();
        v["players"][0]["credits"] = json!(1);
        let first = evaluate_view(&v, Policy::default());
        v["players"][0]["credits"] = json!(900000);
        let next = evaluate_view(&v, Policy::default());
        assert_eq!(first.map(|x| x.scenario), next.map(|x| x.scenario));
        v["enemies"][5]["owner"] = json!("Other");
        let [factory, _, oil] = evaluate_view(&v, Policy::default());
        assert_eq!(oil.confidence, 0);
        assert!(factory.confidence > 0);
    }
    #[test]
    fn disabled_and_recovered() {
        let v = view();
        for key in ["opponent", "disruption"] {
            let p = Options::parse(["--ablate", key].map(Into::into))
                .unwrap()
                .policy;
            assert!(
                evaluate_view(&v, p)
                    .iter()
                    .all(|x| x.confidence == 0 && x.adjustment == 0),
                "{key}"
            );
        }
        assert!(evaluate_view(&v, Policy::default())[0].confidence > 0);
    }
    #[test]
    fn recent_evidence_expires_and_never_adds_a_visible_target() {
        use crate::{memory::Contact, world::Cell};
        let b = rules();
        let p = Policy::default();
        for (now, confidence) in [(16, 54), (208, 60)] {
            let mut v = view();
            v["frame"] = json!(now);
            let w = World::read(&v).unwrap();
            let mut intel = Intel::read(&w, &b, p);
            let count = intel.targets.len();
            intel.knowledge.contacts.push(Contact {
                trail: Default::default(),
                owner: "Enemy".into(),
                code: "GAPOWR".into(),
                cell: Cell(67, 12),
                previous: None,
                seen: 0,
                first: 0,
                fixed: true,
                quality: 80,
                health: 100,
                value: 800,
                category: "building".into(),
            });
            apply(&w, &b, &mut intel, p);
            let t = intel.by_id("t3").unwrap();
            assert_eq!(t.disruption.confidence, confidence);
            assert_eq!(t.disruption.scenario[2], if now == 16 { 0 } else { 700 });
            assert_eq!(intel.targets.len(), count);
        }
    }
    #[test]
    fn nonstock_oil_period_and_health() {
        let b = rules();
        let mut s = b.get("CAOILD", "building", 0, None);
        s.frequency = 31;
        assert_eq!(periodic(s), 600);
        let mut v = view();
        v["enemies"][3]["health"] = json!(0);
        let loss = evaluate_view(&v, Policy::default())[1];
        assert_eq!(loss.confidence, 0);
    }
    #[test]
    fn lost_drain_compensates_lost_site() {
        let b = rules();
        let s = b.get("MTNK", "vehicle", 0, None);
        let g = Industry {
            supply: 200,
            drain: 225,
            sites: 2,
            ..Industry::default()
        };
        let removed = g.minus(Delta {
            power: -25,
            oil: 0,
            site: true,
        });
        assert_eq!(g.deliver(&b, s), removed.deliver(&b, s));
        assert_eq!(
            removed
                .minus(Delta {
                    power: -25,
                    oil: 0,
                    site: true
                })
                .deliver(&b, s),
            [0; 3]
        );
    }
}
