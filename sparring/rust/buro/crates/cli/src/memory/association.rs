//! Associate *observations*, never game IDs. Clear one-to-one motion may carry
//! a trajectory. Ambiguous matches only retire duplicate inventory hypotheses.
//! Under very dense contact, bound the work per object independent of map size.
use super::*;

#[derive(Default, Clone, Copy, Debug)]
pub struct Trail {
    pub origin: Option<Cell>,
    pub samples: u16,
    pub gap: u32,
    pub velocity: Option<Cell>,
}
impl Trail {
    pub(super) fn fresh(p: Cell) -> Self {
        Self {
            origin: Some(p),
            samples: 1,
            ..Self::default()
        }
    }
    pub(super) fn next(old: &Contact, live: &Contact, dt: u32) -> Self {
        let reliable = dt > 0 && dt <= 32 && old.quality == 100 && !old.fixed;
        let velocity = reliable.then(|| {
            Cell(
                (live.cell.0 - old.cell.0) * 16 / dt as i32,
                (live.cell.1 - old.cell.1) * 16 / dt as i32,
            )
        });
        Self {
            origin: old.trail.origin.or(Some(old.cell)),
            samples: old.trail.samples.saturating_add(1),
            gap: dt,
            velocity,
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Best {
    pair: Option<(i32, usize)>,
    tied: bool,
}
impl Best {
    fn see(&mut self, cost: i32, index: usize) {
        match self.pair {
            Some((x, _)) if x < cost => (),
            Some((x, _)) if x == cost => self.tied = true,
            _ => {
                self.pair = Some((cost, index));
                self.tied = false
            }
        }
    }
    fn unique(&self) -> Option<usize> {
        self.pair.filter(|_| !self.tied).map(|v| v.1)
    }
}

fn cost(p: &Contact, c: &Contact, s: Stats) -> Option<i32> {
    let dt = c.seen.saturating_sub(p.seen);
    if p.fixed != c.fixed || p.category != c.category || dt >= lifetime(p, s) {
        return None;
    }
    let d = p.cell.d(c.cell);
    if p.fixed {
        return (d == 0).then_some(0);
    }
    // Cell coordinates discard up to one cell on each axis. Round the
    // distance budget outwards before comparing a diagonal displacement.
    let steps = (s.speed.max(0) * (dt.min(160) as i32) + SCALE - 1) / SCALE;
    let reach = (steps + 2).min(if s.air { 48 } else { 24 });
    if d > reach * reach {
        return None;
    }
    let pred = p
        .trail
        .velocity
        .filter(|_| dt <= 32 && p.quality == 100)
        .map(|v| {
            Cell(
                p.cell.0 + v.0 * dt as i32 / 16,
                p.cell.1 + v.1 * dt as i32 / 16,
            )
        });
    let drift = pred.map_or(d, |q| c.cell.d(q));
    let repair = (c.health - p.health - 5).max(0);
    Some(3 * d + 5 * drift + repair + dt.min(256) as i32 / 4)
}

const WIDTH: usize = 12;

fn match_row(
    row: usize,
    edges: &[Vec<(i32, usize)>],
    taken: &mut [Option<usize>],
    seen: &mut [usize],
    stamp: usize,
    depth: u8,
) -> bool {
    for &(_, col) in &edges[row] {
        if seen[col] == stamp || taken[col].is_some() {
            continue;
        }
        taken[col] = Some(row);
        return true;
    }
    if depth == 0 {
        return false;
    }
    for &(_, col) in &edges[row] {
        if seen[col] == stamp {
            continue;
        }
        seen[col] = stamp;
        if let Some(old) = taken[col]
            && match_row(old, edges, taken, seen, stamp, depth - 1)
        {
            taken[col] = Some(row);
            return true;
        }
    }
    false
}

pub(super) fn associate(
    last: &[Contact],
    i: &Intel,
    k: &mut Knowledge,
    now: u32,
) -> BTreeSet<usize> {
    let mut groups: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for (j, p) in last.iter().enumerate() {
        groups.entry((&p.owner, &p.code)).or_default().push(j);
    }
    let mut rev = vec![Best::default(); last.len()];
    let mut rows = vec![];
    let mut edges = Vec::new();
    for t in i.targets.iter().copied().filter(|t| t.enemy).take(LIMIT) {
        let c = Contact::live(t, now);
        let at = k.contacts.len();
        let mut best = Best::default();
        let mut links = vec![];
        if let Some(peers) = groups.get(&(c.owner.as_str(), c.code.as_str())) {
            for &j in peers {
                let Some(score) = cost(&last[j], &c, t.stats) else {
                    continue;
                };
                best.see(score, j);
                rev[j].see(score, at);
                links.push((score, j));
            }
        }
        if links.len() > WIDTH {
            links.select_nth_unstable(WIDTH);
            links.truncate(WIDTH);
        }
        links.sort_unstable();
        edges.push(links);
        rows.push(best);
        k.contacts.push(c);
    }
    let mut used = BTreeSet::new();
    let mut pending = Vec::new();
    for (at, fwd) in rows.iter().enumerate() {
        if let Some(j) = fwd.unique().filter(|&j| rev[j].unique() == Some(at)) {
            let c = &mut k.contacts[at];
            let p = &last[j];
            let dt = now.saturating_sub(p.seen);
            c.first = p.first;
            c.trail = Trail::next(p, c, dt);
            if c.trail.velocity.is_some() {
                c.previous = Some(p.cell);
            }
            if p.quality < 100 {
                k.regained += 1;
            }
            used.insert(j);
            k.linked += 1;
        } else if !edges[at].is_empty() {
            pending.push(at);
        }
    }
    // Never carry an actor, heading or first sighting through an ambiguous
    // crossing. Consume at most one old observation per anonymous live body.
    for &r in &pending {
        edges[r].retain(|&(_, j)| !used.contains(&j));
    }
    pending.sort_by_key(|&r| {
        (
            edges[r].len(),
            edges[r].first().copied(),
            k.contacts[r].cell,
        )
    });
    let mut taken = vec![None; last.len()];
    let mut seen = vec![0; last.len()];
    for r in pending {
        match_row(r, &edges, &mut taken, &mut seen, r + 1, 3);
    }
    for (j, index) in taken.into_iter().enumerate() {
        if index.is_some() {
            used.insert(j);
            k.ambiguous += 1;
        }
    }
    used
}

// Strict nearest neighbour, kept as an independently selectable baseline.
pub(super) fn nearest(last: &[Contact], i: &Intel, k: &mut Knowledge, now: u32) -> BTreeSet<usize> {
    let mut groups: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for (j, p) in last.iter().enumerate() {
        groups.entry((&p.owner, &p.code)).or_default().push(j);
    }
    let mut used = BTreeSet::new();
    let mut claims: Vec<(usize, usize, usize)> = vec![];
    let mut old_nearest = vec![(i32::MAX, None); last.len()];
    for &t in i.targets.iter().filter(|t| t.enemy).take(LIMIT) {
        let c = Contact::live(t, now);
        let at = k.contacts.len();
        let mut closest = (i32::MAX, None);
        if let Some(peers) = groups.get(&(c.owner.as_str(), c.code.as_str())) {
            for &j in peers {
                let p = &last[j];
                let dt = now.saturating_sub(p.seen);
                if dt > lifetime(p, t.stats) {
                    continue;
                }
                let max = if c.fixed {
                    0
                } else {
                    (1 + t.stats.speed * dt.min(96) as i32 / SCALE).min(16)
                };
                let d = c.cell.d(p.cell);
                if d > max * max {
                    continue;
                }
                if d < closest.0 {
                    closest = (d, Some(j));
                } else if d == closest.0 {
                    closest.1 = None;
                }
                let x = &mut old_nearest[j];
                if d < x.0 {
                    *x = (d, Some(at));
                } else if d == x.0 {
                    x.1 = None;
                }
            }
        }
        if let Some(j) = closest.1 {
            claims.push((at, j, now.saturating_sub(last[j].seen) as usize));
        }
        k.contacts.push(c);
    }
    for (at, j, dt) in claims {
        if old_nearest[j].1 != Some(at) {
            continue;
        }
        used.insert(j);
        let c = &mut k.contacts[at];
        let p = &last[j];
        c.first = p.first;
        if dt <= 32 {
            c.previous = Some(p.cell);
        }
        if p.quality < 100 {
            k.regained += 1;
        }
    }

    used
}
