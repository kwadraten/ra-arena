//! Keeps the army together while a stronger column of tanks is about. Patrols
//! and blockades of one or two tanks stood all over the map while eight heavy
//! tanks drove past them in one body, met two soldiers with missiles beside the
//! yard, and then every tank that came home alone. Losses follow the square of
//! the guns that fire, so all of them wait in front of the house that is
//! nearest to the column.
use super::*;
use crate::operations::balance::Force;

/// Credits of tanks that make a column, about three of them.
const COLUMN: i64 = 2_700;
/// Price of a tank that was counted and is out of sight.
const TANK: i64 = 900;
/// Odds in basis points below which the ranks close, and from which on they
/// open again.
const CLOSE: u32 = 5_500;
const OPEN: u32 = 7_000;
/// Contacts of this age still tell where the column is.
const FRESH: u32 = 320;
/// Cells in front of the house at which they wait.
const AHEAD: i32 = 4;
/// A house has to be that much nearer before the army walks to it.
const STEP: i32 = 12;
/// With the column this close nobody walks away from the threatened house.
const CONTACT: i32 = 20;
/// Cells before the house at which the road of the column counts.
const GATE: i32 = 14;
/// Frames between two looks at that road.
const LOOK: u32 = 160;
/// Tanks this close to the house show the side of the attack. The middle of
/// all of them lay in the west, where four waited, while two shot at the yard
/// from the north and every man lay in the west.
const HERE: i32 = 32;
/// Price from which on somebody else close by shows the side as well. Three
/// desolators came behind the last tank. Nobody saw a tank any more, nineteen
/// men got up to face the rival's base, and eleven of them died on the way.
const DEAR: i32 = 500;
/// Houses within this distance belong to the same place.
const PLACE: i32 = 10;

#[derive(Default)]
pub(super) struct Ranks {
    closed: bool,
    site: Option<Cell>,
    /// Where the column comes from: the last cells of its road.
    from: Option<Cell>,
    /// When and from where the road was looked up.
    road: Option<(u32, Cell, Cell)>,
}

impl Ranks {
    #[cfg(test)]
    pub(super) fn facing(house: Cell, from: Cell) -> Self {
        Self {
            closed: true,
            site: Some(house),
            from: Some(from),
            road: None,
        }
    }

    /// The house they stand in front of, and the side of the column.
    pub(super) fn front(&self) -> Option<(Cell, Cell)> {
        self.site.zip(self.from).filter(|_| self.closed)
    }
}

/// Whether the ranks stay closed. `odds` is the chance of everybody together.
fn closes(closed: bool, column: i64, odds: u32) -> bool {
    column >= COLUMN && odds < if closed { OPEN } else { CLOSE }
}

/// The house in front of which they wait.
fn site(prior: Option<Cell>, houses: &[(Cell, bool)], column: Cell) -> Option<Cell> {
    let gap = |p: Cell| p.d(column).isqrt();
    let stands = prior.filter(|q| houses.iter().any(|h| h.0.d(*q) <= PLACE * PLACE));
    let next = houses
        .iter()
        .min_by_key(|(p, yard)| (gap(*p) - if *yard { 6 } else { 0 }, *p))
        .map(|h| h.0)?;
    let stays = |q: &Cell| gap(*q) <= CONTACT || gap(next) + STEP > gap(*q);
    stands.filter(stays).or(Some(next))
}

/// The column as far as it is known: its value, the odds of `crew` against it
/// and the places where its tanks were seen last.
fn column(t: &Turn, crew: &[Object]) -> (i64, u32, Seen) {
    let k = &t.intel.knowledge;
    let (mut foe, mut value) = (Force::default(), 0);
    let mut seen = Seen::default();
    let mut kind = None;
    for c in k.contacts.iter().filter(|c| !c.fixed) {
        let s = t.book.get(&c.code, &c.category, 0, None);
        foe.add(&c.code, s, c.health.clamp(1, 100), 100, 1);
        let fresh = t.w.frame.saturating_sub(c.seen) <= FRESH;
        let miner = t.book.has_role(&c.code, crate::rules::Role::Miner);
        if fresh && !s.air && !miner && s.price >= DEAR && s.primary.base > 0 {
            seen.armed.push(c.cell);
        }
        if !crate::memory::tank(c, t.book) {
            continue;
        }
        value += i64::from(s.price);
        kind = Some((c.code.as_str(), s));
        if fresh {
            seen.tanks.push(c.cell);
        }
    }
    // Those that were counted and have left sight are still somewhere, and so
    // are those that his factory must have built since. Two tanks held a pass
    // seventeen cells from the yard when the ninth of them came through it.
    let mut fleet = k.doubts.values().map(|d| d.fleet).max().unwrap_or(0);
    if t.policy.knobs.on("early-ranks") {
        fleet = fleet.max(crate::economy::believed(t));
    }
    let gone = ((fleet - value) / TANK).clamp(0, 40) as i32;
    if gone > 0 {
        let (code, s) = kind.unwrap_or_else(|| ("HTNK", t.book.get("HTNK", "vehicle", 0, None)));
        foe.add(code, s, 100, 100, gone);
    }
    let mut own = Force::default();
    for u in crew {
        own.add(u.code, t.book.profile(*u), u.hp.unwrap_or(100), 100, 1);
    }
    (value.max(fleet), own.against(&foe).0, seen)
}

/// Where they were seen a moment ago: the tanks, and all who are dangerous.
#[derive(Default)]
struct Seen {
    tanks: Vec<Cell>,
    armed: Vec<Cell>,
}

/// The middle of these places.
fn middle(places: &[Cell]) -> Option<Cell> {
    let n = i32::try_from(places.len()).ok().filter(|n| *n > 0)?;
    let sum = (places.iter()).fold((0, 0), |s, p| (s.0 + p.0, s.1 + p.1));
    Some(Cell(sum.0 / n, sum.1 / n))
}

/// Where those near the house are, or all tanks if nobody is near.
fn side(house: Cell, seen: &Seen) -> Option<Cell> {
    let near = |p: &&Cell| p.d(house) <= HERE * HERE;
    let near: Vec<Cell> = seen.armed.iter().filter(near).copied().collect();
    middle(&near).or_else(|| middle(&seen.tanks))
}

impl Commander {
    /// Takes everybody who can stop a tank out of `members`.
    pub(super) fn close_ranks<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        members: &mut Vec<Member<'a>>,
    ) -> Vec<Member<'a>> {
        let op = &t.intel.directive.operation;
        let open = Ranks::default();
        if !t.policy.knobs.on("close-ranks") || t.policy.maritime() || t.w.multiple_rivals() {
            return Vec::new();
        }
        let helps = |m: &Member| {
            crate::economy::stops_tanks(t, m.u.code)
                || m.u.category == "vehicle" && m.s.primary.base > 0 && m.s.primary.ground
        };
        let crew = (members.iter())
            .filter(|m| helps(m))
            .copied()
            .collect::<Vec<_>>();
        let dug = (t.ids.units.values())
            .filter(|u| self.trench.holds(u.id))
            .copied()
            .collect::<Vec<_>>();
        if crew.is_empty() && dug.is_empty() || op.advancing {
            self.ranks = open;
            return Vec::new();
        }
        let all = crew.iter().map(|m| m.u).chain(dug).collect::<Vec<_>>();
        let (value, odds, seen) = column(t, &all);
        if !closes(self.ranks.closed, value, odds) {
            self.ranks = open;
            return Vec::new();
        }
        let houses = (t.w.bases.iter())
            .filter_map(|b| match t.book.kind(b.code) {
                Kind::ConYard => Some((b.pos, true)),
                Kind::Factory | Kind::Refinery | Kind::Barracks => Some((b.pos, false)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let capital = t.intel.knowledge.primary().and_then(|p| p.capital);
        let home = capital.or(t.map.atlas.opposite);
        let Some(from) = middle(&seen.tanks).or(home) else {
            return Vec::new();
        };
        let Some(house) = site(self.ranks.site, &houses, from) else {
            return Vec::new();
        };
        let from = if t.policy.knobs.on("near-side") {
            side(house, &seen).unwrap_or(from)
        } else {
            from
        };
        // Eight tanks came around the hill in the north while every man lay in
        // the west, on the straight line to them.
        let old = self
            .ranks
            .road
            .filter(|r| r.1 == house && (r.2.d(from) <= 9 || t.w.frame.saturating_sub(r.0) < LOOK));
        let road = old.is_none() && t.policy.knobs.on("dig-in");
        let gate = if road {
            crate::trek::gate(t, house, from, GATE)
        } else {
            self.ranks.from.filter(|_| old.is_some())
        };
        let road = old.or(Some((t.w.frame, house, from)));
        let from = gate.unwrap_or(from);
        self.ranks = Ranks {
            closed: true,
            site: Some(house),
            from: Some(from),
            road,
        };
        let d = house.d(from).isqrt().max(1);
        let ahead = Cell(
            house.0 + AHEAD * (from.0 - house.0) / d,
            house.1 + AHEAD * (from.1 - house.1) / d,
        );
        let post = if t.map.walk(ahead) || !t.map.has_terrain() {
            ahead
        } else {
            house
        };
        let called = (crew.into_iter())
            .filter(|m| !a.assignments.contains_key(&m.id))
            .collect::<Vec<_>>();
        for (i, m) in called.iter().enumerate() {
            a.assignments
                .insert(m.id, Assignment::new(Role::Cover, post, i, 0));
        }
        members.retain(|m| !a.assignments.contains_key(&m.id));
        a.events.push("ranks_closed");
        called
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_stronger_column_closes_the_ranks() {
        assert!(closes(false, 7_200, 2_000));
        assert!(!closes(false, 1_800, 2_000), "two tanks are a patrol");
        assert!(!closes(false, 7_200, 6_000), "we are the stronger ones");
        assert!(closes(true, 7_200, 6_000), "no flicker");
        assert!(!closes(true, 7_200, OPEN));
        assert!(!closes(true, 0, 0), "it is gone");
    }

    #[test]
    fn two_tanks_at_the_door_count_more_than_four_far_away() {
        let yard = Cell(145, 75);
        let far = [Cell(56, 72), Cell(55, 73), Cell(60, 68), Cell(49, 73)];
        let see = |near: &[Cell]| Seen {
            tanks: far.to_vec(),
            armed: [&far[..], near].concat(),
        };
        assert_eq!(side(yard, &see(&[])), Some(Cell(55, 71)));
        // Tanks or desolators, it is the same.
        let near = [Cell(146, 67), Cell(134, 68)];
        assert_eq!(side(yard, &see(&near)), Some(Cell(140, 67)));
        assert_eq!(side(yard, &Seen::default()), None);
    }

    #[test]
    fn they_wait_at_the_house_that_is_reached_first() {
        let yard = (Cell(82, 94), true);
        let dock = (Cell(79, 157), false);
        let north = Cell(88, 51);
        assert_eq!(site(None, &[yard, dock], north), Some(yard.0));
        assert_eq!(site(None, &[], north), None);
        // The column passed the yard. They stay while it is close to them.
        let beside = Cell(80, 112);
        assert_eq!(site(Some(yard.0), &[yard, dock], beside), Some(yard.0));
        let far = Cell(100, 140);
        assert_eq!(site(Some(yard.0), &[yard, dock], far), Some(dock.0));
        // Their house fell, or it moved a few cells.
        assert_eq!(site(Some(yard.0), &[dock], beside), Some(dock.0));
        let moved = (Cell(86, 96), true);
        assert_eq!(site(Some(yard.0), &[moved, dock], north), Some(yard.0));
    }
}
