//! Reuse the bends of the actual search. Do not move the destination
//! across a blocked corner or queue a blind advance through contact.
use super::*;

const LOOKAHEAD: i32 = 24;

impl Navigation {
    /// Compress staircase bends only where the complete shortcut is safe.
    /// A long clear straight is left to the engine as one continuous march.
    pub(crate) fn convoy_line(&self, t: &Turn, u: Object) -> Vec<Cell> {
        if !matches!(self.last, RouteStatus::Found | RouteStatus::Partial) {
            return vec![];
        }
        let mut from = u.pos;
        let mut points = Vec::new();
        let mut bends = self.bends.as_slice();
        while !bends.is_empty() && points.len() < crate::execute::paths::LIMIT {
            if let Some(i) = bends
                .iter()
                .take(16)
                .rposition(|&q| q != from && self.clear_leg(t, u, from, q))
            {
                from = bends[i];
                bends = &bends[i + 1..];
            } else {
                let dx = bends[0].0 - from.0;
                let dy = bends[0].1 - from.1;
                if dx.abs().max(dy.abs()) <= LOOKAHEAD {
                    break;
                }
                let q = shift(from, (dx.signum() * LOOKAHEAD, dy.signum() * LOOKAHEAD));
                if !self.clear_leg(t, u, from, q) {
                    break;
                }
                from = q;
            }
            points.push(from);
        }
        points
    }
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

    pub(crate) fn itinerary(&self, t: &Turn, u: Object) -> Vec<Cell> {
        if !matches!(self.last, RouteStatus::Found | RouteStatus::Partial) {
            return vec![];
        }
        let mut route = vec![];
        let mut remaining = LOOKAHEAD;
        let mut from = u.pos;
        for &bend in self.bends.iter().take(crate::execute::paths::LIMIT) {
            let (dx, dy) = (bend.0 - from.0, bend.1 - from.1);
            let length = dx.abs().max(dy.abs()).min(remaining);
            let target = shift(from, (dx.signum() * length, dy.signum() * length));
            if length == 0
                || !self.clear_leg(t, u, from, target)
                || t.intel.knowledge.avoid(u.pos, target)
            {
                break;
            }
            route.push(target);
            from = target;
            remaining -= length;
        }
        route
    }
}
