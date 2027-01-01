//! Infantry stance and bounded preservation. The public "deploy" order toggles.
//! A lost move menu is circumstantial evidence, never a deployment-state bit.
use crate::{
    combat::{Activity, Turn, combatant},
    execute::{Dispatch, Intent, Issued, Plan},
    params::P,
    rules::Stats,
    world::{Cell, Object, list, num, text},
};
use buro_tasks::Actor;
use serde_json::Value;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

const MAX_ACTIVE: usize = 8;
const DELAY: u32 = 32;
/// The rifle line and its defensive posts must both allow the infantry
/// animation to finish before requesting the next toggle.
pub(crate) const TURN: u32 = 64;

#[derive(Clone, Copy)]
enum State {
    Setting {
        at: u32,
        pos: Cell,
        stationary: u8,
    },
    Releasing {
        at: u32,
    },
    Saving {
        at: u32,
        from: Cell,
        goal: Cell,
        quiet: u8,
        seen: bool,
    },
    Wait {
        until: u32,
    },
}

#[derive(Clone, Copy)]
struct Attempt {
    actor: Actor,
    frame: u32,
    next: State,
    goal: Option<Cell>,
}

#[derive(Default)]
pub struct Posture {
    frame: Option<u32>,
    states: BTreeMap<Actor, State>,
    requests: Vec<Attempt>,
    fields: BTreeMap<Cell, (u32, u32, i32)>,
}

pub(crate) fn reserved(id: Actor, u: Object, tasks: &Activity, out: &Plan) -> bool {
    !tasks.free_for_front(id)
        || tasks.riders.contains_key(&id)
        || out.iter().any(|(_, intent)| match intent {
            Intent::Offered(a) => text(a, "unit") == u.id || text(a, "target") == u.id,
            Intent::Route(o, ..) | Intent::Stance(o, ..) | Intent::Shell(o, _) => o.id == u.id,
            Intent::Interact(o, _, t) => o.id == u.id || t.id == u.id,
            Intent::Drop(..) => false,
        })
}

fn mobile(t: &Turn, u: Object) -> bool {
    t.w.actions(u)
        .any(|a| text(a, "kind") == "move" && Cell::at(a).is_some_and(|p| u.pos.d(p) == 1))
}

fn within(a: Cell, b: Cell, r: i32) -> bool {
    i64::from(a.d(b)) * 256 * 256 <= i64::from(r) * i64::from(r)
}

/// Include the fringe cell for both immediate evacuation and later routes.
fn field_reach(s: &Stats) -> i32 {
    s.deployed.radius / buro_search::SCALE + 1
}

fn clear_zone(t: &Turn, u: Object, s: Stats, field: bool, evacuate: bool) -> bool {
    let r = if field {
        field_reach(&s)
    } else {
        ((s.deployed.radius.max(s.deployed.range) + 255) / 256).clamp(1, 32) + 3
    };
    let affected = |p: Cell| p.d(u.pos) <= r * r;
    let w = t.w;
    // The field persists after an order. Decline shared fronts, ore and bases.
    w.view["allies"].is_array()
        && list(w.view, "allies").is_empty()
        && !w.units.iter().any(|o| {
            o.id != u.id
                && affected(o.pos)
                && !(field && evacuate && crate::economy::TANK.contains(&o.code))
                && !(field && t.book.known(o.code) && t.book.profile(*o).rad_immune())
        })
        && !w.bases.iter().any(|b| affected(b.pos))
        && !w
            .targets
            .values()
            .any(|o| !w.enemy(o.id) && affected(o.pos))
        && !w.ores.iter().any(|(p, _)| affected(*p))
}

/// Squared cells at which a tank that could run over a deployed soldier keeps
/// him on his feet. At home he shoots three times as well lying down, and the
/// tanks stop at their own range to fire, so only those almost on him count.
const CRUSH: i32 = 16;
const CRUSH_HOME: i32 = 4;
/// Squared cells around an own house that count as home.
const HOME: i32 = 100;

fn crush_reach(home: bool) -> i32 {
    if home { CRUSH_HOME } else { CRUSH }
}

fn wants(t: &Turn, u: Object, s: Stats, evacuate: bool) -> bool {
    let slot = s.deployed;
    if !s.deployer
        || !s.deploy_fire
        || slot.range <= 0
        || slot.base <= 0
        || slot.reload <= 0
        || !matches!(u.hp, Some(40..=100))
        || crate::knowledge::posture_unit(u.code).is_none()
        || u.category != "infantry"
    {
        return false;
    }
    let area = crate::knowledge::posture_unit(u.code) == Some(crate::knowledge::PostureUnit::Deso);
    let field = if area && slot.radiates() && t.policy.knobs.on("field-exposure") {
        t.book.radiation.as_ref()
    } else {
        None
    };
    if area
        && (slot.rad_level <= 0
            || slot.radius == 0
            || !clear_zone(t, u, s, field.is_some(), evacuate))
        || !area && (slot.rad_level > 0 || slot.radius > 128)
    {
        return false;
    }
    let reach = crush_reach(
        !area
            && t.policy.knobs.on("stand-fast")
            && t.w.bases.iter().any(|b| b.pos.d(u.pos) <= HOME),
    );
    let mut count = 0;
    let mut exposure = 0i64;
    let mut infantry = 0;
    let mut armor = 0;
    for e in t.intel.targets.iter().filter(|e| e.enemy) {
        let d = u.pos.d(e.object.pos);
        if !e.stats.air
            && d <= reach.max(4)
            && (e.stats.crushes(&s, true) || d <= 4 && e.stats.crushes(&s, false))
        {
            return false;
        }
        if let Some(rad) = field {
            if !t.book.known(e.object.code) || !matches!(e.object.category, "vehicle" | "infantry")
            {
                continue;
            }
            let damage = rad.exposure(slot, &e.stats, d);
            if damage <= 0 {
                continue;
            }
            count += 1;
            armor += usize::from(crate::economy::TANK.contains(&e.object.code));
            if e.object.category == "infantry" && within(u.pos, e.object.pos, slot.range) {
                infantry += 1;
            }
            if e.stats.full > 0 && e.stats.cost_known && e.stats.price > 0 {
                let hp = i64::from(e.stats.full) * i64::from(e.object.hp.unwrap_or(100)) / 100;
                exposure +=
                    i64::from(e.stats.price) * i64::from(damage).min(hp) / i64::from(e.stats.full);
            }
            continue;
        }
        if !t.book.known(e.object.code)
            || !within(u.pos, e.object.pos, slot.range)
            || within(u.pos, e.object.pos, slot.min.saturating_sub(1).max(0))
            || (if e.stats.air { !slot.air } else { !slot.ground })
            || slot.damage(&e.stats) <= 0
        {
            continue;
        }
        if !area
            && slot.radius > 0
            && (t
                .w
                .units
                .iter()
                .chain(&t.w.bases)
                .any(|ally| ally.pos.d(e.object.pos) <= 1)
                || list(t.w.view, "allies")
                    .iter()
                    .any(|ally| Cell::at(ally).is_none_or(|p| p.d(e.object.pos) <= 1)))
        {
            continue;
        }
        let target = match crate::knowledge::posture_unit(u.code) {
            Some(crate::knowledge::PostureUnit::Ggi) => {
                e.stats.air || matches!(e.object.category, "vehicle" | "aircraft")
            }
            Some(crate::knowledge::PostureUnit::Rifle) => {
                !e.stats.air
                    && (s.primary.range < slot.range
                        && !within(u.pos, e.object.pos, s.primary.range)
                        || i64::from(slot.damage(&e.stats)) * i64::from(s.primary.reload)
                            > i64::from(s.primary.damage(&e.stats)) * i64::from(slot.reload))
            }
            Some(crate::knowledge::PostureUnit::Deso) => e.object.category == "infantry",
            None => false,
        };
        count += usize::from(target);
    }
    if field.is_some() {
        // Avoid wasting a stance change on incidental damage to passing armor.
        if evacuate && armor < 3 {
            return false;
        }
        return infantry >= 3
            || count >= 3
                && s.cost_known
                && s.price > 0
                && exposure * 100
                    >= i64::from(s.price) * i64::from(t.policy.knobs.get(P::PostureRadReturnPct));
    }
    count >= if area { 3 } else { 1 }
}

fn danger(t: &Turn, s: &Stats, p: Cell) -> i32 {
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy)
        .map(|e| {
            let hit = e.stats.hit(s);
            if hit.damage <= 0 || !within(p, e.object.pos, hit.range.saturating_add(256)) {
                return 0;
            }
            let proximity = 256 - p.d(e.object.pos).min(255);
            hit.damage.min(10000) + proximity
        })
        .take(64)
        .sum()
}

fn save(u: Object) -> bool {
    matches!(u.hp, Some(1..=18))
        || matches!(u.hp, Some(1..=50)) && num(u.raw, "veterancy").is_some_and(|v| v > 0)
}

/// Private post-arbitration diagnostic only. Nearby injuries are not proof
/// of deployment, who caused damage, or a persistent exclusion zone.
pub(crate) fn field_audit(t: &Turn, tasks: &Activity, sent: &Dispatch) -> Option<Value> {
    let rad = t.book.radiation.as_ref()?;
    if t.ids.elapsed != 16 || t.w.units.len() > 512 {
        return None;
    }
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && e.object.category == "infantry"
                && e.object.hp != Some(0)
                && e.stats.deploys_radiation()
        })
        .take(4)
    {
        let center = e.center();
        let slot = e.stats.deployed;
        let injured = t
            .ids
            .previous
            .iter()
            .filter_map(|(&id, &(old, health, _))| {
                let u = t.ids.get(id)?;
                let (before, now) = health.zip(u.hp)?;
                if u.category != "infantry" || now == 0 || now >= before || old.d(u.pos) > 4 {
                    return None;
                }
                let s = t.book.profile(u);
                let modeled = rad.exposure(slot, &s, center.d(u.pos));
                (s.body_known && modeled > 0 && rad.exposure(slot, &s, center.d(old)) > 0)
                    .then_some((id, u, before, now, modeled))
            })
            .take(MAX_ACTIVE)
            .collect::<Vec<_>>();
        if !injured
            .windows(2)
            .any(|pair| pair[0].1.pos != pair[1].1.pos)
        {
            continue;
        }
        // Sample one group per frame. Compare the existing short step with
        // the final receipt; neither implies that the move was carried out.
        let rows = injured.into_iter().map(|(id,u,before,now,modeled)| {
            let step = shift(t, u, &t.book.profile(u), false).map(|(_,p)| [p.0,p.1]);
            let nearby = (t.policy.knobs.on("projectiles") && t.w.view["enemyProjectiles"].is_array())
                .then(|| t.intel.pressure(u.pos));
            serde_json::json!({
                "actor":id.0, "type":u.code, "at":[u.pos.0,u.pos.1],
                "hp":[before,now], "modeled48":modeled, "low":save(u),
                "projectiles":nearby, "shift":step,
                "canFire":u.raw["canFireAtTarget"].as_bool(),
                "role":tasks.assignments.get(&id).map(|a|format!("{:?}",a.role)),
                "orderOwner":tasks.authors.get(&id), "issued":sent.get(&id).map(|x|format!("{x:?}"))
            })
        }).collect::<Vec<_>>();
        return Some(serde_json::json!({
            "carrier":[e.object.code,center.0,center.1],
            "deployed":e.object.raw["deployed"].as_bool(), "injuries":rows
        }));
    }
    None
}

fn shift<'a>(t: &Turn<'_, 'a>, u: Object, s: &Stats, rejoin: bool) -> Option<(&'a Value, Cell)> {
    let here = danger(t, s, u.pos);
    if !rejoin && here == 0 {
        return None;
    }
    let anchor = if rejoin {
        t.w.units
            .iter()
            .filter(|o| {
                o.id != u.id
                    && o.category == u.category
                    && combatant(t.book, o.code)
                    && o.hp.is_some_and(|hp| hp >= 60)
                    && o.pos.d(u.pos) <= 100
            })
            .min_by_key(|o| u.pos.d(o.pos))?
            .pos
    } else {
        t.w.home
    };
    let mut best = None;
    let mut cost = i32::MAX;
    for a in
        t.w.actions(u)
            .filter(|a| text(a, "kind") == "move")
            .take(24)
    {
        let Some(p) = Cell::at(a) else {
            continue;
        };
        if !matches!(u.pos.d(p), 1 | 2 | 9)
            || !t.map.walk(p)
            || !t.map.visible(p)
            || t.intel.knowledge.avoid(u.pos, p)
            || t.intel.pressure(p) > 0
            || t.w.units.iter().chain(&t.w.bases).any(|o| o.pos == p)
            || t.w.targets.values().any(|e| {
                e.pos == p || t.w.enemy(e.id) && p.d(e.pos) < u.pos.d(e.pos) && p.d(e.pos) <= 36
            })
        {
            continue;
        }
        let risk = danger(t, s, p);
        if if rejoin {
            risk > 0 || anchor.d(p) >= anchor.d(u.pos) || anchor.d(u.pos) <= 4
        } else {
            risk >= here
        } {
            continue;
        }
        let c = risk.saturating_mul(32).saturating_add(anchor.d(p).min(128));
        if c < cost {
            cost = c;
            best = Some((a, p));
        }
    }
    best
}

fn wait(frame: u32) -> State {
    State::Wait {
        until: frame.saturating_add(128),
    }
}

/// Do not commit a field based on *planned* departures. Every exposed tank
/// needs a distinct safe outward move, then a later observation must show
/// that every non-immune ally has actually left.
fn make_room<'a>(
    t: &Turn<'_, 'a>,
    u: Object,
    s: Stats,
    tasks: &mut Activity,
    out: &mut Plan<'a>,
) -> bool {
    if crate::knowledge::posture_unit(u.code) != Some(crate::knowledge::PostureUnit::Deso)
        || !t.policy.knobs.on("field-exposure")
        || !s.deployed.radiates()
        || t.book.radiation.is_none()
        || !mobile(t, u)
        || !t.w.actions(u).any(|a| a["kind"] == "deploy")
        || !wants(t, u, s, true)
    {
        return false;
    }
    let r = field_reach(&s);
    let mut exits = Vec::new();
    for (&id, &ally) in &t.ids.units {
        if ally.id == u.id || ally.pos.d(u.pos) > r * r {
            continue;
        }
        let profile = t.book.profile(ally);
        if t.book.known(ally.code) && profile.rad_immune() {
            continue;
        }
        if !crate::economy::TANK.contains(&ally.code)
            || reserved(id, ally, tasks, out)
            || exits.len() >= t.w.limit.min(6)
            || profile.speed <= 0
            || tasks.psychic.contains_key(&id)
            || t.intel.directive.trade.force.contains(&id)
        {
            return false;
        }
        let here = danger(t, &profile, ally.pos);
        let choice =
            t.w.actions(ally)
                .filter(|a| a["kind"] == "move")
                .take(32)
                .filter_map(|a| Some((a, Cell::at(a)?)))
                .filter(|&(_, p)| {
                    p.d(u.pos) > r * r
                        && p.d(ally.pos) <= 16
                        && t.map.can_cross(ally.pos, p)
                        && !t.map.obstruction(p)
                        && !t.intel.knowledge.avoid(ally.pos, p)
                        && !t.w.units.iter().any(|o| o.pos == p)
                        && !t.w.targets.values().any(|o| o.pos == p)
                        && !exits.iter().any(|&(_, q, _)| q == p)
                        && danger(t, &profile, p) <= here
                })
                .min_by_key(|&(_, p)| (p.d(ally.pos), p.d(t.w.home), p));
        let Some((action, p)) = choice else {
            return false;
        };
        exits.push((id, p, action));
    }
    if exits.is_empty() {
        return false;
    }
    for (id, _, action) in exits {
        tasks.occupied.insert(id);
        out.push((184, Intent::Offered(action)));
    }
    tasks.events.push("radiation_clearance");
    true
}

impl Activity {
    /// Protect this step's approaches, including while a toggle competes
    /// for an order slot. Only the final dispatch can start a lasting field.
    pub(crate) fn guard_field(&mut self, center: Cell, s: &Stats) {
        if s.deploys_radiation()
            && self.radiation.len() < 64
            && !self.radiation.iter().any(|h| h.center == center)
        {
            self.radiation.push(crate::memory::Hazard {
                center,
                reach: field_reach(s),
                age: 0,
                visible: false,
            });
        }
    }
}

impl Posture {
    /// A submitted toggle is a potential hazard, not proof of radiation.
    /// Keep screening ground routes even after the actor is gone.
    pub fn mark_fields(&mut self, now: u32, hazards: &mut Vec<crate::memory::Hazard>) {
        self.fields
            .retain(|_, (start, end, _)| *start <= now && now < *end);
        for (&center, &(start, _, reach)) in &self.fields {
            hazards.push(crate::memory::Hazard {
                center,
                reach,
                age: now - start,
                visible: false,
            });
        }
    }

    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = t.w;
        let now = w.frame;
        if self.frame == Some(now) {
            return;
        }
        self.requests.clear();
        if self
            .frame
            .is_some_and(|last| now <= last || now - last > 48)
        {
            self.states.clear();
        }
        self.frame = Some(now);
        self.states.retain(|actor, state| {
            if t.ids.get(*actor).is_none() {
                if !matches!(state, State::Wait { .. }) {
                    tasks.events.push("posture_lost");
                    tasks.interrupted += 1;
                }
                return false;
            }
            !matches!(state,State::Wait{until} if now>=*until)
        });
        if w.units.len() > 512 || t.intel.targets.len() > 256 || w.bases.len() > 256 {
            self.states.clear();
            return;
        }
        let mut active = self
            .states
            .values()
            .filter(|s| !matches!(s, State::Wait { .. }))
            .count();
        for (&id, &u) in &t.ids.units {
            let prior = self.states.get(&id).copied();
            if matches!(prior, Some(State::Wait { .. })) {
                continue;
            }
            if prior.is_none()
                && (active >= MAX_ACTIVE
                    || self.states.len() >= 128
                    || w.limit == 0
                    || !matches!(u.category, "vehicle" | "infantry")
                    || !combatant(t.book, u.code)
                    || !t.book.known(u.code)
                    || (!save(u) && crate::knowledge::posture_unit(u.code).is_none()))
            {
                continue;
            }
            if reserved(id, u, tasks, out) {
                if prior.is_some() {
                    self.states.insert(id, wait(now));
                    tasks.events.push("posture_interrupted");
                    tasks.interrupted += 1;
                }
                continue;
            }
            let s = t.book.profile(u);
            if s.air
                || s.naval
                || s.seats > 0
                || s.engineer
                || s.spy
                || s.demolition
                || s.speed <= 0
                || text(u.raw, "mode") == "repair"
            {
                continue;
            }
            if let Some(State::Saving {
                from,
                goal,
                seen: false,
                ..
            }) = prior
                && u.pos.d(goal) < from.d(goal)
            {
                tasks.events.push("preserve_moved");
            }
            let toggle = || w.actions(u).find(|a| a["kind"] == "deploy");
            if prior.is_none() && make_room(t, u, s, tasks, out) {
                tasks.occupied.insert(id);
                continue;
            }
            let mut claim =
                |action: &'a Value, next: State, goal: Option<Cell>, tag: &'static str| {
                    if w.limit == 0 {
                        return;
                    }
                    self.requests.push(Attempt {
                        actor: id,
                        frame: now,
                        next,
                        goal,
                    });
                    tasks.occupied.insert(id);
                    if matches!(next, State::Setting { .. }) {
                        tasks.guard_field(u.pos, &s);
                    }
                    tasks.events.push(tag);
                    tasks.opportunities += 1;
                    let rank = match next {
                        State::Saving { .. } => 193,
                        State::Wait { .. } => 168,
                        _ => 179,
                    };
                    out.push((rank, Intent::Offered(action)));
                    if prior.is_none() {
                        active += 1;
                    }
                };
            match prior {
                None => {
                    // Overlapping infantry can lose their track while deployed.
                    // Recover only a confirmed, idle stance with no local fight.
                    if matches!(
                        crate::knowledge::posture_unit(u.code),
                        Some(
                            crate::knowledge::PostureUnit::Rifle
                                | crate::knowledge::PostureUnit::Ggi
                        )
                    ) && s.deployer
                        && s.deploy_fire
                        && u.raw["deployed"] == true
                        && u.raw["mission"] == "Guard"
                        && u.raw["moving"] == false
                        && u.raw["targetInRange"] == false
                        && u.raw["canFireAtTarget"] == false
                        && !w.actions(u).any(|a| a["kind"] == "move")
                        && !t.intel.targets.iter().any(|e| {
                            e.enemy
                                && within(
                                    u.pos,
                                    e.object.pos,
                                    s.deployed.range.max(s.primary.range),
                                )
                        })
                        && danger(t, &s, u.pos) == 0
                        && let Some(a) = toggle()
                    {
                        claim(a, State::Releasing { at: now }, None, "release_claim");
                    } else if save(u) {
                        if let Some((a, p)) = shift(t, u, &s, false) {
                            claim(
                                a,
                                State::Saving {
                                    at: now,
                                    from: u.pos,
                                    goal: p,
                                    quiet: 0,
                                    seen: false,
                                },
                                Some(p),
                                "preserve_claim",
                            );
                        }
                    } else if wants(t, u, s, false)
                        && mobile(t, u)
                        && let Some(a) = toggle()
                    {
                        claim(
                            a,
                            State::Setting {
                                at: now,
                                pos: u.pos,
                                stationary: 0,
                            },
                            None,
                            "deploy_claim",
                        );
                    }
                }
                Some(State::Setting {
                    at,
                    pos,
                    stationary,
                }) => {
                    let age = now.saturating_sub(at);
                    let moving = mobile(t, u);
                    if u.pos != pos || moving && age >= DELAY || age >= 320 {
                        self.states.insert(id, wait(now));
                        tasks.interrupted += 1;
                        tasks.events.push("deploy_unconfirmed");
                        continue;
                    }
                    let missing = if !moving && toggle().is_some() {
                        (stationary + 1).min(2)
                    } else {
                        0
                    };
                    self.states.insert(
                        id,
                        State::Setting {
                            at,
                            pos,
                            stationary: missing,
                        },
                    );
                    if missing == 2
                        && age >= DELAY
                        && (save(u) || !wants(t, u, s, false) || age >= 240)
                        && let Some(a) = toggle()
                    {
                        claim(a, State::Releasing { at: now }, None, "release_claim");
                    } else if age < DELAY || missing > 0 {
                        tasks.occupied.insert(id);
                    }
                }
                Some(State::Releasing { at }) => {
                    if mobile(t, u) {
                        self.states.insert(id, wait(now));
                        tasks.events.push("mobility_offer_returned");
                    } else if now.saturating_sub(at) >= 64 {
                        self.states.insert(id, wait(now));
                        tasks.interrupted += 1;
                        tasks.events.push("release_unconfirmed");
                    } else {
                        tasks.occupied.insert(id);
                    }
                }
                Some(State::Saving {
                    at,
                    from,
                    goal,
                    quiet,
                    seen,
                }) => {
                    let age = now.saturating_sub(at);
                    let observed = seen || u.pos.d(goal) < from.d(goal);
                    if !observed && age >= 48 || age >= 96 {
                        self.states.insert(id, wait(now));
                        tasks.events.push("preserve_expired");
                        continue;
                    }
                    let quiet = if danger(t, &s, u.pos) == 0 {
                        quiet + 1
                    } else {
                        0
                    };
                    if observed && quiet >= 2 && (u.hp.is_some_and(|v| v >= 40) || !save(u)) {
                        if let Some((a, p)) = shift(t, u, &s, true) {
                            claim(a, wait(now), Some(p), "rejoin_claim");
                        } else {
                            self.states.insert(id, wait(now));
                        }
                    } else if observed && quiet == 0 && age >= DELAY {
                        self.states.insert(id, wait(now));
                    } else {
                        self.states.insert(
                            id,
                            State::Saving {
                                at,
                                from,
                                goal,
                                quiet,
                                seen: observed,
                            },
                        );
                        tasks.occupied.insert(id);
                    }
                }
                Some(State::Wait { .. }) => {}
            }
        }
    }

    pub fn submitted(&mut self, t: &Turn, orders: &Dispatch) {
        for r in self.requests.drain(..) {
            if r.frame != t.w.frame || t.ids.get(r.actor).is_none() {
                continue;
            }
            let expected = r.goal.map_or(Issued::Deploy, Issued::Move);
            if orders.get(&r.actor) == Some(&expected) {
                self.states.insert(r.actor, r.next);
            }
        }
        // The crowd controller can also order a field. All issued openings
        // share this hazard ledger, including when combat micro is disabled.
        let Some(rad) = &t.book.radiation else {
            return;
        };
        for (&id, &issued) in orders {
            if issued == Issued::Deploy
                && let Some(u) = t.ids.get(id)
                && u.category == "infantry"
                && u.raw["deployed"] != true
                && (self.fields.len() < 32 || self.fields.contains_key(&u.pos))
            {
                let s = t.book.profile(u);
                if s.deploys_radiation() {
                    self.fields.insert(
                        u.pos,
                        (
                            t.w.frame,
                            t.w.frame.saturating_add(rad.persistence(s.deployed)),
                            field_reach(&s),
                        ),
                    );
                }
            }
        }
    }
}
