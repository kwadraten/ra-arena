use super::*;

fn formation_view(xs: &[i32]) -> Value {
    let mut v = troops(xs.len());
    for (u, &x) in v["units"].as_array_mut().unwrap().iter_mut().zip(xs) {
        u["x"] = json!(x);
        u["y"] = json!(19);
        u["moving"] = json!(true);
        u["capabilities"] = json!(["march", "attack_march", "stop"]);
    }
    v
}

fn army(t: &Turn) -> (Commander, Activity) {
    let mut c = Commander::default();
    let mut a = Activity::default();
    for &u in &t.w.units {
        let id = t.ids.id(u);
        let job = Assignment::new(Role::Advance, TARGET, 0, 0);
        a.assignments.insert(id, job);
        c.routes.insert(
            id,
            Route {
                mission: job,
                next: Some(TARGET),
                sent: 4608,
                progress: 4784,
                closest: u.pos.d(TARGET),
            },
        );
    }
    (c, a)
}

#[test]
fn a_loaded_fortress_in_motion_keeps_an_escort_but_a_straggler_does_not() {
    let book = compile(
        "[VehicleTypes]\n4=BFRT\n[BFRT]\nSpeed=4\nStrength=600\nArmor=heavy\nOmniCrusher=yes\nOpenTopped=yes\nPassengers=5\nPrimary=Gun\n[APOC]\nSpeed=8",
    );
    for (case, expected) in [
        ("near", 3),
        ("waiting", 0),
        ("damaged", 0),
        ("no progress", 0),
        ("empty", 0),
        ("stuck", 0),
        ("detour", 0),
        ("separate", 0),
        ("far", 0),
        ("under fire", 2),
    ] {
        let mut v = formation_view(&[70, 69, 68, 58]);
        v["units"][0]["targetInRange"] = json!(case == "under fire");
        let car = &mut v["units"][3];
        car["type"] = json!("BFRT");
        car["moving"] = json!(case != "waiting");
        car["occupants"] = json!(if case == "empty" { 0 } else { 3 });
        if case == "damaged" {
            car["health"] = json!(45);
        }
        if case == "far" {
            car["y"] = json!(34);
        }
        let w = World::read(&v).unwrap();
        let map = Geography::default();
        let ids = Registry::default().advance(&w, &book);
        let intel = Intel::read(&w, &book, Default::default());
        let t = Turn {
            w: &w,
            map: &map,
            ids: &ids,
            book: &book,
            intel: &intel,
            policy: Default::default(),
        };
        let (mut c, mut a) = army(&t);
        let id = t.ids.id(w.units[3]);
        let r = c.routes.get_mut(&id).unwrap();
        match case {
            "no progress" => r.sent = r.progress,
            "stuck" => r.progress = 4704,
            "detour" => r.next = Some(Cell(50, 19)),
            "separate" => a.assignments.get_mut(&id).unwrap().group = Some(2),
            _ => (),
        }
        let mut plan = Vec::new();
        c.march(&t, &a, &mut Default::default(), &mut plan);
        let orders = resolve(t.w, plan);
        assert_eq!(
            orders.iter().filter(|s| s.contains(":stop:")).count(),
            expected,
            "{case} {orders:?}"
        );
        assert!(!orders.iter().any(|s| s.contains(":stop:u3")));
    }
}

#[test]
fn a_stalled_outlier_or_an_independent_wing_cannot_freeze_the_front() {
    for (case, positions, expected) in [
        ("one behind", [70, 69, 68, 46], 0),
        ("pair behind", [70, 69, 48, 46], 2),
        ("split", [70, 69, 48, 46], 0),
        ("stuck", [70, 69, 48, 46], 0),
        ("in range", [70, 69, 48, 46], 1),
    ] {
        let mut v = formation_view(&positions);
        v["units"][0]["targetInRange"] = json!(case == "in range");
        with_map(&v, &[], |t| {
            let (mut c, mut a) = army(t);
            for &u in &t.w.units[2..] {
                let id = t.ids.id(u);
                if case == "split" {
                    a.assignments.get_mut(&id).unwrap().group = Some(2);
                }
                if case == "stuck" {
                    c.routes.get_mut(&id).unwrap().progress = 4640;
                }
            }
            let mut plan = vec![];
            c.march(t, &a, &mut Default::default(), &mut plan);
            let orders = resolve(t.w, plan);
            assert_eq!(
                orders.iter().filter(|s| s.contains(":stop:")).count(),
                expected,
                "{case} {orders:?}"
            );
        });
    }
}

#[test]
fn a_pause_needs_our_own_dispatch_and_must_end_when_the_lane_changes() {
    let v = formation_view(&[70, 69, 48, 46]);
    with_map(&v, &[], |t| {
        let (mut c, mut a) = army(t);
        let mut plan = vec![];
        c.march(t, &a, &mut Default::default(), &mut plan);
        let orders = crate::execute::dispatched(t, &resolve(t.w, plan));
        let id = t.ids.id(t.w.units[0]);
        let other = t.ids.id(t.w.units[1]);
        assert_eq!(orders[&id], crate::execute::Issued::Stop);
        assert!(c.paced.is_empty());
        a.authors.insert(other, "combat");
        c.submitted(t, &a, &orders);
        assert!(c.paced.contains_key(&id) && !c.paced.contains_key(&other));
        assert!(!c.routes.contains_key(&id));
        for (lane, hold) in [(0, true), (1, false)] {
            a.assignments.get_mut(&id).unwrap().lane = lane;
            let mut out = vec![];
            c.march(t, &a, &mut Default::default(), &mut out);
            let sent = crate::execute::dispatched(t, &resolve(t.w, out));
            assert_eq!(sent.contains_key(&id), !hold, "lane={lane} {sent:?}");
        }
    });
}

#[test]
fn a_distant_garrison_cannot_keep_pulling_a_rally_back_from_its_stage() {
    // The same two vehicles lose an engagement against five, but they
    // have no orders to go fight at the other side of the map.
    const STAGE: Cell = Cell(18, 19);
    let mut commander = Commander::default();
    for (i, (case, x, stay)) in [
        ("distant", 60, true),
        ("inbound", 60, false),
        ("masked", 60, false),
        ("shared", 60, true),
        ("stale", 60, true),
        ("paused", 60, false),
        ("turned", 60, true),
        ("near", 46, false),
        ("warning", 60, false),
        ("alarm", 60, false),
        ("clear", 60, true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut v = formation_view(&[28, 29]);
        v["frame"] = json!(4800 + i * 16);
        v["tick"] = json!(300 + i);
        v["enemies"] = json!(
            (0..5)
                .map(|j| enemy(j, x + j as i32, 19))
                .collect::<Vec<_>>()
        );
        if case == "masked" {
            // Nearer to the yard, stationary and still outside the battle.
            v["enemies"].as_array_mut().unwrap().push(enemy(5, 57, 19));
        }
        with_map(&v, &[], |source| {
            let mut intel = Intel::read(source.w, source.book, source.policy);
            intel.directive = source.intel.directive.clone();
            let op = &mut intel.directive.operation;
            op.tank = Some(source.book.profile(source.w.units[0]));
            op.goal = Some(TARGET);
            op.staging = Some(STAGE);
            op.required = 6;
            op.pause = case == "paused";
            op.available = 2;
            op.allocation.now.primary = 2;
            let head = Cell(x, 19);
            let mut contact = crate::memory::Contact::house("APOC", head);
            contact.owner = if case == "shared" { "P3" } else { "P2" }.into();
            contact.fixed = false;
            contact.seen = source.w.frame - if case == "stale" { 16 } else { 0 };
            contact.previous = match case {
                "inbound" | "masked" | "shared" | "stale" => Some(Cell(x + 1, 19)),
                "turned" => Some(Cell(x - 1, 19)),
                _ => None,
            };
            intel.knowledge.contacts.push(contact);
            let t = Turn {
                intel: &intel,
                ..*source
            };
            let mut a = Activity::default();
            let m = Member::ground(&t, &a).collect::<Vec<_>>();
            assert_eq!(m.len(), 2, "{case}");
            assert!(!wings::lanchester_can_win(&t, &m, head, 24), "{case}");
            commander.stats.threats = usize::from(case == "warning");
            a.rear_alarm = (case == "alarm").then_some(HOME);
            commander.expedition(&t, &mut a, m, &[], HOME);
            assert_eq!(a.assignments.len(), 2, "{case}");
            for o in a.assignments.values() {
                assert!(o.awaiting_main(), "{case} {o:?}");
                assert_eq!(o.goal == STAGE, stay, "{case} {o:?}");
            }
        });
    }
}
