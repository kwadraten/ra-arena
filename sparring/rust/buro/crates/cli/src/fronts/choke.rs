//! Fixed blocking points on the approaches to the enemy base. The cells are
//! recomputed only for a new objective or invalid terrain, not every tick.
use super::*;
use crate::navigation::corridors::Lane;

#[derive(Default)]
pub(super) struct Chokes {
    objective: Option<Cell>,
    cells: Vec<Cell>,
}

impl Chokes {
    pub(super) fn clear(&mut self) {
        self.objective = None;
        self.cells.clear();
    }

    pub(super) fn list(
        &mut self,
        t: &Turn,
        objective: Cell,
        lanes: &[Lane],
        home: Cell,
        max: usize,
        radius: i32,
    ) -> Vec<Cell> {
        let walk = |p: Cell| t.map.atlas.inside(p) && (t.map.walk(p) || !t.map.has_terrain());
        if self.objective == Some(objective)
            && !self.cells.is_empty()
            && self.cells.iter().all(|p| walk(*p))
        {
            return self.cells.clone();
        }
        let limit = max.max(1);
        let radius = radius.max(4);
        let mut out = Vec::new();
        if t.map.has_terrain() && !lanes.is_empty() {
            for lane in lanes.iter().take(limit) {
                if let Some(&p) = lane.cells.iter().rev().find(|p| {
                    p.d(objective) >= radius * radius
                        && walk(**p)
                        && !t.intel.knowledge.avoid(t.w.home, **p)
                }) && !out.contains(&p)
                {
                    out.push(p);
                }
            }
        }
        if out.is_empty() {
            let dx = home.0 - objective.0;
            let dy = home.1 - objective.1;
            let len = ((dx * dx + dy * dy) as f64).sqrt().max(1.0);
            let px = (-dy as f64 / len).round() as i32;
            let py = (dx as f64 / len).round() as i32;
            let vx = (dx as f64 / len * radius as f64).round() as i32;
            let vy = (dy as f64 / len * radius as f64).round() as i32;
            for (spread, along) in [(0, 0), (-5, 0), (5, 0), (0, -4), (0, 4), (-8, 0), (8, 0)] {
                let p = Cell(
                    objective.0 + vx + px * spread + (dx.signum()) * along,
                    objective.1 + vy + py * spread + (dy.signum()) * along,
                );
                if walk(p) && !t.intel.knowledge.avoid(t.w.home, p) {
                    out.push(p);
                    if out.len() >= limit {
                        break;
                    }
                }
            }
        }
        if out.is_empty() {
            out.push(t.intel.directive.operation.staging.unwrap_or(home));
        }
        out.dedup();
        self.objective = Some(objective);
        self.cells = out.clone();
        out
    }
}
