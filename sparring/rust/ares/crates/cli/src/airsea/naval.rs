//! Active naval maneuver, shore bombardment approach, and shoreline vision reveal.
use super::{CAPITAL, FLEET, PORT, Role, coast_target, pad, role, water};
use crate::{
    combat::{Activity, Turn},
    economy::{SCOUT, TANK},
    execute::{Intent, Plan},
    world::{Cell, Object, text},
};
use ares_tasks::Actor;
use std::collections::BTreeSet;

fn already_ordered(u: Object, out: &Plan) -> bool {
    out.iter().any(|(_, i)| match i {
        Intent::Offered(a) => text(a, "unit") == u.id || text(a, "target") == u.id,
        Intent::Route(o, ..) | Intent::Stance(o, ..) => o.id == u.id,
        Intent::Interact(o, _, t) => o.id == u.id || t.id == u.id,
        Intent::Drop(..) => false,
    })
}

fn water_step_toward(t: &Turn, from: Cell, goal: Cell) -> Option<Cell> {
    let mut best: Option<(i32, i32, Cell)> = None;
    for r in [12_i32, 8, 5, 3] {
        for dy in -r..=r {
            for dx in -r..=r {
                let d2 = dx * dx + dy * dy;
                if d2 < (r - 2).max(1).pow(2) || d2 > r * r {
                    continue;
                }
                let c = Cell(from.0 + dx, from.1 + dy);
                if !t.map.in_playfield(c) || !water(t.map, c) {
                    continue;
                }
                let dist = c.d(goal);
                if dist < from.d(goal) {
                    let cand = (dist, -d2, c);
                    if best.is_none_or(|b| cand.0 < b.0 || cand.0 == b.0 && cand.1 < b.1) {
                        best = Some(cand);
                    }
                }
            }
        }
        if best.is_some() {
            return best.map(|x| x.2);
        }
    }
    None
}

pub(super) fn reveal_shore<'a>(
    t: &Turn<'_, 'a>,
    tasks: &mut Activity,
    out: &mut Plan<'a>,
    island: bool,
    cut_off: bool,
) {
    if !t.policy.knobs.on("amphibious")
        || (!island && !cut_off)
        || t.w.count(PORT) > 0
        || t.w
            .offers
            .iter()
            .any(|o| o["kind"] == "produce" && PORT.contains(&text(o, "type")))
    {
        return;
    }
    let mut shore_target = None;
    for b in &t.w.bases {
        for dy in -14..=14 {
            for dx in -14..=14 {
                let c = Cell(b.pos.0 + dx, b.pos.1 + dy);
                if water(t.map, c) && !t.map.visible(c) {
                    for (ox, oy) in [
                        (1, 0),
                        (-1, 0),
                        (0, 1),
                        (0, -1),
                        (2, 0),
                        (-2, 0),
                        (0, 2),
                        (0, -2),
                    ] {
                        let land = Cell(c.0 + ox, c.1 + oy);
                        if t.map.in_playfield(land) && !water(t.map, land) && t.map.walk(land) {
                            shore_target = Some(land);
                            break;
                        }
                    }
                    if shore_target.is_some() {
                        break;
                    }
                }
            }
            if shore_target.is_some() {
                break;
            }
        }
        if shore_target.is_some() {
            break;
        }
    }
    let Some(goal) = shore_target else {
        return;
    };
    let scout = t
        .ids
        .units
        .iter()
        .filter(|(id, u)| {
            !tasks.occupied.contains(id)
                && !tasks.riders.contains_key(id)
                && !already_ordered(**u, out)
                && u.can("march")
                && !t.book.has_role(u.code, crate::rules::Role::Miner)
                && !t.book.profile(**u).naval
                && !t.book.profile(**u).air
                && (SCOUT.contains(&u.code) || u.category == "infantry" || !TANK.contains(&u.code))
        })
        .min_by_key(|(_, u)| u.pos.d(goal));
    if let Some((&id, &u)) = scout {
        tasks.occupied.insert(id);
        tasks.events.push("amphibious_reveal_shore");
        out.push((205, Intent::Route(u, goal, false)));
    }
}

pub(super) fn maneuver<'a>(
    t: &Turn<'_, 'a>,
    tasks: &mut Activity,
    out: &mut Plan<'a>,
    active_ships: &BTreeSet<Actor>,
    island: bool,
    cut_off: bool,
) {
    if !t.policy.knobs.on("amphibious") {
        return;
    }
    let w = t.w;
    let mut patrol_sent = false;
    for (&id, &u) in &t.ids.units {
        if !FLEET.contains(&u.code)
            || active_ships.contains(&id)
            || tasks.occupied.contains(&id)
            || tasks.riders.contains_key(&id)
            || already_ordered(u, out)
            || !water(t.map, u.pos)
        {
            continue;
        }
        let s = t.book.profile(u);
        if role(u, s) != Some(Role::Ship) || (!u.can("attack_march") && !u.can("march")) {
            continue;
        }
        let launcher = CAPITAL.contains(&u.code);
        let target = t
            .intel
            .targets
            .iter()
            .filter(|e| {
                if !e.enemy || e.stats.air || !t.book.known(e.object.code) {
                    return false;
                }
                let afloat = e.stats.naval || e.object.category == "naval";
                if afloat {
                    return water(t.map, e.center()) && s.hit(&e.stats).damage > 0;
                }
                launcher || coast_target(t, e.center()) && s.hit(&e.stats).damage > 0
            })
            .min_by_key(|e| {
                let d = u.pos.d(e.center()).isqrt();
                let bonus = if e.stats.naval { -10 } else { 0 };
                d + bonus
            });

        if let Some(e) = target {
            let range = if launcher {
                let slot = if u.code == "BSUB" {
                    s.secondary
                } else {
                    s.primary
                };
                (slot.range / 256).max(6)
            } else {
                (s.hit(&e.stats).range / 256).max(3)
            };
            if u.pos.d(e.center()) <= range * range {
                continue;
            }
            if let Some(dest) = water_step_toward(t, u.pos, e.center()) {
                tasks.occupied.insert(id);
                tasks.events.push("naval_advance");
                out.push((172, Intent::Route(u, dest, u.can("attack_march"))));
            }
            continue;
        }

        if (island || cut_off) && !patrol_sent && pad(t, u).is_none() {
            let scout_goal = t
                .map
                .atlas
                .starts
                .iter()
                .copied()
                .filter(|&p| p.d(w.home) > 100 && !t.map.visible(p))
                .min_by_key(|&p| u.pos.d(p))
                .or(t.map.atlas.opposite);
            if let Some(goal) = scout_goal
                && let Some(dest) = water_step_toward(t, u.pos, goal)
            {
                patrol_sent = true;
                tasks.occupied.insert(id);
                tasks.events.push("naval_patrol");
                out.push((165, Intent::Route(u, dest, u.can("attack_march"))));
            }
        }
    }
}
