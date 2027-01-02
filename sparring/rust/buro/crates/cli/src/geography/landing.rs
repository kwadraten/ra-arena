//! A build ring can route around an ore patch instead of requiring four
//! fixed cardinal refinery anchors. Require a free dock side and a full
//! foundation. Only the next observed deploy/place action grants admission.
use super::*;
use crate::{combat::Turn, construction::origin};
use std::collections::BTreeSet;

fn footprint(at: Cell, (x, y): (i32, i32)) -> impl Iterator<Item = Cell> {
    (0..x).flat_map(move |dx| (0..y).map(move |dy| Cell(at.0 + dx, at.1 + dy)))
}

impl Geography {
    pub(crate) fn expansion_site(
        &self,
        t: &Turn,
        deposit: Cell,
        source: Cell,
        shape: (i32, i32),
        refine: &str,
    ) -> Option<Cell> {
        self.find_district(t, deposit, source, shape, refine, false)
    }

    /// A sole yard cannot pack on the strength of a remembered land type.
    /// Require both prospective foundations to be surveyed on this turn
    /// when organizer terrain is unavailable. The route may use explored land.
    pub(crate) fn relocation_site(
        &self,
        t: &Turn,
        deposit: Cell,
        source: Cell,
        shape: (i32, i32),
        refine: &str,
    ) -> Option<Cell> {
        self.find_district(t, deposit, source, shape, refine, !self.has_terrain())
    }

    fn find_district(
        &self,
        t: &Turn,
        deposit: Cell,
        source: Cell,
        shape: (i32, i32),
        refine: &str,
        live: bool,
    ) -> Option<Cell> {
        let item = t.book.get(refine, "building", 0, None);
        let refinery = if item.footprint == (1, 1) {
            (4, 3)
        } else {
            item.footprint
        };
        if ![shape.0, shape.1, refinery.0, refinery.1]
            .iter()
            .all(|n| (2..=8).contains(n))
            || item.adjacent < 0
        {
            return None;
        }
        let mut blocked = BTreeSet::new();
        for &o in
            t.w.bases
                .iter()
                .chain(t.w.targets.values())
                .filter(|&&o| crate::strategic::building(o))
                .take(512)
        {
            let (x, y) = t.book.profile(o).footprint;
            blocked.extend(footprint(o.pos, (x.clamp(1, 12), y.clamp(1, 12))));
        }
        for c in
            t.w.terrain
                .iter()
                .filter(|c| !c.object.is_empty() || !c.overlay.is_empty())
                .take(4096)
        {
            if let Some(pt) = Cell::sample(c) {
                blocked.insert(pt);
            }
        }
        let level = |p| {
            if live {
                self.foundation_level(p)
            } else {
                self.elevation(p)
            }
        };
        let fits = |at: Cell, size| {
            let Some(z) = level(at) else {
                return false;
            };
            footprint(at, size).all(|p| {
                self.atlas.inside(p)
                    && !blocked.contains(&p)
                    && self.surface(p).is_some_and(|(mask, h, land)| {
                        if live {
                            return land.is_some_and(|k| k != 5 && t.book.buildable_land(k))
                                && level(p) == Some(z)
                                && self.foundation_flags(p).is_some()
                                && idx(p).is_some_and(|i| !self.unfit(i));
                        }
                        if z != h || land == Some(5) || mask & (4 | 8 | 16 | 32) != 0 {
                            return false;
                        }
                        if mask == 0 {
                            land.is_some_and(|k| t.book.buildable_land(k))
                        } else if mask & 2 == 2 {
                            land.is_none_or(|k| t.book.buildable_land(k))
                        } else {
                            // A static deposit is impassable for construction until
                            // the seat sees its footprint change to buildable ground.
                            self.visible(p)
                                && mask & 1 != 0
                                && land.is_some_and(|k| t.book.buildable_land(k))
                        }
                    })
            })
        };
        let mut sites = (-13..=13)
            .flat_map(|x| (-13..=13).map(move |y| Cell(deposit.0 + x, deposit.1 + y)))
            .filter(|&p| {
                (16..=180).contains(&p.d(deposit))
                    && self.walk(p)
                    && idx(p).is_some_and(|i| self.dist[i] != u16::MAX)
            })
            .collect::<Vec<_>>();
        sites.sort_by_key(|p| {
            (
                p.d(source).isqrt() * 3 + p.d(deposit).isqrt() * 4,
                p.d(source),
                *p,
            )
        });
        let mut best = None;
        let mut tested = 0;
        for pos in sites {
            let start = origin(pos, shape);
            if !fits(start, shape) || t.intel.knowledge.avoid(source, pos) {
                continue;
            }
            let (x, y) = shape;
            let (width, height) = refinery;
            // Compute once per viable yard, not per refinery offset. Leave
            // room for a second building after reserving the dock side.
            let room = std::cell::OnceCell::new();
            for gap in 0..=item.adjacent.min(2) {
                let (u, v) = (start.0, start.1);
                let rx = (deposit.0 - 3).clamp(u - width + 1, u + x - 1);
                let ry = (deposit.1 - 1).clamp(v - height + 1, v + y - 1);
                for offset in [0, -2, 2, -1, 1] {
                    let ax = (rx + offset).clamp(u - width + 1, u + x - 1);
                    let ay = (ry + offset).clamp(v - height + 1, v + y - 1);
                    for at in [
                        Cell(ax, v - height - gap),
                        Cell(ax, v + y + gap),
                        Cell(u - width - gap, ay),
                        Cell(u + x + gap, ay),
                    ] {
                        let gate = Cell(at.0 + 3, at.1 + 1);
                        if gate.d(deposit) > 100 || live && level(at) != level(start) {
                            continue;
                        }
                        tested += 1;
                        if tested > 1024 {
                            return best.map(|(_, q)| q);
                        }
                        let yard = |p: Cell| (u..u + x).contains(&p.0) && (v..v + y).contains(&p.1);
                        let clear = [
                            Cell(at.0 + width, at.1),
                            Cell(at.0 + width, at.1 + 1),
                            Cell(at.0 + width, at.1 + 2),
                        ]
                        .iter()
                        .any(|&q| {
                            self.walk(q)
                                && !blocked.contains(&q)
                                && !yard(q)
                                && (!live || level(q) == level(start))
                        });
                        if !clear || !fits(at, refinery) {
                            continue;
                        }
                        let slots = room.get_or_init(|| {
                            self.growth_slots(start, shape, |p| blocked.contains(&p))
                        });
                        let score = gate.d(deposit) * 2
                            + (3 - *slots).max(0) * 12
                            + source.d(pos).isqrt() * 4
                            + gap * 2
                            + 100
                                * i32::from(
                                    t.w.units.iter().any(|b| b.pos != source && yard(b.pos)),
                                );
                        if best.is_none_or(|(v, _)| score < v) {
                            best = Some((score, pos));
                        }
                    }
                }
            }
        }
        best.map(|(_, p)| p)
    }
}
