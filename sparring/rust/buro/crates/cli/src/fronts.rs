//! Assign objectives without carrying a turn-local command or alias across observations.
//! A current, legal shot always belongs to the combat controller.
use crate::navigation::corridors::Network;
use crate::{
    campaign::Phase,
    combat::{Activity, Turn, combatant},
    economy::*,
    execute::{Intent, Plan},
    knowledge::{self, CodeSet},
    rules::{Kind, Role as UnitRole, Stats},
    strategic::{Target, building, point},
    world::*,
};
use buro_tasks::Actor;
use serde_json::{Value, json};
mod alarm;
mod charge;
mod choke;
mod continuity;
mod custody;
pub(crate) mod eruption;
mod expedition;
pub(crate) use expedition::ARRIVAL_WINDOW;
mod firing;
mod flank;
mod formation;
pub(crate) use formation::firing_line;
mod glance;
mod hounds;
mod line;
mod mass;
mod massing;
mod origins;
mod pasture;
mod pressure;
mod ranks;
pub(crate) use origins::reinforcement_origin;
mod rear;
mod reinforcements;
mod relief;
mod response;
mod scouting;
mod squads;
mod storm;
mod targeting;
#[cfg(test)]
mod tests;
pub(crate) mod trample;
mod trench;
mod wave;
pub(crate) use wave::{probe_repulsed, probe_screened};
mod wings;
mod withdraw;
use buro_search::SCALE;
use buro_strategy::deployment;
use std::{cmp::Reverse, collections::BTreeMap};
pub(crate) use withdraw::{fallback_response, may_yield, site_response};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Role {
    Intercept,
    Cover,
    Patrol,
    Blockade,
    Raid,
    Advance,
    Rally,
    Scout,
    Sweep,
    Withdraw,
}

impl Activity {
    /// Eligibility when bidding and assigning. Combat also sets occupied
    /// later in the turn when a member fires on behalf of its own group.
    pub(crate) fn free_for_front(&self, id: Actor) -> bool {
        !self.occupied.contains(&id)
            && !self.psychic.contains_key(&id)
            && !self.breaking.contains(&id)
            && !self.assignments.contains_key(&id)
    }
}

/// Independent advances use the same movement controller, but are not
/// evidence that the main army is engaging its objective.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Detachment {
    Wave,
    Flank,
}
impl Detachment {
    fn order(self, goal: Cell, i: usize) -> Assignment {
        Assignment {
            detachment: Some(self),
            ..Assignment::new(Role::Advance, goal, i, 0)
        }
    }

    fn advance(self, a: &mut Activity, body: &[Member], goal: Cell, heart: Cell, regroup: bool) {
        let far = heart.d(goal).isqrt();
        for (i, m) in body.iter().enumerate() {
            let mut order = self.order(goal, i);
            order.focus = Some(goal);
            // The front rank waits for the slower half, never the reverse.
            if regroup && far - m.u.pos.d(goal).isqrt() > 3 {
                order.station = Some(m.u.pos);
            }
            a.assignments.entry(m.id).or_insert(order);
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Assignment {
    detachment: Option<Detachment>,
    pub(crate) group: Option<u32>,
    gather: bool,
    /// A pace correction would send this leader back through its screen.
    rear_step: bool,
    pub role: Role,
    pub goal: Cell,
    pub focus: Option<Cell>,
    pub hard_trade: bool,
    pub bypass: bool,
    column: usize,
    lane: usize,
    station: Option<Cell>,
}
impl Assignment {
    // Only give pursuit rights on the relevant front. Avoid moving a whole
    // army to an isolated visible target on the far side of the map.
    pub fn priority(self, target: Target, d: i32, range: i32) -> Option<i32> {
        let p = target.center();
        let focus = self.focus == Some(p);
        let nearby = d <= range + 2 * SCALE;
        let in_sector = p.d(self.goal) <= 81;
        let immediate = d <= range.max(3 * SCALE);
        let permitted = match self.role {
            Role::Withdraw => false,
            Role::Blockade if self.lane == expedition::PRESSURE && focus && target.miner => {
                // The miner may retreat inside a defended perimeter. The
                // post confers focus fire, never permission to follow.
                return (d <= range).then_some(4200);
            }
            Role::Blockade => immediate || nearby && (target.danger > 0 || target.miner),
            Role::Patrol => nearby || in_sector && d <= range + 5 * SCALE,
            Role::Intercept => focus && !self.gather || immediate || nearby && target.danger > 0,
            Role::Cover | Role::Rally => immediate || nearby && in_sector,
            Role::Scout => {
                immediate
                    && target.object.category == "infantry"
                    && !knowledge::contains_code(CodeSet::ScoutExclude, target.object.code)
            }
            Role::Raid => focus || nearby || in_sector && d <= range + 7 * SCALE,
            Role::Sweep => nearby || in_sector,
            Role::Advance => {
                if self.focus.is_some_and(|q| q != p)
                    && (building(target.object) || target.stats.building)
                {
                    target.enemy && target.danger > 0 && immediate
                } else {
                    focus
                        || nearby
                        || in_sector
                        || building(target.object) && d <= range + 10 * SCALE
                        || target.danger > 0 && d <= range + 5 * SCALE
                }
            }
        };
        if !permitted {
            return None;
        }
        let siege = target.enemy
            && (target.stats.primary.range >= 10 * SCALE
                || target.stats.secondary.range >= 10 * SCALE
                || target.stats.primary.spawner
                || target.stats.secondary.spawner);
        Some(match self.role {
            Role::Intercept if focus && siege => 13000,
            Role::Intercept if focus => 5200,
            Role::Patrol if self.lane == expedition::CONTROL && focus && target.miner => 4200,
            Role::Raid if focus => 4200,
            Role::Advance if focus => 5300,
            _ if siege && target.enemy && nearby => 3100,
            _ if focus => 600,
            _ => 0,
        })
    }
}

#[derive(Clone, Copy)]
struct Member<'a> {
    id: Actor,
    u: Object<'a>,
    s: Stats,
}
impl<'a> Member<'a> {
    fn ground(t: &Turn<'_, 'a>, a: &Activity) -> impl Iterator<Item = Self> {
        t.ids
            .units
            .iter()
            .filter_map(move |(&id, &u)| {
                if !a.free_for_front(id)
                    || !combatant(t.book, u.code)
                    || u.code == knowledge::DRONE_CODE && !t.policy.knobs.on("scouting")
                    || !u.can("march")
                    || text(u.raw, "mode") == "repair"
                    || !t.w.view["exploredTerrain"].is_array()
                    || t.book.yard_for(u.code).is_some()
                {
                    return None;
                }
                let s = a.unit_profile(t, id, u);
                if s.speed <= 0
                    || s.aircraft
                    || s.air
                    || s.naval
                    || s.spy
                    || s.engineer
                    || s.building
                {
                    return None;
                }
                Some(Member { id, u, s })
            })
            .take(384)
    }
    // The same roster covers departures, incoming observers and purchases.
    // Keep strike aircraft with their owner even between sorties.
    fn scout_role(code: &str, s: Stats) -> bool {
        if knowledge::HEAVY_AIR_CODES.contains(&code) {
            return false;
        }
        if !(s.air || s.aircraft) {
            return true;
        }
        s.seats == 0
            && !s.deployer
            && !s.missile_spawn
            && !(s.aircraft && s.ammo > 0)
            && !knowledge::NONCOMBAT_AIR_CODES.contains(&code)
            && !knowledge::PLANE_CODES.contains(&code)
            && !knowledge::AIR_TRANSPORT_CODES.contains(&code)
    }
    fn air_scouts(t: &Turn<'_, 'a>, a: &Activity) -> impl Iterator<Item = Self> {
        t.ids
            .units
            .iter()
            .filter_map(move |(&id, &u)| {
                let s = a.unit_profile(t, id, u);
                if !(s.air || s.aircraft)
                    || !a.free_for_front(id)
                    || !u.can("march")
                    || text(u.raw, "mode") == "repair"
                    || u.occupants().is_some_and(|n| n > 0)
                    || scouting::score(t, u.code, u.category).is_none()
                {
                    return None;
                }
                Some(Member { id, u, s })
            })
            .take(32)
    }
    fn core(&self) -> bool {
        Self::core_type(self.s, self.u.category)
    }
    fn core_type(s: Stats, category: &str) -> bool {
        crate::valuation::line(s, category)
            || s.control_slots > 0
            || s.primary.spawner
            || s.secondary.spawner
    }
    fn strength(&self) -> i32 {
        crate::valuation::strength(self.s, self.u.hp.unwrap_or(100)).min(10000)
    }
}

#[derive(Clone, Copy)]
struct Route {
    mission: Assignment,
    next: Option<Cell>,
    sent: u32,
    progress: u32,
    closest: i32,
}
#[derive(Default)]
pub struct Commander {
    last_frame: Option<u32>,
    continuity: continuity::Continuity,
    custody: custody::Custody,
    pasture: pasture::Pasture,
    retreat: withdraw::Retreat,
    roster: squads::Roster,
    routes: BTreeMap<Actor, Route>,
    pressure: Option<pressure::Receipt>,
    last_contact: Option<u32>,
    retry: BTreeMap<Cell, u32>,
    /// Seats that a scout reached or could not reach without any news.
    vain: Vec<Cell>,
    surveys: Vec<Cell>,
    next_survey: u32,
    pub(crate) network: Network,
    origins: origins::Origins,
    peak: i32,
    waves: Vec<wings::Wave>,
    wave: wave::Wave,
    glance: glance::Glance,
    ranks: ranks::Ranks,
    trench: trench::Trench,
    neighbour: Option<Cell>,
    second: flank::Flank,
    storm: storm::Storm,
    /// Last frame in which the whole army was called home.
    rung: Option<u32>,
    /// How long the armor line has watched a pack that does not come.
    standoff: line::Standoff,
    /// Last frame at which a desolator was told to deploy or to rise.
    toggled: BTreeMap<Actor, u32>,
    /// Where the desolators hunt, and since when nobody has confirmed it.
    prey: Option<(Cell, u32)>,
    /// Soldiers with a target in range, which no route may interrupt.
    shooting: std::collections::BTreeSet<Actor>,
    /// Harvesters on a drive through a crowd: goal and first frame.
    passes: BTreeMap<Actor, (Cell, u32)>,
    /// Enemies nobody may chase, as the guns do not cover the way.
    leash: Vec<String>,
    /// Largest hostile strength remembered while the wave gathers.
    dread: i64,
    next: BTreeMap<Actor, (Assignment, crate::execute::Issued)>,
    stable: BTreeMap<Actor, (Role, usize, Cell, u32)>,
    pub stats: StatsReport,
    patrol: BTreeMap<usize, (Cell, u32)>,
    shortfall: Option<(Cell, u32)>,
    camp: Option<(Cell, Cell, u32)>,
    massing: massing::Massing,
    launched: BTreeMap<Actor, (Cell, u32)>,
    paced: BTreeMap<Actor, (u32, formation::Column)>,
    targeting: targeting::Targeting,
    chokes: choke::Chokes,
    hard_trade: std::collections::BTreeSet<Actor>,
    scout_lane: std::cell::Cell<usize>,
    first_launch: Option<(u32, i32, usize)>,
    first_contact: Option<(u32, i32, usize)>,
    first_launch_power: Option<(i32, i32, usize)>,
    first_contact_power: Option<(i32, i32)>,
}

fn lead(t: &Turn, enemy: Target) -> Cell {
    let Some(track) = t.intel.knowledge.current_track(enemy, t.w.frame) else {
        return enemy.center();
    };
    short_lead(t, enemy, track)
}

fn short_lead(t: &Turn, enemy: Target, track: &crate::memory::Contact) -> Cell {
    let p = enemy.center();
    let Cell(x, y) = track.heading();
    let horizon = (enemy.stats.speed * 32 / 256).clamp(1, 3);
    let dest = Cell(p.0 + x * horizon, p.1 + y * horizon);
    if t.map.atlas.inside(dest) && t.map.walk(dest) {
        dest
    } else {
        p
    }
}

/// Only the rendezvous moves. The current observation remains the sole
/// firing target. Keep the short lead for a close duel, and never follow a
/// projection across an obstacle or through a hazard.
fn intercept_worker(t: &Turn, enemy: Target, track: &crate::memory::Contact, eta: u32) -> Cell {
    let p = enemy.center();
    if eta == 0 {
        return p;
    }
    let Some(next) = crate::memory::projected_after(track, t.w.frame, enemy.stats.speed, eta)
    else {
        return p;
    };
    let dest = if eta < 48 {
        short_lead(t, enemy, track)
    } else {
        next
    };
    let (dx, dy) = (dest.0 - p.0, dest.1 - p.1);
    let n = dx.abs().max(dy.abs());
    if n > 6
        || !(1..=n).all(|step| {
            let q = Cell(p.0 + dx * step / n, p.1 + dy * step / n);
            t.map.atlas.inside(q)
                && t.map.walk(q)
                && !t.map.obstruction(q)
                && !t.intel.knowledge.hazards.iter().any(|h| h.contains(q))
        })
    {
        p
    } else {
        dest
    }
}
fn elevation_weight(t: &Turn) -> i32 {
    t.policy
        .knobs
        .get(crate::params::P::FormationHighGroundWeight)
        .clamp(0, 128)
}
fn elevation_score(t: &Turn, p: Cell, toward_height: i32) -> i32 {
    let weight = elevation_weight(t);
    if weight == 0 || !t.map.has_terrain() {
        return 0;
    }
    let z = i32::from(t.map.elevation(p).unwrap_or(0));
    -(z - toward_height) * weight
}
pub(crate) fn inside_base(t: &Turn, p: Cell) -> bool {
    t.w.bases.iter().any(|b| {
        let (w, h) = t.book.profile(*b).footprint;
        (0..w.clamp(1, 12)).contains(&(p.0 - b.pos.0))
            && (0..h.clamp(1, 12)).contains(&(p.1 - b.pos.1))
    })
}
fn defensive_post(t: &Turn, ideal: Cell, toward: Cell, radius: i32) -> Cell {
    if !t.map.has_terrain() {
        return ideal;
    }
    let weight = elevation_weight(t);
    let toward_height = t.map.elevation(toward).map(i32::from).unwrap_or(0);
    let ideal_height = t.map.elevation(ideal).map(i32::from).unwrap_or(0);
    let mut sites = Vec::with_capacity((2 * radius + 1).pow(2) as usize);
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let offset_sq = dx * dx + dy * dy;
            if offset_sq > radius * radius {
                continue;
            }
            let p = Cell(ideal.0 + dx, ideal.1 + dy);
            let Some(exposure) = t.intel.ground_cost(p) else {
                continue;
            };
            if !t.map.atlas.inside(p)
                || !t.map.in_playfield(p)
                || !t.map.walk(p)
                || t.map.obstruction(p)
                || inside_base(t, p)
            {
                continue;
            }
            let height = t.map.elevation(p).map(i32::from);
            if height.is_some_and(|z| (z - ideal_height).abs() > dx.abs().max(dy.abs())) {
                continue;
            }
            sites.push(deployment::Site {
                at: (p.0, p.1),
                exposure,
                task: deployment::Task::Guard {
                    offset_sq,
                    rise: height.unwrap_or(0) - toward_height,
                    weight,
                },
            });
        }
    }
    deployment::choose(t.policy.algorithms.deployment, &sites).map_or(ideal, |(x, y)| Cell(x, y))
}
pub(crate) fn defense_line(t: &Turn, enemy: Cell) -> Cell {
    let home = t.w.home;
    let factory =
        t.w.bases
            .iter()
            .filter(|u| t.book.kind(u.code) == Kind::Factory)
            .min_by_key(|u| u.pos.d(home))
            .map_or(home, |u| u.pos);
    let dock =
        t.w.bases
            .iter()
            .filter(|u| t.book.kind(u.code) == Kind::Refinery && u.pos.d(factory) <= 256)
            .min_by_key(|u| u.pos.d(factory))
            .map_or(home, |u| u.pos);
    let anchor = Cell((factory.0 + dock.0) / 2, (factory.1 + dock.1) / 2);
    let towards = Cell((enemy.0 - anchor.0).signum(), (enemy.1 - anchor.1).signum());
    for len in [5, 4, 6, 3, 2] {
        let p = Cell(anchor.0 + towards.0 * len, anchor.1 + towards.1 * len);
        if t.map.walk(p)
            && t.map.atlas.inside(p)
            && !t.w.bases.iter().any(|b| b.pos.d(p) < 6)
            && !t.intel.knowledge.avoid(anchor, p)
        {
            return defensive_post(t, p, enemy, 6);
        }
    }
    defensive_post(t, t.w.rally, enemy, 6)
}
fn assets(t: &Turn) -> Vec<Cell> {
    let mut sites = vec![t.w.home];
    sites.extend(
        t.w.bases
            .iter()
            .filter(|b| {
                matches!(
                    t.book.kind(b.code),
                    Kind::ConYard | Kind::Factory | Kind::Refinery | Kind::Power | Kind::Lab
                ) || TECH.contains(&b.code)
            })
            .take(48)
            .map(|b| b.pos),
    );
    sites.extend(
        t.w.units
            .iter()
            .filter(|u| t.book.has_role(u.code, UnitRole::Miner))
            .take(16)
            .map(|u| u.pos),
    );
    sites
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sortie {
    Raid,
    Pressure,
    Pursuit,
}

/// An armed harvester is part of the duel, not its own escort. Even a
/// winning duel is a bad trade if a lone tank cannot disengage.
fn wins_duel(m: &Member, enemy: Target) -> bool {
    let back = enemy.stats.hit(&m.s);
    back.damage <= 0
        || back.range <= m.s.hit(&enemy.stats).range
            && enemy.stats.speed < m.s.speed
            && crate::valuation::output(enemy.stats, &m.s) * i64::from(enemy.stats.hp(enemy.object))
                < crate::valuation::output(m.s, &enemy.stats) * i64::from(m.s.hp(m.u))
}

fn can_press(t: &Turn, m: &Member, enemy: Target, goal: Cell) -> bool {
    wins_duel(m, enemy) && press_route(t, m, enemy, goal, 0, 0)
}

fn press_route(t: &Turn, m: &Member, enemy: Target, goal: Cell, ready: i32, exit: i32) -> bool {
    let op = &t.intel.directive.operation;
    let from = m.u.pos;
    let hit = m.s.hit(&enemy.stats);
    if hit.suicide
        || hit.range < SCALE
        || hit.min > 0
        || !op.connected(from, goal)
        || !op.connected(goal, t.w.home)
        || t.intel.knowledge.avoid(goal, from)
        || t.intel.knowledge.avoid(goal, t.w.home)
        || m.s.speed <= enemy.stats.speed && point(from).distance(point(goal)) > hit.range
    {
        return false;
    }
    t.pressure_path(from, m.s, goal, enemy, ready, exit)
}

// Select by time to inflict useful damage, then preserve an assignment if
// the current front is still close. Never commit a unit unable to hit the target.
fn send(
    t: &Turn,
    members: &[Member],
    orders: &mut BTreeMap<Actor, Assignment>,
    sortie: Sortie,
    enemy: Target,
    budget: usize,
    commander: &Commander,
) -> bool {
    let previous = &commander.routes;
    let track = t.intel.knowledge.current_track(enemy, t.w.frame);
    let worker = sortie == Sortie::Pressure && enemy.miner;
    // A damaged worker requests one gun. Only the last confirmed pair
    // may finish it, and only after every solo approach was ruled out.
    let count = if worker && enemy.stats.hp(enemy.object) <= pressure::REMAINDER {
        budget.min(1)
    } else {
        budget
    };
    let default_goal = track
        .filter(|_| !worker)
        .map_or(enemy.center(), |c| short_lead(t, enemy, c));
    let role = Role::Raid;
    let mut available = members
        .iter()
        .filter_map(|m| {
            if orders.contains_key(&m.id) || m.s.speed <= 0 {
                return None;
            }
            let hit = m.s.hit(&enemy.stats);
            if hit.damage <= 0 || hit.reload <= 0 {
                return None;
            }
            let goal = if worker && let Some(c) = track {
                let gap = (point(m.u.pos).distance(point(enemy.center())) - hit.range).max(0);
                let eta = (gap + m.s.speed - 1) / m.s.speed;
                intercept_worker(t, enemy, c, eta as u32)
            } else {
                default_goal
            };
            if t.intel.knowledge.avoid(m.u.pos, goal) {
                return None;
            }
            let dist = point(m.u.pos).distance(point(goal));
            let eta = (dist - hit.range).max(0) / m.s.speed.max(1);
            // A cleared seat has no departure deadline or main column.
            if sortie != Sortie::Pursuit && (eta > 360 || sortie == Sortie::Raid && !m.core()) {
                return None;
            }
            let shots = i64::from(hit.burst.max(1));
            let cycle = i64::from(hit.reload.max(1)) + (shots - 1) * 4;
            let hp = i64::from(enemy.stats.hp(enemy.object).max(1));
            let volley = i64::from(hit.damage) * shots;
            let kill = (hp * cycle / volley.max(1)).clamp(0, 600);
            if sortie == Sortie::Pressure && !enemy.miner && i64::from(eta) + kill > 360 {
                return None;
            }
            let bonus = ((600 - kill) * 120 / 600) as i32;
            let old = previous
                .get(&m.id)
                .is_some_and(|r| r.mission.role == role && r.mission.goal.d(goal) <= 36);
            let score =
                eta - bonus - i32::from(old) * 48 + i32::from(m.u.hp.is_some_and(|p| p < 45)) * 75;
            Some((score, m, goal))
        })
        .collect::<Vec<_>>();
    available.sort_unstable_by_key(|(score, m, _)| (*score, m.id));
    // Check at most eight ranked approaches at each of four sites. Use
    // the same 32-check budget as the short-range opportunity search.
    let checks = if sortie == Sortie::Pressure { 8 } else { count };
    let ranked = &available[..checks.min(available.len())];
    let mut assign = |id, goal, column| {
        orders.insert(
            id,
            Assignment {
                focus: Some(enemy.center()),
                ..Assignment::new(role, goal, column, 0)
            },
        );
    };
    let mut sent = false;
    for (column, (_, m, goal)) in ranked
        .iter()
        .copied()
        .filter(|(_, m, goal)| sortie != Sortie::Pressure || can_press(t, m, enemy, *goal))
        .take(count)
        .enumerate()
    {
        assign(m.id, goal, column);
        sent = true;
    }
    if !sent
        && worker
        && budget == 2
        && let Some(pair) = pressure::pair(t, enemy, ranked, commander.pressure.as_ref())
    {
        for (column, (id, goal)) in pair.into_iter().enumerate() {
            assign(id, goal, column);
        }
        sent = true;
    }
    sent
}
fn nearby_value(t: &Turn, at: Cell) -> (i32, usize) {
    let mut defense = 0;
    let mut escorts = 0;
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.danger > 0)
        .take(128)
    {
        let r = (e.stats.primary.range.max(e.stats.secondary.range) / SCALE + 2).clamp(6, 16);
        if at.d(e.center()) > r * r {
            continue;
        }
        let health = e.object.hp.unwrap_or(100).clamp(20, 100);
        let strength = crate::valuation::strength(e.stats, health).clamp(150, 6500);
        defense += strength + if e.stats.building { 500 } else { 0 };
        escorts += 1;
    }
    (defense, escorts)
}

fn swipes<'w, 'a>(
    t: &'w Turn<'_, 'a>,
    objective: Cell,
    sortie: Sortie,
) -> impl Iterator<Item = &'w Target<'a>> {
    let cleanup = sortie == Sortie::Pursuit;
    let mut choices = t
        .intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && (cleanup
                    || (sortie == Sortie::Pressure || e.center().d(objective) > 100)
                        && e.center().d(t.w.home) > 144)
                && !e.stats.air
                && !e.stats.naval
                && match sortie {
                    Sortie::Pressure => {
                        e.miner && e.acceptable_blast() || e.denial_value(t.book) > 0
                    }
                    Sortie::Pursuit => true,
                    Sortie::Raid => {
                        (e.stats.building || e.object.category == "vehicle" || e.miner)
                            && (!e.miner || !t.policy.knobs.on("campaign-pressure"))
                    }
                }
        })
        .take(64)
        .filter_map(|e| {
            let p = e.center();
            // The worker duel and actual relief along the approach are
            // checked for the selected chassis, including hidden guards.
            let (strength, count) = if sortie == Sortie::Pressure {
                (0, 0)
            } else {
                nearby_value(t, p)
            };
            if count > 1 || strength > 2000 || t.intel.knowledge.avoid(t.w.home, p) {
                return None;
            }
            let payoff = if e.miner || sortie == Sortie::Pressure {
                4200
            } else if t.book.kind(e.object.code) == Kind::Oil
                || t.book.kind(e.object.code) == Kind::Refinery
            {
                3900
            } else if e.stats.building {
                1900
            } else {
                1200
            };
            // The force clearing a seat is already deployed. Its travel
            // estimate is relative to the objective, not the distant yard.
            let from = if cleanup { objective } else { t.w.home };
            let weight =
                payoff + e.priority().min(5200) / 2 - strength / 2 - p.d(from).isqrt() * 20;
            (cleanup || weight > 0).then_some((weight, e))
        })
        .collect::<Vec<_>>();
    choices.sort_by_key(|(v, e)| (*v, Reverse(e.center())));
    choices.into_iter().rev().map(|a| a.1)
}

fn slot(t: &Turn, o: Assignment) -> Cell {
    if let Some(p) = o.station {
        return p;
    }
    let p = o.goal;
    if !t.policy.knobs.on("formation")
        || o.column == 0
        || matches!(o.role, Role::Scout | Role::Sweep)
    {
        return p;
    }
    let home = t.w.home;
    let offset = ((o.column / 5) % 4) as i32;
    let dx = (p.0 - home.0).signum();
    let dy = (p.1 - home.1).signum();
    let row = Cell(p.0 - offset * dx, p.1 - offset * dy);
    let q = t.map.slot(home, row, o.column);
    if t.map.atlas.inside(q) && t.map.walk(q) && !t.w.bases.iter().any(|b| b.pos.d(q) < 4) {
        q
    } else {
        p
    }
}
// The progress clock and the next move must agree on arrival. A unit
// two cells away from an explicit station still has work to do.
fn arrived(t: &Turn, u: Object, target: Cell, job: Assignment) -> bool {
    let d = u.pos.d(target);
    if job.station.is_none() {
        return d <= 4;
    }
    d == 0
        || d == 1
            && (u.category != "vehicle"
                || !t.map.has_terrain()
                || t.book.profile(u).amphibious
                || crate::navigation::track_toll(t.map, u.pos, target).is_some())
}
fn priority_of_role(role: Role) -> u8 {
    match role {
        Role::Intercept => 166,
        Role::Withdraw => 160,
        Role::Scout => 127,
        Role::Raid => 124,
        Role::Advance => 115,
        Role::Sweep => 110,
        Role::Cover | Role::Rally => 103,
        Role::Patrol => 118,
        Role::Blockade => 121,
    }
}

impl Commander {
    pub fn groups(&self) -> Value {
        self.roster.report()
    }
    pub fn assigned(&self, id: Actor) -> bool {
        self.stable.contains_key(&id)
    }
    fn progress(&mut self, t: &Turn, a: &mut Activity) {
        let now = t.w.frame;
        self.retry.retain(|_, until| *until > now);
        self.routes.retain(|&id, r| {
            let Some(u) = t.ids.get(id) else {
                return false;
            };
            // The mission can survive an interchangeable group slot, but
            // the old individual's command may not suppress today's march.
            if a.occupied.contains(&id) || t.ids.slot_only(id) {
                return false;
            }
            let d = u.pos.d(r.mission.station.unwrap_or(r.mission.goal));
            if d < r.closest || arrived(t, u, slot(t, r.mission), r.mission) {
                r.progress = now;
                r.closest = d;
            }
            let exploration = matches!(r.mission.role, Role::Scout | Role::Sweep);
            if exploration && (d <= 4 || t.map.visible(r.mission.goal)) {
                // A goal at the edge of the sight says nothing about its far side.
                if r.mission.role == Role::Scout && d <= 16 {
                    self.vain.push(r.mission.goal);
                }
                a.events.push("front_survey_reached");
                self.retry.insert(r.mission.goal, now.saturating_add(384));
                return false;
            }
            if now.saturating_sub(r.progress) >= 192 {
                if exploration {
                    if r.mission.role == Role::Scout {
                        self.vain.push(r.mission.goal);
                    }
                    self.retry.insert(r.mission.goal, now.saturating_add(768));
                    self.next_survey = now;
                }
                a.events.push("front_stalled");
                return false;
            }
            true
        });
    }

    fn survey(&mut self, t: &Turn) {
        let g = t.map;
        let w = t.w;
        self.surveys.retain(|&p| {
            !self.retry.contains_key(&p)
                && !g.visible(p)
                && g.age(p, w.frame).is_none_or(|dt| dt > 448)
        });
        if self.next_survey > w.frame
            && (self.surveys.len() >= 3 || self.next_survey - w.frame > 160)
        {
            return;
        }
        self.next_survey = w.frame.saturating_add(224);
        let mut points = Vec::new();
        let mut offer = |p: Cell, base: i32| {
            if !g.surveyable(p)
                || g.visible(p)
                || self.retry.contains_key(&p)
                || !g.walk(p) && g.has_terrain()
                || p.d(w.home) < 64
                || t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
            {
                return;
            }
            let age = g.age(p, w.frame);
            if age.is_some_and(|x| x < 448) {
                return;
            }
            let priority =
                base + age.map_or(3900, |dt| dt.min(3000) as i32) - p.d(w.home).isqrt() * 10;
            points.push((Reverse(priority), p));
        };
        for p in g.atlas.starts.iter().chain(&g.atlas.objectives).take(96) {
            offer(*p, 2400);
        }
        if let Some(approach) = t.intel.knowledge.provenance.scout {
            offer(approach, 5400);
        }
        for (_, p) in g.atlas.sites.iter().take(128) {
            offer(*p, 1850);
        }
        for f in g.atlas.fields.iter().take(128) {
            offer(f.pos, 1400);
        }
        for c in t
            .intel
            .knowledge
            .contacts
            .iter()
            .filter(|c| c.fixed)
            .take(64)
        {
            offer(c.cell, 3300);
        }
        if let Some(dest) = t.intel.directive.objective {
            offer(dest, 1200)
        }
        // Explore past the visible frontier. A static snapshot may suggest
        // geometry but never whether a cell is occupied.
        for &p in g
            .front
            .iter()
            .step_by((g.front.len() / 128).max(1))
            .take(128)
        {
            // The unexplored side can face home after two scouts pass a gap.
            // Cast a short ray into it, stopping before the map's hidden rim.
            for (dx, dy) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
                let q = (1..=4)
                    .map(|n| Cell(p.0 + n * dx, p.1 + n * dy))
                    .take_while(|&q| {
                        !g.has_observed_terrain(q)
                            && g.surveyable(q)
                            && (!g.has_terrain() || g.walk(q))
                    })
                    .last();
                if let Some(q) = q {
                    offer(q, 900 + g.blank(q, 3) as i32 * 10);
                }
            }
        }
        if g.has_terrain() {
            let shift = ((w.frame / 640) % 5) as i32;
            for x in (3 + shift..512).step_by(10) {
                for y in (6 - shift..512).step_by(10) {
                    let p = Cell(x, y);
                    if g.walk(p) {
                        offer(p, 380);
                    }
                }
            }
        }
        points.sort_unstable();
        for (_, p) in points {
            if self.surveys.len() >= 8 {
                break;
            }
            if self.surveys.iter().all(|q| p.d(*q) >= 144) {
                self.surveys.push(p);
            }
        }
    }

    fn cleared(&self, t: &Turn, objective: Cell, alert: bool) -> bool {
        !alert
            && self
                .last_contact
                .is_some_and(|at| t.w.frame.saturating_sub(at) > 448)
            && t.intel.directive.operation.target_owner().is_none()
            && t.map.visible(objective)
    }

    fn mission(
        &mut self,
        t: &Turn,
        a: &mut Activity,
        troops: &[Member],
        objective: Cell,
        hubs: &[response::Hub],
    ) {
        let w = t.w;
        let d = &t.intel.directive;
        let free = troops
            .iter()
            .copied()
            .filter(|m| !a.assignments.contains_key(&m.id))
            .collect::<Vec<_>>();
        let home = defense_line(t, objective);
        // Losing the yard can end construction without ending production.
        // A funded factory still has time to reinforce and rebuild the army.
        let last_force = d.phase == Phase::Finish
            && (w.count_codes(t.book.codes_of_kind(Kind::Factory)) == 0
                || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) == 0
                    && w.count_codes(t.book.codes_of_role(UnitRole::Miner)) == 0
                    && w.cash.is_some_and(|x| x < d.operation.unit_price()));
        // A fallback location still carries a muster requirement even after
        // the enemy base is gone. Let the existing columns search for survivors.
        let alert = a.rear_alarm.is_some() || self.stats.threats > 0;
        let cleared = self.cleared(t, objective, alert);
        if d.operation.required > 0 && !last_force && !d.trade.active() && !cleared {
            self.expedition(t, a, free, hubs, home);
            return;
        }
        self.deploy_columns(t, a, free, objective, hubs, home);
    }

    fn posts(
        &mut self,
        t: &Turn,
        a: &Activity,
        objective: Cell,
        home: Cell,
        hubs: &[response::Hub],
        fronts: usize,
    ) -> Vec<(Cell, Cell)> {
        let mut result = Vec::new();
        let now = t.w.frame;
        for i in 0..fronts {
            let lane = self.network.lanes.get(i);
            let local = lane.map_or(home, |l| l.home_edge(13));
            let root = self.origins.main.unwrap_or(home);
            let fallback = Cell(
                (objective.0 * 2 + root.0) / 3,
                (objective.1 * 2 + root.1) / 3,
            );
            let shift = (((now / 280 + i as u32) % 3) * 3) as i32;
            let mut post = lane.map_or(fallback, |l| l.outside(objective, 15 + shift));
            let development = &t.intel.directive.development;
            if i == 0
                && development.goal == Some(buro_strategy::outlook::Goal::Contain)
                && let Some(p) = development.post
                && p.d(objective) > 169
                && p.d(home) > 144
                && !t.intel.knowledge.avoid(post, p)
            {
                post = p;
            } else if let Some(p) = a.outlook.blockade
                && !t.map.visible(p)
                && p.d(post) <= 196
                && p.d(objective) > 169
                && !t.intel.knowledge.avoid(post, p)
            {
                post = p;
            }
            for r in [18, 21, 25] {
                if nearby_value(t, post).0 <= 1200
                    && !t.intel.knowledge.hazards.iter().any(|h| h.contains(post))
                {
                    break;
                }
                post = lane.map_or(local, |l| l.outside(objective, r));
            }
            let corridor = if hubs.len() > 1 {
                let second = hubs[1 + (i % (hubs.len() - 1))].pos;
                let from = hubs[0].pos;
                let gap = (from.d(second).isqrt() / 3).clamp(3, 14);
                Cell(
                    second.0 + (from.0 - second.0).signum() * gap,
                    second.1 + (from.1 - second.1).signum() * gap,
                )
            } else {
                a.expansion
                    .or(a.outlook.support)
                    .or(a.outlook.frontier)
                    .filter(|p| p.d(t.w.home) < 1024 && p.d(t.w.home) > 121)
                    .unwrap_or(local)
            };
            let old = self.patrol.entry(i).or_insert((local, now));
            let urgent = a
                .rear_alarm
                .or(a.bridgehead)
                .filter(|p| p.d(t.w.home) <= 3600);
            if let Some(at) = urgent {
                *old = (at, now)
            } else if now.saturating_sub(old.1) >= 400 {
                let end = if old.0.d(corridor) > 25 {
                    corridor
                } else {
                    local
                };
                *old = (
                    if t.map.atlas.inside(end) && (t.map.walk(end) || !t.map.has_terrain()) {
                        end
                    } else {
                        home
                    },
                    now,
                )
            }
            result.push((post, old.0));
        }
        result
    }
    /// Every task of a match takes its number and its claims from one desk.
    pub fn share(&mut self, desk: &std::rc::Rc<std::cell::RefCell<buro_tasks::Desk>>) {
        if !std::rc::Rc::ptr_eq(desk, &self.custody.desk) {
            self.custody.desk = std::rc::Rc::clone(desk);
        }
    }

    pub fn plan(&mut self, t: &Turn, a: &mut Activity) {
        if self.last_frame.is_some_and(|at| t.w.frame < at) {
            // Release routes, strikes and leases as one generation. Keep
            // the task desk shared with the caller for this observation.
            let desk = self.custody.desk.clone();
            *self = Self::default();
            self.share(&desk);
        }
        self.last_frame = Some(t.w.frame);
        self.leash.clear();
        let w = t.w;
        self.stats = StatsReport::default();
        self.next.clear();
        self.progress(t, a);
        let d = &t.intel.directive;
        let base = d.home.unwrap_or(w.home);
        let anchor = t
            .intel
            .knowledge
            .primary()
            .and_then(|p| p.capital)
            .or(t.map.atlas.opposite)
            .or(d.objective)
            .unwrap_or(w.rally);
        let goal = d.operation.goal.or(d.objective).unwrap_or(anchor);
        let objective = if goal.d(base) < 144 && anchor.d(base) > 256 {
            anchor
        } else {
            goal
        };
        self.stats.objective = Some(objective);
        let field = t
            .intel
            .knowledge
            .primary()
            .map_or(0, |p| p.field.clamp(0, 200000) as i32);
        self.peak = field.max(self.peak * 997 / 1000);
        if t.intel
            .targets
            .iter()
            .any(|e| e.enemy && building(e.object))
        {
            self.last_contact = Some(w.frame)
        }
        let members = Member::ground(t, a);
        let (drones, mut members): (Vec<_>, Vec<_>) =
            members.partition(|m| m.u.code == knowledge::DRONE_CODE);
        // 开启 lanes 时始终刷新起点，仅有地面成员或侦察单位时才规划网络。
        let origin = t
            .policy
            .knobs
            .on("lanes")
            .then(|| self.origins.refresh(t, anchor));
        if let Some(origin) = origin.filter(|_| !members.is_empty() || !drones.is_empty()) {
            let rim = crate::navigation::corridors::Perimeter::observe(t, anchor);
            self.stats.replanned = if t.policy.knobs.on("live-lanes") {
                self.network.refresh(t.map, origin, anchor, w.frame, rim)
            } else {
                self.network.update(t.map, origin, anchor, w.frame, rim)
            };
            if self.stats.replanned {
                self.waves.clear();
                self.patrol.clear();
                self.chokes.clear();
                self.stable.retain(|_, r| r.1 >= expedition::ESCORT);
            }
        }
        self.stats.lanes = self.network.lanes.len();
        let air_scouts = Member::air_scouts(t, a).collect::<Vec<_>>();
        self.hold(t, a, &mut members);
        self.guard_field(t, a, &mut members);
        let sheltered = self.shelter(t, a, &mut members);

        self.stats.seat = t.map.atlas.opposite.map(|p| (p, t.map.atlas.leads.len()));
        let rush = d.operation.rush_defense;
        let home = rush
            .map(alarm::Home::Mobilize)
            .or_else(|| self.alarm(t, a, &members));
        let defense = home.as_ref().and_then(alarm::Home::defense);
        // Soldiers who would march into a radiation field guard the yard.
        let (parked, rest) = members
            .into_iter()
            .partition::<Vec<_>, _>(|m| eruption::deterred(t, m.u.code));
        members = rest;
        for (i, m) in parked.iter().enumerate() {
            a.assignments
                .entry(m.id)
                .or_insert_with(|| Assignment::new(Role::Cover, w.home, i, 0));
        }
        let mut returning = Vec::new();
        if defense.is_none() && d.operation.required > 0 {
            // Settle the previous disengagement before reserving patrols,
            // escorts, and responders. Overwriting their orders *after*
            // the strength gate would leave the attack underfunded.
            self.retreat.apply(t, &members, a, &self.hard_trade);
            members.retain(|m| {
                if self.retreat.reserved(m.id) {
                    returning.push(*m);
                    false
                } else {
                    true
                }
            });
        }
        // One pool. Safety and retreats preempt, then committed escorts,
        // before optional columns, scouts, patrols or the main expedition.
        let closed = if let Some(def) = defense {
            self.second.cancel(a);
            self.stats.objective = Some(def.anchor);
            Vec::new()
        } else {
            self.glance(t, a, &mut members);
            self.reserve_field(t, a, &mut members);
            let closed = self.close_ranks(t, a, &mut members);
            self.flank(t, a, &mut members);
            // Opening waves have a separate task, but a strategic recall
            // or a closed ground route cancels it just like a main march.
            if d.permits_detachments() {
                self.wave(t, a, &mut members);
            } else if self.wave == wave::Wave::March {
                self.wave = wave::Wave::Over;
                a.events.push("first_wave_over");
            }
            closed
        };
        self.survey(t);
        let hubs = response::districts(t, a);
        self.stats.hubs = hubs.iter().map(|h| (h.pos, h.value, h.support)).collect();
        self.stats.threats = self.roster.reserve(t, &members, a, home);
        // A base trade only commits the force already near the selected
        // objective. Home defenders and urgent local tasks retain ownership.
        if defense.is_none()
            && d.trade.active()
            && let Some(p) = d.trade.goal
        {
            let mut next = 0;
            for m in &members {
                if !d.trade.force.contains(&m.id) || a.assignments.contains_key(&m.id) {
                    continue;
                }
                let mut attack = Assignment::new(Role::Advance, p, next, 0);
                attack.focus = Some(p);
                a.assignments.insert(m.id, attack);
                next += 1;
            }
            if next > 0 {
                a.events.push("base_trade_committed");
            }
        }
        if defense.is_none() {
            reinforcements::deploy(t, &members, a);
        }
        let regular = members.len();
        members.extend(drones);
        members.extend(air_scouts);
        self.scout(t, &members, a);
        // Unleased drones and air scouts never count as line armor.
        members.truncate(regular);
        if defense.is_none() {
            self.mission(t, a, &members, objective, &hubs);
            self.divide(t, a, &members, &hubs);
        }
        if d.operation.engaged && self.first_contact.is_none() {
            self.first_contact = Some((w.frame, self.stats.spread, self.stats.in_reach));
            self.first_contact_power = Some((self.stats.strength, self.stats.resistance));
        }
        if t.policy.knobs.on("squads") {
            self.roster.plan(t, &members, a);
        }
        if let Some(def) = rush {
            self.rush_formation(t, a, &members, def);
        }
        if defense.is_none() && d.operation.required == 0 {
            self.retreat.apply(t, &members, a, &self.hard_trade);
        } else if !returning.is_empty() {
            members.extend(returning);
            members.sort_unstable_by_key(|m| m.id);
        }
        a.assignments.extend(sheltered);
        if d.operation.required > 0 {
            self.stats.advance = a.assignments.values().any(|o| o.role == Role::Advance);
        }
        members.extend(closed);
        members.sort_unstable_by_key(|m| m.id);
        let front = self.ranks.front().map(|f| f.0);
        if defense.is_none() {
            line::assign(t, &members, a, &mut self.standoff, front);
        }
        members.extend(parked);
        members.sort_unstable_by_key(|m| m.id);
        formation::place(
            self,
            t,
            &members,
            &mut a.assignments,
            defense.map_or(anchor, |d| d.toward),
        );
        self.finish_plan(t, a);
    }
    fn rush_formation(
        &mut self,
        t: &Turn,
        a: &mut Activity,
        members: &[Member],
        def: crate::operations::RushDefense,
    ) {
        a.events.push("rush_defense");
        let Some(mass) = mass::plan(t, members, def) else {
            return;
        };
        self.leash = mass.beyond;
        for (id, p) in mass.stations {
            if let Some(order) = a.assignments.get_mut(&id)
                && order.role == Role::Intercept
            {
                order.group = None;
                order.goal = p;
                order.station = Some(p);
                order.focus = mass.charge.or(def.focus);
            }
        }
        if mass.charge.is_some() {
            a.events.push("rush_charge");
        }
    }
    fn finish_plan(&mut self, t: &Turn, a: &Activity) {
        self.enlist(t, a);
        let w = t.w;
        self.stable.retain(|id, _| t.ids.get(*id).is_some());
        self.paced
            .retain(|id, (at, _)| t.ids.get(*id).is_some() && w.frame.saturating_sub(*at) <= 96);
        self.hard_trade = a
            .assignments
            .iter()
            .filter(|(_, o)| o.hard_trade)
            .map(|(&id, _)| id)
            .collect();
        for (&id, &o) in &a.assignments {
            let since = self
                .stable
                .get(&id)
                .filter(|r| r.0 == o.role && r.1 == o.lane)
                .map_or(w.frame, |r| r.3);
            if o.detachment.is_none() {
                self.stable.insert(id, (o.role, o.lane, o.goal, since));
            } else {
                self.stable.remove(&id);
            }
        }
    }
    pub fn march<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &Activity,
        nav: &mut crate::navigation::Navigation,
        out: &mut Plan<'a>,
    ) {
        let w = t.w;
        let ahead = formation::ahead(t, a, &self.routes);
        let mut todo = Vec::new();
        for (&id, &o) in &a.assignments {
            if a.occupied.contains(&id) {
                continue;
            }
            if self.shooting.contains(&id) {
                continue;
            }
            let Some(u) = t.ids.get(id) else { continue };
            if self.glance.duty(id) && o.role == Role::Scout {
                if self.glance.due(w.frame, u.pos) {
                    todo.push((
                        priority_of_role(o.role),
                        0,
                        id,
                        Intent::Route(u, o.goal, false),
                        o,
                    ));
                }
                continue;
            }
            let target = slot(t, o);
            let hold = matches!(
                o.role,
                Role::Cover | Role::Rally | Role::Patrol | Role::Blockade
            );
            let prior = self.routes.get(&id);
            let changed = prior.is_none_or(|r| {
                r.mission.role != o.role
                    || r.mission.lane != o.lane
                    || r.mission.goal.d(o.goal) > 16
                    || r.mission
                        .station
                        .zip(o.station)
                        .is_some_and(|(x, y)| x.d(y) > 9)
            });
            if arrived(t, u, target, o) {
                if hold
                    && changed
                    && u.can("guard")
                    && prior.is_some_and(|r| r.mission.role != o.role)
                {
                    todo.push((95, 0, id, Intent::Stance(u, "guard"), o))
                }
                continue;
            }
            // The terrain router often replaces a long move with one or
            // two cells before a corner. Reissue after actually reaching it.
            let delay = if prior.is_some_and(|r| r.next == Some(u.pos)) {
                16
            } else if o.role == Role::Intercept {
                48
            } else {
                96
            };
            if !changed && prior.is_some_and(|r| w.frame.saturating_sub(r.sent) < delay) {
                continue;
            }
            if ahead.contains(&id) && !a.braced.contains(&id) && formation::safe_to_wait(t, id, u) {
                let column = formation::Column::of(o);
                if self
                    .paced
                    .get(&id)
                    .is_some_and(|&(at, prior)| prior == column && w.frame.saturating_sub(at) < 96)
                {
                    continue;
                }
                if u.can("stop")
                    && prior.is_some_and(|r| formation::Column::of(r.mission) == column)
                {
                    todo.push((150, 0, id, Intent::Stance(u, "stop"), o));
                    continue;
                }
            }
            if self.continuity.continues(id) {
                continue;
            }
            let mut at = if o.role == Role::Withdraw {
                target
            } else {
                t.intel.directive.operation.waypoint(o.lane, u.pos, target)
            };
            if let Some(lane) = self.origins.lane(&self.network, u.pos, o.lane)
                && !self.retreat.active(id)
                && (matches!(o.role, Role::Advance | Role::Blockade | Role::Scout)
                    || o.role == Role::Withdraw && t.intel.directive.operation.required == 0)
            {
                at = lane.leg(u.pos, target);
            }
            if !t.map.atlas.inside(at) {
                continue;
            }
            if !t.map.has_terrain()
                && !t.map.walk(at)
                && !matches!(o.role, Role::Scout | Role::Sweep)
                && let Some(p) = t.map.frontier(u.pos, at)
                && u.pos.d(p) > 4
            {
                at = p;
            }
            let assault = matches!(o.role, Role::Advance | Role::Intercept | Role::Raid)
                && u.can("attack_march");
            let priority = if a.braced.contains(&id) {
                158
            } else {
                priority_of_role(o.role)
            };
            let elapsed = prior.map_or(10000, |r| w.frame.saturating_sub(r.sent).min(10000));
            todo.push((priority, elapsed, id, Intent::Route(u, at, assault), o))
        }
        todo.sort_by_key(|(p, age, id, _, _)| (Reverse(*p), Reverse(*age), *id));
        for (priority, _, id, cmd, o) in todo.into_iter().take(w.limit.saturating_add(8)) {
            // Spend any remaining route budget in the same order as the
            // requests. Store the proposed first leg for the normal receipt.
            let cmd = match (cmd, self.routes.get(&id)) {
                (Intent::Route(u, at, attack), Some(old)) => {
                    let Some(next) = old.resume(t, a, nav, u, o, at) else {
                        continue;
                    };
                    Intent::Route(u, next, attack)
                }
                _ => cmd,
            };
            // A pace stop interrupts an earlier march but grants no route.
            // Only actual route and guard requests may install a new one.
            let expected = match cmd {
                Intent::Route(_, p, attack) => Some(crate::execute::Issued::March(p, attack)),
                Intent::Stance(_, "guard") => Some(crate::execute::Issued::Guard),
                Intent::Stance(_, "stop") => Some(crate::execute::Issued::Stop),
                _ => None,
            };
            if let Some(expected) = expected {
                self.next.insert(id, (o, expected));
            }
            out.push((priority, cmd));
        }
    }
    pub fn submitted(&mut self, t: &Turn, a: &Activity, orders: &crate::execute::Dispatch) {
        use crate::execute::Issued;
        self.trench.submitted(t.w.frame, a, orders);
        self.retreat.submitted(t, a, orders);
        for (&id, &issued) in orders {
            // Whichever skill won the toggle, only a real dispatch starts
            // the animation guard. A rejected proposal can retry next step.
            if issued == Issued::Deploy
                && t.policy.knobs.on("eruption")
                && let Some(u) = t.ids.get(id)
                && u.category == "infantry"
                && t.book.profile(u).deploys_radiation()
            {
                self.toggled.insert(id, t.w.frame);
            }
            if matches!(issued, Issued::Guard | Issued::Stop) {
                self.routes.remove(&id);
                self.launched.remove(&id);
            }
            let Some(&(o, expected)) = self.next.get(&id) else {
                continue;
            };
            if issued != expected || a.authors.get(&id).is_some_and(|name| *name != "fronts") {
                self.routes.remove(&id);
                self.launched.remove(&id);
                continue;
            }
            if issued == Issued::Stop {
                self.paced.insert(id, (t.w.frame, formation::Column::of(o)));
                continue;
            }
            self.paced.remove(&id);
            let Some(u) = t.ids.get(id) else { continue };
            let next = match issued {
                Issued::March(p, _) => Some(p),
                _ => None,
            };
            let distance = u.pos.d(o.station.unwrap_or(o.goal));
            let previous = self.routes.get(&id).filter(|r| {
                r.mission.goal.d(o.goal) <= 9
                    && r.mission.role == o.role
                    && r.mission.lane == o.lane
                    && r.mission.station == o.station
            });
            let progress = previous.map_or(t.w.frame, |r| r.progress);
            let closest = previous.map_or(distance, |r| r.closest.min(distance));
            self.routes.insert(
                id,
                Route {
                    mission: o,
                    next,
                    sent: t.w.frame,
                    progress,
                    closest,
                },
            );
            self.stats.sent += 1;
        }
        self.pressure = pressure::accepted(t, a, orders, &self.routes, self.pressure.take());
        // A short assembly can interrupt a valid march. Keep provenance
        // only for the actual accepted members of this operation. Rallying
        // alone must never start or extend the lease.
        let op = &t.intel.directive.operation;
        if t.policy.knobs.on("column-memory")
            && op.has_column()
            && let Some(goal) = op.goal
        {
            self.launched.retain(|id, (target, at)| {
                op.advancing
                    && t.w.frame > *at
                    && t.w.frame - *at <= 112
                    && target.d(goal) <= 324
                    && t.ids.get(*id).is_some()
                    && !a.breaking.contains(id)
                    && a.assignments
                        .get(id)
                        .is_some_and(|o| o.awaiting_main() || o.main_advance())
            });
            for (&id, route) in &self.routes {
                if route.sent == t.w.frame
                    && route.mission.main_advance()
                    && route.mission.goal.d(goal) <= 324
                    && !a.breaking.contains(&id)
                    && a.assignments.get(&id).is_some_and(Assignment::main_advance)
                {
                    self.launched.insert(id, (goal, t.w.frame));
                }
            }
        } else {
            self.launched.clear();
        }
        // A covering shot replaces the accepted march in the engine. Release
        // the 96-frame deduplication only for the shooters who actually got
        // one, otherwise the whole column may be interrupted by one volley.
        if a.events.contains(&"standoff_cover") {
            for &id in a.breaking_goals.keys() {
                if a.assignments
                    .get(&id)
                    .is_some_and(|o| o.role == Role::Withdraw)
                    && matches!(orders.get(&id), Some(Issued::Fire(_)))
                {
                    self.routes.remove(&id);
                }
            }
        }
        for (&id, o) in &a.assignments {
            *self.stats.groups.entry((o.role, o.lane)).or_default() += 1;
            if t.policy.record_economy
                && let Some(u) = t.ids.get(id)
                && self.stats.sample.len() < 128
            {
                let active = self.routes.get(&id).is_some_and(|r| r.sent == t.w.frame);
                self.stats.sample.push(json!([
                    id.0,
                    u.code,
                    u.pos.0,
                    u.pos.1,
                    u.hp,
                    format!("{:?}", o.role),
                    o.lane,
                    o.goal.0,
                    o.goal.1,
                    o.station.map(|p| [p.0, p.1]),
                    active
                ]));
            }
        }
    }
    pub fn diagnostic(&self, show: bool) -> Value {
        let s = &self.stats;
        let mut v = json!({"groups":s.groups.iter().map(|((r,k),n)|(format!("{r:?}"),k,n)).collect::<Vec<_>>(),
            "wave":s.wave,
            "seat":s.seat.map(|(p, n)| (p.0, p.1, n)),
            "second":s.second,"ways":self.second.ways(),
            "hubs":s.hubs.iter().map(|(p,v,d)|(p.0,p.1,v,d)).collect::<Vec<_>>(),
            "threats":s.threats,"sent":s.sent,"kept":s.kept,"power":s.strength,"resistance":s.resistance,
            "gate":s.gate,"objective":s.objective.map(|p|[p.0,p.1]),"advance":s.advance,
            "concentrated":s.mustering,"fire48":s.in_reach,"spread":s.spread,"lanes":s.lanes});
        if s.replanned || show {
            v["origins"] = self.origins.report();
        }
        if s.replanned {
            v["network"] = self.network.diagnostic();
        }
        v["launchSpread"] = self.first_launch.map_or(Value::Null, |x| x.1.into());
        v["launchInReach"] = self.first_launch.map_or(Value::Null, |x| x.2.into());
        v["contactSpread"] = self.first_contact.map_or(Value::Null, |x| x.1.into());
        v["contactInReach"] = self.first_contact.map_or(Value::Null, |x| x.2.into());
        v["launchAt"] = self.first_launch.map_or(Value::Null, |x| x.0.into());
        v["contactAt"] = self.first_contact.map_or(Value::Null, |x| x.0.into());
        v["launchStrength"] = self.first_launch_power.map_or(Value::Null, |x| x.0.into());
        v["launchResistance"] = self.first_launch_power.map_or(Value::Null, |x| x.1.into());
        v["launchColumns"] = self.first_launch_power.map_or(Value::Null, |x| x.2.into());
        v["contactStrength"] = self.first_contact_power.map_or(Value::Null, |x| x.0.into());
        v["contactResistance"] = self.first_contact_power.map_or(Value::Null, |x| x.1.into());
        if show {
            v["units"] = Value::Array(s.sample.clone());
            v["targeting"] = self.targeting.diagnostic();
            v["columns"]=json!(s.wings.iter().map(|g|json!({"pos":g.center.map(|p|[p.0,p.1]),"value":g.value,"core":g.core,"fit":g.fit,"fire48":g.shots,"eta":g.eta,"joint":g.joint,"advance":g.attack,"ready":g.ready})).collect::<Vec<_>>());
        }
        v
    }
}
impl Assignment {
    pub(crate) fn new(role: Role, goal: Cell, column: usize, lane: usize) -> Self {
        Self {
            detachment: None,
            group: None,
            gather: false,
            rear_step: false,
            role,
            goal,
            focus: None,
            hard_trade: false,
            bypass: false,
            column,
            lane,
            station: None,
        }
    }
    pub(crate) fn main_advance(&self) -> bool {
        self.role == Role::Advance && self.detachment.is_none()
    }
    pub(crate) fn escort(&self) -> bool {
        self.lane == expedition::ESCORT && self.role == Role::Patrol
    }
    pub(crate) fn advancing(self) -> bool {
        !self.gather
            && !self.hard_trade
            && !self.bypass
            && matches!(self.role, Role::Intercept | Role::Advance | Role::Sweep)
    }
    pub(crate) fn combat_post(&self) -> Option<Cell> {
        // A rally slot ceases to be the objective once an intercept is released.
        if self.intercept() && self.focus.is_some() && !self.gather {
            None
        } else {
            self.station
        }
    }
    pub fn intercept(&self) -> bool {
        matches!(self.role, Role::Intercept | Role::Raid)
    }
}
#[derive(Default)]
pub struct StatsReport {
    pub replanned: bool,
    pub threats: usize,
    pub lanes: usize,
    pub sent: usize,
    pub advance: bool,
    kept: [usize; 2],
    mustering: usize,
    in_reach: usize,
    spread: i32,
    strength: i32,
    resistance: i32,
    gate: i32,
    objective: Option<Cell>,
    hubs: Vec<(Cell, i32, i32)>,
    groups: BTreeMap<(Role, usize), usize>,
    sample: Vec<Value>,
    wings: Vec<wings::Force>,
    /// Soldiers in the body, own and hostile strength at the wave.
    wave: Option<(usize, i64, i64)>,
    /// Best guess of the rival's seat and the number of open hypotheses.
    seat: Option<(Cell, usize)>,
    /// Kept at home, ready to leave, odds and survivors of a second line.
    second: Option<(usize, usize, u32, i64)>,
}
pub(crate) use scouting::{ScoutBid, hunting, request};
