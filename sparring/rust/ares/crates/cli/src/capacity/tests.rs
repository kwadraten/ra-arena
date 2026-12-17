use super::*;
use crate::{
    geography::Geography,
    options::Policy,
    rules::{Book, tests::compile},
    strategic::Intel,
    tracking::Registry,
    world::World,
};

fn book() -> Book {
    compile(
        r#"
[General]
BuildSpeed=.7
MultipleFactory=.8
[BuildingTypes]
5=GACNST
6=NACNST
7=GAPILE
8=NAHAND
9=GAWEAP
10=NAWEAP
11=GAREFN
12=NAYARD
[GACNST]
Factory=BuildingType
[NACNST]
Factory=BuildingType
[GAPILE]
Cost=500
Power=-10
Factory=InfantryType
[NAHAND]
Cost=500
Power=-10
Factory=InfantryType
[GAWEAP]
Cost=2000
Power=-25
Factory=UnitType
[NAWEAP]
Cost=2000
Power=-25
Factory=UnitType
[GAREFN]
Cost=2000
DockUnload=yes
NumberOfDocks=1
[NAYARD]
Factory=UnitType
Naval=yes
[InfantryTypes]
10=E1
[E1]
Cost=200
[VehicleTypes]
10=MTNK
11=HTNK
[MTNK]
Cost=700
Prerequisite=GAWEAP
BuildTimeMultiplier=1.5
[HTNK]
Cost=900
BuildTimeMultiplier=1.3
"#,
    )
}

fn view(bases: &[&str], products: &[&str], cash: i32) -> Value {
    let buildings: Vec<_> = bases
        .iter()
        .enumerate()
        .map(|(i, code)| json!({"id":format!("b{i}"),"type":code,"x":i+1,"y":2}))
        .collect();
    let offers: Vec<_> = products
        .iter()
        .map(|&code| {
            let cat = match code {
                "E1" => "infantry",
                "HTNK" | "MTNK" => "vehicle",
                _ => "building",
            };
            json!({"id":code,"category":cat,"type":code,"kind":"produce"})
        })
        .collect();
    json!({"frame":0,"tick":0,"units":[],"rally":[8,7],"buildings":buildings,"enemies":[],
        "terrain":[],"neutralBuildings":[],"actions":offers,"production":[],
        "economy":{"credits":cash,"powerOutput":200,"powerDrain":100}})
}
fn run(b: &Book, v: &Value, p: &mut Production) -> Advice {
    let w = World::read(v).unwrap();
    let ids = Registry::default().advance(&w, b);
    let map = Geography::default();
    let policy = Policy::default();
    let intel = Intel::read(&w, b, policy);
    let t = Turn {
        w: &w,
        ids: &ids,
        map: &map,
        book: b,
        intel: &intel,
        policy,
    };
    p.observe(&t);
    assess(&t, p, Some("MTNK"), 1200)
}

#[test]
fn mixed_family_count_and_conditional_loss() {
    let b = book();
    let mut v = view(
        &[
            "GACNST", "NACNST", "GAPILE", "NAHAND", "GAWEAP", "NAWEAP", "NAYARD",
        ],
        &["GAREFN", "MTNK", "HTNK", "E1"],
        20000,
    );
    let mut p = Production::default();
    let a = run(&b, &v, &mut p);
    assert_eq!(a.lines, [[1, 1, 1, 12], [1, 1, 1, 8], [0; 4]]);
    assert_eq!(a.clocks[0][..4], [2, 18, 23, 14]);
    assert_eq!(a.clocks[1][..4], [2, 1, 2, 1]);
    assert_eq!(a.clocks[2], [2, 9, 12, 7, 1474]);
    assert_eq!(a.after_loss[2], [Some(0), Some(12), None]);
    // Lost foreign plant. The old offer also vanishes, despite a remaining vehicle lane.
    v["buildings"].as_array_mut().unwrap().remove(5);
    v["actions"].as_array_mut().unwrap().remove(2);
    v["frame"] = json!(16);
    let after = run(&b, &v, &mut p);
    assert_eq!(after.lines[1], [1, 1, 0, 0]);
    assert_eq!(after.clocks[2], [1, 12, 0, 9, 1106]);
    v["buildings"].as_array_mut().unwrap().remove(4);
    v["frame"] = json!(32);
    let none = run(&b, &v, &mut p);
    assert_eq!(none.clocks[2], [0; 5]);
    assert!(none.expand.is_none());
}

#[test]
fn losing_a_power_consumer_can_restore_the_remaining_period() {
    let mut v = view(&["GACNST", "GAWEAP", "NAWEAP"], &["MTNK", "NAWEAP"], 15000);
    v["economy"]["powerOutput"] = json!(80);
    let a = run(&book(), &v, &mut Production::default());
    assert_eq!(a.clocks[2][2], 15);
    assert_eq!(a.after_loss[2], [Some(0), Some(12), None]);
    assert!(a.strained);
}

#[test]
fn explicit_building_offers_without_private_rules_or_vehicle_offer() {
    let b = Book::default();
    for (actions, cash, expected) in [
        (vec!["GAPILE", "NAHAND"], 5000, Some("NAHAND")),
        (vec!["NAWEAP"], 5000, Some("NAWEAP")),
        (vec!["GAPILE"], 5000, None),
        (vec!["NAHAND"], 4000, None),
    ] {
        let v = view(&["GACNST", "NACNST", "GAWEAP", "GAPILE"], &actions, cash);
        let a = run(&b, &v, &mut Production::default());
        assert_eq!(a.extension.as_deref(), expected, "{v} {a:?}");
        assert_eq!(a.expand, None);
    }
}

#[test]
fn only_live_foreign_line_and_cash_recovery() {
    let b = book();
    for (gates, offers, cash, expected) in [
        (false, vec!["MTNK", "NAHAND"], 7000, Some("NAHAND")),
        (false, vec!["MTNK", "NAHAND"], 3300, None),
        (true, vec!["MTNK", "NAHAND"], 7000, None),
        (true, vec!["MTNK", "NAWEAP"], 7000, Some("NAWEAP")),
        (true, vec!["MTNK", "HTNK", "NAWEAP"], 7000, None),
        (true, vec!["MTNK"], 7000, None),
    ] {
        // Only foreign yard survives, allied vehicle production remains.
        let mut assets = vec!["NACNST", "GAWEAP", "GAREFN"];
        if gates {
            assets.push("NAHAND")
        }
        let v = view(&assets, &offers, cash);
        let a = run(&b, &v, &mut Production::default());
        assert_eq!(a.extension.as_deref(), expected, "{v} {a:?}");
    }
}

#[test]
fn power_and_economy_gate_expansion() {
    let b = book();
    let mut v = view(&["GACNST", "GAWEAP"], &["MTNK", "GAWEAP"], 25000);
    let mut p = Production::default();
    let a = run(&b, &v, &mut p);
    assert_eq!(a.expand.as_deref(), Some("GAWEAP"), "{a:?}");
    assert_eq!(a.output[0], [14, 18]);
    for (frame, out, cash, expected) in [
        (16, 110, 25000, false),
        (32, 70, 25000, true),
        (48, 200, 50, true),
        (64, 200, 3600, false),
    ] {
        v["frame"] = json!(frame);
        v["economy"]["powerOutput"] = json!(out);
        v["economy"]["credits"] = json!(cash);
        let a = run(&b, &v, &mut p);
        assert_eq!(a.strained, expected, "{a:?}");
        assert_eq!(a.expand, None, "{a:?}");
    }
    v["frame"] = json!(80);
    v["economy"]["credits"] = json!(25000);
    assert_eq!(run(&b, &v, &mut p).expand.as_deref(), Some("GAWEAP"));
}

#[test]
fn no_extra_production_on_commitments_pause_or_missing_data() {
    let mut v = view(&["GACNST", "GAWEAP"], &["MTNK", "GAWEAP"], 25000);
    let b = book();
    for state in ["paused", "building"] {
        v["production"] =
            json!([{"type":"MTNK","category":"vehicle","progress":0,"state":state,"queued":40}]);
        let a = run(&b, &v, &mut Production::default());
        assert!(a.cash[1] >= 41 * 700);
        assert!(a.expand.is_none());
    }
    v["production"] = json!([]);
    v["economy"]["powerDrain"] = Value::Null;
    assert!(run(&b, &v, &mut Production::default()).expand.is_none());
    assert!(
        run(&Book::default(), &v, &mut Production::default())
            .expand
            .is_none()
    );
}

#[test]
fn surplus_can_extend_past_four_production_lines() {
    let b = book();
    let mut v = view(
        &["GACNST", "GAWEAP", "GAWEAP", "GAWEAP", "GAWEAP"],
        &["MTNK", "GAWEAP"],
        50000,
    );
    v["economy"]["powerOutput"] = json!(400);
    v["economy"]["powerDrain"] = json!(100);
    let a = run(&b, &v, &mut Production::default());
    assert_eq!(a.expand.as_deref(), Some("GAWEAP"), "{a:?}");
    assert_eq!(a.clocks[2][0], 4);
}

#[test]
fn no_retroactive_speed_or_spending_the_last_future_deposit() {
    let mut f = Flow {
        bank: 700,
        period: 12,
        price: 700,
        ..Flow::default()
    };
    assert_eq!(f.count(0, 0, 12), 1);
    f.bank = 0;
    f.income = 700;
    assert_eq!(f.count(0, 0, 12), 0);
    f.bank = 700;
    f.first = HORIZON - 54 * 9;
    assert_eq!(f.count(0, f.first, 9), 1);
    assert_eq!(f.count(0, f.first + 1, 9), 0);
    assert_eq!(f.count(0, 0, 0), 0);
}

#[test]
fn infantry_expansion_requires_real_demand_and_vehicle_funding() {
    let mut v = view(
        &["GACNST", "GAWEAP", "GAPILE"],
        &["MTNK", "GAPILE", "E1"],
        8000,
    );
    let b = book();
    let mut p = Production::default();
    let units: Vec<_> = (0..6)
        .map(|i| json!({"id":format!("u{i}"),"type":"E1","x":3,"y":i}))
        .collect();
    v["units"] = json!(units);
    v["production"] =
        json!([{"category":"infantry","type":"E1","state":"building","progress":0,"queued":0}]);
    let mut a = run(&b, &v, &mut p);
    assert_eq!(a.expand, None);
    for i in 1..=16 {
        v["economy"]["credits"] = json!(8000 + 300 * i);
        v["frame"] = json!(i * 16);
        v["production"][0]["progress"] = json!((i % 6 * 8) * 100 / 54);
        a = run(&b, &v, &mut p);
    }
    assert_eq!(a.expand.as_deref(), Some("GAPILE"), "{a:?}");
    v["frame"] = json!(272);
    v["production"] = json!([]);
    assert_eq!(run(&b, &v, &mut p).expand, None);
}
