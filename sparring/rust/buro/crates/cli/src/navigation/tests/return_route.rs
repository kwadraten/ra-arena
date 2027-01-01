use super::*;

#[test]
fn evidence_even_at_the_first_decision_has_a_radius_and_an_expiry() {
    let mut h = safety::History::default();
    h.mark(Cell(9, 8), 16, 4);
    let outer = index(Cell(5, 8)).unwrap();
    assert_eq!(h.cost(outer, 16), 42);
    assert_eq!(h.cost(outer, 580), 0);
    assert_eq!(h.cost(index(Cell(9, 8)).unwrap(), 656), 6);
    assert_eq!(h.cost(index(Cell(9, 8)).unwrap(), 657), 0);
    h.mark(Cell(5, 8), 850, 1);
    assert_eq!(h.cost(outer, 866), 42);
}
#[test]
fn lost_or_renamed_structures_do_not_invent_fighting() {
    let rows = (0..=12).map(|y| [y, 0, 15, 65, 0]).collect::<Vec<_>>();
    let mut g = grid(json!(rows), Cell(13, 6));
    let mut nav = Navigation::default();
    let mut v = view();
    v["buildings"] = json!([{"id":"z","type":"GAPOWR","x":8,"y":5,"health":90}]);
    for (f, kind, health, signal) in [
        (0, "GAPOWR", 90, 0),
        (16, "NAREFN", 60, 0),
        (80, "NAREFN", 40, 0),
        (96, "NAREFN", 55, 0),
        (112, "NAREFN", 50, 42),
        (816, "NAREFN", 50, 0),
    ] {
        v["frame"] = f.into();
        v["buildings"][0]["type"] = kind.into();
        v["buildings"][0]["id"] = format!("new{f}").into();
        v["buildings"][0]["health"] = health.into();
        with(&mut g, &v, |t| {
            nav.update(t);
            assert_eq!(
                nav.history.cost(index(Cell(8, 5)).unwrap(), f),
                signal,
                "{f}"
            );
        });
    }
}
#[test]
fn forward_margin_tracks_current_speed_and_disappears_when_the_source_is_gone() {
    let rows = (0..=12).map(|y| [y, 0, 15, 65, 0]).collect::<Vec<_>>();
    let mut g = grid(json!(rows), Cell(13, 6));
    let mut nav = Navigation::default();
    let mut v = view();
    with(&mut g, &v, |t| {
        nav.update(t);
        nav.fringe(Cell(7, 5), 3 * SCALE, 0);
        assert!(nav.cells[index(Cell(11, 5)).unwrap()].fringe > 0);
        assert_eq!(nav.cells[index(Cell(12, 5)).unwrap()].fringe, 0);
        nav.fringe(Cell(7, 5), 3 * SCALE, 16);
        assert!(nav.cells[index(Cell(12, 5)).unwrap()].fringe > 0);
        assert_eq!(nav.cells[index(Cell(13, 5)).unwrap()].fringe, 0);
    });
    v["frame"] = 16.into();
    with(&mut g, &v, |t| {
        nav.update(t);
        assert_eq!(nav.cells[index(Cell(12, 5)).unwrap()].fringe, 0);
        assert_eq!(
            nav.route(t, t.w.units[0], Cell(12, 5), RouteKind::Retreat),
            Some(Cell(10, 5))
        );
    });
}

#[test]
fn a_seen_ground_post_remains_a_route_cost_in_fog_then_clears_on_real_observation() {
    let mut map = grid(
        json!((0..=12).map(|y| [y, 0, 19, 65, 0]).collect::<Vec<_>>()),
        Cell(16, 5),
    );
    let mut nav = Navigation::default();
    let mut memory = crate::memory::Memory::default();
    let mut registry = Registry::default();
    let book = crate::rules::tests::compile(
        "[BuildingTypes]\n1=TURRET\n[TURRET]\nStrength=400\nPrimary=Laser\n[Laser]\nDamage=90\nRange=3\nProjectile=P\nROF=32\nWarhead=WH\n[P]\nAG=yes\n[WH]\nVerses=100%,100%,100%,100%,100%,100%\n",
    );
    let mut v = view();
    v["enemies"] = json!([{"type":"TURRET","id":"other","owner":"e","x":8,"y":7,"health":100,"category":"building"}]);
    for (n, avoid) in [(0, true), (1, true), (2, false)] {
        v["frame"] = (16 * n).into();
        v["tick"] = n.into();
        if n == 1 {
            v["enemies"] = json!([]);
        }
        if n == 2 {
            v["terrain"] = json!([{"x":8,"y":7,"kind":0}]);
        }
        let w = World::read(&v).unwrap();
        map.update(&w);
        let ids = registry.advance(&w, &book);
        let policy = Policy::default();
        let mut intel = Intel::read(&w, &book, policy);
        memory.observe(&w, &map, &book, &mut intel, policy);
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            ids: &ids,
            intel: &intel,
            policy,
        };
        nav.update(&t);
        let to = Cell(15, 5);
        let q = nav.route(&t, w.units[0], to, RouteKind::Retreat).unwrap();
        assert_eq!(q != Cell(10, 5), avoid, "sample={n} step={q:?}");
        if n > 0 {
            assert!(w.targets.is_empty(), "memory cannot authorize a target");
        }
    }
}

#[test]
fn distant_battery_changes_the_second_leg_not_the_breakaway_under_fire() {
    let rows = (0..=20).map(|y| [y, 0, 32, 65, 0]).collect::<Vec<_>>();
    let end = Cell(24, 17);
    let mut map = grid(json!(rows), end);
    let mut nav = Navigation::default();
    with(&mut map, &view(), |t| {
        let u = t.w.units[0];
        nav.update(t);
        nav.field(Cell(1, 5), 1, true, false, false);
        let immediate = nav.route(t, u, end, RouteKind::Retreat);
        assert!(immediate.is_some());
        for x in 8..=18 {
            for y in 5..=20 {
                nav.mark(Cell(x, y)).unwrap().post = 60;
            }
        }
        let release = nav.route(t, u, end, RouteKind::Retreat);
        assert_eq!(
            release.map(|q| ((q.0 - u.pos.0).signum(), (q.1 - u.pos.1).signum())),
            immediate.map(|q| ((q.0 - u.pos.0).signum(), (q.1 - u.pos.1).signum())),
            "a distant fort should not reverse an urgent escape"
        );
        assert!(
            release.unwrap().d(u.pos) <= 25,
            "reevaluate before reaching the fort"
        );
        let mut safe = u;
        safe.pos = Cell(6, 5);
        let mut off_axis = false;
        for _ in 0..16 {
            nav.report = NavReport::default();
            let around = nav.route(t, safe, end, RouteKind::Retreat).unwrap();
            let delta = (
                (around.0 - safe.pos.0).signum(),
                (around.1 - safe.pos.1).signum(),
            );
            while safe.pos != around {
                safe.pos = shift(safe.pos, delta);
                off_axis |= safe.pos.1 < 5;
                assert_eq!(
                    nav.cells[index(safe.pos).unwrap()].post,
                    0,
                    "crossed a clearable lane {around:?}"
                );
            }
            if around == end {
                break;
            }
        }
        assert!(off_axis && safe.pos == end, "left at {:?}", safe.pos);
    });
}
