//! Bounded local imperfect-information RTS search. No protocol, game installation,
//! random generator or wall clock. Positions and reach are in 1/256 map cells.
pub mod exchange;
pub mod planning;
mod rollout;
mod strategy;
pub use rollout::evaluate;
pub use strategy::{Algorithm, Budget, Decision, search};
pub const MAX_ACTORS: usize = 48;
pub const MAX_FRIENDS: usize = 20;
pub const SCALE: i32 = 256;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd)]
pub struct Point(pub i32, pub i32);
impl Point {
    pub fn distance(self, b: Self) -> i32 {
        let x = i64::from(self.0) - i64::from(b.0);
        let y = i64::from(self.1) - i64::from(b.1);
        (x * x + y * y).isqrt() as i32
    }
    pub fn toward(self, b: Self, step: i32) -> Self {
        let d = self.distance(b);
        if d <= step {
            return b;
        }
        Self(
            self.0 + ((b.0 - self.0) as i64 * step as i64 / d as i64) as i32,
            self.1 + ((b.1 - self.1) as i64 * step as i64 / d as i64) as i32,
        )
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Body {
    pub pos: Point,
    pub hp: i32,
    pub full: i32,
    /// Replacement price with a strategic opportunity adjustment.
    pub value: i32,
    /// Tie-break and persistent threat value in the scripts.
    pub threat: i32,
    pub speed: i32,
    /// Remaining cooldown at the root. Zero when no reliable estimate exists.
    pub ready: i32,
    pub group: u16,
    /// Criticality prior, including time-limited abilities and uncertain local matchups.
    pub urgency: i32,
    pub power: i32,
    pub powered: bool,
    /// Only normal vehicle/infantry targets are eligible for scripted pursuit.
    pub mobile: bool,
    /// Infantry targets contribute to local crush density.
    pub infantry: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Hit {
    /// Damage per projectile. Zero burst uses the single-shot default.
    pub burst: u8,
    /// Tracking the same target during approach can differ from passive acquisition.
    pub locked: bool,
    /// No passive engagement of an unoffered or forbidden target in this abstraction.
    pub no_auto: bool,
    pub damage: i32,
    pub range: i32,
    pub min: i32,
    pub reload: i32,
    /// Passive acquisition during movement AND the relevant fire gates pass.
    pub moving: bool,
    /// A suicide trigger consumes its owner. Only the owner's death blast
    /// table can damage another body, regardless of nominal weapon damage.
    pub suicide: bool,
    pub splash: i32,
    pub edge: i32,
}
impl Hit {
    fn triggers(self) -> bool {
        self.suicide || self.damage > 0
    }
    fn valid(self) -> bool {
        (0..=100_000).contains(&self.damage)
            && self.burst <= 64
            && (0..=128 * SCALE).contains(&self.range)
            && (0..=self.range).contains(&self.min)
            && (0..=10000).contains(&self.reload)
            && (self.damage == 0 || self.reload > 0)
            && (0..=32 * SCALE).contains(&self.splash)
            && (0..=100).contains(&self.edge)
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Blast {
    pub damage: i32,
    pub radius: i32,
    /// Percentage of the central damage at the outer edge.
    pub edge: i32,
}
impl Blast {
    pub fn at(self, d: i32) -> i32 {
        if self.radius <= 0 || d > self.radius {
            return 0;
        }
        (self.damage as i64 * (100 * self.radius as i64 - (100 - self.edge) as i64 * d as i64)
            / (100 * self.radius as i64)) as i32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Act {
    #[default]
    Guard,
    Pursue(usize),
    Move(Point),
    /// The engine receives an ordinary move. Contact is only a projected outcome.
    Cross(usize, Point),
}

#[derive(Clone, Debug)]
pub struct Menu {
    /// Same script index for all members of a stratum during SSS.
    pub scripts: [Act; 5],
    /// Includes individual actions outside the script portfolio.
    pub legal: Vec<Act>,
}

#[derive(Clone, Debug, Default)]
pub struct Battle {
    /// Friendly followed by hostile. Some friendly actors may be fixed sinks/defenders.
    pub actors: Vec<Body>,
    pub friendly: usize,
    pub hits: Vec<Hit>,
    pub blasts: Vec<Blast>,
    /// Flattened attacker/target pairs which may crush on contact.
    pub crush: Vec<bool>,
    /// One per controllable actor in the prefix of the friendly slice.
    pub menus: Vec<Menu>,
    /// Estimated power margins, including contributors outside the local scene.
    pub margins: [i32; 2],
    /// An objective used to distinguish progress from standing still.
    pub goal: Option<Point>,
}
impl Battle {
    pub fn hit(&self, a: usize, b: usize) -> Hit {
        self.hits[a * self.actors.len() + b]
    }
    pub fn blast(&self, a: usize, b: usize) -> Blast {
        self.blasts[a * self.actors.len() + b]
    }
    pub fn can_crush(&self, a: usize, b: usize) -> bool {
        let n = self.actors.len();
        a < n
            && b < n
            && a != b
            && (a < self.friendly) != (b < self.friendly)
            && self.crush.get(a * n + b).copied().unwrap_or(false)
    }
    /// Central damage estimate for candidate selection, assuming an
    /// approach stops at trigger range. Never add this to the death queue.
    fn payload(&self, i: usize, j: usize, h: Hit, distance: i32) -> i32 {
        if h.suicide {
            self.blast(i, j).at(distance.min(h.range))
        } else {
            h.damage
        }
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        let n = self.actors.len();
        if n > MAX_ACTORS
            || self.friendly >= n
            || self.menus.is_empty()
            || self.menus.len() > MAX_FRIENDS
            || self.menus.len() > self.friendly
            || self.hits.len() != n * n
            || self.blasts.len() != n * n
            || (!self.crush.is_empty() && self.crush.len() != n * n)
        {
            return Err("shape");
        }
        let in_map =
            |Point(x, y): Point| (0..512 * SCALE).contains(&x) && (0..512 * SCALE).contains(&y);
        if self.goal.is_some_and(|p| !in_map(p))
            || self.margins.iter().any(|x| x.unsigned_abs() > 1_000_000)
        {
            return Err("map or power");
        }
        for a in &self.actors {
            if !in_map(a.pos)
                || !(1..=100_000).contains(&a.full)
                || !(1..=a.full).contains(&a.hp)
                || !(0..=100_000).contains(&a.value)
                || !(0..=10000).contains(&a.threat)
                || !(0..=255).contains(&a.speed)
                || !(0..=10000).contains(&a.ready)
                || a.power.unsigned_abs() > 100_000
                || a.urgency.unsigned_abs() > 100_000
            {
                return Err("actor");
            }
        }
        for h in &self.hits {
            if !h.valid() {
                return Err("hit");
            }
        }
        for b in &self.blasts {
            if !(0..=100_000).contains(&b.damage)
                || !(0..=32 * SCALE).contains(&b.radius)
                || !(0..=100).contains(&b.edge)
            {
                return Err("blast");
            }
        }
        for m in &self.menus {
            if m.legal.is_empty()
                || m.legal.len() > 256
                || m.scripts.iter().any(|a| !m.legal.contains(a))
            {
                return Err("menu");
            }
            for a in &m.legal {
                match a {
                    Act::Pursue(i) | Act::Cross(i, _) if !(self.friendly..n).contains(i) => {
                        return Err("target");
                    }
                    Act::Move(p) | Act::Cross(_, p) if !in_map(*p) => return Err("destination"),
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
