//! Ground deployment. The caller filters terrain, reachability and hazards.
//! Selectors can compare the entire legal set and return only a local index.
pub type Select = fn(&[Site]) -> Option<usize>;

#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub at: (i32, i32),
    pub exposure: i32,
    pub task: Task,
}

#[derive(Clone, Copy, Debug)]
pub enum Task {
    /// Distances in cells. A zero shift keeps the camp or establishes its first site.
    Camp {
        goal: i32,
        supply: i32,
        home: i32,
        shift: i32,
        prepared: bool,
    },
    Fallback {
        goal: i32,
    },
    /// Squared offset breaks ties within the same integer distance ring.
    Guard {
        offset_sq: i32,
        rise: i32,
        weight: i32,
    },
}

/// Twelve supply roots with four eight-way rings, plus two rings at an old camp.
pub const LIMIT: usize = 12 * 4 * 8 + 2 * 8;

impl Site {
    fn valid(&self) -> bool {
        let distance = |d| (0..=1024).contains(&d);
        (0..512).contains(&self.at.0)
            && (0..512).contains(&self.at.1)
            && self.exposure >= 0
            && match self.task {
                Task::Camp {
                    goal,
                    supply,
                    home,
                    shift,
                    ..
                } => [goal, supply, home, shift].into_iter().all(distance),
                Task::Fallback { goal } => distance(goal),
                Task::Guard {
                    offset_sq,
                    rise,
                    weight,
                } => offset_sq >= 0 && (-255..=255).contains(&rise) && (0..=128).contains(&weight),
            }
    }
}

/// Stay within the legal set even when a solver declines. Recovery never runs a second policy.
pub fn choose(selector: Select, sites: &[Site]) -> Option<(i32, i32)> {
    if sites.is_empty() || sites.len() > LIMIT {
        return None;
    }
    selector(sites)
        .and_then(|i| sites.get(i))
        .filter(|s| s.valid())
        .or_else(|| sites.iter().find(|s| s.valid()))
        .map(|s| s.at)
}

pub fn select(sites: &[Site]) -> Option<usize> {
    sites
        .iter()
        .enumerate()
        .filter(|(_, s)| s.valid())
        .min_by_key(|(_, s)| {
            let (cost, tie) = match s.task {
                Task::Camp {
                    goal,
                    supply,
                    home,
                    shift,
                    prepared,
                } => {
                    let rear = if prepared { supply / 3 } else { home * 3 / 2 };
                    let moving = if shift == 0 { 0 } else { 7 + shift * 2 / 3 };
                    (goal + rear + moving, 0)
                }
                Task::Fallback { goal } => (goal, 0),
                Task::Guard {
                    offset_sq,
                    rise,
                    weight,
                } => (offset_sq.isqrt() * 16 - rise * weight, offset_sq),
            };
            (i64::from(cost) + i64::from(s.exposure), tie, s.at)
        })
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests;
