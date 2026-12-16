use super::*;
use crate::execute::{Intent, Issued, dispatched, paths::Candidates};

fn convoy(n: usize) -> Value {
    let mut v = troops(n);
    for u in v["units"].as_array_mut().unwrap() {
        u["capabilities"] = json!([
            "march",
            "attack_march",
            "stop",
            "guard",
            "march_path",
            "attack_march_path"
        ]);
    }
    v
}

#[test]
fn only_the_winning_route_can_spend_one_actor_slot() {
    let mut v = convoy(3);
    v["maxOrdersPerStep"] = json!(2);
    with_map(&v, &[], |t| {
        let mut paths = Candidates::default();
        let mut orders = vec![];
        for &u in &t.w.units {
            let head = Cell(12, 17);
            paths.propose(t.ids.id(u), head, true, vec![head, Cell(17, 22)]);
            orders.push((80, Intent::Route(u, head, true)));
        }
        orders.push((245, Intent::Stance(t.w.units[0], "stop")));
        let mut selected = resolve(t.w, orders);
        let submitted = paths.apply(t, &mut selected);
        assert_eq!(
            selected,
            ["r:300:stop:u0", "r:300:attack_march_path:u1:12:17:17:22"]
        );
        let id = t.ids.id(t.w.units[1]);
        assert_eq!(submitted.len(), 1);
        assert_eq!(submitted[&id], [Cell(12, 17), Cell(17, 22)]);
        let actual = dispatched(t, &selected);
        assert_eq!(actual[&id], Issued::March(Cell(12, 17), true));
        assert_eq!(actual[&t.ids.id(t.w.units[0])], Issued::Other);
        assert!(!actual.contains_key(&t.ids.id(t.w.units[2])));
    });
}

#[test]
fn shared_suffix_is_allowed_but_no_fork_or_truncation_gets_sent() {
    with_map(&convoy(5), &[], |t| {
        let mut paths = Candidates::default();
        let mut orders = vec![];
        for (i, &u) in t.w.units.iter().enumerate() {
            let head = Cell(13, 17);
            let mut route = vec![head, Cell(16, 20), Cell(19, 20)];
            if i == 1 {
                route[2] = Cell(16, 23)
            }
            if i == 2 {
                route.pop();
            }
            paths.propose(t.ids.id(u), head, i == 3, route);
            orders.push((95, Intent::Route(u, head, i == 3)));
        }
        let mut actual = resolve(t.w, orders);
        let sent = paths.apply(t, &mut actual);
        assert_eq!(sent.len(), 2);
        assert_eq!(actual[1], "r:300:march:u1:13:17");
        assert_eq!(actual[2], "r:300:march:u2:13:17");
        assert_eq!(actual[3], "r:300:attack_march:u3:13:17");
        for k in [0, 4] {
            assert!(sent.contains_key(&t.ids.id(t.w.units[k])))
        }
    });
}

#[test]
fn paths_fail_closed_on_old_host_stale_alias_or_malformed_bend() {
    let mut v = convoy(2);
    v["units"][1]["capabilities"] = json!(["march"]);
    with_map(&v, &[], |t| {
        let head = Cell(12, 17);
        let next = Cell(13, 18);
        let good = vec![head, next];
        for (index, path, command) in [
            (0, good.clone(), "r:299:march:u0:12:17"),
            (0, good.clone(), "r:300:attack_march:u0:12:17"),
            (0, good.clone(), "r:300:march:u0:13:17"),
            (0, good.clone(), "r:300:march:old:12:17"),
            (1, good, "r:300:march:u1:12:17"),
            (0, vec![head], "r:300:march:u0:12:17"),
            (0, vec![head, head], "r:300:march:u0:12:17"),
            (0, vec![head, t.w.units[0].pos], "r:300:march:u0:12:17"),
            (0, vec![head, Cell(512, 18)], "r:300:march:u0:12:17"),
            (
                0,
                (12..19).map(|x| Cell(x, 17)).collect(),
                "r:300:march:u0:12:17",
            ),
            (0, vec![Cell(9, 22), next], "r:300:march:u0:12:17"),
        ] {
            let mut p = Candidates::default();
            p.propose(t.ids.id(t.w.units[index]), head, false, path);
            let mut r = [command.to_owned()];
            assert!(p.apply(t, &mut r).is_empty(), "{command} became {r:?}");
            assert_eq!(r, [command]);
        }
    });
}

#[test]
fn a_later_lower_priority_plan_cannot_replace_a_winners_identical_first_leg() {
    with_map(&convoy(1), &[], |t| {
        let u = t.w.units[0];
        let id = t.ids.id(u);
        let head = Cell(12, 17);
        let mut p = Candidates::default();
        let path = vec![Cell(19, 17), Cell(19, 22)];
        // The winning direct command is clipped to eight cells. Its
        // itinerary may legitimately extend it along the same straight ray.
        let limited = Cell(16, 17);
        p.propose(id, limited, false, path.clone());
        p.propose(id, limited, false, vec![Cell(18, 17), Cell(18, 15)]);
        let mut r = resolve(
            t.w,
            vec![
                (90, Intent::Route(u, limited, false)),
                (30, Intent::Route(u, head, false)),
            ],
        );
        assert_eq!(p.apply(t, &mut r)[&id], path);
    });
}
