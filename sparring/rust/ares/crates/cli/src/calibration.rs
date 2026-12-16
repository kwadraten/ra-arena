//! Short-window compatibility checks. No command, target, or rule changes.
use crate::{
    combat::Turn,
    rules::{Effect, Stats},
    strategic::Target,
    world::{Cell, Object, list, text, valid},
};
use ares_search::{Hit, SCALE};
use ares_tasks::Actor;
use serde_json::{Value, json};
use std::collections::BTreeMap;
mod clock;
pub(crate) use clock::Estimate;
#[cfg(test)]
mod tests;

const LIMIT: usize = 8;
const DT: u32 = 16;
const SAMPLES: usize = 4;

#[derive(Default)]
pub struct Calibration {
    timing: clock::Timing,
    last: Option<u32>,
    pending: Vec<Trial>,
    submitted: u64,
    started: u64,
    drops: BTreeMap<&'static str, u64>,
    windows: [[u64; 7]; SAMPLES],
    repair_compatible: [u64; SAMPLES],
    examples: Vec<Value>,
}
struct Trial {
    trace: Option<clock::Trace>,
    actor: Actor,
    source: String,
    kind: String,
    owner: String,
    cell: Cell,
    start: u32,
    pct: i32,
    last_pct: i32,
    full: i32,
    rank: i32,
    hit: Hit,
    arc: bool,
    delay: u32,
    checks: usize,
}

// Public HP is a 5% floor. A surviving zero bucket contains positive HP.
pub(crate) fn bucket(full: i32, pct: i32) -> Option<(i32, i32)> {
    if !(1..=100000).contains(&full) || !(0..=100).contains(&pct) || pct % 5 != 0 {
        return None;
    }
    let lo = ((full * pct + 99) / 100).max(1);
    let hi = ((full * (pct + 5) + 99) / 100 - 1).min(full);
    (lo <= hi).then_some((lo, hi))
}
fn loss(full: i32, before: i32, after: i32) -> Option<(i32, i32)> {
    if after > before {
        return None;
    }
    let (a, b) = bucket(full, before)?;
    let (c, d) = bucket(full, after)?;
    Some(((a - d).max(0), b - c))
}

pub(crate) fn distance(u: Object, t: Target) -> i32 {
    let (w, h) = if t.stats.building {
        t.stats.footprint
    } else {
        (1, 1)
    };
    let x = (u.pos.0 - t.center().0) * SCALE + (1 - w) * SCALE / 2;
    let y = (u.pos.1 - t.center().1) * SCALE + (1 - h) * SCALE / 2;
    ((i64::from(x).pow(2) + i64::from(y).pow(2)) as u64).isqrt() as i32
}
fn eligible(s: Stats, t: Stats) -> Option<Hit> {
    let slot = s.primary;
    let h = s.hit(&t);
    if s.gunner
        || s.air
        || t.air
        || s.deployer
        || slot.effect != Effect::Damage
        || slot.inaccurate
        || slot.sonic
        || slot.suicide
        || slot.rad_level > 0
        || slot.burst != 1
        || slot.base <= 0
        || slot.damage(&t) <= 0
        || !slot.ground
        || slot.reload <= 0
        || slot.range <= 0
        || !(slot.inviso || slot.arcing)
        || h.damage <= 0
        || h.reload < 1
    {
        return None;
    }
    Some(h)
}

fn unique<'a>(
    turn: &Turn<'_, 'a>,
    code: &str,
    owner: &str,
    last: Cell,
    speed: i32,
) -> Result<Target<'a>, &'static str> {
    let radius = (1 + speed * DT as i32 / SCALE).clamp(1, 8);
    let mut candidates = turn.intel.targets.iter().filter(|t| {
        t.enemy
            && t.object.code == code
            && text(t.object.raw, "owner") == owner
            && t.object.pos.d(last) <= radius * radius
    });
    let t = candidates.next().ok_or("lost_contact")?;
    if candidates.next().is_some() {
        return Err("ambiguous");
    }
    if t.stats.building && t.object.pos != last {
        return Err("relocated");
    }
    Ok(*t)
}

fn isolated(turn: &Turn, actor: Object, t: Target) -> Result<(), &'static str> {
    if turn.w.units.len() + turn.w.bases.len() > 256 {
        return Err("capacity");
    }
    if turn.intel.projectiles.iter().any(|p| p.d(t.center()) <= 4) {
        return Err("projectile");
    }
    if list(turn.w.view, "allies")
        .iter()
        .any(|v| Cell::at(v).is_some_and(|p| p.d(t.center()) <= 256))
    {
        return Err("ally");
    }
    for &o in turn.w.units.iter().chain(&turn.w.bases) {
        if o.id == actor.id {
            continue;
        }
        let other = turn.book.profile(o);
        let h = other.hit(&t.stats);
        let range = h.range.max(other.primary.range).max(other.secondary.range);
        if (range > 0 || other.can_occupy || other.gunner)
            && distance(o, t)
                <= range.max(if other.can_occupy || other.gunner {
                    8 * SCALE
                } else {
                    0
                }) + h.splash
                    + SCALE
        {
            return Err("multiple");
        }
    }
    Ok(())
}

impl Trial {
    fn begin(turn: &Turn, u: Object, t: Target) -> Result<Self, &'static str> {
        let owner = text(t.object.raw, "owner");
        if !t.enemy || !valid(owner) || !turn.book.known(u.code) || !turn.book.known(t.object.code)
        {
            return Err("unknown");
        }
        let s = turn.book.profile(u);
        let hit = eligible(s, t.stats).ok_or("special")?;
        let d = distance(u, t);
        if d < hit.min || d > hit.range {
            return Err("range");
        }
        let pct = t.object.hp.ok_or("hp")?;
        bucket(t.stats.full, pct).ok_or("hp")?;
        unique(turn, t.object.code, owner, t.center(), t.stats.speed)?;
        isolated(turn, u, t)?;
        let arc = s.primary.arcing && !s.primary.inviso;
        // Stock game travel proxy only. Do not treat early non-arrival as an observed miss.
        let delay = if arc {
            let speed = (7.2 * f64::from(d)).sqrt().floor().max(1.);
            (f64::from(d) / (0.9 * speed)).ceil() as u32
        } else {
            0
        };
        Ok(Self {
            trace: clock::Trace::begin(turn, u, t, hit),
            actor: turn.ids.id(u),
            source: u.code.to_owned(),
            kind: t.object.code.to_owned(),
            owner: owner.to_owned(),
            cell: t.center(),
            start: turn.w.frame,
            pct,
            last_pct: pct,
            full: t.stats.full,
            rank: s.veteran as i32,
            hit,
            arc,
            delay,
            checks: 0,
        })
    }

    fn prediction(&self, elapsed: u32) -> (i32, i32) {
        let count = 1 + (elapsed as i32 - 1) / self.hit.reload;
        ((self.hit.damage * count).min(self.full), count)
    }
    fn check(&mut self, turn: &Turn) -> Result<Observation, &'static str> {
        let elapsed = turn.w.frame.saturating_sub(self.start);
        if elapsed != (self.checks as u32 + 1) * DT {
            return Err("gap");
        }
        let u = turn.ids.get(self.actor).ok_or("lost_actor")?;
        if !turn.ids.previous.contains_key(&self.actor) || u.code != self.source {
            return Err("lost_actor");
        }
        let reference = turn.book.get(&self.kind, "", 0, None);
        let t = unique(turn, &self.kind, &self.owner, self.cell, reference.speed)?;
        let s = turn.book.profile(u);
        let hit = eligible(s, t.stats).ok_or("changed")?;
        if t.stats.full != self.full
            || s.veteran as i32 != self.rank
            || hit.damage != self.hit.damage
            || hit.reload != self.hit.reload
        {
            return Err("changed");
        }
        let d = distance(u, t);
        if d > hit.range || d < hit.min {
            return Err("moved");
        }
        isolated(turn, u, t)?;
        let pct = t.object.hp.ok_or("hp")?;
        if pct > self.last_pct {
            return Err("healing");
        }
        let (lo, hi) = loss(self.full, self.pct, pct).ok_or("hp")?;
        if let Some(trace) = &mut self.trace {
            trace.observe(turn, u, t, hit, elapsed, (self.last_pct, pct));
        }
        self.checks += 1;
        self.last_pct = pct;
        self.cell = t.center();
        let (upper, count) = self.prediction(elapsed);
        Ok(Observation {
            elapsed,
            lo,
            hi,
            upper,
            count,
            late: self.arc && elapsed <= self.delay,
            repair: crate::production::repair_window(turn.book, t.stats, self.start, elapsed).0,
        })
    }
}

struct Observation {
    elapsed: u32,
    lo: i32,
    hi: i32,
    upper: i32,
    count: i32,
    late: bool,
    repair: i32,
}

impl Calibration {
    pub fn observe(&mut self, turn: &Turn) {
        let now = turn.w.frame;
        if self.last == Some(now) {
            return;
        }
        if self.last.is_some_and(|t| t > now) {
            *self = Self::default();
        }
        self.last = Some(now);
        self.timing.advance();
        self.examples.clear();
        self.pending.retain_mut(|p| match p.check(turn) {
            Err(key) => {
                *self.drops.entry(key).or_default() += 1;
                false
            }
            Ok(o) => {
                if p.checks == SAMPLES {
                    self.timing.record(p);
                }
                let row = &mut self.windows[p.checks - 1];
                row[0] += 1;
                if o.late {
                    row[1] += 1;
                } else {
                    row[2] += u64::from(o.lo > 0);
                    row[3] += u64::from(o.lo > o.upper);
                    row[4] += u64::from(o.lo > 0 && o.lo <= p.hit.damage && p.hit.damage <= o.hi);
                    row[5] += u64::from(o.lo > p.hit.damage && o.lo <= o.upper);
                    if o.lo > 0
                        && o.hi < p.hit.damage
                        && o.hi.saturating_add(o.repair) >= p.hit.damage
                    {
                        self.repair_compatible[p.checks - 1] += 1;
                    }
                    row[6] += u64::from(
                        o.lo > 0
                            && (1..=o.count).any(|i| (o.lo..=o.hi).contains(&(i * p.hit.damage))),
                    );
                }
                if self.examples.len() < 2 {
                    self.examples.push(json!([
                        p.source,
                        p.kind,
                        o.elapsed,
                        p.hit.damage,
                        o.upper,
                        o.lo,
                        o.hi,
                        o.late
                    ]));
                }
                p.checks < SAMPLES
            }
        });
    }
    pub fn submitted(&mut self, turn: &Turn, orders: &[String]) {
        if orders.is_empty() || self.last != Some(turn.w.frame) {
            return;
        }
        let chosen = orders
            .iter()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        for (id, u) in &turn.ids.units {
            let a = turn.w.actions(*u).find(|a| chosen.contains(text(a, "id")));
            if a.is_none()
                && !orders
                    .iter()
                    .any(|q| q.starts_with("r:") && q.split(':').nth(3) == Some(u.id))
            {
                continue;
            }
            self.pending.retain(|p| {
                if p.actor != *id {
                    return true;
                }
                *self.drops.entry("new_order").or_default() += 1;
                false
            });
            let Some(a) = a.filter(|a| a["kind"] == "attack") else {
                continue;
            };
            self.submitted += 1;
            if self.pending.len() >= LIMIT {
                *self.drops.entry("capacity").or_default() += 1;
                continue;
            }
            let trial = turn
                .intel
                .by_id(text(a, "target"))
                .ok_or("lost_contact")
                .and_then(|t| Trial::begin(turn, *u, t));
            match trial {
                Ok(p) => {
                    if let Some(t) = turn.intel.by_id(text(a, "target"))
                        && let Some(x) = self.estimate(turn, *id, t)
                    {
                        self.timing.forecasts.push(json!([
                            p.source, p.kind, x.earliest, x.latest, x.delay, x.samples, x.phase
                        ]));
                    }
                    self.started += 1;
                    self.pending.push(p);
                }
                Err(k) => *self.drops.entry(k).or_default() += 1,
            }
        }
    }
    pub fn diagnostics(&self) -> Value {
        let forecast = self
            .pending
            .iter()
            .filter(|p| p.checks == 0)
            .map(|p| {
                let bounds: [i32; SAMPLES] =
                    std::array::from_fn(|j| p.prediction((j as u32 + 1) * DT).0);
                json!([p.source, p.kind, p.hit.damage, bounds, p.delay])
            })
            .collect::<Vec<_>>();
        json!({"clock":self.timing.diagnostics(),"repairCompatible":self.repair_compatible,"forecast":forecast,"ordered":self.submitted,"started":self.started,"pending":self.pending.len(),
 "dropped":self.drops,"windows":self.windows,"examples":self.examples})
    }
}
