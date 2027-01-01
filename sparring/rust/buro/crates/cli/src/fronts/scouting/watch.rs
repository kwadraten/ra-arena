//! Spend idle scouts on independent gaps in the same coverage forecast used
//! by reconnaissance powers. Only a sight line is requested, never a shot.
use super::*;
use crate::memory::{Hazard, Probe, Question};

pub(super) struct Observer {
    pub from: Cell,
    pub sight: i32,
    pub air: bool,
    pub old: Option<Cell>,
}

/// Stop on the near side of a predicted position, within effective vision.
fn vantage(from: Cell, goal: Cell, sight: i32) -> Option<Cell> {
    let dist = from.d(goal).isqrt();
    if sight < 2 || dist <= sight {
        return None;
    }
    let gap = (sight - 2).clamp(0, 12);
    let p = Cell(
        goal.0 + (from.0 - goal.0) * gap / dist,
        goal.1 + (from.1 - goal.1) * gap / dist,
    );
    (p.d(goal) < sight * sight).then_some(p)
}

/// Two parties looking out of the same exit do not cover two approaches.
/// Prefer a genuine second bearing. A diverging approach from an observer
/// already in the field remains useful.
fn distinct(from: Cell, at: Cell, other: Cell, gap: i32) -> bool {
    if at.d(other) < gap * gap {
        return false;
    }
    let (x, y) = (i64::from(at.0 - from.0), i64::from(at.1 - from.1));
    let (u, v) = (i64::from(other.0 - from.0), i64::from(other.1 - from.1));
    let dot = x * u + y * v;
    dot <= 0 || (x * v - y * u).abs() * 4 >= dot
}
impl Observer {
    pub(super) fn choose(
        &self,
        t: &Turn,
        selected: &[Cell],
        retry: impl Fn(Cell) -> bool,
    ) -> Option<Cell> {
        let vision = self.sight.clamp(0, 24);
        let knowledge = &t.intel.knowledge;
        let offer = |p: &Probe| {
            if self.air && p.question == Question::AirDefence {
                return None;
            }
            let pos = vantage(self.from, p.at, vision)?;
            let keep = self
                .old
                .filter(|q| q.d(p.at) < (vision - 1).pow(2) && !t.map.visible(*q));
            let pos = keep.unwrap_or(pos);
            if retry(pos)
                || retry(p.at)
                || !t.map.surveyable(pos)
                || knowledge.avoid(self.from, pos)
                || selected
                    .iter()
                    .any(|&q| !distinct(self.from, pos, q, vision + 3))
                || !self.air
                    && (t.map.has_observed_terrain(pos) && !t.map.walk(pos)
                        || t.map.has_terrain() && !t.map.land_reachable(pos)
                        || t.map.obstruction(pos))
            {
                return None;
            }
            let critical = p.urgent();
            // A safe destination beyond a gun is not a safe trip. Reuse
            // the same segment geometry as the public threat map, including
            // its outward escape rule for an observer already in range.
            if t.intel
                .targets
                .iter()
                .filter(|e| e.enemy && e.object.hp != Some(0))
                .any(|e| {
                    let r = crate::valuation::range_cells(e.stats, self.air);
                    r > 0
                        && Hazard {
                            center: e.center(),
                            reach: r + 2,
                            age: 0,
                            visible: true,
                        }
                        .blocks(self.from, pos)
                })
            {
                return None;
            }
            let weight = p.priority
                + i32::from(keep.is_some()) * 6
                + i32::from(p.question == Question::Economy && !t.policy.maritime()) * 2;
            let travel = self.from.d(pos).isqrt();
            Some((
                (
                    critical,
                    weight * 128 / (travel + 24),
                    Reverse(travel),
                    Reverse(pos),
                ),
                pos,
            ))
        };
        knowledge
            .probes
            .iter()
            .filter_map(offer)
            .max_by_key(|x| x.0)
            .map(|x| x.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stops_inside_vision_from_both_sides() {
        for from in [Cell(0, 0), Cell(28, 5), Cell(52, 51), Cell(6, 24)] {
            for sight in 2..=14 {
                let p = Cell(24, 24);
                let v = vantage(from, p, sight).unwrap();
                assert!(v.d(p) < sight * sight && v.d(from) <= p.d(from));
            }
        }
        assert_eq!(vantage(Cell(24, 24), Cell(27, 24), 5), None);
        assert_eq!(vantage(Cell(24, 24), Cell(90, 90), 0), None);
    }
    #[test]
    fn a_longer_walk_down_the_same_corridor_does_not_buy_a_second_scout() {
        let start = Cell(10, 10);
        let first = Cell(38, 10);
        assert!(!distinct(start, Cell(120, 14), first, 9));
        assert!(!distinct(start, Cell(38, 17), first, 9));
        assert!(distinct(start, Cell(10, 66), first, 9));
        assert!(distinct(start, Cell(90, 50), first, 9));
        assert!(distinct(Cell(63, 12), Cell(120, 14), first, 9));
    }
}
