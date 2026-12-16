//! Short, current-view steps for a file change. Exclude blocked intermediate
//! cells as well as destinations. A generated route still needs a march right.
use super::*;
use ares_search::Point;

fn cell(p: Point) -> Cell {
    Cell(p.0 / SCALE, p.1 / SCALE)
}
pub(in crate::combat) fn clear(t: &Turn, from: Cell, to: Cell) -> bool {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let n = dx.abs().max(dy.abs());
    if n == 0 || n > 4 {
        return false;
    }
    let coordinate = |d: i32, i: i32| d.signum() * ((d.abs() * i + n / 2) / n);
    let mut last = from;
    for i in 1..=n {
        let z = Cell(from.0 + coordinate(dx, i), from.1 + coordinate(dy, i));
        if !t.map.can_cross(last, z)
            || t.w.units.iter().any(|u| u.pos == z)
            || t.w.targets.values().any(|u| u.pos == z)
            || t.w.bases.iter().chain(t.w.targets.values()).any(|&o| {
                if o.category != "building" {
                    return false;
                }
                let (w, h) = t.book.profile(o).footprint;
                (0..w).contains(&(z.0 - o.pos.0)) && (0..h).contains(&(z.1 - o.pos.1))
            })
        {
            return false;
        }
        last = z;
    }
    true
}
pub(in crate::combat) fn rank_steps<'a>(
    turn: &Turn<'_, 'a>,
    f: &Fighter<'a>,
    moves: &mut Bindings<'a>,
) {
    let from = f.u.pos;
    let front = f.targets[0].t.center();
    let s = f.stats;
    if s.primary.effect == Effect::Control && turn.policy.knobs.on("mind") {
        moves.retain(|(a, _)| {
            matches!(*a,Act::Move(p) if from.d(front)<=cell(p).d(front)
            && clear(turn,from,cell(p)))
        });
        return;
    }
    if !turn.policy.knobs.on("planning")
        || turn.policy.budget.algorithm != Algorithm::Asymmetric
        || s.air
        || s.naval
        || s.speed <= 0
        || !f.u.can("march")
        || !turn.w.view["exploredTerrain"].is_array()
    {
        return;
    }
    // A distant rally point is not an immediate screen. Keep unrelated move
    // options out of the short-horizon rotation menu.
    if front.d(from) > 225 {
        return;
    }
    moves.retain(|(a, _)| matches!(*a,Act::Move(p) if clear(turn,from,cell(p))));
    for n in [1, 2, 3] {
        for (x, y) in [
            (1, 0),
            (0, 1),
            (-1, 0),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ] {
            let q = Cell(from.0 + x * n, from.1 + y * n);
            let act = Act::Move(point(q));
            if from.d(q) <= 10 && !moves.iter().any(|(a, _)| *a == act) && clear(turn, from, q) {
                moves.push((act, Intent::Route(f.u, q, false)));
            }
        }
    }
}
