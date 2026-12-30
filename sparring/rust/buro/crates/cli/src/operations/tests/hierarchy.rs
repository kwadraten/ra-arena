//! Integration scenarios spanning legal observations, strategy, campaign and orders.
use super::*;
use buro_strategy::{outlook::Goal, pomcp::EventTrigger};

fn state(n: usize, frame: u32) -> Value {
    let mut v = scenario(n, 0);
    v["frame"] = json!(frame);
    v["tick"] = json!(frame / 16);
    v["economy"] = json!({"credits":20000,"powerOutput":200,"powerDrain":60});
    for (code, x) in [("NAWEAP", 15), ("NAREFN", 20)] {
        v["buildings"].as_array_mut().unwrap().push(json!({
            "id":code,"type":code,"category":"building","x":x,"y":12,"health":100
        }));
    }
    v
}
fn held(row: &ResultRow) {
    assert!(!row.op.allocation.now.assault, "{:?}", row.op.diagnostic());
    assert!(!row.roles.contains(&Role::Advance), "{:?}", row.roles);
    assert!(
        !row.orders.iter().any(|s| s.contains(":attack_march")),
        "{:?}",
        row.orders
    );
}
#[test]
fn regroup_preempts_a_new_launch_at_the_exact_departure_frame() {
    let mut c = Bench::live();
    let mut g = board(false);
    c.step(&mut g, &state(24, 15984));
    let r = c.step(&mut g, &state(12, 16000));
    assert_eq!(r.phase, Phase::Regroup);
    assert_eq!(
        r.strategy.pomcp.trigger,
        Some(EventTrigger::MajorBattleLoss)
    );
    held(&r);
    assert!(!r.events.contains(&"campaign_launch"));
    let again = c.step(&mut g, &state(12, 16016));
    assert_ne!(
        again.strategy.pomcp.trigger,
        Some(EventTrigger::MajorBattleLoss)
    );
    held(&again);
}
#[test]
fn changing_the_maneuver_constrains_the_same_allocator_and_tactics() {
    for goal in [Goal::Secure, Goal::Contain, Goal::Attack] {
        let mut c = Bench {
            allow: true,
            maneuver: Some(goal),
            ..Default::default()
        };
        let r = c.step(&mut board(false), &state(12, 16000));
        if goal == Goal::Attack {
            assert!(r.op.allocation.now.assault && r.roles.contains(&Role::Advance));
            assert!(r.orders.iter().any(|s| s.contains(":attack_march")));
        } else {
            held(&r)
        }
    }
}
#[test]
fn revoking_a_regional_post_redirects_the_same_units_before_the_route_expires() {
    use crate::execute::Issued;
    let mut outbound = std::collections::BTreeSet::new();
    let mut c = Bench {
        allow: true,
        opt: vec!["--tune", "fronts.chokepoint=1"],
        ..Default::default()
    };
    let mut g = board(false);
    let mut v = frontier_force();
    for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
        u["x"] = json!(35 + i % 4);
    }
    for (offset, goal) in [(0, Goal::Contain), (16, Goal::Secure), (32, Goal::Contain)] {
        c.maneuver = Some(goal);
        v["frame"] = json!(4800 + offset);
        v["tick"] = json!(300 + offset / 16);
        let row = c.step(&mut g, &v);
        held(&row);
        if goal == Goal::Secure {
            assert!(row.op.pressure.is_none());
            assert!(!row.roles.contains(&Role::Blockade), "{:?}", row.events);
            assert!(
                outbound.iter().all(
                    |id| matches!(row.sent.get(id), Some(Issued::March(at, false)) if at.0 < 35)
                ),
                "{:?}",
                row.sent
            );
        } else {
            let post = row.op.pressure.unwrap();
            assert!(row.roles.contains(&Role::Blockade));
            for (role, at) in row.roles.iter().zip(row.goals) {
                if *role == Role::Blockade {
                    assert_eq!(at, post.step);
                }
            }
            outbound.clear();
            for (&id, &cmd) in &row.sent {
                if matches!(cmd, Issued::March(at, false) if at.0 > 38) {
                    outbound.insert(id);
                }
            }
            assert!(!outbound.is_empty(), "{:?}", row.sent);
        }
    }
}

#[test]
fn only_a_launched_column_can_use_spare_pickets_on_the_enemy_approach() {
    let mut v = scenario(16, 10);
    for i in 2..16 {
        v["units"][i]["x"] = json!(if i < 12 { 52 } else { 45 });
        v["units"][i]["y"] = json!(if i < 12 { 13 + i } else { 6 + i });
    }
    for (launch, enabled) in [(true, true), (false, true), (true, false)] {
        let mut c = Bench {
            allow: true,
            maneuver: Some(Goal::Attack),
            opt: vec!["--tune", "fronts.follow_cells=4"],
            ..Default::default()
        };
        if enabled {
            c.opt.extend(["--tune", "fronts.chokepoint=1"]);
        }
        if !launch {
            c.opt.extend(["--tune", "fronts.launch_frame=9600"]);
        }
        let row = c.step(&mut board(false), &v);
        assert!(row.op.allocation.now.assault);
        assert_eq!(
            row.events.contains(&"campaign_launch"),
            launch,
            "{:?}",
            row.events
        );
        assert_eq!(
            row.events.contains(&"campaign_chokepoint"),
            launch && enabled,
            "{:?}",
            row.events
        );
    }
}

#[test]
fn an_assembled_column_cannot_sell_a_blocked_axis_to_strategy() {
    let mut c = Bench::live();
    let mut g = board(true);
    c.step(&mut g, &state(12, 16000));
    let r = c.step(&mut g, &state(12, 16016));
    // All twelve are present, but none can reach firing range from
    // this shore. A raw headcount must not latch strategic readiness.
    assert!(
        r.op.available >= r.op.required && r.op.required > 0,
        "{:?}",
        r.op.diagnostic()
    );
    assert_eq!(r.op.projectable(), 0, "{:?}", r.op.diagnostic());
    assert!(
        r.op.blocked && !r.op.ready && !r.op.stageable,
        "{:?}",
        r.op.diagnostic()
    );
    held(&r);
    let plan = r.strategy.report.unwrap();
    assert!(plan.roots.iter().all(|p| p.maneuvers[0] != Goal::Attack));

    let mut land = Bench::live();
    let mut road = board(false);
    land.step(&mut road, &state(12, 16000));
    let open = land.step(&mut road, &state(12, 16016));
    assert_eq!(open.op.projectable(), open.op.available);
    assert!(
        !open.op.blocked && open.op.ready,
        "{:?}",
        open.op.diagnostic()
    );
}
#[test]
fn last_force_cannot_override_water_but_may_finish_on_land() {
    for island in [true, false] {
        let mut v = scenario(6, 0);
        v["buildings"] = json!([]);
        let r = Bench::live().step(&mut board(island), &v);
        assert_eq!(r.phase, Phase::Finish);
        assert_eq!(r.op.blocked, island);
        if island {
            held(&r)
        } else {
            assert!(r.roles.contains(&Role::Advance))
        }
    }
}
fn reinforced_column(delta: u32, replacements: usize) -> Value {
    let mut v = state(10, 18000 + delta);
    for i in 0..10 {
        if delta < 64 || i < 10 - replacements {
            v["units"][i]["x"] = json!(71 + i % 3);
        } else {
            v["units"][i]["id"] = json!(format!("rear{i}"));
        }
    }
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"extractor","owner":"red","type":"NAREFN","category":"building","x":87,"y":24,"health":100}));
    v
}

#[test]
fn a_partial_column_loss_replans_once_before_the_repulse_threshold() {
    for (replacements, major) in [(4, false), (6, true)] {
        let mut c = Bench::live();
        let mut g = board(false);
        for delta in [0, 16, 32, 48, 64, 80, 96] {
            let r = c.step(&mut g, &reinforced_column(delta, replacements));
            if delta == 0 {
                assert!(r.events.contains(&"campaign_launch"));
            }
            if delta == 64 {
                assert_eq!(r.op.impact.peak, 8100);
                assert_eq!(r.op.impact.lost, if major { 4500 } else { 2700 });
                assert!(!r.op.repulsed() && !r.op.pause);
            }
            assert_eq!(
                r.strategy.pomcp.trigger == Some(EventTrigger::MajorBattleLoss),
                major && delta == 64,
                "replacements={replacements} delta={delta} {:?}",
                r.op.impact
            );
        }
    }
}

#[test]
fn reinforcements_do_not_hide_a_failed_column_from_strategy() {
    let mut c = Bench::live();
    let mut g = board(false);
    for delta in [0, 16, 32, 48, 64, 80, 96] {
        let v = reinforced_column(delta, 10);
        let r = c.step(&mut g, &v);
        if delta == 0 {
            assert!(
                r.events.contains(&"campaign_launch"),
                "{:?} {:?}",
                r.events,
                r.strategy.report
            );
        }
        if delta == 64 {
            assert_eq!(r.op.event, Some("repulsed"));
            assert!(r.op.recall && r.op.pause);
            assert_eq!(
                r.strategy.pomcp.trigger,
                Some(EventTrigger::MajorBattleLoss)
            );
            assert_eq!(r.phase, Phase::Regroup);
            held(&r);
        } else if delta > 64 {
            assert_ne!(
                r.strategy.pomcp.trigger,
                Some(EventTrigger::MajorBattleLoss)
            );
            held(&r);
        }
    }
}
#[test]
fn lab_sightings_trigger_only_on_new_information() {
    let mut c = Bench::live();
    let mut g = board(false);
    for (step, labs, event) in [
        (0, 1, true),
        (1, 1, false),
        (2, 1, false),
        (3, 2, true),
        (4, 2, false),
    ] {
        c.labs = labs;
        let r = c.step(&mut g, &state(9, 4800 + step * 16));
        assert_eq!(
            r.strategy.pomcp.trigger == Some(EventTrigger::NewEnemyTech),
            event,
            "step={step}"
        );
    }
}

#[test]
fn unreachable_capital_cannot_outscore_a_reachable_outpost() {
    let mut v = state(12, 16000);
    let mut g = board(true);
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"site","owner":"red","type":"NAREFN","category":"building","x":30,"y":20,"health":100}));
    for y in 5..36 {
        v["exploredTerrain"]
            .as_array_mut()
            .unwrap()
            .push(json!({"x":5,"y":y,"cells":"g".repeat(40)}));
    }
    let r = Bench::live().step(&mut g, &v);
    assert!(
        !r.op.blocked && r.op.goal.is_some_and(|p| p.d(Cell(30, 20)) <= 9),
        "{:?}",
        r.op.diagnostic()
    );
}

#[test]
fn a_clock_rewind_drops_the_old_army_and_its_strategic_prior() {
    let mut c = Bench::live();
    let mut g = board(false);
    c.step(&mut g, &state(28, 18000));
    let r = c.step(&mut g, &state(10, 8800));
    assert_ne!(r.phase, Phase::Regroup);
    assert_ne!(
        r.strategy.pomcp.trigger,
        Some(EventTrigger::MajorBattleLoss)
    );
    let fresh = Bench::live().step(&mut board(false), &state(10, 8800));
    assert_eq!(r.strategy.report, fresh.strategy.report);
    assert_eq!(r.strategy.pomcp, fresh.strategy.pomcp);
}

#[test]
fn recovery_releases_the_hold_without_repeating_the_loss_event() {
    let mut c = Bench::live();
    let mut g = board(false);
    c.step(&mut g, &state(26, 15984));
    for frame in (16000..16624).step_by(16) {
        let r = c.step(&mut g, &state(12, frame));
        held(&r);
        assert_eq!(
            r.strategy.pomcp.trigger == Some(EventTrigger::MajorBattleLoss),
            frame == 16000,
            "{frame}"
        );
    }
    let r = c.step(&mut g, &state(12, 16640));
    assert_eq!(r.phase, Phase::Advance);
    assert!(
        r.strategy
            .report
            .as_ref()
            .unwrap()
            .roots
            .iter()
            .any(|p| p.maneuvers[0] == Goal::Attack)
    );
    assert!(
        r.op.allocation.now.assault && r.roles.contains(&Role::Advance),
        "{:?} {:?}",
        r.strategy.report,
        r.events
    );
}

#[test]
fn seeing_a_new_ground_target_and_losing_it_invalidate_the_plan_once() {
    let mut c = Bench::live();
    let mut g = board(true);
    for (index, reachable) in [false, true, true, false, false].into_iter().enumerate() {
        let mut v = state(12, 16000 + index as u32 * 16);
        if reachable {
            v["enemies"].as_array_mut().unwrap().push(json!({"id":"site","owner":"red","type":"NAREFN","category":"building","x":30,"y":20,"health":100}));
        }
        for y in 5..36 {
            v["exploredTerrain"]
                .as_array_mut()
                .unwrap()
                .push(json!({"x":5,"y":y,"cells":"g".repeat(40)}));
        }
        let r = c.step(&mut g, &v);
        assert_eq!(r.op.blocked, !reachable, "{index}");
        assert_eq!(
            r.strategy.pomcp.trigger == Some(EventTrigger::RouteChanged),
            matches!(index, 1 | 3),
            "{index} {:?}",
            r.strategy.pomcp.trigger
        );
        if !reachable {
            held(&r);
        }
    }
}
