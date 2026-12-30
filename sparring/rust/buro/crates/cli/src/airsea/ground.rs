//! Where a man can walk to between the houses. Nobody on foot steps onto a
//! beach, so a strip of grass behind it is an island of its own as soon as a
//! house closes the way to it. A radar once did that: the boat waited on that
//! beach for fifty thousand frames, and three engineers could not reach it.
use crate::{
    combat::Turn,
    world::{Cell, Object},
};
use std::collections::{BTreeSet, VecDeque};

/// Cells around the man that are looked at.
const FAR: i32 = 28;
/// Land kind of a beach.
const BEACH: u8 = 6;

pub(super) struct Ground(BTreeSet<Cell>);

impl Ground {
    /// The ground connected with the place on which this man stands.
    pub(super) fn of(t: &Turn, man: Object) -> Self {
        let houses: BTreeSet<Cell> = (t.w.bases.iter())
            .flat_map(|b| {
                let (w, h) = t.book.get(b.code, "building", 0, None).footprint;
                let at = b.pos;
                (0..w.max(1))
                    .flat_map(move |x| (0..h.max(1)).map(move |y| Cell(at.0 + x, at.1 + y)))
            })
            .collect();
        let start = man.pos;
        let free = |c: Cell| {
            c.d(start) <= FAR * FAR
                && t.map.in_playfield(c)
                && t.map.walk(c)
                && !t.map.obstruction(c)
                && !houses.contains(&c)
                && t.map.surface(c).is_none_or(|s| s.2 != Some(BEACH))
        };
        let mut seen = BTreeSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some(p) = queue.pop_front() {
            for (x, y) in around() {
                let q = Cell(p.0 + x, p.1 + y);
                // Between two corners there is no way through.
                let slips = x * y == 0 || free(Cell(p.0 + x, p.1)) || free(Cell(p.0, p.1 + y));
                if slips && free(q) && seen.insert(q) {
                    queue.push_back(q);
                }
            }
        }
        Self(seen)
    }

    pub(super) fn has(&self, c: Cell) -> bool {
        self.0.contains(&c)
    }

    /// Whether he can step into a boat that lies here.
    pub(super) fn beside(&self, c: Cell) -> bool {
        self.has(c) || around().any(|(x, y)| self.has(Cell(c.0 + x, c.1 + y)))
    }
}

fn around() -> impl Iterator<Item = (i32, i32)> {
    (-1..=1)
        .flat_map(|x| (-1..=1).map(move |y| (x, y)))
        .filter(|&s| s != (0, 0))
}
