use super::*;
use crate::{
    geography::Geography,
    options::{Options, Overrides, Policy},
    rules::tests::compile,
    strategic::Intel,
    tracking::Registry,
};

#[test]
fn director_registry_defaults_match_strategy_weights() {
    // `Weights` derives PartialEq over every field, so this catches any drift
    // between the `director.*` registry defaults and `Weights::default()`.
    let registry = director_weights(&Overrides::default());
    let legacy = ares_strategy::director::Weights::default();
    assert_eq!(registry, legacy, "director parameter defaults drifted");
}
fn view() -> Value {
    json!({"tick":400,"frame":6400,"rally":[12,14],"units":[{"id":"a","type":"HTNK","category":"vehicle","x":12,"y":10,"health":100}],
        "buildings":[{"id":"q","type":"NACNST","category":"building","x":12,"y":14},{"id":"w","type":"NAWEAP","category":"building","x":15,"y":14},
            {"id":"r","type":"NAREFN","category":"building","x":20,"y":24}],
        "enemies":[],"neutralBuildings":[],"terrain":[],"production":[],
        "actions":[{"id":"buy","type":"NAWEAP","category":"building","kind":"produce"}],
        "economy":{"credits":20000,"powerOutput":200,"powerDrain":60}})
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
fn project_uses_funded_actual_queue_and_ablation() {
    let mut v = view();
    let run = |j: &Value, p: Policy| {
        let mut plan = Planner::default();
        let mut prod = Production::default();
        let mut result = Decision::default();
        fixture(j, p, |t| {
            prod.observe(t);
            result = plan.choose(t, &Investment::default(), &Outlook::default(), &prod);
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

fn radar_project(age: u32, offer: bool, power: i32, ablate: bool) -> Option<Project> {
    let book = compile(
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
    let x = Projects::from(&t, &Investment::default(), &Outlook::default(), &p);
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
                belief: ares_strategy::belief::BeliefFilter::new(true).summarize(),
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
        plan.choose(&t, &Investment::default(), &Outlook::default(), &prod)
    };

    let mut plan = Planner::default();
    let decision = run_with_args(&mut plan, &v, &[]);
    assert!(decision.allocation.muster_gate_scale_bps > 0);
    assert!(decision.reaction.cvar_penalty > 0);
    assert!(decision.pomcp.simulations > 0);
    assert_eq!(plan.last_allocation(), &decision.allocation);
    assert_eq!(plan.last_reaction(), &decision.reaction);
    assert_eq!(plan.last_pomcp(), &decision.pomcp);

    let no_director = run_with_args(&mut plan, &v, &["--ablate", "macro-director"]);
    assert_eq!(no_director.allocation, Default::default());
    assert_eq!(plan.last_allocation(), &Default::default());
    assert!(plan.last_pomcp().simulations > 0);

    let no_reaction = run_with_args(&mut plan, &v, &["--ablate", "reaction-evpi"]);
    assert_eq!(no_reaction.reaction, Default::default());
    assert_eq!(plan.last_reaction(), &Default::default());

    let zero_risk = run_with_args(&mut plan, &v, &["--tune", "reactions.cvar_risk_pct=0"]);
    assert_eq!(zero_risk.reaction.cvar_penalty, 0);
    assert_eq!(plan.last_reaction().cvar_penalty, 0);

    let no_pomcp = run_with_args(&mut plan, &v, &["--ablate", "strategic-pomcp"]);
    assert_eq!(no_pomcp.pomcp, Default::default());
    assert_eq!(plan.last_pomcp(), &Default::default());

    // Re-populate all three, then verify an early return resets persisted outputs.
    let populated = run_with_args(&mut plan, &v, &[]);
    assert!(populated.allocation.muster_gate_scale_bps > 0);
    let _ = run_with_args(&mut plan, &v, &["--ablate", "development"]);
    assert_eq!(plan.last_allocation(), &Default::default());
    assert_eq!(plan.last_reaction(), &Default::default());
    assert_eq!(plan.last_pomcp(), &Default::default());
}
