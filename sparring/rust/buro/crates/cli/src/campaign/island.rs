//! Which commanders can receive the fleet this turn. No purchase or order
//! is made here. Every buyer, pilot and scout reads the same public facts.
pub(crate) mod assault;
use crate::{
    campaign::{Country, Opening},
    combat::Turn,
    options::MatchMode,
    world::Cell,
};

/// A heading belongs to one unambiguous, current sighting. Ship aliases
/// and positions projected through fog do not establish a course.
pub(crate) fn ferry_course(t: &Turn, e: &crate::strategic::Target) -> Option<Cell> {
    if !crate::knowledge::TRANSPORT_CODES.contains(&e.object.code)
        || !t.policy.knobs.on("beach-watch")
    {
        return None;
    }
    let track = t.intel.knowledge.current_track(*e, t.w.frame)?;
    crate::memory::projected(track, t.w.frame, e.stats.speed)
}

/// Within 30 degrees of direct approach. A crossing or a turn away cannot
/// qualify on distance alone.
pub(crate) fn closing_on(p: Cell, next: Cell, at: Cell) -> bool {
    let (range, step, future) = (
        i64::from(p.d(at)),
        i64::from(p.d(next)),
        i64::from(next.d(at)),
    );
    let dot2 = range + step - future;
    future < range && dot2 * dot2 >= 3 * range * step
}

/// Where a currently visible ferry is closing on our shore. A hypothesis
/// in the fog may warrant another look but cannot call defenders. No enemy
/// manifest is available, so this only extends the local warning window.
pub(crate) fn approach(t: &Turn, e: &crate::strategic::Target) -> Option<Cell> {
    use crate::rules::Kind;
    let next = ferry_course(t, e)?;
    let p = e.center();
    t.w.bases
        .iter()
        .filter(|b| {
            p.d(b.pos) <= 22 * 22
                && next.d(b.pos) <= 17 * 17
                && closing_on(p, next, b.pos)
                && b.hp != Some(0)
                && t.map.land_reachable(b.pos)
                && matches!(
                    t.book.kind(b.code),
                    Kind::ConYard
                        | Kind::Factory
                        | Kind::Refinery
                        | Kind::Power
                        | Kind::Barracks
                        | Kind::Lab
                        | Kind::Oil
                )
        })
        .map(|b| b.pos)
        .min_by_key(|at| (next.d(*at), *at))
}

/// Separate the need to cross water from the choice of shipyard planner.
/// An offshore-only opening needs the same protection while the ground
/// survey is incomplete. It grants no transport, purchase or capture rights.
pub(crate) fn crossing(t: &Turn) -> bool {
    t.policy.maritime()
        && (t.policy.sealed
            || t.intel.directive.opening == Opening::Island
            || t.intel.directive.operation.cut_off()
            || t.policy.megawealth()
                && !t.map.atlas.islets.is_empty()
                && t.map.atlas.wells.is_empty()
                && t.w
                    .count_codes(t.book.codes_of_kind(crate::rules::Kind::Oil))
                    == 0)
}

/// The oil economy keeps its own buyer even when separated by water.
pub(crate) fn active(t: &Turn) -> bool {
    t.policy.knobs.on("sea-chain") && !t.policy.megawealth() && crossing(t)
}

/// Only one buyer is allowed to plan the main fleet. Outside this chain
/// the generic air and naval planner can still request a ship.
pub(crate) fn directs_fleet(t: &Turn) -> bool {
    active(t) && (t.policy.knobs.on("dolphins") || doctrine(t) != Doctrine::Standard)
}

/// Each island has one fleet planner. The standard planner handles missing
/// public country information and other modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Doctrine {
    Standard,
    Soviet,
    Yuri,
}

pub(crate) fn doctrine(t: &Turn) -> Doctrine {
    if t.policy.mode != MatchMode::NavalWar || !active(t) {
        return Doctrine::Standard;
    }
    match t.intel.directive.country {
        c if c.soviet() && t.policy.knobs.on("soviet-fleet") => Doctrine::Soviet,
        Country::Yuri if t.policy.knobs.on("yuri-economy") => Doctrine::Yuri,
        _ => Doctrine::Standard,
    }
}

/// Both reconnaissance overflights and unladen transports may extend
/// this search. Their own orders still depend on execution rights.
pub(crate) fn fleet_scout_enabled(t: &Turn) -> bool {
    t.policy.knobs.on("fleet-scout") && t.policy.mode == MatchMode::NavalWar
}
/// Only final campaign orders can release a unit for a survey.
pub(crate) fn fleet_scout(t: &Turn) -> bool {
    fleet_scout_enabled(t) && active(t)
}
/// The same release conditions govern hiring a fresh ferry and
/// assigning one already observed on the water.
pub(crate) fn scout_ferry(t: &Turn) -> bool {
    fleet_scout(t) && t.policy.knobs.on("specials") && t.w.view["exploredTerrain"].is_array()
}

/// A fresh look needs at least a minute of darkness.
pub(crate) fn survey_due(t: &Turn, p: Cell) -> bool {
    t.map.in_playfield(p) && t.map.unscouted(p, t.w.frame, 900)
}

/// Shared camera and ferry hints. A shell may have cleared a building
/// whose anchor is visible but unsampled. Keep that contact in memory,
/// and reserve the search for it once another observation would help.
/// The flag distinguishes wells near the rival's base from other islets.
pub(crate) fn survey_wells(t: &Turn) -> impl Iterator<Item = (Cell, bool)> {
    let atlas = &t.map.atlas;
    let window = atlas
        .finale
        .filter(|_| {
            fleet_scout(t)
                && !t
                    .intel
                    .knowledge
                    .contacts
                    .iter()
                    .any(|c| c.fixed && survey_due(t, c.cell))
        })
        .map(|since| t.w.frame.saturating_sub(since));
    atlas.islets.iter().take(64).copied().filter_map(move |p| {
        let elapsed = window?;
        if t.w.home.d(p) <= 64
            || !survey_due(t, p)
            || !t.map.surveyable(p)
            || t.map.age(p, t.w.frame).is_some_and(|age| age <= elapsed)
            || t.w.bases.iter().any(|b| b.pos == p)
        {
            return None;
        }
        let near = atlas
            .opposite
            .is_some_and(|seat| !assault::outside(p, seat));
        Some((p, near))
    })
}
