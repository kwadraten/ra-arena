//! Reuse the bends of the actual search. Do not move the destination
//! across a blocked corner or queue a blind advance through contact.
use super::*;

const LOOKAHEAD: i32 = 24;

impl Navigation {
    pub(crate) fn clear_leg(&self, t: &Turn, u: Object, from: Cell, to: Cell) -> bool {
        if self.frame != Some(t.w.frame)
            || !t.map.atlas.inside(from)
            || !t.map.atlas.inside(to)
            || t.intel.knowledge.avoid(from, to)
        {
            return false;
        }
        let mode = Mode::of(u, t.book.profile(u));
        if mode == Mode::Air {
            return false;
        }
        let dx = to.0 - from.0;
        let dy = to.1 - from.1;
        let n = dx.abs().max(dy.abs());
        if n > LOOKAHEAD + 4 {
            return false;
        }
        let mut p = from;
        for i in 1..=n {
            // Recheck even a slightly displaced actor. Both sides of a
            // diagonal must still pass the same rules as search expansion.
            let part = |d: i32| d.signum() * ((d.abs() * i + n / 2) / n);
            let q = shift(from, (part(dx), part(dy)));
            let offset = (q.0 - p.0, q.1 - p.1);
            if !matches!(self.step(t.map, p, q, mode), Pass::Open(_))
                || offset.0 != 0
                    && offset.1 != 0
                    && [(offset.0, 0), (0, offset.1)]
                        .into_iter()
                        .any(|s| !matches!(self.step(t.map, p, shift(p, s), mode), Pass::Open(_)))
            {
                return false;
            }
            let Some(i) = index(q) else { return false };
            let cell = self.cells[i];
            if cell.ground > 0
                || cell.post > 0
                || cell.fringe > 0
                || self.history.cost(i, t.w.frame) > 0
            {
                return false;
            }
            p = q;
        }
        true
    }
}
