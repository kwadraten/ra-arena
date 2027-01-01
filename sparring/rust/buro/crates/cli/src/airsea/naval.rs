//! Active naval maneuver, shore bombardment approach, and shoreline vision reveal.
use super::{CAPITAL, FLEET, PORT, Role, coast_target, role, water};
use crate::{
    combat::{Activity, Turn},
    economy::{SCOUT, TANK},
    execute::{Intent, Plan},
    playbook::WELL,
    world::{Cell, Object, text},
};
use buro_tasks::Actor;
use std::collections::BTreeSet;

pub(super) fn water_step_toward(t: &Turn, from: Cell, goal: Cell) -> Option<Cell> {
    use std::collections::{BTreeMap, VecDeque};
    // Bounded water BFS (step 2 cells) navigates cleanly around islands and peninsulas.
    if t.policy.maritime() && water(t.map, from) {
        let mut q = VecDeque::from([from]);
        let mut parent: BTreeMap<Cell, Cell> = BTreeMap::new();
        parent.insert(from, from);
        let mut best_cell = from;
        let mut best_dist = from.d(goal);
        let mut visited = 0usize;
        const MAX_NODES: usize = 720;
        while let Some(cur) = q.pop_front() {
            visited += 1;
            if visited > MAX_NODES {
                break;
            }
            let d = cur.d(goal);
            if d < best_dist {
                best_dist = d;
                best_cell = cur;
                if d <= 25 {
                    break;
                }
            }
            for (dx, dy) in [
                (2, 0),
                (-2, 0),
                (0, 2),
                (0, -2),
                (2, 2),
                (-2, -2),
                (2, -2),
                (-2, 2),
            ] {
                let next = Cell(cur.0 + dx, cur.1 + dy);
                if !t.map.in_playfield(next) || parent.contains_key(&next) {
                    continue;
                }
                let mid = Cell(cur.0 + dx / 2, cur.1 + dy / 2);
                if water(t.map, next) && water(t.map, mid) {
                    parent.insert(next, cur);
                    q.push_back(next);
                }
            }
        }
        if best_cell != from {
            let mut step = best_cell;
            while let Some(&prev) = parent.get(&step) {
                if prev == from || from.d(step) <= 100 {
                    return Some(step);
                }
                step = prev;
            }
            return Some(best_cell);
        }
    }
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
    if !t.policy.knobs.on("amphibious") || t.w.count(PORT) > 0 {
        return;
    }
    let home = t.w.home;
    let lookout = crate::economy::harbour::lookout(t);
    let exploring_perimeter = t.policy.maritime()
        && !island
        && !cut_off
        && !t.map.has_terrain()
        && t.policy.knobs.on("runtime-island")
        && t.w.frame < 3600
        && (t.policy.megawealth() || super::has_coast(t));
    if !island && !cut_off && !exploring_perimeter && lookout.is_none() {
        return;
    }
    let port_available = if t.policy.maritime() {
        super::has_coast(t)
    } else {
        t.w.offers
            .iter()
            .any(|o| o["kind"] == "produce" && PORT.contains(&text(o, "type")))
    };
    // The first look belongs to the cash that the map book promises.
    let lookout = well(t).or(lookout);
    if (island || cut_off) && port_available && lookout.is_none() {
        return;
    }
    let mut shore_target = lookout;
    for b in t.w.bases.iter().filter(|_| lookout.is_none()) {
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
    // If static water isn't known under fog (runtime exploredTerrain), sweep unexplored land
    // frontier around our island, skipping tiles already within sight radius of own units/bases
    // (which touch off-map border cells rather than genuine shroud).
    if t.policy.maritime() && shore_target.is_none() {
        let mut best: Option<(i32, Cell)> = None;
        for dy in -26..=26_i32 {
            for dx in -26..=26_i32 {
                let c = Cell(home.0 + dx, home.1 + dy);
                if !t.map.in_playfield(c) || !t.map.land_reachable(c) {
                    continue;
                }
                if t.w.bases.iter().any(|b| b.pos.d(c) <= 25)
                    || t.w.units.iter().any(|u| u.pos.d(c) <= 20)
                {
                    continue;
                }
                let touches_shroud = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(ox, oy)| {
                    let n = Cell(c.0 + ox, c.1 + oy);
                    t.map.in_playfield(n)
                        && t.map.surface(n).is_some_and(|(_, _, land)| land.is_none())
                        && !t.w.bases.iter().any(|b| b.pos.d(n) <= 25)
                        && !t.w.units.iter().any(|u| u.pos.d(n) <= 20)
                });
                if touches_shroud {
                    // Prefer frontier near water or across rotating quadrants to uncover the full island rim.
                    let near_water = (-4..=4_i32)
                        .any(|wy| (-4..=4_i32).any(|wx| water(t.map, Cell(c.0 + wx, c.1 + wy))));
                    let qx = i32::from(dx >= 0);
                    let qy = i32::from(dy >= 0);
                    let want_q = ((t.w.frame / 240) % 4) as i32;
                    let quad_bonus = if qx * 2 + qy == want_q { -200 } else { 0 };
                    let score = c.d(home) + quad_bonus - if near_water { 120 } else { 0 };
                    if best.is_none_or(|b| score < b.0) {
                        best = Some((score, c));
                    }
                }
            }
        }
        shore_target = best.map(|x| x.1);
    }
    let Some(goal) = shore_target else {
        return;
    };
    let scout = t
        .ids
        .units
        .iter()
        .filter(|(id, u)| {
            !super::busy(**id, **u, tasks, out)
                && safe(t, **u, goal)
                && !t.book.has_role(u.code, crate::rules::Role::Engineer)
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

/// An uncommitted scout is also available to the rear guard. Do not
/// renew the walk when a threat has reached either end of its route.
pub(super) fn safe(t: &Turn, u: Object, to: Cell) -> bool {
    t.policy.mode != crate::options::MatchMode::NavalWar
        || !t.intel.knowledge.avoid(u.pos, to)
            && !t.intel.targets.iter().any(|e| {
                e.enemy && e.danger > 0 && (e.center().d(u.pos) <= 100 || e.center().d(to) <= 100)
            })
}

/// The closest listed derrick on the home island that nobody has seen yet. An
/// engineer leaves only for a derrick whose surroundings are known.
pub(super) fn well(t: &Turn) -> Option<Cell> {
    if t.w.bases.is_empty() || t.w.frame > 6_000 {
        return None;
    }
    t.map
        .atlas
        .sites
        .iter()
        .filter(|(k, p)| {
            t.book.kind(k) == crate::rules::Kind::Oil
                && p.d(t.w.home) <= WELL * WELL
                && !t.map.visible(*p)
                && (t.policy.mode != crate::options::MatchMode::NavalWar
                    || super::survey::open(t, *p))
                && !t.w.targets.values().any(|e| e.pos == *p)
                && !t.w.bases.iter().any(|b| b.pos == *p)
        })
        .map(|x| x.1)
        .min_by_key(|&p| (p.d(t.w.home), p))
}

fn explored_water_frontiers(t: &Turn, from: Cell, visited: &BTreeSet<(i32, i32)>) -> Vec<Cell> {
    let w = t.w;
    let home = w.home;
    let mut best_by_sector: [Option<(i32, Cell)>; 8] = [None; 8];
    for dy in (-104..=104_i32).step_by(2) {
        for dx in (-104..=104_i32).step_by(2) {
            let c = Cell(home.0 + dx, home.1 + dy);
            if c.d(from) < 36
                || !t.map.in_playfield(c)
                || !water(t.map, c)
                || visited.contains(&(c.0.div_euclid(8), c.1.div_euclid(8)))
            {
                continue;
            }
            let touches_shroud = [(2, 0), (-2, 0), (0, 2), (0, -2)].iter().any(|&(ox, oy)| {
                let n = Cell(c.0 + ox, c.1 + oy);
                t.map.in_playfield(n)
                    && t.map.surface(n).is_some_and(|(_, _, land)| land.is_none())
                    && !w.bases.iter().any(|b| b.pos.d(n) <= 64)
                    && !w.units.iter().any(|u| u.pos.d(n) <= 64)
            });
            if !touches_shroud {
                continue;
            }
            let sector = match (dx >= 0, dy >= 0, dx.abs() >= dy.abs()) {
                (true, true, true) => 0,
                (true, true, false) => 1,
                (false, true, false) => 2,
                (false, true, true) => 3,
                (false, false, true) => 4,
                (false, false, false) => 5,
                (true, false, false) => 6,
                (true, false, true) => 7,
            };
            let score = -c.d(home);
            if best_by_sector[sector].is_none_or(|b| score < b.0) {
                best_by_sector[sector] = Some((score, c));
            }
        }
    }
    let mut pts = Vec::new();
    for item in best_by_sector.into_iter().flatten() {
        pts.push(item.1);
    }
    pts
}

/// Only the nearest uncommitted submarine leaves its patrol. The bearing
/// comes from observed yard damage, never from a guessed enemy identity.
fn relieve<'a>(
    t: &Turn<'_, 'a>,
    tasks: &mut Activity,
    out: &mut Plan<'a>,
    active: &BTreeSet<Actor>,
) {
    let Some(at) = t.intel.lurker.lair.filter(|_| {
        t.policy.maritime()
            && t.policy.knobs.on("lurker-hunt")
            && t.w.view["exploredTerrain"].is_array()
    }) else {
        return;
    };
    let Some((&id, &u)) = t
        .ids
        .units
        .iter()
        .filter(|(id, u)| {
            matches!(u.code, "SUB" | "BSUB")
                && u.hp.is_some_and(|hp| hp > 35)
                && !active.contains(*id)
                && super::available(**id, **u, tasks, out)
                && water(t.map, u.pos)
                && role(**u, t.book.profile(**u)) == Some(Role::Ship)
                && (u.can("attack_march") || u.can("march"))
                && !(u.raw["targetInRange"] == true && t.w.enemy(text(u.raw, "target")))
        })
        .min_by_key(|(id, u)| (u.pos.d(at), **id))
    else {
        return;
    };
    let hull = t.book.profile(u);
    let live_shot =
        t.w.actions(u)
            .filter(|a| a["kind"] == "attack")
            .filter_map(|a| t.intel.by_id(text(a, "target")))
            .any(|e| {
                e.enemy
                    && hull
                        .selected(&e.stats)
                        .is_some_and(|gun| super::bombard::in_range(u, e.center(), gun))
            });
    if !hull.primary.harms() || live_shot || !super::pack::can_relieve(t, u, at) {
        return;
    }
    if u.pos.d(at) <= 16 {
        super::beach::halt(t, u, at, out);
    } else if u
        .destination()
        .is_none_or(|p| p.d(at) > 16 || !water(t.map, p))
    {
        let Some(dest) = super::bombard::position(t, u, at, hull.primary, 3) else {
            return;
        };
        if !u.moving_to(dest) {
            out.push((172, Intent::Route(u, dest, u.can("attack_march"))));
        }
    }
    tasks.occupied.insert(id);
    tasks.events.push("naval_relief");
}

pub(super) fn maneuver<'a>(
    t: &Turn<'_, 'a>,
    tasks: &mut Activity,
    out: &mut Plan<'a>,
    active_ships: &BTreeSet<Actor>,
    island: bool,
    cut_off: bool,
    visited: &BTreeSet<(i32, i32)>,
) {
    if !t.policy.knobs.on("amphibious") {
        return;
    }
    relieve(t, tasks, out, active_ships);
    let w = t.w;
    let mut water_frontiers: Option<Vec<Cell>> = None;
    let mut scout_idx = 0usize;
    let mut patrol_sent = false;
    for (&id, &u) in &t.ids.units {
        if !FLEET.contains(&u.code)
            || active_ships.contains(&id)
            || super::busy(id, u, tasks, out)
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
                let bonus = if e.stats.naval {
                    -10
                } else if t.policy.maritime() && launcher && e.stats.building {
                    -8
                } else {
                    0
                };
                d + bonus
            });

        if let Some(e) = target {
            // The Boomer's long-range launcher engages the shore. Against
            // a ship, close to the weapon selected by the naval matchup.
            let torpedo = u.code == "BSUB" && (e.stats.naval || e.object.category == "naval");
            let range = if launcher && !torpedo {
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
                if t.policy.maritime()
                    && launcher
                    && let Some(a) = w
                        .actions(u)
                        .find(|a| text(a, "kind") == "attack" && text(a, "target") == e.object.id)
                {
                    tasks.occupied.insert(id);
                    tasks.events.push("naval_bombard");
                    out.push((175, Intent::Offered(a)));
                }
                continue;
            }
            // Keep a legal shot at close quarters. Beyond range do not
            // chase a launcher through a superior anti-submarine screen.
            if t.policy.maritime()
                && t.policy.knobs.on("pack-muster")
                && matches!(u.code, "SUB" | "BSUB")
                && e.stats.naval
                && w.count(&["SUB", "BSUB"]) == 1
                && super::pack::outmatched(t, u, e.center())
            {
                if u.can("stop")
                    && u.destination()
                        .is_some_and(|p| p.d(e.center()) < u.pos.d(e.center()))
                {
                    out.push((172, Intent::Stance(u, "stop")));
                }
                tasks.occupied.insert(id);
                tasks.events.push("naval_hold");
                continue;
            }
            if let Some(dest) = water_step_toward(t, u.pos, e.center()) {
                tasks.occupied.insert(id);
                tasks.events.push("naval_advance");
                out.push((172, Intent::Route(u, dest, u.can("attack_march"))));
            }
            continue;
        }

        if island || cut_off {
            let maritime = t.policy.maritime();
            if !maritime && (patrol_sent || super::pad(t, u).is_some()) {
                continue;
            }
            let enemy_base = t
                .intel
                .targets
                .iter()
                .filter(|e| maritime && e.enemy && !e.stats.air)
                .map(|e| e.center())
                .min_by_key(|&p| u.pos.d(p));
            let atlas_goal = t
                .map
                .atlas
                .starts
                .iter()
                .copied()
                .filter(|&p| p.d(w.home) > 100 && !t.map.visible(p))
                .min_by_key(|&p| u.pos.d(p))
                .or(t.map.atlas.opposite);
            let min_d2 = if enemy_base.is_some() { 81 } else { 4 };
            let scout_goal = enemy_base.or(atlas_goal).or_else(|| {
                if !maritime {
                    return None;
                }
                let pts = water_frontiers
                    .get_or_insert_with(|| explored_water_frontiers(t, u.pos, visited));
                if pts.is_empty() {
                    None
                } else {
                    let chosen = if u.pos.d(w.home) <= 900 {
                        pts[(scout_idx + (id.0 as usize)) % pts.len()]
                    } else {
                        pts.iter()
                            .copied()
                            .min_by_key(|&p| (u.pos.d(p), -p.d(w.home), p.0, p.1))
                            .unwrap_or(pts[0])
                    };
                    scout_idx += 1;
                    Some(chosen)
                }
            });
            if let Some(goal) = scout_goal
                && (!maritime || u.pos.d(goal) > min_d2)
                && let Some(dest) = water_step_toward(t, u.pos, goal)
            {
                tasks.occupied.insert(id);
                patrol_sent = true;
                tasks.events.push("naval_patrol");
                out.push((165, Intent::Route(u, dest, u.can("attack_march"))));
            }
        }
    }
}
