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
#[ignore = "set ARES_RULES_INI"]
fn retail_dry_miner_fire_and_crush() {
    let book = Book::load(
        &Sources {
            base: Some(std::env::var_os("ARES_RULES_INI").unwrap().into()),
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
