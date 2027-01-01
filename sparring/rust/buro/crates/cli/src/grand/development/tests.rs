use super::*;
use crate::{
    geography::Geography,
    options::{Options, Policy},
    rules::tests::compile,
    strategic::Intel,
    tracking::Registry,
};

fn view() -> Value {
    json!({"tick":400,"frame":6400,"rally":[12,14],"units":[{"id":"a","type":"HTNK","category":"vehicle","x":12,"y":10,"health":100}],
        "buildings":[{"id":"q","type":"NACNST","category":"building","x":12,"y":14},{"id":"w","type":"NAWEAP","category":"building","x":15,"y":14},
            {"id":"r","type":"NAREFN","category":"building","x":20,"y":24}],
        "enemies":[],"neutralBuildings":[],"terrain":[],"production":[],
        "actions":[{"id":"buy","type":"NAWEAP","category":"building","kind":"produce"}],
        "economy":{"credits":20000,"powerOutput":200,"powerDrain":60}})
}

#[test]
fn comparison_points_to_the_logged_roots_without_changing_live_or_missing_plans() {
    let mut d = Decision::default();
    assert!(d.comparison().is_none());
    let mut a = Input {
        field: 8500,
        enemy_field: 2400,
        target_value: 7000,
        weights: [4, 3, 2],
        ..Default::default()
    };
    d.report = outlook::plan(&a);
    assert_eq!(d.comparison().unwrap()["skipped"], "NoChoice");
    a.can_attack = true;
    d.report = outlook::plan(&a);
    let before = d.diagnostic(None);
    let info = d.comparison().unwrap();
    assert_eq!(before, d.diagnostic(None));
    assert_eq!(info["incumbent"], 0);
    assert_eq!(info["rows"], json!([0, 1]));
    assert_eq!(info["steps"], 72);
    assert_eq!(info["replies"].as_array().unwrap().len(), 4);
    assert!(info["lower"].as_i64().unwrap() <= info["upper"].as_i64().unwrap());
    assert_eq!(info, d.comparison().unwrap());
    assert!(d.order.is_none());
}

#[test]
fn development_and_pomcp_use_their_own_horizons_and_do_not_spend_oil_twice() {
    use crate::{memory::Estimate, production::Forecast};
    let mut a = Input::default();
    let mut b = Outlook::default();
    let mut receipts = Forecast {
        income: 600,
        ..Default::default()
    };
    let enemy = Estimate {
        income900: 675,
        production900: 900,
        ..Default::default()
    };
    b.oils = 3_600;
    // A steady credit per frame. The receipt estimator discounts all
    // deposits by one half. This example has no ore whatsoever.
    assert_eq!(flows(&mut a, &b, &receipts, Some(&enemy), true), 900);
    assert_eq!((a.stock, a.mining, a.recurring), (0, 0, 1_200));
    // Conservative unseen-production allowance first, time conversion second.
    assert_eq!((a.enemy_income, a.enemy_capacity), (1_200, 1_600));
    receipts.income = 1_200;
    assert_eq!(flows(&mut a, &b, &receipts, None, true), 1_350);
    assert_eq!((a.mining, a.recurring, a.stock), (600, 1200, 1800));
    assert_eq!((a.enemy_income, a.enemy_capacity), (0, 0));
    b.claim = 9000;
    b.local = 2000;
    b.income = 7200;
    assert_eq!(flows(&mut a, &b, &receipts, Some(&enemy), true), 1800);
    assert_eq!((a.mining, a.recurring, a.stock), (1200, 1200, 2000));
    b.local = 120;
    // Expected short-term receipts cannot exceed the available deposit.
    assert_eq!(flows(&mut a, &b, &receipts, None, true), 1020);
    b.claim = 0;
    b.oils = 0;
    receipts.income = 0;
    assert_eq!(flows(&mut a, &b, &receipts, None, true), 0);
    assert_eq!((a.stock, a.mining, a.recurring), (0, 0, 0));
    // Explicitly reproduce the legacy scale error under ablation.
    receipts.income = 600;
    b.oils = 3600;
    assert_eq!(flows(&mut a, &b, &receipts, Some(&enemy), false), 1800);
    assert_eq!((a.enemy_income, a.enemy_capacity), (900, 1200));
    assert_eq!((a.mining, a.recurring), (600, 1200));
}

#[test]
fn oil_income_does_not_require_an_ore_field_and_disappears_with_the_building() {
    let mut ledger = crate::macro_budget::Ledger::default();
    for (owned, enabled, expected) in [
        (true, false, 0),
        (true, true, 720),
        (false, true, 0),
        (true, true, 720),
    ] {
        let mut v = view();
        if owned {
            v["buildings"].as_array_mut().unwrap().push(
                json!({"id":"income","type":"WELL","category":"building","x":16,"y":14,"health":100}));
        }
        let book = compile(
            "[BuildingTypes]\n12=WELL\n[WELL]\nCapturable=yes\nProduceCashAmount=20\nProduceCashDelay=100\nProduceCashStartup=1000",
        );
        assert_eq!(book.kind("WELL"), Kind::Oil);
        let w = World::read(&v).unwrap();
        let policy = if enabled {
            Policy::default()
        } else {
            Options::parse(["--ablate".into(), "outlook-rates".into()])
                .unwrap()
                .policy
        };
        let ids = Registry::default().advance(&w, &book);
        let map = Geography::default();
        let intel = Intel::read(&w, &book, policy);
        let turn = Turn {
            w: &w,
            ids: &ids,
            book: &book,
            map: &map,
            intel: &intel,
            policy,
        };
        let o = ledger.estimate(&turn, &Investment::default(), &Production::default());
        assert_eq!(
            (o.oils, o.income, o.claim),
            (expected, expected, 0),
            "{owned} {enabled}"
        );
    }
}
fn fixture(v: &Value, policy: Policy, f: impl FnOnce(&Turn)) {
    let book = compile(
        "[General]\nBuildSpeed=.7\nMultipleFactory=.6\n[VehicleTypes]\n9=HTNK\n[BuildingTypes]\n3=NACNST\n4=NAWEAP\n5=NAREFN\n[NACNST]\nCost=3000\nFactory=BuildingType\n[NAWEAP]\nCost=1800\nPower=-20\nFactory=UnitType\n[NAREFN]\nDockUnload=yes\nNumberOfDocks=1\nCost=2000\n[HTNK]\nPrimary=Gun\nCost=900\nArmor=heavy\nStrength=440\nSpeed=6\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1\n[YURI]\nArmor=none\nStrength=125\nCost=800\n[HARV]\nHarvester=yes\nDock=NAREFN\nArmor=heavy\nStrength=800\nCost=1400\n[Mind]\nRange=7\nROF=40",
    );
    let w = World::read(v).unwrap();
    let g = Geography::default();
    let ids = Registry::default().advance(&w, &book);
    let mut intel = Intel::read(&w, &book, policy);
    intel.directive.development.order = Some("NAWEAP");
    let t = Turn {
        w: &w,
        book: &book,
        ids: &ids,
        intel: &intel,
        map: &g,
        policy,
    };
    f(&t)
}
#[test]
fn a_held_district_costs_one_guard_only_after_the_other_claims_are_covered() {
    for (why, expected) in [
        ("held", 900),
        ("defended", 1300),
        ("hot", 5500),
        ("unknown", 5500),
        ("contested", 5500),
        ("blocked", 5500),
        ("short", 5500),
        ("cover", 5500),
        ("unready", 5500),
        ("recalled", 5500),
        ("home", 5500),
        ("small", 450),
    ] {
        let mut op = Operation::default();
        op.ready = why != "unready";
        op.available = if why == "short" { 7 } else { 8 };
        op.escort_count = 1;
        op.guard_count = 1;
        op.committed = if why == "cover" { 2 } else { 0 };
        op.required = 6;
        op.recall = why == "recalled";
        let control = match why {
            "unknown" => None,
            "contested" => Some((false, 0)),
            "defended" => Some((true, 400)),
            "hot" => Some((true, 8400)),
            _ => Some((true, 0)),
        };
        let a = Input {
            contest: if why == "small" { 450 } else { 5500 },
            pressure: if why == "home" { 100 } else { 0 },
            can_attack: why != "blocked",
            ..Default::default()
        };
        assert_eq!(remaining_control(&a, &op, control, 900), expected, "{why}");
        assert!(!op.allocation.now.assault, "{why} prices no orders");
    }
}

#[test]
fn project_uses_funded_actual_queue_and_ablation() {
    let mut v = view();
    let run = |j: &Value, p: Policy| {
        let mut plan = Planner::default();
        let mut prod = Production::default();
        let mut result = Decision::default();
        fixture(j, p, |t| {
            prod.observe(t);
            result = plan.choose(
                t,
                &Investment::default(),
                &Outlook::default(),
                &prod,
                &t.intel.directive.operation,
            );
        });
        result
    };
    let first = run(&v, Policy::default());
    assert_eq!(first.order, Some("NAWEAP"), "{first:?}");
    let opts = Options::parse(
        ["--ablate", "development"]
            .into_iter()
            .map(std::ffi::OsString::from),
    )
    .unwrap();
    assert!(run(&v, opts.policy).report.is_none());
    v["economy"]["powerDrain"] = json!(200);
    assert!(run(&v, Policy::default()).order.is_none());
    v["economy"]["powerDrain"] = json!(100);
    v["actions"] = json!([]);
    assert!(run(&v, Policy::default()).order.is_none());
}
#[test]
fn strategic_delivery_requires_acceptance_near_complete_and_count_increase() {
    for (progress, delta, ok) in [(100, 16, true), (0, 16, false), (100, 144, false)] {
        let mut v = view();
        let mut prod = Production::default();
        let mut plan = Planner::default();
        fixture(&v, Policy::default(), |t| {
            prod.observe(t);
            assert_eq!(plan.submitted(t, &prod), None);
            prod.submitted(t, &["buy".into()]);
            assert_eq!(plan.submitted(t, &prod), Some("NAWEAP"));
        });
        v["frame"] = json!(6416);
        v["production"] =
            json!([{"category":"building","type":"NAWEAP","progress":progress,"state":"building"}]);
        fixture(&v, Policy::default(), |t| {
            prod.observe(t);
            assert_eq!(
                plan.reconcile(t.w.frame, &prod),
                (Some("NAWEAP"), true, false, false)
            );
        });
        v["frame"] = json!(6416 + delta);
        v["production"] = json!([]);
        v["buildings"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"x","type":"NAWEAP","category":"building","x":16,"y":6}));
        fixture(&v, Policy::default(), |t| {
            prod.observe(t);
            assert_eq!(
                plan.reconcile(t.w.frame, &prod),
                (Some("NAWEAP"), false, ok, !ok),
                "progress {progress}, gap {delta}"
            );
            assert!(plan.request.is_none());
            assert_eq!(plan.avoid.is_some(), !ok);
        });
    }
}
#[test]
fn missing_queue_never_labels_a_newly_captured_building_as_a_delivery() {
    let mut v = view();
    let mut prod = Production::default();
    let mut plan = Planner::default();
    fixture(&v, Policy::default(), |t| {
        prod.observe(t);
        prod.submitted(t, &["buy".into()]);
        plan.submitted(t, &prod);
    });
    v["frame"] = json!(6432);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"x","type":"NAWEAP","category":"building","x":12,"y":38}));
    fixture(&v, Policy::default(), |t| {
        prod.observe(t);
        assert_eq!(
            plan.reconcile(t.w.frame, &prod),
            (Some("NAWEAP"), false, false, true)
        );
        assert_eq!(plan.avoid, Some(("NAWEAP", 6944)));
    });
}
#[test]
fn tactical_opportunity_for_a_controller_requires_screen_and_susceptible_target() {
    let mut v = view();
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"y","type":"YURI","category":"infantry","x":12,"y":11,"health":100}));
    v["enemies"] = json!([{"id":"e","type":"HARV","category":"vehicle","x":17,"y":12,"owner":"r","health":100}]);
    fixture(&v, Policy::default(), |t| {
        let tank = crate::valuation::strength(t.book.get("HTNK", "vehicle", 0, None), 100);
        assert_eq!(field(t), tank + 200)
    });
    v["enemies"][0]["type"] = json!("HTNK");
    fixture(&v, Policy::default(), |t| {
        let tank = crate::valuation::strength(t.book.get("HTNK", "vehicle", 0, None), 100);
        assert_eq!(field(t), tank + 600)
    });
    v["units"].as_array_mut().unwrap().remove(0);
    fixture(&v, Policy::default(), |t| assert_eq!(field(t), 120));
}
#[test]
fn no_progress_decays_and_retreat_or_a_new_axis_can_reset_it() {
    let mut v = view();
    let mut planner = Planner {
        active: Some(Goal::Attack),
        ..Default::default()
    };
    for (frame, x, goal, expected) in [
        (6400, 12, 70, false),
        (7360, 12, 70, true),
        (7376, 17, 70, false),
        (8352, 17, 70, true),
        (8368, 17, 90, false),
    ] {
        v["frame"] = json!(frame);
        v["units"][0]["x"] = json!(x);
        fixture(&v, Policy::default(), |t| {
            assert_eq!(
                planner.stalled(t, Some(Cell(goal, 10))),
                expected,
                "{frame}"
            )
        });
    }
}

#[test]
fn only_continuous_pressure_can_exhaust_the_advance_clock() {
    use Goal::{Attack, Contain, Secure};
    let mut v = view();
    let mut planner = Planner::default();
    // The incoming goal owned the interval ending at this observation.
    // A switch between the two kinds of pressure is not a new attempt.
    for (frame, previous, x, expected) in [
        (6400, Secure, 70, false),
        (7360, Secure, 70, false),
        (7376, Attack, 70, false),
        (8304, Contain, 70, false),
        (8320, Attack, 70, true),
        (8336, Contain, 70, true),
        (8352, Secure, 70, false),
        (8368, Contain, 70, false),
        (9312, Attack, 70, true),
        (9328, Attack, 78, true),
        (9344, Attack, 79, false),
        (10304, Attack, 79, true),
    ] {
        v["frame"] = json!(frame);
        planner.active = Some(previous);
        fixture(&v, Policy::default(), |t| {
            assert_eq!(
                planner.stalled(t, Some(Cell(x, 10))),
                expected,
                "{frame} {previous:?} toward {x}"
            )
        });
    }
}

#[test]
fn a_safety_veto_or_a_trade_breaks_the_advance_clock_before_resuming() {
    use crate::campaign::Phase;
    let mut v = view();
    let axis = Some(Cell(70, 10));
    for case in ["recall", "blocked", "pause", "recover", "trade"] {
        let mut planner = Planner {
            active: Some(Goal::Attack),
            focus: axis,
            progress: 5440,
            distance: 58,
            ..Default::default()
        };
        v["frame"] = json!(6400);
        fixture(&v, Policy::default(), |t| {
            let mut intel = Intel::read(t.w, t.book, t.policy);
            let d = &mut intel.directive;
            d.phase = Phase::Advance;
            d.operation.goal = axis;
            match case {
                "recall" => d.operation.recall = true,
                "blocked" => d.operation.blocked = true,
                "pause" => d.operation.pause = true,
                "recover" => d.phase = Phase::Recover,
                "trade" => {
                    d.trade.choice = buro_strategy::race::Choice::Race;
                    d.trade.goal = axis;
                }
                _ => unreachable!(),
            }
            let turn = Turn {
                intel: &intel,
                ..*t
            };
            let mut prod = Production::default();
            prod.observe(&turn);
            let decision = planner.choose(
                &turn,
                &Investment::default(),
                &Outlook::default(),
                &prod,
                &intel.directive.operation,
            );
            assert!(!decision.stalled, "{case}");
            assert_ne!(decision.goal, Some(Goal::Attack), "{case}");
            assert_eq!(planner.focus, None, "{case}");
            if case == "trade" {
                assert_eq!(planner.active, Some(Goal::Attack));
            }
        });
        planner.active = Some(Goal::Attack);
        for (frame, expected) in [(6416, false), (7360, false), (7376, true)] {
            v["frame"] = json!(frame);
            fixture(&v, Policy::default(), |t| {
                assert_eq!(planner.stalled(t, axis), expected, "{case} {frame}")
            });
        }
    }
}

fn radar_project(age: u32, offer: bool, power: i32, ablate: bool) -> Option<Project> {
    radar_with(age, offer, power, ablate, |_, _| {})
}

fn radar_with(
    age: u32,
    offer: bool,
    power: i32,
    ablate: bool,
    edit: impl FnOnce(&mut crate::rules::Book, &mut Value),
) -> Option<Project> {
    let mut book = compile(
        "[General]\nPrerequisiteRadar=NARADR,GAAIRC\nPrerequisiteTech=NATECH\n[BuildingTypes]\n3=NACNST\n4=NAWEAP\n5=NAREFN\n6=NARADR\n7=NATECH\n[NACNST]\nCost=3000\nFactory=BuildingType\n[NAWEAP]\nCost=1800\nFactory=UnitType\n[NAREFN]\nDockUnload=yes\nNumberOfDocks=1\nCost=2000\n[NARADR]\nRadar=yes\nCost=1000\nPower=-50\n[NATECH]\nCost=2000\nPower=-100\nPrerequisite=NAWEAP,RADAR,NACNST\n[APOC]\nPrerequisite=NAWEAP,TECH\n[HARV]\nHarvester=yes\nDock=NAREFN\nStrength=790\nCost=1400\nArmor=heavy",
    );
    let policy = if ablate {
        Options::parse(["--ablate", "tech-path"].map(Into::into))
            .unwrap()
            .policy
    } else {
        Policy::default()
    };
    let mut v = view();
    if offer {
        v["actions"] =
            json!([{"id":"root","kind":"produce","type":"NARADR","category":"building"}]);
    }
    v["economy"]["powerOutput"] = (60 + power).into();
    v["enemies"] = json!([{"id":"h","type":"HARV","x":36,"y":16,"health":100,"category":"vehicle","owner":"p2"}]);
    for b in v["buildings"].as_array_mut().unwrap() {
        b["underConstruction"] = false.into();
        b["online"] = true.into();
    }
    edit(&mut book, &mut v);
    let g = Geography::default();
    let mut mem = crate::memory::Memory::default();
    if age > 0 {
        let w = World::read(&v).unwrap();
        let mut first = Intel::read(&w, &book, policy);
        mem.observe(&w, &g, &book, &mut first, policy);
        v["enemies"] = json!([]);
        v["frame"] = (6400 + age).into();
        v["tick"] = (400 + age / 16).into();
    }
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let mut intel = Intel::read(&w, &book, policy);
    mem.observe(&w, &g, &book, &mut intel, policy);
    intel.directive.counter = Strategy::MassArmor;
    let t = Turn {
        w: &w,
        book: &book,
        ids: &ids,
        map: &g,
        intel: &intel,
        policy,
    };
    let mut p = Production::default();
    p.observe(&t);
    let x = Projects::from(
        &t,
        &Investment::default(),
        &Outlook::default(),
        &p,
        &t.intel.directive.operation,
    );
    if x.items[2].is_some() {
        assert_eq!(x.codes[2], Some("NARADR"));
    }
    x.items[2]
}

#[test]
fn radar_to_lab_charges_both_steps_and_discounts_a_recent_hidden_target() {
    let direct = radar_project(0, true, 150, false).unwrap();
    assert_eq!(direct.cost, 3000);
    assert!(direct.build > 1500 && direct.build <= 3 * PERIOD);
    let remembered = radar_project(48, true, 150, false).unwrap();
    assert!(remembered.counter > 0 && remembered.counter < direct.counter);
    assert!(radar_project(1200, true, 150, false).is_none());
    assert!(radar_project(0, true, 149, false).is_none());
    assert!(radar_project(0, false, 150, false).is_none());
    assert!(radar_project(0, true, 150, true).is_none());
    assert!(radar_project(0, true, 150, false).is_some());
}

#[test]
fn an_offered_radar_cannot_borrow_the_value_of_a_blocked_follow_up() {
    for code in ["NATECH", "APOC"] {
        let project = radar_with(0, true, 150, false, |b, _| {
            b.tech.insert(code, &json!({"access":"banned"})).unwrap();
        });
        assert!(project.is_none(), "banned {code}");
    }
    let project = radar_with(0, true, 150, false, |b, _| {
        b.tech
            .options(&json!({"currentOptions":{"techLevel":6}}))
            .unwrap();
        b.tech
            .insert("APOC", &json!({"access":"allowed","techLevel":7}))
            .unwrap();
    });
    assert!(project.is_none(), "counter above the room cap");
    let project = radar_with(0, true, 150, false, |_, v| {
        v["production"] =
            json!([{"type":"NATECH","category":"building","state":"queued","queued":1}]);
    });
    assert!(project.is_none(), "lab already queued");
    let project = radar_with(0, true, 150, false, |_, v| {
        v["buildings"][1]["online"] = false.into();
    });
    assert!(project.is_none(), "inoperative producer");
    assert!(
        radar_project(0, true, 150, false).is_some(),
        "path restored"
    );
}

#[test]
fn planner_persists_last_strategy_outputs_and_resets_when_ablated() {
    let mut v = view();
    v["enemies"] = json!([
        {"id":"eb","type":"GACNST","owner":"p2","category":"building","x":80,"y":14,"health":100}
    ]);
    let book = compile(
        "[General]\nBuildSpeed=.7\nMultipleFactory=.6\n[VehicleTypes]\n9=HTNK\n[BuildingTypes]\n3=NACNST\n4=NAWEAP\n5=NAREFN\n6=GACNST\n[NACNST]\nCost=3000\nFactory=BuildingType\n[GACNST]\nCost=3000\nFactory=BuildingType\n[NAWEAP]\nCost=1800\nPower=-20\nFactory=UnitType\n[NAREFN]\nDockUnload=yes\nNumberOfDocks=1\nCost=2000\n[HTNK]\nPrimary=Gun\nCost=900\nArmor=heavy\nStrength=440\nSpeed=6\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1",
    );
    let run_with_args = |plan: &mut Planner, v: &Value, args: &[&str]| {
        let policy = Options::parse(args.iter().map(std::ffi::OsString::from))
            .unwrap()
            .policy;
        let w = World::read(v).unwrap();
        let g = Geography::default();
        let ids = Registry::default().advance(&w, &book);
        let mut intel = Intel::read(&w, &book, policy);
        intel.knowledge.enemies.insert(
            "p2".into(),
            crate::memory::Estimate {
                belief: buro_strategy::belief::BeliefFilter::new(true).summarize(),
                ..Default::default()
            },
        );
        let t = Turn {
            w: &w,
            book: &book,
            ids: &ids,
            intel: &intel,
            map: &g,
            policy,
        };
        let mut prod = Production::default();
        prod.observe(&t);
        plan.choose(
            &t,
            &Investment::default(),
            &Outlook::default(),
            &prod,
            &t.intel.directive.operation,
        )
    };

    let mut plan = Planner::default();
    let decision = run_with_args(&mut plan, &v, &[]);
    assert_eq!(decision.allocation, Default::default());
    assert_eq!(decision.reaction, Default::default());
    assert!(decision.pomcp.simulations > 0);
    assert_eq!(plan.last_allocation(), &Default::default());
    assert_eq!(plan.last_reaction(), &Default::default());
    assert_eq!(plan.last_pomcp(), &decision.pomcp);

    let no_pomcp = run_with_args(&mut plan, &v, &["--ablate", "strategic-pomcp"]);
    assert_eq!(no_pomcp.pomcp, Default::default());
    assert_eq!(plan.last_pomcp(), &Default::default());

    let _ = run_with_args(&mut plan, &v, &["--ablate", "development"]);
    assert_eq!(plan.last_allocation(), &Default::default());
    assert_eq!(plan.last_reaction(), &Default::default());
    assert_eq!(plan.last_pomcp(), &Default::default());
}
