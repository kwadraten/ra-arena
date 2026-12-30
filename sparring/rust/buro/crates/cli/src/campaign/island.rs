//! Which commanders can receive the fleet this turn. No purchase or order
//! is made here. Every buyer, pilot and scout reads the same public facts.
pub(crate) mod assault;
use crate::{
    campaign::{Country, Opening},
    combat::Turn,
    options::MatchMode,
    world::Cell,
};

/// Whether the seats are parted by water and the chain is the plan.
pub(crate) fn active(t: &Turn) -> bool {
    t.policy.knobs.on("sea-chain")
        && t.policy.maritime()
        && !t.policy.megawealth()
        && (t.intel.directive.opening == Opening::Island || t.intel.directive.operation.cut_off())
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
