//! Damage sharing is a candidate, not an evaluation reward. Compare the
//! actual projected exchange against coordinated fire and full withdrawal.
use super::{
    evidence::{Evidence, STEP},
    menu::Codes,
};
use crate::{Act, MAX_FRIENDS, Point, SCALE};
use std::cmp::Reverse;

const RADIUS: i32 = SCALE * 3 / 4;
const PAIRS: usize = 12;
const POSITIONS: usize = 6;
fn bit(i: usize) -> u64 {
    1u64 << i
}

/// Test the closest approach over the entire shared interval, not just
/// whether two different orders have distinct destination cells.
pub(super) fn intersects(a: Point, end: Point, b: Point, goal: Point, distance: i32) -> bool {
    let x = i64::from(a.0 - b.0);
    let y = i64::from(a.1 - b.1);
    let dx = i64::from(end.0 - goal.0) - x;
    let dy = i64::from(end.1 - goal.1) - y;
    let square = x * x + y * y;
    let radius = i64::from(distance) * i64::from(distance);
    let dot = -(x * dx + y * dy);
    let length = dx * dx + dy * dy;
    if dot <= 0 {
        return square < radius;
    }
    if dot >= length {
        return (x + dx) * (x + dx) + (y + dy) * (y + dy) < radius;
    }
    i128::from(square - radius) * i128::from(length) < i128::from(dot) * i128::from(dot)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pair {
    pub front: usize,
    pub reserve: usize,
    pub threat: usize,
    pub fall_back: u8,
    pub step_up: u8,
    priority: i64,
}
impl Pair {
    pub fn apply(self, actions: &mut Codes) {
        actions[self.front] = self.fall_back;
        actions[self.reserve] = self.step_up;
    }
    pub fn matches(self, actions: &Codes) -> bool {
        actions[self.front] == self.fall_back && actions[self.reserve] == self.step_up
    }
    pub fn members(self) -> u64 {
        bit(self.front) | bit(self.reserve)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Exchange {
    /// Current-order participants which could move or already sustain fire.
    pub engaged: u64,
    /// Each bit is an attacker, after the first order had time to move.
    pub attacked: [[u64; MAX_FRIENDS]; 7],
    pub survivors: u64,
}
impl Exchange {
    pub fn relieved(self, row: Pair, base: Self) -> bool {
        let attacker = bit(row.threat);
        self.engaged & self.survivors & row.members() == row.members()
            && self
                .attacked
                .iter()
                .all(|slots| slots[row.front] & attacker == 0)
            && base
                .attacked
                .iter()
                .zip(self.attacked)
                .any(|(before, after)| {
                    before[row.front] & attacker != 0 && after[row.reserve] & attacker != 0
                })
    }
}

#[derive(Clone, Copy)]
struct Pressure {
    threat: usize,
    approach: Point,
    impact: i32,
    incoming: i32,
}

fn pressure(e: &Evidence, i: usize) -> Option<Pressure> {
    let b = e.b;
    let exposed = b.actors[i];
    if e.squads[i] == 0 || !exposed.mobile || exposed.speed == 0 {
        return None;
    }
    let mut best = None;
    let mut worst = 0;
    let mut incoming = 0;
    for j in b.friendly..e.n {
        let h = b.hit(j, i);
        if h.damage == 0 || h.no_auto || h.suicide || e.ability(j, i).is_some() {
            continue;
        }
        let enemy = b.actors[j];
        let d = enemy.pos.distance(exposed.pos);
        if d < h.min || d > h.range + enemy.speed * 2 * STEP {
            continue;
        }
        let gap = (d - h.range).max(0);
        let arrival = (gap + enemy.speed.max(1) - 1) / enemy.speed.max(1);
        let immediate = gap == 0 && enemy.ready == 0;
        if immediate && h.damage >= exposed.hp && e.acquisition[j] == 0 {
            continue;
        }
        if gap > 0 && e.blocked[j] & bit(i) != 0 {
            continue;
        }
        let due = if e.acquisition[j] > 0 {
            e.acquisition[j].max(arrival)
        } else if immediate {
            h.reload
        } else {
            enemy.ready.max(arrival)
        };
        if due > STEP * 9 {
            continue;
        }
        let volume = h.damage * i32::from(h.burst.clamp(1, 4));
        incoming += volume;
        let urgency = volume * STEP / (due + STEP);
        if urgency > worst {
            worst = urgency;
            let approach = enemy.pos.toward(exposed.pos, gap.min(enemy.speed * STEP));
            best = Some((j, approach, due.clamp(STEP, 2 * STEP)));
        }
    }
    let (threat, approach, impact) = best?;
    if exposed.hp * 4 > exposed.full * 3 && incoming < exposed.hp && e.protected & bit(i) == 0 {
        return None;
    }
    Some(Pressure {
        threat,
        approach,
        impact,
        incoming,
    })
}

#[derive(Clone, Copy)]
struct Slot {
    code: u8,
    at: Point,
    gap: i32,
}

fn options(
    e: &Evidence,
    index: usize,
    other: usize,
    p: Pressure,
    fallback: bool,
    choices: &[Vec<u8>],
    extra: &[Vec<u8>],
) -> Vec<Slot> {
    let mut out = Vec::new();
    let b = e.b;
    let a = b.actors[index];
    // A pursuing enemy can cross a small range gap during the exchange. The
    // hold response still evaluates the possibility that it never does.
    let enemy = p.approach;
    let before = a.pos.distance(enemy);
    let hit = b.hit(p.threat, index);
    let mut moves = 0;
    for &k in choices[index].iter().chain(&extra[index]) {
        let act = b.menus[index].legal[k as usize];
        let goal = match act {
            Act::Move(to) if moves < 24 => {
                moves += 1;
                to
            }
            // A shot on the neighboring attacker can put the reserve on
            // the same protective line. Test the actual approached target,
            // then check its final geometry against the original threat.
            Act::Pursue(j) if !fallback => {
                let h = b.hit(index, j);
                let aim = if j == p.threat {
                    enemy
                } else {
                    b.actors[j].pos
                };
                let distance = a.pos.distance(aim);
                if h.damage == 0
                    || h.suicide
                    || e.ability(index, j).is_some()
                    || distance < h.min
                    || distance > h.range && e.blocked[index] & bit(j) != 0
                {
                    continue;
                }
                a.pos.toward(
                    aim,
                    if distance > h.range {
                        distance - h.range + 1
                    } else {
                        0
                    },
                )
            }
            _ => continue,
        };
        let at = a.pos.toward(goal, a.speed * p.impact);
        let gap = at.distance(enemy);
        if fallback {
            if gap <= before + SCALE / 3 || hit.locked && gap <= hit.range {
                continue;
            }
        } else if gap > before || gap > hit.range || gap < hit.min {
            continue;
        }
        let blocked = b.actors.iter().enumerate().any(|(j, body)| {
            j != index
                && j != other
                && e.flying & bit(j) == 0
                && intersects(a.pos, at, body.pos, body.pos, RADIUS)
        });
        if !blocked {
            out.push(Slot { code: k, at, gap });
        }
    }
    // Include short firing-line exchanges as well as a long escape. Only
    // keeping the deepest move systematically discards an attack command
    // whose approach itself is a safe replacement.
    out.sort_by_key(|q| {
        let attack = matches!(b.menus[index].legal[q.code as usize], Act::Pursue(_));
        (
            !attack,
            fallback && q.gap <= hit.range,
            q.at.distance(a.pos),
            q.code,
        )
    });
    let escape = out.iter().max_by_key(|q| q.gap).copied();
    out.truncate(10);
    if fallback
        && let Some(slot) = escape
        && out.iter().all(|q| q.code != slot.code)
    {
        out.push(slot);
    }
    out
}

fn pairing(
    e: &Evidence,
    i: usize,
    k: usize,
    p: Pressure,
    choices: &[Vec<u8>],
    extra: &[Vec<u8>],
) -> Option<[Option<Pair>; POSITIONS]> {
    let b = e.b;
    let a = b.actors[i];
    let cover = b.actors[k];
    if !cover.mobile
        || cover.speed == 0
        || cover.hp * 5 < cover.full * 3
        || e.protected & bit(k) != 0
        || a.pos.distance(cover.pos) > 6 * SCALE
    {
        return None;
    }
    let j = p.threat;
    let rear = b.hit(j, k);
    if rear.no_auto
        || rear.damage == 0
        || rear.suicide
        || e.ability(j, k).is_some()
        || rear.damage * i32::from(rear.burst.clamp(1, 4)) >= cover.hp
    {
        return None;
    }
    if i64::from(a.hp) * i64::from(cover.full) >= i64::from(cover.hp) * i64::from(a.full)
        && a.value <= cover.value
        && p.incoming < a.hp
        && e.protected & bit(i) == 0
    {
        return None;
    }
    let site = b.actors[j].pos;
    if cover.pos.distance(site) < a.pos.distance(site) {
        return None;
    }
    let retreats = options(e, i, k, p, true, choices, extra);
    if retreats.is_empty() {
        return None;
    }
    let relief = options(e, k, i, p, false, choices, extra);
    let mut best: [Option<Pair>; POSITIONS] = [None; POSITIONS];
    for exit in retreats {
        for entry in &relief {
            if entry.gap + SCALE / 4 >= exit.gap
                || exit.at.distance(entry.at) <= rear.splash
                || intersects(a.pos, exit.at, cover.pos, entry.at, RADIUS)
            {
                continue;
            }
            let action = b.menus[k].legal[entry.code as usize];
            let aim = if let Act::Pursue(other) = action {
                other
            } else {
                j
            };
            let attacking = b.hit(k, aim);
            let approach = matches!(action, Act::Pursue(_));
            let keeps_fire =
                attacking.moving && !attacking.no_auto || cover.ready >= p.impact || approach;
            let danger = i64::from(a.value) * i64::from(p.incoming.min(a.hp)) / i64::from(a.hp);
            let cost = i64::from(cover.value) * i64::from(rear.damage) / i64::from(cover.full);
            let priority = danger * 4 - cost
                + i64::from(a.urgency)
                + i64::from(p.incoming >= a.hp) * 2000
                + i64::from(e.protected & bit(i) != 0) * 800
                + i64::from(a.ready > 0) * 300
                + i64::from(keeps_fire) * 400
                + i64::from(exit.gap > b.hit(j, i).range) * 700
                + i64::from(entry.at.distance(b.actors[aim].pos) <= attacking.range) * 200
                + i64::from(approach) * 120
                - i64::from(exit.at.distance(a.pos) + entry.at.distance(cover.pos)) / 4;
            let row = Pair {
                front: i,
                reserve: k,
                threat: j,
                fall_back: exit.code,
                step_up: entry.code,
                priority,
            };
            // Retreat straight back or split into either shoulder. The
            // shortest line may block the replacement, and the longest can
            // sacrifice an entire reload on the return march.
            let dx = i64::from(a.pos.0 - site.0);
            let dy = i64::from(a.pos.1 - site.1);
            let cross = dx * i64::from(exit.at.1 - a.pos.1) - dy * i64::from(exit.at.0 - a.pos.0);
            let lane = if cross.abs() <= i64::from(a.pos.distance(site)) * i64::from(SCALE / 3) {
                0
            } else if cross > 0 {
                1
            } else {
                2
            };
            let slot = &mut best[2 * lane + usize::from(!approach)];
            if slot.is_none_or(|r| r.priority < priority) {
                *slot = Some(row);
            }
        }
    }
    Some(best)
}

pub(super) fn candidates(e: &Evidence, choices: &[Vec<u8>], extra: &[Vec<u8>]) -> Vec<Pair> {
    let mut rows = Vec::new();
    if !e.c.joint || !e.c.formation || e.c.squads.is_empty() {
        return rows;
    }
    for i in 0..e.b.menus.len() {
        let Some(p) = pressure(e, i) else {
            continue;
        };
        let mut pool = e.squads[i] & !e.protected;
        while pool != 0 {
            let k = pool.trailing_zeros() as usize;
            pool &= pool - 1;
            if let Some(pair) = pairing(e, i, k, p, choices, extra) {
                rows.extend(pair.into_iter().flatten());
            }
        }
    }
    rows.sort_by_key(|p| Reverse(p.priority));
    rows.truncate(PAIRS);
    rows
}
