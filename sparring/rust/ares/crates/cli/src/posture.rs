//! Infantry stance and bounded preservation. The public "deploy" order toggles.
//! A lost move menu is circumstantial evidence, never a deployment-state bit.
use crate::{
    combat::{Activity, Turn, combatant},
    execute::{Intent, Plan},
    rules::Stats,
    world::{Cell, Object, list, num, text},
};
use ares_tasks::Actor;
use serde_json::Value;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

const MAX_ACTIVE: usize = 8;
const DELAY: u32 = 32;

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
}

fn reserved(id: Actor, u: Object, tasks: &Activity, out: &Plan) -> bool {
    tasks.occupied.contains(&id)
        || tasks.riders.contains_key(&id)
        || out.iter().any(|(_, intent)| match intent {
            Intent::Offered(a) => text(a, "unit") == u.id || text(a, "target") == u.id,
            Intent::Route(o, ..) | Intent::Stance(o, ..) => o.id == u.id,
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

fn clear_zone(t: &Turn, u: Object, s: Stats, field: bool) -> bool {
    let r = if field {
        s.deployed.radius / 256 + 1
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
                && !(field && t.book.known(o.code) && t.book.profile(*o).rad_immune())
        })
        && !w.bases.iter().any(|b| affected(b.pos))
        && !w
            .targets
            .values()
            .any(|o| !w.enemy(o.id) && affected(o.pos))
        && !w.ores.iter().any(|(p, _)| affected(*p))
}

fn wants(t: &Turn, u: Object, s: Stats) -> bool {
    let slot = s.deployed;
    if !s.deployer
        || !s.deploy_fire
        || slot.range <= 0
        || slot.base <= 0
        || slot.reload <= 0
        || !matches!(u.hp, Some(40..=100))
        || !matches!(u.code, "GGI" | "E1" | "DESO")
        || u.category != "infantry"
    {
        return false;
    }
    let area = u.code == "DESO";
    let field = if area && slot.radiates() && t.policy.knobs.on("field-exposure") {
        t.book.radiation.as_ref()
    } else {
        None
    };
    if area && (slot.rad_level <= 0 || slot.radius == 0 || !clear_zone(t, u, s, field.is_some()))
        || !area && (slot.rad_level > 0 || slot.radius > 128)
    {
        return false;
    }
    let mut count = 0;
    let mut exposure = 0i64;
    let mut infantry = 0;
    for e in t.intel.targets.iter().filter(|e| e.enemy) {
        let d = u.pos.d(e.object.pos);
        if e.stats.crush
            && !e.stats.air
            && d <= 16
            && (s.deployed_crushable || d <= 4 && s.crushable || e.object.code == "BFRT")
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
        let target = match u.code {
            "GGI" => e.stats.air || matches!(e.object.category, "vehicle" | "aircraft"),
            "E1" => {
                !e.stats.air
                    && (s.primary.range < slot.range
                        && !within(u.pos, e.object.pos, s.primary.range)
                        || i64::from(slot.damage(&e.stats)) * i64::from(s.primary.reload)
                            > i64::from(s.primary.damage(&e.stats)) * i64::from(slot.reload))
            }
            "DESO" => e.object.category == "infantry",
            _ => false,
        };
        count += usize::from(target);
    }
    if field.is_some() {
        // Avoid wasting a stance change on incidental damage to passing armor.
        return infantry >= 3
            || count >= 3
                && s.cost_known
                && s.price > 0
                && exposure * 100 >= i64::from(s.price) * 15;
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
                    && combatant(o.code)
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

impl Posture {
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
                    || !combatant(u.code)
                    || !t.book.known(u.code)
                    || (!save(u) && !matches!(u.code, "GGI" | "E1" | "DESO")))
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
                    if save(u) {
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
                    } else if wants(t, u, s)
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
                        && (save(u) || !wants(t, u, s) || age >= 240)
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

    pub fn submitted(&mut self, t: &Turn, orders: &[String]) {
        for r in self.requests.drain(..) {
            if r.frame != t.w.frame {
                continue;
            }
            let Some(u) = t.ids.get(r.actor) else {
                continue;
            };
            if t.w.actions(u).any(|a| {
                let valid = if let Some(goal) = r.goal {
                    text(a, "kind") == "move" && Cell::at(a) == Some(goal)
                } else {
                    text(a, "kind") == "deploy"
                };
                valid && orders.iter().any(|id| id == text(a, "id"))
            }) {
                self.states.insert(r.actor, r.next);
            }
        }
    }
}
