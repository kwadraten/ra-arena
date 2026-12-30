//! Bind search indices to a single observation. Plans never authorize future
//! actions. Only continuations whose first action survived arbitration persist.
use super::*;
use crate::execute::resolve;
use buro_search::{
    Algorithm, Budget, Decision,
    planning::{self as p, Hint},
};
use serde_json::{Value, json};

mod cadence;
mod context;
pub(super) use cadence::History;
mod relief;
pub(super) use relief::Relief;
mod steps;
#[cfg(test)]
mod tests;
use context::evidence;
#[derive(Clone, Copy)]
pub(super) struct Support {
    group: u32,
    goal: Cell,
    peer: Actor,
    hp: i32,
}
/// A reserve already facing a threat to a nearby squadmate should have a
/// legal combat menu even if the group is travelling to another rally point.
pub(super) fn cover(
    t: &Turn,
    tasks: &Activity,
    id: Actor,
    u: Object,
    order: crate::fronts::Assignment,
    choice: OptionHit,
) -> Option<Support> {
    use crate::fronts::Role;
    let group = order.group?;
    if !t.policy.knobs.on("squads")
        || !matches!(order.role, Role::Rally | Role::Cover)
        || !choice.t.enemy
        || choice.t.stats.building
        || choice.h.damage <= 0
        || choice.d < choice.h.min
        || u.hp.is_some_and(|n| n < 45)
    {
        return None;
    }
    // A unit at the back of the formation can join a fight in the next
    // three decisions. Bound the detour and never convert a rally into a
    // long pursuit of a distant target on another front.
    let support = if t.policy.knobs.on("support-window") {
        let s = t.book.profile(u);
        let approach = (s.speed * 48).clamp(0, 4 * SCALE);
        if choice.d > choice.h.range && !s.air && !s.naval {
            let end = choice.t.center();
            let (dx, dy) = (end.0 - u.pos.0, end.1 - u.pos.1);
            let n = dx.abs().max(dy.abs());
            for k in 1..n.min(6) {
                let at = Cell(u.pos.0 + dx * k / n, u.pos.1 + dy * k / n);
                if t.map.visible(at) && !t.map.walk(at) {
                    return None;
                }
                if point(at).distance(point(end)) <= choice.h.range {
                    break;
                }
            }
        }
        approach
    } else {
        2 * SCALE
    };
    if choice.d > choice.h.range + support {
        return None;
    }
    let peer = tasks
        .assignments
        .iter()
        .filter_map(|(&peer, assignment)| {
            if peer == id || assignment.group != Some(group) {
                return None;
            }
            let friend = t.ids.get(peer)?;
            if friend.pos.d(u.pos) > 36 {
                return None;
            }
            let hit = choice.t.stats.hit(&t.book.profile(friend));
            let gap = point(friend.pos).distance(point(choice.t.center()));
            (hit.damage > 0 && !hit.suicide && (hit.min..=hit.range + SCALE).contains(&gap))
                .then_some((gap, peer))
        })
        .min()?
        .1;
    Some(Support {
        group,
        peer,
        goal: order.goal,
        hp: u.hp?,
    })
}

/// Preserve a confirmed attack order for two decisions through a transient
/// group split. Neither the current grouping nor any protocol alias is
/// overridden. Recheck the offered target, role, member and path each time.
pub(super) fn maintain(
    combat: &Combat,
    t: &Turn,
    tasks: &Activity,
    id: Actor,
    u: Object,
    mut order: crate::fronts::Assignment,
    choice: OptionHit,
) -> bool {
    let Some(last) = combat.last.get(&id) else {
        return false;
    };
    let Some(old) = last.support else {
        return false;
    };
    if !t.policy.knobs.on("support-window")
        || !matches!(t.w.frame.checked_sub(last.frame), Some(16 | 32))
        || last.kind != "attack"
        || last.rider.as_ref() != tasks.riders.get(&id)
        || last
            .contact(t.intel.targets.iter().copied())
            .is_none_or(|q| q.object.id != choice.t.object.id)
        || choice.t.center() != last.pos
        || order.group.is_none()
        || order.group == Some(old.group)
        || old.goal.d(order.goal) > 16
        || u.hp.is_none_or(|n| n < old.hp)
        || t.ids.elapsed != 16
        || !t.ids.previous.contains_key(&id)
        || !t.ids.previous.contains_key(&old.peer)
    {
        return false;
    }
    order.group = Some(old.group);
    cover(t, tasks, id, u, order, choice).is_some_and(|s| s.peer == old.peer)
}
pub(super) use context::special;

pub(super) fn winding_up(combat: &Combat, t: &Turn, f: &Fighter) -> bool {
    if t.policy.budget.algorithm != Algorithm::Asymmetric
        || !t.policy.knobs.on("planning")
        || !t.policy.knobs.on("timing")
        || f.stats.air
        || f.stats.primary.effect != Effect::Damage
    {
        return false;
    }
    let Some(c) = combat.last.get(&f.id) else {
        return false;
    };
    if c.aim.is_none()
        || !c.fired
        || c.kind != "attack"
        || t.w.frame.checked_sub(c.frame) != Some(16)
    {
        return false;
    }
    let Some(q) = c.contact(f.targets.iter().filter(|x| x.h.damage > 0).map(|x| x.t)) else {
        return false;
    };
    q.object.hp == c.aim && (!q.stats.building || combat.fire.settling(f.id, q))
}
pub(super) use steps::{clear, rank_steps};

pub(super) struct Inputs<'i, 'w, 'a> {
    pub turn: &'i Turn<'w, 'a>,
    pub tasks: &'i Activity,
    pub slots: &'i [&'i Fighter<'a>],
    pub objects: &'i [Object<'a>],
    pub profiles: &'i [Stats],
}
/// Local to this observation. The alias is used only to reject a
/// conflicting order during the current execution arbitration.
struct RetainedAttack {
    alias: String,
    alternatives: Vec<String>,
}
impl RetainedAttack {
    fn uninterrupted(&self, orders: &[String]) -> bool {
        !orders.iter().any(|o| {
            self.alternatives.contains(o)
                || o.starts_with("r:") && o.split(':').nth(3) == Some(self.alias.as_str())
        })
    }
}
#[derive(Default)]
pub struct Trace {
    pub(super) pursuit: pursuit::Counts,
    pub(super) fire: fire::Trace,
    pub(super) disengage: Vec<disengage::Record>,
    pub(super) exit_cover: Vec<disengage::Cover>,
    scenes: Vec<Value>,
    pending: Vec<(String, Hint)>,
    pairs: Vec<[(Actor, String); 2]>,
    members: BTreeSet<Actor>,
    sent: usize,
    retained: usize,
    held: BTreeMap<String, RetainedAttack>,
    preserved: Vec<[u64; 2]>,
    preserved_hints: usize,
}
impl Trace {
    pub(super) fn paired(&self, id: Actor) -> bool {
        self.members.contains(&id)
    }
    /// A healthy replacement already following this exact target does
    /// not need another attack order. Never extend this to a fresh move,
    /// an uncertain contact, or the wounded member's withdrawal.
    pub(super) fn continue_helper(
        &mut self,
        t: &Turn,
        f: &Fighter,
        target: Target,
        cmd: &Command,
        key: &str,
    ) -> bool {
        if cmd.kind != "attack"
            || cmd.owner.is_empty()
            || t.ids.elapsed != 16
            || t.w.frame.checked_sub(cmd.frame) != Some(16)
            || !t.ids.previous.contains_key(&f.id)
            || !t.policy.knobs.on("memory")
            || !t.policy.knobs.on("reuse")
            || !self.pairs.iter().any(|p| p[1].0 == f.id && p[1].1 == key)
            || !target.enemy
            || !cmd.same(target)
            || t.intel
                .targets
                .iter()
                .filter(|&&q| cmd.same(q))
                .take(2)
                .count()
                != 1
        {
            return false;
        }
        self.held.insert(
            key.to_owned(),
            RetainedAttack {
                alias: f.u.id.to_owned(),
                alternatives: t.w.actions(f.u).map(|a| text(a, "id").to_owned()).collect(),
            },
        );
        true
    }
    fn active(&self, pair: &[(Actor, String); 2], orders: &[String]) -> bool {
        orders.contains(&pair[0].1)
            && (orders.contains(&pair[1].1)
                || self
                    .held
                    .get(&pair[1].1)
                    .is_some_and(|h| h.uninterrupted(orders)))
    }
    pub(super) fn submitted(&mut self, orders: &[String]) -> BTreeMap<Actor, Hint> {
        self.pursuit.submitted(orders);
        for row in &mut self.disengage {
            row.submitted(orders);
        }
        for row in &mut self.exit_cover {
            row.data["accepted"] = json!(row.keys.iter().filter(|k| orders.contains(k)).count());
        }
        self.sent = self
            .pairs
            .iter()
            .filter(|pair| pair.iter().all(|(_, key)| orders.contains(key)))
            .count();
        self.preserved = self
            .pairs
            .iter()
            .filter(|p| !orders.contains(&p[1].1) && self.active(p, orders))
            .map(|p| [p[0].0.0, p[1].0.0])
            .collect();
        self.preserved_hints = 0;
        self.retained = 0;
        let mut accepted = BTreeMap::new();
        for (key, hint) in self.pending.drain(..) {
            if orders.contains(&key) {
                self.retained += 1;
            } else if self.fire.retained(Actor(hint.actor), &key)
                || self.preserved.iter().any(|p| p[1] == hint.actor) && self.held.contains_key(&key)
            {
                self.preserved_hints += 1;
            } else {
                continue;
            }
            accepted.insert(Actor(hint.actor), hint);
        }
        accepted
    }
    pub fn diagnostic(&self) -> Option<Value> {
        let effort = self.pursuit.diagnostic();
        (!self.scenes.is_empty() || effort.is_some() || !self.disengage.is_empty() || !self.exit_cover.is_empty()).then(|| {
            let mut diag = json!({"scenes":self.scenes,"hintsKept":self.retained,
            "pairedOrders":self.sent,"pairedRetained":self.preserved,"hintsRetained":self.preserved_hints,"pairs":self.pairs.iter().map(|pair|
                [pair[0].0.0,pair[1].0.0]).collect::<Vec<_>>() });
            self.fire.diagnostic(&mut diag);
            if let Some(value) = effort {
                diag["pursuit"] = value;
            }
            if !self.exit_cover.is_empty() {
                diag["exitCover"]=json!(self.exit_cover.iter().map(|e|&e.data).collect::<Vec<_>>());
            }
            if !self.disengage.is_empty() {
                diag["disengage"] = json!(
                    self.disengage
                        .iter()
                        .map(disengage::Record::diagnostic)
                        .collect::<Vec<_>>()
                );
            }
            diag
        })
    }
}
impl Report {
    #[cfg(test)]
    pub fn resolve(&self, w: &World, plan: Plan) -> Vec<String> {
        self.resolve_by(w, plan, |trial| resolve(w, trial))
    }

    pub(crate) fn resolve_by<'a>(
        &self,
        w: &World,
        mut plan: Plan<'a>,
        mut select: impl FnMut(Plan<'a>) -> Vec<String>,
    ) -> Vec<String> {
        if self.forecast.pairs.is_empty() && self.forecast.exit_cover.is_empty() {
            return select(plan);
        }
        // A higher-priority order, a route adjustment or an exhausted command
        // budget can break the pair. Reallocate the slot to the remaining plan.
        for _ in 0..self.forecast.pairs.len() + self.forecast.exit_cover.len() {
            let orders = select(plan.clone());
            let mut remove = BTreeSet::new();
            for cover in &self.forecast.exit_cover {
                if !cover.accepted(&orders) && cover.keys.iter().any(|k| orders.contains(k)) {
                    remove.extend(&cover.keys);
                }
            }
            for pair in &self.forecast.pairs {
                if (orders.contains(&pair[0].1) || orders.contains(&pair[1].1))
                    && !self.forecast.active(pair, &orders)
                {
                    remove.insert(&pair[0].1);
                    remove.insert(&pair[1].1);
                }
            }
            if remove.is_empty() {
                return orders;
            }
            plan.retain(|&(_, intent)| {
                resolve(w, vec![(0, intent)])
                    .first()
                    .is_none_or(|k| !remove.contains(k))
            });
        }
        select(plan)
    }
}

pub(super) fn solve(
    combat: &Combat,
    b: &Battle,
    budget: Budget,
    input: &Inputs,
    bindings: &mut [Bindings],
    out: &mut Trace,
) -> Result<Decision, &'static str> {
    if !input.turn.policy.knobs.on("planning") || budget.algorithm != Algorithm::Asymmetric {
        return search(b, budget);
    }
    let cx = evidence(combat, b, input);
    let f = p::plan(b, budget, &cx)?;
    // AreaGuard can chase. Bind a one-step brake before recording the
    // arbitration key so the simulation and the command describe one hold.
    for &i in &f.brakes {
        let Some((_, Intent::Stance(u, kind))) =
            bindings[i].iter_mut().find(|(act, _)| *act == Act::Guard)
        else {
            return Err("unbound brake");
        };
        if !u.can("stop") {
            return Err("illegal brake");
        }
        *kind = "stop";
    }
    let stat = &f.stats;
    let mut diag = json!({"requested":budget.nodes,"nodes":f.decision.nodes,"free":f.decision.free.len(),"cap":stat.cap,"branches":stat.branches,"depth":stat.depth,"followups":stat.followups,
        "joint":stat.joint,"cache":stat.cache_hits,"duplicates":stat.duplicates,"conflicts":stat.conflicts,
        "rerouted":stat.rerouted,"forcedOverlap":stat.forced_overlap,
        "reused":stat.reused,"continued":stat.continued,"kept":stat.kept,"keptContinuations":stat.kept_continuations,"timing":stat.calibrated,"controls":stat.controls,
        "releases":stat.releases,"effects":stat.effects,"delayed":stat.delayed,"incoming":stat.incoming,"mean":stat.mean,"worst":stat.worst,
        "doctrine":[stat.quarry,stat.regroups,stat.reliefs,stat.retreats],
        "rotations":stat.rotations,"rotated":stat.rotated,"screened":stat.screened});
    diag["march"] = json!(stat.march);
    if !f.brakes.is_empty() {
        diag["brakes"] = json!(f.brakes);
    }
    diag["unsupportedFireCost"] = json!(stat.unsupported_fire_cost);
    diag["squadPosition"] = json!(stat.cohesion[0]);
    diag["mutualFire"] = json!(stat.cohesion[1]);
    if stat.sustained_eligible > 0 {
        diag["sustainedEligible"] = json!(stat.sustained_eligible);
        diag["sustainedChosen"] = json!(stat.sustained_chosen);
    }
    let mut roots = BTreeMap::new();
    for (i, act) in f.decision.plan.iter().enumerate() {
        let intent = bindings[i]
            .iter()
            .find(|(a, _)| a == act)
            .map(|x| x.1)
            .ok_or("unbound root")?;
        if let Some(k) = resolve(input.turn.w, vec![(0, intent)]).pop() {
            roots.insert(input.slots[i].id, k);
        }
    }
    for &(i, j) in &cx.sustained {
        let id = input.slots[i].id;
        if f.decision.plan[i] == Act::Pursue(j)
            && let Some(key) = roots.get(&id)
        {
            out.fire.chosen.insert(id, key.clone());
        }
    }
    for (i, &act) in f.decision.plan.iter().enumerate() {
        let unit = input.slots[i];
        if let Act::Pursue(j) = act
            && input.profiles[j].building
            && winding_up(combat, input.turn, unit)
            && let Some(q) = input.turn.intel.by_id(input.objects[j].id)
            && combat.fire.settling(unit.id, q)
            && let Some(key) = roots.get(&unit.id)
        {
            out.fire.first.insert(unit.id, key.clone());
        }
    }
    for &(a, j) in &f.handoffs {
        let pair = [input.slots[a].id, input.slots[j].id];
        if !pair.iter().all(|id| roots.contains_key(id)) {
            return Err("unbound rotation");
        }
        out.members.extend(pair);
        out.pairs.push(pair.map(|id| (id, roots[&id].clone())));
    }
    if input.turn.policy.record_economy {
        diag["groups"] = json!(&cx.squads[..b.menus.len()]);
        diag["known"] = json!([
            cx.controls.len(),
            cx.effects.len(),
            cx.timing.len(),
            cx.previous.len()
        ]);
        diag["weights"] = json!(cx.weights);
        diag["winner"] = json!(stat.winner);
        if !cx.fragments.is_empty() {
            diag["fragmentHits"] = json!(stat.fragments);
        }
        if !cx.cadence.is_empty() {
            diag["cadence"] = json!(
                cx.cadence
                    .iter()
                    .map(|r| match r {
                        p::Cadence::Ordered { actor, ready } => json!(["order", actor, ready]),
                        p::Cadence::Damage {
                            actor,
                            target,
                            ready,
                        } => json!(["loss", actor, target, ready]),
                        p::Cadence::Aiming {
                            actor,
                            target,
                            ready,
                            remaining,
                        } => json!(["aim", actor, target, ready, remaining]),
                    })
                    .collect::<Vec<_>>()
            );
        }
        if !cx.suppression.is_empty() {
            diag["suppression"] = json!([stat.suppressions, stat.suppressed_losses]);
        }
        diag["scores"] = json!([
            f.decision.script_score,
            f.decision.score,
            stat.rotation_score
        ]);
        // Current order and two hypotheses. Coordinates are from this legal
        // observation, never persistent target aliases or hidden handles.
        let order = |a: Act| match a {
            Act::Pursue(j) => {
                let u = input.objects[j];
                json!(["attack", u.pos.0, u.pos.1, u.code])
            }
            Act::Guard => json!(["guard"]),
            Act::Move(to) => json!(["move", to.0 / SCALE, to.1 / SCALE]),
            Act::Cross(_, to) => json!(["cross", to.0 / SCALE, to.1 / SCALE]),
        };
        diag["schedule"] = json!(
            input
                .slots
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    (
                        s.id.0,
                        b.actors[i].ready,
                        [f.decision.plan[i], f.next[i], f.later[i]].map(order),
                    )
                })
                .collect::<Vec<_>>()
        );
        if !cx.acquisition.is_empty() {
            diag["firstContact"] = json!(cx.acquisition);
        }
        if !cx.turning.is_empty() {
            diag["turning"] = json!(cx.turning);
        }
        if !cx.drives.is_empty() {
            diag["drives"] = json!(
                cx.drives
                    .iter()
                    .map(|d| {
                        (
                            d.actor,
                            d.rot,
                            d.from.map(|q| [q.0 / SCALE, q.1 / SCALE]),
                            d.earliest,
                            d.latest,
                        )
                    })
                    .collect::<Vec<_>>()
            );
        }
        if !f.handoffs.is_empty() {
            diag["handoffs"] = json!(
                f.handoffs
                    .iter()
                    .map(|&(i, j)| [i, j].map(|k| {
                        let u = input.slots[k].u;
                        (
                            input.slots[k].id.0,
                            u.code,
                            u.pos.0,
                            u.pos.1,
                            u.hp,
                            format!("{:?}", f.decision.plan[k]),
                        )
                    }))
                    .collect::<Vec<_>>()
            );
        }
    }
    out.scenes.push(diag);
    for hint in f.hints {
        if let Some(key) = roots.get(&Actor(hint.actor)) {
            out.pending.push((key.clone(), hint));
        }
    }
    Ok(f.decision)
}
