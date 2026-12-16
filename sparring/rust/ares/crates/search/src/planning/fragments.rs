//! Rule-derived secondary hits. Distances are integer cell-spread bands.
//! Resolve a bounded number of eligible *other* cells. Exact engine list
//! heads, terrain targets, unobserved assets and random empty impacts are
//! unavailable. They grant no additional damage in the planner.
use crate::{MAX_ACTORS, Point, SCALE};
const LIMIT: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Fan {
    pub count: usize,
    pub rings: i32,
    /// Per eligible receiver, after armor. A zero cannot receive damage.
    pub damage: Vec<i32>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Fragments {
    pub actor: usize,
    /// Root hits on eligible ground units only. A building or a secondary
    /// slot on the same actor need not produce fragments.
    pub trigger: u64,
    pub first: Fan,
    pub second: Option<Fan>,
}

impl Fan {
    fn valid(&self, n: usize) -> bool {
        (1..=LIMIT).contains(&self.count)
            && (1..=11).contains(&self.rings)
            && self.damage.len() == n
            && self.damage.iter().all(|&v| (0..=100_000).contains(&v))
    }
    fn visit(
        &self,
        source: Point,
        mut live: u64,
        pos: &impl Fn(usize) -> Point,
        mut hit: impl FnMut(usize, i32),
    ) {
        let mut ordered = [(i32::MAX, 0, 0, 0); LIMIT];
        let mut used = 0;
        let cap = self.count.min(LIMIT);
        while live != 0 {
            let i = live.trailing_zeros() as usize;
            live &= live - 1;
            if self.damage.get(i).is_none_or(|&v| v <= 0) {
                continue;
            }
            let p = pos(i);
            let x = p.0.div_euclid(SCALE) - source.0.div_euclid(SCALE);
            let y = p.1.div_euclid(SCALE) - source.1.div_euclid(SCALE);
            let (a, b) = (x.abs(), y.abs());
            let band = a.max(b) + a.min(b) / 2;
            if band == 0 || band > self.rings {
                continue;
            }
            let row = (band, y, x, i);
            let list = &ordered[..used];
            let at = list.partition_point(|r| *r < row);
            if at >= cap || at > 0 && ordered[at - 1].1 == y && ordered[at - 1].2 == x {
                continue;
            }
            used = (used + 1).min(cap);
            ordered.copy_within(at..used - 1, at + 1);
            ordered[at] = row;
        }
        for &(_, _, _, i) in &ordered[..used] {
            hit(i, self.damage[i])
        }
    }
}

impl Fragments {
    pub(super) fn valid(&self, n: usize) -> bool {
        n <= MAX_ACTORS
            && self.actor < n
            && self.trigger != 0
            && self.trigger >> n == 0
            && self.trigger & (1 << self.actor) == 0
            && self.first.valid(n)
            && self.second.as_ref().is_none_or(|s| s.valid(n))
    }
    /// Caller supplies only current, alive, ground targets hostile to the
    /// shooter. The same cell cannot be hit twice by a single emission.
    pub fn distribute(
        &self,
        primary: usize,
        live: u64,
        pos: impl Fn(usize) -> Point,
        mut hit: impl FnMut(usize, i32),
    ) {
        if primary >= MAX_ACTORS || self.trigger & live & (1 << primary) == 0 {
            return;
        }
        let targets = live & !(1 << primary);
        self.first.visit(pos(primary), targets, &pos, |i, d| {
            hit(i, d);
            if let Some(stage) = &self.second
                && self.trigger & (1 << i) != 0
            {
                stage.visit(pos(i), targets & !(1 << i), &pos, &mut hit);
            }
        });
    }
}
