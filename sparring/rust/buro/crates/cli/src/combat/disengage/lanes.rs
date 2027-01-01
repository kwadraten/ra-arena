//! Pick an open sector and independent first steps. The campaign planner
//! will issue the longer return route on the next observation.
use super::*;

const DIRECTIONS: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

fn danger(g: &Group, p: Cell, i: usize) -> i64 {
    let at = point(p);
    g.enemies
        .iter()
        .map(|q| {
            let d = point(q.target.center()).distance(at);
            let risk = |hit: Hit| {
                if hit.damage <= 0 || d < hit.min {
                    return 0;
                }
                let covered = (hit.range + 2 * SCALE - d).clamp(0, 6 * SCALE);
                i64::from(covered) * i64::from(hit.damage) / i64::from(hit.reload.max(1))
            };
            let ordinary = risk(q.shots[i]);
            if g.conventional {
                ordinary.max(q.stationary.get(i).map_or(0, |(h, _)| risk(*h)))
            } else {
                ordinary
            }
        })
        .sum()
}

pub(super) fn goal(t: &Turn, g: &Group, threat: Cell) -> Cell {
    let i = g
        .members
        .iter()
        .enumerate()
        .min_by_key(|(_, m)| m.u.pos.d(threat))
        .map_or(0, |(i, _)| i);
    let base =
        t.w.bases
            .iter()
            .filter(|o| {
                matches!(
                    t.book.kind(o.code),
                    crate::rules::Kind::ConYard | crate::rules::Kind::Refinery
                )
            })
            .min_by_key(|o| o.pos.d(g.at))
            .map_or(t.w.home, |b| b.pos);
    let mut best = None;
    for (x, y) in DIRECTIONS {
        let mut exposed = 0;
        for n in 1..=13 {
            let p = Cell(g.at.0 + x * n, g.at.1 + y * n);
            if !t.map.atlas.inside(p) || (t.map.visible(p) || t.map.has_terrain()) && !t.map.walk(p)
            {
                break;
            }
            exposed += danger(g, p, i);
            if !matches!(n, 6 | 9 | 13)
                || p.d(threat) <= g.at.d(threat)
                || t.intel.knowledge.avoid(g.at, p)
            {
                continue;
            }
            let risk = danger(g, p, i);
            let key = (risk, exposed, p.d(base), Reverse(p.d(threat)), p);
            if best.is_none_or(|k| key < k) {
                best = Some(key)
            }
        }
    }
    best.map_or_else(
        || {
            let away = Cell(
                g.at.0 + (g.at.0 - threat.0).signum() * 8,
                g.at.1 + (g.at.1 - threat.1).signum() * 8,
            );
            if t.map.atlas.inside(away) && t.map.walk(away) {
                away
            } else {
                base
            }
        },
        |k| k.4,
    )
}

pub(super) fn escape<'a>(
    t: &Turn<'_, 'a>,
    a: &Activity,
    g: &Group<'a>,
    m: Member<'a>,
    goal: Cell,
    threat: Cell,
    occupied: &mut BTreeSet<Cell>,
) -> Option<Intent<'a>> {
    let i = g.members.iter().position(|q| q.id == m.id)?;
    let from = m.u.pos;
    let mut motions = Vec::new();
    for cmd in t.w.actions(m.u).filter(|v| v["kind"] == "move").take(24) {
        if let Some(p) = Cell::at(cmd) {
            motions.push((p, Intent::Offered(cmd)));
        }
    }
    if m.u.can("march") && t.w.view["exploredTerrain"].is_array() {
        for n in [3, 2, 1] {
            for (x, y) in DIRECTIONS {
                let p = Cell(from.0 + n * x, from.1 + n * y);
                motions.push((p, Intent::Route(m.u, p, false)));
            }
        }
    }
    let best = motions
        .into_iter()
        .filter(|(p, _)| {
            !occupied.contains(p)
                && p.d(threat) > from.d(threat)
                && p.d(goal) < from.d(goal)
                && !a.paths.iter().any(|m| m.threatens(*p))
                && !t.intel.knowledge.avoid(from, *p)
                && tactical::clear(t, from, *p)
        })
        .min_by_key(|(p, _)| {
            let neighbors = occupied.iter().filter(|q| q.d(*p) <= 4).count();
            (
                danger(g, *p, i),
                neighbors,
                p.d(goal),
                Reverse(p.d(threat)),
                *p,
            )
        });
    if let Some((p, cmd)) = best {
        occupied.insert(p);
        return Some(cmd);
    }
    // An ally can temporarily fill the only free lane. A legal march to
    // the regroup sector allows the engine to follow it once it clears.
    if m.u.can("march") && t.w.view["exploredTerrain"].is_array() {
        for n in 0..5 {
            let p = t.map.slot(from, goal, n);
            if p.d(threat) > from.d(threat)
                && t.map.atlas.inside(p)
                && t.map.walk(p)
                && !t.intel.knowledge.avoid(from, p)
                && !a.paths.iter().any(|m| m.threatens(p))
                && occupied.insert(p)
            {
                return Some(Intent::Route(m.u, p, false));
            }
        }
    }
    m.u.can("stop").then_some(Intent::Stance(m.u, "stop"))
}
