//! A bounded lattice for ships and landing parties. Visibility and the
//! playable rim are common; each squad owns its assignments and routing.
use super::{Cell, Turn};
use crate::geography::WIDTH;

/// Samples stay aligned when narrowing the search to one island.
/// A step of one visits every cell in the circle, including its centre.
pub(super) fn grid(step: i32, near: Option<(Cell, i32)>) -> impl Iterator<Item = Cell> {
    let width = WIDTH as i32;
    let step = step.clamp(1, width);
    let near = near.map(|(p, r)| (p, r.clamp(0, width * 2)));
    let axis = move |coordinate: Option<i32>| {
        let (lo, hi) = match (coordinate, near) {
            (Some(at), Some((_, r))) => ((at - r).max(0), (at + r).min(width - 1)),
            _ => (0, width - 1),
        };
        (lo / step..=hi / step)
            .map(move |n| n * step + step / 2)
            .filter(move |&v| lo <= v && v <= hi)
    };
    axis(near.map(|(p, _)| p.0))
        .flat_map(move |x| axis(near.map(|(p, _)| p.1)).map(move |y| Cell(x, y)))
        .filter(move |&c| near.is_none_or(|(p, r)| p.d(c) <= r * r))
}

/// Imported terrain shows the shore but not whether a dock stands there.
pub(super) fn open(t: &Turn, p: Cell) -> bool {
    let seen = if t.map.has_terrain() {
        t.map.age(p, t.w.frame).is_some()
    } else {
        t.map.has_observed_terrain(p)
    };
    !seen && t.map.surveyable(p)
}

const SHORE: i32 = 24;

/// Uncharted cells around the far base. A ferry can enter any of them.
/// A ship has to survey the same shore from a nearby patch of water.
fn uncharted(t: &Turn, area: (Cell, i32)) -> impl Iterator<Item = Cell> {
    grid(1, Some(area)).filter(move |&p| open(t, p))
}

/// Reveal an unknown coastal cell from a neighbouring station. Each
/// party supplies its own test for which stations it can reach.
pub(super) fn edge(
    t: &Turn,
    seat: Cell,
    from: Cell,
    accepts: impl Fn(Cell) -> bool,
) -> Option<Cell> {
    edge_in(t, (seat, SHORE), seat, from, accepts)
}

/// Rank a bounded patch of shoreline by the observation it affords.
/// A detouring vessel must search near itself, even when aiming farther out.
pub(super) fn edge_in(
    t: &Turn,
    area: (Cell, i32),
    goal: Cell,
    from: Cell,
    accepts: impl Fn(Cell) -> bool,
) -> Option<Cell> {
    uncharted(t, area)
        .flat_map(|p| crate::geography::neighbors(p).map(|at| (p, at)))
        .filter(|&(_, at)| t.map.in_playfield(at) && accepts(at))
        .min_by_key(|&(p, at)| (p.d(goal), at.d(from), at))
        .map(|(_, at)| at)
}

/// Seeing one cell at a base need not reveal the yard behind it.
/// A declined route leaves the same cell eligible; a sighting advances it.
pub(super) fn nearby(t: &Turn, seat: Cell) -> Option<Cell> {
    if open(t, seat) {
        return Some(seat);
    }
    uncharted(t, (seat, SHORE)).min_by_key(|&p| (p.d(seat), p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_keeps_grid_alignment_and_never_wraps_at_the_map_edges() {
        for (seat, r, expected) in [
            (Cell(0, 0), 1, vec![Cell(0, 0), Cell(0, 1), Cell(1, 0)]),
            (Cell(55, 43), 0, vec![Cell(55, 43)]),
            (
                Cell(511, 511),
                1,
                vec![Cell(510, 511), Cell(511, 510), Cell(511, 511)],
            ),
        ] {
            assert_eq!(
                grid(1, Some((seat, r))).collect::<Vec<_>>(),
                expected,
                "{seat:?}"
            );
        }
        for step in [1, 3, 4, 8] {
            let centre = Cell(100, 80);
            let wide = grid(step, None).filter(|p| centre.d(*p) <= 225);
            assert!(grid(step, Some((centre, 15))).eq(wide), "step {step}");
        }
    }
}
