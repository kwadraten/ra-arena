//! Opt-in receding-horizon planning for the 16-frame game interface.
//!
//! Only the first action vector can be bound to this observation. Continuations
//! use this scene's indices as hypotheses. Only semantic hints may cross frames.
//! The original `search` function remains available for baseline comparisons.
use crate::{Act, Algorithm, Battle, Budget, Decision, Point, search};
mod cohesion;
mod engine;
mod evidence;
mod formation;
mod fragments;
pub use fragments::{Fan, Fragments};
mod memory;
mod menu;
mod score;
mod simulation;
#[cfg(test)]
mod tests;

/// Short-lived geometric targets. They grant no movement rights.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub step: Point,
    pub spread: Point,
    pub lead: bool,
    pub can_stop: bool,
}

/// Optional permissions from this observation's existing front assignments.
#[derive(Clone, Copy, Debug, Default)]
pub struct Orders {
    pub post: Option<Point>,
    pub line: Option<Line>,
    pub mutual_fire: bool,
}

/// No protocol aliases. Own IDs are the caller's conservative session tracks.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Track {
    #[default]
    Unknown,
    Own(u64),
    Contact {
        owner: String,
        code: String,
    },
}

/// Opaque continuation for an actor whose root action was actually submitted.
/// The caller must discard the hint if the actor was preempted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hint {
    pub actor: u64,
    frame: u32,
    group: u16,
    squad: u64,
    from: Point,
    action: Remembered,
    following: Option<Remembered>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Remembered {
    Guard,
    Move(Point),
    Target {
        owner: String,
        code: String,
        at: Point,
        through: Option<Point>,
    },
}

/// A stationary shooter's empirical time to the next observable damage.
/// This includes flight time and is not a replacement for the reload period.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Timing {
    pub actor: usize,
    pub target: usize,
    pub earliest: i32,
    pub latest: i32,
    pub delay: i32,
    pub samples: u32,
    pub phase: bool,
}

/// A rules-checked relationship. A same-side row is an uncertain existing
/// link, tested against the alternative in which the subject is independent.
/// Capacity is the safe occupancy, even for units that can overload.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Control {
    pub actor: usize,
    pub target: usize,
    pub range: i32,
    pub reload: i32,
    pub capacity: u8,
    /// A positive value is a maintenance radius, zero means no distance gate.
    pub limit: i32,
}

/// A confirmed reversible transfer within one currently observed side.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Link {
    pub controller: usize,
    pub subject: usize,
    pub limit: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EffectKind {
    /// Vehicle attachment. Host remains free to move and fire.
    Parasite,
    /// The infantry receiver is charged its current HP on contact.
    Bite,
    /// Naval grapple. Threshold is checked before each periodic impact.
    Grapple {
        elite: bool,
    },
    Lift,
    Erase,
    Frenzy,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Effect {
    pub actor: usize,
    pub target: usize,
    pub kind: EffectKind,
    pub range: i32,
    pub reload: i32,
    pub delay: i32,
    pub duration: i32,
    pub damage: i32,
}

/// Unmodified incoming damage on an eligible host, before armor scaling.
/// This is a suppression threshold comparison, not extra hit damage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Receiver {
    pub actor: usize,
    pub target: usize,
    pub raw: i32,
    pub sonic: bool,
}

/// A ground vehicle's approximate chassis turn rate (1/256 revolution per
/// frame), previous visible cell and first possible passive target scan.
/// Zero rate or no previous cell makes no claim about a hidden direction.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Drive {
    pub actor: usize,
    pub rot: i32,
    pub from: Option<Point>,
    pub earliest: i32,
    pub latest: i32,
}

/// Optional reload hypotheses, never presented as observed engine state.
/// A move after a submitted shot must not guarantee an immediate new volley.
/// A compatible health drop may imply an enemy reload. A projected incoming
/// hit based on sustained aim is weaker than an observed projectile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cadence {
    Ordered {
        actor: usize,
        ready: i32,
    },
    Damage {
        actor: usize,
        target: usize,
        ready: i32,
    },
    Aiming {
        actor: usize,
        target: usize,
        ready: i32,
        remaining: i32,
    },
}

/// Public functions of bodies present in this scene. Never taken from an
/// opponent's production queue, orders, hidden script or AI team membership.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectiveKind {
    Miner,
    Factory,
    Generator,
    Defense,
    Asset,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Objective {
    pub actor: usize,
    pub kind: ObjectiveKind,
}

/// Optional observation-specific evidence, separate from the base snapshot.
/// All actor and target indices use the current `Battle.actors` order. Distances
/// use 256 units per map cell and time uses game frames.
#[derive(Clone, Debug)]
pub struct Context {
    pub frame: u32,
    /// Empty disables reuse. Otherwise one track per actor, including sinks.
    pub tracks: Vec<Track>,
    pub previous: Vec<Hint>,
    /// Direct (shooter, enemy) attacks still being pursued under a prior
    /// accepted order. This is an equivalence preference, never a new action
    /// or credit for an unobserved hit. Duplicate actors are ignored.
    pub sustained: Vec<(usize, usize)>,
    /// Relative support for nearest, focused, hold and kite responses.
    pub weights: [u16; 4],
    pub timing: Vec<Timing>,
    /// (shooter, target, estimated flight frames at the observed distance).
    /// Rules-derived direct hits only, 1..=128. A valid empirical clock
    /// already includes flight and takes priority over this estimate.
    pub flight: Vec<(usize, usize, i32)>,
    pub fragments: Vec<Fragments>,
    /// (possible hostile shooter, own target, remaining flight frames).
    /// At most one unambiguous 1..=48-frame hypothesis per shooter.
    /// Only adverse replies attach a public projectile to this pair.
    pub incoming: Vec<(usize, usize, i32)>,
    pub controls: Vec<Control>,
    pub links: Vec<Link>,
    pub effects: Vec<Effect>,
    /// (vehicle parasite actor, configured suppression threshold).
    pub suppression: Vec<(usize, i32)>,
    pub receivers: Vec<Receiver>,
    /// Air-eligible ordinary fire against a currently lifted target. Without
    /// an explicit row a ground-only attack cannot hit a raised vehicle.
    pub lift_hits: Vec<(usize, usize, crate::Hit)>,
    /// Directed, known impassable pursuit approaches. A current shot in
    /// range does not require walking the blocked approach.
    pub blocked: Vec<(usize, usize)>,
    /// Airborne bodies do not block ground movement.
    pub flying: Vec<usize>,
    /// First-contact readiness uncertainty, in frames from now. Keep an
    /// immediate-fire branch even when a late acquisition is plausible.
    pub acquisition: Vec<(usize, i32)>,
    /// Own units with a recent heading change and no confirmed shot.
    pub turning: Vec<usize>,
    pub drives: Vec<Drive>,
    /// Optional per-vehicle overrides for the first four intervals
    /// between rounds. -1 means use the midpoint of the stock interval.
    pub burst_delays: Vec<(usize, [i32; 4])>,
    pub cadence: Vec<Cadence>,
    pub repair: Vec<usize>,
    pub objectives: Vec<Objective>,
    pub doctrine: bool,
    /// Caller-owned squad identity for this observation. Zero means unknown.
    pub squads: Vec<u64>,
    pub orders: Vec<Orders>,
    pub fire_cycles: bool,
    /// Units which may leave danger but should never be used as a shield.
    pub protected: Vec<usize>,
    pub formation: bool,
    /// Nearby hostile infantry count that opens multiple crush candidates.
    pub crush_crowd_min: i32,
    /// Enemy infantry health ratio over one friendly firing interval that
    /// marks the crowd as too dense to shoot down efficiently.
    pub crush_overload_pct: i32,
    /// Local radius in internal distance units for counting the infantry crowd.
    pub crush_radius: i32,
    pub multistep: bool,
    pub joint: bool,
    pub adversarial: bool,
    pub reuse: bool,
    /// Re-evaluate the old T+16/T+32 pair as today's root/next candidate.
    /// With this off, reuse proposes only the first action as a constant.
    pub shift: bool,
    pub adaptive: bool,
    /// Use the full caller allowance to scale work in dense encounters.
    pub scale: bool,
}
impl Default for Context {
    fn default() -> Self {
        Self {
            frame: 0,
            tracks: vec![],
            previous: vec![],
            sustained: vec![],
            weights: [4, 4, 2, 2],
            timing: vec![],
            flight: vec![],
            fragments: vec![],
            incoming: vec![],
            controls: vec![],
            links: vec![],
            effects: vec![],
            suppression: vec![],
            receivers: vec![],
            lift_hits: vec![],
            blocked: vec![],
            flying: vec![],
            acquisition: vec![],
            turning: vec![],
            drives: vec![],
            burst_delays: vec![],
            cadence: vec![],
            repair: vec![],
            objectives: vec![],
            doctrine: true,
            squads: vec![],
            orders: vec![],
            fire_cycles: true,
            protected: vec![],
            formation: true,
            crush_crowd_min: 4,
            crush_overload_pct: 200,
            crush_radius: 12 * crate::SCALE,
            multistep: true,
            joint: true,
            adversarial: true,
            reuse: true,
            shift: true,
            adaptive: true,
            scale: true,
        }
    }
}

/// Nodes count candidate schedules and responses count scored branches, even
/// when two replies share a rollout. Projected events never confirm an order.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Stats {
    pub cap: usize,
    pub branches: usize,
    pub joint: usize,
    pub followups: usize,
    pub depth: usize,
    /// Current, unique, still-admissible semantic proposals included in the
    /// seed vector, including those already equal to the scripted action.
    pub reused: usize,
    /// Distinct second actions from the previous forecast retested together
    /// with their first action under the new observation.
    pub continued: usize,
    /// Rebound current actions and distinct two-action continuations which
    /// match the selected path. Neither implies execution or success.
    pub kept: usize,
    pub kept_continuations: usize,
    /// Current menu matches, then matches in the best root. Neither
    /// implies the caller actually refrained from issuing a new order.
    pub sustained_eligible: usize,
    pub sustained_chosen: usize,
    pub duplicates: usize,
    pub conflicts: usize,
    /// Actors reassigned to a distinct move on the first seed.
    pub rerouted: usize,
    /// No conflict-free seed exists in this actor-restricted portfolio.
    pub forced_overlap: bool,
    pub cache_hits: usize,
    pub calibrated: usize,
    /// New modeled delayed volleys and already airborne hypotheses.
    pub delayed: usize,
    pub incoming: usize,
    pub controls: usize,
    pub releases: usize,
    pub effects: usize,
    pub suppressions: usize,
    pub suppressed_losses: usize,
    pub fragments: usize,
    pub quarry: usize,
    pub regroups: usize,
    pub reliefs: usize,
    pub retreats: usize,
    /// Unique rotation proposals scored, selected pairs, and selected pairs
    /// whose relief survived a projected volley that hit the exposed unit
    /// under the same opponent response in the scripted counterfactual.
    pub rotations: usize,
    pub unsupported_fire_cost: i64,
    pub cohesion: [[usize; 2]; 2],
    /// Distinct joint roots evaluated for advance, fan-out and wait.
    pub march: [usize; 3],
    pub rotated: usize,
    pub screened: usize,
    /// Best fully evaluated path proposed by the dedicated formation pass.
    /// Such a path may schedule an exchange at T+16, not necessarily now.
    pub rotation_score: Option<i64>,
    /// Proposal family that introduced the winning schedule.
    pub winner: &'static str,
    pub worst: Option<i64>,
    pub mean: Option<i64>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Forecast {
    pub decision: Decision,
    /// Disjoint (departing actor, relief actor) pairs at the current decision.
    /// A caller should commit or preempt both orders together.
    pub handoffs: Vec<(usize, usize)>,
    /// Indices whose stationary Guard simulation needs a Stop, not area patrol.
    pub brakes: Vec<usize>,
    pub next: Vec<Act>,
    pub later: Vec<Act>,
    pub hints: Vec<Hint>,
    pub stats: Stats,
}

/// Preserve the legacy planner for non-asymmetric algorithms and zero budgets.
pub fn plan(b: &Battle, cfg: Budget, context: &Context) -> Result<Forecast, &'static str> {
    if cfg.algorithm != Algorithm::Asymmetric || cfg.nodes == 0 {
        return baseline(b, cfg);
    }
    if cfg.free > 8 || cfg.nodes > 4096 {
        return Err("budget");
    }
    let evidence = evidence::Evidence::new(b, context)?;
    engine::run(&evidence, cfg)
}

fn baseline(b: &Battle, cfg: Budget) -> Result<Forecast, &'static str> {
    let decision = search(b, cfg)?;
    Ok(Forecast {
        next: decision.plan.clone(),
        later: decision.plan.clone(),
        decision,
        stats: Stats {
            cap: cfg.nodes,
            ..Stats::default()
        },
        ..Forecast::default()
    })
}
