//! The last houses. A match is not won before the last derrick of the enemy
//! has fallen, and the numbers that protect a fleet in the middle of the game
//! keep it in port at the end: the base of a rival lay in ruins, four of his
//! derricks stood on their islets, and five dolphins and a carrier waited
//! twenty thousand frames for company.
use crate::{combat::Turn, rules::Kind, world::Cell};
use std::collections::BTreeMap;

/// Houses that were known at one time before the end can begin. Without that
/// two derricks and a base that nobody has found yet look just the same.
const BASE: usize = 8;
/// Houses that must have fallen before the end can begin when never so many were
/// known at one time. Robots burnt ten houses of a base one after the other and
/// knew seven of them at most. With one dock and three submarines left over
/// there, 15,000 credits then went into six factories and ten shipyards.
const RAZED: usize = 6;
/// Houses that are left at the end.
const LAST: usize = 6;

#[derive(Default)]
pub(super) struct Finale {
    /// The most enemy houses that were known at one time.
    peak: usize,
    /// Those that are known now, and how many were seen to be gone.
    known: BTreeMap<Cell, Kind>,
    razed: usize,
    /// The enemy lost a construction yard, and a war factory.
    beheaded: [bool; 2],
    /// Since when only the last houses are left.
    pub(super) since: Option<u32>,
}

/// Whether what is left of the enemy can only be mopped up: a few houses of a
/// base that was once seen, and none that builds a tank, a ship or a house.
fn ends(peak: usize, razed: usize, left: usize, makers: usize) -> bool {
    (peak >= BASE || razed >= RAZED) && left <= LAST && makers == 0
}

/// Houses that are gone from ground which lies in view. One that is out of sight
/// is merely forgotten after a while.
fn fallen(
    old: &BTreeMap<Cell, Kind>,
    now: &BTreeMap<Cell, Kind>,
    seen: impl Fn(Cell) -> bool,
) -> Vec<Kind> {
    (old.iter())
        .filter(|(c, _)| !now.contains_key(c) && seen(**c))
        .map(|(_, &kind)| kind)
        .collect()
}

/// Whether nothing that fell over there is ever built again. A rival without
/// yard and factory once sank ten new shipyards and twenty dolphins one by one
/// with his last submarines, while eight robots at a time would have met a
/// barracks, a radar and some power plants.
fn helpless(beheaded: [bool; 2], makers: usize) -> bool {
    beheaded == [true; 2] && makers == 0
}

impl Finale {
    pub(super) fn update(&mut self, t: &Turn) -> bool {
        if !t.policy.knobs.on("finale") || !crate::economy::harbour::active(t) {
            self.since = None;
            return false;
        }
        let houses = || t.intel.knowledge.contacts.iter().filter(|c| c.fixed);
        let left = houses().count();
        self.peak = self.peak.max(left);
        if t.policy.knobs.on("fallen-houses") {
            let now = (houses().map(|c| (c.cell, t.book.kind(&c.code)))).collect();
            let gone = fallen(&self.known, &now, |c| t.map.visible(c));
            self.razed += gone.len();
            self.beheaded[0] |= gone.contains(&Kind::ConYard);
            self.beheaded[1] |= gone.contains(&Kind::Factory);
            self.known = now;
        }
        let makers = houses()
            .filter(|c| {
                matches!(
                    t.book.kind(&c.code),
                    Kind::ConYard | Kind::Factory | Kind::Dock
                )
            })
            .count();
        let last = ends(self.peak, self.razed, left, makers)
            || t.policy.knobs.on("beheaded") && helpless(self.beheaded, makers);
        self.since = last.then(|| self.since.unwrap_or(t.w.frame));
        last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_houses_of_a_fallen_base_are_the_end() {
        assert!(ends(14, 0, 4, 0) && ends(BASE, 0, 0, 0));
        assert!(!ends(14, 0, LAST + 1, 0), "it is still a base");
        assert!(!ends(14, 0, 3, 1), "a factory builds the rest again");
        // Two derricks were seen, and nobody knows where the enemy lives.
        assert!(!ends(2, 0, 2, 0));
    }

    #[test]
    fn a_base_that_fell_house_by_house_is_gone_as_well() {
        assert!(ends(5, RAZED, 1, 0));
        assert!(!ends(5, RAZED - 1, 1, 0));
        assert!(!ends(5, RAZED, 1, 1), "a dock is known");
        assert!(!ends(5, RAZED, LAST + 1, 0));
        let house = |n: i32, kind| (Cell(n, n), kind);
        let old = BTreeMap::from([
            house(1, Kind::ConYard),
            house(2, Kind::Power),
            house(3, Kind::Radar),
        ]);
        let now = BTreeMap::from([house(3, Kind::Radar), house(4, Kind::Dock)]);
        assert_eq!(fallen(&old, &now, |_| true), [Kind::ConYard, Kind::Power]);
        let near = fallen(&old, &now, |c| c == Cell(1, 1));
        assert_eq!(near, [Kind::ConYard], "the other one is forgotten");
        assert!(fallen(&old, &now, |_| false).is_empty());
    }

    #[test]
    fn a_base_without_yard_and_factory_is_never_rebuilt() {
        assert!(helpless([true; 2], 0));
        assert!(!helpless([true; 2], 1), "a second factory is known");
        assert!(!helpless([true, false], 0) && !helpless([false, true], 0));
    }
}
