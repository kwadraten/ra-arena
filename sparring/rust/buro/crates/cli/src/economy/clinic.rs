//! A repair depot as soon as the casualties are worth one. A tank with a
//! twentieth of its body left shoots like a new one, but it hides at home and
//! is missing from every attack. The depot returns it for a sixth of the price.
use super::*;
use crate::{investment::Investment, production::Production};

/// Damage in credits that pays for the first pad, and for the second one.
const FIRST: i64 = 900;
const SECOND: i64 = 4_500;

/// How many pads the damage calls for.
fn pads(damage: i64) -> usize {
    usize::from(damage >= FIRST) + usize::from(damage >= SECOND)
}

fn count(t: &Turn) -> usize {
    t.w.bases
        .iter()
        .filter(|&&b| b.hp != Some(0) && t.book.profile(b).services(false))
        .count()
}

/// A second pad only pays if two vehicles can actually enter it and its
/// neighbour. Do not commit the next delivery twice, or borrow money from
/// unfinished orders to build another empty pad.
fn affordable(t: &Turn, p: &Production, code: &str) -> bool {
    let Some(price) = p.quote(t, code, "building").filter(|&x| x > 0) else {
        return false;
    };
    let free =
        t.w.cash
            .unwrap_or_default()
            .saturating_sub(p.forecast(t, 192).committed.max(0))
            .saturating_sub(schedule::repair_reserve(t));
    free >= price.saturating_add(2 * crate::skills::INTAKE)
}

/// Both the routine maintenance bid and the speculative anti-drone bid
/// require a real ground workshop. MCV production has separate prerequisites.
fn offers<'a>(t: &Turn<'_, 'a>, p: &Production, extra: bool) -> Vec<&'a str> {
    if t.book
        .codes_of_kind(Kind::Repair)
        .iter()
        .any(|c| p.requested(c) && t.book.get(c, "building", 0, None).services(false))
    {
        return vec![];
    }
    t.w.offers
        .iter()
        .filter(|a| a["kind"] == "produce" && a["category"] == "building")
        .map(|a| text(a, "type"))
        .filter(|code| {
            !p.requested(code)
                && t.book.get(code, "building", 0, None).services(false)
                && (!extra || affordable(t, p, code))
        })
        .collect()
}

pub(super) fn request(t: &Turn, m: &Investment, p: &Production) -> Option<(u8, String)> {
    if !t.policy.knobs.on("clinic")
        || !t.policy.knobs.on("depot-repair")
        || m.selling
        || (m.imminent || industry::pressed(t)) && !industry::lull(t)
    {
        return None;
    }
    let damage =
        t.w.units
            .iter()
            .filter_map(|&u| crate::skills::casualty_loss(t, u))
            .sum();
    let demand = pads(damage);
    if demand == 0 {
        return None;
    }
    let n = count(t);
    if n >= demand {
        return None;
    }
    offers(t, p, n > 0)
        .into_iter()
        .min_by_key(|c| (p.quote(t, c, "building").unwrap_or(i32::MAX), *c))
        .map(|c| (237, c.to_owned()))
}

pub(super) fn precaution<'a>(t: &Turn<'_, 'a>, p: &Production) -> Vec<&'a str> {
    if !t.policy.knobs.on("depot-repair") || count(t) != 0 {
        return vec![];
    }
    offers(t, p, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
    };
    use serde_json::{Value, json};

    const RULES: &str = "[VehicleTypes]\n1=HTNK\n2=MINER\n3=BOAT\n\
        [HTNK]\nPrimary=Gun\nCost=900\nStrength=400\nSpeed=6\n\
        [MINER]\nPrimary=Gun\nHarvester=yes\nCost=1400\nStrength=1000\nSpeed=5\n\
        [BOAT]\nPrimary=Gun\nNaval=yes\nCost=900\nStrength=400\nSpeed=5\n\
        [Gun]\nDamage=65\nROF=60\nRange=6\n\
        [BuildingTypes]\n1=NADEPT\n2=YAGRND\n3=YAYARD\n4=WORKSHOP\n\
        [NADEPT]\nUnitRepair=yes\nStrength=1200\nCost=800\n\
        [YAGRND]\nGrinding=yes\nStrength=900\nCost=600\n\
        [YAYARD]\nNaval=yes\nUnitRepair=yes\nFactory=UnitType\nStrength=1200\nCost=1000\n\
        [WORKSHOP]\nUnitRepair=yes\nStrength=1200\nCost=650";

    fn view(cash: i32, vehicle: &str, offer: &str, pad: Option<&str>) -> Value {
        let units: Vec<_> = (0..7)
            .map(|i| {
                json!({"type":vehicle,"category":"vehicle",
            "id":format!("car{i}"),"x":12+i,"y":10,"health":20,"capabilities":["enter"]})
            })
            .collect();
        let mut v = json!({"frame":31040,"tick":1940,"rally":[10,10],"maxOrdersPerStep":2,
            "units":units,"buildings":[],"economy":{"credits":cash,"powerOutput":200,"powerDrain":100},
            "actions":[{"kind":"produce","id":"fix","type":offer,"category":"building"}],
            "production":[],"enemies":[],"terrain":[],"neutralBuildings":[]});
        if let Some(code) = pad {
            v["buildings"] =
                json!([{"id":"a","category":"building","type":code,"health":100,"x":10,"y":10}]);
        }
        v
    }

    fn ask(b: &Book, v: Value) -> Option<String> {
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, b);
        let intel = Intel::read(&w, b, Default::default());
        let map = Geography::default();
        let t = Turn {
            w: &w,
            book: b,
            ids: &ids,
            intel: &intel,
            map: &map,
            policy: Default::default(),
        };
        request(&t, &Investment::default(), &Production::default()).map(|p| p.1)
    }
    #[test]
    fn a_second_workshop_must_leave_money_to_treat_the_waiting_vehicles() {
        let b = compile(RULES);
        let recovery = |cash| ask(&b, view(cash, "HTNK", "NADEPT", Some("NADEPT")));
        assert_eq!(recovery(400), None);
        assert_eq!(recovery(800), None);
        assert_eq!(recovery(3400).as_deref(), Some("NADEPT"));
        assert_eq!(
            ask(&b, view(3400, "HTNK", "NADEPT", Some("YAYARD"))).as_deref(),
            Some("NADEPT")
        );
        assert_eq!(
            ask(&b, view(950, "HTNK", "NADEPT", None)).as_deref(),
            Some("NADEPT")
        );
    }
    #[test]
    fn a_land_workshop_requires_actual_vehicle_service_and_possible_patients() {
        let b = compile(RULES);
        for (fleet, offer) in [
            ("HTNK", "YAGRND"),
            ("HTNK", "YAYARD"),
            ("BOAT", "NADEPT"),
            ("MINER", "NADEPT"),
        ] {
            assert_eq!(
                ask(&b, view(4000, fleet, offer, None)),
                None,
                "{fleet} -> {offer}"
            );
        }
        assert_eq!(
            ask(&b, view(4000, "HTNK", "WORKSHOP", None)).as_deref(),
            Some("WORKSHOP")
        );
        let mut v = view(4000, "HTNK", "NADEPT", None);
        for u in v["units"].as_array_mut().unwrap() {
            u["capabilities"] = json!(["march"]);
        }
        assert_eq!(ask(&b, v), None);
    }

    #[test]
    fn scratches_do_not_pay_for_a_pad() {
        assert_eq!(pads(0), 0);
        assert_eq!(pads(600), 0, "one casualty can wait");
        assert_eq!(pads(1_300), 1);
        assert_eq!(pads(6_000), 2, "a queue of eight blocks one pad for long");
    }
}
