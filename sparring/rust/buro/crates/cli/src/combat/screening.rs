//! Shared evaluation for purchasing a screen and choosing its tactical targets.
//! The reach is an intervention radius, not a weapon range. This module owns
//! neither queue priority nor unit assignment.
use crate::{options::Overrides, rules::Stats, strategic::Target};
use buro_search::SCALE;
/// Target time in frames for a vehicle pair to remove the threat.
pub(crate) const QUICK: i32 = 120;
/// Cells from an own house or a man in his trench within which he is met.
const MEET: i32 = 18;
/// The same for artillery, and the range in cells that makes it one.
const SIEGE: i32 = 24;
const OUTRANGES: i32 = 14;
/// Share of the health that his weapon may take from a hound with each shot.
const SCRATCH: i32 = 8;

/// Frames that this weapon needs for him alone, or nothing if it is useless.
pub(crate) fn frames(own: &Stats, foe: &Stats, hp: i32) -> i32 {
    // Missiles leave the car in pairs. Counted singly they took too long, and
    // no car was ever ordered.
    let hit = own.primary.damage(foe) * own.primary.burst.max(1);
    if hit <= 0 || own.primary.reload <= 0 || own.primary.range < 4 * SCALE {
        return 0;
    }
    let left = (foe.full * hp / 100).max(1);
    (left + hit - 1) / hit * own.primary.reload
}

/// Whether this shoots so far that nobody at home reaches it. One rocket
/// launcher stood alone seventeen cells from the yard for 4,000 frames, broke
/// a Grand Cannon and the yard, and nine men with missiles lay beside them.
pub(crate) fn artillery(s: &Stats) -> bool {
    !s.air && !s.building && !s.naval && s.primary.range >= OUTRANGES * SCALE
}

/// Whether vehicles go for him, and from how far.
pub(crate) fn reach(e: &Target, policy: &Overrides) -> Option<i32> {
    match e.object.category {
        "infantry" if e.stats.deploys_radiation() => Some(MEET),
        "vehicle" if policy.on("rocket-hunt") && artillery(&e.stats) => Some(SIEGE),
        _ => None,
    }
    .filter(|_| e.enemy)
}

/// Whether his weapon does no harm to this vehicle that would matter. Rockets
/// that take seconds to land miss everything that drives.
pub(crate) fn harmless(own: &Stats, foe: &Stats) -> bool {
    artillery(foe) || foe.primary.damage(own).max(0) * SCRATCH <= 2 * own.full.max(1)
}

/// Whether two of these kill him before they are in danger.
pub(crate) fn fits(own: &Stats, foe: &Stats) -> bool {
    let need = frames(own, foe, 100);
    !own.air && own.primary.ground && need > 0 && need <= 2 * QUICK && harmless(own, foe)
}

/// Require a present, hostile field carrier inside the existing intervention
/// radius. The same condition expires a local mission and its urgency.
pub(crate) fn local_field(t: &super::Turn, e: Target) -> bool {
    e.object.category == "infantry"
        && e.object.hp != Some(0)
        && e.stats.deploys_radiation()
        && t.policy.knobs.on("field-intercept")
        && t.policy.knobs.on("field-caution")
        && reach(&e, &t.policy.knobs).is_some_and(|r| {
            t.w.bases
                .iter()
                .any(|b| b.hp != Some(0) && b.pos.d(e.center()) <= r * r)
        })
}

/// Both the buyer and the mission owner require a real, usable jump.
pub(crate) fn intercepts(own: &Stats, foe: &Stats) -> bool {
    own.rad_immune() && foe.deploys_radiation() && own.can_parasite(foe)
}
