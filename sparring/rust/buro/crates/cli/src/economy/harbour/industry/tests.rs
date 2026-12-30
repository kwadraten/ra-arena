use super::*;
use crate::{
    campaign::{Country, Opening},
    combat::Activity,
    execute::resolve,
    geography::Geography,
    options::{MatchMode, Options},
    rules::tests::compile_art,
    strategic::Intel,
    takeover::Manager,
    tracking::Registry,
};
use serde_json::{Value, json};

fn scene(code: &str) -> Value {
    json!({"tick":500,"frame":8000,"rally":[5,8],"maxOrdersPerStep":8,
        "players":[{"own":true,"country":"YuriCountry"},{"own":false,"country":"Russians"}],
        "economy":{"credits":1500,"powerOutput":300,"powerDrain":100},
        "units":[],"neutralBuildings":[],"terrain":[],"production":[],
        "exploredTerrain":(1..20).map(|y|json!({"x":1,"y":y,
            "cells":format!("{}{}{}","g".repeat(15),"i".repeat(30),"g".repeat(32))})).collect::<Vec<_>>(),
        "buildings":[
            {"id":"home","type":"YACNST","category":"building","health":100,"x":5,"y":8},
            {"id":"dock","type":"YAYARD","category":"building","health":100,"x":16,"y":8},
            {"id":"mine","type":"YAREFN","category":"building","health":100,"x":10,"y":8},
            {"id":"new","type":code,"category":"building","health":100,"x":55,"y":8,
                "capabilities":["set_rally"]}],
        "actions":[{"id":"train","kind":"produce","category":"vehicle","type":"HTK"},
            {"id":"gun","kind":"produce","category":"defense","type":"NALASR"}],
        "enemies":[{"id":"pike","type":"DESO","category":"infantry","health":100,"x":65,"y":9},
            {"id":"mill","type":"NAHAND","category":"building","health":100,"x":54,"y":14}]})
}

fn check<T>(v: &Value, flags: &[&str], run: impl FnOnce(&Turn, &Investment) -> T) -> T {
    let book = compile_art(
        "[VehicleTypes]\n1=HTNK\n2=HTK\n[InfantryTypes]\n1=DESO\n3=CREW\n[CREW]\nSlaved=yes\n\
         [BuildingTypes]\n1=YACNST\n2=YAYARD\n3=YAREFN\n4=NAWEAP\n5=NACNST\n6=NAHAND\n7=NALASR\n\
         [YACNST]\nConstructionYard=yes\nStrength=1000\nFactory=BuildingType\n\
         [YAYARD]\nNaval=yes\nStrength=1200\nFactory=UnitType\n\
         [YAREFN]\nStrength=1000\nEnslaves=CREW\nSlavesNumber=5\nSlaveReloadRate=25\n\
         [NACNST]\nConstructionYard=yes\nStrength=1000\nFactory=BuildingType\n\
         [NAWEAP]\nCost=2000\nStrength=1000\nFactory=UnitType\n[NAHAND]\nStrength=500\nFactory=InfantryType\n\
         [NALASR]\nStrength=400\nCost=500\nPrimary=Gun\n\
         [HTNK]\nStrength=400\nArmor=heavy\nCost=900\nSpeed=6\nPrimary=Gun\n\
         [HTK]\nStrength=180\nArmor=heavy\nCost=500\nSpeed=8\nPrimary=Gun\nPassengers=5\n\
         [DESO]\nStrength=125\nArmor=plate\nCost=600\nSpeed=4\nPrimary=Gun\n\
         [Gun]\nDamage=25\nRange=5\nROF=25\nWarhead=WH\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1\n",
        "[NAWEAP]\nFoundation=4x3",
    );
    let mut policy = Options::parse(flags.iter().map(|&s| s.into()))
        .unwrap()
        .policy;
    policy.mode = MatchMode::NavalWar;
    let w = World::read(v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let mut map = Geography::default();
    map.atlas.wells.push(Cell(8, 15));
    map.atlas.opposite = Some(Cell(60, 8));
    map.update(&w);
    let mut intel = Intel::read(&w, &book, policy);
    intel.directive.country = Country::read(&w);
    intel.directive.opening = Opening::Island;
    let mut m = Investment::default();
    m.active = 2;
    let t = Turn {
        w: &w,
        map: &map,
        ids: &ids,
        intel: &intel,
        book: &book,
        policy,
    };
    if w.count(&["NAWEAP"]) > 0 {
        intel.directive.operation =
            crate::operations::Commander::default().plan(&t, &m, &Activity::default());
    }
    let t = Turn {
        w: &w,
        map: &map,
        ids: &ids,
        intel: &intel,
        book: &book,
        policy,
    };
    run(&t, &m)
}

fn captured(code: &str) -> Manager {
    let mut v = scene(code);
    let target = v["buildings"].as_array_mut().unwrap().pop().unwrap();
    v["enemies"] = json!([target]);
    v["enemies"][0]["id"] = "rival".into();
    v["frame"] = 7984.into();
    v["actions"] = json!([{"id":"take","kind":"capture","target":"rival","unit":"engineer"}]);
    let mut manager = Manager::default();
    check(&v, &[], |t, _| {
        manager.submitted(t, &["take".into()], &mut Activity::default());
    });
    manager
}

fn admits(manager: &mut Manager, v: &Value, flags: &[&str], code: &str) -> bool {
    check(v, flags, |t, m| {
        let mut a = Activity::default();
        manager.plan(t, &mut a, &mut vec![]);
        // An unrecognised mine would trigger first-refinery recovery
        // before the harbour even checks the captured line's permit.
        assert_eq!(t.book.kind("YAREFN"), Kind::Refinery);
        assert!(!lifeline::cut(t));
        let bids = a.assessment.bids(t, m).unwrap();
        assert!(
            !bids.requests().iter().any(|(_, c)| c == code),
            "no duplicate request"
        );
        bids.keeps(code) && keeps(t, m, &a.assessment, code)
    })
}

#[test]
fn shore_industry_follows_the_active_exit_and_the_observed_capture() {
    let mut v = scene("NAWEAP");
    assert!(!admits(&mut Manager::default(), &v, &[], "HTK"));
    let mut m = captured("NAWEAP");
    assert!(admits(&mut m, &v, &[], "HTK"));
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"local",
        "type":"NAWEAP","category":"building","health":100,"x":9,"y":12}));
    assert!(!admits(&mut m, &v, &[], "HTK"), "either door could open");
    v["buildings"][4]["capabilities"] = json!(["primary_factory"]);
    assert!(admits(&mut m, &v, &[], "HTK"));
    v["buildings"][3]["capabilities"] = json!(["primary_factory"]);
    assert!(!admits(&mut m, &v, &[], "HTK"));
    v["buildings"].as_array_mut().unwrap().remove(3);
    assert!(!admits(&mut m, &v, &[], "HTK"));
    assert!(
        !admits(&mut m, &scene("NAWEAP"), &[], "HTK"),
        "a new owner needs confirmation"
    );
}

#[test]
fn shore_industry_needs_a_clear_door_a_target_and_a_spare_budget() {
    let mut m = captured("NAWEAP");
    let v = scene("NAWEAP");
    for (name, path, row) in [
        (
            "busy",
            "/units",
            json!([{"id":"truck","type":"HTNK","category":"vehicle","x":59,"y":9}]),
        ),
        ("water", "/terrain", json!([{"x":59,"y":9,"kind":2}])),
        ("home", "/enemies/0/x", json!(8)),
        (
            "cut",
            "/exploredTerrain",
            json!(
                (1..20)
                    .map(|y| json!({"x":1,"y":y,
                "cells":format!("{}{}{}{}{}", "g".repeat(15), "i".repeat(30),
                    "g".repeat(15), "i".repeat(4), "g".repeat(13))}))
                    .collect::<Vec<_>>()
            ),
        ),
        ("too little", "/economy/credits", json!(1499)),
        ("power", "/economy/powerDrain", json!(301)),
        ("lost offer", "/actions", json!([])),
        (
            "en route",
            "/production",
            json!([{"type":"HTK","category":"vehicle","state":"building"}]),
        ),
    ] {
        let mut now = v.clone();
        *now.pointer_mut(path).unwrap() = row;
        assert!(!admits(&mut m, &now, &[], "HTK"), "{name}");
    }
    for key in [
        "shore-industry",
        "captured",
        "beachhead",
        "sea-landing",
        "fronts",
    ] {
        assert!(!admits(&mut m, &v, &["--ablate", key], "HTK"), "{key}");
    }
    assert!(admits(&mut m, &v, &[], "HTK"), "the opportunity returns");
}

#[test]
fn shore_industry_releases_one_existing_gun_nomination_for_a_live_yard() {
    let mut m = captured("NACNST");
    let mut v = scene("NACNST");
    assert!(admits(&mut m, &v, &[], GUN));
    check(&v, &[], |t, market| {
        let mut a = Activity {
            landing: Some(Cell(10, 10)),
            ..Default::default()
        };
        m.plan(t, &mut a, &mut vec![]);
        assert!(
            !keeps(t, market, &a.assessment, GUN),
            "a pending landing owns the line"
        );
    });
    assert!(!admits(&mut m, &v, &["--ablate", "reserve-defense"], GUN));
    v["enemies"][1]["x"] = 73.into();
    assert!(!admits(&mut m, &v, &[], GUN));
}

#[test]
fn shore_industry_reinforcements_leave_cargo_and_committed_vehicles_alone() {
    let mut v = scene("NAWEAP");
    v["units"] = json!([{"id":"car","type":"HTK","category":"vehicle","x":62,"y":9,
        "health":100,"occupants":0,"capabilities":["march"]}]);
    v["actions"] = json!([{"id":"fire","kind":"attack","unit":"car","target":"pike"}]);
    let orders = |v: &Value, busy: bool, flags: &[&str]| {
        check(v, flags, |t, _| {
            let mut tasks = Activity::default();
            if busy {
                tasks.occupied.insert(t.ids.id(t.w.units[0]));
            }
            let mut plan = vec![];
            crate::airsea::AirSea::default().plan(t, &mut tasks, &mut plan);
            resolve(t.w, plan)
        })
    };
    assert_eq!(orders(&v, false, &[]), ["fire"]);
    assert!(orders(&v, true, &[]).is_empty());
    assert!(orders(&v, false, &["--ablate", "shore-industry"]).is_empty());
    v["units"][0]["occupants"] = 1.into();
    assert!(orders(&v, false, &[]).is_empty());
}

#[test]
fn a_paused_soviet_factory_only_yields_to_a_retained_working_line() {
    let mut v = scene("NAWEAP");
    v["players"][0]["country"] = "Arabs".into();
    v["buildings"][3]["online"] = true.into();
    v["buildings"][3]["underConstruction"] = false.into();
    v["production"] =
        json!([{"category":"building","type":"NAWEAP","progress":0,"state":"paused"}]);
    v["actions"].as_array_mut().unwrap().extend([
        json!({"id":"resume","kind":"resume","category":"building","type":"NAWEAP"}),
        json!({"id":"yield","kind":"cancel","category":"building","type":"NAWEAP"}),
    ]);
    let run = |manager: &mut Manager, v: &Value, flags: &[&str]| {
        check(v, flags, |t, m| {
            let mut a = Activity::default();
            let mut plan = vec![];
            manager.plan(t, &mut a, &mut plan);
            crate::economy::plan(
                t,
                m,
                &Default::default(),
                Default::default(),
                &Default::default(),
                &mut a,
                &mut plan,
            );
            let orders = resolve(t.w, plan);
            assert!(!orders.iter().any(|x| x == "yield") || !orders.iter().any(|x| x == "resume"));
            orders.iter().any(|x| x == "yield")
        })
    };
    assert!(
        !run(&mut Manager::default(), &v, &[]),
        "unconfirmed change of owner"
    );
    assert!(!run(
        &mut captured("NAWEAP"),
        &v,
        &["--ablate", "yard-order"]
    ));
    for (why, path, value) in [
        ("active", "/production/0/state", json!("building")),
        ("invested", "/production/0/progress", json!(10)),
        ("other queue", "/actions/3/category", json!("vehicle")),
        ("no offer", "/actions/3/kind", json!("hold")),
        ("offline", "/buildings/3/online", json!(false)),
        ("unfinished", "/buildings/3/underConstruction", json!(true)),
        (
            "other exit",
            "/buildings/3/capabilities",
            json!(["set_rally", "primary_factory"]),
        ),
        (
            "blocked",
            "/units",
            json!([{"id":"block","category":"vehicle","type":"HTNK","x":59,"y":9}]),
        ),
        ("other buyer", "/players/0/country", json!("YuriCountry")),
    ] {
        let mut no = v.clone();
        *no.pointer_mut(path).unwrap() = value;
        assert!(!run(&mut captured("NAWEAP"), &no, &[]), "{why}");
    }
    let mut manager = captured("NAWEAP");
    assert!(run(&mut manager, &v, &[]));
    v["buildings"].as_array_mut().unwrap().pop();
    v["frame"] = 8016.into();
    v["tick"] = 501.into();
    v["production"] = json!([]);
    v["actions"] = json!([{"id":"rebuild","kind":"produce","category":"building","type":"NAWEAP"}]);
    check(&v, &[], |t, m| {
        let mut a = Activity::default();
        manager.plan(t, &mut a, &mut vec![]);
        assert!(a.assessment.acquired.is_empty());
        assert!(
            a.assessment
                .requests(t, m)
                .iter()
                .any(|(_, c)| c == "NAWEAP")
        );
    });
}
