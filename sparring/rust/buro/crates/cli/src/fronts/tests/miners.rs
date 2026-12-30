use super::*;
use crate::rules::{Book, Sources};

fn setup() -> Book {
    compile(
        r#"
[VehicleTypes]
7=CMIN
8=SMIN
[HARV]
Cost=1400
Strength=1000
Harvester=yes
Crusher=yes
Primary=Gun
Speed=4
[CMIN]
Cost=1400
Strength=1000
Harvester=yes
Crusher=yes
Speed=5
[SMIN]
Speed=3
Strength=2000
Crusher=yes
Primary=Gun
Enslaves=SLAV
SlavesNumber=5
SlaveReloadRate=24
DeploysInto=YAREFN
[BuildingTypes]
7=YAREFN
[YAREFN]
UndeploysInto=SMIN
Enslaves=SLAV
SlavesNumber=5
SlaveReloadRate=24
[InfantryTypes]
5=E2
6=DESO
7=SLAV
[SLAV]
Slaved=yes
Speed=4
Primary=Gun
[E2]
Crushable=yes
Strength=125
[DESO]
Crushable=no
Strength=150
"#,
    )
}

fn scene(code: &str, foe: &str) -> Value {
    let mut v = base();
    let mut u = unit(0, code, 10, 19);
    u["capabilities"] = json!(["march", "move_target"]);
    if code == "SLAV" {
        u["category"] = json!("infantry");
    }
    if matches!(code, "HARV" | "CMIN") {
        u["cargo"] = json!(0);
    }
    v["units"] = json!([u]);
    v["enemies"] = json!([{"id":"e0","type":foe,"category":if foe=="DRON"{"vehicle"}else{"infantry"},"x":11,"y":19,"health":100,"owner":"p2"}]);
    v["exploredTerrain"] = json!([{"x":1,"y":19,"cells":"ggggggggggggggggggggggggggggggggggg"}]);
    if code != "CMIN" {
        v["actions"] = json!([{"id":"shot","kind":"attack","unit":"u0","target":"e0"}]);
    }
    v
}

fn orders(book: &Book, v: &Value, dry: bool, reserved: bool) -> Vec<String> {
    let w = World::read(v).unwrap();
    let mut g = Geography::default();
    g.update(&w);
    g.atlas.oil_only = dry;
    let frame = Registry::default().advance(&w, book);
    let policy = Options::default().policy;
    let intel = Intel::read(&w, book, policy);
    let t = Turn {
        w: &w,
        book,
        policy,
        ids: &frame,
        map: &g,
        intel: &intel,
    };
    let mut a = Activity::default();
    let id = frame.id(w.units[0]);
    if reserved {
        a.occupied.insert(id);
    }
    if let Some(u) = w.units.get(1) {
        a.assignments.insert(
            frame.id(*u),
            Assignment::new(Role::Advance, Cell(31, 19), 0, 0),
        );
    }
    let mut plan = vec![];
    Commander::default().trample(&t, &mut a, &mut plan);
    assert_eq!(a.occupied.contains(&id), reserved || !plan.is_empty());
    resolve(&w, plan)
}

fn verify(book: &Book) {
    for (code, foe, expected) in [
        ("HARV", "DESO", vec!["shot"]),
        ("CMIN", "DESO", vec![]),
        ("CMIN", "E2", vec!["r:300:move_target:u0:e0"]),
        ("SMIN", "DESO", vec!["shot"]),
        ("SLAV", "E2", vec!["shot"]),
    ] {
        let v = scene(code, foe);
        assert_eq!(orders(book, &v, true, false), expected, "{code} vs {foe}");
        assert!(orders(book, &v, false, false).is_empty(), "{code} on ore");
        assert!(orders(book, &v, true, true).is_empty(), "{code} reserved");
    }
}

#[test]
fn dry_map_uses_weapons_and_crossings_without_borrowing_working_miners() {
    verify(&setup());
}

#[test]
fn without_control_or_confirmed_empty_cargo_leave_the_worker_alone() {
    let book = setup();
    for (code, key, value) in [
        ("SLAV", "capabilities", json!([])),
        ("CMIN", "cargo", json!(4)),
        ("HARV", "cargo", Value::Null),
        ("HARV", "mission", json!("Unload")),
        ("SMIN", "health", json!(25)),
    ] {
        let mut v = scene(code, "E2");
        v["units"][0][key] = value;
        assert!(orders(&book, &v, true, false).is_empty(), "{code} {key}");
    }
    let mut v = scene("HARV", "DESO");
    v["actions"] = json!([]);
    assert!(orders(&book, &v, true, false).is_empty());
    v["actions"] = json!([{"id":"fresh","kind":"attack","unit":"u0","target":"e0"}]);
    assert_eq!(orders(&book, &v, true, false), ["fresh"]);
}

#[test]
fn a_trailing_miner_needs_a_committed_column_and_visible_infantry() {
    let b = setup();
    let mut v = scene("CMIN", "E2");
    v["enemies"][0]["x"] = json!(31);
    assert!(orders(&b, &v, true, false).is_empty());
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(unit(1, "APOC", 19, 19));
    assert_eq!(orders(&b, &v, true, false), ["r:300:march:u0:19:19"]);
    v["enemies"] = json!([]);
    assert!(orders(&b, &v, true, false).is_empty());
}

#[test]
#[ignore = "set BURO_RULES_INI"]
fn retail_dry_miner_fire_and_crush() {
    let book = Book::load(
        &Sources {
            base: Some(std::env::var_os("BURO_RULES_INI").unwrap().into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    verify(&book);
    for code in ["HARV", "SMIN"] {
        assert_eq!(
            orders(&book, &scene(code, "DRON"), true, false),
            ["shot"],
            "{code}"
        );
    }
    let mut v = scene("CMIN", "E2");
    v["enemies"].as_array_mut().unwrap().push(json!({"type":"DRON","category":"vehicle","id":"spider","owner":"p2","health":100,"x":12,"y":19}));
    assert!(orders(&book, &v, true, false).is_empty());
}

#[test]
fn no_blind_crush_or_chasing_an_unseen_target() {
    let b = setup();
    let mut v = scene("CMIN", "E2");
    v["exploredTerrain"] = json!([]);
    assert!(orders(&b, &v, true, false).is_empty());
    v["enemies"] = json!([]);
    assert!(orders(&b, &v, true, false).is_empty());
}

fn search(book: &Book, v: &Value, dry: bool) -> (Vec<String>, Vec<&'static str>, usize) {
    let w = World::read(v).unwrap();
    let mut g = Geography::default();
    g.update(&w);
    g.atlas.oil_only = dry;
    let frame = Registry::default().advance(&w, book);
    let policy = Options::default().policy;
    let intel = Intel::read(&w, book, policy);
    let t = Turn {
        w: &w,
        book,
        policy,
        ids: &frame,
        map: &g,
        intel: &intel,
    };
    let mut a = Activity::default();
    let mut plan = vec![];
    let r = crate::combat::Combat::default().plan(&t, &mut a, &mut plan);
    assert_eq!(r.reason, None);
    assert!(r.nodes <= t.policy.budget.nodes);
    let before = plan.len();
    Commander::default().trample(&t, &mut a, &mut plan);
    assert_eq!(
        before,
        plan.len(),
        "fallback must not overwrite a selected order"
    );
    (r.resolve(&w, plan), a.events, r.nodes)
}

fn search_checks(b: &Book) {
    for (code, foe, event, expected) in [
        ("CMIN", "E2", "miner_cross", "r:300:move_target:u0:e0"),
        ("HARV", "DESO", "miner_aim", "shot"),
        ("SMIN", "DESO", "miner_aim", "shot"),
    ] {
        let mut v = scene(code, foe);
        v["units"][0]["capabilities"] = json!(["march", "guard", "move_target"]);
        let (keys, events, nodes) = search(b, &v, true);
        assert!(
            nodes > 0 && events.contains(&event),
            "{code}: {keys:?}, {events:?}, {nodes}"
        );
        assert_eq!(keys, [expected], "{code}");
        assert_eq!(search(b, &v, false).2, 0);
        v["units"][0]["cargo"] = json!(1);
        assert_eq!(search(b, &v, true).2, 0);
    }
}

#[test]
fn oil_reserves_compete_in_the_same_search_and_keep_their_first_order() {
    search_checks(&setup());
}

#[test]
fn unarmed_miner_cannot_invent_a_shot_or_expose_itself_to_a_drone() {
    let b = setup();
    let mut v = scene("CMIN", "DESO");
    v["units"][0]["capabilities"] = json!(["guard", "march", "move_target"]);
    assert_eq!(search(&b, &v, true).2, 0);
    v["enemies"][0]["type"] = json!("E2");
    v["exploredTerrain"] = json!([]);
    assert_eq!(search(&b, &v, true).2, 0);
}

#[test]
#[ignore = "set BURO_RULES_INI"]
fn retail_oil_reserves_take_real_search_slots() {
    let book = Book::load(
        &Sources {
            base: Some(std::env::var_os("BURO_RULES_INI").unwrap().into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    search_checks(&book);
    let mut v = scene("CMIN", "E2");
    v["units"][0]["capabilities"] = json!(["guard", "march", "move_target"]);
    v["enemies"].as_array_mut().unwrap().push(json!({"type":"DRON","category":"vehicle","id":"spider","owner":"p2","health":100,"x":12,"y":19}));
    assert_eq!(search(&book, &v, true).2, 0);
}
