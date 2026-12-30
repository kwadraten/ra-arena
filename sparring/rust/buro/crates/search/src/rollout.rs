use super::*;
const DT: i32 = 16;
const STEPS: i32 = 8;

#[derive(Clone, Copy, Default)]
pub(super) struct Piece {
    pub(super) at: Point,
    pub(super) hp: i32,
    pub(super) ready: i32,
    pub(super) burst: u8,
    pub(super) order: Act,
}

// Project both moving centers once per frame in fixed point. Coordinates are
// centered on the cell in this predictor, so round before testing cell equality.
pub(super) fn contact(a: Point, end: Point, b: Point, goal: Point) -> bool {
    let step = |x: i32, y: i32, n: i32| x + (y - x) * n / DT;
    let tile = |v: i32| (v + SCALE / 2) / SCALE;
    (0..=DT).any(|n| {
        let x = step(a.0, end.0, n);
        let y = step(a.1, end.1, n);
        let u = step(b.0, goal.0, n);
        let v = step(b.1, goal.1, n);
        tile(x) == tile(u) && tile(y) == tile(v) && (x - u).pow(2) + (y - v).pow(2) < 16384
    })
}

pub(super) fn shoot(p: &mut Piece, h: Hit, time: i32) -> i32 {
    sequence(p, h, time, [4; 4], |_| {})
}
/// Emit each round at its own nominal frame, even if the observation
/// interval contains more than one. Positive increments bound work at
/// 16 rounds per actor per decision.
pub(super) fn sequence(
    p: &mut Piece,
    h: Hit,
    time: i32,
    delays: [i32; 4],
    mut emit: impl FnMut(i32),
) -> i32 {
    debug_assert!(!h.suicide);
    let mut due = if time - p.ready < DT { p.ready } else { time };
    let mut count = 0;
    while due <= time {
        emit(due);
        count += 1;
        p.burst += 1;
        if p.burst >= h.burst.max(1) {
            p.burst = 0;
            due += h.reload;
        } else {
            // Stock draws 3..5 frames unless a vehicle overrides this
            // interval. Round zero elapsed frames up to the next update.
            due += delays
                .get(usize::from(p.burst - 1))
                .copied()
                .unwrap_or(4)
                .max(1);
        }
    }
    p.ready = due;
    count
}

fn side(b: &Battle, i: usize) -> usize {
    usize::from(i >= b.friendly)
}
pub(super) fn supply(a: Body, hp: i32) -> i32 {
    if hp <= 0 {
        0
    } else if a.power > 0 {
        (a.power as i64 * hp as i64 / a.full as i64) as i32
    } else {
        a.power
    }
}

fn target(b: &Battle, s: &[Piece], i: usize, focus: bool, hold: bool) -> Option<usize> {
    let opponents = if i >= b.friendly {
        0..b.friendly
    } else {
        b.friendly..s.len()
    };
    let mut best = None;
    let mut max = i32::MIN;
    for j in opponents {
        if s[j].hp <= 0 {
            continue;
        }
        let hit = b.hit(i, j);
        if !hit.triggers() || hit.no_auto {
            continue;
        }
        let d = s[i].at.distance(s[j].at);
        if d < hit.min || (hold && d > hit.range) {
            continue;
        }
        let v = if focus {
            let t = b.actors[j];
            (t.threat + 100) * b.payload(i, j, hit, d).min(s[j].hp) / s[j].hp.max(1)
                - (d - hit.range).max(0) / 4
        } else {
            -d
        };
        if v > max {
            best = Some(j);
            max = v;
        }
    }
    best
}

fn invoke(b: &Battle, plan: &[Act], focus: bool) -> i64 {
    let n = b.actors.len();
    let mut pieces = [Piece::default(); MAX_ACTORS];
    let s = &mut pieces[..n];
    for (i, a) in b.actors.iter().enumerate() {
        s[i] = Piece {
            at: a.pos,
            hp: a.hp,
            ready: a.ready,
            burst: 0,
            order: plan.get(i).copied().unwrap_or_default(),
        };
    }
    for i in b.friendly..n {
        if let Some(j) = target(b, s, i, focus, !b.actors[i].mobile) {
            s[i].order = Act::Pursue(j);
        }
    }
    let mut grid = b.margins;
    let mut net = 0_i64;
    for t in 0..STEPS {
        let time = t * DT;
        let mut loss = [0_i32; MAX_ACTORS];
        let mut approached = 0u64;
        let mut next = [Point::default(); MAX_ACTORS];
        for i in 0..n {
            let p = s[i];
            let a = b.actors[i];
            next[i] = p.at;
            if p.hp <= 0 || (a.powered && grid[side(b, i)] < 0) {
                continue;
            }
            let j = match p.order {
                Act::Pursue(j) if s[j].hp > 0 => Some(j),
                Act::Pursue(_) => {
                    let new = target(b, s, i, focus, !a.mobile);
                    s[i].order = new.map_or(Act::Guard, Act::Pursue);
                    new
                }
                Act::Move(to) | Act::Cross(_, to) => {
                    next[i] = p.at.toward(to, a.speed * DT);
                    if p.ready > time {
                        continue;
                    }
                    target(b, s, i, false, true)
                }
                Act::Guard => {
                    if p.ready > time {
                        continue;
                    }
                    target(b, s, i, focus, true)
                }
            };
            let Some(j) = j else { continue };
            let h = b.hit(i, j);
            if !h.triggers() {
                continue;
            }
            let d = p.at.distance(s[j].at);
            let mut fire_at = time;
            if d > h.range {
                if !a.mobile || a.speed == 0 || !matches!(p.order, Act::Pursue(_)) {
                    continue;
                }
                next[i] = p.at.toward(s[j].at, (a.speed * DT).min(d - h.range + 1));
                let arrival = (d - h.range + a.speed - 1) / a.speed;
                if !h.locked || arrival >= DT {
                    continue;
                }
                fire_at += arrival;
            }
            if d < h.min || p.ready > fire_at || (d <= h.range && !h.moving && next[i] != p.at) {
                continue;
            }
            if h.suicide {
                loss[i] = p.hp;
                if fire_at > time {
                    approached |= 1 << i;
                }
                continue;
            }
            // Do not bank shots during approach. Carry sub-step cooldown phase for continuous fire.
            if fire_at > time {
                s[i].ready = fire_at;
            }
            let rounds = shoot(&mut s[i], h, fire_at);
            loss[j] += rounds * h.damage;
            if h.splash > 0 {
                for k in 0..n {
                    if k == j || k == i || s[k].hp <= 0 {
                        continue;
                    }
                    let hk = b.hit(i, k);
                    let splash = Blast {
                        damage: if hk.suicide { 0 } else { hk.damage },
                        radius: h.splash,
                        edge: h.edge,
                    };
                    loss[k] += rounds * splash.at(s[k].at.distance(s[j].at));
                }
            }
        }
        // The binding layer has already checked type, deployment, terrain and
        // elevation. Never infer area damage or collateral contact on bystanders.
        for i in 0..plan.len() {
            if let Act::Cross(j, end) = s[i].order
                && s[i].hp > 0
            {
                if s[j].hp > 0 && next[i] != s[i].at && contact(s[i].at, next[i], s[j].at, next[j])
                {
                    loss[j] = loss[j].max(s[j].hp);
                }
                if s[j].hp <= loss[j] || next[i] == end {
                    s[i].order = b.menus[i].scripts[0];
                }
            }
        }
        // Resolve all direct hits before deaths. Queue every new death once, including chains.
        let mut deaths = [0usize; MAX_ACTORS];
        let mut tail = 0;
        for i in 0..n {
            if s[i].hp > 0 && loss[i] >= s[i].hp {
                deaths[tail] = i;
                tail += 1;
            }
        }
        let mut head = 0;
        while head < tail {
            let i = deaths[head];
            head += 1;
            for k in 0..n {
                if loss[k] >= s[k].hp {
                    continue;
                }
                let h = b.blast(i, k);
                if h.damage == 0 {
                    continue;
                }
                let origin = if approached & (1 << i) != 0 {
                    next[i]
                } else {
                    s[i].at
                };
                loss[k] += h.at(origin.distance(s[k].at));
                if loss[k] >= s[k].hp {
                    deaths[tail] = k;
                    tail += 1;
                }
            }
        }
        for i in 0..n {
            let a = b.actors[i];
            let p = &mut s[i];
            if p.hp <= 0 {
                continue;
            }
            p.at = next[i];
            if loss[i] == 0 {
                continue;
            }
            let k = side(b, i);
            let before = p.hp;
            p.hp = (p.hp - loss[i]).max(0);
            grid[k] += supply(a, p.hp) - supply(a, before);
            let dir = if k == 1 { 1 } else { -1 };
            let damage = (before - p.hp) as i64 * (a.value as i64) * 100 / a.full as i64;
            let kill = if p.hp == 0 {
                a.value as i64 * 30 + a.threat as i64 * 8
            } else {
                0
            };
            net += dir * (damage + kill) * (100 - (t as i64 * 3)) / 100;
        }
    }
    for (i, p) in s.iter().enumerate() {
        let a = b.actors[i];
        if p.hp <= 0 {
            continue;
        }
        if a.powered && grid[side(b, i)] < 0 && b.margins[side(b, i)] >= 0 {
            net += if i < b.friendly { -1 } else { 1 } * i64::from(a.value) * 24;
        }
        if i >= plan.len() {
            continue;
        }
        if let Act::Cross(j, _) = plan[i] {
            // Unknown subcell offset, facing and path reservation make the
            // crossing uncertain. Account for the diversion even on success.
            net -= i64::from(b.actors[j].value) * 25 + 1500;
        }
        if b.goal.is_some()
            && matches!(plan[i], Act::Move(_))
            && let Act::Pursue(j) = b.menus[i].scripts[0]
            && a.pos.distance(b.actors[j].pos) <= b.hit(i, j).range
        {
            // Avoid breaking a valid lock just to win the progress tie-breaker.
            net -= i64::from(a.value.clamp(200, 1500)) * 2;
        }
        // Small bounded tie breaker. A retreat that prevents one lethal shot dominates progress.
        let to = match plan[i] {
            Act::Pursue(j) => Some(b.actors[j].pos),
            _ => b.goal,
        };
        if let Some(q) = to {
            let progress = (a.pos.distance(q) - p.at.distance(q)).clamp(-8 * SCALE, 8 * SCALE);
            net += i64::from(progress) * i64::from(a.value.min(1500)) / 1600;
        }
    }
    net
}

/// Minimum of a nearest-target and a threat-based reply. Each is a simultaneous rollout.
pub fn evaluate(b: &Battle, plan: &[Act]) -> Result<i64, &'static str> {
    b.validate()?;
    if plan.len() != b.menus.len() || plan.iter().zip(&b.menus).any(|(p, m)| !m.legal.contains(p)) {
        return Err("plan");
    }
    Ok(score(b, plan, i64::MIN).0)
}
pub(super) fn score(b: &Battle, plan: &[Act], floor: i64) -> (i64, usize) {
    let first = invoke(b, plan, false);
    if first <= floor {
        return (first, 1);
    }
    (first.min(invoke(b, plan, true)), 2)
}
