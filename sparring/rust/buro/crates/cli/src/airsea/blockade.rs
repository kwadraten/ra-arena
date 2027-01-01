//! A pack that holds the water and waits at home gives the rival time to build
//! four siege ships at once. Dolphins that lie in front of the enemy yard sink
//! every hull while it is alone, and the beam takes the yard down as well.
use super::{
    BESIEGERS, TRANSPORT,
    basin::Basin,
    blow::{Blow, blow},
    fuse::{self, Duty},
    water,
};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::{Kind, Stats},
    strategic::Target,
    valuation::strength,
    world::{Cell, Object, text},
};
use buro_tasks::Actor;
use std::collections::BTreeSet;

/// Dolphins that set out together.
const PARTY: usize = 6;
/// Dolphins that follow together. Fewer stay at home and guard it.
const RELIEF: usize = 4;
/// Dolphins that always stay at home. A siege ship that slips past the party
/// needs a thousand frames for the construction yard.
const WARD: usize = 3;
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
/// Reach of the coils and guns on a shore.
const COIL: i32 = 8;
/// Frames after which the party looks for a better house.
const LOOK: u32 = 480;

#[derive(Default)]
pub(super) struct Blockade {
    party: BTreeSet<Actor>,
    /// Where the yard stands or stood. Its next one appears close by.
    yard: Option<Cell>,
    beaten: Option<u32>,
    /// The house near the water that comes next, and when it was chosen.
    coast: Option<(u32, Cell)>,
}

type Ship<'a> = (Actor, Object<'a>, Stats);

/// How many of those at home join the party now.
///
/// Against the last houses everybody goes, however few they are.
fn joins(party: usize, spare: usize, last: bool) -> usize {
    let free = spare.saturating_sub(if last { 0 } else { WARD });
    if last || free >= if party == 0 { PARTY } else { RELIEF } {
        free
    } else {
        0
    }
}

/// Whether the party goes on. It starts with a clear lead and leaves only when
/// it is about to lose.
fn holds(party: usize, own: i64, foe: i64, on: bool, last: bool) -> bool {
    party >= if last { 1 } else { LEFT } && own * 10 >= foe * if on { 8 } else { 14 }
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
fn berth(t: &Turn, sea: &Basin, house: Cell, from: Cell) -> Option<Cell> {
    (-BEAM..=BEAM)
        .flat_map(|x| (-BEAM..=BEAM).map(move |y| Cell(house.0 + x, house.1 + y)))
        .filter(|&c| !afar(c, house, BEAM - 1) && sea.holds(c))
        .filter(|&c| !t.intel.targets.iter().any(|e| e.object.pos == c))
        .min_by_key(|&c| (c.d(from).isqrt() + 2 * c.d(house).isqrt(), c))
}

impl Blockade {
    /// Whether a house near the water is under attack or about to be.
    pub(super) fn shells(&self) -> bool {
        self.coast.is_some()
    }

    /// Cells around which the pack at home does not look for these dolphins.
    pub(super) fn away(&self, id: Actor) -> bool {
        self.party.contains(&id)
    }

    /// `alarm` says that the base is shelled or soldiers are on their way to it,
    /// and `last` that only a few houses are left over there.
    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        sea: &Basin,
        dolphins: &[Ship<'a>],
        (alarm, last): (bool, bool),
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
        let now = t.w.frame;
        let known = seen.or(told);
        let stands = |p: Cell| {
            let mut houses = t.intel.targets.iter();
            houses.any(|e| e.enemy && e.stats.building && e.center() == p)
        };
        // A rival that never sails has houses near the water all the same.
        if known.is_some() || !t.policy.knobs.on("sea-shelling") {
            self.coast = None;
        } else if self
            .coast
            .is_none_or(|(at, p)| now.saturating_sub(at) >= LOOK || !stands(p))
        {
            let all: i64 = dolphins
                .iter()
                .map(|x| i64::from(strength(x.2, x.1.hp.unwrap_or(100))))
                .sum();
            let from = dolphins.first().map_or(t.w.home, |x| x.1.pos);
            self.coast = coast(t, sea, all, from).map(|p| (now, p));
        }
        let old = self.yard.filter(|_| !last);
        self.yard = known.or(self.coast.map(|x| x.1)).or(old);
        let Some(yard) = self.yard.filter(|_| !alarm) else {
            self.party.clear();
            return;
        };
        let rest = self.beaten.is_some_and(|at| now.saturating_sub(at) < REST);
        let fresh: Vec<&Ship> = dolphins
            .iter()
            .filter(|x| !self.party.contains(&x.0))
            .collect();
        let was = self.party.len();
        if !rest {
            let mut fresh = fresh;
            fresh.sort_unstable_by_key(|x| (x.1.pos.d(yard), x.0));
            let n = joins(was, fresh.len(), last);
            self.party.extend(fresh.iter().take(n).map(|x| x.0));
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
        if !holds(party.len(), own, foe, was > 0, last) {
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
            // Twenty-four of them once lay beside three towers for the last
            // twenty thousand frames. The army on the shore had used up every
            // offer of the view.
            let fire = |e: &Target<'a>| match shot(e.object.id) {
                Some(a) => Some(Blow::Give(Intent::Offered(a))),
                None if t.policy.knobs.on("blockade-fire") => blow(t, u, e),
                None => None,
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
                let place = || berth(t, sea, e.center(), u.pos).unwrap_or(e.center());
                match fire(e) {
                    Some(Blow::Give(order)) => out.push((216, order)),
                    Some(Blow::Hold) => {}
                    None => out.push((214, Intent::Route(u, place(), u.can("attack_march")))),
                }
                continue;
            }
            match fuse::duty(t, u, &s) {
                Some(Duty::Leave(to)) => {
                    tasks.events.push("blockade_clear");
                    let to = berth(t, sea, to, u.pos).unwrap_or(middle);
                    out.push((214, Intent::Route(u, to, false)));
                    continue;
                }
                Some(Duty::Wait) => continue,
                _ => {}
            }
            // The yard first, then every house that the beam reaches from here.
            let house = t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && e.stats.building)
                .filter(|e| {
                    docks(e.object.code) || e.center() == yard || !afar(e.center(), u.pos, BEAM + 1)
                })
                .filter(|e| !afar(e.center(), yard, 24))
                .filter(|e| fuse::may(t, u, &s, e))
                .min_by_key(|e| {
                    let first = docks(e.object.code) || e.center() == yard;
                    (!first, e.danger > 0, e.center().d(middle), e.object.id)
                });
            if let Some(e) = house
                && !afar(e.center(), u.pos, BEAM + 2)
                && let Some(blow) = fire(e)
            {
                tasks.events.push("blockade_fire");
                if let Blow::Give(order) = blow {
                    out.push((216, order));
                }
                continue;
            }
            let place = house.map_or(yard, |e| e.center());
            if let Some(to) = berth(t, sea, place, u.pos)
                && afar(u.pos, to, 2)
            {
                tasks.events.push("blockade_go");
                out.push((214, Intent::Route(u, to, u.can("attack_march"))));
            }
        }
    }
}

/// The house near the water behind the fewest guns. The party is strong enough
/// for a coil or two, not for a row of them.
fn coast(t: &Turn, sea: &Basin, own: i64, from: Cell) -> Option<Cell> {
    let guns: Vec<(Cell, i64)> = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.danger > 0 && !e.stats.air && !e.stats.naval)
        .map(|e| {
            let full = strength(e.stats, e.object.hp.unwrap_or(100));
            (e.center(), i64::from(full))
        })
        .collect();
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.stats.building)
        .filter_map(|e| {
            let c = berth(t, sea, e.center(), from)?;
            let load: i64 = guns
                .iter()
                .filter(|g| !afar(g.0, c, COIL))
                .map(|g| g.1)
                .sum();
            let worth = super::pack::worth(t.book.kind(e.object.code), e.danger > 0);
            let key = (bucket(own, load)?, worth, c.d(from), e.object.id);
            Some((key, e.center()))
        })
        .min_by_key(|x| x.0)
        .map(|x| x.1)
}

/// How hard the guns press the party, in quarters. None when it would lose.
fn bucket(own: i64, load: i64) -> Option<i64> {
    (own > 0 && load * 10 <= own * 7).then(|| load * 4 / own)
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
        assert_eq!(joins(0, PARTY + WARD - 1, false), 0);
        assert_eq!(joins(0, PARTY + WARD, false), PARTY);
        // New dolphins guard the home until enough of them can follow.
        assert_eq!(joins(PARTY, WARD + 1, false), 0);
        assert_eq!(joins(PARTY, WARD + RELIEF, false), RELIEF);
        assert_eq!(joins(0, 0, false), 0);
    }

    #[test]
    fn everybody_goes_for_the_last_houses() {
        assert_eq!((joins(0, 2, true), joins(0, 0, true)), (2, 0));
        assert!(holds(1, 100, 0, false, true) && !holds(1, 100, 0, false, false));
        assert!(!holds(2, 100, 90, false, true), "not against bad odds");
    }

    #[test]
    fn it_needs_a_clear_lead_to_start_and_little_to_stay() {
        assert!(holds(6, 140, 100, false, false));
        assert!(
            !holds(6, 130, 100, false, false),
            "an even fight is not worth it"
        );
        assert!(holds(6, 80, 100, true, false));
        assert!(!holds(6, 70, 100, true, false));
        assert!(!holds(LEFT - 1, 1_000, 0, true, false));
    }

    #[test]
    fn siege_ships_go_before_boats_and_boats_before_guns() {
        assert!(rank(false, true) < rank(true, false));
        assert!(rank(true, false) < rank(false, false));
    }

    #[test]
    fn the_party_shells_the_weak_side_and_leaves_a_fortress_alone() {
        assert_eq!(bucket(100, 0), Some(0));
        assert!(bucket(100, 60) > bucket(100, 20));
        assert_eq!(bucket(100, 71), None);
        assert_eq!(bucket(0, 0), None, "nobody is there to sing");
    }

    /// How many of ten dolphins beside a weak tower fire at it, when the view
    /// already holds this many offers for others.
    fn volley(others: usize, off: &[&str]) -> usize {
        use serde_json::json;
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=DLPH\n[BuildingTypes]\n1=NALASR\n\
             [DLPH]\nStrength=200\nNaval=yes\nPrimary=Beam\n\
             [NALASR]\nStrength=400\nPrimary=Gun\n\
             [Beam]\nDamage=40\nROF=20\nRange=6\nWarhead=W\n\
             [Gun]\nDamage=4\nROF=60\nRange=5\nWarhead=W\n\
             [W]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n",
        );
        let aims = |i| json!({"id":format!("o{i}"),"kind":"attack","unit":"z","target":"t"});
        let units: Vec<_> = (0..10)
            .map(|i| {
                json!({"id":format!("d{i}"),"type":"DLPH","category":"vehicle","x":4 + i % 3,
                    "y":4 + i / 3,"health":100,"capabilities":["attack_move_target","march"]})
            })
            .collect();
        let view = json!({"tick":100,"frame":1_600,"rally":[2,30],"buildings":[],"terrain":[],
            "units":units,"neutralBuildings":[],"production":[],
            "actions":(0..others).map(aims).collect::<Vec<_>>(),
            "enemies":[{"id":"t","type":"NALASR","category":"building","x":10,"y":6,"health":100}],
            "exploredTerrain":(0..40).map(|y| json!({"x":0,"y":y,"cells":
                format!("{}{}", "2".repeat(9), "0".repeat(31))})).collect::<Vec<_>>()});
        let w = crate::world::World::read(&view).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let args = off.iter().flat_map(|&k| ["--ablate".into(), k.into()]);
        let policy = crate::options::Options::parse(args).unwrap().policy;
        let intel = crate::strategic::Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let mut sea = Basin::default();
        sea.survey(&t, Cell(4, 4));
        let ships: Vec<Ship> = (w.units.iter())
            .map(|&u| (ids.id(u), u, book.profile(u)))
            .collect();
        let mut out = vec![];
        let calm = (false, false);
        Blockade::default().plan(&t, &sea, &ships, calm, &mut Default::default(), &mut out);
        out.iter()
            .filter(|x| matches!(x.1, Intent::Interact(_, "attack_move_target", _)))
            .count()
    }

    #[test]
    fn a_full_view_does_not_silence_the_party() {
        // Three of them stay at home.
        assert_eq!(volley(384, &[]), PARTY + 1);
        assert_eq!(volley(384, &["blockade-fire"]), 0);
        assert_eq!(volley(10, &[]), 0, "the view has room, so an offer is due");
    }

    #[test]
    fn an_empty_party_never_holds() {
        assert!(!holds(0, 0, 0, false, false));
        assert!(!holds(0, 0, 0, true, false));
    }
}
