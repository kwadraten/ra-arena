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
    waiting: Option<Wait>,
    site: Option<Cell>,
    /// Where the column comes from: the last cells of its road.
    from: Option<Cell>,
    /// When and from where the road was looked up.
    road: Option<(u32, Cell, Cell)>,
}

/// One uninterrupted request for the same objective. Holds no actors or
/// action aliases. A missed review gives the defence priority again.
#[derive(Clone, Copy)]
struct Wait {
    goal: Cell,
    since: u32,
    frame: u32,
    tick: u32,
}

impl Ranks {
    #[cfg(test)]
    pub(super) fn facing(house: Cell, from: Cell) -> Self {
        Self {
            closed: true,
            waiting: None,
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

/// A distant column already affects the campaign's price for a march.
/// After a full contact interval, let a funded force actually muster.
/// This only returns unclaimed units to the roster. Escorts, local guards,
/// the strike gate and the check of the final orders still apply.
fn release(
    t: &Turn,
    a: &Activity,
    houses: &[(Cell, bool)],
    seen: &Seen,
    waiting: &mut Option<Wait>,
) -> bool {
    let d = &t.intel.directive;
    let op = &d.operation;
    let safe = t.policy.knobs.on("ranks-muster")
        && t.policy.knobs.on("campaign-muster")
        && !d.trade.active()
        && a.rear_alarm.is_none()
        && d.local_pressure == 0
        && crate::campaign::land_duel(t.w, t.policy)
        && !seen
            .armed
            .iter()
            .any(|p| houses.iter().any(|(q, _)| p.d(*q) <= HERE * HERE));
    let (frame, tick) = (t.w.frame, t.w.tick);
    let last = waiting.take();
    if !safe {
        return false;
    }
    if let Some(goal) = op.funded_goal()
        && d.attack()
        && op.allocation.now.primary >= op.required
        && t.policy.knobs.on("steady-muster")
    {
        let since = last
            .filter(|s| {
                s.goal == goal
                    && s.tick.checked_add(1) == Some(tick)
                    && frame > s.frame
                    && frame - s.frame <= LOOK
            })
            .map_or(frame, |s| s.since);
        *waiting = Some(Wait {
            goal,
            since,
            frame,
            tick,
        });
    }
    op.funded_window()
        .is_some_and(|at| frame.saturating_sub(at) >= FRESH)
        || waiting.is_some_and(|s| frame.saturating_sub(s.since) >= FRESH)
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
        let dug = self.trench.men(t).collect::<Vec<_>>();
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
        if release(t, a, &houses, &seen, &mut self.ranks.waiting) {
            self.ranks = Ranks {
                waiting: self.ranks.waiting,
                ..open
            };
            a.events.push("ranks_muster");
            return Vec::new();
        }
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
            waiting: self.ranks.waiting,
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
    fn a_paid_window_can_reassemble_after_an_alarm_without_seizing_the_escort() {
        use crate::{
            fronts::tests::{base, unit, with_map},
            memory::Contact,
            strategic::Intel,
        };
        let mut commander = Commander::default();
        for (case, frame, last, x, pause, enough, ablated, waiting) in [
            ("new window", 8192, 8192, 80, false, true, false, true),
            ("just before", 8496, 8496, 80, false, true, false, true),
            ("mature", 8512, 8512, 80, false, true, false, false),
            ("inbound", 8528, 8528, 27, false, true, false, true),
            ("recent near base", 8848, 8528, 27, false, true, false, true),
            ("gone", 8864, 8528, 27, false, true, false, false),
            ("paused", 8880, 8880, 80, true, true, false, true),
            ("underfunded", 8896, 8896, 80, false, false, false, true),
            (
                "funding restored",
                8912,
                8912,
                80,
                false,
                true,
                false,
                false,
            ),
            (
                "window release off",
                8928,
                8928,
                80,
                false,
                true,
                true,
                true,
            ),
            ("clock rewound", 8160, 8160, 80, false, true, false, true),
        ] {
            let mut view = base();
            view["tick"] = json!(frame / 16);
            view["frame"] = json!(frame);
            view["players"] = json!([{"own":true,"country":"Russians"},{"own":false,"human":true,"country":"Arabs"}]);
            view["units"] = json!(
                (0..5)
                    .map(|i| unit(i, "APOC", 8 + i as i32, 19))
                    .collect::<Vec<_>>()
            );
            let args = ["--ablate", "ranks-muster"];
            with_map(&view, if ablated { &args } else { &[] }, |input| {
                let mut policy = input.policy;
                policy.short_game = Some(true);
                let mut intel = Intel::read(input.w, input.book, policy);
                intel.directive.phase = crate::campaign::Phase::Advance;
                let op = &mut intel.directive.operation;
                op.window_open_at = Some(8192);
                op.goal = Some(Cell(91, 19));
                op.required = 4;
                op.available = if enough { 5 } else { 3 };
                op.ready = true;
                op.allocation.now.assault = true;
                op.allocation.now.primary = 4;
                op.allocation.now.escort = 1;
                op.pause = pause;
                intel.knowledge.contacts = (0..12)
                    .map(|i| Contact {
                        trail: Default::default(),
                        owner: "p2".into(),
                        code: "APOC".into(),
                        category: "vehicle".into(),
                        cell: Cell(x, i + 13),
                        previous: None,
                        seen: last,
                        first: 0,
                        fixed: false,
                        quality: 100,
                        health: 100,
                        value: 1750,
                    })
                    .collect();
                let t = Turn {
                    w: input.w,
                    map: input.map,
                    book: input.book,
                    ids: input.ids,
                    intel: &intel,
                    policy,
                };
                let mut troops = t
                    .ids
                    .units
                    .iter()
                    .map(|(&id, &u)| Member {
                        id,
                        u,
                        s: t.book.profile(u),
                    })
                    .collect::<Vec<_>>();
                let escort = troops.pop().unwrap().id;
                let mut activity = Activity::default();
                activity
                    .assignments
                    .insert(escort, Assignment::new(Role::Cover, Cell(65, 22), 0, 0));
                let held = commander.close_ranks(&t, &mut activity, &mut troops);
                assert_eq!(held.len(), if waiting { 4 } else { 0 }, "{case} held");
                assert_eq!(
                    troops.len(),
                    if waiting { 0 } else { 4 },
                    "{case} uncommitted"
                );
                assert_eq!(
                    activity.assignments[&escort].goal,
                    Cell(65, 22),
                    "{case} escort"
                );
                assert_eq!(
                    commander.ranks.front().is_some(),
                    waiting,
                    "{case} trenches"
                );
            });
        }
    }

    #[test]
    fn an_ordinary_paid_column_can_muster_only_after_continuous_quiet_authority() {
        use crate::{
            fronts::tests::{base, unit, with_map},
            memory::Contact,
            strategic::Intel,
        };
        let mut commander = Commander::default();
        let start = 18_272;
        // No transient economic window. A change of target, command, home
        // pressure or roster invalidates the entire previous wait.
        for i in 0..=75 {
            if i == 35 {
                continue; // missed decision
            }
            let frame = start + i * 16;
            let mut view = base();
            view["tick"] = json!(frame / 16);
            view["frame"] = json!(frame);
            view["players"] = json!([{"own":true,"country":"Russians"},{"own":false,"human":true,"country":"Arabs"}]);
            view["units"] = json!(
                (0..5)
                    .map(|j| unit(j, "APOC", 8 + j as i32, 19))
                    .collect::<Vec<_>>()
            );
            let off = ["--ablate", "steady-muster"];
            with_map(&view, if i == 59 { &off } else { &[] }, |input| {
                let mut policy = input.policy;
                policy.short_game = Some(true);
                let mut intel = Intel::read(input.w, input.book, policy);
                intel.directive.phase = crate::campaign::Phase::Advance;
                let op = &mut intel.directive.operation;
                op.goal = Some(Cell(if i == 31 { 75 } else { 83 }, 46));
                op.required = 5;
                op.available = 5;
                op.ready = true;
                op.allocation.now.assault = i != 26;
                op.allocation.now.primary = if i == 28 { 4 } else { 5 };
                op.recall = i == 23;
                op.guard_count = usize::from(i == 29);
                intel.knowledge.contacts = (0..12)
                    .map(|j| Contact {
                        trail: Default::default(),
                        owner: "p2".into(),
                        code: "APOC".into(),
                        category: "vehicle".into(),
                        cell: Cell(if i == 58 { 12 } else { 85 }, j + 13),
                        previous: None,
                        seen: frame,
                        first: 0,
                        fixed: false,
                        quality: 100,
                        health: 100,
                        value: 1750,
                    })
                    .collect();
                let t = Turn {
                    w: input.w,
                    map: input.map,
                    book: input.book,
                    ids: input.ids,
                    intel: &intel,
                    policy,
                };
                let mut troops = t
                    .ids
                    .units
                    .iter()
                    .map(|(&id, &u)| Member {
                        id,
                        u,
                        s: t.book.profile(u),
                    })
                    .collect::<Vec<_>>();
                let mut a = Activity::default();
                let held = commander.close_ranks(&t, &mut a, &mut troops);
                let release = matches!(i,20..=22 | 56..=57);
                assert_eq!(
                    held.len(),
                    if release { 0 } else { 5 },
                    "frame {frame} at {i}"
                );
                assert_eq!(
                    troops.len(),
                    if release { 5 } else { 0 },
                    "frame {frame} at {i}"
                );
                assert_eq!(
                    a.events.contains(&"ranks_muster"),
                    release,
                    "frame {frame} at {i}"
                );
                assert!(t.intel.directive.operation.window_open_at.is_none());
            });
        }
    }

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
