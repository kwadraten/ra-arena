//! The seat of the enemy is empty and the match goes on: a dock, a pump or a
//! lone power plant still stands somewhere. Without fog every cell that was
//! seen once stays in view, so only cells that nobody has seen can hide it.
use super::*;
use crate::airsea::survey::{self, grid};
use std::collections::{BTreeMap, BTreeSet};

/// Cells between two points of the search grid.
const STEP: i32 = 8;
/// The same once the first round is over. A dock fits between points that were
/// all seen: twelve robots once stood in the ruins of a base for 20,000 frames
/// with nothing left to look at, and the match was drawn.
const FINE: i32 = 4;
/// Frames after which a point counts as out of reach.
const LIMIT: u32 = 1_200;
/// A dock can lie beyond the core of the base, just outside a tank's sight.
const COAST: i32 = HOME + SIGHT;

#[derive(Default)]
pub(super) struct Search {
    on: bool,
    errands: BTreeMap<Actor, (Cell, u32)>,
    hopeless: BTreeSet<Cell>,
    fine: bool,
}

/// Sends everybody to the nearest open point that nobody else heads for.
fn share(
    party: &[(Actor, Cell)],
    open: &[Cell],
    errands: &mut BTreeMap<Actor, (Cell, u32)>,
    now: u32,
    step: i32,
) {
    for &(id, at) in party {
        if errands.contains_key(&id) {
            continue;
        }
        let taken = |c: Cell| errands.values().any(|(p, _)| p.d(c) < (step + 2).pow(2));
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
        // 'arrived' is about the current goal, which can already be a
        // different island when the last visible house has fallen.
        let fine = t.policy.knobs.on("fine-search");
        let ruins = t.map.atlas.opposite.filter(|&p| {
            fine && t.map.atlas.finale.is_some() && party.iter().any(|&(_, q)| !afar(p, q, COAST))
        });
        self.on = t.policy.knobs.on("sea-search")
            && nothing_known
            && (self.on || arrived || ruins.is_some());
        if !self.on {
            self.errands.clear();
            return BTreeMap::new();
        }
        let now = t.w.frame;
        let hopeless = &mut self.hopeless;
        self.errands.retain(|id, (c, since)| {
            if !survey::open(t, *c) || !party.iter().any(|x| x.0 == *id) {
                return false;
            }
            if now.saturating_sub(*since) > LIMIT {
                hopeless.insert(*c);
                return false;
            }
            true
        });
        // Cover holes near the landing first. Spare tanks fan out over
        // the rest of the map. Orders survive only while still relevant.
        let mut assign = |step, base| {
            if self.errands.len() == party.len() {
                return false;
            }
            let jobs: Vec<_> = grid(step, base)
                .filter(|&p| survey::open(t, p) && !hopeless.contains(&p))
                .collect();
            share(party, &jobs, &mut self.errands, now, step);
            jobs.is_empty()
        };
        if ruins.is_some() {
            assign(FINE, ruins.map(|seat| (seat, COAST)));
        }
        let empty = assign(if self.fine { FINE } else { STEP }, None);
        if fine {
            self.turn(empty);
        }
        self.errands.iter().map(|(&id, &(c, _))| (id, c)).collect()
    }
}

impl Search {
    /// Goes on with the finer grid when a round is over. After that everything
    /// that nobody reached is tried again, since others may stand closer now.
    fn turn(&mut self, over: bool) {
        if over && self.errands.is_empty() {
            if self.fine {
                self.hopeless.clear();
            }
            self.fine = true;
        }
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

    fn inspect(known: &[Cell], base: Option<Cell>, check: impl FnOnce(&Turn)) {
        let visible = known
            .iter()
            .map(|c| serde_json::json!({"x":c.0,"y":c.1,"kind":0}))
            .collect::<Vec<_>>();
        let view = serde_json::json!({"tick":1500,"frame":24000,"rally":[24,45],
                "units":[],"buildings":[],"actions":[],"production":[],"terrain":visible,
                "neutralBuildings":[],"enemies":[],"exploredTerrain":[]});
        let w = crate::world::World::read(&view).unwrap();
        let book = crate::rules::Book::default();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        map.atlas.rim = Some((56, 48));
        map.atlas.opposite = base;
        map.atlas.finale = base.map(|_| 23_000);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let intel = crate::strategic::Intel::read(&w, &book, Default::default());
        check(&Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy: Default::default(),
        });
    }

    #[test]
    fn the_nearest_unknown_point_must_be_in_the_announced_diamond() {
        let at = Cell(83, 65);
        inspect(&[at], None, |t| {
            let id = actor(2);
            let mut s = Search::default();
            let party = [(id, at)];
            let near = s.plan(t, true, true, &party);
            assert_eq!(near[&id], Cell(84, 60), "(84, 68) lies over the rim");
            assert!(
                s.plan(t, false, true, &party).is_empty(),
                "a target has appeared"
            );
            assert!(s.plan(t, true, false, &party).is_empty(), "arrive first");
            assert_eq!(s.plan(t, true, true, &party), near, "resume searching");
        });
    }

    #[test]
    fn look_between_the_cleared_cells_of_a_fallen_base_before_the_open_sea() {
        let seat = Cell(64, 60);
        let pocket = Cell(58, 42);
        let mut known: Vec<_> = (32..=96)
            .flat_map(|x| (28..=92).map(move |y| Cell(x, y)))
            .filter(|&p| p.d(pocket) > 2)
            .collect();
        let mut s = Search::default();
        let id = actor(1);
        let party = [(id, seat)];
        inspect(&known, Some(seat), |t| {
            assert_eq!(s.plan(t, true, true, &party)[&id], pocket);
        });
        known.push(pocket);
        inspect(&known, Some(seat), |t| {
            let next = s.plan(t, true, false, &party)[&id];
            assert!(
                next.d(seat) > 32 * 32,
                "search the rest of the map: {next:?}"
            );
        });
    }

    #[test]
    fn the_party_already_in_the_ruins_does_not_wait_to_reach_another_island() {
        let seat = Cell(64, 60);
        let next = Cell(58, 58);
        let party = [(actor(1), seat)];
        let known: Vec<_> = (58..=70)
            .flat_map(|x| (54..=66).map(move |y| Cell(x, y)))
            .filter(|&p| p.d(seat) <= 6 * 6)
            .collect();
        inspect(&known, Some(seat), |t| {
            let mut s = Search::default();
            assert!(
                s.plan(t, false, false, &party).is_empty(),
                "a known target comes first"
            );
            assert_eq!(s.plan(t, true, false, &party).get(&actor(1)), Some(&next));
            assert!(s.plan(t, false, false, &party).is_empty());
            let far = [(actor(2), Cell(23, 47))];
            assert!(
                s.plan(t, true, false, &far).is_empty(),
                "no one at the ruins"
            );
        });
        inspect(&[seat], None, |t| {
            assert!(Search::default().plan(t, true, false, &party).is_empty());
        });
    }

    #[test]
    fn a_lost_searcher_is_not_evidence_that_its_destination_is_blocked() {
        let at = Cell(41, 45);
        let near = Cell(44, 44);
        inspect(&[at], None, |t| {
            for (id, reachable) in [(actor(1), false), (actor(2), true)] {
                let mut s = Search::default();
                s.errands.insert(actor(1), (near, 0));
                let next = s.plan(t, true, true, &[(id, at)]);
                assert_eq!(next[&id] == near, reachable, "searcher {id:?}");
                assert_eq!(s.errands.len(), 1, "drop the old assignment");
            }
        });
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
        share(&party, &open, &mut errands, 100, STEP);
        assert_eq!(errands[&ids[0]], (Cell(4, 4), 100));
        // The second point lies beside the first one and comes along with it.
        assert_eq!(errands[&ids[1]], (Cell(60, 60), 100));
        assert!(!errands.contains_key(&ids[2]), "nothing is left for it");
        share(&party, &open, &mut errands, 900, STEP);
        assert_eq!(errands[&ids[0]], (Cell(4, 4), 100), "no second start");
    }

    #[test]
    fn an_explored_map_leaves_nothing_to_search() {
        let mut errands = BTreeMap::new();
        share(&[(actor(1), Cell(0, 0))], &[], &mut errands, 0, STEP);
        assert!(errands.is_empty());
    }

    #[test]
    fn the_second_round_looks_between_the_points_of_the_first() {
        let coarse: BTreeSet<Cell> = grid(STEP, None).collect();
        assert!(coarse.contains(&Cell(4, 4)) && coarse.contains(&Cell(12, 4)));
        assert_eq!(grid(FINE, None).count(), coarse.len() * 4);
        let mut s = Search::default();
        s.turn(false);
        assert!(!s.fine, "there is still something to see");
        s.errands.insert(actor(1), (Cell(4, 4), 0));
        s.turn(true);
        assert!(!s.fine, "somebody is still on the way");
        s.errands.clear();
        s.hopeless.insert(Cell(4, 4));
        s.turn(true);
        assert!(s.fine && s.hopeless.len() == 1);
        s.turn(true);
        assert!(s.fine && s.hopeless.is_empty(), "once more from the start");
    }
}
