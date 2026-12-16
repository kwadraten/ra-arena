use super::*;
use crate::{
    execute::resolve, geography::Geography, options::Options, rules::tests::compile,
    strategic::Intel, tracking::Registry,
};
use serde_json::{Value, json};

#[derive(Default)]
struct Test {
    ids: Registry,
    manager: Manager,
    ablate: bool,
    conflict: Option<&'static str>,
    events: Vec<&'static str>,
}

fn scene(frame: u32, seated: bool, health: i32) -> Value {
    let mut v = json!({
        "frame":frame,"tick":frame/16,"rally":[10,7],"maxOrdersPerStep":1,
        "units":[{"id":"car","type":"FV","category":"vehicle","x":10,"y":7,"health":95},
            {"id":"tank","type":"APOC","category":"vehicle","x":11,"y":7,"health":health}],
        "enemies":[],"exploredTerrain":[],"terrain":[],"buildings":[],"neutralBuildings":[],"production":[],
        "actions":[{"id":"exit","kind":"unload","unit":"car"},
            {"id":"fix","kind":"repair_vehicle","unit":"car","target":"tank"}]
    });
    if seated {
        v["units"][0]["mode"] = json!("repair");
    } else {
        v["units"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"r","type":"ENGINEER","category":"infantry","x":9,"y":7}));
        v["actions"] = json!([{"id":"ride","unit":"r","kind":"board","target":"car"}]);
    }
    v
}
impl Test {
    fn step(&mut self, v: &Value) -> Vec<String> {
        let b = compile(
            "[FV]\nWeapon2=Fix\nStrength=200\n[Fix]\nDamage=-50\nROF=80\nRange=2\n[InfantryTypes]\n3=ENGINEER\n[ENGINEER]\nEngineer=yes\nSize=1\nIFVMode=1",
        );
        let w = World::read(v).unwrap();
        let ids = self.ids.advance(&w, &b);
        let intel = Intel::read(&w, &b, Default::default());
        let policy = if self.ablate {
            Options::parse(["--ablate".into(), "field-repair".into()])
                .unwrap()
                .policy
        } else {
            Default::default()
        };
        let map = Geography::default();
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &b,
            intel: &intel,
            policy,
            map: &map,
        };
        let mut tasks = Activity::default();
        if let Some(id) = self.conflict {
            tasks
                .occupied
                .insert(ids.id(*w.units.iter().find(|o| o.id == id).unwrap()));
        }
        let mut plan = vec![];
        self.manager.plan(&t, &mut tasks, &mut plan);
        if let Some(a) = w.offers.first() {
            plan.push((255, Intent::Offered(a)));
        }
        let orders = resolve(&w, plan);
        self.manager.submitted(&t, &orders);
        self.events = tasks.events;
        orders
    }
}

#[test]
fn borrowed_engineer_returns_after_only_observed_recovery() {
    let mut b = Test::default();
    assert_eq!(b.step(&scene(0, false, 40)), ["ride"]);
    assert_eq!(b.step(&scene(16, true, 40)), ["fix"]);
    assert!(b.events.contains(&"repair_mode_observed"));
    assert!(b.step(&scene(32, true, 65)).is_empty());
    assert!(b.events.contains(&"repair_hp_up"));
    assert_eq!(b.step(&scene(48, true, 100)), ["exit"]);
    assert!(!b.events.contains(&"field_return_observed"));
    assert!(b.step(&scene(64, true, 100)).is_empty());
    let mut returned = scene(80, false, 100);
    returned["units"][2]["id"] = json!("new");
    assert!(b.step(&returned).is_empty());
    assert!(b.events.contains(&"field_return_observed"));
    assert!(b.manager.field.is_none());
}
#[test]
fn higher_priority_actions_retry_each_unsubmitted_phase() {
    let mut b = Test::default();
    let busy = |mut v: Value| {
        v["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"urgent","kind":"produce","category":"building","type":"PLANT"}));
        v
    };
    assert_eq!(b.step(&busy(scene(0, false, 45))), ["urgent"]);
    assert_eq!(b.step(&scene(16, false, 45)), ["ride"]);
    assert_eq!(b.step(&busy(scene(32, true, 45))), ["urgent"]);
    assert_eq!(b.step(&scene(48, true, 55)), ["fix"]);
    assert!(!b.events.contains(&"repair_hp_up"));
    assert_eq!(b.step(&busy(scene(64, true, 100))), ["urgent"]);
    assert_eq!(b.step(&scene(80, true, 100)), ["exit"]);
}
#[test]
fn ablation_and_existing_commitments_win() {
    for who in ["tank", "car", "r"] {
        let mut b = Test {
            conflict: Some(who),
            ..Default::default()
        };
        assert!(b.step(&scene(0, false, 40)).is_empty(), "{who}");
        assert!(b.manager.field.is_none());
    }
    let mut b = Test {
        ablate: true,
        ..Default::default()
    };
    assert!(b.step(&scene(0, false, 40)).is_empty());
    assert!(b.manager.field.is_none());
    let mut b = Test::default();
    assert_eq!(b.step(&scene(0, false, 40)), ["ride"]);
    b.conflict = Some("r");
    assert!(b.step(&scene(16, false, 40)).is_empty());
    assert!(b.events.contains(&"field_interrupted"));
}
#[test]
fn emergency_or_capture_releases_a_seated_engineer() {
    for job in ["GACNST", "GAWEAP", "CAOILD"] {
        let mut b = Test::default();
        assert_eq!(b.step(&scene(0, false, 40)), ["ride"]);
        assert_eq!(b.step(&scene(16, true, 40)), ["fix"]);
        let mut v = scene(32, true, 40);
        let k = if job == "CAOILD" {
            "neutralBuildings"
        } else {
            "buildings"
        };
        v[k] = json!([{"id":"help","type":job,"category":"building","health":25,"x":13,"y":8}]);
        assert_eq!(b.step(&v), ["exit"], "{job}");
        assert!(!b.events.contains(&"repair_hp_up"));
    }
}
#[test]
fn an_empty_seat_or_ambiguous_return_is_not_proof() {
    for n in [0, 2] {
        let mut b = Test::default();
        b.step(&scene(0, false, 40));
        b.step(&scene(16, true, 40));
        assert_eq!(b.step(&scene(32, true, 100)), ["exit"]);
        let mut v = scene(48, false, 100);
        if n == 0 {
            v["units"].as_array_mut().unwrap().pop();
        } else {
            v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"another","type":"ENGINEER","x":11,"y":8}));
        }
        assert!(b.step(&v).is_empty());
        assert!(b.events.contains(&"field_interrupted"));
        assert!(!b.events.contains(&"field_return_observed"));
    }
}
#[test]
fn no_unload_offer_expires_and_vehicle_becomes_available_again() {
    let mut b = Test::default();
    b.step(&scene(0, false, 40));
    b.step(&scene(16, true, 40));
    for at in [32, 352] {
        let mut v = scene(at, true, 100);
        v["actions"] = json!([]);
        assert!(b.step(&v).is_empty());
    }
    assert!(b.manager.field.is_none());
    assert_eq!(b.step(&scene(528, false, 40)), ["ride"]);
}
