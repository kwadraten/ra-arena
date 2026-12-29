//! Honor the campaign's current movement authority in the legal actions
//! for this observation. Do not turn a visible contact into permission to
//! chase it across the map. Returning to a post belongs to the front planner.
use super::*;
use crate::{
    execute::resolve,
    fronts::{Assignment, Role},
};
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Counts {
    checked: usize,
    direct: usize,
    assists: usize,
    blocked: usize,
    reserve: usize,
    steps: usize,
    requested: Vec<(Actor, String)>,
    recalls: usize,
}
impl Counts {
    pub(super) fn submitted(&mut self, orders: &[String]) {
        self.recalls = self
            .requested
            .iter()
            .filter(|(_, k)| orders.contains(k))
            .count();
    }
    pub(super) fn diagnostic(&self) -> Option<Value> {
        (self.checked+self.steps+self.requested.len()>0).then(||json!({
            "checked":self.checked,"direct":self.direct,"assists":self.assists,
            "blocked":self.blocked,"reserve":self.reserve,"steps":self.steps,
            "stops":self.requested.iter().map(|(id,_)|id.0).collect::<Vec<_>>(),"recalls":self.recalls
        }))
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Allow {
    Direct,
    Assist,
    Local,
    Decline,
}

#[derive(Clone, Copy)]
pub(super) struct Duty {
    at: Cell,
    order: Assignment,
    radius: i32,
    approach: i32,
    threat_at: Option<Cell>,
}
impl Duty {
    pub(super) fn for_actor(t: &Turn, a: &Activity, id: Actor, s: Stats) -> Option<Self> {
        let op = &t.intel.directive.operation;
        if !t.policy.knobs.on("pursuit")
            || !t.policy.knobs.on("micro")
            || t.intel.directive.trade.active()
            || s.air
            || s.naval
            || s.speed == 0
            || a.psychic.contains_key(&id)
        {
            return None;
        }
        let order = *a.assignments.get(&id)?;
        if let Some(&(at, target)) = a.site_defense.get(&id)
            && !matches!(order.role, Role::Scout | Role::Withdraw)
        {
            return Some(Self {
                at,
                order,
                radius: 6 * SCALE,
                approach: 3 * SCALE,
                threat_at: Some(target),
            });
        }
        if op.required == 0 || !t.policy.knobs.on("campaign-search") {
            return None;
        }
        let strained = !op.ready || op.available < op.required || op.losses > 0;
        let (radius, approach) = match order.role {
            Role::Advance | Role::Scout | Role::Withdraw => return None,
            Role::Intercept => (6, 6),
            Role::Rally if strained => (3, 1),
            Role::Cover | Role::Rally => (4, 2),
            Role::Patrol | Role::Blockade if strained => (5, 2),
            Role::Patrol | Role::Blockade => (6, 3),
            Role::Sweep | Role::Raid if op.ready && op.allocation.now.assault && !strained => {
                return None;
            }
            Role::Sweep | Role::Raid => (6, 3),
        };
        let at = match order.role {
            Role::Cover | Role::Patrol => op
                .escort
                .filter(|&p| p.d(order.goal) <= 16)
                .unwrap_or(order.goal),
            _ => order.goal,
        };
        Some(Self {
            at,
            order,
            radius: radius * SCALE,
            approach: approach * SCALE,
            threat_at: None,
        })
    }
    fn threat(t: &Turn, c: OptionHit, ally: Object) -> bool {
        let h = c.t.stats.hit(&t.book.profile(ally));
        let distance = point(c.t.center()).distance(point(ally.pos));
        h.damage > 0 && distance >= h.min && distance <= h.range + SCALE / 2
    }
    fn classify(self, t: &Turn, a: &Activity, f: &Fighter, c: OptionHit) -> Allow {
        let from = point(f.u.pos);
        let target = point(c.t.center());
        let post = point(self.at);
        let gap = gap(f.stats, c);
        // Shots needing no movement, including building-edge shots, do
        // not remove a defender from its post or block a necessary focus.
        if gap == 0 {
            return Allow::Direct;
        }
        let stop = from.toward(target, gap);
        let here = from.distance(post);
        let there = stop.distance(post);
        if let Some(threat) = self.threat_at {
            // A perimeter alert is deliberately broader than live fire.
            // Extend a healthy answer only when this precise target can
            // already shoot the asset and we can reach firing range
            // within one reload. The endpoint must remain at the post.
            if c.t.enemy
                && gap <= 5 * SCALE
                && there <= self.radius
                && f.u.hp.is_some_and(|h| h >= 60)
                && let Some(&site) = t.w.bases.iter().find(|b| b.pos == self.at)
            {
                let incoming = c.t.stats.hit(&t.book.profile(site));
                let reach = incoming.reload.min(80);
                if incoming.damage > 0
                    && !incoming.suicide
                    && (incoming.min..=incoming.range).contains(&target.distance(post))
                    && f.ready <= reach
                    && gap <= reach * f.stats.speed
                {
                    return Allow::Assist;
                }
            }
            // Never order a long counter-charge just because a unit is
            // tagged Intercept. Keep direct shots and a short approach
            // against a visible attacker or a capture in progress.
            let can_chase = if f.u.hp.is_some_and(|h| h < 40) {
                SCALE
            } else {
                self.approach
            };
            let urgent = c.t.stats.engineer || c.t.stats.demolition || c.t.stats.spy;
            let guarding = c.t.center().d(threat) <= 4
                || c.t.center().d(self.at) <= 36
                || Self::threat(t, c, f.u);
            return if (urgent || guarding)
                && gap <= (48 * f.stats.speed).min(if urgent { 4 * SCALE } else { can_chase })
                && (there <= self.radius || there < here)
            {
                Allow::Assist
            } else {
                Allow::Decline
            };
        }
        if self.order.role == Role::Intercept && c.t.center().d(self.order.goal) <= 36 {
            return Allow::Assist;
        }
        // An immediate counter to fire on this unit or its close peer is
        // worth a short approach, not a second unbounded attack order.
        let help = (48 * f.stats.speed).min(4 * SCALE);
        if c.t.enemy
            && gap <= help
            && (there <= self.radius + 2 * SCALE || there <= here + SCALE)
            && (Self::threat(t, c, f.u)
                || self.order.group.is_some()
                    && a.assignments.iter().any(|(&id, q)| {
                        id != f.id
                            && q.group == self.order.group
                            && t.ids.get(id).is_some_and(|ally| {
                                f.u.pos.d(ally.pos) <= 36 && Self::threat(t, c, ally)
                            })
                    }))
        {
            return Allow::Assist;
        }
        if self.order.role == Role::Intercept
            || gap > self.approach
            || gap > 48 * f.stats.speed
            || f.u.hp.is_some_and(|v| v < 40)
        {
            return Allow::Decline;
        }
        // If still on the way, only let the attack close the distance to
        // the post. An apparently local chase can otherwise drag an entire
        // detachment in the opposite direction for many consecutive ticks.
        if there <= self.radius || there + gap / 2 <= here {
            Allow::Local
        } else {
            Allow::Decline
        }
    }
    pub(super) fn extra(self, t: &Turn, a: &Activity, f: &Fighter, c: OptionHit) -> bool {
        self.classify(t, a, f, c) != Allow::Decline
    }
    pub(super) fn step(self, f: &Fighter, act: Act, stats: &mut Counts) -> bool {
        let (p, casual) = match act {
            Act::Move(p) => (p, true),
            Act::Cross(_, p) => (p, false),
            _ => return true,
        };
        let from = point(f.u.pos);
        let post = point(self.at);
        let prior = from.distance(post);
        let after = p.distance(post);
        let enemy = point(f.targets[0].t.center());
        let retreat =
            casual && p.distance(enemy) > from.distance(enemy) && p.distance(from) <= 4 * SCALE;
        let accepted = retreat || after <= prior.max(self.radius);
        if !accepted {
            stats.steps += 1
        }
        accepted
    }
}

// Apply the occupied footprint only to direct non-arcing building shots.
fn gap(s: Stats, c: OptionHit) -> i32 {
    let radius = if c.t.stats.building
        && s.selected(&c.t.stats)
            .is_some_and(|slot| !slot.arcing && slot.effect == Effect::Damage)
    {
        crate::ballistics::footprint_radius(c.t.stats.footprint, false)
    } else {
        0
    };
    (c.d - c.h.range - radius).max(0)
}

// A reserve can safely stay with the formation only when the other units
// have a single shared, isolated target and enough immediate damage. Do
// not count someone's optional shot on a second target as committed fire.
type Row = (bool, i32, i32, Actor, usize, i32);
fn reserve<'a>(
    fighters: &mut [Fighter<'a>],
    groups: BTreeMap<(u32, &'a str), Vec<Row>>,
    counts: &mut Counts,
) {
    for (_, mut candidates) in groups {
        if candidates.len() < 2 {
            continue;
        }
        candidates.sort_unstable();
        let focus = fighters[candidates[0].4].targets[0].t;
        let mut remaining = focus
            .object
            .hp
            .and_then(|pct| crate::calibration::bucket(focus.stats.full, pct))
            .map_or(focus.stats.full, |(_, hi)| hi);
        for (mobile, _, _, _, i, amount) in candidates {
            if mobile && remaining <= 0 {
                fighters[i].targets.clear();
                counts.reserve += 1;
            } else {
                remaining = remaining.saturating_sub(amount);
            }
        }
    }
}

pub(super) fn limit<'a>(t: &Turn, a: &Activity, fighters: &mut [Fighter<'a>], counts: &mut Counts) {
    let mut groups = BTreeMap::<(u32, &'a str), Vec<Row>>::new();
    for (i, f) in fighters.iter_mut().enumerate() {
        let Some(duty) = Duty::for_actor(t, a, f.id, f.stats) else {
            continue;
        };
        let mut choices = std::mem::take(&mut f.targets);
        let mut rescue = false;
        choices.retain(|&c| {
            counts.checked += 1;
            match duty.classify(t, a, f, c) {
                Allow::Direct => counts.direct += 1,
                Allow::Assist => {
                    counts.assists += 1;
                    rescue = true
                }
                Allow::Local => (),
                Allow::Decline => {
                    counts.blocked += 1;
                    return false;
                }
            }
            true
        });
        f.targets = choices;
        let Some(group) = duty.order.group else {
            continue;
        };
        if rescue || f.targets.len() != 1 || duty.order.role == Role::Intercept {
            continue;
        }
        let c = f.targets[0];
        let gap = gap(f.stats, c);
        let eta = ((gap + f.stats.speed - 1) / f.stats.speed).max(f.ready);
        if !c.t.enemy
            || c.t.stats.building
            || c.t.stats.spy
            || c.t.stats.engineer
            || c.t.stats.control_slots > 0
            || c.t.stats.explodes
            || c.t.stats.air
            || c.h.suicide
            || c.h.damage <= 0
            || c.d < c.h.min
            || eta > 48
            || c.t.object.hp.is_none()
            || f.stats
                .selected(&c.t.stats)
                .is_none_or(|slot| slot.effect != Effect::Damage || slot.inaccurate || slot.spawner)
            || t.intel.targets.iter().any(|q| {
                q.enemy
                    && q.object.id != c.t.object.id
                    && q.center().d(c.t.center()) <= 100
                    && q.danger > 0
            })
        {
            continue;
        }
        groups.entry((group, c.t.object.id)).or_default().push((
            gap > 0,
            eta,
            gap,
            f.id,
            i,
            c.h.damage,
        ));
    }
    reserve(fighters, groups, counts)
}

/// Dropping a newly disallowed menu is insufficient if the engine is still
/// executing last turn's chase. Stop only that specific, recently submitted
/// order. Any other change of mission is left to the front controller.
pub(super) fn release<'a>(
    combat: &Combat,
    t: &Turn<'_, 'a>,
    a: &mut Activity,
    f: &Fighter<'a>,
    r: &mut Report,
    out: &mut Plan<'a>,
) {
    let Some(duty) = Duty::for_actor(t, a, f.id, f.stats) else {
        return;
    };
    let Some(c) = combat.last.get(&f.id) else {
        return;
    };
    if c.kind != "attack"
        || c.rider.as_ref() != a.riders.get(&f.id)
        || t.w
            .frame
            .checked_sub(c.frame)
            .is_none_or(|dt| !(16..=64).contains(&dt))
        || t.ids.elapsed != 16
        || !t.ids.previous.contains_key(&f.id)
        || duty.order.role == Role::Intercept && duty.threat_at.is_none()
    {
        return;
    }
    let Some(target) = c.contact(t.intel.targets.iter().copied()) else {
        return;
    };
    if !target.enemy
        || target.stats.building
        || point(f.u.pos).distance(point(target.center())) <= f.stats.hit(&target.stats).range
    {
        return;
    }
    // Do not steal the channel when a front route can bring us home.
    if f.u.pos.d(duty.at) > 4 && f.u.can("march") {
        return;
    }
    let Some(kind) = ["guard", "stop"].into_iter().find(|k| f.u.can(k)) else {
        return;
    };
    let cmd = Intent::Stance(f.u, kind);
    if let Some(key) = resolve(t.w, vec![(0, cmd)]).pop() {
        r.forecast.pursuit.requested.push((f.id, key));
        a.occupied.insert(f.id);
        r.claims.push(f.id);
        out.push((140, cmd));
    }
}
