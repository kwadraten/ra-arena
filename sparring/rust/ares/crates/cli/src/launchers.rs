//! Control existing ground spawners without assigning them a production value.
//! An accepted target order is not a launch, impact or kill.
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::{Spawn, Stats},
    strategic::{Target, point},
    world::*,
};
use ares_search::SCALE;
use ares_tasks::Actor;
use std::{cmp::Reverse, collections::BTreeMap};

#[derive(Default)]
pub struct Launchers {
    locks: BTreeMap<Actor, Lock>,
    proposals: Vec<(String, Actor, Lock)>,
}
struct Lock {
    at: u32,
    cell: Cell,
    kind: String,
    owner: String,
    retry: u32,
}

fn drift(t: &Turn, e: Target, delay: i32) -> i32 {
    if e.stats.building || e.stats.speed == 0 {
        return 0;
    }
    let Some(c) = t.intel.knowledge.contacts.iter().find(|c| {
        c.seen == t.w.frame
            && c.code == e.object.code
            && c.cell == e.center()
            && c.owner == text(e.object.raw, "owner")
    }) else {
        return i32::MAX;
    };
    if c.trail.samples < 3 || c.trail.gap > 32 || c.previous != Some(c.cell) {
        return i32::MAX;
    }
    e.stats.speed.saturating_mul(delay)
}

fn expected(t: &Turn, u: Object, launcher: Stats, rack: &Spawn, e: Target) -> Option<i32> {
    if !e.enemy || e.stats.air || !e.stats.body_known || !launcher.primary.ground {
        return None;
    }
    let d = crate::calibration::distance(u, e);
    if !(launcher.primary.min..=launcher.primary.range).contains(&d) {
        return None;
    }
    let blast = rack.blast(launcher.veteran, &e.stats)?;
    let eta = rack.earliest(d);
    if drift(t, e, eta) > blast.radius {
        return None;
    }
    let hp = e.stats.hp(e.object);
    let damage = (blast.damage * rack.simultaneous).min(hp);
    if damage <= 0 {
        return None;
    }
    let child = t.book.get(&rack.kind, "aircraft", 0, None);
    let intercept = t
        .intel
        .targets
        .iter()
        .filter(|x| x.enemy && x.center().d(e.center()) <= 144)
        .take(32)
        .map(|x| {
            let hit = x.stats.hit(&child);
            if hit.damage > 0
                && point(x.center()).distance(point(e.center())) <= hit.range + 2 * SCALE
            {
                (hit.damage * hit.burst.max(1) as i32).min(child.full)
            } else {
                0
            }
        })
        .sum::<i32>();
    let value = (i64::from(e.value.max(0)) * i64::from(damage) / i64::from(e.stats.full.max(1)))
        .min(100000) as i32;
    let payoff = value + e.priority().clamp(0, 5000) / 8 + i32::from(damage >= hp) * 600;
    Some(
        payoff * 100
            / (100 + intercept.saturating_mul(80) / (child.full * rack.simultaneous).max(1))
            - eta / 4,
    )
}

impl Launchers {
    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        self.proposals.clear();
        let now = t.w.frame;
        self.locks
            .retain(|&id, s| now >= s.at && now < s.retry && t.ids.get(id).is_some());
        for (&id, &u) in t.ids.units.iter().take(512) {
            if tasks.occupied.contains(&id) {
                continue;
            }
            let Some(rack) = t.book.spawn(u.code) else {
                continue;
            };
            let s = t.book.profile(u);
            if s.naval || s.air || s.building || !s.primary.spawner {
                continue;
            }
            if self.locks.get(&id).is_some_and(|lock| {
                t.intel.targets.iter().any(|e| {
                    e.enemy
                        && e.center() == lock.cell
                        && e.object.code == lock.kind
                        && text(e.object.raw, "owner") == lock.owner
                }) && !t.intel.targets.iter().any(|e| {
                    e.enemy && !e.stats.building && e.danger > 0 && e.center().d(u.pos) <= 36
                })
            }) {
                tasks.occupied.insert(id);
                tasks.events.push("launcher_held");
                continue;
            }
            self.locks.remove(&id);
            let best =
                t.w.actions(u)
                    .filter(|a| a["kind"] == "attack")
                    .filter_map(|a| {
                        let e = t.intel.by_id(text(a, "target"))?;
                        let score = expected(t, u, s, rack, e)?;
                        (score > 0).then_some((score, e, a))
                    })
                    .max_by_key(|(score, e, _)| (*score, Reverse(e.center())));
            if let Some((_, e, order)) = best {
                tasks.occupied.insert(id);
                tasks.events.push("launcher_aim");
                let lock = Lock {
                    at: now,
                    cell: e.center(),
                    kind: e.object.code.to_owned(),
                    owner: text(e.object.raw, "owner").to_owned(),
                    retry: now.saturating_add(rack.cycle(s.primary) as u32),
                };
                self.proposals
                    .push((text(order, "id").to_owned(), id, lock));
                out.push((176, Intent::Offered(order)));
            } else if now == 0 {
                // Let initial ownership and sight stabilize before leaving
                // a possible firing position. No target inferred.
                tasks.occupied.insert(id);
            }
        }
    }
    pub fn submitted(&mut self, orders: &[String], a: &mut Activity) {
        for (proposal, id, lock) in self.proposals.drain(..) {
            if orders.contains(&proposal) {
                self.locks.insert(id, lock);
                a.events.push("launcher_order");
            }
        }
    }
}
