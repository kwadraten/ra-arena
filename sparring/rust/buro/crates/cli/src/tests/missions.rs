use super::*;
use crate::rules::tests::compile;

fn oil_or_yard() -> (Bot, Value) {
    let mut b = Bot::default();
    b.map.atlas.starts = vec![Cell(5, 7), Cell(36, 7)];
    let mut v = view();
    advance(&mut v, 60);
    v["buildings"] = json!([obj("own", "NACNST", 5)]);
    v["units"] = json!([obj("u", "SENGINEER", 6)]);
    v["neutralBuildings"] = json!([obj("well", "CAOILD", 16)]);
    v["enemies"] = json!([{"id":"enemy","type":"GACNST","category":"building","x":36,"y":7}]);
    v["actions"] = json!([
        {"id":"oil","kind":"capture","unit":"u","target":"well"},
        {"id":"base","kind":"capture","unit":"u","target":"enemy"}]);
    (b, v)
}
#[test]
fn opening_prefers_nearby_neutral_income_but_preserves_feasible_theft() {
    for (variant, expected) in [
        ("empty", "oil"),
        ("secured", "base"),
        ("close", "base"),
        ("pressure", "base"),
        ("guarded", "oil"),
        ("distant", "base"),
        ("hostile", "base"),
    ] {
        let (mut bot, mut v) = oil_or_yard();
        match variant {
            "secured" => v["buildings"]
                .as_array_mut()
                .unwrap()
                .extend([obj("a", "CAOILD", 9), obj("b", "CAOILD", 11)]),
            "close" => v["enemies"][0]["x"] = json!(9),
            "distant" => v["neutralBuildings"][0]["x"] = json!(72),
            "hostile" => {
                v["neutralBuildings"] = json!([]);
                v["enemies"]
                    .as_array_mut()
                    .unwrap()
                    .push(obj("well", "CAOILD", 16));
            }
            "pressure" | "guarded" => {
                bot.policy.style = crate::options::Style::Pressure;
                v["units"].as_array_mut().unwrap().extend([
                    obj("m1", "HTNK", 21),
                    obj("m2", "HTNK", 23),
                    obj("m3", "HTNK", 25),
                ]);
                if variant == "guarded" {
                    v["enemies"].as_array_mut().unwrap().extend([
                        obj("a", "MTNK", 33),
                        obj("b", "MTNK", 34),
                        obj("c", "MTNK", 35),
                    ]);
                }
            }
            _ => {}
        }
        let orders = bot.decide(&v).unwrap();
        assert!(orders.iter().any(|a| a == expected), "{variant} {orders:?}");
    }
}

#[test]
fn a_walk_in_uses_only_a_live_actor_specific_action_without_a_catalogue() {
    let mut v = view();
    v["units"] = json!([obj("u", "SPY", 3)]);
    v["enemies"] = json!([obj("a", "GAREFN", 8), obj("b", "E1", 7)]);
    v["enemies"][0]["category"] = json!("building");
    v["actions"] = json!([{"id":"mask","kind":"disguise","unit":"u","target":"b"},
             {"id":"other","kind":"infiltrate","unit":"someone","target":"a"}]);
    let mut bot = Bot::default();
    assert!(bot.decide(&v).unwrap().is_empty());
    advance(&mut v, 1);
    v["actions"][1]["unit"] = json!("u");
    v["actions"][1]["id"] = json!("in");
    v["maxOrdersPerStep"] = json!(0);
    assert!(bot.decide(&v).unwrap().is_empty());
    advance(&mut v, 2);
    v["maxOrdersPerStep"] = json!(1);
    assert_eq!(bot.decide(&v).unwrap(), ["mask"]);
    advance(&mut v, 3);
    v["actions"].as_array_mut().unwrap().truncate(1);
    assert!(bot.decide(&v).unwrap().is_empty());
    advance(&mut v, 4);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"new","kind":"infiltrate","unit":"u","target":"a"}));
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"dog","type":"DOG","category":"infantry","x":7,"y":7}));
    assert!(bot.decide(&v).unwrap().is_empty());
}

#[test]
fn the_absent_catalogue_exception_must_not_override_actual_infiltration_rules() {
    let mut bot = Bot {
        book: compile(
            "[InfantryTypes]\n5=SPY\n6=E1\n[SPY]\nInfiltrate=yes\nAgent=yes\n[BuildingTypes]\n7=GAREFN\n[GAREFN]\nSpyable=no\nRefinery=yes\nStorage=2000\n",
        ),
        ..Default::default()
    };
    let mut v = view();
    v["units"] = json!([{"id":"u","type":"SPY","category":"infantry","x":3,"y":7}]);
    v["enemies"] = json!([{"id":"a","type":"GAREFN","category":"building","x":8,"y":7},{"id":"b","type":"E1","category":"infantry","x":7,"y":7}]);
    v["actions"] = json!([{"id":"mask","kind":"disguise","unit":"u","target":"b"},
             {"id":"entry","kind":"infiltrate","unit":"u","target":"a"}]);
    assert!(bot.decide(&v).unwrap().is_empty());
}
fn carrier() -> Bot {
    Bot {
        book: compile(
            "[FV]\nPrimary=Gun\nWeapon2=Fix\nStrength=200\n[Fix]\nDamage=-50\nROF=80\nRange=2\n[InfantryTypes]\n3=ENGINEER\n[ENGINEER]\nSize=1\nIFVMode=1\nEngineer=yes\n[APOC]\nTurret=yes",
        ),
        ..Default::default()
    }
}
fn boarding() -> Value {
    let mut v = view();
    v["units"] = json!([obj("car","FV",2),obj("r","ENGINEER",3),
 {"id":"t","type":"APOC","category":"vehicle","x":4,"y":7,"health":40,"veterancy":1}]);
    v["actions"] = json!([{"id":"board","kind":"board","unit":"r","target":"car"}]);
    v
}
#[test]
fn empty_limits_renamed_carrier_heals_then_releases() {
    let mut b = carrier();
    let mut v = boarding();
    v["maxOrdersPerStep"] = json!(0);
    assert!(b.decide(&v).unwrap().is_empty());
    v["maxOrdersPerStep"] = json!(4);
    advance(&mut v, 1);
    assert_eq!(b.decide(&v).unwrap(), ["board"]);
    advance(&mut v, 2);
    v["units"].as_array_mut().unwrap().remove(1);
    v["units"][0]["id"] = json!("fresh");
    v["units"][0]["mode"] = json!("repair");
    v["actions"] = json!([{"id":"fix","kind":"repair_vehicle","unit":"fresh","target":"t"}]);
    assert_eq!(b.decide(&v).unwrap(), ["fix"]);
    advance(&mut v, 3);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 4);
    v["units"][1]["health"] = json!(100);
    v["enemies"] = json!([obj("e", "HARV", 6)]);
    v["actions"] = json!([{"id":"shoot","unit":"t","kind":"attack","target":"e"}]);
    assert_eq!(b.decide(&v).unwrap(), ["shoot"]);
}
#[test]
fn interrupted_ride_does_not_tie_up_engineer() {
    let mut b = carrier();
    let mut v = boarding();
    assert_eq!(b.decide(&v).unwrap(), ["board"]);
    advance(&mut v, 1);
    v["units"].as_array_mut().unwrap().remove(0);
    v["neutralBuildings"] = json!([obj("oil", "CAOILD", 6)]);
    v["actions"] = json!([{"id":"retry","kind":"capture","unit":"r","target":"oil"}]);
    assert_eq!(b.decide(&v).unwrap(), ["retry"]);
}
#[test]
fn missing_board_or_bad_carrier_cannot_fake_a_rider() {
    let mut b = carrier();
    let mut v = boarding();
    v["actions"] = json!([]);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 1);
    v["units"][0]["type"] = json!("APOC");
    v["actions"] = boarding()["actions"].clone();
    assert!(b.decide(&v).unwrap().is_empty());
}
#[test]
fn repeated_damage_alone_cannot_authorize_friendly_fire() {
    let mut b = Bot {
        book: compile(
            "[VehicleTypes]\n5=HTNK\n[HTNK]\nArmor=heavy\nStrength=400\nCost=900\nPrimary=Gun\n[Gun]\nDamage=110\n[P]\nInviso=yes\n[DRON]\nSuppressionThreshold=5\n[Jump]\nROF=60",
        ),
        ..Default::default()
    };
    let mut v = view();
    v["units"] = json!([{"id":"t","type":"HTNK","category":"vehicle","x":3,"y":7,"health":45},obj("a","HTNK",5),obj("b","HTNK",6)]);
    // Both neighbours are living, uninfected vehicles throughout. Only
    // confirmation on the host changes after the unexplained damage.
    for u in v["units"].as_array_mut().unwrap() {
        u["category"] = json!("vehicle");
        u["veterancy"] = json!(0);
        u["moving"] = json!(false);
        if u["id"] != "t" {
            u["health"] = json!(100);
            u["parasite"] = json!(false);
        }
    }
    v["units"][1]["weaponReady"] = json!(true);
    v["enemies"] = json!([obj("d", "DRON", 4)]);
    v["actions"] = json!([{"id":"own","unit":"a","kind":"force_attack","target":"t"}]);
    assert!(b.decide(&v).unwrap().is_empty());
    v["enemies"] = json!([]);
    // All four drops match the timing and size of a bite. Even the
    // last drop into the lethal bucket could have another explanation.
    for t in 1..=13 {
        let hp = 35 - 10 * ((t - 1) / 4);
        advance(&mut v, t);
        v["units"][0]["health"] = json!(hp);
        assert!(b.decide(&v).unwrap().is_empty(), "tick {t}");
    }
    advance(&mut v, 14);
    v["units"][0]["parasite"] = json!(true);
    assert_eq!(b.decide(&v).unwrap(), ["own"]);
    advance(&mut v, 15);
    v["units"][0]["parasite"] = json!(false);
    assert!(b.decide(&v).unwrap().is_empty());
}
