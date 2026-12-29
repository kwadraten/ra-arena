//! Keeps haulers earning after the fields at home are empty. A hauler without
//! ore in sight stands still for the rest of the match, although another
//! deposit may lie one screen away. Idle haulers therefore drive to deposits
//! seen earlier, cash in a partial load, or explore the own side of the map.
use super::*;
use std::collections::BTreeSet;

/// Shorter breaks belong to the ordinary gather cycle and its own retry.
const PATIENCE: u32 = 448;
/// Frames between two errands of the same hauler.
const PAUSE: u32 = 192;
/// More explorers would only leave the guard's cover together.
const EXPLORERS: usize = 2;
/// Ground looked at this recently has nothing new to tell.
const STALE: u32 = 6_000;
/// Cells around an earlier goal that count as looked at. A hauler sees only a
/// few cells ahead, so the next piece of the edge starts right behind it.
const LOOKED: i32 = 3;
/// Unknown cells around a frontier that make a look worthwhile.
const BLANK: usize = 24;

#[derive(Default)]
pub(super) struct Errands {
    visited: Vec<(Cell, u32)>,
    exploring: BTreeMap<Actor, u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Errand {
    Field(Cell),
    Unload,
    Explore(Cell),
}

/// A good load goes home first. Otherwise known ore comes first, then the
/// money already on board, then new ground.
fn errand(
    full: bool,
    field: Option<Cell>,
    cargo: i32,
    capacity: i32,
    explorers: usize,
    frontier: Option<Cell>,
) -> Option<Errand> {
    if full {
        return Some(Errand::Unload);
    }
    if let Some(p) = field {
        return Some(Errand::Field(p));
    }
    if cargo * 5 >= capacity {
        return Some(Errand::Unload);
    }
    frontier
        .filter(|_| explorers < EXPLORERS)
        .map(Errand::Explore)
}

impl Errands {
    fn looked_at(&self, p: Cell, now: u32) -> bool {
        self.visited
            .iter()
            .any(|(q, f)| q.d(p) <= LOOKED * LOOKED && now.saturating_sub(*f) < STALE)
    }
    fn frontier(&self, t: &Turn, from: Cell) -> Option<Cell> {
        let rival = t.map.atlas.opposite;
        t.map
            .outskirts()
            .filter(|(p, _)| {
                // The own side only, and nothing that was just looked at.
                rival.is_none_or(|e| p.d(t.w.home) <= p.d(e)) && !self.looked_at(*p, t.w.frame)
            })
            .map(|(p, steps)| (cells(from, p) + i32::from(steps) / 2, p))
            .filter(|(_, p)| {
                t.map.blank(*p, 5) >= BLANK
                    && danger(t, *p) == 0
                    && !t.intel.knowledge.avoid(from, *p)
            })
            .min()
            .map(|x| x.1)
    }
}

impl Investment {
    /// Returns true if the hauler received an order.
    pub(super) fn send_out<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        id: Actor,
        car: &Miner,
        used: &mut BTreeSet<Cell>,
    ) -> bool {
        let now = t.w.frame;
        if !t.policy.knobs.on("prospect") || !t.policy.knobs.on("economy") {
            return false;
        }
        let still = now.saturating_sub(car.still_since);
        if still < PATIENCE || car.last.is_some_and(|f| now.saturating_sub(f) < PAUSE) {
            return false;
        }
        let Some(&u) = t.ids.units.get(&id) else {
            return false;
        };
        if !u.can("march") || danger(t, u.pos) > 0 {
            return false;
        }
        let capacity = t.book.profile(u).storage;
        let homes =
            t.w.bases
                .iter()
                .filter(|b| {
                    t.book.kind(b.code) == Kind::Refinery
                        && t.book.deposits_at(u.code, b.code)
                        && danger(t, dock(**b)) == 0
                })
                .copied()
                .collect::<Vec<_>>();
        let Some(&home) = homes.iter().min_by_key(|b| u.pos.d(dock(**b))) else {
            return false;
        };
        let gate = dock(home);
        let safe = |p: Cell| {
            !self.safety.unsafe_field(p) && safe_field(t, p) && !t.intel.knowledge.avoid(u.pos, p)
        };
        if car.cargo < capacity
            && let Some((_, p, offer)) =
                t.w.actions(u)
                    .filter(|o| o["kind"] == "harvest")
                    .filter_map(|o| Some((Cell::at(o)?, o)))
                    .filter(|(p, _)| !used.contains(p) && safe(*p))
                    .map(|(p, o)| (cells(u.pos, p) + cells(p, gate), p, o))
                    .min_by_key(|x| (x.0, x.1))
        {
            used.insert(p);
            out.push((177, Intent::Offered(offer)));
            a.events.push("miner_prospect_harvest");
            return true;
        }
        let field = t
            .map
            .atlas
            .fields
            .iter()
            .map(|f| f.pos)
            // One that is reached and offers nothing is no longer there.
            .filter(|p| p.d(u.pos) > 9 && !used.contains(p) && safe(*p))
            .min_by_key(|p| (cells(u.pos, *p) + cells(*p, gate), *p))
            .filter(|_| car.cargo < capacity);
        self.errands
            .exploring
            .retain(|other, f| t.ids.get(*other).is_some() && now.saturating_sub(*f) < 1_500);
        self.errands.exploring.remove(&id);
        let explorers = self.errands.exploring.len();
        let frontier = (!t.map.atlas.oil_only && field.is_none() && explorers < EXPLORERS)
            .then(|| self.errands.frontier(t, u.pos))
            .flatten();
        let full = t.policy.knobs.on("cash-in")
            && super::safety::loaded(car.cargo, capacity)
            && u.can("enter");
        match errand(full, field, car.cargo, capacity, explorers, frontier) {
            Some(Errand::Field(p)) => {
                used.insert(p);
                out.push((172, Intent::Route(u, p, false)));
                a.events.push("miner_prospect_field");
            }
            Some(Errand::Unload) if u.can("enter") => {
                out.push((172, Intent::Interact(u, "enter", home)));
                a.events.push("miner_prospect_unload");
            }
            Some(Errand::Explore(p)) => {
                self.errands.visited.retain(|(_, f)| now - *f < STALE);
                self.errands.visited.push((p, now));
                self.errands.exploring.insert(id, now);
                out.push((172, Intent::Route(u, p, false)));
                a.events.push("miner_prospect_explore");
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_behind_an_explored_edge_is_new() {
        let e = Errands {
            visited: vec![(Cell(87, 45), 20_000)],
            ..Default::default()
        };
        assert!(e.looked_at(Cell(87, 45), 20_100));
        assert!(e.looked_at(Cell(85, 44), 20_100), "the same piece of edge");
        assert!(!e.looked_at(Cell(87, 41), 20_100), "the next one");
        assert!(!e.looked_at(Cell(87, 45), 20_000 + STALE));
    }

    #[test]
    fn known_ore_then_cash_then_new_ground() {
        let (ore, edge) = (Some(Cell(84, 149)), Some(Cell(70, 130)));
        assert_eq!(
            errand(false, ore, 0, 40, 0, edge),
            Some(Errand::Field(Cell(84, 149)))
        );
        assert_eq!(errand(false, None, 26, 40, 0, edge), Some(Errand::Unload));
        assert_eq!(errand(true, ore, 37, 40, 0, edge), Some(Errand::Unload));
        assert_eq!(
            errand(false, None, 3, 40, 0, edge),
            Some(Errand::Explore(Cell(70, 130)))
        );
        // Others wait for the news of the first two.
        assert_eq!(errand(false, None, 3, 40, 2, edge), None);
        assert_eq!(
            errand(false, None, 0, 40, 0, None),
            None,
            "everything is known"
        );
    }
}
