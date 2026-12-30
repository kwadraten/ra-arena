use super::*;
use crate::{
    execute::{Issued, dispatched},
    navigation::Navigation,
};

const POST: Cell = Cell(12, 19);

/// An ordinary four-level escarpment immediately east of (10, 19).
/// The only ascent, if present, starts three cells west at y=15.
fn ledge(ramp: bool) -> Geography {
    let mut map = Geography::default();
    map.atlas.map_hash = "a".repeat(64);
    map.atlas.rules_hash = "b".repeat(64);
    let mut rows = vec![];
    for y in 10..30 {
        if ramp && y == 15 {
            rows.push([y, 1, 7, 65, 0]);
            for z in 1..=3 {
                rows.push([y, z + 7, 1, 65, z]);
            }
        } else {
            rows.push([y, 1, 10, 65, 0]);
        }
        rows.push([y, 11, 22, 65, 4]);
    }
    map.import(
        &json!({"schema":1,"source":map.atlas.map_hash,"rules":map.atlas.rules_hash,
        "theater":"TEST","rows":rows}),
    )
    .unwrap();
    map
}

fn posts(t: &Turn) -> BTreeSet<Cell> {
    let group = t
        .ids
        .units
        .iter()
        .map(|(&id, &u)| {
            let mut s = t.book.profile(u);
            s.primary.range = 5 * SCALE;
            s.secondary.range = 0;
            Member { u, id, s }
        })
        .collect::<Vec<_>>();
    let mut orders = group
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id, Assignment::new(Role::Rally, POST, i, 0)))
        .collect();
    formation::place(&mut Commander::default(), t, &group, &mut orders, TARGET);
    orders
        .values()
        .map(|o| o.station.expect("available station"))
        .collect()
}

#[test]
fn a_rally_above_a_cliff_uses_distinct_lower_posts_until_a_ramp_connects_it() {
    let mut v = troops(2);
    v["units"] = json!([unit(0, "APOC", 9, 18), unit(1, "APOC", 9, 20)]);
    with_map(&v, &[], |t| {
        for ramp in [false, true] {
            let mut map = ledge(ramp);
            map.update(t.w);
            let spots = posts(&Turn { map: &map, ..*t });
            assert_eq!(spots.len(), 2, "ramp={ramp}");
            assert!(
                spots.iter().all(|p| (p.0 > 10) == ramp),
                "ramp={ramp} {spots:?}"
            );
        }
    });
}

#[test]
fn a_live_obstruction_or_unsuitable_surface_cannot_win_a_station() {
    let mut map = Geography::default();
    let mut v = troops(1);
    v["exploredTerrain"] = json!(
        (10..30)
            .map(|y| json!({"x":1,"y":y,"cells":"g".repeat(32)}))
            .collect::<Vec<_>>()
    );
    for (f, terrain, clear) in [
        (
            4800,
            json!([{"x":12,"y":19,"object":"TREE01","kind":0}]),
            false,
        ),
        (4816, json!([{"x":12,"y":19,"kind":6}]), false),
        (4832, json!([]), true),
    ] {
        v["frame"] = json!(f);
        v["tick"] = json!(f / 16);
        v["terrain"] = terrain;
        with_map(&v, &[], |t| {
            map.update(t.w);
            assert_eq!(
                posts(&Turn { map: &map, ..*t }).contains(&POST),
                clear,
                "f={f}"
            );
        });
    }
}

#[test]
fn progress_and_march_use_the_same_arrival_radius() {
    let mut v = troops(1);
    v["units"][0] = unit(0, "APOC", 10, 19);
    with_map(&v, &[], |t| {
        let u = t.w.units[0];
        let id = t.ids.id(u);
        for (station, arrived) in [
            (None, true),
            (Some(POST), false),
            (Some(Cell(11, 18)), false),
            (Some(Cell(11, 19)), true),
        ] {
            let mut c = Commander::default();
            let mut a = Activity::default();
            let mut mission = Assignment::new(Role::Rally, POST, 0, 0);
            mission.station = station;
            c.routes.insert(
                id,
                Route {
                    mission,
                    next: station,
                    sent: 4608,
                    progress: 4608,
                    closest: u.pos.d(station.unwrap_or(POST)),
                },
            );
            c.progress(t, &mut a);
            assert_eq!(c.routes.contains_key(&id), arrived, "{station:?}");
            assert_eq!(a.events.contains(&"front_stalled"), !arrived, "{station:?}");
        }
    });
}

#[test]
fn next_to_the_cliff_is_not_the_post_and_an_adjacent_bend_is_not_reached() {
    let mut v = troops(1);
    v["units"][0] = unit(0, "APOC", 10, 19);
    with_map(&v, &[], |input| {
        let mut map = ledge(true);
        map.update(input.w);
        let t = &Turn {
            map: &map,
            ..*input
        };
        let u = t.w.units[0];
        let id = t.ids.id(u);
        let mut a = Activity::default();
        let mut c = Commander::default();
        let mut job = Assignment::new(Role::Rally, POST, 0, 0);
        job.station = Some(Cell(11, 19));
        a.assignments.insert(id, job);
        let mut out = vec![];
        c.march(t, &a, &mut Navigation::default(), &mut out);
        assert_eq!(resolve(t.w, out), ["r:300:march:u0:11:19"]);
        for (next, due) in [(Cell(10, 18), false), (u.pos, true)] {
            c.routes.insert(
                id,
                Route {
                    mission: job,
                    next: Some(next),
                    sent: 4784,
                    progress: 4784,
                    closest: 1,
                },
            );
            let mut out = vec![];
            c.march(t, &a, &mut Navigation::default(), &mut out);
            assert_eq!(!out.is_empty(), due, "corner={next:?}");
        }
    });
}

#[test]
fn a_stalled_vehicle_takes_the_ramp_only_after_its_own_accepted_march() {
    let start = troops(1);
    with_map(&start, &[], |input| {
        for case in [
            "ramp",
            "unseen",
            "closed",
            "preempted",
            "changed",
            "budget",
            "moving",
            "crowd",
        ] {
            let mut c = Commander::default();
            let mut tracks = Registry::default();
            let mut nav = Navigation::default();
            let mut map = match case {
                "unseen" | "crowd" | "moving" => Geography::default(),
                _ => ledge(case != "closed"),
            };
            for f in (4800..=4896).step_by(16) {
                let mut v = start.clone();
                v["frame"] = json!(f);
                v["tick"] = json!(f / 16);
                let x = if case == "moving" && f < 4896 { 9 } else { 10 };
                let u = &mut v["units"][0];
                *u = unit(f, "APOC", x, 19);
                u["moving"] = json!(case == "moving");
                if case == "moving" {
                    u["mission"] = json!("Move");
                    u["destinationX"] = json!(POST.0);
                    u["destinationY"] = json!(POST.1);
                }
                if matches!(case, "moving" | "crowd") {
                    v["exploredTerrain"] = json!(
                        (10..30)
                            .map(|y| json!({"x":1,"y":y,"cells":"g".repeat(32)}))
                            .collect::<Vec<_>>()
                    );
                }
                if case == "crowd" {
                    v["units"]
                        .as_array_mut()
                        .unwrap()
                        .push(unit(f + 1, "FV", 11, 19));
                }
                let w = World::read(&v).unwrap();
                map.update(&w);
                let ids = tracks.advance(&w, input.book);
                let intel = Intel::read(&w, input.book, input.policy);
                let t = &Turn {
                    w: &w,
                    ids: &ids,
                    map: &map,
                    intel: &intel,
                    ..*input
                };
                nav.update(t);
                let id = ids.id(w.units[0]);
                let mut a = Activity::default();
                let goal = if case == "changed" && f == 4896 {
                    Cell(5, 17)
                } else {
                    POST
                };
                let mut job = Assignment::new(Role::Rally, goal, 0, 0);
                job.station = Some(goal);
                a.assignments.insert(id, job);
                c.next.clear();
                c.progress(t, &mut a);
                if f == 4896 && case == "budget" {
                    nav.report.calls = usize::MAX;
                }
                let mut out = vec![];
                c.follow(t, &a, &nav, &mut out);
                c.march(t, &a, &mut nav, &mut out);
                if f == 4800 && case == "preempted" {
                    out.push((255, Intent::Stance(w.units[0], "guard")));
                }
                let sent = dispatched(t, &resolve(&w, out));
                c.submitted(t, &a, &sent);
                c.remember(t, &a, &sent, &Default::default(), &nav);
                if f == 4800 {
                    let expected = if case == "preempted" {
                        Issued::Guard
                    } else {
                        Issued::March(POST, false)
                    };
                    assert_eq!(sent[&id], expected, "{case}");
                } else if case == "preempted" && f == 4816 {
                    assert_eq!(sent[&id], Issued::March(POST, false));
                } else if f < 4896 {
                    assert!(sent.is_empty(), "{case} {f}");
                } else {
                    match case {
                        "ramp" | "crowd" => {
                            let Issued::March(p, false) = sent[&id] else {
                                panic!("{case} missing recovery")
                            };
                            assert!(p.1 != 19 && p.0 <= 11, "{case} {p:?}");
                            assert_eq!(c.routes[&id].next, Some(p));
                            assert_eq!(c.routes[&id].mission.goal, POST);
                            assert_eq!(nav.report.calls, 1);
                        }
                        "changed" => assert_eq!(sent[&id], Issued::March(goal, false)),
                        "unseen" | "budget" => assert_eq!(sent[&id], Issued::March(POST, false)),
                        _ => assert!(sent.is_empty(), "{case} {sent:?}"),
                    }
                }
            }
        }
    });
}
