use super::*;
use crate::rules::tests::compile;

fn bot() -> Bot {
    Bot {
        book: compile(
            "[BuildingTypes]\n3=TOWER\n4=DEPOT\n[VehicleTypes]\n4=MIMIC\n5=PRISM\n[InfantryTypes]\n3=TECH\n4=SCOUT\n[TOWER]\nPrimary=Beam\nPower=-40\nPowered=yes\nStrength=600\nArmor=wood\n[Beam]\nDamage=125\nROF=60\nRange=8\nProjectile=P\n[DEPOT]\nSpyable=yes\nCapturable=yes\n[TECH]\nEngineer=yes\nStrength=75\nCost=500\n[SCOUT]\nAgent=yes\nInfiltrate=yes\nCost=1000\nStrength=90\n[MIMIC]\nCanDisguise=yes\nDisguiseWhenStill=yes\nStrength=180\nPrimary=Gun\nSpeed=6\n[PRISM]\nCost=1200\nStrength=110\nPrimary=Laser\n[Laser]\nDamage=150\nRange=9\nROF=40\n[DRON]\nStrength=100\nCost=500\n",
        ),
        ..Default::default()
    }
}
fn object(id: &str, code: &str, x: i32, category: &str) -> Value {
    let mut o = obj(id, code, x);
    o["health"] = json!(100);
    o["category"] = json!(category);
    o
}
fn aim(id: &str, b: &str, k: &str, e: &str) -> Value {
    json!({"id":id,"kind":k,"unit":b,"target":e})
}
fn scenario(code: &str) -> Value {
    let mut v = view();
    v["buildings"] = json!([
        object("t", "TOWER", 8, "building"),
        object("b", "DEPOT", 5, "building")
    ]);
    let category = if matches!(code, "SCOUT" | "TECH") {
        "infantry"
    } else {
        "vehicle"
    };
    v["enemies"] = json!([
        object("h", "APOC", 10, "vehicle"),
        object("e", code, 12, category)
    ]);
    v["actions"] = json!([
        aim("tank", "t", "attack", "h"),
        aim("plain", "t", "attack", "e"),
        aim("force", "t", "force_attack", "e")
    ]);
    v
}
#[test]
fn static_guns_prefer_visible_intruders_fragile_support_and_parasites() {
    for (code, expected) in [
        ("TECH", "plain"),
        ("SCOUT", "force"),
        ("MIMIC", "force"),
        ("DRON", "plain"),
        ("PRISM", "plain"),
    ] {
        let v = scenario(code);
        assert_eq!(bot().decide(&v).unwrap(), [expected], "{code}");
    }
}
#[test]
fn mobile_uses_distinct_current_forced_offer_for_a_recognized_enemy() {
    for (code, expected) in [("SCOUT", "force"), ("MIMIC", "force"), ("PRISM", "plain")] {
        let mut v = scenario(code);
        v["buildings"] = json!([]);
        v["units"] = json!([object("t", "APOC", 8, "vehicle")]);
        v["actions"] = json!([
            aim("plain", "t", "attack", "e"),
            aim("force", "t", "force_attack", "e")
        ]);
        assert_eq!(bot().decide(&v).unwrap(), [expected], "{code}");
    }
}
#[test]
fn absent_permission_hidden_target_neutral_power_and_immunity_are_negative_gates() {
    for denied in [
        "missing",
        "neutral",
        "power",
        "gone",
        "wrong_subject",
        "no_shot",
    ] {
        let mut v = scenario("SCOUT");
        v["actions"] = json!([aim("force", "t", "force_attack", "e")]);
        match denied {
            "missing" => v["actions"] = json!([]),
            "neutral" => {
                v["neutralBuildings"] = json!([v["enemies"][1]]);
                v["enemies"] = json!([]);
            }
            "power" => v["economy"]["powerOutput"] = json!(0),
            "gone" => v["enemies"] = json!([]),
            "wrong_subject" => v["actions"][0]["unit"] = json!("lost"),
            "no_shot" => v["buildings"][0]["type"] = json!("BASE"),
            _ => unreachable!(),
        }
        assert!(bot().decide(&v).unwrap().is_empty(), "{denied}");
    }
}
#[test]
fn submitted_only_lock_prevents_repeated_resets_and_retries_after_budget_loss() {
    let mut v = scenario("TECH");
    let mut b = bot();
    v["maxOrdersPerStep"] = json!(0);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 1);
    v["maxOrdersPerStep"] = json!(2);
    v["actions"][1]["id"] = json!("trial");
    assert_eq!(b.decide(&v).unwrap(), ["trial"]);
    advance(&mut v, 2);
    v["actions"][1]["id"] = json!("fresh");
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 3);
    v["enemies"] = json!([object("h", "APOC", 10, "vehicle")]);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 4);
    v["enemies"] = json!([object("again", "TECH", 12, "infantry")]);
    v["actions"] = json!([aim("reacquired", "t", "attack", "again")]);
    assert_eq!(b.decide(&v).unwrap(), ["reacquired"]);
    advance(&mut v, 16);
    v["actions"][0]["id"] = json!("updated");
    assert_eq!(b.decide(&v).unwrap(), ["updated"]);
}
#[test]
fn two_guns_split_a_lethal_salvo_but_keep_firing_if_no_alternative() {
    let mut v = scenario("TECH");
    v["enemies"][0]["health"] = json!(20);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(object("t2", "TOWER", 9, "building"));
    v["actions"].as_array_mut().unwrap().extend([
        aim("other", "t2", "attack", "e"),
        aim("heavy", "t2", "attack", "h"),
    ]);
    let result = bot().decide(&v).unwrap();
    assert_eq!(result, ["plain", "heavy"]);
    v["actions"] = json!([
        aim("first", "t", "attack", "e"),
        aim("second", "t2", "attack", "e")
    ]);
    assert_eq!(bot().decide(&v).unwrap(), ["first", "second"]);
}

#[test]
fn without_an_emergency_leave_the_gun_on_automatic_acquisition() {
    let mut v = scenario("TECH");
    v["enemies"] = json!([object("h", "APOC", 10, "vehicle")]);
    v["actions"] = json!([aim("tank", "t", "attack", "h")]);
    assert!(bot().decide(&v).unwrap().is_empty());
    v["enemies"][0]["health"] = json!(0);
    assert_eq!(bot().decide(&v).unwrap(), ["tank"]);
}

#[test]
fn recent_disguise_requires_the_matching_authorized_sample_and_clear_ground() {
    for case in [
        "mirage",
        "spy",
        "never_seen",
        "stale",
        "different",
        "friend",
        "neutral",
        "ally",
        "unseen",
        "no_offer",
    ] {
        let mut b = bot();
        let mut v = scenario(if case == "spy" { "SCOUT" } else { "MIMIC" });
        v["actions"] = json!([]);
        v["terrain"] = json!([{"x":12,"y":7,"kind":0}]);
        if case == "never_seen" {
            v["enemies"] = json!([]);
        }
        b.decide(&v).unwrap();
        advance(&mut v, if case == "stale" { 6 } else { 1 });
        v["enemies"] = json!([]);
        v["actions"] = json!([{"id":"cell","kind":"force_attack","unit":"t","x":12,"y":7}]);
        match case {
            "unseen" => v["terrain"] = json!([]),
            "no_offer" => v["actions"] = json!([]),
            "friend" => v["units"] = json!([object("u", "APOC", 12, "vehicle")]),
            "ally" => v["allies"] = json!([object("u", "APOC", 12, "vehicle")]),
            "neutral" => v["neutralBuildings"] = json!([object("n", "BASE", 12, "building")]),
            "different" => v["actions"][0]["x"] = json!(11),
            _ => (),
        }
        let orders = b.decide(&v).unwrap();
        assert_eq!(
            orders.contains(&"cell".to_owned()),
            matches!(case, "mirage" | "spy"),
            "{case}"
        );
        advance(&mut v, 8);
        assert!(
            !b.decide(&v).unwrap().contains(&"cell".to_owned()),
            "{case}"
        );
    }
}
