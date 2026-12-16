//! Seat-aware projection of contested mining and reinforcement directions.
//! Distances use tenths of cells, bearings use octants. Unknown occupancy is
//! sampled without replacement. A spawn is a possibility, never a sighting.
#[derive(Clone, Copy, Debug)]
pub struct Approach {
    pub bearing: u8,
    pub distance: Option<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Position {
    pub distance: u32,
    /// Number of valuable subsequent fields reachable without backtracking.
    pub options: u8,
    /// Playable map boundaries beside this site, independent of terrain.
    pub edge: u8,
    /// Separated ground avenues surviving a local obstruction test.
    pub avenues: Option<u8>,
    /// Share of approach paths that lead toward other productive cells, 0..100.
    pub supply: u8,
    /// Relevance to existing bases or a contested front, 0..100.
    pub support: u8,
}

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rating {
    pub share: i32,
    /// Pressure from crossfire, in hundredths of a pair of hostile approaches.
    pub exposure: i32,
    pub settle: i32,
    pub control: i32,
}
impl Rating {
    pub fn adjust(self, gain: i64) -> i64 {
        if gain <= 0 {
            return gain;
        }
        gain.saturating_mul(i64::from(self.settle)) / 100
    }
}

fn combinations(n: usize, k: usize) -> i64 {
    if k > n {
        return 0;
    }
    let k = k.min(n - k);
    (1..=k).fold(1, |v, i| v * (n + 1 - i) as i64 / i as i64)
}
fn race(p: Position, known: &[Approach], open: &[Approach], n: usize) -> i32 {
    if known.is_empty() && n == 0 {
        return 50;
    }
    let share = |d: Option<u32>| {
        d.map_or(100, |value| {
            (50 + (i64::from(value) - i64::from(p.distance)) / 6).clamp(5, 95) as i32
        })
    };
    let first = known.iter().filter_map(|a| a.distance).min();
    if n == 0 {
        return share(first);
    }
    let mut values = open
        .iter()
        .map(|a| share(a.distance).min(share(first)))
        .collect::<Vec<_>>();
    values.sort_unstable();
    // The nearest occupied spawn is i iff the remaining n-1 opponents
    // live strictly after i in this stable ordering. Ties have equal value.
    let sum = values
        .iter()
        .enumerate()
        .map(|(i, &v)| i64::from(v) * combinations(values.len() - 1 - i, n - 1))
        .sum::<i64>();
    (sum / combinations(values.len(), n)) as i32
}

fn exposure(p: Position, left: Approach, right: Approach) -> i64 {
    let (Some(a), Some(b)) = (left.distance, right.distance) else {
        return 0;
    };
    let delta = (left.bearing % 8).abs_diff(right.bearing % 8);
    let angle = match delta.min(8 - delta) {
        0 => 0,
        1 => 20,
        2 => 70,
        _ => 100,
    };
    let overlap = (p.distance.saturating_add(380))
        .saturating_sub(a.max(b))
        .min(300);
    angle * i64::from(overlap) / 300
}

pub fn assess(p: Position, known: &[Approach], open: &[Approach], remaining: usize) -> Rating {
    let known = &known[..known.len().min(16)];
    let open = &open[..open.len().min(16)];
    let m = open.len();
    let n = remaining.min(m);
    let share = race(p, known, open, n);
    let pairs = |group: &[Approach]| {
        group
            .iter()
            .enumerate()
            .map(|(i, &a)| group[..i].iter().map(|&b| exposure(p, a, b)).sum::<i64>())
            .sum::<i64>()
    };
    let cross = known
        .iter()
        .map(|&a| open.iter().map(|&b| exposure(p, a, b)).sum::<i64>())
        .sum::<i64>();
    let mix = pairs(known)
        + cross * n as i64 / (m.max(1) as i64)
        + pairs(open) * combinations(n, 2) / combinations(m, 2).max(1);
    let exposure = mix.min(400) as i32;
    let multi = known.len() + n >= 2;
    let shelter = if multi {
        9 * i32::from(p.edge.min(2))
    } else {
        0
    };
    let exits = match p.avenues {
        Some(0) => -45,
        Some(1) => -24,
        Some(2) => 0,
        Some(_) => 5,
        None => 0,
    };
    let option = i32::from(p.options.min(3)) * 5 + i32::from(p.supply.min(100)) / 10;
    let hub = i32::from(p.support.min(100)) / 6;
    // Direction can reorder profitable sites, never reverse a cash deficit.
    // A shelter bonus requires multiple independent rivals. It cannot replace
    // a traffic exit. Tactical control values reinforcement more than privacy.
    Rating {
        share,
        exposure,
        settle: (85 + (share - 50) / 3 + exits + option + hub / 2 + shelter - exposure / 6)
            .clamp(40, 160),
        control: (83 - (share - 52).abs() / 4 + exits + option + hub + shelter / 2 - exposure / 7)
            .clamp(40, 160),
    }
}

#[cfg(test)]
mod tests;
