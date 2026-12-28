//! The last houses. A match is not won before the last derrick of the enemy
//! has fallen, and the numbers that protect a fleet in the middle of the game
//! keep it in port at the end: the base of a rival lay in ruins, four of his
//! derricks stood on their islets, and five dolphins and a carrier waited
//! twenty thousand frames for company.
use crate::{combat::Turn, rules::Kind};

/// Houses that were known at one time before the end can begin. Without that
/// two derricks and a base that nobody has found yet look just the same.
const BASE: usize = 8;
/// Houses that are left at the end.
const LAST: usize = 6;

#[derive(Default)]
pub(super) struct Finale {
    /// The most enemy houses that were known at one time.
    peak: usize,
    /// Since when only the last houses are left.
    pub(super) since: Option<u32>,
}

/// Whether what is left of the enemy can only be mopped up: a few houses of a
/// base that was once seen, and none that builds a tank, a ship or a house.
fn ends(peak: usize, left: usize, makers: usize) -> bool {
    peak >= BASE && left <= LAST && makers == 0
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
        let makers = houses()
            .filter(|c| {
                matches!(
                    t.book.kind(&c.code),
                    Kind::ConYard | Kind::Factory | Kind::Dock
                )
            })
            .count();
        let last = ends(self.peak, left, makers);
        self.since = last.then(|| self.since.unwrap_or(t.w.frame));
        last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_houses_of_a_fallen_base_are_the_end() {
        assert!(ends(14, 4, 0) && ends(BASE, 0, 0));
        assert!(!ends(14, LAST + 1, 0), "it is still a base");
        assert!(!ends(14, 3, 1), "a factory builds the rest again");
        // Two derricks were seen, and nobody knows where the enemy lives.
        assert!(!ends(2, 2, 0));
    }
}
