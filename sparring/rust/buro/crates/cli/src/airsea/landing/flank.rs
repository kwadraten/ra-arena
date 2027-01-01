//! Submarines wait on the straight line between two islands, and nobody sees
//! them before they fire. In eight recorded crossings their torpedoes took up
//! to six robots' worth of steel out of groups of seven. What hovers is twice
//! as fast as they are, so the group goes around the middle, on the other side
//! each time a landing was lost.
use super::{RING, afar};
use crate::world::Cell;

/// Cells between the straight line and the point that the group passes.
const ASIDE: i32 = 26;
/// Shorter ways leave no room for a detour.
const LEAST: i32 = 56;
/// Frames after which the group gives the point up.
const LIMIT: u32 = 1_200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Detour {
    pub(super) at: Cell,
    since: u32,
    pub(super) over: bool,
}

/// A point beside the middle of the way that lies on the map.
fn aside(home: Cell, goal: Cell, side: i32, inside: impl Fn(Cell) -> bool) -> Option<Cell> {
    let way = home.d(goal).isqrt();
    if way < LEAST {
        return None;
    }
    let mid = Cell((home.0 + goal.0) / 2, (home.1 + goal.1) / 2);
    let (dx, dy) = (goal.0 - home.0, goal.1 - home.1);
    // The edge of the map may cut the detour short, but not to nothing.
    (ASIDE / 2..=ASIDE).rev().find_map(|n| {
        let p = Cell(mid.0 - side * dy * n / way, mid.1 + side * dx * n / way);
        inside(p).then_some(p)
    })
}

impl Detour {
    pub(super) fn new(
        (home, goal): (Cell, Cell),
        lost: usize,
        now: u32,
        inside: impl Fn(Cell) -> bool,
    ) -> Option<Self> {
        let side = if lost.is_multiple_of(2) { 1 } else { -1 };
        [side, -side]
            .into_iter()
            .find_map(|s| aside(home, goal, s, &inside))
            .map(|at| Self {
                at,
                since: now,
                over: false,
            })
    }

    /// The point counts as passed once most of the group has come by.
    pub(super) fn follow(&mut self, robots: &[Cell], now: u32) {
        let by = robots
            .iter()
            .filter(|&&p| !afar(p, self.at, RING + 2))
            .count();
        self.over |=
            by > 0 && by * 3 >= robots.len() * 2 || now.saturating_sub(self.since) >= LIMIT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Cell = Cell(100, 58);
    const GOAL: Cell = Cell(106, 141);

    #[test]
    fn the_group_passes_beside_the_middle_and_changes_sides() {
        let first = Detour::new((HOME, GOAL), 0, 0, |_| true).unwrap().at;
        let second = Detour::new((HOME, GOAL), 1, 0, |_| true).unwrap().at;
        let mid = Cell(103, 99);
        for p in [first, second] {
            assert!(!afar(p, mid, ASIDE + 1) && afar(p, mid, ASIDE - 3), "{p:?}");
        }
        assert!(first.0 < mid.0 && second.0 > mid.0, "{first:?} {second:?}");
    }

    #[test]
    fn the_edge_of_the_map_shortens_or_turns_the_detour() {
        let narrow = Detour::new((HOME, GOAL), 0, 0, |c| c.0 >= 84).unwrap();
        assert!((84..90).contains(&narrow.at.0), "{narrow:?}");
        let turned = Detour::new((HOME, GOAL), 0, 0, |c| c.0 >= 100).unwrap();
        assert!(turned.at.0 > 120, "{turned:?}");
        assert_eq!(Detour::new((HOME, GOAL), 0, 0, |_| false), None);
    }

    #[test]
    fn a_short_way_has_no_detour() {
        let near = Cell(HOME.0 + LEAST - 1, HOME.1);
        assert_eq!(Detour::new((HOME, near), 0, 0, |_| true), None);
    }

    #[test]
    fn the_point_is_passed_together_or_given_up() {
        let mut d = Detour::new((HOME, GOAL), 0, 100, |_| true).unwrap();
        d.follow(&[], 200);
        d.follow(&[d.at, HOME, HOME], 300);
        assert!(!d.over, "one of three is not the group");
        let mut late = d;
        d.follow(&[d.at, d.at, HOME], 400);
        assert!(d.over);
        late.follow(&[HOME, HOME], 100 + LIMIT - 1);
        assert!(!late.over);
        late.follow(&[HOME, HOME], 100 + LIMIT);
        assert!(late.over, "nobody ever gets there");
    }
}
