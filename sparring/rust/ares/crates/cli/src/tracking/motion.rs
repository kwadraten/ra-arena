//! Joint correspondence for balanced traffic. Each connected component
//! shares all plausible edges with the greedy matcher. No forced link when
//! units disappear, or when two equally good assignments disagree.
use super::*;
const SIDE: usize = 32;
const INF: i32 = 1_000_000;

#[derive(Default)]
pub(super) struct Edges {
    now: Vec<Vec<(usize, i32)>>,
    then: Vec<Vec<usize>>,
    count: usize,
}
fn armor(s: &str) -> bool {
    crate::economy::TANK.contains(&s)
        || crate::knowledge::contains_code(crate::knowledge::CodeSet::MotionArmor, s)
}
impl Edges {
    pub(super) fn observe(&mut self, old: &[Seen], w: &World, i: usize, j: usize, d: i32) {
        let u = w.units[i];
        if self.count > 4096 || !armor(u.code) {
            return;
        }
        if self.count == 0 {
            self.now.resize_with(w.units.len(), Vec::new);
            self.then.resize_with(old.len(), Vec::new);
        }
        let s = &old[j];
        // A health increase is possible (repair, veteran promotion). Avoid
        // preferring it to a similarly plausible trajectory with intact HP.
        let rank = num(u.raw, "veterancy").unwrap_or_default();
        let h = s.hp.zip(u.hp).map_or(0, |(a, b)| {
            let change = ((a - b).abs() / 5).min(18);
            3 * change + if b > a + 5 && rank == s.rank { 24 } else { 0 }
        });
        let direction = s.delta.map_or(0, |Cell(x, y)| {
            let err = u.pos.d(Cell(s.pos.0 + x, s.pos.1 + y));
            2 * err.min(5)
        });
        let c = 8 * d + h + direction;
        self.now[i].push((j, c));
        self.then[j].push(i);
        self.count += 1;
    }
    pub(super) fn solve(&self, w: &World, old: &[Seen], ids: &mut [Option<usize>]) -> [u32; 5] {
        let mut counts = [0; 5];
        if self.count == 0 {
            return counts;
        }
        if self.count > 4096 {
            counts[4] = 1;
            return counts;
        }
        let mut visited = vec![false; self.now.len()];
        let mut used = vec![false; self.then.len()];
        for seed in 0..self.now.len() {
            if visited[seed] || self.now[seed].is_empty() {
                continue;
            }
            let mut new = vec![seed];
            let mut prior = Vec::new();
            visited[seed] = true;
            let mut k = 0;
            while k < new.len() {
                for &(j, _) in &self.now[new[k]] {
                    if used[j] {
                        continue;
                    }
                    used[j] = true;
                    prior.push(j);
                    for &i in &self.then[j] {
                        if !visited[i] {
                            new.push(i);
                            visited[i] = true;
                        }
                    }
                }
                k += 1;
            }
            let n = new.len();
            if n != prior.len() || n < 2 {
                continue;
            }
            if n > SIDE {
                counts[4] += 1;
                continue;
            }
            if new.iter().any(|&i| w.units[i].hp.is_none())
                || prior.iter().any(|&j| old[j].hp.is_none())
            {
                continue;
            }
            let mut costs = vec![vec![INF; n]; n];
            for (r, &i) in new.iter().enumerate() {
                for &(j, c) in &self.now[i] {
                    if let Some(col) = prior.iter().position(|&p| p == j) {
                        costs[r][col] = c;
                    }
                }
            }
            let Some(unique) = matching(&costs) else {
                continue;
            };
            counts[0] += 1;
            for (&i, choice) in new.iter().zip(unique) {
                let tracked = choice.map(|col| prior[col]);
                if tracked.is_some() {
                    counts[1] += 1;
                } else {
                    counts[3] += 1;
                }
                if ids[i] != tracked && tracked.is_some() {
                    counts[2] += 1;
                }
                ids[i] = tracked;
            }
        }
        counts
    }
}

// Hungarian shortest augmenting paths. All equal-optimum perfect matches
// lie in the zero reduced-cost graph. With the chosen pairs contracted,
// a directed cycle is exactly an alternative assignment for those actors.
fn matching(cost: &[Vec<i32>]) -> Option<Vec<Option<usize>>> {
    let n = cost.len();
    if !(1..=SIDE).contains(&n) || cost.iter().any(|row| row.len() != n) {
        return None;
    }
    let mut u = [0; SIDE + 1];
    let mut v = [0; SIDE + 1];
    let mut row = [0; SIDE + 1];
    let mut way = [0; SIDE + 1];
    for i in 1..=n {
        row[0] = i;
        let mut j = 0;
        let mut min = [INF; SIDE + 1];
        let mut seen = [false; SIDE + 1];
        loop {
            seen[j] = true;
            let r = row[j];
            let mut step = INF;
            let mut next = 0;
            for col in 1..=n {
                if seen[col] {
                    continue;
                }
                let c = cost[r - 1][col - 1];
                if c < INF && c - u[r] - v[col] < min[col] {
                    min[col] = c - u[r] - v[col];
                    way[col] = j;
                }
                if min[col] < step {
                    step = min[col];
                    next = col;
                }
            }
            if step == INF {
                return None;
            }
            for col in 0..=n {
                if seen[col] {
                    u[row[col]] += step;
                    v[col] -= step;
                } else if min[col] != INF {
                    min[col] -= step;
                }
            }
            j = next;
            if row[j] == 0 {
                break;
            }
        }
        while j != 0 {
            let prev = way[j];
            row[j] = row[prev];
            j = prev;
        }
    }
    let mut graph = [0u32; SIDE];
    let mut result = vec![None; n];
    for col in 1..=n {
        let target = row[col] - 1;
        result[target] = Some(col - 1);
        for (i, c) in cost.iter().enumerate() {
            if i != target && c[col - 1] < INF && c[col - 1] == u[i + 1] + v[col] {
                graph[i] |= 1 << target;
            }
        }
    }
    for k in 0..n {
        let found = graph[k];
        for edges in &mut graph[..n] {
            if *edges & (1 << k) != 0 {
                *edges |= found;
            }
        }
    }
    for (i, r) in result.iter_mut().enumerate() {
        if graph[i] & (1 << i) != 0 {
            *r = None;
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests;
