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
    advance(&mut v, 1);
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
