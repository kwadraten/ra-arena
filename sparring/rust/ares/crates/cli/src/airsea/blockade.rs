//! A pack that holds the water and waits at home gives the rival time to build
//! four siege ships at once. Dolphins that lie in front of the enemy yard sink
//! every hull while it is alone, and the beam takes the yard down as well.
use super::{BESIEGERS, TRANSPORT, water};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::{Kind, Stats},
    valuation::strength,
    world::{Cell, Object, text},
};
use ares_tasks::Actor;
use std::collections::BTreeSet;

/// Dolphins that set out together.
const PARTY: usize = 6;
/// Dolphins that follow together. Fewer stay at home and guard it.
const RELIEF: usize = 4;
/// Dolphins below which the rest swims home.
const LEFT: usize = 3;
/// Cells around the party in which it answers a ship.
const WATCH: i32 = 13;
/// Cells that the first may be ahead of the middle of the party.
const LEAD: i32 = 6;
/// Frames of rest after a party came back beaten.
const REST: u32 = 2_400;
/// Reach of the beam.
const BEAM: i32 = 6;

#[derive(Default)]
pub(super) struct Blockade {
    party: BTreeSet<Actor>,
    /// Where the yard stands or stood. Its next one appears close by.
    yard: Option<Cell>,
    beaten: Option<u32>,
}

type Ship<'a> = (Actor, Object<'a>, Stats);

/// Dolphins that belong to the party from now on.
fn joins(party: usize, spare: usize) -> bool {
    spare >= if party == 0 { PARTY } else { RELIEF }
}

/// Whether the party goes on. It starts with a clear lead and leaves only when
/// it is about to lose.
fn holds(party: usize, own: i64, foe: i64, on: bool) -> bool {
    party >= LEFT && own * 10 >= foe * if on { 8 } else { 14 }
}

/// A siege ship costs four dolphins and never shoots back. A boat full of
/// soldiers comes next, and then whatever fights.
fn rank(boat: bool, siege: bool) -> u8 {
    match (siege, boat) {
        (true, _) => 0,
        (_, true) => 1,
        _ => 2,
    }
}

fn afar(p: Cell, q: Cell, r: i32) -> bool {
    p.d(q) > r * r
}

/// Open water from which the beam reaches a house.
fn berth(t: &Turn, house: Cell, from: Cell) -> Option<Cell> {
    (-BEAM..=BEAM)
        .flat_map(|x| (-BEAM..=BEAM).map(move |y| Cell(house.0 + x, house.1 + y)))
        .filter(|&c| !afar(c, house, BEAM - 1) && water(t.map, c))
        .filter(|&c| !t.intel.targets.iter().any(|e| e.object.pos == c))
        .min_by_key(|&c| (c.d(from).isqrt() + 2 * c.d(house).isqrt(), c))
}

impl Blockade {
    /// Cells around which the pack at home does not look for these dolphins.
    pub(super) fn away(&self, id: Actor) -> bool {
        self.party.contains(&id)
    }

    /// `alarm` says that the base is shelled or soldiers are on their way to it.
    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        dolphins: &[Ship<'a>],
        alarm: bool,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        if !t.policy.knobs.on("sea-blockade") {
            self.party.clear();
            return;
        }
        self.party.retain(|id| t.ids.get(*id).is_some());
        let docks = |code: &str| t.book.kind(code) == Kind::Dock;
        let seen = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && e.stats.building && docks(e.object.code))
            .map(|e| e.center())
            .min_by_key(|&p| (p.d(t.w.home), p));
        let told = t
            .intel
            .knowledge
            .contacts
            .iter()
            .filter(|c| c.fixed && docks(&c.code))
            .map(|c| c.cell)
            .min_by_key(|&p| (p.d(t.w.home), p));
        self.yard = seen.or(told).or(self.yard);
        let Some(yard) = self.yard.filter(|_| !alarm) else {
            self.party.clear();
            return;
        };
        let now = t.w.frame;
        let rest = self.beaten.is_some_and(|at| now.saturating_sub(at) < REST);
        let fresh: Vec<&Ship> = dolphins
            .iter()
            .filter(|x| !self.party.contains(&x.0))
            .collect();
        let was = self.party.len();
        if !rest && joins(was, fresh.len()) {
            self.party.extend(fresh.iter().map(|x| x.0));
        }
        let party: Vec<&Ship<'a>> = dolphins
            .iter()
            .filter(|x| self.party.contains(&x.0))
            .collect();
        if party.is_empty() {
            return;
        }
        let n = party.len() as i32;
        let sum = party
            .iter()
            .fold((0, 0), |a, x| (a.0 + x.1.pos.0, a.1 + x.1.pos.1));
        let middle = Cell(sum.0 / n, sum.1 / n);
        let own: i64 = party
            .iter()
            .map(|x| i64::from(strength(x.2, x.1.hp.unwrap_or(100))))
            .sum();
        let foe = super::pack::guns(t, middle).max(super::pack::guns(t, yard)) + shore(t, yard);
        if !holds(party.len(), own, foe, was > 0) {
            if was > 0 {
                self.beaten = Some(now);
                tasks.events.push("blockade_leave");
            }
            self.party.clear();
            return;
        }
        let way = |p: Cell| p.d(yard).isqrt();
        for &&(id, u, s) in &party {
            tasks.occupied.insert(id);
            let shot = |id: &str| {
                t.w.actions(u)
                    .find(|a| text(a, "kind") == "attack" && text(a, "target") == id)
            };
            let ship = t
                .intel
                .targets
                .iter()
                .filter(|e| super::pack::afloat(t, e) && s.hit(&e.stats).damage > 0)
                .filter(|e| !afar(e.center(), middle, WATCH) || !afar(e.center(), yard, WATCH))
                // A boat on the beach waits there for hours, out of reach of the
                // beam. The yard behind it is the better target.
                .filter(|e| {
                    water(t.map, e.center())
                        || shot(e.object.id).is_some() && !afar(e.center(), u.pos, BEAM)
                })
                .min_by_key(|e| {
                    let hull = e.object.code;
                    (
                        rank(TRANSPORT.contains(&hull), BESIEGERS.contains(&hull)),
                        e.center().d(middle).isqrt() + e.object.hp.unwrap_or(100) / 20,
                        e.object.id,
                    )
                });
            if way(u.pos) + LEAD < way(middle) && ship.is_none() {
                tasks.events.push("blockade_wait");
                out.push((214, Intent::Route(u, middle, false)));
                continue;
            }
            if let Some(e) = ship {
                tasks.events.push("blockade_hunt");
                out.push(match shot(e.object.id) {
                    Some(a) => (216, Intent::Offered(a)),
                    None => (
                        214,
                        Intent::Route(
                            u,
                            berth(t, e.center(), u.pos).unwrap_or(e.center()),
                            u.can("attack_march"),
                        ),
                    ),
                });
                continue;
            }
            // The yard first, then every house that the beam reaches from here.
            let house = t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && e.stats.building)
                .filter(|e| docks(e.object.code) || !afar(e.center(), u.pos, BEAM + 1))
                .filter(|e| !afar(e.center(), yard, 24))
                .min_by_key(|e| {
                    let dock = docks(e.object.code);
                    (!dock, e.danger > 0, e.center().d(middle), e.object.id)
                });
            if let Some(e) = house
                && !afar(e.center(), u.pos, BEAM + 2)
                && let Some(a) = shot(e.object.id)
            {
                tasks.events.push("blockade_fire");
                out.push((216, Intent::Offered(a)));
                continue;
            }
            let place = house.map_or(yard, |e| e.center());
            if let Some(to) = berth(t, place, u.pos)
                && afar(u.pos, to, 2)
            {
                tasks.events.push("blockade_go");
                out.push((214, Intent::Route(u, to, u.can("attack_march"))));
            }
        }
    }
}

/// What the guns on the shore do to a dolphin that sings.
fn shore(t: &Turn, yard: Cell) -> i64 {
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.stats.building && e.danger > 0)
        .filter(|e| !afar(e.center(), yard, 8))
        .map(|e| i64::from(strength(e.stats, e.object.hp.unwrap_or(100))) / 4)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_party_leaves_together_and_gets_relief_in_groups() {
        assert!(!joins(0, PARTY - 1) && joins(0, PARTY));
        // One new dolphin guards the home until three more are there.
        assert!(!joins(PARTY, 1) && joins(PARTY, RELIEF));
    }

    #[test]
    fn it_needs_a_clear_lead_to_start_and_little_to_stay() {
        assert!(holds(6, 140, 100, false));
        assert!(!holds(6, 130, 100, false), "an even fight is not worth it");
        assert!(holds(6, 80, 100, true));
        assert!(!holds(6, 70, 100, true));
        assert!(!holds(LEFT - 1, 1_000, 0, true));
    }

    #[test]
    fn siege_ships_go_before_boats_and_boats_before_guns() {
        assert!(rank(false, true) < rank(true, false));
        assert!(rank(true, false) < rank(false, false));
    }

    #[test]
    fn an_empty_party_never_holds() {
        assert!(!holds(0, 0, 0, false));
        assert!(!holds(0, 0, 0, true));
    }
}
