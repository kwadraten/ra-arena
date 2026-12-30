//! A retreat crosses several districts, not necessarily the outbound line.
//! Keep an independent memory of losses here so that rebuilding a graph
//! after a bridge change does not reset local warnings.
use super::*;
use std::cell::OnceCell;

const AGE: u32 = 832;
const CAPACITY: usize = 128;

struct Spot {
    p: Cell,
    severity: i32,
    at: u32,
}
#[derive(Default)]
pub(super) struct Contacts(Vec<Spot>);
impl Contacts {
    fn add(&mut self, p: Cell, severity: i32, now: u32) {
        if let Some(v) = self.0.iter_mut().find(|v| v.p.d(p) <= 25) {
            v.severity = severity.max(v.severity * 3 / 4).min(18000);
            v.at = now;
            return;
        }
        if self.0.len() >= CAPACITY
            && let Some((i, _)) = self
                .0
                .iter()
                .enumerate()
                .min_by_key(|(_, v)| (v.at, v.severity))
        {
            self.0.swap_remove(i);
        }
        self.0.push(Spot {
            p,
            severity,
            at: now,
        });
    }
    pub(super) fn observe(&mut self, t: &Turn, graph: &Graph, signals: &[Signal]) {
        let now = t.w.frame;
        self.0.retain(|v| now.saturating_sub(v.at) < AGE);
        for (&id, &(_, hp, _)) in t.ids.previous.iter().take(384) {
            if let Some(u) = t.ids.get(id)
                && let Some((a, b)) = hp.zip(u.hp)
                && a > b
                && is_ours(t, u)
            {
                self.add(u.pos, 5400 + (a - b).clamp(0, 100) * 90, now);
            }
        }
        // A lost actor match is not a confirmed loss. A district with
        // co-located forces still has a smaller, short-lived risk premium.
        for (i, s) in signals
            .iter()
            .enumerate()
            .filter(|(_, s)| s.own + s.anchor > 0 && s.foes > 0)
            .take(32)
        {
            self.add(
                cell(graph.regions[i].center),
                (s.foes * 2).clamp(900, 5400),
                now,
            );
        }
    }
    pub(super) fn retreat(
        &self,
        graph: &Graph,
        signals: &[Signal],
        risk: &[i32],
        now: u32,
        roots: impl Iterator<Item = (usize, Cell)>,
    ) -> Retreat {
        let mut danger = risk.iter().map(|&v| (v * 3).min(24000)).collect::<Vec<_>>();
        for s in &self.0 {
            let Some(i) = coord(s.p).and_then(|p| graph.anchor(p, Domain::Ground, 3)) else {
                continue;
            };
            let left = AGE.saturating_sub(now.saturating_sub(s.at));
            let worry = s.severity * (left as i32) / (AGE as i32);
            danger[i] = danger[i].max(worry);
            for e in &graph.regions[i].links {
                if e.travel <= 16 {
                    danger[e.other] = danger[e.other].max(worry / 4);
                }
            }
        }
        let roots = roots
            .map(|(i, p)| {
                let s = signals[i];
                let adjacent = graph.regions[i]
                    .links
                    .iter()
                    .filter(|e| e.travel <= 14)
                    .map(|e| signals[e.other].own / 3)
                    .sum::<i32>();
                let support = (s.own + adjacent + s.anchor / 3).min(4000);
                let penalty = (32 - support / 100).max(0) + (danger[i] / 160).min(96);
                (i, p, penalty as u16)
            })
            .collect();
        Retreat {
            danger,
            roots,
            paths: OnceCell::new(),
            hotspots: self.0.len(),
        }
    }
}
#[derive(Debug)]
pub(super) struct Retreat {
    danger: Vec<i32>,
    roots: Vec<(usize, Cell, u16)>,
    paths: OnceCell<Option<Routes>>,
    pub(super) hotspots: usize,
}
impl Retreat {
    pub(super) fn empty() -> Self {
        Self {
            danger: Vec::new(),
            roots: Vec::new(),
            paths: OnceCell::new(),
            hotspots: 0,
        }
    }
    pub(super) fn leg(&self, graph: &Graph, origin: usize, from: Cell) -> Option<Return> {
        let paths = self
            .paths
            .get_or_init(|| {
                graph.routes_from(self.roots.iter().map(|&(i, _, p)| (i, p)), &self.danger)
            })
            .as_ref()?;
        let route = paths.get(origin)?;
        let mut end = origin;
        let mut first = None;
        let mut bend = false;
        // Hand only a local waypoint to the tile navigator. Do not skip the
        // first corner and cut back through a hot crossing.
        for i in paths.reverse_path(origin).skip(1) {
            let at = cell(graph.regions[i].center);
            if first.is_none() && from.d(at) > 16 {
                first = Some(at);
            }
            end = i;
        }
        let target = self.roots.iter().find(|r| r.0 == end)?.1;
        let step = first.filter(|&p| p.d(target) > 36).unwrap_or(target);
        if step != target {
            let dx = target.0 - from.0;
            let dy = target.1 - from.1;
            let cross = ((step.0 - from.0) * dy - (step.1 - from.1) * dx).abs();
            bend = cross > 4 * from.d(target).isqrt() || step.d(target) > from.d(target);
        }
        Some(Return {
            step,
            target,
            detour: bend,
            distance: route.distance.max(from.d(target).isqrt() as u32),
        })
    }
}
