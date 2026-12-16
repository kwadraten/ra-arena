use super::*;
use serde_json::json;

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
fn track(r: &mut Registry, now: u32, positions: &[(i32, i32, i32)], code: &str) -> Vec<Actor> {
    let units=positions.iter().enumerate().map(|(i,(x,y,h))|json!({"type":code,"id":format!("a{now}_{i}"),"x":x,"y":y,"category":"vehicle","health":h})).collect::<Vec<_>>();
    let view = json!({"tick":now/16,"frame":now,"rally":[8,7],"units":units,"buildings":[],
        "actions":[],"production":[],"terrain":[],"enemies":[],"neutralBuildings":[]});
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
