//! Optional public static atlas plus seat-local live updates. An atlas never
//! creates an enemy, authorizes a placement or makes a black cell visible.
use super::view::{at, pos, valid};
use super::*;
use crate::nav::DIR;
use crate::wire::{
    commands::{NavalMapQuery, NavalTerrainCell},
    ra2yr::{Cell, MapData},
};
use std::{cell::RefCell, cmp::Reverse, collections::BinaryHeap};

#[derive(Default, Clone, Copy, PartialEq)]
struct Tile {
    kind: u8,
    known: bool,
    level: i32,
    ramp: bool,
    deck: bool,
    rock: bool,
    pass: u32,
    flags: Option<u32>,
}
impl Tile {
    fn land(self) -> bool {
        self.known && (self.deck || !self.rock && self.pass & 7 != 0)
    }
    fn water(self) -> bool {
        self.known && self.pass & 32 != 0
    }
    fn may_ramp(self) -> bool {
        self.flags.is_none_or(|n| n & 255 != 0)
    }
    fn land_step(self, to: Tile, occupied_origin: bool) -> bool {
        if !(self.land() || occupied_origin && self.known && !self.water()) || !to.land() {
            return false;
        }
        if self.deck || to.deck {
            return true;
        }
        match (self.level - to.level).abs() {
            0 => true,
            1 => self.may_ramp() || to.may_ramp(),
            _ => false,
        }
    }
}
pub(super) fn ix(p: Pos) -> usize {
    (p.1 * 512 + p.0) as usize
}
fn xy(n: usize) -> Pos {
    ((n % 512) as i32, (n / 512) as i32)
}
fn basic(kind: u8) -> u32 {
    match kind {
        2 => 32 | 64 | 8,
        3 | 4 => 0,
        _ => 7 | 64 | 8,
    }
}
pub struct Terrain {
    grid: Vec<Tile>,
    // 0 = black, 1 = previously explored, current epoch = in sight.
    // The static atlas populates grid, never this mask.
    sight: Vec<u32>,
    epoch: u32,
    explored: usize,
    playable_cells: usize,
    side: u32,
    bounds: Option<[i32; 4]>,
    known: Vec<usize>,
    pub live: HashSet<Pos>,
    pub occupied: HashSet<Pos>,
    pub minerals: BTreeMap<Pos, (i32, bool)>,
    dirty: bool,
    last: u32,
    work: RefCell<Search>,
}
impl Default for Terrain {
    fn default() -> Self {
        Self {
            grid: vec![Tile::default(); 512 * 512],
            sight: vec![0; 512 * 512],
            epoch: 1,
            explored: 0,
            playable_cells: 0,
            side: 1,
            bounds: None,
            known: vec![],
            live: HashSet::new(),
            occupied: HashSet::new(),
            minerals: BTreeMap::new(),
            dirty: true,
            last: 0,
            work: RefCell::new(Search::default()),
        }
    }
}
impl Terrain {
    pub fn domains(&self, c: &Catalog, gs: &mut GameState) {
        for o in gs
            .objects
            .iter_mut()
            .filter(|o| o.on_map && matches!(o.movement_domain, 1 | 2))
        {
            let p = view::at(o);
            if !self.known(p) {
                continue;
            }
            let tile = self.grid[ix(p)];
            let both = c
                .model(o.pointer_technotypeclass)
                .is_some_and(|m| m.amphibious);
            // A ship can be underneath a bridge. Only a land unit may use
            // the deck. Dual-domain movement follows the observed surface.
            o.on_bridge = tile.deck && (o.movement_domain == 1 || both);
            if both {
                o.movement_domain = if !tile.deck && tile.water() && !tile.land() {
                    2
                } else {
                    1
                };
            }
        }
    }
    pub fn restrict(&mut self, base: i32, height: i32, [x, y, w, h]: [i32; 4]) -> Result<()> {
        ensure!(
            (1..=512).contains(&base)
                && (1..=512).contains(&height)
                && [x, y, w, h].iter().all(|d| (0..=512).contains(d))
                && x + w <= base
                && y + h <= height,
            "invalid map rectangle"
        );
        let left = x.max(2);
        let top = y.max(2);
        let width = w.min(base - left - 2);
        let depth = h.min(height - top - 6);
        ensure!(width > 0 && depth > 0, "empty playable area");
        self.bounds = Some([
            base + 2 * top + 1,
            base + 2 * (top + depth + 1),
            2 * left - base + 1,
            2 * (left + width) - base - 1,
        ]);
        self.side = (base + height).min(512) as u32;
        Ok(())
    }
    // Both VERA's command check and ExplorationMap use the projected
    // playfield. Elevation shifts both ends of the diamond. A ramp can
    // exclude the first row, but cannot extend the far end by another row.
    fn contains(&self, (x, y): Pos, t: Tile) -> bool {
        self.bounds.is_none_or(|[a, b, c, d]| {
            let row = x + y - t.level;
            row >= a + i32::from(t.ramp) && row <= b && (c..=d).contains(&(x - y))
        })
    }
    pub fn playable(&self, p: Pos) -> bool {
        valid(p) && self.contains(p, self.grid[ix(p)])
    }
    pub fn install(&mut self, d: &Value) -> Result<()> {
        let rows = array(d, "rows");
        ensure!(!rows.is_empty() && rows.len() <= 512 * 512, "terrain rows");
        // Older public atlases omit the slope list. Live cells always win.
        let mut ramps = HashSet::new();
        if let Some(v) = d.get("ramps") {
            let points = v.as_array().context("ramp list")?;
            ensure!(points.len() <= 512 * 512, "too many ramps");
            for point in points {
                let p: Pos = serde_json::from_value(point.clone())?;
                ensure!(valid(p) && ramps.insert(p), "invalid or duplicate ramp");
            }
        }
        let mut end = 0;
        for r in rows {
            let [y, x, len, bits, z] = serde_json::from_value::<[i32; 5]>(r.clone())?;
            ensure!(
                valid((x, y))
                    && len >= 1
                    && len <= 512 - x
                    && (0..=127).contains(&bits)
                    && (-128..=127).contains(&z)
                    && y * 512 + x >= end,
                "invalid terrain run"
            );
            end = y * 512 + x + len;
            let pass = if bits & 4 != 0 {
                32 | 64 | 8
            } else if bits & 1 != 0 {
                7 | 64 | 8
            } else {
                u32::from(bits & 64 != 0)
            };
            let kind = if bits & 4 != 0 {
                2
            } else if bits & 2 != 0 {
                0
            } else if pass == 0 {
                3
            } else {
                6
            };
            for dx in 0..len {
                self.publish(
                    (x + dx, y),
                    Tile {
                        kind,
                        known: true,
                        level: z,
                        ramp: ramps.remove(&(x + dx, y)),
                        deck: bits & 8 != 0,
                        rock: bits & 16 != 0,
                        pass,
                        flags: None,
                    },
                );
            }
        }
        ensure!(ramps.is_empty(), "ramp outside terrain");
        Ok(())
    }
    pub fn cells(&self) -> usize {
        self.known.len()
    }

    fn cell(&self, p: Pos) -> Tile {
        if valid(p) {
            self.grid[ix(p)]
        } else {
            Tile::default()
        }
    }
    fn publish(&mut self, p: Pos, t: Tile) {
        if !valid(p) {
            return;
        }
        let n = ix(p);
        let old = self.grid[n];
        let inside = self.contains(p, t);
        let was_inside = old.known && self.contains(p, old);
        if !old.known {
            self.known.push(n);
            self.side = self.side.max(1 + p.0.max(p.1) as u32);
        }
        if inside != was_inside {
            self.playable_cells =
                self.playable_cells - usize::from(was_inside) + usize::from(inside);
            if self.sight[n] != 0 {
                self.explored = self.explored - usize::from(was_inside) + usize::from(inside);
            }
            self.dirty = true;
        }
        // Two flat cells one level apart lose their provisional link when
        // both slopes become known. Other site flags need no graph rebuild.
        self.dirty = self.dirty
            || !old.known
            || old.level != t.level
            || old.deck != t.deck
            || old.water() != t.water()
            || old.land() != t.land()
            || old.may_ramp() != t.may_ramp()
                && inside
                && DIR.iter().any(|&(dx, dy)| {
                    let q = (p.0 + dx, p.1 + dy);
                    let other = self.cell(q);
                    self.playable(q) && old.land_step(other, false) != t.land_step(other, false)
                });
        self.grid[n] = t;
    }
    pub(super) fn coverage(&self) -> (usize, usize) {
        (self.explored, self.playable_cells)
    }
    pub(super) fn visible(&self, p: Pos) -> bool {
        valid(p) && self.sight[ix(p)] == self.epoch
    }
    pub(super) fn unexplored(&self, p: Pos) -> bool {
        self.playable(p) && self.grid[ix(p)].known && self.sight[ix(p)] == 0
    }
    pub(super) fn dark_cells(&self) -> impl Iterator<Item = Pos> + '_ {
        self.known
            .iter()
            .copied()
            .filter(|&i| self.sight[i] == 0)
            .map(xy)
            .filter(|&p| self.playable(p))
    }
    fn observe(&mut self, p: Pos, now: bool) {
        if !valid(p) {
            return;
        }
        if self.sight[ix(p)] == 0 {
            self.explored += usize::from(self.known(p) && self.playable(p));
            self.sight[ix(p)] = 1;
        }
        if now {
            self.sight[ix(p)] = self.epoch;
        }
    }
    pub fn update(&mut self, packet: &Packet, c: &Catalog, s: &GameState) -> Result<()> {
        let d = &packet.data;
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch < 2 {
            self.sight.iter_mut().for_each(|n| *n = (*n).min(1));
            self.epoch = 2;
        }
        self.live.clear();
        self.occupied.clear();
        let info = &d["matchInfo"]["map"];
        if let (Some(w), Some(h)) = (info["width"].as_u64(), info["height"].as_u64()) {
            self.side = self.side.max(w.saturating_add(h).min(512) as u32);
        }
        for row in array(d, "exploredTerrain") {
            let (x, y) = pos(row);
            if !valid((x, y)) {
                continue;
            }
            for (n, k) in string(&row["cells"]).bytes().take(512).enumerate() {
                let kind = match k {
                    b'0'..=b'9' => k - b'0',
                    b'a'..=b'b' => k - b'a' + 10,
                    b'g'..=b'r' => k - b'g',
                    _ => continue,
                };
                let p = (x + n as i32, y);
                self.observe(p, k >= b'g');
                if !self.cell(p).known {
                    self.publish(
                        p,
                        Tile {
                            kind,
                            known: true,
                            pass: basic(kind),
                            ..Default::default()
                        },
                    );
                }
            }
        }
        for row in &packet.terrain {
            let p = (row.x, row.y);
            if !valid(p) {
                continue;
            }
            self.live.insert(p);
            self.observe(p, true);
            let kind = row.kind.clamp(0, 11) as u8;
            let flags = row.site_flags;
            let before = self.cell(p);
            let t = Tile {
                known: true,
                kind,
                level: row.height.unwrap_or(before.level).clamp(-128, 127),
                ramp: flags.map_or(before.ramp, |bits| bits & 255 != 0),
                flags,
                pass: row.passable.unwrap_or_else(|| basic(kind)),
                deck: flags.map_or(row.bridge_deck.unwrap_or_default() > 0, |f| {
                    f & 0x100000 != 0
                }),
                rock: flags.is_some_and(|f| f & ((1 << 23) | (1 << 24)) != 0),
            };
            self.publish(p, t);
            if row.obstructed == Some(true) {
                self.occupied.insert(p);
            }
            if let Some(value) = row.ore {
                if value > 0 {
                    self.minerals.insert(
                        p,
                        (
                            value.min(1_000_000),
                            row.gems
                                .unwrap_or_else(|| self.minerals.get(&p).is_some_and(|v| v.1)),
                        ),
                    );
                } else {
                    self.minerals.remove(&p);
                }
            }
        }
        for o in s.objects.iter().filter(|o| o.on_map && o.object_type == 6) {
            if let Some(f) = c.shapes.get(&o.pointer_technotypeclass) {
                self.occupied.extend(f.cells(at(o)).filter(|&p| valid(p)));
            }
        }
        ensure!(
            !self.known.is_empty(),
            "no explored tiles in first observation"
        );
        Ok(())
    }
    pub fn can_build(&self, p: Pos, naval: bool) -> bool {
        let t = self.cell(p);
        if !self.playable(p)
            || !t.known
            || self.occupied.contains(&p)
            || self.minerals.contains_key(&p)
        {
            return false;
        }
        if naval {
            return t.water() && !t.deck;
        }
        if let Some(flags) = t.flags.filter(|_| self.live.contains(&p)) {
            return flags & 0x30cff == 0 && flags & 256 != 0;
        }
        t.land() && !t.deck && matches!(t.kind, 0 | 1 | 5 | 7 | 11)
    }
    pub(super) fn adjacent(&self, a: Pos, b: Pos, water: bool) -> bool {
        self.adjacent_from(a, b, water, false)
    }

    // While rounding a corner, a moving infantry unit's reported cell can
    // be marked as a cliff. Trust its presence for the first step out only.
    pub(super) fn adjacent_from(&self, a: Pos, b: Pos, water: bool, occupied_origin: bool) -> bool {
        if !self.playable(a) || !self.playable(b) {
            return false;
        }
        let t = self.cell(a);
        let u = self.cell(b);
        if water {
            return t.water() && u.water();
        }
        t.land_step(u, occupied_origin)
    }
    pub fn due(&self, f: u32) -> bool {
        self.dirty && f.saturating_sub(self.last) >= 144
    }
    pub fn publish_map(&mut self, f: u32) -> (NavalMapQuery, MapData) {
        self.known.sort_unstable();
        let mut naval = NavalMapQuery {
            version: 1,
            frame: f,
            width: self.side,
            height: self.side,
            cells: Vec::with_capacity(self.playable_cells),
            ..Default::default()
        };
        let mut map = MapData {
            width: self.side,
            height: self.side,
            cells: Vec::with_capacity(self.playable_cells),
            ..Default::default()
        };
        for &idx in &self.known {
            let p = xy(idx);
            if !self.playable(p) {
                continue;
            }
            let t = self.grid[idx];
            let mut land = 0;
            let mut transport = 0;
            for (i, &(dx, dy)) in DIR.iter().enumerate() {
                let q = (p.0 + dx, p.1 + dy);
                let reachable = self.adjacent(p, q, false);
                if reachable {
                    land |= 1 << i
                }
                let other = self.cell(q);
                if other.known
                    && self.playable(q)
                    && (other.water() || reachable || t.water() && other.land())
                {
                    transport |= 1 << i
                }
            }
            naval.cells.push(NavalTerrainCell {
                x: p.0,
                y: p.1,
                land: t.land(),
                water: t.water(),
                bridge: t.deck,
                bridge_passable: t.deck,
                bridge_level: t.level,
                level: t.level,
                land_edges: land,
                transport_edges: transport,
                bridge_land_edges: if t.deck { land } else { 0 },
                ..Default::default()
            });
            map.cells.push(Cell {
                land_type: t.kind as i32,
                level: t.level,
                height: t.level,
                passability: t.pass,
                index: p.1 * self.side as i32 + p.0,
                ..Default::default()
            });
        }
        naval.cells.sort_unstable_by_key(|p| (p.x, p.y));
        self.dirty = false;
        self.last = f;
        (naval, map)
    }
    pub fn ore(&self) -> MapData {
        MapData {
            width: self.side,
            height: self.side,
            cells: self
                .minerals
                .iter()
                .map(|(&p, &(v, _))| Cell {
                    index: p.1 * self.side as i32 + p.0,
                    tiberium_value: v,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }
    pub fn known(&self, p: Pos) -> bool {
        self.cell(p).known
    }
    pub fn grouped(&self, a: &Object, b: &Object) -> bool {
        let p = at(a);
        let q = at(b);
        if p == q {
            return true;
        }
        self.route(p, q, a.movement_domain, 0., 7., 100).is_some()
    }
    pub fn route(
        &self,
        start: Pos,
        goal: Pos,
        domain: i32,
        stop: f64,
        limit: f64,
        budget: usize,
    ) -> Option<(f64, Pos)> {
        if !self.playable(start) || !self.playable(goal) {
            return None;
        }
        let straight = (crate::nav::dist(start, goal) as f64).sqrt();
        if straight <= stop {
            return Some((0., start));
        }
        if domain == 3 {
            return (straight <= limit).then_some((straight, goal));
        }
        if !self.known(start) || straight - stop > limit + 0.75 {
            return None;
        }
        // Most tactical checks are short moves over flat terrain.
        let (dx, dy) = (goal.0 - start.0, goal.1 - start.1);
        let steps = dx.abs().max(dy.abs());
        let mut prev = start;
        let mut distance = 0.;
        for i in 1..=steps {
            let q = (
                start.0 + (i as f64 * dx as f64 / steps as f64).round() as i32,
                start.1 + (i as f64 * dy as f64 / steps as f64).round() as i32,
            );
            if !self.adjacent(prev, q, domain == 2) || self.occupied.contains(&q) {
                break;
            }
            distance += if prev.0 != q.0 && prev.1 != q.1 {
                std::f64::consts::SQRT_2
            } else {
                1.
            };
            if (crate::nav::dist(q, goal) as f64) <= stop * stop {
                if distance <= limit + 0.01 {
                    return Some((distance, q));
                }
                break;
            }
            prev = q;
        }
        let mut work = self.work.borrow_mut();
        work.path(self, start, goal, domain == 2, stop, limit, budget)
    }
}
struct Search {
    cost: Vec<i32>,
    touched: Vec<usize>,
    open: BinaryHeap<Reverse<(i32, i32, usize)>>,
}
impl Default for Search {
    fn default() -> Self {
        Self {
            cost: vec![i32::MAX; 512 * 512],
            touched: vec![],
            open: Default::default(),
        }
    }
}
impl Search {
    fn path(
        &mut self,
        t: &Terrain,
        start: Pos,
        goal: Pos,
        sea: bool,
        stop: f64,
        limit: f64,
        budget: usize,
    ) -> Option<(f64, Pos)> {
        for i in self.touched.drain(..) {
            self.cost[i] = i32::MAX;
        }
        self.open.clear();
        let first = ix(start);
        self.cost[first] = 0;
        self.touched.push(first);
        self.open.push(Reverse((0, 0, first)));
        let limit = (limit * 1000.).ceil() as i32;
        for _ in 0..budget {
            let Reverse((_, g, i)) = self.open.pop()?;
            if self.cost[i] != g {
                continue;
            }
            let p = xy(i);
            if (crate::nav::dist(p, goal) as f64) <= stop * stop {
                return Some((g as f64 / 1000., p));
            }
            for (j, &(dx, dy)) in DIR.iter().enumerate() {
                let q = (p.0 + dx, p.1 + dy);
                if !valid(q) {
                    continue;
                }
                let k = ix(q);
                let next = g + if j % 2 == 0 { 1000 } else { 1414 };
                if next > limit
                    || next >= self.cost[k]
                    || !t.adjacent(p, q, sea)
                    || t.occupied.contains(&q)
                {
                    continue;
                }
                if self.cost[k] == i32::MAX {
                    self.touched.push(k);
                }
                self.cost[k] = next;
                let h = (1000. * (crate::nav::dist(q, goal) as f64).sqrt()) as i32;
                self.open.push(Reverse((next + h, next, k)));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observed_slope_changes_membership_once_and_invalidates_links() {
        let mut t = Terrain::default();
        t.restrict(40, 40, [3, 5, 34, 20]).unwrap();
        let p = (27, 29);
        // The old cache has elevation but no slope information.
        t.install(&json!({"rows":[[29,27,2,67,5]]})).unwrap();
        t.observe(p, true);
        assert_eq!(t.coverage(), (1, 2));
        t.publish_map(0);
        let flat = t.cell(p);
        let ramp = Tile {
            ramp: true,
            flags: Some(1),
            ..flat
        };
        for _ in 0..2 {
            t.publish(p, ramp);
            t.observe(p, true);
            assert_eq!(t.coverage(), (0, 1));
            assert_eq!(t.dark_cells().count(), 1);
        }
        assert!(t.due(144));
        t.publish_map(144);
        t.publish(p, ramp);
        assert!(!t.due(288));
        t.publish(p, flat);
        assert_eq!(t.coverage(), (1, 2));
        assert!(t.due(288));
    }

    #[test]
    fn observation_before_first_height_is_counted_only_after_projection() {
        let mut t = Terrain::default();
        t.restrict(40, 40, [3, 5, 34, 20]).unwrap();
        let p = (49, 48);
        t.observe(p, true);
        assert_eq!(t.coverage(), (0, 0));
        t.install(&json!({"rows":[[48,49,1,67,5]]})).unwrap();
        assert_eq!(t.coverage(), (1, 1));
        assert_eq!(t.dark_cells().count(), 0);
    }

    #[test]
    fn malformed_slope_extensions_are_rejected() {
        for ramps in [
            json!(42),
            json!([[-1, 4]]),
            json!([[4, 4], [4, 4]]),
            json!([[4, 5]]),
        ] {
            assert!(Terrain::default()
                .install(&json!({
                    "rows":[[4,4,1,67,5]], "ramps":ramps
                }))
                .is_err());
        }
    }
}
