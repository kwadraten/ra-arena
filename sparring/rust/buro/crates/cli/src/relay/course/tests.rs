use super::*;
use crate::{
    geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry, world::World,
};
use serde_json::{Value, json};

const BASE: Cell = Cell(10, 40);
const END: Cell = Cell(90, 40);
fn scene() -> Value {
    json!({"tick":1200,"frame":19200,"rally":[BASE.0,BASE.1],
        "players":[{"name":"us","own":true,"country":"Americans"},{"name":"foe","own":false,"country":"Arabs"}],
        "allies":[],"neutralBuildings":[],"terrain":[],"exploredTerrain":[],"production":[],
        "buildings":[{"id":"yard","type":"GACNST","x":BASE.0,"y":BASE.1,"category":"building","health":100}],
        "units":[{"id":"car","type":"FV","category":"vehicle","health":100,"x":30,"y":40,"capabilities":["march"]}],
        "enemies":[{"id":"cash","owner":"foe","category":"building","type":"NAHAND","health":100,"x":END.0,"y":END.1}],
        "actions":[]})
}
fn decide(c: &mut Course, v: &Value, h: &[(i32, i32, i32)], others: &[Cell], attack: bool) -> Step {
    decide_using(
        c,
        v,
        h,
        others,
        attack,
        "[MultiplayerDialogSettings]\nMultiEngineer=no\n",
    )
}
fn decide_using(
    c: &mut Course,
    v: &Value,
    h: &[(i32, i32, i32)],
    others: &[Cell],
    attack: bool,
    rules: &str,
) -> Step {
    let book = compile(&format!(
        r#"{rules}
[AudioVisual]
ConditionRed=25%
[BuildingTypes]
1=GACNST
2=NAHAND
3=TOWER
[GACNST]
ConstructionYard=yes
Strength=1000
[NAHAND]
Strength=500
Capturable=yes
Factory=InfantryType
[TOWER]
Strength=800
Primary=Gun
IsBaseDefense=yes
[VehicleTypes]
1=FV
2=MTNK
[FV]
Passengers=1
Gunner=yes
Strength=200
Cost=600
Armor=light
Speed=10
[MTNK]
Primary=Gun
Strength=300
Cost=700
Armor=heavy
Speed=7
[Gun]
Damage=65
Range=5
ROF=15
Warhead=AP
[AP]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
"#
    ));
    let w = World::read(v).unwrap();
    let mut map = Geography::default();
    map.update(&w);
    let ids = Registry::default().advance(&w, &book);
    let mut intel = Intel::read(&w, &book, Default::default());
    intel.knowledge.hazards = h
        .iter()
        .map(|&(x, y, r)| Hazard {
            center: Cell(x, y),
            reach: r,
            visible: false,
            age: 16,
        })
        .collect();
    intel.directive.operation.advancing = attack;
    let t = Turn {
        w: &w,
        book: &book,
        ids: &ids,
        map: &map,
        intel: &intel,
        policy: Default::default(),
    };
    c.next(&t, w.units[0], END, &Network::default(), others, false)
}
fn walk(s: Step) -> Cell {
    let Step::Walk(p) = s else {
        panic!("expected a safe leg, got {s:?}")
    };
    p
}

#[test]
fn clear_road_traffic_and_mirrored_memory_choose_different_legs() {
    let v = scene();
    let first = walk(decide(&mut Course::default(), &v, &[], &[], false));
    assert_eq!(first, Cell(44, 40));
    let next = walk(decide(&mut Course::default(), &v, &[], &[first], false));
    assert!(first.d(next) > 36, "{next:?}");
    for sign in [-1, 1] {
        let q = walk(decide(
            &mut Course::default(),
            &v,
            &[(41, 40 + sign, 5)],
            &[],
            false,
        ));
        assert!((q.1 - 40) * sign < 0, "{sign} {q:?}");
    }
}

#[test]
fn exploit_an_attack_but_reroute_on_an_intercept_between_the_endpoints() {
    let mut v = scene();
    for x in [43, 44, 45] {
        v["units"].as_array_mut().unwrap().push(json!({"id":format!("tank{x}"),"type":"MTNK","x":x,"y":29,"category":"vehicle","moving":true,"health":100}));
    }
    let mut c = Course::default();
    assert_eq!(walk(decide(&mut c, &v, &[], &[], false)).1, 40);
    let flank = walk(decide(&mut c, &v, &[], &[], true));
    assert!(flank.1 < 40, "{flank:?}");
    c.sent(Cell(30, 40), flank, 19200);
    v["frame"] = json!(19216);
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"turret","type":"TOWER","owner":"foe","x":35,"y":35,"category":"building","health":100}));
    let away = walk(decide(&mut c, &v, &[], &[], true));
    assert!(away.1 > 40, "{away:?}");
}
#[test]
fn a_failed_order_is_not_a_stuck_car_and_a_clearance_allows_recovery() {
    let mut c = Course::default();
    let mut v = scene();
    let start = walk(decide(&mut c, &v, &[], &[], false));
    v["frame"] = json!(19440);
    assert_eq!(walk(decide(&mut c, &v, &[], &[], false)), start);
    c.sent(Cell(30, 40), start, 19440);
    v["frame"] = json!(19632);
    assert!(walk(decide(&mut c, &v, &[], &[], false)).d(start) > 25);
    assert_eq!(decide(&mut c, &v, &[(35, 40, 7)], &[], false), Step::Hold);
    v["frame"] = json!(19760);
    assert!(walk(decide(&mut c, &v, &[], &[], false)).0 > 30);
    v["frame"] = json!(20000);
    assert_eq!(decide(&mut c, &v, &[(35, 40, 7)], &[], false), Step::Hold);
    v["frame"] = json!(20320);
    assert!(walk(decide(&mut c, &v, &[(35, 40, 7)], &[], false)).0 < 30);
    v["units"][0]["x"] = json!(17);
    assert_eq!(decide(&mut c, &v, &[], &[], false), Step::Recall);
}
#[test]
fn unload_needs_a_live_clear_door_not_a_stale_coordinate() {
    let mut v = scene();
    v["units"][0]["x"] = json!(88);
    let mut c = Course::default();
    assert_eq!(decide(&mut c, &v, &[], &[], false), Step::Exit);
    assert_eq!(decide(&mut c, &v, &[(91, 40, 3)], &[], false), Step::Hold);
    v["enemies"] = json!([]);
    assert_eq!(decide(&mut c, &v, &[], &[], false), Step::Hold);
}

#[test]
fn a_one_engineer_drop_needs_proof_that_the_reported_health_allows_it() {
    for (rule, hp, expect) in [
        ("no", 100, Step::Exit),
        ("no", 0, Step::Hold),
        ("", 100, Step::Hold),
        ("yes", 100, Step::Hold),
        ("yes", 25, Step::Hold),
        ("yes", 20, Step::Exit),
        ("", 20, Step::Exit),
    ] {
        let mut v = scene();
        v["units"][0]["x"] = json!(88);
        v["enemies"][0]["health"] = json!(hp);
        let setup = if rule.is_empty() {
            String::new()
        } else {
            format!("[MultiplayerDialogSettings]\nMultiEngineer={rule}\n")
        };
        assert_eq!(
            decide_using(&mut Course::default(), &v, &[], &[], false, &setup),
            expect,
            "{rule} {hp}"
        );
    }
}
