//! A ferry and its passengers use one manifest from hiring to landfall.
//! The quartermaster and pilot each check this against the current view.
use super::{Doctrine, Turn, doctrine};
use crate::world::Cell;

/// Within this radius of a rival's seat, the shore belongs to the
/// landing party. An oil trip must keep its distance.
pub(crate) fn outside(p: Cell, seat: Cell) -> bool {
    p.d(seat) > 30 * 30
}

/// By then a boat must leave or it will meet the first enemy fleet.
const LAST: u32 = 5_800;
/// The last partial squad must be ready before the oil service resumes.
const FINAL: u32 = LAST + 600;

/// One roster governs hiring, loading and the infantry left on shore.
#[derive(Clone, Copy)]
pub(crate) struct Party {
    pub(crate) transport: &'static str,
    pub(crate) escort: &'static str,
    pub(crate) engineer: &'static str,
    rifles: usize,
    pub(crate) seats: usize,
}

const SOVIET: Party = Party {
    transport: "SAPC",
    escort: "E2",
    engineer: "SENGINEER",
    rifles: 8,
    seats: 12,
};

/// A local source of income lets a house reserve the boat for a landing
/// instead of committing it to ferries between remote derricks.
fn reserved(t: &Turn) -> Option<Party> {
    if t.map.atlas.wells.is_empty() {
        return None;
    }
    match doctrine(t) {
        Doctrine::Soviet => Some(SOVIET),
        Doctrine::Yuri => Some(Party {
            transport: "YHVR",
            escort: "INIT",
            engineer: "YENGINEER",
            ..SOVIET
        }),
        _ => None,
    }
}

pub(crate) fn party(t: &Turn) -> Option<Party> {
    if t.policy.knobs.on("beachhead")
        && t.policy.knobs.on("specials")
        && t.policy.knobs.on("amphibious")
        && t.policy.knobs.on("sea-landing")
        && t.w.faces_soviets()
    {
        reserved(t)
    } else {
        None
    }
}

/// The only ground reinforcement accepted by the landing commander.
/// The harbour still has to verify a usable exit on the far shore.
pub(crate) fn reinforcement(t: &Turn) -> Option<&'static str> {
    (t.policy.knobs.on("shore-industry") && t.policy.knobs.on("captured") && party(t).is_some())
        .then_some("HTK")
}

fn outstanding(t: &Turn) -> usize {
    t.map
        .atlas
        .wells
        .iter()
        .filter(|p| {
            !t.w.bases
                .iter()
                .any(|b| b.pos == **p && t.book.kind(b.code) == crate::rules::Kind::Oil)
        })
        .count()
}

/// Until the home claims are complete, local engineers belong to the
/// existing capture officer. An abandoned opening frees the oil ferry.
pub(crate) fn home_claims(t: &Turn) -> bool {
    t.w.frame < LAST && party(t).is_some() && outstanding(t) > 0
}

pub(crate) struct Assault {
    /// The yard can build a hull while the oil crews are still walking.
    /// This gives the pilot no authority over them.
    reserved_only: bool,
    pub(crate) party: Party,
    pub(crate) shore: Cell,
    pub(crate) boat: Option<&'static str>,
    pub(crate) recruit: Option<&'static str>,
}

/// A reservation never authorizes boarding. Both the pilot and the
/// quartermaster update their plans from this turn's observed manifest.
pub(crate) fn mission(t: &Turn) -> Option<Assault> {
    manifest(t).filter(|a| !a.reserved_only)
}

/// Keep the dock free for a ferry once every outstanding local claim has
/// an engineer at home. Training still depends on actual well ownership.
/// Losing a claim or its engineer before the launch releases the dock.
pub(crate) fn manifest(t: &Turn) -> Option<Assault> {
    let party = party(t)?;
    if t.w.frame > 9_600 {
        return None;
    }
    let shore = t.map.atlas.opposite?;
    let boat = t.w.units.iter().find(|u| u.code == party.transport);
    let local = |p: Cell| p.d(t.w.home) <= 22 * 22;
    let abroad = boat.is_some_and(|u| !local(u.pos));
    let cargo = boat.and_then(|u| u.occupants()).unwrap_or(0) as usize;
    let due = boat.is_none() && t.w.frame < LAST - 800;
    let wells = outstanding(t);
    let hiring = !abroad && t.w.frame < LAST && wells == 0;
    let reserved_only = due
        && wells > 0
        && t.w
            .units
            .iter()
            .filter(|u| u.code == party.engineer && u.hp != Some(0) && local(u.pos))
            .take(wells)
            .count()
            == wells;
    if !hiring && !reserved_only {
        let ship = *boat?;
        // A few engineers on a later oil trip are not another raid. An
        // unloading squad on the far shore may be down to its last man.
        if !t.w.loaded(ship)
            || t.w.frame >= FINAL && !ready(party, t.w.frame, cargo) && outside(ship.pos, shore)
        {
            return None;
        }
    }
    let men = cargo + t.w.count(&[party.escort, party.engineer]);
    let recruit = if !hiring || men >= party.seats {
        None
    } else if men < party.rifles {
        Some(party.escort)
    } else {
        Some(party.engineer)
    };
    Some(Assault {
        reserved_only,
        party,
        shore,
        boat: due.then_some(party.transport),
        recruit,
    })
}

/// The last order to board may still be taking effect at departure.
/// A repeated order after the cutoff cannot extend the sailing window.
pub(crate) fn closing(sent: u32, now: u32) -> bool {
    sent < LAST && (LAST..FINAL).contains(&now) && now - sent < 128
}

#[test]
fn the_last_boarding_order_cannot_extend_the_final_launch_deadline() {
    for (sent, now, waits) in [
        (LAST - 8, LAST + 8, true),
        (LAST - 8, LAST + 119, true),
        (LAST - 8, LAST + 120, false),
        (LAST, LAST + 16, false),
        (FINAL - 16, FINAL, false),
    ] {
        assert_eq!(closing(sent, now), waits, "sent {sent} observed {now}");
    }
}

/// Wait for actual passengers, including the engineers. Time limits only
/// permit departure when at least half a squad is already on board.
pub(crate) fn ready(party: Party, now: u32, aboard: usize) -> bool {
    aboard >= party.seats
        || (now >= LAST && aboard >= party.rifles)
        || (now >= FINAL && aboard >= party.rifles / 2)
}

#[cfg(test)]
#[test]
fn soviet_transport_requires_a_real_squad_even_at_deadline() {
    for (frame, aboard, leaves) in [
        (LAST - 1, 11, false),
        (LAST - 1, 12, true),
        (LAST, 7, false),
        (LAST, 8, true),
        (LAST + 600, 3, false),
        (LAST + 600, 4, true),
        (LAST + 2_000, 0, false),
    ] {
        assert_eq!(
            ready(SOVIET, frame, aboard),
            leaves,
            "frame={frame} aboard={aboard}"
        );
    }
}
