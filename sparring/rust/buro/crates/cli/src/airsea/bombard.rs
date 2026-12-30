//! Shared approach and fire control for missile ships and their escorts.
//! Orders are proposals only. Retain aim only while confirmed by the unit.
mod channel;
mod salvo;
use super::{
    blow::{Blow, blow},
    water,
};
use crate::{
    combat::Turn,
    execute::{Intent, Plan},
    geography::Geography,
    memory::Contact,
    rules::Slot,
    strategic::Target,
    world::{Cell, Object},
};
pub(super) use channel::torpedo;
pub(super) use salvo::Salvo;

/// A stand-off point on the line from the target to the fleet.
pub(super) fn stand(from: Cell, goal: Cell, range: i32) -> Cell {
    let distance = from.d(goal).isqrt().max(1);
    Cell(
        goal.0 + (from.0 - goal.0) * range / distance,
        goal.1 + (from.1 - goal.1) * range / distance,
    )
}

/// The native pathfinder crosses unseen water. Keep the destination off known
/// land and let the next observation refine the edge of the shore.
fn sea(map: &Geography, from: Cell, point: Cell) -> Cell {
    let open = |p: Cell| {
        map.surveyable(p) && (water(map, p) || map.surface(p).is_some_and(|(_, _, k)| k.is_none()))
    };
    if open(point) {
        return point;
    }
    (-14..=14)
        .flat_map(|x| (-14..=14).map(move |y| Cell(point.0 + x, point.1 + y)))
        .filter(|&p| open(p))
        .min_by_key(|&p| (p.d(point), p))
        .unwrap_or(from)
}

pub(super) fn attack<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    e: &Target<'a>,
    out: &mut Plan<'a>,
) -> bool {
    if u.pursues(e.object.id) {
        return true;
    }
    match blow(t, u, e) {
        Some(Blow::Give(i)) => out.push((218, i)),
        Some(Blow::Hold) => {}
        None => return false,
    }
    true
}

/// Engage a sighted building by its current alias. The offered entity
/// may be in range at its near edge while a shot aimed at the centre is
/// still too long. A coordinate shot always checks its own exact cell.
pub(super) fn strike<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    e: &Target<'a>,
    gun: Slot,
    out: &mut Plan<'a>,
) -> bool {
    let anchor = e.center();
    (u.raw["targetInRange"] == true && u.pursues(e.object.id)
        || in_range(u, anchor, gun)
        || in_range(u, super::fuse::middle(anchor, &e.stats), gun))
        && attack(t, u, e, out)
}

/// Both endpoints of a missile launcher's envelope are legal. Keep range in
/// the weapon's fixed-point units so a diagonal isn't rounded into range.
pub(super) fn in_range(u: Object, at: Cell, gun: Slot) -> bool {
    within(u.pos, at, gun)
}

fn within(from: Cell, at: Cell, gun: Slot) -> bool {
    let d = i64::from(from.d(at)) * i64::from(buro_search::SCALE).pow(2);
    d > 0 && (i64::from(gun.min).pow(2)..=i64::from(gun.range).pow(2)).contains(&d)
}

/// Search around the target, ranking acceptable firing cells by their
/// distance to the requested station. Carriers and missile ships differ
/// on the cells they can use, but both need the same circular search.
pub(super) fn berth(
    at: Cell,
    radius: i32,
    station: Cell,
    clear: impl Fn(Cell) -> bool,
) -> Option<Cell> {
    let r = radius.clamp(0, 32);
    (-r..=r)
        .flat_map(|x| (-r..=r).map(move |y| Cell(at.0 + x, at.1 + y)))
        .filter(|&c| c.d(at) <= r * r && clear(c))
        .min_by_key(|&c| (c.d(station), c))
}

/// The preferred station on the direct approach may be on shore. Look
/// around the whole target for observed water from which the weapon works.
/// If none is known the caller still has to explore.
pub(super) fn position(t: &Turn, u: Object, at: Cell, gun: Slot, range: i32) -> Option<Cell> {
    let station = stand(u.pos, at, range);
    let clear = |p| within(p, at, gun) && t.map.in_playfield(p) && water(t.map, p);
    if clear(station) {
        return Some(station);
    }
    let r = gun.range.saturating_add(buro_search::SCALE - 1) / buro_search::SCALE;
    berth(at, r, station, clear)
}

#[test]
fn a_firing_position_needs_observed_water_inside_both_weapon_limits() {
    use crate::{
        geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
        world::World,
    };
    use serde_json::json;
    let find = |water: &[Cell]| {
        let book = compile(
            "[VehicleTypes]\n1=BOAT\n[BOAT]\nStrength=1000\nNaval=yes\nPrimary=Missile\n[Missile]\nRange=6\nMinimumRange=3\nDamage=100\nROF=100\nSpawner=yes",
        );
        let tiles = water
            .iter()
            .map(|p| json!({"x":p.0,"y":p.1,"kind":2}))
            .collect::<Vec<_>>();
        let v = json!({"frame":16,"tick":1,"rally":[5,8],"units":[{"id":"u","type":"BOAT","category":"vehicle","x":5,"y":8,"health":100}],"terrain":tiles,"buildings":[],"neutralBuildings":[],"enemies":[],"actions":[],"production":[]});
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, &book);
        let mut map = Geography::default();
        map.update(&w);
        let intel = Intel::read(&w, &book, Default::default());
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            ids: &ids,
            intel: &intel,
            policy: Default::default(),
        };
        let u = w.units[0];
        position(&t, u, Cell(20, 8), book.profile(u).primary, 5)
    };
    assert_eq!(find(&[]), None);
    assert_eq!(find(&[Cell(15, 8), Cell(16, 8)]), Some(Cell(15, 8)));
    assert_eq!(find(&[Cell(14, 8)]), Some(Cell(14, 8)));
    assert_eq!(find(&[Cell(17, 8)]), Some(Cell(17, 8)));
    assert_eq!(find(&[Cell(14, 9), Cell(18, 8)]), None);
    assert_eq!(
        find(&[Cell(14, 9), Cell(18, 8), Cell(20, 14)]),
        Some(Cell(20, 14))
    );
}

/// The caller chooses a confirmed target. Only a current ground-fire
/// capability in range permits proposing a salvo at its cell.
pub(super) fn shell<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    at: Cell,
    gun: Slot,
    out: &mut Plan<'a>,
) -> bool {
    if !u.can("fire_ground") || !t.map.in_playfield(at) || !in_range(u, at, gun) {
        return false;
    }
    out.push((219, Intent::Shell(u, at)));
    true
}

/// Stationary enemy positions recorded by the shared contact tracker.
/// These provide cells, never a target ID from an earlier observation.
pub(super) fn known<'a>(t: &'a Turn) -> impl Iterator<Item = &'a Contact> {
    t.intel.knowledge.contacts.iter().filter(|c| c.fixed)
}

/// A fresh sighting belongs to normal fire control. Revisiting a remembered
/// cell also requires a current ground-fire capability on each attacker.
pub(super) fn remembered<'a>(t: &'a Turn) -> impl Iterator<Item = &'a Contact> {
    let enabled = t.policy.knobs.on("blind-fire");
    known(t).filter(move |c| enabled && c.quality < 100 && !t.map.visible(c.cell))
}

/// A missile ship can outlive its own view of a target. After a few
/// salvos, seek a new sighting instead of firing at an empty foundation.
pub(super) fn battery_memory<'a>(t: &'a Turn) -> impl Iterator<Item = &'a Contact> {
    remembered(t).filter(|c| t.w.frame.saturating_sub(c.seen) < 1_600)
}

/// A point just outside sight can be inland. When the approach is already
/// charted, prefer the nearest observed water that still advances the ship.
/// At the edge of its sight a scout can continue into unexplored water.
pub(super) fn chart(t: &Turn, u: Object, point: Cell) -> Cell {
    let from = u.pos;
    let next = course(t.map, from, point);
    // A blind leg can end inland. If the ship has made no headway, look
    // past the beach from the edge of its own channel, not a nearby pond.
    const REACH: i32 = 8;
    if from.d(next) <= 9 || water(t.map, next) || !crate::campaign::island::fleet_scout(t) {
        return next;
    }
    if let Some(active) = u.destination()
        && (active == next || from.d(active) <= REACH * REACH && water(t.map, active))
    {
        return active;
    }
    if (1..=96).contains(&t.ids.elapsed)
        && t.ids
            .previous
            .get(&t.ids.id(u))
            .is_some_and(|&(p, ..)| p == from)
    {
        let connected = super::basin::flood(from, |p| {
            from.d(p) <= REACH * REACH && t.map.in_playfield(p) && water(t.map, p)
        });
        if let Some(side) = super::survey::edge_in(t, (from, REACH + 1), point, from, |p| {
            from.d(p) > 9 && connected.contains(&p)
        }) {
            return side;
        }
    }
    next
}

/// Prefer charted water around the final destination. If it is too far
/// beyond sight, even the first blind leg may end on an island. Its smaller
/// search radius keeps that step well ahead of the ship.
fn course(map: &Geography, from: Cell, point: Cell) -> Cell {
    if map.in_playfield(point) && water(map, point) {
        return point;
    }
    let charted = |goal: Cell, radius: i32| {
        (-radius..=radius)
            .flat_map(|x| (-radius..=radius).map(move |y| Cell(goal.0 + x, goal.1 + y)))
            .filter(|&p| map.in_playfield(p) && water(map, p))
            .min_by_key(|&p| (p.d(goal), p.d(from), p))
            .filter(|&p| from.d(p) > 3 * 3 && p.d(goal) < from.d(goal))
    };
    if let Some(to) = charted(point, 14) {
        return to;
    }
    let leg = first_leg(from, point);
    if leg != point
        && let Some(to) = charted(leg, 8)
    {
        return to;
    }
    sea(map, from, leg)
}

#[test]
fn the_chart_covers_the_next_leg_without_cutting_a_known_crossing_short() {
    use crate::world::World;
    use serde_json::json;
    let sail = |wet: &[Cell]| {
        let water: Vec<_> = wet
            .iter()
            .map(|&Cell(x, y)| json!({"x": x, "y": y, "kind":2}))
            .collect();
        let v = json!({"frame":16,"tick":1,"rally":[20,40],"units":[],"terrain":water,"buildings":[],"neutralBuildings":[],"enemies":[],"actions":[],"production":[]});
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        course(&map, Cell(20, 40), Cell(70, 40))
    };
    let leg = Cell(36, 40);
    let near = Cell(32, 44);
    let far = Cell(61, 47);
    let goal = Cell(70, 40);
    assert_eq!(sail(&[]), leg);
    assert_eq!(sail(&[Cell(23, 40)]), leg);
    assert_eq!(sail(&[near]), near);
    assert_eq!(sail(&[near, far]), far);
    assert_eq!(sail(&[near, far, goal]), goal);
}

/// A hidden destination is interpreted literally. It can be a point far
/// inland, in which case the whole route is impossible. Advance one short
/// leg through the unknown and let new sightings refine the next decision.
fn first_leg(from: Cell, point: Cell) -> Cell {
    if from.d(point) > 20 * 20 {
        stand(point, from, 16)
    } else {
        point
    }
}

#[cfg(test)]
#[test]
fn an_uncharted_crossing_keeps_the_short_approach_and_limits_long_jumps() {
    let from = Cell(40, 40);
    for (goal, expected) in [
        (from, from),
        (Cell(60, 40), Cell(60, 40)),
        (Cell(61, 40), Cell(56, 40)),
        (Cell(40, 3), Cell(40, 24)),
        (Cell(64, 58), Cell(52, 49)),
    ] {
        assert_eq!(
            first_leg(from, goal),
            expected,
            "from={from:?}, goal={goal:?}"
        );
    }
}

#[cfg(test)]
#[test]
fn a_hidden_sea_route_respects_the_announced_rim_and_can_resume() {
    let mut map = Geography::default();
    let port = Cell(40, 40);
    let edge = Cell(30, 30);
    assert_eq!(sea(&map, port, edge), edge, "no rim known");
    map.atlas.rim = Some((64, 64));
    // The hidden margin requires x+y > 68 near this corner.
    assert_eq!(sea(&map, port, edge), Cell(34, 35));
    assert_eq!(sea(&map, port, Cell(8, 8)), port, "no legal probe nearby");
    assert_eq!(sea(&map, port, Cell(41, 41)), Cell(41, 41), "back inside");
}

#[test]
fn a_still_ship_can_follow_visible_water_past_an_uncharted_headland() {
    use crate::{
        campaign::Opening,
        geography::Geography,
        options::{MatchMode, Policy},
        rules::Book,
        strategic::Intel,
        tracking::Registry,
        world::World,
    };
    use serde_json::json;
    let here = Cell(20, 20);
    let far = Cell(10, 20);
    let port = Cell(20, 24);
    let sail = |last: Option<Cell>, moving: Option<Cell>, open: bool, link: bool| {
        let book = Book::default();
        let destination = moving.unwrap_or(far);
        // There is water behind the headland, but the ship cannot reach
        // the isolated pool at (19,15). Its own channel leads south.
        let mut tiles = vec![
            json!({"x":19,"y":20,"kind":0}),
            json!({"x":19,"y":15,"kind":2}),
        ];
        for y in 20..=24 {
            if y != 22 || link {
                tiles.push(json!({"x":20,"y":y,"kind":2}));
            }
        }
        if open {
            tiles.push(json!({"x":10,"y":20,"kind":2}));
        }
        let mut v = json!({"tick":8,"frame":128,"rally":[20,20],"units":[{
            "id":"u","type":"SUB","x":20,"y":20,"health":100,"category":"vehicle",
            "mission":"Move","moving":moving.is_some(),"destinationX":destination.0,"destinationY":destination.1}],
            "buildings":[],"neutralBuildings":[],"enemies":[],"actions":[],"terrain":tiles,"production":[]});
        let mut registry = Registry::default();
        if let Some(p) = last {
            let mut prev = v.clone();
            prev["tick"] = 7.into();
            prev["frame"] = 112.into();
            prev["units"][0]["x"] = p.0.into();
            prev["units"][0]["y"] = p.1.into();
            registry.advance(&World::read(&prev).unwrap(), &book);
        }
        v["units"][0]["id"] = "today".into();
        let w = World::read(&v).unwrap();
        let ids = registry.advance(&w, &book);
        let mut map = Geography::default();
        map.update(&w);
        let policy = Policy {
            mode: MatchMode::NavalWar,
            ..Default::default()
        };
        let mut intel = Intel::read(&w, &book, policy);
        intel.directive.opening = Opening::Island;
        let t = Turn {
            w: &w,
            map: &map,
            ids: &ids,
            intel: &intel,
            book: &book,
            policy,
        };
        chart(&t, w.units[0], far)
    };
    assert_eq!(sail(None, None, false, true), far, "new contact");
    assert_eq!(sail(Some(here), None, false, true), port);
    assert_eq!(sail(Some(here), None, false, false), far, "no passage");
    assert_eq!(
        sail(Some(here), Some(far), false, true),
        far,
        "already sailing"
    );
    assert_eq!(
        sail(Some(here), Some(port), false, true),
        port,
        "stay on the detour"
    );
    assert_eq!(
        sail(Some(here), Some(port), true, true),
        far,
        "newly charted"
    );
}
