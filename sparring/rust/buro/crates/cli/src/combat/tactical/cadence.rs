//! Only public sightings, friendly health buckets and locally submitted
//! commands. A geometric first-shot hypothesis is never a projectile report.
use super::*;
use crate::calibration::bucket;
#[cfg(test)]
mod tests;

#[derive(Clone, Eq, PartialEq, PartialOrd, Ord)]
struct Contact {
    owner: String,
    code: String,
    at: Cell,
}

#[derive(Clone, Copy)]
struct Aim {
    victim: Actor,
    since: u32,
    ready: u32,
    damage: i32,
    reload: i32,
    flight: i32,
    turn: i32,
}
impl Aim {
    fn predicted(self, frame: u32, actor: usize, target: usize) -> Option<p::Cadence> {
        if self.ready > 0 {
            let ready = self.ready.checked_sub(frame)? as i32;
            return (ready > 0).then_some(p::Cadence::Damage {
                actor,
                target,
                ready,
            });
        }
        let age = frame.checked_sub(self.since)?;
        if !(16..=48).contains(&age) || self.flight < 12 {
            return None;
        }
        let elapsed = (age as i32 - self.turn).max(0);
        let remaining = self.flight - elapsed;
        let ready = self.reload - elapsed;
        (remaining > 0 && remaining <= ready).then_some(p::Cadence::Aiming {
            actor,
            target,
            remaining,
            ready,
        })
    }
}

#[derive(Default)]
pub(in crate::combat) struct History {
    frame: Option<u32>,
    own: BTreeMap<Actor, (u32, Option<String>)>,
    enemy: BTreeMap<Contact, Aim>,
}

fn enabled(t: &Turn) -> bool {
    t.policy.budget.algorithm == Algorithm::Asymmetric
        && ["planning", "timing", "memory", "adversarial", "cadence"]
            .iter()
            .all(|k| t.policy.knobs.on(k))
}

fn loss(t: &Turn, id: Actor) -> Option<(i32, i32)> {
    let &(_, before, _) = t.ids.previous.get(&id)?;
    let u = t.ids.get(id)?;
    let (before, after) = (before?, u.hp?);
    if before <= after {
        return None;
    }
    let full = t.book.profile(u).full;
    let (lo, hi) = bucket(full, before)?;
    let (a, b) = bucket(full, after)?;
    Some(((lo - b).max(1), hi - a))
}

fn candidate(t: &Turn, enemy: Target, prior: Option<Aim>) -> Option<Aim> {
    let s = enemy.stats;
    let mut best = None;
    let mut tie = false;
    let mut shortest = i32::MAX;
    for (&id, &u) in &t.ids.units {
        let gap = u.pos.d(enemy.center());
        if gap > 144 || gap > shortest && prior.is_none_or(|p| p.victim != id) {
            continue;
        }
        let d = t.book.profile(u);
        let h = s.hit(&d);
        let dist = point(u.pos).distance(point(enemy.center()));
        if h.damage <= 0 {
            continue;
        }
        if let Some(a) = prior
            && a.victim == id
            && a.reload == h.reload
            && a.damage == h.damage
            && t.ids.previous.contains_key(&id)
            && ((h.min..=h.range + SCALE / 2).contains(&dist)
                || dist <= h.range + 3 * SCALE
                    && matches!(
                        a.predicted(t.w.frame, 1, 0),
                        Some(p::Cadence::Aiming { .. })
                    ))
        {
            return Some(a);
        }
        if dist < h.min || dist > h.range + SCALE / 2 {
            continue;
        }
        if gap == shortest {
            tie = true;
        } else if gap < shortest {
            tie = false;
            shortest = gap;
            best = Some((id, u, d, h, dist));
        }
    }
    let (id, u, d, h, dist) = best?;
    if tie
        || u.category != "vehicle"
        || h.suicide
        || h.burst > 1
        || !(32..=128).contains(&h.reload)
        || h.splash > SCALE / 2
        || t.w
            .bases
            .iter()
            .any(|x| x.pos.d(enemy.center()) <= shortest)
    {
        return None;
    }
    let slot = s.selected(&d)?;
    let flight = slot.flight(dist.min(h.range))?;
    if !(0..=48).contains(&flight) || slot.inaccurate || slot.spawner {
        return None;
    }
    Some(Aim {
        victim: id,
        since: t.w.frame,
        ready: 0,
        damage: h.damage,
        reload: h.reload,
        flight,
        // Facing is not public. Keep a late launch up to one complete
        // reversal in one response, bounded by two decisions. An aligned
        // immediate launch is still evaluated in the other responses.
        turn: if s.rot > 0 {
            ((128 + s.rot - 1) / s.rot).min(32)
        } else {
            0
        },
    })
}

impl History {
    pub(in crate::combat) fn ordered(
        &mut self,
        t: &Turn,
        id: Actor,
        h: Hit,
        rider: &Option<String>,
    ) {
        if enabled(t)
            && h.reload >= 32
            && h.burst <= 1
            && !h.suicide
            && t.ids.get(id).is_some_and(|u| u.category == "vehicle")
        {
            self.own.insert(
                id,
                (t.w.frame.saturating_add(h.reload as u32), rider.clone()),
            );
        }
    }

    pub(in crate::combat) fn observe(&mut self, t: &Turn) {
        let now = t.w.frame;
        if !enabled(t) {
            *self = Self::default();
            return;
        }
        if self.frame.and_then(|f| f.checked_add(16)) != Some(now) || t.ids.elapsed != 16 {
            self.own.clear();
            self.enemy.clear();
        }
        self.frame = Some(now);
        self.own
            .retain(|id, (until, _)| *until > now && t.ids.previous.contains_key(id));
        let old = std::mem::take(&mut self.enemy);
        // Dense crowds admit too many explanations for an observed loss.
        if !t.policy.knobs.on("opponent") || t.ids.units.len() > 128 || t.intel.targets.len() > 96 {
            return;
        }
        let mut ambiguous = BTreeSet::new();
        for target in t
            .intel
            .targets
            .iter()
            .copied()
            .filter(|q| q.enemy && q.object.category == "vehicle")
        {
            let owner = text(target.object.raw, "owner");
            if owner.is_empty()
                || target.stats.air
                || target.stats.naval
                || target.stats.primary.effect != Effect::Damage
                || t.w.units.iter().all(|u| u.pos.d(target.center()) > 144)
            {
                continue;
            }
            let mut tracks = t.intel.knowledge.contacts.iter().filter(|q| {
                q.seen == now
                    && q.quality == 100
                    && q.owner == owner
                    && q.code == target.object.code
                    && q.cell == target.center()
            });
            let Some(contact) = tracks.next() else {
                continue;
            };
            if tracks.next().is_some() {
                continue;
            }
            let key = Contact {
                owner: owner.to_owned(),
                code: target.object.code.to_owned(),
                at: target.center(),
            };
            let prior = contact
                .previous
                .filter(|_| contact.trail.gap == 16)
                .and_then(|at| old.get(&Contact { at, ..key.clone() }).copied());
            if let Some(aim) = candidate(t, target, prior)
                && self.enemy.insert(key.clone(), aim).is_some()
            {
                ambiguous.insert(key);
            }
        }
        for key in ambiguous {
            self.enemy.remove(&key);
        }
        // Attribute no individual shot when one of several attackers would
        // suffice. Their combined volley is plausible only if it fits the
        // measured interval and omitting even the smallest shot would not.
        let mut doses = BTreeMap::new();
        for a in self
            .enemy
            .values()
            .filter(|a| a.since < now && a.ready <= now)
        {
            let row = doses.entry(a.victim).or_insert((0, i32::MAX));
            row.0 += a.damage;
            row.1 = row.1.min(a.damage);
        }
        for a in self
            .enemy
            .values_mut()
            .filter(|a| a.since < now && a.ready <= now)
        {
            let Some((lower, upper)) = loss(t, a.victim) else {
                continue;
            };
            let (total, smallest) = doses[&a.victim];
            if (lower..=upper).contains(&total) && total - smallest < lower {
                a.ready = now.saturating_add((a.reload - a.flight - 8).max(0) as u32);
            }
        }
    }

    pub(super) fn add(&self, cx: &mut p::Context, b: &Battle, input: &Inputs) {
        let t = input.turn;
        if !enabled(t) {
            return;
        }
        for (i, f) in input.slots.iter().enumerate() {
            if let Some((until, rider)) = self.own.get(&f.id)
                && f.ready == 0
                && !cx.turning.contains(&i)
                && rider.as_ref() == input.tasks.riders.get(&f.id)
                && let Some(ready @ 1..=128) = until.checked_sub(t.w.frame)
            {
                cx.cadence.push(p::Cadence::Ordered {
                    actor: i,
                    ready: ready as i32,
                });
            }
        }
        for (i, &u) in input.objects.iter().enumerate().skip(b.friendly) {
            if cx.incoming.iter().any(|q| q.0 == i) || !t.w.enemy(u.id) || self.enemy.is_empty() {
                continue;
            }
            let k = Contact {
                owner: text(u.raw, "owner").to_owned(),
                code: u.code.to_owned(),
                at: u.pos,
            };
            let Some(a) = self.enemy.get(&k) else {
                continue;
            };
            let Some(j) = input.slots.iter().position(|f| f.id == a.victim) else {
                continue;
            };
            let h = b.hit(i, j);
            if h.damage != a.damage
                || h.reload != a.reload
                || h.burst > 1
                || h.splash > SCALE / 2
                || h.suicide
                || cx.effects.iter().any(|q| q.actor == i && q.target == j)
            {
                continue;
            }
            let Some(row) = a.predicted(t.w.frame, i, j) else {
                continue;
            };
            if matches!(row, p::Cadence::Aiming { .. })
                && (!cx.flight.iter().any(|q| q.0 == i && q.1 == j)
                    || !t.policy.knobs.on("projectiles"))
            {
                continue;
            }
            cx.cadence.push(row);
        }
    }
}
