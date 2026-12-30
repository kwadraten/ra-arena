//! A rush of riflemen against the engine's own player. He opens with factories
//! or guns and has about six men and no tank at home until frame 5,000. Three
//! barracks train thirty riflemen until frame 3,500. Dug in, one of them is
//! worth almost three conscripts, and thirty burn a house down in seconds.
mod duel;
use crate::{
    combat::{Activity, Turn},
    duck::gap,
    economy::mechanical,
    execute::{Dispatch, Intent, Plan},
    knowledge::BASIC_INFANTRY_CODES,
    posture::TURN,
    raiders::{seat, worth},
    rules::{Kind, Role},
    strategic::Target,
    trek::{STRIDE, Trek},
    world::{Cell, Object, text},
};
use buro_tasks::Actor;
pub(crate) use duel::{Sentry, Volley};
use std::collections::BTreeMap;

/// Cells between the two seats that a rifleman walks in 2,500 frames.
const SHORT: i32 = 85;
/// The first men belong to the wave from this frame on.
const START: u32 = 900;
/// Barracks that train at the same time.
const HALLS: usize = 3;
/// Riflemen of the first wave.
const WAVE: usize = 28;
/// The engine's player puts walls around his construction yard. No bullet flies
/// over them and no engineer gets through. The missiles of these men break them.
const BREAKER: &str = "GGI";
/// So many of them follow once the wave stands in his base. In advance they
/// cost six riflemen, and the smaller wave lost every fight.
const BREAKERS: usize = 3;
/// Men in his base, and frames since they went in, that open the way.
const BREACH: (usize, u32) = (8, 300);
/// Squared cells from which a dug-in breaker shoots at a wall, and beyond which
/// he gets up again.
const BLAST: (i32, i32) = (30, 56);
/// The purchases of a normal opening start after this frame.
const SPAN: u32 = 4_000;
/// Every man walks off as soon as he is trained, since the way is long. They
/// wait this many cells before his base and go in with so many men, or after
/// this frame with half of them.
const STAGE: i32 = 30;
const ASSEMBLY: i32 = STAGE + 6;
const GO: (usize, u32) = (18, 7_000);
/// With fewer men left the wave is over, and they belong to the army again.
const REST: usize = 5;
/// Cells around his seat in which nobody waits for the others.
const INSIDE: i32 = 16;
/// Squared cells to an armed enemy at which a man digs in. Dug in he shoots
/// five cells far.
const DIG: i32 = 20;
/// Frames between two orders to shoot at the same house. Each of them makes
/// him aim anew.
const SALVO: u32 = 96;
/// Cells around a house in which a wall belongs to it.
const RING: i32 = 1;
/// Frames without any harm to a house after which they try the next one.
const FUTILE: u32 = 480;
/// Frames on his feet after a fight in which he hit nobody.
const REST_UP: u32 = 192;
/// Squared cells to an armed enemy at which a dug-in man waits for him.
const GUARDED: i32 = 64;
/// Squared cells within which he goes for an armed enemy before any house.
const HUNT: i32 = 144;
/// Squared half cells to the middle of a house at which a man digs in to shoot
/// at it. The engine measures to the middle: men who lay four cells in front of
/// the wall of a construction yard never fired a shot.
const WALL: i32 = 77;
/// The same for a man who lies before its walls.
const YARD: i32 = 400;
/// Squared half cells to the middle of a house for a place on its open side.
const POST: i32 = 100;
/// Men on one cell.
const CROWD: usize = 3;
/// Cells around his seat that count as his base.
const BASE: i32 = 34;

/// Whether riflemen on foot get there before his first tanks.
pub(crate) fn suits(t: &Turn) -> bool {
    t.policy.knobs.on("rifle-rush")
        && !t.policy.maritime()
        && (t.intel.directive.volley.is_some()
            || mechanical(t) && seat(t).is_some_and(|at| near(at, t.w.home, SHORT)))
}

/// Whether everything goes into riflemen now.
pub(crate) fn active(t: &Turn) -> bool {
    suits(t)
        && t.intel
            .directive
            .volley
            .map_or(t.w.frame < SPAN, |v| v.wave.train > 0)
}

fn count(t: &Turn, kind: Kind) -> usize {
    t.w.count_codes(t.book.codes_of_kind(kind))
}

/// What comes next in the building lane.
fn next(halls: usize, docks: usize, goal: usize) -> Option<Kind> {
    match (halls, docks) {
        (h, _) if h < goal => Some(Kind::Barracks),
        (_, 0) => Some(Kind::Refinery),
        _ => None,
    }
}

fn next_house(t: &Turn, halls: usize, docks: usize) -> Option<Kind> {
    let goal = t.intel.directive.volley.map_or(HALLS, |v| v.halls);
    next(halls, docks, goal)
}

pub(crate) fn charging(t: &Turn, code: &str) -> bool {
    active(t) && BASIC_INFANTRY_CODES.contains(&code) && t.intel.directive.volley.is_some()
}

pub(crate) fn requests(t: &Turn) -> Vec<(u8, String)> {
    if !active(t) && !t.policy.breach || count(t, Kind::Power) == 0 {
        return vec![];
    }
    let house = next_house(t, count(t, Kind::Barracks), count(t, Kind::Refinery));
    let men = t.w.count(BASIC_INFANTRY_CODES);
    (t.w.offers.iter())
        .filter(|a| a["kind"] == "produce")
        .map(|a| text(a, "type"))
        .filter_map(|c| {
            let rank = if active(t) && Some(t.book.kind(c)) == house {
                247
            } else if follows(t, c) {
                249
            } else if urgent(t, c) && men < t.intel.directive.volley.map_or(WAVE, |v| v.wave.train)
            {
                248
            } else {
                return None;
            };
            Some((rank, c.to_owned()))
        })
        .collect()
}

/// Whether another man has to follow the wave and break the walls.
fn follows(t: &Turn, code: &str) -> bool {
    t.policy.breach && code == BREAKER && t.w.count(&[code]) < BREAKERS
}

pub(crate) fn urgent(t: &Turn, code: &str) -> bool {
    active(t) && BASIC_INFANTRY_CODES.contains(&code) || follows(t, code)
}

/// Whether this purchase waits for the end of the rush.
pub(crate) fn defers(t: &Turn, code: &str) -> bool {
    if t.policy.breach && t.w.count(&[BREAKER]) < BREAKERS {
        return code != BREAKER && t.book.kind(code) != Kind::Power;
    }
    if !active(t) {
        return false;
    }
    let (halls, docks) = (count(t, Kind::Barracks), count(t, Kind::Refinery));
    match t.book.kind(code) {
        Kind::ConYard => false,
        Kind::Power => {
            count(t, Kind::Power) > 0
                && t.w.count(BASIC_INFANTRY_CODES)
                    < t.intel.directive.volley.map_or(WAVE, |v| v.wave.train)
        }
        kind => !urgent(t, code) && next_house(t, halls, docks) != Some(kind),
    }
}

#[derive(Clone, Copy)]
enum Pace {
    Turn,
    Shot,
}

#[derive(Default)]
pub struct Swarm {
    trek: Trek,
    /// The frame in which the wave went in.
    stormed: Option<u32>,
    /// When each man was last told to lie down or get up.
    turned: BTreeMap<Actor, u32>,
    /// When each man was last told to shoot at a house.
    shots: BTreeMap<Actor, u32>,
    /// Cooldowns begin only for proposals that survived arbitration.
    pending: Vec<(Actor, Pace)>,
    /// The part of the wall that all breakers shoot at.
    mark: Option<Cell>,
    /// The house they shoot at, its health at the start, and when that was.
    siege: Option<(Cell, String, i32, u32)>,
    /// Houses that lost nothing although many men shot at them, with the walls
    /// around them at that time.
    stubborn: BTreeMap<Cell, (String, usize)>,
    /// The place of each man from which no wall is in the way.
    posts: BTreeMap<Actor, Cell>,
    over: bool,
}

fn near(a: Cell, b: Cell, cells: i32) -> bool {
    a.d(b) <= cells * cells
}

/// What a man does, given the squared cells to the next armed enemy, whether
/// he has somebody in his sights, and the squared half cells to the middle
/// of the house that all of them shoot at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Toggle,
    Hunt,
    Shoot,
    Walk,
    Stay,
}

/// `since` is the time since he last turned. A conscript inside a bunker is
/// close as well, but nobody can hit him, so a man who found nothing to shoot
/// at gets up after a while and does not lie down again at once. In front of a
/// closed wall all of them lie and shoot whoever comes out.
fn act(
    dug: bool,
    foe: Option<i32>,
    aims: bool,
    since: Option<u32>,
    (reach, closed): (bool, bool),
) -> Act {
    let within = |d: i32| foe.is_some_and(|f| f <= d);
    let rested = since.is_none_or(|f| f >= REST_UP);
    match dug {
        true if aims || closed => Act::Stay,
        true if reach => Act::Shoot,
        true if within(GUARDED) && !rested => Act::Stay,
        true => Act::Toggle,
        false if rested && within(DIG) => Act::Toggle,
        false if rested && within(HUNT) => Act::Hunt,
        false if reach || closed => Act::Toggle,
        false => Act::Walk,
    }
}

impl Swarm {
    /// The resolver can reject a proposal or replace it with an emergency
    /// order. A receipt starts a retry timer, never proves a deployment or hit.
    pub(crate) fn submitted(&mut self, now: u32, tasks: &Activity, sent: &Dispatch) {
        for (id, pace) in self.pending.drain(..) {
            if tasks.authors.get(&id) != Some(&"swarm") {
                continue;
            }
            let clock = match (pace, sent.get(&id)) {
                (Pace::Turn, Some(crate::execute::Issued::Deploy)) => &mut self.turned,
                (Pace::Shot, Some(crate::execute::Issued::Fire(_))) => &mut self.shots,
                _ => continue,
            };
            clock.insert(id, now);
        }
    }

    fn release(&mut self) {
        self.siege = None;
        self.stormed = None;
        self.turned.clear();
        self.shots.clear();
        self.posts.clear();
    }

    /// Return a funding request for this decision only. A wall seen in an
    /// earlier decision cannot hold the factory after a recall.
    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) -> bool {
        self.pending.clear();
        let volley = t.intel.directive.volley;
        let line = volley.and_then(|v| v.hold);
        if !suits(t) || self.over && line.is_none() {
            self.release();
            return false;
        }
        self.turned.retain(|id, _| t.ids.previous.contains_key(id));
        self.shots.retain(|id, _| t.ids.previous.contains_key(id));
        let Some(seat) = seat(t) else { return false };
        let fixed = line.and_then(|at| {
            t.intel
                .targets
                .iter()
                .find(|e| e.enemy && e.stats.building && t.w.enemy(e.object.id) && e.center() == at)
        });
        if line.is_some() && fixed.is_none() {
            self.release();
            return false;
        }
        let sentry = fixed.filter(|_| !t.intel.directive.country.allied());
        let men: Vec<(Actor, Object)> = (t.ids.units.iter())
            .filter(|(id, u)| BASIC_INFANTRY_CODES.contains(&u.code) && tasks.free_for_front(**id))
            .filter(|(_, u)| match sentry {
                Some(gun) => {
                    let borrowed = &t.intel.knowledge.links.reversible_cells;
                    (borrowed.is_empty() || !borrowed.contains(&(u.pos, u.code.to_owned())))
                        && duel::firing(**u, &t.book.profile(**u), gun)
                }
                None => line.is_none_or(|at| u.code == "E1" && near(u.pos, at, 6)),
            })
            .map(|(&id, &u)| (id, u))
            .collect();
        if t.w.frame < START {
            return false;
        }
        let party: Vec<Object> = men.iter().map(|x| x.1).collect();
        // A paid probe has no replacements. End that march once, before it
        // preempts the regular army. A confirmed firing line may still finish.
        let repulsed = line.is_none()
            && volley.is_some_and(|v| v.wave.train == 0 && !v.holds_after_losses())
            && crate::fronts::probe_repulsed(t, tasks, &men, seat);
        if repulsed
            || men.len() < REST && (t.w.frame >= SPAN || line.is_some())
            || volley.is_some_and(|v| !v.viable(t.w.frame, seat, &party))
        {
            self.over |= repulsed || volley.is_none();
            self.release();
            tasks.events.push("swarm_over");
            return false;
        }
        if sentry.is_some() {
            // Let the existing shots land. No pursuit, march, new target,
            // wall-breaker or request to replace casualties.
            tasks.occupied.extend(men.iter().map(|m| m.0));
            tasks.events.push("swarm_finishes_sentry");
            return false;
        }
        let crossed = volley.and_then(|_| duel::inside(t, seat, &party));
        let launch = volley.map_or(GO.0, |v| v.wave.launch);
        if crossed.is_some() && self.stormed.is_none() {
            self.trek.restart();
        }
        let aim = crossed.unwrap_or(seat);
        self.trek.survey(t, aim, &party, None, &[]);
        let armed: Vec<&Target> = (t.intel.targets.iter())
            // His miners have a gun as well, and led twenty men astray.
            .filter(|e| e.enemy && !e.stats.air && !t.book.has_role(e.object.code, Role::Miner))
            .filter(|e| {
                if e.stats.building {
                    crate::outpost::fortify::ground_gun(t, e.object.code)
                } else {
                    e.stats.primary.base > 0
                }
            })
            .collect();
        let there = (party.iter())
            .filter(|u| self.trek.left(u.pos, seat) <= ASSEMBLY)
            .count();
        let ready =
            crossed.is_some() || there >= duel::late_launch(launch, t.w.frame).unwrap_or(launch);
        if ready && self.stormed.is_none() {
            self.stormed = Some(t.w.frame);
            tasks.events.push("swarm_storms");
        }
        let front: Vec<Cell> = (party.iter())
            .filter(|u| self.trek.left(u.pos, seat) <= ASSEMBLY)
            .map(|u| u.pos)
            .collect();
        let inside = (party.iter())
            .filter(|u| self.trek.left(u.pos, seat) <= INSIDE + 8)
            .count();
        let since = self.stormed.map_or(0, |f| t.w.frame.saturating_sub(f));
        let ring: Vec<Cell> = (t.intel.targets.iter())
            .filter(|e| e.enemy && e.stats.building && near(e.object.pos, seat, BASE))
            .flat_map(|e| walls(t, e))
            .collect();
        let focus = fixed.or_else(|| target(t, seat, &front, &self.stubborn));
        self.weigh(t, focus, &front, tasks);
        let walled = focus.is_some_and(|e| !walls(t, e).is_empty());
        let posts = focus.filter(|_| walled).map_or(vec![], |e| posts(t, e));
        self.posts.retain(|id, p| {
            t.ids.get(*id).is_some() && tasks.free_for_front(*id) && posts.contains(p)
        });
        for (id, u) in men {
            tasks.occupied.insert(id);
            tasks.daring.insert(id);
            let prey = (armed.iter())
                .filter(|e| self.trek.level(u.pos, e.center()))
                .min_by_key(|e| (e.center().d(u.pos), e.object.id));
            let foe = prey.map(|e| e.center().d(u.pos));
            let wall = focus
                .filter(|e| self.trek.level(u.pos, brink(t, e, u.pos)))
                .map(|e| middle(e.object.pos, shape(t, e), u.pos));
            let post = (walled.then(|| self.post(id, u.pos, &posts))).flatten();
            let reach = match (walled, post) {
                (true, p) => p.is_some_and(|p| p.d(u.pos) <= 1),
                _ => wall.is_some_and(|d| d <= WALL),
            };
            let closed = walled && posts.is_empty() && wall.is_some_and(|d| d <= YARD);
            let dug = u.raw["deployed"] == true;
            let aims = t.w.enemy(text(u.raw, "target")) && u.raw["targetInRange"] == true;
            let last = (self.turned.get(&id)).map(|&f| t.w.frame.saturating_sub(f));
            if let Some(aim) = duel::cover(t, u, &armed, &self.trek) {
                if let crate::execute::blow::Blow::Give(fire) = aim
                    && self
                        .shots
                        .get(&id)
                        .is_none_or(|&f| t.w.frame.saturating_sub(f) >= 32)
                {
                    self.pending.push((id, Pace::Shot));
                    out.push((243, fire));
                    tasks.events.push("swarm_cover");
                }
                continue;
            }
            if matches!(u.code, "E2" | "INIT")
                && t.intel.directive.volley.is_some()
                && let Some(target) = prey
                    .filter(|_| foe.is_some_and(|d| d <= 49))
                    .copied()
                    .or_else(|| focus.filter(|_| wall.is_some_and(|d| d <= 400)))
            {
                use crate::execute::blow::{Blow, blow};
                if u.pursues(target.object.id) {
                    continue;
                }
                if let Some(order) = blow(t, u, target) {
                    if let Blow::Give(intent) = order {
                        out.push((243, intent));
                    }
                    continue;
                }
            }
            let step = act(dug, foe, aims, last, (reach, closed));
            if line.is_some()
                && (matches!(step, Act::Walk | Act::Hunt) || dug && matches!(step, Act::Toggle))
            {
                if u.raw["moving"] == true && u.can("stop") {
                    out.push((242, Intent::Stance(u, "stop")));
                }
                continue;
            }
            if duel::wait(t, id, u, last, step) {
                continue;
            }
            match step {
                Act::Stay => {}
                Act::Toggle => {
                    if last.is_some_and(|f| f < TURN) {
                        continue;
                    }
                    if let Some(a) = t.w.actions(u).find(|a| a["kind"] == "deploy") {
                        self.pending.push((id, Pace::Turn));
                        out.push((244, Intent::Offered(a)));
                    }
                }
                Act::Hunt => {
                    if let Some(e) = prey.filter(|_| t.w.frame % 32 < 16) {
                        out.push((242, Intent::Route(u, e.center(), true)));
                    }
                }
                Act::Shoot => {
                    let since = self.shots.get(&id).map(|&f| t.w.frame.saturating_sub(f));
                    if since.is_none_or(|f| f >= SALVO)
                        && let Some(a) = focus.and_then(|e| {
                            (t.w.actions(u))
                                .find(|a| a["kind"] == "attack" && text(a, "target") == e.object.id)
                        })
                    {
                        self.pending.push((id, Pace::Shot));
                        out.push((243, Intent::Offered(a)));
                    }
                }
                Act::Walk => {
                    let left = self.trek.left(u.pos, seat);
                    // Hold the GI vanguard at the same distance where a
                    // recruit starts counting toward departure. Otherwise
                    // a sentry can engage the first pair before the rest
                    // reach the line. Fire and withdrawal still come first.
                    let stage = if u.code == "E1"
                        && t.intel.directive.volley.is_some()
                        && t.policy.knobs.on("volley-stage")
                    {
                        ASSEMBLY
                    } else {
                        STAGE
                    };
                    if left <= stage && self.stormed.is_none() {
                        if u.raw["moving"] == true && u.can("stop") {
                            out.push((242, Intent::Stance(u, "stop")));
                        }
                        continue;
                    }
                    let to = focus
                        .filter(|_| left <= INSIDE)
                        .map_or(aim, |e| post.unwrap_or(e.object.pos));
                    if let Some(next) = self.trek.step(t, u, to).order {
                        out.push((242, Intent::Route(u, next, true)));
                    }
                }
            }
        }
        if line.is_some() {
            tasks.events.push("swarm_holds_fireline");
            return false;
        }
        self.breakers(t, seat, &ring, focus, tasks, out);
        if t.w.frame % STRIDE < 16 {
            tasks.events.push("swarm_walks");
        }
        inside >= BREACH.0
            && since >= BREACH.1
            && !ring.is_empty()
            && t.w
                .offers
                .iter()
                .any(|a| a["kind"] == "produce" && text(a, "type") == BREAKER)
    }
}

impl Swarm {
    /// Gives a house up that takes no harm.
    fn weigh(&mut self, t: &Turn, focus: Option<&Target>, front: &[Cell], tasks: &mut Activity) {
        let Some(e) = focus else {
            self.siege = None;
            return;
        };
        let walls = walls(t, e).len();
        let around = |p: &&Cell| gap(e.object.pos, shape(t, e), **p) <= 4;
        let men = front.iter().filter(around).count();
        let health = e.object.hp.unwrap_or(100);
        if self.futile((e.object.pos, e.object.code), health, men, walls, t.w.frame) {
            self.stubborn
                .insert(e.object.pos, (e.object.code.to_owned(), walls));
            tasks.events.push("swarm_stubborn");
        }
    }

    /// Whether so many men stood at a house for a while without any harm to it.
    fn futile(
        &mut self,
        (at, code): (Cell, &str),
        health: i32,
        men: usize,
        walls: usize,
        now: u32,
    ) -> bool {
        // The way around a wall takes a while.
        let limit = if walls == 0 { FUTILE } else { 2 * FUTILE };
        match &self.siege {
            _ if men < REST => self.siege = None,
            Some((pos, old, hp, since)) if *pos == at && old == code && health >= *hp => {
                if now.saturating_sub(*since) >= limit {
                    self.siege = None;
                    return true;
                }
            }
            _ => self.siege = Some((at, code.to_owned(), health, now)),
        }
        false
    }

    /// The place of one man. He keeps it as long as it is good.
    fn post(&mut self, id: Actor, from: Cell, posts: &[Cell]) -> Option<Cell> {
        if let Some(&p) = self.posts.get(&id) {
            return Some(p);
        }
        let load = |p: &Cell| self.posts.values().filter(|q| *q == p).count();
        let best = (posts.iter().copied())
            .filter(|p| load(p) < CROWD)
            .min_by_key(|p| (p.d(from), *p))?;
        self.posts.insert(id, best);
        Some(best)
    }

    /// The men with missiles walk behind the wave, dig in before the wall and
    /// shoot at one part of it until it falls. Then comes the next part.
    fn breakers<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        seat: Cell,
        ring: &[Cell],
        focus: Option<&Target>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let men: Vec<(Actor, Object)> = (t.ids.units.iter())
            .filter(|(id, u)| u.code == BREAKER && tasks.free_for_front(**id))
            .map(|(&id, &u)| (id, u))
            .collect();
        if men.is_empty() || ring.is_empty() && self.mark.is_none() {
            return;
        }
        let from = self.mark.unwrap_or(men[0].1.pos);
        self.mark = ring.iter().copied().min_by_key(|c| (c.d(from), *c));
        for (id, u) in men {
            tasks.occupied.insert(id);
            tasks.daring.insert(id);
            let dug = u.raw["deployed"] == true;
            let away = self.mark.map(|c| c.d(u.pos));
            let last = (self.turned.get(&id)).map(|&f| t.w.frame.saturating_sub(f));
            if turns(dug, away) {
                let deploy = t.w.actions(u).find(|a| a["kind"] == "deploy");
                if last.is_none_or(|f| f >= TURN)
                    && let Some(a) = deploy
                {
                    self.pending.push((id, Pace::Turn));
                    out.push((244, Intent::Offered(a)));
                }
            } else if let (true, Some(c)) = (dug, self.mark) {
                let since = self.shots.get(&id).map(|&f| t.w.frame.saturating_sub(f));
                if since.is_none_or(|f| f >= SALVO) && u.can("fire_ground") {
                    self.pending.push((id, Pace::Shot));
                    tasks.events.push("swarm_blast");
                    out.push((243, Intent::Shell(u, c)));
                }
            } else {
                let to = (self.mark.or(focus.map(|e| e.object.pos))).unwrap_or(seat);
                if let Some(next) = self.trek.step(t, u, to).order {
                    out.push((243, Intent::Route(u, next, false)));
                }
            }
        }
    }
}

/// Whether a breaker lies down or gets up, given the squared cells to the wall
/// that he has to break.
fn turns(dug: bool, away: Option<i32>) -> bool {
    match away {
        Some(d) => d <= BLAST.0 && !dug || d > BLAST.1 && dug,
        None => dug,
    }
}

/// Places from which the way of a bullet to the middle of a house crosses no
/// wall. He walls his yard in piece by piece, and for a long time one side of
/// it stays open.
fn posts(t: &Turn, e: &Target) -> Vec<Cell> {
    let open = |c| t.map.land_reachable(c);
    sides(e.object.pos, shape(t, e), open, |c| t.map.wall(c))
}

fn sides(
    at: Cell,
    (w, h): (i32, i32),
    open: impl Fn(Cell) -> bool,
    wall: impl Fn(Cell) -> bool,
) -> Vec<Cell> {
    let far = 6;
    (at.0 - far..at.0 + w + far)
        .flat_map(|x| (at.1 - far..at.1 + h + far).map(move |y| Cell(x, y)))
        .filter(|&c| gap(at, (w, h), c) > 0 && middle(at, (w, h), c) <= POST)
        .filter(|&c| open(c) && !wall(c))
        .filter(|&c| clear(c, (2 * at.0 + w, 2 * at.1 + h), &wall))
        .collect()
}

/// Whether the line from the middle of a cell to a point, given in half cells,
/// crosses no cell with a wall.
fn clear(from: Cell, to: (i32, i32), wall: impl Fn(Cell) -> bool) -> bool {
    const STEPS: i32 = 32;
    let at = |a: i32, b: i32, n: i32| ((2 * a + 1) * (STEPS - n) + b * n) / (2 * STEPS);
    (0..=STEPS).all(|n| !wall(Cell(at(from.0, to.0, n), at(from.1, to.1, n))))
}

/// The walls in sight around a house.
fn walls(t: &Turn, e: &Target) -> Vec<Cell> {
    let ((w, h), at) = (shape(t, e), e.object.pos);
    (at.0 - RING..at.0 + w + RING)
        .flat_map(|x| (at.1 - RING..at.1 + h + RING).map(move |y| Cell(x, y)))
        .filter(|&c| gap(at, (w, h), c) > 0 && t.map.wall(c))
        .collect()
}

/// Squared half cells between a man and the middle of a house.
fn middle(at: Cell, (w, h): (i32, i32), from: Cell) -> i32 {
    let side = |start: i32, size: i32, x: i32| 2 * (start - x) + size.max(1) - 1;
    side(at.0, w, from.0).pow(2) + side(at.1, h, from.1).pow(2)
}

/// The part of a house next to a cell.
fn brink(t: &Turn, e: &Target, to: Cell) -> Cell {
    let ((w, h), at) = (shape(t, e), e.object.pos);
    let near = |from: i32, size: i32, x: i32| x.clamp(from, from + size.max(1) - 1);
    Cell(near(at.0, w, to.0), near(at.1, h, to.1))
}

fn shape(t: &Turn, e: &Target) -> (i32, i32) {
    t.book.get(e.object.code, "building", 0, None).footprint
}

/// The house that all of them shoot at: a dear one close to the first men.
fn target<'a, 'b>(
    t: &'b Turn<'_, 'a>,
    seat: Cell,
    front: &[Cell],
    stubborn: &BTreeMap<Cell, (String, usize)>,
) -> Option<&'b Target<'a>> {
    let n = front.len().max(1) as i32;
    let middle = Cell(
        front.iter().map(|p| p.0).sum::<i32>() / n,
        front.iter().map(|p| p.1).sum::<i32>() / n,
    );
    (t.intel.targets.iter())
        .filter(|e| e.enemy && e.stats.building && near(e.object.pos, seat, BASE))
        .min_by_key(|e| {
            let far = gap(e.object.pos, shape(t, e), middle);
            // The barracks send one man after the other.
            let bonus = match t.book.kind(e.object.code) {
                Kind::Barracks => 64,
                kind => worth(kind),
            };
            // A gap in the wall gives it another chance.
            let futile = stubborn
                .get(&e.object.pos)
                .is_some_and(|(code, n)| code == e.object.code && walls(t, e).len() >= *n);
            (futile, 4 * far - bonus, e.object.pos)
        })
}

#[cfg(test)]
mod tests;
