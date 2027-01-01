use super::*;
use crate::{
    campaign::{Country, mobile_mines},
    geography::Geography,
    options::{MatchMode, Options, Policy},
    rules::Book,
    strategic::Intel,
    tracking::Registry,
    world::World,
};
use serde_json::{Value, json};

fn view() -> Value {
    json!({"tick":1,"frame":16,"rally":[32,32],"maxOrdersPerStep":5,
        "buildings":[{"id":"yard","type":"YACNST","x":8,"y":8,"category":"building"}],
        "players":[{"own":true,"country":"YuriCountry"},{"own":false,"defeated":false,"country":"Russians"}],
        "units":[],"actions":[],"production":[],"terrain":[],"enemies":[],
        "exploredTerrain":[],"neutralBuildings":[],"economy":{"credits":10000,"powerOutput":150,"powerDrain":0}})
}
fn with_turn<R>(v: &Value, policy: Policy, f: impl FnOnce(&Turn) -> R) -> R {
    with_book(v, policy, Book::default(), f)
}
fn with_book<R>(v: &Value, policy: Policy, book: Book, f: impl FnOnce(&Turn) -> R) -> R {
    with_history(v, policy, book, &mut crate::memory::Memory::default(), f)
}
fn with_history<R>(
    v: &Value,
    policy: Policy,
    book: Book,
    memory: &mut crate::memory::Memory,
    f: impl FnOnce(&Turn) -> R,
) -> R {
    let w = World::read(v).unwrap();
    let mut map = Geography::default();
    map.update(&w);
    let mut registry = Registry::default();
    let ids = registry.advance(&w, &book);
    let mut intel = Intel::read(&w, &book, policy);
    memory.observe(&w, &map, &book, &mut intel, policy);
    intel.directive.country = Country::read(&w);
    if policy.maritime() {
        intel.directive.opening = crate::campaign::Opening::Island;
    }
    f(&Turn {
        w: &w,
        map: &map,
        ids: &ids,
        book: &book,
        intel: &intel,
        policy,
    })
}
fn procure(t: &Turn) -> Vec<(u8, String)> {
    let mut m = Investment::default();
    m.observe(t, &mut crate::combat::Activity::default());
    procurement(t, &m, &Assessment::default()).requests()
}
fn active(t: &Turn) -> bool {
    land(t) || harbour::doctrine(t) == harbour::Doctrine::Yuri
}

fn at_sea() -> Policy {
    Policy {
        mode: MatchMode::NavalWar,
        ..Policy::default()
    }
}

#[test]
fn a_restricted_technology_tree_keeps_ground_queues_and_growth_open() {
    let rules = "[VehicleTypes]\n1=LTNK\n2=HTNK\n[BuildingTypes]\n1=YAWEAP\n2=YATECH\n[YAWEAP]\nFactory=UnitType\nTechLevel=2\n[YATECH]\nTechLevel=8\n[LTNK]\nArmor=heavy\nStrength=300\nSpeed=7\nCost=700\nTechLevel=2\n[HTNK]\nArmor=heavy\nStrength=400\nSpeed=6\nCost=900\nPrimary=Gun\n[Gun]\nRange=6\nROF=90\nDamage=90";
    let mut v = view();
    for code in ["YAPOWR", "YAREFN", "YABRCK", "YAREFN", "YAWEAP", "NAPSIS"] {
        base(&mut v, code);
    }
    v["frame"] = json!(6400);
    v["actions"] = json!([{"id":"tank","kind":"produce","category":"vehicle","type":"LTNK"}]);
    for (active_column, restricted) in [(false, true), (true, true), (true, false), (false, false)]
    {
        let mut b = crate::rules::tests::compile(rules);
        b.tech
            .options(&json!({"currentOptions":{"techLevel":10}}))
            .unwrap();
        if restricted {
            for code in ["YATECH", "DISK", "MIND", "YAPSYT", "YURI"] {
                b.tech.insert(code, &json!({"techLevel":11})).unwrap();
            }
        }
        v["enemies"] = if active_column {
            Value::Array((0..4).map(|i| json!({"id":format!("enemy{i}"),"type":"HTNK","category":"vehicle","owner":"red","x":19+i,"y":13,"health":100})).collect())
        } else {
            json!([])
        };
        with_book(&v, Policy::default(), b, |t| {
            let mut m = Investment::default();
            m.observe(t, &mut crate::combat::Activity::default());
            let bids = procurement(t, &m, &Assessment::default());
            let requests = bids.requests();
            let asks = |code: &str| requests.iter().any(|(_, c)| c == code);
            assert!(bids.keeps("LTNK") && bids.keeps("YTNK"));
            // An available technology tree cannot stop a column today.
            // With no controller on offer the exposed factory needs a tank
            // while the barracks and the defensive line respond in parallel.
            assert_eq!(asks("LTNK"), restricted || active_column, "{requests:?}");
            if active_column {
                assert!(
                    requests.iter().any(|(p, c)| *p == 247 && c == "LTNK"),
                    "{requests:?}"
                );
            }
            if restricted {
                assert!(
                    ["YAPSYT", "YURI", "MIND", "DISK", "YATECH"]
                        .iter()
                        .all(|c| !asks(c)),
                    "{requests:?}"
                );
                assert!(asks(LINKS.refinery), "{requests:?}");
            } else {
                assert!(
                    asks(if active_column { CONTROL } else { LINKS.lab }),
                    "{requests:?}"
                );
            }
        });
    }
}

#[test]
fn technology_plans_distinguish_a_ban_from_an_empty_or_busy_menu() {
    let mut v = view();
    for (listed, banned, available) in [
        (false, false, true),
        (false, true, false),
        (true, true, true),
    ] {
        let mut b = Book::default();
        if banned {
            b.tech.insert("U", &json!({"access":"banned"})).unwrap();
        }
        if listed {
            v["actions"] = json!([{"id":"start","kind":"produce","category":"vehicle","type":"U"}]);
        }
        with_book(&v, Policy::default(), b, |t| {
            assert_eq!(in_tree(t, "U"), available)
        });
    }
}

#[test]
fn confirmed_flak_closes_heavy_air_bids_but_not_a_clear_flank() {
    let rules = "[VehicleTypes]\n1=DISK\n2=ZEP\n[DISK]\nArmor=light\nStrength=600\nCost=1750\nBalloonHover=yes\nSpeed=15\n[ZEP]\nStrength=2000\nArmor=medium\nSpeed=5\nBalloonHover=yes\n[BuildingTypes]\n1=YAWEAP\n2=TESTAA\n3=ENEMY\n[YAWEAP]\nFactory=UnitType\n[ENEMY]\nConstructionYard=yes\n[TESTAA]\nStrength=300\nPrimary=HeavyGun\n[HeavyGun]\nDamage=1500\nRange=9\nROF=30\nProjectile=Shell\nWarhead=AP\n[Shell]\nAA=yes\nAG=no\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%";
    let mut v = view();
    for code in [
        "YAPOWR", "YAREFN", "YABRCK", "YAREFN", "YAWEAP", "NAPSIS", "YATECH",
    ] {
        base(&mut v, code);
    }
    v["actions"] = json!([
        {"id":"fly","type":"DISK","category":"vehicle","kind":"produce"},
        {"id":"lift","type":"ZEP","category":"vehicle","kind":"produce"},
        {"id":"build","type":LINKS.tank,"category":"vehicle","kind":"produce"}
    ]);
    v["enemies"] = json!([
        {"id":"flak","type":"TESTAA","owner":"foe","x":40,"y":8,"category":"building","health":100}
    ]);
    let verify = |t: &Turn, allow: bool| {
        let a = Assessment::default();
        let access = a.airspace(t);
        assert_eq!(access.admits("DISK"), allow);
        assert_eq!(access.admits("ZEP"), allow);
        assert!(access.admits(LINKS.tank));
        let jobs = procure(t);
        assert_eq!(
            jobs.iter().any(|(_, code)| code == "DISK"),
            allow,
            "{jobs:?}"
        );
        if !allow {
            assert!(jobs.iter().any(|(_, c)| c == LINKS.tank), "{jobs:?}");
        }
    };
    let check = |v: &Value, policy: Policy, allow: bool| {
        with_book(v, policy, crate::rules::tests::compile(rules), |t| {
            verify(t, allow)
        })
    };
    check(&v, Policy::default(), true);
    v["units"] =
        json!([{"id":"one","type":"DISK","category":"vehicle","x":16,"y":15,"health":100}]);
    check(&v, Policy::default(), false);
    v["enemies"].as_array_mut().unwrap().push(
        json!({"id":"yard2","type":"ENEMY","owner":"foe","x":64,"y":8,"category":"building"}),
    );
    check(&v, Policy::default(), false);
    let off = Options::parse(["--ablate", "air-cover"].map(Into::into))
        .unwrap()
        .policy;
    check(&v, off, true);
    v["enemies"].as_array_mut().unwrap().push(
        json!({"id":"yard3","type":"ENEMY","owner":"foe","x":16,"y":62,"category":"building"}),
    );
    check(&v, Policy::default(), true);

    // Keep real contact history across the loss and reappearance of the
    // side yard. Only a fresh sighting can reopen the blocked main front.
    let mut memory = crate::memory::Memory::default();
    for (tick, aircraft, visible, allow) in [
        (1, "DISK", true, true),
        (2, "DISK", false, false),
        (3, "", false, true),
        (4, "ZEP", false, false),
        (5, "ZEP", true, true),
    ] {
        let mut step = v.clone();
        step["tick"] = json!(tick);
        step["frame"] = json!(16 * tick);
        if !visible {
            step["enemies"].as_array_mut().unwrap().pop();
        }
        if aircraft.is_empty() {
            step["units"] = json!([]);
        } else {
            step["units"][0]["type"] = json!(aircraft);
        }
        let book = crate::rules::tests::compile(rules);
        with_history(&step, Policy::default(), book, &mut memory, |t| {
            if !visible {
                assert!(
                    t.intel.knowledge.contacts.iter().any(|c| {
                        c.cell == Cell(16, 62) && c.fixed && c.seen == 16 && c.quality >= 50
                    }),
                    "tick={tick}"
                );
            }
            verify(t, allow);
        });
    }
}

fn base(v: &mut Value, code: &str) {
    let b = v["buildings"].as_array_mut().unwrap();
    let i = b.len();
    b.push(json!({"id":format!("b{i}"),"type":code,"x":10+i,"y":8,"category":"building"}));
}

#[test]
fn specialized_orders_need_yuri_and_a_full_economy() {
    let mut v = view();
    for (country, expected) in [
        ("Arabs", false),
        ("British", false),
        ("", false),
        ("YuriCountry", true),
    ] {
        v["players"][0]["country"] = country.into();
        for policy in [at_sea(), Policy::default()] {
            assert_eq!(
                with_turn(&v, policy, active),
                expected,
                "{country:?} {:?}",
                policy.mode
            );
        }
    }
    let oil = Policy {
        mode: MatchMode::Megawealth,
        ..Policy::default()
    };
    assert!(!with_turn(&v, oil, active));
    let off = Options::parse(["--ablate", "yuri-economy"].into_iter().map(Into::into))
        .unwrap()
        .policy;
    assert!(!with_turn(&v, off, active));
}

#[test]
fn radar_and_shipyard_open_the_water_without_a_factory() {
    let mut v = view();
    v["players"][1]["country"] = "French".into();
    for code in ["YAPOWR", "YABRCK", "YAREFN", "NAPSIS", "YAYARD"] {
        let mut orders = with_turn(&v, at_sea(), procure);
        orders.sort_by_key(|x| std::cmp::Reverse(x.0));
        assert_eq!(
            orders.first().map(|x| x.1.as_str()),
            Some(code),
            "{code} {orders:?}"
        );
        base(&mut v, code);
    }
    let orders = with_turn(&v, at_sea(), procure);
    assert!(orders.iter().any(|x| x.1 == "BSUB"), "{orders:?}");
    v["buildings"].as_array_mut().unwrap().pop();
    let orders = with_turn(&v, at_sea(), procure);
    assert!(orders.iter().any(|x| x.1 == "YAYARD"), "{orders:?}");
}

#[test]
fn the_yard_finishes_the_lab_while_the_factory_supplies_the_third_crew() {
    let mut v = view();
    let candidate = |v: &Value| with_turn(v, Policy::default(), procure);
    for code in [
        "YAPOWR", "YAREFN", "YABRCK", "YAREFN", "YAWEAP", "NAPSIS", "YATECH",
    ] {
        let jobs = candidate(&v);
        assert_eq!(
            jobs.first().map(|x| x.1.as_str()),
            Some(code),
            "{code} {jobs:?}"
        );
        assert!(
            !jobs
                .iter()
                .any(|(_, c)| matches!(c.as_str(), "YURI" | "DISK"))
        );
        if code == "YATECH" {
            assert!(jobs.iter().any(|(_, c)| c == "SMIN"), "{jobs:?}");
        }
        base(&mut v, code);
    }
    let jobs = candidate(&v);
    assert!(!jobs.iter().any(|(_, c)| c == "SMIN"));
    assert!(jobs.iter().any(|(_, c)| c == "DISK"), "{jobs:?}");
    v["enemies"] =
        json!([{"id":"heavy","type":"HTNK","owner":"red","category":"vehicle","x":14,"y":8}]);
    assert!(candidate(&v).iter().any(|(_, c)| c == "YURI"));
    v["buildings"].as_array_mut().unwrap().pop();
    let jobs = candidate(&v);
    assert!(!jobs.iter().any(|(_, c)| c == "DISK"));
    assert!(jobs.iter().any(|(_, c)| c == "YATECH"));
}

#[test]
fn a_submarine_is_no_reason_to_build_a_flak_tower() {
    let mut v = view();
    for c in ["YAPOWR", "YABRCK", "YAREFN", "NAPSIS", "YAYARD"] {
        base(&mut v, c);
    }
    for (threat, intercept) in [("SUB", false), ("DRED", true), ("SUB", false)] {
        v["enemies"] =
            json!([{"id":"ship","type":threat,"owner":"red","category":"vehicle","x":12,"y":8}]);
        let jobs = with_turn(&v, at_sea(), procure);
        assert_eq!(
            jobs.iter().any(|(_, c)| c == "YAGGUN"),
            intercept,
            "{jobs:?}"
        );
        assert!(jobs.iter().any(|(_, c)| c == "BSUB"));
    }
}

#[test]
fn a_moving_crew_counts_once_against_the_quota() {
    let mut v = view();
    for c in ["YAPOWR", "YABRCK", "NAPSIS", "YAWEAP"] {
        base(&mut v, c);
    }
    for (mobile, expected) in [(false, true), (true, false), (false, true)] {
        v["units"] = if mobile {
            json!([{"id":"m","type":"SMIN","x":12,"y":17,"category":"vehicle"}])
        } else {
            json!([])
        };
        let orders = with_turn(&v, Policy::default(), procure);
        assert_eq!(
            orders.iter().any(|x| x.0 == 254 && x.1 == "YAREFN"),
            expected,
            "{orders:?}"
        );
    }
}

/// When an artillery hunter is missing, do not refill the vehicle line
/// with a worker which the next observation would immediately cancel.
#[test]
fn deployed_crews_are_not_missing_workers_during_a_hunt() {
    const RULES: &str = "[VehicleTypes]\n1=SMIN\n2=YTNK\n3=V3\n[SMIN]\nCost=1750\nHarvester=yes\nStrength=1000\nSpeed=4\n[YTNK]\nCost=600\nStrength=200\nSpeed=9\nPrimary=Gun\n[Gun]\nDamage=50\nRange=7\nBurst=2\nROF=16\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n[V3]\nCost=800\nStrength=150\nArmor=light\nSpeed=4\nPrimary=Rocket\n[Rocket]\nRange=18\nROF=150\nDamage=200\nWarhead=AP\n[BuildingTypes]\n1=YACNST\n2=YAREFN\n3=YAWEAP\n[YACNST]\nConstructionYard=yes\n[YAREFN]\nRefinery=yes\n[YAWEAP]\nFactory=UnitType";
    let mut v = view();
    for code in ["YAWEAP", "YAREFN", "YAREFN"] {
        base(&mut v, code);
    }
    v["actions"] = json!([
        {"id":"car","kind":"produce","category":"vehicle","type":"YTNK"},
        {"id":"mine","kind":"produce","category":"vehicle","type":"SMIN"}
    ]);
    for (x, urgent) in [(80, false), (24, true), (80, false)] {
        v["enemies"] =
            json!([{"id":"foe","owner":"red","type":"V3","category":"vehicle","x":x,"y":8}]);
        with_book(
            &v,
            Policy::default(),
            crate::rules::tests::compile(RULES),
            |t| {
                let mut m = Investment::default();
                m.observe(t, &mut crate::combat::Activity::default());
                assert_eq!(m.active, 2);
                let report = Assessment::default();
                assert_eq!(report.escort(t).wanted(), urgent.then_some("YTNK"), "x={x}");
                assert_eq!(
                    report.escort(t).premature(t, m.active, "SMIN"),
                    urgent,
                    "x={x}"
                );
                let plan = procurement(t, &m, &report);
                assert_eq!(plan.keeps("YTNK"), urgent, "x={x}");
                if urgent {
                    assert!(!plan.keeps("SMIN"), "the hunter has first claim");
                }
            },
        );
    }
}

#[test]
fn an_airlift_can_justify_a_car_even_when_no_tank_is_available() {
    let mut v = view();
    for code in ["YAWEAP", "YAREFN", "YAREFN"] {
        base(&mut v, code);
    }
    v["actions"] = json!([{"id":"car","kind":"produce","category":"vehicle","type":"YTNK"}]);
    for airlift in [false, true, false] {
        v["enemies"] = if airlift {
            json!([{"id":"transport","owner":"red","type":"SHAD","category":"aircraft","health":100,"x":42,"y":8}])
        } else {
            json!([])
        };
        let book = crate::rules::tests::compile(
            "[AircraftTypes]\n1=SHAD\n[SHAD]\nStrength=175\nCost=1100\nPassengers=5\nArmor=light\nSpeed=12",
        );
        with_book(&v, Policy::default(), book, |t| {
            let report = Assessment::default();
            let plan = procurement(t, &Investment::default(), &report);
            assert_eq!(report.air_threat(t), airlift);
            assert_eq!(plan.keeps("YTNK"), airlift);
        });
    }
}

/// A lost mobile miner needs a replacement. A crew which deployed this
/// frame needs no replacement, even if the yard also owns a truck depot.
#[test]
fn the_last_miner_refund_follows_deployment_and_loss() {
    let rules = "[VehicleTypes]\n1=SMIN\n[SMIN]\nCost=1750\nHarvester=yes\nStrength=1000\nSpeed=4\n[BuildingTypes]\n1=YACNST\n2=YAREFN\n3=YAWEAP\n4=GAREFN\n5=NAPSIS\n[YACNST]\nConstructionYard=yes\n[YAREFN]\nRefinery=yes\n[YAWEAP]\nFactory=UnitType\n[GAREFN]\nDockUnload=yes\nNumberOfDocks=1\nRefinery=yes\n[NAPSIS]\nRadar=yes";
    for (mobile, deployed, cancel) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (true, false, false),
    ] {
        let mut v = view();
        v["tick"] = 488.into();
        v["frame"] = 7808.into();
        v["economy"]["credits"] = 500.into();
        base(&mut v, "GAREFN");
        base(&mut v, "YAWEAP");
        if deployed {
            base(&mut v, "YAREFN");
        }
        if mobile {
            v["units"] = json!([{"id":"miner","type":"SMIN","category":"vehicle","x":10,"y":9}]);
        }
        v["actions"] = json!([
            {"id":"worker","kind":"produce","category":"vehicle","type":"SMIN"},
            {"id":"refund","kind":"cancel","category":"building","type":"NAPSIS"}
        ]);
        v["production"] =
            json!([{"type":"NAPSIS","category":"building","state":"building","progress":30}]);
        with_book(
            &v,
            Policy::default(),
            crate::rules::tests::compile(rules),
            |t| {
                let mut m = Investment::default();
                let mut activity = crate::combat::Activity::default();
                m.observe(t, &mut activity);
                let mut plan = vec![];
                lifeline::worker(
                    t,
                    &m,
                    &crate::production::Production::default(),
                    &mut activity,
                    &mut plan,
                );
                let result = crate::execute::resolve(t.w, plan);
                assert_eq!(
                    result == ["refund"],
                    cancel,
                    "mobile={mobile} deployed={deployed}: {result:?}"
                )
            },
        );
    }
}

/// A melee unit does not provide the missile line for which the armour
/// planner delays aircraft. A captured barracks changes that if its units
/// are actually offered or already training.
#[test]
fn an_available_captured_gun_gets_the_same_reservation_on_both_steps() {
    let mut v = view();
    v["frame"] = 9600.into();
    v["tick"] = 600.into();
    v["enemies"]=json!((0..5).map(|i|json!({"id":format!("tank{i}"),"type":"HTNK","owner":"foe","category":"vehicle","x":32+i,"y":9})).collect::<Vec<_>>());
    base(&mut v, "YABRCK");
    base(&mut v, "YAWEAP");
    v["actions"] = json!([
        {"id":"start","kind":"produce","type":"DISK","category":"vehicle"},
        {"id":"stop","kind":"cancel","type":"DISK","category":"vehicle"},
        {"id":"brute","kind":"produce","type":"BRUTE","category":"infantry"}
    ]);
    let rules = "[VehicleTypes]\n1=HTNK\n2=DISK\n[HTNK]\nCost=900\nStrength=400\nArmor=heavy\nSpeed=6\nPrimary=Gun\n[Gun]\nRange=6\nROF=60\nDamage=90\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n[DISK]\nPrimary=Gun\nStrength=600\nCost=1750\nBalloonHover=yes\nSpeed=15\n[BuildingTypes]\n1=YACNST\n2=YABRCK\n3=YAWEAP\n4=GAPILE\n[YACNST]\nConstructionYard=yes\n[YABRCK]\nFactory=InfantryType\n[YAWEAP]\nFactory=UnitType\n[GAPILE]\nFactory=InfantryType\n[InfantryTypes]\n1=GGI\n2=BRUTE\n[GGI]\nCost=400\nStrength=100\n[BRUTE]\nCost=500\nStrength=200";
    for (captured, queued) in [(false, false), (true, false), (true, true), (false, false)] {
        let mut row = v.clone();
        row["production"] =
            json!([{"category":"vehicle","type":"DISK","state":"building","progress":1}]);
        if captured {
            base(&mut row, "GAPILE");
            if queued {
                row["production"].as_array_mut().unwrap().push(
                    json!({"category":"infantry","type":"GGI","state":"building","progress":3}),
                );
            } else {
                row["actions"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":"gun","kind":"produce","type":"GGI","category":"infantry"}));
            }
        }
        with_book(
            &row,
            Policy::default(),
            crate::rules::tests::compile(rules),
            |t| {
                let mut out = vec![];
                let mut activity = crate::combat::Activity::default();
                armor::clear_belt(t, 0, &mut activity, &mut out);
                let released = crate::execute::resolve(t.w, out);
                assert_eq!(
                    armor::premature(t, &activity.assessment, "DISK"),
                    captured,
                    "start captured={captured} queued={queued}"
                );
                assert_eq!(
                    released == ["stop"],
                    captured,
                    "continue captured={captured} queued={queued}: {released:?}"
                );
                if captured {
                    assert!(
                        procurement(t, &Investment::default(), &activity.assessment).keeps("GGI")
                    );
                }
            },
        )
    }
}

#[test]
fn a_funded_assault_uses_the_transport_roster_and_observed_cargo() {
    let mut v = view();
    v["rally"] = json!([8, 8]);
    for code in ["YAPOWR", "YAREFN", "YABRCK", "NAPSIS", "YAYARD"] {
        base(&mut v, code);
    }
    let well = Cell(16, 8);
    let run = |v: &Value| {
        with_turn(v, at_sea(), |t| {
            let mut map = Geography::default();
            map.atlas.opposite = Some(Cell(64, 20));
            map.atlas.wells = vec![well];
            map.update(t.w);
            let t = Turn { map: &map, ..*t };
            let jobs = procure(&t);
            let called = |code: &str| jobs.iter().any(|(_, c)| c == code);
            if called("YHVR") && !called("INIT") {
                assert!(!called("BSUB"), "reserve just the first berth");
                assert!(
                    crate::campaign::island::assault::mission(&t).is_none(),
                    "no right to move the engineer"
                );
            }
            (called("YHVR"), called("INIT"), called("YENGINEER"))
        })
    };
    assert_eq!(
        run(&v),
        (false, false, false),
        "the home engineer goes first"
    );
    v["units"] = json!([{"id":"crew","type":"YENGINEER","category":"infantry","x":15,"y":8}]);
    assert_eq!(
        run(&v),
        (true, false, false),
        "the engineer is still walking"
    );
    v["units"][0]["x"] = 62.into();
    assert_eq!(run(&v), (false, false, false), "away from home");
    v["units"][0]["x"] = 15.into();
    v["frame"] = 5_000.into();
    assert_eq!(run(&v), (false, false, false), "the sailing window closed");
    v["frame"] = 2_500.into();
    v["units"] = json!([]);
    assert_eq!(run(&v), (false, false, false), "the home crew was lost");
    base(&mut v, "CAOILD");
    assert_eq!(run(&v), (true, true, false), "the squad is still ashore");
    v["units"] =
        json!([{"id":"boat","type":"YHVR","category":"naval","occupants":8,"x":13,"y":12}]);
    assert_eq!(run(&v), (false, false, true), "the escort is aboard");
    v["units"][0]["occupants"] = 12.into();
    assert_eq!(run(&v), (false, false, false), "fully occupied");
    v["units"][0]["x"] = 62.into();
    v["units"][0]["occupants"] = 0.into();
    assert_eq!(run(&v), (false, false, false), "the crew has landed");
}

#[test]
fn controllers_are_bought_before_the_tanks_arrive() {
    let mut v = view();
    for code in [
        "YAPOWR", "YAREFN", "YABRCK", "YAREFN", "YAWEAP", "NAPSIS", "YATECH",
    ] {
        base(&mut v, code);
    }
    v["economy"]["powerOutput"] = 400.into();
    v["frame"] = 9808.into();
    let run = |v: &Value| {
        with_book(
            v,
            Policy::default(),
            crate::rules::tests::compile(
                "[VehicleTypes]\n1=HTNK\n[BuildingTypes]\n1=YAPSYT\n[HTNK]\nArmor=heavy\nStrength=400\nCost=900\nSpeed=6\nPrimary=Gun\n[Gun]\nRange=6\nDamage=90\nROF=70\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n[YAPSYT]\nCost=1500\nStrength=455\nPower=-100",
            ),
            |t| {
                let jobs = procure(t);
                let called = |code: &str| jobs.iter().any(|(_, c)| c == code);
                (
                    called("YAPSYT"),
                    called("MIND"),
                    called("DISK"),
                    called("LTNK"),
                )
            },
        )
    };
    assert_eq!(run(&v), (false, false, true, false), "no armour seen");
    v["enemies"] = json!([
        {"id":"lead","type":"HTNK","owner":"red","category":"vehicle","x":75,"y":18,"health":100},
        {"id":"second","type":"HTNK","owner":"red","category":"vehicle","x":76,"y":19,"health":100},
        {"id":"third","type":"HTNK","owner":"red","category":"vehicle","x":76,"y":20,"health":100}
    ]);
    assert_eq!(
        run(&v),
        (true, false, false, false),
        "armour seen out of range"
    );
    v["economy"]["powerOutput"] = 50.into();
    assert_eq!(
        run(&v),
        (false, false, false, false),
        "restore power before a tower"
    );
    v["economy"]["powerOutput"] = 400.into();
    v["production"] =
        json!([{"type":"YAPSYT","category":"defense","state":"ready","progress":100}]);
    assert_eq!(
        run(&v),
        (false, true, false, false),
        "a paid reserve frees the factory"
    );
    v["production"] = json!([]);
    assert_eq!(
        run(&v),
        (true, false, false, false),
        "canceled before placement"
    );
    base(&mut v, "YAPSYT");
    assert_eq!(run(&v), (false, true, false, false), "support the tower");
    v["units"] = json!([{"id":"caster","category":"infantry","type":"YURI","x":14,"y":8}]);
    assert_eq!(
        run(&v),
        (false, false, false, true),
        "cover a controller first"
    );
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"cover","type":"HTNK","category":"vehicle","x":13,"y":8}));
    assert_eq!(
        run(&v),
        (false, true, false, false),
        "a captured tank is enough"
    );
    v["enemies"] = json!([]);
    assert_eq!(run(&v), (false, false, true, false), "threat gone");
}

#[test]
fn the_volley_only_borrows_production_while_it_is_training() {
    let mut v = view();
    v["players"][1]["human"] = true.into();
    let policy = Policy {
        short_game: Some(true),
        ..Policy::default()
    };
    for (frame, expected) in [(720, false), (12_032, true)] {
        v["frame"] = frame.into();
        with_turn(&v, policy, |t| {
            let mut map = Geography::default();
            map.atlas.opposite = Some(Cell(65, 8));
            map.update(t.w);
            let mut intel = Intel::read(t.w, t.book, policy);
            intel.directive.country = Country::Yuri;
            intel.directive.volley = crate::swarm::Volley::offer(t.w, &map, policy, Country::Yuri);
            let t = Turn {
                map: &map,
                intel: &intel,
                ..*t
            };
            assert!(mobile_mines(&t), "frame={frame}");
            assert_eq!(land(&t), expected, "frame={frame}");
        });
    }
}

#[test]
fn an_unguarded_ferry_can_be_readied_during_radar_construction() {
    let mut v = view();
    for code in ["YAPOWR", "YAREFN", "YABRCK"] {
        base(&mut v, code);
    }
    let run = |v: &Value| {
        let jobs = with_turn(v, at_sea(), procure);
        let called = |code: &str| jobs.iter().any(|(_, c)| c == code);
        (called("YAYARD"), called("NAPSIS"), called("VIRUS"))
    };
    assert_eq!(run(&v), (true, false, false));
    base(&mut v, "YAYARD");
    assert_eq!(run(&v), (false, true, false));
    base(&mut v, "NAPSIS");
    assert_eq!(run(&v), (false, false, false));
    v["enemies"] =
        json!([{"id":"visitor","type":"GHOST","category":"infantry","owner":"red","x":12,"y":12}]);
    assert_eq!(
        run(&v),
        (false, false, true),
        "sight overrides expectations"
    );
}

#[test]
fn a_future_laboratory_cannot_defend_an_open_factory() {
    let mut v = view();
    for code in ["YAPOWR", "YABRCK", "YAREFN", "YAREFN", "YAWEAP", "NAPSIS"] {
        base(&mut v, code);
    }
    let asks = |v: &Value, incoming: bool| {
        with_turn(v, Policy::default(), |t| {
            let mut m = Investment::default();
            m.observe(t, &mut crate::combat::Activity::default());
            m.imminent = incoming;
            procurement(t, &m, &Assessment::default())
                .requests()
                .iter()
                .any(|(p, c)| *p == 247 && c == LINKS.tank)
        })
    };
    assert!(!asks(&v, true));
    v["actions"] = json!([{"id":"train","kind":"produce","type":"LTNK","category":"vehicle"}]);
    assert!(asks(&v, true));
    assert!(!asks(&v, false));
    v["units"] = json!([{"id":"own","type":"LTNK","category":"vehicle","health":100,"x":9,"y":8}]);
    assert!(!asks(&v, true));
}

#[test]
fn a_developed_factory_only_permits_the_current_crew_request() {
    let mut v = view();
    for code in [
        "YAPOWR", "YABRCK", "YAREFN", "YAREFN", "YAREFN", "YAWEAP", "NAPSIS", "YATECH",
    ] {
        base(&mut v, code);
    }
    v["frame"] = 18_000.into();
    let check = |policy: Policy, enabled| {
        with_turn(&v, policy, |t| {
            let mut m = Investment::default();
            m.observe(t, &mut crate::combat::Activity::default());
            let report = Assessment::default();
            let plan = |m: &Investment| procurement(t, m, &report);
            assert!(!plan(&m).keeps("SMIN"), "cash alone is not a request");
            m.request = Some((235, "SMIN"));
            assert_eq!(plan(&m).keeps("SMIN"), enabled);
            assert!(!plan(&m).requests().iter().any(|(_, c)| c == "SMIN"));
            m.imminent = true;
            assert!(!plan(&m).keeps("SMIN"), "the factory must defend");
            m.imminent = false;
            m.request = None;
            assert!(!plan(&m).keeps("SMIN"), "the field was withdrawn");
        })
    };
    check(Policy::default(), true);
    let off = Options::parse(["--ablate", "slave-mining"].map(Into::into))
        .unwrap()
        .policy;
    check(off, false);
}

#[test]
fn a_paid_tower_leaves_the_building_lane_open_without_spending_its_power() {
    let mut v = view();
    for code in [
        "YAPOWR", "YAPOWR", "YABRCK", "YAREFN", "YAREFN", "YAWEAP", "NAPSIS",
    ] {
        base(&mut v, code);
    }
    v["tick"] = 500.into();
    v["frame"] = 8_000.into();
    v["enemies"] = json!(
        (0..3)
            .map(|i| json!({
                "id":format!("tank{i}"), "type":"HTNK", "owner":"red", "category":"vehicle",
                "x":75+i, "y":18, "health":100
            }))
            .collect::<Vec<_>>()
    );
    let order = |v: &Value| {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=HTNK\n[BuildingTypes]\n1=YAPSYT\n2=YATECH\n3=YAPOWR\n4=YACNST\n5=YAREFN\n\
            [HTNK]\nArmor=heavy\nStrength=400\nCost=900\nSpeed=6\nPrimary=Gun\n\
            [Gun]\nRange=6\nDamage=90\nROF=70\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n\
            [YAPSYT]\nCost=1500\nStrength=455\nPower=-100\n[YATECH]\nCost=2000\nStrength=500\nPower=-100\n\
            [YAPOWR]\nCost=600\nStrength=700\nPower=150\n[YACNST]\nConstructionYard=yes\nFactory=BuildingType\n\
            [YAREFN]\nRefinery=yes\nStrength=2000",
        );
        with_book(v, Policy::default(), book, |t| {
            let mut market = Investment::default();
            market.active = 2;
            let mut tasks = crate::combat::Activity::default();
            let mut plan = vec![];
            crate::economy::plan(
                t,
                &market,
                &Default::default(),
                Default::default(),
                &Default::default(),
                &mut tasks,
                &mut plan,
            );
            crate::execute::resolve(t.w, plan)
        })
    };
    for (case, held, surplus, cash, lab, expected) in [
        ("column", false, 215, 6500, true, Some("tower")),
        ("ready", true, 215, 6500, true, Some("lab")),
        ("exact supply", true, 200, 6500, true, Some("lab")),
        ("short by one", true, 199, 6500, true, Some("power")),
        ("no funds", true, 215, 0, true, None),
        ("no offer", true, 215, 6500, false, None),
        ("cancelled", false, 215, 6500, true, Some("tower")),
        ("recovered", true, 215, 6500, true, Some("lab")),
    ] {
        v["economy"]["powerOutput"] = surplus.into();
        v["economy"]["credits"] = cash.into();
        v["actions"] =
            json!([{"id":"power","kind":"produce","type":"YAPOWR","category":"building"}]);
        if lab {
            v["actions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"lab","kind":"produce","type":"YATECH","category":"building"}));
        }
        v["production"] = if held {
            json!([{"type":"YAPSYT","category":"defense","state":"ready","progress":100}])
        } else {
            v["actions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"tower","kind":"produce","type":"YAPSYT","category":"defense"}));
            json!([])
        };
        assert_eq!(
            order(&v),
            expected.into_iter().collect::<Vec<_>>(),
            "{case} surplus={surplus} cash={cash}"
        );
    }
    base(&mut v, "YAPSYT");
    v["production"] = json!([]);
    v["economy"]["powerOutput"] = 100.into();
    assert_eq!(order(&v), ["lab"], "placed tower already draws power");
}

#[test]
fn an_unclaimed_well_does_not_veto_an_offered_guard_against_a_landing() {
    let mut v = view();
    for code in ["YAPOWR", "YAREFN", "YABRCK", "YAYARD", "NAPSIS"] {
        base(&mut v, code);
    }
    v["enemies"] = json!([{"id":"e","type":"TANY","owner":"foe","category":"infantry","x":16,"y":8,"health":100}]);
    let status = |v: &Value| {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=VIRUS\n2=TANY\n[VIRUS]\nStrength=125\nSpeed=4\nPrimary=Gun\n[TANY]\nStrength=125\nSpeed=5\nPrimary=Gun\n[Gun]\nDamage=100\nRange=6\nROF=60\n",
        );
        with_book(v, at_sea(), book, |t| {
            let mut map = Geography::default();
            map.update(t.w);
            map.atlas.wells = vec![Cell(6, 4)];
            let t = Turn { map: &map, ..*t };
            let report = Assessment::default();
            let m = Investment::default();
            let jobs = report.requests(&t, &m);
            let n = jobs.iter().filter(|(_, c)| c == "VIRUS").count();
            (n, harbour::keeps(&t, &m, &report, "VIRUS"))
        })
    };
    assert_eq!(status(&v), (0, false), "no current offer");
    v["actions"] = json!([{"id":"train","kind":"produce","category":"infantry","type":"VIRUS"}]);
    assert_eq!(status(&v), (1, true), "one home guard");
    v["production"] =
        json!([{"category":"infantry","state":"building","type":"VIRUS","progress":10}]);
    assert_eq!(status(&v), (0, true), "the first guard is already paid for");
    v["production"] = json!([]);
    v["units"] = json!([{"id":"s","type":"VIRUS","category":"infantry","x":11,"y":8}]);
    assert_eq!(status(&v), (0, false), "no speculative second guard");
    v["units"] = json!([]);
    v["enemies"][0]["x"] = json!(61);
    assert_eq!(status(&v), (0, false), "remote infantry");
    v["enemies"][0]["x"] = json!(16);
    assert_eq!(status(&v), (1, true), "another landing");
}
