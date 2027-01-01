//! A resource center on the edge of two terrain districts can be covered
//! from either bank of the boundary. Require real presence and an unbroken
//! ground segment. Being somewhere in a large empty district is insufficient.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Posts(BTreeMap<Cell, History>);
#[derive(Default, Debug)]
pub(super) struct Claims(BTreeMap<Cell, Zone>);

pub(super) struct Guard {
    pub from: Cell,
    pub reach: i32,
    pub strength: i32,
    pub anchor: i32,
}
impl Guard {
    fn covers(&self, p: Cell, id: usize, graph: &Graph) -> bool {
        if self.from.d(p) > self.reach.pow(2) {
            return false;
        }
        let Some(start) = coord(self.from).and_then(|c| graph.anchor(c, Domain::Ground, 2)) else {
            return false;
        };
        if graph.regions[start].component != graph.regions[id].component {
            return false;
        }
        let x = p.0 - self.from.0;
        let y = p.1 - self.from.1;
        let n = x.abs().max(y.abs());
        (1..n).all(|i| {
            let q = Cell(self.from.0 + x * i / n, self.from.1 + y * i / n);
            coord(q)
                .and_then(|at| graph.at(at))
                .is_some_and(|j| graph.regions[j].component == graph.regions[id].component)
        })
    }
}

impl Posts {
    pub(super) fn survey(
        &mut self,
        t: &Turn,
        graph: &Graph,
        guards: &[Guard],
        signals: &[Signal],
        contacts: &[Sighting],
    ) -> Claims {
        let mut out = Claims::default();
        let now = t.w.frame;
        let ore = t
            .map
            .atlas
            .fields
            .iter()
            .filter(|f| f.cells > 0)
            .map(|f| f.pos)
            .take(96);
        let tech = t.map.atlas.sites.iter().map(|s| s.1).take(48);
        for p in ore.chain(tech) {
            let Some(i) = coord(p).and_then(|v| graph.anchor(v, Domain::Ground, 2)) else {
                continue;
            };
            let mut s = signals[i];
            s.own = 0;
            s.anchor = 0;
            for g in guards.iter().filter(|g| g.covers(p, i, graph)) {
                s.own += g.strength;
                s.anchor += g.anchor;
            }
            let visible = contacts
                .iter()
                .filter(|e| e.quality >= 30 && e.pos.d(p) <= (e.radius + 4).pow(2))
                .map(Sighting::force)
                .sum::<i32>();
            s.foes = s.foes.max(visible);
            let prior = self.0.entry(p).or_default();
            prior.update(now, s);
            out.0.insert(
                p,
                Zone {
                    state: prior.state,
                    risk: (s.foes + s.pressure + s.base.min(1200)).min(500000),
                    held_for: now.saturating_sub(prior.since),
                },
            );
        }
        self.0.retain(|p, _| out.0.contains_key(p));
        out
    }
}
impl Claims {
    pub(super) fn at(&self, p: Cell) -> Option<Zone> {
        self.0.get(&p).copied()
    }
}
