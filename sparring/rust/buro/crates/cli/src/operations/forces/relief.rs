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
    /// Distance and earliest response, before any delay for turning around.
    /// The same local screen counts immediately for both decisions.
    pub(super) fn earliest(&self, t: &Turn, e: &Sighting) -> Option<(i32, i32)> {
        let d = point(e.pos).distance(point(self.center));
        let direct = d <= (e.radius + 2) * SCALE;
        let terrain = !e.stats.air && !e.stats.aircraft && !e.stats.amphibious;
        if !direct && (e.stats.speed <= 0 || terrain && (e.stats.naval || self.separated(t, e.pos)))
        {
            return None;
        }
        let eta = (d - (e.radius + 5) * SCALE).max(0) / e.stats.speed.max(1);
        Some((d, if d <= 12 * SCALE || eta <= 96 { 0 } else { eta }))
    }
    pub(super) fn credit(&self, t: &Turn, e: &Sighting, out: &mut Relief) -> i32 {
        let face = e.force();
        if face <= 0 {
            return 0;
        }
        let Some((d, mut eta)) = self.earliest(t, e) else {
            out.cut_off += face;
            return 0;
        };
        let near = eta == 0;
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

impl Enemy {
    /// "Can reach the building" and "can remove the building before the
    /// guard returns" are different questions. Count only spare reference
    /// vehicles from this assessment. Neither an escort nor a future order
    /// provides demolition work now.
    pub(in crate::operations) fn strike(
        &self,
        spare: usize,
    ) -> Option<buro_strategy::timing::Strike> {
        if !self.open
            || self.owner.is_empty()
            || self.goal.is_none()
            || self.objective_work <= 0
            || spare < 2
        {
            return None;
        }
        Some(buro_strategy::timing::Strike {
            approach_frames: self.input.travel.try_into().ok()?,
            effect_frames: (self.objective_work as u32).div_ceil(spare.min(48) as u32),
        })
    }

    /// Only an observed move in this district can indicate an exposed
    /// production site. A second MCV parked alongside a live yard does not.
    pub(in crate::operations) fn relocating(&self, t: &Turn, foes: &[Sighting]) -> bool {
        let Some(goal) = self.goal.filter(|_| !self.owner.is_empty()) else {
            return false;
        };
        let mut moving = false;
        for e in foes
            .iter()
            .filter(|e| e.owner == self.owner && e.hp > 0 && e.pos.d(goal) <= 22 * 22)
        {
            if e.fixed && t.book.kind(e.name) == Kind::ConYard {
                return false;
            }
            moving |= !e.fixed
                && e.seen
                && e.heading != Cell(0, 0)
                && t.book.base_unit(e.name)
                && t.book.yard_for(e.name).is_some();
        }
        moving
    }

    /// A generator's projected loss is a reason to target it, never a
    /// report of disabled guns. Native contacts currently omit online.
    pub(in crate::operations) fn guns_offline(&self, t: &Turn) -> bool {
        let Some(goal) = self.goal.filter(|_| !self.owner.is_empty()) else {
            return false;
        };
        let mut found = false;
        for target in &t.intel.targets {
            let o = target.object;
            if !target.enemy
                || !target.stats.powered
                || !target.stats.building
                || target.danger <= 0
                || o.hp == Some(0)
                || text(o.raw, "owner") != self.owner
                || target.center().d(goal) > 22 * 22
            {
                continue;
            }
            if o.raw["online"] != false || o.raw["underConstruction"] != false {
                return false;
            }
            found = true;
        }
        found
    }

    /// How long a strict majority of the defender's mobile power remains
    /// away. A tied split or a few scouts cannot justify an earlier launch.
    pub(in crate::operations) fn return_time(
        &self,
        t: &Turn,
        foes: &[Sighting],
        tank: Stats,
        survey: Option<&Survey>,
    ) -> u32 {
        let Some(center) = self.goal.filter(|_| !self.owner.is_empty()) else {
            return 0;
        };
        let window = Window {
            survey,
            tank,
            center,
            owner: &self.owner,
            arrival: self.input.travel,
        };
        let mut away = Vec::new();
        let mut seen = 0;
        let mut remembered = 0;
        for e in foes {
            // The inventory also prices unarmed infiltration and demolition
            // threats. Their mission value is not a field army.
            if e.fixed
                || e.owner != self.owner
                || e.force() == 0
                || e.stats.spy
                || e.stats.engineer
                || e.stats.demolition
            {
                continue;
            }
            let Some((_, eta)) = window.earliest(t, e) else {
                continue;
            };
            if !e.seen {
                remembered += e.force();
                continue;
            }
            seen += e.force();
            if eta > 0 && !t.book.has_role(e.name, UnitRole::Miner) {
                away.push((eta.min(2400) as u32, e.force()));
            }
        }
        // Both priors can describe the same missing units. Treat the larger
        // as already present. Never infer absence from an old observation.
        let total = seen + remembered.max(self.input.hidden);
        let mut needed = (total / 2 + 1).max(tank.price);
        away.sort_unstable();
        for (eta, strength) in away.into_iter().rev() {
            needed -= strength;
            if needed <= 0 {
                return eta;
            }
        }
        0
    }
}
