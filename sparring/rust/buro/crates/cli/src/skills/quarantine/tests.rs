use super::*;
use crate::{
    execute::resolve, geography::Geography, options::Options, rules::tests::compile,
    strategic::Intel, tracking::Registry,
};
use serde_json::{Value, json};

fn scene() -> Value {
    json!({
        "frame":640,"tick":40,"rally":[10,7],"maxOrdersPerStep":4,
        "units":[
            {"id":"gun","type":"APOC","category":"vehicle","x":9,"y":7,"health":100,"weaponReady":true,"parasite":false,"veterancy":0},
            {"id":"tank","type":"APOC","category":"vehicle","x":11,"y":7,"health":5,"parasite":true,"veterancy":0},
            {"id":"peer","type":"APOC","category":"vehicle","x":13,"y":7,"health":100,"parasite":false}
        ],
        "actions":[{"id":"force","unit":"gun","kind":"force_attack","target":"tank"}],
        "enemies":[],"exploredTerrain":[],"terrain":[],"buildings":[],
        "neutralBuildings":[],"production":[]
    })
}

fn attempt(v: &Value, rule: &str, case: &str) -> Vec<String> {
    let book = compile(&format!(
        "[APOC]\nStrength=400\n[Gun]\nDamage=100\n[P]\nInviso=yes\n[Jump]\nROF=60\n[DRON]\nSuppressionThreshold=5\n{rule}"
    ));
    let w = World::read(v).unwrap();
    let policy = if case == "ablate" {
        Options::parse(["--ablate".into(), "parasite-denial".into()])
            .unwrap()
            .policy
    } else {
        Default::default()
    };
    let ids = Registry::default().advance(&w, &book);
    let map = Geography::default();
    let intel = Intel::read(&w, &book, policy);
    let t = Turn {
        w: &w,
        ids: &ids,
        book: &book,
        intel: &intel,
        policy,
        map: &map,
    };
    let mut tasks = Activity::default();
    let host = w.units[1];
    if case == "repairing" {
        tasks.occupied.insert(ids.id(host));
    }
    if case == "busy" {
        tasks.occupied.insert(ids.id(w.units[0]));
    }
    if case == "rider" {
        tasks.riders.insert(ids.id(w.units[0]), "I".to_owned());
    }
    let before = tasks.occupied.clone();
    let mut plan = Vec::new();
    let mut manager = Manager::default();
    let risk = if case == "suspected" {
        Exposure::Suspected(Damage {
            near: w.frame,
            hits: 2,
            last: Some(w.frame),
        })
    } else {
        Exposure::Reported
    };
    manager.risk.insert(ids.id(host), risk);
    manager.quarantine(&t, &mut tasks, &mut plan);
    let orders = resolve(&w, plan);
    if orders.is_empty() {
        assert_eq!(before, tasks.occupied, "{case}: unused reservations");
    } else {
        assert!(
            tasks.occupied.contains(&ids.id(w.units[0])) && tasks.occupied.contains(&ids.id(host))
        );
        assert!(!tasks.occupied.contains(&ids.id(w.units[2])));
    }
    assert_eq!(tasks.verified, 0, "a proposal is not a kill");
    orders
}

#[test]
fn a_final_shot_requires_current_infection_and_a_doomed_host() {
    let v = scene();
    assert_eq!(attempt(&v, "", "confirmed"), ["force"]);
    for case in ["suspected", "busy", "rider", "repairing", "ablate"] {
        assert!(attempt(&v, "", case).is_empty(), "{case}");
    }
    for (actor, key, value) in [
        (1, "parasite", json!(false)),
        (1, "parasite", Value::Null),
        (1, "health", json!(10)),
        (1, "health", Value::Null),
        (1, "veterancy", json!(1)),
        (1, "veterancy", Value::Null),
        (1, "veterancy", json!(2)),
        (1, "type", json!("UNKNOWN")),
        (1, "type", json!("HARV")),
        (0, "x", json!(1)),
        (0, "veterancy", Value::Null),
        (0, "veterancy", json!(2)),
        (0, "weaponReady", json!(false)),
        (2, "mode", json!("repair")),
    ] {
        let mut changed = v.clone();
        changed["units"][actor][key] = value.clone();
        assert!(
            attempt(&changed, "", "").is_empty(),
            "u{actor} {key}={value}"
        );
    }
    let mut unavailable = v.clone();
    unavailable["actions"][0]["target"] = json!("stale");
    assert!(attempt(&unavailable, "", "").is_empty());
    unavailable["actions"] = v["actions"].clone();
    unavailable["maxOrdersPerStep"] = json!(0);
    assert!(attempt(&unavailable, "", "").is_empty());
    unavailable["maxOrdersPerStep"] = json!(1);
    assert_eq!(attempt(&unavailable, "", ""), ["force"]);
}

#[test]
fn only_two_current_susceptible_peers_can_justify_the_shot() {
    for (key, value) in [
        ("x", json!(21)),
        ("health", json!(0)),
        ("parasite", Value::Null),
        ("parasite", json!(true)),
        ("type", json!("HARV")),
        ("type", json!("UNKNOWN")),
    ] {
        let mut v = scene();
        v["units"][2][key] = value.clone();
        let immune = "[HARV]\nStrength=100\nArmor=heavy\nParasiteable=no";
        assert!(attempt(&v, immune, "").is_empty(), "peer {key}={value}");
        v["units"][2] = scene()["units"][2].clone();
        assert_eq!(attempt(&v, immune, ""), ["force"], "restored {key}");
    }
}

#[test]
fn an_ambiguous_payload_cannot_authorize_using_the_unloaded_profiles() {
    for actor in [0, 1] {
        let mut v = scene();
        let carrier = "[APOC]\nPassengers=1";
        for i in [0, 1] {
            v["units"][i]["occupants"] = json!(0);
        }
        for (key, value) in [
            ("occupants", Value::Null),
            ("occupants", json!(1)),
            ("passengers", json!([{"type":"I"}])),
            ("passengerSizeUsed", json!(1)),
        ] {
            let mut blocked = v.clone();
            blocked["units"][actor][key] = value.clone();
            assert!(
                attempt(&blocked, carrier, "").is_empty(),
                "u{actor} {key}={value}"
            );
        }
        assert_eq!(attempt(&v, carrier, ""), ["force"], "u{actor} unloaded");
    }
    for rule in ["[APOC]\nArmor=unknown", "[APOC]\nStrength=0"] {
        assert!(attempt(&scene(), rule, "").is_empty(), "{rule}");
    }
    assert_eq!(attempt(&scene(), "", ""), ["force"]);
}

#[test]
fn denial_uses_the_loaded_rules_for_suppression_and_splash() {
    for rule in [
        "[DRON]\nSuppressionThreshold=100",
        "[WH]\nCellSpread=2",
        "[Gun]\nDamage=20",
        "[Gun]\nBurst=2",
        "[Gun]\nMinimumRange=3",
        "[P]\nInaccurate=yes",
        "[APOC]\nPassengers=2",
        "[WH]\nSonic=yes",
    ] {
        assert!(attempt(&scene(), rule, "").is_empty(), "{rule}");
    }
}

#[test]
fn a_small_impact_requires_a_stationary_carrier_with_room_to_spare() {
    let mut v = scene();
    v["units"][0]["x"] = json!(8);
    v["units"][1]["moving"] = json!(false);
    v["units"][2]["x"] = json!(15);
    v["allies"] = json!([]);
    let shell = "[WH]\nCellSpread=.3\n[Gun]\nSpeed=40\n[P]\nInviso=no\nArcing=yes\n[AudioVisual]\nGravity=6";
    assert_eq!(attempt(&v, shell, ""), ["force"]);
    for (key, value) in [
        ("busy", json!(true)),
        ("unseen", Value::Null),
        ("adjacent", json!(12)),
        ("moving_room", json!(13)),
        ("friends", json!(["ally"])),
        ("unknown", Value::Null),
    ] {
        let mut blocked = v.clone();
        match key {
            "busy" | "unseen" => blocked["units"][1]["moving"] = value,
            "adjacent" | "moving_room" => blocked["units"][2]["x"] = value,
            _ => blocked["allies"] = value,
        }
        assert!(attempt(&blocked, shell, "").is_empty(), "{key}");
    }
    for name in ["buildings", "neutralBuildings"] {
        let mut blocked = v.clone();
        blocked[name] = json!([{"type":"PLANT","category":"building","id":"plant",
                                 "x":11,"y":8,"health":100}]);
        assert!(attempt(&blocked, shell, "").is_empty(), "{name}");
    }
    for unsafe_rule in [
        "[WH]\nCellSpread=.6",
        "[Gun]\nRadLevel=10",
        "[AudioVisual]\nGravity=1",
    ] {
        let rule = format!("{shell}\n{unsafe_rule}");
        assert!(attempt(&v, &rule, "").is_empty(), "{unsafe_rule}");
    }
    assert_eq!(attempt(&v, shell, ""), ["force"]);
}
