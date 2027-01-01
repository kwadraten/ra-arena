//! Zero-sum games of at most four choices per side. Enumerate pairs of
//! bases in index order. Each candidate equalizes the other basis, then
//! must satisfy all off-basis inequalities. A degenerate basis may put
//! zero weight on some of its members.
use std::cmp::Reverse;

const LIMIT: i64 = 100_000_000;
pub(super) const SCALE: i64 = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Solution {
    /// Pure row with the largest worst-case return.
    pub pure: usize,
    /// Nonnegative probabilities in millionths. Neither side is sampled.
    pub ours: Vec<i64>,
    pub theirs: Vec<i64>,
    /// Guarantees of the rounded distributions, in millionths of a credit.
    pub lower: i64,
    pub upper: i64,
    pub checked: usize,
}

fn subsets(size: usize, count: usize) -> impl Iterator<Item = Vec<usize>> {
    (1_usize..1 << size)
        .filter(move |mask| mask.count_ones() as usize == count)
        .map(move |mask| (0..size).filter(|i| mask & (1 << i) != 0).collect())
}

fn determinant(m: [[i128; 3]; 3], n: usize) -> i128 {
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    match n {
        0 => 1,
        1 => a,
        2 => a * e - b * d,
        _ => a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g),
    }
}

/// A null vector of the payoff differences is given by signed minors.
/// A minor is at most 6*(2*LIMIT)^3. Dot products, including against
/// extreme off-basis payoffs, therefore fit comfortably in i128.
fn weights(
    game: &[Vec<i64>],
    basis: &[usize],
    replies: &[usize],
    column: bool,
) -> Option<[i128; 4]> {
    let entry = |i: usize, j: usize| i128::from(if column { game[j][i] } else { game[i][j] });
    let mut v = [0; 4];
    for (k, &omitted) in basis.iter().enumerate() {
        let mut m = [[0; 3]; 3];
        for (r, &j) in replies.iter().skip(1).enumerate() {
            for (c, &i) in basis.iter().filter(|&&i| i != omitted).enumerate() {
                m[r][c] = entry(i, j) - entry(i, replies[0]);
            }
        }
        let minor = determinant(m, basis.len() - 1);
        v[omitted] = if k % 2 == 0 { minor } else { -minor };
    }
    if v.iter().all(|&p| p <= 0) {
        v = v.map(|p| -p);
    }
    if v.iter().any(|&p| p < 0) || v == [0; 4] {
        return None;
    }
    let value = |j| basis.iter().map(|&i| v[i] * entry(i, j)).sum::<i128>();
    let target = value(replies[0]);
    let count = if column { game.len() } else { game[0].len() };
    (0..count)
        .all(|j| {
            if column {
                value(j) <= target
            } else {
                value(j) >= target
            }
        })
        .then_some(v)
}

fn quantize(weights: &[i128]) -> Vec<i64> {
    let total = weights.iter().sum::<i128>();
    let scaled = |i: usize| weights[i] * i128::from(SCALE);
    let mut order = (0..weights.len()).collect::<Vec<_>>();
    let mut mix = order
        .iter()
        .map(|&i| (scaled(i) / total) as i64)
        .collect::<Vec<_>>();
    order.sort_by_key(|&i| (Reverse(scaled(i) % total), i));
    let remaining = SCALE - mix.iter().sum::<i64>();
    for &i in order.iter().take(remaining as usize) {
        mix[i] += 1;
    }
    mix
}

pub(super) fn solve(game: &[Vec<i64>]) -> Option<Solution> {
    let m = game.len();
    let n = game.first()?.len();
    if m > 4
        || !(1..=4).contains(&n)
        || game
            .iter()
            .any(|row| row.len() != n || row.iter().any(|x| !(-LIMIT..=LIMIT).contains(x)))
    {
        return None;
    }
    let pure = (0..m).max_by_key(|&i| (game[i].iter().min(), Reverse(i)))?;
    let mut checked = 0;
    for k in 1..=m.min(n) {
        for rows in subsets(m, k) {
            for cols in subsets(n, k) {
                checked += 1;
                let Some(x) = weights(game, &rows, &cols, false) else {
                    continue;
                };
                let Some(y) = weights(game, &cols, &rows, true) else {
                    continue;
                };
                let ours = quantize(&x[..m]);
                let theirs = quantize(&y[..n]);
                let lower = (0..n)
                    .map(|j| (0..m).map(|i| ours[i] * game[i][j]).sum())
                    .min()?;
                let upper = (0..m)
                    .map(|i| (0..n).map(|j| theirs[j] * game[i][j]).sum())
                    .max()?;
                return Some(Solution {
                    pure,
                    ours,
                    theirs,
                    lower,
                    upper,
                    checked,
                });
            }
        }
    }
    None
}

#[cfg(test)]
mod tests;
