//! Conservative movement from the YR public projectile samples.
//! No projectile identity, source, victim, damage or hit is reported by this channel.
use crate::{
    combat::{Activity, Turn, combatant},
    execute::{Intent, Plan},
    world::{Cell, list, num, text},
};
use buro_tasks::Actor;
use serde_json::Value;

#[cfg(test)]
mod tests;

const MAX_POINTS: usize = 48;
const STEP: u32 = 16;

// One unit here is one public quantization bin (1/16 map cell).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Dot(i32, i32, i32);

impl Dot {
    fn parse(v: &Value) -> Option<Self> {
        let bin = |key| num(v, key).filter(|v| v % 16 == 0).map(|v| v / 16);
        let axis = |key| bin(key).filter(|v| (0..8192).contains(v));
        Some(Self(
            axis("x")?,
            axis("y")?,
            bin("z").filter(|z| (-512..=2048).contains(z))?,
        ))
    }
    fn delta(self, prev: Self) -> Self {
        Self(self.0 - prev.0, self.1 - prev.1, self.2 - prev.2)
    }
    fn d(self, p: Cell) -> i32 {
        (self.0 - 16 * p.0 - 8).pow(2) + (self.1 - 16 * p.1 - 8).pow(2)
    }
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    point: Dot,
    drift: Option<Dot>,
}

#[derive(Clone, Copy, Debug)]
pub struct Motion {
    from: Dot,
    to: Dot,
}
impl Motion {
    /// A continuation along this short, stable observed path. This only
    /// tests geometry and never asserts who fired or what was targeted.
    pub fn crossing(self, source: Cell, target: Cell) -> Option<i32> {
        if source == target || self.from.d(target) > 96 * 96 {
            return None;
        }
        let Dot(dx, dy, _) = self.to.delta(self.from);
        let offset = |p: Cell| (16 * p.0 + 8 - self.from.0, 16 * p.1 + 8 - self.from.1);
        let dist2 = dx * dx + dy * dy;
        if dist2 == 0 {
            return None;
        }
        let projects = |p| {
            let (x, y) = offset(p);
            let axis = x * dx + y * dy;
            let cross = i64::from(x * dy - y * dx);
            (cross * cross <= i64::from(dist2 * 100)).then_some(axis)
        };
        let origin = projects(source)?;
        let end = projects(target)?;
        if origin >= 0 || end <= 0 || end > dist2 * 3 {
            return None;
        }
        Some(((16 * end + dist2 - 1) / dist2).clamp(1, 48))
    }
    /// For a slow vehicle the projected path can be too close to clear.
    /// Use the along-track arrival time, leaving two frames for turn-in.
    /// This is an optimistic motion bound, not a projectile hit test.
    fn time_to_step(self, at: Cell, speed: i32) -> bool {
        if self.to.d(at) > 36 || self.from.d(at) < 16 * 16 {
            return false;
        }
        let Dot(dx, dy, _) = self.to.delta(self.from);
        let length = dx * dx + dy * dy;
        let along = (at.0 * 16 + 8 - self.from.0) * dx + (at.1 * 16 + 8 - self.from.1) * dy;
        if length == 0 || along <= 0 {
            return false;
        }
        let frames = 16 * along / length;
        (frames - 2) * speed >= 128
    }
    pub fn threatens(self, at: Cell) -> bool {
        self.to.d(at) <= 100 && self.from.d(at) > self.to.d(at)
    }
    pub fn penalty(self, from: Cell, p: Cell) -> i32 {
        if !self.threatens(from) && !self.threatens(p) {
            return 0;
        }
        let Dot(dx, dy, _) = self.to.delta(self.from);
        let cross = (dx * (p.1 - from.1) - dy * (p.0 - from.0)).abs();
        let travel = (dx * dx + dy * dy).isqrt().max(1);
        let lateral = (cross * 16 / travel).min(16);
        900 * (16 - lateral) / 16 + (256 - self.to.d(p)).max(0) * 3
    }
}

fn nearest(here: Dot, points: &[Sample]) -> Option<usize> {
    let mut best = (i32::MAX, None);
    let mut second = i32::MAX;
    for (i, item) in points.iter().enumerate() {
        let Dot(x, y, z) = here.delta(item.point);
        let d = x * x + y * y + z * z;
        if d < best.0 {
            second = best.0;
            best = (d, Some(i));
        } else {
            second = second.min(d);
        }
    }
    // Require separation beyond rounding, also when two points share a bin.
    best.1
        .filter(|_| best.0 <= 48 * 48 && second > best.0 + 32 + best.0 / 2)
}

fn infer(old: &[Sample], now: &mut [Sample]) -> Vec<Motion> {
    let mut motions = vec![];
    for i in 0..now.len() {
        let p = now[i].point;
        let Some(j) = nearest(p, old) else { continue };
        let prev = old[j];
        if nearest(prev.point, now) != Some(i) {
            continue;
        }
        let v = p.delta(prev.point);
        if !(12 * 12..=44 * 44).contains(&(v.0 * v.0 + v.1 * v.1)) || !(-12..=1).contains(&v.2) {
            continue;
        }
        now[i].drift = Some(v);
        if let Some(before) = prev.drift {
            let Dot(x, y, z) = v.delta(before);
            if x.abs() <= 2 && y.abs() <= 2 && z.abs() <= 3 {
                motions.push(Motion {
                    from: p,
                    to: Dot(p.0 + v.0, p.1 + v.1, p.2 + v.2),
                });
            }
        }
    }
    motions
}

#[derive(Clone, Copy)]
struct Attempt {
    actor: Actor,
    from: Cell,
    goal: Cell,
    frame: u32,
}

#[derive(Default)]
pub struct Evasion {
    frame: Option<u32>,
    previous: Vec<Sample>,
    pending: Option<Attempt>,
    sent: Option<Attempt>,
    rest: Option<u32>,
}

impl Evasion {
    fn observe(&mut self, turn: &Turn, tasks: &mut Activity) -> Vec<Motion> {
        let w = turn.w;
        self.pending = None;
        if self.frame.and_then(|f| f.checked_add(STEP)) != Some(w.frame) {
            if self.sent.is_some() {
                tasks.interrupted += 1;
                tasks.events.push("evasion_gap");
            }
            *self = Self::default();
        }
        self.frame = Some(w.frame);
        if let Some(sent) = self.sent.take() {
            let at_goal = turn.ids.get(sent.actor).is_some_and(|u| u.pos == sent.goal);
            if at_goal {
                // An offset is observable. Avoided damage is counterfactual.
                tasks.events.push("evasion_offset_observed");
            } else {
                tasks.interrupted += 1;
                tasks.events.push("evasion_unconfirmed");
            }
        }
        let raw = list(w.view, "enemyProjectiles");
        if turn.intel.projectiles.is_empty()
            || raw.len() > MAX_POINTS
            || raw.len() != turn.intel.projectiles.len()
        {
            self.previous.clear();
            return vec![];
        }
        let Some(mut samples) = raw
            .iter()
            .map(|v| {
                Some(Sample {
                    point: Dot::parse(v)?,
                    drift: None,
                })
            })
            .collect::<Option<Vec<_>>>()
        else {
            self.previous.clear();
            return vec![];
        };
        let motions = infer(&self.previous, &mut samples);
        self.previous = samples;
        motions
    }

    pub fn plan<'a>(&mut self, turn: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if self.frame == Some(turn.w.frame) {
            return;
        }
        let motion = self.observe(turn, tasks);
        tasks.paths.clone_from(&motion);
        let w = turn.w;
        if motion.is_empty()
            || w.limit == 0
            || w.units.len() > 192
            || w.targets.len() > 192
            || w.bases.len() > 192
            || self.rest.is_some_and(|at| w.frame.saturating_sub(at) < 64)
        {
            return;
        }
        let mut best = None;
        let mut score = 0;
        let protect = turn.policy.knobs.on("veteran-evasion");
        for (&actor, &u) in &turn.ids.units {
            let Some(rank @ (0 | 1 | 3)) = num(u.raw, "veterancy") else {
                continue;
            };
            if u.category != "vehicle"
                || !combatant(turn.book, u.code)
                || !turn.book.known(u.code)
                || !matches!(u.hp, Some(30..=100))
                || tasks.occupied.contains(&actor)
                || tasks.riders.contains_key(&actor)
                || !turn
                    .ids
                    .previous
                    .get(&actor)
                    .is_some_and(|(p, _, _)| *p == u.pos)
                || !motion
                    .iter()
                    .any(|m| m.to.d(u.pos) <= 36 && m.from.d(u.pos) >= 16 * 16)
                || out.iter().any(|(_, i)| match i {
                    Intent::Offered(a) => text(a, "unit") == u.id,
                    Intent::Route(o, ..)
                    | Intent::Stance(o, ..)
                    | Intent::Shell(o, _)
                    | Intent::Interact(o, ..) => o.id == u.id,
                    Intent::Drop(..) => false,
                })
            {
                continue;
            }
            let s = turn.book.profile(u);
            let valuable = rank > 0 || s.price > 1000;
            if s.seats > 0
                || s.air
                || s.aircraft
                || s.amphibious
                || s.naval
                || !s.cost_known
                || s.price <= 0
                || valuable && (!protect || !motion.iter().any(|m| m.time_to_step(u.pos, s.speed)))
                || !valuable && s.speed < 16
                || s.primary.base <= 0
                || s.primary.suicide
                || s.full <= 1
            {
                continue;
            }
            // Contextual damage proxy only. No attempt to link any point to an enemy ID.
            let harm = w
                .targets
                .values()
                .filter(|e| w.enemy(e.id) && u.pos.d(e.pos) <= 12 * 12 && turn.book.known(e.code))
                .filter_map(|e| {
                    let hit = turn.book.profile(*e).hit(&s);
                    // Coarse public cells and possible movement since launch.
                    let reach = (hit.range / 256).clamp(0, 12) + 1;
                    (u.pos.d(e.pos) <= reach * reach).then_some(hit.damage)
                })
                .max()
                .unwrap_or_default();
            let hp = i64::from(s.full) * i64::from(u.hp.unwrap_or(100)) / 100;
            let exposure = i64::from(harm).clamp(0, hp.max(1)) * i64::from(s.price) / hp.max(1);
            if i64::from(harm) * 10 < hp.max(1) && !(valuable && exposure >= 90) {
                continue;
            }
            let density = |p: Cell| {
                w.units
                    .iter()
                    .filter(|other| other.id != u.id && other.pos.d(p) <= 2)
                    .count() as i32
            };
            let start = density(u.pos);
            for a in w.actions(u).take(96).filter(|a| text(a, "kind") == "move") {
                let Some(p) = Cell::at(a) else { continue };
                if u.pos.d(p) != 1
                    || !turn.map.visible(p)
                    || !turn.map.walk(p)
                    || w.units.iter().chain(&w.bases).any(|o| o.pos == p)
                    || w.targets.values().any(|e| {
                        e.pos == p
                            || w.enemy(e.id) && p.d(e.pos) < u.pos.d(e.pos) && p.d(e.pos) <= 64
                    })
                    || self.previous.iter().any(|q| q.point.d(p) < 16 * 16)
                    || motion.iter().any(|m| m.to.d(p) < 14 * 14)
                    || density(p) > start
                {
                    continue;
                }
                let lateral = motion.iter().any(|m| {
                    let Dot(dx, dy, _) = m.to.delta(m.from);
                    m.to.d(u.pos) <= 36
                        && m.from.d(u.pos) >= 16 * 16
                        && (!valuable || m.time_to_step(u.pos, s.speed))
                        && (dx * (p.0 - u.pos.0) + dy * (p.1 - u.pos.1)).abs() <= 5
                });
                if !lateral {
                    continue;
                }
                let rating = (i64::from(harm) * 100 / hp.max(1)).min(100) as i32
                    + 4 * (start - density(p))
                    + s.speed.min(32) / 4
                    + if valuable {
                        (exposure / 20).min(35) as i32 + rank * 3
                    } else {
                        0
                    };
                if rating > score {
                    score = rating;
                    best = Some((
                        valuable,
                        Attempt {
                            actor,
                            from: u.pos,
                            goal: p,
                            frame: w.frame,
                        },
                        a,
                    ));
                }
            }
        }
        if let Some((valuable, claim, a)) = best {
            if valuable {
                tasks.events.push("evasion_priority");
            }
            self.pending = Some(claim);
            tasks.occupied.insert(claim.actor);
            tasks.opportunities += 1;
            tasks.events.push("evasion_claim");
            out.push((195, Intent::Offered(a)));
        }
    }

    pub fn submitted(&mut self, turn: &Turn, orders: &[String]) {
        let Some(m) = self.pending.take() else { return };
        if m.frame == turn.w.frame
            && let Some(u) = turn.ids.get(m.actor)
            && u.pos == m.from
            && turn.w.actions(u).any(|a| {
                text(a, "kind") == "move"
                    && Cell::at(a) == Some(m.goal)
                    && orders.iter().any(|id| id == text(a, "id"))
            })
        {
            self.sent = Some(m);
            self.rest = Some(m.frame);
        }
    }
}
