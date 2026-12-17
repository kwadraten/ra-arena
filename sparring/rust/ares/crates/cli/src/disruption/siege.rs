//! Finite, offered-action-only estimate. Does not reserve or redirect units.
use super::*;
use crate::{
    strategic::{REBUILD, price},
    world::Object,
};
use ares_search::SCALE;

const SOURCES: usize = 12;
#[derive(Clone, Copy)]
struct Stream {
    first: i32,
    period: i32,
    amount: i32,
}
impl Stream {
    fn damage(self, t: i32) -> i32 {
        if t < self.first {
            0
        } else {
            (1 + (t - self.first) / self.period) * self.amount
        }
    }
    fn estimate(s: Stats, u: Object, t: Target) -> Option<Self> {
        let hit = s.hit(&t.stats);
        if hit.damage <= 0
            || hit.reload <= 0
            || hit.suicide
            || s.gunner
            || s.air
            || hit.burst != 1
            || s.primary.effect != crate::rules::Effect::Damage
            || s.primary.inaccurate
            || s.primary.rad_level > 0
            || !s.primary.ground
            || s.primary.damage(&t.stats) <= 0
        {
            return None;
        }
        let (w, h) = t.stats.footprint;
        let dx = i64::from((u.pos.0 - t.center().0) * SCALE + (1 - w) * SCALE / 2);
        let dy = i64::from((u.pos.1 - t.center().1) * SCALE + (1 - h) * SCALE / 2);
        let d = ((dx * dx + dy * dy) as u64).isqrt() as i32;
        if d < hit.min {
            return None;
        }
        let reach = hit.range + if s.primary.arcing { 0 } else { (w + h) * 64 };
        let remaining = (d - reach).max(0);
        if remaining > 4 * SCALE || remaining > 0 && s.speed <= 0 {
            return None;
        }
        let travel = (remaining + s.speed.max(1) - 1) / s.speed.max(1);
        if travel > 96 {
            return None;
        }
        let aim = if s.primary.inviso { 16 } else { 32 };
        Some(Self {
            first: travel + aim,
            period: hit.reload + 2,
            amount: hit.damage,
        })
    }
}

// Sorted simultaneous damage supplies a minimum contributing count for this
// deadline. It does not presume all of those actors will accept an order.
fn finish(streams: &[Stream], hp: i32) -> Option<(i32, usize)> {
    let total = |t| streams.iter().map(|s| i64::from(s.damage(t))).sum::<i64>();
    if streams.is_empty() || hp <= 0 || total(HORIZON) < i64::from(hp) {
        return None;
    }
    let (mut lo, mut hi) = (0, HORIZON);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if total(mid) >= i64::from(hp) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    let mut contributions = streams.iter().map(|s| s.damage(lo)).collect::<Vec<_>>();
    contributions.sort_unstable_by(|x, y| y.cmp(x));
    let mut remaining = hp;
    for (j, d) in contributions.into_iter().enumerate() {
        remaining -= d;
        if remaining <= 0 {
            return Some((lo, j + 1));
        }
    }
    None
}

type Inventory<'a> = BTreeMap<(&'a str, &'a str), usize>;

// Only explicit, paired prerequisites. A replacement vehicle or a second
// surviving prerequisite makes this particular denial speculative.
fn gate(b: &Book, names: &Inventory, t: Target, g: Industry, window: i32) -> i32 {
    let key = t.object.code;
    let owner = text(t.object.raw, "owner");
    let count = |code: &str| names.get(&(owner, code)).copied().unwrap_or(0);
    if count(key) != 1 || g.sites == 0 {
        return 0;
    }
    let Some((product, producer, base)) = (if let Some(product) = crate::knowledge::lab_product(key)
    {
        crate::knowledge::yard_links_by_lab(key).map(|links| (product, links.factory, links.tank))
    } else {
        REBUILD.iter().find_map(|&(_, factory, depot, mcv)| {
            (key == depot
                && !b
                    .codes_of_kind(Kind::ConYard)
                    .iter()
                    .any(|y| count(y.as_str()) > 0)
                && !REBUILD.iter().any(|q| count(q.3) > 0))
            .then_some((mcv, factory, ""))
        })
    }) else {
        return 0;
    };
    if !b.permitted(product)
        || count(producer) == 0
        || !b.requires(product, key)
        || !b.requires(product, producer)
    {
        return 0;
    }
    let s = b.get(product, "vehicle", 0, None);
    let period = period_for(b, s, g.sites.min(6), (g.supply, g.drain)) as i32;
    if !s.cost_known || period == 0 {
        return 0;
    }
    let premium = if base.is_empty() {
        s.price
    } else {
        let other = b.get(base, "vehicle", 0, None);
        if !other.cost_known {
            return 0;
        }
        (s.price - other.price).max(0)
    };
    // At most one foregone option. This is a time-weighted opportunity, not a
    // claim that an unobserved opponent intends to buy that product.
    premium * window.min(period * 54) / (period * 54)
}

fn important(b: &Book, t: Target) -> bool {
    let c = t.object.code;
    t.enemy
        && (building(t.object) || t.stats.building)
        && (t.stats.power > 0
            || t.stats.factory == "vehicle"
            || t.stats.income > 0
            || b.kind(c) == Kind::Lab
            || REBUILD.iter().any(|q| q.2 == c))
}

pub(super) fn rank(
    w: &World,
    b: &Book,
    intel: &mut Intel,
    owners: &BTreeMap<&str, Industry>,
) -> bool {
    let mut names = Inventory::new();
    for t in intel.targets.iter().filter(|t| t.enemy) {
        *names
            .entry((text(t.object.raw, "owner"), t.object.code))
            .or_default() += 1;
    }
    for c in intel.knowledge.contacts.iter().take(512) {
        if c.fixed && c.quality >= 75 && c.seen < w.frame && w.frame - c.seen <= 192 {
            *names.entry((&c.owner, &c.code)).or_default() += 1;
        }
    }
    let units = w
        .units
        .iter()
        .take(256)
        .map(|&u| (u.id, u))
        .collect::<BTreeMap<_, _>>();
    let mut assigned = BTreeSet::new();
    let mut plans = BTreeMap::<&str, Vec<Stream>>::new();
    for a in list(w.view, "actions")
        .iter()
        .take(4096)
        .filter(|a| a["kind"] == "attack")
    {
        let Some(t) = intel.by_id(text(a, "target")).filter(|t| important(b, *t)) else {
            continue;
        };
        let id = t.object.id;
        if (plans.len() >= MAX_CASES && !plans.contains_key(id))
            || plans.get(id).is_some_and(|p| p.len() >= SOURCES)
        {
            continue;
        }
        let Some(&u) = units.get(text(a, "unit")) else {
            continue;
        };
        if !assigned.insert((u.id, id)) {
            continue;
        }
        if let Some(line) = Stream::estimate(b.profile(u), u, t) {
            plans.entry(id).or_default().push(line);
        }
    }
    let mut changed = false;
    for t in intel.targets.iter_mut().filter(|t| important(b, **t)) {
        let Some(&g) = owners.get(text(t.object.raw, "owner")) else {
            continue;
        };
        let Some(streams) = plans.get(t.object.id) else {
            continue;
        };
        let Some(bucket) = t.object.hp else {
            continue;
        };
        let hp = ((bucket + 5).min(100) * t.stats.full + 99) / 100;
        let Some((eta, n)) = finish(streams, hp) else {
            continue;
        };
        let yards = b
            .codes_of_kind(Kind::ConYard)
            .iter()
            .map(|c| {
                names
                    .get(&(text(t.object.raw, "owner"), c.as_str()))
                    .copied()
                    .unwrap_or(0)
            })
            .sum::<usize>();
        let rebuild = period_for(b, t.stats, yards.min(6), (g.supply, g.drain)) as i32;
        let window = (HORIZON - eta)
            .min(if rebuild > 0 {
                rebuild * 54 + b.builds
            } else {
                HORIZON
            })
            .max(0);
        let mut loss = t.disruption;
        loss.eta = Some(eta as u32);
        loss.sources = n;
        let gate_value = gate(b, &names, *t, g, window);
        if gate_value > 0 && loss.confidence == 0 {
            loss.confidence = if g.recent == 0 { 35 } else { 20 };
        }
        let [low, medium, high] = loss.scenario;
        let expected = ((i64::from(low) + 2 * i64::from(medium) + i64::from(high))
            * i64::from(window)
            / (4 * i64::from(HORIZON))) as i32;
        loss.denial = expected.max(gate_value);
        // Increment only the time/actor efficiency of this option. Existing strategic
        // extras already price lost capability. Do not award the whole asset again.
        let priority = loss.denial.min(price(t.stats).max(800)).min(4000);
        let score = priority * loss.confidence / 100;
        let mut efficiency = (score * 120 / (120 + eta)) / (1 + n as i32);
        let (repair, bill) = crate::production::repair_window(b, t.stats, w.frame, eta as u32);
        // A cheap, sustained repair can tie up this detachment. Discount only
        // the local switching suggestion. The no-repair ETA remains observable.
        if repair > 0 && bill < t.stats.price.max(1) {
            let coverage = repair.min(hp);
            efficiency = efficiency * (2 * hp - coverage) / (2 * hp);
        }
        let old = t.value;
        t.value = (t.value + efficiency.clamp(0, 550)).clamp(0, 100000);
        loss.switch = t.value - old;
        loss.adjustment += loss.switch;
        t.disruption = loss;
        changed |= loss.switch != 0;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::tests::compile;
    use serde_json::{Value, json};

    #[test]
    fn earliest_threshold_frees_excess_actors() {
        let a = Stream {
            first: 16,
            period: 60,
            amount: 100,
        };
        let b = Stream {
            first: 16,
            period: 70,
            amount: 50,
        };
        assert_eq!(finish(&[a, b], 90), Some((16, 1)));
        assert_eq!(finish(&[a, b], 150), Some((16, 2)));
        assert_eq!(finish(&[a, b], 151), Some((76, 1)));
        assert_eq!(finish(&[a], 1600), None);
        assert_eq!(finish(&[], 100), None);
    }
    fn sample() -> Value {
        json!({"tick":1,"frame":16,"rally":[4,6],"units":[{"id":"u","type":"APOC","category":"vehicle","x":3,"y":10}],
 "buildings":[],"actions":[{"id":"a","kind":"attack","unit":"u","target":"t"}],"production":[],"terrain":[],
 "neutralBuildings":[],"enemies":[{"id":"t","owner":"red","type":"GATECH","category":"building","x":5,"y":10,"health":100},
 {"id":"w","owner":"red","type":"GAWEAP","category":"building","x":12,"y":10}]})
    }
    fn score(v: &Value) -> Loss {
        let b = compile(
            "[General]\nBuildSpeed=.7\nPrerequisiteTech=GATECH\n[VehicleTypes]\n8=MTNK\n9=SREF\n10=AMCV\n[BuildingTypes]\n3=GAWEAP\n4=GATECH\n5=GADEPT\n6=GACNST\n[GACNST]\nConstructionYard=yes\n[GAWEAP]\nFactory=UnitType\nCost=2000\nPower=-25\n[GATECH]\nCost=2000\nArmor=heavy\nStrength=100\n[GADEPT]\nCost=800\nArmor=heavy\nStrength=100\n[AMCV]\nCost=3000\nPrerequisite=GADEPT,GAWEAP\n[SREF]\nCost=1200\nPrerequisite=GAWEAP,GATECH\n[MTNK]\nCost=700\n[P]\nInviso=yes\n[APOC]\nSpeed=6",
        );
        let w = World::read(v).unwrap();
        let policy = Policy::default();
        let mut intel = Intel::read(&w, &b, policy);
        let initial = intel.by_id("t").unwrap().value;
        apply(&w, &b, &mut intel, policy);
        let target = intel.by_id("t").unwrap();
        assert_eq!(target.value, initial + target.disruption.adjustment);
        apply(&w, &b, &mut intel, policy);
        assert_eq!(target.value, intel.by_id("t").unwrap().value);
        target.disruption
    }
    #[test]
    fn reachable_lab_has_an_option_only_with_matching_factory() {
        let mut v = sample();
        let before = score(&v);
        assert_eq!(before.eta, Some(100));
        assert_eq!(before.sources, 1);
        assert!(before.switch > 0 && before.denial > 0);
        v["enemies"][1]["owner"] = json!("blue");
        assert_eq!(score(&v).switch, 0);
        v["enemies"][1]["owner"] = json!("red");
        v["units"][0]["x"] = json!(44);
        assert_eq!(score(&v).eta, None);
        v["units"][0]["x"] = json!(3);
        v["actions"] = json!([]);
        assert_eq!(score(&v).switch, 0);
    }
    #[test]
    fn second_gate_or_owning_yard_negates_recovery_bonus() {
        let mut v = sample();
        v["enemies"][0]["type"] = json!("GADEPT");
        assert!(score(&v).denial > 0);
        for alternative in ["GADEPT", "GACNST", "AMCV"] {
            let mut scenario = v.clone();
            scenario["enemies"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"other","type":alternative,
 "category":"building","owner":"red","x":13,"y":12}));
            assert_eq!(score(&scenario).denial, 0, "{alternative}");
        }
    }
    #[test]
    fn duplicate_offers_dont_double_count() {
        let mut v = sample();
        v["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"d","unit":"u","target":"t","kind":"attack"}));
        assert_eq!(score(&v).eta, Some(100));
        v["units"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"u2","type":"APOC","category":"vehicle","x":3,"y":11}));
        v["actions"][1]["unit"] = json!("u2");
        assert_eq!(score(&v).eta, Some(58));
    }
}
