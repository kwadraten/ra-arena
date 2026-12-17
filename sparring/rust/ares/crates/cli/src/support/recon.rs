//! Information gain for one-click reconnaissance in public observations.
//! A static deposit or starting cell says nothing about who occupies it.
use super::{Activity, Cell, Kind, Turn};
use crate::rules::Kind as TypeKind;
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

fn useful(t: &Turn, p: Cell) -> bool {
    t.map.in_playfield(p)
        && !t.map.visible(p)
        && t.map.age(p, t.w.frame).is_none_or(|age| age >= 900)
}

/// Prefer likely production, then unknown starting positions and contested income.
/// This estimate never confirms a contact or authorizes an attack.
pub(super) fn choose(t: &Turn, r: i32) -> Option<Cell> {
    let atlas = &t.map.atlas;
    let k = &t.intel.knowledge;
    let mut best = None;
    let mut offer = |p: Cell, weight: i32| {
        if t.w.home.d(p) <= 64 || !useful(t, p) {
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
        let key = (weight * (gain + 6), Reverse(p.d(t.w.home)), Reverse(p));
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
        offer(contact.cell, if key { 16 } else { 9 });
    }
    if let Some(goal) = k.stale_goal {
        offer(goal, 14);
    }
    for &p in atlas.starts.iter().take(8) {
        offer(p, 12);
    }
    if let Some(p) = atlas.opposite {
        offer(p, 12);
    }
    for field in atlas.fields.iter().take(128) {
        let weight = 5 + (field.cells / 20).clamp(0, 3) + i32::from(field.gems > 0) * 2;
        offer(field.pos, weight);
    }
    for &p in atlas.objectives.iter().take(64) {
        offer(p, 8);
    }
    if let Some(p) = t.intel.objective {
        offer(p, 7);
    }
    if best.is_none()
        && t.w.home != t.w.rally
        && let Some(p) = t.map.frontier(t.w.home, t.w.rally)
    {
        let q = Cell(
            p.0 + (t.w.rally.0 - p.0).clamp(-r, r),
            p.1 + (t.w.rally.1 - p.1).clamp(-r, r),
        );
        if t.w.home.d(q) > 64 && useful(t, q) {
            return Some(q);
        }
    }
    best.map(|(_, _, Reverse(p))| p)
}

/// Retain only cells which were not visible at submission. A scout or an ally
/// may contribute the new vision. We never count this as proof of a specific source.
pub(super) struct Probe {
    cells: Vec<Cell>,
    deadline: u32,
}

impl Probe {
    pub(super) fn start(t: &Turn, kind: Kind, p: Cell, r: i32) -> Self {
        let horizon = if kind == Kind::SpyPlane { 1200 } else { 96 };
        Self {
            cells: stencil(p, r)
                .into_iter()
                .filter(|&q| useful(t, q))
                .collect(),
            deadline: t.w.frame.saturating_add(horizon),
        }
    }

    pub(super) fn observe(&self, t: &Turn, tasks: &mut Activity) -> bool {
        if t.w.frame > self.deadline {
            tasks.events.push("recon_unconfirmed");
            false
        } else if self.cells.iter().any(|&p| t.map.visible(p)) {
            tasks.events.push("recon_view");
            false
        } else {
            true
        }
    }
}
