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
    disabled: Option<&'static str>,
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
        let b = crate::rules::tests::compile_art(
            "[FV]\nWeapon2=Fix\nStrength=200\n[Fix]\nDamage=-50\nROF=80\nRange=2\n[InfantryTypes]\n3=ENGINEER\n[ENGINEER]\nEngineer=yes\nSize=1\nIFVMode=1\n[BuildingTypes]\n1=GACNST\n2=GAWEAP\n3=CAOILD\n4=NADEPT\n5=GAREFN\n[GAREFN]\nDockUnload=yes\nNumberOfDocks=1\nRefinery=yes\n[VehicleTypes]\n4=CMIN\n[CMIN]\nHarvester=yes\nTeleporter=yes\nStorage=20\nDock=GAREFN\nStrength=1000\n[NADEPT]\nUnitRepair=yes\nStrength=1200\n[HARV]\nHarvester=yes\nDock=GAREFN\nStorage=40\nStrength=1000\n[Jump]\nROF=60\n[GACNST]\nConstructionYard=yes\n[GAWEAP]\nFactory=UnitType\n[CAOILD]\nCapturable=yes\nProduceCashAmount=20",
            "[NADEPT]\nFoundation=4x3\n",
        );
        let w = World::read(v).unwrap();
        let ids = self.ids.advance(&w, &b);
        let intel = Intel::read(&w, &b, Default::default());
        let policy = if let Some(module) = self.disabled {
            Options::parse(["--ablate".into(), module.into()])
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
        self.manager.observe_crew(&t, &mut tasks);
        self.manager.plan(&t, &mut tasks, &mut plan);
        if let Some(a) = w.offers.first() {
            plan.push((255, Intent::Offered(a)));
        }
        let orders = resolve(&w, plan);
        self.manager
            .submitted(&t, &orders, &crate::execute::dispatched(&t, &orders));
        self.events = tasks.events;
        orders
    }
}

mod repair;

#[test]
fn borrowed_engineer_returns_after_only_observed_recovery() {
    let mut b = Test::default();
    assert_eq!(b.step(&scene(0, false, 40)), ["ride"]);
    let mut booked = BTreeSet::new();
    b.manager.commitments(&mut booked);
    assert_eq!(booked.len(), 3, "driver, engineer and patient");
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
    booked.clear();
    b.manager.commitments(&mut booked);
    assert!(booked.is_empty());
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
        disabled: Some("field-repair"),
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

#[test]
fn bfrt_and_fv_board_combat_crew_via_board_only_and_recover() {
    let book = compile(
        r#"
[VehicleTypes]
1=BFRT
2=FV
[InfantryTypes]
1=GGI
2=E1
[BFRT]
Cost=2000
Strength=600
Speed=6
Passengers=5
SizeLimit=2
OpenTopped=yes
[FV]
Cost=600
Strength=200
Speed=8
Passengers=1
SizeLimit=1
Gunner=yes
WeaponCount=3
Weapon1=Basic
Weapon2=Fix
Weapon3=Missiles
[GGI]
Cost=400
Strength=130
Speed=4
Size=1
IFVMode=2
Primary=Rocket
[Rocket]
Damage=35
ROF=40
Range=5
[Missiles]
Damage=45
ROF=40
Range=6
[Basic]
Damage=20
ROF=30
Range=4
[Fix]
Damage=-50
ROF=80
Range=2
[E1]
Cost=100
Strength=125
Speed=4
Size=1
Primary=Basic
"#,
    );

    let mut reg = Registry::default();
    let mut mgr = Manager::default();
    let map = Geography::default();

    let run = |reg: &mut Registry, mgr: &mut Manager, v: &Value, ablate: bool| {
        let w = World::read(v).unwrap();
        let ids = reg.advance(&w, &book);
        let intel = Intel::read(&w, &book, Default::default());
        let policy = if ablate {
            Options::parse(["--ablate".into(), "carrier-crew".into()])
                .unwrap()
                .policy
        } else {
            Default::default()
        };
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &book,
            intel: &intel,
            policy,
            map: &map,
        };
        let mut tasks = Activity::default();
        let mut plan = vec![];
        mgr.observe_crew(&t, &mut tasks);
        mgr.plan(&t, &mut tasks, &mut plan);
        let orders = resolve(&w, plan);
        mgr.submitted(&t, &orders, &crate::execute::dispatched(&t, &orders));
        (
            orders,
            tasks.events,
            tasks.riders.clone(),
            tasks.occupied.clone(),
            open_seats(&t),
            ids.id(w.units[0]),
        )
    };

    // Multi-step BFRT loading of 3 GGIs via offered `board`
    let step_json = |frame: u32, units: Value, actions: Value| {
        json!({
            "frame": frame, "tick": frame / 16, "rally": [10, 7], "maxOrdersPerStep": 4,
            "units": units, "actions": actions,
            "enemies": [], "exploredTerrain": [], "terrain": [], "buildings": [], "neutralBuildings": [], "production": []
        })
    };

    let v0 = step_json(
        0,
        json!([
            {"id":"bf","type":"BFRT","category":"vehicle","x":10,"y":7,"health":100,"capabilities":["stop"],"capacity":5,"occupants":0,"passengers":[]},
            {"id":"g1","type":"GGI","category":"infantry","x":11,"y":7,"capabilities":["march"]},
            {"id":"g2","type":"GGI","category":"infantry","x":12,"y":7,"capabilities":["march"]},
            {"id":"g3","type":"GGI","category":"infantry","x":14,"y":7,"capabilities":["march"]}
        ]),
        json!([{"id":"b1","kind":"board","unit":"g1","target":"bf"}]),
    );
    let (o0, e0, _, _, open0, bf_actor) = run(&mut reg, &mut mgr, &v0, false);
    assert_eq!(o0, ["b1"]);
    assert!(e0.contains(&"crew_claim"));
    assert!(open0 > 0);
    assert!(o0.iter().all(|s| !s.contains(":enter:")));

    // g1 joins the manifest. Board g2.
    let v1 = step_json(
        16,
        json!([
            {"id":"bf","type":"BFRT","category":"vehicle","x":10,"y":7,"health":100,"capabilities":["stop"],"capacity":5,"occupants":1,"passengers":["g1"]},
            {"id":"g2","type":"GGI","category":"infantry","x":12,"y":7,"capabilities":["march"]},
            {"id":"g3","type":"GGI","category":"infantry","x":14,"y":7,"capabilities":["march"]}
        ]),
        json!([{"id":"b2","kind":"board","unit":"g2","target":"bf"}]),
    );
    let (o1, e1, riders1, _, _, _) = run(&mut reg, &mut mgr, &v1, false);
    assert_eq!(o1, ["b2"]);
    assert!(e1.contains(&"crew_boarded"));
    assert_eq!(riders1.get(&bf_actor).map(String::as_str), Some("GGI"));

    // g2 joins the manifest. Approach g3 without an authorized boarding yet.
    let v2 = step_json(
        32,
        json!([
            {"id":"bf","type":"BFRT","category":"vehicle","x":10,"y":7,"health":100,"capabilities":["stop"],"capacity":5,"occupants":2,"passengers":["g1","g2"]},
            {"id":"g3","type":"GGI","category":"infantry","x":14,"y":7,"capabilities":["march"]}
        ]),
        json!([]),
    );
    let (o2, e2, _, _, _, _) = run(&mut reg, &mut mgr, &v2, false);
    assert!(e2.contains(&"crew_boarded"));
    assert!(o2.iter().any(|s| s.contains(":stop:bf")));
    assert!(o2.iter().any(|s| s.contains(":march:g3:")));
    assert!(o2.iter().all(|s| !s.contains(":enter:")));

    // g3 boards and then no more nearby infantry -> BFRT released from occupied while keeping riders
    let v3 = step_json(
        48,
        json!([
            {"id":"bf","type":"BFRT","category":"vehicle","x":10,"y":7,"health":100,"capabilities":["stop"],"capacity":5,"occupants":2,"passengers":["g1","g2"]},
            {"id":"g3","type":"GGI","category":"infantry","x":11,"y":7,"capabilities":["march"]}
        ]),
        json!([{"id":"b3","kind":"board","unit":"g3","target":"bf"}]),
    );
    let (o3, _, _, _, _, _) = run(&mut reg, &mut mgr, &v3, false);
    assert_eq!(o3, ["b3"]);
    let v4 = step_json(
        64,
        json!([{"id":"bf","type":"BFRT","category":"vehicle","x":10,"y":7,"health":100,"capabilities":["stop"],"capacity":5,"occupants":3,"passengers":["g1","g2","g3"]}]),
        json!([{"id":"u","kind":"unload","unit":"bf"}]),
    );
    let (o4, e4, riders4, occ4, _, _) = run(&mut reg, &mut mgr, &v4, false);
    assert!(o4.is_empty());
    assert!(e4.contains(&"crew_boarded"));
    assert_eq!(riders4.get(&bf_actor).map(String::as_str), Some("GGI"));
    assert!(!occ4.contains(&bf_actor));

    for case in [
        "legal",
        "count",
        "vanished",
        "wrong",
        "contradiction",
        "full",
        "active",
    ] {
        let mut r = Registry::default();
        let mut m = Manager::default();
        let mut ready = v0.clone();
        ready["units"].as_array_mut().unwrap().truncate(2);
        ready["actions"] = json!([]);
        ready["units"][1]["capabilities"] = json!(["march", "board"]);
        if case == "full" {
            ready["units"][0]["passengers"] = json!(["a", "b", "c", "d", "e"]);
            ready["units"][0]["occupants"] = json!(5);
        }
        let (o, _, _, occupied, _, cid) = run(&mut r, &mut m, &ready, false);
        if case == "full" {
            assert!(o.is_empty() && !occupied.contains(&cid));
            continue;
        }
        assert_eq!(o, ["r:0:board:g1:bf"], "{case}");
        let mut after = v1.clone();
        after["units"].as_array_mut().unwrap().truncate(1);
        after["actions"] = json!([]);
        match case {
            "vanished" => after["units"][0] = ready["units"][0].clone(),
            "wrong" => after["units"][0]["passengers"] = json!(["g5"]),
            "contradiction" => after["units"][0]["occupants"] = json!(2),
            "count" => {
                after["units"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("passengers");
            }
            "active" => {
                after["units"] = ready["units"].clone();
                after["enemies"] = json!([{"id":"r","type":"E1","category":"infantry","owner":"red","x":12,"y":7,"health":100}]);
            }
            _ => {}
        }
        let (_, events, riders, occupied, _, _) = run(&mut r, &mut m, &after, false);
        let evidence = matches!(case, "legal" | "count");
        assert_eq!(riders.contains_key(&cid), evidence, "{case} {events:?}");
        assert_eq!(
            events.contains(&"crew_boarded"),
            evidence,
            "{case} {events:?}"
        );
        if case == "active" {
            assert!(!occupied.contains(&cid), "{events:?}");
        }
    }

    // FV + GGI boarding + ablation counterexample
    let fv_json = step_json(
        0,
        json!([
            {"id":"fv","type":"FV","category":"vehicle","x":10,"y":7,"health":100},
            {"id":"g1","type":"GGI","category":"infantry","x":11,"y":7}
        ]),
        json!([{"id":"b_fv","kind":"board","unit":"g1","target":"fv"}]),
    );
    let (o_off, _, _, _, open_off, _) = run(
        &mut Registry::default(),
        &mut Manager::default(),
        &fv_json,
        true,
    );
    assert!(o_off.is_empty() && open_off == 0);
    let mut crew = Manager::default();
    let (o_fv, _, _, occupied, _, car) = run(&mut Registry::default(), &mut crew, &fv_json, false);
    assert_eq!(o_fv, ["b_fv"]);
    let mut booked = BTreeSet::new();
    crew.commitments(&mut booked);
    assert!(booked.contains(&car) && booked.len() == 2);
    assert_eq!(booked, occupied, "pickup is pending before anyone boards");
}
