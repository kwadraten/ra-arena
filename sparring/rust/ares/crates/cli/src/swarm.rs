//! A rush of riflemen against the engine's own player. He opens with factories
//! or guns and has about six men and no tank at home until frame 5,000. Three
//! barracks train thirty riflemen until frame 3,500. Dug in, one of them is
//! worth almost three conscripts, and thirty burn a house down in seconds.
use crate::{
    combat::{Activity, Turn},
    duck::gap,
    economy::mechanical,
    execute::{Intent, Plan},
    knowledge::BASIC_INFANTRY_CODES,
    raiders::{seat, worth},
    rules::{Kind, Role},
    strategic::Target,
    trek::{STRIDE, Trek},
    world::{Cell, Object, text},
};
use ares_tasks::Actor;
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
/// Frames for lying down or getting up. Another order in between turns him
/// around again, and he never fires a shot.
const TURN: u32 = 64;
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
        && mechanical(t)
        && seat(t).is_some_and(|at| near(at, t.w.home, SHORT))
}

/// Whether everything goes into riflemen now.
pub(crate) fn active(t: &Turn) -> bool {
    t.w.frame < SPAN && suits(t)
}

fn count(t: &Turn, kind: Kind) -> usize {
    t.w.count_codes(t.book.codes_of_kind(kind))
}

/// What comes next in the building lane.
fn next(halls: usize, docks: usize) -> Option<Kind> {
    match (halls, docks) {
        (h, _) if h < HALLS => Some(Kind::Barracks),
        (_, 0) => Some(Kind::Refinery),
        _ => None,
    }
}

pub(crate) fn requests(t: &Turn) -> Vec<(u8, String)> {
    if !active(t) && !t.policy.breach || count(t, Kind::Power) == 0 {
        return vec![];
    }
    let house = next(count(t, Kind::Barracks), count(t, Kind::Refinery));
    let men = t.w.count(BASIC_INFANTRY_CODES);
    (t.w.offers.iter())
        .filter(|a| a["kind"] == "produce")
        .map(|a| text(a, "type"))
        .filter_map(|c| {
            let rank = if active(t) && Some(t.book.kind(c)) == house {
                247
            } else if follows(t, c) {
                249
            } else if urgent(t, c) && men < WAVE {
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
        Kind::Power => count(t, Kind::Power) > 0 && t.w.count(BASIC_INFANTRY_CODES) < WAVE,
        kind => !urgent(t, code) && next(halls, docks) != Some(kind),
    }
}

#[derive(Default)]
pub struct Swarm {
    trek: Trek,
    /// The frame in which the wave went in.
    stormed: Option<u32>,
    /// When each man was last told to lie down or get up.
    turned: BTreeMap<String, u32>,
    /// When each man was last told to shoot at a house.
    shots: BTreeMap<String, u32>,
    /// The part of the wall that all breakers shoot at.
    mark: Option<Cell>,
    /// The house they shoot at, its health at the start, and when that was.
    siege: Option<(String, i32, u32)>,
    /// Houses that lost nothing although many men shot at them, with the walls
    /// around them at that time.
    stubborn: BTreeMap<String, usize>,
    /// The place of each man from which no wall is in the way.
    posts: BTreeMap<String, Cell>,
    /// Whether the wave stands in front of his walls.
    pub breach: bool,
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
    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !suits(t) || self.over {
            return;
        }
        let Some(seat) = seat(t) else { return };
        let men: Vec<(Actor, Object)> = (t.ids.units.iter())
            .filter(|(id, u)| {
                BASIC_INFANTRY_CODES.contains(&u.code) && !tasks.occupied.contains(id)
            })
            .map(|(&id, &u)| (id, u))
            .collect();
        if t.w.frame < START {
            return;
        }
        if men.len() < REST && t.w.frame >= SPAN {
            self.over = true;
            self.breach = false;
            tasks.events.push("swarm_over");
            return;
        }
        let party: Vec<Object> = men.iter().map(|x| x.1).collect();
        self.trek.survey(t, seat, &party, None, &[]);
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
            .filter(|u| self.trek.left(u.pos, seat) <= STAGE + 6)
            .count();
        let late = t.w.frame >= GO.1 && there >= GO.0 / 2;
        if self.stormed.is_none() && (there >= GO.0 || late) {
            self.stormed = Some(t.w.frame);
            tasks.events.push("swarm_storms");
        }
        let front: Vec<Cell> = (party.iter())
            .filter(|u| self.trek.left(u.pos, seat) <= STAGE + 6)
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
        self.breach = inside >= BREACH.0 && since >= BREACH.1 && !ring.is_empty();
        let focus = target(t, seat, &front, &self.stubborn);
        self.weigh(t, focus, &front, tasks);
        let walled = focus.is_some_and(|e| !walls(t, e).is_empty());
        let posts = focus.filter(|_| walled).map_or(vec![], |e| posts(t, e));
        self.posts.retain(|_, p| posts.contains(p));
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
            let post = (walled.then(|| self.post(u.id, u.pos, &posts))).flatten();
            let reach = match (walled, post) {
                (true, p) => p.is_some_and(|p| p.d(u.pos) <= 1),
                _ => wall.is_some_and(|d| d <= WALL),
            };
            let closed = walled && posts.is_empty() && wall.is_some_and(|d| d <= YARD);
            let dug = u.raw["deployed"] == true;
            let aims = t.w.enemy(text(u.raw, "target")) && u.raw["targetInRange"] == true;
            let last = (self.turned.get(u.id)).map(|&f| t.w.frame.saturating_sub(f));
            match act(dug, foe, aims, last, (reach, closed)) {
                Act::Stay => {}
                Act::Toggle => {
                    if last.is_some_and(|f| f < TURN) {
                        continue;
                    }
                    if let Some(a) = t.w.actions(u).find(|a| a["kind"] == "deploy") {
                        self.turned.insert(u.id.to_owned(), t.w.frame);
                        out.push((244, Intent::Offered(a)));
                    }
                }
                Act::Hunt => {
                    if let Some(e) = prey.filter(|_| t.w.frame % 32 < 16) {
                        out.push((242, Intent::Route(u, e.center(), true)));
                    }
                }
                Act::Shoot => {
                    let since = self.shots.get(u.id).map(|&f| t.w.frame.saturating_sub(f));
                    if since.is_none_or(|f| f >= SALVO)
                        && let Some(a) = focus.and_then(|e| {
                            (t.w.actions(u))
                                .find(|a| a["kind"] == "attack" && text(a, "target") == e.object.id)
                        })
                    {
                        self.shots.insert(u.id.to_owned(), t.w.frame);
                        out.push((243, Intent::Offered(a)));
                    }
                }
                Act::Walk => {
                    let left = self.trek.left(u.pos, seat);
                    if left <= STAGE && self.stormed.is_none() {
                        if u.raw["moving"] == true && u.can("stop") {
                            out.push((242, Intent::Stance(u, "stop")));
                        }
                        continue;
                    }
                    let to = focus
                        .filter(|_| left <= INSIDE)
                        .map_or(seat, |e| post.unwrap_or(e.object.pos));
                    if let Some(next) = self.trek.step(t, u, to).order {
                        out.push((242, Intent::Route(u, next, true)));
                    }
                }
            }
        }
        self.breakers(t, seat, &ring, focus, tasks, out);
        if t.w.frame % STRIDE < 16 {
            tasks.events.push("swarm_walks");
        }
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
        if self.futile(e.object.id, health, men, walls, t.w.frame) {
            self.stubborn.insert(e.object.id.to_owned(), walls);
            tasks.events.push("swarm_stubborn");
        }
    }

    /// Whether so many men stood at a house for a while without any harm to it.
    fn futile(&mut self, id: &str, health: i32, men: usize, walls: usize, now: u32) -> bool {
        // The way around a wall takes a while.
        let limit = if walls == 0 { FUTILE } else { 2 * FUTILE };
        match &self.siege {
            _ if men < REST => self.siege = None,
            Some((old, hp, since)) if old == id && health >= *hp => {
                if now.saturating_sub(*since) >= limit {
                    self.siege = None;
                    return true;
                }
            }
            _ => self.siege = Some((id.to_owned(), health, now)),
        }
        false
    }

    /// The place of one man. He keeps it as long as it is good.
    fn post(&mut self, id: &str, from: Cell, posts: &[Cell]) -> Option<Cell> {
        if let Some(&p) = self.posts.get(id) {
            return Some(p);
        }
        let load = |p: &Cell| self.posts.values().filter(|q| *q == p).count();
        let best = (posts.iter().copied())
            .filter(|p| load(p) < CROWD)
            .min_by_key(|p| (p.d(from), *p))?;
        self.posts.insert(id.to_owned(), best);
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
            .filter(|(id, u)| u.code == BREAKER && !tasks.occupied.contains(id))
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
            let last = (self.turned.get(u.id)).map(|&f| t.w.frame.saturating_sub(f));
            if turns(dug, away) {
                let deploy = t.w.actions(u).find(|a| a["kind"] == "deploy");
                if last.is_none_or(|f| f >= TURN)
                    && let Some(a) = deploy
                {
                    self.turned.insert(u.id.to_owned(), t.w.frame);
                    out.push((244, Intent::Offered(a)));
                }
            } else if let (true, Some(c)) = (dug, self.mark) {
                let since = self.shots.get(u.id).map(|&f| t.w.frame.saturating_sub(f));
                if since.is_none_or(|f| f >= SALVO) && u.can("fire_ground") {
                    self.shots.insert(u.id.to_owned(), t.w.frame);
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
    stubborn: &BTreeMap<String, usize>,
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
            let futile = (stubborn.get(e.object.id)).is_some_and(|&n| walls(t, e).len() >= n);
            (futile, 4 * far - bonus, e.object.pos)
        })
}

#[cfg(test)]
mod tests;
