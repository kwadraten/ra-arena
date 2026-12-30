//! A bounded comparison of projected prices at risk, in three stages:
//! approach, first friendly impact, then a sufficient volley or the horizon.
//! Both lines face the same enemy policy. Friendly fire cannot silence a
//! defender before it actually arrives.
use super::*;

pub(super) struct Estimate<'a> {
    pub pressure: Option<Pressure>,
    pub target: usize,
    pub first: Option<i32>,
    pub kill: Option<i32>,
    pub focus: Vec<(usize, Intent<'a>)>,
    pub goal: Cell,
    pub loss: i32,
    pub before_first: i32,
    pub fragment_loss: i32,
    pub withdraw_loss: i32,
    pub value: i32,
    pub guardians: usize,
    pub guards: i32,
    pub withdraw: bool,
    pub strike: Vec<(usize, Intent<'a>)>,
    pub scores: [Option<i32>; 3],
    pub exit_loss: Option<i32>,
    pub follow: i32,
    pub latest: Option<i32>,
    pub cover: Vec<(usize, usize, Intent<'a>)>,
}

#[derive(Clone, Copy)]
struct Arrival<'a> {
    i: usize,
    intent: Intent<'a>,
    launch: i32,
    impact: i32,
    immediate: bool,
    damage: i32,
    reload: i32,
}

fn price_at(s: Stats, hp: i32) -> i32 {
    (i64::from(hp.max(0)) * i64::from(price(s).min(50000)) / i64::from(s.full.max(1))) as i32
}
fn shot<'a>(t: &Turn<'_, 'a>, g: &Group<'a>, i: usize, e: Target<'a>) -> Option<Arrival<'a>> {
    let m = g.members[i];
    let offer =
        t.w.actions(m.u)
            .find(|o| o["kind"] == "attack" && o["target"] == e.object.id)?;
    let h = m.s.hit(&e.stats);
    let slot = m.s.selected(&e.stats)?;
    let from = point(m.u.pos);
    let to = point(e.center());
    let dist = from.distance(to);
    if h.damage <= 0 || dist < h.min || h.suicide || slot.inaccurate || slot.spawner {
        return None;
    }
    let gap = (dist - h.range).max(0);
    // The equal-range comparison explicitly leaves each member in its
    // present cell. A shot requiring movement is not part of that plan.
    if g.conventional && gap != 0 {
        return None;
    }
    let mut delay = 0;
    // A visible blocking body or structure in the approach lane requires
    // a turn or a detour. This is a time cost, never extra attack damage.
    for k in 1..=(gap / SCALE).min(12) {
        let p = from.toward(to, k * SCALE);
        let cell = Cell((p.0 + SCALE / 2) / SCALE, (p.1 + SCALE / 2) / SCALE);
        if t.map.visible(cell) && !t.map.walk(cell)
            || t.w.bases.iter().any(|o| o.pos == cell)
            || t.intel.targets.iter().any(|b| {
                if !b.stats.building {
                    return false;
                }
                let (w, h) = b.stats.footprint;
                (0..w).contains(&(cell.0 - b.object.pos.0))
                    && (0..h).contains(&(cell.1 - b.object.pos.1))
            })
        {
            return None;
        }
        if g.enemies
            .iter()
            .any(|q| q.target.object.id != e.object.id && cell == q.target.center())
        {
            delay = (delay + STEP).min(2 * STEP);
        }
    }
    let travel = (gap + m.s.speed - 1) / m.s.speed;
    let launch = m.ready.max(travel + delay);
    let impact = launch + slot.flight(dist.min(h.range)).unwrap_or(STEP);
    (impact <= HORIZON).then_some(Arrival {
        i,
        intent: Intent::Offered(offer),
        launch,
        impact,
        immediate: gap == 0 && m.ready <= STEP,
        damage: h.damage,
        reload: h.reload,
    })
}

#[derive(Default)]
struct Cost {
    total: i32,
    fragments: i32,
    before: i32,
    dead: usize,
    deaths: [Option<i32>; MEMBERS],
    guards: i32,
    guardians: usize,
}

struct Packet {
    shooter: usize,
    victim: usize,
    frame: i32,
    amount: i32,
}
#[derive(Clone, Copy, Default)]
struct Line {
    /// First frame spent leaving the line. None means keep pressing.
    exit: Option<i32>,
    /// Earliest projected lethal impact, for the forecast only.
    disabled: Option<i32>,
}
fn positions(g: &Group, goal: Point, target: usize, line: Line, frame: i32) -> [Point; MEMBERS] {
    let mut out = [Point::default(); MEMBERS];
    for (i, m) in g.members.iter().enumerate() {
        let start = point(m.u.pos);
        let q = g.enemies[target].target;
        let hit = m.s.hit(&q.stats);
        let end = point(q.center());
        let engaged = line.exit.map_or(frame, |f| f.min(frame));
        let travel = (start.distance(end) - hit.range)
            .max(0)
            .min(m.s.speed * engaged);
        // Compare an ordinary firing line against holding the present
        // formation, without assuming it advances into every defender.
        let near = if g.conventional {
            start
        } else {
            start.toward(end, travel)
        };
        // On disengagement the column retains separate parallel lanes.
        let dest = Point(
            near.0 + goal.0 - g.at.0 * SCALE,
            near.1 + goal.1 - g.at.1 * SCALE,
        );
        out[i] = near.toward(dest, (frame - engaged) * m.s.speed);
    }
    out
}
fn cost(
    g: &Group,
    target: usize,
    goal: Cell,
    line: Line,
    first: i32,
    horizon: i32,
    chase: bool,
) -> Cost {
    let mut result = Cost::default();
    let mut hp = [0; MEMBERS];
    for (k, u) in g.members.iter().enumerate() {
        hp[k] = u.hp;
    }
    let mut ready = [0; HOSTILES];
    let mut at = [Point::default(); HOSTILES];
    for (k, q) in g.enemies.iter().enumerate() {
        at[k] = point(q.target.center());
    }
    let mut alive = (1u64 << g.members.len()) - 1;
    let mut pending = Vec::<Packet>::new();
    let mut seen = 0u64;
    for frame in (0..=HORIZON).step_by(STEP as usize) {
        let p = positions(g, point(goal), target, line, frame.min(horizon));
        if frame <= horizon {
            for (j, e) in g.enemies.iter().enumerate() {
                if j == target && line.disabled.is_some_and(|n| frame > n) {
                    continue;
                }
                let profile = |i: usize| {
                    let current = (e.shots[i], e.flights[i]);
                    if chase {
                        return current;
                    }
                    e.stationary
                        .get(i)
                        .copied()
                        .filter(|(h, _)| {
                            h.damage > 0
                                && (h.range > current.0.range || h.damage >= current.0.damage)
                        })
                        .unwrap_or(current)
                };
                let Some((_, distance, i)) = (0..g.members.len())
                    .filter_map(|i| {
                        let (h, _) = profile(i);
                        if alive & (1 << i) == 0 || h.damage <= 0 {
                            return None;
                        }
                        let d = at[j].distance(p[i]);
                        (d >= h.min).then_some(((d - h.range).max(0), d, i))
                    })
                    .min()
                else {
                    continue;
                };
                let (h, flight) = profile(i);
                if distance > h.range && frame > 0 && chase && e.target.stats.speed > 0 {
                    at[j] = at[j].toward(
                        p[i],
                        (distance - h.range + 1).min(e.target.stats.speed * STEP),
                    );
                }
                let d = at[j].distance(p[i]);
                if d < h.min || d > h.range || frame < ready[j] {
                    continue;
                }
                if j != target && seen & (1 << j) == 0 {
                    seen |= 1 << j;
                    result.guardians += 1;
                    result.guards += price_at(e.target.stats, e.target.stats.hp(e.target.object));
                }
                // Only the first shot of a burst is certain before the
                // victim has a chance to move or disable the shooter.
                ready[j] = frame + h.reload.max(STEP);
                let due = frame + flight;
                if due <= horizon {
                    pending.push(Packet {
                        shooter: j,
                        victim: i,
                        frame: due,
                        amount: h.damage,
                    });
                }
            }
        }
        pending.retain(|q| {
            if frame < q.frame {
                return true;
            }
            if alive & (1 << q.victim) == 0 {
                return false;
            }
            let mut record = |i: usize, amount: i32, fragment: bool| {
                if hp[i] <= 0 {
                    return;
                }
                let damage = amount.min(hp[i]);
                let lost = price_at(g.members[i].s, damage);
                result.total += lost;
                if fragment {
                    result.fragments += lost
                }
                if q.frame < first {
                    result.before += lost
                }
                hp[i] -= damage;
                if hp[i] == 0 {
                    result.dead += 1;
                    result.deaths[i] = Some(q.frame);
                }
            };
            record(q.victim, q.amount, false);
            if let Some(fan) = &g.enemies[q.shooter].fragments {
                fan.distribute(
                    q.victim,
                    alive,
                    |k| p[k],
                    |k, amount| record(k, amount, true),
                );
            }
            for (i, v) in hp.iter().take(g.members.len()).enumerate() {
                if *v == 0 {
                    alive &= !(1 << i);
                }
            }
            false
        });
        if frame >= horizon || alive == 0 {
            break;
        }
    }
    result
}

pub(super) fn permitted<'a>(
    t: &Turn<'_, 'a>,
    a: &Activity,
    m: Member<'a>,
    e: Target<'a>,
    intent: Intent<'a>,
    d: i32,
    h: Hit,
) -> bool {
    if d <= h.range {
        return true;
    }
    let order = a.assignments[&m.id];
    let opt = OptionHit {
        t: e,
        intent,
        h,
        d,
        score: 0,
    };
    let f = Fighter {
        id: m.id,
        u: m.u,
        stats: m.s,
        ready: m.ready,
        targets: vec![],
        cross: false,
    };
    d <= h.range + 5 * SCALE
        && !order.escort()
        && order.priority(e, d, h.range).is_some()
        && pursuit::Duty::for_actor(t, a, m.id, m.s).is_none_or(|r| r.extra(t, a, &f, opt))
}

/// Reserve a single immediate legal shot for each member not needed to
/// finish the primary. Prioritize opponents able to hit the exposed rear
/// of the withdrawing column. Do not wait for these shots or rely on
/// their uncertain damage to justify a marginal approach.
fn cover<'a>(
    t: &Turn<'_, 'a>,
    a: &Activity,
    g: &Group<'a>,
    target: usize,
    primary: &[(usize, Intent<'a>)],
) -> Vec<(usize, usize, Intent<'a>)> {
    if primary.is_empty() {
        return Vec::new();
    }
    let tail = (0..g.members.len())
        .min_by_key(|&i| {
            let m = g.members[i];
            (m.u.pos.d(g.enemies[target].target.center()), m.hp, m.id)
        })
        .unwrap_or(0);
    let mut left = [0; HOSTILES];
    for (j, e) in g.enemies.iter().enumerate() {
        if j == target {
            continue;
        }
        let unit = e.target;
        let booked = a.static_damage.get(unit.object.id).copied().unwrap_or(0);
        let hp = unit
            .object
            .hp
            .and_then(|pct| crate::calibration::bucket(unit.stats.full, pct))
            .map_or(unit.stats.full, |b| b.1);
        left[j] = hp.saturating_sub(booked);
    }
    let mut out = Vec::new();
    for (i, &m) in g.members.iter().enumerate() {
        if m.ready > STEP || primary.iter().any(|&(k, _)| k == i) {
            continue;
        }
        let best = g
            .enemies
            .iter()
            .enumerate()
            .filter_map(|(j, opponent)| {
                if left[j] <= 0 {
                    return None;
                }
                let e = opponent.target;
                let reply = opponent.shots[tail];
                let d = point(e.center()).distance(point(g.members[tail].u.pos));
                let reach = reply.range + e.stats.speed * STEP;
                let threatens = reply.damage > 0 && d >= reply.min && d <= reach;
                if !threatens
                    && !g.members.iter().enumerate().any(|(k, u)| {
                        let h = opponent.shots[k];
                        h.damage > 0
                            && (h.min..=h.range)
                                .contains(&point(u.u.pos).distance(point(e.center())))
                    })
                {
                    return None;
                }
                let s = shot(t, g, i, e)?;
                if !s.immediate || s.impact > 3 * STEP {
                    return None;
                }
                let exposure = if threatens {
                    reply.damage * STEP / reply.reload.max(1)
                } else {
                    0
                };
                let score = (
                    threatens,
                    left[j] <= s.damage,
                    exposure,
                    price_at(e.stats, left[j].min(s.damage)),
                    Reverse(s.impact),
                    Reverse(j),
                );
                Some((score, j, s))
            })
            .max_by_key(|q| q.0);
        if let Some((_, j, s)) = best {
            left[j] = left[j].saturating_sub(s.damage);
            out.push((i, j, s.intent));
        }
    }
    out
}

/// Additional exchange available if the formation stays in range after
/// the priority target is gone. Use one extra reload per surviving member.
/// Never give credit for chasing a second target, an unoffered attack, or
/// the same part of a defender's health twice.
fn followup(
    t: &Turn,
    a: &Activity,
    g: &Group,
    target: usize,
    at: i32,
    dead: &[Option<i32>; MEMBERS],
) -> i32 {
    if at > HORIZON - 2 * STEP {
        return 0;
    }
    let mut hp = [0; HOSTILES];
    for (j, enemy) in g.enemies.iter().enumerate() {
        let e = enemy.target;
        if j != target && !e.stats.building {
            hp[j] = e
                .stats
                .hp(e.object)
                .saturating_sub(a.static_damage.get(e.object.id).copied().unwrap_or(0));
        }
    }
    let mut reward = 0;
    for (i, m) in g.members.iter().enumerate() {
        let primary = m.s.hit(&g.enemies[target].target.stats);
        let due = m
            .ready
            .saturating_add(primary.reload.max(STEP))
            .max(at + STEP);
        if due >= HORIZON || dead[i].is_some_and(|f| f <= due) {
            continue;
        }
        let best = g
            .enemies
            .iter()
            .enumerate()
            .filter_map(|(j, enemy)| {
                let e = enemy.target;
                if hp[j] <= 0 {
                    return None;
                }
                let h = m.s.hit(&e.stats);
                let d = point(m.u.pos).distance(point(e.center()));
                if h.damage <= 0 || h.suicide || d > h.range || d < h.min {
                    return None;
                }
                let slot = m.s.selected(&e.stats)?;
                let flight = slot.flight(d).unwrap_or(STEP);
                if slot.inaccurate
                    || slot.spawner
                    || due.saturating_add(flight) > HORIZON
                    || !t
                        .w
                        .actions(m.u)
                        .any(|q| q["kind"] == "attack" && q["target"] == e.object.id)
                {
                    return None;
                }
                let hit = h.damage.min(hp[j]);
                // Compare a defender holding or pressing with one that
                // can leave the firing envelope before this reload ends.
                // Each reply contributes half, exactly as in the loss model.
                let value = price_at(e.stats, hit);
                let certain = d.saturating_add(e.stats.speed.saturating_mul(due)) <= h.range;
                Some((if certain { value } else { value / 2 }, Reverse(j), hit))
            })
            .max();
        if let Some((value, Reverse(j), amount)) = best {
            hp[j] -= amount;
            reward += value;
        }
    }
    reward
}

/// Capital still recoverable by shooting from our current cells when
/// concentrating on one threat cannot secure a kill. Each actor uses
/// at most two launches. Reserve HP once, cap by the earliest projected
/// casualty in either response, and discount shots the target can leave.
/// No speculative control or elimination is credited to this alternative.
fn holding_fire(t: &Turn, a: &Activity, g: &Group, dead: &[Option<i32>; MEMBERS]) -> i32 {
    let mut hp = [0; HOSTILES];
    for (j, e) in g.enemies.iter().enumerate() {
        let q = e.target;
        if !q.stats.building && exposure(g, e) > 0 {
            let booked = a.static_damage.get(q.object.id).copied().unwrap_or(0);
            hp[j] = q.stats.hp(q.object).saturating_sub(booked);
        }
    }
    let mut value = 0;
    let mut due = [0; MEMBERS];
    for (i, m) in g.members.iter().enumerate() {
        due[i] = m.ready;
    }
    for _ in 0..2 {
        for (i, m) in g.members.iter().enumerate() {
            let at = due[i];
            if at > HORIZON || dead[i].is_some_and(|lost| lost < at) {
                continue;
            }
            let best = g
                .enemies
                .iter()
                .enumerate()
                .filter_map(|(j, e)| {
                    if hp[j] <= 0 {
                        return None;
                    }
                    let q = e.target;
                    let d = point(m.u.pos).distance(point(q.center()));
                    let h = m.s.hit(&q.stats);
                    if d > h.range {
                        return None;
                    }
                    let s = shot(t, g, i, q)?;
                    if at + s.impact - s.launch > HORIZON {
                        return None;
                    }
                    let hit = hp[j].min(s.damage);
                    let price = price_at(q.stats, hit);
                    let escapes = d + at * q.stats.speed > h.range;
                    Some((
                        if escapes { price / 2 } else { price },
                        Reverse(j),
                        hit,
                        s.reload,
                    ))
                })
                .max();
            if let Some((gain, Reverse(j), hit, reload)) = best {
                hp[j] -= hit;
                due[i] += reload.max(STEP);
                value += gain;
            } else {
                due[i] = HORIZON + 1;
            }
        }
    }
    value
}

/// A moving fire mission must still fit the finite lease if the member
/// turns around and advances one extra cell beyond the rounded estimate.
/// For a member already approaching on a known heading the turn is free.
pub(super) fn upper(t: &Turn, m: Member, e: Target, impact: i32) -> i32 {
    let toward = t.ids.elapsed == STEP as u32
        && t.ids
            .previous
            .get(&m.id)
            .is_some_and(|(old, _, _)| old.d(e.center()) > m.u.pos.d(e.center()));
    let turn = if toward {
        0
    } else if m.s.rot > 0 {
        ((128 + m.s.rot - 1) / m.s.rot).min(2 * STEP)
    } else {
        STEP
    };
    let speed = m.s.speed.max(1);
    impact
        .saturating_add(turn)
        .saturating_add((SCALE + speed - 1) / speed)
}

fn run<'a>(
    t: &Turn<'_, 'a>,
    a: &Activity,
    g: &Group<'a>,
    target: usize,
    goal: Cell,
) -> Estimate<'a> {
    let e = g.enemies[target].target;
    let hp = e
        .object
        .hp
        .and_then(|pct| crate::calibration::bucket(e.stats.full, pct))
        .map_or(e.stats.full, |b| b.1);
    let mut shots = (0..g.members.len())
        .filter_map(|i| shot(t, g, i, e))
        .collect::<Vec<_>>();
    shots.sort_by_key(|s| (s.impact, Reverse(s.damage), s.i));
    let first = shots.first().map(|s| s.impact);
    let mut hits = Vec::new();
    let mut focus = Vec::new();
    let mut required = hp;
    for &s in &shots {
        hits.push((s.impact, s.launch, s.i, s.damage));
        if s.impact + s.reload <= HORIZON {
            hits.push((s.impact + s.reload, s.launch + s.reload, s.i, s.damage));
        }
        if s.immediate && s.impact <= 3 * STEP && required > 0 {
            focus.push((s.i, s.intent));
            required -= s.damage;
        }
    }
    if required > 0 {
        focus.clear();
    }
    hits.sort_unstable();
    let lethal = |casualties: &[Option<i32>]| {
        let mut need = hp;
        hits.iter().find_map(|&(time, launch, i, d)| {
            if casualties
                .get(i)
                .copied()
                .flatten()
                .is_some_and(|lost| lost < launch)
            {
                return None;
            }
            need -= d;
            (need <= 0).then_some(time)
        })
    };
    let mut kill = lethal(&[]);
    let mut deadline = kill.unwrap_or(HORIZON);
    let start = first.unwrap_or(HORIZON + 1);
    let mut rush = cost(g, target, goal, Line::default(), start, deadline, true);
    let mut hold = cost(g, target, goal, Line::default(), start, deadline, false);
    // A round already on its way survives its owner. A vehicle killed
    // before launching cannot help secure the predicted kill. Extend the
    // horizon once if this invalidates the initial time estimate.
    if kill.is_some() && rush.dead + hold.dead > 0 {
        let revised = lethal(&rush.deaths)
            .zip(lethal(&hold.deaths))
            .map(|(a, b)| a.max(b));
        if revised != kill {
            kill = revised;
            deadline = kill.unwrap_or(HORIZON);
            rush = cost(g, target, goal, Line::default(), start, deadline, true);
            hold = cost(g, target, goal, Line::default(), start, deadline, false);
            focus.clear();
        }
    }
    let guards = (rush.guards + hold.guards) / 2;
    let stay = Line {
        exit: None,
        disabled: kill,
    };
    let now = Line {
        exit: Some(0),
        disabled: None,
    };
    let under = |line| {
        let x = cost(g, target, goal, line, start, HORIZON, true);
        let y = cost(g, target, goal, line, start, HORIZON, false);
        let dead = std::array::from_fn(|i| x.deaths[i].into_iter().chain(y.deaths[i]).min());
        ((x.total + y.total) / 2, x.dead.max(y.dead), dead)
    };
    let (loss, dead, deaths) = under(stay);
    let (withdraw_loss, safe_dead, _) = under(now);
    let value = g.members.iter().map(|m| price_at(m.s, m.hp)).sum::<i32>();
    let survivors = value.saturating_sub(loss);
    let reward = kill.map_or(0, |_| price_at(e.stats, hp));
    let saved_loss = (loss - withdraw_loss).max(0);
    // Avoid counting damage twice. A guard advantage already includes the
    // drop in our remaining force. Compare both costs to the value of the
    // same visible target, using one common 128-frame horizon.
    let follow = match kill {
        Some(at) if guards > 0 => followup(t, a, g, target, at, &deaths),
        None if g.conventional => holding_fire(t, a, g, &deaths),
        _ => 0,
    };
    let value_if_unopposed = price_at(e.stats, hp);
    // The guard estimate excludes the selected threat. A nonlethal
    // exchange leaves it in the line, but the opposition also loses
    // the HP already budgeted for distributed counterfire.
    let opposing = if g.conventional {
        guards + value_if_unopposed - reward - follow
    } else {
        guards
    };
    let exposure = (opposing - survivors).max(0);
    let advance = reward + follow - loss - (exposure - saved_loss).max(0);
    let fallback = -withdraw_loss;
    let risk = if kill.is_some() {
        advance < fallback
    } else {
        guards + value_if_unopposed > survivors || loss * 3 >= value || dead > 0
    };
    let threatened = loss > withdraw_loss + value / 32
        || dead > safe_dead
        || kill.is_none() && guards >= survivors && loss >= withdraw_loss && loss > 0;
    let mut strike = Vec::new();
    let mut exit_loss = None;
    let mut latest = None;
    let mut after = None;
    // A kill-and-exit proposal may require a short approach but never a
    // second reload, an order unavailable to this actor, or a move past
    // the assigned objective. The target can reposition on the next tick.
    if !g.conventional
        && t.policy.knobs.on("strike-exit")
        && t.policy.knobs.on("memory")
        && guards > 0
        && strike::trackable(t, e)
        && !protect(t, a, g)
        && let Some(at) = kill
        && at <= HORIZON - STEP
    {
        let mut late = at;
        let mut left = hp;
        for shot in &shots {
            let i = shot.i;
            let m = g.members[i];
            if shot.impact > at
                || shot.launch > HORIZON / 2 + STEP
                || [rush.deaths[i], hold.deaths[i]]
                    .into_iter()
                    .flatten()
                    .any(|lost| lost < shot.launch)
            {
                continue;
            }
            let h = m.s.hit(&e.stats);
            let d = point(m.u.pos).distance(point(e.center()));
            if !permitted(t, a, m, e, shot.intent, d, h) {
                continue;
            }
            if d > h.range {
                late = late.max(upper(t, m, e, shot.impact));
            }
            strike.push((i, shot.intent));
            left -= shot.damage;
            if left <= 0 {
                break;
            }
        }
        if left <= 0 {
            latest = Some(late);
        }
        if left <= 0 && late <= strike::window(at) {
            let exit_at = ((late + STEP - 1) / STEP * STEP).max(STEP);
            let (cost, lost, _) = under(Line {
                exit: Some(exit_at),
                disabled: Some(late),
            });
            exit_loss = Some(cost);
            // Exiting through a hostile screen can strand the rear. Keep
            // the same asset accounting and require a survival advantage
            // over committing on the far side of the objective.
            let gain = reward - cost;
            after = Some(gain);
            if gain <= advance
                || gain <= fallback
                || lost > safe_dead
                || (exposure == 0 && loss - cost <= value / 32)
            {
                strike.clear();
            }
        } else {
            strike.clear();
        }
    }
    let withdraw = focus.is_empty() && strike.is_empty() && risk && threatened;
    Estimate {
        pressure: None,
        target,
        first,
        kill,
        focus,
        goal,
        loss,
        before_first: (rush.before + hold.before) / 2,
        fragment_loss: (rush.fragments + hold.fragments) / 2,
        withdraw_loss,
        value,
        guards,
        guardians: rush.guardians.max(hold.guardians),
        withdraw,
        cover: cover(t, a, g, target, &strike),
        strike,
        exit_loss,
        follow,
        latest,
        scores: [Some(fallback), after, Some(advance)],
    }
}

pub(super) struct Screen<'a> {
    pub target: usize,
    pub shots: Vec<(usize, Intent<'a>)>,
    pub impact: i32,
    pub retreat: i32,
    pub covered: i32,
}

/// Compare leaving now with a single stationary launch. The first salvo
/// must be sufficient against the high end of the public health bucket.
/// Account for a possible second stationary interval after the route
/// resumes. The engine can need time to turn and restart the column.
pub(super) fn screen<'a>(
    t: &Turn<'_, 'a>,
    a: &Activity,
    g: &Group<'a>,
    goal: Cell,
) -> Option<Screen<'a>> {
    g.enemies
        .iter()
        .enumerate()
        .filter(|(_, foe)| standoff(foe.target, &g.members))
        .take(4)
        .filter_map(|(j, foe)| {
            let e = foe.target;
            // Retain the retreat if a ready member can already engage
            // passively while moving. The expected earlier kill alone
            // does not compensate for stopping the formation.
            if g.members.iter().any(|m| {
                let h = m.s.hit(&e.stats);
                let d = point(m.u.pos).distance(point(e.center()));
                m.ready <= STEP && h.damage > 0 && h.moving && (h.min..=h.range).contains(&d)
            }) {
                return None;
            }
            let pct = e.object.hp?;
            let hp = crate::calibration::bucket(e.stats.full, pct)?.1;
            if a.static_damage.get(e.object.id).copied().unwrap_or(0) > 0 {
                return None;
            }
            let mut candidates = g
                .members
                .iter()
                .enumerate()
                .filter_map(|(i, m)| {
                    if m.ready != 0
                        || m.u.hp.is_none_or(|v| v < 55)
                        || a.paths.iter().any(|p| p.threatens(m.u.pos))
                        || t.ids.previous.get(&m.id).is_some_and(|p| {
                            p.1.is_some_and(|h| m.u.hp.is_some_and(|v| h - v >= 20))
                        })
                    {
                        return None;
                    }
                    let h = m.s.hit(&e.stats);
                    let d = point(m.u.pos).distance(point(e.center()));
                    if d + e.stats.speed * STEP > h.range || d < h.min {
                        return None;
                    }
                    let q = shot(t, g, i, e)?;
                    (q.launch == 0 && q.immediate && q.impact <= STEP + 4).then_some(q)
                })
                .collect::<Vec<_>>();
            candidates
                .sort_by_key(|q| (Reverse(q.damage), q.impact, Reverse(g.members[q.i].hp), q.i));
            let mut shots = Vec::new();
            let mut impact = 0;
            let mut needed = hp;
            for q in candidates.into_iter().take(3.min(g.members.len() - 1)) {
                impact = impact.max(q.impact);
                shots.push((q.i, q.intent));
                needed -= q.damage;
                if needed <= 0 {
                    break;
                }
            }
            if needed > 0 {
                return None;
            }
            let mut retreat = 0;
            let mut covered = 0;
            let mut saved_life = false;
            for chase in [false, true] {
                let cost_at = |exit, disabled| {
                    cost(
                        g,
                        j,
                        goal,
                        Line {
                            exit: Some(exit),
                            disabled,
                        },
                        impact,
                        HORIZON,
                        chase,
                    )
                };
                let quick = cost_at(0, None);
                let fire = cost_at(2 * STEP, Some(impact + STEP));
                if fire.dead > quick.dead
                    || fire.total > quick.total
                    || shots
                        .iter()
                        .any(|&(i, _)| fire.deaths[i].is_some_and(|at| at <= STEP))
                {
                    return None;
                }
                saved_life |= fire.dead < quick.dead;
                retreat += quick.total;
                covered += fire.total;
            }
            let exchange = price_at(e.stats, hp);
            // Even a single stop can break a moving column for several
            // intervals. Do not spend it for a fractional HP advantage.
            if !saved_life || covered >= retreat {
                return None;
            }
            Some((
                retreat - covered + exchange,
                Screen {
                    target: j,
                    shots,
                    impact,
                    retreat: retreat / 2,
                    covered: covered / 2,
                },
            ))
        })
        .max_by_key(|(gain, _)| *gain)
        .map(|(_, plan)| plan)
}

/// Bound the pressure from a single near opponent. A deployed firing
/// mode is an alternative to pursuing, never a simultaneous second gun.
fn exposure(g: &Group, e: &Foe) -> i32 {
    g.members
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let d = point(m.u.pos).distance(point(e.target.center()));
            let weight = |h: Hit, flight: i32, speed: i32| {
                if h.damage <= 0 || h.suicide || d < h.min || d > h.range + speed * STEP * 3 {
                    return 0;
                }
                let approach = (d - h.range).max(0) / speed.max(1);
                let wait = approach + flight;
                if wait > HORIZON {
                    return 0;
                }
                let count = 1 + (HORIZON - wait) / h.reload.max(STEP);
                price_at(m.s, h.damage.saturating_mul(count).min(m.hp))
            };
            let stationary = e.stationary.get(i).map_or(0, |(h, f)| weight(*h, *f, 0));
            weight(e.shots[i], e.flights[i], e.target.stats.speed).max(stationary)
        })
        .max()
        .unwrap_or(0)
}

pub(super) struct Pressure {
    pub threats: usize,
    pub incoming: i32,
    pub enemy: i32,
    pub killable: bool,
    pub controller: bool,
    pub support: i32,
    pub possible_fire: i32,
    pub contested: bool,
}

/// Never spend a controller's potential transfer as damage. Its actual
/// legal request does mean the closest durable escort has a job right now.
fn screening(t: &Turn, a: &Activity, g: &Group) -> bool {
    a.psychic.iter().take(32).any(|(&id, target)| {
        let Some(u) = t.ids.get(id) else {
            return false;
        };
        let Some(e) = t.intel.by_id(target) else {
            return false;
        };
        let s = t.book.profile(u);
        let d = crate::calibration::distance(u, e);
        e.enemy
            && s.can_control(&e.stats)
            && (s.primary.min..=s.primary.range).contains(&d)
            && t.w.actions(u).any(|q| {
                matches!(text(q, "kind"), "attack" | "force_attack") && text(q, "target") == target
            })
            && g.members.iter().any(|m| {
                m.u.pos.d(u.pos) <= 36
                    && m.u.pos.d(e.center()) < u.pos.d(e.center())
                    && !t.intel.knowledge.links.reversible.contains(&m.id)
            })
    })
}

/// Friendly units already leaving do not rejoin the command group.
/// For a close comparison, identify those still able to fire on the
/// move without stopping or reversing their withdrawal. Their possible
/// salvo is an uncertainty margin only, never a confirmed shot.
pub(super) fn passing(combat: &Combat, t: &Turn, a: &Activity, g: &Group) -> (i32, i32) {
    let mut assets = 0;
    let mut fire = 0;
    let mut hp = [0; HOSTILES];
    for (i, e) in g.enemies.iter().enumerate() {
        let q = e.target;
        if !q.stats.building {
            let booked = a.static_damage.get(q.object.id).copied().unwrap_or(0);
            hp[i] = q.stats.hp(q.object).saturating_sub(booked);
        }
    }
    for (&id, o) in a.assignments.iter().take(256) {
        if o.role != Role::Withdraw
            || a.occupied.contains(&id)
            || a.riders.contains_key(&id)
            || t.intel.knowledge.links.reversible.contains(&id)
            || g.members.iter().any(|m| m.id == id)
        {
            continue;
        }
        let Some(u) = t.ids.get(id) else {
            continue;
        };
        if u.pos.d(g.at) > 25 || u.hp.is_none_or(|h| h < 60) || u.category != "vehicle" {
            continue;
        }
        let Some(m) = member(combat, t, id) else {
            continue;
        };
        let s = m.s;
        if m.ready > STEP {
            continue;
        }
        let best =
            g.enemies
                .iter()
                .enumerate()
                .filter_map(|(j, e)| {
                    let q = e.target;
                    if hp[j] <= 0 {
                        return None;
                    }
                    let h = s.hit(&q.stats);
                    let d = point(u.pos).distance(point(q.center()));
                    if h.damage <= 0
                        || !h.moving
                        || h.suicide
                        || d < h.min
                        || d + s.speed * STEP > h.range
                        || !t.w.actions(u).any(|o| {
                            text(o, "kind") == "attack" && text(o, "target") == q.object.id
                        })
                    {
                        return None;
                    }
                    let hit = h.damage.min(hp[j]);
                    Some((price_at(q.stats, hit), Reverse(j), hit))
                })
                .max();
        if let Some((gain, Reverse(j), hit)) = best
            && gain > 0
        {
            hp[j] -= hit;
            assets += price_at(s, m.hp);
            fire += gain;
        }
    }
    (assets, fire)
}

/// An inferior detachment can disengage even from equal-range weapons.
/// This branch may release a group, never commit a new attack. Its hold
/// alternative lets ordinary local search choose all actual targets.
fn outnumbered<'a>(
    combat: &Combat,
    t: &Turn<'_, 'a>,
    a: &Activity,
    g: &Group<'a>,
) -> Option<Estimate<'a>> {
    let mut enemy = 0;
    let mut threats = 0;
    let mut incoming = 0;
    let mut anchor = None;
    for (j, e) in g.enemies.iter().enumerate() {
        let pressure = exposure(g, e);
        if pressure == 0 || e.target.stats.building {
            continue;
        }
        let value = price_at(e.target.stats, e.target.stats.hp(e.target.object));
        enemy += value;
        incoming += pressure;
        threats += 1;
        let rank = (
            pressure * 2 + value,
            Reverse(g.at.d(e.target.center())),
            Reverse(j),
        );
        if anchor.is_none_or(|old| rank > old) {
            anchor = Some(rank)
        }
    }
    let own = g.members.iter().map(|m| price_at(m.s, m.hp)).sum::<i32>();
    if threats < g.members.len().max(3) || incoming * 5 < own || enemy * 2 < own {
        return None;
    }
    let target = anchor?.2.0;
    let e = g.enemies[target].target;
    let mut q = run(t, a, g, target, lanes::goal(t, g, e.center()));
    let killable = !q.focus.is_empty() && q.kill.is_some_and(|at| at <= 2 * STEP);
    let saved = q.loss - q.withdraw_loss;
    let favorable = q.scores[2] >= q.scores[0];
    let exhausted = q.loss * 2 >= q.value || q.value - q.loss < enemy * 3 / 4;
    let outgunned = !favorable || q.loss * 2 >= q.value && saved * 4 >= q.value;
    let controller = screening(t, a, g);
    let (support, possible_fire) = if q.loss * 2 < q.value && outgunned && exhausted {
        passing(combat, t, a, g)
    } else {
        (0, 0)
    };
    let margin = q.scores[0].unwrap_or_default() - q.scores[2].unwrap_or_default();
    let contested = support > 0
        && q.value + support >= enemy
        && saved <= possible_fire
        && margin * 2 <= possible_fire;
    q.withdraw = !killable
        && !controller
        && !contested
        && outgunned
        && exhausted
        && saved > (q.value / 20).max(30);
    q.pressure = Some(Pressure {
        threats,
        incoming,
        enemy,
        killable,
        controller,
        support,
        possible_fire,
        contested,
    });
    q.focus.clear();
    Some(q)
}

pub(super) fn assess<'a>(
    combat: &Combat,
    t: &Turn<'_, 'a>,
    a: &Activity,
    g: &Group<'a>,
) -> Option<Estimate<'a>> {
    if g.conventional {
        return t
            .policy
            .knobs
            .on("outnumbered")
            .then(|| outnumbered(combat, t, a, g))
            .flatten();
    }
    g.enemies
        .iter()
        .enumerate()
        .filter(|(_, e)| standoff(e.target, &g.members))
        .take(3)
        .map(|(j, q)| run(t, a, g, j, lanes::goal(t, g, q.target.center())))
        .max_by_key(|q| {
            (
                !q.strike.is_empty() || !q.focus.is_empty(),
                q.withdraw,
                q.loss - q.withdraw_loss,
                Reverse(q.target),
            )
        })
}
