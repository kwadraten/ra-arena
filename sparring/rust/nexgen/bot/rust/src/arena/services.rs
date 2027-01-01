//! Simulation-side services that NexGen normally invokes from the Windows
//! game loop. All observe one seat, use its config and publish through Io.
//! No service may read the opponent roster, mint action aliases or bypass Io.
use super::{
    output::{cap, Io},
    view::{at, pos},
    *,
};
use crate::config::{get, yes, Ini};
use crate::nav::{dist, DIR};
mod buildings;
mod miners;
mod native;
mod superweapons;
pub(super) use superweapons::grants;

#[derive(Default)]
pub struct Services {
    pub graph: native::Graph,
    buildings: buildings::Buildings,
    miners: miners::Miners,
    weapons: superweapons::Weapons,
}
impl Services {
    pub fn receipt(&mut self, r: &Receipt) {
        self.weapons.receipt(r)
    }
    pub fn tick(&mut self, gs: &GameState, w: &World, io: &mut Io) {
        // The original runs shield/sell before repair, and delays a factory
        // switch if the associated production line is already working.
        let mut scene = Scene {
            gs,
            w,
            graph: &self.graph,
            io,
        };
        self.weapons.observe(&scene);
        self.weapons.fire(&mut scene);
        self.buildings.tick(&mut scene, &mut self.weapons);
        self.miners.tick(&mut scene);
    }
}

struct Scene<'a, 'b> {
    gs: &'a GameState,
    w: &'a World,
    graph: &'a native::Graph,
    io: &'a mut Io<'b>,
}
impl Scene<'_, '_> {
    fn code(&self, o: &Object) -> &str {
        self.io.c.name(o.pointer_technotypeclass)
    }
    fn raw(&self, o: &Object) -> &Value {
        self.io
            .seen
            .raw
            .get(&o.pointer_self)
            .copied()
            .unwrap_or(&Value::Null)
    }
    fn complete(&self, o: &Object) -> bool {
        o.on_map && o.health > 0 && self.raw(o)["underConstruction"] != true
    }
    fn self_unit(&self, o: &Object) -> bool {
        o.pointer_house == OWN && self.complete(o)
    }
    fn enemy(&self, o: &Object) -> bool {
        o.pointer_house != OWN && o.pointer_house != catalog::NEUTRAL && o.on_map && o.health > 0
    }
    fn actor(&self, o: &Object) -> bool {
        self.self_unit(o) && self.io.available(o.pointer_self)
    }
    fn near_structure(&self, o: &Object) -> Vec<Pos> {
        let p = at(o);
        let Some(shape) = self.io.c.shapes.get(&o.pointer_technotypeclass) else {
            return vec![p];
        };
        let mut cells = Vec::new();
        for anchor in shape.cells(p) {
            for (dx, dy) in DIR {
                let point = (anchor.0 + dx, anchor.1 + dy);
                if self.io.terrain.playable(point)
                    && self.io.terrain.known(point)
                    && !self.io.terrain.occupied.contains(&point)
                {
                    cells.push(point)
                }
            }
        }
        cells.sort_unstable();
        cells.dedup();
        cells
    }
    fn center(&self, o: &Object) -> Pos {
        let p = at(o);
        self.io
            .c
            .shapes
            .get(&o.pointer_technotypeclass)
            .map_or(p, |s| (p.0 + (s.w - 1) / 2, p.1 + (s.h - 1) / 2))
    }
    fn ability(&mut self, index: u32, p: Pos, why: &str) -> bool {
        let q = Order {
            seat: OWN as i32,
            op: 9,
            kind: 1,
            heap: index,
            x: p.0 * 256 + 128,
            y: p.1 * 256 + 128,
            ..Default::default()
        };
        self.io.aux(q, why)
    }
}

fn enabled(r: &Ini, section: &str, key: &str, default: bool) -> bool {
    let s = get(r, section, key);
    if s.is_empty() {
        default
    } else {
        yes(s)
    }
}
fn number(r: &Ini, section: &str, key: &str, default: i32) -> i32 {
    get(r, section, key).trim().parse().unwrap_or(default)
}
fn scalar(r: &Ini, section: &str, key: &str, default: f64) -> f64 {
    get(r, section, key)
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}
fn listed(r: &Ini, section: &str, key: &str, code: &str) -> bool {
    !code.is_empty()
        && get(r, section, key)
            .split([',', ' ', '\t'])
            .any(|v| code.eq_ignore_ascii_case(v))
}
