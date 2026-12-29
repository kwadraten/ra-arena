//! One matcher for vehicles and basic infantry, using the same plausible
//! edges as the greedy passes. Only rifle companies have replaceable slots.
use super::*;
const SIDE: usize = u64::BITS as usize;
const EDGE_LIMIT: usize = 4096;
const INF: i32 = 1_000_000;

#[derive(Default)]
pub(super) struct Edges {
    now: Vec<Vec<(usize, i32)>>,
    then: Vec<Vec<usize>>,
    // A large infantry crowd must not consume the vehicle budget.
    count: [usize; 2],
}
fn infantry(code: &str) -> bool {
    crate::knowledge::BASIC_INFANTRY_CODES.contains(&code)
}
fn armor(s: &str) -> bool {
    crate::economy::TANK.contains(&s)
        || crate::knowledge::contains_code(crate::knowledge::CodeSet::MotionArmor, s)
}
impl Edges {
    pub(super) fn observe(&mut self, old: &[Seen], w: &World, i: usize, j: usize, d: i32) {
        let u = w.units[i];
        let foot = infantry(u.code);
        let count = &mut self.count[usize::from(foot)];
        if *count > EDGE_LIMIT || (!foot && !armor(u.code)) {
            return;
        }
        if self.now.is_empty() {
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
        *count += 1;
    }
    pub(super) fn solve(
        &self,
        w: &World,
        old: &[Seen],
        ids: &mut [Option<usize>],
        slots: &mut [bool],
    ) -> [u32; 5] {
        let mut counts = [0; 5];
        counts[4] = self.count.iter().filter(|&&n| n > EDGE_LIMIT).count() as u32;
        let mut visited = vec![false; self.now.len()];
        let mut used = vec![false; self.then.len()];
        for seed in 0..self.now.len() {
            if visited[seed] || self.now[seed].is_empty() {
                continue;
            }
            let foot = infantry(w.units[seed].code);
            if self.count[usize::from(foot)] > EDGE_LIMIT {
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
            let n = new.len().max(prior.len());
            if new.len().min(prior.len()) < 2 || (!foot && new.len() != prior.len()) {
                continue;
            }
            if n > SIDE || !foot && n > 32 {
                counts[4] += 1;
                continue;
            }
            if new.iter().any(|&i| w.units[i].hp.is_none())
                || prior.iter().any(|&j| old[j].hp.is_none())
            {
                continue;
            }
            if foot {
                // Make equivalent assignments stable under observation shuffles.
                // Only genuinely coincident peers can still trade places.
                new.sort_by_key(|&i| {
                    let u = w.units[i];
                    (u.pos, u.hp, num(u.raw, "veterancy"))
                });
                prior.sort_unstable_by_key(|&j| (old[j].pos, old[j].actor));
            }
            // Pad only the short side, one empty row/column per lost/new
            // soldier. The real edges must still cover every survivor.
            let mut costs = vec![vec![0; n]; n];
            for (r, &i) in new.iter().enumerate() {
                costs[r][..prior.len()].fill(INF);
                for &(j, c) in &self.now[i] {
                    if let Some(col) = prior.iter().position(|&p| p == j) {
                        costs[r][col] = c;
                    }
                }
            }
            let Some(pairs) = assignment(&costs) else {
                continue;
            };
            counts[0] += 1;
            for (&i, pair) in new.iter().zip(pairs) {
                let tracked = prior.get(pair.col).copied().filter(|&j| {
                    if !pair.tied {
                        return true;
                    }
                    // A compatible rifleman can inherit a place in the
                    // formation. Never infer his personal motion or damage.
                    let u = w.units[i];
                    foot && u.hp == old[j].hp
                        && old[j].rank == num(u.raw, "veterancy").unwrap_or_default()
                });
                // Even the extra slot in a growing crowd is anonymous
                // when several soldiers could be the new arrival.
                slots[i] = foot && pair.tied;
                counts[1] += u32::from(!pair.tied && tracked.is_some());
                counts[3] += u32::from(pair.tied);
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
struct Pair {
    col: usize,
    tied: bool,
}

fn assignment(cost: &[Vec<i32>]) -> Option<Vec<Pair>> {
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
    let mut graph = [0u64; SIDE];
    let mut result = vec![0; n];
    for col in 1..=n {
        let target = row[col] - 1;
        result[target] = col - 1;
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
    Some(
        result
            .into_iter()
            .enumerate()
            .map(|(i, col)| Pair {
                col,
                tied: graph[i] & (1 << i) != 0,
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests;
