use super::*;

const POST: Cell = Cell(30, 19);

fn positions(cells: &[Cell]) -> Value {
    let mut v = base();
    v["units"] = json!(
        cells
            .iter()
            .enumerate()
            .map(|(i, p)| unit(i + 1, "E2", p.0, p.1))
            .collect::<Vec<_>>()
    );
    v
}

fn arrange(t: &Turn, role: Role, lane: usize) -> Activity {
    let mut a = Activity::default();
    let mut c = Commander::default();
    let members = Member::ground(t, &a).collect::<Vec<_>>();
    for (i, m) in members.iter().enumerate() {
        a.assignments
            .insert(m.id, Assignment::new(role, POST, i, lane));
        c.stable.insert(m.id, (role, lane, POST, 4500));
    }
    formation::place(&mut c, t, &members, &mut a.assignments, TARGET);
    a
}

#[test]
fn quiet_ranks_accept_translation_and_exchange_across_the_row_boundary() {
    for dx in [-2, 0, 2] {
        let mut cells = (0..12)
            .map(|i| Cell(30 + dx - 2 * (i / 6), 14 + 2 * (i % 6)))
            .collect::<Vec<_>>();
        cells.swap(10, 11);
        with_map(&positions(&cells), &[], |t| {
            let a = arrange(t, Role::Guard, 0);
            assert_eq!(a.assignments.len(), 12);
            let mut plan = vec![];
            Commander::default().march(t, &a, &mut Default::default(), &mut plan);
            assert!(plan.is_empty(), "translation {dx} sent {}", plan.len());
        });
    }
}

#[test]
fn quiet_ranks_recall_only_the_straggler() {
    let mut cells = (0..7).map(|i| Cell(29, 13 + 2 * i)).collect::<Vec<_>>();
    cells.push(Cell(14, 19));
    with_map(&positions(&cells), &[], |t| {
        let a = arrange(t, Role::Rally, 0);
        for (&id, job) in &a.assignments {
            let u = t.ids.get(id).unwrap();
            if u.pos.0 == 14 {
                assert!(job.station.unwrap().d(POST) <= 25);
            } else {
                assert_eq!(job.station, Some(u.pos));
            }
        }
    });
}

#[test]
fn lane_posts_do_not_rotate_on_a_clock() {
    let mut c = Commander::default();
    c.network.lanes.push(crate::navigation::corridors::Lane {
        entry: None,
        cells: (HOME.0..=TARGET.0).map(|x| Cell(x, HOME.1)).collect(),
        length: 860,
        bridges: 0,
    });
    for frame in [4800, 5040, 5328] {
        let mut v = base();
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        with_map(&v, &[], |t| {
            let posts = c.posts(t, &Activity::default(), TARGET, HOME, 1);
            assert_eq!(posts[0].guard, Cell(18, 19), "frame {frame}");
            assert_eq!(posts[0].blockade, Cell(76, 19), "frame {frame}");
        });
    }
}

#[test]
fn guards_hold_across_old_patrol_periods_and_release_after_support() {
    let mut v = positions(&(0..12).map(|i| Cell(12, 14 + i)).collect::<Vec<_>>());
    let hubs = [HOME, Cell(35, 19)].map(|pos| response::Hub {
        pos,
        value: 1000,
        support: 0,
        count: 1,
    });
    let mut c = Commander::default();
    for (frame, rear_alarm, bridgehead, expected) in [
        (4800, None, None, HOME),
        (5200, None, None, HOME),
        (6000, None, None, HOME),
        (7200, None, None, HOME),
        (7216, Some(POST), None, POST),
        (7232, None, None, HOME),
        (7248, None, Some(hubs[1].pos), hubs[1].pos),
        (7264, None, None, HOME),
    ] {
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        with_map(&v, &[], |t| {
            let mut a = Activity {
                rear_alarm,
                bridgehead,
                ..Default::default()
            };
            let members = Member::ground(t, &a).collect();
            c.deploy_columns(t, &mut a, members, TARGET, &hubs, HOME);
            assert_eq!(a.assignments.len(), 12, "frame {frame}");
            for (&id, job) in &a.assignments {
                assert_eq!(job.goal, expected, "frame {frame}, {id:?}");
            }
        });
    }
}

#[test]
fn quiet_ranks_spread_a_stack_gradually_without_pulling_a_shooter() {
    let mut v = positions(&[POST; 10]);
    v["units"][1]["targetInRange"] = json!(true);
    with_map(&v, &[], |t| {
        let a = arrange(t, Role::Cover, 0);
        assert_eq!(a.assignments[&t.ids.id(t.w.units[1])].station, Some(POST));
        assert_eq!(
            a.assignments
                .values()
                .filter(|job| job.station != Some(POST))
                .count(),
            1
        );
    });
}

#[test]
fn quiet_ranks_leave_threats_escorts_and_control_points_to_normal_placement() {
    for (lane, alarm) in [
        (0, true),
        (expedition::ESCORT, false),
        (expedition::CONTROL, false),
    ] {
        let mut v = positions(&[POST; 6]);
        if alarm {
            v["enemies"] = json!([enemy(1, 34, 19)]);
        }
        with_map(&v, &[], |t| {
            let a = arrange(t, Role::Guard, lane);
            let cells = a
                .assignments
                .values()
                .filter_map(|o| o.station)
                .collect::<BTreeSet<_>>();
            assert_eq!(cells.len(), 6, "lane={lane} alarm={alarm}");
        });
    }
}

#[test]
fn quiet_ranks_never_settle_in_an_exit() {
    let mut v = positions(&[Cell(30, 20), Cell(30, 14), Cell(30, 24)]);
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"factory","type":"NAWEAP","category":"building","x":30,"y":17
    }));
    with_map(&v, &[], |t| {
        let a = arrange(t, Role::Rally, 0);
        let p = a.assignments[&t.ids.id(t.w.units[0])].station.unwrap();
        let (dx, dy) = t.book.profile(t.w.bases[1]).footprint;
        assert!(
            !((29..=30 + dx).contains(&p.0) && (17..20 + dy).contains(&p.1)),
            "{p:?}"
        );
    });
}
