//! Assemble fronts perpendicular to the actual direction of contact.
//! Slots are intents only. Buildings and refinery/factory exits remain clear.
use super::*;
use std::collections::BTreeSet;

pub(super) fn center(members: &[Member]) -> Cell {
    let mut x = members.iter().map(|m| m.u.pos.0).collect::<Vec<_>>();
    let mut y = members.iter().map(|m| m.u.pos.1).collect::<Vec<_>>();
    x.sort_unstable();
    y.sort_unstable();
    Cell(x[x.len() / 2], y[y.len() / 2])
}

pub(super) fn fit(members: &[Member], target: Cell) -> (usize, i32, usize) {
    if members.is_empty() {
        return (0, 0, 0);
    }
    let middle = center(members);
    let mut ready = 0;
    let mut soon = 0;
    let mut distances = Vec::new();
    for m in members {
        let distance = m.u.pos.d(middle);
        distances.push(distance);
        if distance <= 64 {
            ready += 1
        }
        let reach = m.s.primary.range.max(m.s.secondary.range);
        if reach > 0 && point(m.u.pos).distance(point(target)) <= reach + 48 * m.s.speed {
            soon += 1
        }
    }
    distances.sort_unstable();
    (
        ready,
        distances[(distances.len() - 1) * 4 / 5].isqrt(),
        soon,
    )
}
fn axis(a: Cell, b: Cell) -> Cell {
    let (x, y) = (b.0 - a.0, b.1 - a.1);
    let len = ((x * x + y * y) * 1024).isqrt().max(1);
    if x == 0 && y == 0 {
        Cell(32, 0)
    } else {
        Cell(1024 * x / len, 1024 * y / len)
    }
}
fn offset(c: Cell, axis: Cell, lateral: i32, depth: i32) -> Cell {
    let near = |n: i32| (n + n.signum() * 16) / 32;
    Cell(
        c.0 + near(-axis.1 * lateral - axis.0 * depth),
        c.1 + near(axis.0 * lateral - axis.1 * depth),
    )
}
fn rear(m: &Member) -> i32 {
    let reach = m.s.primary.range.max(m.s.secondary.range) / SCALE;
    let health = m.u.hp.unwrap_or(100);
    let support = m.s.gunner || m.s.primary.effect == crate::rules::Effect::Control || m.s.deployer;
    ((reach - 5).max(0) + i32::from(support) + 2 * i32::from(health < 55)).clamp(0, 5)
}
fn screen_rank(m: &Member) -> i32 {
    i32::from(m.u.category != "infantry")
}
fn occupied(t: &Turn) -> BTreeSet<Cell> {
    let mut taken = BTreeSet::new();
    for &b in
        t.w.bases
            .iter()
            .chain(t.w.targets.values().filter(|b| building(**b)))
            .take(192)
    {
        let (x, y) = t.book.profile(b).footprint;
        for i in 0..x.clamp(1, 12) {
            for j in 0..y.clamp(1, 12) {
                taken.insert(Cell(b.pos.0 + i, b.pos.1 + j));
            }
        }
        if matches!(
            t.book.kind(b.code),
            Kind::Factory | Kind::Refinery | Kind::Barracks
        ) {
            for i in -1..=x.clamp(1, 12) {
                for j in 0..3 {
                    taken.insert(Cell(b.pos.0 + i, b.pos.1 + y + j));
                }
            }
        }
    }
    for u in
        t.w.units.iter().filter(|u| {
            t.book.has_role(u.code, UnitRole::Miner) || t.book.yard_for(u.code).is_some()
        })
    {
        taken.insert(u.pos);
    }
    taken
}
// A quiet post already covered by a healthy unit is not an invitation
// to shuffle the formation each time a member joins or loses its alias.
// A live route to a nearby slot is equally valid while progress continues.
// Damage, threats, a moving convoy, arrival in a factory exit or a change
// of task must go through normal slot selection instead.
fn incumbent(
    t: &Turn,
    c: &Commander,
    m: &Member,
    job: Assignment,
    ideal: Cell,
) -> Option<(Cell, usize)> {
    if !matches!(
        job.role,
        Role::Rally | Role::Patrol | Role::Blockade | Role::Cover
    ) || job.escort()
        || m.u.hp.is_some_and(|x| x < 55)
    {
        return None;
    }
    let same = |role: Role, lane: usize, goal: Cell| {
        job.role == role && job.lane == lane && goal.d(job.goal) <= 4
    };
    if !c.stable.get(&m.id).is_some_and(|v| same(v.0, v.1, v.2)) {
        return None;
    }
    let previous = c
        .routes
        .get(&m.id)
        .filter(|r| same(r.mission.role, r.mission.lane, r.mission.goal));
    let next = previous.and_then(|r| r.mission.station);
    if next.is_none_or(|q| q.d(m.u.pos) <= 2) && m.u.pos.d(ideal) <= 9 {
        return Some((m.u.pos, 0));
    }
    if let (Some(r), Some(slot)) = (previous, next)
        && t.w.frame.saturating_sub(r.progress) <= 64
        && slot.d(ideal) <= 4
    {
        return Some((slot, 1));
    }
    None
}
pub(super) fn place(
    c: &mut Commander,
    t: &Turn,
    members: &[Member],
    orders: &mut BTreeMap<Actor, Assignment>,
    threat: Cell,
) {
    if !t.policy.knobs.on("formation") {
        return;
    }
    let mut groups: BTreeMap<_, Vec<Member>> = BTreeMap::new();
    for &m in members {
        if let Some(o) = orders.get(&m.id)
            && o.station.is_none()
            && (o.lane == super::line::LINE
                || o.group.is_some() && o.role == Role::Intercept
                || matches!(
                    o.role,
                    Role::Rally | Role::Cover | Role::Blockade | Role::Patrol | Role::Withdraw
                ))
            && m.u.pos.d(o.goal) < 32 * 32
        {
            // Otherwise a large idle home guard can consume all 128
            // searched cells before the field army gets even one station.
            let tier =
                if t.policy.knobs.on("campaign-muster") && t.intel.directive.operation.assault {
                    if o.role == Role::Intercept {
                        0
                    } else if o.awaiting_main() {
                        1
                    } else {
                        2
                    }
                } else {
                    0
                };
            groups
                .entry(if o.lane == super::line::LINE {
                    (0, Role::Cover, o.goal, o.lane as u64)
                } else {
                    (
                        tier,
                        o.role,
                        o.goal,
                        o.group.map_or(o.lane as u64, |i| u64::from(i) + (1 << 32)),
                    )
                })
                .or_default()
                .push(m);
        }
    }
    if groups.is_empty() {
        return;
    }
    let mut taken = occupied(t);
    let mut assigned = 0;
    for ((_, role, center, _), mut group) in groups {
        let line = orders[&group[0].id].lane == super::line::LINE;
        let towards = if line {
            orders[&group[0].id].focus.unwrap_or(threat)
        } else {
            t.intel
                .targets
                .iter()
                .filter(|e| e.enemy && e.danger > 0 && !e.stats.air && e.center().d(center) < 256)
                .min_by_key(|g| g.center().d(center))
                .map_or(threat, |e| e.center())
        };
        let direction = axis(center, towards);
        let toward_height = t.map.elevation(towards).map(i32::from).unwrap_or(0);
        let keep = t.intel.directive.operation.required > 0
            && t.policy.knobs.on("steady-posts")
            && !t
                .intel
                .targets
                .iter()
                .any(|e| e.enemy && e.danger > 0 && e.center().d(center) < 16 * 16);
        let width = if line {
            6
        } else {
            (group.len().min(11) as i32).max(1)
        };
        let row = |m: &Member| {
            if line { screen_rank(m) } else { rear(m) }
        };
        // Keeping lateral order prevents units on opposite flanks from crossing.
        group.sort_by_key(|m| {
            let lateral =
                (m.u.pos.1 - center.1) * direction.0 - (m.u.pos.0 - center.0) * direction.1;
            (row(m), lateral, m.id)
        });
        let mut start = 0;
        while start < group.len() {
            let rank = row(&group[start]);
            let count = group[start..]
                .iter()
                .take(width as usize)
                .take_while(|m| row(m) == rank)
                .count();
            for (j, m) in group[start..start + count].iter().enumerate() {
                if assigned >= 128 {
                    return;
                }
                let x = 2 * j as i32 + 1 - count as i32;
                let depth = rank + 2 * (start as i32 / width) + x.abs() / 7;
                let ideal = if line {
                    // Infantry screen first, then contiguous ranks of armor.
                    offset(
                        center,
                        direction,
                        j as i32 - count as i32 / 2,
                        rank + start as i32 / width,
                    )
                } else {
                    offset(center, direction, x, depth)
                };
                let ideal_height = t.map.elevation(ideal).map(i32::from).unwrap_or(0);
                if keep
                    && let Some((p, reason)) = incumbent(t, c, m, orders[&m.id], ideal)
                    && !taken.contains(&p)
                    && t.map.atlas.inside(p)
                    && t.map.walk(p)
                    && !t.map.obstruction(p)
                    && !t.map.surface(p).is_some_and(|(f, _, _)| f & 8 != 0)
                    && !t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
                    && (role != Role::Blockade || p.d(threat) >= 100)
                {
                    taken.insert(p);
                    orders.get_mut(&m.id).unwrap().station = Some(p);
                    c.stats.kept[reason] += 1;
                    assigned += 1;
                    continue;
                }
                let mut best = None;
                for dx in -2..=2 {
                    for dy in -2..=2 {
                        let p = Cell(ideal.0 + dx, ideal.1 + dy);
                        if taken.contains(&p)
                            || line
                                && (t.map.obstruction(p)
                                    || p.d(center) > 25
                                    || t.map.surface(p).is_some_and(|(f, _, _)| f & 8 != 0))
                            || !t.map.atlas.inside(p)
                            || !t.map.walk(p)
                            || t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
                            || (role == Role::Blockade && p.d(threat) < 100)
                            || t.map.elevation(p).is_some_and(|z| {
                                (i32::from(z) - ideal_height).abs() > dx.abs().max(dy.abs())
                            })
                        {
                            continue;
                        }
                        let cost = ideal.d(p) * 32
                            + m.u.pos.d(p).isqrt() * 3
                            + super::elevation_score(t, p, toward_height)
                            + u32::from(t.map.surface(p).is_some_and(|(f, _, _)| f & 8 != 0))
                                as i32
                                * 128;
                        let key = (cost, p);
                        if best.is_none_or(|q| key < q) {
                            best = Some(key)
                        }
                    }
                }
                if let Some((_, p)) = best {
                    taken.insert(p);
                    orders.get_mut(&m.id).unwrap().station = Some(p);
                    assigned += 1;
                }
            }
            start += count;
        }
    }
}

/// Advance the local front one decision along the observed direction of
/// contact. Reuse the same median, depth and lateral order as marching posts.
/// The tactical planner will project these ideals onto the live legal menu.
pub(crate) fn firing_line(
    slots: &[(usize, Actor, Object, Stats, Cell)],
    orders: &mut [ares_search::planning::Orders],
) {
    if slots.len() < 2 {
        return;
    }
    let members: Vec<_> = slots
        .iter()
        .map(|&(_, id, u, s, _)| Member { id, u, s })
        .collect();
    let middle = center(&members);
    let n = members.len() as i32;
    let aim = Cell(
        slots.iter().map(|x| x.4.0).sum::<i32>() / n,
        slots.iter().map(|x| x.4.1).sum::<i32>() / n,
    );
    if middle.d(aim) < 4 {
        return;
    }
    let heading = axis(middle, aim);
    let mut speeds: Vec<_> = members.iter().map(|m| m.s.speed).collect();
    speeds.sort_unstable();
    let pace = (speeds[(speeds.len() - 1) / 2] * 16).clamp(SCALE / 2, 2 * SCALE);
    let mut rows = Vec::new();
    for (m, slot) in members.iter().zip(slots) {
        let Cell(x, y) = Cell(m.u.pos.0 - middle.0, m.u.pos.1 - middle.1);
        let side = y * heading.0 - x * heading.1;
        let depth = rear(m).max(screen_rank(m));
        // Long-range and wounded vehicles belong further back.
        let forward = (x * heading.0 + y * heading.1) * (SCALE / 32) + depth * SCALE;
        rows.push((
            depth,
            side,
            m.id,
            slot.0,
            forward,
            m.u.pos,
            m.u.category == "infantry",
            m.u.can("stop"),
        ));
    }
    rows.sort_unstable();
    let mut front: Vec<_> = rows.iter().map(|r| r.4).collect();
    front.sort_unstable();
    let file = front[(front.len() - 1) / 2];
    for rank in rows.chunk_by(|a, b| a.0 == b.0) {
        for (j, &(_, side, _, i, forward, at, foot, can_stop)) in rank.iter().enumerate() {
            let gap = file + pace - forward;
            // Let the screen keep one additional cell. Pace a fast vehicle
            // once it has pulled at least one cell ahead of its rank.
            let lead = forward - file >= if foot { 2 * SCALE } else { SCALE };
            let stride = if lead {
                0
            } else {
                ((gap + SCALE / 2) / SCALE).clamp(1, 2)
            };
            // Preserve existing width. Open only the gaps still missing.
            let wing = 2 * j as i32 + 1 - rank.len() as i32;
            let open = wing.signum() * ((wing.abs() * 32 - side.abs() + 16) / 32).clamp(0, 2);
            let ideal = |lateral| point(offset(at, heading, lateral, -stride));
            let step = ideal(0);
            let spread = ideal(open);
            let valid = |ares_search::Point(x, y)| {
                (0..512 * SCALE).contains(&x) && (0..512 * SCALE).contains(&y)
            };
            if valid(step) && valid(spread) {
                orders[i].line = Some(ares_search::planning::Line {
                    step,
                    spread,
                    lead,
                    can_stop,
                });
            }
        }
    }
}
