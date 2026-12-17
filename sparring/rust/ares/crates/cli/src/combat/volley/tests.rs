//! Packet ordering is independent of player IDs and frame aliases.
use super::*;
use crate::rules::tests::compile;
use serde_json::json;

fn exercise(override_rules: &str, test: impl FnOnce(Fighter, OptionHit)) {
    let book = compile(override_rules);
    let view = json!({"tick":0,"frame":0,"maxOrdersPerStep":4,"rally":[10,10],
        "units":[{"id":"lead","type":"APOC","category":"vehicle","x":8,"y":8,"health":100}],
        "enemies":[{"id":"target","owner":"rival","type":"APOC","category":"vehicle","x":12,"y":8,"health":40}],
        "actions":[{"id":"fire","kind":"attack","unit":"lead","target":"target"}],
        "buildings":[],"neutralBuildings":[],"production":[],"terrain":[],"exploredTerrain":[]});
    let w = World::read(&view).unwrap();
    let policy = Policy::default();
    let intel = Intel::read(&w, &book, policy);
    let u = w.units[0];
    let stats = book.profile(u);
    let targets = attack(&book, u, stats, &w, &intel, policy);
    let chosen = targets[0];
    test(
        Fighter {
            id: Actor(1),
            u,
            stats,
            targets,
            ready: 0,
            cross: false,
        },
        chosen,
    )
}

#[test]
fn a_later_impact_does_not_reserve_a_target_against_an_earlier_shot() {
    exercise("[AudioVisual]\nGravity=6\n[P]\nArcing=yes", |mut f, c| {
        let a = shot(&f, c, true).unwrap();
        assert_eq!(a.time, 14);
        f.ready = 3;
        let b = shot(&f, c, true).unwrap();
        assert_eq!(b.time, 17);
        let mut reservations = Budget::default();
        reservations.book(b);
        assert_eq!(reservations.due(a), 0);
        assert_eq!(reservations.due(b), b.amount);
        assert_eq!(shot(&f, c, false).unwrap().time, 3);
    });
}

#[test]
fn split_fire_uses_the_selected_secondary_when_the_primary_is_inaccurate() {
    exercise("[P]\nInaccurate=yes\n[AA]\nInviso=yes", |mut f, mut c| {
        f.stats.primary.inaccurate = true;
        assert!(shot(&f, c, true).is_none());
        c.t.stats.air = true;
        c.h = f.stats.hit(&c.t.stats);
        let aa = shot(&f, c, true).unwrap();
        assert_eq!(aa.time, 0);
        assert!(aa.amount > 0);
        f.stats.secondary.spawner = true;
        assert!(shot(&f, c, true).is_none());
    });
}

#[test]
fn future_rounds_are_not_a_lump_sum_on_the_first_impact() {
    for (rule, intervals, release) in [
        ("", [5, 5, 5], 52),
        (
            "[APOC]\nBurstDelay0=2\nBurstDelay1=11\nBurstDelay2=0",
            [2, 11, 1],
            54,
        ),
    ] {
        exercise(
            &format!("[Gun]\nBurst=4\n[P]\nInviso=yes\n{rule}"),
            |f, c| {
                let q = shot(&f, c, true).unwrap();
                assert_eq!(q.intervals, intervals);
                assert_eq!(cycle(f.stats, c.h), release);
                let mut budget = Budget::default();
                budget.book(q);
                assert_eq!(budget.due(q), c.h.damage);
                let mut at = q.time;
                for (k, dt) in intervals.into_iter().enumerate() {
                    at += dt;
                    assert_eq!(
                        budget.due(Shot { time: at - 1, ..q }),
                        c.h.damage * (k as i32 + 1)
                    );
                    assert_eq!(
                        budget.due(Shot { time: at, ..q }),
                        c.h.damage * (k as i32 + 2)
                    );
                }
            },
        )
    }
}
