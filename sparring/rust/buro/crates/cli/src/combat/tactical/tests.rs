use super::*;
use crate::{geography::Geography, rules::tests::compile, tracking::Registry};

pub(super) fn roster() -> Value {
    json!({"tick":0,"frame":0,"rally":[12,7],"maxOrdersPerStep":4,
        "units":[{"id":"a","type":"APOC","category":"vehicle","x":8,"y":7,"health":40},
          {"id":"b","type":"APOC","category":"vehicle","x":7,"y":8,"health":100}],
        "enemies":[{"id":"t","type":"APOC","category":"vehicle","x":13,"y":7,"health":100,"owner":"house"}],
        "actions":[{"id":"back","unit":"a","kind":"move","x":6,"y":7},
          {"id":"front","unit":"b","kind":"move","x":9,"y":8},
          {"id":"escape","unit":"a","kind":"move","x":8,"y":6},
          {"id":"fire","unit":"a","target":"t","kind":"attack"},
          {"id":"cover","unit":"b","target":"t","kind":"attack"}],
        "buildings":[],"neutralBuildings":[],"terrain":[],"production":[],"exploredTerrain":[]})
}
#[test]
fn preemption_or_single_free_slot_cannot_split_a_search_handoff() {
    for (limit, emergency, expected) in [
        (4, false, vec!["back", "front"]),
        (1, false, vec![]),
        (4, true, vec!["escape"]),
        (0, false, vec![]),
    ] {
        let mut v = roster();
        v["maxOrdersPerStep"] = json!(limit);
        let w = World::read(&v).unwrap();
        let mut r = Report::default();
        r.forecast
            .pairs
            .push([(Actor(1), "back".into()), (Actor(2), "front".into())]);
        let mut plan = vec![
            (176, Intent::Offered(&v["actions"][0])),
            (176, Intent::Offered(&v["actions"][1])),
        ];
        if emergency {
            plan.push((244, Intent::Offered(&v["actions"][2])));
        }
        let orders = r.resolve(&w, plan);
        r.forecast.submitted(&orders);
        assert_eq!(orders, expected, "{limit}, {emergency}");
        assert_eq!(r.forecast.sent, usize::from(limit >= 2 && !emergency));
    }
}
#[test]
fn only_roots_surviving_arbitration_feed_the_next_search() {
    let book = compile("[APOC]\nSpeed=8\nOpportunityFire=yes\n[Gun]\nROF=60");
    let v = roster();
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let g = Geography::default();
    let intel = Intel::read(&w, &book, Default::default());
    let t = Turn {
        w: &w,
        book: &book,
        map: &g,
        ids: &ids,
        intel: &intel,
        policy: Default::default(),
    };
    for receive in [false, true] {
        let mut c = Combat::default();
        let mut out = vec![];
        let mut r = c.plan(&t, &mut Activity::default(), &mut out);
        assert!(r.scenes > 0 && r.nodes <= t.policy.budget.nodes);
        assert!(!r.forecast.pending.is_empty());
        let bound = r.forecast.pending[0].clone();
        let orders = if receive { vec![bound.0] } else { vec![] };
        c.submitted(&t, &orders, &mut r);
        assert_eq!(c.previous.len(), usize::from(receive));
        assert_eq!(c.previous.contains_key(&Actor(bound.1.actor)), receive);
    }
}
#[test]
fn a_wounded_vehicle_keeps_its_identity_between_equal_distance_healthy_neighbors() {
    let mut r = Registry::default();
    let book = compile("[APOC]\nSpeed=6");
    let mut v = roster();
    let before = r.advance(&World::read(&v).unwrap(), &book);
    let id = before.units.keys().next().copied().unwrap();
    v["frame"] = json!(16);
    v["units"][0]["x"] = json!(7);
    v["units"][0]["id"] = json!("moved");
    let w = World::read(&v).unwrap();
    assert_eq!(r.advance(&w, &book).id(w.units[0]), id);
}
#[test]
fn repeated_or_unavailable_directions_do_not_contaminate_continuations() {
    let mut r = Registry::default();
    let book = compile("[APOC]\nSpeed=6");
    let mut v = roster();
    let before = r.advance(&World::read(&v).unwrap(), &book);
    let id = before.units.keys().next().copied().unwrap();
    v["frame"] = json!(16);
    v["units"][0]["id"] = json!("rebound");
    v["units"][0]["x"] = json!(7);
    v["units"][0]["y"] = json!(9);
    let w = World::read(&v).unwrap();
    let f = r.advance(&w, &book);
    assert_eq!(f.id(w.units[0]), id);
    v["frame"] = json!(32);
    v["units"][0]["x"] = json!(16);
    let w = World::read(&v).unwrap();
    assert!(r.advance(&w, &book).get(id).is_none());
}

fn support_roster() -> Value {
    let mut v = roster();
    v["rally"] = json!([36, 7]);
    v["units"][1]["x"] = json!(6);
    v["units"][1]["y"] = json!(9);
    for u in v["units"].as_array_mut().unwrap() {
        u["capabilities"] = json!(["march", "attack_march", "guard"]);
    }
    v
}

fn support_setup(
    v: &Value,
    speed: i32,
    flags: &[&str],
    test: impl FnOnce(&Turn, &mut Activity, Actor, Actor),
) {
    use crate::fronts::{Commander, Role};
    let book = compile(&format!(
        "[APOC]\nSpeed={speed}\nOpportunityFire=yes\n[Gun]\nRange=5\nROF=60"
    ));
    let w = World::read(v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let mut map = Geography::default();
    map.update(&w);
    let policy = crate::options::Options::parse(flags.iter().map(std::ffi::OsString::from))
        .unwrap()
        .policy;
    let intel = Intel::read(&w, &book, policy);
    let t = Turn {
        w: &w,
        book: &book,
        map: &map,
        ids: &ids,
        intel: &intel,
        policy,
    };
    let mut a = Activity::default();
    Commander::default().plan(&t, &mut a);
    let (front, rear) = (ids.id(w.units[0]), ids.id(w.units[1]));
    for id in [front, rear] {
        let o = a
            .assignments
            .get_mut(&id)
            .expect("mobile rifle vehicles should be assigned");
        o.group = Some(9);
        o.role = Role::Rally;
        o.goal = Cell(36, 7);
    }
    test(&t, &mut a, front, rear);
}

#[test]
fn support_window_requires_a_reachable_threat_to_a_real_squadmate() {
    for (case, speed, expected) in [
        ("same-squad", 7, true),
        ("cover-role", 7, true),
        ("old-two-cell-window", 7, false),
        ("disabled-squads", 7, false),
        ("slow", 3, false),
        ("isolated", 7, false),
        ("other-squad", 7, false),
        ("missing-squad", 7, false),
        ("withdraw", 7, false),
        ("wounded", 7, false),
        ("blocked", 7, false),
        ("unthreatened", 7, false),
    ] {
        let mut v = support_roster();
        let flags = &match case {
            "old-two-cell-window" => vec!["--ablate", "support-window"],
            "disabled-squads" => vec!["--ablate", "squads"],
            _ => vec![],
        };
        if case == "wounded" {
            v["units"][1]["health"] = json!(40);
        }
        if case == "blocked" {
            v["terrain"] = json!([{"x":7,"y":9,"kind":2}]);
        }
        if case == "unthreatened" {
            v["units"][0]["x"] = json!(5);
        }
        support_setup(&v, speed, flags, |t, tasks, front, rear| {
            use crate::fronts::Role;
            match case {
                "other-squad" => tasks.assignments.get_mut(&front).unwrap().group = Some(5),
                "isolated" => {
                    tasks.assignments.remove(&front);
                }
                "withdraw" => tasks.assignments.get_mut(&rear).unwrap().role = Role::Withdraw,
                "cover-role" => tasks.assignments.get_mut(&rear).unwrap().role = Role::Cover,
                "missing-squad" => tasks.assignments.get_mut(&rear).unwrap().group = None,
                _ => {}
            };
            let u = t.ids.get(rear).unwrap();
            let order = tasks.assignments[&rear];
            let c = attack(t.book, u, t.book.profile(u), t.w, t.intel, t.policy)[0];
            assert!(order.priority(c.t, c.d, c.h.range).is_none(), "{case}");
            assert_eq!(
                cover(t, tasks, rear, u, order, c).is_some(),
                expected,
                "{case}"
            );
            let mut combat = Combat::default();
            let mut out = Vec::new();
            combat.plan(t, tasks, &mut out);
            assert_eq!(tasks.occupied.contains(&rear), expected, "{case}");
        });
    }
}

#[test]
fn only_an_accepted_local_attack_can_survive_a_short_reserve_regroup() {
    for (case, frames, expected) in [
        ("new-group", 16, true),
        ("last-slot", 32, true),
        ("expired", 48, false),
        ("old-group", 16, false),
        ("new-goal", 16, false),
        ("withdraw", 16, false),
        ("peer-gone", 16, false),
        ("replaced", 16, false),
        ("lost-hp", 16, false),
        ("new-enemy", 16, false),
        ("target-moved", 16, false),
        ("rejected", 16, false),
        ("mismatched", 16, false),
        ("gap", 32, false),
    ] {
        let v = support_roster();
        support_setup(&v, 7, &[], |t, tasks, front, rear| {
            let u = t.ids.get(rear).unwrap();
            let choice = attack(t.book, u, t.book.profile(u), t.w, t.intel, t.policy)[0];
            let s = cover(t, tasks, rear, u, tasks.assignments[&rear], choice).unwrap();
            let mut report = Report::default();
            let key = if case == "mismatched" {
                "fire"
            } else {
                "cover"
            };
            report.supporting.insert(rear, (key.into(), s));
            report.claims.push(rear);
            let mut combat = Combat::default();
            let sent: Vec<String> = (case != "rejected")
                .then(|| "cover".into())
                .into_iter()
                .collect();
            combat.submitted(t, &sent, &mut report);
            let mut order = tasks.assignments[&rear];
            order.group = Some(2);
            let mut next = v.clone();
            let mut registry = Registry::default();
            registry.advance(t.w, t.book);
            if case != "gap" {
                for k in (16..frames).step_by(16) {
                    next["frame"] = json!(k);
                    registry.advance(&World::read(&next).unwrap(), t.book);
                }
            }
            next["frame"] = json!(frames);
            next["enemies"][0]["id"] = json!("fresh_target");
            next["actions"][4]["target"] = json!("fresh_target");
            match case {
                "new-goal" => order.goal = Cell(42, 7),
                "old-group" => order.group = Some(9),
                "withdraw" => order.role = crate::fronts::Role::Withdraw,
                "peer-gone" => {
                    tasks.assignments.remove(&front);
                }
                "replaced" => {
                    tasks.riders.insert(rear, "GI".into());
                }
                "lost-hp" => next["units"][1]["health"] = json!(95),
                "new-enemy" => next["enemies"][0]["owner"] = json!("other"),
                "target-moved" => next["enemies"][0]["x"] = json!(12),
                _ => (),
            }
            let w = World::read(&next).unwrap();
            let ids = registry.advance(&w, t.book);
            let intel = Intel::read(&w, t.book, t.policy);
            let turn = Turn {
                w: &w,
                intel: &intel,
                ids: &ids,
                ..*t
            };
            let u = ids.get(rear).unwrap();
            let choice = attack(t.book, u, t.book.profile(u), &w, &intel, t.policy)[0];
            assert_eq!(
                maintain(&combat, &turn, tasks, rear, u, order, choice),
                expected,
                "{case}"
            );
        });
    }
}

#[test]
fn suicide_order_rank_uses_only_the_blast_at_expected_contact() {
    let v = roster();
    let w = World::read(&v).unwrap();
    for (radius, expected) in [(0, 0), (1, 100), (2, 150)] {
        let book = compile(&format!(
            "[APOC]\nPrimary=Boom\nDeathWeapon=Fire\n[Boom]\nBurst=3\n[Blast]\nCellSpread={radius}"
        ));
        let intel = Intel::read(&w, &book, Default::default());
        let u = w.units[0];
        let s = book.profile(u);
        let nominal = s.hit(&s);
        assert!(nominal.suicide && nominal.damage == 900);
        let orders = attack(&book, u, s, &w, &intel, Default::default());
        if expected == 0 {
            assert!(orders.is_empty());
        } else {
            assert_eq!(orders.len(), 1);
            assert_eq!((orders[0].h.damage, orders[0].h.burst), (expected, 1));
        }
    }
}

fn adjacent_targets() -> Value {
    let mut v = support_roster();
    v["units"][1]["x"] = json!(8);
    v["units"][1]["y"] = json!(8);
    v["enemies"][0]["x"] = json!(12);
    v["enemies"][0]["health"] = json!(0);
    let mut next = v["enemies"][0].clone();
    next["id"] = json!("other");
    next["y"] = json!(8);
    next["health"] = json!(100);
    v["enemies"].as_array_mut().unwrap().push(next);
    for actor in ["a", "b"] {
        v["actions"].as_array_mut().unwrap().push(json!({
            "id":format!("other{actor}"),"kind":"attack","target":"other","unit":actor
        }));
    }
    v
}

#[test]
fn never_suppress_switching_to_the_adjacent_same_owner_vehicle() {
    let v = adjacent_targets();
    support_setup(&v, 7, &[], |t, _, front, _| {
        let mut combat = Combat::default();
        let mut r = Report {
            claims: vec![front],
            ..Report::default()
        };
        combat.submitted(t, &["fire".into()], &mut r);
        let old = &combat.last[&front];
        let u = t.ids.get(front).unwrap();
        let f = Fighter {
            id: front,
            u,
            stats: t.book.profile(u),
            targets: attack(t.book, u, t.book.profile(u), t.w, t.intel, t.policy),
            ready: 0,
            cross: false,
        };
        let intended = t.intel.by_id("t").unwrap();
        let other = t.intel.by_id("other").unwrap();
        assert!(old.same(other));
        assert!(old.held(intended, &f));
        assert!(!old.held(other, &f));
        let mut shifted = old.clone();
        shifted.pos = Cell(11, 7);
        assert!(shifted.contact([intended, other].into_iter()).is_none());
        assert!(shifted.contact([other].into_iter()).is_some());
        assert!(old.contact([intended, intended].into_iter()).is_none());
    });
}

#[test]
fn a_paired_reserve_books_its_own_actual_shot_before_allocating_another_target() {
    let v = adjacent_targets();
    support_setup(&v, 7, &["--record-economy"], |t, tasks, front, rear| {
        let both: Vec<_> = [front, rear]
            .into_iter()
            .map(|id| {
                let u = t.ids.get(id).unwrap();
                let stats = t.book.profile(u);
                Fighter {
                    id,
                    u,
                    stats,
                    targets: attack(t.book, u, stats, t.w, t.intel, t.policy),
                    ready: 0,
                    cross: false,
                }
            })
            .collect();
        let mut plan = BTreeMap::from([
            (front, Intent::Offered(&v["actions"][3])),
            (rear, Intent::Offered(&v["actions"][4])),
        ]);
        let mut report = Report::default();
        report.forecast.members.insert(rear);
        volley::allocate(
            &Combat::default(),
            t,
            &both,
            &mut plan,
            &siege::Recommendation::default(),
            tasks,
            &mut report,
        );
        let key = |id| match plan[&id] {
            Intent::Offered(a) => text(a, "target"),
            _ => panic!("expected direct attack"),
        };
        assert_eq!(key(rear), "t");
        assert_eq!(key(front), "other");
        assert!(tasks.events.contains(&"volley_split"));
        assert_eq!(report.volleys[0][0], rear.0);
    });
}

#[test]
fn only_the_game_clock_proves_the_initial_passive_scan_delay() {
    for (frame, expected) in [(0, 45), (16, 29), (32, 13), (48, 0), (6400, 0)] {
        let mut v = support_roster();
        v["frame"] = json!(frame);
        let b = compile("[APOC]\nSpeed=7\nROT=5\nOpportunityFire=yes");
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, &b);
        let intel = Intel::read(&w, &b, Default::default());
        let map = Geography::default();
        let mut t = Turn {
            w: &w,
            book: &b,
            ids: &ids,
            intel: &intel,
            map: &map,
            policy: Default::default(),
        };
        t.policy.record_economy = true;
        let r = Combat::default().plan(&t, &mut Activity::default(), &mut vec![]);
        let diag = r.forecast.diagnostic().unwrap();
        let drives = diag["scenes"][0]["drives"].as_array().unwrap();
        assert!(drives.len() >= 2);
        assert_eq!(drives[0][1], 5);
        assert_eq!(drives[0][3], expected);
        assert_eq!(
            drives.last().unwrap()[3],
            0,
            "opponent visibility does not date its construction"
        );
    }
}

fn deployment<'a>(t: &Turn<'_, 'a>, id: Actor) -> Fighter<'a> {
    let u = t.ids.get(id).unwrap();
    let stats = t.book.profile(u);
    Fighter {
        id,
        u,
        stats,
        targets: attack(t.book, u, stats, t.w, t.intel, t.policy),
        ready: 0,
        cross: false,
    }
}

#[test]
fn a_rally_is_not_a_license_to_chase_but_neighbors_can_still_return_fire() {
    use crate::fronts::Role;
    for (case, expected) in [
        ("unready", false),
        ("hurt", false),
        ("near", true),
        ("peer", true),
        ("other", false),
        ("attacking", true),
        ("intercept", true),
        ("intercept-distant", false),
        ("race", true),
        ("disabled", true),
        ("no-operation", true),
        ("disabled-campaign", true),
        ("cover", false),
    ] {
        let mut v = support_roster();
        v["units"][0]["health"] = json!(100);
        v["enemies"][0]["x"] = json!(if matches!(case, "peer" | "other" | "near") {
            13
        } else {
            15
        });
        let flags = match case {
            "disabled" => vec!["--ablate", "pursuit"],
            "disabled-campaign" => vec!["--ablate", "campaign-search"],
            _ => vec![],
        };
        support_setup(&v, 7, &flags, |old, a, front, rear| {
            let mut intel = Intel::read(old.w, old.book, old.policy);
            let op = &mut intel.directive.operation;
            op.required = if case == "no-operation" { 0 } else { 5 };
            op.available = 2;
            op.escort = Some(Cell(4, 7));
            let id = if matches!(case, "peer" | "other") {
                rear
            } else {
                front
            };
            if case == "other" {
                a.assignments.get_mut(&front).unwrap().group = Some(7);
            }
            let o = a.assignments.get_mut(&id).unwrap();
            o.goal = Cell(8, 7);
            match case {
                "attacking" => o.role = Role::Advance,
                "intercept" => {
                    o.role = Role::Intercept;
                    o.goal = Cell(15, 8);
                }
                "intercept-distant" => {
                    o.role = Role::Intercept;
                    o.goal = Cell(4, 7);
                }
                "race" => {
                    intel.directive.trade.choice = buro_strategy::race::Choice::Race;
                    intel.directive.trade.goal = Some(Cell(32, 7));
                }
                "cover" => o.role = Role::Cover,
                _ => (),
            }
            let t = Turn {
                intel: &intel,
                ..*old
            };
            let mut f = deployment(&t, id);
            if case == "hurt" {
                f.u.hp = Some(25);
                f.targets[0].d = f.targets[0].h.range + SCALE;
            }
            let mut counts = pursuit::Counts::default();
            pursuit::limit(&t, a, std::slice::from_mut(&mut f), &mut counts);
            assert_eq!(!f.targets.is_empty(), expected, "{case}");
            if let Some(q) = counts.diagnostic() {
                assert_eq!(q["checked"], 1, "{case}");
                assert_eq!(q["blocked"], usize::from(!expected), "{case}");
                assert_eq!(q["direct"], usize::from(case == "near"), "{case}");
                assert_eq!(
                    q["assists"],
                    usize::from(matches!(case, "peer" | "intercept")),
                    "{case}"
                );
            } else {
                assert!(
                    matches!(
                        case,
                        "attacking" | "race" | "disabled" | "no-operation" | "disabled-campaign"
                    ),
                    "{case}"
                )
            }
        });
    }
}

#[test]
fn too_many_detached_chasers_leave_one_shooter_without_weakening_an_in_range_volley() {
    use crate::fronts::Role;
    for (case, expected) in [
        ("one-sufficient", 1),
        ("both-needed", 2),
        ("cooldown", 2),
        ("separate", 2),
        ("in-range", 2),
        ("disabled", 2),
    ] {
        let mut v = support_roster();
        v["units"][0]["health"] = json!(100);
        v["units"][1]["x"] = json!(8);
        v["enemies"][0]["x"] = json!(if case == "in-range" { 12 } else { 14 });
        v["enemies"][0]["health"] = json!(if case == "both-needed" { 100 } else { 0 });
        let flags = if case == "disabled" {
            vec!["--ablate", "pursuit"]
        } else {
            vec![]
        };
        support_setup(&v, 7, &flags, |old, a, front, rear| {
            let mut intel = Intel::read(old.w, old.book, old.policy);
            intel.directive.operation.required = 3;
            let t = Turn {
                intel: &intel,
                ..*old
            };
            let mut fighters = [deployment(&t, front), deployment(&t, rear)];
            for o in a.assignments.values_mut() {
                o.goal = Cell(9, 7);
                o.role = Role::Patrol;
            }
            if case == "separate" {
                a.assignments.get_mut(&rear).unwrap().group = Some(7);
            }
            if case == "cooldown" {
                fighters[0].ready = 100;
            }
            let mut counts = pursuit::Counts::default();
            pursuit::limit(&t, a, &mut fighters, &mut counts);
            assert_eq!(
                fighters.iter().filter(|f| !f.targets.is_empty()).count(),
                expected,
                "{case}"
            );
            if let Some(s) = counts.diagnostic() {
                assert_eq!(s["reserve"], 2 - expected, "{case}");
            }
        });
    }
}

#[test]
fn a_firing_post_limits_forward_steps_and_crosses_but_never_blocks_a_short_escape() {
    let v = support_roster();
    support_setup(&v, 7, &[], |old, a, front, _| {
        let mut intel = Intel::read(old.w, old.book, old.policy);
        intel.directive.operation.required = 4;
        a.assignments.get_mut(&front).unwrap().goal = Cell(5, 7);
        let t = Turn {
            intel: &intel,
            ..*old
        };
        let f = deployment(&t, front);
        let mut counts = pursuit::Counts::default();
        let duty = pursuit::Duty::for_actor(&t, a, front, f.stats).unwrap();
        for (action, ok) in [
            (Act::Move(point(Cell(9, 7))), false),
            (Act::Move(point(Cell(8, 9))), true),
            (Act::Move(point(Cell(6, 7))), true),
            (Act::Cross(1, point(Cell(10, 7))), false),
            (Act::Pursue(1), true),
        ] {
            assert_eq!(duty.step(&f, action, &mut counts), ok, "{action:?}");
        }
        assert_eq!(counts.diagnostic().unwrap()["steps"], 2);
    });
}

#[test]
fn a_just_issued_chase_can_be_recalled_only_in_the_same_visible_engagement() {
    for case in [
        "guard",
        "explicit-override",
        "rejected",
        "not-sent",
        "other-owner",
        "gap",
        "other-rider",
        "off",
    ] {
        let mut value = support_roster();
        value["units"][0]["health"] = json!(100);
        let flags = if case == "off" {
            vec!["--ablate", "pursuit"]
        } else {
            vec![]
        };
        support_setup(&value, 7, &flags, |before, a, front, _| {
            let mut registry = Registry::default();
            registry.advance(before.w, before.book);
            let mut combat = Combat::default();
            let mut report = Report {
                claims: vec![front],
                ..Default::default()
            };
            if case != "not-sent" {
                combat.submitted(before, &["fire".into()], &mut report);
            }
            let mut v = value.clone();
            v["frame"] = json!(if case == "gap" { 32 } else { 16 });
            v["tick"] = json!(1);
            v["enemies"][0]["x"] = json!(15);
            if case == "other-owner" {
                v["enemies"][0]["owner"] = json!("new");
            }
            if case == "other-rider" {
                a.riders.insert(front, "GI".into());
            }
            let w = World::read(&v).unwrap();
            let ids = registry.advance(&w, before.book);
            let mut intel = Intel::read(&w, before.book, before.policy);
            intel.directive.operation.required = 5;
            let turn = Turn {
                ids: &ids,
                w: &w,
                intel: &intel,
                ..*before
            };
            a.assignments.get_mut(&front).unwrap().goal = Cell(8, 7);
            let mut plan = Vec::new();
            let mut report = combat.plan(&turn, a, &mut plan);
            if case == "explicit-override" {
                plan.push((244, Intent::Offered(&v["actions"][2])));
            }
            let mut sent = report.resolve(&w, plan);
            if case == "rejected" {
                sent.clear();
            }
            combat.submitted(&turn, &sent, &mut report);
            let expected = case == "guard";
            assert_eq!(
                sent.iter().any(|o| o == "r:1:guard:a"),
                expected,
                "{case}: {sent:?}"
            );
            if let Some(s) = report.forecast.pursuit.diagnostic() {
                assert_eq!(s["recalls"], usize::from(expected), "{case}: {s}");
            }
            if case == "explicit-override" {
                assert!(sent.iter().any(|s| s == "escape"));
            }
        })
    }
}

#[test]
fn paired_helper_reuses_only_last_submitted_attack_and_a_priority_override_cancels_the_lead() {
    let book = compile("[APOC]\nSpeed=7\nOpportunityFire=yes\n[Gun]\nROF=60");
    for case in [
        "held", "conflict", "empty", "missing", "two", "stale", "disabled", "route",
    ] {
        let mut v = roster();
        v["maxOrdersPerStep"] = json!(1);
        let mut registry = Registry::default();
        let mut c = Combat::default();
        let map = Geography::default();
        let policy = if case == "disabled" {
            crate::options::Options::parse(["--ablate", "reuse"].map(std::ffi::OsString::from))
                .unwrap()
                .policy
        } else {
            Policy::default()
        };
        {
            let w = World::read(&v).unwrap();
            let ids = registry.advance(&w, &book);
            let intel = Intel::read(&w, &book, policy);
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &map,
                book: &book,
                policy,
            };
            let mut report = Report {
                claims: vec![Actor(2)],
                ..Default::default()
            };
            c.submitted(&t, &["cover".into()], &mut report);
        }
        if case == "two" {
            let mut other = v["enemies"][0].clone();
            other["x"] = json!(14);
            other["id"] = json!("double");
            v["enemies"].as_array_mut().unwrap().push(other);
        }
        if case == "missing" {
            v["units"][1]["x"] = json!(26)
        }
        if case == "empty" {
            v["maxOrdersPerStep"] = json!(0)
        }
        if case == "conflict" {
            v["maxOrdersPerStep"] = json!(2)
        }
        v["tick"] = json!(1);
        v["frame"] = json!(if case == "stale" { 32 } else { 16 });
        let w = World::read(&v).unwrap();
        let ids = registry.advance(&w, &book);
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let f = deployment(&t, ids.id(w.units[1]));
        let mut r = Report::default();
        r.forecast
            .pairs
            .push([(Actor(1), "back".into()), (f.id, "cover".into())]);
        let retained =
            r.forecast
                .continue_helper(&t, &f, intel.targets[0], &c.last[&Actor(2)], "cover");
        assert_eq!(
            retained,
            matches!(case, "held" | "conflict" | "empty" | "route"),
            "{case}"
        );
        let mut plan = vec![(176, Intent::Offered(&v["actions"][0]))];
        if !retained {
            plan.push((176, Intent::Offered(&v["actions"][4])))
        }
        if case == "conflict" {
            plan.push((229, Intent::Offered(&v["actions"][1])))
        }
        let mut orders = r.resolve(&w, plan);
        if case == "route" {
            orders.push("r:1:stop:b".to_owned())
        }
        r.forecast.submitted(&orders);
        assert_eq!(r.forecast.sent, 0);
        assert_eq!(
            r.forecast.preserved.len(),
            usize::from(case == "held"),
            "{case} {orders:?}"
        );
        match case {
            "held" => assert_eq!(orders, ["back"]),
            "conflict" => assert_eq!(orders, ["front"]),
            "route" => assert!(r.forecast.preserved.is_empty()),
            _ => assert!(orders.is_empty(), "{case} {orders:?}"),
        }
    }
}

#[test]
fn sustained_fire_needs_observed_progress_and_surviving_arbitration() {
    let book = compile("[APOC]\nSpeed=6\n[Gun]\nROF=80");
    for case in [
        "damage",
        "reload",
        "idle",
        "missing",
        "healed",
        "ambiguous",
        "wounded",
        "aborted",
        "action",
        "route",
        "disabled",
        "skipped",
        "occupied",
        "unknown-owner",
        "rider",
        "early-override",
    ] {
        let mut v = roster();
        v["units"].as_array_mut().unwrap().truncate(1);
        v["units"][0]["health"] = json!(100);
        v["actions"] = json!([{"kind":"attack","id":"fire","unit":"a","target":"t"},
            {"kind":"move","id":"back","unit":"a","x":6,"y":7}]);
        let mut registry = Registry::default();
        let mut c = Combat::default();
        let map = Geography::default();
        let policy = if case == "disabled" {
            crate::options::Options::parse(
                ["--ablate", "maintain-fire"].map(std::ffi::OsString::from),
            )
            .unwrap()
            .policy
        } else {
            Policy::default()
        };
        for frame in [0, 16, 32, 48, 64] {
            if case == "skipped" && frame == 32 {
                continue;
            }
            let target = format!("t{frame}");
            let mut x = v.clone();
            x["frame"] = json!(frame);
            x["tick"] = json!(frame / 16);
            x["enemies"][0]["id"] = json!(target);
            x["actions"][0]["target"] = json!(target);
            if frame >= if case == "damage" { 64 } else { 16 } && case != "idle" {
                x["enemies"][0]["health"] = json!(90);
            }
            if frame == 32 {
                match case {
                    "missing" => x["enemies"] = json!([]),
                    "ambiguous" => {
                        let mut other = x["enemies"][0].clone();
                        other["id"] = json!("other");
                        other["x"] = json!(14);
                        x["enemies"].as_array_mut().unwrap().push(other);
                    }
                    "unknown-owner" => x["enemies"][0]["owner"] = json!(""),
                    "healed" => x["enemies"][0]["health"] = json!(100),
                    "wounded" => x["units"][0]["health"] = json!(20),
                    _ => {}
                }
            }
            let w = World::read(&x).unwrap();
            let ids = registry.advance(&w, &book);
            let intel = Intel::read(&w, &book, policy);
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &map,
                book: &book,
                policy,
            };
            let actor = ids.id(w.units[0]);
            let mut activity = Activity::default();
            if frame == 32 {
                match case {
                    "occupied" => {
                        activity.occupied.insert(actor);
                    }
                    "rider" => {
                        activity.riders.insert(actor, "I".to_string());
                    }
                    _ => {}
                }
            }
            let mut out = vec![];
            let mut r = c.plan(&t, &mut activity, &mut out);
            let mut orders = r.resolve(&w, out);
            if frame == 0 {
                assert_eq!(orders, ["fire"], "{case}");
                if case == "aborted" {
                    orders.clear();
                }
            } else if frame == 16 && case == "early-override" {
                assert!(orders.is_empty());
                orders.push("r:1:stop:a".into());
            } else if frame == 32 && case == "early-override" {
                assert_eq!(orders, ["fire"]);
            } else if frame == 64 {
                if matches!(case, "reload" | "damage" | "action" | "route") {
                    assert!(
                        orders.is_empty(),
                        "{case}: {orders:?} {:?}",
                        r.forecast.diagnostic()
                    );
                }
                if case == "action" {
                    orders.push("back".into());
                }
                if case == "route" {
                    orders.push("r:4:guard:a".into());
                }
                if matches!(case, "disabled" | "idle") {
                    assert_eq!(orders, ["fire"], "{case}");
                }
            }
            c.submitted(&t, &orders, &mut r);
            let d = r.forecast.diagnostic().unwrap_or(Value::Null);
            if frame == 16 && case == "early-override" {
                assert!(!c.last.contains_key(&actor));
                assert!(d["fireHeld"].is_null());
            }
            if frame != 64 {
                continue;
            }
            if matches!(case, "damage" | "reload") {
                assert_eq!(
                    d["fireHeld"],
                    json!([{"actor":actor.0,"age":64,"target":["APOC",13,7],
                    "reason":case}]),
                    "{case}: {d}"
                );
                assert_eq!(d["scenes"][0]["sustainedChosen"], 1);
                assert!(c.previous.contains_key(&actor));
            } else {
                assert!(d["fireHeld"].is_null(), "{case}: {d}");
                if matches!(case, "action" | "route") {
                    assert_eq!(d["fireInterrupted"], 1, "{case}: {d}");
                    assert!(!c.previous.contains_key(&actor));
                    assert!(!c.last.contains_key(&actor));
                }
            }
        }
    }
}

#[test]
fn first_stationary_aim_survives_only_without_an_intervening_stance_or_move() {
    let book = compile(
        "[APOC]\nSpeed=6\nOpportunityFire=no\n[Gun]\nROF=80\n[BASE]\nArmor=heavy\nStrength=900",
    );
    for condition in ["still", "stop", "damaged", "unknown"] {
        let mut v = roster();
        v["units"].as_array_mut().unwrap().truncate(1);
        v["units"][0]["health"] = json!(100);
        v["actions"] = json!([{"kind":"attack","id":"fire","unit":"a","target":"t"}]);
        v["enemies"][0]["type"] = json!("BASE");
        v["enemies"][0]["category"] = json!("building");
        let mut registry = Registry::default();
        let mut c = Combat::default();
        for frame in [0, 16] {
            v["frame"] = json!(frame);
            v["tick"] = json!(frame / 16);
            if frame == 16 {
                if condition == "damaged" {
                    v["enemies"][0]["health"] = json!(90);
                }
                if condition == "unknown" {
                    v["enemies"][0]["owner"] = json!("another");
                }
            }
            let w = World::read(&v).unwrap();
            let ids = registry.advance(&w, &book);
            let intel = Intel::read(&w, &book, Policy::default());
            let t = Turn {
                w: &w,
                ids: &ids,
                book: &book,
                map: &Geography::default(),
                intel: &intel,
                policy: Policy::default(),
            };
            let mut out = vec![];
            let mut r = c.plan(&t, &mut Activity::default(), &mut out);
            let mut submitted = r.resolve(&w, out);
            if frame == 16 && condition == "stop" {
                submitted.push("r:1:stop:a".into());
            }
            c.submitted(&t, &submitted, &mut r);
            if frame == 0 {
                assert_eq!(submitted, ["fire"]);
                continue;
            }
            let d = r.forecast.diagnostic().unwrap();
            assert_eq!(
                d["aimingHeld"].is_array(),
                condition == "still",
                "{condition} {d}"
            );
            assert!(d["fireHeld"].is_null());
        }
    }
}

#[test]
fn a_guard_stop_or_emergency_route_cannot_acknowledge_an_unrelated_crossing() {
    let book = compile("[APOC]\nSpeed=6");
    let mut v = roster();
    v["units"][0]["capabilities"] = json!(["march", "move_target", "guard", "stop", "scatter"]);
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let intel = Intel::read(&w, &book, Policy::default());
    let t = Turn {
        w: &w,
        ids: &ids,
        book: &book,
        map: &Geography::default(),
        intel: &intel,
        policy: Policy::default(),
    };
    let id = ids.id(w.units[0]);
    for (cmd, expected, accepted) in [
        ("r:0:guard:a", "APOC:guard", false),
        ("r:0:stop:a", "APOC:stop", false),
        ("r:0:scatter:a", "APOC:scatter", false),
        ("r:0:march:a:7:6", "APOC:route", false),
        ("r:0:move_target:a:t", "APOC:cross:I", true),
    ] {
        let mut c = Combat::default();
        let mut r = Report::default();
        r.claims.push(id);
        let pass = Pass {
            overlap: None,
            at: 0,
            code: "I".into(),
            owner: "house".into(),
            from: w.units[0].pos,
            goal: Cell(9, 7),
        };
        r.crossings.insert(id, ("r:0:move_target:a:t".into(), pass));
        c.submitted(&t, &[cmd.into()], &mut r);
        assert_eq!(c.passes.contains_key(&id), accepted, "{cmd}");
        assert_eq!(r.actions, [expected]);
    }
}

#[test]
fn a_preempted_kite_must_apply_the_actual_order_or_keep_an_unbroken_attack() {
    let book = compile("[APOC]\nSpeed=6");
    let v = roster();
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let intel = Intel::read(&w, &book, Policy::default());
    let t = Turn {
        w: &w,
        ids: &ids,
        book: &book,
        map: &Geography::default(),
        intel: &intel,
        policy: Policy::default(),
    };
    let id = ids.id(w.units[0]);
    for (request, last, kites) in [
        ("back", Some("kite"), 1),
        ("escape", None, 0),
        ("r:0:guard:a", None, 0),
        ("", Some("attack"), 0),
    ] {
        let mut c = Combat::default();
        let mut receipt = Report {
            claims: vec![id],
            ..Default::default()
        };
        c.submitted(&t, &["fire".into()], &mut receipt);
        let mut plan = Report {
            claims: vec![id],
            ..Default::default()
        };
        plan.stepping.insert(
            id,
            Step {
                to: Cell(6, 7),
                target: Cell(13, 7),
                range: 6 * SCALE,
                ready: 16,
            },
        );
        let orders = if request.is_empty() {
            vec![]
        } else {
            vec![request.to_owned()]
        };
        c.submitted(&t, &orders, &mut plan);
        assert_eq!(plan.kite_orders, kites, "{request}");
        assert_eq!(c.last.get(&id).map(|r| r.kind.as_str()), last, "{request}");
    }
}

#[test]
fn empty_miner_can_offer_cover_to_a_wounded_shooter_only_on_oil() {
    let book = compile(
        "[HARV]\nSpeed=8\nStrength=1000\nHarvester=yes\nCrusher=yes\nCost=1400\nPrimary=Gun\nOpportunityFire=yes\nMobileFire=yes\n[VehicleTypes]\n7=CMIN\n[CMIN]\nSpeed=8\nStrength=1000\nHarvester=yes\nCrusher=yes\nCost=1400\n[APOC]\nSpeed=8\n[Gun]\nROF=48",
    );
    let mut v = roster();
    v["units"][1]["capabilities"] = json!(["guard", "march", "move_target"]);
    v["units"][1]["cargo"] = json!(0);
    v["actions"].as_array_mut().unwrap().pop();
    v["exploredTerrain"] = json!(
        (1..=16)
            .map(|y| json!({"x":1,"y":y,"cells":"gggggggggggggggggggggggggggg"}))
            .collect::<Vec<_>>()
    );
    // Below the healthy-tank hold threshold, a retreat is legal.
    for (code, dry, hp, slots, relay) in [
        ("CMIN", false, 25, 1, false),
        ("CMIN", true, 100, 2, false),
        ("CMIN", true, 25, 2, true),
        ("HARV", false, 25, 1, false),
        ("HARV", true, 100, 1, false),
        ("HARV", true, 25, 2, true),
    ] {
        v["units"][1]["type"] = json!(code);
        v["units"][0]["health"] = json!(hp);
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, &book);
        let intel = Intel::read(&w, &book, Default::default());
        let mut g = Geography::default();
        g.update(&w);
        g.atlas.oil_only = dry;
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &g,
            book: &book,
            policy: Default::default(),
        };
        let mut tasks = Activity::default();
        let mut orders = vec![];
        let r = Combat::default().plan(&t, &mut tasks, &mut orders);
        let diag = r.forecast.diagnostic();
        assert_eq!(
            r.selected, slots,
            "{code} hp={hp} oil={dry} {diag:?} {:?}",
            r.reason
        );
        let rotations = diag.as_ref().unwrap()["scenes"][0]["rotations"]
            .as_u64()
            .unwrap();
        assert_eq!(rotations > 0, relay, "{code} hp={hp} oil={dry} {diag:?}");
        assert!(tasks.assignments.is_empty());
    }
}

#[test]
#[ignore = "set BURO_RULES_INI"]
fn retail_miner_pass_uses_opportunity_fire_only_with_a_mobile_gun() {
    let book = Book::load(
        &crate::rules::Sources {
            base: Some(std::env::var_os("BURO_RULES_INI").unwrap().into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    for (code, expected) in [("CMIN", false), ("HARV", true), ("SMIN", true)] {
        let mut stats = book.get(code, "vehicle", 0, None);
        assert_eq!(miners::moving_gun(stats), expected, "{code}");
        stats.opportunity = false;
        assert!(!miners::moving_gun(stats), "{code}");
    }
}
