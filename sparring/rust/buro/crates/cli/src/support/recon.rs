//! Information gain for one-click reconnaissance in public observations.
//! A static deposit or starting cell says nothing about who occupies it.
use super::{Activity, Cell, Kind, Turn};
use crate::{
    campaign::island::{self, survey_due as useful},
    combat::Camera,
    rules::Kind as TypeKind,
};
use std::cmp::Reverse;

fn stencil(p: Cell, r: i32) -> [Cell; 9] {
    // Sample the inner disc only. A flying camera may never reach this disc.
    let a = (2 * r / 3).max(1);
    [
        (0, 0),
        (-a, 0),
        (a, 0),
        (0, -a),
        (0, a),
        (-a, -a),
        (-a, a),
        (a, -a),
        (a, a),
    ]
    .map(|(x, y)| Cell(p.0 + x, p.1 + y))
}

/// Merge public tech sites and remote wells by cell. A well on a playbook
/// page is only a scouting hint. Once checked in this finale it loses its
/// extra weight, even if the camera has long since moved away.
pub(super) fn landmarks(t: &Turn, naval: bool) -> impl Iterator<Item = (Cell, (i32, bool))> {
    let atlas = &t.map.atlas;
    let mut sites = std::collections::BTreeMap::new();
    if let Some(p) = t.intel.objective {
        sites.insert(p, (7, false));
    }
    for &p in atlas.objectives.iter().take(64) {
        sites.insert(p, (8, false));
    }
    if naval {
        for (p, near) in island::survey_wells(t) {
            // A home well may lie just outside the sweep of the base.
            // Information gain alone favors distant neutral islets.
            sites.insert(p, (24, near));
        }
    }
    sites.into_iter()
}

/// Prefer likely production, then unknown starting positions and contested income.
/// This estimate never confirms a contact or authorizes an attack.
fn choose(t: &Turn, r: i32, gap: Option<Cell>) -> Option<Cell> {
    let naval = crate::campaign::island::fleet_scout(t);
    let retry = |p: Cell| naval && gap.is_some_and(|at| at.d(p) <= r * r);
    let atlas = &t.map.atlas;
    let k = &t.intel.knowledge;
    let mut best = None;
    let mut offer = |p: Cell, weight: i32, priority: bool| {
        if t.w.home.d(p) <= 64 || !useful(t, p) || naval && !t.map.surveyable(p) {
            return;
        }
        let mut gain = 0;
        for q in stencil(p, r) {
            if useful(t, q) {
                gain += if t.map.age(q, t.w.frame).is_none() {
                    3
                } else {
                    2
                };
            }
        }
        // A remembered house needs a fresh check before a ship can fire.
        // If the last attempt failed to show anything, try elsewhere
        // once. The same cell is still a fallback when no other area helps.
        let key = (
            !retry(p),
            naval && priority,
            weight * (gain + 6),
            Reverse(p.d(t.w.home)),
            Reverse(p),
        );
        best = Some(best.map_or(key, |b| key.max(b)));
    };
    for contact in k
        .contacts
        .iter()
        .filter(|c| c.fixed && c.quality < 100)
        .take(128)
    {
        let key = matches!(
            t.book.kind(&contact.code),
            TypeKind::ConYard | TypeKind::Factory | TypeKind::Refinery | TypeKind::Lab
        );
        offer(contact.cell, if key { 16 } else { 9 }, true);
    }
    if let Some(goal) = k.stale_goal {
        offer(goal, 14, false);
    }
    for &p in atlas.starts.iter().take(8) {
        offer(p, 12, false);
    }
    if let Some(p) = atlas.opposite {
        // At sea, a ship has little chance of finding an inland building.
        // Scout the most probable base first, while still respecting negative
        // evidence from the last overflight.
        // Looking behind the first rifle line belongs to the land opening.
        // An island without a naval survey grant uses ordinary scout ranks.
        let near = !naval
            && t.intel.directive.opening != crate::campaign::Opening::Island
            && crate::campaign::mobile_mines(t)
            && !t
                .intel
                .targets
                .iter()
                .any(|e| e.enemy && t.book.kind(e.object.code) == TypeKind::ConYard);
        offer(p, if naval || near { 28 } else { 12 }, false);
        // A dock may lie well outside the base. A land assault may have
        // revealed its frontage but missed the yard just behind it.
        if (naval || near) && (!useful(t, p) || retry(p)) {
            let rings = if naval { [2 * r, 3 * r] } else { [r / 2, r] };
            for q in rings.into_iter().flat_map(|s| stencil(p, s)) {
                if t.map.surveyable(q) && t.map.age(q, t.w.frame).is_none() {
                    offer(q, 18, false);
                }
            }
        }
    }
    for field in atlas.fields.iter().take(128) {
        let weight = 5 + (field.cells / 20).clamp(0, 3) + i32::from(field.gems > 0) * 2;
        offer(field.pos, weight, false);
    }
    for (p, (weight, home_well)) in landmarks(t, naval) {
        offer(p, weight, home_well);
    }
    // A camera can settle questions across water or behind hostile guns.
    // It spends the same coverage and retry budget as mapped landmarks.
    for probe in &k.probes {
        offer(probe.at, probe.priority, probe.urgent());
    }
    if best.is_none()
        && t.w.home != t.w.rally
        && let Some(p) = t.map.frontier(t.w.home, t.w.rally)
    {
        let q = Cell(
            p.0 + (t.w.rally.0 - p.0).clamp(-r, r),
            p.1 + (t.w.rally.1 - p.1).clamp(-r, r),
        );
        if t.w.home.d(q) > 64 && useful(t, q) && (!naval || t.map.surveyable(q)) {
            return Some(q);
        }
    }
    best.map(|(.., Reverse(p))| p)
}

/// Flight observation runs before the opening is chosen. Resolve a proposed
/// footprint against the same final directive as the support decision.
pub(crate) fn camera_coverage(t: &Turn, tasks: &Activity) -> Option<(Cell, i32)> {
    tasks.cameras.iter().find_map(|camera| match *camera {
        Camera::Pending { center, radius } => Some((center, radius)),
        Camera::Candidate { radius, gap } => choose(t, radius, gap).map(|p| (p, radius)),
    })
}

/// Retain only cells which were not visible at submission. A scout or an ally
/// may contribute the new vision. We never count this as proof of a specific source.
#[derive(Default)]
pub(super) enum Probe {
    #[default]
    Ready,
    Pending {
        kind: Kind,
        point: Cell,
        cells: Vec<Cell>,
        radius: i32,
        deadline: u32,
    },
    Interrupted {
        kind: Kind,
        point: Cell,
        until: u32,
    },
}

impl Probe {
    pub(super) fn start(t: &Turn, kind: Kind, point: Cell, r: i32) -> Self {
        let horizon = if kind == Kind::SpyPlane { 1200 } else { 96 };
        Self::Pending {
            kind,
            point,
            radius: r,
            cells: stencil(point, r)
                .into_iter()
                .filter(|&q| useful(t, q))
                .collect(),
            deadline: t.w.frame.saturating_add(horizon),
        }
    }

    fn gap(&self, t: &Turn, source: Kind) -> Option<Cell> {
        match self {
            Self::Interrupted { kind, point, until } if *kind == source && t.w.frame <= *until => {
                Some(*point)
            }
            _ => None,
        }
    }

    pub(super) fn choose(&self, t: &Turn, source: Kind, r: i32) -> Option<Cell> {
        if matches!(self, Self::Pending { .. }) {
            return None;
        }
        choose(t, r, self.gap(t, source))
    }

    /// Share only sensor parameters, never a second target or visibility cache.
    pub(super) fn share(
        &self,
        t: &Turn,
        tasks: &mut Activity,
        offers: impl Iterator<Item = (Kind, super::Effect)>,
    ) {
        if let Self::Pending { point, radius, .. } = self {
            tasks.cameras.push(Camera::Pending {
                center: *point,
                radius: *radius,
            });
            return;
        }
        let mut available = std::collections::BTreeMap::new();
        for (kind, e) in offers {
            let score = kind.camera_score();
            if score > 0 {
                available.insert(
                    score,
                    Camera::Candidate {
                        radius: e.radius,
                        gap: self.gap(t, kind),
                    },
                );
            }
        }
        tasks.cameras.extend(available.into_values().rev());
    }

    pub(super) fn observe(&mut self, t: &Turn, tasks: &mut Activity) {
        match self {
            Self::Pending {
                kind,
                point,
                deadline,
                ..
            } if t.w.frame > *deadline => {
                tasks.events.push("recon_unconfirmed");
                // Bind the setback to the submitted power and location.
                // A later sighting, a new mission or a long pause clears it.
                *self = if island::fleet_scout_enabled(t) && !t.map.visible(*point) {
                    Self::Interrupted {
                        kind: *kind,
                        point: *point,
                        until: deadline.saturating_add(3_600),
                    }
                } else {
                    Self::Ready
                };
            }
            Self::Pending { cells, .. } if cells.iter().any(|&p| t.map.visible(p)) => {
                tasks.events.push("recon_view");
                *self = Self::Ready;
            }
            Self::Interrupted { point, until, .. }
                if t.w.frame > *until || t.map.visible(*point) =>
            {
                *self = Self::Ready;
            }
            _ => {}
        }
    }
}
