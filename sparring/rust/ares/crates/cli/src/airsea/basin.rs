//! The water that a ship can reach from where it lies. A pond behind the beach
//! looks like the sea, and a fleet that is sent there gathers on the shore.
use super::water;
use crate::{combat::Turn, world::Cell};
use std::collections::BTreeSet;

/// Frames for which a survey is good. Bridges fall, water does not move.
const FRESH: u32 = 960;
/// Cells that one survey visits at most.
const LIMIT: usize = 60_000;

#[derive(Default)]
pub(super) struct Basin {
    at: Option<u32>,
    cells: BTreeSet<Cell>,
}

/// All cells that hang together with the first one.
pub(super) fn flood(from: Cell, wet: impl Fn(Cell) -> bool) -> BTreeSet<Cell> {
    let mut seen = BTreeSet::new();
    let mut next = vec![from];
    while let Some(c) = next.pop() {
        if seen.len() >= LIMIT || seen.contains(&c) || !wet(c) {
            continue;
        }
        seen.insert(c);
        for (x, y) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            next.push(Cell(c.0 + x, c.1 + y));
        }
    }
    seen
}

impl Basin {
    pub(super) fn survey(&mut self, t: &Turn, from: Cell) {
        let now = t.w.frame;
        let old = self.at.is_none_or(|at| now.saturating_sub(at) >= FRESH);
        if old || !self.cells.contains(&from) {
            let found = flood(from, |c| t.map.in_playfield(c) && water(t.map, c));
            // A ship half on the beach tells nothing.
            if found.len() > 1 || self.cells.is_empty() {
                self.cells = found;
                self.at = Some(now);
            }
        }
    }

    pub(super) fn holds(&self, c: Cell) -> bool {
        self.cells.contains(&c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pond_does_not_belong_to_the_sea() {
        // The sea ends at ten, and a pond lies behind two cells of beach.
        let wet = |c: Cell| (0..20).contains(&c.1) && ((0..10).contains(&c.0) || c.0 == 12);
        let sea = flood(Cell(3, 3), wet);
        assert_eq!(sea.len(), 200);
        assert!(sea.contains(&Cell(9, 19)) && !sea.contains(&Cell(12, 5)));
        assert!(
            flood(Cell(11, 5), wet).is_empty(),
            "nobody swims on a beach"
        );
    }
}
