use super::*;
use serde_json::{Value, json};

fn book() -> Book {
    crate::rules::tests::compile(
        "[VehicleTypes]\n1=HTNK\n2=HARV\n[BuildingTypes]\n1=NACNST\n2=NAWEAP\n\
         [HTNK]\nStrength=400\nArmor=heavy\nSpeed=6\nCost=900\nPrimary=Gun\n\
         [HARV]\nStrength=600\nSpeed=4\nCost=1400\nHarvester=yes\nPrimary=Gun\n\
         [NACNST]\nStrength=1000\nConstructionYard=yes\n\
         [NAWEAP]\nStrength=1000\nCost=2000\nFactory=UnitType\n",
    )
}

/// What is expected of the rival after each step of 16 frames up to `end`.
/// He shows `code` between the frames of `shown`.
fn watch(country: &str, code: &str, shown: (u32, u32), end: u32, edit: fn(&mut Value)) -> Doubt {
    let b = book();
    let mut memory = Memory::default();
    let mut map = Geography::default();
    let mut last = Doubt::default();
    for frame in (0..=end).step_by(16) {
        let enemies = if (shown.0..shown.1).contains(&frame) {
            let kind = if code == "NAWEAP" {
                "building"
            } else {
                "vehicle"
            };
            json!([{"id":"e","type":code,"category":kind,"owner":"P2","x":50,"y":40,"health":100}])
        } else {
            json!([])
        };
        let mut v = json!({"tick":frame / 16,"frame":frame,"rally":[10,10],"units":[],
            "buildings":[{"id":"y","type":"NACNST","category":"building","x":5,"y":5,"health":100}],
            "players":[{"name":"P1","own":true,"defeated":false,"human":true,"country":"French"},
                       {"name":"P2","own":false,"defeated":false,"human":true,"country":country}],
            "allies":[],"enemies":enemies,"neutralBuildings":[],"actions":[],"production":[],
            "terrain":[],"exploredTerrain":[],"maxOrdersPerStep":64,
            "economy":{"credits":5000,"powerOutput":100,"powerDrain":20}});
        edit(&mut v);
        let w = World::read(&v).unwrap();
        map.update(&w);
        let mut i = Intel::read(&w, &b, Policy::default());
        memory.observe(&w, &map, &b, &mut i, Policy::default());
        last = i.knowledge.doubts.get("P2").copied().unwrap_or_default();
    }
    last
}

const SAME: fn(&mut Value) = |_| {};

#[test]
fn a_tank_that_drove_away_is_not_forgotten() {
    // As in the match: one heavy tank for a moment, and nothing afterwards.
    let d = watch("French", "HTNK", (6_144, 6_400), 10_240, SAME);
    assert!(d.armored && d.hidden >= 2_700, "{d:?}");
    // His factory says the same as his tank. His harvester does not.
    assert!(watch("French", "NAWEAP", (3_200, 3_216), 4_800, SAME).armored);
    assert!(!watch("French", "HARV", (3_200, 3_216), 4_800, SAME).armored);
}

#[test]
fn a_rival_whom_nobody_met_still_earns_and_trains() {
    let d = watch("Arabs", "HTNK", (0, 0), 7_200, SAME);
    assert!(d.armored && d.hidden >= 2_700, "{d:?}");
    assert!(
        !watch("Arabs", "HTNK", (0, 0), 6_400, SAME).armored,
        "early"
    );
    assert!(!watch("French", "HTNK", (0, 0), 7_200, SAME).armored);
}

#[test]
fn neither_allies_nor_the_defeated_are_doubted() {
    let gone: fn(&mut Value) = |v| v["players"][1]["defeated"] = json!(true);
    assert_eq!(
        watch("Arabs", "HTNK", (0, 0), 7_200, gone),
        Doubt::default()
    );
    let ally: fn(&mut Value) = |v| v["allies"] = json!(["P2"]);
    assert_eq!(
        watch("Arabs", "HTNK", (0, 0), 7_200, ally),
        Doubt::default()
    );
}
