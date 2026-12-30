use super::*;
use crate::{geography::Geography, options::Policy, rules::tests::compile, tracking::Registry};
use serde_json::{Value, json};

const FIELD: Field = Field {
    pos: Cell(48, 22),
    cells: 144,
    gems: 24,
};

#[test]
fn finite_deposit_counts_bales_and_scales_only_once() {
    let mut a = crate::atlas::Atlas::default();
    a.fields = vec![FIELD];
    let half = Field {
        cells: 72,
        gems: 12,
        ..FIELD
    };
    assert_eq!(volume(&a, half), (360, 72));
    a.bales_by_region.insert(FIELD.pos, (1010, 50));
    assert_eq!(volume(&a, FIELD), (890, 26));
    assert_eq!(volume(&a, half), (445, 13));
    a.bales_by_region.insert(FIELD.pos, (120, 24));
    assert_eq!(volume(&a, FIELD), (0, 0));
}

#[test]
fn fog_never_confirms_exhaustion_and_visible_regrowth_reopens_patch() {
    let mut s = Stock {
        left: FIELD.cells,
        ..Stock::default()
    };
    s.sample(FIELD, 100, 32, 0, 128);
    assert_eq!((s.left, s.observed), (144, 0));
    s.sample(FIELD, 100, 50, 10, 256);
    assert_eq!((s.left, s.seen), (82, 10));
    s.sample(FIELD, 100, 100, 0, 384);
    assert_eq!(s.left, 3);
    s.sample(FIELD, 100, 0, 0, 512);
    assert_eq!((s.left, s.observed), (3, 384));
    s.sample(FIELD, 100, 95, 0, 640);
    assert_eq!(s.left, 0);
    s.sample(FIELD, 100, 100, 12, 768);
    assert_eq!((s.left, s.empty), (12, 0));
}

#[test]
fn construction_still_earns_income_but_cannot_mine_a_load_twice() {
    let old = Patch {
        trip: 900,
        dock: 100,
        loads: 12,
        payout: 1000,
        opens: 0,
    };
    let new = Patch {
        trip: 400,
        opens: 4000,
        ..old
    };
    assert_eq!(marginal(new, old, 1, 1, 2000), 1000);
    assert_eq!(marginal(new, old, 2, 1, 2000), -2000);
    assert_eq!(
        marginal(
            Patch {
                opens: HORIZON,
                ..new
            },
            old,
            1,
            1,
            2000
        ),
        -2000
    );
}

fn view() -> Value {
    let units=["HTNK","HTNK","HARV","HARV","HARV"].iter().enumerate().map(|(i,c)|json!({"id":format!("u{i}"),"type":c,"category":"vehicle","x":16+i,"y":20,"health":100})).collect::<Vec<_>>();
    let buildings=[("NACNST",8,22),("NAWEAP",12,20),("NAREFN",10,16),("NAREFN",10,25),("NADEPT",14,24)].iter().enumerate().map(|(i,(c,x,y))|json!({"id":format!("b{i}"),"type":c,"category":"building","x":x,"y":y,"health":100})).collect::<Vec<_>>();
    let explored = (1..50)
        .map(|y| json!({"x":1,"y":y,"cells":"0".repeat(70)}))
        .collect::<Vec<_>>();
    json!({"frame":6400,"tick":400,"rally":[8,22],"units":units,"buildings":buildings,"actions":[{"id":"m","kind":"produce","type":"SMCV","category":"vehicle"}],"exploredTerrain":explored,"enemies":[],"neutralBuildings":[],"production":[],"terrain":[],"economy":{"credits":10000,"powerOutput":400,"powerDrain":100}})
}

fn with(v: &Value, f: impl FnOnce(&Turn, &mut Investment, &mut Activity)) {
    scenario(v, "", f)
}
fn scenario(v: &Value, extra: &str, f: impl FnOnce(&Turn, &mut Investment, &mut Activity)) {
    let book = compile(&format!(
        "{}{}",
        "[General]\nBaseUnit=SMCV\n[VehicleTypes]\n5=HTNK\n6=SMCV\n[BuildingTypes]\n3=NAWEAP\n4=NAREFN\n5=NADEPT\n6=NACNST\n[NACNST]\nConstructionYard=yes\nCost=3000\nUndeploysInto=SMCV\n[NAWEAP]\nFactory=UnitType\nCost=2000\n[NAREFN]\nDockUnload=yes\nNumberOfDocks=1\nCost=2000\nFreeUnit=HARV\n[NADEPT]\nCost=800\n[HARV]\nHarvester=yes\nDock=NAREFN\nSpeed=4\nCost=1400\nStorage=40\n[HTNK]\nSpeed=6\n[SMCV]\nCost=3000\nSpeed=4\nDeploysInto=NACNST",
        extra
    ));
    let mut map = Geography::default();
    map.atlas.fields = vec![FIELD];
    map.atlas.bales_by_region.insert(FIELD.pos, (900, 900));
    map.atlas.map_hash = "a".repeat(64);
    map.atlas.rules_hash = "b".repeat(64);
    let rows = (1..50).map(|y| [y, 1, 70, 3, 0]).collect::<Vec<_>>();
    map.import(&json!({"schema":1,"source":map.atlas.map_hash,"rules":map.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
    let w = World::read(v).unwrap();
    map.update(&w);
    let ids = Registry::default().advance(&w, &book);
    let policy = Policy {
        style: Style::Pressure,
        redeploy: Some(true),
        ..Policy::default()
    };
    let intel = Intel::read(&w, &book, policy);
    let turn = Turn {
        w: &w,
        map: &map,
        book: &book,
        intel: &intel,
        ids: &ids,
        policy,
    };
    let mut nav = Navigation::default();
    nav.update(&turn);
    let mut prod = Production::default();
    prod.observe(&turn);
    let mut inv = Investment::default();
    let mut tasks = Activity::default();
    inv.observe(&turn, &mut tasks);
    inv.prepare(&turn, &mut tasks, &mut Vec::new(), &prod, &mut nav);
    inv.plan(&turn, &mut tasks, &mut Vec::new(), &prod, &mut nav);
    f(&turn, &mut inv, &mut tasks);
}
#[test]
fn spare_yard_budget_and_legality() {
    let mut v = view();
    with(&v, |_, i, _| {
        assert_eq!(i.request, Some((235, "SMCV")), "{}", i.diagnostic());
        assert!(i.transfer.is_none());
    });
    v["economy"]["credits"] = json!(3900);
    with(&v, |_, i, _| assert!(i.request.is_none()));
    v["economy"]["credits"] = json!(10000);
    v["production"] = json!([{"type":"SMCV","category":"vehicle"}]);
    with(&v, |_, i, _| assert!(i.request.is_none()));
    v["production"] = json!([]);
    v["actions"] = json!([{"id":"y","kind":"undeploy","unit":"b0"}]);
    with(&v, |_, i, _| {
        assert!(i.request.is_none());
        assert!(i.transfer.is_none());
    });
}

#[test]
fn offer_required_for_tech_unlock() {
    let mut v = view();
    v["buildings"].as_array_mut().unwrap().pop();
    v["actions"] = json!([{"id":"d","kind":"produce","type":"NADEPT","category":"building"}]);
    with(&v, |_, i, _| {
        assert_eq!(i.request, Some((228, "NADEPT")), "{}", i.diagnostic())
    });
    v["actions"] = json!([]);
    with(&v, |_, i, _| assert!(i.request.is_none()));
}
#[test]
fn pressure_can_replace_lost_harvesters_but_never_in_a_blackout() {
    let mut v = view();
    v["units"].as_array_mut().unwrap().pop();
    v["actions"] = json!([{"id":"h","kind":"produce","type":"HARV","category":"vehicle"}]);
    with(&v, |_, i, _| {
        assert_eq!(i.request, Some((233, "HARV")), "{}", i.diagnostic())
    });
    v["economy"]["powerDrain"] = json!(800);
    with(&v, |_, i, _| assert!(i.request.is_none()));
}
fn order_spare(submit: bool, queue: bool) -> Investment {
    let mut i = Investment::default();
    let mut v = view();
    scenario(&v, FRONT, |t, market, a| {
        i = std::mem::take(market);
        assert_eq!(i.request, Some((235, "SMCV")));
        let sent = if submit { vec!["m".to_owned()] } else { vec![] };
        i.submitted(t, a, &sent, &crate::execute::dispatched(t, &sent));
    });
    v["frame"] = 6416.into();
    if queue {
        v["production"] =
            json!([{"type":"SMCV","category":"vehicle","state":"building","progress":96}]);
    }
    scenario(&v, FRONT, |t, _, _| i.advance_delivery(t));
    i
}

#[test]
fn a_live_convoy_can_ask_the_sector_for_the_second_tank() {
    let mut v = new_mcv(20, 24);
    v["enemies"] = json!([{"id":"foe","type":"NACNST","owner":"red","x":64,"y":42,"health":100,"category":"building"}]);
    for index in 0..8 {
        v["units"].as_array_mut().unwrap().push(json!({
            "id":format!("spare{index}"),"type":"HTNK","category":"vehicle",
            "x":11+index,"y":19,"health":100,"capabilities":["march"]
        }));
    }
    let extra = format!(
        "{FRONT}\n[HTNK]\nSpeed=6\nCost=900\nStrength=400\nArmor=heavy\nPrimary=Gun\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1\n"
    );
    let mut market = Investment::default();
    scenario(&v, &extra, |t, _, _| {
        market.convoy.ask(t.w.frame, FIELD.pos, 640);
        let start = Cell(20, 24);
        market
            .convoy
            .guard(t, start, FIELD.pos, "SMCV", 1800, 14000);
        assert_eq!(market.convoy.assessment.safety, 950);
    });
    v["frame"] = 6448.into();
    scenario(&v, &extra, |t, _, a| {
        let op = crate::operations::Commander::default().plan(t, &market, a);
        assert_eq!(op.unit_price(), 900);
        assert_eq!(op.allocation.now.escort, 2, "{:?}", op.diagnostic());
        assert!(!op.screened);
        assert!(op.allocation.now.home >= 1);
        assert_eq!(market.convoy_strength(t, Cell(20, 24), 950), 1);
        assert_eq!(market.convoy_strength(t, Cell(20, 24), 300), 3);
        assert_eq!(market.convoy_strength(t, Cell(20, 24), 0), 0);
        assert_eq!(market.convoy_strength(t, Cell(21, 24), 900), 0);
        let disabled = Turn {
            policy: crate::options::Options::parse(
                ["--ablate", "convoy-strength"].map(std::ffi::OsString::from),
            )
            .unwrap()
            .policy,
            ..*t
        };
        let control = crate::operations::Commander::default().plan(&disabled, &market, a);
        assert_eq!(control.allocation.now.escort, 1);
    });
    for (key, time) in [
        ("stale", 6480),
        ("reversed", 6416),
        ("lost", 6448),
        ("new-site", 6448),
        ("recovered", 6464),
    ] {
        let mut z = v.clone();
        z["frame"] = time.into();
        if key == "lost" {
            z["units"].as_array_mut().unwrap().remove(5);
        }
        if key == "new-site" {
            market.convoy.ask(6448, Cell(65, 15), 640);
        }
        if key == "recovered" {
            market.convoy.ask(6464, FIELD.pos, 640);
        }
        scenario(&z, &extra, |t, _, _| {
            assert_eq!(
                market.convoy_strength(t, Cell(20, 24), 900),
                if key == "recovered" { 2 } else { 0 },
                "{key}"
            );
        });
    }
    let remote = view();
    scenario(&remote, &extra, |t, _, _| {
        market
            .convoy
            .guard(t, Cell(12, 20), FIELD.pos, "SMCV", 1800, 14000);
        assert_eq!(market.convoy_strength(t, Cell(12, 20), 900), 0);
    });
}

fn new_mcv(x: i32, y: i32) -> Value {
    let mut v = view();
    v["frame"] = 6432.into();
    v["actions"] = json!([{"kind":"deploy","unit":"new","id":"deploy"}]);
    v["units"].as_array_mut().unwrap().push(json!({"id":"new","type":"SMCV","category":"vehicle","health":100,"x":x,"y":y,"capabilities":["march"]}));
    v
}

#[test]
fn commissioned_mcv_finishes_leaving_the_factory_before_the_generic_deployer_runs() {
    let mut i = order_spare(true, true);
    let mut v = new_mcv(12, 20);
    for exiting in [true, false] {
        if !exiting {
            v["frame"] = 6448.into();
            v["units"][5]["x"] = 20.into();
            v["units"][5]["y"] = 24.into();
        }
        scenario(&v, FRONT, |t, _, _| {
            let mut nav = Navigation::default();
            nav.update(t);
            let mut a = Activity::default();
            let mut orders = vec![];
            i.prepare(t, &mut a, &mut orders, &Production::default(), &mut nav);
            i.plan(t, &mut a, &mut orders, &Production::default(), &mut nav);
            crate::construction::Construction::default().plan(t, &mut a, &mut orders);
            assert!(!a.events.contains(&"additional_yard"), "{:?}", a.events);
            if exiting {
                assert_eq!(i.reserve.phase, "factory-exit");
                assert!(a.events.contains(&"mcv_handoff"));
                assert!(i.reserve.retry.is_empty());
            } else {
                assert!(
                    a.events.contains(&"mcv_transfer"),
                    "{} {:?}",
                    i.diagnostic(),
                    a.events
                );
                assert!(i.transfer.is_some());
                assert!(i.reserve.delivery.is_none());
            }
        });
    }
}

#[test]
fn no_commission_after_a_dropped_order_missing_queue_ambiguous_or_expired_delivery() {
    for mode in [
        "drop",
        "missing",
        "far",
        "duplicate",
        "lost",
        "gap",
        "disabled",
        "expired",
    ] {
        let mut i = order_spare(mode != "drop", mode != "missing");
        let mut v = if mode == "far" {
            new_mcv(40, 20)
        } else {
            new_mcv(12, 20)
        };
        match mode {
            "duplicate" => v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"crate","type":"SMCV","x":14,"y":20,"category":"vehicle"})),
            "lost" => {
                v["buildings"].as_array_mut().unwrap().remove(0);
            }
            "gap" => v["frame"] = 6600.into(),
            _ => {}
        }
        scenario(&v, FRONT, |t, _, _| {
            let policy = if mode == "disabled" {
                crate::options::Options::parse(["--ablate", "mcv-handoff"].map(Into::into))
                    .unwrap()
                    .policy
            } else {
                t.policy
            };
            i.advance_delivery(&Turn { policy, ..*t });
            if mode == "expired" {
                assert!(i.reserve.delivery.is_some());
            }
        });
        if mode == "expired" {
            for step in 1..=13 {
                v["frame"] = json!(6432 + 64 * step);
                scenario(&v, FRONT, |t, _, _| i.advance_delivery(t));
            }
        }
        assert!(i.reserve.delivery.is_none(), "{mode}");
    }
}

#[test]
fn mobile_spare_needs_a_home_and_a_march() {
    let mut v = view();
    v["units"].as_array_mut().unwrap().push(json!({"id":"mcv","type":"SMCV","category":"vehicle","x":20,"y":24,"capabilities":["march"]}));
    with(&v, |_, i, a| {
        assert!(a.events.contains(&"mcv_transfer"), "{}", i.diagnostic());
        assert!(i.destination.is_none());
    });
    v["units"][5]["capabilities"] = json!([]);
    with(&v, |_, i, _| assert!(i.transfer.is_none()));
    v["units"][5]["capabilities"] = json!(["march"]);
    v["buildings"].as_array_mut().unwrap().remove(0);
    with(&v, |_, i, _| assert!(i.transfer.is_none()));
}

const FRONT: &str = r#"
[General]
BaseUnit=SMCV
[BuildingTypes]
2=NACNST
6=GAPILL
[NACNST]
ConstructionYard=yes
Strength=1000
Armor=heavy
[SMCV]
Armor=heavy
Strength=500
[HARV]
Crusher=yes
[NAREFN]
Power=-50
[GAPILL]
Primary=Gun
Strength=400
Power=-10
[I]
Primary=Light
Speed=4
[Light]
Damage=5
Range=5
ROF=30
Warhead=WH
Projectile=P
[InfantryTypes]
4=ENG
5=GGI
6=AP
[ENG]
Engineer=yes
Speed=4
[GGI]
DeployedCrushable=no
Primary=Light
[AP]
Primary=Anti
[Anti]
Damage=450
Range=6
ROF=16
Warhead=WH
Projectile=P
"#;
fn threatened() -> Value {
    let mut v = view();
    v["units"].as_array_mut().unwrap().push(json!({"id":"car","type":"SMCV","category":"vehicle","x":43,"y":21,"health":100,"capabilities":["march"]}));
    v["actions"] = json!([{"id":"deploy","kind":"deploy","unit":"car"},{"id":"buy","kind":"produce","type":"NAREFN","category":"building"}]);
    v["enemies"] = json!([{"id":"i","type":"I","category":"infantry","x":45,"y":21}]);
    v["terrain"] = json!([{"x":45,"y":21,"kind":0}]);
    v
}

#[test]
fn fast_gift_requires_a_survivable_action_and_no_engineers() {
    let mut v = threatened();
    scenario(&v, FRONT, |t, i, a| {
        assert!(
            a.events.contains(&"bridgehead_harvester"),
            "{:?} {}",
            a.events,
            i.diagnostic()
        );
        assert!(i.bridgehead_crush());
        assert!(!i.bridgehead_ready());
        let sent = ["deploy".into()];
        i.submitted(t, a, &sent, &crate::execute::dispatched(t, &sent));
    });
    for ty in ["ENG", "AP", "GGI"] {
        v["enemies"][0]["type"] = json!(ty);
        scenario(&v, FRONT, |_, i, a| {
            assert!(!i.bridgehead_crush());
            assert!(
                a.events.contains(&"bridgehead_withdraw"),
                "{ty} {:?}",
                a.events
            );
        });
    }
}

#[test]
fn insufficient_power_or_bad_free_unit_prevents_harvester_plan() {
    let mut v = threatened();
    v["economy"]["powerOutput"] = json!(130);
    scenario(&v, FRONT, |_, i, _| assert!(!i.bridgehead_crush()));
    v["economy"]["powerOutput"] = json!(400);
    scenario(
        &v,
        &FRONT.replace("Crusher=yes", "Crusher=no"),
        |_, i, _| assert!(!i.bridgehead_crush()),
    );
    v["economy"]["credits"] = json!(100);
    scenario(&v, FRONT, |_, i, _| assert!(!i.bridgehead_crush()));
    v["production"] = json!([{"type":"NAREFN","category":"building","state":"ready"}]);
    scenario(&v, FRONT, |_, i, _| assert!(i.bridgehead_crush()));
    v["production"] =
        json!([{"type":"NAREFN","category":"building","state":"building","progress":80}]);
    scenario(&v, FRONT, |_, i, _| assert!(!i.bridgehead_crush()));
    v["economy"]["credits"] = json!(1000);
    scenario(&v, FRONT, |_, i, _| assert!(i.bridgehead_crush()));
}

#[test]
fn ready_defense_can_hold_but_never_sacrifice_only_mcv() {
    let mut v = threatened();
    v["actions"] = json!([{"id":"deploy","kind":"deploy","unit":"car"}]);
    v["production"] = json!([{"type":"GAPILL","category":"defense","state":"ready"}]);
    scenario(&v, FRONT, |_, i, a| {
        assert!(a.events.contains(&"bridgehead_hold"), "{:?}", a.events);
        assert!(!i.bridgehead_crush());
    });
    v["buildings"].as_array_mut().unwrap().remove(0);
    scenario(&v, FRONT, |_, i, _| assert!(i.bridgehead().is_none()));
}
#[test]
fn actual_site_matches_only_after_submitted_deploy_and_expires() {
    let mut v = threatened();
    let mut state = Investment::default();
    scenario(&v, FRONT, |t, i, a| {
        let sent = ["deploy".into()];
        i.submitted(t, a, &sent, &crate::execute::dispatched(t, &sent));
        std::mem::swap(i, &mut state);
    });
    v["units"].as_array_mut().unwrap().pop();
    v["frame"] = json!(6416);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"new","type":"NAWEAP","category":"building","x":43,"y":21}));
    scenario(&v, FRONT, |t, _, a| {
        state.protect(
            t,
            a,
            &mut Vec::new(),
            &Production::default(),
            &mut Navigation::default(),
        );
        assert!(!state.bridgehead_ready());
    });
    v["buildings"][5]["type"] = json!("NACNST");
    scenario(&v, FRONT, |t, _, a| {
        state.protect(
            t,
            a,
            &mut Vec::new(),
            &Production::default(),
            &mut Navigation::default(),
        );
        assert!(state.bridgehead_ready());
        assert!(state.bridgehead_crush());
    });
    v["frame"] = json!(8816);
    scenario(&v, FRONT, |t, _, a| {
        state.protect(
            t,
            a,
            &mut Vec::new(),
            &Production::default(),
            &mut Navigation::default(),
        );
        assert!(!state.bridgehead_ready());
    });
}

#[test]
fn contested_spare_diverts_to_accessible_field_only() {
    let mut v = threatened();
    v["enemies"][0]["x"] = json!(17);
    v["units"][5]["x"] = json!(22);
    v["actions"] = json!([]);
    // A five-cell head start against five-cell reach is not a safe lead.
    scenario(&v, FRONT, |_, i, a| {
        assert!(a.events.contains(&"bridgehead_withdraw"));
        assert!(i.transfer.is_none());
    });
    v["units"][5]["x"] = json!(27);
    scenario(&v, FRONT, |_, i, a| {
        assert!(
            a.events.contains(&"bridgehead_divert"),
            "{:?} {}",
            a.events,
            i.diagnostic()
        );
        assert!(i.bridgehead().is_some_and(|p| p.d(FIELD.pos) <= 121));
        assert!(!i.bridgehead_ready());
    });
    v["terrain"] = json!(
        (1..50)
            .map(|y| json!({"x":30,"y":y,"kind":3}))
            .collect::<Vec<_>>()
    );
    scenario(&v, FRONT, |_, i, a| {
        assert!(
            a.events.contains(&"bridgehead_withdraw"),
            "{:?} {}",
            a.events,
            i.diagnostic()
        );
        assert!(i.transfer.is_none());
    });
}

#[test]
fn remote_guard_or_aa_only_does_not_imply_interception() {
    let mut v = threatened();
    v["enemies"][0]["x"] = json!(66);
    scenario(&v, FRONT, |t, _, _| {
        let m = t.book.get("SMCV", "vehicle", 0, None);
        assert_eq!(super::super::forward::interceptor(t, Cell(40, 21), m), None);
        assert_eq!(
            super::super::forward::interceptor(t, Cell(63, 21), m),
            Some(("I".into(), 0))
        );
    });
    scenario(
        &v,
        &FRONT.replace("Primary=Light", "Primary=Flak"),
        |t, _, _| {
            let m = t.book.get("SMCV", "vehicle", 0, None);
            assert_eq!(super::super::forward::interceptor(t, Cell(63, 21), m), None);
        },
    );
}

#[test]
fn route_prefix_must_connect_and_stay_inside_budget() {
    let mut v = view();
    v["terrain"] = json!(
        (1..50)
            .map(|y| json!({"x":40,"y":y,"kind":3}))
            .collect::<Vec<_>>()
    );
    with(&v, |t, i, _| {
        let mut nav = Navigation::default();
        nav.update(t);
        assert!(approach(t, &mut nav, t.w.units[0], Cell(61, 20), 10).is_none());
        assert!(nav.report.calls <= 2 && nav.report.expanded <= 2048);
        assert!(i.request.is_none());
    });
    for (top, count) in [(30, 1), (40, 2)] {
        v["terrain"] = json!(
            (1..top)
                .map(|y| json!({"x":40,"y":y,"kind":3}))
                .collect::<Vec<_>>()
        );
        with(&v, |t, _, _| {
            let mut nav = Navigation::default();
            nav.update(t);
            let r = approach(t, &mut nav, t.w.units[0], Cell(61, 20), 10);
            assert_eq!(nav.report.calls, count);
            assert!(r.is_some_and(|frames| frames > 1152));
            assert!(nav.report.expanded <= 2048);
        });
    }
}

#[test]
fn a_submitted_deploy_after_transfer_expiry_still_needs_fresh_confirmation() {
    let mut v = threatened();
    v["enemies"] = json!([]);
    let mut i = Investment::default();
    scenario(&v, FRONT, |t, _, a| {
        i.observe(t, a);
        let sent = ["deploy".into()];
        i.submitted(t, a, &sent, &crate::execute::dispatched(t, &sent));
        assert!(!i.bridgehead_ready());
    });
    v["units"].as_array_mut().unwrap().pop();
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"new","type":"NACNST","category":"building","x":43,"y":21}));
    v["frame"] = json!(6432);
    scenario(&v, FRONT, |t, _, a| {
        i.protect(
            t,
            a,
            &mut Vec::new(),
            &Production::default(),
            &mut Navigation::default(),
        );
        assert!(i.bridgehead_ready() && !i.bridgehead_crush());
        assert_eq!(i.bridgehead(), Some(Cell(43, 21)));
    });
    v["buildings"].as_array_mut().unwrap().pop();
    scenario(&v, FRONT, |t, _, a| {
        i.protect(
            t,
            a,
            &mut Vec::new(),
            &Production::default(),
            &mut Navigation::default(),
        );
        assert!(i.bridgehead().is_none());
    });
}

fn runway(power: i32) -> Value {
    let mut v = view();
    v["buildings"].as_array_mut().unwrap().truncate(3);
    for (i, code) in ["NAPOWR", "NAPOWR", "NARADR", "NATECH", "NAHAND"]
        .iter()
        .enumerate()
    {
        v["buildings"].as_array_mut().unwrap().push(json!({"id":format!("h{i}"),"type":code,"x":6,"y":18+i,"category":"building","health":100}));
    }
    for i in 0..3 {
        v["units"].as_array_mut().unwrap().push(json!({"id":format!("a{i}"),"type":"HTNK","x":12,"y":16+i,"category":"vehicle","health":100}));
    }
    v["economy"]["powerDrain"] = (400 - power).into();
    v["actions"] = json!([{"kind":"produce","type":"NADEPT","id":"d","category":"building"},
   {"kind":"produce","type":"NAPOWR","id":"p","category":"building"},
   {"kind":"produce","type":"NANRCT","id":"n","category":"building"},
   {"kind":"produce","type":"NAREFN","id":"r","category":"building"}]);
    v
}
const OPERATING: &str = "\n[BuildingTypes]\n6=NAPOWR\n7=NANRCT\n8=NACNST\n9=NAHAND\n10=NARADR\n11=NATECH\n[NADEPT]\nPower=-20\n[NAREFN]\nPower=-50\n[NAPOWR]\nPower=150\nCost=600\n[NANRCT]\nPower=2000\nCost=1000\n";
#[test]
fn use_surplus_for_the_next_real_unlock_without_preempting_a_power_shortage() {
    for (slack, unlock) in [(40, true), (20, true), (19, false), (-5, false)] {
        let v = runway(slack);
        scenario(&v, OPERATING, |t, i, a| {
            if slack >= 0 {
                assert_eq!(
                    i.request.map(|r| r.1),
                    Some("NADEPT"),
                    "{} {slack}",
                    i.diagnostic()
                );
            }
            let mut p = Production::default();
            p.observe(t);
            let mut plan = vec![];
            crate::economy::plan(
                t,
                i,
                &p,
                Default::default(),
                &Default::default(),
                a,
                &mut plan,
            );
            let orders = crate::execute::resolve(t.w, plan);
            assert_eq!(
                orders.iter().any(|k| k == "d"),
                unlock,
                "{slack} {orders:?} {}",
                i.diagnostic()
            );
            assert_eq!(
                orders.iter().any(|k| k == "n" || k == "p"),
                !unlock,
                "{slack}"
            );
        });
    }
}

#[test]
fn expansion_cash_tracks_the_live_order_and_releases_on_cancel_delivery_or_expiry() {
    let mut v = runway(40);
    for step in [
        "empty",
        "offer",
        "pending",
        "lost-yard",
        "expired",
        "delivered",
        "cancel",
    ] {
        v["production"] = if matches!(step, "pending" | "expired" | "lost-yard") {
            json!([{"type":"SMCV","category":"vehicle","state":"building","progress":12}])
        } else {
            json!([])
        };
        let mut sample = v.clone();
        if step == "lost-yard" {
            sample["buildings"].as_array_mut().unwrap().remove(0);
        }
        if step == "delivered" {
            sample["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"extra","type":"SMCV","x":10,"y":20,"category":"vehicle"}));
        }
        scenario(&sample, OPERATING, |t, i, _| {
            if step != "empty" {
                i.plan_field(FIELD.pos, if step == "expired" { 6400 } else { 8000 });
            }
            if step == "offer" {
                i.request = Some((235, "SMCV"));
            }
            assert_eq!(
                i.protect_expansion(t),
                matches!(step, "offer" | "pending"),
                "{step}"
            );
            let policy =
                crate::options::Options::parse(["--ablate", "expansion-cash"].map(Into::into))
                    .unwrap()
                    .policy;
            assert!(!i.protect_expansion(&Turn { policy, ..*t }));
        });
    }
}

#[test]
fn early_fund_requires_receipts_margin_an_escort_and_a_validated_route() {
    let mut v = runway(40);
    v["economy"]["credits"] = 1250.into();
    scenario(&v, OPERATING, |t, i, _| {
        i.active = 3;
        i.reserve.certain = true;
        i.reserve.net = 6000;
        let q = crate::production::Forecast {
            income: 750,
            free: 1800,
            ..Default::default()
        };
        assert!(i.early_fund(t, 3000, &q));
        for n in 0..7 {
            let mut q = crate::production::Forecast {
                income: 750,
                free: 1800,
                ..Default::default()
            };
            i.active = 3;
            i.reserve.certain = true;
            i.reserve.net = 6000;
            match n {
                0 => q.income = 749,
                1 => q.stalled = 1,
                2 => q.shortfall = 1,
                3 => q.free = 1799,
                4 => i.reserve.net = 5999,
                5 => i.reserve.certain = false,
                _ => i.active = 2,
            }
            assert!(!i.early_fund(t, 3000, &q), "{n}");
        }
        i.active = 3;
        assert!(i.early_fund(t, 3000, &q));
        let policy = crate::options::Options::parse(["--ablate", "early-fund"].map(Into::into))
            .unwrap()
            .policy;
        assert!(!i.early_fund(&Turn { policy, ..*t }, 3000, &q));
    });
}

#[test]
fn funding_expires_is_bounded_by_observed_money_and_yields_to_defense() {
    for why in [
        "gap",
        "age",
        "danger",
        "depletion",
        "production",
        "short",
        "siege",
        "affordable",
        "expired",
        "low",
        "physical",
        "disabled",
    ] {
        let v = runway(40);
        let mut m = Investment::default();
        scenario(&v, OPERATING, |_, i, _| {
            assert_eq!(i.funded_unlock(), Some("NADEPT"));
            assert_eq!(i.capital(), 3000);
            m = std::mem::take(i);
        });
        let mut later = v.clone();
        later["frame"] = match why {
            "gap" => 6544,
            "age" => 6672,
            "expired" => 7936,
            _ => 6416,
        }
        .into();
        if why == "production" {
            later["production"] = json!([{"type":"SMCV","state":"building","category":"vehicle"}]);
        }
        if why == "physical" {
            later["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"ready","type":"SMCV","x":15,"y":21,"category":"vehicle"}));
        }
        if why == "short" {
            later["economy"]["credits"] = 900.into();
        }
        if why == "low" {
            later["economy"]["credits"] = 450.into();
        }
        scenario(&later, OPERATING, |t, _, _| {
            let mut prod = Production::default();
            prod.observe(t);
            m.convoy.capital = if why == "expired" { 3000 } else { 0 };
            if why == "danger" {
                m.imminent = true;
            }
            if why == "depletion" {
                m.reserve.live.clear();
            }
            if why == "siege" {
                m.reserve.retry.insert(FIELD.pos, 7000);
            }
            let policy = if why == "disabled" {
                crate::options::Options::parse(["--ablate", "expansion-fund"].map(Into::into))
                    .unwrap()
                    .policy
            } else {
                t.policy
            };
            m.review_fund(&Turn { policy, ..*t }, &prod);
            let expected = match why {
                "gap" | "affordable" => 3000,
                "short" => 400,
                _ => 0,
            };
            assert_eq!(m.capital(), expected, "{why} {}", m.diagnostic());
            if why == "expired" {
                m.convoy.capital = 3000;
                m.review_fund(t, &prod);
                assert_eq!(m.capital(), 0, "reopening cannot bypass the cooldown");
            }
        });
    }
}

#[test]
fn base_land_without_a_resource_sample_cannot_empty_a_field() {
    let mut v = view();
    for r in v["exploredTerrain"].as_array_mut().unwrap() {
        r["cells"] = json!("g".repeat(70));
    }
    let mut reserve = Reserve::default();
    for (i, overlay, expected) in [
        (0, false, 144),
        (1, false, 144),
        (2, true, 3),
        (3, true, 0),
        (4, true, 144),
    ] {
        v["frame"] = json!(6400 + i * 128);
        if overlay {
            v["terrain"] = json!(
                (8..=36)
                    .flat_map(
                        |y| (34..=62).map(move |x| json!({"x":x,"y":y,"kind":if i==4 {5}else{0}}))
                    )
                    .collect::<Vec<_>>()
            );
        }
        with(&v, |t, _, _| {
            let mut fields = vec![FIELD];
            reserve.update(t, &mut fields);
            assert_eq!(reserve.stock[&FIELD.pos].left, expected, "sample {i}");
        });
    }
}
