use super::*;

fn shelter(t: &Turn, u: Object) -> Cell {
    t.w.bases
        .iter()
        .filter(|b| !t.intel.knowledge.links.sites.contains(&b.pos))
        .min_by_key(|b| u.pos.d(b.pos))
        .map_or(t.w.home, |b| b.pos)
}

// Advance a caster with spare control capacity toward the nearest visible
// controllable enemy when no immediate threat forces a retreat. Stop near the
// primary range and prefer offered cells outside enemy fire.
pub(super) fn approach<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    s: Stats,
    target: Cell,
    cells: &BTreeSet<Cell>,
) -> Option<(Cell, Intent<'a>)> {
    let desired = (s.primary.range - SCALE / 2).max(SCALE);
    let current = point(u.pos).distance(point(target));
    if current <= desired + SCALE / 4 {
        return None;
    }
    let risk = |p: Cell| -> i64 {
        t.intel
            .targets
            .iter()
            .filter(|e| e.enemy)
            .take(32)
            .filter_map(|e| {
                let h = e.stats.hit(&s);
                if h.damage <= 0 || h.reload <= 0 {
                    return None;
                }
                let d = point(p).distance(point(e.center()));
                (h.min..=h.range)
                    .contains(&d)
                    .then_some((i64::from(h.damage) * 1000 / i64::from(h.reload)).min(500))
            })
            .sum()
    };
    let mut best: Option<(i64, Cell, Intent<'a>)> = None;
    for o in
        t.w.actions(u)
            .filter(|o| matches!(text(o, "kind"), "move"))
            .take(64)
    {
        let Some(p) = Cell::at(o) else {
            continue;
        };
        if p.d(u.pos) > 25
            || cells.contains(&p)
            || !t.map.visible(p)
            || !t.map.walk(p)
            || t.intel.knowledge.avoid(u.pos, p)
        {
            continue;
        }
        let d = point(p).distance(point(target));
        if d > current - SCALE / 4 {
            continue;
        }
        let overshoot = (desired - SCALE / 2 - d).max(0);
        if overshoot > 2 * SCALE {
            continue;
        }
        let score = i64::from((d - desired).abs() / 8) + risk(p) * 8 + i64::from(overshoot / 2);
        if best.as_ref().is_none_or(|b| score < b.0) {
            best = Some((score, p, Intent::Offered(o)));
        }
    }
    best.map(|(_, p, i)| (p, i))
}

pub(super) fn withdraw<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    s: Stats,
    host: Host,
    held: bool,
    tasks: &Activity,
    cells: &BTreeSet<Cell>,
) -> Option<(Cell, Intent<'a>)> {
    let home = shelter(t, u);
    let links = &t.intel.knowledge.links;
    // A controlled vehicle may revert as soon as this caster is lost.
    // Use the same independent screen for the destination and its score.
    let allies =
        t.w.units
            .iter()
            .copied()
            .filter(|o| {
                o.id != u.id
                    && o.pos.d(u.pos) <= 225
                    && crate::economy::TANK.contains(&o.code)
                    && t.ids
                        .current(*o)
                        .is_some_and(|id| !links.reversible.contains(&id))
            })
            .map(|o| o.pos)
            .collect::<Vec<_>>();
    let covered = |q: Cell| allies.iter().filter(|&&p| q.d(p) <= 49).take(3).count() as i32;
    let danger = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && u.pos.d(e.center()) <= 400)
        .filter_map(|e| {
            let hit = e.stats.hit(&s);
            let crush = e.stats.definitely_crushes(&s);
            // Parasite contact has no ordinary hit entry. A bite can
            // still kill infantry outright, or threaten a vehicle's
            // protection plan. Rate exposure without crediting damage.
            let selected = e.stats.selected(&s);
            let parasite = !s.air
                && e.stats.can_parasite(&s)
                && selected.is_some_and(|p| p.ground && p.range > 0 && p.reload > 0);
            let control = e.stats.can_control(&s);
            if hit.damage == 0 && !crush && !control && !parasite {
                return None;
            }
            let special = if parasite || control {
                selected.map_or(0, |w| w.range)
            } else {
                0
            };
            let next = if parasite {
                (e.stats.speed * 16).clamp(0, 4 * SCALE)
            } else {
                0
            };
            let reach = hit
                .range
                .max(if crush { SCALE * 2 } else { 0 })
                .max(special + next);
            let pressure = if parasite && u.category == "infantry" {
                s.hp(u)
            } else {
                hit.damage
            };
            Some((e.center(), reach, pressure.min(400)))
        })
        .take(32)
        .collect::<Vec<_>>();
    let nearest = danger.iter().min_by_key(|d| d.0.d(u.pos)).map(|d| d.0);
    // An unsupported caster cannot lead. Move behind a nearby fighting
    // screen, or fall back towards a friendly installation while linked.
    let screen = allies.iter().copied().min_by_key(|p| p.d(u.pos));
    let goal = if held {
        home
    } else if let Some(anchor) = screen {
        let enemy = nearest.or(t.intel.directive.objective).unwrap_or(t.w.rally);
        Cell(
            anchor.0 + (anchor.0 - enemy.0).signum() * 3,
            anchor.1 + (anchor.1 - enemy.1).signum() * 3,
        )
    } else {
        home
    };
    let passive_risk = if s.primary.infinite && links.count(host) > 0 {
        t.intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy
                    && s.can_control(&e.stats)
                    && point(e.center()).distance(point(u.pos)) <= s.primary.range + 4 * SCALE
            })
            .map(|e| e.center())
            .take(32)
            .collect::<Vec<_>>()
    } else {
        vec![]
    };
    let overflow = passive_risk.len() + links.count(host) > capacity(s);
    let imminent = tasks.paths.iter().any(|p| p.threatens(u.pos)) || overflow;
    if !imminent && nearest.is_none() && (goal.d(u.pos) <= 16 || !held && screen.is_none()) {
        return None;
    }
    let safe = |p: Cell| {
        !cells.contains(&p)
            && t.map.visible(p)
            && t.map.walk(p)
            && !t.intel.knowledge.avoid(u.pos, p)
            && !t.w.units.iter().chain(&t.w.bases).any(|o| o.pos == p)
            && !t.intel.targets.iter().any(|e| e.center() == p)
            && !nearest.is_some_and(|q| q.d(p) < q.d(u.pos) && q.d(p) < 144)
            && (s.control_limit <= 0
                || links.bonds.iter().filter(|b| b.holder == host).all(|b| {
                    b.subject
                        .find(t)
                        .is_none_or(|o| point(p).distance(point(o.pos)) <= s.control_limit)
                }))
    };
    let rate = |p: Cell| {
        let risk = danger
            .iter()
            .map(|&(q, range, damage)| {
                let slack = point(p).distance(point(q)) - range;
                (SCALE * 3 - slack).clamp(0, 12 * SCALE) * (damage + 80) / 256
            })
            .sum::<i32>();
        let hazard = tasks
            .paths
            .iter()
            .map(|m| m.penalty(u.pos, p))
            .max()
            .unwrap_or(0);
        let danger_count = passive_risk
            .iter()
            .filter(|&&at| point(at).distance(point(p)) <= s.primary.range + SCALE)
            .count();
        let excess = (danger_count + links.count(host))
            .saturating_sub(capacity(s))
            .min(16) as i32;
        let overload = if overflow {
            let proximity = passive_risk
                .iter()
                .map(|&at| (s.primary.range + SCALE * 2 - point(at).distance(point(p))).max(0))
                .sum::<i32>();
            excess * 2200 + proximity / 2
        } else {
            0
        };
        let gap = p.d(goal).isqrt();
        let step = p.d(u.pos).isqrt();
        covered(p) * 44 - gap * 30 - step * 4 - risk - hazard - overload
    };
    let mut best = rate(u.pos);
    let mut choice = None;
    let mut consider = |p: Cell, i| {
        if p.d(u.pos) > 25 || !safe(p) {
            return;
        }
        let value = rate(p);
        if value > best {
            best = value;
            choice = Some((p, i));
        }
    };
    for o in t.w.actions(u).filter(|o| o["kind"] == "move").take(64) {
        if let Some(p) = Cell::at(o) {
            consider(p, Intent::Offered(o));
        }
    }
    if u.can("march") && t.w.view["exploredTerrain"].is_array() {
        for step in [1, 2, 3] {
            for (dx, dy) in [
                (0, 1),
                (0, -1),
                (1, 0),
                (-1, 0),
                (-1, -1),
                (1, -1),
                (-1, 1),
                (1, 1),
            ] {
                let p = Cell(u.pos.0 + dx * step, u.pos.1 + dy * step);
                if (1..step).any(|n| !t.map.walk(Cell(u.pos.0 + dx * n, u.pos.1 + dy * n))) {
                    continue;
                }
                consider(p, Intent::Route(u, p, false));
            }
        }
    }
    choice
}
