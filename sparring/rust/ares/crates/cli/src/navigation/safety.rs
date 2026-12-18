//! Short-lived evidence of fighting on the actual ground, independent
//! from the commander’s much coarser region threat and route graph.
use super::*;
use std::collections::BTreeMap;
pub(super) fn extended(t: &Turn) -> bool {
    t.policy.knobs.on("safe-return") && t.policy.knobs.on("exit-corridor")
}

#[derive(Default)]
pub(super) struct History {
    last: Vec<u32>,
    structures: BTreeMap<(Cell, bool), (String, i32)>,
    sample: Option<u32>,
}

impl History {
    pub(super) fn mark(&mut self, p: Cell, now: u32, radius: i32) {
        if self.last.is_empty() {
            self.last.resize(N, 0);
        }
        // Expiry timestamps keep the outer band alive during the opening,
        // even if the distance adjustment exceeds the age of the game.
        let stamp = now.saturating_add(641);
        for y in -radius..=radius {
            for x in -radius..=radius {
                let d = x * x + y * y;
                if d > radius * radius {
                    continue;
                }
                if let Some(i) = index(shift(p, (x, y))) {
                    self.last[i] = self.last[i].max(stamp.saturating_sub((d * 5) as u32));
                }
            }
        }
    }
    pub(super) fn observe(&mut self, t: &Turn, reset: bool) {
        if reset {
            self.last.clear();
            self.structures.clear();
            self.sample = None;
        }
        if !t.policy.knobs.on("safe-return") {
            return;
        }
        let now = t.w.frame;
        if extended(t) {
            let recent = self.sample.is_some_and(|at| now > at && now - at <= 48);
            let mut seen = BTreeMap::new();
            let structures = t.w.bases.iter().map(|o| (*o, false)).chain(
                t.intel
                    .targets
                    .iter()
                    .filter(|v| v.enemy && crate::strategic::building(v.object))
                    .map(|v| (v.object, true)),
            );
            for (o, enemy) in structures.take(256) {
                let Some(hp) = o.hp else {
                    continue;
                };
                let key = (o.pos, enemy);
                if recent
                    && self
                        .structures
                        .get(&key)
                        .is_some_and(|(code, old)| o.code == code && hp < *old)
                {
                    let size = t.book.profile(o).footprint;
                    let center = Cell(
                        o.pos.0 + (size.0 - 1).max(0) / 2,
                        o.pos.1 + (size.1 - 1).max(0) / 2,
                    );
                    self.mark(center, now, 4);
                }
                seen.insert(key, (o.code.to_owned(), hp));
            }
            self.structures = seen;
            self.sample = Some(now);
        }
        if t.ids.elapsed > 0 && t.ids.elapsed <= 48 {
            for (&actor, &(p, health, _)) in t.ids.previous.iter().take(512) {
                let Some(u) = t.ids.get(actor) else {
                    continue;
                };
                if health.zip(u.hp).is_some_and(|(old, new)| new < old) && !t.book.profile(u).air {
                    self.mark(p, now, 4);
                    self.mark(u.pos, now, 4);
                }
            }
        }
        // Only current projectiles from this seat. A visible projectile need
        // not be hostile, but it is evidence of a recently active approach.
        for &p in t.intel.projectiles.iter().take(96) {
            self.mark(p, now, 3);
        }
    }
    pub(super) fn cost(&self, i: usize, now: u32) -> u32 {
        let Some(&x) = self.last.get(i) else {
            return 0;
        };
        if x == 0 {
            return 0;
        }
        match 641u32.saturating_sub(x.saturating_sub(now)) {
            0..=96 => 42,
            97..=240 => 28,
            241..=416 => 16,
            417..=640 => 6,
            _ => 0,
        }
    }
}

impl Navigation {
    /// A last known fixed defense keeps its firing lane in fog. Contact
    /// memory already ages it out or clears the anchor on observed absence.
    /// Never turn this inference into collision geometry or an attack alias.
    pub(super) fn ground_defenses(&mut self, t: &Turn) {
        let live = t
            .intel
            .targets
            .iter()
            .filter(|x| x.enemy && x.stats.building)
            .map(|x| (x.center(), x.stats, 100));
        let stale = t
            .intel
            .knowledge
            .contacts
            .iter()
            .filter(|c| c.fixed && (25..100).contains(&c.quality))
            .map(|c| (c.cell, t.book.get(&c.code, &c.category, 0, None), c.quality));
        let guards = live.chain(stale).filter_map(|(at, s, confidence)| {
            let reach = [s.primary, s.secondary]
                .into_iter()
                .filter(|v| v.ground && v.range > 0 && (v.base > 0 || s.control_slots > 0))
                .map(|v| v.range)
                .max()?;
            let center = Cell(
                at.0 + (s.footprint.0 - 1).max(0) / 2,
                at.1 + (s.footprint.1 - 1).max(0) / 2,
            );
            let radius = ((reach + SCALE - 1) / SCALE).clamp(1, 18);
            Some((center, radius, confidence))
        });
        for (center, r, confidence) in guards.take(48) {
            // Subcell rounding and a 16-frame cadence can carry an actor
            // beyond the last planned tile. Penalize this band on both A*
            // and the exhausted-budget fallback, but allow the only exit.
            let edge = r + 2;
            for y in -edge..=edge {
                for x in -edge..=edge {
                    let d = x * x + y * y;
                    if d > edge * edge {
                        continue;
                    }
                    let cost = if d <= r * r {
                        58
                    } else if d <= (r + 1) * (r + 1) {
                        30
                    } else {
                        9
                    };
                    if let Some(tile) = self.mark(shift(center, (x, y))) {
                        tile.post = tile.post.saturating_add((cost * confidence / 100) as u8);
                    }
                }
            }
        }
    }
    pub(super) fn fringe(&mut self, center: Cell, reach: i32, speed: i32) {
        let span = ((reach + SCALE - 1) / SCALE).clamp(1, 18);
        let pad = 1 + (speed.clamp(0, 64) * 16 / SCALE).min(2);
        let outer = span + pad;
        for y in -outer..=outer {
            for x in -outer..=outer {
                let d = x * x + y * y;
                if d > outer * outer {
                    continue;
                }
                let extra = if d <= span * span { 12 } else { 6 };
                if let Some(tile) = self.mark(shift(center, (x, y))) {
                    tile.fringe = tile.fringe.saturating_add(extra);
                }
            }
        }
    }
    /// A retreat still gets a bounded safe next step if the shared A* budget
    /// was spent on earlier actors. Never treat a blocked corner as a shortcut.
    #[cfg(test)]
    pub fn exit_step(&self, t: &Turn, u: Object, to: Cell) -> Option<Cell> {
        if self.frame != Some(t.w.frame) {
            return None;
        }
        let m = Mode::of(u, t.book.profile(u));
        let cost = |p: Cell| {
            let i = index(p)?;
            let heat = if m == Mode::Air {
                0
            } else {
                self.history.cost(i, t.w.frame)
            };
            let live = if m == Mode::Air {
                self.cells[i].sky
            } else {
                self.cells[i].ground
            };
            let margin = if m != Mode::Air && extended(t) {
                u32::from(self.cells[i].fringe) + u32::from(self.cells[i].post)
            } else {
                0
            };
            Some(heat + u32::from(live) * 5 + margin + u32::from(self.cells[i].crowd.min(4)) * 3)
        };
        let start = octile(u.pos, to);
        let current = cost(u.pos)?;
        DIRS.iter()
            .copied()
            .filter_map(|(x, y)| {
                let mut p = u.pos;
                let mut best = None;
                let mut peak = 0;
                for n in 1..=4 {
                    let q = shift(p, (x, y));
                    if !matches!(self.step(t.map, p, q, m), Pass::Open(_)) {
                        break;
                    }
                    if x != 0
                        && y != 0
                        && m != Mode::Air
                        && [(x, 0), (0, y)]
                            .into_iter()
                            .any(|v| !matches!(self.step(t.map, p, shift(p, v), m), Pass::Open(_)))
                    {
                        break;
                    }
                    peak = peak.max(cost(q)?);
                    if peak > current + 18 || t.intel.knowledge.avoid(u.pos, q) {
                        break;
                    }
                    let dist = octile(q, to);
                    let val = dist + cost(q)? * 3 + peak + n * 2;
                    if (dist < start || cost(q)? + 12 < current)
                        && best.is_none_or(|(v, _)| val < v)
                    {
                        best = Some((val, q));
                    }
                    if q == to {
                        break;
                    }
                    p = q;
                }
                best
            })
            .min()
            .map(|(_, q)| q)
    }
}
