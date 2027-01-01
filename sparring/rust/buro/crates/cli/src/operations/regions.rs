//! Seat-local evidence for territorial control. A campaign map is not the
//! tactical route planner. In particular it grants no view or placement rights.
use super::*;
use crate::{geography::Geography, navigation::campaign_surface};
use buro_strategy::campaign::graph::{Domain, Graph, Pos, Routes, Tile};

mod posts;
mod return_route;
#[cfg(test)]
mod tests;

const SIDE: usize = 512;
fn coord(c: Cell) -> Option<Pos> {
    if !(0..512).contains(&c.0) || !(0..512).contains(&c.1) {
        return None;
    }
    Some((c.0 as u16, c.1 as u16))
}
fn cell((x, y): Pos) -> Cell {
    Cell(i32::from(x), i32::from(y))
}
fn tile(g: &Geography, p: Cell) -> Tile {
    let Some((f, z, land)) = g.surface(p) else {
        return Tile::default();
    };
    if f == 0 && land.is_none() || !g.atlas.inside(p) {
        return Tile::default();
    }
    let (track, water) = campaign_surface(f, land, g.has_terrain());
    Tile {
        domain: if track {
            Some(Domain::Ground)
        } else if water {
            Some(Domain::Water)
        } else {
            None
        },
        elevation: z,
        bridge: f & 8 != 0,
    }
}

#[derive(Default)]
pub(super) struct Board {
    graph: Option<Rc<Graph>>,
    surface: Vec<Tile>,
    bridges: Vec<(Cell, bool)>,
    rebuilt: Option<u32>,
    history: Vec<History>,
    fire: return_route::Contacts,
    positions: posts::Posts,
    held: u32,
    lost: u32,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Ours,
    #[default]
    Contested,
    Theirs,
}
#[derive(Default, Clone, Copy)]
struct History {
    state: Control,
    started: Option<u32>,
    since: u32,
}
impl History {
    fn update(&mut self, now: u32, s: Signal) -> (u32, u32) {
        let us = s.own + s.anchor;
        let them = s.foes + s.base;
        let candidate = s.own >= 350 || s.anchor > 0;
        let quiet =
            them == 0 && s.pressure <= 100 || them <= 100 && s.pressure <= 200 && us >= 1200;
        let next = if candidate && quiet {
            let since = *self.started.get_or_insert(now);
            if s.anchor > 0 || now.saturating_sub(since) >= 64 {
                Control::Ours
            } else {
                Control::Contested
            }
        } else {
            self.started = None;
            if (s.foes >= 450 || s.base > 0) && them > us * 3 / 2 {
                Control::Theirs
            } else {
                Control::Contested
            }
        };
        let old = self.state;
        if next == old {
            return (0, 0);
        }
        self.state = next;
        self.since = now;
        (
            u32::from(next == Control::Ours),
            u32::from(old == Control::Ours),
        )
    }
}
#[derive(Clone, Copy, Default)]
struct Signal {
    own: i32,
    anchor: i32,
    foes: i32,
    base: i32,
    pressure: i32,
}
#[derive(Clone, Copy, Default, Debug)]
struct Zone {
    state: Control,
    risk: i32,
    held_for: u32,
}
#[derive(Debug)]
pub(super) struct View {
    retreat: return_route::Retreat,
    local: posts::Claims,
    graph: Rc<Graph>,
    zones: Vec<Zone>,
    counts: [[usize; 3]; 2],
    gates: usize,
    transitions: [u32; 2],
}
pub(super) struct Survey {
    pub view: Rc<View>,
    pub paths: Routes,
    pub roots: Vec<Cell>,
}
impl Board {
    /// Always sample the full grid, including disabled bridges and new observations
    /// beyond the previous chart. Only a changed surface needs a new graph.
    fn refresh_surface(&mut self, g: &Geography) -> Option<(usize, usize)> {
        let (mut width, mut height) = (0, 0);
        self.bridges.clear();
        let mut changed = self.surface.is_empty();
        if changed {
            self.surface.resize(SIDE * SIDE, Tile::default());
        }
        for (i, s) in self.surface.iter_mut().enumerate() {
            let p = Cell((i % SIDE) as i32, (i / SIDE) as i32);
            let next = tile(g, p);
            changed = changed
                || s.domain != next.domain
                || s.elevation != next.elevation
                || s.bridge != next.bridge;
            *s = next;
            if s.domain.is_some() {
                width = width.max(i % SIDE + 1);
                height = i / SIDE + 1;
            }
            if s.bridge && self.bridges.len() < 4096 {
                self.bridges.push((p, s.domain.is_some()));
            }
        }
        changed.then_some((width, height))
    }

    /// Graph edges require two non-empty domains. Dropping only empty rows
    /// at the bottom and columns on the right keeps coordinates, block
    /// boundaries and row-major tie breaks intact.
    fn chart(&self, width: usize, height: usize) -> Option<Graph> {
        if width == 0 {
            return None;
        }
        let surface = &self.surface[..height * SIDE];
        if width == SIDE {
            return Graph::build(width, height, surface);
        }
        let mut tiles = Vec::with_capacity(width * height);
        for row in surface.as_chunks::<SIDE>().0 {
            tiles.extend_from_slice(&row[..width]);
        }
        Graph::build(width, height, &tiles)
    }

    fn rebuild(&mut self, g: &Geography, now: u32) {
        if let Some(f) = self.rebuilt {
            if g.has_terrain() {
                if self
                    .bridges
                    .iter()
                    .all(|(p, ok)| tile(g, *p).domain.is_some() == *ok)
                {
                    return;
                }
            } else if now.saturating_sub(f) < 512 {
                return;
            }
        }
        self.rebuilt = Some(now);
        let Some((width, height)) = self.refresh_surface(g) else {
            return;
        };
        let previous = self.graph.take();
        self.graph = self.chart(width, height).map(Rc::new);
        // A newly discovered shore or collapsed bridge can renumber every
        // district. Preserve only unchanged geometry, then recheck all
        // claims against this turn's evidence before exposing ownership.
        self.history = self
            .graph
            .iter()
            .flat_map(|g| &g.regions)
            .map(|r| {
                let inherited = previous.as_ref().and_then(|old| {
                    let i = old.at(r.center)?;
                    let q = &old.regions[i];
                    if q.center != r.center
                        || q.domain != r.domain
                        || q.gate != r.gate
                        || q.bridge != r.bridge
                        || q.cells != r.cells
                    {
                        return None;
                    }
                    self.history.get(i).copied()
                });
                inherited.unwrap_or_default()
            })
            .collect();
    }
    pub fn survey(&mut self, t: &Turn, observed: &[Sighting], tank: Stats) -> Option<Survey> {
        self.rebuild(t.map, t.w.frame);
        let graph = self.graph.clone()?;
        let n = graph.regions.len();
        let anchor = |c: Cell, naval: bool| {
            graph.anchor(
                coord(c)?,
                if naval { Domain::Water } else { Domain::Ground },
                3,
            )
        };
        let mut signals = vec![Signal::default(); n];
        let mut guards = Vec::new();
        let mut roots = Vec::new();
        let mut indices = Vec::new();
        let mut source = |p| {
            if let Some(i) = anchor(p, false)
                && !indices.contains(&i)
                && indices.len() < 64
            {
                indices.push(i);
                roots.push(p);
            }
        };
        for &b in t.w.bases.iter().take(512) {
            let s = t.book.profile(b);
            let Some(k) = anchor(b.pos, s.naval) else {
                continue;
            };
            let kind = t.book.kind(b.code);
            let major = matches!(kind, Kind::ConYard | Kind::Refinery | Kind::Factory);
            if major || kind == Kind::Barracks {
                source(b.pos);
            }
            let weight = if major {
                1200
            } else if TECH.contains(&b.code) {
                500
            } else {
                350
            };
            signals[k].anchor += weight;
            let strength = if !s.powered || t.w.surplus.is_some_and(|x| x >= 0) {
                against(s, tank, b.hp.unwrap_or(100))
            } else {
                0
            };
            signals[k].own += strength;
            if !s.naval && (major || TECH.contains(&b.code) || strength > 0) {
                guards.push(posts::Guard {
                    from: b.pos,
                    reach: if major { 10 } else { 6 },
                    strength,
                    anchor: weight,
                });
            }
        }
        if t.w.count_codes(t.book.codes_of_kind(Kind::ConYard))
            + t.w.count_codes(t.book.codes_of_kind(Kind::Refinery))
            + t.w.count_codes(t.book.codes_of_kind(Kind::Factory))
            + t.w.count_codes(t.book.codes_of_kind(Kind::Barracks))
            == 0
        {
            source(t.w.home);
        }
        for &u in t.w.units.iter().take(512) {
            if !is_ours(t, u) {
                continue;
            }
            let s = t.book.profile(u);
            if s.air || s.aircraft {
                continue;
            }
            if let Some(k) = anchor(u.pos, s.naval) {
                let strength = against(s, tank, u.hp.unwrap_or(100));
                signals[k].own += strength;
                if strength > 0 && !s.naval {
                    let reach = (s.hit(&tank).range / SCALE).clamp(1, 8);
                    guards.push(posts::Guard {
                        from: u.pos,
                        reach,
                        strength,
                        anchor: 0,
                    });
                }
            }
        }
        for e in observed {
            let origin = if e.stats.air || e.stats.aircraft {
                coord(e.pos).and_then(|x| graph.at(x))
            } else {
                anchor(e.pos, e.stats.naval)
            };
            if let Some(k) = origin {
                let value = e.force();
                signals[k].foes += value;
                if e.fixed {
                    signals[k].base += 500 * e.quality / 100;
                }
                // The connected neighborhood also bears part of the risk.
                for edge in &graph.regions[k].links {
                    let reach = if e.fixed { e.radius + 5 } else { 15 };
                    if edge.travel as i32 <= reach {
                        signals[edge.other].pressure += value / 2;
                    }
                }
            }
        }
        for h in t.intel.knowledge.hazards.iter().take(32) {
            if let Some(k) = anchor(h.center, false) {
                signals[k].pressure += 2400;
            }
        }
        self.fire.observe(t, &graph, &signals);
        let mut view = View {
            retreat: return_route::Retreat::empty(),
            local: self
                .positions
                .survey(t, &graph, &guards, &signals, observed),
            graph: graph.clone(),
            zones: Vec::with_capacity(n),
            counts: Default::default(),
            gates: 0,
            transitions: [0; 2],
        };
        let mut risk = Vec::with_capacity(n);
        for (k, &s) in signals.iter().enumerate() {
            let r = &graph.regions[k];
            let sea = usize::from(r.domain == Domain::Water);
            let hist = &mut self.history[k];
            let (taken, lost) = hist.update(t.w.frame, s);
            self.held = self.held.saturating_add(taken);
            self.lost = self.lost.saturating_add(lost);
            let index = match hist.state {
                Control::Ours => 0,
                Control::Contested => 1,
                Control::Theirs => 2,
            };
            view.counts[sea][index] += 1;
            view.gates += usize::from(r.gate);
            let score = (s.foes + s.pressure + s.base.min(1200)).min(500_000);
            view.zones.push(Zone {
                state: hist.state,
                risk: score,
                held_for: t.w.frame.saturating_sub(hist.since),
            });
            risk.push(score);
        }
        view.transitions = [self.held, self.lost];
        let paths = graph.routes(&indices, &risk)?;
        view.retreat = self.fire.retreat(
            &graph,
            &signals,
            &risk,
            t.w.frame,
            indices.into_iter().zip(roots.iter().copied()),
        );
        Some(Survey {
            view: Rc::new(view),
            paths,
            roots,
        })
    }
}
impl View {
    pub fn homeward(&self, p: Cell) -> Option<Return> {
        self.retreat.leg(&self.graph, self.id(p)?, p)
    }
    pub fn id(&self, p: Cell) -> Option<usize> {
        self.graph.anchor(coord(p)?, Domain::Ground, 3)
    }
    pub fn ownership(&self, p: Cell) -> Option<(bool, i32)> {
        let z = self
            .local
            .at(p)
            .or_else(|| self.graph.at(coord(p)?).map(|i| self.zones[i]))?;
        Some((z.state == Control::Ours, z.risk))
    }
    pub fn diagnostic(&self) -> Value {
        json!({"components":self.graph.components,"gates":self.gates,"land":self.counts[0],"sea":self.counts[1],"changes":self.transitions,"hotspots":self.retreat.hotspots})
    }
    pub fn connected(&self, a: Cell, b: Cell) -> bool {
        self.id(a).zip(self.id(b)).is_some_and(|(x, y)| {
            self.graph.regions[x].component == self.graph.regions[y].component
        })
    }
}
impl Survey {
    pub fn separated(&self, a: Cell, b: Cell) -> bool {
        self.view.id(a).zip(self.view.id(b)).is_some_and(|(i, j)| {
            self.view.graph.regions[i].component != self.view.graph.regions[j].component
        })
    }
    pub fn reachable(&self, p: Cell) -> bool {
        self.view.id(p).and_then(|i| self.paths.get(i)).is_some()
    }
    pub fn risk(&self, p: Cell) -> i32 {
        self.view.local.at(p).map_or_else(
            || self.view.id(p).map_or(0, |i| self.view.zones[i].risk),
            |q| q.risk,
        )
    }
    pub fn route(&self, p: Cell) -> impl Iterator<Item = Cell> + '_ {
        self.paths
            .reverse_path(self.view.id(p).unwrap_or(usize::MAX))
            .map(|i| cell(self.view.graph.regions[i].center))
    }
    pub fn site(&self, p: Cell) -> Option<District> {
        let id = self.view.id(p)?;
        let route = self.paths.get(id)?;
        let r = &self.view.graph.regions[id];
        let z = self.view.local.at(p).unwrap_or(self.view.zones[id]);
        let held = |i: usize| self.view.zones[i].state == Control::Ours;
        let adjacent = r.links.iter().any(|link| held(link.other));
        let straight = self
            .roots
            .iter()
            .filter(|&&q| {
                self.view
                    .id(q)
                    .is_some_and(|i| self.view.graph.regions[i].component == r.component)
            })
            .map(|q| q.d(p).isqrt())
            .min()?;
        let path = (route.distance.min(32768) as i32).max(straight);
        Some(District {
            distance: (path + straight) / 2,
            hazard: z.risk,
            approach: route.risk,
            guarded: z.state == Control::Ours && z.held_for > 720,
            adjacent,
            gate: r.gate,
            accessible: true,
            ..Default::default()
        })
    }
    pub fn gates(&self) -> impl Iterator<Item = Cell> + '_ {
        self.view
            .graph
            .regions
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                (r.gate
                    && r.domain == Domain::Ground
                    && r.links.len() >= 2
                    && self.paths.get(i).is_some())
                .then_some(cell(r.center))
            })
    }
}
