use super::*;

#[test]
fn hard_eta_limit() {
    assert_eq!(arrival(1, 10), Some(50));
    assert_eq!(arrival(13, 10), None);
    assert_eq!(arrival(1, 0), None);
}
use crate::{
    execute::resolve,
    geography::Geography,
    rules::{Sources, tests::compile},
    strategic::Intel,
    tracking::Registry,
    world::World,
};
use serde_json::{Value, json};

fn data(extra: &str) -> Book {
    compile(&format!(
        r#"
[General]
RepairStep=8
RepairPercent=15%
RepairRate=.016
BuildSpeed=.7
[InfantryTypes]
5=ENGINEER
[ENGINEER]
Cost=500
Strength=75
Speed=4
Engineer=yes
[BuildingTypes]
5=GACNST
6=GTGCAN
7=GAWEAP
8=GAPILE
[GACNST]
ConstructionYard=yes
Cost=3000
Strength=1000
Armor=steel
[GTGCAN]
Cost=2000
Strength=1000
Armor=steel
[GAWEAP]
Factory=UnitType
Cost=2000
Strength=1000
Armor=steel
[GAPILE]
Factory=InfantryType
Cost=500
Strength=500
[WH]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
{extra}"#
    ))
}

fn view(i: u32, hp: i32) -> Value {
    json!({"frame":16*i,"tick":i,"rally":[10,10],"maxOrdersPerStep":4,
        "units":[{"id":format!("u{i}"),"type":"ENGINEER","category":"infantry","health":100,"x":9,"y":10}],
        "buildings":[{"id":format!("b{i}"),"type":"GACNST","category":"building","health":hp,"x":10,"y":10}],
        "enemies":[{"id":"foe","x":16,"y":10,"owner":"enemy","type":"APOC","health":100,"category":"vehicle"}],
        "actions":[{"id":format!("a{i}"),"unit":format!("u{i}"),"kind":"engineer_repair","target":format!("b{i}")}],
        "economy":{"credits":3000,"powerOutput":200,"powerDrain":10},
        "allies":[],"exploredTerrain":[],"neutralBuildings":[],"production":[],"terrain":[]})
}
#[derive(Default)]
struct Scene {
    book: Book,
    reg: Registry,
    map: Geography,
    em: Emergency,
    want: Vec<(u8, String)>,
}
impl Scene {
    fn new(extra: &str) -> Self {
        Self {
            book: data(extra),
            ..Default::default()
        }
    }
    fn run(&mut self, v: Value, mode: &str) -> (Vec<String>, Activity) {
        let w = World::read(&v).unwrap();
        self.map.update(&w);
        let ids = self.reg.advance(&w, &self.book);
        let intel = Intel::read(&w, &self.book, Default::default());
        let turn = Turn {
            w: &w,
            map: &self.map,
            book: &self.book,
            intel: &intel,
            ids: &ids,
            policy: Default::default(),
        };
        let mut tasks = Activity::default();
        let mut out = vec![];
        match mode {
            "occupied" => {
                tasks.occupied.insert(ids.id(w.units[0]));
            }
            "rider" => {
                tasks.riders.insert(ids.id(w.units[0]), String::from("FV"));
            }
            "prior" => {
                out.push((210, Intent::Offered(&v["actions"][1])));
            }
            _ => {}
        }
        self.want = needs(&turn);
        self.em.plan(&turn, &mut tasks, &mut out);
        let orders = resolve(&w, out);
        self.em
            .submitted(&turn, if mode == "drop" { &[] } else { &orders });
        (orders, tasks)
    }
    fn play(&mut self, v: Value) -> Vec<String> {
        self.run(v, "").0
    }
}

#[test]
fn present_legal_offer_and_current_owner_are_required() {
    for code in ["GACNST", "GTGCAN", "GAWEAP"] {
        let mut v = view(0, 35);
        v["buildings"][0]["type"] = json!(code);
        assert_eq!(Scene::new("").play(v), ["a0"], "{code}");
    }
    for kind in ["capture", "repair", "enter", "wait"] {
        let mut v = view(0, 35);
        v["actions"][0]["kind"] = json!(kind);
        assert!(Scene::new("").play(v).is_empty());
    }
    let mut v = view(0, 35);
    v["actions"] = json!([]);
    assert!(Scene::new("").play(v).is_empty());
    let mut v = view(0, 35);
    v["buildings"] = json!([]);
    assert!(Scene::new("").play(v).is_empty());
}

#[test]
fn time_to_live_spend_and_wrench_all_matter() {
    for hp in [1, 5, 75, 100] {
        assert!(Scene::new("").play(view(0, hp)).is_empty());
    }
    for extra in [
        "[GACNST]\nCost=300",
        "[ENGINEER]\nSpeed=0",
        "[ENGINEER]\nEngineer=no",
        "[General]\nRepairStep=24",
    ] {
        assert!(Scene::new(extra).play(view(0, 35)).is_empty(), "{extra}");
    }
    assert_eq!(
        Scene::new("[General]\nRepairStep=24\n[GACNST]\nClickRepairable=no").play(view(0, 35)),
        ["a0"]
    );
    let mut v = view(0, 35);
    v["economy"]["credits"] = json!(0);
    assert_eq!(Scene::new("[General]\nRepairStep=24").play(v), ["a0"]);
}

#[test]
fn damage_trend_matches_site_across_alias_changes_and_expires() {
    let hidden = |i, h| {
        let mut v = view(i, h);
        v["enemies"] = json!([]);
        v
    };
    let mut s = Scene::new("");
    assert!(s.play(hidden(0, 62)).is_empty());
    assert_eq!(s.play(hidden(1, 55)), ["a1"]);
    let mut s = Scene::new("");
    assert!(s.play(hidden(0, 62)).is_empty());
    assert!(s.play(hidden(8, 35)).is_empty());
    assert!(s.play(hidden(9, 35)).is_empty());
    assert!(s.play(hidden(10, 38)).is_empty());
}

#[test]
fn emergency_can_displace_capture_but_not_transport_or_building_sale() {
    let mut v = view(0, 35);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"capture","unit":"u0","kind":"capture","target":"oil"}));
    v["neutralBuildings"] =
        json!([{"id":"oil","type":"CAOILD","category":"building","health":100,"x":8,"y":10}]);
    assert_eq!(Scene::new("").play(v.clone()), ["a0"]);
    for mode in ["occupied", "rider"] {
        assert!(Scene::new("").run(v.clone(), mode).0.is_empty());
    }
    for kind in ["sell", "undeploy", "repair"] {
        v["actions"][1] = json!({"id":"prior","unit":"b0","kind":kind});
        let orders = Scene::new("").run(v.clone(), "prior").0;
        if kind == "repair" {
            assert_eq!(orders, ["a0", "prior"]);
        } else {
            assert_eq!(orders, ["prior"]);
        }
    }
}

#[test]
fn rejected_orders_do_not_reserve_future_actor() {
    let mut s = Scene::new("");
    assert_eq!(s.run(view(0, 35), "drop").0, ["a0"]);
    assert!(s.em.live.is_none());
    assert_eq!(s.play(view(1, 35)), ["a1"]);
    assert!(s.em.live.is_some());
    let mut v = view(2, 35);
    v["actions"] = json!([]);
    let (orders, tasks) = s.run(v, "");
    assert!(orders.is_empty());
    assert_eq!(tasks.occupied.len(), 1);
}

#[test]
fn recovery_requires_missing_actor_and_a_large_gain() {
    for (present, hp, expected) in [
        (false, 100, 1),
        (false, 35, 0),
        (false, 42, 0),
        (true, 100, 0),
    ] {
        let mut s = Scene::new("");
        assert_eq!(s.play(view(0, 35)), ["a0"]);
        let mut v = view(1, hp);
        if !present {
            v["units"] = json!([]);
            v["actions"] = json!([]);
        }
        let (orders, tasks) = s.run(v, "");
        assert!(orders.is_empty());
        assert_eq!(tasks.verified, expected);
        assert!(s.em.live.is_none());
        assert!(s.play(view(2, 35)).is_empty());
    }
}

#[test]
fn blocks_unknown_wall_and_exposed_approaches() {
    let mut v = view(0, 35);
    v["units"][0]["x"] = json!(8);
    assert!(Scene::new("").play(v.clone()).is_empty());
    v["terrain"] = json!([{"x":9,"y":10,"kind":0}]);
    assert_eq!(Scene::new("").play(v.clone()), ["a0"]);
    v["terrain"][0]["overlay"] = json!("GAWALL");
    assert!(Scene::new("").play(v).is_empty());
    let mut v = view(0, 35);
    v["enemies"][0]["x"] = json!(13);
    assert!(Scene::new("[Gun]\nDamage=100").play(v).is_empty());
}

#[test]
fn stalls_release_and_cool_down() {
    let mut s = Scene::new("");
    assert_eq!(s.play(view(0, 35)), ["a0"]);
    for i in 1..=11 {
        assert!(s.play(view(i, 35)).is_empty());
    }
    let (orders, tasks) = s.run(view(12, 35), "");
    assert!(orders.is_empty());
    assert!(tasks.events.contains(&"rescue_stalled"));
    assert!(tasks.occupied.is_empty());
    assert!(s.play(view(13, 35)).is_empty());
}

#[test]
fn production_requires_funding_queue_offer_and_time() {
    let mut v = view(0, 45);
    v["units"] = json!([]);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"p","type":"GAPILE","category":"building","x":9,"y":10,"health":100}));
    v["actions"] = json!([{"id":"train","kind":"produce","type":"ENGINEER","category":"infantry"}]);
    let mut s = Scene::new("[Gun]\nDamage=35");
    s.play(v.clone());
    assert_eq!(s.want, [(225, "ENGINEER".to_owned())]);
    for mode in 0..5 {
        let mut blocked = v.clone();
        match mode {
            0 => blocked["actions"] = json!([]),
            1 => blocked["economy"]["credits"] = json!(800),
            2 => blocked["production"] = json!([{"category":"infantry"}]),
            3 => blocked["buildings"][0]["health"] = json!(15),
            _ => blocked["units"] = view(0, 45)["units"].clone(),
        }
        s.play(blocked);
        assert!(s.want.is_empty(), "{mode}");
    }
}

#[test]
#[ignore = "set ARES_RULES_INI to original rulesmd.ini"]
fn original_wrench_and_engineer_types() {
    let Some(file) = std::env::var_os("ARES_RULES_INI") else {
        eprintln!("SKIP missing ARES_RULES_INI");
        return;
    };
    let b = Book::load(
        &Sources {
            base: Some(file.into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(
        (b.repair_step, b.repair_period, b.repair_percent),
        (8, 14, 150)
    );
    let s = b.get("GACNST", "building", 0, None);
    let w = Wrench::read(&b, s);
    assert_eq!(
        w,
        Wrench {
            step: 8,
            period: 14,
            cost: 3
        }
    );
    assert_eq!(w.rate(3), 571);
    assert_eq!(w.rate(2), 0);
    for code in b.codes_of_role(Role::Engineer) {
        let eng = b.get(code, "infantry", 0, None);
        assert!(eng.engineer, "{code}");
        assert_eq!(eng.price, 500);
        assert!(arrival(1, eng.speed).is_some());
    }
}
#[test]
fn only_one_reservation_and_prefer_the_nearest_engineer_for_the_yard() {
    let mut v = view(0, 35);
    v["buildings"].as_array_mut().unwrap().push(
        json!({"id":"cannon","type":"GTGCAN","category":"building","health":35,"x":9,"y":11}),
    );
    v["units"].as_array_mut().unwrap().insert(
        0,
        json!({"id":"far","type":"ENGINEER","category":"infantry","health":100,"x":7,"y":10}),
    );
    v["terrain"] = json!([{"x":8,"y":10,"kind":0},{"x":9,"y":10,"kind":0}]);
    v["enemies"][0]["x"] = json!(15);
    v["actions"] = json!([
        {"id":"farYard","unit":"far","kind":"engineer_repair","target":"b0"},
        {"id":"nearCannon","unit":"u0","kind":"engineer_repair","target":"cannon"},
        {"id":"nearYard","unit":"u0","kind":"engineer_repair","target":"b0"}
    ]);
    let (orders, tasks) = Scene::new("").run(v, "");
    assert_eq!(orders, ["nearYard"]);
    assert_eq!(tasks.occupied.len(), 1);
}

#[test]
fn reassessment_stops_only_when_supported() {
    for can in [false, true] {
        let mut s = Scene::new("");
        assert_eq!(s.play(view(0, 35)), ["a0"]);
        for i in [1, 2] {
            let mut v = view(i, 80);
            v["enemies"] = json!([]);
            let (orders, tasks) = s.run(v, "");
            assert!(orders.is_empty() && tasks.occupied.len() == 1);
        }
        let mut v = view(3, 80);
        v["enemies"] = json!([]);
        v["actions"] = if can {
            json!([{"id":"cancel","kind":"stop","unit":"u3"}])
        } else {
            json!([])
        };
        let (orders, tasks) = s.run(v, "");
        assert!(tasks.events.contains(&"rescue_reassessed"));
        assert!(s.em.live.is_none());
        if can {
            assert_eq!(orders, ["cancel"]);
        } else {
            assert!(orders.is_empty());
        }
    }
}

#[test]
fn exact_lifetime_boundary_is_too_late() {
    let w = Window {
        hp: 34,
        eta: 50,
        net: 5000,
        cost: 500,
        value: 3000,
        priority: 5,
        full: 1000,
    };
    assert!(w.score().is_none());
    assert!(Window { hp: 35, ..w }.score().is_some());
    assert!(
        Window {
            hp: 35,
            net: 1,
            ..w
        }
        .score()
        .is_none()
    );
}

#[test]
fn nearby_attacker_and_wrench_steps_must_not_interrupt_entry() {
    for code in ["GAWEAP", "GTGCAN", "GACNST"] {
        for pressure in [false, true] {
            let mut s = Scene::new("[Gun]\nDamage=90");
            let setup = |i, h| {
                let mut v = view(i, h);
                v["buildings"][0]["type"] = json!(code);
                v
            };
            assert_eq!(s.play(setup(0, 40)), ["a0"]);
            for (i, h) in [
                (1, 40),
                (2, 40),
                (3, 45),
                (4, 45),
                (5, 35),
                (6, 30),
                (7, 30),
                (8, 30),
            ] {
                let mut v = setup(i, h);
                v["units"][0]["capabilities"] = json!(["stop"]);
                if pressure {
                    v["enemies"][0]["x"] = json!(13);
                } else {
                    v["enemies"] = json!([]);
                }
                let (orders, tasks) = s.run(v, "");
                assert!(
                    orders.is_empty() && tasks.occupied.len() == 1,
                    "{code} {pressure} {i} {orders:?}"
                );
                assert_eq!(tasks.verified, 0);
            }
            let mut v = setup(9, 100);
            v["units"] = json!([]);
            v["actions"] = json!([]);
            assert_eq!(s.run(v, "").1.verified, 1);
        }
    }
}

#[test]
fn high_health_alone_does_not_release_and_threat_resets_quiet_period() {
    let mut s = Scene::new("");
    assert_eq!(s.play(view(0, 40)), ["a0"]);
    for i in 1..=7 {
        let mut v = view(i, 85);
        if i != 3 {
            v["enemies"] = json!([]);
        }
        if i == 6 {
            v["buildings"][0]["health"] = json!(75);
        }
        if i == 7 {
            v["frame"] = json!(8 * 16);
        }
        v["units"][0]["capabilities"] = json!(["stop"]);
        let (orders, tasks) = s.run(v, "");
        assert!(
            orders.is_empty() && tasks.occupied.len() == 1,
            "at step {i}"
        );
    }
    let mut v = view(9, 100);
    v["enemies"] = json!([]);
    let (_, tasks) = s.run(v, "");
    assert!(tasks.events.contains(&"rescue_recovered_other"));
    assert!(tasks.occupied.is_empty());
    assert_eq!(tasks.verified, 0);
}
