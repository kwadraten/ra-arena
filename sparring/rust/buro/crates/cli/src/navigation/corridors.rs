//! Distinct strategic ground approaches, using the organizer's static
//! topography. The tactical router checks changing obstacles at execution.
use super::*;
use std::cell::OnceCell;
mod entrances;
mod slope;
pub use entrances::Perimeter;
pub use slope::Slope;
// Operational escort, control and staging routes have a separate namespace.
pub const TASK_ROUTE: usize = 1 << 16;

const LIMIT: usize = 36000;
/// Frames between two looks at a map that is still being explored.
const SURVEY: u32 = 768;
const MAX_PATH: usize = 1536;
#[derive(Debug)]
pub struct Lane {
    pub entry: Option<Cell>,
    pub cells: Vec<Cell>,
    pub length: u32,
    pub bridges: usize,
}
impl Lane {
    pub fn nearest(&self, p: Cell) -> usize {
        self.cells
            .iter()
            .enumerate()
            .min_by_key(|(_, q)| q.d(p))
            .map_or(0, |(i, _)| i)
    }
    pub fn home_edge(&self, distance: usize) -> Cell {
        self.cells[distance.min(self.cells.len() / 3)]
    }
    pub fn outside(&self, center: Cell, radius: i32) -> Cell {
        let n = self.nearest(center);
        self.cells[..=n]
            .iter()
            .rev()
            .copied()
            .find(|p| p.d(center) >= radius * radius)
            .unwrap_or(self.cells[0])
    }
    /// Stay on the assigned side through the contested part of the map.
    pub fn leg(&self, from: Cell, dest: Cell) -> Cell {
        if from.d(dest) <= 144 {
            return dest;
        }
        let end = self.nearest(dest);
        let start = self.nearest(from);
        if end.abs_diff(start) <= 12 {
            return dest;
        }
        let n = if end > start {
            (start + 13).min(end)
        } else {
            start.saturating_sub(13).max(end)
        };
        let pick = self.cells[n];
        if from.d(pick) > from.d(dest) * 2 || self.cells[start].d(from) > 32 * 32 {
            dest
        } else {
            pick
        }
    }
    fn diagnostic(&self) -> serde_json::Value {
        serde_json::json!({"length10":self.length,"bridges":self.bridges,"entry":self.entry.map(|p| [p.0,p.1]),
            "path":self.cells.iter().enumerate().filter(|(i,_)| i%6==0 || i+1==self.cells.len())
            .map(|(_,p)|[p.0,p.1]).collect::<Vec<_>>()})
    }
}
#[derive(Default)]
pub struct Network {
    perimeter: Perimeter,
    endpoints: Option<(Cell, Cell)>,
    /// Without a supplied map the ground known so far has to do.
    live: bool,
    pub lanes: Vec<Lane>,
    pub expanded: usize,
    at: u32,
    checked: Vec<Probe>,
}
impl Network {
    // All terrain-dependent decisions of the solver go through open(), even
    // failed anchor and neighbour tests. With identical inputs, the same
    // decisions visit the same cells in the same order. A cell never read by
    // that search cannot be the first difference in a new search.
    fn reusable(&self, g: &Geography, home: Cell, target: Cell, perimeter: &Perimeter) -> bool {
        !self.checked.is_empty()
            && self.endpoints == Some((home, target))
            && &self.perimeter == perimeter
            && self
                .checked
                .iter()
                .all(|v| Solver::read_open(g, v.at) == v.ground)
    }

    /// The same ways over the ground explored so far. Unknown cells count as
    /// open but dear, and a longer look at the map redraws the ways. Ways that
    /// barely change are kept, since a column may be on them.
    pub fn refresh(
        &mut self,
        g: &Geography,
        home: Cell,
        target: Cell,
        now: u32,
        perimeter: Perimeter,
    ) -> bool {
        if g.has_terrain() {
            return self.update(g, home, target, now, perimeter);
        }
        let moved = self
            .endpoints
            .is_none_or(|(a, b)| a.d(home) >= 100 || b.d(target) >= 196);
        if !moved && now.saturating_sub(self.at) < SURVEY {
            return false;
        }
        if self.reusable(g, home, target, &perimeter) {
            self.at = now;
            return false;
        }
        let mut next = Self {
            live: true,
            checked: std::mem::take(&mut self.checked),
            ..Default::default()
        };
        next.update(g, home, target, now, perimeter);
        let same = !moved
            && next.lanes.len() == self.lanes.len()
            && next.lanes.iter().zip(&self.lanes).all(|(a, b)| {
                a.cells
                    .iter()
                    .step_by(4)
                    .all(|p| b.cells.iter().any(|q| q.d(*p) <= 9))
            });
        if same {
            // The tolerance above keeps the old lanes and endpoints. Never
            // credit a nearby but different request to the retained key.
            if self.endpoints == next.endpoints && self.perimeter == next.perimeter {
                self.checked = next.checked;
            }
            self.at = now;
            return false;
        }
        *self = next;
        true
    }
    pub fn update(
        &mut self,
        g: &Geography,
        home: Cell,
        target: Cell,
        now: u32,
        perimeter: Perimeter,
    ) -> bool {
        if self.endpoints.is_some_and(|(a, b)| {
            a.d(home) < 100 && b.d(target) < 196 && self.perimeter == perimeter
        }) || (self.endpoints.is_some_and(|(a, _)| a.d(home) < 256)
            && now.saturating_sub(self.at) < 384)
        {
            return false;
        }
        self.at = now;
        self.perimeter = perimeter;
        self.endpoints = Some((home, target));
        self.lanes.clear();
        self.checked.clear();
        self.expanded = 0;
        if !(g.has_terrain() || self.live) || home.d(target) < 225 {
            return true;
        }
        let mut solver = Solver::new(g);
        self.solve(&mut solver, home, target);
        self.expanded = solver.expanded;
        if !g.has_terrain() {
            solver.remember(&mut self.checked);
        }
        true
    }
    fn solve(&mut self, solver: &mut Solver, home: Cell, target: Cell) {
        let (Some(src), Some(goal)) = (solver.anchor(home), solver.anchor(target)) else {
            return;
        };
        if src.d(goal) >= 36 * 36 {
            let routes = solver.entrances(src, goal, &self.perimeter);
            if routes.len() >= 2 {
                self.lanes = routes;
                return;
            }
            // Open plains still benefit from separated flanks.
        }
        let Some(first) = solver.search(src, goal, LIMIT / 2 + solver.expanded) else {
            return;
        };
        let length = first.length;
        let spread = (first.cells.len() / 9).clamp(5, 13) as i32;
        self.lanes.push(first);
        while solver.expanded < LIMIT {
            solver.penalize(self.lanes.last().unwrap(), spread);
            let Some(next) = solver.search(src, goal, LIMIT) else {
                break;
            };
            if next.length * 10 > length * 17
                || !self.lanes.iter().all(|prev| separate(prev, &next, spread))
            {
                break;
            }
            self.lanes.push(next);
        }
    }
    pub fn diagnostic(&self) -> serde_json::Value {
        serde_json::json!({"expanded":self.expanded,"radius":self.perimeter.radius,"lanes":self.lanes.iter().map(Lane::diagnostic).collect::<Vec<_>>()})
    }
}
fn separate(prev: &Lane, other: &Lane, spread: i32) -> bool {
    let radius = (spread * 2 / 3).max(3);
    let mut count = 0;
    for p in other
        .cells
        .iter()
        .skip(4)
        .take(other.cells.len().saturating_sub(8))
        .step_by(2)
    {
        if prev.cells.iter().all(|q| q.d(*p) >= radius * radius) {
            count += 2;
        }
    }
    count >= other.cells.len().div_ceil(5).max(6)
}

type Ground = Option<(u8, i8, u32)>;
type TerrainCache = Vec<OnceCell<Vec<OnceCell<Ground>>>>;

struct Probe {
    at: Cell,
    ground: Ground,
}

struct Solver<'a> {
    map: &'a Geography,
    costs: Vec<u32>,
    via: Vec<u8>,
    bias: Vec<u8>,
    penalty: Vec<u8>,
    changed: Vec<usize>,
    terrain: TerrainCache,
    expanded: usize,
}
impl<'a> Solver<'a> {
    fn new(map: &'a Geography) -> Self {
        Self {
            map,
            costs: vec![u32::MAX; N],
            via: vec![0; N],
            bias: vec![0; N],
            penalty: Vec::new(),
            changed: Vec::new(),
            terrain: vec![OnceCell::new(); SIDE],
            expanded: 0,
        }
    }
    fn remember(&self, checked: &mut Vec<Probe>) {
        for (y, slot) in self.terrain.iter().enumerate() {
            let Some(row) = slot.get() else { continue };
            for (x, square) in row.iter().enumerate() {
                if let Some(&ground) = square.get() {
                    checked.push(Probe {
                        at: Cell(x as i32, y as i32),
                        ground,
                    });
                }
            }
        }
    }
    fn open(&self, p: Cell) -> Ground {
        // 同一次求解共享不可变地形，按需分配访问过的行，同时缓存不可通行格。
        let i = index(p)?;
        let row = self.terrain[i / SIDE].get_or_init(|| vec![OnceCell::new(); SIDE]);
        *row[i % SIDE].get_or_init(|| Self::read_open(self.map, p))
    }
    fn read_open(map: &Geography, p: Cell) -> Ground {
        if !map.atlas.inside(p) {
            return None;
        }
        let (flags, z, _) = map.surface(p)?;
        if !map.has_terrain() {
            return if !map.has_observed_terrain(p) {
                (map.atlas.within_rim(p) && !map.outside(p)).then_some((0, 0, 13))
            } else if map.walk(p) && !map.obstruction(p) {
                Some((0, 0, 10))
            } else {
                None
            };
        }
        let Pass::Open(w) = pass(Mode::Track, flags, None, true) else {
            return None;
        };
        Some((flags, z, w))
    }
    fn anchor(&self, a: Cell) -> Option<Cell> {
        (-4..=4)
            .flat_map(|x| (-4..=4).map(move |y| shift(a, (x, y))))
            .filter(|&p| self.open(p).is_some())
            .min_by_key(|p| (a.d(*p), *p))
    }
    fn penalize(&mut self, lane: &Lane, radius: i32) {
        self.penalty.resize(N, 0);
        let end = (lane.cells.len() / 8).clamp(3, 10);
        for &p in lane
            .cells
            .iter()
            .skip(end)
            .take(lane.cells.len().saturating_sub(2 * end))
            .step_by(2)
        {
            for x in -radius..=radius {
                for y in -radius..=radius {
                    let Some(i) = index(shift(p, (x, y))) else {
                        continue;
                    };
                    let v =
                        ((radius * radius - x * x - y * y).max(0) * 28 / (radius * radius)) as u8;
                    if v > self.penalty[i] {
                        if self.penalty[i] == 0 {
                            self.changed.push(i);
                        }
                        self.penalty[i] = v;
                    }
                }
            }
        }
        // 单条路线内取最大值，跨路线饱和相加，只清理本次写过的格。
        for i in self.changed.drain(..) {
            self.bias[i] = self.bias[i].saturating_add(self.penalty[i]);
            self.penalty[i] = 0;
        }
    }

    fn search(&mut self, src: Cell, goal: Cell, limit: usize) -> Option<Lane> {
        self.search_outside(src, goal, limit, None)
    }
    fn search_outside(
        &mut self,
        src: Cell,
        goal: Cell,
        limit: usize,
        exclude: Option<(Cell, i32)>,
    ) -> Option<Lane> {
        self.costs.fill(u32::MAX);
        self.costs[index(src)?] = 0;
        let mut queue = BinaryHeap::from([Reverse((octile(src, goal), 0, src, 0))]);
        while self.expanded < limit {
            let Reverse((_, _, p, g)) = queue.pop()?;
            if self.costs[index(p)?] != g {
                continue;
            }
            self.expanded += 1;
            if p == goal {
                return self.trace(src, goal);
            }
            for (q, i, cost) in self.steps(p).into_iter().flatten() {
                if exclude.is_some_and(|(center, r2)| q.d(center) < r2) {
                    continue;
                }
                let j = index(q)?;
                let value = g + cost + u32::from(self.bias[j]);
                if value >= self.costs[j] {
                    continue;
                }
                self.costs[j] = value;
                self.via[j] = i as u8;
                let h = octile(q, goal);
                queue.push(Reverse((value + h, h, q, value)));
            }
        }
        None
    }
    fn trace(&self, src: Cell, mut p: Cell) -> Option<Lane> {
        let mut cells = Vec::new();
        let mut length = 0;
        let mut bridges = 0;
        while cells.len() < MAX_PATH {
            cells.push(p);
            if p == src {
                cells.reverse();
                return Some(Lane {
                    entry: None,
                    cells,
                    length,
                    bridges,
                });
            }
            let k = self.via[index(p)?] as usize;
            let (dx, dy) = DIRS[k];
            let (flags, _, factor) = self.open(p)?;
            bridges += usize::from(flags & 8 != 0);
            length += factor * if k < 4 { 10 } else { 14 } / 10;
            p = shift(p, (-dx, -dy));
        }
        None
    }
}

/// A simultaneous start-to-field race uses resolved terrain only, never
/// current opponents. Unknown terrain stays uncertain in the budget.
pub fn distances(map: &Geography, starts: &[Cell], fields: &[Cell]) -> Vec<Option<u32>> {
    if !map.has_terrain() {
        return fields
            .iter()
            .map(|&p| starts.iter().map(|&s| octile(s, p)).min())
            .collect();
    }
    let mut distance = vec![u32::MAX; N];
    let mut open = BinaryHeap::new();
    let step = |p: Cell| {
        if !map.atlas.inside(p) {
            return None;
        }
        let (f, z, _) = map.surface(p)?;
        let Pass::Open(k) = pass(Mode::Track, f, None, true) else {
            return None;
        };
        Some((f, z, k))
    };
    for &p in starts {
        for dx in -1..=1 {
            for dy in -1..=1 {
                let q = shift(p, (dx, dy));
                if let Some(i) = index(q)
                    && step(q).is_some()
                {
                    distance[i] = octile(q, p);
                    open.push(Reverse((distance[i], q)));
                }
            }
        }
    }
    let mut count = 0;
    while let Some(Reverse((d, p))) = open.pop() {
        if count >= LIMIT {
            break;
        }
        if index(p).is_none_or(|i| distance[i] != d) {
            continue;
        }
        let Some((here, z, _)) = step(p) else {
            continue;
        };
        count += 1;
        let mut open_side = [false; 4];
        for (k, &(x, y)) in DIRS.iter().enumerate() {
            let q = shift(p, (x, y));
            let Some((flags, h, w)) = step(q) else {
                continue;
            };
            if (here | flags) & 8 == 0 && z.abs_diff(h) > 1 {
                continue;
            }
            if k < 4 {
                open_side[k] = true
            } else if !open_side[usize::from(x < 0) * 2] || !open_side[1 + usize::from(y < 0) * 2] {
                continue;
            }
            let Some(i) = index(q) else { continue };
            let next = d + w * if k < 4 { 10 } else { 14 } / 10;
            if next < distance[i] {
                distance[i] = next;
                open.push(Reverse((next, q)))
            }
        }
    }
    fields
        .iter()
        .map(|&p| index(p).map(|i| distance[i]).filter(|&d| d != u32::MAX))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn board(rows: Vec<[i32; 5]>) -> Geography {
        let mut map = Geography::default();
        map.atlas.map_hash = "m".repeat(64);
        map.atlas.rules_hash = "b".repeat(64);
        let value = json!({"schema":1,"source":map.atlas.map_hash,"rules":map.atlas.rules_hash,"theater":"TEST","rows":rows});
        map.import(&value).unwrap();
        map
    }
    #[test]
    fn sparse_penalty_matches_dense_accumulation() {
        let map = board(vec![[16, 5, 58, 65, 0]]);
        let mut solver = Solver::new(&map);
        let mut expected = vec![0u8; N];
        for x in [0, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 503] {
            let lane = Lane {
                entry: None,
                cells: (x..x + 9).map(|i| Cell(i, 16)).collect(),
                length: 80,
                bridges: 0,
            };
            solver.penalize(&lane, 5);
            for y in 11..=21 {
                for px in (x - 2).max(0)..=(x + 10).min(511) {
                    let p = Cell(px, y);
                    let d = p.d(lane.cells[3]).min(p.d(lane.cells[5]));
                    let v = ((25 - d).max(0) * 28 / 25) as u8;
                    let i = index(p).unwrap();
                    expected[i] = expected[i].saturating_add(v);
                }
            }
            assert!(solver.changed.is_empty());
            assert!(solver.bias == expected);
        }
        assert!(solver.penalty.iter().all(|&v| v == 0));
    }
    #[test]
    fn single_corridor_has_no_parallel_lane() {
        let map = board(vec![[16, 5, 58, 65, 0]]);
        let mut n = Network::default();
        assert!(n.update(&map, Cell(5, 16), Cell(62, 16), 0, Default::default()));
        assert_eq!(n.lanes.len(), 1);
        assert!(n.checked.is_empty());
        assert!(!n.update(&map, Cell(5, 16), Cell(62, 16), 640, Default::default()));
    }
    fn live_strip(map: &mut Geography, frame: u32, tree: Option<Cell>) {
        let terrain = tree
            .map(|Cell(x, y)| json!({"x":x,"y":y,"kind":0,"object":"TREE01"}))
            .into_iter()
            .collect::<Vec<_>>();
        let view = json!({
            "tick":frame/16,"frame":frame,"rally":[5,16],"units":[],"buildings":[],
            "enemies":[],"actions":[],"production":[],"neutralBuildings":[],
            "exploredTerrain":[{"x":5,"y":16,"cells":"g".repeat(25)}],"terrain":terrain
        });
        map.update(&crate::world::World::read(&view).unwrap());
    }
    #[test]
    fn live_survey_rechecks_blocked_cells_and_preserves_the_refresh_clock() {
        let mut map = Geography::default();
        let mut n = Network::default();
        let mut reference = Network::default();
        let (a, b) = (Cell(5, 16), Cell(29, 16));
        let gap = Some(Cell(17, 16));
        let p = Perimeter::default();
        for (frame, tree, reusable, changed, open) in [
            (0, None, false, true, true),
            (SURVEY, Some(Cell(100, 100)), true, false, true),
            (SURVEY + 16, gap, false, false, true),
            (2 * SURVEY, gap, false, true, false),
            (3 * SURVEY, gap, true, false, false),
            (4 * SURVEY, None, false, true, true),
        ] {
            live_strip(&mut map, frame, tree);
            assert_eq!(n.reusable(&map, a, b, &p), reusable, "{frame} {tree:?}");
            reference.checked.clear();
            assert_eq!(
                reference.refresh(&map, a, b, frame, Default::default()),
                changed,
                "reference {frame}"
            );
            assert_eq!(
                n.refresh(&map, a, b, frame, Default::default()),
                changed,
                "{frame}"
            );
            assert_eq!(n.at, reference.at, "{frame}");
            assert_eq!(n.diagnostic(), reference.diagnostic(), "{frame}");
            assert_eq!(n.lanes.len(), usize::from(open), "{frame}");
            if open {
                let expected: Vec<_> = (5..=29).map(|x| Cell(x, 16)).collect();
                assert_eq!(n.lanes[0].cells, expected, "{frame}");
            }
        }
    }
    #[test]
    fn retained_nearby_lanes_do_not_certify_a_different_request() {
        let mut map = Geography::default();
        live_strip(&mut map, 0, None);
        let (a, b) = (Cell(5, 16), Cell(29, 16));
        for (home, goal, radius) in [(Cell(6, 16), b, 0), (a, Cell(28, 16), 0), (a, b, 16)] {
            let mut n = Network::default();
            assert!(n.refresh(&map, a, b, 0, Default::default()));
            let mut other = Perimeter::default();
            if radius != 0 {
                other.radius = radius;
            }
            assert!(
                !n.reusable(&map, home, goal, &other),
                "{home:?} {goal:?} {radius}"
            );
            assert!(!n.refresh(&map, home, goal, SURVEY, other));
            assert_eq!(n.endpoints, Some((a, b)));
            assert!(n.checked.is_empty());
            assert!(!n.refresh(&map, a, b, 2 * SURVEY, Default::default()));
            assert!(n.reusable(&map, a, b, &Default::default()));
        }
    }
    #[test]
    fn explored_ground_is_enough_for_two_ways() {
        // A wall with a gap at each end, seen only in the middle.
        let mut view = json!({"tick":1,"frame":16,"rally":[30,60],"units":[],"buildings":[],
            "enemies":[],"actions":[],"production":[],"terrain":[],"exploredTerrain":[],
            "neutralBuildings":[],"maxOrdersPerStep":64,
            "economy":{"credits":0,"powerOutput":0,"powerDrain":0}});
        let rows = (48..73)
            .map(|y| json!({"x":55,"y":y,"cells":"33"}))
            .collect::<Vec<_>>();
        view["exploredTerrain"] = rows.into();
        let w = crate::world::World::read(&view).unwrap();
        let mut map = Geography::default();
        // A diamond that is 70 cells across.
        map.atlas.rim = Some((70, 60));
        map.update(&w);
        assert!(!map.walk(Cell(55, 60)), "the wall is known");
        let mut n = Network::default();
        let (a, b) = (Cell(30, 60), Cell(87, 60));
        assert!(n.refresh(&map, a, b, 0, Default::default()));
        assert!(n.lanes.len() >= 2, "{}", n.lanes.len());
        for lane in &n.lanes {
            assert!(
                lane.cells
                    .iter()
                    .all(|p| p.0 != 55 || !(48..73).contains(&p.1))
            );
        }
        // Nothing new was seen, so nothing is redrawn.
        assert!(n.reusable(&map, a, b, &Default::default()));
        assert!(!n.refresh(&map, a, b, 5_000, Default::default()));
        assert!(!n.refresh(&map, a, b, 5_100, Default::default()));
    }

    #[test]
    fn a_dark_strip_at_the_shore_is_no_way_once_someone_stood_there() {
        // The wall reaches from the bottom nearly to the rim of the diamond.
        // Whether the last cells are part of the map shows only on the spot.
        let look = |tick: i32, scout: bool, edged: bool, map: &mut Geography| {
            let mut rows = (23..90)
                .map(|y| json!({"x":55,"y":y,"cells":"33"}))
                .collect::<Vec<_>>();
            let mut units = json!([]);
            if scout {
                rows.extend((21..24).map(|y| json!({"x":53,"y":y,"cells":"00"})));
                units = json!([{"id":"u1","type":"FV","category":"vehicle","x":54,"y":22,"health":100}]);
            }
            let view = json!({"tick":tick,"frame":tick*16,"rally":[30,60],"units":units,
                "buildings":[],"enemies":[],"actions":[],"production":[],"terrain":[],
                "exploredTerrain":rows,"neutralBuildings":[],"maxOrdersPerStep":64});
            map.edged = edged;
            map.update(&crate::world::World::read(&view).unwrap());
        };
        let (a, b) = (Cell(30, 60), Cell(87, 60));
        let ways = |scout: bool, edged: bool| {
            let mut map = Geography::default();
            map.atlas.rim = Some((70, 60));
            look(1, scout, edged, &mut map);
            let mut n = Network::default();
            n.refresh(&map, a, b, 0, Default::default());
            n.lanes
                .iter()
                .filter(|l| l.cells.iter().any(|p| p.0 == 55 && p.1 < 23))
                .count()
        };
        assert!(ways(false, true) > 0, "nobody knows yet");
        assert!(ways(true, false) > 0, "switched off");
        assert_eq!(ways(true, true), 0);
    }

    #[test]
    fn open_flanks_are_distinct_and_have_forward_waypoints() {
        let map = board((1..36).map(|y| [y, 1, 68, 65, 0]).collect());
        let mut n = Network::default();
        let (a, b) = (Cell(5, 18), Cell(62, 18));
        n.update(&map, a, b, 0, Default::default());
        assert!(n.lanes.len() >= 3);
        let ys = n
            .lanes
            .iter()
            .map(|l| l.leg(a, b).1)
            .collect::<std::collections::BTreeSet<_>>();
        assert!(ys.len() >= 3);
        for lane in &n.lanes {
            assert!(lane.cells.windows(2).all(|p| p[0].d(p[1]) <= 2));
            assert!(lane.outside(b, 15).d(b) >= 225);
            assert!(lane.home_edge(6).d(a) <= 72);
        }
    }
}
