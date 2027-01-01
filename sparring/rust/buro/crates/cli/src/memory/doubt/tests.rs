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
    under(Policy::default(), country, code, shown, end, edit)
}

fn under(
    policy: Policy,
    country: &str,
    code: &str,
    shown: (u32, u32),
    end: u32,
    edit: fn(&mut Value),
) -> Doubt {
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
        let mut i = Intel::read(&w, &b, policy);
        memory.observe(&w, &map, &b, &mut i, policy);
        last = i.knowledge.doubts.get("P2").copied().unwrap_or_default();
    }
    last
}

const SAME: fn(&mut Value) = |_| {};

#[test]
fn a_submerged_launcher_can_outlast_a_clear_view_of_the_water() {
    let clear: fn(&mut Value) = |v| {
        v["exploredTerrain"] = json!(
            (38..43)
                .map(|y| json!({"x":48,"y":y,"cells":"iiiii"}))
                .collect::<Vec<_>>()
        );
        if let Some(ship) = v["enemies"].get_mut(0) {
            ship["category"] = json!("naval");
        }
    };
    let count = |code, end| watch("YuriCountry", code, (16, 32), end, clear).sieges;
    assert_eq!(count("BSUB", 32), 1);
    assert_eq!(count("SUB", 32), 0);
    assert_eq!(count("DRED", 16), 1);
    assert_eq!(count("DRED", 32), 0);
    assert_eq!(count("BSUB", 6_400), 0);
}

#[test]
fn a_volley_proves_one_launcher_and_does_not_add_to_seen_hulls() {
    let count = |code, edit| watch("YuriCountry", code, (16, 32), 16, edit).sieges;
    for code in ["CMISL", "DMISL", "HORNET"] {
        assert_eq!(count(code, SAME), 1, "{code}");
    }
    for code in ["V3ROCKET", "ASW", "SUB"] {
        assert_eq!(count(code, SAME), 0, "{code}");
    }
    assert_eq!(count("CMISL", |v| v["allies"] = json!([{"owner":"P2"}])), 0);
    assert_eq!(
        count("CMISL", |v| {
            if let Some(missile) = v["enemies"].get_mut(0) {
                missile["health"] = json!(0);
            }
        }),
        0
    );
    let salvo: fn(&mut Value) = |v| {
        if v["frame"] == 16 {
            v["enemies"].as_array_mut().unwrap().extend((0..2).map(|i| {
                json!({"id":format!("m{i}"),"type":"CMISL","category":"aircraft",
                    "owner":"P2","x":41+i,"y":40,"health":100})
            }));
        }
    };
    assert_eq!(count("SUB", salvo), 1);
    assert_eq!(count("BSUB", salvo), 1);
}

#[test]
fn launcher_rules_can_rename_the_payload() {
    let b = crate::rules::tests::compile(
        "[VehicleTypes]\n1=BSUB\n[BSUB]\nNaval=yes\nUnderwater=yes\nSpawns=TEST\nSpawnsNumber=2\nSpawnRegenRate=90\n[AircraftTypes]\n1=TEST\n[TEST]\nSpawned=yes\nMissileSpawn=yes",
    );
    let mut v = json!({"tick":1,"frame":16,"rally":[8,8],"units":[],"buildings":[],
        "enemies":[{"id":"e","type":"TEST","owner":"foe","category":"aircraft","x":15,"y":8}],
        "neutralBuildings":[],"actions":[],"production":[],"terrain":[]});
    let seen = |v: &Value, owner| volley(&World::read(v).unwrap(), &b, owner);
    assert!(seen(&v, "foe"));
    assert!(!seen(&v, "other"));
    v["enemies"][0]["type"] = json!("CMISL");
    assert!(!seen(&v, "foe"));
}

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

#[test]
fn nine_tanks_in_the_fog_are_still_nine_tanks() {
    let herd: fn(&mut Value) = |v| {
        if v["enemies"].as_array().is_some_and(|e| !e.is_empty()) {
            v["enemies"] = json!(
                (0..9)
                    .map(
                        |i| json!({"id":format!("e{i}"),"type":"HTNK","category":"vehicle",
                    "owner":"P2","x":50 + 2 * i,"y":40,"health":100})
                    )
                    .collect::<Vec<_>>()
            );
        }
    };
    let d = watch("Arabs", "HTNK", (8_000, 8_160), 9_600, herd);
    assert!((6_300..=8_100).contains(&d.fleet), "{d:?}");
    // The memory fades, and somebody who showed none has no fleet.
    let late = watch("Arabs", "HTNK", (8_000, 8_160), 20_000, herd);
    assert!(late.fleet < d.fleet / 3, "{late:?}");
    assert_eq!(watch("Arabs", "HTNK", (0, 0), 9_600, SAME).fleet, 0);
}

#[test]
fn a_single_harvester_in_sight_does_not_make_him_poor() {
    let unseen = watch("Arabs", "HTNK", (0, 0), 9_600, SAME);
    let one = watch("Arabs", "HARV", (9_000, 9_600), 9_600, SAME);
    assert!(one.hidden * 10 >= unseen.hidden * 8, "{one:?} {unseen:?}");
    assert_eq!((at_least(300, 700), at_least(900, 700)), (0, 900));
}

#[test]
fn tanks_that_wait_at_home_add_up() {
    // As in the match: one was met at 6,144, and ten stood there at 12,288.
    let d = watch("Arabs", "HTNK", (6_144, 6_400), 12_288, SAME);
    assert!((6_300..=11_000).contains(&d.hidden), "{d:?}");
    let much_later = watch("Arabs", "HTNK", (6_144, 6_400), 30_000, SAME);
    assert!(much_later.hidden <= 12_000, "he uses them: {much_later:?}");
    // Before anybody can have gathered a fleet nothing changes.
    let policy = crate::options::Options::parse(["--ablate", "long-stock"].map(Into::into))
        .unwrap()
        .policy;
    let old = |end| under(policy, "Arabs", "HTNK", (6_144, 6_400), end, SAME);
    assert_eq!(
        old(7_200),
        watch("Arabs", "HTNK", (6_144, 6_400), 7_200, SAME)
    );
    assert!(old(12_288).hidden < 4_500);
}
