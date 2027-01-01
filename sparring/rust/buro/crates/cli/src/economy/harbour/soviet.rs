//! Soviet shipyards need no laboratory to launch a submarine. The first
//! boats protect the building chain while it unlocks long-range missiles.
use super::*;
use crate::{campaign::island::assault, economy::nominations::Procurement};

const LINKS: &crate::knowledge::YardLinks =
    crate::knowledge::yard_links_for(crate::knowledge::Faction::Soviet);

/// The first escort must leave as a group. Calling it out for a distant
/// sighting, one boat at a time, costs the fleet before the first salvo.
pub(crate) fn screen(t: &Turn) -> usize {
    if t.w.faces_soviets() { 6 } else { 3 }
}

/// Two flak ships can cover a missile ship from both sides.
pub(crate) const ESCORT: usize = 2;

/// A swimmer can demolish the dock before its first submarine has even
/// turned around. A light flak gun on the water can intercept it. If a
/// submarine fleet shows up, the escort no longer gets the early slip.
fn patrol(t: &Turn) -> bool {
    t.policy.knobs.on("coast-patrol")
        && (t.intel.knowledge.contacts.iter().any(|c| {
            crate::airsea::landing::COMMANDOS.contains(&c.code.as_str())
                && t.w.frame.saturating_sub(c.seen) < 2_400
        }) || ((t.w.frame < 12_000 || t.w.count(&["DRED"]) > 0)
            && !t.w.faces_soviets()
            && last_ship(t).is_none()))
}

/// The first laboratory waits for operating income. Each extra refinery
/// supplies a worker without taking the line that builds ships.
fn building(t: &Turn, ore: i64, coast: bool) -> Option<&'static str> {
    let n = |code| t.w.count(&[code]);
    let cash = t.w.cash.unwrap_or_default();
    let surplus = t.w.surplus.unwrap_or_default();
    let dock = n(LINKS.naval);
    let chain = [
        (LINKS.power, n(LINKS.power) == 0 || surplus < 0),
        (
            LINKS.barracks,
            n(LINKS.barracks) == 0 && !t.map.atlas.wells.is_empty(),
        ),
        (LINKS.refinery, n(LINKS.refinery) == 0),
        (LINKS.barracks, n(LINKS.barracks) == 0),
        (LINKS.naval, dock == 0 && sites(t) != Some(0)),
        (LINKS.radar, n(LINKS.radar) == 0 && coast),
        (LINKS.refinery, n(LINKS.refinery) < 2 && ore >= 9_000),
        (LINKS.factory, n(LINKS.factory) == 0),
        (LINKS.radar, n(LINKS.radar) == 0),
        (LINKS.lab, n(LINKS.lab) == 0),
        (LINKS.naval, dock == 1 && cash >= 1_600),
        (
            LINKS.refinery,
            n(LINKS.refinery) < 3 && ore > 22_000 && cash >= 2_000,
        ),
        (LINKS.naval, dock == 2 && cash >= 3_000),
    ];
    let (next, _) = chain.into_iter().find(|&(code, need)| {
        need && t
            .w
            .offers
            .iter()
            .any(|a| a["kind"] == "produce" && a["type"] == code)
    })?;
    let power = t.book.get(next, "building", 0, None).power;
    Some(if power < 0 && surplus < -power {
        LINKS.power
    } else {
        next
    })
}

/// Stop adding submarines once the escort is ready. A permanent order
/// for a new submarine otherwise leaves no money for the laboratory.
fn ship(
    t: &Turn,
    coast: bool,
    oil_crew: usize,
    ferry: Option<&'static str>,
) -> Option<&'static str> {
    let n = |code| t.w.count(&[code]);
    if n(LINKS.naval) == 0 {
        return None;
    }
    if let Some(c) = ferry {
        return Some(c);
    }
    if oil_crew > 0 && n("SAPC") == 0 {
        return Some("SAPC");
    }
    let dreads = n("DRED");
    // A third patrol stays with the yard when the escort takes to sea.
    if coast && n("HYD") < ESCORT + usize::from(dreads > 0) && offered(t, "HYD") {
        return Some("HYD");
    }
    let boats = n("SUB");
    let foes = ships(t)
        .filter(|c| {
            matches!(c.code.as_str(), "SUB" | "DEST" | "DLPH" | "SQD" | "BSUB")
                && t.w.frame.saturating_sub(c.seen) < 1_600
        })
        .count();
    let wanted = screen(t).max(foes + 2).min(16);
    if boats >= wanted && dreads < (boats * 2 / 3).clamp(3, 6) && offered(t, "DRED") {
        Some("DRED")
    } else if boats < (wanted + dreads.max(1)).min(18) {
        Some("SUB")
    } else {
        None
    }
}

/// Capturing the enemy's only factory does not give a miner built there
/// a way back across the sea to our refinery.
fn miner(t: &Turn, ore: i64) -> bool {
    if !t.policy.knobs.on("sea-miners") || t.w.count(&[LINKS.worker]) >= crew(ore).min(5) {
        return false;
    }
    served(t, LINKS.factory, |b| {
        t.w.bases.iter().any(|r| {
            r.code == LINKS.refinery
                && r.pos.d(b.pos) <= 24 * 24
                && t.intel.directive.operation.connected(b.pos, r.pos)
        })
    })
}

/// One decision covers the dock, building chain, workers and beach guards.
/// The harbour supplies the number of engineers needed for an oil trip. It
/// can judge that from the current fleet without consulting this purchase list.
pub(super) fn procurement(t: &Turn, oil_crew: usize, report: &Assessment) -> Procurement {
    let alarm = report.shore(t);
    let mut out = Procurement::default();
    let n = |code| t.w.count(&[code]);
    let coast = patrol(t);
    let ore = stock(t);
    let landing = assault::manifest(t);
    if let Some(code) = building(t, ore, coast) {
        let rank = if code == LINKS.refinery && n(code) < 2 {
            18
        } else {
            10
        };
        out.ask(code, 248, rank);
    }
    if let Some(code) = ship(t, coast, oil_crew, landing.as_ref().and_then(|a| a.boat)) {
        let rank = match code {
            "DRED" => 17,
            "HYD" => 12,
            "SUB" => 8,
            _ => 10,
        };
        out.ask(code, 248, rank);
    }
    if miner(t, ore) {
        out.ask(LINKS.worker, 246, if n(LINKS.worker) < 3 { 14 } else { 5 });
    }
    if n("SENGINEER") < oil_crew && !t.w.units.iter().any(|&u| u.code == "SAPC" && t.w.loaded(u)) {
        out.ask("SENGINEER", 245, 10);
    }
    if let Some(code) = landing.and_then(|a| a.recruit) {
        out.ask(code, 248, if code == "E2" { 5 } else { 10 });
    }
    if t.w.count(SCOUT) == 0 && t.w.frame < 6_000 {
        if grounded(t) {
            out.ask("DOG", 244, 10);
        } else {
            out.admit("DOG", 10);
        }
    }
    let tanks = alarm.armour;
    if tanks > 0 && n("DRON") < tanks + 1 && alarm.near_vehicle {
        out.ask("DRON", 250, 12);
    }
    if coast {
        if n("NALASR") < 2 {
            out.ask("NALASR", 246, 5);
            if !offered(t, "NALASR") && n("E2") < 6 {
                report.shore_recruit(t, LINKS, "E2", &mut out);
            }
        }
    } else if n("E2") < 6 && alarm.near_infantry {
        out.ask("E2", 248, 5);
    }
    // Local wells and emergency air defence already have dedicated owners.
    if report.oil_jobs > 0 || !t.map.atlas.wells.is_empty() {
        out.admit("SENGINEER", 10);
    }
    for code in ["NAFLAK", LINKS.power] {
        if flak::urgent(t, code) {
            out.admit(code, 20);
        }
    }
    out
}

#[cfg(test)]
mod tests;
