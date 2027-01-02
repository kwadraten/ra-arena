//! Seat-local known terrain. A route cost is a proxy, not an engine admission.
use crate::world::*;
use std::collections::VecDeque;
mod landing;
#[cfg(test)]
mod tests;
pub(crate) const WIDTH: usize = 512;
const UNKNOWN: u8 = 255;
/// No flags were ever sent for this cell.
const NO_SITE: u32 = u32::MAX;
/// Slopes, trees and bridges stay where they are.
const LASTING: u32 = 0xff | 1 << 10 | 1 << 16;
/// Ore, walls and houses come and go.
const OVERLAY: u32 = 1 << 11;
const HOUSE: u32 = 1 << 17;
const PASSING: u32 = OVERLAY | HOUSE;
/// The ground type takes houses.
const SOIL: u32 = 1 << 8;
/// An overlay that counts as a wall.
const BARRIER: u32 = 1 << 21;
/// Known cells on a straight line that make it a border rather than the end of
/// what somebody happened to see.
const STRAIGHT: u32 = 16;
/// The playable map is a diamond, so each of its sides lies on one value of
/// `x + y` or `x - y`. A side is found where the known ground ends on one line
/// and a unit that stood right there still saw nothing behind it.
struct Rim {
    /// Known cells for each distance from a corner, one row for each side.
    known: [Vec<u32>; 4],
    /// The least distance at which somebody looked into the dark.
    dark: [usize; 4],
    side: [usize; 4],
}
impl Default for Rim {
    fn default() -> Self {
        Self {
            known: std::array::from_fn(|_| vec![0; 2 * WIDTH]),
            dark: [usize::MAX; 4],
            side: [0; 4],
        }
    }
}
impl Rim {
    /// How far a cell lies from the four corners that no map reaches.
    fn depth(i: usize) -> [usize; 4] {
        let (x, y, n) = (i % WIDTH, i / WIDTH, WIDTH - 1);
        [x + y, 2 * n - x - y, n + x - y, n + y - x]
    }
    fn learn(&mut self, i: usize) {
        for (row, d) in self.known.iter_mut().zip(Self::depth(i)) {
            row[d] += 1;
        }
    }
    fn stare(&mut self, i: usize) {
        for (least, d) in self.dark.iter_mut().zip(Self::depth(i)) {
            *least = d.min(*least);
        }
    }
    fn settle(&mut self) {
        for k in 0..4 {
            let row = &self.known[k];
            let Some(first) = row.iter().position(|&n| n > 0) else {
                continue;
            };
            let many = row[first] + row.get(first + 1).copied().unwrap_or(0) >= STRAIGHT;
            self.side[k] = if many && self.dark[k] < first {
                first
            } else {
                0
            };
        }
    }
    fn beyond(&self, i: usize) -> bool {
        self.side.iter().zip(Self::depth(i)).any(|(&s, d)| d < s)
    }
}
fn idx(Cell(x, y): Cell) -> Option<usize> {
    ((0..512).contains(&x) && (0..512).contains(&y)).then(|| y as usize * WIDTH + x as usize)
}
fn passable(k: u8) -> bool {
    matches!(k, 0 | 1 | 5..=9)
}
/// Orthogonal neighbours, including cells beyond the rim.
pub(crate) fn neighbors(Cell(x, y): Cell) -> [Cell; 4] {
    [
        Cell(x - 1, y),
        Cell(x, y - 1),
        Cell(x + 1, y),
        Cell(x, y + 1),
    ]
}
/// Site eligibility and its measured ground level expire together. An
/// obstacle-only update can veto a foundation but cannot certify its floor.
#[derive(Clone, Copy)]
struct SiteSample {
    flags: u32,
    level: Option<i8>,
    revision: u32,
}

/// A remembered ground type can be immediately covered by the same
/// impassable obstacle at every observation. Keep the old refresh clock
/// but skip a search if every known cell ends on its previous walk bit.
#[derive(Default)]
struct FloodDelta {
    odd: std::collections::BTreeSet<usize>,
    rebuild: bool,
    frame: u32,
    rim: Option<(i32, i32)>,
    #[cfg(test)]
    searches: usize,
}
impl FloodDelta {
    fn flip(&mut self, index: usize) {
        // Sparse undo only. Never index a second copy of the map.
        const LIMIT: usize = 64;
        if self.rebuild || self.odd.remove(&index) {
            return;
        }
        if self.odd.len() < LIMIT {
            self.odd.insert(index);
        } else {
            self.rebuild = true;
        }
    }
}

pub struct Geography {
    imported: bool,
    flags: Vec<u8>,
    height: Vec<i8>,
    max_height: i8,
    pub atlas: crate::atlas::Atlas,
    land: Vec<u8>,
    visible_at: Vec<u32>,
    last_seen: Vec<u32>,
    objects: std::collections::BTreeSet<Cell>,
    site: Vec<SiteSample>,
    /// Whether they may rule out a place.
    pub surveyed: bool,
    /// Cells a unit of ours stood beside without revealing them.
    beyond: Vec<bool>,
    /// Whether those count as lying outside the map.
    pub edged: bool,
    rim: Rim,
    revision: u32,
    flood_origin: Option<(Cell, u32)>,
    delta: FloodDelta,
    dirty: bool,
    dist: Vec<u16>,
    pub front: Vec<Cell>,
    /// Ore as it was seen last. The view only lists cells in sight, so a field
    /// that nobody works at the moment would look empty.
    pub ore: std::collections::BTreeMap<Cell, i64>,
}
impl Default for Geography {
    fn default() -> Self {
        Self {
            imported: false,
            flags: vec![0; WIDTH * WIDTH],
            height: vec![0; WIDTH * WIDTH],
            max_height: 0,
            atlas: Default::default(),
            land: vec![UNKNOWN; WIDTH * WIDTH],
            visible_at: vec![0; WIDTH * WIDTH],
            last_seen: vec![0; WIDTH * WIDTH],
            objects: Default::default(),
            site: vec![
                SiteSample {
                    flags: NO_SITE,
                    level: None,
                    revision: 0
                };
                WIDTH * WIDTH
            ],
            surveyed: true,
            beyond: vec![false; WIDTH * WIDTH],
            edged: true,
            rim: Rim::default(),
            revision: 0,
            flood_origin: None,
            delta: Default::default(),
            dirty: true,
            dist: vec![u16::MAX; WIDTH * WIDTH],
            front: vec![],
            ore: Default::default(),
        }
    }
}
impl Geography {
    pub fn load_terrain(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        use std::io::Read;
        let mut bytes = vec![];
        std::fs::File::open(path)?
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err(bad("terrain input limit"));
        }
        self.import(&serde_json::from_slice(&bytes)?)
    }
    pub fn import(&mut self, v: &serde_json::Value) -> std::io::Result<()> {
        if v["schema"] != 1
            || text(v, "source") != self.atlas.map_hash
            || self.atlas.map_hash.is_empty()
            || text(v, "rules") != self.atlas.rules_hash
            || text(v, "theater").is_empty()
        {
            return Err(bad("terrain fingerprint"));
        }
        let rows = v["rows"]
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= WIDTH * WIDTH)
            .ok_or_else(|| bad("terrain rows"))?;
        let mut data = Vec::new();
        let mut last = 0;
        let mut max_height = i8::MIN;
        for r in rows {
            let [y, x, len, flags, z]: [i32; 5] = serde_json::from_value(r.clone())?;
            let i = idx(Cell(x, y)).ok_or_else(|| bad("invalid terrain start"))?;
            if i < last
                || len < 1
                || len > 512 - x
                || !(0..=127).contains(&flags)
                || !(-128..=127).contains(&z)
            {
                return Err(bad("invalid terrain run"));
            }
            last = i + len as usize;
            max_height = max_height.max(z as i8);
            data.push((i, last, flags as u8, z as i8));
        }
        for (i, j, flags, z) in data {
            self.flags[i..j].fill(flags);
            self.height[i..j].fill(z);
        }
        self.max_height = max_height;
        self.imported = true;
        self.flood_origin = None;
        Ok(())
    }
    pub fn surface(&self, p: Cell) -> Option<(u8, i8, Option<u8>)> {
        let i = idx(p)?;
        Some((
            self.flags[i],
            self.height[i],
            (self.land[i] != UNKNOWN).then_some(self.land[i]),
        ))
    }
    pub fn elevation(&self, p: Cell) -> Option<i8> {
        idx(p).map(|i| self.height[i])
    }
    pub fn max_elevation(&self) -> i8 {
        self.max_height
    }
    /// Only use organizer-supplied heights. A flat buildable tile rules
    /// out a ramp. For ambiguous imported tiles leave a one-row margin.
    pub fn in_playfield(&self, p: Cell) -> bool {
        let Some(i) = idx(p) else {
            return false;
        };
        self.atlas
            .at_height(p, self.height[i], self.imported && self.flags[i] & 2 == 0)
    }
    /// Whether a wall stands on a cell that is in sight now.
    pub fn wall(&self, p: Cell) -> bool {
        idx(p).is_some_and(|i| {
            let s = self.site[i];
            s.revision == self.revision && s.flags != NO_SITE && s.flags & BARRIER != 0
        })
    }
    fn foundation_sample(&self, i: usize) -> Option<SiteSample> {
        let s = self.site[i];
        (self.surveyed && s.revision == self.revision && s.flags != NO_SITE).then_some(s)
    }
    pub(crate) fn foundation_flags(&self, p: Cell) -> Option<u32> {
        Some(self.foundation_sample(idx(p)?)?.flags)
    }
    /// Only a current terrain sample can supply live height. An explored
    /// land type alone supplies neither a height nor placement authority.
    pub(crate) fn foundation_level(&self, p: Cell) -> Option<i8> {
        let i = idx(p)?;
        if self.imported {
            return Some(self.height[i]);
        }
        self.foundation_sample(i)?.level
    }
    /// A partially measured footprint is suspect. Older observations with
    /// no height at either end keep their conservative terrain-type test.
    pub(crate) fn level_foundation(&self, origin: Cell, tile: Cell) -> bool {
        self.foundation_level(origin) == self.foundation_level(tile)
    }
    pub fn has_terrain(&self) -> bool {
        self.imported
    }
    pub fn land_reachable(&self, p: Cell) -> bool {
        idx(p).is_some_and(|i| self.dist[i] != u16::MAX)
    }
    /// The part of a listed field that still lies in the dark.
    pub fn hidden_ore(&self, field: Cell, worth: i64) -> i64 {
        const R: i32 = 7;
        let disc = || {
            (-R..=R)
                .flat_map(|x| (-R..=R).map(move |y| (x, y)))
                .filter(|(x, y)| x * x + y * y <= R * R)
                .map(|(x, y)| Cell(field.0 + x, field.1 + y))
        };
        let dark = disc().filter(|&c| !self.has_observed_terrain(c)).count() as i64;
        worth * dark / disc().count() as i64
    }
    pub fn has_observed_terrain(&self, p: Cell) -> bool {
        idx(p).is_some_and(|i| self.land[i] != UNKNOWN)
    }
    /// A unit reveals what lies around it. A cell that stays dark right beside
    /// one is outside the playable map, or up a cliff that has no way from here.
    /// The announced size of the map leaves a strip like that open at the rim,
    /// and a column sent along it waits at the shore for ever. The mark goes
    /// away by itself once the cell is seen.
    pub(crate) fn outside(&self, p: Cell) -> bool {
        self.edged
            && idx(p)
                .is_some_and(|i| self.land[i] == UNKNOWN && (self.beyond[i] || self.rim.beyond(i)))
    }
    fn trace_edge(&mut self, w: &World) {
        for u in &w.units {
            if !matches!(u.category, "infantry" | "vehicle") || !self.has_observed_terrain(u.pos) {
                continue;
            }
            for (dx, dy) in (-4..=4).flat_map(|x| (-4..=4).map(move |y| (x, y))) {
                if dx * dx + dy * dy <= 16
                    && let Some(i) = idx(Cell(u.pos.0 + dx, u.pos.1 + dy))
                    && self.land[i] == UNKNOWN
                {
                    self.beyond[i] = true;
                    self.rim.stare(i);
                }
            }
        }
        self.rim.settle();
    }
    /// Whether the public site flags rule out a house on this cell. What was
    /// never described stays open, and what can go away counts only while it is
    /// in sight.
    fn unfit(&self, i: usize) -> bool {
        let f = self.site[i].flags;
        if !self.surveyed || f == NO_SITE {
            return false;
        }
        let now = self.revision > 0 && self.site[i].revision == self.revision;
        f & LASTING != 0 || f & SOIL == 0 || now && f & PASSING != 0
    }
    /// Current veto for a projected foundation. Without a sample the caller
    /// keeps its terrain test. A real placement still needs its own offer.
    pub(crate) fn blocks_foundation(&self, p: Cell, harvesting: bool) -> bool {
        let Some(i) = idx(p) else { return true };
        let Some(s) = self.foundation_sample(i) else {
            return false;
        };
        if !harvesting {
            return self.unfit(i);
        }
        // Ore is reported as overlay without SOIL (2048). Removing it does
        // not remove a slope, bridge, tree, building, water, wall or rock.
        const OTHER: u32 = 1 << 9 | 1 << 12 | BARRIER | 1 << 22 | 1 << 24;
        self.land[i] != 5 || s.flags & OVERLAY == 0 || s.flags & (LASTING | HOUSE | OTHER) != 0
    }
    pub(crate) fn buildable(&self, w: &World, p: Cell, shape: (i32, i32)) -> bool {
        if idx(p).is_none() {
            return false;
        }
        let level = self.foundation_level(p);
        (0..shape.0).all(|x| {
            (0..shape.1).all(|y| {
                let c = Cell(p.0 + x, p.1 + y);
                let Some(n) = idx(c) else {
                    return false;
                };
                self.atlas.inside(c)
                    && self.foundation_level(c) == level
                    && (if self.flags[n] != 0 {
                        self.flags[n] & (2 | 4 | 8 | 16 | 32) == 2
                    } else {
                        matches!(self.land[n], 0 | 1)
                    })
                    && self.land[n] != 5
                    && !self.unfit(n)
                    && w.ore_at(c).is_none()
                    && !w.bases.iter().any(|b| b.pos.d(c) <= 5)
                    && !w.targets.values().any(|o| o.pos == c)
            })
        })
    }
    pub fn landing(&self, w: &World, target: Cell, shape: (i32, i32), from: Cell) -> Option<Cell> {
        self.landing_for(w, target, shape, from, None)
    }
    pub(crate) fn landing_for(
        &self,
        w: &World,
        target: Cell,
        shape: (i32, i32),
        from: Cell,
        expansion: Option<&dyn Fn(Cell) -> bool>,
    ) -> Option<Cell> {
        if !(2..=8).contains(&shape.0) || !(2..=8).contains(&shape.1) {
            return None;
        }
        let radius = if expansion.is_some() { 14 } else { 9 };
        let mut sites = (-radius..=radius)
            .flat_map(|x| (-radius..=radius).map(move |y| Cell(target.0 + x, target.1 + y)))
            .filter(|p| (25..=if expansion.is_some() { 196 } else { 100 }).contains(&target.d(*p)))
            .collect::<Vec<_>>();
        sites.sort_by_key(|p| from.d(*p) + target.d(*p) * 2);
        for m in sites {
            if !self.walk(m) || self.dist[idx(m)?] == u16::MAX {
                continue;
            }
            let yard = crate::construction::origin(m, shape);
            if !self.buildable(w, yard, shape) {
                continue;
            }
            let next = [
                Cell(yard.0 + shape.0 + 1, yard.1),
                Cell(yard.0 - 5, yard.1),
                Cell(yard.0, yard.1 + shape.1 + 1),
                Cell(yard.0, yard.1 - 5),
            ];
            if next.into_iter().any(|p| {
                let close = if expansion.is_some() {
                    Cell(p.0 + 1, p.1 + 1).d(target) <= 144
                } else {
                    p.d(target) <= 64
                };
                close && self.buildable(w, p, (4, 4))
            }) && expansion.is_none_or(|ok| ok(m))
            {
                return Some(m);
            }
        }
        None
    }
    pub fn scout_goal(&self, w: &World) -> Option<Cell> {
        self.atlas
            .objectives
            .iter()
            .chain(&self.atlas.deposits)
            .copied()
            .filter(|p| self.land[idx(*p).unwrap()] == UNKNOWN)
            .min_by_key(|p| w.home.d(*p))
            .or(self.atlas.opposite)
    }
    pub fn slot(&self, from: Cell, to: Cell, n: usize) -> Cell {
        let offset = [0, 1, -1, 2, -2][n % 5];
        let p = if (to.0 - from.0).abs() >= (to.1 - from.1).abs() {
            Cell(to.0, to.1 + offset)
        } else {
            Cell(to.0 + offset, to.1)
        };
        if self.walk(p) { p } else { to }
    }
    pub fn walk(&self, p: Cell) -> bool {
        idx(p).is_some_and(|i| {
            if self.land[i] == UNKNOWN {
                self.flags[i] & 1 == 1
            } else {
                passable(self.land[i])
            }
        })
    }
    /// Even a tile with normal ground can have a visible terrain object.
    pub fn obstruction(&self, p: Cell) -> bool {
        self.objects.contains(&p)
    }
    pub fn visible(&self, p: Cell) -> bool {
        self.revision > 0 && idx(p).is_some_and(|i| self.visible_at[i] == self.revision)
    }
    /// Recent public visibility around a suspected base, out of sixteen
    /// samples. A point outside the announced field cannot hide a building.
    pub(crate) fn recent_coverage(&self, center: Cell, now: u32) -> i32 {
        let mut covered = 0;
        for reach in [7, 13] {
            for (x, y) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ] {
                let p = Cell(center.0 + reach * x, center.1 + reach * y);
                if !self.atlas.inside(p) || self.age(p, now).is_some_and(|v| v <= 256) {
                    covered += 1;
                }
            }
        }
        covered
    }
    pub fn age(&self, p: Cell, now: u32) -> Option<u32> {
        let seen = self.last_seen[idx(p)?].checked_sub(1)?;
        Some(now.saturating_sub(seen))
    }
    /// The announced diamond has a hidden border. Trust a real observation
    /// or an imported playfield over this conservative bound for blind probes.
    pub(crate) fn surveyable(&self, p: Cell) -> bool {
        self.in_playfield(p)
            && !self.outside(p)
            && (self.has_observed_terrain(p)
                || self.atlas.rim.is_none()
                || self.atlas.within_rim(p))
    }
    /// Inside the atlas, currently unseen, and never seen or not seen for at
    /// least `min_age` frames. A missing history counts as fully stale.
    pub fn unscouted(&self, p: Cell, now: u32, min_age: u32) -> bool {
        self.atlas.inside(p)
            && !self.visible(p)
            && self.age(p, now).is_none_or(|age| age >= min_age)
    }
    pub fn can_cross(&self, a: Cell, b: Cell) -> bool {
        let (Some(i), Some(j)) = (idx(a), idx(b)) else {
            return false;
        };
        self.visible(b)
            && self.walk(b)
            && self.atlas.inside(b)
            && self.height[i] == self.height[j]
            && (self.flags[i] | self.flags[j]) & (4 | 8 | 16 | 32) == 0
    }
    pub fn update(&mut self, w: &World) {
        self.revision += 1;
        // The dynamic flood uses only known/unknown, passability and the
        // origin. Retain uncertainty across the whole scheduling interval.
        self.delta.rebuild |= self.imported
            || self.atlas.authored()
            || self.flood_origin.is_none_or(|(home, _)| home != w.home)
            || w.frame <= self.delta.frame
            || self.atlas.rim != self.delta.rim;
        self.delta.frame = w.frame;
        self.delta.rim = self.atlas.rim;
        for row in list(w.view, "exploredTerrain") {
            let Some(Cell(x, y)) = Cell::at(row) else {
                continue;
            };
            for (i, b) in text(row, "cells")
                .bytes()
                .take((512 - x) as usize)
                .enumerate()
            {
                let k = match b {
                    b'0'..=b'9' => b - b'0',
                    b'a'..=b'b' => 10 + b - b'a',
                    b'g'..=b'r' => b - b'g',
                    _ => continue,
                };
                self.learn(y as usize * WIDTH + x as usize + i, k);
                if b >= b'g' {
                    self.visible_at[y as usize * WIDTH + x as usize + i] = self.revision;
                    self.last_seen[y as usize * WIDTH + x as usize + i] = w.frame.saturating_add(1);
                }
            }
        }
        self.trace_edge(w);
        self.objects.clear();
        for (p, c) in w.samples() {
            if let Some(k @ 0..=11) = c.kind {
                if !c.object.is_empty() {
                    self.objects.insert(p);
                }
                if let Some(f) = c.site_flags {
                    self.describe(p, f, c.height);
                }
                match c.ore.filter(|&n| k == 5 && n > 0) {
                    Some(n) => self.ore.insert(p, n),
                    None => self.ore.remove(&p),
                };
                self.learn(idx(p).unwrap(), k as u8);
                self.visible_at[idx(p).unwrap()] = self.revision;
                self.last_seen[idx(p).unwrap()] = w.frame.saturating_add(1);
            }
        }
        // Obstacles in sight that the sample above left out, as pairs.
        let rest = list(w.view, "obstacles");
        for pair in rest.as_chunks::<2>().0 {
            if let (Some(key), Some(f)) = (pair[0].as_i64(), pair[1].as_i64())
                && (0..(WIDTH * WIDTH) as i64).contains(&key)
                && let Ok(f) = i32::try_from(f)
            {
                self.describe(Cell((key % 512) as i32, (key / 512) as i32), f, None);
            }
        }
        // A fully explored map legitimately has no frontier. Invalidate
        // by a change of start, exploration or traversability, not emptiness.
        if self.flood_origin.is_none_or(|(home, frame)| {
            w.frame < frame
                || (home != w.home && self.dist[idx(w.home).unwrap()] == u16::MAX)
                || (self.dirty || home != w.home) && w.frame.saturating_sub(frame) >= 128
        }) {
            if self.delta.rebuild || !self.delta.odd.is_empty() {
                self.flood(w.home);
            }
            self.delta.rebuild = false;
            self.delta.odd.clear();
            self.flood_origin = Some((w.home, w.frame));
            self.dirty = false;
        }
    }
    fn describe(&mut self, p: Cell, flags: i32, level: Option<i8>) {
        if let (Some(i), Ok(f)) = (idx(p), u32::try_from(flags)) {
            self.site[i] = SiteSample {
                flags: f,
                level,
                revision: self.revision,
            };
        }
    }
    fn learn(&mut self, i: usize, k: u8) {
        let was = self.land[i];
        let changed = passable(was) != passable(k);
        self.dirty |= was == UNKNOWN || changed;
        if was == UNKNOWN || k == UNKNOWN {
            self.delta.rebuild = true;
            if was == UNKNOWN && k != UNKNOWN {
                self.rim.learn(i);
            }
        } else if changed {
            self.delta.flip(i);
        }
        self.land[i] = k;
    }
    fn flood(&mut self, start: Cell) {
        #[cfg(test)]
        {
            self.delta.searches += 1;
        }
        self.front.clear();
        self.dist.fill(u16::MAX);
        let mut q = VecDeque::from([start]);
        self.dist[idx(start).unwrap()] = 0;
        while let Some(p) = q.pop_front() {
            let d = self.dist[idx(p).unwrap()];
            let mut edge = false;
            for n in neighbors(p) {
                let Some(i) = idx(n) else { continue };
                if self.land[i] == UNKNOWN
                    && self.land[idx(p).unwrap()] != UNKNOWN
                    && (!self.imported || self.walk(n))
                    && self.in_playfield(n)
                {
                    edge = true;
                }
                if self.walk(n)
                    && self.dist[i] == u16::MAX
                    && d < 4096
                    && (self.height[idx(p).unwrap()].abs_diff(self.height[i]) <= 1
                        || self.flags[i] & 8 != 0)
                {
                    self.dist[i] = d + 1;
                    q.push_back(n);
                }
            }
            if edge && d > 2 {
                self.front.push(p);
            }
        }
    }
    /// Reachable cells next to unexplored ground, with their way from home.
    pub(crate) fn outskirts(&self) -> impl Iterator<Item = (Cell, u16)> + '_ {
        self.front
            .iter()
            .filter_map(|p| Some((*p, self.dist[idx(*p)?])))
    }
    /// Unexplored cells of the map in a square around `p`.
    pub(crate) fn blank(&self, p: Cell, r: i32) -> usize {
        (-r..=r)
            .flat_map(|x| (-r..=r).map(move |y| Cell(p.0 + x, p.1 + y)))
            .filter(|q| idx(*q).is_some_and(|i| self.land[i] == UNKNOWN))
            .filter(|q| self.in_playfield(*q))
            .filter(|q| self.atlas.rim.is_none() || self.atlas.within_rim(*q))
            .count()
    }
    pub fn frontier(&self, from: Cell, toward: Cell) -> Option<Cell> {
        self.front
            .iter()
            .copied()
            .filter(|p| p.d(from) > 4)
            .min_by_key(|p| p.d(toward) + p.d(from) / 3)
    }
    /// Four disjoint 3x3 follow-up foundations, with a one-cell lane.
    /// Only measured buildable ground contributes. A slot is a preference,
    /// never permission to place a building.
    pub(crate) fn growth_slots(
        &self,
        at: Cell,
        (w, h): (i32, i32),
        busy: impl Fn(Cell) -> bool,
    ) -> i32 {
        let Cell(x, y) = at;
        let level = self.foundation_level(at);
        [
            Cell(x - 4, y),
            Cell(x + w + 1, y),
            Cell(x, y - 4),
            Cell(x, y + h + 1),
        ]
        .into_iter()
        .filter(|p| {
            (0..3).all(|dx| {
                (0..3).all(|dy| {
                    let q = Cell(p.0 + dx, p.1 + dy);
                    let Some(i) = idx(q) else { return false };
                    (if self.flags[i] != 0 {
                        self.flags[i] & (2 | 4 | 8 | 16 | 32) == 2 && self.land[i] != 5
                    } else {
                        matches!(self.land[i], 0 | 1)
                    }) && !self.unfit(i)
                        && self.in_playfield(q)
                        && self.foundation_level(q) == level
                        && !busy(q)
                })
            })
        })
        .count() as i32
    }

    pub fn deploy_move<'a>(
        &self,
        w: &World<'a>,
        u: Object,
        shape: (i32, i32),
    ) -> Option<&'a serde_json::Value> {
        w.actions(u)
            .filter(|a| a["kind"] == "move" && Cell::at(a).is_some_and(|p| p != u.pos))
            .min_by_key(|a| {
                let p = Cell::at(a).unwrap();
                let o = crate::construction::origin(p, shape);
                let flat = self.buildable(w, o, shape);
                let blocked = w
                    .units
                    .iter()
                    .filter(|other| {
                        other.id != u.id
                            && (0..shape.0).contains(&(other.pos.0 - o.0))
                            && (0..shape.1).contains(&(other.pos.1 - o.1))
                    })
                    .count();
                let room = if flat && blocked == 0 {
                    self.growth_slots(o, shape, |q| w.bases.iter().any(|b| b.pos.d(q) <= 5))
                } else {
                    0
                };
                (
                    !flat,
                    blocked,
                    p.d(u.pos) + (3 - room.min(3)) * 12,
                    p.d(w.rally),
                    p,
                )
            })
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;
    use serde_json::{Value, json};

    /// Ground from (10, 10) on, with a unit of ours at `at`.
    fn after(category: &str, at: Cell, edged: bool) -> Geography {
        let rows: Vec<Value> = (10..30)
            .map(|y| json!({"x":10,"y":y,"cells":"0".repeat(20)}))
            .collect();
        let v = json!({"tick":1,"frame":16,"rally":[20,20],"buildings":[],"actions":[],
            "units":[{"id":"u1","type":"FV","category":category,"x":at.0,"y":at.1,"health":100}],
            "enemies":[],"neutralBuildings":[],"production":[],"terrain":[],"exploredTerrain":rows});
        let mut g = Geography {
            edged,
            ..Default::default()
        };
        g.update(&World::read(&v).unwrap());
        g
    }

    #[test]
    fn plot_reposition_prefers_a_build_ring_to_a_dead_end() {
        for (case, open, expected) in [("cramped", false, "room"), ("open", true, "near")] {
            let rows = (6..=26).map(|y| json!({"x":6,"y":y,
                "cells": if open || (9..=12).contains(&y) {"g".repeat(21)} else {format!("{}{}", "2".repeat(8),"g".repeat(13))}})).collect::<Vec<_>>();
            let v = json!({"tick":1,"frame":16,"rally":[10,10],"buildings":[],
                "actions":[{"id":"near","unit":"m","kind":"move","x":10,"y":10},
                    {"id":"room","unit":"m","kind":"move","x":15,"y":10}],
                "units":[{"id":"m","type":"AMCV","category":"vehicle","x":11,"y":10,"health":100}],
                "enemies":[],"neutralBuildings":[],"production":[],"terrain":[],"exploredTerrain":rows});
            let w = World::read(&v).unwrap();
            let mut map = Geography::default();
            map.update(&w);
            assert_eq!(
                map.deploy_move(&w, w.units[0], (4, 4)).unwrap()["id"],
                expected,
                "{case}"
            );
        }
    }

    #[test]
    fn ore_out_of_sight_is_still_there() {
        let look = |cells: Value| {
            json!({"tick":1,"frame":16,"rally":[20,20],"buildings":[],"actions":[],"units":[],
                "enemies":[],"neutralBuildings":[],"production":[],"exploredTerrain":[],
                "terrain":cells})
        };
        let mut g = Geography::default();
        let field = Cell(30, 30);
        assert_eq!(g.hidden_ore(field, 40_000), 40_000, "nobody has looked");
        let lit: Vec<Value> = (20..=40)
            .flat_map(|x| (20..=30).map(move |y| json!({"x":x,"y":y,"kind":5,"ore":100})))
            .collect();
        g.update(&World::read(&look(json!(lit))).unwrap());
        let known = g.ore.values().sum::<i64>();
        assert_eq!(known, 21 * 11 * 100);
        let dark = g.hidden_ore(field, 40_000);
        assert!((15_000..20_000).contains(&dark), "{dark} on the far side");
        // The workers leave, and one cell was emptied before their eyes.
        let gone = look(json!([{"x":20,"y":20,"kind":0}]));
        g.update(&World::read(&gone).unwrap());
        assert_eq!(g.ore.values().sum::<i64>(), known - 100);
        assert_eq!(g.hidden_ore(field, 40_000), dark, "seen is seen");
    }

    #[test]
    fn what_stays_dark_beside_a_unit_lies_outside() {
        let g = after("vehicle", Cell(11, 20), true);
        assert!(g.outside(Cell(9, 20)) && g.outside(Cell(8, 20)));
        assert!(!g.surveyable(Cell(9, 20)), "no scout goes there");
        assert!(!g.outside(Cell(10, 20)), "that one is known");
        assert!(!g.outside(Cell(9, 26)), "nobody has been there");
        assert!(!g.outside(Cell(4, 20)), "nor so far out");
        assert!(!after("vehicle", Cell(15, 20), true).outside(Cell(9, 20)));
    }

    /// Known ground in a diamond that ends at `x + y == 60`, and a unit.
    fn slanted(at: Cell, cut: i32) -> Geography {
        let rows: Vec<Value> = (20..=40)
            .map(|y| json!({"x":cut - y,"y":y,"cells":"0".repeat(20)}))
            .collect();
        let v = json!({"tick":1,"frame":16,"rally":[45,35],"buildings":[],"actions":[],
            "units":[{"id":"u1","type":"FV","category":"vehicle","x":at.0,"y":at.1,"health":100}],
            "enemies":[],"neutralBuildings":[],"production":[],"terrain":[],"exploredTerrain":rows});
        let mut g = Geography::default();
        g.update(&World::read(&v).unwrap());
        g
    }

    #[test]
    fn a_straight_end_with_a_witness_closes_the_whole_side() {
        let g = slanted(Cell(31, 30), 60);
        assert!(g.outside(Cell(25, 34)), "far from the unit, same side");
        assert!(!g.outside(Cell(62, 30)), "the other side is open");
        let g = slanted(Cell(40, 30), 60);
        assert!(!g.outside(Cell(25, 34)), "nobody stood at the end");
    }

    #[test]
    fn ground_behind_the_line_moves_the_border() {
        let mut g = slanted(Cell(31, 30), 60);
        let v = json!({"tick":2,"frame":32,"rally":[45,35],"buildings":[],"actions":[],"units":[],
            "enemies":[],"neutralBuildings":[],"production":[],"terrain":[],
            "exploredTerrain":[{"x":15,"y":34,"cells":"0"}]});
        g.update(&World::read(&v).unwrap());
        assert!(!g.outside(Cell(22, 36)), "it was no border after all");
    }

    #[test]
    fn aircraft_and_the_switch_say_nothing() {
        assert!(!after("aircraft", Cell(11, 20), true).outside(Cell(9, 20)));
        assert!(!after("vehicle", Cell(11, 20), false).outside(Cell(9, 20)));
        assert!(!after("vehicle", Cell(5, 20), true).outside(Cell(6, 20)));
    }

    #[test]
    fn a_cell_seen_later_is_part_of_the_map_again() {
        let mut g = after("infantry", Cell(11, 20), true);
        let v = json!({"tick":2,"frame":32,"rally":[20,20],"buildings":[],"actions":[],"units":[],
            "enemies":[],"neutralBuildings":[],"production":[],"terrain":[],
            "exploredTerrain":[{"x":9,"y":20,"cells":"0"}]});
        g.update(&World::read(&v).unwrap());
        assert!(!g.outside(Cell(9, 20)));
        assert!(g.outside(Cell(8, 20)));
    }
}

#[cfg(test)]
mod site_tests {
    use super::*;
    use serde_json::{Value, json};

    /// Four by four cells of clear ground at (10, 10) with these flags on one
    /// of them, and whether a house fits there.
    fn fits(flags: Option<i32>, later: bool, surveyed: bool) -> bool {
        let view = |terrain: Value| {
            let rows: Vec<Value> = (5..20)
                .map(|y| json!({"x":5,"y":y,"cells":"0".repeat(15)}))
                .collect();
            json!({"tick":1,"frame":16,"rally":[5,5],"units":[],"buildings":[],"actions":[],
                "enemies":[],"neutralBuildings":[],"production":[],"terrain":terrain,
                "exploredTerrain":rows})
        };
        let mut cell = json!({"x":11,"y":11,"kind":0});
        if let Some(f) = flags {
            cell["siteFlags"] = f.into();
        }
        let mut g = Geography {
            surveyed,
            ..Default::default()
        };
        let v = view(json!([cell]));
        g.update(&World::read(&v).unwrap());
        if later {
            g.update(&World::read(&view(json!([]))).unwrap());
        }
        g.buildable(&World::read(&v).unwrap(), Cell(10, 10), (4, 4))
    }

    #[test]
    fn site_flags_rule_out_slopes_trees_and_houses() {
        let clear = 1 << 8;
        assert!(fits(None, false, true), "an old referee sends no flags");
        assert!(fits(Some(clear), false, true));
        assert!(
            fits(Some(clear | 1 << 18), false, true),
            "a unit drives off"
        );
        assert!(!fits(Some(0), false, true), "no soil for houses");
        assert!(!fits(Some(clear | 3), false, true), "a slope");
        assert!(!fits(Some(clear | 1 << 10), false, true), "a tree");
        assert!(!fits(Some(clear | 1 << 17), false, true), "a house");
        assert!(fits(Some(clear | 1 << 10), false, false), "switched off");
    }

    #[test]
    fn what_can_go_away_is_forgotten_and_a_slope_is_not() {
        let clear = 1 << 8;
        assert!(
            fits(Some(clear | 1 << 17), true, true),
            "the house may be gone"
        );
        assert!(
            fits(Some(clear | 1 << 11), true, true),
            "the ore may be gone"
        );
        assert!(!fits(Some(clear | 1), true, true));
    }

    #[test]
    fn obstacles_beyond_the_sample_count_as_well() {
        let far = |pairs: Value| {
            let v = json!({"tick":1,"frame":16,"rally":[5,5],"units":[],"buildings":[],
                "actions":[],"enemies":[],"neutralBuildings":[],"production":[],"terrain":[],
                "exploredTerrain":(5..20).map(|y| json!({"x":5,"y":y,"cells":"0".repeat(15)}))
                    .collect::<Vec<_>>(),"obstacles":pairs});
            let mut g = Geography::default();
            let w = World::read(&v).unwrap();
            g.update(&w);
            g.buildable(&w, Cell(10, 10), (4, 4))
        };
        let key = 12 * 512 + 12;
        assert!(!far(json!([key, 1 << 8 | 1 << 10])));
        assert!(far(json!([key + 9, 1 << 8 | 1 << 10])), "beside the place");
        assert!(far(json!([key])), "half a pair says nothing");
        assert!(far(json!([-1, 5, 512 * 512, 5])));
    }
}
