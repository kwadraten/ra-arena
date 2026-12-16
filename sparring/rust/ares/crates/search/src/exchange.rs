//! Symmetric isolated game exchanges. No prices or weapon names are implicit.
//! Project identical opening geometry under several defender policies; these
//! are deterministic counterfactuals, not probabilities of a real victory.
use crate::{Blast, Hit, Point, SCALE};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Trajectory {
    #[default]
    Immediate,
    Tracked {
        speed: i32,
    },
    Fixed {
        speed: i32,
        prep: i32,
        child: bool,
    },
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Side {
    pub hp: i32,
    pub speed: i32,
    pub hit: Hit,
    pub trajectory: Trajectory,
    pub crush: bool,
    pub ammo: Option<u32>,
    pub death: Blast,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stance {
    Hold,
    Close,
    Retreat,
    Cross,
}

#[derive(Clone, Copy, Debug)]
pub struct Trial {
    pub range: i32,
    pub duration: u32,
    pub stance: [Stance; 2],
    /// An adverse scenario in which a spawned child fails to arrive.
    pub intercept: bool,
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct Loss {
    pub damage: i32,
    pub fired: u32,
    pub evaded: u32,
    pub fell: Option<u32>,
    pub first: Option<u32>,
}

impl Loss {
    pub fn proportional(&self, full: i32, replacement: Option<i32>) -> Option<i32> {
        let value = replacement.filter(|p| *p > 0)?;
        (full > 0).then(|| {
            (i64::from(self.damage.clamp(0, full)) * i64::from(value) / i64::from(full)) as i32
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Packet {
    at: u32,
    origin: Point,
    fixed: bool,
}
const TICK: u32 = 4;
const MAX_PENDING: usize = 32;

#[derive(Debug, Default)]
struct Runtime {
    pos: Point,
    ready: u32,
    pending: [Packet; MAX_PENDING],
    count: usize,
    loss: Loss,
}

fn arrived(r: &Runtime, s: Side) -> bool {
    r.loss.damage >= s.hp
}
fn reachable(s: Side, d: i32) -> bool {
    s.hit.damage > 0 && s.hit.reload > 0 && d >= s.hit.min && d <= s.hit.range
}
fn velocity(s: Side, stance: Stance, distance: i32) -> (i32, i32) {
    let step = s.speed * TICK as i32;
    let close = if s.crush { SCALE / 2 } else { s.hit.range };
    match stance {
        Stance::Hold => (0, 0),
        Stance::Cross => (0, step),
        Stance::Retreat => (-step, 0),
        Stance::Close if s.hit.damage <= 0 && !s.crush => (0, 0),
        Stance::Close if distance < s.hit.min && !s.crush => (-(s.hit.min - distance).min(step), 0),
        Stance::Close => ((distance - close).clamp(0, step), 0),
    }
}

/// The unit is a single homogeneous contact. Do not infer that a moving,
/// airborne or occupied target is crushable. The caller supplies that gate.
fn fire(
    now: u32,
    s: Side,
    r: &mut Runtime,
    target: &Runtime,
    d: i32,
    intercept: bool,
) -> Option<bool> {
    if r.ready > now || !reachable(s, d) || s.ammo.is_some_and(|n| r.loss.fired >= n) {
        return Some(false);
    }
    // A suicide trigger destroys its actor and exits before creating
    // a projectile. The death effect (if any) is applied in duel().
    r.loss.fired += 1;
    if s.hit.suicide {
        return Some(true);
    }
    let (delay, fixed, blocked) = match s.trajectory {
        Trajectory::Immediate => (0, false, false),
        Trajectory::Tracked { speed } => ((d + speed - 1) / speed, false, false),
        Trajectory::Fixed { speed, prep, child } => {
            (prep + (d + speed - 1) / speed, true, child && intercept)
        }
    };
    r.ready = now + s.hit.reload.max(1) as u32 + u32::from(s.hit.burst.saturating_sub(1)) * 4;
    if blocked {
        r.loss.evaded += 1;
    } else {
        let p = r.pending.get_mut(r.count)?;
        *p = Packet {
            at: now + delay as u32,
            origin: target.pos,
            fixed,
        };
        r.count += 1;
    }
    Some(true)
}

fn impact(now: u32, s: Side, r: &mut Runtime, target: &Runtime) -> i32 {
    let mut damage = 0i32;
    let mut kept = 0;
    for j in 0..r.count {
        let packet = r.pending[j];
        if packet.at > now {
            r.pending[kept] = packet;
            kept += 1;
            continue;
        }
        let travel = if packet.fixed {
            target.pos.distance(packet.origin)
        } else {
            0
        };
        let h = if travel == 0 {
            s.hit.damage
        } else if travel > s.hit.splash {
            0
        } else {
            Blast {
                damage: s.hit.damage,
                radius: s.hit.splash,
                edge: s.hit.edge,
            }
            .at(travel)
        };
        if h == 0 {
            r.loss.evaded += 1;
        }
        damage = damage.saturating_add(h.saturating_mul(i32::from(s.hit.burst.max(1))));
    }
    r.count = kept;
    damage
}
fn apply(r: &mut Runtime, s: Side, now: u32, damage: i32) {
    if damage <= 0 || arrived(r, s) {
        return;
    }
    r.loss.first.get_or_insert(now);
    r.loss.damage = r.loss.damage.saturating_add(damage).min(s.hp);
    if arrived(r, s) {
        r.loss.fell = Some(now);
    }
}

fn valid(s: Side) -> bool {
    (1..=1_000_000).contains(&s.hp)
        && (0..=SCALE).contains(&s.speed)
        && (0..=1_000_000).contains(&s.hit.damage)
        && (0..=128 * SCALE).contains(&s.hit.range)
        && (0..=s.hit.range).contains(&s.hit.min)
        && (0..=100000).contains(&s.hit.reload)
        && (0..=128 * SCALE).contains(&s.hit.splash)
        && (0..=100).contains(&s.hit.edge)
        && (0..=128 * SCALE).contains(&s.death.radius)
        && (0..=100).contains(&s.death.edge)
        && match s.trajectory {
            Trajectory::Immediate => true,
            Trajectory::Tracked { speed } => (1..=4096).contains(&speed),
            Trajectory::Fixed { speed, prep, .. } => {
                (1..=4096).contains(&speed) && (0..=20000).contains(&prep)
            }
        }
}

/// Return both losses, with simultaneous fire and posthumous impacts. A
/// capacity overflow or invalid input yields no estimate, never a free kill.
pub fn duel(a: Side, b: Side, t: Trial) -> Option<[Loss; 2]> {
    if !valid(a) || !valid(b) || t.duration > 4096 || !(0..=128 * SCALE).contains(&t.range) {
        return None;
    }
    let (mut left, mut right) = (
        Runtime::default(),
        Runtime {
            pos: Point(t.range, 0),
            ..Default::default()
        },
    );
    let mut d = t.range;
    for now in (0..=t.duration).step_by(TICK as usize) {
        let alive = [!arrived(&left, a), !arrived(&right, b)];
        let engage = alive[0] && alive[1];
        let mut mv = [velocity(a, t.stance[0], d), velocity(b, t.stance[1], d)];
        let shot = if engage {
            [
                fire(now, a, &mut left, &right, d, t.intercept)?,
                fire(now, b, &mut right, &left, d, t.intercept)?,
            ]
        } else {
            [false; 2]
        };
        let mut x = impact(now, b, &mut right, &left);
        let mut y = impact(now, a, &mut left, &right);
        if engage {
            if b.crush && d <= SCALE / 2 || shot[0] && a.hit.suicide {
                x = a.hp;
            }
            if a.crush && d <= SCALE / 2 || shot[1] && b.hit.suicide {
                y = b.hp;
            }
        }
        apply(&mut left, a, now, x);
        apply(&mut right, b, now, y);
        if alive[0] && arrived(&left, a) {
            apply(&mut right, b, now, a.death.at(d));
        }
        if alive[1] && arrived(&right, b) {
            apply(&mut left, a, now, b.death.at(d));
        }
        if (arrived(&left, a) || arrived(&right, b)) && left.count + right.count == 0 {
            break;
        }
        for (i, s) in [a, b].into_iter().enumerate() {
            if !alive[i] || shot[i] && !s.hit.locked {
                mv[i] = (0, 0);
            }
        }
        let step = |from: Point, to: Point, (forward, cross): (i32, i32)| {
            if cross != 0 {
                return Point(from.0, from.1 + cross);
            }
            if forward >= 0 {
                return from.toward(to, forward);
            }
            if from == to {
                return Point(from.0 - forward, from.1);
            }
            Point(
                from.0 + (to.0 - from.0) * forward / d.max(1),
                from.1 + (to.1 - from.1) * forward / d.max(1),
            )
        };
        let next_left = step(left.pos, right.pos, mv[0]);
        right.pos = step(right.pos, left.pos, mv[1]);
        left.pos = next_left;
        d = left.pos.distance(right.pos);
        if mv == [(0, 0); 2]
            && !reachable(a, d)
            && !reachable(b, d)
            && left.count + right.count == 0
        {
            break;
        }
    }
    Some([left.loss, right.loss])
}

#[cfg(test)]
mod tests;
