use super::*;

fn check(game: &[Vec<i64>]) -> Solution {
    let answer = solve(game).expect("a bounded rectangular game");
    assert_eq!(answer.ours.iter().sum::<i64>(), SCALE);
    assert_eq!(answer.theirs.iter().sum::<i64>(), SCALE);
    assert!(
        answer
            .ours
            .iter()
            .chain(&answer.theirs)
            .all(|&v| (0..=SCALE).contains(&v))
    );
    assert_eq!(answer.ours.len(), game.len());
    assert_eq!(answer.theirs.len(), game[0].len());
    assert!(answer.lower <= answer.upper);
    assert!(answer.checked <= 69);
    // Independently calculate the guaranteed value against every pure reply.
    let worst = (0..game[0].len())
        .map(|j| {
            game.iter()
                .zip(&answer.ours)
                .map(|(row, p)| row[j] * p)
                .sum::<i64>()
        })
        .min()
        .unwrap();
    let best = game
        .iter()
        .map(|row| {
            row.iter()
                .zip(&answer.theirs)
                .map(|(v, p)| v * p)
                .sum::<i64>()
        })
        .max()
        .unwrap();
    assert_eq!((answer.lower, answer.upper), (worst, best));
    answer
}

#[test]
fn pure_saddle_dominated_rows_and_duplicate_choices() {
    let game = [vec![6, 4, 5], vec![9, 1, 7], vec![2, 0, 1], vec![6, 4, 5]];
    let r = check(&game);
    assert_eq!(r.ours, [SCALE, 0, 0, 0]);
    assert_eq!(r.theirs, [0, SCALE, 0]);
    assert_eq!(r.pure, 0);
    assert_eq!((r.lower, r.upper), (4 * SCALE, 4 * SCALE));
    let flat = check(&[vec![0; 4], vec![0; 4]]);
    assert_eq!(flat.ours, [SCALE, 0]);
    assert_eq!(flat.checked, 1);
    assert_eq!(check(&[vec![-7]]).lower, -7 * SCALE);
}

#[test]
fn nonuniform_mix_and_opposite_player_have_opposite_values() {
    // Value 6/5. Moving all mass to the more frequent row would guarantee zero.
    let a = check(&[vec![3, 0], vec![0, 2], vec![-1, -2]]);
    let b = check(&[vec![-3, 0, 1], vec![0, -2, 2]]);
    assert_eq!(a.ours, [400000, 600000, 0]);
    assert_eq!(a.theirs, [400000, 600000]);
    assert_eq!((a.lower, a.upper), (1_200_000, 1_200_000));
    assert_eq!((a.lower, a.upper), (-b.upper, -b.lower));
    assert_eq!(a.ours, b.theirs);
    assert_eq!(a.theirs, b.ours);
    let shifted = check(&[vec![-4, -7], vec![-7, -5], vec![-8, -9]]);
    assert_eq!(a.ours, shifted.ours);
    assert_eq!(shifted.lower, a.lower - 7 * SCALE);
}

#[test]
fn rounding_is_visible_and_largest_basis_is_bounded() {
    let cyclic = [vec![0, 1, -1], vec![-1, 0, 1], vec![1, -1, 0]];
    let r = check(&cyclic);
    assert_eq!(r.ours, [333334, 333333, 333333]);
    assert_eq!((r.lower, r.upper), (-1, 1));
    assert_eq!(solve(&cyclic), Some(r));
    let four: Vec<Vec<i64>> = (0..4)
        .map(|i| {
            (0..4)
                .map(|j| if i == j { LIMIT } else { -LIMIT })
                .collect()
        })
        .collect();
    let r = check(&four);
    assert_eq!(r.checked, 69);
    assert_eq!(r.ours, [250000; 4]);
    assert_eq!((r.lower, r.upper), (-LIMIT * SCALE / 2, -LIMIT * SCALE / 2));
}

#[test]
fn small_games_cross_check_against_closed_form() {
    for a in -2..=2_i64 {
        for b in -2..=2_i64 {
            for c in -2..=2_i64 {
                for d in -2..=2_i64 {
                    let m = [vec![a, b], vec![c, d]];
                    let r = check(&m);
                    let pure = a.min(b).max(c.min(d));
                    let cap = a.max(c).min(b.max(d));
                    assert_eq!(m[r.pure].iter().min(), Some(&pure));
                    let (n, q) = if pure == cap {
                        (pure, 1)
                    } else {
                        let f = a + d - b - c;
                        ((a * d - b * c) * f.signum(), f.abs())
                    };
                    assert!(
                        r.lower * q <= n * SCALE && n * SCALE <= r.upper * q,
                        "{m:?}: {r:?}"
                    );
                    assert!(r.upper - r.lower <= 8);
                }
            }
        }
    }
}

#[test]
fn invalid_or_partial_payoffs_have_no_policy_and_do_not_persist() {
    for bad in [
        vec![],
        vec![vec![]],
        vec![vec![1, 2], vec![1]],
        vec![vec![4; 5]],
        vec![vec![1]; 5],
        vec![vec![i64::MIN]],
        vec![vec![LIMIT + 1]],
    ] {
        assert_eq!(solve(&bad), None, "{bad:?}");
    }
    assert_eq!(check(&[vec![8, 3]]).lower, 3 * SCALE);
}
