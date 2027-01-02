use super::*;
use crate::{
    construction::Construction,
    execute,
    geography::Geography,
    options::Policy,
    rules::{Book, tests::compile_art},
    strategic::Intel,
    tracking::Registry,
    world::World,
};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug)]
enum Other {
    None,
    Folds,
    Occupies,
    Escapes,
}

struct Trial {
    book: Book,
    reg: Registry,
    yard: Construction,
    redeploy: Option<bool>,
}

impl Trial {
    fn new() -> Self {
        let book = compile_art(
            "[General]\nBaseUnit=AMCV,SMCV\n[VehicleTypes]\n9=AMCV\n10=SMCV\n\
             [AMCV]\nDeploysInto=GACNST\nSpeed=4\n[SMCV]\nDeploysInto=NACNST\nSpeed=4\n\
             [BuildingTypes]\n10=GACNST\n11=NACNST\n[GACNST]\nConstructionYard=yes\n\
             [NACNST]\nConstructionYard=yes\n[I]\nEngineer=yes\n",
            "[GACNST]\nFoundation=4x4\n[NACNST]\nFoundation=4x4\n",
        );
        Self {
            book,
            reg: Registry::default(),
            yard: Construction::default(),
            redeploy: Some(true),
        }
    }

    fn tick(&mut self, v: &Value, other: Other) -> (Vec<String>, Activity) {
        let w = World::read(v).unwrap();
        let ids = self.reg.advance(&w, &self.book);
        let policy = Policy {
            redeploy: self.redeploy,
            ..Default::default()
        };
        let intel = Intel::read(&w, &self.book, policy);
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &self.book,
            map: &Geography::default(),
            intel: &intel,
            policy,
        };
        let mut a = Activity::default();
        let mut plan = Vec::new();
        self.yard.observe(&t, &mut a);
        if matches!(other, Other::Folds) {
            assert!(a.deploying.claim_fold(w.bases[0].pos));
            plan.push((251, Intent::Offered(w.actions(w.bases[0]).next().unwrap())));
        }
        if matches!(other, Other::Occupies) {
            a.occupied.insert(ids.id(w.units[0]));
        }
        self.yard.plan(&t, &mut a, &mut plan);
        if matches!(other, Other::Escapes) {
            assert!(!a.occupied.contains(&ids.id(w.units[0])));
            plan.push((255, Intent::Route(w.units[0], Cell(32, 11), false)));
        }
        let sent = execute::resolve(&w, plan);
        self.yard
            .submitted(&t, &execute::dispatched(&t, &sent), &sent);
        (sent, a)
    }
    fn step(&mut self, v: &Value) -> Vec<String> {
        self.tick(v, Other::None).0
    }
}

fn unit(id: &str, x: i32) -> Value {
    json!({"id":id,"type":"AMCV","category":"vehicle","x":x,"y":11,
           "health":100,"capabilities":["march"]})
}

fn scene(now: u32, wheels: bool) -> Value {
    let mut v = json!({"frame":now,"tick":now/16,"rally":[10,10],"exploredTerrain":[],
        "buildings":[],"units":[],"production":[],"terrain":[],"neutralBuildings":[],
        "enemies":[{"id":"car","owner":"red","type":"FV","category":"vehicle","x":14,"y":11,"health":100}]});
    if wheels {
        v["units"] = json!([unit("m", 11)]);
        v["actions"] = json!([{"id":"down","unit":"m","kind":"deploy"}]);
    } else {
        v["buildings"] =
            json!([{"id":"a","type":"GACNST","category":"building","x":10,"y":10,"health":100}]);
        v["actions"] = json!([{"id":"up","unit":"a","kind":"undeploy"}]);
    }
    v
}

#[test]
fn plot_a_live_engineer_needs_a_current_legal_fold() {
    for (room, allow) in [(None, true), (Some(false), false), (Some(true), true)] {
        let mut trial = Trial::new();
        trial.redeploy = room;
        for (tick, x, hp, offer, fold) in [
            (1, 17, 100, true, false),
            (2, 16, 0, true, false),
            (3, 16, 100, false, false),
            (4, 16, 100, true, allow),
        ] {
            let mut v = scene(tick * 16, false);
            v["enemies"][0] = json!({"id":"e","type":"I","category":"infantry","owner":"red","x":x,"y":11,"health":hp});
            if !offer {
                v["actions"] = json!([]);
            }
            assert_eq!(trial.step(&v) == ["up"], fold, "{room:?} tick {tick}");
        }
    }
}

#[test]
fn a_dropped_request_and_an_unrealized_order_can_both_retry() {
    let mut trial = Trial::new();
    let mut v = scene(1600, false);
    v["maxOrdersPerStep"] = json!(0);
    assert!(trial.step(&v).is_empty());
    assert_eq!(trial.step(&scene(1616, false)), ["up"]);
    let mut again = scene(1632, false);
    again["buildings"][0]["id"] = json!("new");
    again["actions"][0] = json!({"id":"retry","unit":"new","kind":"undeploy"});
    assert_eq!(trial.step(&again), ["retry"]);
    let (cmd, a) = trial.tick(&scene(1648, true), Other::None);
    assert!(cmd.is_empty() && a.events.contains(&"yard_hides"));
    assert!(!a.deploying.blocks(Cell(11, 11), 0));
    let mut clear = scene(1664, true);
    clear["enemies"] = json!([]);
    assert_eq!(trial.step(&clear), ["down"]);
    assert!(
        trial.step(&scene(1680, false)).is_empty(),
        "cooldown for this car"
    );
    let mut man = scene(1696, false);
    man["enemies"][0] =
        json!({"id":"e","type":"I","category":"infantry","owner":"red","x":14,"y":11,"health":100});
    assert_eq!(trial.step(&man), ["up"], "an engineer takes priority");
}

#[test]
fn the_fold_receipt_and_the_vehicle_belong_to_one_yard() {
    let mut trial = Trial::new();
    let mut v = scene(1600, false);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"b","type":"GACNST","category":"building","x":40,"y":10}));
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"other","type":"FV","category":"vehicle","owner":"red","x":44,"y":11}));
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"up2","unit":"b","kind":"undeploy"}));
    v["maxOrdersPerStep"] = json!(1);
    let (cmd, a) = trial.tick(&v, Other::None);
    assert_eq!(cmd, ["up"]);
    assert_eq!(a.events.iter().filter(|&&e| e == "yard_ducks").count(), 2);
    let mut next = scene(1616, true);
    next["enemies"] = v["enemies"].clone();
    next["units"]
        .as_array_mut()
        .unwrap()
        .push(unit("other_mcv", 41));
    next["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"unrelated","unit":"other_mcv","kind":"deploy"}));
    assert_eq!(trial.step(&next), ["unrelated"]);
}

#[test]
fn a_transfer_cannot_donate_its_fold_or_be_delayed_by_a_local_alarm() {
    let mut trial = Trial::new();
    let (cmd, a) = trial.tick(&scene(1600, false), Other::Folds);
    assert_eq!(cmd, ["up"]);
    assert!(!a.events.contains(&"yard_ducks"));
    assert_eq!(trial.step(&scene(1616, true)), ["down"]);
    for mode in [Other::Occupies, Other::Escapes] {
        let mut trial = Trial::new();
        assert_eq!(trial.step(&scene(1600, false)), ["up"]);
        let (cmd, _) = trial.tick(&scene(1616, true), mode);
        match mode {
            Other::Escapes => assert_eq!(cmd, ["r:101:march:m:32:11"]),
            Other::Occupies => assert!(cmd.is_empty()),
            _ => unreachable!(),
        }
        assert_eq!(trial.step(&scene(1632, true)), ["down"], "{mode:?}");
    }
}

#[test]
fn new_alias_keeps_the_deadline_but_a_lost_identity_or_reset_does_not() {
    for (why, end, hiding) in [
        ("rename", 1632, true),
        ("time reset", 1440, false),
        ("missing", 1648, false),
        ("deadline", 2528, false),
    ] {
        let mut trial = Trial::new();
        assert_eq!(trial.step(&scene(1600, false)), ["up"]);
        assert!(trial.step(&scene(1616, true)).is_empty());
        if why == "missing" {
            let mut gone = scene(1632, true);
            gone["units"] = json!([]);
            gone["actions"] = json!([]);
            trial.step(&gone);
        }
        if why == "deadline" {
            for now in (1632..end).step_by(16) {
                assert!(trial.step(&scene(now, true)).is_empty(), "{why} at {now}");
            }
        }
        let mut next = scene(end, true);
        next["units"][0]["id"] = json!("renamed");
        next["actions"][0]["unit"] = json!("renamed");
        assert_eq!(trial.step(&next).is_empty(), hiding, "{why}");
    }
}

#[test]
fn no_handoff_to_an_old_wrong_ambiguous_or_late_vehicle() {
    for why in ["old", "wrong", "ambiguous", "elsewhere", "late"] {
        let mut trial = Trial::new();
        let mut v = scene(1600, false);
        if why == "old" {
            v["units"] = json!([unit("parked", 9)]);
        }
        assert_eq!(trial.step(&v), ["up"]);
        let mut next = scene(if why == "late" { 1920 } else { 1616 }, true);
        match why {
            "wrong" => next["units"][0]["type"] = json!("SMCV"),
            "ambiguous" => next["units"].as_array_mut().unwrap().push(unit("twin", 11)),
            "elsewhere" => next["units"][0]["x"] = json!(12),
            _ => {}
        }
        assert!(trial.step(&next).iter().any(|s| s == "down"), "{why}");
    }
}
