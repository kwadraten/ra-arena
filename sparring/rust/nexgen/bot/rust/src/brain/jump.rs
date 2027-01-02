// SPDX-License-Identifier: GPL-3.0-only
//! Jump point search for land distances, firing approaches and movement.
//! Stop at edges whose legality cannot be inferred from occupancy. Partial
//! paths, other movement layers and exceptional first steps stay with A*.
use super::{fire::Exposure, ground::mid, situation, Pos, View};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashSet},
};

const NONE: u32 = u32::MAX;
const DELTA: [Pos; 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

struct Grid {
    adj: Vec<[u32; 8]>,
    mask: Vec<u8>,
    irregular: Vec<bool>,
    // For each incoming direction and legal-exit mask, cache forced
    // neighbors and the union of natural and forced successors.
    forced: [[u8; 256]; 8],
    successors: [[u8; 256]; 8],
}
impl Grid {
    fn make(
        cells: &[Pos],
        land: &[bool],
        flight: &[Vec<(usize, f64)>],
        edges: &[Vec<(usize, f64)>],
    ) -> Option<Box<Self>> {
        let n = cells.len();
        if n == 0 || n > 65_536 {
            return None;
        }
        let mut grid = Box::new(Self {
            adj: vec![[NONE; 8]; n],
            mask: vec![0; n],
            irregular: vec![false; n],
            forced: [[0; 256]; 8],
            successors: [[0; 256]; 8],
        });
        for i in 0..n {
            if !land[i] {
                continue;
            }
            let dir = |j: usize| {
                let diff = (cells[j].0 - cells[i].0, cells[j].1 - cells[i].1);
                DELTA.iter().position(|&d| d == diff)
            };
            let mut actual = 0u8;
            for &(j, cost) in &edges[i] {
                let d = dir(j)?;
                if cost
                    != if d & 1 == 0 {
                        1.
                    } else {
                        std::f64::consts::SQRT_2
                    }
                {
                    return None;
                }
                actual |= 1 << d;
            }
            for &(j, _) in &flight[i] {
                if !land[j] {
                    continue;
                }
                let d = dir(j)?;
                grid.adj[i][d] = j as u32;
                grid.mask[i] |= 1 << d;
            }
            if actual & !grid.mask[i] != 0 {
                return None;
            }
            // A slope or bridge may remove an edge between two open
            // cells. Stop pruning throughout its immediate neighborhood.
            if actual != grid.mask[i] {
                grid.irregular[i] = true;
                for &(j, _) in &flight[i] {
                    grid.irregular[j] = true;
                }
            }
        }
        for d in 0..8 {
            for m in 0..256 {
                let mut natural = 1u8 << d;
                let mut forced = 0u8;
                for side in [-1, 1] {
                    let bit = |turn: i32| 1u8 << ((d as i32 + side * turn) & 7);
                    if d & 1 != 0 {
                        natural |= bit(1);
                        if m as u8 & bit(3) == 0 {
                            forced |= bit(2)
                        }
                    } else if m as u8 & bit(2) == 0 {
                        forced |= bit(1)
                    }
                }
                grid.forced[d][m] = forced & m as u8;
                grid.successors[d][m] = (natural | forced) & m as u8;
            }
        }
        Some(grid)
    }
}

#[derive(Clone, Copy, Default)]
struct Label {
    stamp: u32,
    cost: f64,
    parent: usize,
    dir: usize,
}
#[derive(Clone, Copy, PartialEq)]
enum Output {
    Distance,
    Nearest,
    Path,
}

struct Work {
    open: Vec<bool>,
    mask: Vec<u8>,
    special: Vec<bool>,
    inactive: Vec<bool>,
    defended: bool,
    towers: Vec<(Pos, u64)>,
    goals: Vec<u32>,
    labels: Vec<Label>,
    stamp: u32,
    heap: BinaryHeap<Reverse<(u64, u64, Pos, usize)>>,
}
impl Work {
    fn new(g: &Grid, land: &[bool], blocked: &[i32]) -> Self {
        let n = land.len();
        let mut open = land.to_vec();
        let mut mask = g.mask.clone();
        for &j in blocked {
            let j = j as usize;
            open[j] = false;
            for (d, &k) in g.adj[j].iter().enumerate() {
                if k != NONE {
                    mask[k as usize] &= !(1 << ((d + 4) & 7));
                }
            }
        }
        Self {
            open,
            mask,
            special: g.irregular.clone(),
            inactive: g.irregular.clone(),
            defended: false,
            towers: vec![],
            goals: vec![0; n],
            labels: vec![Label::default(); n],
            stamp: 0,
            heap: BinaryHeap::new(),
        }
    }
    // Distance and firing queries alternate. Keep the terrain-only and
    // battery masks separate so a plain query need not discard the latter.
    fn select_mask(&mut self, defended: bool) {
        if defended != self.defended {
            std::mem::swap(&mut self.special, &mut self.inactive);
            self.defended = defended;
        }
    }
    // Only the envelope can be shared. Unit type, line of fire and
    // direction of motion are resolved by Exposure::segment for each edge.
    fn hazards(&mut self, v: &View, g: &Grid, e: Option<&Exposure>) -> bool {
        let batteries = e.map_or(&[][..], |x| x.towers.as_slice());
        if batteries.iter().any(|t| !(0.0..=96.).contains(&t.radius)) {
            return false;
        }
        self.select_mask(!batteries.is_empty());
        if batteries.is_empty() {
            return true;
        }
        if self
            .towers
            .iter()
            .copied()
            .eq(batteries.iter().map(|t| (t.origin, t.radius.to_bits())))
        {
            return true;
        }
        self.special.copy_from_slice(&g.irregular);
        self.towers.clear();
        for t in batteries {
            self.towers.push((t.origin, t.radius.to_bits()));
            let (x, y) = situation::grid((t.origin.0 as f64, t.origin.1 as f64));
            // Include sub-cell offsets, a whole transition and the cells
            // adjacent to a potentially restricted transition.
            let r = (t.radius + 0.125).ceil() as i32 + 4;
            for i in x - r..=x + r {
                for j in y - r..=y + r {
                    if let Some(&k) = v.w.nav.idx.get(&(i, j)) {
                        self.special[k as usize] = true
                    }
                }
            }
        }
        true
    }
    #[inline]
    fn stop(&self, g: &Grid, i: usize, d: usize) -> bool {
        self.special[i] || self.goals[i] == self.stamp || g.forced[d][self.mask[i] as usize] != 0
    }
    #[inline]
    fn straight(&self, g: &Grid, mut i: usize, d: usize) -> bool {
        while self.mask[i] & (1 << d) != 0 {
            i = g.adj[i][d] as usize;
            if self.stop(g, i, d) {
                return true;
            }
        }
        false
    }
    fn solve(
        &mut self,
        grid: &Grid,
        cells: &[Pos],
        start: usize,
        targets: impl Iterator<Item = usize>,
        limit: f64,
        cap: usize,
        output: Output,
        safe: impl Fn(usize, usize) -> bool,
    ) -> std::result::Result<Option<usize>, ()> {
        // The first edge starts at the exact unit position. Its restrictions
        // may differ from the cell center in any direction, even on a flat
        // grid. Keep the surrounding cells out of symmetry pruning.
        let mut reset = 0u8;
        if self.special[start] {
            for (d, &j) in grid.adj[start].iter().enumerate() {
                if j != NONE && !self.special[j as usize] {
                    self.special[j as usize] = true;
                    reset |= 1 << d;
                }
            }
        }
        let answer = self.expand(grid, cells, start, targets, limit, cap, output, safe);
        while reset != 0 {
            let d = reset.trailing_zeros() as usize;
            reset &= reset - 1;
            self.special[grid.adj[start][d] as usize] = false;
        }
        answer
    }
    fn expand(
        &mut self,
        grid: &Grid,
        cells: &[Pos],
        start: usize,
        targets: impl Iterator<Item = usize>,
        limit: f64,
        cap: usize,
        output: Output,
        safe: impl Fn(usize, usize) -> bool,
    ) -> std::result::Result<Option<usize>, ()> {
        if self.stamp == u32::MAX {
            self.goals.fill(0);
            self.labels.fill(Label::default());
            self.stamp = 0;
        }
        self.stamp += 1;
        self.heap.clear();
        let (mut lo, mut hi) = ((i32::MAX, i32::MAX), (i32::MIN, i32::MIN));
        for i in targets {
            if !self.open[i] {
                continue;
            }
            self.goals[i] = self.stamp;
            let p = cells[i];
            lo.0 = lo.0.min(p.0);
            lo.1 = lo.1.min(p.1);
            hi.0 = hi.0.max(p.0);
            hi.1 = hi.1.max(p.1);
        }
        if lo.0 > hi.0 {
            return Ok(None);
        }
        // Octile distance to the bounding box of the *accepted* goals.
        let lower = |(x, y): Pos| {
            let dx = (lo.0 - x).max(x - hi.0).max(0);
            let dy = (lo.1 - y).max(y - hi.1).max(0);
            dx.max(dy) as f64 + (std::f64::consts::SQRT_2 - 1.) * dx.min(dy) as f64
        };
        let mut visited = 0;
        self.labels[start] = Label {
            stamp: self.stamp,
            cost: 0.,
            parent: start,
            dir: 0,
        };
        self.heap.push(Reverse((0, 0, cells[start], start)));
        let mut nearest: Option<usize> = None;
        while let Some(Reverse((priority, bits, _, i))) = self.heap.pop() {
            // Keep the entire minimum layer when the endpoint itself is
            // needed. Symmetric paths can add the same lengths in different
            // orders. Delegate a tied endpoint to the ordered field.
            if let Some(j) = nearest {
                if f64::from_bits(priority) > self.labels[j].cost + 1e-8 {
                    break;
                }
            }
            let cost = f64::from_bits(bits);
            let mark = self.labels[i];
            if cost != mark.cost {
                continue;
            }
            if visited == cap {
                return Err(());
            }
            visited += 1;
            if self.goals[i] == self.stamp {
                if output != Output::Nearest {
                    return Ok(Some(i));
                }
                if nearest.is_some_and(|j| j != i) {
                    return Err(());
                }
                nearest = Some(i);
                continue;
            }
            let special = self.special[i];
            let mut dirs = if i == start || special {
                self.mask[i]
            } else {
                grid.successors[mark.dir][self.mask[i] as usize]
            };
            while dirs != 0 {
                let dir = dirs.trailing_zeros() as usize;
                dirs &= dirs - 1;
                let step = if dir & 1 == 0 {
                    1.
                } else {
                    std::f64::consts::SQRT_2
                };
                let mut j = i;
                let mut next = cost;
                // Accumulate the same cell costs used by the ordinary
                // search. A diagonal must also check its two axial rays.
                while self.mask[j] & (1 << dir) != 0 {
                    j = grid.adj[j][dir] as usize;
                    next += step;
                    if next > limit {
                        // Different equal-length paths can sum to adjacent
                        // f64 values. Leave boundary decisions to the
                        // original bounded search instead of widening max.
                        if self.goals[j] == self.stamp && next - limit < 1e-8 {
                            return Err(());
                        }
                        break;
                    }
                    if !special
                        && !self.stop(grid, j, dir)
                        && (dir & 1 == 0
                            || !(self.straight(grid, j, (dir + 1) & 7)
                                || self.straight(grid, j, (dir + 7) & 7)))
                    {
                        continue;
                    }
                    if self.labels[j].stamp == self.stamp && self.labels[j].cost <= next {
                        break;
                    }
                    let f = next + lower(cells[j]);
                    if f > limit + 1e-8 || special && !safe(i, j) {
                        break;
                    }
                    self.labels[j] = Label {
                        stamp: self.stamp,
                        cost: next,
                        parent: i,
                        dir,
                    };
                    self.heap
                        .push(Reverse((f.to_bits(), next.to_bits(), cells[j], j)));
                    break;
                }
            }
        }
        Ok(nearest)
    }

    fn recover(&self, grid: &Grid, cells: &[Pos], start: usize, mut j: usize) -> Vec<Pos> {
        let mut out = vec![];
        while j != start {
            let node = self.labels[j];
            let back = (node.dir + 4) & 7;
            while j != node.parent {
                out.push(mid(cells[j]));
                j = grid.adj[j][back] as usize;
            }
        }
        out.reverse();
        out
    }
}

// Paths owns one grid per published topology. Its work buffers also
// depend on the footprint mask. The bindings are the same as for fields.
#[derive(Default)]
pub(super) struct LandSearch {
    grid: std::sync::OnceLock<Option<Box<Grid>>>,
    work: Option<Box<Work>>,
}
impl LandSearch {
    pub(super) fn invalidate(&mut self, topology: bool) {
        if topology {
            self.grid.take();
        }
        self.work = None;
    }
}

struct Hit {
    cost: f64,
    goal: Pos,
    path: Vec<Pos>,
}

// Ok(None) means the goal is unreachable within the requested limit.
// Err(()) delegates unsupported cases and near-boundary calls.
fn query(
    v: &View,
    from: Pos,
    targets: impl Iterator<Item = usize>,
    e: Option<&Exposure>,
    limit: f64,
    cap: usize,
    output: Output,
) -> std::result::Result<Option<Hit>, ()> {
    let origin = situation::grid((from.0 as f64, from.1 as f64));
    let start = *v.w.nav.idx.get(&origin).ok_or(())? as usize;
    if limit.is_nan()
        || limit < 0.
        || !v.w.ground.land[start]
        || v.snap.footprint().contains(&origin)
    {
        return Err(());
    }
    let w = v.w;
    let g = &w.ground;
    let mut paths = v.paths.borrow_mut();
    let LandSearch { grid, work } = &mut paths.jump;
    let grid = grid
        .get_or_init(|| Grid::make(&w.nav.cells, &g.land, &g.flight, &g.edges))
        .as_deref()
        .ok_or(())?;
    let search = work.get_or_insert_with(|| Box::new(Work::new(grid, &g.land, v.snap.obstacles())));
    if !search.hazards(v, grid, e) {
        return Err(());
    }

    let safe = |i: usize, j: usize| {
        g.edges[i].iter().any(|&(k, _)| j == k)
            && e.is_none_or(|t| {
                t.segment(
                    if i == start {
                        from
                    } else {
                        mid(w.nav.cells[i])
                    },
                    mid(w.nav.cells[j]),
                )
            })
    };
    let Some(goal) = search.solve(grid, &w.nav.cells, start, targets, limit, cap, output, safe)?
    else {
        return Ok(None);
    };
    let cost = search.labels[goal].cost;
    let route = if output == Output::Path {
        search.recover(grid, &w.nav.cells, start, goal)
    } else {
        vec![]
    };
    Ok(Some(Hit {
        cost,
        goal: w.nav.cells[goal],
        path: route,
    }))
}

pub(super) fn distance(
    v: &View,
    from: Pos,
    goals: &HashSet<usize>,
    limit: f64,
) -> std::result::Result<f64, ()> {
    query(
        v,
        from,
        goals.iter().copied(),
        None,
        limit,
        usize::MAX,
        Output::Distance,
    )
    .map(|p| p.map_or(f64::INFINITY, |hit| hit.cost))
}

pub(super) fn nearest(
    v: &View,
    from: Pos,
    goals: &HashSet<usize>,
    limit: f64,
) -> Result<Option<(f64, Pos)>, ()> {
    query(
        v,
        from,
        goals.iter().copied(),
        None,
        limit,
        usize::MAX,
        Output::Nearest,
    )
    .map(|answer| answer.map(|hit| (hit.cost, hit.goal)))
}

pub(super) struct Route<'a> {
    pub from: Pos,
    pub goal: (f64, f64),
    pub stop: f64,
    pub ends: Option<&'a HashSet<Pos>>,
    pub limit: f64,
    pub cap: usize,
}

impl Route<'_> {
    pub(super) fn search(&self, v: &View, e: Option<&Exposure>) -> Result<Option<Vec<Pos>>, ()> {
        let Self {
            from,
            goal,
            stop,
            ends,
            limit,
            cap,
        } = *self;
        if !(0.0..=96.).contains(&stop) || !goal.0.is_finite() || !goal.1.is_finite() {
            return Err(());
        }
        let index = |p: &Pos| v.w.nav.idx.get(p).map(|&k| k as usize);
        let answer = if let Some(targets) = ends {
            query(
                v,
                from,
                targets.iter().filter_map(index),
                e,
                limit,
                cap,
                Output::Path,
            )?
        } else {
            let x = (goal.0 / 256.).floor() as i32;
            let y = (goal.1 / 256.).floor() as i32;
            let r = stop.ceil() as i32 + 1;
            let points = (x.saturating_sub(r)..=x.saturating_add(r))
                .flat_map(|i| (y.saturating_sub(r)..=y.saturating_add(r)).map(move |j| (i, j)))
                .filter(|&p| {
                    let q = mid(p);
                    (situation::cells(goal, (q.0 as f64, q.1 as f64)) - stop).max(0.) <= 0.5
                })
                .filter_map(|p| index(&p));
            query(v, from, points, e, limit, cap, Output::Path)?
        };
        Ok(answer.map(|p| p.path))
    }

    // Callers may impose stricter rules than the common grid. Accept a
    // route only if every edge satisfies them. A rejected shortcut cannot
    // establish that there is no safe alternative.
    pub(super) fn checked(
        &self,
        v: &View,
        valid: impl Fn(Pos, Pos) -> bool,
    ) -> Result<Option<Vec<Pos>>, ()> {
        let Some(path) = self.search(v, None)? else {
            return Ok(None);
        };
        let mut previous = self.from;
        for &next in &path {
            if !valid(previous, next) {
                return Err(());
            }
            previous = next;
        }
        Ok(Some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Three rows of four cells. The actual graph may omit one directed
    // edge even though both cells are ordinary land in the flight graph.
    fn plain() -> (Vec<Pos>, Vec<Vec<(usize, f64)>>) {
        let cells: Vec<Pos> = (0..12).map(|i| (i % 4, i / 4)).collect();
        let edges = cells
            .iter()
            .map(|&(x, y)| {
                DELTA
                    .iter()
                    .filter_map(|&(dx, dy)| {
                        let j = cells.iter().position(|&q| q == (x + dx, y + dy))?;
                        Some((j, (dx as f64).hypot(dy as f64)))
                    })
                    .collect()
            })
            .collect();
        (cells, edges)
    }

    #[test]
    fn jump_respects_first_edge_and_restores_neighbor_marks() {
        let (cells, edges) = plain();
        let land = [true; 12];
        let g = Grid::make(&cells, &land, &edges, &edges).unwrap();
        let mut w = Work::new(&g, &land, &[]);
        w.special[4] = true;
        let initial = w.special.clone();
        let result = w.solve(
            &g,
            &cells,
            4,
            [7].into_iter(),
            4.,
            12000,
            Output::Path,
            |i, j| (i, j) != (4, 5),
        );
        let goal = result.unwrap().unwrap();
        let path = w.recover(&g, &cells, 4, goal);
        assert!((w.labels[goal].cost - 1. - 2. * std::f64::consts::SQRT_2).abs() < 1e-10);
        assert_eq!(
            w.solve(
                &g,
                &cells,
                4,
                [5].into_iter(),
                1.,
                1,
                Output::Path,
                |_, _| true
            ),
            Err(())
        );
        assert_eq!(path.len(), 3);
        assert_ne!(path[0], mid(cells[5]));
        assert_eq!(path.last(), Some(&mid(cells[7])));
        assert_eq!(w.special, initial);
        let next = w.solve(
            &g,
            &cells,
            4,
            [5].into_iter(),
            1.,
            12000,
            Output::Path,
            |_, _| true,
        );
        assert_eq!(next, Ok(Some(5)));
        let below = f64::from_bits(1f64.to_bits() - 1);
        assert_eq!(
            w.solve(
                &g,
                &cells,
                4,
                [5].into_iter(),
                below,
                12000,
                Output::Path,
                |_, _| true
            ),
            Err(())
        );
        assert_eq!(w.special, initial);
    }

    #[test]
    fn jump_checks_irregular_transitions_and_occupied_goals() {
        let (cells, flight) = plain();
        let mut edges = flight.clone();
        edges[5].retain(|&(i, _)| i != 6);
        let land = [true; 12];
        let g = Grid::make(&cells, &land, &flight, &edges).unwrap();
        let mut w = Work::new(&g, &land, &[7]);
        let safe = |i: usize, j| edges[i].iter().any(|&(k, _)| k == j);
        assert_eq!(
            w.solve(
                &g,
                &cells,
                5,
                [6].into_iter(),
                1.,
                12000,
                Output::Path,
                safe
            ),
            Ok(None)
        );
        assert_eq!(
            w.solve(
                &g,
                &cells,
                6,
                [7].into_iter(),
                3.,
                12000,
                Output::Path,
                safe
            ),
            Ok(None)
        );
        assert_eq!(
            w.solve(
                &g,
                &cells,
                6,
                [5, 7].into_iter(),
                1.,
                12000,
                Output::Path,
                safe
            ),
            Ok(Some(5))
        );
        edges[4].push((7, 3.));
        assert!(Grid::make(&cells, &land, &flight, &edges).is_none());
    }

    // All occupancy masks on the small grid. Compare to all-pairs shortest
    // paths independently of heap order, pruning and parent reconstruction.
    #[test]
    fn jump_matches_all_pairs_on_tiny_grids() {
        let (cells, edges) = plain();
        let land = [true; 12];
        let grid = Grid::make(&cells, &land, &edges, &edges).unwrap();
        for mask in 0u16..(1 << 12) {
            let blocked: Vec<i32> = (0..12).filter(|i| mask & (1 << i) != 0).collect();
            let mut sheet = [[f64::INFINITY; 12]; 12];
            let open = |i: usize| mask & (1 << i) == 0;
            for i in (0..12).filter(|&i| open(i)) {
                sheet[i][i] = 0.;
                for &(j, cost) in &edges[i] {
                    if open(j) {
                        sheet[i][j] = cost;
                    }
                }
            }
            for k in 0..12 {
                for i in 0..12 {
                    for j in 0..12 {
                        sheet[i][j] = sheet[i][j].min(sheet[i][k] + sheet[k][j]);
                    }
                }
            }
            let mut w = Work::new(&grid, &land, &blocked);
            for i in (0..12).filter(|&i| open(i)) {
                for (j, &cost) in sheet[i].iter().enumerate() {
                    let end = w
                        .solve(
                            &grid,
                            &cells,
                            i,
                            [j].into_iter(),
                            f64::INFINITY,
                            12,
                            Output::Path,
                            |_, _| true,
                        )
                        .unwrap();
                    assert_eq!(
                        end,
                        cost.is_finite().then_some(j),
                        "mask={mask} from={i} to={j}"
                    );
                    if let Some(goal) = end {
                        assert!((w.labels[goal].cost - cost).abs() < 1e-10);
                    }
                }
            }
        }
    }

    #[test]
    fn jump_defers_equal_goals_when_the_cell_matters() {
        let (cells, edges) = plain();
        let land = [true; 12];
        let g = Grid::make(&cells, &land, &edges, &edges).unwrap();
        let mut w = Work::new(&g, &land, &[]);
        let mut nearest = |goals: [usize; 2]| {
            w.solve(
                &g,
                &cells,
                4,
                goals.into_iter(),
                10.,
                128,
                Output::Nearest,
                |_, _| true,
            )
        };
        assert_eq!(nearest([0, 8]), Err(()));
        assert_eq!(nearest([8, 0]), Err(()));
        assert_eq!(nearest([0, 7]), Ok(Some(0)));
        assert_eq!(nearest([7, 7]), Ok(Some(7)));
        assert_eq!(nearest([4, 8]), Ok(Some(4)));
    }

    #[test]
    fn jump_keeps_battery_exceptions_out_of_plain_queries() {
        let (cells, flight) = plain();
        let mut edges = flight.clone();
        edges[0].retain(|&(j, _)| j != 1);
        let land = [true; 12];
        let g = Grid::make(&cells, &land, &flight, &edges).unwrap();
        let mut w = Work::new(&g, &land, &[]);
        assert!(!g.irregular[11]);
        w.select_mask(true);
        w.special[11] = true;
        let covered = w.special.clone();
        for _ in 0..2 {
            w.select_mask(false);
            assert_eq!(w.special, g.irregular);
            w.select_mask(true);
            assert_eq!(w.special, covered);
        }
        let refreshed = Work::new(&g, &land, &[7]);
        assert_eq!(refreshed.special, g.irregular);
        assert!(refreshed.towers.is_empty());
    }
}
