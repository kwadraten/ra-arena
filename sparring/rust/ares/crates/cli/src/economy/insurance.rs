//! A repair depot as an insurance for the yard. A new construction vehicle
//! needs one beside the war factory. Fifteen of sixteen games against the same
//! tank army ended with the yard lost between the frames 13,000 and 26,000 and
//! no depot standing. One house lived on for 38,000 frames with money that
//! nothing but tanks could be bought with.
use super::*;
use crate::production::Production;

/// The first column comes from 9,000 on, and the depot takes 600 frames.
const FROM: u32 = 7_500;
/// Refineries and workers that come first.
const DOCKS: usize = 2;
const HANDS: usize = 3;
/// With tanks at the gates men come first, unless there is money for both.
const BOTH: i32 = 2_000;
/// The new vehicle starts as soon as there is something to start it with.
const START: i32 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Need {
    Depot,
    Vehicle,
}

#[derive(Clone, Copy, Debug)]
struct State {
    frame: u32,
    cash: i32,
    /// Yards and vehicles that become one.
    yards: usize,
    factories: usize,
    depots: usize,
    docks: usize,
    workers: usize,
    /// Tanks are close to the base.
    near: bool,
}

fn need(s: State) -> Option<Need> {
    if s.factories == 0 {
        return None;
    }
    if s.yards == 0 {
        let start = s.depots > 0 && s.workers > 0 && s.cash >= START;
        return start.then_some(Need::Vehicle);
    }
    let settled = s.frame >= FROM && s.docks >= DOCKS && s.workers >= HANDS;
    (s.depots == 0 && settled && (!s.near || s.cash >= BOTH)).then_some(Need::Depot)
}

fn wanted(t: &Turn) -> Option<Need> {
    if !t.policy.knobs.on("spare-yard") || t.policy.maritime() {
        return None;
    }
    let kind = |k| t.w.count_codes(t.book.codes_of_kind(k));
    let role = |r| t.w.count_codes(t.book.codes_of_role(r));
    need(State {
        frame: t.w.frame,
        cash: t.w.cash.unwrap_or(0),
        yards: kind(Kind::ConYard) + role(Role::Mcv),
        factories: t.w.count(FACTORY),
        depots: t.w.count(crate::knowledge::REPAIR_CODES),
        docks: kind(Kind::Refinery),
        workers: role(Role::Miner),
        near: armor::close(t),
    })
}

fn serves(t: &Turn, code: &str, need: Need) -> bool {
    match need {
        Need::Depot => crate::knowledge::is_repair_depot(code),
        Need::Vehicle => t.book.role(code) == Role::Mcv,
    }
}

/// Whether this purchase comes before tanks and refineries.
pub(super) fn urgent(t: &Turn, code: &str) -> bool {
    (crate::knowledge::is_repair_depot(code) || t.book.role(code) == Role::Mcv)
        && wanted(t).is_some_and(|n| serves(t, code, n))
}

pub(super) fn request(t: &Turn, p: &Production) -> Option<(u8, String)> {
    let need = wanted(t)?;
    let code = (t.w.offers.iter())
        .filter(|a| a["kind"] == "produce")
        .map(|a| text(a, "type"))
        .find(|c| serves(t, c, need) && !p.requested(c))?;
    let priority = if need == Need::Vehicle { 251 } else { 240 };
    Some((priority, code.to_owned()))
}

#[cfg(test)]
mod tests;
