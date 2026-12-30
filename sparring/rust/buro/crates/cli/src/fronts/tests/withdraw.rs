use super::*;
fn marks(t: &Turn) -> Activity {
    let mut a = Activity::default();
    for (i, &u) in t.w.units.iter().enumerate() {
        let mut job = Assignment::new(Role::Blockade, TARGET, i, 0);
        job.group = Some(13);
        a.assignments.insert(t.ids.id(u), job);
    }
    a
}
fn apply(c: &mut Commander, t: &Turn, a: &mut Activity) {
    let all =
        t.w.units
            .iter()
            .map(|&u| Member {
                id: t.ids.id(u),
                s: t.book.profile(u),
                u,
            })
            .collect::<Vec<_>>();
    c.retreat.apply(t, &all, a, &c.hard_trade);
}

#[test]
fn a_guard_needs_its_accepted_step_and_a_live_replacement_next_turn() {
    use crate::execute::{Dispatch, Issued};
    for case in [
        "back",
        "no budget",
        "no path",
        "other move",
        "attack march",
        "backup lost",
        "new yard alarm",
        "expired",
        "disabled",
    ] {
        let mut c = Commander::default();
        let mut v = troops(3);
        v["buildings"] = json!([
            {"id":"yard","category":"building","type":"NACNST","x":40,"y":19,"health":100},
            {"id":"east","category":"building","type":"NAWEAP","x":34,"y":18,"health":100,"underConstruction":false,"online":true},
            {"id":"west","category":"building","type":"NAWEAP","x":7,"y":20,"health":100,"underConstruction":false,"online":true}
        ]);
        let flags: &[&str] = if case == "disabled" {
            &["--ablate", "post-fallback"]
        } else {
            &[]
        };
        with_map(&v, flags, |t| {
            let mut a = marks(t);
            let mut sent = Dispatch::new();
            a.breaks.insert(13, Cell(22, 18));
            for (&id, o) in &a.assignments {
                assert_eq!(o.group, Some(13));
                a.breaking_goals.insert(id, Cell(22, 18));
                a.breaking.insert(id);
                let step = Cell(12, 18);
                a.guard_steps
                    .insert(id, (case != "no path").then_some(step));
                if case != "no budget" {
                    sent.insert(
                        id,
                        match case {
                            "other move" => Issued::Move(Cell(13, 17)),
                            "attack march" => Issued::March(step, true),
                            "no path" => Issued::Stop,
                            _ => Issued::March(step, false),
                        },
                    );
                }
            }
            c.retreat.submitted(t, &a, &sent);
        });
        v["frame"] = json!(if case == "expired" { 4880 } else { 4816 });
        v["enemies"] = json!([enemy(0, 4, 20)]);
        if case == "backup lost" {
            v["buildings"][1]["online"] = json!(false);
        }
        if case == "new yard alarm" {
            v["buildings"][0]["x"] = json!(6);
        }
        with_map(&v, flags, |t| {
            let mut a = marks(t);
            apply(&mut c, t, &mut a);
            let expected = match case {
                "back" => Role::Withdraw,
                "backup lost" | "new yard alarm" | "expired" | "disabled" => Role::Intercept,
                _ => Role::Blockade,
            };
            assert!(
                a.assignments.values().all(|o| o.role == expected),
                "{case} {:?}",
                a.assignments
            );
        });
    }
}
#[test]
fn short_loss_of_vision_keeps_retreat_until_assembled_or_relieved() {
    for reinforcement in [false, true] {
        let mut c = Commander::default();
        let mut v = troops(4);
        with_map(&v, &[], |t| {
            let mut a = marks(t);
            a.breaks.insert(13, Cell(8, 17));
            a.occupied.extend(a.assignments.keys());
            a.breaking.extend(a.assignments.keys());
            c.retreat.observe(t, &a);
        });
        for dt in [16, 64, 80, 144, 160] {
            v["frame"] = json!(4800 + dt);
            if reinforcement && dt == 64 {
                v["units"]
                    .as_array_mut()
                    .unwrap()
                    .push(unit(4, "APOC", 13, 19));
            }
            with_map(&v, &[], |t| {
                let mut a = marks(t);
                for job in a.assignments.values_mut() {
                    job.group = Some(44);
                }
                apply(&mut c, t, &mut a);
                let must = dt < if reinforcement { 80 } else { 160 };
                assert_eq!(
                    a.assignments
                        .values()
                        .filter(|o| o.role == Role::Withdraw)
                        .count(),
                    if must { 4 } else { 0 },
                    "{dt} {reinforcement}"
                );
            });
        }
    }
}
#[test]
fn follow_local_survivors_not_a_fresh_distant_group_or_busy_unit() {
    let mut c = Commander::default();
    let mut v = troops(4);
    with_map(&v, &[], |t| {
        let mut a = marks(t);
        a.breaks.insert(13, Cell(6, 17));
        c.retreat.observe(t, &a);
    });
    v["frame"] = json!(4816);
    v["units"][0] = unit(0, "APOC", 80, 19);
    with_map(&v, &[], |t| {
        let mut a = marks(t);
        let remote = t.ids.id(t.w.units[0]);
        let busy = t.ids.id(t.w.units[1]);
        a.occupied.insert(busy);
        apply(&mut c, t, &mut a);
        assert_ne!(a.assignments[&busy].role, Role::Withdraw);
        assert_ne!(a.assignments[&remote].role, Role::Withdraw);
        assert_eq!(
            a.assignments
                .values()
                .filter(|o| o.role == Role::Withdraw)
                .count(),
            2
        );
    });
}
#[test]
fn skipped_observations_and_ablation_release_breakoff() {
    for flags in [&[][..], &["--ablate", "disengage"][..]] {
        let mut c = Commander::default();
        for dt in [0, 16, 256] {
            let mut v = troops(3);
            v["frame"] = json!(4800 + dt);
            with_map(&v, flags, |t| {
                let mut a = marks(t);
                apply(&mut c, t, &mut a);
                assert_eq!(
                    a.assignments.values().any(|o| o.role == Role::Withdraw),
                    flags.is_empty() && dt == 16
                );
                if dt == 0 {
                    a.breaks.insert(13, Cell(6, 17));
                    c.retreat.observe(t, &a);
                }
            });
        }
    }
}

#[test]
fn a_single_break_does_not_redirect_every_actor_assigned_the_same_number() {
    let mut c = Commander::default();
    let mut v = troops(4);
    with_map(&v, &[], |t| {
        let mut a = marks(t);
        a.breaks.insert(13, Cell(40, 19));
        a.breaking.insert(t.ids.id(t.w.units[0]));
        c.retreat.observe(t, &a);
    });
    v["frame"] = json!(4816);
    with_map(&v, &[], |t| {
        let mut a = marks(t);
        apply(&mut c, t, &mut a);
        assert_eq!(
            a.assignments
                .values()
                .filter(|o| o.role == Role::Withdraw)
                .count(),
            1
        );
    });
}

#[test]
fn a_live_yard_threat_preempts_even_a_previous_rally() {
    for x in [10, 31] {
        let mut c = Commander::default();
        let mut v = troops(3);
        with_map(&v, &[], |t| {
            let mut a = marks(t);
            a.breaks.insert(13, Cell(40, 19));
            c.retreat.observe(t, &a);
        });
        v["frame"] = json!(4816);
        v["enemies"] = json!([enemy(0, x, 19)]);
        with_map(&v, &[], |t| {
            let mut a = marks(t);
            for job in a.assignments.values_mut() {
                job.role = Role::Rally;
            }
            apply(&mut c, t, &mut a);
            let expected = if x == 10 {
                Role::Intercept
            } else {
                Role::Withdraw
            };
            assert!(
                a.assignments.values().all(|o| o.role == expected),
                "{x} {:?}",
                a.assignments
            );
            assert_eq!(a.events.contains(&"column_protect_site"), x == 10);
        });
    }
}

#[test]
fn the_wounded_resume_after_a_short_preservation_lease_only() {
    for (length, resume) in [(2, true), (6, false)] {
        let mut c = Commander::default();
        let mut v = troops(1);
        v["units"][0]["health"] = json!(15);
        with_map(&v, &[], |t| {
            let mut a = marks(t);
            a.breaks.insert(13, Cell(28, 19));
            c.retreat.observe(t, &a);
        });
        for i in 1..=length + 1 {
            v["frame"] = json!(4800 + i * 16);
            with_map(&v, &[], |t| {
                let mut a = marks(t);
                let id = t.ids.id(t.w.units[0]);
                if i <= length {
                    a.assignments.remove(&id);
                    a.occupied.insert(id);
                    if i == 1 {
                        a.events.push("preserve_claim");
                    }
                }
                apply(&mut c, t, &mut a);
                if i <= length {
                    assert!(!a.assignments.contains_key(&id));
                } else {
                    assert_eq!(a.assignments[&id].role == Role::Withdraw, resume);
                    assert_eq!(a.events.contains(&"column_resumed"), resume);
                }
            });
        }
    }
}

#[test]
fn shield_wounded_after_regroup_without_drawing_them_into_a_remote_fight() {
    let mut v = troops(4);
    v["buildings"][0]["x"] = json!(24);
    for i in 0..4 {
        v["units"][i]["x"] = json!(29 + i);
        v["units"][i]["health"] = json!(if i < 2 { 10 } else { 100 });
    }
    v["enemies"] = json!([enemy(0, 43, 19)]);
    let mut c = Commander::default();
    with_map(&v, &[], |t| {
        let mut a = Activity::default();
        c.plan(t, &mut a);
        let x = a.assignments[&t.ids.id(t.w.units[0])];
        let y = a.assignments[&t.ids.id(t.w.units[1])];
        assert!(x.role == Role::Withdraw && y.role == Role::Withdraw);
        assert!(x.goal.0 < 24 && y.goal.0 < 24 && x.goal != y.goal);
        assert!(x.group.is_none() && y.group.is_none());
        let mut out = Vec::new();
        c.march(t, &a, &mut Default::default(), &mut out);
        assert!(
            !resolve(t.w, out)
                .iter()
                .any(|s| s.contains("attack_march:u0:"))
        );
    });
    v["frame"] = json!(4816);
    v["enemies"] = json!([enemy(0, 29, 19)]);
    with_map(&v, &[], |t| {
        let mut a = Activity::default();
        c.plan(t, &mut a);
        let u = t.w.units[0];
        let o = a.assignments[&t.ids.id(u)];
        assert_eq!(o.role, Role::Intercept);
        assert_eq!(o.station, Some(u.pos));
        assert!(o.focus.is_some() && a.events.contains(&"column_rear_shot"));
    });
    v["frame"] = json!(4832);
    v["enemies"] = json!([]);
    v["units"][0]["health"] = json!(85);
    with_map(&v, &[], |t| {
        let mut a = Activity::default();
        c.plan(t, &mut a);
        assert_ne!(a.assignments[&t.ids.id(t.w.units[0])].role, Role::Withdraw);
        assert_eq!(a.assignments[&t.ids.id(t.w.units[1])].role, Role::Withdraw);
    });
}

#[test]
fn rear_position_leaves_repair_orders_and_disengage_control_untouched() {
    let mut v = troops(2);
    v["buildings"].as_array_mut().unwrap().push(
        json!({"id":"depot","type":"NADEPT","category":"building","x":13,"y":25,"health":100}),
    );
    v["units"][0]["health"] = json!(15);
    v["units"][1]["health"] = json!(20);
    for flags in [
        &[][..],
        &["--ablate", "campaign-search"][..],
        &["--ablate", "wounded-rear"][..],
        &["--ablate", "disengage"][..],
    ] {
        with_map(&v, flags, |t| {
            let mut a = Activity::default();
            let busy = t.ids.id(t.w.units[1]);
            a.occupied.insert(busy);
            Commander::default().plan(t, &mut a);
            assert!(!a.assignments.contains_key(&busy));
            assert_eq!(a.events.contains(&"column_service_rear"), flags.is_empty());
            if flags.is_empty() {
                let free = a.assignments[&t.ids.id(t.w.units[0])];
                assert_eq!(free.role, Role::Withdraw);
                assert!((16..=32).contains(&free.goal.d(Cell(13, 25))));
            }
        })
    }
}

#[test]
fn front_group_changes_and_partial_reclaims_cannot_drop_explicit_participants() {
    let mut c = Commander::default();
    let mut v = troops(4);
    with_map(&v, &[], |t| {
        let mut a = marks(t);
        // Three active members share a local first leg, though their
        // tactical labels no longer agree. A fourth shares only a label.
        for i in 0..3 {
            let id = t.ids.id(t.w.units[i]);
            a.assignments.get_mut(&id).unwrap().group =
                if i == 0 { None } else { Some(31 + i as u32) };
            a.breaking_goals.insert(id, Cell(10, 19));
            a.occupied.insert(id);
        }
        a.breaks.insert(13, Cell(10, 19));
        c.retreat.observe(t, &a);
    });
    for n in 1..=3 {
        v["frame"] = json!(4800 + n * 16);
        with_map(&v, &[], |t| {
            let mut a = marks(t);
            a.assignments.remove(&t.ids.id(t.w.units[1]));
            for o in a.assignments.values_mut() {
                o.group = Some(71);
            }
            apply(&mut c, t, &mut a);
            let ids = a
                .assignments
                .iter()
                .filter(|(_, o)| o.role == Role::Withdraw)
                .map(|(&id, _)| id)
                .collect::<BTreeSet<_>>();
            assert_eq!(ids, t.w.units[0..3].iter().map(|u| t.ids.id(*u)).collect());
            if n == 1 {
                a.breaking_goals
                    .insert(t.ids.id(t.w.units[0]), Cell(11, 18));
                c.retreat.observe(t, &a);
            }
        });
    }
}

#[test]
fn accepted_neighboring_retreat_is_protected_through_the_strike_window() {
    for (sent, near, shooting) in [
        (true, true, true),
        (true, true, false),
        (true, false, true),
        (false, true, true),
    ] {
        let mut c = Commander::default();
        let mut v = troops(2);
        v["units"][0]["x"] = json!(50);
        v["enemies"] = json!([enemy(0, if near { 54 } else { 80 }, 19)]);
        with_map(&v, &[], |t| {
            let mut a = marks(t);
            if shooting {
                a.events.push("standoff_strike");
            }
            let id = t.ids.id(t.w.units[0]);
            a.assignments
                .insert(id, Assignment::new(Role::Withdraw, Cell(14, 19), 0, 5));
            let orders = if sent {
                vec!["r:300:march:u0:45:18".to_owned()]
            } else {
                vec![]
            };
            c.retreat
                .submitted(t, &a, &crate::execute::dispatched(t, &orders));
        });
        v["frame"] = json!(4816);
        with_map(&v, &[], |t| {
            let mut a = marks(t);
            apply(&mut c, t, &mut a);
            assert_eq!(
                a.assignments[&t.ids.id(t.w.units[0])].role == Role::Withdraw,
                sent && near && shooting
            );
            assert_ne!(a.assignments[&t.ids.id(t.w.units[1])].role, Role::Withdraw);
        });
    }
}

#[test]
fn reaching_the_last_leg_with_two_of_three_cannot_release_the_tail() {
    let mut c = Commander::default();
    let mut v = troops(3);
    v["units"][2]["x"] = json!(24);
    for dt in [0, 64, 128, 160, 176] {
        v["frame"] = json!(4800 + dt);
        if dt == 176 {
            v["units"][2]["x"] = json!(16);
        }
        with_map(&v, &[], |t| {
            let mut a = marks(t);
            if dt == 0 {
                a.breaks.insert(13, Cell(11, 19));
                c.retreat.observe(t, &a);
                return;
            }
            apply(&mut c, t, &mut a);
            assert_eq!(
                a.assignments[&t.ids.id(t.w.units[2])].role == Role::Withdraw,
                dt != 176,
                "{dt}"
            );
        });
    }
}

#[test]
fn partial_map_short_legs_and_another_retreating_tank_do_not_count_as_relief() {
    let mut c = Commander::default();
    let mut v = troops(5);
    for i in 0..5 {
        v["units"][i] = unit(i, "APOC", 70 + i as i32, 19);
    }
    v["enemies"] = json!([enemy(0, 75, 18), enemy(1, 75, 20)]);
    for dt in (0..=576).step_by(64) {
        v["frame"] = json!(4800 + dt);
        with_map(&v, &[], |base| {
            let mut intel = Intel::read(base.w, base.book, base.policy);
            intel.directive.operation.required = 9;
            intel.directive.operation.available = 5;
            intel.directive.operation.goal = Some(TARGET);
            let t = Turn {
                intel: &intel,
                ..*base
            };
            let mut a = marks(&t);
            if dt == 0 {
                let mut orders = vec![];
                for (i, &u) in t.w.units.iter().take(4).enumerate() {
                    let id = t.ids.id(u);
                    a.assignments
                        .insert(id, Assignment::new(Role::Withdraw, Cell(10, 18), i, 5));
                    orders.push(format!("r:300:march:{}:{}:20", u.id, u.pos.0 - 1));
                }
                c.retreat
                    .submitted(&t, &a, &crate::execute::dispatched(&t, &orders));
                return;
            }
            apply(&mut c, &t, &mut a);
            assert!(
                a.events.contains(&"column_home_partial"),
                "{dt} {:?}",
                a.events
            );
            assert_eq!(
                a.events
                    .iter()
                    .filter(|&&e| e == "column_campaign_return")
                    .count(),
                1
            );
            assert_eq!(
                a.assignments
                    .values()
                    .filter(|o| o.role == Role::Withdraw)
                    .count(),
                4
            );
        });
        v["enemies"] = json!([]);
    }
}

#[test]
fn separate_withdrawing_columns_must_not_count_each_other_as_new_reinforcements() {
    let mut c = Commander::default();
    let mut v = troops(4);
    with_map(&v, &[], |t| {
        let mut a = marks(t);
        for (i, &u) in t.w.units.iter().enumerate() {
            a.breaking_goals
                .insert(t.ids.id(u), Cell(6, 15 + (i / 2) as i32 * 9));
        }
        c.retreat.observe(t, &a);
    });
    for dt in [16, 80, 112] {
        v["frame"] = json!(4800 + dt);
        with_map(&v, &[], |t| {
            let mut a = marks(t);
            apply(&mut c, t, &mut a);
            assert!(!a.events.contains(&"column_regrouped"));
            assert_eq!(
                a.assignments
                    .values()
                    .filter(|v| v.role == Role::Withdraw)
                    .count(),
                4
            );
        })
    }
}

#[test]
fn only_the_actual_covering_shooter_must_restart_the_march_next_tick() {
    let mut v = troops(4);
    v["actions"] = json!([
        {"unit":"u0","kind":"attack","id":"shot-a"},
        {"unit":"u1","kind":"attack","id":"shot-b"},
        {"unit":"u2","kind":"attack","id":"elsewhere"},
        {"unit":"u3","kind":"attack","id":"other-duty"}
    ]);
    let mut c = Commander::default();
    with_map(&v, &[], |t| {
        let mut a = marks(t);
        for (i, &u) in t.w.units.iter().enumerate() {
            let id = t.ids.id(u);
            let o = a.assignments.get_mut(&id).unwrap();
            if i != 3 {
                o.role = Role::Withdraw;
            }
            if i != 2 {
                a.breaking_goals.insert(id, o.goal);
            }
            c.routes.insert(
                id,
                Route {
                    mission: *o,
                    next: Some(TARGET),
                    sent: 4784,
                    progress: 4784,
                    closest: u.pos.d(TARGET),
                },
            );
        }
        a.events.push("standoff_cover");
        c.submitted(
            t,
            &a,
            &crate::execute::dispatched(
                t,
                &["shot-a".into(), "elsewhere".into(), "other-duty".into()],
            ),
        );
        assert_eq!(c.routes.len(), 3);
        assert!(!c.routes.contains_key(&t.ids.id(t.w.units[0])));
    });
    v["frame"] = json!(4816);
    with_map(&v, &[], |t| {
        let mut a = marks(t);
        for &u in &t.w.units[..3] {
            a.assignments.get_mut(&t.ids.id(u)).unwrap().role = Role::Withdraw;
        }
        let mut out = vec![];
        c.march(t, &a, &mut Default::default(), &mut out);
        let orders = resolve(t.w, out);
        assert_eq!(orders.len(), 1);
        assert!(orders[0].contains(":march:u0:"));
    });
}

#[test]
fn hard_trade_assignment_is_not_converted_to_withdraw() {
    let mut c = Commander::default();
    let v = troops(4);
    with_map(&v, &[], |t| {
        let mut a = marks(t);
        for job in a.assignments.values_mut() {
            job.hard_trade = true;
            job.role = Role::Advance;
        }
        a.breaks.insert(13, Cell(8, 17));
        c.retreat.observe(t, &a);
        apply(&mut c, t, &mut a);
        assert!(a.assignments.values().all(|o| o.role == Role::Advance));
        assert!(!a.breaking_goals.values().any(|p| *p == Cell(8, 17)));
    });
}
