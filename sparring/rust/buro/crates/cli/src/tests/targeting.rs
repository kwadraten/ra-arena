use super::*;
mod finish;

fn arena() -> Bot {
    let book = rules::tests::compile(
        r#"
[General]
PrerequisiteRadar=GAAIRC,NARADR,NAPSIS
PrerequisiteTech=NATECH,GATECH
[BuildingTypes]
20=NACNST
21=NAWEAP
22=NATECH
23=NAHAND
24=NARADR
25=GAAIRC
26=NAFLAK
27=GTGCAN
28=NAREFN
29=GATECH
30=GAWEAP
31=NADEPT
[VehicleTypes]
20=HTNK
21=ZEP
22=SREF
23=SMCV
[InfantryTypes]
20=FLAKT
[AircraftTypes]
20=ORCA
[HTNK]
Cost=900
Speed=7
Armor=heavy
Strength=400
Primary=Gun
Prerequisite=NAWEAP
[Gun]
Damage=80
Range=5
[WH]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
[NACNST]
Strength=1000
Armor=wood
Cost=3000
Factory=BuildingType
[NAWEAP]
Strength=1000
Armor=wood
Cost=2000
Factory=UnitType
[GAWEAP]
Factory=UnitType
Cost=2000
Strength=1000
Armor=wood
[NATECH]
Strength=500
Armor=wood
Cost=2000
Prerequisite=NAWEAP,RADAR,NACNST
[GATECH]
Strength=500
Armor=wood
Cost=2000
[ZEP]
Strength=1000
Cost=2000
TechLevel=10
Prerequisite=NAWEAP,NATECH
[SREF]
Cost=1200
TechLevel=8
Prerequisite=GAWEAP,GATECH
[SMCV]
TechLevel=10
Cost=3000
Prerequisite=NAWEAP,NADEPT
[NADEPT]
Cost=800
[NAHAND]
Cost=500
Strength=500
Armor=wood
Factory=InfantryType
[FLAKT]
Cost=300
Prerequisite=NAHAND,NARADR
Secondary=Flak
[NARADR]
Radar=yes
Cost=1000
Strength=1000
Armor=wood
[GAAIRC]
Radar=yes
Cost=1000
Strength=600
Factory=AircraftType
NumberOfDocks=4
[ORCA]
Cost=1200
Ammo=1
Prerequisite=RADAR
[NAFLAK]
Primary=Flak
Cost=1000
Strength=900
Armor=wood
[GTGCAN]
Primary=Tower
Cost=2000
Strength=900
Armor=wood
[Tower]
Damage=80
Range=12
MinimumRange=3
ROF=40
Warhead=WH
Projectile=P
[NAREFN]
Cost=2000
Strength=1000
Armor=wood
"#,
    );
    let policy = crate::options::Options::parse(vec![
        std::ffi::OsString::from("--tune"),
        std::ffi::OsString::from("fronts.launch_units=1"),
        std::ffi::OsString::from("--tune"),
        std::ffi::OsString::from("fronts.launch_frame=0"),
        std::ffi::OsString::from("--tune"),
        std::ffi::OsString::from("fronts.pace_cells=0"),
        std::ffi::OsString::from("--tune"),
        std::ffi::OsString::from("fronts.chokepoint=0"),
    ])
    .unwrap()
    .policy;
    Bot {
        book,
        policy,
        ..Default::default()
    }
}

fn scene(types: &[&str], n: usize) -> Value {
    let mut v = view();
    advance(&mut v, 200);
    v["buildings"] = json!([obj("base", "NACNST", 3)]);
    v["units"]=json!((0..n).map(|i| json!({"type":"HTNK","id":format!("u{i}"),"category":"vehicle","health":100,"x":25,"y":20+i,"capabilities":["march","stop"]})).collect::<Vec<_>>());
    v["enemies"]=json!(types.iter().enumerate().map(|(i,k)| json!({"id":format!("e{i}"),"type":k,"category":"building","owner":"red","health":100,"x":29,"y":20+3*i})).collect::<Vec<_>>());
    v["actions"]=json!((0..n).flat_map(|i|(0..types.len()).map(move|j|json!({"id":format!("hit{i}-{j}"),"kind":"attack","unit":format!("u{i}"),"target":format!("e{j}")}))).collect::<Vec<_>>());
    v["exploredTerrain"] = json!(
        (10..36)
            .map(|y| json!({"x":14,"y":y,"cells":"gggggggggggggggggggggggggggggggg"}))
            .collect::<Vec<_>>()
    );
    v["maxOrdersPerStep"] = json!(12);
    v
}

#[test]
fn incomplete_chain_is_discounted_and_finished_lab_survives_radar_loss() {
    let b = arena();
    let v = scene(&["NAWEAP", "NARADR", "NACNST"], 1);
    let future = value(&b, &v, "e1");
    let v = scene(&["NAWEAP", "NARADR", "NACNST", "NATECH"], 1);
    let direct = value(&b, &v, "e3");
    assert!(future > 3000 && direct > future, "{future} {direct}");
    assert!(value(&b, &v, "e1") < 1600);
    let v = scene(&["NAWEAP", "NARADR", "NACNST", "GAAIRC"], 1);
    assert!(value(&b, &v, "e1") < 1600);
}

#[test]
fn rejected_update_does_not_leak_a_tech_cap() {
    let mut b = arena();
    let mut v = json!({"revision":1,"effectiveFrame":0,"currentOptions":{"techLevel":2,"superWeapons":false,"shortGame":true,"mcvRedeploy":true},"typeRules":[{"code":"ZEP","access":"unknown","prerequisites":[42]}]});
    assert!(b.room.apply(&v, 0, &mut b.book, &mut b.policy).is_err());
    assert!(b.book.permitted("ZEP"));
    v["typeRules"][0]["prerequisites"] = Value::Null;
    b.room.apply(&v, 0, &mut b.book, &mut b.policy).unwrap();
    assert!(!b.book.permitted("ZEP"));
}

#[test]
fn no_window_committed_when_budget_is_empty() {
    let mut b = arena();
    let mut v = opening();
    v["maxOrdersPerStep"] = json!(0);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 201);
    v["maxOrdersPerStep"] = json!(1);
    v["actions"][0]["id"] = json!("fresh");
    assert_eq!(b.decide(&v).unwrap(), ["fresh"]);
    advance(&mut v, 202);
    v["actions"] = json!([]);
    v["enemies"] = json!([]);
    let orders = b.decide(&v).unwrap();
    assert!(orders.iter().any(|o| o.contains("stop:u0")), "{orders:?}");
    advance(&mut v, 215);
    v["enemies"] = opening()["enemies"].clone();
    v["actions"] = opening()["actions"].clone();
    v["actions"][0]["id"] = json!("return");
    assert_eq!(b.decide(&v).unwrap(), ["return"]);
}

#[test]
fn abandon_a_stalled_approach_and_do_not_reissue_immediately() {
    let mut b = arena();
    let mut v = opening();
    assert_eq!(b.decide(&v).unwrap(), ["hit0-0"]);
    for i in 201..=216 {
        advance(&mut v, i);
        b.decide(&v).unwrap();
    }
    advance(&mut v, 217);
    let orders = b.decide(&v).unwrap();
    assert!(orders.iter().any(|o| o.contains("stop:u0")), "{orders:?}");
    advance(&mut v, 218);
    assert!(!b.decide(&v).unwrap().contains(&"hit0-0".to_owned()));
}

#[test]
fn unique_lab_precedes_an_operating_factory_without_superweapons() {
    for pair in [["NAWEAP", "NATECH"], ["GAWEAP", "GATECH"]] {
        let mut v = scene(&pair, 4);
        let mut bot = arena();
        let orders = bot.decide(&v).unwrap();
        assert!(
            orders.iter().any(|s| s.ends_with("-1")),
            "{pair:?} {orders:?}"
        );
        v["matchInfo"] = json!({"revision":1,"effectiveFrame":3200,"currentOptions":{"techLevel":6,"superWeapons":false,"shortGame":true,"mcvRedeploy":true},"typeRules":[]});
        let orders = arena().decide(&v).unwrap();
        assert!(
            orders.iter().any(|s| s.ends_with("-0")),
            "low level {pair:?} {orders:?}"
        );
    }
}

#[test]
fn isolated_full_refinery_before_muster() {
    let mut v = scene(&["NAREFN"], 1);
    v["enemies"][0]["x"] = json!(33);
    let orders = arena().decide(&v).unwrap();
    assert_eq!(orders, ["hit0-0"]);
}

fn value(bot: &Bot, v: &Value, key: &str) -> i32 {
    let w = world::World::read(v).unwrap();
    let mut intel = strategic::Intel::read(&w, &bot.book, bot.policy);
    intel.technology(&w, &bot.book, bot.policy);
    intel.by_id(key).unwrap().value
}

fn flyer(v: &mut Value, enemy: bool) {
    let list = if enemy { "enemies" } else { "units" };
    v[list].as_array_mut().unwrap().push(json!({"id":"jet","type":"ORCA","owner":if enemy{"red"}else{"blue"},"category":"aircraft","x":20,"y":19,"health":100}));
}
#[test]
fn radar_depends_on_air_force_and_owner_not_generic_radar() {
    let b = arena();
    let mut v = scene(&["NARADR", "NAHAND", "GAAIRC"], 1);
    let idle = value(&b, &v, "e0");
    flyer(&mut v, false);
    assert!(value(&b, &v, "e0") >= 5000 && idle < 2000);
    v["enemies"][1]["owner"] = json!("other");
    assert!(value(&b, &v, "e0") < 2000);
    v["enemies"][1]["owner"] = json!("red");
    let mut duplicate = v["enemies"][0].clone();
    duplicate["id"] = json!("backup");
    duplicate["x"] = json!(38);
    v["enemies"].as_array_mut().unwrap().push(duplicate);
    assert!(value(&b, &v, "e0") < 2000);
}

#[test]
fn last_airfield_matters_even_with_a_spare_radar() {
    let b = arena();
    let mut v = scene(&["GAAIRC", "NARADR"], 1);
    flyer(&mut v, true);
    assert!(value(&b, &v, "e0") > 5000);
    assert!(value(&b, &v, "e1") < 2000);
}

#[test]
fn public_rules_supersede_static_access_and_survive_deltas() {
    let mut b = arena();
    let v = scene(&["NATECH", "NAWEAP"], 1);
    let mut update = json!({"revision":1,"effectiveFrame":0,"currentOptions":{"techLevel":10,"superWeapons":false,"shortGame":true,"mcvRedeploy":true},"typeRules":[{"code":"ZEP","access":"banned","techLevel":11,"factories":["vehicle"]}]});
    b.room
        .apply(&update, 0, &mut b.book, &mut b.policy)
        .unwrap();
    assert_eq!(value(&b, &v, "e0"), 2000);
    update["revision"] = json!(2);
    update["baseRevision"] = json!(1);
    update["typeRules"] = json!([]);
    b.room
        .apply(&update, 0, &mut b.book, &mut b.policy)
        .unwrap();
    assert_eq!(value(&b, &v, "e0"), 2000);
    update["baseRevision"] = Value::Null;
    update["revision"] = json!(3);
    update["typeRules"] = json!([{"code":"ZEP","access":"allowed","prerequisites":["NAWEAP","PrerequisiteTech"],"factories":["vehicle"]}]);
    b.room
        .apply(&update, 0, &mut b.book, &mut b.policy)
        .unwrap();
    assert!(value(&b, &v, "e0") > 6000);
    let v = scene(&["NATECH", "NAWEAP", "GATECH"], 1);
    assert_eq!(value(&b, &v, "e0"), 2000);
    update["revision"] = json!(4);
    update["typeRules"][0]["factories"] = json!(["aircraft"]);
    b.room
        .apply(&update, 0, &mut b.book, &mut b.policy)
        .unwrap();
    assert_eq!(value(&b, &scene(&["NATECH", "NAWEAP"], 1), "e0"), 2000);
}
fn opening() -> Value {
    let mut v = scene(&["NAREFN"], 1);
    v["enemies"][0]["x"] = json!(33);
    v
}
fn guard(v: &mut Value, k: &str, x: i32) {
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"guard","type":k,"owner":"red","category":if k=="HTNK"{"vehicle"}else{"building"},"health":100,"x":x,"y":20}));
}
#[test]
fn approach_compares_fire_position_and_arrival_with_exit() {
    for (k, x, allowed) in [
        ("GTGCAN", 39, false),
        ("GTGCAN", 43, true),
        ("HTNK", 40, false),
        ("HTNK", 54, true),
        ("NAFLAK", 34, true),
    ] {
        let mut v = opening();
        guard(&mut v, k, x);
        let orders = arena().decide(&v).unwrap();
        assert_eq!(
            orders.contains(&"hit0-0".to_owned()),
            allowed,
            "{k} {x} {orders:?}"
        );
    }
}
#[test]
fn no_blind_walk_or_unoffered_attack() {
    for key in ["exploredTerrain", "actions"] {
        let mut v = opening();
        v[key] = json!([]);
        assert!(
            !arena().decide(&v).unwrap().contains(&"hit0-0".to_owned()),
            "{key}"
        );
    }
}
#[test]
fn interrupted_shot_uses_new_alias_and_releases_on_reinforcement() {
    let mut v = opening();
    let mut bot = arena();
    assert_eq!(bot.decide(&v).unwrap(), ["hit0-0"]);
    advance(&mut v, 201);
    v["enemies"][0]["id"] = json!("new");
    v["actions"][0]["target"] = json!("new");
    v["actions"][0]["id"] = json!("again");
    v["units"][0]["x"] = json!(26);
    guard(&mut v, "HTNK", 38);
    let orders = bot.decide(&v).unwrap();
    assert!(
        orders
            .iter()
            .any(|a| a.contains("march:u0:25:20") || a.contains("stop:u0")),
        "{orders:?}"
    );
    advance(&mut v, 250);
    v["enemies"].as_array_mut().unwrap().pop();
    assert!(!bot.decide(&v).unwrap().contains(&"hit0-0".to_owned()));
}
