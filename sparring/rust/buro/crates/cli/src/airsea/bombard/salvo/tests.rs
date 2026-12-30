use super::*;
use crate::{
    airsea::{soviet, spot},
    execute::{dispatched, resolve},
    options::{MatchMode, Options, Policy},
    rules::{Book, tests::compile},
    strategic::Intel,
    tracking::Registry,
    world::World,
};
use serde_json::{Value, json};

struct Patrol {
    salvo: Salvo,
    registry: Registry,
    book: Book,
    map: Geography,
}

impl Patrol {
    fn new(extra: &str) -> Self {
        let book = compile(&format!(
            "[VehicleTypes]\n4=SUB\n[BuildingTypes]\n3=NAYARD\n\
            [NAYARD]\nStrength=1000\nFactory=UnitType\nNaval=yes\n\
            [SUB]\nStrength=600\nArmor=heavy\nSpeed=4\nNaval=yes\nNavalTargeting=5\nUnderwater=yes\nPrimary=Tube\n\
            [Tube]\nDamage=100\nROF=16\nRange=7\nSpeed=25\nProjectile=Fish\nWarhead=Splash\n\
            [Splash]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n\
            [Fish]\nROT=12\n{extra}"
        ));
        Self {
            salvo: Salvo::default(),
            registry: Registry::default(),
            book,
            map: Geography::default(),
        }
    }

    fn turn(&mut self, tick: u32, case: &str) -> (bool, Vec<String>) {
        // Neither our aliases nor the observed hostile alias survive a decision.
        let size = if case == "last" { 4 } else { 3 };
        let units = (0..size)
            .map(|i| {
                json!({
                    "id":format!("s{tick}_{i}"),"type":"SUB","category":"naval","health":100,
                    "x":10+i,"y":10,"mission":"Attack","target":format!("e{tick}"),"moving":false,
                    "targetInRange":true,"canFireAtTarget":false,"weaponReady":false,
                    "capabilities":["march"],"veterancy":0
                })
            })
            .collect::<Vec<_>>();
        let sea = (7..=13)
            .map(|y| json!({"x":8,"y":y,"cells":"iiiiiiiiiii"}))
            .collect::<Vec<_>>();
        let mut v = json!({"tick":tick,"frame":16*tick,"maxOrdersPerStep":3,"rally":[6,6],
            "terrain":[],"exploredTerrain":sea,"buildings":[],"units":units,"actions":[],
            "production":[],"neutralBuildings":[],"enemies":[{"id":format!("e{tick}"),"owner":"red",
            "type":"SUB","category":"naval","x":16,"y":10,"health":95}]});
        let mut policy = Policy::default();
        match case {
            "" | "occupied" => {}
            "budget" => v["maxOrdersPerStep"] = 0.into(),
            "no-view" => v["exploredTerrain"] = Value::Null,
            "arrived" => {
                v["units"][1]["y"] = 9.into();
                v["units"][1]["target"] = Value::Null;
                v["units"][1]["mission"] = "Guard".into();
                v["actions"] = json!([{"id":"resume","unit":format!("s{tick}_1"),"kind":"attack","target":format!("e{tick}")}]);
            }
            "cooldown" => v["units"][0]["weaponReady"] = true.into(),
            "firing" => {
                v["units"][1]["canFireAtTarget"] = true.into();
                v["units"][1]["weaponReady"] = true.into();
            }
            "guard" => {
                v["players"] = json!([{"own":false,"country":"Russians"}]);
                v["buildings"] =
                    json!([{"id":"port","type":"NAYARD","category":"building","x":7,"y":10}]);
            }
            "unknown" => v["units"][2]["canFireAtTarget"] = Value::Null,
            "missed" => v["frame"] = (16 * tick + 48).into(),
            "actor" => self.registry = Registry::default(),
            "hurt" => v["units"][1]["health"] = 95.into(),
            "closing" => v["units"][2]["x"] = 13.into(),
            "stale" => v["units"][0]["target"] = "old".into(),
            "hit" => v["enemies"][0]["health"] = 80.into(),
            "owner" => v["enemies"][0]["owner"] = "other".into(),
            "drift" => v["enemies"][0]["y"] = 11.into(),
            "hidden" => v["enemies"] = json!([]),
            "ambiguous" => {
                let mut second = v["enemies"][0].clone();
                second["id"] = "another".into();
                v["enemies"].as_array_mut().unwrap().push(second);
            }
            "no-march" => {
                for u in v["units"].as_array_mut().unwrap() {
                    u["capabilities"] = json!([])
                }
            }
            "pinched" | "last" => {
                let start = if case == "last" { 13 } else { 11 };
                v["exploredTerrain"] = json!([
                    {"x":10,"y":10,"cells":"iiiiiii"},{"x":start,"y":9,"cells":"iiiiii"}
                ]);
            }
            "inlet" => v["exploredTerrain"] = json!([{"x":10,"y":10,"cells":"iiiiiii"}]),
            "torpedo-angles" | "torpedo-stalemate" => {
                policy = Options::parse(["--ablate", case].map(Into::into))
                    .unwrap()
                    .policy
            }
            _ => panic!("unknown case {case}"),
        }
        policy.mode = MatchMode::NavalWar;
        let w = World::read(&v).unwrap();
        let ids = self.registry.advance(&w, &self.book);
        self.map.update(&w);
        let intel = Intel::read(&w, &self.book, policy);
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &self.map,
            book: &self.book,
            intel: &intel,
            policy,
        };
        let mut tasks = Activity::default();
        if case == "occupied" {
            tasks.occupied.insert(ids.id(w.units[0]));
        }
        let mut out = Vec::new();
        soviet::plan(
            &t,
            &mut tasks,
            &mut out,
            &mut spot::Watch::default(),
            &mut self.salvo,
        );
        let orders = resolve(&w, out);
        self.salvo.submitted(&dispatched(&t, &orders));
        (tasks.events.contains(&"torpedo_shift"), orders)
    }

    fn wait(&mut self, from: u32, until: u32, case: &str) {
        for tick in from..until {
            assert!(
                !self.turn(tick, case).0,
                "{case} shifted early on tick {tick}"
            );
        }
    }
}

#[test]
fn five_cycles_and_flight_then_retry_only_until_dispatched() {
    let mut p = Patrol::new("");
    // First individual correspondence at f16. 5 x 16 + 1792/64 = 108
    // more frames, so the earliest sample is f128.
    p.wait(0, 8, "");
    assert_eq!(p.turn(8, "budget"), (true, Vec::new()));
    assert_eq!(
        p.turn(9, ""),
        (true, vec!["r:9:march:s9_0:10:9".to_owned()])
    );
    p.wait(10, 17, "");
    assert_eq!(
        p.turn(17, "cooldown"),
        (true, vec!["r:17:march:s17_1:11:9".to_owned()])
    );
    assert_eq!(p.turn(18, "arrived"), (false, vec!["resume".to_owned()]));
}

#[test]
fn only_one_neighbour_moves_even_if_the_first_hulls_are_pinned() {
    let mut p = Patrol::new("");
    p.wait(0, 8, "pinched");
    assert_eq!(
        p.turn(8, "pinched"),
        (true, vec!["r:8:march:s8_1:11:9".to_owned()])
    );
    let mut p = Patrol::new("");
    p.wait(0, 9, "last");
    assert_eq!(
        p.turn(9, "last"),
        (true, vec!["r:9:march:s9_3:13:9".to_owned()])
    );
}

#[test]
fn interruptions_require_a_fresh_unbroken_interval() {
    for case in [
        "occupied",
        "guard",
        "firing",
        "unknown",
        "missed",
        "actor",
        "hurt",
        "closing",
        "stale",
        "hit",
        "owner",
        "drift",
        "hidden",
        "ambiguous",
        "no-march",
        "no-view",
        "torpedo-angles",
        "torpedo-stalemate",
    ] {
        let mut p = Patrol::new("");
        p.wait(0, 8, "");
        assert!(!p.turn(8, case).0, "{case}");
        assert!(!p.turn(9, "").0, "stale evidence after {case}");
    }
    let mut p = Patrol::new("");
    p.wait(0, 8, "");
    assert!(!p.turn(8, "hit").0);
    p.wait(9, 16, "");
    assert!(p.turn(16, "").0);
}

#[test]
fn slow_guns_unknown_flight_health_buckets_and_a_narrow_inlet() {
    let mut slow = Patrol::new("[Tube]\nROF=32");
    slow.wait(0, 13, "");
    assert!(slow.turn(13, "").0);
    for (rules, case) in [
        ("[Tube]\nDamage=10", ""),
        ("[Fish]\nAcceleration=1", ""),
        ("", "inlet"),
    ] {
        let mut p = Patrol::new(rules);
        p.wait(0, 12, case);
    }
}
