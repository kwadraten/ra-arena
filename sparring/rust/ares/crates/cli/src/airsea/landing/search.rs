//! The seat of the enemy is empty and the match goes on: a dock, a pump or a
//! lone power plant still stands somewhere. Without fog every cell that was
//! seen once stays in view, so only cells that nobody has seen can hide it.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// Cells between two points of the search grid.
const STEP: i32 = 8;
/// Frames after which a point counts as out of reach.
const LIMIT: u32 = 1_200;

#[derive(Default)]
pub(super) struct Search {
    on: bool,
    errands: BTreeMap<Actor, (Cell, u32)>,
    hopeless: BTreeSet<Cell>,
}

/// Sends everybody to the nearest open point that nobody else heads for.
fn share(
    party: &[(Actor, Cell)],
    open: &[Cell],
    errands: &mut BTreeMap<Actor, (Cell, u32)>,
    now: u32,
) {
    for &(id, at) in party {
        if errands.contains_key(&id) {
            continue;
        }
        let taken = |c: Cell| errands.values().any(|(p, _)| p.d(c) < (STEP + 2).pow(2));
        if let Some(c) = open
            .iter()
            .copied()
            .filter(|&c| !taken(c))
            .min_by_key(|&c| (c.d(at), c))
        {
            errands.insert(id, (c, now));
        }
    }
}

impl Search {
    pub(super) fn plan(
        &mut self,
        t: &Turn,
        nothing_known: bool,
        arrived: bool,
        party: &[(Actor, Cell)],
    ) -> BTreeMap<Actor, Cell> {
        self.on = nothing_known && (self.on || arrived);
        if !self.on || !t.policy.knobs.on("sea-search") {
            self.errands.clear();
            return BTreeMap::new();
        }
        let now = t.w.frame;
        let seen = |c: Cell| t.map.has_observed_terrain(c);
        let hopeless = &mut self.hopeless;
        self.errands.retain(|id, (c, since)| {
            if now.saturating_sub(*since) > LIMIT {
                hopeless.insert(*c);
            }
            !seen(*c) && !hopeless.contains(c) && party.iter().any(|x| x.0 == *id)
        });
        let open: Vec<Cell> = (0..512 / STEP)
            .flat_map(|x| (0..512 / STEP).map(move |y| Cell(x * STEP + 4, y * STEP + 4)))
            .filter(|&c| t.map.in_playfield(c) && !seen(c) && !hopeless.contains(&c))
            .collect();
        share(party, &open, &mut self.errands, now);
        self.errands.iter().map(|(&id, &(c, _))| (id, c)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actors(n: u64) -> Vec<Actor> {
        (1..=n).map(actor).collect()
    }

    fn actor(n: u64) -> Actor {
        Actor(n as _)
    }

    #[test]
    fn the_party_spreads_out_and_keeps_its_errands() {
        let ids = actors(3);
        let party = [
            (ids[0], Cell(0, 0)),
            (ids[1], Cell(1, 0)),
            (ids[2], Cell(2, 0)),
        ];
        let open = [Cell(4, 4), Cell(12, 4), Cell(60, 60)];
        let mut errands = BTreeMap::new();
        share(&party, &open, &mut errands, 100);
        assert_eq!(errands[&ids[0]], (Cell(4, 4), 100));
        // The second point lies beside the first one and comes along with it.
        assert_eq!(errands[&ids[1]], (Cell(60, 60), 100));
        assert!(!errands.contains_key(&ids[2]), "nothing is left for it");
        share(&party, &open, &mut errands, 900);
        assert_eq!(errands[&ids[0]], (Cell(4, 4), 100), "no second start");
    }

    #[test]
    fn an_explored_map_leaves_nothing_to_search() {
        let mut errands = BTreeMap::new();
        share(&[(actor(1), Cell(0, 0))], &[], &mut errands, 0);
        assert!(errands.is_empty());
    }
}
