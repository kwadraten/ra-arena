//! Preserve local anti-air coverage between brief sightings. An alarm stores a
//! rules type and an approach, never a target handle or a guessed kill.
use crate::{
    combat::{Activity, Turn},
    economy::{BARRACKS, FACTORY, LAB, POWER, REFINERY, TANK, YARD},
    execute::{Intent, Plan},
    params::P,
    rules::Stats,
    world::*,
};
use ares_search::SCALE;
use ares_tasks::Actor;
use std::collections::BTreeMap;

mod barrier;
mod spacing;
#[cfg(test)]
mod tests;

const TOWERS: &[&str] = &["NAFLAK", "NASAM", "YAGGUN"];
const POST_PRIORITY: u8 = 224;
const MOBILE: &[&str] = &["HTK", "FV", "YTNK", "FLAKT"];

#[derive(Default)]
pub struct Controller {
    alarm: Option<Alarm>,
    posts: BTreeMap<Actor, Post>,
    pending: BTreeMap<Actor, Assignment>,
}

#[derive(Clone, Copy)]
struct Assignment {
    goal: Cell,
    // None denotes a stationary guard. For a march the accepted waypoint
    // can be much closer than the district it is assigned to protect.
    via: Option<Cell>,
}
struct Post {
    assignment: Assignment,
    issued: u32,
}
impl Post {
    fn renew(&self, site: Cell, pos: Cell, away: bool, frame: u32) -> bool {
        let Assignment { goal, via } = self.assignment;
        goal.d(site) > 16
            || !away && via.is_some()
            || away
                && (via.is_none()
                    || via.is_some_and(|p| p != goal && pos == p)
                    || frame.saturating_sub(self.issued) >= 160)
    }
}
struct Alarm {
    seen: u32,
    approach: Cell,
    payload: String,
    missile: bool,
    pressure: usize,
}
#[derive(Default)]
pub struct Screen {
    pub needs: Vec<(u8, &'static str)>,
    goal: Option<Cell>,
    payload: String,
    age: u32,
    fixed: usize,
    guards: usize,
    wanted: usize,
    barrier: barrier::Barrier,
}

fn value(code: &str) -> i32 {
    if YARD.contains(&code) {
        6
    } else if FACTORY.contains(&code) || REFINERY.contains(&code) {
        4
    } else if LAB.contains(&code) || BARRACKS.contains(&code) {
        3
    } else if POWER.contains(&code) {
        2
    } else {
        0
    }
}
fn radius(s: Stats, x: &Stats) -> i32 {
    let h = s.hit(x);
    if !x.air || h.damage <= 0 || h.suicide || !s.passive {
        return 0;
    }
    (h.range / SCALE).clamp(0, 32)
}
fn powered(t: &Turn, s: Stats) -> bool {
    !s.powered || s.power >= 0 || t.w.surplus.is_some_and(|p| p >= 0)
}
fn alarm(t: &Turn) -> Option<Alarm> {
    let w = t.w;
    let mut best = None;
    let mut count = [0, 0, 0];
    for e in t.intel.targets.iter().filter(|e| e.enemy).take(256) {
        let code = e.object.code;
        let (payload, missile, reach) = if let Some(s) = t.book.spawn(code) {
            (
                s.kind.as_str(),
                true,
                (e.stats.primary.range.max(e.stats.secondary.range) / SCALE + 14).clamp(20, 48),
            )
        } else if e.stats.missile_spawn {
            (code, true, 28)
        } else if e.stats.air
            && e.stats.primary.base > 0
            && !e.stats.primary.suicide
            && !matches!(code, "PDPLANE" | "SPYP")
        {
            (code, false, 36)
        } else {
            continue;
        };
        let from = e.center();
        let Some(d) = w
            .bases
            .iter()
            .take(128)
            .filter(|b| value(b.code) > 0)
            .map(|b| b.pos.d(from))
            .min()
        else {
            continue;
        };
        if d > reach * reach {
            continue;
        }
        let heavy = !missile && e.stats.full >= 800;
        // A launcher and its own rocket do not imply two racks.
        let bin = if e.stats.missile_spawn {
            2
        } else {
            usize::from(missile)
        };
        count[bin] += if heavy { 2 } else { 1 };
        let key = (!heavy, d, from, payload);
        if best.as_ref().is_none_or(|(k, _)| key < *k) {
            best = Some((key, missile));
        }
    }
    let ((_, _, approach, kind), missile) = best?;
    Some(Alarm {
        seen: w.frame,
        approach,
        payload: kind.to_owned(),
        missile,
        pressure: (if missile {
            count[1].max(count[2])
        } else {
            count[0]
        })
        .clamp(1, 4),
    })
}

impl Screen {
    pub fn report(&self) -> Option<serde_json::Value> {
        let goal = self.goal?;
        Some(
            serde_json::json!({"payload":self.payload, "age":self.age,"post":[goal.0,goal.1],
           "towers":self.fixed,"assigned":self.guards,"wanted":self.wanted,"requests":self.needs,
           "approach":self.barrier.lead.map(|p|[p.0,p.1]),"airHp":self.barrier.hp,"towerDamage":self.barrier.fixed,"mobileDamage":self.barrier.each}),
        )
    }

    pub fn bias(&self, t: &Turn, code: &str, at: Cell) -> i32 {
        let Some(goal) = self.goal.filter(|_| TOWERS.contains(&code)) else {
            return 0;
        };
        let x = t.book.get(&self.payload, "aircraft", 0, None);
        let r = radius(t.book.get(code, "building", 0, None), &x);
        if r == 0 {
            return 0;
        }
        let mut score = at.d(goal).min(500) * 4;
        for b in t.w.bases.iter().take(128) {
            if at.d(b.pos) <= r * r {
                score -= 40 * value(b.code);
            }
            if TOWERS.contains(&b.code) && at.d(b.pos) < 9 {
                score += 240
            }
        }
        score
    }

    fn request(&mut self, t: &Turn, x: &Stats) {
        let w = t.w;
        let cash = w.cash.unwrap_or(0);
        if cash <= 0 || self.fixed + self.guards >= self.wanted {
            return;
        }
        let allowed = |code: &str| {
            w.offers
                .iter()
                .any(|q| q["kind"] == "produce" && q["type"] == code)
        };
        let pending = |codes: &[&str]| {
            list(w.view, "production")
                .iter()
                .any(|q| codes.contains(&text(q, "type")))
        };
        let building_drain: i32 = list(w.view, "production")
            .iter()
            .take(8)
            .filter(|q| q["category"] == "building")
            .map(|q| {
                t.book
                    .get(text(q, "type"), "building", 0, None)
                    .power
                    .clamp(-2000, 0)
            })
            .sum();
        let mobile_ready = MOBILE
            .iter()
            .any(|&c| allowed(c) && radius(t.book.get(c, "", 0, None), x) > 0);
        // Do not count a single deposit twice across reinforcement lanes.
        let available =
            self.fixed + self.guards + usize::from(pending(TOWERS)) + usize::from(pending(MOBILE));
        let thin = w.count(TANK) < 4 && cash < 1650;
        if available >= self.wanted
            || (available > 0 && thin && x.missile_spawn && cash < 750)
            || (pending(TOWERS) || pending(MOBILE)) && (x.missile_spawn || cash < 1000)
        {
            return;
        }
        let fixed = (!mobile_ready || cash >= 850 || self.guards > 0)
            && self.fixed < self.wanted.div_ceil(2)
            && w.count(TOWERS) < 4
            && !pending(TOWERS);
        if fixed
            && let Some(&code) = TOWERS.iter().find(|&&code| {
                let s = t.book.get(code, "building", 0, None);
                radius(s, x) > 0
                    && allowed(code)
                    && (s.power >= 0
                        || w.surplus.is_some_and(|p| {
                            p.saturating_add(building_drain).saturating_add(s.power) >= 0
                        }))
            })
        {
            self.needs.push((242, code));
            if x.missile_spawn || thin {
                return;
            }
        }
        if self.guards + self.fixed + self.needs.len() >= self.wanted
            || pending(MOBILE)
            || w.count(MOBILE) > self.wanted + if self.barrier.lead.is_some() { 3 } else { 0 }
        {
            return;
        }
        if let Some(code) = MOBILE
            .iter()
            .copied()
            .filter(|&code| {
                let s = t.book.get(code, "", 0, None);
                allowed(code) && radius(s, x) > 0
            })
            .min_by_key(|&code| {
                let s = t.book.get(code, "", 0, None);
                (s.price > cash, code == "FLAKT" && self.guards == 0, s.price)
            })
        {
            self.needs.push((241, code));
        }
    }
}

// Cover a cluster on the approach side. A remote oil rig must not pull the
// whole home screen away. Only owned structures influence the hub score.
fn post(t: &Turn, from: Cell) -> Option<Cell> {
    let sites: Vec<_> =
        t.w.bases
            .iter()
            .take(128)
            .filter(|b| value(b.code) > 0)
            .collect();
    let b = sites
        .iter()
        .filter(|b| b.pos.d(from) <= 48 * 48)
        .max_by_key(|b| {
            let cover: i32 = sites
                .iter()
                .filter(|q| q.pos.d(b.pos) <= 81)
                .map(|q| value(q.code))
                .sum();
            cover * 6 + value(b.code) * 3 - from.d(b.pos).isqrt() * 3
        })?;
    let n = from.d(b.pos).isqrt().max(1);
    let dest = Cell(
        b.pos.0 + (from.0 - b.pos.0) * 3 / n,
        b.pos.1 + (from.1 - b.pos.1) * 3 / n,
    );
    let free = |p: Cell| {
        t.map.walk(p)
            && !t.map.obstruction(p)
            && sites.iter().all(|q| {
                p.d(q.pos) > 2
                    && (!REFINERY.contains(&q.code)
                        || p.d(crate::economy::unloading_pad(q.code, q.pos)) >= 9)
            })
    };
    (-3..=3)
        .flat_map(|x| (-3..=3).map(move |y| Cell(dest.0 + x, dest.1 + y)))
        .filter(|&p| free(p))
        .min_by_key(|&p| (p.d(dest), p.d(from)))
        .or(Some(b.pos))
}

impl Controller {
    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        let w = t.w;
        self.pending.clear();
        if !t.policy.knobs.on("security")
            || !t.policy.knobs.on("missile-defense")
            || w.bases.is_empty()
        {
            *self = Self::default();
            return;
        }
        if let Some(seen) = alarm(t) {
            self.alarm = Some(seen);
        }
        let Some(signal) = &self.alarm else { return };
        if w.frame < signal.seen || w.frame - signal.seen > if signal.missile { 2400 } else { 1280 }
        {
            *self = Self::default();
            return;
        }
        let Some(goal) = post(t, signal.approach) else {
            return;
        };
        let x = t.book.get(&signal.payload, "aircraft", 0, None);
        if !x.air {
            return;
        }
        let fixed = w
            .bases
            .iter()
            .take(128)
            .filter(|&&b| {
                let s = t.book.profile(b);
                let r = radius(s, &x);
                r > 0 && powered(t, s) && goal.d(b.pos) <= r * r
            })
            .count();
        let mut screen = Screen {
            goal: Some(goal),
            payload: signal.payload.clone(),
            age: w.frame - signal.seen,
            fixed,
            wanted: if signal.missile {
                let layers = t.policy.knobs.get(P::InterceptMissileLayers) as usize;
                (signal.pressure + 1).min(layers)
            } else {
                (signal.pressure + 1).min(4)
            },
            ..Default::default()
        };
        screen.barrier = barrier::assess(t, signal, &x, goal);
        let forward = screen.barrier.lead.is_some();
        let home = goal;
        let goal = screen.barrier.lead.unwrap_or(home);
        if forward {
            screen.wanted = screen.wanted.max((fixed + screen.barrier.mobile).min(9));
            a.events.push("raid_intercept");
        }
        let mut eligible = Vec::new();
        for (&id, &u) in t.ids.units.iter().take(512) {
            if a.occupied.contains(&id)
                || a.riders.contains_key(&id)
                || !MOBILE.contains(&u.code)
                || u.hp.is_some_and(|v| v < 30)
                || u.pos.d(goal) > if forward { 36 * 36 } else { 18 * 18 }
            {
                continue;
            }
            let s = t.book.profile(u);
            let r = radius(s, &x);
            if r == 0 || !powered(t, s) {
                continue;
            }
            let shooting = forward && u.pos.d(signal.approach) <= r * r && signal.seen == w.frame;
            let near =
                shooting || u.pos.d(goal) <= (r - 2).clamp(2, if forward { 3 } else { 6 }).pow(2);
            if !near
                && (!u.can("march") || !t.map.walk(goal) || t.intel.knowledge.avoid(u.pos, goal))
            {
                continue;
            }
            eligible.push((
                !shooting,
                !near,
                !self.posts.contains_key(&id),
                u.pos.d(goal),
                id,
                u,
                r,
            ));
        }
        eligible.sort_by_key(|v| (v.0, v.1, v.2, v.3));
        let mut keep = Vec::new();
        let mut line = spacing::Line::new(t, home, &screen, signal, &x);
        // A low-health first bomber should not release the rest of the AA
        // directly underneath it. Keep nearby shooters until it passes.
        let active = if line.is_some() {
            eligible.iter().take_while(|e| !e.0).count().min(8)
        } else {
            0
        };
        for (_, away, _, _, id, u, r) in eligible
            .into_iter()
            .take(screen.wanted.saturating_sub(fixed).max(active))
        {
            let site = t.map.slot(signal.approach, goal, screen.guards);
            let site = if forward {
                barrier::post(t, home, goal, site)
            } else {
                site
            };
            let place = line.as_mut().and_then(|l| l.assign(t, u, r));
            let dodge = place.as_ref().is_some_and(|p| p.dodge);
            let away = if let Some(p) = &place {
                dodge || u.pos.d(signal.approach) > r * r && u.pos.d(p.site) > 2
            } else {
                away
            };
            let site = place.map_or(site, |p| p.site);
            if dodge {
                a.events.push("raid_sidestep");
            }
            keep.push(id);
            a.occupied.insert(id);
            screen.guards += 1;
            let shot = t
                .intel
                .targets
                .iter()
                .filter(|e| {
                    e.enemy && e.object.code == signal.payload && e.center().d(u.pos) <= r * r
                })
                .filter_map(|e| {
                    w.actions(u)
                        .find(|q| q["kind"] == "attack" && q["target"] == e.object.id)
                        .map(|q| (goal.d(e.center()), q))
                })
                .min_by_key(|(d, _)| *d);
            if let Some((_, o)) = shot.filter(|_| !dodge) {
                out.push((243, Intent::Offered(o)));
            } else if self
                .posts
                .get(&id)
                .is_none_or(|p| p.renew(site, u.pos, away, w.frame))
            {
                if away {
                    if dodge {
                        a.direct_legs.insert(id, site);
                    }
                    out.push((POST_PRIORITY, Intent::Route(u, site, false)));
                } else if u.can("guard") {
                    out.push((POST_PRIORITY, Intent::Stance(u, "guard")));
                } else {
                    continue;
                }
                self.pending.insert(
                    id,
                    Assignment {
                        goal: site,
                        via: away.then_some(site),
                    },
                );
            }
        }
        self.posts.retain(|k, _| keep.contains(k));
        screen.request(t, &x);
        a.screen = screen;
    }
    /// Bind to the actual routed request, before actor arbitration. A different
    /// move by the same vehicle, including a fallback, cannot confirm this job.
    pub fn routed(&mut self, t: &Turn, plan: &Plan) {
        self.pending.retain(|&id, assignment| {
            if assignment.via.is_none() {
                return true;
            }
            let Some(u) = t.ids.get(id) else { return false };
            assignment.via = plan.iter().find_map(|&(rank, order)| match order {
                Intent::Route(o, p, false) if rank == POST_PRIORITY && o.id == u.id => Some(p),
                _ => None,
            });
            assignment.via.is_some()
        });
    }
    pub fn submitted(&mut self, t: &Turn, sent: &[String]) {
        for (&id, &assignment) in &self.pending {
            let Some(u) = t.ids.get(id) else { continue };
            let key = if let Some(p) = assignment.via {
                format!("r:{}:march:{}:{}:{}", t.w.tick, u.id, p.0, p.1)
            } else {
                format!("r:{}:guard:{}", t.w.tick, u.id)
            };
            if sent.contains(&key) {
                self.posts.insert(
                    id,
                    Post {
                        assignment,
                        issued: t.w.frame,
                    },
                );
            }
        }
    }
}
