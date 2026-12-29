//! Robot tanks hover over land and water alike, so they need neither a beach
//! nor a transport. They wait at home until the square law favours them, cross
//! while the ships hold the water, and take the rockets of the jet infantry
//! along. The same group throws back whoever lands at home first.
use super::{
    FLEET,
    blow::{Blow, blow},
    busy,
    fuse::{self, Duty},
    water,
};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::{Kind, Stats},
    strategic::Target,
    valuation::strength,
    world::{Cell, Object},
};
use ares_search::SCALE;
use ares_tasks::Actor;

mod flank;
mod lesson;
mod scout;
mod search;

const ROBOT: &str = "ROBO";
const JET: &str = "JUMPJET";
/// Soldiers that swim across on their own.
pub(crate) const COMMANDOS: &[&str] = &["GHOST", "TANY"];
/// Fewer robots than this die one by one on the far shore.
pub(crate) const CREW: usize = 14;
/// A group that was full once still goes with this many.
const SOME: usize = 8;
/// Robots of a raid. As long as no landing was lost, nothing says that the far
/// shore is strong, and a siege fleet leaves few guns at home. Both games that
/// were won on one map were decided by a landing at 21,000. In the lost ones
/// four to eight robots waited for fourteen and never sailed.
pub(crate) const RAID: usize = 6;
/// Robots that are enough while the engine still guards its island thinly.
const VANGUARD: usize = 7;
/// Cells around home that the group defends before it sails.
const HOME: i32 = 22;
/// Cells around a goal from which soldiers and tanks come to its help.
const REACH: i32 = 14;
/// Cells around a goal in which a fixed gun matters.
const RANGE: i32 = 9;
/// Frames of waiting after which a tenth of the required lead is waived. Both
/// islands run out of ore, and a full group that lies idle wins nothing.
const PATIENCE: u32 = 900;
/// Cells within which a robot picks a target of its own.
const SIGHT: i32 = 9;
/// Cells between the target and the place where the group comes together.
const OFFING: i32 = 17;
/// Cells around that place which count as arrived.
const RING: i32 = 7;
/// Frames after which the group goes in as it is.
const FORMING: u32 = 1_900;
/// Frames that the group looks on from a halt at the edge of the known water.
/// If no new water shows up by then, there is none to be found.
const LOOK: u32 = 480;
/// Frames that half a group waits for the other half.
const LEAN: u32 = 2_700;
/// Cells within which a robot drives over a soldier instead of shooting.
const TREAD: i32 = 5;
/// Riflemen from which robots need commandos in front of them. A robot shoots
/// eight times at one of them, a commando once.
pub(crate) const CROWD: usize = 8;
/// Commandos that go along then.
const ESCORT: usize = 4;
/// Frames that a full group waits for them. With twice the time of the lean
/// group eighteen robots lay idle for 7,000 frames, and the match was drawn.
const STAY: u32 = 1_500;
/// Cells that a robot may be ahead of the first commando.
const AHEAD: i32 = 3;
/// Contacts older than this say little about moving units.
const STALE: u32 = 2400;

/// A stop on the way to a meeting place that is not known yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Halt {
    at: Cell,
    since: u32,
    /// Since when most of the group is there.
    there: Option<u32>,
}

impl Halt {
    /// The same halt goes on as long as the place hardly moves.
    fn next(old: Option<Self>, at: Cell, there: bool, now: u32) -> Self {
        let mut h = old.filter(|h| !afar(h.at, at, RING)).unwrap_or(Self {
            at,
            since: now,
            there: None,
        });
        if there {
            h.there.get_or_insert(now);
        }
        h
    }

    /// Whether the place will not get any better.
    fn over(self, now: u32) -> bool {
        self.there.is_some_and(|f| now.saturating_sub(f) >= LOOK)
            || now.saturating_sub(self.since) >= 2 * FORMING
    }
}

/// How many robots make a full group. With a full purse the last six take less
/// time than this. Without ore they come one by one or never, and those that
/// are there already are all that will ever sail.
fn quorum(full: usize, some: Option<u32>, now: u32) -> usize {
    if some.is_some_and(|f| now.saturating_sub(f) >= LEAN) {
        SOME.min(full)
    } else {
        full
    }
}

#[derive(Default)]
pub(super) struct Landing {
    sailing: bool,
    target: Option<Cell>,
    ready: Option<u32>,
    /// Since when the group gathers off the enemy shore.
    forming: Option<u32>,
    assault: bool,
    halt: Option<Halt>,
    /// The point beside the straight way that this group passes first.
    detour: Option<flank::Detour>,
    /// Since when at least half a group is there.
    some: Option<u32>,
    /// The place off the shore while the group still gathers there.
    rally: Option<Cell>,
    search: search::Search,
    lesson: lesson::Lesson,
    /// Only a few houses are left over there.
    pub(super) last: bool,
    /// Landings that had been lost when that began.
    before: Option<usize>,
    /// What the first robot sees on the other shore before anybody follows.
    watch: scout::Watch,
    /// Where the robots wait for each other at home.
    muster: Option<Cell>,
}

/// Robots that go together against the last houses.
const SWEEP: usize = 3;
/// Robots that are added after every sweep that was lost. Two desolators and
/// two towers once took ten groups of six, one after the other.
const MORE: usize = 4;

/// How many robots go against the last houses after so many lost sweeps.
fn sweep(full: usize, lost: usize) -> usize {
    match lost {
        0 => full.min(SWEEP),
        n => (SWEEP + n * MORE).min(CREW),
    }
}

/// Whether robots wait for the men who are to clear the way.
fn waits(men: usize, waited: u32) -> bool {
    men < ESCORT && waited < STAY
}

/// How many robots make a full group behind the commandos. They draw the fire
/// and deal with the tanks, and the men do the rest.
fn shields(full: usize, men: usize) -> usize {
    if men >= ESCORT {
        full.min(SOME + 2)
    } else {
        full
    }
}

/// Whether a robot has run too far ahead of the commandos behind it. Both
/// numbers are cells to the target.
fn ahead(own: i32, men: Option<i32>) -> bool {
    men.is_some_and(|m| own + AHEAD < m && m - own <= OFFING + RING)
}

/// Whether a group sails, with a wide band between start and retreat so that
/// one lost robot does not turn it around.
fn sails(
    sailing: bool,
    (crew, full): (usize, usize),
    own: i64,
    foe: i64,
    held: bool,
    waited: u32,
) -> bool {
    if sailing {
        // Turning around under fire costs more than a bad exchange.
        crew > 0 && own * 10 >= foe * 6
    } else {
        let need = (12 - i64::from(waited / PATIENCE)).max(6);
        crew >= if waited > 0 { SOME.min(full) } else { full } && held && own * 10 >= foe * need
    }
}

pub(super) fn afar(p: Cell, q: Cell, r: i32) -> bool {
    p.d(q) > r * r
}

/// A cell next to `p` where a hovering vehicle can stand.
pub(super) fn berth(t: &Turn, p: Cell, from: Cell) -> Cell {
    (-3..=3)
        .flat_map(|x| (-3..=3).map(move |y| Cell(p.0 + x, p.1 + y)))
        .filter(|&c| c != p && t.map.in_playfield(c) && (water(t.map, c) || t.map.walk(c)))
        .min_by_key(|&c| (c.d(p) * 4 + c.d(from).isqrt(), c))
        .unwrap_or(p)
}

fn defenders(t: &Turn, goal: Cell) -> i64 {
    t.intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| c.fixed || t.w.frame.saturating_sub(c.seen) < STALE)
        .filter(|c| !afar(c.cell, goal, if c.fixed { RANGE } else { REACH }))
        // The gun of a miner comes along with a load of ore, not to a fight.
        .filter(|c| !t.book.has_role(&c.code, crate::rules::Role::Miner))
        .map(|c| (t.book.get(&c.code, &c.category, 0, None), c.health))
        .filter(|(s, _)| s.primary.base > 0 && s.primary.ground)
        .map(|(s, hp)| i64::from(strength(s, hp.clamp(1, 100))))
        .sum()
}

/// Whether the group beats the guns that guard one of the last houses, by the
/// armour on both sides. Five robots once lay in port for fifteen thousand
/// frames because three sentry guns are strong, though not against steel.
fn storms(group: &[(Stats, i32)], guards: &[(Stats, i32)]) -> bool {
    odds(group, guards).is_some()
}

/// What is left of the group after such a fight, in percent of its price, or
/// nothing if it loses.
fn odds(group: &[(Stats, i32)], guards: &[(Stats, i32)]) -> Option<i64> {
    use ares_strategy::lanchester::{EngagementContext, ForceEntry, Outcome, evaluate};
    let line = |side: &[(Stats, i32)]| -> Vec<ForceEntry> {
        side.iter()
            .enumerate()
            .map(|(i, (s, hp))| ForceEntry {
                hp_pct: (*hp).clamp(1, 100),
                ..ForceEntry::single(s.lanchester_profile(i as u16), 1)
            })
            .collect()
    };
    if group.is_empty() {
        return None;
    }
    let end = evaluate(&line(group), &line(guards), &EngagementContext::default());
    let price: i64 = group.iter().map(|x| i64::from(x.0.price.max(0))).sum();
    (end.outcome == Outcome::Win).then(|| end.own_remaining_value * 100 / price.max(1))
}

/// Ships that a gun on the water does not reach.
const SUNKEN: &[&str] = &["SUB", "BSUB", "SQD", "DLPH"];
/// Frames for which the robots go on to where a siege ship was last seen.
const TRAIL: u32 = 900;

/// The enemy that the robots at home turn against, and whether it is a ship
/// that shells the base.
fn raider(t: &Turn) -> Option<(Cell, bool)> {
    let home = t.w.home;
    let chases = t.policy.knobs.on("siege-chase");
    let seen = (t.intel.targets.iter())
        // The planes do the harm, so a carrier itself looks harmless.
        .filter(|e| e.danger > 0 || super::BESIEGERS.contains(&e.object.code))
        .filter(|e| e.enemy && !e.stats.air && !e.stats.building)
        .filter(|e| !chases || !SUNKEN.contains(&e.object.code))
        .filter(|e| {
            let hull = t.policy.knobs.on("robot-guard") && super::HULLS.contains(&e.object.code);
            let reach = if hull { HOME } else { HOME / 2 };
            t.w.bases.iter().any(|b| !afar(e.center(), b.pos, reach))
                || super::besieges(t, e.object.code, e.center())
        })
        .map(|e| {
            let siege = super::besieges(t, e.object.code, e.center());
            (!siege, e.center().d(home), e.object.id, e.center())
        })
        .min();
    let lost = (t.intel.knowledge.contacts.iter())
        .filter(|c| chases && !c.fixed && t.w.frame.saturating_sub(c.seen) < TRAIL)
        .filter(|c| super::besieges(t, &c.code, c.cell) && !t.map.visible(c.cell))
        .map(|c| c.cell)
        .min_by_key(|&p| (p.d(home), p));
    match (seen, lost) {
        (Some((false, .., p)), _) => Some((p, true)),
        (_, Some(p)) => Some((p, true)),
        (Some((.., p)), None) => Some((p, false)),
        (None, None) => None,
    }
}

/// What a Soviet war factory costs the robots in a thousand frames. It turns out
/// a terror drone every 320, and each of them takes a robot apart that nobody
/// can help on a foreign shore. Where the factory fell first the robots lost
/// next to nothing to drones, elsewhere five of seven.
const DRONES: i64 = 2_400;

/// Cells around the group in which it meets a ship on the way.
const PASSING: i32 = 14;

/// The nearest armed ship on the surface beside a group at sea. Twelve robots
/// once swam past a dreadnought with one escort. Flak hardly
/// scratches what hovers, so two volleys would have sunk both. It went
/// on to burn the control centre, and all twelve stopped for ever.
fn passing(t: &Turn, center: Cell) -> Option<Cell> {
    (t.intel.targets.iter())
        .filter(|e| e.enemy && super::HULLS.contains(&e.object.code))
        .filter(|e| super::BESIEGERS.contains(&e.object.code) || e.stats.primary.ground)
        .filter(|e| !afar(e.center(), center, PASSING))
        .min_by_key(|e| (e.center().d(center), e.object.id))
        .map(|e| e.center())
}

/// A siege ship that is in sight anywhere at sea. It is on its way to the base.
fn cruising(t: &Turn, center: Cell) -> Option<Cell> {
    (t.intel.targets.iter())
        .filter(|e| e.enemy && super::BESIEGERS.contains(&e.object.code))
        .min_by_key(|e| (e.center().d(center), e.object.id))
        .map(|e| e.center())
}

/// Which ship the robots turn against, and whether they follow it far from
/// home. On the other shore they have more urgent work.
fn course(
    raider: Option<(Cell, bool)>,
    beside: Option<Cell>,
    (sailing, assault): (bool, bool),
) -> (Option<Cell>, bool) {
    if sailing && !assault {
        // What burns the base comes before what is merely near.
        let siege = raider.filter(|x| x.1).map(|x| x.0);
        if let Some(p) = beside.or(siege) {
            return (Some(p), true);
        }
    }
    let chase = raider.is_some_and(|x| x.1) && !sailing;
    (raider.map(|x| x.0), chase)
}

/// Who shoots back around this goal, with its health.
fn guards(t: &Turn, goal: Cell) -> Vec<(Stats, i32)> {
    (t.intel.knowledge.contacts.iter())
        .filter(|c| c.fixed || t.w.frame.saturating_sub(c.seen) < STALE)
        .filter(|c| !afar(c.cell, goal, if c.fixed { RANGE } else { REACH }))
        .map(|c| (t.book.get(&c.code, &c.category, 0, None), c.health))
        .filter(|(s, _)| s.primary.base > 0 && s.primary.ground)
        .collect()
}

/// Cells between the target and the points that are tried for a meeting place.
fn steps(way: i32) -> impl Iterator<Item = i32> {
    (OFFING..way - RING).step_by(6)
}

/// Where the group meets before it goes in: on the way, out of reach of the
/// guns that are known. Nobody can tell whether unseen ground is water or a
/// cliff, so the group sails to the last known water and looks on from there.
/// The second value tells whether this is the meeting place itself.
fn offing(t: &Turn, goal: Cell, port: Cell) -> Option<(Cell, bool)> {
    let way = goal.d(port).isqrt();
    if way <= OFFING + RING {
        return None;
    }
    let free = |c: Cell| {
        !t.intel
            .knowledge
            .contacts
            .iter()
            .any(|k| k.fixed && !afar(k.cell, c, 10))
    };
    steps(way).find_map(|out| {
        let at = |a: i32, b: i32| a + (b - a) * out / way;
        let p = Cell(at(goal.0, port.0), at(goal.1, port.1));
        (-6..=6)
            .flat_map(|x| (-6..=6).map(move |y| Cell(p.0 + x, p.1 + y)))
            .filter(|&c| t.map.in_playfield(c) && water(t.map, c) && free(c))
            .min_by_key(|&c| (c.d(p), c))
            .map(|c| (c, out <= OFFING + 6))
    })
}

/// The next building to take: near, and with few guns around it.
pub(super) fn goal(t: &Turn, from: Cell) -> Option<Cell> {
    t.intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| c.fixed && !fuse::shunned(t, &c.code, c.cell))
        .map(|c| (c.cell, fuse::detour(t, &c.code, c.cell)))
        .min_by_key(|&(p, more)| {
            let way = from.d(p).isqrt() + (defenders(t, p) / 400) as i32;
            (way - more, p)
        })
        .map(|x| x.0)
        .or_else(|| unseen(t, from))
        .or(t.map.atlas.opposite)
}

/// Where an enemy may still have a house when the place in which he lived lies
/// in sight and is empty.
fn unseen(t: &Turn, from: Cell) -> Option<Cell> {
    let atlas = &t.map.atlas;
    let empty = atlas.opposite.is_some_and(|p| t.map.visible(p));
    if !empty || !t.policy.knobs.on("finale") {
        return None;
    }
    (atlas.starts.iter().chain(&atlas.islets).copied())
        .filter(|&p| afar(p, t.w.home, HOME) && !t.map.visible(p))
        .min_by_key(|&p| (from.d(p), p))
}

/// Hit points that the group loses in a thousand frames because this target
/// stands. A coil takes a whole robot with each bolt. A barracks shoots nobody,
/// but it puts a fresh soldier in front of the guns every two seconds.
fn menace(kind: Kind, damage: i32, reload: i32, body: i32) -> i64 {
    let shots = i64::from(damage.min(body).max(0)) * 1_000 / i64::from(reload.max(1));
    let supply = match kind {
        Kind::Barracks => 1_000,
        Kind::Factory => 600,
        Kind::ConYard => 400,
        Kind::Dock => 200,
        Kind::Power => 100,
        _ => 20,
    };
    shots.max(supply)
}

/// What it is worth to shoot together at a target: the losses that end, for
/// each volley that it takes.
fn relief(menace: i64, hp: i32, volley: i64) -> i64 {
    if volley <= 0 {
        return 0;
    }
    menace * 10 / (1 + (i64::from(hp.max(1)) + volley - 1) / volley)
}

/// Whether the group has come together off the shore. Stragglers do not hold
/// it up for long, and shots that already fall end the waiting.
fn formed(near: usize, crew: usize, waited: u32, engaged: usize) -> bool {
    near * 4 >= crew * 3 || waited >= FORMING || engaged * 3 >= crew
}

/// Whether nobody knows yet where to meet, because nobody has seen the sea in
/// front of the target. Those who sail find out.
fn blind(target: Option<Cell>, from: Cell, party: &[Cell]) -> bool {
    target.is_some_and(|p| {
        let near = |q: Cell| !afar(q, p, OFFING + RING);
        !near(from) && !party.iter().any(|&q| near(q))
    })
}

/// Whether a third of the group stands where the enemy should live. An empty
/// group used to count as well: in the moment in which seven robots set sail
/// they went to seven corners of the map, and were sunk there one by one.
fn arrived(target: Option<Cell>, party: &[Cell]) -> bool {
    target.is_some_and(|p| {
        party.iter().filter(|&&q| !afar(q, p, RING + 2)).count() * 3 >= party.len()
    })
}

/// Cells from home, towards the enemy, where the robots wait for the others.
const MUSTER: i32 = 14;
/// Cells that they keep from every house there. A house is up to five wide.
const ROOM: i32 = 6;

/// Where robots wait before they sail. In the middle of the base they were
/// sent around by one task after another until they slipped into the war
/// factory, and two of nine never came out of it again. Beside the shipyard
/// the submarines that hunt for ships took them one at a time, so they stay on
/// dry ground if there is any.
fn muster(t: &Turn, old: Option<Cell>, goal: Cell) -> Option<Cell> {
    let home = t.w.home;
    let way = home.d(goal).isqrt();
    if way < 2 * MUSTER {
        return None;
    }
    let free = |c: Cell| {
        t.map.in_playfield(c)
            && (water(t.map, c) || t.map.walk(c))
            && !t.w.bases.iter().any(|b| !afar(b.pos, c, ROOM))
    };
    let at = |a: i32, b: i32| a + (b - a) * MUSTER / way;
    let p = Cell(at(home.0, goal.0), at(home.1, goal.1));
    let near = (-ROOM..=ROOM).flat_map(|x| (-ROOM..=ROOM).map(move |y| Cell(p.0 + x, p.1 + y)));
    old.filter(|&c| free(c)).or_else(|| {
        near.filter(|&c| free(c))
            .min_by_key(|&c| (water(t.map, c), c.d(p), c))
    })
}

/// Ships have beaten what they met, or met nothing.
fn water_held(t: &Turn) -> bool {
    let foes = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.stats.naval && !e.stats.building && e.danger > 0)
        .count();
    foes == 0 || t.w.count(FLEET) > foes
}

/// Armed enemies first, then what falls soonest.
fn mark<'a, 'b>(t: &'b Turn<'_, 'a>, u: Object, s: Stats) -> Option<&'b Target<'a>> {
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy && !e.stats.air && !afar(e.center(), u.pos, SIGHT))
        .filter(|e| s.hit(&e.stats).damage > 0 && fuse::may(t, u, &s, e))
        .min_by_key(|e| {
            let shots = i64::from(e.stats.full.max(1)) * i64::from(e.object.hp.unwrap_or(100))
                / 100
                / i64::from(s.hit(&e.stats).damage.max(1));
            // A miner shoots back, but it is not what holds the shore.
            let armed = e.danger > 0 && !e.miner;
            let way = i64::from(u.pos.d(e.center()).isqrt());
            (!armed, shots + way * if armed { 3 } else { 1 }, e.object.id)
        })
}

impl Landing {
    /// Where the group goes ashore, while it is on the way.
    pub(super) fn shore(&self) -> Option<Cell> {
        self.target.filter(|_| self.sailing)
    }

    /// Riflemen that have been seen together lately.
    pub(super) fn crowd(&self, now: u32) -> usize {
        self.lesson.crowd(now)
    }

    /// Whether a group can take the other shore, by what was seen there.
    pub(super) fn open(&self) -> Option<bool> {
        self.watch.open()
    }

    /// Whether the last groups were lost on a shore that is too strong.
    pub(super) fn repelled(&self) -> bool {
        self.lesson.repelled()
    }

    /// Where the others wait for the robots, until all go in together.
    pub(super) fn rally(&self) -> Option<Cell> {
        self.rally.filter(|_| self.sailing)
    }

    pub(super) fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("sea-landing") || !crate::economy::harbour::active(t) {
            self.sailing = false;
            return;
        }
        let riflemen = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && e.danger > 0 && super::swimmers::soldier(e));
        self.lesson.count(riflemen.count(), t.w.frame);
        let eye = self.watch.update(t, self.sailing);
        if let Some(id) = eye
            && let Some(&u) = t.ids.units.get(&id)
            && !busy(id, u, tasks, out)
        {
            scout::steer(t, u, tasks, out);
            tasks.occupied.insert(id);
        }
        let group: Vec<(Actor, Object<'a>, Stats)> = t
            .ids
            .units
            .iter()
            .filter(|(_, u)| [ROBOT, JET].contains(&u.code))
            .filter(|(id, u)| !busy(**id, **u, tasks, out))
            .map(|(&id, &u)| (id, u, t.book.profile(u)))
            .collect();
        let robots = group.iter().filter(|x| x.1.code != JET).count();
        if robots == 0 {
            self.sailing = false;
            // The last one of them is gone, which is the plainest lesson.
            if self.lesson.follow(false, 0, 0, 0, t.w.frame) {
                tasks.events.push("landing_lesson");
            }
            return;
        }
        let home = t.w.home;
        let center = {
            let n = group.len() as i32;
            let sum = group
                .iter()
                .fold((0, 0), |a, x| (a.0 + x.1.pos.0, a.1 + x.1.pos.1));
            Cell(sum.0 / n, sum.1 / n)
        };
        let raider = raider(t);
        // A siege ship lies beyond the ground that they usually guard. They
        // once came within ten cells of one, turned around, and came again
        // until the base had burnt down.
        let first = t.policy.knobs.on("ship-first");
        let beside = passing(t, center).filter(|_| first);
        let state = (self.sailing, self.assault || !first);
        let (intruder, chase) = course(raider, beside, state);
        let chase = chase && t.policy.knobs.on("siege-chase");
        // A ship that burns the control centre stops every robot for good.
        // Eight of them once looked for the last houses over there while one
        // dreadnought did that, and the match was drawn. Another time twelve
        // turned around when the shelling began and came 300 frames too late,
        // although the ship had been in sight for as long before.
        let alarm = (raider.filter(|x| x.1).map(|x| x.0))
            .or_else(|| cruising(t, center))
            .filter(|_| t.policy.knobs.on("call-back"));
        let target = goal(t, center);
        let own: i64 = group
            .iter()
            .map(|(_, u, s)| i64::from(strength(*s, u.hp.unwrap_or(100))))
            .sum();
        self.target = target;
        let met = target.map_or(0, |p| defenders(t, p));
        let foe = if t.policy.knobs.on("landing-memory") && !self.sailing {
            self.lesson.opposition(met, t.w.frame)
        } else {
            met
        };
        // Losses at home do not start the waiting over again.
        let small = t.policy.knobs.on("small-raid") && self.lesson.lost() == 0 && !self.last;
        let full = if crate::economy::harbour::rush(t) {
            self.watch.need().unwrap_or(VANGUARD) - usize::from(eye.is_some())
        } else if small {
            RAID
        } else {
            CREW
        };
        self.some = (robots >= SOME).then(|| self.some.unwrap_or(t.w.frame));
        let full = if t.policy.knobs.on("lean-landing") {
            quorum(full, self.some, t.w.frame)
        } else {
            full
        };
        let escort = t.policy.knobs.on("seal-wave")
            && t.policy.knobs.on("sea-commandos")
            && !crate::economy::harbour::rush(t)
            && crate::economy::harbour::crowd(t) >= CROWD;
        let full = if escort {
            shields(full, t.w.count(COMMANDOS))
        } else {
            full
        };
        let lost = self.lesson.lost();
        let before = *self.before.get_or_insert(lost);
        if !self.last {
            self.before = None;
        }
        let failed = if t.policy.knobs.on("sweep-lesson") {
            lost.saturating_sub(before)
        } else {
            0
        };
        let full = if self.last { sweep(full, failed) } else { full };
        let few = robots
            < if self.ready.is_some() {
                SOME.min(full)
            } else {
                full
            };
        if few || self.sailing {
            self.ready = None;
        } else if self.ready.is_none() {
            self.ready = Some(t.w.frame);
        }
        let waited = self.ready.map_or(0, |at| t.w.frame.saturating_sub(at));
        // An engine only grows stronger while the group crosses the water twice.
        let committed = self.assault && robots > 0 && crate::economy::harbour::rush(t);
        let held = escort && !self.last && !self.sailing && waits(t.w.count(COMMANDOS), waited);
        let storm = self.last && t.policy.knobs.on("last-storm") && {
            let crew: Vec<_> = (group.iter().filter(|x| x.1.code != JET))
                .map(|(_, u, s)| (*s, u.hp.unwrap_or(100)))
                .collect();
            // What was seen from afar has been wrong before. A group of the new
            // size goes in any case, or nobody ever would.
            crew.len() >= full && failed > 0
                || failed == 0 && target.is_some_and(|p| storms(&crew, &guards(t, p)))
        };
        self.sailing = target.is_some()
            && !held
            && (committed
                || storm
                || sails(
                    self.sailing,
                    (robots, full),
                    own,
                    foe,
                    small || water_held(t),
                    waited,
                ));
        let beaten = (self.lesson).follow(self.sailing, robots, own, met, t.w.frame);
        if beaten {
            tasks.events.push("landing_lesson");
        }
        let port =
            t.w.bases
                .iter()
                .find(|b| t.book.kind(b.code) == Kind::Dock)
                .map_or(home, |b| b.pos);
        let ashore: Vec<&(Actor, Object<'a>, Stats)> = group
            .iter()
            .filter(|x| x.1.code != JET && self.sailing && afar(x.1.pos, home, HOME))
            .collect();
        if !self.sailing || !t.policy.knobs.on("flank-crossing") {
            self.detour = None;
        } else if let Some(p) = target
            && self.detour.is_none()
            && ashore.is_empty()
        {
            let inside = |c| t.map.in_playfield(c);
            self.detour = flank::Detour::new((port, p), lost, t.w.frame, inside);
        }
        if let Some(d) = &mut self.detour {
            let robots: Vec<Cell> = (group.iter().filter(|x| x.1.code != JET))
                .map(|x| x.1.pos)
                .collect();
            d.follow(&robots, t.w.frame);
        }
        let aside = self.detour.filter(|d| !d.over).map(|d| d.at);
        // From there the group turns towards the shore.
        let from = self.detour.map_or(port, |d| d.at);
        let offing = target
            .filter(|_| self.sailing && t.policy.knobs.on("sea-forming"))
            .and_then(|p| offing(t, p, from));
        if aside.is_some() {
            self.assault = false;
            self.forming = None;
            self.halt = None;
        } else if let Some((rally, last)) = offing
            && !self.assault
        {
            // The swimmers take twice as long, and they are worth the wait.
            let men: Vec<Cell> =
                t.w.units
                    .iter()
                    .filter(|u| COMMANDOS.contains(&u.code) && afar(u.pos, home, HOME))
                    .map(|u| u.pos)
                    .collect();
            let near = ashore
                .iter()
                .map(|x| x.1.pos)
                .chain(men.iter().copied())
                .filter(|&p| !afar(p, rally, RING))
                .count();
            let robots = robots + men.len();
            self.halt = (!last).then(|| {
                let there = formed(near, robots, 0, 0);
                Halt::next(self.halt, rally, there, t.w.frame)
            });
            let last = last
                || t.policy.knobs.on("halt-clock") && self.halt.is_some_and(|h| h.over(t.w.frame));
            let since = if last {
                *self.forming.get_or_insert(t.w.frame)
            } else {
                t.w.frame
            };
            let engaged = ashore
                .iter()
                .filter(|x| {
                    t.intel.targets.iter().any(|e| {
                        e.enemy
                            && e.danger > 0
                            && !e.miner
                            && !e.stats.air
                            && !e.stats.naval
                            && !afar(e.center(), x.1.pos, SIGHT - 2)
                    })
                })
                .count();
            // Fire that already falls ends the waiting anywhere on the way.
            let near = if last { near } else { 0 };
            self.assault = formed(near, robots, t.w.frame.saturating_sub(since), engaged);
        } else if !self.sailing {
            self.assault = false;
            self.forming = None;
            self.halt = None;
        } else {
            let there: Vec<Cell> = ashore.iter().map(|x| x.1.pos).collect();
            let blind = t.policy.knobs.on("sail-together") && blind(target, from, &there);
            self.assault |= !blind;
        }
        let offing = aside.or(offing.map(|x| x.0));
        self.rally = offing.filter(|_| !self.assault);
        // Robots that stand together ashore shoot at the same thing.
        let shared = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && !e.stats.air && self.assault)
            .filter_map(|e| {
                let near = ashore
                    .iter()
                    .filter(|x| x.1.code == ROBOT && !afar(x.1.pos, e.center(), SIGHT));
                let volley: i64 = near
                    .map(|x| i64::from(x.2.hit(&e.stats).damage.max(0)))
                    .sum();
                let robot = &ashore.iter().find(|x| x.1.code == ROBOT)?.2;
                if !ashore.iter().all(|x| fuse::may(t, x.1, &x.2, e)) {
                    return None;
                }
                let shot = e.stats.hit(robot);
                let menace = menace(
                    t.book.kind(e.object.code),
                    shot.damage * i32::from(shot.burst.max(1)),
                    shot.reload,
                    robot.full,
                );
                let hatches = t.policy.knobs.on("drone-works")
                    && t.book.kind(e.object.code) == Kind::Factory
                    && crate::economy::engine::soviets(t);
                let menace = if hatches { menace.max(DRONES) } else { menace };
                let menace = menace + fuse::prize(t, e.object.code, e.center()) / 4;
                let gain = relief(menace, e.stats.hp(e.object), volley);
                (gain > 0).then_some((gain, e))
            })
            .max_by_key(|(gain, e)| (*gain, std::cmp::Reverse(e.object.id)))
            .map(|x| x.1);
        let found = t.intel.knowledge.contacts.iter().any(|c| c.fixed);
        let arrived = {
            let there: Vec<Cell> = ashore.iter().map(|x| x.1.pos).collect();
            (!there.is_empty() || !t.policy.knobs.on("sail-together")) && arrived(target, &there)
        };
        let party: Vec<(Actor, Cell)> = ashore
            .iter()
            .filter(|x| x.1.code == ROBOT)
            .map(|x| (x.0, x.1.pos))
            .collect();
        let errands = self.search.plan(t, self.assault && !found, arrived, &party);
        let men = target.filter(|_| escort && self.assault).and_then(|p| {
            let ashore = t.w.units.iter().filter(|u| COMMANDOS.contains(&u.code));
            let far = ashore.filter(|u| afar(u.pos, home, HOME));
            far.map(|u| (u.pos.d(p).isqrt(), u.pos)).min()
        });
        self.muster = target
            // A crowd that lands there would take them one by one.
            .filter(|_| crate::economy::harbour::crowd(t) < CROWD)
            .filter(|_| !self.sailing && t.policy.knobs.on("hover-muster"))
            .and_then(|p| muster(t, self.muster, p));
        let mut victims: Vec<&str> = vec![];
        for (id, u, s) in group {
            let far = afar(u.pos, home, HOME);
            // The jets have work of their own until the group sails.
            if u.code == JET && !self.sailing {
                continue;
            }
            let shared =
                shared.filter(|e| u.code == ROBOT && far && !afar(u.pos, e.center(), SIGHT));
            let hold = self.sailing && !self.assault && far && !chase;
            match fuse::duty(t, u, &s).filter(|_| u.code != JET) {
                Some(Duty::Leave(to)) => {
                    tasks.occupied.insert(id);
                    tasks.events.push("landing_clear");
                    out.push((215, Intent::Route(u, berth(t, to, u.pos), false)));
                    continue;
                }
                Some(Duty::Wait) => {
                    // Terror drones do not wait.
                    let near = |e: &&Target| !afar(e.center(), u.pos, s.primary.range / SCALE);
                    let foe = mark(t, u, s).filter(near);
                    tasks.occupied.insert(id);
                    if let Some(Blow::Give(order)) = foe.and_then(|e| blow(t, u, e)) {
                        out.push((214, order));
                    }
                    continue;
                }
                Some(Duty::End(house)) => {
                    let e = t.intel.by_id(house);
                    if let Some(order) = e.and_then(|e| blow(t, u, &e)) {
                        tasks.occupied.insert(id);
                        tasks.events.push("landing_fuse");
                        if let Blow::Give(order) = order {
                            out.push((215, order));
                        }
                        continue;
                    }
                }
                None => {}
            }
            // Eight shots kill a soldier, and so does one pass over them.
            if u.code == ROBOT
                && t.policy.knobs.on("robot-crush")
                && u.hp.is_none_or(|h| h > 25)
                && u.can("move_target")
                && let Some(e) = t
                    .intel
                    .targets
                    .iter()
                    .filter(|e| e.enemy && s.definitely_crushes(&e.stats) && !e.stats.explodes)
                    .filter(|e| !afar(e.center(), u.pos, if shared.is_some() { 2 } else { TREAD }))
                    .filter(|e| !victims.contains(&e.object.id))
                    .filter(|e| t.map.can_cross(u.pos, e.center()))
                    .min_by_key(|e| (u.pos.d(e.center()), e.object.id))
            {
                victims.push(e.object.id);
                tasks.occupied.insert(id);
                tasks.events.push("landing_crush");
                out.push((215, Intent::Interact(u, "move_target", e.object)));
                continue;
            }
            if let Some(e) = shared.or_else(|| mark(t, u, s))
                && !hold
                && (self.sailing || intruder.is_some() || !far)
                && let Some(order) = blow(t, u, e)
            {
                tasks.occupied.insert(id);
                tasks.events.push("landing_fire");
                if let Blow::Give(order) = order {
                    out.push((214, order));
                }
                continue;
            }
            let early = target.is_some_and(|p| {
                u.code == ROBOT && far && ahead(u.pos.d(p).isqrt(), men.map(|m| m.0))
            });
            // The guns of an escort are made for jets.
            let meets = (!far || chase) && !(u.code == JET && self.sailing);
            let to = if let Some(p) = intruder.filter(|_| meets) {
                p
            } else if let Some(p) = alarm.filter(|_| self.assault && u.code == ROBOT) {
                p
            } else if let Some((_, p)) = men.filter(|_| early) {
                p
            } else if let Some(&p) = errands.get(&id) {
                p
            } else if self.sailing && !self.assault {
                offing.unwrap_or(if t.policy.knobs.on("sail-together") {
                    target.unwrap_or(port)
                } else {
                    port
                })
            } else if self.sailing {
                target.unwrap_or(port)
            } else {
                self.muster.unwrap_or(port)
            };
            // Whoever is there stays there.
            if self.muster == Some(to) && u.code == ROBOT {
                tasks.occupied.insert(id);
            }
            if afar(u.pos, to, if self.sailing { 3 } else { 6 }) {
                tasks.occupied.insert(id);
                tasks.events.push(if self.sailing {
                    "landing_sail"
                } else {
                    "landing_gather"
                });
                // Nobody stops for a miner on the way to the meeting point.
                let fights = u.can("attack_march") && (!self.sailing || self.assault);
                out.push((206, Intent::Route(u, berth(t, to, u.pos), fights)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meeting_points_lie_between_the_guns_and_home() {
        assert_eq!(steps(60).collect::<Vec<_>>(), [17, 23, 29, 35, 41, 47]);
        assert_eq!(steps(OFFING + RING).count(), 0, "too near for a stop");
    }

    #[test]
    fn a_halt_at_the_edge_of_the_known_water_ends() {
        let at = Cell(96, 98);
        let h = Halt::next(None, at, false, 1_000);
        assert!(!h.over(1_000 + LOOK), "the group is still on its way");
        let h = Halt::next(Some(h), Cell(98, 97), true, 2_000);
        assert_eq!((h.at, h.since, h.there), (at, 1_000, Some(2_000)));
        let h = Halt::next(Some(h), at, false, 2_100);
        assert!(!h.over(1_999 + LOOK) && h.over(2_000 + LOOK));
        // New water moves the place, and the watch starts again.
        let h = Halt::next(Some(h), Cell(96, 98 + RING + 1), true, 3_000);
        assert_eq!((h.since, h.there), (3_000, Some(3_000)));
        // Some places cannot be reached at all.
        let h = Halt::next(None, at, false, 0);
        assert!(!h.over(2 * FORMING - 1) && h.over(2 * FORMING));
    }

    #[test]
    fn commandos_go_before_the_robots_where_riflemen_wait() {
        assert!(waits(ESCORT - 1, 0) && !waits(ESCORT, 0));
        assert!(
            waits(0, STAY - 1) && !waits(0, STAY),
            "nobody comes any more"
        );
        assert_eq!((shields(CREW, 0), shields(CREW, ESCORT)), (CREW, SOME + 2));
        assert_eq!(shields(VANGUARD, ESCORT), VANGUARD);
        assert!(ahead(5, Some(12)) && !ahead(9, Some(12)));
        assert!(!ahead(15, Some(12)), "it is behind them already");
        assert!(!ahead(5, None) && !ahead(5, Some(60)), "another fight");
    }

    #[test]
    fn half_a_group_sails_when_the_rest_takes_too_long() {
        assert_eq!(quorum(CREW, None, 60_000), CREW, "a handful stays");
        assert_eq!(quorum(CREW, Some(1_000), 1_000 + LEAN - 1), CREW);
        assert_eq!(quorum(CREW, Some(1_000), 1_000 + LEAN), SOME);
        assert_eq!(quorum(VANGUARD, Some(0), 60_000), VANGUARD);
        // The odds still decide.
        let lean = quorum(CREW, Some(0), 60_000);
        assert!(!sails(false, (SOME, lean), 100, 200, true, 1));
    }

    /// How far east three robots at the yard, a long way from home, are sent
    /// while this enemy ship is in sight, or was a while ago.
    fn guards_yard(code: &str, x: i32, seen: Option<u32>, switches: &[&str]) -> Option<i32> {
        yard(code, x, seen, switches, |t| {
            let mut out = vec![];
            Landing::default().plan(t, &mut Activity::default(), &mut out);
            out.iter()
                .filter_map(|(_, o)| match o {
                    Intent::Route(_, to, _) => Some(to.0),
                    _ => None,
                })
                .max()
        })
    }

    fn yard<R>(
        code: &str,
        x: i32,
        seen: Option<u32>,
        switches: &[&str],
        read: impl Fn(&Turn) -> R,
    ) -> R {
        against(None, code, x, seen, switches, read)
    }

    /// The same with an enemy who lives here.
    fn against<R>(
        seat: Option<Cell>,
        code: &str,
        x: i32,
        seen: Option<u32>,
        switches: &[&str],
        read: impl Fn(&Turn) -> R,
    ) -> R {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=ROBO\n2=DRED\n3=SUB\n[BuildingTypes]\n1=GACNST\n2=GAYARD\n\
             [ROBO]\nStrength=180\nCost=600\nPrimary=Gun\nSpeed=10\nSpeedType=Hover\n\
             [DRED]\nStrength=800\nCost=2000\nNaval=yes\nPrimary=Gun\n\
             [SUB]\nStrength=600\nCost=1000\nNaval=yes\nPrimary=Gun\n\
             [Gun]\nDamage=65\nROF=60\nRange=5\nWarhead=AP\nProjectile=Shell\n\
             [AP]\nVerses=25%,25%,15%,75%,100%,100%,65%,45%,60%,60%,100%\n\
             [Shell]\nAG=yes\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n\
             [GAYARD]\nStrength=1000\nNaval=yes\nFactory=UnitType\n",
        );
        let units: Vec<_> = (0..3)
            .map(|i| {
                serde_json::json!({"id":format!("r{i}"),"type":"ROBO","category":"vehicle",
                    "x":30,"y":4 + i,"health":100,"capabilities":["march","attack_march"]})
            })
            .collect();
        let ship = serde_json::json!({"id":"e","type":code,"category":"vehicle",
            "x":x,"y":5,"health":100});
        let foes = Vec::from_iter(seen.is_none().then_some(ship));
        let v = serde_json::json!({"tick":125,"frame":2_000,"rally":[5,5],"units":units,
            "actions":[],"terrain":[],"neutralBuildings":[],"production":[],"enemies":foes,
            "buildings":[
                {"id":"h","type":"GACNST","category":"building","x":5,"y":5,"health":100},
                {"id":"y","type":"GAYARD","category":"building","x":30,"y":5,"health":100}],
            "exploredTerrain":(0..12).map(|y| serde_json::json!({"x":0,"y":y,
                "cells":format!("{}{}{}", "0".repeat(12), "2".repeat(43), "0".repeat(15))}))
                .collect::<Vec<_>>()});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        map.atlas.opposite = seat;
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.directive.opening = crate::campaign::Opening::Island;
        intel
            .knowledge
            .contacts
            .extend(seen.map(|seen| crate::memory::Contact {
                trail: Default::default(),
                owner: "foe".into(),
                code: code.into(),
                cell: Cell(x, 5),
                previous: None,
                seen,
                first: seen,
                fixed: false,
                quality: 100,
                health: 100,
                value: 2_000,
                category: "vehicle".into(),
            }));
        let mut policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
            .unwrap()
            .policy;
        policy.sealed = true;
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        read(&t)
    }

    #[test]
    fn a_group_stays_together_until_it_has_seen_the_shore() {
        let (port, goal) = (Cell(10, 10), Cell(100, 10));
        assert!(blind(Some(goal), port, &[]), "nobody has left");
        assert!(blind(Some(goal), port, &[Cell(50, 10)]));
        assert!(!blind(Some(goal), port, &[Cell(50, 10), Cell(80, 10)]));
        assert!(!blind(Some(Cell(30, 10)), port, &[]), "a short way");
        assert!(!blind(None, port, &[]));
        assert!(arrived(Some(goal), &[Cell(94, 10), port, port]));
        assert!(!arrived(Some(goal), &[Cell(94, 10), port, port, port]));
        assert!(!arrived(None, &[goal]));
    }

    #[test]
    fn robots_wait_outside_the_base_on_the_way_to_the_enemy() {
        let seat = |x| Some(Cell(x, 5));
        let wait = |goal: i32, old| {
            against(seat(66), "DRED", 69, Some(0), &[], |t| {
                muster(t, old, Cell(goal, 5))
            })
        };
        // Home is at 5 and the yard at 30.
        // The shore begins at 12, and the ground beyond it is out of reach.
        assert_eq!(wait(66, None), Some(Cell(19, 5)));
        assert_eq!(wait(66, seat(21)), seat(21), "nobody moves without need");
        let moved = wait(66, seat(28)).unwrap();
        assert_eq!(moved, Cell(19, 5), "a house was built beside it");
        assert_eq!(wait(5 + 2 * MUSTER - 1, None), None, "next door");
    }

    #[test]
    fn the_nest_of_the_drones_falls_before_the_barracks() {
        let gain = |menace, hp| relief(menace, hp, 204);
        let barracks = gain(menace(Kind::Barracks, 0, 0, 180), 600);
        let works = menace(Kind::Factory, 0, 0, 180);
        assert!(gain(works, 1_000) < barracks, "as it was");
        assert!(gain(works.max(DRONES), 1_000) > barracks);
        // A drone that is already there still comes first.
        assert!(gain(menace(Kind::Other, 50, 60, 180), 100) > gain(DRONES, 1_000));
    }

    /// Who goes where in the first step after three robots at the yard were
    /// told to cross, or while they are over there already.
    fn crossing(ship: Option<i32>, assault: bool, switches: &[&str]) -> (bool, Vec<(i32, bool)>) {
        let seen = ship.is_none().then_some(0);
        let seat = Some(Cell(66, 5));
        against(seat, "DRED", ship.unwrap_or(60), seen, switches, |t| {
            let mut out = vec![];
            let mut l = Landing {
                sailing: true,
                assault,
                ..Landing::default()
            };
            l.plan(t, &mut Activity::default(), &mut out);
            let ways = (out.iter())
                .filter_map(|(_, o)| match o {
                    Intent::Route(_, to, fights) => Some((to.0, *fights)),
                    _ => None,
                })
                .collect();
            (l.assault, ways)
        })
    }

    #[test]
    fn a_siege_ship_calls_the_robots_back_from_the_other_shore() {
        // The robots stand at the yard, 25 cells from home, and see nothing to
        // shoot at. The enemy lives at 66, the ship lies off the yard at 50.
        let to =
            |ship, switches: &[&str]| crossing(ship, true, switches).1.iter().map(|x| x.0).max();
        assert!(to(Some(50), &[]).is_some_and(|x| (47..=53).contains(&x)));
        assert_ne!(to(Some(50), &["--ablate", "call-back"]), to(Some(50), &[]));
        assert_eq!(
            to(None, &[]),
            to(None, &["--ablate", "call-back"]),
            "no ship"
        );
        // It does not have to fire first.
        let far = against(Some(Cell(66, 5)), "DRED", 69, None, &[], |t| {
            (raider(t), cruising(t, Cell(30, 5)))
        });
        assert_eq!(far, (None, Some(Cell(69, 5))));
        let sub = against(None, "SUB", 50, None, &[], |t| cruising(t, Cell(30, 5)));
        assert_eq!(sub, None);
    }

    #[test]
    fn a_group_at_sea_sinks_what_it_meets() {
        let siege = Some((Cell(40, 5), true));
        let guest = Some((Cell(20, 5), false));
        let beside = Some(Cell(60, 5));
        let (sea, shore, home) = ((true, false), (true, true), (false, false));
        assert_eq!(course(None, beside, sea), (beside, true));
        assert_eq!(course(siege, None, sea), (Some(Cell(40, 5)), true));
        assert_eq!(course(guest, None, sea), (Some(Cell(20, 5)), false));
        // Ashore they go on, and at home nothing changes.
        assert_eq!(course(siege, beside, shore), (Some(Cell(40, 5)), false));
        assert_eq!(course(siege, beside, home), (Some(Cell(40, 5)), true));
        assert_eq!(course(None, None, sea), (None, false));
        let near =
            |code: &str, x: i32| yard(code, x, None, &[], |t| passing(t, Cell(40, 5)).map(|c| c.0));
        assert_eq!(near("DRED", 50), Some(50));
        assert_eq!(near("DRED", 55), None, "too far away");
        assert_eq!(near("SUB", 50), None, "no gun reaches it");
    }

    #[test]
    fn robots_follow_a_siege_ship_out_of_their_own_ground() {
        let east = |x: Option<i32>| x.is_some_and(|x| x >= 50);
        let off = ["--ablate", "siege-chase"];
        assert!(east(guards_yard("DRED", 54, None, &[])));
        assert!(!east(guards_yard("DRED", 54, None, &off)));
        // It is gone from sight, but not from the sea.
        assert!(east(guards_yard("DRED", 54, Some(1_900), &[])));
        assert!(!east(guards_yard("DRED", 54, Some(1_000), &[])));
        assert!(!east(guards_yard("DRED", 54, Some(1_900), &off)));
        // Nobody chases a submarine that no gun of theirs can reach.
        assert_eq!(guards_yard("SUB", 40, None, &[]), None);
    }

    #[test]
    fn every_lost_sweep_asks_for_a_larger_one() {
        assert_eq!(sweep(CREW, 0), SWEEP);
        assert_eq!(sweep(2, 0), 2, "never more than there are to be");
        let sizes: Vec<usize> = (1..5).map(|n| sweep(SOME, n)).collect();
        assert_eq!(sizes, [7, 11, CREW, CREW]);
    }

    #[test]
    fn armour_decides_who_storms_the_last_guns() {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=ROBO\n[InfantryTypes]\n1=GHOST\n[BuildingTypes]\n1=NALASR\n\
             [ROBO]\nStrength=180\nCost=600\nArmor=heavy\nPrimary=Gun\n\
             [Gun]\nDamage=65\nROF=60\nRange=5\nWarhead=AP\nProjectile=Shell\n\
             [AP]\nVerses=25%,25%,15%,75%,100%,100%,65%,45%,60%,60%,100%\n\
             [GHOST]\nStrength=125\nCost=1000\nArmor=flak\nPrimary=MP5\n\
             [MP5]\nDamage=125\nROF=10\nRange=6\nWarhead=HP\nProjectile=Shell\n\
             [HP]\nVerses=200%,100%,100%,1%,1%,1%,1%,1%,1%,1%,100%\n\
             [NALASR]\nStrength=400\nCost=500\nArmor=steel\nPrimary=Vulcan\n\
             [Vulcan]\nDamage=50\nROF=26\nRange=5.5\nWarhead=SA\nProjectile=Shell\n\
             [SA]\nVerses=100%,80%,80%,50%,25%,25%,75%,50%,25%,100%,100%\n\
             [Shell]\nAG=yes\n",
        );
        let robot = (book.get("ROBO", "vehicle", 0, None), 100);
        let man = (book.get("GHOST", "infantry", 0, None), 100);
        let gun = (book.get("NALASR", "building", 0, None), 100);
        assert!(storms(&[robot; 5], &[gun; 3]), "steel holds");
        assert!(!storms(&[robot; 2], &[gun; 3]), "but not two of them");
        assert!(!storms(&[man; 2], &[gun; 3]), "a man does not");
        assert!(storms(&[robot; 1], &[]), "nobody shoots back");
        assert!(!storms(&[], &[]), "nobody goes");
    }

    #[test]
    fn a_small_or_weak_group_stays_at_home() {
        assert!(sails(false, (CREW, CREW), 100, 0, true, 0));
        assert!(!sails(false, (CREW - 1, CREW), 100, 0, true, 0), "too few");
        assert!(sails(false, (VANGUARD, VANGUARD), 100, 0, true, 0));
        assert!(!sails(false, (VANGUARD - 1, VANGUARD), 100, 0, true, 9_000));
        assert!(
            !sails(false, (SOME - 1, CREW), 100, 0, true, 9_000),
            "still too few"
        );
        assert!(
            !sails(false, (CREW, CREW), 100, 90, true, 0),
            "the odds are too close"
        );
        assert!(sails(false, (CREW, CREW), 100, 80, true, 0));
        assert!(
            !sails(false, (CREW, CREW), 100, 0, false, 0),
            "ships own the water"
        );
    }

    #[test]
    fn a_waiting_group_asks_for_less_and_less_but_never_for_a_lost_fight() {
        assert!(sails(false, (9, CREW), 100, 90, true, PATIENCE));
        assert!(sails(false, (9, CREW), 100, 150, true, 6 * PATIENCE));
        assert!(!sails(false, (9, CREW), 100, 170, true, 60 * PATIENCE));
    }

    #[test]
    fn a_coil_comes_before_the_barracks_and_the_barracks_before_its_soldiers() {
        const BODY: i32 = 180;
        let volley = 10;
        let coil = relief(menace(Kind::Defense, 200, 80, BODY), 600, volley * 29);
        let barracks = relief(menace(Kind::Barracks, 0, 0, BODY), 500, volley * 29);
        let factory = relief(menace(Kind::Factory, 0, 0, BODY), 1000, volley * 42);
        let soldier = relief(menace(Kind::Other, 4, 20, BODY), 125, volley * 16);
        assert!(coil > barracks && barracks > factory && factory > 0);
        assert!(barracks > soldier);
        assert_eq!(relief(5_000, 600, 0), 0, "nobody can shoot at it");
        // A bolt cannot take more than there is.
        assert_eq!(
            menace(Kind::Defense, 900, 80, BODY),
            menace(Kind::Defense, 180, 80, BODY)
        );
    }

    #[test]
    fn the_group_goes_in_together_but_does_not_wait_forever() {
        assert!(formed(9, 12, 0, 0));
        assert!(!formed(8, 12, 0, 0));
        assert!(formed(1, 12, FORMING, 0), "stragglers");
        assert!(formed(0, 12, 0, 4), "already under fire");
    }

    #[test]
    fn a_sailing_group_turns_around_only_when_it_is_lost() {
        assert!(sails(true, (3, CREW), 100, 160, false, 0));
        assert!(!sails(true, (3, CREW), 100, 170, true, 0));
        assert!(!sails(true, (0, CREW), 0, 0, true, 0));
    }
}
