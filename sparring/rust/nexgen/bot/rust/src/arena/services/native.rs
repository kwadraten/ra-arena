//! Safe slices and cell IDs for the upstream C++ policies. No live object
//! address is shared with the C++ layer. All three interfaces are stateless.
use super::*;
use crate::nav::DIR;
use crate::wire::commands::NavalMapQuery;
unsafe extern "C" {
    fn arena_miner(
        width: i32,
        edges: *const u8,
        ore: *const u8,
        origin: i32,
        held: *const i32,
        others: i32,
        trip: i32,
        per: i32,
        minimum: i32,
        bonus: i32,
        route: *mut i32,
    ) -> i32;
    fn arena_primary(
        width: i32,
        edges: *const u8,
        targets: *const i32,
        n_targets: i32,
        points: *const [i32; 2],
        n_points: i32,
        count: i32,
        current: i32,
        elapsed: i32,
        far: i32,
        force: i32,
    ) -> i32;
    fn arena_sale(
        samples: *const [i32; 2],
        count: i32,
        max_hp: i32,
        cycle: i32,
        buildup: f64,
        recent: i32,
    ) -> f64;
}

#[derive(Default)]
pub struct Graph {
    width: i32,
    land: Vec<u8>,
    water: Vec<u8>,
}
#[derive(Clone, Copy)]
pub struct TripRules {
    pub per: i32,
    pub minimum: i32,
    pub bonus: i32,
}
pub struct Travel<'a> {
    graph: &'a Graph,
    edges: Vec<u8>,
}
impl Graph {
    pub fn update(&mut self, q: &NavalMapQuery) {
        assert!(q.width == q.height && q.width <= 512);
        self.width = q.width as i32;
        let n = (q.width * q.height) as usize;
        self.land = vec![0; n];
        self.water = vec![0; n];
        for cell in &q.cells {
            if let Some(i) = self.key((cell.x, cell.y)) {
                self.land[i as usize] = cell.land_edges as u8;
                if cell.water {
                    self.water[i as usize] = 255;
                }
            }
        }
        // Direction order agrees with nav::DIR and nxminer::StepX/StepY.
        for cell in q.cells.iter().filter(|c| c.water) {
            let Some(i) = self.key((cell.x, cell.y)) else {
                continue;
            };
            for (k, (dx, dy)) in DIR.iter().enumerate() {
                let at = (cell.x + dx, cell.y + dy);
                if !self.key(at).is_some_and(|j| self.water[j as usize] > 0) {
                    self.water[i as usize] &= !(1 << k);
                }
            }
        }
    }
    fn key(&self, p: Pos) -> Option<i32> {
        ((0..self.width).contains(&p.0) && (0..self.width).contains(&p.1))
            .then(|| p.1 * self.width + p.0)
    }
    pub fn snapshot(&self, t: &Terrain, water: bool) -> Travel<'_> {
        let mut edges = if water {
            self.water.clone()
        } else {
            self.land.clone()
        };
        // Block entry into structures. A newly produced vehicle may still need
        // to leave its factory footprint, so preserve the outward edges.
        for &(x, y) in &t.occupied {
            for (k, (dx, dy)) in DIR.iter().enumerate() {
                if let Some(i) = self.key((x - dx, y - dy)) {
                    edges[i as usize] &= !(1 << k);
                }
            }
        }
        Travel { graph: self, edges }
    }
}
impl Travel<'_> {
    pub fn choose(
        &self,
        t: &Terrain,
        source: Pos,
        reserved: &[Pos],
        current: Option<Pos>,
        cfg: TripRules,
    ) -> Option<(Pos, i32)> {
        let g = self.graph;
        let start = g.key(source)?;
        let mut ore = vec![0u8; self.edges.len()];
        for (&p, &(qty, gem)) in &t.minerals {
            if qty <= 0 || !t.playable(p) || t.occupied.contains(&p) {
                continue;
            }
            if let Some(i) = g.key(p) {
                ore[i as usize] = if gem { 2 } else { 1 };
            }
        }
        let held = reserved
            .iter()
            .filter_map(|&p| g.key(p))
            .collect::<Vec<_>>();
        let trip = current.and_then(|p| g.key(p)).unwrap_or(-1);
        let mut distance = 0;
        // SAFETY: ore and edges have width² elements, held.len() is its exact count.
        let cell = unsafe {
            arena_miner(
                g.width,
                self.edges.as_ptr(),
                ore.as_ptr(),
                start,
                held.as_ptr(),
                held.len() as i32,
                trip,
                cfg.per,
                cfg.minimum,
                cfg.bonus,
                &mut distance,
            )
        };
        if cell < 0 || cell as usize >= ore.len() {
            return None;
        }
        Some(((cell % g.width, cell / g.width), distance))
    }
    pub fn primary(
        &self,
        factories: &[Vec<Pos>],
        targets: &[Pos],
        current: i32,
        elapsed: i32,
        far: bool,
        force: bool,
    ) -> Option<usize> {
        let g = self.graph;
        let mut points = Vec::new();
        for (index, sites) in factories.iter().enumerate() {
            for &p in sites {
                if let Some(node) = g.key(p) {
                    points.push([index as i32, node]);
                }
            }
        }
        let goals = targets.iter().filter_map(|&p| g.key(p)).collect::<Vec<_>>();
        // SAFETY: each point is a pair of int32s. No reference is retained.
        let i = unsafe {
            arena_primary(
                g.width,
                self.edges.as_ptr(),
                goals.as_ptr(),
                goals.len() as i32,
                points.as_ptr(),
                points.len() as i32,
                factories.len() as i32,
                current,
                elapsed,
                far.into(),
                force.into(),
            )
        };
        usize::try_from(i).ok().filter(|&i| i < factories.len())
    }
}
pub fn danger(
    samples: &[[i32; 2]],
    hp: i32,
    rof: i32,
    minutes: f64,
    attacked: bool,
) -> Option<f64> {
    // SAFETY: flat pairs of (frame, HP) are borrowed only for this call.
    let dt = unsafe {
        arena_sale(
            samples.as_ptr(),
            samples.len() as i32,
            hp,
            rof,
            minutes,
            attacked.into(),
        )
    };
    (dt >= 0. && dt.is_finite()).then_some(dt)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn open() -> Graph {
        Graph {
            width: 32,
            land: vec![255; 1024],
            water: vec![0; 1024],
        }
    }
    #[test]
    fn gem_allowance_capacity_and_claims() {
        let mut t = Terrain::default();
        for x in 1..=4 {
            t.minerals.insert((x, 5), (10, false));
        }
        t.minerals.insert((12, 5), (10, true));
        let g = open();
        let net = g.snapshot(&t, false);
        let cfg = TripRules {
            per: 4,
            minimum: 3,
            bonus: 6000,
        };
        assert_eq!(
            net.choose(&t, (5, 5), &[], None, cfg),
            Some(((12, 5), 7000))
        );
        assert_eq!(net.choose(&t, (4, 5), &[], None, cfg), Some(((4, 5), 0)));
        assert_eq!(net.choose(&t, (5, 5), &[(1, 5), (12, 5)], None, cfg), None);
        assert_eq!(
            net.choose(&t, (4, 5), &[(1, 5)], None, cfg),
            Some(((12, 5), 8000))
        );
        assert_eq!(
            net.choose(&t, (5, 5), &[], Some((2, 5)), cfg),
            Some(((4, 5), 1000))
        );
    }
    #[test]
    fn primary_uses_path_cooldown_and_mode() {
        let t = Terrain::default();
        let g = open();
        let net = g.snapshot(&t, false);
        let p = [vec![(10, 5)], vec![(20, 5)]];
        let e = [(22, 5)];
        assert_eq!(net.primary(&p, &e, 0, 149, false, false), None);
        assert_eq!(net.primary(&p, &e, 0, 150, false, false), Some(1));
        assert_eq!(net.primary(&p, &e, 1, 150, true, false), Some(0));
        assert_eq!(
            g.snapshot(&t, true).primary(&p, &e, -1, 999, false, true),
            None
        );
    }
    #[test]
    fn emergency_uses_history_not_one_health_sample() {
        assert_eq!(danger(&[[0, 1000], [16, 50]], 1000, 30, 0.06, true), None);
        let seq = [
            [0, 1000],
            [16, 820],
            [32, 640],
            [48, 460],
            [64, 280],
            [80, 100],
        ];
        // The first damage sample is frame 16. At 64 it has only
        // 48 frames of evidence; nxsell requires two full 30-frame cycles.
        assert_eq!(danger(&seq[..5], 1000, 30, 0.06, true), None);
        assert!(danger(&seq, 1000, 30, 0.06, true).is_some());
        assert_eq!(danger(&seq, 1000, 30, 0.06, false), None);
        assert_eq!(
            danger(
                &[[0, 400], [16, 420], [32, 460], [48, 500]],
                1000,
                30,
                0.06,
                true
            ),
            None
        );
    }
}
