use super::*;
use crate::rules::tests::compile;
fn situation(overrides: &str) -> (Bot, Value) {
    let cfg = format!(
        "[APOC]\nCrusher=yes\nSpeed=8\n[Gun]\nROF=70\n[I]\nArmor=none\nCost=500\nStrength=130\n[BASE]\nCost=1000\nStrength=5000\n{overrides}"
    );
    let b = Bot {
        book: compile(&cfg),
        ..Bot::default()
    };
    let mut v = view();
    v["units"] = json!([
        obj("a", "APOC", 4),
        obj("b", "APOC", 5),
        obj("c", "APOC", 6)
    ]);
    for u in v["units"].as_array_mut().unwrap() {
        u["category"] = json!("vehicle");
        u["health"] = json!(100);
        u["capabilities"] = json!(["move_target", "march"]);
    }
    v["enemies"] = json!([obj("structure", "BASE", 10), obj("foot", "I", 7)]);
    v["enemies"][0]["category"] = json!("building");
    v["enemies"][1]["category"] = json!("infantry");
    v["exploredTerrain"] = json!([{"x":2,"y":7,"cells":"gggggggggggg"}]);
    v["actions"] = json!(
        ["a", "b", "c"]
            .map(|u| json!({"id":format!("hit{u}"),"unit":u,"kind":"attack","target":"structure"}))
    );
    (b, v)
}

fn bfrt_situation(overrides: &str) -> (Bot, Value) {
    let cfg = format!(
        "[VehicleTypes]
4=BFRT
5=HTNK
[BFRT]
OmniCrusher=yes
Speed=4
Strength=900
Cost=2000
Primary=Gun
[HTNK]
Strength=400
Armor=heavy
Speed=8
[Gun]
Damage=50
Range=6
ROF=70
Warhead=WH
Projectile=P
[WH]
Verses=25%,0%,100%,100%,100%,100%,100%
[P]
AA=no
[BASE]
Cost=1000
Strength=5000
{overrides}"
    );
    let b = Bot {
        book: compile(&cfg),
        ..Bot::default()
    };
    let mut v = view();
    v["units"] = json!([obj("bf", "BFRT", 4)]);
    v["units"][0]["category"] = json!("vehicle");
    v["units"][0]["health"] = json!(100);
    v["units"][0]["capabilities"] = json!(["move_target", "march"]);
    v["enemies"] = json!([obj("structure", "BASE", 10), obj("tank", "HTNK", 7)]);
    v["enemies"][0]["category"] = json!("building");
    v["enemies"][1]["category"] = json!("vehicle");
    v["exploredTerrain"] = json!([{"x":2,"y":7,"cells":"gggggggggggg"}]);
    v["actions"] = json!([{"id":"hitstructure","unit":"bf","kind":"attack","target":"structure"}]);
    (b, v)
}

#[test]
fn omni_crusher_vehicle_targets_can_be_crossed_but_resistants_cannot() {
    let (mut bot, v) = bfrt_situation("");
    let actions = bot.decide(&v).unwrap();
    assert!(
        actions.iter().any(|s| s.contains("move_target:bf:tank")),
        "{actions:?}"
    );
    let (mut bot, v) = bfrt_situation(
        "[HTNK]
OmniCrushResistant=yes",
    );
    let actions = bot.decide(&v).unwrap();
    assert!(
        !actions.iter().any(|s| s.contains("move_target:")),
        "{actions:?}"
    );
}

#[test]
fn dense_infantry_opens_crossing_for_multiple_armor() {
    let (mut bot, mut v) = situation("");
    for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
        u["y"] = json!(5 + i);
    }
    v["enemies"] = json!([
        obj("structure", "BASE", 10),
        obj("f0", "I", 7),
        obj("f1", "I", 7),
        obj("f2", "I", 7),
        obj("f3", "I", 8),
        obj("f4", "I", 8),
        obj("f5", "I", 8)
    ]);
    v["enemies"][0]["category"] = json!("building");
    v["enemies"][0]["y"] = json!(7);
    for j in 1..7 {
        v["enemies"][j]["category"] = json!("infantry");
        v["enemies"][j]["y"] = json!(5 + (j - 1) % 3);
    }
    v["exploredTerrain"] = json!([
        {"x":2,"y":5,"cells":"gggggggggggg"},
        {"x":2,"y":6,"cells":"gggggggggggg"},
        {"x":2,"y":7,"cells":"gggggggggggg"}
    ]);
    let actions = bot.decide(&v).unwrap();
    let crosses = actions
        .iter()
        .filter(|s| s.contains("move_target:"))
        .count();
    assert!(crosses >= 2, "{actions:?}");
}

#[test]
fn temporary_one_vehicle_diversion_uses_current_object_then_rejoins() {
    let (mut bot, mut v) = situation("");
    let actions = bot.decide(&v).unwrap();
    assert_eq!(
        actions.iter().filter(|s| s.starts_with("hit")).count(),
        2,
        "{actions:?}"
    );
    assert!(
        actions.contains(&"r:0:move_target:c:foot".to_owned()),
        "{actions:?}"
    );
    advance(&mut v, 1); // x
    v["enemies"][1]["id"] = json!("renamed");
    let pending = bot.decide(&v).unwrap();
    assert!(pending.is_empty(), "{pending:?}");
    advance(&mut v, 2);
    v["enemies"].as_array_mut().unwrap().pop();
    assert_eq!(bot.decide(&v).unwrap(), ["hitc"]);
}
#[test]
fn unknown_deployment_low_health_illegal_or_no_budget_preserves_siege() {
    for change in [
        "[APOC]\nCrusher=no",
        "[I]\nCrushable=no",
        "[I]\nDeployedCrushable=no",
        "[I]\nBalloonHover=yes",
        "low",
        "hidden",
        "none",
        "budget",
    ] {
        let (mut b, mut v) = situation(if change.starts_with('[') { change } else { "" });
        match change {
            "low" => {
                for u in v["units"].as_array_mut().unwrap() {
                    u["health"] = json!(40);
                }
            }
            "hidden" => v["exploredTerrain"] = json!([]),
            "none" => {
                for u in v["units"].as_array_mut().unwrap() {
                    u["capabilities"] = json!([]);
                }
            }
            "budget" => b.policy.budget.free = 0,
            _ => {}
        }
        let actions = b.decide(&v).unwrap();
        assert_eq!(
            actions.iter().filter(|s| s.starts_with("hit")).count(),
            3,
            "{change} {actions:?}"
        );
    }
}
#[test]
fn denied_cross_is_retried_with_fresh_alias_and_stall_releases() {
    let (mut b, mut v) = situation("");
    v["maxOrdersPerStep"] = json!(0);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 1);
    v["maxOrdersPerStep"] = json!(4);
    v["enemies"][1]["id"] = json!("new");
    assert!(
        b.decide(&v)
            .unwrap()
            .contains(&"r:1:move_target:c:new".into())
    );
    advance(&mut v, 3);
    let orders = b.decide(&v).unwrap();
    assert!(orders.contains(&"hitc".into()), "{orders:?}");
}
#[test]
fn cell_fallback_must_aim_beyond_foot_and_have_visible_landing() {
    let (mut b, mut v) = situation("");
    for u in v["units"].as_array_mut().unwrap() {
        u["capabilities"] = json!(["march"]);
    }
    let orders = b.decide(&v).unwrap();
    assert!(orders.contains(&"r:0:march:c:8:7".into()), "{orders:?}");
}

fn tank(id: &str, x: i32, y: i32) -> Value {
    let mut u = obj(id, "APOC", x);
    u["y"] = json!(y);
    u["category"] = json!("vehicle");
    u["health"] = json!(100);
    u["capabilities"] = json!(["move_target", "march"]);
    u
}

fn soldier(id: &str, x: i32, y: i32) -> Value {
    let mut u = obj(id, "I", x);
    u["y"] = json!(y);
    u["category"] = json!("infantry");
    u
}

#[test]
fn crush_reach_uses_squared_cell_distance() {
    let (mut bot, mut v) = situation("");
    v["units"] = json!([tank("a", 4, 7)]);
    v["actions"] = json!([{"id":"hita","unit":"a","kind":"attack","target":"structure"}]);
    // Four cells away: squared distance 16 used to exceed the default reach 10.
    v["enemies"] = json!([obj("structure", "BASE", 10), soldier("foot", 8, 7)]);
    v["enemies"][0]["category"] = json!("building");
    let actions = bot.decide(&v).unwrap();
    assert!(
        actions.iter().any(|s| s == "r:0:move_target:a:foot"),
        "{actions:?}"
    );
}

#[test]
fn firefight_allows_concurrent_crushers_and_keeps_others_firing() {
    let (mut bot, mut v) = situation("");
    v["units"] = json!([tank("a", 4, 5), tank("b", 4, 7)]);
    let mut foe = obj("foe", "APOC", 7);
    foe["category"] = json!("vehicle");
    foe["health"] = json!(100);
    v["enemies"] = json!([soldier("f1", 7, 5), foe]);
    v["enemies"][1]["y"] = json!(7);
    v["exploredTerrain"] = json!([
        {"x":2,"y":5,"cells":"gggggggggggg"},
        {"x":2,"y":6,"cells":"gggggggggggg"},
        {"x":2,"y":7,"cells":"gggggggggggg"}
    ]);
    v["actions"] = json!([
        {"id":"hita","unit":"a","kind":"attack","target":"foe"},
        {"id":"hitb","unit":"b","kind":"attack","target":"foe"}
    ]);
    let actions = bot.decide(&v).unwrap();
    assert!(
        actions.iter().any(|s| s == "r:0:move_target:a:f1"),
        "{actions:?}"
    );
    assert!(actions.iter().any(|s| s == "hitb"), "{actions:?}");
    advance(&mut v, 1);
    v["units"] = json!([tank("a", 4, 5), tank("c", 4, 6)]);
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(soldier("f3", 10, 6));
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"hitc","unit":"c","kind":"attack","target":"f3"}));
    let next = bot.decide(&v).unwrap();
    assert!(next.iter().any(|s| s == "r:1:move_target:c:f3"), "{next:?}");
}

#[test]
fn unknown_own_health_does_not_block_crossing() {
    let (mut bot, mut v) = situation("");
    for u in v["units"].as_array_mut().unwrap() {
        u.as_object_mut().unwrap().remove("health");
    }
    let actions = bot.decide(&v).unwrap();
    assert!(
        actions.iter().any(|s| s.contains("move_target:")),
        "{actions:?}"
    );
}
