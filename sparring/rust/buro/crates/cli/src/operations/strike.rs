//! A distant guard creates a deadline. Armoured strength alone cannot
//! establish whether this formation can remove the exposed building.
use super::*;
use crate::ballistics;
use buro_strategy::{
    race::{Salvo, first_breach},
    timing::Strike,
};

fn fire(u: Object, s: &Stats, target: &Sighting, survey: Option<&Survey>) -> Option<(Salvo, u32)> {
    let h = s.hit(&target.stats);
    if h.damage <= 0 || h.reload <= 0 || h.suicide || h.min > h.range || !s.body_known {
        return None;
    }
    let slot = s.selected(&target.stats)?;
    if slot.spawner || slot.inaccurate {
        return None;
    }
    let burst = i32::from(h.burst.max(1));
    let rounds = if s.ammo < 0 {
        u32::MAX
    } else {
        // No hypothetical return to a pad or resupply under fire.
        let available = u.raw["ammo"].as_i64()?.clamp(0, i64::from(s.ammo)) as i32;
        if available < burst {
            return None;
        }
        (available / burst) as u32
    };
    let distance = ballistics::structure_center_distance(u.pos, target.pos, target.stats.footprint);
    let reach = h.range + ballistics::footprint_radius(target.stats.footprint, slot.arcing);
    let travel = ballistics::closing(distance, h.min, reach, s.speed)?;
    if travel > 0 && approach::separated(survey, u.pos, s, target.pos) {
        return None;
    }
    let opening = ballistics::opening(u, s, travel, h.reload)?;
    let flight = slot.flight(distance.clamp(h.min, h.range)).unwrap_or(16);
    let arrival = opening + ballistics::aim_delay(slot.inviso) + flight + 4 * (burst - 1);
    Some((ballistics::sustained(h, arrival), rounds))
}

impl Enemy {
    /// Keep the original spare-armour budget as a lower bound on cost.
    /// Actual guns can disprove this quote, never recruit more shooters.
    pub(super) fn timed_strike(
        &self,
        mut quote: Strike,
        foes: &[Sighting],
        participants: &[(Object, Stats)],
        survey: Option<&Survey>,
        spare: usize,
    ) -> Option<Strike> {
        let mut eligible = foes
            .iter()
            .filter(|e| e.fixed && e.seen && e.owner == self.owner && Some(e.pos) == self.goal);
        let target = eligible.next()?;
        if eligible.next().is_some() || !target.stats.body_known || target.hp <= 0 {
            return None;
        }
        let hp = (u64::try_from(target.stats.full).ok()? * target.hp.clamp(1, 100) as u64)
            .div_ceil(100) as u32;
        let mut fire: Vec<_> = participants
            .iter()
            .filter_map(|(u, s)| fire(*u, s, target, survey))
            .collect();
        // A bounded estimate, not a tactical assignment. Earlier volleys
        // take priority, with a deterministic tie-break for mixed columns.
        fire.sort_unstable_by_key(|&(gun, n)| {
            (gun.arrive, Reverse(gun.damage), gun.reload, Reverse(n))
        });
        fire.truncate(spare.min(48));
        // The longest reported return window is 2,400 frames. Movement
        // and reloading can both run before this formation makes contact.
        let hit = first_breach(&fire, hp, quote.approach_frames, 2400)?;
        quote.effect_frames = quote.effect_frames.max(hit - quote.approach_frames);
        Some(quote)
    }
}
