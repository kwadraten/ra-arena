//! A torpedo fired into a headland never reaches the boat on the
//! other side. Find a firing position in the water around the point.
use super::*;

/// Visit the cells between two centres in order. Compare the next
/// crossing of a vertical grid line to the next horizontal one in
/// integer half-cells. At a corner both coordinates change together.
fn clear(from: Cell, to: Cell, pass: impl Fn(Cell) -> bool) -> bool {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let (mut x, mut y) = (0, 0);
    while x < dx.abs() || y < dy.abs() {
        let east = (2 * x + 1) * dy.abs();
        let south = (2 * y + 1) * dx.abs();
        x += i32::from(east <= south);
        y += i32::from(south <= east);
        let p = Cell(from.0 + x * dx.signum(), from.1 + y * dy.signum());
        if p != to && !pass(p) {
            return false;
        }
    }
    true
}

fn aim(t: &Turn, u: Object, at: Cell) -> Option<Cell> {
    let gun = t.book.profile(u).primary;
    let wet = |p| water(t.map, p);
    if !u.can("march")
        || !in_range(u, at, gun)
        || !wet(at)
        || clear(u.pos, at, |p| !t.map.has_observed_terrain(p) || wet(p))
    {
        return None;
    }
    station(t, u, at, gun, |_| true)
}

/// A stalled line of fire needs a different bearing. Stay at least
/// as far from the target and move at most two cells along either axis.
pub(super) fn flank(t: &Turn, u: Object, at: Cell) -> Option<Cell> {
    let gun = t.book.profile(u).primary;
    if !u.can("march")
        || !t.w.view["exploredTerrain"].is_array()
        || !in_range(u, at, gun)
        || !water(t.map, at)
    {
        return None;
    }
    let d = u.pos.d(at);
    station(t, u, at, gun, |p| {
        let cross = (u.pos.0 - at.0) * (p.1 - at.1) - (u.pos.1 - at.1) * (p.0 - at.0);
        p.d(u.pos) <= 5
            && p.d(at) >= d
            && cross.abs() >= d.isqrt()
            && t.map.in_playfield(p)
            && !t.w.targets.values().any(|o| o.pos == p)
    })
}

// Both reasons to break aim require the same wet move and wet shot.
fn station(t: &Turn, u: Object, at: Cell, gun: Slot, allow: impl Fn(Cell) -> bool) -> Option<Cell> {
    let wet = |p| water(t.map, p);
    let r = (gun.range / buro_search::SCALE).min(10);
    berth(at, r, u.pos, |p| {
        p != u.pos
            && p.d(u.pos) <= r * r
            && within(p, at, gun)
            && allow(p)
            && wet(p)
            && clear(u.pos, p, wet)
            && clear(p, at, wet)
            && !t.w.units.iter().any(|other| other.pos == p)
    })
}

pub(in crate::airsea) fn torpedo<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    e: &Target<'a>,
    out: &mut Plan<'a>,
) -> bool {
    if t.policy.knobs.on("torpedo-angles")
        && !e.stats.building
        && let Some(p) = aim(t, u, e.center())
    {
        if !u.moving_to(p) {
            out.push((218, Intent::Route(u, p, false)));
        }
        return true;
    }
    if attack(t, u, e, out) {
        return true;
    }
    // The group cannot engage its preferred ship this step. A submarine
    // already beside a landing may still have a direct shot. Never divert
    // the group, turn a blind corner or chase a transport for that shot.
    if !t.policy.knobs.on("beach-watch") {
        return false;
    }
    let gun = t.book.profile(u).primary;
    t.w.actions(u)
        .filter(|a| a["kind"] == "attack")
        .filter_map(|a| t.intel.by_id(crate::world::text(a, "target")))
        .filter(|e| crate::airsea::beach::near_ferry(t, e))
        .filter(|e| {
            let p = e.center();
            in_range(u, p, gun) && water(t.map, p) && clear(u.pos, p, |c| water(t.map, c))
        })
        .min_by_key(|e| (e.center().d(u.pos), e.center(), e.object.id))
        .is_some_and(|e| attack(t, u, &e, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_round_a_point_works_both_ways() {
        let a = Cell(8, 10);
        let b = Cell(4, 9);
        let c = Cell(5, 10);
        let wet = |p: Cell| p.1 >= 10 || p.0 <= 4;
        for (start, end, ok) in [
            (a, b, false),
            (a, c, true),
            (c, b, true),
            (a, Cell(8, 8), false),
        ] {
            assert_eq!(clear(start, end, wet), ok, "{start:?} to {end:?}");
            assert_eq!(clear(end, start, wet), ok, "{end:?} to {start:?}");
        }
    }
}
