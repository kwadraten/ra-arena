//! Bounded, four-connected regional graph. Split bridges and narrow
//! passages from open ground before tiling large plains. Crossing cost is
//! an approximation used to rank goals, never a movement permission.
use std::{cmp::Reverse, collections::BinaryHeap};

const SIDE: usize = 512;
const MAX_REGIONS: usize = 16384;
const BLOCK: usize = 12;
const VOID: u16 = u16::MAX;
const WEST: u8 = 1;
const EAST: u8 = 2;
const NORTH: u8 = 4;
const SOUTH: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    Ground,
    Water,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Tile {
    pub domain: Option<Domain>,
    pub elevation: i8,
    pub bridge: bool,
}
pub type Pos = (u16, u16);
fn distance(a: Pos, b: Pos) -> u32 {
    let x = u32::from(a.0.abs_diff(b.0));
    let y = u32::from(a.1.abs_diff(b.1));
    (x * x + y * y).isqrt()
}
fn joins(a: Tile, b: Tile) -> bool {
    a.domain.is_some()
        && a.domain == b.domain
        && (a.bridge || b.bridge || a.elevation.abs_diff(b.elevation) <= 1)
}
fn neighbors(i: usize, w: usize, m: u8) -> impl Iterator<Item = usize> {
    // Skip missing edges before evaluating offsets on border tiles.
    [WEST, EAST, NORTH, SOUTH]
        .into_iter()
        .filter(move |d| m & d != 0)
        .map(move |d| match d {
            WEST => i - 1,
            EAST => i + 1,
            NORTH => i - w,
            _ => i + w,
        })
}
/// A column can pass lengthwise, but cannot stand three abreast here.
fn narrow(edges: &[u8], i: usize, w: usize) -> bool {
    let m = edges[i];
    let thin = |a, b, step| {
        !((m & a != 0 && m & b != 0)
            || (m & a != 0 && edges[i - step] & a != 0)
            || (m & b != 0 && edges[i + step] & b != 0))
    };
    m & (WEST | EAST) == WEST | EAST && thin(NORTH, SOUTH, w)
        || m & (NORTH | SOUTH) == NORTH | SOUTH && thin(WEST, EAST, 1)
}
#[derive(Clone, Debug)]
pub struct Region {
    pub center: Pos,
    pub cells: u16,
    pub domain: Domain,
    pub gate: bool,
    pub bridge: bool,
    pub component: u16,
    pub links: Vec<Link>,
}
#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub other: usize,
    pub width: u16,
    pub travel: u16,
}
#[derive(Debug)]
pub struct Graph {
    width: usize,
    height: usize,
    labels: Vec<u16>,
    pub regions: Vec<Region>,
    pub components: usize,
}
impl Graph {
    pub fn build(width: usize, height: usize, tiles: &[Tile]) -> Option<Self> {
        if width == 0
            || height == 0
            || width > SIDE
            || height > SIDE
            || tiles.len() != width * height
        {
            return None;
        }
        let mut edges = vec![0u8; tiles.len()];
        for (i, &tile) in tiles.iter().enumerate() {
            if tile.domain.is_none() {
                continue;
            }
            if i % width > 0 && joins(tile, tiles[i - 1]) {
                edges[i] |= WEST;
                edges[i - 1] |= EAST;
            }
            if i >= width && joins(tile, tiles[i - width]) {
                edges[i] |= NORTH;
                edges[i - width] |= SOUTH;
            }
        }
        let gates: Vec<_> = tiles
            .iter()
            .enumerate()
            .map(|(i, t)| t.bridge || narrow(&edges, i, width))
            .collect();
        let mut graph = Self {
            width,
            height,
            labels: vec![VOID; tiles.len()],
            regions: Vec::new(),
            components: 0,
        };
        let pos = |i: usize| ((i % width) as u16, (i / width) as u16);
        let block = |i: usize| (i % width / BLOCK, i / width / BLOCK);
        let mut group = Vec::with_capacity(BLOCK * BLOCK);
        for (start, tile) in tiles.iter().enumerate() {
            let Some(domain) = tile.domain else {
                continue;
            };
            if graph.labels[start] != VOID {
                continue;
            }
            let id = graph.regions.len();
            if id >= MAX_REGIONS {
                return None;
            }
            let tile_id = block(start);
            graph.labels[start] = id as u16;
            group.clear();
            group.push(start);
            let mut sx = 0usize;
            let mut sy = 0usize;
            let mut bridge = false;
            let mut head = 0;
            while head < group.len() {
                let i = group[head];
                head += 1;
                sx += i % width;
                sy += i / width;
                bridge |= tiles[i].bridge;
                for j in neighbors(i, width, edges[i]) {
                    if graph.labels[j] == VOID && block(j) == tile_id && gates[j] == gates[start] {
                        graph.labels[j] = id as u16;
                        group.push(j);
                    }
                }
            }
            // The mean need not lie in the component. Select an actual tile.
            let n = group.len();
            let center = group.iter().copied().min_by_key(|&i| {
                let dx = (i % width * n).abs_diff(sx);
                let dy = (i / width * n).abs_diff(sy);
                (dx * dx + dy * dy, i)
            })?;
            graph.regions.push(Region {
                center: pos(center),
                cells: n as u16,
                domain,
                gate: gates[start],
                bridge,
                component: VOID,
                links: vec![],
            });
        }
        for (i, &m) in edges.iter().enumerate().filter(|(_, m)| **m != 0) {
            let a = graph.labels[i] as usize;
            for j in neighbors(i, width, m) {
                let b = graph.labels[j] as usize;
                if a == b {
                    continue;
                }
                let travel =
                    distance(graph.regions[a].center, graph.regions[b].center).max(1) as u16;
                let links = &mut graph.regions[a].links;
                if let Some(link) = links.iter_mut().find(|link| link.other == b) {
                    link.width += 1;
                } else {
                    links.push(Link {
                        other: b,
                        width: 1,
                        travel,
                    });
                }
            }
        }
        for start in 0..graph.regions.len() {
            if graph.regions[start].component != VOID {
                continue;
            }
            let component = graph.components as u16;
            graph.components += 1;
            graph.regions[start].component = component;
            group.clear();
            group.push(start);
            while let Some(i) = group.pop() {
                for k in 0..graph.regions[i].links.len() {
                    let j = graph.regions[i].links[k].other;
                    if graph.regions[j].component == VOID {
                        graph.regions[j].component = component;
                        group.push(j);
                    }
                }
            }
        }
        Some(graph)
    }

    pub fn at(&self, (x, y): Pos) -> Option<usize> {
        let (x, y) = (x as usize, y as usize);
        if x >= self.width || y >= self.height {
            return None;
        }
        let id = self.labels[x + self.width * y];
        (id != VOID).then_some(id as usize)
    }

    /// Snap an impassable object footprint to one approach. Never project an
    /// unambiguous water/ground tile into the opposite domain by proximity.
    pub fn anchor(&self, p: Pos, domain: Domain, radius: u16) -> Option<usize> {
        if let Some(i) = self.at(p) {
            return (self.regions[i].domain == domain).then_some(i);
        }
        let r = radius.min(6);
        let mut best = None;
        for x in p.0.saturating_sub(r)..=p.0.saturating_add(r) {
            for y in p.1.saturating_sub(r)..=p.1.saturating_add(r) {
                if let Some(i) = self.at((x, y))
                    && self.regions[i].domain == domain
                {
                    let d = p.0.abs_diff(x).pow(2) + p.1.abs_diff(y).pow(2);
                    if d <= r * r && best.is_none_or(|b| (d, i) < b) {
                        best = Some((d, i));
                    }
                }
            }
        }
        best.map(|(_, i)| i)
    }
    /// Multi-source Dijkstra. Weight and exposure are separate so a detour
    /// can avoid a threatened gate without concealing the remaining risk.
    pub fn routes(&self, bases: &[usize], risk: &[i32]) -> Option<Routes> {
        self.routes_from(bases.iter().map(|&i| (i, 0)), risk)
    }

    /// Compare paths to several shelters in one pass. An exposed or weakly
    /// defended shelter may carry an initial penalty in equivalent cells.
    pub fn routes_from(
        &self,
        bases: impl ExactSizeIterator<Item = (usize, u16)>,
        risk: &[i32],
    ) -> Option<Routes> {
        let n = self.regions.len();
        if risk.len() != n || bases.len() > 256 || risk.iter().any(|&r| r < 0) {
            return None;
        }
        let mut open = BinaryHeap::new();
        let mut routes = Routes(vec![None; n]);
        for (i, penalty) in bases {
            let slot = routes.0.get_mut(i)?;
            let cost = u32::from(penalty);
            if slot.is_none_or(|v| cost < v.cost) {
                *slot = Some(Route {
                    cost,
                    distance: 0,
                    risk: 0,
                    from: i,
                });
                open.push(Reverse((cost, 0, 0, i)));
            }
        }
        while let Some(Reverse((cost, peak, dist, i))) = open.pop() {
            if routes
                .get(i)
                .is_none_or(|v| (cost, peak, dist) != (v.cost, v.risk, v.distance))
            {
                continue;
            }
            for e in &self.regions[i].links {
                let j = e.other;
                let dest = &self.regions[j];
                let length = u32::from(e.travel);
                let price = (risk[j] / 180).min(96) as u32;
                let extra = if dest.bridge {
                    5
                } else if dest.gate || e.width == 1 {
                    2
                } else {
                    0
                };
                let new = (
                    cost + length + price + extra,
                    peak.max(risk[j]),
                    dist + length,
                );
                if routes
                    .get(j)
                    .is_none_or(|old| new < (old.cost, old.risk, old.distance))
                {
                    routes.0[j] = Some(Route {
                        cost: new.0,
                        distance: new.2,
                        risk: new.1,
                        from: i,
                    });
                    open.push(Reverse((new.0, new.1, new.2, j)));
                }
            }
        }
        Some(routes)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Route {
    pub cost: u32,
    pub distance: u32,
    pub risk: i32,
    pub from: usize,
}
#[derive(Debug)]
pub struct Routes(Vec<Option<Route>>);
impl Routes {
    pub fn get(&self, i: usize) -> Option<Route> {
        self.0.get(i).copied().flatten()
    }
    pub fn reverse_path(&self, mut goal: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::from_fn(move || {
            let v = self.get(goal)?;
            let at = goal;
            goal = if v.from == goal { usize::MAX } else { v.from };
            Some(at)
        })
        .take(self.0.len())
    }
}

#[cfg(test)]
mod tests;
