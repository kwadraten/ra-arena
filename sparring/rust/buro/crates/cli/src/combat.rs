//! Construct a bounded fight from this decision's actual candidates.
//! Every planned action maps back into this view. The predictor never manufactures a right.
use crate::{
    economy::*,
    execute::{Intent, Plan},
    geography::Geography,
    options::{Policy, Style},
    params::P,
    rules::{Book, Effect, Kind, Role as UnitRole, Stats},
    strategic::*,
    tracking::Frame,
    world::*,
};
use buro_search::{Act, Battle, Body, Hit, MAX_ACTORS, Menu, SCALE, search};
use buro_tasks::Actor;
mod disengage;
mod fire;
mod fortress;
mod miners;
mod opportunity;
mod pursuit;
mod refraction;
pub(crate) mod screening;
mod siege;
mod tactical;
mod volley;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};
pub(crate) use volley::cycle as volley_cycle;

pub struct Turn<'w, 'a> {
    pub w: &'w World<'a>,
    pub map: &'w Geography,
    pub book: &'w Book,
    pub intel: &'w Intel<'a>,
    pub ids: &'w Frame<'a>,
    pub policy: Policy,
}

impl Turn<'_, '_> {
    /// Cell-centre observations omit subcell offsets and movement in flight.
    /// For a short, small-radius impact leave two cells around the target
    /// clear of friendly and neutral objects, including foundation edges.
    fn isolated(&self, host: Object) -> bool {
        let w = self.w;
        w.view["allies"].as_array().is_some_and(Vec::is_empty)
            && w.units
                .iter()
                .all(|u| u.id == host.id || u.pos.d(host.pos) > 4)
            && w.bases
                .iter()
                .chain(w.targets.values().filter(|v| !w.enemy(v.id)))
                .all(|&obj| {
                    let nearest = crate::ballistics::edge(
                        obj.pos,
                        self.book.profile(obj).footprint,
                        host.pos,
                    );
                    nearest.d(host.pos) > 4
                })
    }

    /// One geometry check per target, shared by pre-contact fire and the
    /// last-resort shot. No check is needed for a point hit.
    pub(crate) fn impact_filter(&self, target: Object) -> impl FnMut(crate::rules::Slot) -> bool {
        let mut clear = None;
        move |gun| {
            !gun.sonic
                && gun.rad_level == 0
                && gun.radius <= SCALE / 2
                && (gun.radius == 0 || *clear.get_or_insert_with(|| self.isolated(target)))
        }
    }
    /// A drone cannot follow a miner across the water. A shot from
    /// the bank needs a current offer and a weapon that reaches it.
    /// The specialist and ordinary fire control share this limit.
    pub(crate) fn drone_reaches(&self, u: Object, target: Object) -> bool {
        if self.policy.mode != crate::options::MatchMode::NavalWar
            || self.map.land_reachable(u.pos) && self.map.land_reachable(target.pos)
            || self.map.walk(u.pos)
                && self.map.walk(target.pos)
                && self.intel.directive.operation.land_link(u.pos, target.pos) == Some(true)
        {
            return true;
        }
        let close = self
            .book
            .profile(u)
            .selected(&self.book.profile(target))
            .is_some_and(|jump| {
                (jump.min..=jump.range).contains(&point(u.pos).distance(point(target.pos)))
            });
        (close || u.pursues(target.id) && u.raw["targetInRange"] == true)
            && self.w.actions(u).any(|a| {
                matches!(text(a, "kind"), "attack" | "force_attack") && a["target"] == target.id
            })
    }
}

/// A delivered flight order may span several decisions. A ready camera
/// only competes for a destination on this decision.
pub(crate) enum Camera {
    Pending { center: Cell, radius: i32 },
    Candidate { radius: i32, gap: Option<Cell> },
}

#[derive(Default)]
pub struct Activity {
    /// Own fields are screened per unit. An ambush can also hit an immune miner.
    pub(crate) radiation: Vec<crate::memory::Hazard>,
    pub(crate) cameras: Vec<Camera>,
    pub transit: BTreeMap<Actor, Cell>,
    pub braced: BTreeSet<Actor>,
    pub race: Option<crate::investment::RaceOrders>,
    /// The yard on wheels, and how soon it is shot at if its guards will lose.
    pub haul: Option<crate::investment::Haul>,
    /// A yard that has just landed and still waits for its first gun.
    pub landing: Option<Cell>,
    pub peril: Option<i32>,
    /// One opening budget per observation, shared by every consumer.
    pub wave: std::cell::OnceCell<Option<WaveGoal>>,
    /// Shared by procurement, queue management and the crew crossing the water.
    pub(crate) assessment: Assessment,
    /// Regroup coordinates requested by the local controller for current squads.
    pub breaks: BTreeMap<u32, Cell>,
    pub breaking: BTreeSet<Actor>,
    /// One goal for every actor instructed to leave, even if a preempting
    /// emergency order or the per-turn command limit deferred its move.
    pub breaking_goals: BTreeMap<Actor, Cell>,
    /// A guard may give ground only on the accepted first leg. None means
    /// that this turn's local controller had no safe move for the actor.
    pub(crate) guard_steps: BTreeMap<Actor, Option<Cell>>,
    /// (protected post, currently visible threat) on a contested line.
    pub site_defense: BTreeMap<Actor, (Cell, Cell)>,
    pub paths: Vec<crate::evasion::Motion>,
    pub psychic: BTreeMap<Actor, String>,
    pub drops: crate::provenance::DropStatus,
    pub extension: crate::extension::Extension,
    pub zones: crate::zones::Advice,
    pub colony: crate::colony::Advice,
    /// Only this decision's high-priority, in-range fire. Never confirms damage.
    pub static_damage: BTreeMap<String, i32>,
    pub static_cells: BTreeSet<Cell>,
    pub assignments: BTreeMap<Actor, crate::fronts::Assignment>,
    /// Whose proposal each unit carries out. Known once the orders are settled.
    pub authors: BTreeMap<Actor, &'static str>,
    pub bridgehead: Option<Cell>,
    pub outlook: crate::macro_budget::Outlook,
    pub screen: crate::intercept::Screen,
    pub expansion: Option<Cell>,
    pub rear_alarm: Option<Cell>,
    pub raid_rest: bool,
    /// Uncontested long legs which should use the engine's full route search.
    pub direct_legs: BTreeMap<Actor, Cell>,
    pub air_targets: BTreeMap<String, i32>,
    pub travel: Option<serde_json::Value>,
    pub procurement: Option<serde_json::Value>,
    pub layout: Option<serde_json::Value>,
    pub(crate) reserve: crate::takeover::Reserve,
    pub retiring: BTreeSet<Cell>,
    pub forward: Option<Cell>,
    pub assault_sites: BTreeSet<Cell>,
    /// Confirmed disembarkations for the existing capture planner.
    pub(crate) raid_entries: Vec<(Actor, Cell)>,
    pub(crate) spy_entry: Option<(Actor, Cell)>,
    pub occupied: BTreeSet<Actor>,
    /// Units on a raid. They go into his guns on purpose.
    pub daring: BTreeSet<Actor>,
    pub deploying: crate::construction::Deployments,
    pub riders: BTreeMap<Actor, String>,
    /// Confirmed passengers that fight from an armoured chassis. Their
    /// weapons must not prevent the carrier following a combat route.
    pub(crate) mounted: BTreeSet<Actor>,
    pub positions: BTreeMap<Cell, Stats>,
    pub events: Vec<&'static str>,
    pub opportunities: usize,
    pub interrupted: usize,
    pub verified: usize,
}
impl Activity {
    pub(crate) fn passenger_duty(&self, id: Actor) -> bool {
        self.riders.contains_key(&id) && !self.mounted.contains(&id)
    }
    /// Selection, departure and combat must agree on the weapon of a
    /// confirmed gunner. Unknown passengers give no speculative bonus.
    pub(crate) fn unit_profile(&self, t: &Turn, id: Actor, u: Object) -> Stats {
        t.book.get(
            u.code,
            u.category,
            num(u.raw, "veterancy").unwrap_or(0),
            self.riders.get(&id).map(String::as_str),
        )
    }
}

#[derive(Default)]
pub struct Report {
    pub forecast: tactical::Trace,
    strikes: Vec<disengage::Pending>,
    windows: opportunity::Pending,
    pub volleys: Vec<serde_json::Value>,
    pub breach: Vec<serde_json::Value>,
    crossings: BTreeMap<Actor, (String, Pass)>,
    attacks: BTreeMap<Actor, (Hit, Option<String>)>,
    supporting: BTreeMap<Actor, (String, tactical::Support)>,
    stepping: BTreeMap<Actor, Step>,
    pub kites: Vec<serde_json::Value>,
    pub kite_orders: usize,
    pub nodes: usize,
    pub expanded: usize,
    pub free: usize,
    pub changed: usize,
    pub responses: usize,
    pub selected: usize,
    pub fallback: usize,
    pub gain: i64,
    pub scene: usize,
    pub scenes: usize,
    pub claims: Vec<Actor>,
    pub actions: Vec<String>,
    pub reason: Option<&'static str>,
}
impl Report {
    fn bind_pass(&mut self, t: &Turn, id: Actor, from: Cell, x: Target, cmd: Intent) -> bool {
        let Some(key) = crate::execute::resolve(t.w, vec![(0, cmd)]).pop() else {
            return false;
        };
        self.crossings.insert(
            id,
            (
                key,
                Pass {
                    overlap: None,
                    at: t.w.frame,
                    code: x.object.code.to_owned(),
                    owner: text(x.object.raw, "owner").to_owned(),
                    from,
                    goal: x.center(),
                },
            ),
        );
        true
    }
}
pub fn combatant(book: &Book, code: &str) -> bool {
    !book.has_role(code, UnitRole::Miner)
        && !book.has_role(code, UnitRole::Engineer)
        && !book.has_role(code, UnitRole::Mcv)
        && !book.has_role(code, UnitRole::Spy)
        && code != "SLAV"
}
#[derive(Default)]
pub struct Combat {
    pub calibration: crate::calibration::Calibration,
    cadence: tactical::History,
    fire: fire::History,
    relief: tactical::Relief,
    strikes: disengage::Memory,
    windows: opportunity::Windows,
    covered: Vec<(u32, Cell)>,
    headings: BTreeMap<Actor, (u32, Cell)>,
    previous: BTreeMap<Actor, buro_search::planning::Hint>,
    last: BTreeMap<Actor, Command>,
    passes: BTreeMap<Actor, Pass>,
    rests: BTreeMap<Actor, u32>,
}
struct Pass {
    overlap: Option<u32>,
    at: u32,
    code: String,
    owner: String,
    from: Cell,
    goal: Cell,
}
#[derive(Clone)]
struct Command {
    frame: u32,
    kind: String,
    code: String,
    owner: String,
    rider: Option<String>,
    fired: bool,
    aim: Option<i32>,
    support: Option<tactical::Support>,
    pos: Cell,
    ready: u32,
}
struct Step {
    to: Cell,
    target: Cell,
    range: i32,
    ready: i32,
}
impl Command {
    fn same(&self, t: Target) -> bool {
        self.code == t.object.code
            && self.owner == text(t.object.raw, "owner")
            && self.pos.d(t.center()) <= 4
    }
    /// Never suppress an order to a second adjacent vehicle merely because
    /// it has the same type. A stationary match has precedence. After a
    /// positional change require a single plausible current contact.
    fn contact<'a>(&self, choices: impl Iterator<Item = Target<'a>>) -> Option<Target<'a>> {
        let mut exact = None;
        let mut nearby = None;
        let mut ambiguous = false;
        for target in choices.filter(|&q| self.same(q)) {
            if self.pos == target.center() {
                if exact.replace(target).is_some() {
                    return None;
                }
            } else if nearby.replace(target).is_some() {
                ambiguous = true;
            }
        }
        exact.or(if ambiguous { None } else { nearby })
    }
    fn held(&self, t: Target, f: &Fighter) -> bool {
        self.contact(f.targets.iter().map(|c| c.t))
            .is_some_and(|v| v.object.id == t.object.id)
    }
}
#[derive(Clone, Copy)]
struct OptionHit<'a> {
    t: Target<'a>,
    intent: Intent<'a>,
    h: Hit,
    score: i32,
    d: i32,
}
struct Fighter<'a> {
    cross: bool,
    id: Actor,
    u: Object<'a>,
    stats: Stats,
    targets: Vec<OptionHit<'a>>,
    ready: i32,
}

fn attack<'a>(
    book: &Book,
    u: Object<'a>,
    s: Stats,
    w: &World<'a>,
    intel: &Intel<'a>,
    policy: Policy,
) -> Vec<OptionHit<'a>> {
    let mut choices = vec![];
    let forced: BTreeSet<_> = w
        .actions(u)
        .filter(|a| a["kind"] == "force_attack")
        .map(|a| text(a, "target"))
        .filter(|s| !s.is_empty())
        .collect();
    for a in w.actions(u) {
        let kind = text(a, "kind");
        if !matches!(kind, "attack" | "force_attack") {
            continue;
        }
        let Some(t) = intel.by_id(text(a, "target")) else {
            continue;
        };
        let prefer_force =
            !t.enemy || (crate::tower::disguises(t.stats) && forced.contains(t.object.id));
        if prefer_force != (kind == "force_attack") {
            continue;
        }
        if !t.enemy && (t.chain < 600 || w.count_codes(book.codes_of_role(UnitRole::Engineer)) > 0)
        {
            continue;
        }
        if !t.acceptable_blast() || (s.air || s.aircraft) && !crate::airsea::air_target(u, s, t) {
            continue;
        }
        let Some(slot) = s.selected(&t.stats) else {
            continue;
        };
        let d = if t.stats.building && slot.effect == Effect::Control {
            crate::calibration::distance(u, t)
        } else {
            point(u.pos).distance(point(t.center()))
        };
        let mut h = s.hit(&t.stats);
        // The trigger consumes its actor. Rank this order only by the
        // target's share of the death blast at the estimated stopping point.
        // The scene itself carries the original trigger plus a separate
        // blast row, and resolves collateral and friendly fire exactly once.
        if h.suicide {
            h.damage = s.blast(&t.stats).at(d.min(h.range));
            h.burst = 1;
            if h.damage <= 0 {
                continue;
            }
        }
        if h.damage <= 0 {
            if !(s.can_control(&t.stats)
                || s.can_parasite(&t.stats)
                || s.channel(&t.stats).is_some())
            {
                continue;
            }
            // Preserve the selected slot's timing and minimum distance. These
            // actions only transfer value via an explicit conditional model.
            h = Hit {
                range: slot.range,
                min: slot.min,
                reload: slot.reload,
                no_auto: true,
                ..Hit::default()
            };
        }
        let eta = (d - h.range).max(0) / s.speed.max(1);
        let incoming = t.stats.hit(&s);
        let dangerous = if t.danger > 0 && d <= incoming.range + 2 * SCALE {
            let pressure =
                crate::valuation::output(t.stats, &s) * 100 / (i64::from(s.hp(u).max(1)) * 10);
            (1000 + pressure.clamp(0, 800)) as i32
        } else {
            0
        };
        let hp = i64::from(t.stats.hp(t.object));
        let volley = i64::from(h.damage) * i64::from(h.burst.max(1));
        let kill = if h.damage > 0 && volley >= hp {
            let worth = i64::from(crate::valuation::strength(
                t.stats,
                t.object.hp.unwrap_or(100),
            ))
            .clamp(100, 4000);
            let over = (volley - hp) * 100 / volley.max(1);
            ((600 + worth / 2) * (100 - over / 2) / 100).clamp(450, 2600) as i32
        } else {
            0
        };
        let promo = if s.trainable
            && s.veteran != 3
            && (s.gunner || s.air)
            && !t.stats.air
            && t.object.category == "infantry"
            && t.stats.hit(&s).damage == 0
        {
            600 + (t.value.clamp(50, 600) * 3 / 4)
        } else {
            0
        };
        let focus = match policy.style {
            Style::Pressure if building(t.object) => 300 + t.value.clamp(100, 1600) / 4,
            Style::Control if TECH.contains(&t.object.code) => 650,
            _ => 0,
        };
        let delay = if eta == 0 {
            0
        } else {
            600 + eta.min(3000) * 18
        };
        let score = t.priority() + dangerous + kill + promo + focus - delay;
        choices.push(OptionHit {
            t,
            intent: Intent::Offered(a),
            h,
            score,
            d,
        });
    }
    choices.sort_by_key(|c| Reverse(c.score));
    choices
}
fn group(s: Stats, o: Object) -> u16 {
    if s.air {
        0
    } else if o.category == "infantry" {
        1
    } else if s.gunner {
        2
    } else if s.primary.range >= 8 * SCALE {
        3
    } else {
        4
    }
}
fn body(o: Object, s: Stats) -> Body {
    Body {
        pos: point(o.pos),
        infantry: o.category == "infantry",
        hp: s.hp(o),
        full: s.full,
        value: (crate::valuation::strength(s, 100) * (100 + s.veteran as i32 * 12) / 100)
            .min(100000),
        threat: threat(s),
        speed: s.speed,
        group: group(s, o),
        urgency: if s.veteran > 0 {
            500
        } else if s.primary.suicide {
            700
        } else {
            0
        },
        power: s.power,
        powered: s.powered,
        mobile: !s.building && s.speed > 0,
        ..Body::default()
    }
}
fn move_options<'a>(turn: &Turn<'_, 'a>, f: &Fighter<'a>) -> Vec<(Act, Intent<'a>)> {
    let mut moves = vec![];
    for a in turn.w.actions(f.u) {
        if a["kind"] != "move" {
            continue;
        }
        if let Some(p) = Cell::at(a)
            && p != f.u.pos
            && f.u.pos.d(p) <= 100
            && turn.map.atlas.inside(p)
        {
            moves.push((Act::Move(point(p)), Intent::Offered(a)));
        }
    }
    if f.u.can("march") {
        let Cell(x, y) = f.u.pos;
        for (dx, dy) in [
            (3, 0),
            (-3, 0),
            (0, 3),
            (0, -3),
            (2, 2),
            (2, -2),
            (-2, 2),
            (-2, -2),
        ] {
            let p = Cell(x + dx, y + dy);
            if turn.map.walk(p)
                && turn.map.atlas.inside(p)
                && !moves.iter().any(|(q, _)| q == &Act::Move(point(p)))
                && !turn.w.bases.iter().any(|b| b.pos.d(p) <= 2)
            {
                moves.push((Act::Move(point(p)), Intent::Route(f.u, p, false)));
            }
        }
    }
    moves.truncate(16);
    moves
}
type Bindings<'a> = Vec<(Act, Intent<'a>)>;
fn crossing<'a>(
    turn: &Turn<'_, 'a>,
    f: &Fighter<'a>,
    ids: &BTreeMap<&str, usize>,
    passes: &BTreeMap<Actor, Pass>,
) -> Option<(Act, Intent<'a>)> {
    if !f.cross
        || !f.stats.crusher()
        || f.stats.air
        || f.stats.speed == 0
        || f.u
            .hp
            .is_some_and(|h| h <= turn.policy.knobs.get(P::CrushMinHp))
    {
        return None;
    }
    let from = f.u.pos;
    let miner = miners::active(turn, f);
    let reach = i64::from(turn.policy.knobs.get(P::CrushReachCells).max(0));
    let t = turn
        .intel
        .targets
        .iter()
        .filter(|t| {
            let d = i64::from(from.d(t.center()));
            // The enemy API omits deployment state. Require both states to be crushable.
            t.enemy
                && ids.contains_key(t.object.id)
                && !t.stats.building
                && f.stats.definitely_crushes(&t.stats)
                // Vehicle passes already compete on travel time and exposure.
                && !(f.stats.fortress()&&t.object.category=="vehicle")
                && !t.stats.explodes
                && d >= 1
                && d <= reach * reach
                && !passes.values().any(|p| {
                    p.code == t.object.code
                        && p.owner == text(t.object.raw, "owner")
                        && t.center().d(p.goal) <= 2
                })
                && turn.map.can_cross(from, t.center())
                && (!miner || turn.w.enemy(t.object.id) && miners::safe(turn, f.u, t.center()))
        })
        .min_by_key(|t| (from.d(t.center()), Reverse(t.danger), t.center()))?;
    let p = t.center();
    let through = Cell(p.0 + (p.0 - from.0).signum(), p.1 + (p.1 - from.1).signum());
    let act = |end| Act::Cross(ids[t.object.id], point(end));
    if f.u.can("move_target") {
        return Some((act(p), Intent::Interact(f.u, "move_target", t.object)));
    }
    if f.u.can("march")
        && turn.map.can_cross(p, through)
        && (!miner || miners::safe(turn, f.u, through))
        && !turn
            .w
            .bases
            .iter()
            .chain(&turn.w.units)
            .any(|o| o.pos == through)
        && !turn.w.targets.values().any(|o| o.pos == through)
    {
        return Some((act(through), Intent::Route(f.u, through, false)));
    }
    None
}
#[derive(Clone, Copy)]
struct MenuMode {
    braced: bool,
    hard_trade: bool,
}
fn menu<'a>(
    turn: &Turn<'_, 'a>,
    f: &Fighter<'a>,
    indices: &BTreeMap<&str, usize>,
    passes: &BTreeMap<Actor, Pass>,
    duty: Option<pursuit::Duty>,
    counts: &mut pursuit::Counts,
    mode: MenuMode,
) -> Option<(Menu, Bindings<'a>)> {
    let MenuMode { braced, hard_trade } = mode;
    let options = f
        .targets
        .iter()
        .filter_map(|&c| {
            let index = *indices.get(c.t.object.id)?;
            (c.h.damage > 0 || tactical::special(f.stats, c.t, turn.policy, c.d))
                .then_some((c, Act::Pursue(index)))
        })
        .collect::<Vec<_>>();
    let (best, script) = *options.first()?;
    let nearest = options.iter().min_by_key(|(c, _)| c.d).unwrap().1;
    let finish = options
        .iter()
        .max_by_key(|(c, _)| {
            let hp = c.t.stats.hp(c.t.object);
            let eff = c.t.value as i64 * i64::from(c.h.damage.min(hp)) / i64::from(hp);
            eff * 10 - i64::from((c.d - c.h.range).max(0))
        })
        .unwrap()
        .1;
    let defense = options
        .iter()
        .max_by_key(|(c, _)| c.t.danger * 10 - c.d)
        .unwrap()
        .1;
    let mut bindings = options
        .iter()
        .map(|(c, act)| (*act, c.intent))
        .collect::<Bindings>();
    if let Some(c) = crossing(turn, f, indices, passes)
        && duty.is_none_or(|q| q.step(f, c.0, counts))
    {
        bindings.insert(0, c);
    }
    let enemy = point(best.t.center());
    // Do not abandon a stationary firing position for a closer point in
    // the absence of a threat. A separately allocated crossing remains legal.
    let holding = best.h.damage > 0
        && (best.h.min..=best.h.range).contains(&best.d)
        && f.targets.iter().all(|o| o.t.stats.building)
        && !turn.intel.targets.iter().any(|e| {
            if !e.enemy || e.center().d(f.u.pos) > 400 {
                return false;
            }
            let hit = e.stats.hit(&f.stats);
            (hit.damage > 0 && point(e.center()).distance(point(f.u.pos)) <= hit.range + 4 * SCALE)
                || e.stats.can_control(&f.stats)
                || e.stats.can_parasite(&f.stats)
        });
    let mut moves = if holding || braced {
        vec![]
    } else {
        move_options(turn, f)
    };
    if !braced
        && (f.stats.primary.effect == Effect::Control
            || f.targets
                .iter()
                .any(|c| c.t.danger > 0 && !c.t.stats.building))
    {
        tactical::rank_steps(turn, f, &mut moves);
    }
    if let Some(q) = duty {
        moves.retain(|(act, _)| q.step(f, *act, counts));
    }
    let dist = |act: Act| {
        if let Act::Move(p) = act {
            p.distance(enemy)
        } else {
            0
        }
    };
    if hard_trade {
        moves.retain(|(act, _)| !matches!(act, Act::Move(p) if p.distance(enemy) > best.d));
    }
    let can_kite = !braced && !hard_trade && crate::kiting::advantage(turn, f.stats, best.t.stats);
    // The expanded search can select a raw Move even when the kite script
    // is absent. A healthy tank exchanging fire must not drift backwards
    // on equal terms. Emergency moves and group disengagement run earlier.
    if !can_kite
        && TANK.contains(&f.u.code)
        && f.u.hp.unwrap_or(100) > 35
        && best.t.enemy
        && !best.t.stats.building
        && best.t.stats.speed > 0
        && best.h.damage > 0
        && (best.h.min..=best.h.range).contains(&best.d)
        && best.t.stats.hit(&f.stats).damage > 0
    {
        moves.retain(|(a, _)| dist(*a) <= best.d);
    }
    moves.sort_by_key(|(act, _)| Reverse(dist(*act)));
    let retreat = moves
        .first()
        .filter(|(a, _)| dist(*a) > best.d)
        .map(|(a, _)| *a);
    let kite = if can_kite
        && best.d < best.h.range + SCALE
        && (f.ready > 0 || best.h.moving || f.u.hp.unwrap_or(100) < 40)
    {
        retreat.unwrap_or(script)
    } else {
        script
    };
    bindings.append(&mut moves);
    if !holding && !braced && f.u.can("guard") {
        bindings.push((Act::Guard, Intent::Stance(f.u, "guard")));
    }
    Some((
        Menu {
            scripts: [script, nearest, finish, defense, kite],
            legal: bindings.iter().map(|v| v.0).collect(),
        },
        bindings,
    ))
}

fn local<'a>(
    combat: &Combat,
    turn: &Turn<'_, 'a>,
    fighters: &[Fighter<'a>],
    tasks: &Activity,
    report: &mut Report,
) -> BTreeMap<Actor, Intent<'a>> {
    use crate::skirmishes::{Contact, MAX_CONTACTS, allocate};
    let input = fighters
        .iter()
        .take(MAX_CONTACTS)
        .map(|f| {
            let best = f.targets[0];
            let aim = best.t.center();
            let reach = (best.t.stats.primary.range / 256 + 4).clamp(6, 24);
            let protect = best.t.danger > 0
                && turn.w.bases.iter().any(|building| {
                    (matches!(
                        turn.book.kind(building.code),
                        Kind::ConYard | Kind::Factory | Kind::Refinery
                    ) || TECH.contains(&building.code))
                        && aim.d(building.pos) <= reach * reach
                });
            Contact {
                actor: f.id,
                pos: f.u.pos,
                target: best.t.object.id,
                aim,
                hit: best.h,
                special: miners::active(turn, f)
                    || tactical::special(f.stats, best.t, turn.policy, best.d),
                speed: f.stats.speed,
                ready: f.ready,
                urgency: turn.intel.pressure(f.u.pos) * 2 + i32::from(best.d <= best.h.range) * 2,
                value: best.t.priority().clamp(0, 10000),
                choices: f.targets.len(),
                protect,
            }
        })
        .collect::<Vec<_>>();
    let mut scenes = allocate(&input, turn.policy.budget);
    let mut result = BTreeMap::new();
    let mut responsibility = BTreeMap::new();
    for s in &scenes {
        for &i in &s.slots {
            responsibility.insert(input[i].target, s.center);
        }
    }
    for s in &mut scenes {
        let participants = s
            .slots
            .iter()
            .map(|&idx| &fighters[idx])
            .collect::<Vec<_>>();
        let orders = simulate_scene(
            combat,
            turn,
            participants,
            tasks,
            report,
            s,
            &responsibility,
        );
        result.extend(orders);
    }
    debug_assert!(report.nodes <= turn.policy.budget.nodes);
    debug_assert!(report.free <= turn.policy.budget.free);
    result
}

fn infantry_swamped(
    t: &Turn<'_, '_>,
    slots: &[&Fighter<'_>],
    hostiles: &[Target<'_>],
    center: Cell,
) -> bool {
    let radius = t.policy.knobs.get(P::CrushCrowdRadius).max(1);
    let infantry = hostiles
        .iter()
        .filter(|t| {
            t.enemy
                && t.object.category == "infantry"
                && !t.stats.building
                && !t.stats.air
                && t.center().d(center) <= radius * radius
        })
        .collect::<Vec<_>>();
    if infantry.len() < t.policy.knobs.get(P::CrushCrowdMin).max(1) as usize {
        return false;
    }
    let hp = infantry
        .iter()
        .map(|t| i64::from(t.stats.hp(t.object)))
        .sum::<i64>();
    let mut output = 0i64;
    for f in slots {
        let mut best = 0i64;
        for t in &infantry {
            let h = f.stats.hit(&t.stats);
            if h.damage <= 0 || h.reload <= 0 {
                continue;
            }
            let shots = 1 + 16 / h.reload.max(1);
            let damage = i64::from(h.damage) * i64::from(h.burst.max(1)) * i64::from(shots);
            best = best.max(damage.min(i64::from(t.stats.hp(t.object))));
        }
        output += best;
    }
    let overload = i64::from(t.policy.knobs.get(P::CrushOverloadPct).max(1));
    hp * 100 > output.max(1) * overload || infantry.len() as i64 > slots.len() as i64 * 2
}

fn simulate_scene<'a>(
    combat: &Combat,
    turn: &Turn<'_, 'a>,
    mut slots: Vec<&Fighter<'a>>,
    tasks: &Activity,
    report: &mut Report,
    scene: &crate::skirmishes::Scene,
    responsibility: &BTreeMap<&str, Cell>,
) -> BTreeMap<Actor, Intent<'a>> {
    let mut result = BTreeMap::new();
    let Some(&lead) = slots.first() else {
        return result;
    };
    let center = scene.center;
    let mut hostiles: Vec<_> = turn
        .intel
        .targets
        .iter()
        .copied()
        .filter(|t| {
            t.center().d(center) <= 400
                && (t.enemy || t.chain >= 600)
                && responsibility.get(t.object.id).is_none_or(|p| *p == center)
        })
        .collect();
    let picks = slots
        .iter()
        .map(|f| f.targets[0].t.object.id)
        .collect::<BTreeSet<_>>();
    hostiles.sort_by_cached_key(|t| {
        (
            !picks.contains(t.object.id),
            center.d(t.center()),
            Reverse(t.priority()),
        )
    });
    hostiles.truncate(20);
    // An omitted first target stays under the deterministic script in the outer controller.
    slots.retain(|f| {
        hostiles
            .iter()
            .any(|t| t.object.id == f.targets[0].t.object.id)
    });
    if slots.is_empty() || hostiles.is_empty() {
        return result;
    }
    let mut b = Battle {
        goal: Some(point(center)),
        margins: [
            turn.w.surplus.unwrap_or(0).clamp(-1000000, 1000000),
            turn.intel.margin(lead.targets[0].t),
        ],
        ..Default::default()
    };
    let mut profiles = Vec::new();
    let mut objects = Vec::new();
    for f in &slots {
        let mut a = body(f.u, f.stats);
        a.urgency += turn.intel.pressure(f.u.pos) * 350;
        a.ready = if tactical::winding_up(combat, turn, f) {
            0
        } else {
            f.ready
        };
        b.actors.push(a);
        profiles.push(f.stats);
        objects.push(f.u);
    }
    let mut adjacent = turn
        .w
        .bases
        .iter()
        .chain(&turn.w.units)
        .copied()
        .filter(|o| o.pos.d(center) <= 196 && !slots.iter().any(|f| f.u.id == o.id))
        .map(|o| {
            (
                o,
                tasks
                    .positions
                    .get(&o.pos)
                    .filter(|_| o.category == "building")
                    .copied()
                    .unwrap_or_else(|| turn.book.profile(o)),
            )
        })
        .collect::<Vec<_>>();
    adjacent.sort_by_key(|(o, s)| (!s.explodes && threat(*s) == 0, o.pos.d(center)));
    for (o, s) in adjacent
        .into_iter()
        .take((MAX_ACTORS - slots.len() - hostiles.len()).min(8))
    {
        let mut a = body(o, s);
        a.mobile = false;
        b.actors.push(a);
        profiles.push(s);
        objects.push(o);
    }
    b.friendly = b.actors.len();
    let mut indices = BTreeMap::new();
    for t in &hostiles {
        let mut a = body(t.object, t.stats);
        a.value = t.value;
        if !t.enemy {
            a.threat = 0;
            a.mobile = false;
        }
        indices.insert(t.object.id, b.actors.len());
        b.actors.push(a);
        profiles.push(t.stats);
        objects.push(t.object);
    }
    // Implicit enemy replies must respect explicit immunities and aircraft gating.
    for (i, s) in profiles.iter().enumerate() {
        for (j, d) in profiles.iter().enumerate() {
            let mut h = s.hit(d);
            if i < slots.len() && j >= b.friendly {
                h.no_auto = !s.passive
                    || !slots[i].targets.iter().any(|v| {
                        v.t.enemy
                            && !matches!(v.intent, Intent::Stance(..))
                            && v.t.object.id == hostiles[j - b.friendly].object.id
                    });
            }
            if i >= b.friendly && !hostiles[i - b.friendly].enemy {
                h = Hit::default();
            }
            b.hits.push(h);
            b.blasts.push(s.blast(d));
        }
    }
    let count = b.actors.len();
    let mut crush = vec![false; count * count];
    for i in 0..count {
        for j in 0..count {
            if (i < b.friendly) != (j < b.friendly) && profiles[i].definitely_crushes(&profiles[j])
            {
                crush[i * count + j] = true;
            }
        }
    }
    b.crush = crush;
    let mut bindings = Vec::new();
    // Keep one crusher per target; concurrent passes may still hunt different
    // infantry. Dense infantry that outruns our fire opens crossing to every
    // eligible crusher so the search can compare it directly.
    let swamped = infantry_swamped(turn, &slots, &hostiles, center);
    let mut crossing_slots = slots
        .iter()
        .filter_map(|f| {
            let (act, _) = crossing(turn, f, &indices, &combat.passes)?;
            let Act::Cross(j, _) = act else {
                return None;
            };
            let frames = point(f.u.pos).distance(b.actors[j].pos) / f.stats.speed.max(1);
            Some((frames - f.ready.min(32), f.id, j))
        })
        .collect::<Vec<_>>();
    crossing_slots.sort_unstable();
    let chosen = if swamped {
        crossing_slots
            .into_iter()
            .map(|(_, k, _)| k)
            .collect::<BTreeSet<_>>()
    } else {
        let mut targets = BTreeSet::new();
        crossing_slots
            .into_iter()
            .filter_map(|(_, k, j)| targets.insert(j).then_some(k))
            .collect::<BTreeSet<_>>()
    };
    let inputs = tactical::Inputs {
        turn,
        tasks,
        objects: &objects,
        profiles: &profiles,
        slots: &slots,
    };
    for (i, f) in slots.iter().enumerate() {
        let duty = pursuit::Duty::for_actor(turn, tasks, f.id, f.stats);
        let hard_trade = tasks.assignments.get(&f.id).is_some_and(|o| o.hard_trade);
        let proposal = if miners::active(turn, f) {
            Some(miners::menu(
                turn,
                f,
                &indices,
                &combat.passes,
                chosen.contains(&f.id),
                miners::relief(&inputs, &b, f).is_some(),
            ))
        } else {
            menu(
                turn,
                f,
                &indices,
                &combat.passes,
                duty,
                &mut report.forecast.pursuit,
                MenuMode {
                    braced: tasks.braced.contains(&f.id),
                    hard_trade,
                },
            )
        };
        let Some((mut m, mut bind)) = proposal else {
            report.reason = Some("omitted_target");
            return result;
        };
        if chosen.contains(&f.id) && m.legal.iter().any(|a| matches!(a, Act::Cross(..))) {
            b.actors[i].urgency += if swamped { 1400 } else { 900 };
        } else {
            m.legal.retain(|a| !matches!(a, Act::Cross(..)));
            bind.retain(|(a, _)| !matches!(a, Act::Cross(..)));
        }
        b.menus.push(m);
        bindings.push(bind);
    }
    let decision = match tactical::solve(
        combat,
        &b,
        scene.budget,
        &inputs,
        &mut bindings,
        &mut report.forecast,
    ) {
        Ok(d) => d,
        Err(problem) => {
            report.reason = Some(problem);
            return result;
        }
    };
    report.scene = report.scene.max(b.actors.len());
    report.scenes += 1;
    report.nodes += decision.nodes;
    report.responses += decision.responses;
    report.free += decision.free.len();
    report.expanded += decision.expanded_nodes;
    report.gain += decision.score.unwrap_or(0) - decision.script_score.unwrap_or(0);
    report.selected += decision.plan.len();
    for (i, &act) in decision.plan.iter().enumerate() {
        if let Act::Cross(j, _) = act
            && let Some((_, intent)) = bindings[i].iter().find(|(a, _)| a == &act)
        {
            report.bind_pass(
                turn,
                slots[i].id,
                slots[i].u.pos,
                hostiles[j - b.friendly],
                *intent,
            );
        }
        if act != b.menus[i].scripts[0] {
            report.changed += 1;
        }
        if let Some((_, intent)) = bindings[i].iter().find(|(a, _)| a == &act) {
            result.insert(slots[i].id, *intent);
        }
    }
    result
}

impl Combat {
    pub fn plan<'a>(
        &mut self,
        turn: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) -> Report {
        let mut report = Report::default();
        let w = turn.w;
        // Disengagement is already a consumer of reload estimates.
        self.last.retain(|&id, c| {
            turn.ids.get(id).is_some()
                && !turn.ids.slot_only(id)
                && w.frame.saturating_sub(c.frame) < 512
        });
        self.fire.observe(turn, tasks);
        self.cadence.observe(turn);
        disengage::plan(self, turn, tasks, &mut report, out);
        self.rests
            .retain(|k, until| *until > w.frame && turn.ids.get(*k).is_some());
        let booked: std::collections::BTreeSet<_> = self.passes.values().map(|p| p.goal).collect();
        self.passes.retain(|&id, p| {
            let Some(u) = turn.ids.get(id) else {
                tasks.interrupted += 1;
                return false;
            };
            let age = w.frame.saturating_sub(p.at);
            let mut peers = turn.intel.targets.iter().filter(|t| {
                t.enemy
                    && t.object.code == p.code
                    && text(t.object.raw, "owner") == p.owner
                    && t.center().d(p.goal) <= 2
            });
            let near = peers.next();
            let arrived = u.pos == p.goal;
            let fortress = turn.book.profile(u).fortress();
            let ambiguous = peers.next().is_some();
            let recalling = tasks.occupied.contains(&id)
                || tasks.breaking.contains(&id)
                || fortress && (tasks.braced.contains(&id) || tasks.psychic.contains_key(&id))
                || tasks.assignments.get(&id).is_some_and(|o| {
                    o.role == crate::fronts::Role::Withdraw || fortress && o.returning_to_muster()
                });
            // Entering the target cell and resolving a crush can be separate
            // observations. Do not interrupt a collision with an attack order.
            if fortress
                && !recalling
                && !ambiguous
                && age < 160
                && u.hp.unwrap_or(0) > 35
                && near.is_some_and(|x| x.center() == u.pos && x.object.category == "vehicle")
                && w.frame.saturating_sub(*p.overlap.get_or_insert(w.frame)) < 32
            {
                tasks.occupied.insert(id);
                tasks.events.push("fortress_overlap");
                return true;
            }
            let mut danger = near.is_some_and(|&x| !fortress::hold(turn, u, x, age));
            if fortress
                && !recalling
                && !ambiguous
                && !danger
                && let Some(&x) = near
                && x.object.category == "vehicle"
                && x.center() != p.goal
            {
                let cmd = Intent::Interact(u, "move_target", x.object);
                if !booked.contains(&x.center())
                    && !report
                        .crossings
                        .values()
                        .any(|(_, pass)| pass.goal == x.center())
                    && fortress::correct(turn, u, x, p)
                    && report.bind_pass(turn, id, p.from, x, cmd)
                {
                    if let Some((_, replacement)) = report.crossings.get_mut(&id) {
                        replacement.at = p.at;
                    }
                    // The last admitted goal remains live if the new bid
                    // loses the order budget. Only submitted() replaces it.
                    tasks.occupied.insert(id);
                    tasks.events.push("fortress_correct");
                    report.claims.push(id);
                    out.push((179, cmd));
                    return true;
                }
                danger = true;
            }
            if arrived
                || danger
                || (age >= if fortress { 64 } else { 32 }) && u.pos == p.from
                || near.is_none()
                || ambiguous
                || recalling
            {
                tasks.events.push(if arrived {
                    "cross_cell_observed"
                } else {
                    "cross_released"
                });
                if !arrived {
                    tasks.interrupted += 1;
                }
                if fortress
                    && !arrived
                    && (danger || near.is_none())
                    && u.can("stop")
                    && !tasks.occupied.contains(&id)
                {
                    // A legal fresh fire or retreat intent outranks this stop.
                    out.push((146, Intent::Stance(u, "stop")));
                }
                self.rests.insert(
                    id,
                    w.frame
                        .saturating_add(if fortress && arrived { 16 } else { 80 }),
                );
                return false;
            }
            tasks.occupied.insert(id);
            true
        });
        let core =
            w.count(TANK) + w.count(crate::knowledge::code_set(crate::knowledge::CodeSet::Army));
        let threshold = match turn.policy.style {
            Style::Pressure => 3,
            Style::Control => 5,
            Style::Economy => 7,
            Style::Balanced => 5,
        };
        let hold = core < threshold
            && w.frame < 12500
            && w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) > 0;
        self.relief.continue_motion(turn, tasks, out);
        let mut fighters = vec![];
        for (&id, &u) in &turn.ids.units {
            let assignment = tasks.assignments.get(&id);
            let returning = assignment.is_some_and(|q| q.returning_to_muster());
            if tasks.occupied.contains(&id)
                || !combatant(turn.book, u.code)
                || assignment.is_some_and(|o| o.role == crate::fronts::Role::Withdraw) && !returning
            {
                continue;
            }
            let s = tasks.unit_profile(turn, id, u);
            if turn.policy.knobs.on("spawn-control")
                && turn.book.spawn(u.code).is_some()
                && s.primary.spawner
                && !s.naval
            {
                continue;
            }
            if s.fortress()
                && !tasks.braced.contains(&id)
                && !tasks.breaking.contains(&id)
                && !tasks.psychic.contains_key(&id)
                && !self.passes.contains_key(&id)
                && !self.rests.contains_key(&id)
                && assignment.is_none_or(|m| {
                    !m.returning_to_muster() && m.role != crate::fronts::Role::Withdraw
                })
                && let Some(x) = fortress::choose(turn, u, s, &report, &self.passes)
            {
                let cmd = Intent::Interact(u, "move_target", x.object);
                if report.bind_pass(turn, id, u.pos, x, cmd) {
                    tasks.occupied.insert(id);
                    tasks.events.push("fortress_cross");
                    report.claims.push(id);
                    out.push((179, cmd));
                    continue;
                }
            }
            let mut choices = attack(turn.book, u, s, w, turn.intel, turn.policy);
            if u.code == crate::knowledge::DRONE_CODE {
                choices.retain(|c| turn.drone_reaches(u, c.t.object));
            }
            if let Some(key) = tasks.psychic.get(&id) {
                choices.retain(|c| c.t.object.id == key && c.d <= c.h.range && c.d >= c.h.min);
            }
            let ready = self
                .last
                .get(&id)
                .filter(|c| c.rider.as_ref() == tasks.riders.get(&id))
                .map_or(0, |c| c.ready.saturating_sub(w.frame).min(10000) as i32);
            let braced = tasks.braced.contains(&id);
            if braced {
                // No pursuit of a decoy out of the assembled line. Only real
                // firing solutions interrupt movement to a support slot.
                choices.retain(|c| (c.h.min..=c.h.range).contains(&c.d));
            }
            if !braced
                && (hold
                    || returning
                    || assignment.is_some_and(|q| q.awaiting_main())
                    || self.windows.0.contains_key(&id))
            {
                let candidate = Fighter {
                    id,
                    u,
                    stats: s,
                    targets: choices,
                    ready,
                    cross: false,
                };
                if self.opportunity(turn, tasks, &candidate, &mut report, out) || returning {
                    continue;
                }
                choices = candidate.targets;
            }
            let assignment = tasks.assignments.get(&id);
            if let Some(&order) = assignment {
                let mut maintaining = false;
                let focus_bonus = turn
                    .policy
                    .knobs
                    .get(crate::params::P::FrontsTargetFocusBonus)
                    .max(0);
                choices.retain_mut(|c| {
                    let Some(boost) = order
                        .priority(c.t, c.d, c.h.range)
                        .or_else(|| tactical::cover(turn, tasks, id, u, order, *c).map(|_| 850))
                        .or_else(|| {
                            let keep = tactical::maintain(self, turn, tasks, id, u, order, *c);
                            maintaining |= keep;
                            keep.then_some(850)
                        })
                    else {
                        return false;
                    };
                    let mut boost = boost;
                    if order.role == crate::fronts::Role::Advance && building(c.t.object) {
                        boost = boost.saturating_add(
                            turn.policy
                                .knobs
                                .get(crate::params::P::CombatAdvanceBuildingBonus)
                                .max(0),
                        );
                        if order.focus == Some(c.t.center()) {
                            boost = boost.saturating_add(focus_bonus);
                        }
                    }
                    c.score = c.score.saturating_add(boost);
                    true
                });
                if maintaining {
                    tasks.events.push("support_maintained");
                }
                choices.sort_by_key(|c| Reverse(c.score));
            }
            choices.retain(|c| !tasks.assault_sites.contains(&c.t.center()) || c.t.danger > 0);
            if !tasks.air_targets.is_empty()
                && !s.air
                && !s.aircraft
                && !s.naval
                && u.hp.unwrap_or(100) > 40
            {
                for c in &mut choices {
                    if c.t.enemy
                        && c.h.damage > 0
                        && c.d <= c.h.range + 8 * SCALE
                        && let Some(&bonus) = tasks.air_targets.get(c.t.object.id)
                    {
                        c.score = c.score.saturating_add(bonus.clamp(0, 2600));
                    }
                }
                choices.sort_by_key(|c| Reverse(c.score));
            }
            if choices.is_empty() {
                continue;
            }
            let best = choices[0];
            if hold
                && assignment.is_none()
                && best.t.center().d(w.home) > 225
                && best.d > best.h.range + 2 * SCALE
                && !SCOUT.contains(&u.code)
                && !s.air
                && s.primary.effect != Effect::Control
            {
                continue;
            }
            let nearby = best.d <= (best.h.range + 5 * SCALE).max(10 * SCALE);
            // Do not peel a whole army off a distant objective to chase a single scout.
            if !nearby
                && !assignment.is_some_and(|o| o.intercept())
                && !building(best.t.object)
                && best.t.center().d(w.home) > 225
                && !SCOUT.contains(&u.code)
            {
                continue;
            }
            if !nearby && best.d > 28 * SCALE {
                continue;
            }
            fighters.push(Fighter {
                id,
                u,
                stats: s,
                targets: choices,
                ready,
                cross: !braced && !self.passes.contains_key(&id) && !self.rests.contains_key(&id),
            });
        }
        pursuit::limit(turn, tasks, &mut fighters, &mut report.forecast.pursuit);
        fighters.retain(|f| {
            if f.targets.is_empty() {
                pursuit::release(self, turn, tasks, f, &mut report, out);
                return false;
            }
            true
        });
        fighters.sort_by_cached_key(|f| {
            let h = f.targets[0];
            (
                h.h.damage == 0,
                h.t.center().d(w.home) > 196,
                (h.d - h.h.range).max(0),
                Reverse(h.score),
                f.id,
            )
        });
        let siege = siege::Recommendation::prepare(turn, tasks, &mut fighters, &mut report);
        let regular = fighters.len();
        miners::extend(self, turn, tasks, &mut fighters);
        let mut plan = local(self, turn, &fighters, tasks, &mut report);
        let joint = plan
            .iter()
            .filter(|(id, _)| report.forecast.paired(**id))
            .map(|(&id, &intent)| (id, intent))
            .collect::<Vec<_>>();
        siege.apply(turn, &fighters[..regular], &mut plan, tasks);
        // Restore atomic pairs before reserving overkill damage. Otherwise a
        // later restoration would invalidate every other shooter's budget.
        plan.extend(joint);
        volley::allocate(
            self,
            turn,
            &fighters[..regular],
            &mut plan,
            &siege,
            tasks,
            &mut report,
        );
        if !report.crossings.is_empty() {
            tasks.opportunities += 1;
            tasks.events.push("cross_selected");
        }
        for (index, f) in fighters.into_iter().enumerate() {
            let miner = index >= regular;
            if miner {
                // Unallocated reserves still belong to fronts::trample.
                let Some(action) = plan.get(&f.id) else {
                    continue;
                };
                tasks.events.push(if report.crossings.contains_key(&f.id) {
                    "miner_cross"
                } else if report.forecast.paired(f.id) {
                    "miner_rotation"
                } else {
                    match action {
                        Intent::Offered(o) if o["kind"] != "move" => "miner_aim",
                        Intent::Stance(..) => "miner_hold",
                        _ => "miner_step",
                    }
                });
            }
            tasks.occupied.insert(f.id);
            let mut selected = plan.remove(&f.id).unwrap_or_else(|| {
                report.fallback += 1;
                f.targets[0].intent
            });
            // A firing window includes reacquiring the same opponent. Do not
            // let repeated long Move options carry a kiting unit out of range.
            let hard_trade = tasks.assignments.get(&f.id).is_some_and(|o| o.hard_trade);
            let micro = !miner
                && !tasks.braced.contains(&f.id)
                && !hard_trade
                && turn.policy.knobs.on("micro")
                && turn.policy.knobs.on("kiting");
            let moving = matches!(selected, Intent::Route(..))
                || matches!(selected,Intent::Offered(o) if o["kind"]=="move");
            if moving
                && !report.forecast.paired(f.id)
                && micro
                && f.u.hp.is_none_or(|h| h > 35)
                && !report.crossings.contains_key(&f.id)
                && let Some(cmd) = self.last.get(&f.id)
                && cmd.rider.as_ref() == tasks.riders.get(&f.id)
                && (cmd.kind == "kite" && w.frame.saturating_sub(cmd.frame) <= 48
                    || f.stats.gunner && cmd.fired && w.frame.saturating_sub(cmd.frame) <= 32)
                && let Some(c) = f.targets.iter().find(|c| {
                    let reply = c.t.stats.hit(&f.stats);
                    cmd.held(c.t, &f)
                        && !c.t.stats.building
                        && c.t.enemy
                        && c.h.damage > 0
                        && crate::kiting::advantage(turn, f.stats, c.t.stats)
                        && c.d <= c.h.range
                        && c.d >= c.h.min
                        && (c.d > reply.range || reply.damage < f.stats.hp(f.u))
                })
            {
                selected = c.intent;
            }
            if let Intent::Offered(a) = selected
                && let Some(t) = turn.intel.by_id(text(a, "target"))
            {
                let hit = f.stats.hit(&t.stats);
                let last = self.last.get(&f.id).filter(|cmd| {
                    cmd.kind == text(a, "kind")
                        && cmd.rider.as_ref() == tasks.riders.get(&f.id)
                        && cmd.held(t, &f)
                });
                if text(a, "kind") == "attack"
                    && last.is_some_and(|cmd| {
                        report
                            .forecast
                            .continue_helper(turn, &f, t, cmd, text(a, "id"))
                    })
                {
                    // Record the actor so an unrelated higher priority
                    // command also invalidates the old local order.
                    report.claims.push(f.id);
                    continue;
                }
                let settle = if f.stats.gunner && !hit.moving && hit.reload >= 48 {
                    32
                } else {
                    16
                };
                if micro
                    && !report.forecast.paired(f.id)
                    && text(a, "kind") == "attack"
                    && last.is_some_and(|c| c.fired && w.frame.saturating_sub(c.frame) >= settle)
                    && let Some(step) = crate::kiting::kite(turn, f.u, f.stats, t, f.ready)
                    && let Some(to) = match step {
                        Intent::Route(_, p, _) => Some(p),
                        Intent::Offered(o) => Cell::at(o),
                        _ => None,
                    }
                {
                    report.stepping.insert(
                        f.id,
                        Step {
                            to,
                            target: t.center(),
                            range: hit.range,
                            ready: f.ready,
                        },
                    );
                    selected = step;
                } else if !report.forecast.paired(f.id)
                    && last.is_some_and(|c| w.frame.saturating_sub(c.frame) < 64)
                {
                    report.forecast.fire.first_aim(f.id, text(a, "id"));
                    continue;
                } else if !report.forecast.paired(f.id)
                    && text(a, "kind") == "attack"
                    && report
                        .forecast
                        .fire
                        .continue_order(&self.fire, &f, t, text(a, "id"))
                {
                    // Keep this actor reserved, but leave the order slot free.
                    // An emergency override can still break the continuation.
                    report.claims.push(f.id);
                    continue;
                } else {
                    if text(a, "kind") == "attack" && !report.forecast.paired(f.id) {
                        report.forecast.fire.propose(turn, tasks, &f, text(a, "id"));
                    }
                    if text(a, "kind") == "attack"
                        && turn.policy.knobs.on("support-window")
                        && let Some(&order) = tasks.assignments.get(&f.id)
                        && let Some(&choice) =
                            f.targets.iter().find(|c| c.t.object.id == t.object.id)
                        && order.priority(t, choice.d, choice.h.range).is_none()
                        && let Some(s) = tactical::cover(turn, tasks, f.id, f.u, order, choice)
                    {
                        report
                            .supporting
                            .insert(f.id, (text(a, "id").to_owned(), s));
                        tasks.events.push("support_requested");
                    }
                    report
                        .attacks
                        .insert(f.id, (hit, tasks.riders.get(&f.id).cloned()));
                }
            }
            out.push((
                if report.forecast.paired(f.id) {
                    176
                } else {
                    171
                },
                selected,
            ));
            report.claims.push(f.id);
        }
        report
    }
    #[cfg(test)]
    pub fn submitted(&mut self, turn: &Turn, orders: &[String], report: &mut Report) {
        self.record_orders(
            turn,
            orders,
            &crate::execute::dispatched(turn, orders),
            report,
        );
    }
    pub fn record_orders(
        &mut self,
        turn: &Turn,
        orders: &[String],
        dispatched: &crate::execute::Dispatch,
        report: &mut Report,
    ) {
        // Silence keeps a pass alive. Every overriding order ends it. A
        // new target is bound below only on the exact winning command.
        self.passes.retain(|id, _| !dispatched.contains_key(id));
        let w = turn.w;
        self.covered
            .retain(|&(frame, _)| w.frame.checked_sub(frame).is_some_and(|dt| dt <= 256));
        for e in &report.forecast.exit_cover {
            if e.accepted(orders) {
                self.covered.push((w.frame, e.at));
            }
        }
        self.windows.submitted(turn, &mut report.windows, orders);
        self.relief.register(turn, &report.forecast, orders);
        self.strikes.register(
            turn,
            orders,
            &mut report.strikes,
            &mut report.forecast.disengage,
        );
        for id in report.forecast.fire.submitted(&mut self.fire, turn, orders) {
            // A direct attack under the old 64-frame grace period may
            // have no claim here. A real intervening order still ends it.
            if !report.claims.contains(&id) {
                self.last.remove(&id);
            }
        }
        self.previous = report.forecast.submitted(orders);
        self.headings.clear();
        if turn.ids.elapsed == 16 {
            for (&id, &(p, _, _)) in turn.ids.previous.iter().take(512) {
                if let Some(u) = turn.ids.get(id)
                    && p != u.pos
                {
                    self.headings
                        .insert(id, (w.frame, Cell(u.pos.0 - p.0, u.pos.1 - p.1)));
                }
            }
        }
        for &id in &report.claims {
            let Some(u) = turn.ids.get(id) else {
                continue;
            };
            let action = w.actions(u).find(|a| orders.iter().any(|o| a["id"] == *o));
            if let Some(step) = report.stepping.get(&id) {
                let sent = action
                    .is_some_and(|o| o["kind"] == "move" && Cell::at(o) == Some(step.to))
                    || orders.iter().any(|o| {
                        o == &format!("r:{}:march:{}:{}:{}", w.tick, u.id, step.to.0, step.to.1)
                    });
                if sent && let Some(last) = self.last.get_mut(&id) {
                    report.kite_orders += 1;
                    report
                        .actions
                        .push(format!("{}:kite:{}", u.code, last.code));
                    if turn.policy.record_economy {
                        report.kites.push(serde_json::json!({"actor":id.0,"unit":u.code,"from":[u.pos.0,u.pos.1],"to":[step.to.0,step.to.1],
                         "target":last.code,"at":[step.target.0,step.target.1],"range":step.range,"remaining":step.ready,"attack":last.frame}));
                    }
                    last.kind = "kite".to_string();
                    last.fired = false;
                    last.frame = w.frame;
                    continue;
                }
                // Apply the actual overriding order below. If there was no
                // order the original attack is still in effect.
            }
            let Some(a) = action else {
                if let Some(request) = orders
                    .iter()
                    .find(|x| x.starts_with("r:") && x.split(':').nth(3) == Some(u.id))
                {
                    if let Some((key, p)) = report.crossings.remove(&id)
                        && &key == request
                    {
                        report.actions.push(format!("{}:cross:{}", u.code, p.code));
                        self.passes.insert(id, p);
                        self.last.remove(&id);
                        continue;
                    }
                    // Stances explicitly replace a prior order. In particular
                    // Guard is distinct from retaining a targeted attack.
                    let label = request
                        .split(':')
                        .nth(2)
                        .filter(|k| matches!(*k, "guard" | "stop" | "scatter"))
                        .unwrap_or("route");
                    report.actions.push(format!("{}:{label}", u.code));
                    self.last.remove(&id);
                }
                continue;
            };
            let kind = text(a, "kind");
            if let Some(t) = turn.intel.by_id(text(a, "target")) {
                let (h, rider) = report
                    .attacks
                    .remove(&id)
                    .unwrap_or_else(|| (turn.book.profile(u).hit(&t.stats), None));
                let ready = self
                    .last
                    .get(&id)
                    .filter(|c| c.rider == rider)
                    .map_or(0, |c| c.ready);
                let acquiring = self.last.get(&id).is_none_or(|old| {
                    old.rider != rider
                        || old
                            .contact(turn.intel.targets.iter().copied())
                            .is_none_or(|q| q.object.id != t.object.id)
                        || w.frame.saturating_sub(old.frame) > 128
                });
                let fired = ready <= w.frame
                    && h.damage > 0
                    && (h.min..=h.range).contains(&point(u.pos).distance(point(t.center())));
                let ready = if fired {
                    self.cadence.ordered(turn, id, h, &rider);
                    // Optimistic phase estimate from a submitted, in-range attack. No kill credit.
                    let period = if turn.policy.knobs.on("timing") && h.burst > 1 {
                        volley::cycle(turn.book.profile(u), h)
                    } else {
                        h.reload
                    };
                    w.frame.saturating_add(period as u32)
                } else {
                    ready
                };
                self.last.insert(
                    id,
                    Command {
                        frame: w.frame,
                        kind: kind.to_owned(),
                        code: t.object.code.to_owned(),
                        owner: text(t.object.raw, "owner").to_owned(),
                        rider,
                        fired,
                        aim: if acquiring { t.object.hp } else { None },
                        support: report
                            .supporting
                            .remove(&id)
                            .and_then(|(key, s)| (key == text(a, "id")).then_some(s)),
                        pos: t.center(),
                        ready,
                    },
                );
                report
                    .actions
                    .push(format!("{}:{kind}:{}", u.code, t.object.code));
            } else {
                self.last.remove(&id);
                report.actions.push(format!("{}:{kind}", u.code));
            }
        }
    }
}

#[cfg(test)]
mod kite_menu_tests {
    use super::*;
    use crate::{options::Options, rules::tests::compile, tracking::Registry};
    #[test]
    fn search_gates_the_script_and_expanded_moves_by_both_advantages() {
        let v = serde_json::json!({"tick":1,"frame":16,"rally":[10,7],"maxOrdersPerStep":5,"units":[{"id":"tank","type":"APOC","category":"vehicle","x":10,"y":7,"health":100}],
        "enemies":[{"id":"foe","type":"FV","category":"vehicle","x":15,"y":7,"health":100}],
        "actions":[{"id":"shoot","kind":"attack","unit":"tank","target":"foe"},{"id":"back","kind":"move","unit":"tank","x":9,"y":7}],"exploredTerrain":[{"x":6,"y":7,"cells":"gggggggggggg"}],"terrain":[],"buildings":[],"neutralBuildings":[],"production":[]});
        for (speed, range, tune, braced, permitted) in [
            (8, 5, "", false, false),
            (7, 6, "", false, false),
            (7, 5, "", false, true),
            (7, 5, "--tune kiting.speed_margin_pct=50", false, false),
            (7, 5, "--tune kiting.range_margin_pct=50", false, false),
            (7, 5, "", true, false),
        ] {
            let b = compile(&format!(
                "[APOC]\nSpeed=8\n[FV]\nSpeed={speed}\nGunner=no\nPrimary=Reply\nWeapon1=Reply\n[Reply]\nRange={range}\nDamage=50\nROF=50"
            ));
            let w = World::read(&v).unwrap();
            let mut map = Geography::default();
            map.update(&w);
            let ids = Registry::default().advance(&w, &b);
            let policy = Options::parse(tune.split_whitespace().map(std::ffi::OsString::from))
                .unwrap()
                .policy;
            let intel = Intel::read(&w, &b, policy);
            let t = Turn {
                w: &w,
                book: &b,
                map: &map,
                ids: &ids,
                intel: &intel,
                policy,
            };
            let u = w.units[0];
            let stats = b.profile(u);
            let f = Fighter {
                id: ids.id(u),
                u,
                stats,
                targets: attack(&b, u, stats, &w, &intel, policy),
                ready: 16,
                cross: false,
            };
            let indices = BTreeMap::from([("foe", 1)]);
            let (m, _) = menu(
                &t,
                &f,
                &indices,
                &BTreeMap::new(),
                None,
                &mut Default::default(),
                MenuMode {
                    braced,
                    hard_trade: false,
                },
            )
            .unwrap();
            assert_eq!(
                matches!(m.scripts[4], Act::Move(_)),
                permitted,
                "{speed}/{range}/{tune}/{braced}"
            );
            assert_eq!(m.legal.iter().any(|v| matches!(v, Act::Move(_))), permitted);
            let (m, _) = menu(
                &t,
                &f,
                &indices,
                &BTreeMap::new(),
                None,
                &mut Default::default(),
                MenuMode {
                    braced,
                    hard_trade: true,
                },
            )
            .unwrap();
            assert!(
                !m.legal.iter().any(|v| matches!(v, Act::Move(_))),
                "hard trade {speed}/{range}/{tune}/{braced}"
            );
        }
    }

    #[test]
    fn combatant_follows_catalog_roles_for_rules_and_fallback_books() {
        let b = compile(
            "[General]\nBaseUnit=MCVX\n[VehicleTypes]\n20=MINERX\n21=ENGX\n22=MCVX\n23=TANKX\n\
             [InfantryTypes]\n20=AGENTX\n21=SLAV\n[MINERX]\nHarvester=yes\n[ENGX]\nEngineer=yes\n\
             [MCVX]\nDeploysInto=BASE\n[TANKX]\nPrimary=Gun\n\
             [SLAV]\nSpeed=4\n[AGENTX]\nAgent=yes\nInfiltrate=yes",
        );
        for (id, code, expected) in [
            ("miner", "MINERX", false),
            ("engineer", "ENGX", false),
            ("mcv", "MCVX", false),
            ("spy", "AGENTX", false),
            ("slave", "SLAV", false),
            ("tank", "TANKX", true),
        ] {
            assert_eq!(combatant(&b, code), expected, "{id}/{code}");
        }
        let fallback = Book::default();
        for (id, code, expected) in [
            ("miner", "HARV", false),
            ("engineer", "ENGINEER", false),
            ("mcv", "SMCV", false),
            ("spy", "SPY", false),
            ("slave", "SLAV", false),
            ("tank", "APOC", true),
        ] {
            assert_eq!(combatant(&fallback, code), expected, "{id}/{code}");
        }
    }
}
