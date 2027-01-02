//! A quiet guard owns an area, not a numbered cell in a sorted rank.
use super::*;

const LEASH: i32 = 8;
const RETURN: i32 = 5;

struct Shape {
    middle: Cell,
    axis: Cell,
    half_width: i32,
    depth: i32,
}

impl Shape {
    // Project onto the threat axis and its perpendicular. Inside the
    // envelope all permutations and small translations have equal cost.
    fn cost(&self, p: Cell, rank: i32) -> i32 {
        let (x, y) = (p.0 - self.middle.0, p.1 - self.middle.1);
        let forward = (x * self.axis.0 + y * self.axis.1) / 32;
        let side = (x * self.axis.1 - y * self.axis.0).abs() / 32;
        let excess = (side - self.half_width).max(0) + ((forward + rank).abs() - self.depth).max(0);
        8 * excess * excess
    }
}

fn safe(t: &Turn, m: &Member, p: Cell) -> bool {
    t.map.atlas.inside(p)
        && t.map.in_playfield(p)
        && t.map.walk(p)
        && !t.map.wall(p)
        && !t.map.obstruction(p)
        && !t.map.surface(p).is_some_and(|(f, _, _)| f & 8 != 0)
        && t.intel.ground_cost(p).is_some()
        && t.intel.pressure(p) == 0
        && (m.u.category != "vehicle"
            || m.s.amphibious
            || m.s.air
            || m.s.naval
            || ((!t.map.has_terrain()
                || !t.map.land_reachable(m.u.pos)
                || t.map.land_reachable(p))
                && crate::navigation::track_toll(t.map, p, p).is_some()))
}

pub(super) fn settle(
    c: &mut Commander,
    t: &Turn,
    group: &[Member],
    orders: &mut BTreeMap<Actor, Assignment>,
    taken: &mut BTreeSet<Cell>,
    axis: Cell,
) -> usize {
    let post = orders[&group[0].id].goal;
    let middle = center(group);
    let shape = Shape {
        middle: if middle.d(post) <= RETURN * RETURN {
            middle
        } else {
            post
        },
        axis,
        half_width: (group.len() as i32).clamp(4, 8),
        depth: 2 + group.len().div_ceil(11) as i32,
    };
    let mut occupied = BTreeSet::new();
    let mut adjust = Vec::new();
    let mut held = 0;
    for m in group {
        let job = orders[&m.id];
        let here = m.u.pos;
        if job.escort()
            || job.focus.is_some()
            || job.hard_trade
            || job.bypass
            || job.lane == expedition::CONTROL
            || m.u.hp.is_some_and(|h| h < 55)
            || t.ids
                .previous
                .get(&m.id)
                .is_some_and(|(_, hp, _)| hp.zip(m.u.hp).is_some_and(|(a, b)| b < a))
        {
            continue;
        }
        // Reserve an accepted return until arrival or loss of progress.
        let route = c.routes.get(&m.id).filter(|r| {
            r.mission.role == job.role && r.mission.lane == job.lane && r.mission.goal.d(post) <= 4
        });
        let underway = route
            .filter(|r| t.w.frame.saturating_sub(r.progress) <= 64)
            .and_then(|r| r.mission.station)
            .filter(|&p| {
                here.d(p) > 1
                    && p.d(post) <= RETURN * RETURN
                    && !taken.contains(&p)
                    && !occupied.contains(&p)
                    && safe(t, m, p)
            });
        if let Some(p) = underway {
            occupied.insert(p);
            orders.get_mut(&m.id).unwrap().station = Some(p);
            c.stats.kept[1] += 1;
            held += 1;
            continue;
        }
        let forced = here.d(post) > LEASH * LEASH || taken.contains(&here) || !safe(t, m, here);
        let crowded = !occupied.insert(here);
        let cost = shape.cost(here, rear(m)) + if crowded { 64 } else { 0 };
        if forced
            || (cost > 0
                && m.u.raw["targetInRange"] != true
                && route.is_none_or(|r| t.w.frame.saturating_sub(r.sent) >= 96))
        {
            adjust.push((Reverse(forced), Reverse(cost), m.id, m));
        } else {
            orders.get_mut(&m.id).unwrap().station = Some(here);
            c.stats.kept[0] += 1;
            held += 1;
        }
    }
    taken.extend(occupied);
    // No cosmetic adjustment can crowd out an urgent return. Failed moves
    // out of a blocked cell fall through to the normal terrain planner.
    adjust.sort_unstable_by_key(|&(urgent, loss, id, _)| (urgent, loss, id));
    let mut budget = group.len().div_ceil(10);
    for (Reverse(forced), Reverse(cost), id, m) in adjust {
        let here = m.u.pos;
        let mut best = None;
        if forced || budget > 0 {
            for dx in -RETURN..=RETURN {
                for dy in -RETURN..=RETURN {
                    let p = Cell(post.0 + dx, post.1 + dy);
                    if p.d(post) > RETURN * RETURN || p.d(here) <= 1 || taken.contains(&p) {
                        continue;
                    }
                    let score = shape.cost(p, rear(m)) + 3 * here.d(p).isqrt() + 4;
                    if (forced || score < cost)
                        && best.is_none_or(|b| (score, p) < b)
                        && safe(t, m, p)
                    {
                        best = Some((score, p));
                    }
                }
            }
        }
        let p = if let Some((_, p)) = best {
            if !forced {
                budget -= 1;
            }
            taken.insert(p);
            p
        } else if forced {
            continue;
        } else {
            c.stats.kept[0] += 1;
            here
        };
        orders.get_mut(&id).unwrap().station = Some(p);
        held += 1;
    }
    held
}
