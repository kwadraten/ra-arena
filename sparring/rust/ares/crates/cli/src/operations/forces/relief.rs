//! Attribute threats to the front they can actually reach. Do not count
//! opposing units spotted in one district both as its attackers and as
//! certain reinforcements on the far side of the map.
use super::*;

pub(super) struct Window<'a> {
    pub survey: Option<&'a Survey>,
    pub tank: Stats,
    pub center: Cell,
    pub owner: &'a str,
    pub arrival: i32,
}

impl Window<'_> {
    fn separated(&self, t: &Turn, site: Cell) -> bool {
        t.map.has_terrain() && self.survey.is_some_and(|m| m.separated(site, self.center))
    }
    pub(super) fn delivery(&self, t: &Turn, site: &Sighting) -> Option<i32> {
        if !site.fixed {
            return None;
        }
        match site.stats.factory {
            "aircraft" => Some(0),
            "infantry" | "vehicle" => {
                if self.separated(t, site.pos) {
                    return Some(1_000_000);
                }
                // Optimistic first arrival. The reserve stays conservative
                // when a producer can emit tanks and infantry at once.
                let gap = point(site.pos).distance(point(self.center))
                    - self.tank.primary.range
                    - 4 * SCALE;
                Some(gap.max(0) / self.tank.speed.max(1))
            }
            _ => None,
        }
    }
    pub(super) fn credit(&self, t: &Turn, e: &Sighting, out: &mut Relief) -> i32 {
        let face = e.force();
        if face <= 0 {
            return 0;
        }
        let d = point(e.pos).distance(point(self.center));
        let direct = d <= (e.radius + 2) * SCALE;
        let terrain = !e.stats.air && !e.stats.aircraft && !e.stats.amphibious;
        if !direct && (e.stats.speed <= 0 || terrain && (e.stats.naval || self.separated(t, e.pos)))
        {
            out.cut_off += face;
            return 0;
        }
        let mut eta = (d - (e.radius + 5) * SCALE).max(0) / e.stats.speed.max(1);
        let near = d <= 12 * SCALE || eta <= 96;
        let delta = Cell(self.center.0 - e.pos.0, self.center.1 - e.pos.1);
        let direction = delta.0 * e.heading.0 + delta.1 * e.heading.1;
        // A third house can interfere locally or move toward the fight.
        // Its distant idle army does not reinforce every rival on the map.
        if !near
            && !self.owner.is_empty()
            && !e.owner.is_empty()
            && e.owner != self.owner
            && direction <= 0
        {
            out.other_front += face;
            return 0;
        }
        let own_front = !near
            && e.seen
            && t.w.bases.iter().any(|b| {
                b.pos.d(e.pos) <= (e.radius + 3).pow(2)
                    && matches!(
                        t.book.kind(b.code),
                        Kind::ConYard | Kind::Refinery | Kind::Factory
                    )
            });
        let retreating = direction < -(d / (2 * SCALE)).max(1);
        if !near && (own_front || retreating) {
            // Allow several decisions to disengage and reverse course.
            eta += if own_front { 96 } else { 48 };
        }
        let share = if near {
            100
        } else if eta <= self.arrival + 160 {
            70
        } else if eta <= self.arrival + 384 {
            30
        } else {
            0
        };
        let mut part = face * share / 100;
        if own_front {
            // The same visible raiders are already causing a home reserve.
            // Split the two hypotheses, retaining some ability to return.
            part /= 2;
            out.other_front += face - part;
        }
        if near {
            out.local += part;
        } else {
            out.reinforce += part;
        }
        if !e.seen {
            out.memory += part;
        }
        part
    }
}
