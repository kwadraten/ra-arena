use super::*;
use crate::{
    execute::resolve, geography::Geography, rules::tests::compile, strategic::Intel,
    tracking::Registry, world::World,
};
use serde_json::{Value, json};

fn view() -> Value {
    json!({
        "frame":16,"tick":1,"rally":[10,7],"maxOrdersPerStep":3,
        "units":[{"id":"car","type":"FV","category":"vehicle","x":10,"y":7,"health":95}],
        "enemies":[{"id":"tank","type":"APOC","category":"vehicle","x":15,"y":7,"health":100}],
        "actions":[{"id":"a","kind":"attack","unit":"car","target":"tank"},
        {"id":"back","kind":"move","unit":"car","x":9,"y":7}],
        "exploredTerrain":[{"x":6,"y":7,"cells":"gggggggggggg"}],
        "terrain":[],"buildings":[],"neutralBuildings":[],"production":[]
    })
}
fn run(v: &Value, extra: &str, rider: Option<&str>, ready: i32) -> Vec<String> {
    let b = compile(&format!(
        "[FV]\nSpeed=10\nArmor=light\nStrength=200\nTurret=yes\n[Gun]\nROF=50\nBurst=2\n[APOC]\nPrimary=Reply\nSpeed=7\n[Reply]\nDamage=50\nRange=5\nROF=60\n{extra}"
    ));
    let w = World::read(v).unwrap();
    let mut map = Geography::default();
    map.update(&w);
    let ids = Registry::default().advance(&w, &b);
    let intel = Intel::read(&w, &b, Default::default());
    let turn = Turn {
        w: &w,
        book: &b,
        map: &map,
        ids: &ids,
        intel: &intel,
        policy: Default::default(),
    };
    let u = w.units[0];
    let profile = b.get(u.code, u.category, 0, rider);
    let candidate = kite(&turn, u, profile, intel.by_id("tank").unwrap(), ready);
    resolve(&w, candidate.into_iter().map(|i| (171, i)).collect())
}

#[test]
fn between_attacks_only() {
    for phase in [0, 1, 15, 35, 50, 10000] {
        assert!(run(&view(), "", None, phase).is_empty());
    }
    for phase in [16, 34] {
        assert_eq!(run(&view(), "", None, phase), ["back"]);
    }
    let mut v = view();
    v["actions"][0]["kind"] = json!("force_attack");
    assert!(run(&v, "", None, 34).is_empty());
}

#[test]
fn requires_real_speed_and_range_advantage() {
    for extra in [
        "[FV]\nSpeed=7",
        "[FV]\nTurret=no",
        "[Reply]\nRange=6",
        "[APOC]\nDeployer=yes\nSecondary=Long\n[Long]\nRange=8\nROF=50\nDamage=20",
        "[Reply]\nDamage=0",
        "[Gun]\nRange=4",
        "[Gun]\nMinimumRange=5.5",
        "[Gun]\nBurst=4",
    ] {
        assert!(run(&view(), extra, None, 34).is_empty(), "{extra}");
    }
    let mut v = view();
    v["enemies"][0]["x"] = json!(17);
    assert!(run(&v, "", None, 34).is_empty());
}

#[test]
fn changes_with_rider_and_never_steals_service_vehicles() {
    let mut v = view();
    assert!(run(&v, "", Some("I"), 34).is_empty());
    assert!(
        run(
            &v,
            "[Boom]\nSuicide=no\nDamage=-50\nRange=8\nROF=60",
            Some("I"),
            34
        )
        .is_empty()
    );
    let rider = "[Boom]\nSuicide=no\nDamage=45\nRange=8\nROF=60\n[Gun]\nRange=4";
    assert_eq!(run(&v, rider, Some("I"), 34), ["back"]);
    assert!(run(&v, rider, None, 34).is_empty());
    v["units"][0]["mode"] = json!("repair");
    assert!(run(&v, "", None, 34).is_empty());
    v["units"][0]["mode"] = json!("");
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"fix","unit":"car","kind":"repair_vehicle","target":"friend"}));
    assert!(run(&v, "", None, 34).is_empty());
}

#[test]
fn no_unseen_or_blocked_shortcut() {
    let mut v = view();
    v["actions"][1]["x"] = json!(8);
    v["enemies"][0]["x"] = json!(14);
    assert_eq!(run(&v, "", None, 34), ["back"]);
    for row in ["ggg0ggggg", "gggkggggg", "gggg0gggg"] {
        v["exploredTerrain"][0]["cells"] = json!(row);
        assert!(run(&v, "", None, 34).is_empty());
    }
    v["exploredTerrain"][0]["cells"] = json!("ggggggggg");
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"house","type":"BASE","x":9,"y":7}));
    assert!(run(&v, "", None, 34).is_empty());
}

#[test]
fn route_needs_capability_and_rejects_new_crossfire() {
    let mut v = view();
    v["actions"].as_array_mut().unwrap().pop();
    assert!(run(&v, "", None, 34).is_empty());
    v["units"][0]["capabilities"] = json!(["march"]);
    assert_eq!(run(&v, "", None, 34), ["r:1:march:car:9:7"]);
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"other","type":"APOC","x":2,"y":7}));
    assert!(run(&v, "", None, 34).is_empty());
}

#[test]
fn stop_time_depends_on_passive_gate() {
    let v = view();
    let slow = "[FV]\nSpeed=8\nOpportunityFire=yes";
    assert_eq!(run(&v, slow, None, 16), ["back"]);
    for change in [
        "[FV]\nMobileFire=no",
        "[Gun]\nFireWhileMoving=no",
        "[FV]\nCanPassiveAquire=no",
        "[FV]\nOpportunityFire=no",
    ] {
        let rules = format!("{slow}\n{change}");
        assert!(run(&v, &rules, None, 16).is_empty());
        assert_eq!(run(&v, &rules, None, 34), ["back"]);
    }
}

#[test]
fn equal_speed_duel_cannot_choose_a_retreat_script_or_a_solo_backstep() {
    use crate::combat::{Activity, Combat};
    let mut v = view();
    v["units"][0]["type"] = json!("APOC");
    v["units"][0]["capabilities"] = json!(["march"]);
    let b = compile("[APOC]\nSpeed=8\nOpportunityFire=yes\nTurret=yes");
    let w = World::read(&v).unwrap();
    let mut map = Geography::default();
    map.update(&w);
    let ids = Registry::default().advance(&w, &b);
    let intel = Intel::read(&w, &b, Default::default());
    let t = Turn {
        w: &w,
        book: &b,
        map: &map,
        ids: &ids,
        intel: &intel,
        policy: Default::default(),
    };
    let mut plan = vec![];
    let mut tasks = Activity::default();
    let _ = Combat::default().plan(&t, &mut tasks, &mut plan);
    assert_eq!(resolve(&w, plan), ["a"]);
}
