use super::*;
use serde_json::json;

fn arena_registry() -> Registry {
    Registry {
        stable_units: true,
        ..Default::default()
    }
}

#[test]
fn arena_enables_stable_units_without_an_extension() {
    let mut bot = crate::Bot::default();
    let mut v = observation(0, &[(10, 10, 100), (10, 10, 100)], "E2");
    v["units"][0]["id"] = json!("u1");
    v["units"][1]["id"] = json!("u2");
    bot.decide(&v).unwrap();
    let first = bot.registry.old[0].actor;
    v["tick"] = json!(1);
    v["frame"] = json!(16);
    v["units"].as_array_mut().unwrap().reverse();
    bot.decide(&v).unwrap();
    assert_eq!(bot.registry.old[1].actor, first);
}

#[test]
fn stable_units_survive_overlap_but_not_replacement_or_missing_observations() {
    let mut registry = arena_registry();
    let mut read = |tick: u32, units: &[(&str, i32)]| {
        let mut v = observation(tick * 16, &vec![(10, 10, 100); units.len()], "E2");
        for (u, &(id, x)) in v["units"].as_array_mut().unwrap().iter_mut().zip(units) {
            u["id"] = json!(id);
            u["x"] = json!(x);
        }
        let w = World::read(&v).unwrap();
        let f = registry.advance(&w, &Book::default());
        w.units
            .iter()
            .map(|&u| {
                let id = f.id(u);
                (id, f.previous.contains_key(&id), f.fresh(id))
            })
            .collect::<Vec<_>>()
    };
    let start = read(0, &[("u1", 10), ("u2", 11)]);
    let folded = read(1, &[("u2", 10), ("u1", 10)]);
    assert_eq!(
        folded,
        [(start[1].0, true, false), (start[0].0, true, false)]
    );
    let replacement = read(2, &[("u1", 11), ("u3", 10)]);
    assert_eq!(replacement[0].0, start[0].0);
    assert!(replacement[1].2 && replacement[1].0 != start[1].0);
    let returned = read(3, &[("u2", 10)]);
    assert!(returned[0].2 && returned[0].0 != start[1].0);
    let jumped = read(5, &[("u2", 10)]);
    assert!(jumped[0].2);
    assert_eq!(read(6, &[("u2", 11)])[0], (jumped[0].0, true, false));
}

#[test]
fn stable_units_require_continuous_ownership_and_type() {
    let mut registry = arena_registry();
    for (tick, (code, kind, continued)) in [
        ("E2", "snapshot", false),
        ("E2", "interval", true),
        ("E2", "gap", false),
        ("E2", "interval", true),
        ("E1", "interval", false),
        ("E1", "interval", true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut v = observation(tick as u32 * 16, &[(10, 10, 100)], code);
        v["units"][0]["id"] = json!("u7");
        v["identityEvents"] = json!([{"kind":kind,"frame":tick.saturating_sub(1)*16}]);
        let w = World::read(&v).unwrap();
        let f = registry.advance(&w, &Book::default());
        assert_eq!(f.retained(f.id(w.units[0])), continued, "step {tick}: {v}");
    }
}

#[test]
fn stable_units_reset_on_an_incomplete_identity_interval_then_recover() {
    for broken in [
        json!([]),
        json!([{"kind":"interval","frame":12}]),
        json!(null),
    ] {
        let mut registry = arena_registry();
        for (i, events) in [
            json!([{"kind":"snapshot","frame":0}]),
            broken.clone(),
            json!([{"kind":"interval","frame":16}]),
        ]
        .into_iter()
        .enumerate()
        {
            let mut v = observation(i as u32 * 16, &[(10, 10, 100)], "E2");
            v["units"][0]["id"] = json!("u1");
            if !events.is_null() {
                v["identityEvents"] = events;
            }
            let w = World::read(&v).unwrap();
            let f = registry.advance(&w, &Book::default());
            assert_eq!(f.retained(f.id(w.units[0])), i == 2, "{broken} step {i}");
        }
    }
}

#[test]
fn stable_units_and_anonymous_peers_do_not_exchange_histories() {
    for (first, second) in [("u1", "other"), ("other", "u1"), ("u1", "u2")] {
        let mut registry = arena_registry();
        for (frame, name) in [(0, first), (16, second)] {
            let mut v = observation(frame, &[(10, 10, 100)], "HTNK");
            v["units"][0]["id"] = json!(name);
            let w = World::read(&v).unwrap();
            let f = registry.advance(&w, &Book::default());
            assert!(f.fresh(f.id(w.units[0])), "{first} -> {second}");
        }
    }
}

fn matching(cost: &[Vec<i32>]) -> Option<Vec<Option<usize>>> {
    assignment(cost).map(|pairs| {
        pairs
            .into_iter()
            .map(|p| (!p.tied).then_some(p.col))
            .collect()
    })
}

#[test]
fn agrees_with_exhaustive_three_way_matching_including_disconnected_and_tied_inputs() {
    let variants = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for bits in 0..3u32.pow(9) {
        let mut x = bits;
        let mut costs = vec![vec![0; 3]; 3];
        for c in costs.iter_mut().flatten() {
            *c = [0, 1, INF][(x % 3) as usize];
            x /= 3;
        }
        let total = |k: &[usize; 3]| costs[0][k[0]] + costs[1][k[1]] + costs[2][k[2]];
        let minimum = variants.iter().map(total).min().unwrap();
        let best = variants
            .iter()
            .filter(|k| total(k) == minimum)
            .collect::<Vec<_>>();
        let expected = (minimum < INF).then(|| {
            (0..3)
                .map(|i| {
                    best.iter()
                        .all(|q| q[i] == best[0][i])
                        .then_some(best[0][i])
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(matching(&costs), expected, "{costs:?}");
    }
}
#[test]
fn crowded_or_malformed_matrices_are_bounded() {
    assert!(matching(&[]).is_none());
    assert!(matching(&[vec![1], vec![2]]).is_none());
    assert!(matching(&vec![vec![1; SIDE + 1]; SIDE + 1]).is_none());
    assert_eq!(
        matching(&vec![vec![1; SIDE]; SIDE]).unwrap(),
        vec![None; SIDE]
    );
    let mut costs = vec![vec![8; SIDE]; SIDE];
    for (i, row) in costs.iter_mut().enumerate() {
        row[i] = 0;
    }
    assert_eq!(
        matching(&costs).unwrap(),
        (0..SIDE).map(Some).collect::<Vec<_>>()
    );
}
fn observation(now: u32, positions: &[(i32, i32, i32)], code: &str) -> serde_json::Value {
    let category = if matches!(code, "E1" | "E2" | "INIT" | "SENGINEER") {
        "infantry"
    } else {
        "vehicle"
    };
    let units = positions
        .iter()
        .enumerate()
        .map(|(i, (x, y, h))| {
            json!({
                "type":code,"id":format!("a{now}_{i}"),"x":x,"y":y,"category":category,"health":h
            })
        })
        .collect::<Vec<_>>();
    json!({"tick":now/16,"frame":now,"rally":[8,7],"units":units,"buildings":[],
        "actions":[],"production":[],"terrain":[],"enemies":[],"neutralBuildings":[]})
}
fn track(r: &mut Registry, now: u32, positions: &[(i32, i32, i32)], code: &str) -> Vec<Actor> {
    let view = observation(now, positions, code);
    let w = World::read(&view).unwrap();
    let f = r.advance(&w, &Book::default());
    w.units.iter().map(|&u| f.current(u).unwrap()).collect()
}
#[test]
fn a_file_moving_through_previous_positions_keeps_its_own_heading() {
    let mut r = Registry::default();
    let initial = track(
        &mut r,
        0,
        &[(5, 8, 100), (6, 8, 100), (7, 8, 100), (8, 8, 100)],
        "HTNK",
    );
    let shifted = track(
        &mut r,
        16,
        &[(7, 8, 100), (6, 8, 100), (9, 8, 100), (8, 8, 100)],
        "HTNK",
    );
    assert_eq!(shifted, [initial[1], initial[0], initial[3], initial[2]]);
    assert_eq!(&r.matching[0..3], &[1, 4, 4]);
    assert_eq!(
        track(
            &mut r,
            32,
            &[(7, 8, 85), (8, 8, 100), (9, 8, 100), (10, 8, 100)],
            "HTNK"
        ),
        initial
    );
    assert_eq!(
        track(
            &mut r,
            48,
            &[(7, 8, 85), (8, 8, 100), (9, 8, 100), (10, 8, 100)],
            "HTNK"
        ),
        initial
    );
}
#[test]
fn equal_optimum_splits_only_the_ambiguous_actors_and_skips_disappearances() {
    let mut r = Registry::default();
    let first = track(&mut r, 0, &[(7, 8, 80), (9, 8, 80), (10, 8, 55)], "MTNK");
    let next = track(&mut r, 16, &[(8, 7, 80), (8, 9, 80), (10, 8, 55)], "MTNK");
    assert_eq!(next[2], first[2]);
    assert!(!first.contains(&next[0]) && !first.contains(&next[1]));
    assert_eq!(r.matching[3], 2);
    let end = track(&mut r, 32, &[(8, 8, 80)], "MTNK");
    assert!(!next.contains(&end[0]));
    assert_eq!(r.matching, [0; 5]);
    let stale = track(&mut r, 500, &[(8, 8, 80)], "MTNK");
    assert_ne!(stale, end);
}
#[test]
fn one_missing_peer_never_forces_a_global_swap_or_bridges_a_gap() {
    for code in ["HTNK", "CMIN"] {
        let mut r = Registry::default();
        let first = track(&mut r, 16, &[(5, 9, 85), (6, 9, 75), (7, 9, 100)], code);
        let next = track(&mut r, 32, &[(8, 9, 80), (6, 9, 75)], code);
        assert_eq!(r.matching, [0; 5]);
        assert_eq!(next[1], first[1]);
        track(&mut r, 48, &[], code);
        let last = track(&mut r, 64, &[(6, 9, 75)], code);
        assert_ne!(last[0], first[1]);
    }
}
#[test]
fn large_formation_uses_local_evidence_past_the_old_size_limit() {
    let mut r = Registry::default();
    let launch = (0..320)
        .map(|i| (7 + 12 * (i % 32), 4 + 12 * (i / 32), 100))
        .collect::<Vec<_>>();
    let a = track(&mut r, 0, &launch, "E1");
    let mut shifted = launch
        .iter()
        .rev()
        .map(|(x, y, h)| (x + 1, *y, *h))
        .collect::<Vec<_>>();
    let b = track(&mut r, 16, &shifted, "E1");
    for i in 0..320 {
        assert_eq!(b[i], a[319 - i], "column {i}");
    }
    // Local occlusion cannot donate a track to either overlapping infantryman.
    shifted[90] = shifted[89];
    let c = track(&mut r, 32, &shifted, "E1");
    assert_eq!(c[88], b[88]);
    assert!(!b.contains(&c[89]) && !b.contains(&c[90]));
    assert_ne!(c[89], c[90]);
    let d = track(&mut r, 48, &launch, "E1");
    let e = track(&mut r, 64, &launch, "E1");
    assert_eq!(d, e);
    assert_ne!(track(&mut r, 320, &launch, "E1"), e);
}

#[test]
fn ablation_disables_all_multiway_reassignments() {
    let mut r = Registry {
        disable_motion: true,
        ..Default::default()
    };
    let first = track(&mut r, 16, &[(5, 9, 95), (6, 9, 95), (7, 9, 95)], "HTNK");
    let next = track(&mut r, 32, &[(6, 9, 95), (7, 9, 95), (8, 9, 95)], "HTNK");
    assert_eq!(r.matching, [0; 5]);
    assert_ne!(next, first);
}

#[test]
fn a_seven_man_column_marches_out_without_losing_the_rest_of_the_company() {
    let crowd = |step| {
        let mut rows = (0..21)
            .map(|i| {
                let x = if i < 7 { 20 + step } else { 12 };
                (x, 20 + i / 3, 100)
            })
            .collect::<Vec<_>>();
        if step % 2 != 0 {
            rows.reverse();
        }
        rows
    };
    for code in ["E1", "E2", "INIT"] {
        let mut baseline = Registry {
            disable_motion: true,
            ..Default::default()
        };
        let first = track(&mut baseline, 7008, &crowd(0), code);
        let next = track(&mut baseline, 7024, &crowd(1), code);
        // One soldier is alone in his cell, the rest move in pairs or triples.
        assert_eq!(
            next.iter().filter(|id| first.contains(id)).count(),
            1,
            "{code}"
        );
        let mut r = Registry::default();
        let first = track(&mut r, 7008, &crowd(0), code);
        for step in 1..=6 {
            let rows = crowd(step);
            let next = track(&mut r, 7008 + 16 * step as u32, &rows, code);
            let retained = next.iter().filter(|id| first.contains(id)).count();
            assert_eq!(retained, 21, "{code} step={step}");
            for (id, (x, _, _)) in next.iter().zip(&rows) {
                assert_eq!(first[..7].contains(id), *x > 12, "{code} step={step}");
            }
        }
    }
}

#[test]
fn changing_headcount_uses_only_the_available_local_slots() {
    let mut r = Registry::default();
    let first = track(&mut r, 0, &[(20, 8, 100); 3], "E2");
    let mut now = vec![(21, 8, 100); 2];
    now.push((35, 8, 100));
    let second = track(&mut r, 16, &now, "E2");
    assert!(second[..2].iter().all(|a| first.contains(a)));
    assert!(!first.contains(&second[2]));
    let third = track(&mut r, 32, &[(22, 8, 100); 3], "E2");
    assert_eq!(third.iter().filter(|a| second[..2].contains(a)).count(), 2);
    assert_eq!(third.iter().filter(|a| first.contains(a)).count(), 2);
}

#[test]
fn slots_preserve_membership_without_faking_an_individual_history_or_birth() {
    let mut r = Registry::default();
    let initial = track(&mut r, 0, &[(8, 8, 100); 2], "E2");
    let view = observation(16, &[(7, 8, 100), (9, 8, 100), (30, 8, 100)], "E2");
    let w = World::read(&view).unwrap();
    let f = r.advance(&w, &Book::default());
    for &id in &initial {
        assert!(f.get(id).is_some_and(|u| u.id.starts_with("a16_")));
        assert!(!f.previous.contains_key(&id));
        assert!(f.retained(id) && f.slot_only(id));
        assert!(!f.fresh(id));
    }
    assert!(f.fresh(f.id(w.units[2])));
    assert!(!f.retained(f.id(w.units[2])));
    assert!(r.old.iter().all(|s| s.delta.is_none()));
    let view = observation(32, &[(9, 8, 100), (7, 8, 100)], "E2");
    let w = World::read(&view).unwrap();
    let f = r.advance(&w, &Book::default());
    assert!(
        initial
            .iter()
            .all(|a| f.previous.contains_key(a) && !f.slot_only(*a))
    );
}

#[test]
fn stale_missing_or_specialist_observations_do_not_carry_slots() {
    for case in ["ablate", "gap", "specialist", "rank", "unknown_hp", "loss"] {
        let mut r = Registry {
            disable_motion: case == "ablate",
            ..Default::default()
        };
        let code = if case == "specialist" {
            "SENGINEER"
        } else {
            "E2"
        };
        let first = track(&mut r, 0, &[(8, 8, 100); 3], code);
        if case == "loss" {
            track(&mut r, 16, &[], code);
        }
        let mut view = observation(
            if matches!(case, "gap" | "loss") {
                32
            } else {
                16
            },
            &[(9, 8, 100); 3],
            code,
        );
        if case == "rank" {
            view["units"][0]["veterancy"] = json!(1);
        }
        if case == "unknown_hp" {
            view["units"][0]["health"] = serde_json::Value::Null;
        }
        let w = World::read(&view).unwrap();
        let f = r.advance(&w, &Book::default());
        assert!(!first.contains(&f.id(w.units[0])), "{case}");
        if case != "rank" {
            assert!(first.iter().all(|&id| f.get(id).is_none()), "{case}");
        }
    }
}

#[test]
fn a_full_wave_fits_and_an_over_budget_blob_cannot_suppress_armor_tracking() {
    let mut r = Registry::default();
    let first = track(&mut r, 0, &[(8, 8, 100); 42], "E2");
    let second = track(&mut r, 16, &[(9, 8, 100); 42], "E2");
    assert_eq!(first, second);
    let mut r = Registry::default();
    for step in 0..2 {
        let mut view = observation(step * 16, &[(12, 12, 100); 65], "E2");
        for i in 0..4 {
            view["units"].as_array_mut().unwrap().push(json!({
                "id":format!("tank{step}_{i}"),"type":"HTNK","category":"vehicle",
                "x":20+step+i,"y":12,"health":100
            }));
        }
        let w = World::read(&view).unwrap();
        let f = r.advance(&w, &Book::default());
        if step > 0 {
            assert_eq!(r.matching, [1, 4, 4, 0, 1]);
            assert!(w.units[..65].iter().all(|&u| f.fresh(f.id(u))));
            assert!(w.units[65..].iter().all(|&u| !f.fresh(f.id(u))));
        }
    }
}
