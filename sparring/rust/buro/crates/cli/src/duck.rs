//! An engineer takes a construction yard in full health with one step. The
//! armored car that brings him stops beside the wall, and the guards stand at
//! the front seven cells away. A vehicle cannot be captured. So the yard packs
//! up as soon as such a car touches it, and unfolds again when the man is dead.
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::Kind,
    strategic::Target,
    world::{Cell, Object},
};

/// Cells from the wall at which an engineer, or a car that may carry one, is
/// too close.
const MAN: i32 = 3;
const CAR: i32 = 1;
/// Cells around the vehicle that have to be free of them again.
const FREE: i32 = 7;
/// Frames after which the yard is worth more than the caution.
const HIDE: u32 = 900;
/// Frames between two alarms by a car alone. It may be here for a fight.
const AGAIN: u32 = 1_800;

#[derive(Debug, Default)]
pub struct Duck {
    packed: Option<u32>,
}

/// Cells between a house and a cell outside of it.
pub(crate) fn gap(at: Cell, (w, h): (i32, i32), p: Cell) -> i32 {
    let side = |from: i32, size: i32, x: i32| (from - x).max(x - (from + size.max(1) - 1)).max(0);
    side(at.0, w, p.0).max(side(at.1, h, p.1))
}

/// Whether the yard has to go down now.
fn alarm(man: Option<i32>, car: Option<i32>, last: Option<u32>, now: u32) -> bool {
    let rested = last.is_none_or(|f| now.saturating_sub(f) >= AGAIN);
    man.is_some_and(|d| d <= MAN) || rested && car.is_some_and(|d| d <= CAR)
}

/// Whether the vehicle still waits.
fn hidden(near: Option<i32>, last: Option<u32>, now: u32) -> bool {
    last.is_some_and(|f| now.saturating_sub(f) < HIDE) && near.is_some_and(|d| d <= FREE)
}

fn car(t: &Turn, e: &Target) -> bool {
    t.book.facts(e.object.code).is_crew_carrier && !e.stats.air && !e.stats.naval
}

fn nearest(t: &Turn, kind: impl Fn(&Target) -> bool, way: impl Fn(Cell) -> i32) -> Option<i32> {
    (t.intel.targets.iter())
        .filter(|e| e.enemy && !e.stats.building && kind(e))
        .map(|e| way(e.center()))
        .min()
}

impl Duck {
    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("yard-duck") || t.policy.redeploy != Some(true) {
            return;
        }
        for b in &t.w.bases {
            if t.book.kind(b.code) != Kind::ConYard {
                continue;
            }
            let shape = crate::construction::shape(t, b.code);
            let way = |p: Cell| gap(b.pos, shape, p);
            let man = nearest(t, |e| e.stats.engineer, way);
            let near = nearest(t, |e| car(t, e), way);
            if alarm(man, near, self.packed, t.w.frame)
                && let Some(order) = t.w.actions(*b).find(|a| a["kind"] == "undeploy")
            {
                out.push((255, Intent::Offered(order)));
                tasks.events.push("yard_ducks");
                self.packed = Some(t.w.frame);
            }
        }
    }

    /// Whether this construction vehicle stays a vehicle for the moment.
    pub fn waits(&self, t: &Turn, u: Object) -> bool {
        let way = |p: Cell| gap(u.pos, (1, 1), p);
        hidden(
            nearest(t, |e| e.stats.engineer || car(t, e), way),
            self.packed,
            t.w.frame,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gap_is_counted_from_the_wall() {
        let yard = (Cell(10, 10), (4, 4));
        assert_eq!(gap(yard.0, yard.1, Cell(14, 12)), 1, "beside it");
        assert_eq!(gap(yard.0, yard.1, Cell(9, 9)), 1);
        assert_eq!(gap(yard.0, yard.1, Cell(12, 12)), 0);
        assert_eq!(gap(yard.0, yard.1, Cell(20, 12)), 7);
    }

    #[test]
    fn a_man_at_the_wall_always_alarms_and_a_car_only_once_in_a_while() {
        assert!(alarm(Some(2), None, None, 8_000));
        assert!(alarm(Some(2), None, Some(7_900), 8_000), "he comes again");
        assert!(!alarm(Some(6), None, None, 8_000), "the guns have time");
        assert!(alarm(None, Some(1), None, 8_000));
        assert!(!alarm(None, Some(1), Some(7_000), 8_000), "it only fights");
        assert!(!alarm(None, Some(4), None, 8_000), "it drives past");
        assert!(!alarm(None, None, None, 8_000));
    }

    #[test]
    fn the_vehicle_unfolds_when_nobody_is_near_or_after_a_while() {
        assert!(hidden(Some(3), Some(8_000), 8_200));
        assert!(!hidden(None, Some(8_000), 8_200), "they are dead");
        assert!(!hidden(Some(12), Some(8_000), 8_200));
        assert!(!hidden(Some(3), Some(8_000), 8_000 + HIDE));
        assert!(!hidden(Some(3), None, 100), "the first yard of the game");
    }
}
