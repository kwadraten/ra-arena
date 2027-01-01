//! Short legs shared by a passenger vehicle and its crew. A lane is a candidate, never a
//! permanent assignment. The low-level march still owns pathfinding.
use super::*;
use crate::strategic::Target;

#[cfg(test)]
mod tests;
use crate::{duck::gap, memory::Hazard, navigation::corridors::Network};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Walk(Cell),
    Hold,
    Exit,
    Recall,
}

#[derive(Default)]
pub(crate) struct Course {
    pub(super) veto: Option<u32>,
    issued: Option<(Cell, Cell, u32)>,
    avoid: Option<(Cell, u32)>,
    selection: Option<(Cell, Cell)>,
    blocked: Option<u32>,
    returning: bool,
}

pub(crate) enum Approach {
    Walk(Cell),
    Enter,
    Wait,
}

struct Guard {
    zone: Hazard,
    // A gun that has a friendly firing line on top of it still matters.
    cost: i32,
    fixed: bool,
}

struct Screen {
    guards: Vec<Guard>,
    support: Vec<Cell>,
}

fn terrain(t: &Turn, p: Cell) -> bool {
    t.map.atlas.inside(p)
        && !t.map.obstruction(p)
        && (!t.map.has_observed_terrain(p) || t.map.walk(p))
        && (!t.map.has_terrain() || t.map.land_reachable(p))
}

fn available(t: &Turn, p: Cell) -> bool {
    terrain(t, p) && t.intel.ground_cost(p).is_some()
}

impl Screen {
    fn read(t: &Turn, v: Object) -> Self {
        let hull = t.book.profile(v);
        let mut guards = vec![];
        let mut support = vec![];
        for &u in &t.w.units {
            if u.id == v.id
                || u.pos.d(v.pos) > 48 * 48
                || !crate::operations::is_ours(t, u)
                || u.hp.unwrap_or(100) < 40
                || !t.book.profile(u).primary.ground
            {
                continue;
            }
            if u.raw["targetInRange"] == true && t.w.enemy(text(u.raw, "target"))
                || t.intel.directive.operation.advancing && u.raw["moving"] == true
            {
                support.push(u.pos);
            }
            if support.len() >= 24 {
                break;
            }
        }
        for e in &t.intel.targets {
            if !e.enemy || e.object.hp == Some(0) || e.center().d(v.pos) > 48 * 48 {
                continue;
            }
            let hit = e.stats.hit(&hull);
            if hit.damage <= 0 || hit.range <= 0 {
                continue;
            }
            let fixed = e.stats.building;
            let radius = ((hit.range + SCALE - 1) / SCALE + if fixed { 2 } else { 3 }).clamp(3, 24);
            let engaged = support
                .iter()
                .filter(|p| p.d(e.center()) <= 100)
                .take(2)
                .count()
                >= 2;
            guards.push(Guard {
                zone: Hazard {
                    center: e.center(),
                    reach: radius,
                    age: 0,
                    visible: true,
                },
                cost: (if fixed { 240 } else { 86 }) + hit.damage.clamp(1, 250)
                    - if engaged { 25 } else { 0 },
                fixed,
            });
        }
        Self { guards, support }
    }

    fn price(&self, t: &Turn, from: Cell, p: Cell, goal: Cell) -> Option<i32> {
        if from == p || !available(t, p) || t.intel.knowledge.avoid(from, p) {
            return None;
        }
        let mut score = (from.d(p).isqrt() + p.d(goal).isqrt()) * 6;
        let approach = leg(p, goal, 18, 0);
        for g in &self.guards {
            if g.zone.contains(p) || g.zone.blocks(from, p) {
                // Never cut through static fire or end a leg under a gun.
                if g.fixed || g.zone.contains(p) || g.cost >= 180 {
                    return None;
                }
                score += g.cost;
            } else if g.zone.contains(approach) || g.zone.blocks(p, approach) {
                score += g.cost / 2;
            }
        }
        // Sample traffic and observed control between the ends as well.
        for i in 1..=4 {
            let q = Cell(
                from.0 + (p.0 - from.0) * i / 4,
                from.1 + (p.1 - from.1) * i / 4,
            );
            if !terrain(t, q) {
                return None;
            }
            // avoid() has already rejected every incoming crossing.
            // An outward escape can start inside a newly seen weapon.
            score += t.intel.influence.ground(q)?.min(80);
        }
        // Support is useful on an otherwise open shoulder. A friendly
        // attack cannot make a lethal crossing pass the checks above.
        let nearby = self
            .support
            .iter()
            .filter(|s| s.d(p) <= 9 * 9)
            .take(3)
            .count() as i32;
        Some(score - nearby * 13)
    }
}

fn leg(from: Cell, to: Cell, length: i32, side: i32) -> Cell {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let d = from.d(to).isqrt().max(1);
    let advance = length.min(d);
    Cell(
        from.0 + (advance * dx - side * dy) / d,
        from.1 + (advance * dy + side * dx) / d,
    )
}

fn door(t: &Turn, from: Cell, at: Cell) -> Option<Cell> {
    let shape = t
        .intel
        .targets
        .iter()
        .find(|e| e.enemy && e.stats.building && e.center() == at)
        .map(|e| e.stats.footprint)
        .unwrap_or((1, 1));
    let (w, h) = (shape.0.clamp(1, 12), shape.1.clamp(1, 12));
    (-2..=w + 1)
        .flat_map(|x| (-2..=h + 1).map(move |y| Cell(at.0 + x, at.1 + y)))
        .filter(|&p| (1..=2).contains(&gap(at, shape, p)) && available(t, p))
        .min_by_key(|&p| (!t.map.visible(p), p.d(from), p))
}

// A short drive along the outside edge of a production building can
// remove a much longer passenger walk. Never circle a blind corner,
// cross the building or wait indefinitely for a perfect unloading cell.
fn closer(t: &Turn, v: Object, site: Target, spy: bool) -> Option<Cell> {
    let at = site.center();
    let (w, h) = site.stats.footprint;
    if !(2..=8).contains(&w)
        || !(2..=8).contains(&h)
        || !matches!(
            t.book.kind(site.object.code),
            Kind::Factory | Kind::Barracks
        )
    {
        return None;
    }
    let offset = v.pos.1 - at.1 - h;
    let left = at.0 + (w - 1) / 3;
    let right = at.0 + w - 1 - (w - 1) / 3;
    if !(0..=1).contains(&offset) || (left..=right).contains(&v.pos.0) {
        return None;
    }
    let screen = Screen::read(t, v);
    // Unload placement depends on both the heading and the free cells
    // around the vehicle. Keep two rows, prefer a short lateral approach
    // and a choice of free neighbours instead of hugging the wall.
    (left..=right)
        .flat_map(|x| [Cell(x, at.1 + h), Cell(x, at.1 + h + 1)])
        .filter(|&p| {
            v.pos.d(p) <= 16
                && t.map.visible(p)
                && crate::raiders::exposed(t, p, spy)
                && (!spy || crate::infiltration::safe_destination(t, p, site))
        })
        .filter_map(|p| {
            let risk = screen.price(t, v.pos, p, at)?;
            let choices = (-1..=1)
                .flat_map(|x| (-1..=1).map(move |y| Cell(p.0 + x, p.1 + y)))
                .filter(|&q| {
                    q != p
                        && t.map.visible(q)
                        && available(t, q)
                        && !t.w.units.iter().any(|u| u.pos == q)
                        && gap(at, (w, h), q) <= 1
                })
                .count() as i32;
            (choices > 0).then_some((risk + 3 * v.pos.d(p) - 5 * choices, p))
        })
        .min()
        .map(|(_, p)| p)
}

impl Course {
    pub(crate) fn redirect(&self, p: Cell) -> bool {
        self.issued.is_some_and(|(_, q, _)| q.d(p) > 36)
    }
    pub(crate) fn sent(&mut self, from: Cell, to: Cell, at: u32) {
        if self
            .issued
            .is_none_or(|(p, q, _)| p.d(from) > 4 || q.d(to) > 36)
        {
            self.issued = Some((from, to, at));
        }
    }

    fn progress(&mut self, p: Cell, now: u32) {
        if let Some((from, goal, at)) = self.issued {
            if p.d(from) > 4 || p == goal {
                self.issued = None
            } else if now.saturating_sub(at) >= 192 {
                self.avoid = Some((goal, now.saturating_add(480)));
                self.issued = None;
                self.selection = None;
            }
        }
        self.avoid = self.avoid.filter(|&(_, until)| now < until);
    }

    fn choose(
        &self,
        t: &Turn,
        v: Object,
        at: Cell,
        roads: &Network,
        others: &[Cell],
    ) -> Option<Cell> {
        let screen = Screen::read(t, v);
        let spy = t.book.profile(v).spy;
        let from = v.pos;
        let mut options = Vec::with_capacity(14);
        if let Some((g, p)) = self.selection
            && g == at
            && from.d(p) > 4
            && p.d(at) < from.d(at)
        {
            options.push(p)
        }
        for lane in roads.lanes.iter().take(4) {
            if lane.cells.is_empty() {
                continue;
            }
            let p = lane.leg(from, at);
            if p != at && from.d(p) <= 24 * 24 {
                options.push(p);
            }
        }
        if from.d(at) <= 16 * 16
            && let Some(p) = door(t, from, at)
        {
            options.push(p)
        }
        for side in [0, -8, 8, -14, 14, -18, 18] {
            let p = leg(from, at, 14, side);
            if p != at && p.d(at) < from.d(at) {
                options.push(p);
            }
        }
        options
            .into_iter()
            .filter_map(|p| {
                if self.avoid.is_some_and(|(q, _)| q.d(p) <= 25)
                    || spy && crate::infiltration::blocked(t, from, p)
                {
                    return None;
                }
                let score = screen.price(t, from, p, at)?;
                let traffic = if others.iter().any(|&q| q.d(p) <= 36) {
                    24
                } else {
                    0
                };
                let keep = if self.selection.is_some_and(|(g, q)| g == at && q.d(p) <= 25) {
                    8
                } else {
                    0
                };
                Some((score + traffic - keep, p))
            })
            .min()
            .map(|(_, p)| p)
    }

    /// A distant building can already have a valid entry offer. Making
    /// that final click now would let the engine choose the entire route.
    pub(crate) fn on_foot(
        &mut self,
        t: &Turn,
        u: Object,
        site: Target,
        roads: &Network,
    ) -> Approach {
        self.progress(u.pos, t.w.frame);
        let spy = t.book.profile(u).spy;
        let at = site.center();
        if gap(at, site.stats.footprint, u.pos) <= 5 {
            if crate::raiders::exposed(t, at, spy)
                && crate::raiders::exposed(t, u.pos, spy)
                && !t.intel.knowledge.avoid(u.pos, at)
                && (!spy || crate::infiltration::safe_destination(t, u.pos, site))
            {
                return Approach::Enter;
            }
            return Approach::Wait;
        }
        let Some(p) = self.choose(t, u, at, roads, &[]) else {
            return Approach::Wait;
        };
        self.selection = Some((at, p));
        Approach::Walk(p)
    }

    pub(super) fn next(
        &mut self,
        t: &Turn,
        v: Object,
        goal: Cell,
        roads: &Network,
        others: &[Cell],
        spy: bool,
    ) -> Step {
        let now = t.w.frame;
        let from = v.pos;
        self.progress(from, now);
        if self.blocked.is_some_and(|f| now.saturating_sub(f) >= 320) {
            self.returning = true;
        }
        if self.returning && from.d(t.w.home) <= 100 {
            return Step::Recall;
        }
        if !self.returning && self.veto == Some(now) {
            return self.wait(now);
        }
        let at = if self.returning { t.w.home } else { goal };
        if !self.returning && from.d(at) <= 20 * 20 {
            let live = t.intel.targets.iter().find(|e| {
                e.enemy && e.stats.building && e.center() == at && e.object.hp != Some(0)
            });
            if let Some(&site) = live
                && crate::raiders::enterable(t, site, spy)
                && crate::raiders::exposed(t, at, spy)
            {
                if gap(at, site.stats.footprint, from) <= 2
                    && crate::raiders::exposed(t, from, spy)
                    && (!spy || crate::infiltration::safe_destination(t, from, site))
                {
                    if let Some(p) = closer(t, v, site, spy)
                        && !self.avoid.is_some_and(|(q, _)| q.d(p) <= 25)
                    {
                        self.selection = Some((at, p));
                        return Step::Walk(p);
                    }
                    return Step::Exit;
                }
            } else if from.d(at) <= 12 * 12 || t.map.visible(at) {
                return self.wait(now);
            }
        }
        // Re-price the previous leg, including the segment in front of
        // the car. A new contact can intercept it far from its end.
        let Some(p) = self.choose(t, v, at, roads, others) else {
            return self.wait(now);
        };
        self.blocked = None;
        let selected = Step::Walk(p);
        self.selection = Some((at, p));
        selected
    }
    fn wait(&mut self, now: u32) -> Step {
        self.selection = None;
        if now.saturating_sub(*self.blocked.get_or_insert(now)) >= 640 {
            Step::Recall
        } else {
            Step::Hold
        }
    }
}
