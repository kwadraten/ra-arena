//! Short reposition between two attacks on a previously selected opponent.
//! Unlike the search menu, score the range band at the next command window.
use crate::{
    combat::Turn,
    execute::Intent,
    params::P,
    rules::{Effect, Stats},
    strategic::{Target, point},
    world::{Cell, Object, text},
};
use ares_search::{Hit, SCALE};

const STEP: i32 = 16;
const MAX_CONTACTS: usize = 20;
const MAX_OBJECTS: usize = 512;

fn distance(a: Cell, b: Cell) -> i32 {
    point(a).distance(point(b))
}

// Deployment is not individually observable on opponents. Do not assume
// range superiority if the same opponent could respond from farther away.
fn response(mut opponent: Stats, ours: &Stats) -> Hit {
    let normal = opponent.hit(ours);
    if opponent.deployer {
        opponent.primary = opponent.deployed;
        let deployed = opponent.hit(ours);
        if deployed.damage > 0 && deployed.range > normal.range {
            return deployed;
        }
    }
    normal
}

/// Both margins are relative percentages of the opponent's capability.
/// Compare the selected weapons, including the most dangerous deployed reply.
pub(crate) fn advantage(t: &Turn, ours: Stats, foe: Stats) -> bool {
    let knobs = t.policy.knobs;
    let hit = ours.hit(&foe);
    let reply = response(foe, &ours);
    let exceeds = |a: i32, b: i32, margin: i32| {
        a > b && i64::from(a) * 100 >= i64::from(b) * i64::from(100 + margin)
    };
    knobs.on("micro")
        && knobs.on("kiting")
        && foe.speed > 0
        && !foe.building
        && hit.damage > 0
        && !hit.suicide
        && reply.damage > 0
        && exceeds(ours.speed, foe.speed, knobs.get(P::KitingSpeedMarginPct))
        && exceeds(hit.range, reply.range, knobs.get(P::KitingRangeMarginPct))
}

/// Local conservative threat envelope, including a short pursuit.
#[derive(Clone, Copy)]
struct Threat {
    pos: Cell,
    reach: i32,
    weight: i32,
}
impl Threat {
    fn cost(self, p: Cell) -> i32 {
        (self.reach + SCALE / 2 - distance(p, self.pos)).clamp(0, 4 * SCALE) * self.weight
    }
}

/// A straight, visible path, at most three cells. Do not infer safety on the
/// far side of a wall, on a different level or through a diagonal pinch.
fn clear(t: &Turn, from: Cell, to: Cell, occupied: &[Cell]) -> bool {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let n = dx.abs().max(dy.abs());
    let mut prev = from;
    for i in 1..=n {
        let step = |v: i32| v.signum() * ((v.abs() * i + n / 2) / n);
        let p = Cell(from.0 + step(dx), from.1 + step(dy));
        let free = |q| t.map.can_cross(prev, q) && !occupied.contains(&q);
        if !free(p)
            || (p.0 != prev.0
                && p.1 != prev.1
                && (!free(Cell(p.0, prev.1)) || !free(Cell(prev.0, p.1))))
        {
            return false;
        }
        prev = p;
    }
    !t.intel.knowledge.avoid(from, to)
}

/// The caller excludes assigned transports and supplies the rider-adjusted
/// profile. A zero clock, changed passenger or uncertain phase keeps Attack.
pub fn kite<'a>(
    turn: &Turn<'_, 'a>,
    u: Object<'a>,
    stats: Stats,
    target: Target<'a>,
    ready: i32,
) -> Option<Intent<'a>> {
    let w = turn.w;
    let foe = target.stats;
    if !target.enemy
        || !w.enemy(target.object.id)
        || ready < STEP
        || u.hp == Some(0)
        || stats.air
        || stats.naval
        || stats.building
        || !stats.turret
        || stats.speed < 16
        || !advantage(turn, stats, foe)
        || foe.air
        || foe.building
        || foe.speed <= 0
        || stats.seats > 0 && !stats.gunner
        || stats.primary.effect != Effect::Damage
        || text(u.raw, "mode") == "repair"
        || w.limit == 0
    {
        return None;
    }
    let hit = stats.hit(&foe);
    let reply = response(foe, &stats);
    let from = u.pos;
    let at = target.center();
    let d = distance(from, at);
    // The clock is estimated from an in-range submission. Never issue an
    // immediate move on the firing frame or assume that Move retains a lock.
    if hit.damage <= 0
        || hit.suicide
        || hit.burst > 2
        || reply.damage <= 0
        || !(hit.min..=hit.range).contains(&d)
        || d < reply.min
        || hit.reload - ready < STEP
        || !turn.map.visible(from)
        || w.units.len() + w.bases.len() + w.targets.len() > MAX_OBJECTS
    {
        return None;
    }
    let mut offered = false;
    for a in w.actions(u) {
        match text(a, "kind") {
            "attack" if a["target"] == target.object.id => offered = true,
            "repair_vehicle" => return None,
            _ => {}
        }
    }
    if !offered {
        return None;
    }
    let frames = (ready / STEP).min(2) * STEP;
    let pursuit = foe.speed * frames;
    if d > reply.range + pursuit + SCALE / 2 {
        return None;
    }
    // Leave time to stop and reacquire if passive fire is unavailable.
    let travel = ((frames - if hit.moving { 0 } else { 4 }) * stats.speed).min(3 * SCALE);
    let band = hit.range + (pursuit / 2).min(3 * SCALE / 4);
    let mut threats = Vec::new();
    for enemy in turn
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.object.id != target.object.id)
    {
        let s = enemy.stats;
        let h = response(s, &stats);
        let special = s.can_control(&stats) || s.can_parasite(&stats);
        if !special && h.damage <= 0 {
            continue;
        }
        let range = if special { s.primary.range } else { h.range };
        let reach = range + s.speed * frames + if s.building { SCALE } else { 0 };
        if distance(enemy.center(), from) > reach + travel + SCALE {
            continue;
        }
        if threats.len() >= MAX_CONTACTS {
            return None;
        }
        threats.push(Threat {
            pos: enemy.center(),
            reach,
            weight: if special || h.damage >= stats.hp(u) {
                8
            } else {
                3
            },
        });
    }
    let mut occupied = Vec::new();
    for (o, is_base) in w
        .units
        .iter()
        .copied()
        .map(|o| (o, false))
        .chain(w.bases.iter().copied().map(|o| (o, true)))
        .chain(
            w.targets
                .values()
                .copied()
                .map(|o| (o, crate::strategic::building(o))),
        )
    {
        if o.id == u.id {
            continue;
        }
        if is_base {
            let size = turn.book.profile(o).footprint;
            for x in o.pos.0.max(from.0 - 3)..(o.pos.0 + size.0.max(1)).min(from.0 + 4) {
                for y in o.pos.1.max(from.1 - 3)..(o.pos.1 + size.1.max(1)).min(from.1 + 4) {
                    occupied.push(Cell(x, y));
                }
            }
        } else if from.d(o.pos) <= 18 {
            occupied.push(o.pos);
        }
    }
    let mut best = None;
    let mut score = 0;
    let mut consider = |p: Cell, intent| {
        let length = distance(from, p);
        let end = distance(p, at);
        if length == 0
            || length > travel
            || end < d + SCALE / 8
            || end > band
            || !clear(turn, from, p, &occupied)
        {
            return;
        }
        let mut gain = 4 * (end - d) - length / 3 - 3 * (end - hit.range).max(0);
        if end > reply.range + pursuit {
            gain += SCALE;
        }
        for &threat in &threats {
            let old = threat.cost(from);
            let new = threat.cost(p);
            if old == 0 && new > 0 {
                return;
            }
            gain -= (new - old).max(0);
        }
        if gain > score {
            score = gain;
            best = Some(intent);
        }
    };
    for a in w.actions(u).filter(|a| a["kind"] == "move").take(32) {
        if let Some(p) = Cell::at(a) {
            consider(p, Intent::Offered(a));
        }
    }
    if u.can("march") && w.view["exploredTerrain"].is_array() {
        for x in -3..=3 {
            for y in -3..=3 {
                let p = Cell(from.0 + x, from.1 + y);
                consider(p, Intent::Route(u, p, false));
            }
        }
    }
    best
}

#[cfg(test)]
mod tests;
