//! A long way of a few units over ground that nobody has seen yet. The way is
//! drawn again while they look around. Now and then the engine finds no way to
//! a cell behind a cliff and the unit comes back or stands still. It then gets
//! shorter orders, and at last the place counts as closed.
use crate::{
    combat::Turn,
    navigation::corridors::{Lane, Slope},
    world::{Cell, Object},
};
use std::collections::BTreeMap;

/// Frames between two orders for the same road, and between two looks.
pub(crate) const STRIDE: u32 = 64;
/// Cells of the road between two orders.
const LEGS: [usize; 5] = [14, 8, 5, 3, 24];
/// Frames that each of them gets.
const TRY: u32 = 96;
/// Frames without progress after which the place ahead counts as closed.
pub(crate) const WALK: u32 = 240;
/// Closed places that are kept in mind.
const SNAGS: usize = 32;
/// Cells from which the rest of the way is a straight line.
const CLOSE: i32 = 8;
/// Cells by which the way may be longer than the line on the same level.
const DETOUR: i32 = 5;

/// How far a unit has come: the cells still ahead, and since when.
#[derive(Clone, Copy, Debug)]
struct Run {
    left: i32,
    since: u32,
}

impl Run {
    /// The frames without any gain, after a look at the cells still ahead.
    fn stood(&mut self, left: i32, now: u32) -> u32 {
        if left < self.left {
            *self = Self { left, since: now };
        }
        now.saturating_sub(self.since)
    }
}

/// Where a party on the way from `from` to `goal` comes out, `cells` before it.
pub(crate) fn gate(t: &Turn, goal: Cell, from: Cell, cells: i32) -> Option<Cell> {
    let slope = Slope::new(t.map, goal, None, &[], &[])?;
    let mut p = from;
    for _ in 0..64 {
        if slope.left(p)? <= cells {
            return Some(p);
        }
        let next = slope.ahead(p, 6)?;
        if next == p {
            return None;
        }
        p = next;
    }
    None
}

fn leg(stood: u32) -> usize {
    LEGS[(stood / TRY) as usize % LEGS.len()]
}

/// What a unit has to do next.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Step {
    /// Frames without any gain.
    pub stood: u32,
    /// The next cell, when an order is due.
    pub order: Option<Cell>,
    /// The place ahead was given up in this step.
    pub snag: bool,
}

#[derive(Default)]
pub(crate) struct Trek {
    slope: Option<(u32, Slope)>,
    /// Places where a unit got no further, although the ground looked open.
    snags: Vec<Cell>,
    runs: BTreeMap<String, Run>,
}

impl Trek {
    /// A new party starts from the beginning. The closed places stay closed.
    pub fn restart(&mut self) {
        self.slope = None;
        self.runs.clear();
    }

    /// Looks for the way again. It keeps away from the `busy` lane, on which
    /// his column marches, and from the `foes`.
    pub fn survey(
        &mut self,
        t: &Turn,
        goal: Cell,
        party: &[Object],
        busy: Option<&Lane>,
        foes: &[Cell],
    ) {
        let now = t.w.frame;
        let old = self.slope.as_ref();
        if party.is_empty() || old.is_some_and(|(f, _)| now.saturating_sub(*f) < STRIDE) {
            return;
        }
        let Some(new) = Slope::new(t.map, goal, busy, foes, &self.snags) else {
            return;
        };
        // A longer way after a look around a corner is no step back.
        for u in party {
            let was = old.and_then(|(_, s)| s.left(u.pos));
            if let (Some(a), Some(b), Some(run)) = (was, new.left(u.pos), self.runs.get_mut(u.id)) {
                run.left += b - a;
            }
        }
        self.slope = Some((now, new));
    }

    /// The cells still ahead of a place, as the crow flies if nobody knows.
    pub fn left(&self, from: Cell, to: Cell) -> i32 {
        let slope = self.slope.as_ref().map(|s| &s.1);
        (slope.and_then(|s| s.left(from))).unwrap_or(from.d(to).isqrt())
    }

    /// Whether the ground between two places is as short as the line between
    /// them. A cliff in between stops the shots of a rifle, and whoever stands
    /// below it is close to a house without reaching it.
    pub fn level(&self, from: Cell, to: Cell) -> bool {
        let Some((_, slope)) = &self.slope else {
            return true;
        };
        let around = |p: Cell| {
            (-1..=1)
                .flat_map(|x| (-1..=1).map(move |y| Cell(p.0 + x, p.1 + y)))
                .filter_map(|q| slope.left(q))
                .min()
        };
        let (Some(a), Some(b)) = (around(from), around(to)) else {
            return true;
        };
        (a - b).abs() <= from.d(to).isqrt() + DETOUR
    }

    pub fn step(&mut self, t: &Turn, u: Object, to: Cell) -> Step {
        let now = t.w.frame;
        let straight = u.pos.d(to).isqrt();
        let slope = (self.slope.as_ref().map(|s| &s.1))
            .filter(|s| straight > CLOSE || s.left(u.pos).is_some_and(|d| d > 2 * CLOSE));
        let left = slope.and_then(|s| s.left(u.pos)).unwrap_or(straight);
        let run = (self.runs.entry(u.id.to_owned())).or_insert(Run { left, since: now });
        let stood = run.stood(left, now);
        let next = slope.and_then(|s| s.ahead(u.pos, leg(stood))).unwrap_or(to);
        let snag = stood >= WALK && straight > CLOSE;
        if snag {
            let closed = slope.and_then(|s| s.ahead(u.pos, 3)).unwrap_or(u.pos);
            if self.snags.len() < SNAGS {
                self.snags.push(closed);
            }
            *run = Run { left, since: now };
        }
        let due = now % STRIDE < 16 || u.raw["moving"] != true && stood < 48;
        Step {
            stood,
            order: due.then_some(next),
            snag,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unit_without_gain_gets_shorter_orders_until_it_moves_on() {
        assert_eq!(leg(TRY - 1), 14);
        assert_eq!(leg(TRY), 8);
        assert_eq!(leg(2 * TRY), 5);
        assert_eq!(leg(5 * TRY), 14, "and all over again");
        let mut run = Run { left: 60, since: 0 };
        assert_eq!(run.stood(60, 100), 100);
        // Driving back and forth is no gain.
        assert_eq!(run.stood(66, 200), 200);
        assert_eq!(run.stood(59, 216), 0);
        assert_eq!(run.stood(60, 232), 16);
    }
}
