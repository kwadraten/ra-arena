//! Persistent campaign estimates.
use crate::grand::development::{Decision, Planner};
use crate::{
    combat::{Activity, Turn},
    economy::*,
    fronts::Role,
    investment::Investment,
    params::P,
    rules::{Kind, Role as UnitRole, Stats},
    strategic::{SUPER, building, point, price},
    world::*,
};
use buro_search::SCALE;
use buro_strategy::campaign::{Distribution, District, Requirement, Resources, Split, Stronghold};
use serde_json::{Value, json};
use std::{cmp::Reverse, rc::Rc};
mod approach;
pub(crate) mod balance;
mod escort;
pub(crate) use escort::{ESCORT_LIMIT, ESCORT_RADIUS2, Seat};
mod forces;
mod history;
mod pressure;
mod regions;
mod riposte;
mod strike;
mod targets;
#[cfg(test)]
mod tests;
use forces::{Enemy, Sighting};
pub(crate) use forces::{against, attackers, contact_time, is_ours, power};
use regions::{Board, Survey, View};
pub(crate) use riposte::{home_odds, rivals};
#[derive(Debug, Clone, Copy)]
pub(crate) struct Return {
    pub step: Cell,
    pub target: Cell,
    pub distance: u32,
    pub detour: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct RushDefense {
    pub anchor: Cell,
    pub focus: Option<Cell>,
    pub toward: Cell,
}
fn approaching(e: &crate::strategic::Target<'_>, t: &Turn) -> bool {
    e.enemy
        && !e.stats.building
        && !e.stats.air
        && !e.stats.naval
        && (e.danger > 0
            || e.stats.engineer
            || e.stats.spy
            || crate::combat::combatant(t.book, e.object.code))
}
fn rush_defense(t: &Turn) -> Option<(Cell, Option<Cell>, Cell)> {
    let radius = t
        .policy
        .knobs
        .get(crate::params::P::FrontsRushDefenseRadius)
        .clamp(8, 128);
    let near = |p: Cell| {
        p.d(t.w.home) <= radius * radius || t.w.bases.iter().any(|b| b.pos.d(p) <= radius * radius)
    };
    let contested = t.w.multiple_rivals();
    let focus = t
        .intel
        .targets
        .iter()
        .filter(|e| {
            approaching(e, t)
                && (!contested
                    || crate::memory::in_striking_distance(t.w.home, e.center(), e.stats)
                    || t.intel
                        .knowledge
                        .enemies
                        .get(text(e.object.raw, "owner"))
                        .is_some_and(|p| {
                            p.strategy == crate::memory::Strategy::Rush && p.pressure > 0
                        }))
        })
        .min_by_key(|e| (e.center().d(t.w.home), e.center()))
        .map(|e| e.center());
    if contested {
        focus.filter(|p| near(*p))?;
    } else if t.intel.directive.local_pressure <= 0
        && !t
            .intel
            .targets
            .iter()
            .any(|e| approaching(e, t) && near(e.center()))
    {
        return None;
    }
    let toward = focus
        .or_else(|| t.intel.knowledge.primary().and_then(|p| p.capital))
        .or(t.map.atlas.opposite)
        .or(t.intel.directive.objective)
        .unwrap_or(t.w.home);
    let bunker =
        t.w.bases
            .iter()
            .filter(|b| {
                let s = t.book.profile(**b);
                (s.can_occupy || s.bunker) && b.pos.d(t.w.home) <= 30 * 30
            })
            .min_by_key(|b| b.pos.d(toward))
            .map(|b| b.pos);
    let anchor = bunker.unwrap_or_else(|| crate::fronts::defense_line(t, toward));
    Some((anchor, focus, toward))
}
#[derive(Clone, Debug, Default)]
pub struct Directive {
    pub rush_defense: Option<RushDefense>,
    /// The rush is spent and the balance allows to go after it right away.
    pub riposte: bool,
    /// Own and hostile numbers, odds and survivors behind that decision.
    pub balance: Option<[i64; 4]>,
    pub sector: Option<Cell>,
    // Quote for the proposed post, never a reservation or a final sector.
    post_quote: Option<(Cell, i32)>,
    pub escort: Option<Cell>,
    pub required: usize,
    pub available: usize,
    pub ready: bool,
    stageable: bool,
    pub clear: bool,
    pub staging: Option<Cell>,
    pub(crate) pressure: Option<pressure::Post>,
    pub losses: usize,
    pub committed: usize,
    pub nearby: usize,
    pub escort_value: i32,
    pub goal: Option<Cell>,
    pub advancing: bool,
    /// Contact time of the last dispatched ground column at this objective.
    pub(crate) column_eta: Option<i32>,
    pub(crate) engaged: bool,
    impact: history::Impact,
    gains: history::Gains,
    pub screened: bool,
    pub tank: Option<Stats>,
    pub allocation: Distribution,
    gate_pct: i32,
    pub pause: bool,
    pub recall: bool,
    pub reserve: i32,
    pub risk: i32,
    pub blocked: bool,
    roads: [Vec<Cell>; 3],
    nearest: i32,
    army: i32,
    enemy: Enemy,
    pub prediction: buro_strategy::lanchester::BattlePrediction,
    pub timing: buro_strategy::timing::TimingReport,
    timed_strike: Option<buro_strategy::timing::Strike>,
    requirement: Requirement,
    board: Option<Rc<View>>,
    points: Vec<Cell>,
    event: Option<&'static str>,
    pub guard_count: usize,
    pub guard_changes: u32,
    pub escort_count: usize,
    pub ready_streak: u8,
    pub gate_final: usize,
    pub departure_pct: i32,
    pub window_open_at: Option<u32>,
    pub launch_delay: Option<u32>,
    pub launches: u32,
    pub waves: u32,
    pub wave_failures: u32,
}
/// The operational picture precedes the strategic choice. No force has
/// been allocated and no tactical order can be issued from this snapshot.
#[derive(Default)]
struct Assessment<'a> {
    facts: Directive,
    front: Option<Front<'a>>,
}
struct Front<'a> {
    foes: Vec<Sighting<'a>>,
    positions: Vec<Cell>,
    survey: Option<Survey>,
    fields: Option<targets::Districts>,
    recruits: usize,
    need: usize,
    gate_cap: usize,
    launched: usize,
    rapid: bool,
    prospective: bool,
}

impl Directive {
    pub(crate) fn repulsed(&self) -> bool {
        self.event == Some("repulsed")
    }
    pub(crate) fn consolidating(&self) -> bool {
        self.event == Some("consolidate")
    }
    /// A majority loss warrants review even below the configurable
    /// repulse threshold. Only history can order a forced withdrawal.
    pub(crate) fn heavy_losses(&self) -> bool {
        self.impact.peak > 0 && self.impact.lost > self.impact.peak / 2
    }
    pub(crate) fn halted(&self) -> bool {
        self.blocked || self.pause || self.recall || self.rush_defense.is_some()
    }
    /// The allocator owns the column. A recall invalidates even an existing
    /// reservation. Assembly still needs enough free units to make the gate.
    pub(crate) fn has_column(&self) -> bool {
        self.allocation.now.assault && !self.recall
    }
    /// An open timing window alone cannot demand units from another front.
    /// `ready` is latched, so also check current funding after a recent loss.
    pub(crate) fn funded_window(&self) -> Option<u32> {
        self.funded_goal().and(self.window_open_at)
    }
    /// The same allocation must survive recall, roster and reserve checks
    /// even when the campaign does not see a temporary timing advantage.
    pub(crate) fn funded_goal(&self) -> Option<Cell> {
        self.goal
            .filter(|_| self.has_column() && self.can_spare_column())
    }
    /// Production and home defense use the same evidence that a healthy
    /// vehicle has actually joined a funded push. A plan alone is not a move.
    pub(crate) fn advancing_with_column(&self, u: Object) -> bool {
        self.advancing
            && u.hp.is_some_and(|h| h >= 55)
            && u.destination()
                .zip(self.funded_goal())
                .is_some_and(|(p, goal)| p.d(goal) <= 18 * 18 && p.d(goal) < u.pos.d(goal))
    }
    /// Price the same column before and after allocation. An escort that
    /// is already on its way was counted in the escort reserve.
    pub(crate) fn can_spare_column(&self) -> bool {
        !self.halted()
            && self.ready
            && self.required > 0
            && self.uncommitted().min(self.projectable()) >= self.required
    }
    fn projectable(&self) -> usize {
        if self.enemy.stranded_power == 0 {
            return self.available;
        }
        self.available
            .min(self.enemy.in_reach(self.army, self.unit_price()))
    }
    fn uncommitted(&self) -> usize {
        let busy = self.committed.saturating_sub(self.escort_count);
        self.after_reserves().saturating_sub(busy)
    }
    /// Only the current campaign estimate may time this objective.
    pub(crate) fn contact_at(&self, at: Cell) -> Option<i32> {
        (self.goal == Some(at)
            && self.enemy.goal == self.goal
            && !self.halted()
            && self.uncommitted() > 0
            && self.army > self.enemy.stranded_power)
            .then_some(self.enemy.input.travel)
    }
    pub(crate) fn post_time(&self, at: Cell) -> Option<i32> {
        self.post_quote
            .filter(|&(target, _)| target == at && !self.halted() && self.uncommitted() > 0)
            .map(|(_, frames)| frames)
    }
    /// First cover the requested home and escort strengths. The same
    /// unallocated amount feeds strategic pricing and tactical assembly.
    pub(crate) fn after_reserves(&self) -> usize {
        self.available
            .saturating_sub(self.guard_count)
            .saturating_sub(self.escort_count)
    }
    pub(crate) fn attack_feasible(&self) -> bool {
        !self.halted()
            && (self.enemy.stranded_power == 0 || self.projectable() >= self.required)
            && (self.required == 0
                || self.stageable && (self.ready || self.after_reserves() >= self.required))
    }

    /// Public owner of the stronghold used to size the current assault.
    pub(crate) fn target_owner(&self) -> Option<&str> {
        (!self.enemy.owner.is_empty()).then_some(self.enemy.owner.as_str())
    }
    pub(crate) fn homeward(&self, from: Cell) -> Option<Return> {
        self.board.as_ref()?.homeward(from)
    }
    pub fn ownership(&self, at: Cell) -> Option<(bool, i32)> {
        self.board.as_ref()?.ownership(at)
    }
    /// An absent region graph gives no evidence for an island crossing.
    pub(crate) fn land_link(&self, a: Cell, b: Cell) -> Option<bool> {
        self.board.as_ref().map(|x| x.connected(a, b))
    }
    pub fn connected(&self, a: Cell, b: Cell) -> bool {
        self.land_link(a, b).unwrap_or(true)
    }
    pub fn waypoint(&self, lane: usize, from: Cell, to: Cell) -> Cell {
        let Some(path) = lane
            .checked_sub(crate::navigation::corridors::TASK_ROUTE)
            .and_then(|j| self.roads.get(j))
        else {
            return to;
        };
        if from.d(to) <= 196 || path.is_empty() {
            return to;
        }
        let Some((i, &p)) = path.iter().enumerate().min_by_key(|(_, q)| from.d(**q)) else {
            return to;
        };
        if p.d(from) > 576 {
            return to;
        }
        let next = path[i..]
            .iter()
            .copied()
            .find(|q| q.d(from) > 64 && q.d(from) <= 784);
        next.filter(|q| q.d(to) < from.d(to) + 121).unwrap_or(to)
    }
    pub fn gate(&self) -> i32 {
        let base = if self.engaged {
            (self.requirement.cost * 2 / 3).max(self.unit_price() * 2)
        } else {
            self.requirement.cost
        };
        let base = if self.gate_pct > 0 {
            (i64::from(base) * i64::from(self.gate_pct) / 100) as i32
        } else {
            base
        };
        // `timing` already carries the capped discount (see `gate_discount_bps`),
        // so this gate and the muster count cannot disagree.
        if self.timing.gate_discount_bps > 0 {
            let discounted = i64::from(base)
                * i64::from(10_000 - self.timing.gate_discount_bps.min(10_000))
                / 10_000;
            (discounted as i32).max(self.unit_price() * 2)
        } else {
            base
        }
    }
    pub fn unit_price(&self) -> i32 {
        self.tank.map_or(0, |s| s.price)
    }
    pub fn fortification(&self) -> i32 {
        self.enemy.input.fixed
    }
    pub fn cut_off(&self) -> bool {
        self.blocked
    }
    pub fn siege_pressure(&self) -> bool {
        self.losses > 0
            || self.enemy.input.fixed >= 2400
            || (self.goal.is_some() && !self.requirement.sufficient)
            || self.blocked
    }
    pub fn diagnostic(&self) -> Option<Value> {
        let plan = &self.allocation;
        if self.tank.is_none() {
            let def = self.rush_defense?;
            return Some(json!({
                "assault":plan.now.assault,
                "active":self.advancing,
                "required":self.required,
                "available":self.available,
                "recall":self.recall,
                "event":self.event,
                "balance":self.balance,
                "rushDefense":{
                    "anchor":[def.anchor.0,def.anchor.1],
                    "focus":def.focus.map(|p|[p.0,p.1]),
                    "toward":[def.toward.0,def.toward.1]
                }
            }));
        };
        let site = |p: Option<Cell>| p.map(|p| [p.0, p.1]);
        let b = &self.enemy.input;
        let splits = |s: Split| [s.home, s.escort, s.capture, s.primary];
        let supply = &self.enemy.relief;
        let movement = json!({"local":supply.local,"returning":supply.reinforce,"fromMemory":supply.memory,
            "disconnected":supply.cut_off,"onOtherFront":supply.other_front,"delivery":b.delivery});
        let impact = json!({"deployed":self.impact.peak,"observed":self.impact.checked,"lost":self.impact.lost});
        let changed = json!({"sites":self.gains.sites,"major":self.gains.major,"replacement":self.gains.replacement});
        let defense = json!({"movement":movement,"impact":impact,"capacityChange":changed,
            "owner":self.enemy.owner,"known":self.enemy.count,
            "preferred":site(self.enemy.capital),"preferredNeed":self.enemy.capital_requirement,"otherBases":self.enemy.alternatives,
            "fortification":b.fixed,"mobile":b.mobile,"unseen":b.hidden,"work":b.work,
            "objectiveWork":self.enemy.objective_work,
            "stranded":self.enemy.stranded_power,"projectable":self.projectable(),
            "strike":self.timed_strike.map(|q| json!({"approach":q.approach_frames,"effect":q.effect_frames})),
            "output900":b.output900,"travel":b.travel,"reinforcements":self.requirement.reinforcements,
            "siege":self.requirement.siege,"gate":self.requirement.cost,"retryMin":b.retry_min,
            "samples":self.enemy.coverage,"persistence":self.enemy.persistence,"engaged":self.engaged,
        });
        let choices = plan
            .ranked
            .iter()
            .take(5)
            .map(|m| {
                (
                    site(self.points.get(m.index).copied()),
                    m.value,
                    m.need,
                    m.risk,
                    m.cost,
                )
            })
            .collect::<Vec<_>>();
        let mut out = json!({
            "objective":site(self.goal),"sector":site(self.sector),"staging":site(self.staging),"escort":site(self.escort),
            "ready":self.ready,"assault":plan.now.assault,"active":self.advancing,"pause":self.pause,
            "blocked":self.blocked,"clear":self.clear,"retreat":self.recall,"failures":self.losses,
            "event":self.event,"required":self.required,"available":self.available,"reference":self.unit_price(),
            "power":self.army,"reserve":self.reserve,"nearest":self.nearest,"nearby":self.nearby,"escortValue":self.escort_value,"committed":self.committed,
            "risk":self.risk,"screened":self.screened,"resistance":defense,
            "escortOption":plan.escort_option,"escortDelayed":plan.escort_option && plan.now.escort==0,
            "nodes":plan.nodes,"score":plan.score,"allocation":splits(plan.now),"later":splits(plan.later),
            "pressure":self.pressure.map(|p|p.diagnostic()),
            "districts":self.board.as_ref().map(|v|v.diagnostic()),"choices":choices
        });
        out["guardCount"] = self.guard_count.into();
        if let Some(eta) = self.column_eta {
            out["columnArrival"] = eta.into();
        }
        out["contactFrames"] = self.goal.and_then(|p| self.contact_at(p)).into();
        out["postQuote"] = self.post_quote.map_or(Value::Null, |(at, delay)|
            json!({"cell":[at.0,at.1],"frames":delay,"available":self.post_time(at).is_some()}));
        out["guardChanges"] = self.guard_changes.into();
        out["escortCount"] = self.escort_count.into();
        out["gateFinal"] = self.gate_final.into();
        out["departurePct"] = self.departure_pct.into();
        out["readyStreak"] = self.ready_streak.into();
        out["windowOpen"] = self.window_open_at.into();
        out["launchDelay"] = self.launch_delay.into();
        out["launches"] = self.launches.into();
        out["waves"] = self.waves.into();
        out["waveFailures"] = self.wave_failures.into();
        out["riposte"] = self.riposte.into();
        out["balance"] = json!(self.balance);
        out["rushDefense"] = self.rush_defense.map_or(Value::Null, |r| {
            json!({
                "anchor":[r.anchor.0,r.anchor.1],
                "focus":r.focus.map(|p|[p.0,p.1]),
                "toward":[r.toward.0,r.toward.1]
            })
        });
        Some(out)
    }
}
// A lightly defended target can waive the local strength check. Count
// that force as cover only when it actually marches at the main objective.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ColumnLeg {
    Main,
    Direct(Cell),
}
impl ColumnLeg {
    fn toward(from: Cell, step: Cell, goal: Cell) -> bool {
        let (x, y) = (step.0 - from.0, step.1 - from.1);
        let (a, b) = (goal.0 - from.0, goal.1 - from.1);
        // Advance at least as far along the axis as across it.
        step.d(goal) < from.d(goal) && (x * b - y * a).abs() <= x * a + y * b
    }

    fn confirmed(self, t: &Turn, u: Object, goal: Cell) -> bool {
        let Self::Direct(site) = self else {
            return true;
        };
        site == goal
            && t.ids.elapsed == 16
            && t.ids
                .previous
                .get(&t.ids.id(u))
                .is_some_and(|&(from, _, _)| Self::toward(from, u.pos, goal))
            && u.destination()
                .is_some_and(|p| Self::toward(u.pos, p, goal))
    }
}

#[derive(Default)]
pub struct Commander {
    board: Board,
    history: history::Record,
    riposte: bool,
    balance: Option<[i64; 4]>,
    pressure: pressure::Memory,
    last: Option<u32>,
    stage: Option<Cell>,
    stage_goal: Option<Cell>,
    stage_ready: Option<u32>,
    previous: Option<Cell>,
    cover: Option<escort::Detail>,
    guard_hold: usize,
    guard_at: Option<u32>,
    escort_hold: usize,
    escort_at: Option<u32>,
    guard_changes: u32,
    escort_changes: u32,
    ready_latched: bool,
    ready_streak: u8,
    accepted_last: bool,
    // Actor receipts only. Do not turn a tactical proposal into a departure.
    marching: std::collections::BTreeMap<buro_tasks::Actor, ColumnLeg>,
    window_open: Option<u32>,
    launch_delay: Option<u32>,
    launches: u32,
}

fn departure_pct(
    policy: &crate::options::Policy,
    timing: &buro_strategy::timing::TimingReport,
    now: u32,
) -> i32 {
    if timing
        .windows
        .iter()
        .any(|w| now >= w.latest_departure_frame)
    {
        policy.knobs.get(P::TimingLatestDeparturePct).clamp(50, 100)
    } else {
        100
    }
}

fn ready_state(
    sufficient: bool,
    available: usize,
    required: usize,
    streak_need: u8,
    release_pct: usize,
    latched: &mut bool,
    streak: &mut u8,
) -> bool {
    let ready_now = sufficient && available >= required;
    if ready_now {
        *streak = streak.saturating_add(1).min(streak_need.max(1));
        if *streak >= streak_need.max(1) {
            *latched = true;
        }
    } else {
        *streak = 0;
        if *latched
            && (!sufficient || available.saturating_mul(100) < required.saturating_mul(release_pct))
        {
            *latched = false;
        }
    }
    *latched
}

fn latch(
    desired: usize,
    hold: &mut usize,
    since: &mut Option<u32>,
    now: u32,
    frames: u32,
    changes: &mut u32,
) -> usize {
    if since.is_none() {
        let old = *hold;
        *hold = desired;
        *since = Some(now);
        if old != desired {
            *changes = changes.saturating_add(1);
        }
        return *hold;
    }
    if desired == *hold {
        return *hold;
    }
    if desired > *hold || frames == 0 || now.saturating_sub(since.unwrap_or(now)) >= frames {
        *hold = desired;
        *since = Some(now);
        *changes = changes.saturating_add(1);
    }
    *hold
}

/// One definition of a live commitment, used for both departure and
/// next-observation receipts. A specialist or a retreat preempts it.
pub(crate) fn assigned_power<'a>(
    t: &Turn<'_, 'a>,
    a: &Activity,
    id: buro_tasks::Actor,
    tank: Stats,
) -> Option<(Object<'a>, i32)> {
    if a.breaking.contains(&id) || a.psychic.contains_key(&id) {
        return None;
    }
    let u = t.ids.get(id).filter(|&u| is_ours(t, u))?;
    let value = power(u, a.unit_profile(t, id, u), tank);
    (value > 0).then_some((u, value))
}

/// Whether another module than the front commander moves this unit.
fn foreign(t: &Turn, a: &Activity, id: buro_tasks::Actor) -> bool {
    t.policy.knobs.on("order-source") && a.authors.get(&id).is_some_and(|name| *name != "fronts")
}

impl Commander {
    pub fn submitted(&mut self, t: &Turn, a: &Activity, orders: &crate::execute::Dispatch) {
        self.cover = None;
        let previous = std::mem::take(&mut self.marching);
        let flying = t.policy.knobs.on("campaign-follow")
            && t.policy.knobs.on("siege-shift")
            && t.w.count(crate::knowledge::AIR_RAID_CODES) > 0;
        self.pressure.submitted(t, a, orders);
        let d = &t.intel.directive.operation;
        let Some(tank) = d.tank else {
            return;
        };
        let mut cover = d.escort.map(escort::Detail::new);
        let mut primary = 0;
        let mut line = history::Line::default();
        let mut arrivals = Vec::new();
        let mut sent = 0;
        let marching = a
            .events
            .iter()
            .any(|e| matches!(*e, "campaign_launch" | "campaign_sustain"));
        for (&id, job) in &a.assignments {
            if !job.escort() && !job.main_advance() {
                continue;
            }
            let Some((u, k)) = assigned_power(t, a, id, tank) else {
                continue;
            };
            if job.escort() {
                if let Some(active) = &mut cover {
                    active.allocate(id, u);
                }
            } else if marching && d.goal.is_some_and(|p| job.goal.d(p) <= 324) {
                // A preempting command cannot contribute an imaginary hull
                // to the first wave. Silence may continue an existing march.
                match orders.get(&id) {
                    Some(cmd) if cmd.advances(u.pos, job.goal, foreign(t, a, id)) => sent += 1,
                    None if d.advancing => {}
                    _ => continue,
                }
                // All main lanes share the same objective. Silence can
                // continue a dispatched advance, never add new passengers.
                if flying && !job.hard_trade {
                    let leg = if job.bypass {
                        ColumnLeg::Direct(job.goal)
                    } else {
                        ColumnLeg::Main
                    };
                    let issued = match orders.get(&id) {
                        None => previous.get(&id) == Some(&leg) && leg.confirmed(t, u, job.goal),
                        Some(_) if !job.bypass => true,
                        Some(crate::execute::Issued::March(step, _)) => {
                            a.authors.get(&id) == Some(&"fronts")
                                && ColumnLeg::toward(u.pos, *step, job.goal)
                        }
                        _ => false,
                    };
                    if issued
                        && (!job.bypass
                            || d.funded_goal() == Some(job.goal) && job.focus == Some(job.goal))
                    {
                        self.marching.insert(id, leg);
                    }
                }
                primary += k;
                line.note(t, u, k, job.goal);
                arrivals.push((job.goal.d(u.pos).isqrt(), k));
            }
        }
        self.cover = cover;
        // Detached patrols and the scout that revealed a base are not
        // evidence of a launched column having reached it. Locate the
        // leading third of the *assigned* strength, irrespective of aliases.
        arrivals.sort_unstable();
        let mut accumulated = 0;
        let distance = arrivals
            .into_iter()
            .find_map(|(p, k)| {
                accumulated += k;
                (3 * accumulated >= primary).then_some(p)
            })
            .unwrap_or(1000);
        if d.advancing
            && a.events.contains(&"campaign_join")
            && a.assignments.iter().any(|(id, o)| {
                o.awaiting_main() && !a.occupied.contains(id) && !a.breaking.contains(id)
            })
        {
            self.history.assembling(t.w.frame);
        }
        self.history
            .issued(t.w.frame, d, sent, primary, distance, line);
    }
    /// One observation, one strategic choice, one allocation. Both the
    /// production decision and the campaign consume the current observation.
    pub(crate) fn coordinate(
        &mut self,
        t: &Turn,
        m: &Investment,
        activity: &Activity,
        strategy: &mut Planner,
        production: &crate::production::Production,
    ) -> (Directive, Decision) {
        let assessment = self.assess(t, m, activity);
        let mut decision = strategy.choose(t, m, &activity.outlook, production, &assessment.facts);
        let operation = self.allocate(t, assessment, &decision);
        decision.post = operation.sector.or(decision.post);
        (operation, decision)
    }

    #[cfg(test)]
    pub fn plan(&mut self, t: &Turn, m: &Investment, activity: &Activity) -> Directive {
        let assessment = self.assess(t, m, activity);
        self.allocate(t, assessment, &t.intel.directive.development)
    }

    fn assess<'a>(&mut self, t: &'a Turn, m: &Investment, activity: &Activity) -> Assessment<'a> {
        let b = &activity.outlook;
        let d = &t.intel.directive;
        let w = t.w;
        let now = w.frame;
        if self.last.is_some_and(|f| now <= f || now - f > 192) {
            *self = Self::default();
        }
        if self.last.is_none_or(|at| now.saturating_sub(at) > 64) {
            self.marching.clear();
        }
        self.last = Some(now);
        if !t.policy.knobs.on("campaign-search") || !t.policy.knobs.on("fronts") {
            return Assessment::default();
        }
        let Some(tank) = forces::reference(t) else {
            return Assessment::default();
        };
        let rushing = crate::campaign::rushing(t);
        self.balance = None;
        self.riposte = rushing && {
            let (open, balance) = riposte::due(t, self.riposte);
            self.balance = balance;
            open
        };
        if rushing
            && !self.riposte
            && t.policy.knobs.get(crate::params::P::FrontsRushDefense) != 0
            && let Some((anchor, focus, toward)) = rush_defense(t)
        {
            return Assessment {
                front: None,
                facts: Directive {
                    rush_defense: Some(RushDefense {
                        anchor,
                        focus,
                        toward,
                    }),
                    tank: Some(tank),
                    event: Some("rush_defense"),
                    balance: self.balance,
                    ..Default::default()
                },
            };
        }
        if d.trade.active() {
            // Keep the campaign target history, pressure memory and cover
            // detail intact across a temporary base-trade commitment.
            return Assessment::default();
        }
        let unit = tank.price;
        let foes = forces::scan(t, tank);
        let survey = self.board.survey(t, &foes, tank);

        let mut army = 0;
        let mut participants = Vec::new();
        for &u in w
            .units
            .iter()
            .filter(|&&u| is_ours(t, u) && activity.free_for_front(t.ids.id(u)))
            .filter(|u| {
                d.volley.is_none() || !crate::knowledge::BASIC_INFANTRY_CODES.contains(&u.code)
            })
            .take(384)
        {
            let profile = activity.unit_profile(t, t.ids.id(u), u);
            let value = power(u, profile, tank);
            if value == 0 {
                continue;
            }
            army += value;
            participants.push((u, profile));
        }
        let available = (army / unit) as usize;
        let (mut enemy, nearest, blocked) = approach::Approach {
            tank,
            army: &participants,
            survey: survey.as_ref(),
            foes: &foes,
        }
        .choose(t, army, self.history.focus());
        let projectable = enemy.in_reach(army, unit);
        let post_quote = b.proposed_post(m.next_field).and_then(|at| {
            approach::post_time(
                &participants,
                survey.as_ref().filter(|_| t.map.has_terrain()),
                at,
            )
            .map(|frames| (at, frames))
        });
        let race = activity.field_escort().filter(|_| {
            m.field_reachable(t, blocked, |from, to| {
                survey.as_ref().is_none_or(|s| s.view.connected(from, to))
            })
        });
        // A blind start still has an escort to fund. No inferred enemy
        // objective or permission to attack is created by this reference.
        if race.is_some() && enemy.goal.is_none() {
            enemy.input.reference = unit;
        }
        // The historical defence floor can include the very units now seen
        // elsewhere. It still protects the muster, but cannot locate them.
        let return_time = t
            .policy
            .knobs
            .on("timing-windows")
            .then(|| enemy.return_time(t, &foes, tank, survey.as_ref()));
        self.history.stabilize(now, &mut enemy);
        let retry = self
            .history
            .reconcile(t, &enemy, enemy.goal.is_some_and(|p| t.map.visible(p)));
        enemy.input.prior_failures = retry.failures;
        enemy.input.retry_min = retry.minimum;
        let Some(requirement) = enemy
            .input
            .with_caution(t.policy.knobs.get(P::OperationsCautionPct))
        else {
            return Assessment::default();
        };
        let emergency = d.local_pressure > d.field.max(1800) / 2;
        let recall = emergency || retry.withdraw;
        // A recalled field detail must not reappear as a regular convoy
        // when investment releases its staging request later this turn.
        let race = race.filter(|_| !recall);
        let (escort, requested) = if let Some(r) = race {
            (Some(r.escort.unwrap_or(r.goal)), Some(r.goal))
        } else if activity.field_escort().is_some() {
            (None, None)
        } else {
            targets::escort_request(t, m)
        };
        let mut required = requirement.units;
        let risks = |p| survey.as_ref().map_or(0, |s| s.risk(p));
        let support = escort.map_or(0, |p| risks(p).max(requested.map_or(0, risks)));
        let desired_escort = if let Some(at) = escort {
            (1 + (support / unit) as usize)
                .clamp(1, 3)
                .max(m.convoy_strength(t, at, unit))
                .max(race.map_or(0, |r| r.demand))
        } else {
            0
        };
        let escort_need = if escort.is_none() {
            self.escort_hold = 0;
            self.escort_at = Some(now);
            0
        } else {
            latch(
                desired_escort,
                &mut self.escort_hold,
                &mut self.escort_at,
                now,
                t.policy.knobs.get(P::OperationsEscortHoldFrames).max(0) as u32,
                &mut self.escort_changes,
            )
        };
        let second_base = w.count_codes(t.book.codes_of_kind(Kind::ConYard)) > 1
            || w.bases.iter().any(|v| {
                matches!(t.book.kind(v.code), Kind::Factory | Kind::Refinery)
                    && v.pos.d(w.home) > 28 * 28
            });
        let defence = if available >= 6 {
            1 + usize::from(second_base && available >= 9) + usize::from(available >= 16)
        } else {
            0
        };
        let reserve_pct = t
            .policy
            .knobs
            .get(P::OperationsHomeReservePct)
            .clamp(0, 100) as usize;
        let reserve = if reserve_pct > 0 && available >= 8 {
            (available * reserve_pct / 100).clamp(2, 12)
        } else {
            0
        };
        let urgent = if d.local_pressure > 0 {
            (d.local_pressure / i64::from(unit)).clamp(1, 4) as usize
        } else {
            0
        };
        // Do not pull the entire home reserve into a launched column. A
        // second front may be opened just as the main force departs.
        let guard = latch(
            defence.max(urgent).max(reserve),
            &mut self.guard_hold,
            &mut self.guard_at,
            now,
            t.policy.knobs.get(P::OperationsGuardHoldFrames).max(0) as u32,
            &mut self.guard_changes,
        );
        let fields = survey.as_ref().map(|s| {
            targets::Context {
                goal: enemy.goal,
                requested,
                previous: self.previous,
                market: m,
                survey: s,
                foes: &foes,
            }
            .candidates(t)
        });
        let recruits =
            if b.replacement > 0 && w.count_codes(t.book.codes_of_kind(Kind::Factory)) > 0 {
                (960 / b.replacement).clamp(0, 16) as usize
            } else {
                0
            };
        let mut need = if retry.entered {
            (required * 2 / 3).max(2)
        } else {
            required
        };
        let mut timed_strike = None;
        let timing = if let Some(enemy_return) = return_time {
            let pro = if enemy.owner.is_empty() {
                t.intel.knowledge.primary()
            } else {
                t.intel.knowledge.enemies.get(&enemy.owner)
            };
            let travel = enemy
                .goal
                .map(|p| {
                    (crate::fronts::reinforcement_origin(t, p).d(p).isqrt() * SCALE
                        / tank.speed.max(1))
                    .clamp(60, 2400) as u32
                })
                .unwrap_or(600);
            let own_spike = w
                .units
                .iter()
                .filter(|u| {
                    crate::knowledge::contains_code(crate::knowledge::CodeSet::TimingSpike, u.code)
                })
                .map(|u| i64::from(t.book.profile(*u).price))
                .sum::<i64>();
            let spare = available
                .saturating_sub(guard)
                .saturating_sub(escort_need)
                .min(projectable);
            let quote = enemy.strike(spare).filter(|_| !blocked && !recall);
            let outage = quote.is_some() && enemy.guns_offline(t);
            let moving = quote.is_some() && enemy.relocating(t, &foes);
            if let Some(quote) = quote
                && (enemy_return > 0 || outage || moving)
            {
                timed_strike = enemy.timed_strike(
                    quote,
                    &foes,
                    &participants,
                    survey.as_ref().filter(|_| t.map.has_terrain()),
                    spare,
                );
            }
            let own_income900 = b.income.max(0) / 4;
            let enemy_income900 = pro.map_or(0, |p| p.income900_estimate());
            let enemy_capacity900 = pro.map_or(0, |p| p.capacity900_estimate());
            let enemy_hidden = pro.map_or(0, |p| p.hidden_estimate());
            let ore_rem = if b.income > 0 && b.claim > 0 {
                ((b.claim * 3600 / b.income.max(1)).clamp(0, 12000)) as u32
            } else {
                0
            };
            buro_strategy::timing::analyze(&buro_strategy::timing::TimingInput {
                frame: w.frame,
                travel_frames: travel,
                strike: timed_strike,
                own_field: i64::from(army),
                own_income900,
                own_capacity900: b.queue_limit.max(0) / 4,
                own_tech_spike_value: own_spike,
                own_ore_remaining_frames: ore_rem,
                enemy_field: pro.map_or(0, |p| p.field),
                enemy_hidden,
                enemy_income900,
                enemy_capacity900,
                enemy_tech_invested: pro.map_or(0, |p| p.invested_tech),
                enemy_workers: pro.map_or(0, |p| p.workers),
                enemy_return_frames: enemy_return,
                enemy_power_outage: outage,
                enemy_relocating: moving,
                enemy_has_counter_tech: pro.is_some_and(|p| p.observed_labs > 0),
            })
        } else {
            Default::default()
        };
        // A scout, a withdrawn wing or an order rejected at the cap is
        // not cover for a crossing. Measure all remaining lanes together.
        let column_eta = enemy
            .goal
            .filter(|_| retry.accepted && self.marching.len() >= 2)
            .and_then(|goal| {
                let times = participants
                    .iter()
                    .filter(|(u, s)| {
                        !s.air
                            && !s.aircraft
                            && self
                                .marching
                                .get(&t.ids.id(*u))
                                .is_some_and(|leg| leg.confirmed(t, *u, goal))
                            && approach::can_engage(t, survey.as_ref(), u.pos, s, goal)
                    })
                    .map(|(u, s)| contact_time(u.pos, goal, s))
                    .collect::<Vec<_>>();
                if times.len() >= 2 {
                    approach::majority(times)
                } else {
                    None
                }
            });
        let positions = participants.into_iter().map(|(u, _)| u.pos).collect();
        let mut timing = timing;
        timing.gate_discount_bps = gate_discount_bps(&t.policy, &timing);
        let deadline = timing
            .windows
            .iter()
            .copied()
            .filter(|w| now >= w.latest_departure_frame)
            .max_by_key(|w| w.urgency_bps);
        let departure_pct = departure_pct(&t.policy, &timing, now);
        let urgent_window = deadline.is_some() && !retry.accepted;
        if urgent_window {
            required = (required * departure_pct as usize / 100).max(2);
            need = (need * departure_pct as usize / 100).max(2);
        }
        // A cap limits the size of a bid. It cannot waive the field force
        // minimum or reduce a column below two. Check these before strategy
        // sees the bid, including when the current window is urgent.
        let minimum = t.policy.knobs.get(P::OperationsMinimumUnits).max(0) as usize;
        let gate_cap =
            (t.policy.knobs.get(P::OperationsGateMax).max(0) as usize).min(Resources::MAX_REQUIRED);
        let stageable = gate_cap >= 2
            && projectable >= minimum
            && enemy.open
            && !blocked
            && !recall
            && (requirement.sufficient || urgent_window);
        let authorized = stageable && !retry.pause;
        let rapid = authorized && nearest <= 20 && enemy.goal != enemy.capital;
        if !timing.windows.is_empty() && !retry.accepted {
            self.window_open.get_or_insert(now);
        } else if timing.windows.is_empty() && !retry.accepted {
            self.window_open = None;
        }
        if retry.accepted && !self.accepted_last {
            self.launches = self.launches.saturating_add(1);
            if let Some(open) = self.window_open.take() {
                self.launch_delay = Some(now.saturating_sub(open));
            }
        }
        self.accepted_last = retry.accepted;
        let streak_need = t.policy.knobs.get(P::OperationsReadyStreak).clamp(1, 30) as u8;
        let release_pct = t
            .policy
            .knobs
            .get(P::OperationsReadyReleasePct)
            .clamp(50, 100) as usize;
        let ready = ready_state(
            requirement.sufficient || deadline.is_some(),
            projectable,
            required,
            streak_need,
            release_pct,
            &mut self.ready_latched,
            &mut self.ready_streak,
        );
        let (escort_power, near) = self
            .cover
            .as_ref()
            .zip(escort)
            .map_or((0, 0), |(team, p)| team.present(t, activity, p, tank));
        // Do not dissolve a paid-for assault when the *first* prospective
        // escort is requested for a still unfunded mine. Keep the request in
        // the next stage and recheck actual production and threat every tick.
        let prospective = race.is_none()
            && authorized
            && retry.accepted
            && escort_need == 1
            && support == 0
            && escort_power == 0
            && d.local_pressure == 0
            && t.policy.knobs.on("campaign-pressure")
            && t.policy.knobs.on("campaign-follow")
            && w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 1
            && escort.is_some_and(|p| {
                m.funding_only(now) == Some(p) && w.bases.iter().all(|v| v.pos.d(p) > 144)
            })
            && !w.units.iter().any(|u| t.book.yard_for(u.code).is_some())
            && !list(w.view, "production")
                .iter()
                .any(|q| t.book.yard_for(text(q, "type")).is_some());
        let facts = Directive {
            // Ownership is a current observation. Strategy can price an
            // already held district before any allocation is selected.
            board: survey.as_ref().map(|s| s.view.clone()),
            post_quote,
            riposte: self.riposte,
            balance: self.balance,
            escort,
            required,
            available,
            ready,
            stageable,
            losses: retry.failures,
            committed: (escort_power / unit) as usize,
            nearby: (near / unit) as usize,
            escort_value: near,
            goal: enemy.goal,
            advancing: retry.accepted,
            column_eta,
            engaged: retry.entered,
            impact: retry.impact,
            gains: retry.gains,
            tank: Some(tank),
            gate_pct: (t.policy.knobs.get(P::FrontsWaveGatePct).clamp(1, 200) * departure_pct
                / 100)
                .clamp(1, 200),
            pause: retry.pause,
            recall,
            blocked,
            nearest,
            army,
            prediction: enemy.prediction,
            enemy,
            timing,
            timed_strike,
            requirement,
            event: self.history.event,
            guard_count: guard,
            guard_changes: self.guard_changes,
            escort_count: escort_need,
            ready_streak: self.ready_streak,
            departure_pct,
            window_open_at: self.window_open,
            launch_delay: self.launch_delay,
            launches: self.launches,
            waves: retry.waves,
            wave_failures: retry.wave_failures,
            ..Default::default()
        };
        Assessment {
            facts,
            front: Some(Front {
                foes,
                positions,
                survey,
                fields,
                recruits,
                need,
                gate_cap,
                launched: retry.launched,
                rapid,
                prospective,
            }),
        }
    }

    fn allocate(&mut self, t: &Turn, assessment: Assessment<'_>, decision: &Decision) -> Directive {
        let Assessment {
            facts: mut op,
            front,
        } = assessment;
        let Some(Front {
            foes,
            positions,
            survey,
            fields,
            recruits,
            need,
            gate_cap,
            launched,
            rapid,
            prospective,
        }) = front
        else {
            return op;
        };
        let w = t.w;
        let now = w.frame;
        let tank = op.tank.expect("assessed front has a reference unit");
        let unit = tank.price;
        let enemy = &op.enemy;
        let available = op.available;
        let guard = op.guard_count;
        let escort_need = op.escort_count;
        let escort = op.escort;
        let projectable = op.projectable();
        let free = op.after_reserves().min(projectable);
        let phase = t.intel.directive.phase;
        let allowed = phase.permits_assault(decision.goal);
        if op.advancing && (!allowed || op.blocked) {
            self.history.cancel();
            op.recall = true;
            op.advancing = false;
            op.engaged = false;
        }
        let authorized = allowed && op.stageable && !op.halted();
        let preferred = {
            let base = if rapid {
                let work = (enemy.input.work as usize).div_ceil(16 * 16);
                // Damage shrinks the remaining workload. Keep the original
                // detachment until the producer actually falls or the effort
                // is preempted; otherwise a half-dead refinery frees two
                // patrol slots just as its repairs start to matter.
                need.max(work.max(launched).min(free).min(Resources::MAX_REQUIRED))
            } else {
                scale_muster_gate(need, t, &op.timing, &op.prediction, &decision.pomcp)
            };
            let pct = {
                let base = t
                    .policy
                    .knobs
                    .get(P::OperationsRequirementPct)
                    .clamp(25, 200) as usize;
                let window = t.policy.knobs.get(P::OperationsAssaultWindowFrame).max(0) as u32;
                if w.frame >= window {
                    base.min(
                        t.policy
                            .knobs
                            .get(P::OperationsLateRequirementPct)
                            .clamp(25, 200) as usize,
                    )
                } else {
                    base
                }
            };
            let scaled = (base * pct / 100).max(2);
            let tech_target = enemy.goal.is_some_and(|p| {
                t.intel.targets.iter().any(|e| {
                    e.enemy
                        && e.center() == p
                        && matches!(t.book.kind(e.object.code), Kind::Lab | Kind::Superweapon)
                        && t.book.level_access(e.object.code) == Some(true)
                        && (e.value > crate::strategic::price(e.stats) || e.technology > 0)
                        && t.intel.knowledge.tech_threat(
                            text(e.object.raw, "owner"),
                            w.frame,
                            t.policy.knobs.get(P::TechnologyPredictionHorizon).max(0) as u32,
                            t.policy
                                .knobs
                                .get(P::TechnologyThreatBeliefBps)
                                .clamp(0, 10000) as u32,
                        )
                })
            });
            let scaled = if tech_target && t.policy.knobs.on("technology") {
                (scaled
                    * t.policy
                        .knobs
                        .get(P::OperationsTechAssaultPct)
                        .clamp(25, 150) as usize
                    / 100)
                    .max(2)
            } else {
                scaled
            };
            // A closed bid still needs a valid allocation for guards and
            // escorts. A cap below two already withdrew the attack permit.
            scaled.clamp(2, gate_cap.max(2))
        };
        op.gate_final = preferred;
        let params = Resources {
            force: available.min(512),
            reference: unit,
            required: preferred,
            guard,
            escort: escort_need,
            prospective: prospective && authorized && available == guard + preferred,
            recruits,
            target: enemy.value.min(12000),
            permit: authorized && (enemy.stranded_power == 0 || projectable >= preferred),
            fighting: op.advancing,
        };
        let Some(report) = params.assign(
            t.policy.algorithms.campaign,
            fields.as_ref().map_or(&[], |s| s.data.as_slice()),
        ) else {
            // A rejected allocation must not reopen the legacy free-column path.
            op.required = op.required.max(1);
            op.pause = true;
            op.event = Some("allocation_rejected");
            return op;
        };
        let split = report.now;
        // An underfunded siege can still keep an assembled column on a
        // separate economic front. Tactical reservations are checked again
        // before a single vehicle can receive this task.
        let pressure = if t.policy.knobs.on("campaign-pressure")
            && !op.advancing
            && !op.halted()
            && phase.permits_pressure(decision.goal)
            && available >= 7
            && split.primary >= 4
            && let (Some(goal), Some(survey), Some(fields)) =
                (enemy.goal, survey.as_ref(), fields.as_ref())
            && let Some(&origin) = positions.iter().take(64).max_by_key(|&&at| {
                (
                    positions.iter().filter(|&&p| p.d(at) <= 144).count(),
                    Reverse(at.d(goal)),
                    Reverse(at),
                )
            }) {
            self.pressure.choose(
                t,
                &pressure::Front {
                    goal,
                    origin,
                    budget: split.primary as i32 * unit,
                    tank,
                    foes: &foes,
                    fields,
                    survey,
                },
            )
        } else {
            None
        };
        let points = fields.map_or_else(Vec::new, |s| s.points);
        let sector = split.sector.and_then(|i| points.get(i).copied());
        let clear = sector.is_some_and(|p| op.ownership(p).is_some_and(|(ours, _)| ours));
        let prepared = split.assault
            || (allowed
                && op.stageable
                && op.pause
                && split.primary.min(projectable) >= op.required);
        let previous = self.stage.filter(|_| {
            self.stage_goal
                .zip(enemy.goal)
                .is_some_and(|(a, b)| a.d(b) <= 324)
        });
        // Preserve an established camp through a short funding interruption.
        // This exception changes only the rally point, never the gate.
        let hold = !prepared
            && allowed
            && op.stageable
            && split.primary.min(projectable) * 3 >= op.required * 2
            && previous.is_some()
            && self
                .stage_ready
                .is_some_and(|f| now.saturating_sub(f) <= 320);
        let staging = enemy
            .goal
            .map(|p| targets::stage(t, survey.as_ref(), p, &foes, prepared, previous, hold));
        let roads = [escort, sector, staging].map(|p| {
            let mut way = survey
                .as_ref()
                .zip(p)
                .map_or_else(Vec::new, |(s, q)| s.route(q).take(128).collect::<Vec<_>>());
            way.reverse();
            way
        });
        self.stage_ready = if prepared {
            Some(now)
        } else if hold && staging == previous {
            self.stage_ready
        } else {
            None
        };
        self.stage_goal = enemy.goal;
        self.stage = staging;
        self.previous = sector;
        op.clear = clear;
        op.staging = staging;
        op.sector = sector;
        op.screened = split.escort > 0 && op.escort_value >= unit * split.escort as i32;
        op.reserve = (split.home + split.escort + split.capture) as i32 * unit;
        op.risk = sector.map_or(0, |p| survey.as_ref().map_or(0, |s| s.risk(p)));
        op.pressure = pressure;
        op.allocation = report;
        op.roads = roads;
        op.points = points;
        op
    }
}

/// The timing-window gate discount every consumer applies. The report stored on
/// the operation directive already carries this value, so the muster count, the
/// operation gate and the director input share one cap.
fn gate_discount_bps(
    policy: &crate::options::Policy,
    timing: &buro_strategy::timing::TimingReport,
) -> u32 {
    if !policy.knobs.on("timing-windows") || timing.gate_discount_bps == 0 {
        return 0;
    }
    let cap = policy.knobs.get(P::TimingGateDiscountCapPct).clamp(0, 30) as u32 * 100;
    timing.gate_discount_bps.min(cap)
}

fn scale_muster_gate(
    need: usize,
    t: &Turn,
    timing: &buro_strategy::timing::TimingReport,
    prediction: &buro_strategy::lanchester::BattlePrediction,
    pomcp: &buro_strategy::pomcp::PomcpPlan,
) -> usize {
    let mut gated = need;
    let disc = gate_discount_bps(&t.policy, timing);
    if disc > 0 {
        gated = (gated * (10_000 - disc as usize) / 10_000).max(2);
    }
    if t.policy.knobs.on("lanchester-power") {
        use buro_strategy::lanchester::Outcome;
        if prediction.outcome == Outcome::Win && prediction.win_prob_bps >= 7_000 {
            gated = (gated * 85 / 100).max(2);
        } else if prediction.outcome == Outcome::Loss && prediction.win_prob_bps <= 3_000 {
            gated = (gated * 125 / 100).min(Resources::MAX_REQUIRED);
        }
    }
    if t.policy.knobs.on("strategic-pomcp")
        && pomcp.simulations > 0
        && let Some(trigger) = pomcp.trigger
    {
        use buro_strategy::{director::StrategicPosture, pomcp::EventTrigger};
        match pomcp.best_root {
            StrategicPosture::Attack if trigger != EventTrigger::None && pomcp.root_value > 0 => {
                gated = (gated * 90 / 100).clamp(2, Resources::MAX_REQUIRED);
            }
            StrategicPosture::Defend | StrategicPosture::Wait
                if matches!(
                    trigger,
                    EventTrigger::BaseUnderAttack
                        | EventTrigger::MajorBattleLoss
                        | EventTrigger::NewEnemyTech
                ) =>
            {
                gated = (gated * 115 / 100).clamp(2, Resources::MAX_REQUIRED);
            }
            _ => {}
        }
    }
    gated
}
