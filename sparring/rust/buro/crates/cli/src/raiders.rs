//! The engine's own player sends his whole army out and leaves next to nothing
//! at home. He builds no gun before frame 10,000 either. Four engineers in
//! fast cars go around his column, and each of them takes a house: the yard,
//! so that nothing is rebuilt, then the factories. A house sold on the spot
//! pays half its price back, which covers the engineer and most of the car.
use crate::{
    combat::{Activity, Turn},
    duck::gap,
    economy::{conscripts, mechanical},
    execute::{Intent, Plan},
    knowledge::IFV_CODES,
    navigation::corridors::Network,
    rules::Kind,
    strategic::Target,
    trek::{STRIDE, Trek, WALK},
    world::{Cell, Object, list, text},
};
use buro_strategy::garrison;
use buro_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};

/// Cars that leave together: for the yard, three factories and the barracks.
/// A Soviet player trains conscripts from the first minute, and most of them
/// are gone after frame 6,000. An Allied one has six men until his first tanks
/// are ready, so three cars go there as early as they can.
const TEAM: (usize, usize) = (5, 5);
/// Frame by which the first party has left or the plan has failed. The
/// engine's first column arrives soon after.
const EARLY: u32 = 7_000;
/// Another party leaves between these frames, after the first column is dead
/// and before guns stand around his houses.
const AGAIN: std::ops::Range<u32> = 9_500..14_000;
/// Remembered guns around his seat that end the raids.
const GUNS: usize = 2;
/// Cells around the own seat in which a car still belongs to the garrison.
const HOME: i32 = 30;
/// Cells around his seat that count as his base.
const BASE: i32 = 34;
/// Cells between car and wall at which the man gets out.
const DOOR: i32 = 2;
/// Cells within which an enemy stops the purchases.
const ALARM: i32 = 14;
/// Riflemen that are enough until the party has left.
const PICKET: usize = 4;
/// Until this frame his first column decides the game. It costs about 10,000
/// credits, and all of ours go into the guard.
const SIEGE: u32 = 9_500;
/// The guard: riflemen, pillboxes and tanks.
/// Frame after which his crowd no longer matters: for purchases and at all.
const CROWD: (u32, u32) = (9_000, 12_000);
/// How sure the belief about the crowd has to be.
const SURE: f64 = 0.75;
/// Tanks that go for the crowd together.
const STORM: usize = 10;
const TANKS: &[&str] = &["MTNK", "HTNK", "LTNK"];
/// The dog waits this many cells before his base until this frame, since an
/// earlier look tells nothing.
const LURK: (i32, u32) = (30, 3_850);
/// Frames in which the first riflemen belong to the raid.
const ESCORT: (u32, u32) = (900, 9_000);
/// Cells around his seat in which they join the cars.
const STORMING: i32 = 34;
/// Frames in which the dog is trained.
const DOG: std::ops::Range<u32> = 900..2_600;
const GUARD: [(&str, usize, u8); 3] = [("E1", 16, 243), ("GAPILL", 3, 244), ("MTNK", 5, 242)];

#[derive(Default)]
pub struct Raiders {
    /// Names of all engineers seen so far. A passenger is only a name.
    names: BTreeSet<String>,
    /// The frame in which the last party was told to go. Two equal cars that
    /// touch cannot be told apart afterwards, so a car belongs to the party by
    /// what it carries and where it is, and not by its number.
    left: Option<u32>,
    /// The way to his seat for the cars, the dog and the riflemen.
    trek: Trek,
    /// The raid has reached his base.
    stormed: bool,
    /// Houses taken so far.
    taken: BTreeSet<String>,
    /// The verdict about his opening. It stands once the party has left.
    pub crowded: bool,
    /// The dog that looks at his base.
    dog: Option<String>,
    /// The house each man was sent into, and when.
    sent: BTreeMap<String, (String, u32)>,
    /// His yard is taken, or nobody found it on his starting cell.
    yard_done: bool,
}

/// A house to take, or the starting cell while nobody has seen the yard.
#[derive(Clone, Copy, Debug)]
struct Goal<'a> {
    at: Cell,
    shape: (i32, i32),
    kind: Kind,
    id: &'a str,
}

/// Frames after which a man gets the same order again. Every new order makes
/// him start over, and at a wall that is under fire he has no time for it.
pub(crate) const REMIND: u32 = 128;
/// What the house he is already on the way to is worth to a man on top.
const STAY: i32 = 12;
/// Frames after which an empty car that is still out belongs to the army.
const RETURN: u32 = 4_500;
/// Frames in which a party gets out of the gate.
const GATE: u32 = 480;

/// A free cell beside the wall. Nobody can drive into the house itself.
fn door(t: &Turn, g: &Goal, from: Cell) -> Cell {
    let cells = (-DOOR..g.shape.0 + DOOR)
        .flat_map(|x| (-DOOR..g.shape.1 + DOOR).map(move |y| Cell(g.at.0 + x, g.at.1 + y)));
    cells
        .filter(|p| (1..=DOOR).contains(&gap(g.at, g.shape, *p)))
        .filter(|p| t.map.walk(*p) && !t.map.obstruction(*p))
        .min_by_key(|p| (p.d(from), *p))
        .unwrap_or(g.at)
}

fn far(a: Cell, b: Cell, cells: i32) -> bool {
    a.d(b) > cells * cells
}

/// Whether such a raid pays in this match at all.
fn suits(t: &Turn) -> bool {
    t.policy.knobs.on("hollow-base")
        && !crate::swarm::suits(t)
        && !t.policy.maritime()
        && (t.w.frame < EARLY || AGAIN.contains(&t.w.frame))
        && mechanical(t)
        && !mob(t)
        && (guns(t) < GUNS || !conscripts(t) && t.w.frame < EARLY)
}

/// Whether his conscripts stay at home. No engineer gets through them, but no
/// tank comes either. Our tanks then run over them before he has a factory.
fn mob(t: &Turn) -> bool {
    t.policy.crowded && t.w.frame <= CROWD.1
}

/// What our own eyes have found in his base.
fn look(t: &Turn, at: Cell) -> garrison::Look {
    let now = t.w.frame;
    garrison::Look {
        at: t.map.age(at, now).map(|age| now - age),
        factories: (t.intel.knowledge.contacts.iter())
            .filter(|c| c.fixed && !far(c.cell, at, BASE))
            .filter(|c| t.book.kind(&c.code) == Kind::Factory)
            .count(),
        guns: guns(t),
    }
}

/// Whether this rifleman walks ahead of the cars.
fn walks(t: &Turn, u: Object) -> bool {
    crate::knowledge::BASIC_INFANTRY_CODES.contains(&u.code)
        && (ESCORT.0..EARLY).contains(&t.w.frame)
        && suits(t)
}

/// Whether everything goes into tanks because of such a crowd.
fn storm(t: &Turn) -> bool {
    t.w.frame < CROWD.0 && t.w.count(TANKS) < STORM && mob(t)
}

pub(crate) fn seat(t: &Turn) -> Option<Cell> {
    let seen = t.intel.knowledge.primary().and_then(|p| p.capital);
    t.map.atlas.opposite.or(seen)
}

/// Ground guns remembered around his seat.
fn guns(t: &Turn) -> usize {
    let Some(at) = seat(t) else { return 0 };
    (t.intel.knowledge.contacts.iter())
        .filter(|c| c.fixed && !far(c.cell, at, BASE))
        .filter(|c| crate::outpost::fortify::ground_gun(t, &c.code))
        .count()
}

pub(crate) fn man(t: &Turn, code: &str) -> bool {
    t.book.get(code, "infantry", 0, None).engineer
}

/// What to buy next, given the men and cars at home and cars on their way.
fn lacks(team: usize, men: usize, cars: usize, abroad: usize) -> (bool, bool) {
    let open = abroad == 0;
    (open && men < team, open && cars < team)
}

/// Cars of the next party. The first one goes for whatever is there. Later
/// ones pay only for a yard, a factory or a barracks that somebody has seen.
fn team(t: &Turn) -> usize {
    let most = if conscripts(t) { TEAM.1 } else { TEAM.0 };
    if t.w.frame < EARLY {
        return most;
    }
    let Some(at) = seat(t) else { return 0 };
    (t.intel.targets.iter())
        .filter(|e| e.enemy && e.stats.building && !far(e.object.pos, at, BASE))
        .filter(|e| {
            let kind = t.book.kind(e.object.code);
            matches!(kind, Kind::ConYard | Kind::Factory | Kind::Barracks)
        })
        .count()
        .min(most)
}

fn shopping(t: &Turn) -> (bool, bool) {
    let count = |k| t.w.count_codes(t.book.codes_of_kind(k));
    if !suits(t) || count(Kind::Refinery) == 0 || count(Kind::Factory) == 0 {
        return (false, false);
    }
    let home = |u: &&Object| !far(u.pos, t.w.home, HOME);
    let cars = (t.w.units.iter()).filter(|u| IFV_CODES.contains(&u.code));
    let full = |u: &&Object| t.w.loaded(**u);
    let here = cars.clone().filter(home).count();
    let men = (t.w.units.iter()).filter(|u| man(t, u.code) && home(u));
    let men = men.count() + cars.clone().filter(home).filter(full).count();
    let abroad = cars.filter(full).filter(|u| !home(u)).count();
    lacks(team(t), men, here, abroad)
}

/// Whether this item completes the party. Its queue runs before everything
/// but the first income.
pub(crate) fn urgent(t: &Turn, code: &str) -> bool {
    if TANKS.contains(&code) {
        return storm(t);
    }
    let (men, cars) = shopping(t);
    cars && IFV_CODES.contains(&code) || men && man(t, code)
}

/// Everything the party still lacks, with the rank among other purchases.
pub(crate) fn requests(t: &Turn) -> Vec<(u8, String)> {
    let offers = (t.w.offers.iter())
        .filter(|a| a["kind"] == "produce")
        .map(|a| text(a, "type"));
    let count = |k| t.w.count_codes(t.book.codes_of_kind(k));
    if t.w.frame < EARLY && suits(t) && count(Kind::Refinery) > 0 && count(Kind::Factory) == 0 {
        // Everything else waits for the cars, so the factory comes now.
        let factory = offers.filter(|c| t.book.kind(c) == Kind::Factory);
        return factory.map(|c| (245, c.to_owned())).collect();
    }
    let dogs = crate::knowledge::SCOUT_CODES;
    if DOG.contains(&t.w.frame) && conscripts(t) && suits(t) && t.w.count(dogs) == 0 {
        return (offers.filter(|c| dogs.contains(c)))
            .map(|c| (247, c.to_owned()))
            .collect();
    }
    if storm(t) {
        let tanks = offers.filter(|c| TANKS.contains(c));
        return tanks.map(|c| (246, c.to_owned())).collect();
    }
    if shopping(t) != (false, false) {
        let party = offers.filter(|c| urgent(t, c));
        return party.map(|c| (246, c.to_owned())).collect();
    }
    if !besieged(t) {
        return vec![];
    }
    let rank = |c: &str| {
        let post = GUARD.iter().find(|g| g.0 == c && t.w.count(&[c]) < g.1);
        post.map(|g| (g.2, c.to_owned()))
    };
    offers.filter_map(rank).collect()
}

/// Whether the party is gone and his first column still has to come.
pub(crate) fn besieged(t: &Turn) -> bool {
    let factories = t.w.count_codes(t.book.codes_of_kind(Kind::Factory));
    t.policy.knobs.on("hollow-base")
        && !t.policy.maritime()
        && mechanical(t)
        && t.w.frame < SIEGE
        && !mob(t)
        && factories > 0
        && shopping(t) == (false, false)
}

/// Whether this purchase waits until the first party is complete. Every
/// credit of the opening counts.
pub(crate) fn defers(t: &Turn, code: &str) -> bool {
    let count = |k| t.w.count_codes(t.book.codes_of_kind(k));
    if storm(t) {
        let help = alarm(t) && GUARD.iter().any(|g| g.0 == code);
        return !help && count(Kind::Factory) > 0 && !basic(t, code, count(Kind::Refinery));
    }
    if besieged(t) {
        // Everything else comes when the column is dead.
        let post = GUARD
            .iter()
            .any(|g| g.0 == code && t.w.count(&[code]) < g.1);
        return !post
            && match t.book.kind(code) {
                Kind::Power | Kind::ConYard | Kind::Barracks => false,
                Kind::Refinery => count(Kind::Refinery) > 0,
                _ => !t.book.has_role(code, crate::rules::Role::Miner) || miners(t) > 0,
            };
    }
    if t.w.frame >= EARLY || !suits(t) {
        return false;
    }
    let docks = count(Kind::Refinery);
    let open = docks == 0 || count(Kind::Factory) == 0 || shopping(t) != (false, false);
    // A scout at the gate is no reason to buy a second refinery.
    let help = alarm(t) && GUARD.iter().any(|g| g.0 == code);
    open && !help && !basic(t, code, docks)
}

/// Whether an armed enemy stands at the own seat.
fn alarm(t: &Turn) -> bool {
    (t.intel.targets.iter())
        .filter(|e| e.enemy && !e.stats.building && e.stats.primary.base > 0)
        .any(|e| !far(e.center(), t.w.home, ALARM))
}

fn miners(t: &Turn) -> usize {
    let role = crate::rules::Role::Miner;
    (t.w.units.iter())
        .filter(|u| t.book.has_role(u.code, role))
        .count()
}

/// What the opening needs besides the party.
fn basic(t: &Turn, code: &str, docks: usize) -> bool {
    match t.book.kind(code) {
        Kind::Power | Kind::Factory | Kind::Barracks | Kind::ConYard => true,
        Kind::Refinery => docks == 0,
        _ => {
            urgent(t, code)
                || t.book.has_role(code, crate::rules::Role::Miner) && miners(t) == 0
                || crate::knowledge::SCOUT_CODES.contains(&code)
                    && t.w.count(crate::knowledge::SCOUT_CODES) == 0
                || crate::knowledge::BASIC_INFANTRY_CODES.contains(&code)
                    && t.w.count(crate::knowledge::BASIC_INFANTRY_CODES) < PICKET
        }
    }
}

/// What the loss of a house means to him, in cells of way.
pub(crate) fn worth(kind: Kind) -> i32 {
    match kind {
        Kind::ConYard => 60,
        Kind::Factory => 40,
        Kind::Barracks => 24,
        Kind::Refinery => 16,
        Kind::Radar | Kind::Lab => 8,
        _ => 0,
    }
}

/// The house for each man. A man on foot takes the closest door, since the
/// next house may be too far. The best pair is fixed first, so nobody has to
/// leave a door to a man who comes from further away.
fn pair(price: &[Vec<i32>]) -> Vec<Option<usize>> {
    let mut all: Vec<(i32, usize, usize)> = (price.iter().enumerate())
        .flat_map(|(m, row)| row.iter().enumerate().map(move |(g, &v)| (v, m, g)))
        .collect();
    all.sort_unstable();
    let mut out = vec![None; price.len()];
    for (_, m, g) in all {
        if out[m].is_none() && !out.contains(&Some(g)) {
            out[m] = Some(g);
        }
    }
    out
}

/// One goal for each of these places, the dearest house first and always to
/// the closest one that has none. The others share the best goal near them.
fn assign<'a>(from: &[Cell], goals: &[Goal<'a>]) -> Vec<Option<Goal<'a>>> {
    let way = |p: Cell, g: &Goal| gap(g.at, g.shape, p);
    let mut out = vec![None; from.len()];
    let mut order: Vec<&Goal> = goals.iter().collect();
    order.sort_by_key(|g| (std::cmp::Reverse(worth(g.kind)), g.at));
    for g in order {
        let free = (0..from.len())
            .filter(|&i| out[i].is_none())
            .min_by_key(|&i| (way(from[i], g), i));
        let Some(i) = free else { break };
        out[i] = Some(*g);
    }
    for (i, o) in out.iter_mut().enumerate() {
        let best = |g: &&Goal| (way(from[i], g) - worth(g.kind), g.at);
        *o = o.or_else(|| goals.iter().min_by_key(best).copied());
    }
    out
}

impl Raiders {
    fn carries(&self, u: Object) -> bool {
        IFV_CODES.contains(&u.code)
            && (list(u.raw, "passengers").iter())
                .filter_map(|p| p.as_str())
                .any(|p| self.names.contains(p))
    }

    pub fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        network: &Network,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let off = !t.policy.knobs.on("hollow-base") || crate::swarm::suits(t);
        if off || t.policy.maritime() || !mechanical(t) {
            return;
        }
        for u in t.w.units.iter().filter(|u| man(t, u.code)) {
            self.names.insert(u.id.to_owned());
        }
        let Some(seat) = seat(t) else { return };
        // Houses that our own men have taken say nothing about his plan.
        if self.left.is_none() && conscripts(t) {
            self.crowded = garrison::crowded(look(t, seat)) >= SURE;
        }
        if self.crowded {
            tasks.events.push("raid_mob");
        }
        self.leave(t, tasks);
        self.survey(t, network, seat);
        self.sniff(t, seat, tasks, out);
        self.board(t, tasks, out);
        let goals = self.goals(t, seat);
        self.drive(t, &goals, seat, tasks, out);
        self.escort(t, seat, tasks, out);
        self.take(t, &goals, seat, tasks, out);
        self.sell(t, seat, tasks, out);
    }

    /// His houses, and the place where the yard has to be.
    fn goals<'a>(&mut self, t: &Turn<'_, 'a>, seat: Cell) -> Vec<Goal<'a>> {
        let mut goals: Vec<Goal> = (t.intel.targets.iter())
            .filter(|e: &&Target| e.enemy && e.stats.building && e.stats.capturable)
            .filter(|e| !far(e.object.pos, seat, BASE))
            .map(|e| Goal {
                at: e.object.pos,
                shape: t.book.get(e.object.code, "building", 0, None).footprint,
                kind: t.book.kind(e.object.code),
                id: e.object.id,
            })
            .collect();
        let known = goals.iter().any(|g| g.kind == Kind::ConYard);
        let looked = t.w.units.iter().any(|u| !far(u.pos, seat, 4));
        self.yard_done |= looked && !known;
        if !known && !self.yard_done {
            goals.push(Goal {
                at: seat,
                shape: (1, 1),
                kind: Kind::ConYard,
                id: "",
            });
        }
        goals
    }

    /// Whether a loaded car is on its way, or still waits for the others.
    fn away(&self, t: &Turn, u: Object) -> bool {
        let gone = (self.left).is_some_and(|f| t.w.frame.saturating_sub(f) < GATE);
        gone || far(u.pos, t.w.home, HOME)
    }

    /// Loaded cars wait for each other at home and then leave together. When
    /// the time is up those who are ready go alone.
    fn leave(&mut self, t: &Turn, tasks: &mut Activity) {
        let waiting: Vec<Object> = (t.w.units.iter())
            .filter(|u| self.carries(**u) && !self.away(t, **u))
            .copied()
            .collect();
        let late = !suits(t) || t.w.frame + 256 >= EARLY && t.w.frame < EARLY;
        let team = team(t);
        if team > 0 && waiting.len() >= team || late && waiting.len() >= 2 {
            self.left = Some(t.w.frame);
            self.trek.restart();
            tasks.events.push("raid_leaves");
        }
        for (&id, u) in &t.ids.units {
            if waiting.iter().any(|w| w.id == u.id) {
                tasks.occupied.insert(id);
                tasks.daring.insert(id);
            }
        }
    }

    /// Looks for the way again. The lane that his column takes is avoided.
    fn survey(&mut self, t: &Turn, network: &Network, seat: Cell) {
        let party: Vec<Object> = (t.w.units.iter())
            .filter(|u| {
                self.carries(**u) && self.away(t, **u) || self.hound(t, **u) || walks(t, **u)
            })
            .copied()
            .collect();
        let foes: Vec<Cell> = (t.intel.targets.iter())
            .filter(|e| e.enemy && !e.stats.building && e.stats.primary.base > 0)
            .map(|e| e.center())
            .filter(|p| far(*p, seat, BASE))
            .collect();
        (self.trek).survey(t, seat, &party, network.lanes.first(), &foes);
    }

    /// Whether this is the dog that has to look at his base.
    fn hound(&self, t: &Turn, u: Object) -> bool {
        crate::knowledge::SCOUT_CODES.contains(&u.code)
            && t.w.frame < EARLY
            && conscripts(t)
            && self.dog.as_deref().is_none_or(|d| d == u.id)
    }

    /// The first dog runs to his base, waits outside and then looks around.
    fn sniff<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        seat: Cell,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        if !t
            .map
            .age(seat, t.w.frame)
            .is_none_or(|age| t.w.frame - age < LURK.1)
        {
            return;
        }
        for (&id, &u) in &t.ids.units {
            if !self.hound(t, u) || tasks.occupied.contains(&id) {
                continue;
            }
            self.dog = Some(u.id.to_owned());
            tasks.occupied.insert(id);
            tasks.daring.insert(id);
            let left = self.trek.left(u.pos, seat);
            if left <= LURK.0 && t.w.frame < LURK.1 {
                continue;
            }
            if let (_, Some(next)) = self.steer(t, u, seat, tasks) {
                tasks.events.push("raid_dog");
                out.push((231, Intent::Route(u, next, false)));
            }
        }
    }

    /// Every engineer at home takes the closest empty car.
    fn board<'a>(&self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !suits(t) {
            return;
        }
        let home = |u: &Object| !far(u.pos, t.w.home, HOME);
        let mut men: Vec<(Actor, Object)> = (t.ids.units.iter())
            .filter(|(id, u)| man(t, u.code) && home(u) && !tasks.occupied.contains(id))
            .map(|(&id, &u)| (id, u))
            .collect();
        for (&id, &car) in &t.ids.units {
            if !IFV_CODES.contains(&car.code) || !home(&car) || t.w.loaded(car) {
                continue;
            }
            // Nobody else sends it away while its man is still in training.
            tasks.occupied.insert(id);
            tasks.daring.insert(id);
            let next = (men.iter().enumerate())
                .min_by_key(|(_, (_, u))| u.pos.d(car.pos))
                .map(|(i, _)| i);
            let Some(i) = next else { continue };
            let (who, u) = men.swap_remove(i);
            tasks.occupied.insert(who);
            tasks.daring.insert(who);
            let offer = (t.w.actions(u)).find(|a| a["kind"] == "board" && a["target"] == car.id);
            if let Some(a) = offer {
                if t.w.frame % STRIDE < 32 {
                    tasks.events.push("raid_board");
                    out.push((236, Intent::Offered(a)));
                }
            } else if t.w.frame % STRIDE < 16 {
                out.push((230, Intent::Route(u, car.pos, false)));
            }
        }
        for (id, _) in men {
            tasks.occupied.insert(id);
            tasks.daring.insert(id);
        }
    }

    fn steer(
        &mut self,
        t: &Turn,
        u: Object,
        to: Cell,
        tasks: &mut Activity,
    ) -> (u32, Option<Cell>) {
        let step = self.trek.step(t, u, to);
        if step.snag {
            tasks.events.push("raid_snag");
        }
        (step.stood, step.order)
    }

    /// The first riflemen walk ahead, since a car is faster than a man. They
    /// wait outside his base and go in with the cars, so his guards have more
    /// to shoot at than a few engineers.
    fn escort<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        seat: Cell,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let now = t.w.frame;
        let near = |u: Object| !far(u.pos, seat, STORMING);
        let raid = (t.w.units.iter()).any(|u| {
            (self.carries(*u) || man(t, u.code)) && near(*u) && far(u.pos, t.w.home, HOME)
        });
        self.stormed |= raid;
        if !(ESCORT.0..ESCORT.1).contains(&now) || !self.stormed && !suits(t) {
            return;
        }
        for (&id, &u) in &t.ids.units {
            if !crate::knowledge::BASIC_INFANTRY_CODES.contains(&u.code)
                || tasks.occupied.contains(&id)
                || now > EARLY && !near(u)
            {
                continue;
            }
            tasks.occupied.insert(id);
            tasks.daring.insert(id);
            if self.stormed && near(u) {
                if now % STRIDE < 16 {
                    tasks.events.push("raid_escort");
                    out.push((232, Intent::Route(u, seat, true)));
                }
                continue;
            }
            let left = self.trek.left(u.pos, seat);
            if left <= LURK.0 && !self.stormed {
                continue;
            }
            if let (_, Some(next)) = self.steer(t, u, seat, tasks) {
                out.push((231, Intent::Route(u, next, false)));
            }
        }
    }

    fn drive<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        goals: &[Goal],
        seat: Cell,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let now = t.w.frame;
        let (mut full, mut empty) = (vec![], vec![]);
        for (&id, &u) in &t.ids.units {
            if self.carries(u) && self.away(t, u) {
                full.push((id, u));
            } else if IFV_CODES.contains(&u.code)
                && !t.w.loaded(u)
                && far(u.pos, t.w.home, HOME)
                && self
                    .left
                    .is_some_and(|f| t.w.frame.saturating_sub(f) < RETURN)
            {
                empty.push((id, u));
            }
        }
        // The empty ones come back for the next man.
        for (id, u) in empty {
            tasks.occupied.insert(id);
            tasks.daring.insert(id);
            if now % STRIDE < 16 {
                out.push((190, Intent::Route(u, t.w.home, false)));
            }
        }
        full.sort_by_key(|x| x.1.id);
        let places: Vec<Cell> = full.iter().map(|x| x.1.pos).collect();
        for ((id, u), goal) in full.into_iter().zip(assign(&places, goals)) {
            tasks.occupied.insert(id);
            tasks.daring.insert(id);
            let to = goal.as_ref().map_or(seat, |g| door(t, g, u.pos));
            let near = goal.is_some_and(|g| gap(g.at, g.shape, u.pos) <= DOOR);
            let (stood, next) = self.steer(t, u, to, tasks);
            let dying = u.hp.is_some_and(|h| h < 45) || stood >= WALK;
            if (near || dying && !far(u.pos, to, 14))
                && let Some(a) = t.w.actions(u).find(|a| a["kind"] == "unload")
            {
                tasks.events.push("raid_drop");
                out.push((248, Intent::Offered(a)));
                continue;
            }
            if let Some(next) = next {
                tasks.events.push("raid_drive");
                out.push((246, Intent::Route(u, next, false)));
            }
        }
    }

    /// The men in his base walk into the houses.
    fn take<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        goals: &[Goal],
        seat: Cell,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let mut men: Vec<(Actor, Object)> = (t.ids.units.iter())
            .filter(|(_, u)| man(t, u.code) && !far(u.pos, seat, BASE))
            .filter(|(_, u)| far(u.pos, t.w.home, HOME))
            .map(|(&id, &u)| (id, u))
            .collect();
        men.sort_by_key(|x| x.1.id);
        let seen: Vec<Goal> = goals.iter().filter(|g| !g.id.is_empty()).copied().collect();
        let kept = |u: &Object, g: &Goal| self.sent.get(u.id).is_some_and(|(id, _)| id == g.id);
        let places: Vec<Vec<i32>> = (men.iter())
            .map(|(_, u)| {
                let price = |g: &Goal| {
                    let bonus = worth(g.kind) + if kept(u, g) { STAY } else { 0 };
                    4 * gap(g.at, g.shape, u.pos) - bonus
                };
                seen.iter().map(price).collect()
            })
            .collect();
        for ((id, u), goal) in men.into_iter().zip(pair(&places)) {
            tasks.occupied.insert(id);
            tasks.daring.insert(id);
            let Some(g) = goal.map(|i| seen[i]) else {
                continue;
            };
            let order =
                (t.w.actions(u)).find(|a| a["kind"] == "capture" && text(a, "target") == g.id);
            if let Some(a) = order {
                let now = t.w.frame;
                let last = self.sent.get(u.id);
                if last.is_some_and(|(id, at)| id == g.id && now.saturating_sub(*at) < REMIND) {
                    continue;
                }
                self.sent.insert(u.id.to_owned(), (g.id.to_owned(), now));
                tasks.events.push("raid_take");
                out.push((249, Intent::Offered(a)));
            } else if t.w.frame % STRIDE < 16 {
                out.push((246, Intent::Route(u, g.at, false)));
            }
        }
    }

    /// Nobody holds a house in his base. Sold, it is gone for good.
    fn sell<'a>(&mut self, t: &Turn<'_, 'a>, seat: Cell, tasks: &mut Activity, out: &mut Plan<'a>) {
        if self.left.is_none() {
            return;
        }
        for b in loot(t, seat) {
            if self.taken.insert(b.id.to_owned()) {
                tasks.events.push("raid_taken");
            }
            if let Some(a) = t.w.actions(b).find(|a| a["kind"] == "sell") {
                tasks.events.push("raid_sale");
                out.push((254, Intent::Offered(a)));
            }
        }
    }
}

/// Our houses in his base. All of them were his.
pub(crate) fn loot<'a>(t: &Turn<'_, 'a>, seat: Cell) -> Vec<Object<'a>> {
    (t.w.bases.iter().copied())
        .filter(|b| !far(b.pos, seat, BASE) && far(b.pos, t.w.home, HOME))
        .collect()
}

#[cfg(test)]
mod tests;
