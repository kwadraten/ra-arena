//! A submarine stays out of sight while it fires. One game was lost to a
//! single one of them: it sank seventeen yards in a row while eight dolphins
//! waited forty-five cells away, because no list of targets ever named it.
//! This module concludes from the damage and from the torpedoes where it lies,
//! and from the yards it sank whether the next one would last.
use crate::{
    rules::Book,
    strategic::Intel,
    world::{Cell, World},
};
use std::collections::BTreeMap;

/// Cells from which a torpedo reaches a yard, counted from its middle.
const REACH: i32 = 11;
/// Cells around a yard in which a visible gun explains the damage.
const GUN: i32 = 9;
/// Cells from which the largest ship shells a yard.
const SHELL: i32 = 28;
/// Frames after the last hit for which the ship is taken to lie there still.
const FRESH: u32 = 1_200;
/// Frames for which a sunk yard tells something about the next one.
const MEMORY: u32 = 12_000;
/// Percent at which our own rules still sell a yard that burns down.
const LOW: i32 = 40;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Advice {
    /// Where the pack should look.
    pub lair: Option<Cell>,
    /// The next yard would sink before it pays.
    pub waits: bool,
    /// Places from which yards were sunk.
    pub graves: Vec<Cell>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Yard {
    hp: i32,
    hit: Option<u32>,
    /// The last hit by a ship in sight, and where that ship lay.
    seen: Option<(u32, Cell)>,
}

#[derive(Default)]
pub struct Lurker {
    yards: BTreeMap<Cell, Yard>,
    lair: Option<(u32, Cell)>,
    sunk: Vec<(u32, Cell)>,
}

fn near(p: Cell, q: Cell, r: i32) -> bool {
    p.d(q) <= r * r
}

/// Frames to wait before the next yard. The first loss may be bad luck. With
/// every further one a rival that sinks yards becomes the better explanation,
/// and the price of the yard buys more elsewhere.
fn pause(sunk: usize) -> u32 {
    match sunk {
        0 | 1 => 0,
        n => 2_400 << (n - 2).min(2),
    }
}

impl Lurker {
    /// `yards` lists each yard with its health and whether a visible gun
    /// explains a loss of it. `ships` are the armed enemy ships in sight.
    fn track(&mut self, yards: &[(Cell, i32, bool)], ships: &[Cell], shots: &[Cell], now: u32) {
        for &(at, hp, explained) in yards {
            let old = self.yards.get(&at).copied();
            let ship = (ships.iter().copied())
                .filter(|&p| near(p, at, SHELL))
                .min_by_key(|&p| (p.d(at), p));
            let seen = (old.is_some_and(|y| hp < y.hp).then_some(now))
                .zip(ship)
                .or(old.and_then(|y| y.seen));
            let hit = old.is_some_and(|y| hp < y.hp) && !explained;
            let last = old.and_then(|y| y.hit);
            let hit = if hit { Some(now) } else { last };
            self.yards.insert(at, Yard { hp, hit, seen });
            let Some(when) = hit.filter(|&f| now.saturating_sub(f) <= FRESH) else {
                continue;
            };
            // The shot is seen first beside the tube, so the farthest one of
            // them tells most.
            let tube = shots
                .iter()
                .copied()
                .filter(|&p| near(p, at, REACH))
                .max_by_key(|&p| (p.d(at), p));
            let known = self
                .lair
                .filter(|&(f, p)| now.saturating_sub(f) <= FRESH && near(p, at, REACH))
                .map(|x| x.1);
            let best = match (tube, known) {
                (Some(p), Some(q)) if p.d(at) <= q.d(at) => q,
                (Some(p), _) => p,
                (None, q) => q.unwrap_or(at),
            };
            self.lair = Some((when, best));
        }
        let gone: Vec<Cell> = (self.yards.keys().copied())
            .filter(|p| yards.iter().all(|y| y.0 != *p))
            .collect();
        for p in gone {
            let Some(y) = self.yards.remove(&p) else {
                continue;
            };
            let fresh = |f: u32| now.saturating_sub(f) <= FRESH;
            if y.hp <= LOW && y.hit.is_some_and(fresh) {
                let from = self.lair.map_or(p, |x| x.1);
                self.sunk.push((now, from));
            } else if let Some((f, from)) = y.seen
                && y.hp <= LOW
                && fresh(f)
            {
                self.sunk.push((now, from));
            }
        }
        self.sunk.retain(|x| now.saturating_sub(x.0) <= MEMORY);
        self.lair = (self.lair).filter(|x| now.saturating_sub(x.0) <= FRESH);
    }

    fn advice(&self, now: u32) -> Advice {
        let last = self.sunk.last().map(|x| x.0);
        Advice {
            lair: self.lair.map(|x| x.1),
            waits: last.is_some_and(|f| now.saturating_sub(f) < pause(self.sunk.len())),
            graves: self.sunk.iter().map(|x| x.1).collect(),
        }
    }

    pub fn observe(&mut self, w: &World, book: &Book, intel: &Intel, known: bool) -> Advice {
        let explained = |at: Cell| {
            intel.targets.iter().any(|e| {
                let siege = crate::airsea::BESIEGERS.contains(&e.object.code);
                let gun = e.danger > 0 && near(e.center(), at, GUN);
                e.enemy && (gun || siege && near(e.center(), at, 28))
            })
        };
        let yards: Vec<_> = (w.bases.iter())
            .filter(|b| crate::knowledge::PORT_CODES.contains(&b.code))
            .map(|&b| {
                let (wide, deep) = book.profile(b).footprint;
                let at = Cell(b.pos.0 + wide / 2, b.pos.1 + deep / 2);
                (at, b.hp.unwrap_or(100), explained(at))
            })
            .collect();
        let ships: Vec<Cell> = (intel.targets.iter())
            .filter(|e| known && e.enemy && e.stats.naval && e.danger > 0)
            .map(|e| e.center())
            .collect();
        self.track(&yards, &ships, &intel.projectiles, w.frame);
        self.advice(w.frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const YARD: Cell = Cell(50, 50);

    #[test]
    fn the_torpedo_betrays_the_tube() {
        let mut l = Lurker::default();
        l.track(&[(YARD, 100, false)], &[], &[], 0);
        l.track(&[(YARD, 100, false)], &[], &[Cell(56, 50)], 16);
        assert_eq!(l.advice(16).lair, None, "nothing was hit yet");
        l.track(&[(YARD, 90, false)], &[], &[Cell(53, 50)], 32);
        assert_eq!(l.advice(32).lair, Some(Cell(53, 50)));
        l.track(
            &[(YARD, 90, false)],
            &[],
            &[Cell(57, 50), Cell(80, 80)],
            160,
        );
        assert_eq!(l.advice(160).lair, Some(Cell(57, 50)), "farther out");
        l.track(&[(YARD, 80, false)], &[], &[Cell(52, 50)], 176);
        assert_eq!(l.advice(176).lair, Some(Cell(57, 50)));
        l.track(&[(YARD, 80, false)], &[], &[], 176 + FRESH + 1);
        assert_eq!(l.advice(177 + FRESH).lair, None, "it has left");
    }

    #[test]
    fn a_visible_gun_needs_no_guess() {
        let mut l = Lurker::default();
        l.track(&[(YARD, 100, true)], &[], &[], 0);
        l.track(&[(YARD, 20, true)], &[], &[Cell(56, 50)], 16);
        l.track(&[], &[], &[], 32);
        assert_eq!(l.advice(32), Advice::default());
    }

    #[test]
    fn a_yard_that_was_sold_whole_is_no_grave() {
        let mut l = Lurker::default();
        l.track(&[(YARD, 100, false)], &[], &[], 0);
        l.track(&[(YARD, 95, false)], &[], &[], 16);
        l.track(&[], &[], &[], 32);
        assert!(l.advice(32).graves.is_empty());
    }

    #[test]
    fn the_second_grave_stops_the_building_for_a_while() {
        let mut l = Lurker::default();
        let mut sink = |at: u32| {
            l.track(&[(YARD, 100, false)], &[], &[], at);
            l.track(&[(YARD, 10, false)], &[], &[], at + 16);
            l.track(&[], &[], &[], at + 32);
            (l.advice(at + 32), l.advice(at + 32 + pause(2)))
        };
        let (first, _) = sink(1_000);
        assert_eq!((first.waits, first.graves.len()), (false, 1));
        let (second, later) = sink(3_000);
        assert!(second.waits && !later.waits);
        assert_eq!((pause(3), pause(4), pause(9)), (4_800, 9_600, 9_600));
        l.track(&[], &[], &[], 3_100 + MEMORY);
        assert!(l.advice(3_100 + MEMORY).graves.is_empty(), "forgotten");
    }

    #[test]
    fn yards_that_a_ship_in_sight_has_sunk_count_as_well() {
        let sink = |ships: &[Cell]| {
            let mut l = Lurker::default();
            for at in [1_000, 3_000] {
                l.track(&[(YARD, 100, true)], ships, &[], at);
                l.track(&[(YARD, 10, true)], ships, &[], at + 16);
                l.track(&[], ships, &[], at + 32);
            }
            l.advice(3_032)
        };
        let pack = Cell(56, 50);
        let after = sink(&[pack]);
        assert!(after.waits && after.lair.is_none());
        assert_eq!(after.graves, [pack; 2], "the next one stands elsewhere");
        // Tanks on the bank are another matter, and so is a ship far away.
        assert_eq!(sink(&[]), Advice::default());
        assert_eq!(sink(&[Cell(80, 50)]), Advice::default());
    }
}
