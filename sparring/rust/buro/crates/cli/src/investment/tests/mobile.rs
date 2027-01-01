use super::*;
use crate::{geography::Geography, options::Options, rules::tests::compile, tracking::Registry};
use serde_json::json;

const MINES: &str = r#"
[General]
HarvestersPerRefinery=2,2,1
SlaveMinerShortScan=8
SlaveMinerSlaveScan=14
SlaveMinerLongScan=48
SlaveMinerKickFrameDelay=150
PrerequisiteProcAlternate=SMIN
[InfantryTypes]
8=CREW
[CREW]
Slaved=yes
Speed=4
Storage=4
HarvestRate=150
[VehicleTypes]
12=SMIN
[BuildingTypes]
8=YAREFN
9=YAWEAP
10=YACNST
11=GAREFN
[SMIN]
Cost=1750
Speed=4
BuildTimeMultiplier=0.8
DeploysInto=YAREFN
Enslaves=CREW
SlavesNumber=5
SlaveReloadRate=25
[YAREFN]
DockUnload=yes
NumberOfDocks=1
Cost=1750
BuildTimeMultiplier=1.15
UndeploysInto=SMIN
Enslaves=CREW
SlavesNumber=5
SlaveReloadRate=25
[YAWEAP]
Factory=UnitType
[YACNST]
Factory=BuildingType
"#;

#[test]
fn moving_mines_hold_one_capital_slot_and_no_cash_until_deployed() {
    let b = compile(MINES);
    let mut registry = Registry::default();
    let mut market = Investment::default();
    let map = Geography::default();
    for (f, x, building, available, earn, order) in [
        (0, 0, true, 1, 1, "SMIN"),
        (16, 5, false, 1, 0, ""),
        (144, 5, false, 1, 0, ""),
        (272, 5, false, 1, 0, ""),
        (384, 5, false, 1, 0, ""),
        (400, 5, false, 0, 0, "YAREFN"),
        (416, 6, false, 1, 0, ""),
        (432, 0, true, 1, 1, "SMIN"),
        (448, 0, false, 0, 0, "YAREFN"),
        (960, 5, false, 1, 0, ""),
        (976, 5, true, 2, 1, "SMIN"),
    ] {
        let mut raw = json!({"frame":f,"tick":f/16,"terrain":[],"neutralBuildings":[],"rally":[8,10],"units":[],"buildings":[],"enemies":[],"actions":[],"production":[]});
        if x > 0 {
            raw["units"] =
                json!([{"id":format!("u{f}"),"type":"SMIN","category":"vehicle","x":x,"y":8}]);
        }
        if building {
            raw["buildings"] =
                json!([{"id":"b","type":"YAREFN","category":"building","x":8,"y":10}]);
        }
        let w = World::read(&raw).unwrap();
        let ids = registry.advance(&w, &b);
        let intel = Intel::read(&w, &b, Default::default());
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &b,
            map: &map,
            intel: &intel,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        market.observe(&t, &mut a);
        assert_eq!(
            market.active,
            usize::from(x > 0) + usize::from(building),
            "f={f}"
        );
        assert_eq!(market.procurement_sites(&t), available, "f={f}");
        assert_eq!(market.slave_budget(&t), Some((earn, 2171)), "f={f}");
        let priority = if available == 0 { 244 } else { 217 };
        assert_eq!(
            market.mine_choice(&t, [(priority, "YAREFN"), (232, "SMIN")].into_iter()),
            Some(order),
            "f={f}"
        );
    }
}

#[test]
fn a_mobile_refinery_needs_a_real_conversion_and_an_explicit_tech_alias() {
    for (case, extra, disable, sites, enabled) in [
        ("normal", "", false, 1, true),
        (
            "unrelated vehicle",
            "\n[SMIN]\nDeploysInto=GAREFN",
            false,
            0,
            false,
        ),
        (
            "missing alias",
            "\n[General]\nPrerequisiteProcAlternate=NOTTHIS",
            false,
            0,
            true,
        ),
        ("missing crew", "\n[CREW]\nSlaved=no", false, 0, false),
        ("ablation", "", true, 0, false),
    ] {
        let b = compile(&format!("{MINES}{extra}"));
        let raw = json!({"frame":64,"tick":4,"terrain":[],"neutralBuildings":[],"rally":[8,10],"units":[{"id":"v","type":"SMIN","category":"vehicle","x":6,"y":8}],
            "buildings":[],"enemies":[],"actions":[],"production":[{"type":"YAREFN","category":"building","progress":70}]});
        let w = World::read(&raw).unwrap();
        let ids = Registry::default().advance(&w, &b);
        let policy = if disable {
            Options::parse(["--ablate", "slave-mining"].map(Into::into))
                .unwrap()
                .policy
        } else {
            Default::default()
        };
        let intel = Intel::read(&w, &b, policy);
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &b,
            map: &Geography::default(),
            intel: &intel,
            policy,
        };
        let mut market = Investment::default();
        market.observe(&t, &mut Activity::default());
        assert_eq!(market.procurement_sites(&t), sites, "{case}");
        assert_eq!(
            market.mine_choice(&t, [(232, "SMIN")].into_iter()),
            enabled.then_some(""),
            "{case}"
        );
    }
}

#[test]
fn jointly_scheduled_slave_mines_must_compete_with_replacements_and_unfinished_work() {
    let book = compile(MINES);
    let map = Geography::default();
    let mut market = Investment::default();
    let mut registry = Registry::default();
    for (i, case) in [
        "funded",
        "queued",
        "limited",
        "short",
        "exposed",
        "concentrate",
        "recovered",
    ]
    .into_iter()
    .enumerate()
    {
        let queue = if case == "queued" {
            json!([{"type":"SMIN","category":"vehicle"}])
        } else {
            json!([])
        };
        let credits = if case == "short" { 4300 } else { 4500 };
        let tanks = if case == "concentrate" { 3 } else { 4 };
        let units = (0..tanks)
            .map(|k| json!({"type":"LTNK","category":"vehicle","id":format!("a{k}"),"x":5,"y":4+k}))
            .collect::<Vec<_>>();
        let raw = json!({"frame":3904+16*i,"tick":244+i,"rally":[10,10],"economy":{"credits":credits,"powerOutput":150,"powerDrain":85},
            "units":units,
            "buildings":[{"id":"d","type":"YAREFN","category":"building","x":12,"y":9},
                   {"id":"y","type":"YACNST","category":"building","x":10,"y":2},{"id":"w","type":"YAWEAP","category":"building","x":7,"y":6}],
            "actions":[{"kind":"produce","category":"vehicle","type":"SMIN","id":"m1"},
                        {"kind":"produce","category":"building","type":"YAREFN","id":"m2"}],
            "production":queue,"terrain":[],"enemies":[],"neutralBuildings":[]});
        let w = World::read(&raw).unwrap();
        let ids = registry.advance(&w, &book);
        let intel = Intel::read(&w, &book, Default::default());
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &book,
            map: &map,
            intel: &intel,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        market.observe(&t, &mut a);
        market.imminent = case == "exposed";
        market.reserve.live = vec![Field {
            pos: Cell(14, 10),
            cells: 128,
            gems: 0,
        }];
        a.outlook.known = true;
        a.outlook.unit_price = 900;
        a.outlook.local = if case == "limited" { 4000 } else { 25000 };
        a.outlook.claim = a.outlook.local;
        let production = crate::production::Production::default();
        market.review_income(&t, &mut a, &production);
        let both = matches!(case, "funded" | "recovered");
        assert_eq!(
            market.second_income_order().is_some(),
            both,
            "{case} {:?}",
            market.growth
        );
        assert_eq!(a.events.contains(&"income_two_crews"), both);
        let filter = market.mine_choice(&t, [(232, "SMIN"), (234, "YAREFN")].into_iter());
        if both {
            assert_eq!(filter, None);
            assert!(market.income_value("SMIN") > 0 && market.income_value("YAREFN") > 0);
        } else if case == "queued" {
            assert_eq!(filter, Some(""));
        } else {
            assert!(filter.is_some());
        }
    }
}

#[test]
fn a_factory_mine_needs_a_payable_route_and_also_adds_its_own_dock() {
    for (case, overlay, stock, available, safe) in [
        ("local", "", 15000, true, true),
        ("thin", "", 900, true, false),
        (
            "missing deployment",
            "\n[SMIN]\nDeploysInto=none",
            15000,
            false,
            false,
        ),
        (
            "outside scan",
            "\n[General]\nSlaveMinerLongScan=1",
            15000,
            false,
            false,
        ),
        ("slow digs", "\n[CREW]\nHarvestRate=600", 15000, true, false),
    ] {
        let b = compile(&format!("{MINES}{overlay}"));
        let v = json!({"frame":3904,"tick":244,"rally":[10,10],"economy":{"credits":4500,"powerOutput":150,"powerDrain":85},
            "units":[{"type":"LTNK","category":"vehicle","id":"a","x":5,"y":4},{"type":"LTNK","category":"vehicle","id":"b","x":5,"y":6}],
            "buildings":[{"id":"d","type":"YAREFN","category":"building","x":12,"y":9},
                   {"id":"y","type":"YACNST","category":"building","x":10,"y":2},{"id":"w","type":"YAWEAP","category":"building","x":7,"y":6}],
            "actions":[{"kind":"produce","category":"vehicle","type":"SMIN","id":"m1"}],
            "production":[],"terrain":[],"enemies":[],"neutralBuildings":[]});
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, &b);
        let intel = Intel::read(&w, &b, Default::default());
        let map = Geography::default();
        let turn = Turn {
            w: &w,
            ids: &ids,
            book: &b,
            intel: &intel,
            map: &map,
            policy: Default::default(),
        };
        let mut market = Investment::default();
        let mut a = Activity::default();
        market.observe(&turn, &mut a);
        market.reserve.live.push(Field {
            pos: Cell(14, 10),
            cells: 128,
            gems: 0,
        });
        a.outlook.known = true;
        a.outlook.unit_price = 900;
        a.outlook.rich = true;
        a.outlook.local = stock;
        a.outlook.claim = stock;
        assert_eq!(market.mobile_delay(&turn).is_some(), available, "{case}");
        let p = crate::production::Production::default();
        market.review_income(&turn, &mut a, &p);
        assert_eq!(
            market.income_order(),
            safe.then_some("SMIN"),
            "{case} {:?}",
            market.growth
        );
        market.imminent = true;
        market.review_income(&turn, &mut a, &p);
        assert_eq!(market.income_order(), None, "{case}");
    }
}

#[test]
fn slave_miner_routes_to_richer_stock_then_uses_only_offered_work_orders() {
    use crate::{
        execute::{dispatched, resolve},
        navigation::Navigation,
    };
    let mut map = Geography::default();
    map.atlas.map_hash = "a".repeat(64);
    map.atlas.rules_hash = "b".repeat(64);
    let rows = (1..40).map(|y| [y, 1, 52, 67, 0]).collect::<Vec<_>>();
    map.import(&json!({"schema":1,"source":map.atlas.map_hash,"rules":map.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
    let mut b = compile(MINES);
    b.ore = 25;
    b.gems = 50;
    let mut nav = Navigation::default();
    let mut reg = Registry::default();
    let mut m = Investment::default();
    let rich = Cell(32, 10);
    map.atlas.fields = vec![
        Field {
            pos: Cell(16, 10),
            cells: 96,
            gems: 0,
        },
        Field {
            pos: rich,
            cells: 96,
            gems: 96,
        },
    ];
    for (tick, x, arrival, expected) in [
        (0, 10, false, "r:0:march:mine:32:10"),
        (1, 11, false, ""),
        (2, 12, true, "dig"),
        (3, 13, true, ""),
    ] {
        let mut v = json!({"frame":tick*16,"tick":tick,"rally":[6,10],"maxOrdersPerStep":8,"exploredTerrain":[],
            "buildings":[{"id":"y","type":"YACNST","category":"building","x":5,"y":10}],
            "units":[{"id":"mine","type":"SMIN","category":"vehicle","x":x,"y":10,"capabilities":["march"]}],
            "enemies":[],"neutralBuildings":[],"actions":[],"terrain":[],"production":[]});
        if arrival {
            v["terrain"] = json!([{"x":32,"y":10,"kind":5,"gems":true},{"x":16,"y":10,"kind":5}]);
            v["actions"] = json!([{"id":"local","unit":"mine","kind":"harvest","x":16,"y":10},{"id":"dig","unit":"mine","kind":"harvest","x":32,"y":10}]);
        }
        let w = World::read(&v).unwrap();
        map.update(&w);
        let ids = reg.advance(&w, &b);
        let intel = Intel::read(&w, &b, Default::default());
        let t = Turn {
            w: &w,
            map: &map,
            book: &b,
            ids: &ids,
            intel: &intel,
            policy: Default::default(),
        };
        let mut tasks = Activity::default();
        let mut out = vec![];
        nav.update(&t);
        m.observe(&t, &mut tasks);
        m.mobile_fields(&t, &mut tasks, &mut out, &mut nav, &Default::default());
        let commands = resolve(&w, out);
        assert_eq!(
            commands.join(","),
            expected,
            "tick {tick}, {:?}",
            m.diagnostic()
        );
        m.submitted(&t, &tasks, &commands, &dispatched(&t, &commands));
        assert!(m.transfer.is_none() && m.destination.is_none());
    }
}

#[test]
fn mine_dispatch_respects_conversion_danger_depletion_and_deploy_permission() {
    for (variant, overlay, foe, cells, expected) in [
        ("adjacent", "", false, 42, "expand"),
        ("mod disabled", "\n[SMIN]\nDeploysInto=none", false, 42, ""),
        ("blocked", "", true, 42, ""),
        ("exhausted", "", false, 0, ""),
        ("no token", "", false, 42, ""),
    ] {
        let mut b = compile(&format!("{MINES}{overlay}"));
        b.ore = 25;
        b.gems = 50;
        let mut v = json!({"frame":640,"tick":40,"rally":[9,9],"maxOrdersPerStep":4,"exploredTerrain":[],
            "buildings":[],"units":[{"id":"mine","type":"SMIN","category":"vehicle","x":10,"y":10}],
            "enemies":[],"neutralBuildings":[],"actions":[{"id":"expand","unit":"mine","kind":"deploy"}],
            "terrain":[{"x":12,"y":10,"kind":5,"gems":true}],"production":[]});
        if foe {
            v["enemies"] = json!([{"id":"enemy","type":"APOC","category":"vehicle","owner":"P2","x":13,"y":10}]);
        }
        if variant == "no token" {
            v["actions"] = json!([])
        }
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        let ids = Registry::default().advance(&w, &b);
        let intel = Intel::read(&w, &b, Default::default());
        let t = Turn {
            w: &w,
            map: &map,
            book: &b,
            ids: &ids,
            intel: &intel,
            policy: Default::default(),
        };
        let mut m = Investment::default();
        let mut tasks = Activity::default();
        let mut out = vec![];
        m.observe(&t, &mut tasks);
        m.reserve.live.push(Field {
            pos: Cell(12, 10),
            cells,
            gems: cells,
        });
        m.mobile_fields(
            &t,
            &mut tasks,
            &mut out,
            &mut Default::default(),
            &Default::default(),
        );
        assert_eq!(
            crate::execute::resolve(&w, out).join(","),
            expected,
            "{variant}"
        );
    }
}

#[test]
fn crew_mines_do_not_create_extra_unloading_lanes() {
    let book = compile(&format!(
        "{MINES}\n[GAREFN]\nDockUnload=yes\nNumberOfDocks=1\n"
    ));
    let mut registry = Registry::default();
    let mut market = Investment::default();
    let map = Geography::default();
    for (tick, mines, docks, desired) in [(0, 5, 0, 4), (1, 2, 3, 6), (2, 2, 1, 4), (3, 0, 3, 6)] {
        let buildings: Vec<_> = (0..mines + docks)
            .map(|i| {
                let code = if i < mines { "YAREFN" } else { "GAREFN" };
                json!({"id":format!("b{i}"),"type":code,"category":"building","x":4+i*5,"y":10})
            })
            .collect();
        let raw = json!({"frame":tick*16,"tick":tick,"terrain":[],"neutralBuildings":[],"rally":[8,10],
            "units":[],"buildings":buildings,"enemies":[],"actions":[],"production":[]});
        let w = World::read(&raw).unwrap();
        let ids = registry.advance(&w, &book);
        let intel = Intel::read(&w, &book, Default::default());
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &book,
            map: &map,
            intel: &intel,
            policy: Default::default(),
        };
        market.observe(&t, &mut Activity::default());
        assert_eq!(market.active, mines, "tick={tick}");
        assert_eq!(market.desired, desired, "mines={mines} docks={docks}");
    }
}

#[test]
fn a_spare_mobile_mine_can_take_a_small_gem_patch_before_the_ore_runs_out() {
    use crate::{campaign::Country, execute::resolve, navigation::Navigation};
    let mut b = compile(MINES);
    b.ore = 25;
    b.gems = 50;
    let near = Cell(16, 10);
    let rich = Cell(28, 10);
    let dispatch = |spare: bool, disabled: bool| {
        let mut map = Geography::default();
        map.atlas.map_hash = "a".repeat(64);
        map.atlas.rules_hash = "b".repeat(64);
        let rows = (1..40).map(|y| [y, 1, 52, 67, 0]).collect::<Vec<_>>();
        map.import(&json!({"schema":1,"source":map.atlas.map_hash,"rules":map.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
        map.atlas.fields = vec![
            Field {
                pos: near,
                cells: 96,
                gems: 0,
            },
            Field {
                pos: rich,
                cells: 10,
                gems: 10,
            },
        ];
        // 80 bales after the final zero-density overlay, or four trips.
        map.atlas.bales_by_region.insert(rich, (0, 90));
        let mut v = json!({"tick":200,"frame":3200,"rally":[6,10],"maxOrdersPerStep":8,"exploredTerrain":[],
            "buildings":[{"id":"y","type":"YACNST","category":"building","x":5,"y":10}],
            "units":[{"id":"mine","type":"SMIN","category":"vehicle","x":10,"y":10,"capabilities":["march"]}],
            "enemies":[],"neutralBuildings":[],"actions":[{"id":"local","unit":"mine","kind":"deploy"}],
            "terrain":[{"x":16,"y":10,"kind":5}],"production":[]});
        if spare {
            v["buildings"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"worker","type":"YAREFN","x":8,"y":26,"category":"building"}));
        }
        let w = World::read(&v).unwrap();
        map.update(&w);
        let ids = Registry::default().advance(&w, &b);
        let policy = if disabled {
            Options::parse(["--ablate", "yuri-economy"].map(Into::into))
                .unwrap()
                .policy
        } else {
            Default::default()
        };
        let mut intel = Intel::read(&w, &b, policy);
        intel.directive.country = Country::Yuri;
        let t = Turn {
            w: &w,
            map: &map,
            ids: &ids,
            book: &b,
            intel: &intel,
            policy,
        };
        let mut tasks = Activity::default();
        let mut nav = Navigation::default();
        nav.update(&t);
        let mut m = Investment::default();
        m.observe(&t, &mut tasks);
        let mut out = vec![];
        m.mobile_fields(&t, &mut tasks, &mut out, &mut nav, &Default::default());
        resolve(&w, out)
    };
    assert_eq!(dispatch(false, false), ["local"]);
    assert_eq!(dispatch(true, true), ["local"]);
    assert_eq!(dispatch(true, false), ["r:200:march:mine:28:10"]);
}
