use super::*;
fn grid(rows: &[&str]) -> Graph {
    let tiles = rows
        .iter()
        .flat_map(|r| {
            r.bytes().map(|x| Tile {
                domain: match x {
                    b'#' => None,
                    b'w' => Some(Domain::Water),
                    _ => Some(Domain::Ground),
                },
                elevation: match x {
                    b'H' => 3,
                    b'L' => 1,
                    _ => 0,
                },
                bridge: x == b'=',
            })
        })
        .collect::<Vec<_>>();
    Graph::build(rows[0].len(), rows.len(), &tiles).unwrap()
}

#[test]
fn narrow_corridor_splits_a_plain_but_preserves_the_path() {
    for (case, rows, expected) in [
        (
            "throat",
            [
                "...###...",
                "...###...",
                ".........",
                "...###...",
                "...###...",
            ],
            true,
        ),
        (
            "broad",
            [
                "...###...",
                ".........",
                ".........",
                ".........",
                "...###...",
            ],
            false,
        ),
        (
            "two",
            [
                "...###...",
                ".........",
                ".........",
                "...###...",
                "...###...",
            ],
            true,
        ),
    ] {
        let g = grid(&rows);
        let left = g.at((1, 2)).unwrap();
        let right = g.at((7, 2)).unwrap();
        let mid = g.at((4, 2)).unwrap();
        assert_eq!(g.regions[mid].gate, expected, "{case} {rows:?}");
        assert_eq!(left != right, expected, "{case}");
        let r = g.routes(&[left], &vec![0; g.regions.len()]).unwrap();
        let route = r.reverse_path(right).collect::<Vec<_>>();
        assert!(route.contains(&mid), "{case} {route:?}");
        assert_eq!(route.last(), Some(&left));
        for (i, v) in g.regions.iter().enumerate() {
            assert_eq!(g.at(v.center), Some(i));
        }
    }
}

#[test]
fn cliffs_seas_islands_and_broken_bridge_have_distinct_connections() {
    for (row, connected) in [
        ("..ww..", false),
        ("..==..", true),
        ("..HH..", false),
        ("..LL..", true),
        ("..=#..", false),
    ] {
        let g = grid(&[row]);
        let a = g.at((0, 0)).unwrap();
        let b = g.at((5, 0)).unwrap();
        assert_eq!(
            g.regions[a].component == g.regions[b].component,
            connected,
            "{row}"
        );
        assert_eq!(
            g.routes(&[a], &vec![0; g.regions.len()])
                .unwrap()
                .get(b)
                .is_some(),
            connected
        );
    }
    let g = grid(&["..ww..", "..ww.."]);
    assert_eq!(g.components, 3);
    assert!(g.anchor((2, 0), Domain::Ground, 6).is_none());
    assert!(g.anchor((1, 0), Domain::Water, 1).is_none());
    assert!(g.anchor((3, 1), Domain::Water, 0).is_some());
    assert_eq!(g.at((6, 0)), None);
}

#[test]
fn avoid_exposed_crossing_and_reuse_when_safe() {
    let g = grid(&["...===...", "...###...", "...###...", "...===..."]);
    let left = g.at((1, 1)).unwrap();
    let right = g.at((7, 1)).unwrap();
    let a = g.at((4, 0)).unwrap();
    let b = g.at((4, 3)).unwrap();
    assert!(g.regions[a].bridge && g.regions[b].bridge);
    for (cost, goal) in [([0, 7200], a), ([4000, 0], b), ([0, 9000], a)] {
        let mut v = vec![0; g.regions.len()];
        v[a] = cost[0];
        v[b] = cost[1];
        let path = g.routes(&[left], &v).unwrap();
        assert!(path.reverse_path(right).any(|i| i == goal), "{cost:?}");
        assert_eq!(path.get(right).unwrap().risk, 0);
    }
}
#[test]
fn invalid_topography_and_budget_exhaustion_do_not_authorize_a_route() {
    assert!(Graph::build(0, 0, &[]).is_none());
    assert!(Graph::build(513, 1, &[Tile::default(); 513]).is_none());
    assert!(Graph::build(3, 3, &[]).is_none());
    let tiles = (0..512 * 80)
        .map(|i| Tile {
            domain: ((i % 512 + i / 512) % 2 == 0).then_some(Domain::Ground),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    assert!(Graph::build(512, 80, &tiles).is_none());
    let g = grid(&["."]);
    assert!(g.routes(&[1], &[0]).is_none());
    assert!(g.routes(&[0], &[-1]).is_none());
    assert!(g.routes(&[], &[1]).unwrap().get(0).is_none());
    assert!(g.anchor((u16::MAX, 0), Domain::Ground, u16::MAX).is_none());
}

#[test]
fn safe_shelters_can_beat_a_nearer_unprotected_outpost() {
    let g = grid(&["...===...===..."]);
    let a = g.at((1, 0)).unwrap();
    let start = g.at((6, 0)).unwrap();
    let b = g.at((13, 0)).unwrap();
    let risk = vec![0; g.regions.len()];
    for (penalty, goal) in [(0, a), (30, b), (0, a)] {
        let path = g
            .routes_from([(a, penalty), (b, 0)].into_iter(), &risk)
            .unwrap();
        assert_eq!(path.reverse_path(start).last(), Some(goal));
    }
    assert!(
        g.routes_from([(usize::MAX, 0)].into_iter(), &risk)
            .is_none()
    );
}
