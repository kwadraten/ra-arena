use super::*;
use crate::{
    fronts::tests::{base, unit},
    geography::Geography,
    memory::{Probe, Question},
    options::Options,
    production::Production,
    rules::tests::compile,
    strategic::Intel,
    tracking::Registry,
};

fn rear() -> Value {
    let mut v = base();
    v["buildings"] = json!([
        {"id":"yard","type":"NACNST","category":"building","x":5,"y":19,"health":100},
        {"id":"factory","type":"NAWEAP","category":"building","x":9,"y":18,"health":100},
        {"id":"barracks","type":"NAHAND","category":"building","x":6,"y":24,"health":100}
    ]);
    v["units"] = json!([unit(0, "HTNK", 15, 20), unit(1, "HTNK", 17, 23)]);
    v["actions"] = json!([
        {"id":"train","kind":"produce","category":"infantry","type":"DOG"},
        {"id":"fast","kind":"produce","category":"vehicle","type":"DRON"}
    ]);
    v
}

fn view(v: &Value, flags: &[&str], gap: Option<Question>, check: impl FnOnce(&Turn)) {
    let book = compile(
        "[VehicleTypes]\n4=HTNK\n[InfantryTypes]\n4=DOG\n5=E2\n[BuildingTypes]\n3=NACNST\n4=NAWEAP\n5=NAHAND\n[NACNST]\nConstructionYard=yes\n[NAWEAP]\nFactory=UnitType\nStrength=1000\n[NAHAND]\nFactory=InfantryType\n[HTNK]\nCost=900\nArmor=heavy\nStrength=400\nSpeed=6\nPrimary=Gun\n[DRON]\nSpeed=10\nSight=4\nCost=500\n[DOG]\nSpeed=8\nSight=9\nCost=200\nDetectDisguise=yes\n[E2]\nCost=100\nSpeed=4\nPrimary=Gun",
    );
    let w = World::read(v).unwrap();
    let mut g = Geography::default();
    g.update(&w);
    let ids = Registry::default().advance(&w, &book);
    let policy = Options::parse(flags.iter().map(std::ffi::OsString::from))
        .unwrap()
        .policy;
    let mut intel = Intel::read(&w, &book, policy);
    intel.directive = Default::default();
    if let Some(question) = gap {
        intel.knowledge.probes.push(Probe {
            at: Cell(74, 30),
            priority: 30,
            question,
        });
    } else {
        g.atlas.opposite = Some(Cell(84, 30));
    }
    check(&Turn {
        w: &w,
        map: &g,
        ids: &ids,
        book: &book,
        intel: &intel,
        policy,
    });
}

fn offer(t: &Turn, a: &Activity) -> Option<(u8, String)> {
    request(t, a, &Production::default(), false).map(|q| q.bid)
}

#[test]
fn a_held_detector_and_a_wounded_dog_leave_one_vacancy_not_two() {
    let mut v = rear();
    v["units"] = json!([unit(0, "DOG", 10, 19), unit(1, "DOG", 11, 18)]);
    for (health, expected) in [(25, true), (30, true), (31, false)] {
        v["units"][1]["health"] = json!(health);
        view(&v, &[], None, |t| {
            assert_eq!(demand(t), 1);
            let mut a = Activity::default();
            let post = t.ids.id(t.w.units[0]);
            a.occupied.insert(post);
            assert_eq!(
                offer(t, &a),
                expected.then(|| (217, "DOG".to_owned())),
                "hp {health}"
            );
            assert!(a.occupied.remove(&post));
            assert!(offer(t, &a).is_none(), "post released, hp {health}");
        });
    }
    for (case, field, value) in [
        ("immobile", "capabilities", json!(["guard"])),
        ("in repair", "mode", json!("repair")),
    ] {
        let mut damaged = v.clone();
        damaged["units"][1][field] = value;
        view(&damaged, &[], None, |t| {
            let mut a = Activity::default();
            a.occupied.insert(t.ids.id(t.w.units[0]));
            assert_eq!(offer(t, &a), Some((217, "DOG".to_owned())), "{case}");
        });
    }
}

#[test]
fn an_economic_probe_buys_only_a_spare_and_respects_the_patrol() {
    for question in [
        Question::Economy,
        Question::Production,
        Question::Technology,
        Question::AirDefence,
        Question::Landing,
        Question::Approach,
    ] {
        view(&rear(), &[], Some(question), |t| {
            assert_eq!(demand(t), 0);
            let a = Activity::default();
            let buy = matches!(
                question,
                Question::Economy
                    | Question::Production
                    | Question::Technology
                    | Question::AirDefence
            );
            assert_eq!(
                offer(t, &a),
                buy.then(|| (217, "DOG".to_owned())),
                "{question:?}"
            );
            assert!(request(t, &a, &Production::default(), true).is_none());
        });
    }
    let mut v = rear();
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(unit(2, "DOG", 9, 22));
    view(&v, &[], Some(Question::Economy), |t| {
        let id = t.ids.id(t.w.units[2]);
        let mut a = Activity::default();
        assert!(offer(t, &a).is_none());
        a.assignments
            .insert(id, Assignment::new(Role::Patrol, t.w.home, 0, 0));
        assert_eq!(offer(t, &a), Some((217, "DOG".to_owned())));
        assert_eq!(a.assignments[&id].role, Role::Patrol);
        a.assignments.clear();
        assert!(offer(t, &a).is_none());
        let ready = Member::ground(t, &a).collect::<Vec<_>>();
        Commander::default().scout(t, &ready, &mut a);
        assert_eq!(a.assignments[&id].role, Role::Scout);
        assert_eq!(a.assignments.len(), 1);
    });
}

#[test]
fn a_second_field_scout_needs_two_reachable_directions_and_leaves_the_column_intact() {
    let mut v = rear();
    for n in 1..=2 {
        v["units"]
            .as_array_mut()
            .unwrap()
            .push(unit(n + 1, "DOG", 9 + n as i32, 22));
        view(&v, &[], Some(Question::Economy), |parent| {
            for (other, split) in [(Cell(96, 32), false), (Cell(14, 90), true)] {
                let mut intel = Intel::read(parent.w, parent.book, parent.policy);
                intel.directive = Default::default();
                intel.knowledge.probes = parent.intel.knowledge.probes.clone();
                intel.knowledge.probes.push(Probe {
                    question: Question::Technology,
                    at: other,
                    priority: 25,
                });
                let t = Turn {
                    intel: &intel,
                    ..*parent
                };
                let mut a = Activity::default();
                assert_eq!(offer(&t, &a).is_some(), split && n == 1, "{other:?} {n}");
                assert!(request(&t, &a, &Production::default(), true).is_none());
                let members = Member::ground(&t, &a).collect::<Vec<_>>();
                Commander::default().scout(&t, &members, &mut a);
                assert_eq!(a.assignments.len(), if split { n } else { 1 });
                for u in &parent.w.units {
                    if let Some(job) = a.assignments.get(&parent.ids.id(*u)) {
                        assert_eq!(u.code, "DOG");
                        assert_eq!(job.role, Role::Scout);
                    }
                }
            }
        });
    }
}

#[test]
fn a_probe_alone_never_uses_the_opening_or_emergency_budget() {
    for flag in ["scouting", "pickets", "defogger"] {
        view(&rear(), &["--ablate", flag], Some(Question::Economy), |t| {
            assert!(offer(t, &Activity::default()).is_none(), "{flag}");
        });
    }
    for case in [
        "one tank",
        "lost factory",
        "no cheap offer",
        "broke",
        "busy",
        "unsafe vantage",
        "three dogs",
        "no barracks",
    ] {
        let mut v = rear();
        match case {
            "one tank" => v["units"].as_array_mut().unwrap().truncate(1),
            "lost factory" => v["buildings"][1]["health"] = json!(0),
            "no barracks" => v["buildings"].as_array_mut().unwrap().truncate(2),
            "no cheap offer" => {
                v["actions"].as_array_mut().unwrap().remove(0);
            }
            "broke" => v["economy"]["credits"] = json!(599),
            "busy" => {
                v["production"] = json!([{"type":"E2","category":"infantry","state":"queued"}])
            }
            "unsafe vantage" => {
                v["enemies"] = json!([{"id":"threat","type":"HTNK","owner":"P2","category":"vehicle","health":100,"x":67,"y":30}]);
            }
            "three dogs" => {
                for i in 2..5 {
                    let mut dog = unit(i, "DOG", 8 + i as i32, 25);
                    dog["health"] = json!(20);
                    v["units"].as_array_mut().unwrap().push(dog);
                }
            }
            _ => unreachable!(),
        }
        view(&v, &[], Some(Question::Economy), |t| {
            assert!(offer(t, &Activity::default()).is_none(), "{case}");
        });
    }
}

#[test]
fn production_for_the_main_column_does_not_promise_a_spare_observer() {
    let mut v = rear();
    v["production"] =
        json!([{"type":"HTNK","category":"vehicle","state":"building","progress":40}]);
    view(&v, &[], Some(Question::Technology), |t| {
        assert_eq!(
            offer(t, &Activity::default()),
            Some((217, "DOG".to_owned()))
        );
        let mut a = Activity::default();
        a.retiring.insert(Cell(9, 18));
        assert!(offer(t, &a).is_none());
        a.retiring.clear();
        a.rear_alarm = Some(t.w.home);
        assert!(offer(t, &a).is_none());
    });
    v["production"] = json!([]);
    v["units"] = json!([]);
    view(&v, &[], None, |t| {
        assert_eq!(
            offer(t, &Activity::default()),
            Some((236, "DRON".to_owned()))
        );
    });
}

#[test]
fn scout_cooldown_starts_on_queue_acceptance_and_survives_completion() {
    let mut v = rear();
    let mut p = Production::default();
    for (frame, submitted, active, accepted, available) in [
        (4800, true, false, None, true),
        (4816, false, false, None, false),
        (4832, true, false, None, true),
        (4848, false, true, Some(4848), false),
        (4864, false, true, Some(4848), false),
        (4880, false, false, Some(4848), false),
        (4896, false, false, Some(4848), false),
        (6000, false, false, Some(4848), true),
        (4800, false, false, None, true),
    ] {
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        v["units"].as_array_mut().unwrap().truncate(2);
        if frame == 4880 {
            v["units"]
                .as_array_mut()
                .unwrap()
                .push(unit(2, "DOG", 10, 24));
        }
        v["production"] = if frame == 4864 {
            json!([{"type":"DOG","category":"infantry","progress":100,"state":"ready"}])
        } else if active {
            json!([{"type":"DOG","category":"infantry","progress":40,"state":"active"}])
        } else {
            json!([])
        };
        view(&v, &[], Some(Question::Production), |t| {
            p.observe(t);
            if frame == 4880 {
                assert_eq!(p.receipt("DOG", 4832), Some(true));
            }
            assert_eq!(
                p.last_accepted("infantry", "DOG"),
                accepted,
                "frame {frame}"
            );
            assert_eq!(p.last_accepted("vehicle", "DOG"), None);
            assert_eq!(
                request(t, &Activity::default(), &p, false).is_some(),
                available,
                "frame {frame}"
            );
            if submitted {
                p.submitted(t, &["train".to_owned()]);
            }
        });
    }
}
