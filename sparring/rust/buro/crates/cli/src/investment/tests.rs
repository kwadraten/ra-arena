use super::*;
use serde_json::{Value, json};
mod mobile;
mod unload;

#[test]
fn plot_count_local_stock_once_and_reassess_after_depletion() {
    use crate::{geography::Geography, tracking::Registry};
    let mut v = race::tests::board();
    v["exploredTerrain"] = json!(
        (1..=40)
            .map(|y| json!({"x":1,"y":y,"cells":"g".repeat(72)}))
            .collect::<Vec<_>>()
    );
    let w = World::read(&v).unwrap();
    let book = race::tests::catalog();
    let ids = Registry::default().advance(&w, &book);
    let mut map = Geography::default();
    map.update(&w);
    let policy = crate::options::Policy::default();
    let intel = Intel::read(&w, &book, policy);
    let mut market = Investment::default();
    for (case, amount) in [
        ("poor", 10),
        ("rich", 300),
        ("depleted", 0),
        ("regrowth", 40),
    ] {
        let local = Cell(13, 14);
        let remote = Cell(60, 20);
        map.atlas.fields = vec![
            Field {
                pos: local,
                cells: 10,
                gems: 0,
            },
            Field {
                pos: remote,
                cells: 100,
                gems: 100,
            },
        ];
        map.atlas.bales_by_region.insert(local, (10 + amount, 0));
        map.atlas.bales_by_region.insert(remote, (0, 10000));
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &book,
            intel: &intel,
            policy,
            map: &map,
        };
        market.observe(&t, &mut Activity::default());
        assert_eq!(
            market.mining_stock(&t),
            Some(i64::from(amount * book.ore)),
            "{case}"
        );
    }
}
#[test]
fn serial_depot_and_late_expansion_can_reverse_a_split() {
    let near = Patch {
        trip: 6,
        dock: 2,
        loads: 40,
        payout: 500,
        opens: 0,
    };
    let far = Patch {
        trip: 10,
        dock: 2,
        loads: 40,
        payout: 1000,
        opens: 0,
    };
    assert_eq!(near.income(1, 7), 0);
    assert_eq!(near.income(1, 8), 500);
    assert_eq!(near.income(2, 9), 500);
    assert_eq!(near.income(2, 10), 1000);
    assert_eq!(near.income(13, 100), 0);
    let (gain, map) = allocation(&[near, far], 6, 24);
    assert!(map[1] > 0);
    assert!(gain > near.income(6, 24));
    let (late, m) = allocation(&[near, Patch { opens: 18, ..far }], 6, 24);
    assert_eq!(late, near.income(6, 24));
    assert_eq!(m[1], 0);
    assert_eq!(allocation(&[], 3, 800), (0, vec![]));
}
#[test]
fn allocation_agrees_with_all_small_two_base_splits() {
    for n in 0..=8 {
        for t in 0..40 {
            let p = Patch {
                trip: 5,
                dock: 4,
                loads: 5,
                payout: 100,
                opens: 2,
            };
            let q = Patch {
                trip: 8,
                dock: 2,
                loads: 7,
                payout: 150,
                opens: 4,
            };
            let (cash, plan) = allocation(&[p, q], n, t);
            assert_eq!(
                cash,
                (0..=n)
                    .map(|k| p.income(k, t) + q.income(n - k, t))
                    .max()
                    .unwrap(),
                "{n} {t}"
            );
            assert!(plan.iter().sum::<usize>() <= n);
        }
    }
}
#[test]
fn liquidation_requires_extra_arrivals_not_extra_inventory() {
    let x = Window {
        cash: 0,
        income: 0,
        cost: 900,
        cadence: 10,
        travel: 8,
        deadline: 31,
        refund: 1500,
        delay: 2,
        queue: 0,
        lost: 700,
        swing: 1000,
        legal: true,
        retained: true,
        powered: true,
    };
    assert_eq!(x.extra(), 1);
    assert!(x.profitable());
    assert_eq!(Window { cost: 700, ..x }.extra(), 2);
    for case in [
        Window { cash: 1800, ..x },
        Window { income: 1800, ..x },
        Window { queue: 13, ..x },
        Window { deadline: 20, ..x },
        Window { lost: 1000, ..x },
        Window { refund: 0, ..x },
        Window { legal: false, ..x },
        Window {
            retained: false,
            ..x
        },
        Window {
            powered: false,
            ..x
        },
    ] {
        assert!(!case.profitable());
    }
    assert!(Window { deadline: 21, ..x }.profitable());
}
#[test]
fn middle_requires_both_sites_and_safe_window() {
    let x = MoveCase {
        gain: 1400,
        lost: 1000,
        travel: 100,
        deploy: 50,
        support: 120,
        intercept: 151,
        admitted: true,
        site: true,
        extension: true,
    };
    assert!(x.worthwhile());
    for case in [
        MoveCase {
            intercept: 150,
            ..x
        },
        MoveCase { support: 151, ..x },
        MoveCase {
            admitted: false,
            ..x
        },
        MoveCase { site: false, ..x },
        MoveCase {
            extension: false,
            ..x
        },
        MoveCase { lost: 1400, ..x },
    ] {
        assert!(!case.worthwhile());
    }
}

#[test]
fn coastal_mcv_relocation_requests_second_mcv_or_legal_undeploy() {
    let book = crate::rules::tests::compile(
        r#"
[BuildingTypes]
1=GACNST
2=GAWEAP
3=GAREFN
[VehicleTypes]
1=AMCV
2=CMIN
[GACNST]
ConstructionYard=yes
Cost=3000
Strength=1000
UndeploysInto=AMCV
[GAWEAP]
Factory=UnitType
Cost=2000
[GAREFN]
DockUnload=yes
NumberOfDocks=1
Cost=2000
[AMCV]
Cost=3000
Speed=4
DeploysInto=GACNST
[CMIN]
Harvester=yes
Dock=GAREFN
Cost=1400
Speed=4
"#,
    );
    let mut terrain = vec![];
    for x in 0..=40 {
        for y in 0..=14 {
            let kind = if x >= 32 { 2 } else { 0 };
            terrain.push(json!({"x":x,"y":y,"kind":kind}));
        }
    }
    let make_view = |cash: i32, with_undeploy: bool| {
        let mut actions =
            vec![json!({"id":"p_mcv","kind":"produce","category":"vehicle","type":"AMCV"})];
        if with_undeploy {
            actions.push(json!({"id":"un","kind":"undeploy","unit":"y"}));
        }
        json!({
            "tick": 16, "frame": 256, "rally": [8, 7], "maxOrdersPerStep": 4,
            "units": [{"id":"m1","type":"CMIN","category":"vehicle","x":9,"y":7,"health":100}],
            "buildings": [
                {"id":"y","type":"GACNST","category":"building","x":6,"y":7,"health":100},
                {"id":"w","type":"GAWEAP","category":"building","x":8,"y":7,"health":100},
                {"id":"r","type":"GAREFN","category":"building","x":10,"y":7,"health":100}
            ],
            "enemies": [], "neutralBuildings": [], "actions": actions, "terrain": terrain, "production": [],
            "economy": {"credits": cash, "powerOutput": 200, "powerDrain": 50}
        })
    };
    let run = |v: &Value, cut_off: bool, ablate: bool| {
        let w = World::read(v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let mut reg = crate::tracking::Registry::default();
        let ids = reg.advance(&w, &book);
        let policy = if ablate {
            crate::options::Options::parse(["--ablate", "amphibious"].map(Into::into))
                .unwrap()
                .policy
        } else {
            Default::default()
        };
        let mut intel = Intel::read(&w, &book, policy);
        intel.directive.operation.blocked = cut_off;
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            intel: &intel,
            ids: &ids,
            policy,
        };
        let mut inv = Investment::default();
        inv.observe(&t, &mut Activity::default());
        let mut tasks = Activity::default();
        let mut out = vec![];
        let mut nav = crate::navigation::Navigation::default();
        inv.prepare(&t, &mut tasks, &mut out, &Default::default(), &mut nav);
        inv.plan(&t, &mut tasks, &mut out, &Default::default(), &mut nav);
        (inv.request, crate::execute::resolve(&w, out), tasks.events)
    };

    // 1) Rich: requests second MCV
    let (req_rich, _, ev_rich) = run(&make_view(2500, true), true, false);
    assert_eq!(req_rich, Some((236, "AMCV")));
    assert!(ev_rich.contains(&"coast_mcv_request"));

    // 2) Low cash + legal undeploy -> undeploys sole yard safely
    let (_, ord_low, ev_low) = run(&make_view(1200, true), true, false);
    assert!(ev_low.contains(&"coast_yard_undeploy"));
    assert!(!ev_low.contains(&"mcv_abort"));
    assert_eq!(ord_low, ["un"]);

    // 3) Counterexamples: no undeploy offer, connected land map, and --ablate amphibious
    let (_, ord_no_offer, ev_no_offer) = run(&make_view(1200, false), true, false);
    assert!(ord_no_offer.is_empty() && !ev_no_offer.contains(&"coast_yard_undeploy"));

    let (req_land, ord_land, _) = run(&make_view(2500, true), false, false);
    assert!(req_land.is_none() && ord_land.is_empty());

    let (req_off, ord_off, _) = run(&make_view(2500, true), true, true);
    assert!(req_off.is_none() && ord_off.is_empty());
}
#[test]
fn repack_waits_for_a_parasite_that_can_reach_the_exit() {
    let book = crate::rules::tests::compile_art(
        "[General]\nBuildupTime=.04\n[BuildingTypes]\n3=HUB\n[VehicleTypes]\n4=RIG\n5=PEST\n\
         [HUB]\nConstructionYard=yes\nUndeploysInto=RIG\n[RIG]\nDeploysInto=HUB\nArmor=heavy\n\
         [PEST]\nSpeed=12\nPrimary=Jump\n[Jump]\nRange=2\nROF=60\n[I]\nEngineer=yes",
        "[HUB]\nFoundation=4x4",
    );
    let mut inv = Investment {
        transfer: Some(Journey {
            actor: None,
            vehicle: "RIG".into(),
            yard: Cell(10, 10),
            goal: Cell(60, 10),
            until: 1000,
            mobile: false,
            issued: None,
            coast: true,
            returning: false,
        }),
        ..Default::default()
    };
    // The exit is (11,11). In 36 buildup + 48 reaction frames the jumper
    // reaches 2 + 84*30/256 cells. A closer engineer cannot mask it.
    for (case, frame, x, pack) in [
        ("close", 256, Some(14), false),
        ("edge", 272, Some(22), false),
        ("outside", 288, Some(23), true),
        ("returns", 304, Some(14), false),
        ("gone", 336, None, true),
        ("expired", 1008, None, false),
    ] {
        let mut v = json!({
            "tick":frame/16, "frame":frame, "rally":[10,10], "units":[],
            "buildings":[{"id":"base","type":"HUB","category":"building","x":10,"y":10}],
            "actions":[{"id":format!("up{frame}"),"kind":"undeploy","unit":"base"}],
            "enemies":[{"id":"eng","type":"I","category":"infantry","owner":"other","x":10,"y":9}],
            "neutralBuildings":[], "production":[], "terrain":[]
        });
        if let Some(x) = x {
            v["enemies"].as_array_mut().unwrap().push(
                json!({"id":"bug","type":"PEST","category":"vehicle","owner":"other","x":x,"y":11}),
            );
        }
        let w = World::read(&v).unwrap();
        let t = Turn {
            w: &w,
            book: &book,
            map: &Default::default(),
            intel: &Intel::read(&w, &book, Default::default()),
            ids: &crate::tracking::Registry::default().advance(&w, &book),
            policy: crate::options::Policy {
                redeploy: Some(true),
                ..Default::default()
            },
        };
        let mut out = vec![];
        let mut tasks = Activity::default();
        let mut builder = crate::construction::Construction::default();
        builder.observe(&t, &mut tasks);
        inv.stage(&t, &mut tasks, &mut out);
        // Leave the post-expiry engineer reaction to its local owner.
        if frame < 1000 {
            builder.plan(&t, &mut tasks, &mut out);
            assert_eq!(out.len(), usize::from(pack), "{case}");
            if pack {
                assert_eq!(out[0].0, 255, "{case} engineer alarm");
                assert!(tasks.deploying.departing(Cell(10, 10)));
            }
        }
        let orders = crate::execute::resolve(&w, out);
        assert_eq!(orders.len(), usize::from(pack), "{case}: {orders:?}");
        if frame >= 1000 {
            assert!(inv.transfer.is_none(), "{case}");
            assert!(tasks.events.contains(&"mcv_abort"), "{case}");
            continue;
        }
        assert_eq!(tasks.events.contains(&"mcv_wait_parasite"), !pack, "{case}");
        assert!(inv.transfer.as_ref().unwrap().issued.is_none(), "{case}");
        if pack {
            assert_eq!(orders, [format!("up{frame}")], "{case}");
        }
    }
}

#[test]
fn a_second_local_fold_replaces_only_an_unconfirmed_trip_at_the_same_yard() {
    use crate::{construction::Construction, execute, tracking::Registry};
    let book = crate::rules::tests::compile_art(
        "[General]\nBaseUnit=RIG\n[BuildingTypes]\n3=HUB\n[VehicleTypes]\n4=RIG\n\
         [HUB]\nConstructionYard=yes\nUndeploysInto=RIG\n[RIG]\nDeploysInto=HUB\nArmor=heavy\n\
         [InfantryTypes]\n1=I\n[I]\nEngineer=yes",
        "[HUB]\nFoundation=4x4",
    );
    for (name, at, limit, saved) in [
        ("rescued", Cell(10, 10), 1, false),
        ("dropped", Cell(10, 10), 0, true),
        ("different yard", Cell(30, 10), 1, true),
    ] {
        let mut inv = Investment {
            transfer: Some(Journey {
                actor: None,
                vehicle: "RIG".into(),
                yard: at,
                goal: Cell(60, 10),
                until: 2000,
                mobile: false,
                issued: Some(224),
                coast: true,
                returning: false,
            }),
            ..Default::default()
        };
        let mut c = Construction::default();
        let mut reg = Registry::default();
        let mut v = json!({"frame":256,"tick":16,"rally":[10,10],"units":[],
            "maxOrdersPerStep":limit,"buildings":[{"id":"a","type":"HUB","category":"building","x":10,"y":10,"health":100},
            {"id":"b","type":"HUB","category":"building","x":30,"y":10,"health":100}],
            "actions":[{"id":"fold","kind":"undeploy","unit":"a"}],
            "enemies":[{"id":"spy","owner":"red","type":"I","category":"infantry","x":10,"y":9,"health":100}],
            "exploredTerrain":[],"neutralBuildings":[],"production":[],"terrain":[]});
        for packed in [false, true] {
            if packed {
                if saved {
                    break;
                }
                v["tick"] = json!(17);
                v["frame"] = json!(272);
                v["buildings"].as_array_mut().unwrap().remove(0);
                v["units"] = json!([{"id":"wheel","type":"RIG","category":"vehicle","x":11,"y":11,"health":100,"capabilities":["march"]}]);
                v["actions"] = json!([{"id":"deploy","unit":"wheel","kind":"deploy"}]);
            }
            let w = World::read(&v).unwrap();
            let policy = crate::options::Policy {
                redeploy: Some(true),
                ..Default::default()
            };
            let t = Turn {
                w: &w,
                book: &book,
                ids: &reg.advance(&w, &book),
                map: &Default::default(),
                intel: &Intel::read(&w, &book, policy),
                policy,
            };
            let mut a = Activity::default();
            c.observe(&t, &mut a);
            let mut plan = Vec::new();
            inv.stage(&t, &mut a, &mut plan);
            c.plan(&t, &mut a, &mut plan);
            let orders = execute::resolve(&w, plan);
            let dispatched = execute::dispatched(&t, &orders);
            inv.submitted(&t, &a, &orders, &dispatched);
            c.submitted(&t, &dispatched, &orders);
            assert_eq!(inv.transfer.is_some(), saved, "{name} frame {}", w.frame);
            if packed {
                assert!(
                    orders.is_empty() && a.events.contains(&"yard_hides"),
                    "{name}"
                );
            } else {
                assert_eq!(orders.len(), limit, "{name}");
                if limit > 0 {
                    assert_eq!(orders, ["fold"], "{name}");
                }
            }
        }
    }
}

#[test]
fn unloading_capacity_is_parallel_but_bales_are_shared() {
    let p = Patch {
        trip: 20,
        dock: 10,
        loads: 3,
        payout: 500,
        opens: 0,
    };
    assert_eq!(p.service(3, 30, 1), 500);
    assert_eq!(p.service(3, 30, 2), 1000);
    assert_eq!(p.service(3, 300, 2), 1500);
    assert_eq!(p.service(1, 30, 2), 500);
}

/// A booked resource pad can replace the initial camp. The same journey
/// still owns motion, expiry and confirmation from the deployed yard.
#[test]
fn an_industrial_camp_is_not_a_yard_until_the_next_observation() {
    use crate::{
        campaign::{Director, Opening},
        geography::Geography,
        options::Policy,
        rules::tests::compile,
        tracking::Registry,
    };
    let b = compile(
        "[General]\nBaseUnit=SMCV\nBuildSpeed=.7\n[BuildingTypes]\n1=NACNST\n11=NAPOWR\n12=NAHAND\n\
         [VehicleTypes]\n1=SMCV\n[NACNST]\nConstructionYard=yes\nUndeploysInto=SMCV\n\
         [SMCV]\nDeploysInto=NACNST\nStrength=500\nCost=3000\nSpeed=4\nArmor=heavy\n\
         [NAPOWR]\nPower=100\nCost=600\nArmor=wood\nStrength=600\nTechLevel=1\n\
         [NAHAND]\nFactory=InfantryType\nCost=500\nArmor=steel\nStrength=500\nTechLevel=1\n\
         [InfantryTypes]\n11=E2\n[E2]\nCost=100\nStrength=125\nArmor=none\nSpeed=4\nPrimary=Gun\nTechLevel=1\n",
    );
    let p = Policy {
        short_game: Some(true),
        redeploy: Some(true),
        ..Policy::default()
    };
    for (name, yard_at, next, confirmed) in [
        ("arrived", Some(70), 1280, true),
        ("replacement elsewhere", Some(20), 1280, false),
        ("missing", None, 1280, false),
        ("expired", None, 9000, false),
    ] {
        let mut director = Director::default();
        let mut registry = Registry::default();
        let mut inv = Investment::default();
        let mut g = Geography::default();
        g.atlas.heart = Some((Cell(70, 40), Cell(70, 30)));
        for frame in [0, next] {
            let mut v = json!({"tick":frame/16,"frame":frame,"rally":[20,30],
                "players":[{"own":true,"country":"Russians"},{"own":false,"human":true,"country":"Arabs"}],
                "units":[],"buildings":[],"enemies":[],"allies":[],"terrain":[],"production":[],"actions":[],
                "neutralBuildings":[],"economy":{"credits":10000},"maxOrdersPerStep":16});
            if frame == 0 {
                v["units"] = json!([{"id":"m","type":"SMCV","x":20,"y":30,
                    "category":"vehicle","health":100,"capabilities":["march"]}]);
            } else if let Some(x) = yard_at {
                v["buildings"] = json!([{"id":"y","type":"NACNST","x":x,"y":30,
                    "category":"building","health":100}]);
            }
            let w = World::read(&v).unwrap();
            g.update(&w);
            // A known distant start leaves enough time to set up a screen.
            g.atlas.opposite = Some(Cell(174, 30));
            let ids = registry.advance(&w, &b);
            let mut intel = Intel::read(&w, &b, p);
            intel.directive = director.decide(&w, &g, &b, &intel, p);
            assert_eq!(
                intel.directive.opening,
                Opening::ForwardIndustry,
                "{name}, {frame}"
            );
            assert!(intel.directive.volley.is_none());
            let t = Turn {
                w: &w,
                map: &g,
                book: &b,
                ids: &ids,
                intel: &intel,
                policy: p,
            };
            let mut a = Activity::default();
            inv.stage(&t, &mut a, &mut Vec::new());
            if frame == 0 {
                assert_eq!(inv.destination, Some(Cell(70, 30)), "{name}");
                assert!(a.occupied.contains(&ids.id(w.units[0])));
                assert_eq!(a.verified, 0, "{name} proposal is not an arrival");
            } else {
                assert_eq!(a.verified, usize::from(confirmed), "{name}");
                assert!(inv.transfer.is_none(), "{name}");
                assert_eq!(a.interrupted == 1, !confirmed, "{name}");
            }
        }
    }
}
