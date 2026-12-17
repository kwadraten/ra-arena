//! Lane roots are live production districts and concentrations of mobile
//! forces. Keep regional defence anchors separate from the attack network.
use super::*;
use crate::navigation::corridors::{Lane, Perimeter, TASK_ROUTE};
#[derive(Default)]
pub(super) struct Origins {
    pub(super) main: Option<Cell>,
    other: Vec<(Cell, Network)>,
    next: u32,
}
fn roots(t: &Turn, goal: Cell) -> Vec<Cell> {
    let mut candidates = Vec::new();
    for b in &t.w.bases {
        let rank = if t.book.kind(b.code) == Kind::Factory {
            0
        } else if t.book.kind(b.code) == Kind::Barracks {
            2
        } else {
            continue;
        };
        if b.hp == Some(0) || !t.intel.directive.operation.connected(b.pos, goal) {
            continue;
        }
        candidates.push((
            rank + i32::from(b.can("primary_factory")),
            b.pos.d(goal),
            b.pos,
        ));
    }
    let mut groups = Vec::<(Cell, usize)>::new();
    for u in
        t.w.units
            .iter()
            .filter(|u| {
                let s = t.book.profile(**u);
                crate::valuation::line(s, u.category)
                    || u.category == "infantry"
                        && combatant(t.book, u.code)
                        && !s.air
                        && !s.spy
                        && !s.engineer
                        && !s.primary.suicide
                        && s.primary.base > 0
            })
            .take(256)
    {
        if let Some(g) = groups.iter_mut().find(|(p, _)| p.d(u.pos) <= 144) {
            g.1 += 1;
        } else if groups.len() < 32 {
            groups.push((u.pos, 1));
        }
    }
    groups.sort_by_key(|&(p, n)| (Reverse(n), p.d(goal)));
    for (p, n) in groups {
        if (n >= 3 || candidates.is_empty()) && t.intel.directive.operation.connected(p, goal) {
            candidates.push((if n >= 3 { 1 } else { 4 }, p.d(goal), p));
        }
    }
    candidates.sort_unstable();
    let mut sites = Vec::<Cell>::new();
    for (_, _, p) in candidates {
        if sites.iter().all(|q| q.d(p) >= 16 * 16) {
            sites.push(p);
        }
        if sites.len() == 4 {
            break;
        }
    }
    if sites.is_empty() {
        sites.push(
            t.w.bases
                .iter()
                .filter(|b| t.book.kind(b.code) == Kind::ConYard)
                .min_by_key(|b| b.pos.d(goal))
                .map_or(t.w.home, |b| b.pos),
        );
    }
    sites
}
pub(crate) fn reinforcement_origin(t: &Turn, goal: Cell) -> Cell {
    roots(t, goal)[0]
}
impl Origins {
    pub(super) fn refresh(&mut self, t: &Turn, target: Cell) -> Cell {
        let sites = roots(t, target);
        self.main = Some(sites[0]);
        let mut old = std::mem::take(&mut self.other);
        for &p in &sites[1..] {
            let cache = old
                .iter()
                .position(|(q, _)| p.d(*q) < 144)
                .map(|j| old.swap_remove(j).1)
                .unwrap_or_default();
            self.other.push((p, cache));
        }
        // Bound extra terrain searches to one per refresh. A column with no
        // complete route yet goes straight to its local tactical destination.
        if t.w.frame >= self.next {
            for (p, net) in &mut self.other {
                if net.update(t.map, *p, target, t.w.frame, Perimeter::observe(t, target)) {
                    break;
                }
            }
            self.next = t.w.frame + 96;
        }
        sites[0]
    }
    pub(super) fn lane<'a>(&'a self, main: &'a Network, from: Cell, i: usize) -> Option<&'a Lane> {
        if i >= TASK_ROUTE {
            return None;
        }
        let d = self.main.map_or(i32::MAX, |p| p.d(from));
        if let Some((_, net)) = self
            .other
            .iter()
            .filter(|(p, _)| p.d(from) < d)
            .min_by_key(|(p, _)| p.d(from))
        {
            return net.lanes.get(i).or_else(|| net.lanes.first());
        }
        main.lanes.get(i)
    }
    pub(super) fn report(&self) -> Value {
        json!({"main":self.main.map(|p|[p.0,p.1]),"others":self.other.iter().map(|(p,n)|(p.0,p.1,n.lanes.len())).collect::<Vec<_>>()})
    }
}
