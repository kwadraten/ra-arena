//! Aim new posts at today's visible approach. A hypothetical crew used
//! for placement never protects a base in the defensive strength estimate.
use super::*;
use crate::ballistics::{edge, structure_center_distance};
use crate::rules::Stats;

/// An index into this turn's sightings. Each approach is projected at
/// most once even if several existing posts and a new site need it.
pub(super) struct Approach {
    target: usize,
    next: std::cell::OnceCell<Cell>,
}

impl Approach {
    pub(super) fn incoming(t: &Turn) -> Vec<Self> {
        t.intel
            .targets
            .iter()
            .enumerate()
            .filter(|(_, e)| rifle(t, e))
            .map(|(target, _)| Self {
                target,
                next: Default::default(),
            })
            .collect()
    }

    fn through(&self, t: &Turn, gun: &Stats) -> Option<Crossing> {
        let e = &t.intel.targets[self.target];
        let hit = gun.hit(&e.stats);
        (hit.damage > 0 && hit.reload > 0 && hit.range > hit.min).then(|| Crossing {
            now: e.center(),
            next: *self.next.get_or_init(|| crossing(t, e)),
            target: Some(self.target),
            min: hit.min,
            range: hit.range,
        })
    }

    pub(super) fn covered(&self, t: &Turn, gun: &Stats, at: Cell) -> bool {
        self.through(t, gun).is_some_and(|c| {
            [c.now, c.next]
                .into_iter()
                .any(|p| c.gap(p, at, gun.footprint) == 0)
        })
    }
}

struct Crossing {
    now: Cell,
    next: Cell,
    target: Option<usize>,
    min: i32,
    range: i32,
}

const LIVE_MISS: i32 = 650;

impl Crossing {
    fn gap(&self, p: Cell, at: Cell, size: (i32, i32)) -> i32 {
        let d = structure_center_distance(p, at, size);
        (d - self.range).max(self.min - d).max(0)
    }

    fn approach_cost(&self, at: Cell, size: (i32, i32)) -> i32 {
        let next = self.gap(self.next, at, size);
        // A distant column may still be outside every arc. Retain
        // its direction without pricing it above a blocked exit.
        let far = (next - 12 * SCALE).clamp(0, 36 * SCALE);
        i32::from(next > 0) * 950 + (next.min(12 * SCALE) * 30 + far * 10) / SCALE
    }
}

pub(crate) struct Assault(Vec<Crossing>);

/// A short forecast toward the closest exposed foundation. An ambiguous
/// track is useful as a position, never as a velocity.
fn crossing(t: &Turn, e: &crate::strategic::Target) -> Cell {
    let now = e.center();
    let goal = t
        .w
        .bases
        .iter()
        .filter(|b| {
            b.hp != Some(0)
                && b.pos.d(t.w.home) <= GATE.0 * GATE.0
                && matches!(
                    t.book.kind(b.code),
                    Kind::ConYard | Kind::Barracks | Kind::Refinery | Kind::Factory | Kind::Power
                )
        })
        .map(|b| edge(b.pos, t.book.profile(*b).footprint, now))
        .min_by_key(|&p| (p.d(now), p))
        .unwrap_or(t.w.home);
    let to = t
        .intel
        .knowledge
        .current_track(*e, t.w.frame)
        .and_then(|track| crate::memory::projected(track, t.w.frame, e.stats.speed))
        .filter(|p| p.d(goal) < now.d(goal))
        .unwrap_or(goal);
    let length = now.d(to).isqrt().max(4);
    Cell(
        now.0 + (to.0 - now.0) * 4 / length,
        now.1 + (to.1 - now.1) * 4 / length,
    )
}

impl Assault {
    /// One survey per offered defense type, independent of the number
    /// and order of legal foundations in this observation.
    pub(crate) fn read(t: &Turn, code: &str, guard: &Pickets) -> Option<Self> {
        Self::read_through(t, code, guard, usize::MAX)
    }

    /// Reserve interception considers a bounded prefix of sightings. Use
    /// the same prefix for its forecast and its immediate shots.
    pub(crate) fn read_through(t: &Turn, code: &str, guard: &Pickets, last: usize) -> Option<Self> {
        if !t.policy.knobs.on("rush-sentries") || !emplacement(t, code) {
            return None;
        }
        let gun = crate::strategic::garrisoned(t.book, t.book.get(code, "building", 0, None));
        let waves: Vec<_> = guard
            .approaches
            .iter()
            .take_while(|route| route.target <= last)
            .filter_map(|route| route.through(t, &gun))
            .collect();
        (waves.len() >= crate::shelters::VISITORS).then_some(Self(waves))
    }

    /// A likely landing can direct a gun, never supply a live target
    /// or offset the exposure cost of a real enemy.
    pub(crate) fn landing(
        t: &Turn,
        code: &str,
        shore: impl FnOnce() -> Option<Cell>,
    ) -> Option<Self> {
        if !t.policy.knobs.on("beach-watch") || !emplacement(t, code) {
            return None;
        }
        let cell = shore()?;
        let gun = crate::strategic::garrisoned(t.book, t.book.get(code, "building", 0, None));
        let slot = gun.guns(false).max_by_key(|s| s.range)?;
        Some(Self(vec![Crossing {
            now: cell,
            next: cell,
            target: None,
            min: slot.min,
            range: slot.range,
        }]))
    }

    /// Approaches keep the sighting order through both filters. An
    /// intercept outside this line still needs the ordinary tactical bid.
    pub(crate) fn contains(&self, target: usize) -> bool {
        self.0
            .binary_search_by_key(&Some(target), |c| c.target)
            .is_ok()
    }

    /// The reserve already values actual shots individually. Add only
    /// the forecast part of the same price, in units of one live shot.
    pub(crate) fn approach_loss(&self, at: Cell, size: (i32, i32), shot: i64) -> i64 {
        self.0
            .iter()
            .map(|c| i64::from(c.approach_cost(at, size)))
            .sum::<i64>()
            * shot
            / i64::from(LIVE_MISS)
    }

    /// Remove ordinary exposure only for riflemen this post can engage.
    /// The bounded price of missing the approach is smaller than a seal
    /// or a blocked exit. Tanks, aircraft and other threats retain full cost.
    pub(crate) fn coverage(&self, at: Cell, size: (i32, i32)) -> (i32, i32) {
        let mut exposed = 0;
        let mut cost = 0;
        for c in &self.0 {
            if c.target.is_some() {
                exposed += exposure(at, c.now);
            }
            cost += i32::from(c.gap(c.now, at, size) > 0) * LIVE_MISS + c.approach_cost(at, size);
        }
        (exposed, cost / self.0.len() as i32)
    }
}

/// Contribution of a hostile to the usual building exposure penalty.
pub(crate) fn exposure(at: Cell, hostile: Cell) -> i32 {
    (100 - at.d(hostile)).max(0)
}
