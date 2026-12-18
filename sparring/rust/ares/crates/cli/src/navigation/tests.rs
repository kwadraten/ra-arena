use super::*;
use crate::{options::Policy, rules::Book, strategic::Intel, tracking::Registry, world::World};
use serde_json::{Value, json};

mod return_route;

#[test]
fn occupied_convoy_queues_bends_and_old_protocol_keeps_destination() {
    use crate::{
        combat::Activity,
        execute::{Intent, resolve},
        fronts::Commander,
        steer,
    };
    let rows = (0..32)
        .flat_map(|y| {
            if y < 13 {
                vec![[y, 0, 13, 65, 0], [y, 14, 25, 65, 0]]
            } else {
                vec![[y, 0, 39, 65, 0]]
            }
        })
        .collect::<Vec<_>>();
    let goal = Cell(30, 5);
    let mut map = grid(json!(rows), goal);
    for paths in [true, false] {
        let mut v = view();
        v["exploredTerrain"] = json!([]);
        v["units"][0]["type"] = json!("SMCV");
        v["units"][0]["capabilities"] = if paths {
            json!(["march", "march_path"])
        } else {
            json!(["march"])
        };
        with(&mut map, &v, |t| {
            let mut nav = Navigation::default();
            nav.update(t);
            let u = t.w.units[0];
            let id = t.ids.id(u);
            let mut a = Activity::default();
            a.occupied.insert(id);
            a.transit.insert(id, goal);
            let mut plan = vec![(249, Intent::Route(u, goal, false))];
            let candidates = steer::adjust(&mut nav, t, &mut a, &mut plan, &Commander::default());
            let mut orders = resolve(t.w, plan);
            let sent = candidates.apply(t, &mut orders);
            if paths {
                assert!(orders[0].contains(":march_path:"), "{orders:?}");
                assert!(sent[&id].iter().any(|p| p.1 >= 13));
                assert_eq!(sent[&id].last(), Some(&goal));
            } else {
                assert!(orders[0].ends_with(":march:u:30:5"));
            }
        });
    }
}

#[test]
fn lane_roots_follow_factory_and_armor_not_yard() {
    let mut map = grid(
        json!((0..80).map(|y| [y, 0, 96, 67, 0]).collect::<Vec<_>>()),
        Cell(88, 30),
    );
    let mut v = view();
    v["buildings"] = json!([
        {"id":"yard","type":"NACNST","category":"building","x":2,"y":5},
        {"id":"old","type":"NAWEAP","category":"building","x":5,"y":9,"capabilities":["primary_factory"]},
        {"id":"new","type":"NAWEAP","category":"building","x":47,"y":32}]);
    v["units"] = json!(
        (0..3)
            .map(
                |i| json!({"id":format!("t{i}"),"type":"HTNK","category":"vehicle","x":62+i,"y":59})
            )
            .collect::<Vec<_>>()
    );
    with(&mut map, &v, |t| {
        let mut c = crate::fronts::Commander::default();
        c.plan(t, &mut Default::default());
        let j = c.diagnostic(true);
        assert_eq!(j["origins"]["main"], json!([47, 32]));
        assert_eq!(j["origins"]["others"].as_array().unwrap().len(), 2);
    });
    v["buildings"].as_array_mut().unwrap().truncate(1);
    with(&mut map, &v, |t| {
        assert_eq!(
            crate::fronts::reinforcement_origin(t, Cell(88, 30)),
            Cell(62, 59)
        )
    });
}
fn view() -> Value {
    json!({"tick":0,"frame":0,"rally":[2,5],"units":[{"id":"u","type":"HTNK","category":"vehicle","x":2,"y":5}],
 "buildings":[],"actions":[],"production":[],"terrain":[],"enemies":[],"neutralBuildings":[]})
}
fn grid(rows: Value, to: Cell) -> Geography {
    let mut map = Geography::default();
    map.atlas.map_hash = "a".repeat(64);
    map.atlas.rules_hash = "b".repeat(64);
    map.atlas.opposite = Some(to);
    map.import(&json!({"schema":1,"source":map.atlas.map_hash,"rules":map.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
    map
}
fn with(map: &mut Geography, v: &Value, f: impl FnOnce(&Turn)) {
    let w = World::read(v).unwrap();
    map.update(&w);
    let book = Book::default();
    let ids = Registry::default().advance(&w, &book);
    let policy = Policy::default();
    let intel = Intel::read(&w, &book, policy);
    f(&Turn {
        w: &w,
        map,
        book: &book,
        ids: &ids,
        intel: &intel,
        policy,
    });
}

#[test]
fn contested_orders_leave_route_budget_for_a_retreat_without_changing_command_priority() {
    use crate::{
        combat::Activity,
        execute::{Intent, resolve},
        fronts::Commander,
        steer,
    };
    let rows = (0..=30).map(|y| [y, 0, 32, 65, 0]).collect::<Vec<_>>();
    let mut map = grid(json!(rows), Cell(28, 16));
    let mut v = view();
    v["maxOrdersPerStep"] = json!(32);
    v["exploredTerrain"] = json!([]);
    v["units"] = Value::Array(
        (0..22)
            .map(|i| {
                json!({"id":format!("u{i}"),"type":"HTNK",
        "category":"vehicle","x":2,"y":4+i,"health":100,"capabilities":["march"]})
            })
            .collect(),
    );
    v["enemies"] = json!([{"id":"enemy","type":"HTNK","category":"vehicle","x":4,"y":4}]);
    v["actions"] = Value::Array((0..10).map(|i|json!({"id":format!("a{i}"),"kind":"attack","target":"enemy","unit":format!("u{i}")})).collect());
    with(&mut map, &v, |t| {
        let mut nav = Navigation::default();
        nav.update(t);
        let mut a = Activity::default();
        let mut plan =
            t.w.units
                .iter()
                .flat_map(|&u| t.w.actions(u))
                .map(|q| (210, Intent::Offered(q)))
                .collect::<Vec<_>>();
        let mut retreats = Vec::new();
        for (i, &u) in t.w.units.iter().enumerate() {
            let priority = if i < 10 {
                186
            } else if i < 18 {
                168
            } else {
                a.breaking.insert(t.ids.id(u));
                retreats.push(u.id);
                // An illegal higher stance cannot consume the actor.
                plan.push((255, Intent::Stance(u, "guard")));
                150
            };
            plan.push((priority, Intent::Route(u, Cell(21, u.pos.1), false)));
        }
        steer::adjust(&mut nav, t, &mut a, &mut plan, &Commander::default());
        let orders = resolve(t.w, plan);
        assert_eq!(orders.len(), 22);
        assert!(orders.iter().take(10).all(|s| s.starts_with('a')));
        assert_eq!(
            a.events.iter().filter(|&&s| s == "route_preempted").count(),
            10
        );
        assert_eq!(nav.report.exhausted, 4);
        assert_eq!(nav.report.calls, CALLS);
        for alias in retreats {
            let order = orders
                .iter()
                .find(|x| x.contains(&format!(":{alias}:")))
                .unwrap();
            assert!(!order.contains(":21:"), "{order}");
        }
        assert_eq!(
            a.events
                .iter()
                .filter(|&&s| s == "withdraw_waypoint")
                .count(),
            4
        );
    });
}

#[test]
fn gate_is_a_possible_crossing_until_observed_hostile_or_reclassified_by_rules() {
    use crate::rules::tests::compile;
    for (enemy, gate, blocked) in [
        (false, true, false),
        (true, true, true),
        (false, false, true),
    ] {
        let kind = if gate { "yes" } else { "no" };
        let book = compile(&format!("[BuildingTypes]\n7=DOOR\n[DOOR]\nGate={kind}\n"));
        let mut v = view();
        v[if enemy { "enemies" } else { "buildings" }] =
            json!([{"id":"g","category":"building","type":"DOOR","x":9,"y":5}]);
        let mut map = grid(json!([[5, 0, 24, 65, 0]]), Cell(21, 5));
        with(&mut map, &v, |t| {
            let mut nav = Navigation::default();
            nav.update(&Turn { book: &book, ..*t });
            assert_eq!(nav.cells[index(Cell(9, 5)).unwrap()].obstruction, blocked);
        });
    }
}

#[test]
fn an_uncontested_long_leg_spends_no_local_search_and_another_destination_still_does() {
    use crate::{combat::Activity, execute::Intent, fronts::Commander, steer};
    let rows = (0..=12).map(|y| [y, 0, 40, 65, 0]).collect::<Vec<_>>();
    let mut map = grid(json!(rows), Cell(30, 5));
    let mut v = view();
    v["exploredTerrain"] = json!([]);
    v["units"][0]["capabilities"] = json!(["march"]);
    with(&mut map, &v, |t| {
        let mut nav = Navigation::default();
        nav.update(t);
        let mut a = Activity::default();
        let u = t.w.units[0];
        a.direct_legs.insert(t.ids.id(u), Cell(30, 5));
        for (target, expected, calls) in
            [(Cell(30, 5), Cell(30, 5), 0), (Cell(29, 5), Cell(10, 5), 1)]
        {
            let mut orders = vec![(185, Intent::Route(u, target, false))];
            steer::adjust(&mut nav, t, &mut a, &mut orders, &Commander::default());
            assert!(matches!(orders[0].1,Intent::Route(_,p,false) if p==expected));
            assert_eq!(nav.report.calls, calls);
        }
    });
}

#[test]
fn category_and_unknown_are_distinct() {
    use Mode::*;
    use Pass::*;
    for (mode, flag, kind, expected) in [
        (Foot, 64, None, Open(10)),
        (Track, 64, None, Closed),
        (Track, 4, None, Closed),
        (Water, 4, None, Open(10)),
        (Amphibious, 4, None, Open(10)),
        (Amphibious, 1, None, Open(10)),
        (Air, 16, None, Open(10)),
        (Track, 1, Some(3), Closed),
        (Track, 8, None, Open(22)),
        (Water, 8, None, Unknown),
        (Track, 32, None, Unknown),
        (Amphibious, 0, Some(6), Open(17)),
        (Track, 0, Some(6), Closed),
        (Track, 1, Some(5), Open(15)),
        (Foot, 64, Some(5), Open(12)),
    ] {
        assert_eq!(
            pass(mode, flag, kind, true),
            expected,
            "flags {flag} kind {kind:?}"
        );
    }
    assert_eq!(pass(Track, 0, None, false), Unknown);
}

#[test]
fn island_and_bridge_topology() {
    let to = Cell(8, 5);
    for (middle, island, bridges) in [
        (4, Some(true), 0),
        (8, Some(false), 1),
        (16, None, 0),
        (32, None, 0),
    ] {
        let mut map = grid(
            json!([[5, 2, 3, 65, 0], [5, 5, 1, middle, 0], [5, 6, 3, 65, 0]]),
            to,
        );
        let mut n = Navigation::default();
        with(&mut map, &view(), |t| {
            n.update(t);
            assert_eq!(n.report.island, island, "flags {middle}");
            assert_eq!(n.report.bridges, bridges);
            assert!(n.report.chokes >= 1);
            let dst = n.route(t, t.w.units[0], to, RouteKind::Fast);
            if middle == 8 {
                assert_eq!(dst, Some(to));
            }
            if middle == 4 || middle == 16 {
                assert_eq!(n.last, RouteStatus::Blocked);
                assert_eq!(dst, None);
            }
            if middle == 32 {
                assert_eq!(n.last, RouteStatus::Partial);
                assert_eq!(dst, Some(Cell(4, 5)));
            }
        });
    }
}

#[test]
fn slope_limit_and_air() {
    let to = Cell(7, 5);
    let mut map = grid(
        json!([
            [5, 2, 2, 65, 0],
            [5, 4, 1, 65, 1],
            [5, 5, 1, 65, 2],
            [5, 6, 2, 65, 4]
        ]),
        to,
    );
    let mut n = Navigation::default();
    let mut v = view();
    with(&mut map, &v, |t| {
        n.update(t);
        assert_eq!(n.report.high, 1);
        assert_eq!(n.route(t, t.w.units[0], to, RouteKind::Fast), None);
    });
    v["frame"] = json!(16);
    v["units"][0]["category"] = json!("aircraft");
    with(&mut map, &v, |t| {
        n.update(t);
        assert_eq!(n.route(t, t.w.units[0], to, RouteKind::Fast), Some(to));
    });
}

#[test]
fn explored_edge_no_oracle_and_new_observation() {
    let mut map = Geography::default();
    let mut n = Navigation::default();
    let mut v = view();
    let to = Cell(7, 5);
    for (frame, cells, result, status) in [
        (0, "", None, RouteStatus::Unknown),
        (16, "ggg", Some(Cell(4, 5)), RouteStatus::Partial),
        (32, "000000", Some(to), RouteStatus::Found),
    ] {
        v["frame"] = json!(frame);
        v["exploredTerrain"] = json!([{"x":2,"y":5,"cells":cells}]);
        with(&mut map, &v, |t| {
            n.update(t);
            assert_eq!(
                n.route(t, t.w.units[0], to, RouteKind::Safe),
                result,
                "{frame}"
            );
            assert_eq!(n.last, status);
        });
    }
}

#[test]
fn avoid_occupancy_and_release_on_next_view() {
    let to = Cell(8, 5);
    let mut map = grid(
        json!([[4, 2, 7, 65, 0], [5, 2, 7, 65, 0], [6, 2, 7, 65, 0]]),
        to,
    );
    let mut v = view();
    let mut n = Navigation::default();
    for f in [0, 16, 32, 48] {
        v["frame"] = json!(f);
        v["terrain"] = if f == 0 {
            json!([{"x":4,"y":5,"kind":0,"object":"TREE01"}])
        } else {
            json!([])
        };
        v["buildings"] = if f == 16 {
            json!([{"id":"b","type":"GAPOWR","category":"building","x":4,"y":5}])
        } else {
            json!([])
        };
        with(&mut map, &v, |t| {
            n.update(t);
            if f == 32 {
                n.field(Cell(5, 5), 1, true, false, false);
            }
            let step = n.route(t, t.w.units[0], to, RouteKind::Safe).unwrap();
            assert_eq!(n.last, RouteStatus::Found);
            if f == 48 {
                assert_eq!(step, to);
            } else {
                assert_ne!(step, to, "{f}");
            }
        });
    }
}

#[test]
fn deterministic_budget_and_retreat() {
    let mut map = grid(json!([[5, 2, 7, 65, 0]]), Cell(8, 5));
    let mut n = Navigation::default();
    let mut v = view();
    for frame in [0, 16] {
        v["frame"] = json!(frame);
        with(&mut map, &v, |t| {
            n.update(t);
            n.field(Cell(2, 5), 2, true, false, false);
            for _ in 0..CALLS {
                assert_eq!(
                    n.route(t, t.w.units[0], Cell(8, 5), RouteKind::Retreat),
                    Some(Cell(8, 5))
                );
            }
            n.update(t);
            assert_eq!(n.route(t, t.w.units[0], Cell(8, 5), RouteKind::Fast), None);
            assert_eq!(n.last, RouteStatus::Exhausted);
            assert_eq!(n.report.calls, CALLS);
            assert!(n.report.expanded <= PER_FRAME);
        });
    }
}

#[test]
fn cannot_squeeze_past_both_corners() {
    let to = Cell(3, 6);
    let mut map = grid(json!([[5, 2, 1, 65, 0], [6, 3, 1, 65, 0]]), to);
    with(&mut map, &view(), |t| {
        let mut n = Navigation::default();
        n.update(t);
        assert_eq!(n.route(t, t.w.units[0], to, RouteKind::Fast), None);
        assert_eq!(n.last, RouteStatus::Blocked);
    });
}

#[test]
#[ignore = "requires ARES_TERRAIN; see APPROACH.md"]
fn terrain_paths() {
    use std::{env, path::PathBuf, time::Instant};
    let folder = PathBuf::from(env::var_os("ARES_TERRAIN").expect("set ARES_TERRAIN"));
    for (name, src, to) in [
        ("PCOFDUNE", Cell(56, 81), Cell(82, 54)),
        ("XHAILMARY", Cell(79, 109), Cell(89, 61)),
        ("TOUROFEGYPT", Cell(41, 91), Cell(91, 41)),
        ("XMP32S8", Cell(39, 82), Cell(146, 76)),
    ] {
        let mut map = Geography::default();
        let mut nav = Navigation::default();
        let path = folder.join(format!("{name}.MAP.json"));
        assert!(std::fs::metadata(&path).unwrap().len() < 8 * 1024 * 1024);
        let data: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        map.atlas.map_hash = text(&data, "source").to_owned();
        map.atlas.rules_hash = text(&data, "rules").to_owned();
        map.atlas.opposite = Some(to);
        map.import(&data).unwrap();
        let mut v = view();
        v["units"][0]["x"] = json!(src.0);
        v["units"][0]["y"] = json!(src.1);
        let mut times = vec![];
        for i in 0..=24 {
            v["frame"] = json!(i * 16);
            with(&mut map, &v, |t| {
                let start = Instant::now();
                nav.update(t);
                let cold = start.elapsed().as_micros();
                let first = nav.route(t, t.w.units[0], to, RouteKind::Fast);
                assert!(first.is_some(), "map {name} report {:?}", nav.report);
                if i == 0 {
                    eprintln!(
                        "{name} init_us={cold} first={first:?} status={:?} report={:?}",
                        nav.last, nav.report
                    );
                }
                for _ in 1..CALLS {
                    nav.route(t, t.w.units[0], to, RouteKind::Safe);
                }
                let elapsed = start.elapsed().as_micros();
                assert!(nav.report.expanded <= PER_FRAME);
                if i > 0 {
                    times.push(elapsed);
                }
            });
        }
        let expanded = nav.report.expanded;
        let mut current = src;
        let mut steps = 0;
        for step in 1..=64 {
            v["frame"] = json!(400 + step * 16);
            v["units"][0]["x"] = json!(current.0);
            v["units"][0]["y"] = json!(current.1);
            with(&mut map, &v, |t| {
                nav.update(t);
                current = nav
                    .route(t, t.w.units[0], to, RouteKind::Fast)
                    .expect("reachable segment");
            });
            steps = step;
            if current == to {
                break;
            }
        }
        assert_eq!(current, to, "map {name} failed to follow {steps} waypoints");
        eprintln!("{name} arrived_in={steps} waypoint decisions");
        times.sort();
        eprintln!(
            "{name} median_us={} p95_us={} expanded={}",
            times[12], times[22], expanded
        );
    }
}

#[test]
fn spy_prefers_cover_while_regular_unit_crosses_detector_only_field() {
    let to = Cell(10, 5);
    let mut map = grid(
        json!([
            [3, 2, 9, 65, 0],
            [4, 2, 9, 65, 0],
            [5, 2, 9, 65, 0],
            [6, 2, 9, 65, 0],
            [7, 2, 9, 65, 0]
        ]),
        to,
    );
    let mut v = view();
    let mut nav = Navigation::default();
    for (frame, code) in [(0, "SPY"), (16, "ENGINEER")] {
        v["frame"] = json!(frame);
        v["units"][0]["category"] = json!("infantry");
        v["units"][0]["type"] = json!(code);
        with(&mut map, &v, |t| {
            nav.update(t);
            nav.field(Cell(6, 5), 1, false, false, true);
            let point = nav.route(t, t.w.units[0], to, RouteKind::Safe).unwrap();
            assert_eq!(point == to, code == "ENGINEER", "{code} {point:?}");
        });
    }
}

#[test]
fn actual_heap_budget_and_new_frame_recovery() {
    let mut map = grid(
        Value::Array((1..=60).map(|y| json!([y, 1, 60, 65, 0])).collect()),
        Cell(50, 50),
    );
    let mut v = view();
    let mut nav = Navigation::default();
    with(&mut map, &v, |t| {
        nav.update(t);
        for _ in 0..4 {
            nav.route(t, t.w.units[0], Cell(120, 120), RouteKind::Safe);
            assert_eq!(nav.last, RouteStatus::Partial);
        }
        assert_eq!(nav.report.expanded, PER_FRAME);
        assert_eq!(
            nav.route(t, t.w.units[0], Cell(6, 5), RouteKind::Safe),
            None
        );
        assert_eq!(nav.last, RouteStatus::Exhausted);
    });
    v["frame"] = json!(16);
    with(&mut map, &v, |t| {
        nav.update(t);
        assert_eq!(
            nav.route(t, t.w.units[0], Cell(6, 5), RouteKind::Safe),
            Some(Cell(6, 5))
        );
    });
}

#[test]
fn withdrawal_avoids_recent_fire_until_evidence_expires() {
    let to = Cell(12, 5);
    let rows = (0..=11).map(|y| [y, 0, 15, 65, 0]).collect::<Vec<_>>();
    let mut g = grid(json!(rows), to);
    let mut v = view();
    let mut nav = Navigation::default();
    v["frame"] = json!(128);
    with(&mut g, &v, |t| {
        nav.update(t);
        nav.history.mark(Cell(5, 5), 128, 2);
        let u = t.w.units[0];
        assert_eq!(nav.route(t, u, to, RouteKind::Fast), Some(Cell(10, 5)));
        let q = nav.route(t, u, to, RouteKind::Retreat).unwrap();
        assert_ne!(q.1, 5, "should turn off the contested road: {q:?}");
        nav.report.calls = CALLS;
        assert_eq!(nav.route(t, u, to, RouteKind::Retreat), None);
        let q = nav.exit_step(t, u, to).unwrap();
        assert_ne!(q.1, 5);
        assert_eq!(nav.report.calls, CALLS);
    });
    v["frame"] = json!(800);
    with(&mut g, &v, |t| {
        nav.update(t);
        assert_eq!(
            nav.route(t, t.w.units[0], to, RouteKind::Retreat),
            Some(Cell(10, 5))
        );
    });
}
#[test]
fn a_dangerous_only_way_out_is_not_a_wall_or_an_excuse_to_cut_a_corner() {
    let to = Cell(10, 5);
    let mut g = grid(json!([[5, 2, 10, 65, 0]]), to);
    let mut nav = Navigation::default();
    with(&mut g, &view(), |t| {
        nav.update(t);
        nav.history.mark(Cell(4, 5), 0, 2);
        let u = t.w.units[0];
        assert_eq!(nav.route(t, u, to, RouteKind::Retreat), Some(to));
        nav.cells[index(Cell(3, 5)).unwrap()].obstruction = true;
        assert_eq!(nav.exit_step(t, u, to), None);
    });
}

#[test]
fn route_prefers_reachable_high_ground_and_cost_zero_restores_the_low_shortcut() {
    let to = Cell(12, 5);
    let rows = (0..=10)
        .flat_map(|y| {
            let z = match y {
                0 | 1 => 4,
                2 => 3,
                3 => 2,
                4 => 1,
                _ => 0,
            };
            vec![[y, 1, 19, 65, z]]
        })
        .collect::<Vec<_>>();
    let mut map = grid(json!(rows), to);
    let v = view();
    let w = World::read(&v).unwrap();
    map.update(&w);
    let book = Book::default();
    let ids = Registry::default().advance(&w, &book);
    for (cost, high) in [(12, true), (0, false)] {
        let mut policy = Policy::default();
        policy
            .knobs
            .params
            .set("navigation.high_ground_cost", cost)
            .unwrap();
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let mut nav = Navigation::default();
        nav.update(&t);
        let first = nav
            .route(&t, w.units[0], to, RouteKind::Fast)
            .expect("route");
        if high {
            assert!(
                first.1 < 5,
                "expected the high-ground detour, got {first:?}"
            );
        } else {
            assert_eq!(first, Cell(10, 5));
        }
    }
}
