//! Existing nominations normally lose the island budget. A captured
//! factory changes that only when its actual exit leads to the fight.
use super::*;
use crate::campaign::island::assault;

const GUN: &str = "NALASR";
const FACTORY: &str = "NAWEAP";

fn exit(t: &Turn, b: Object) -> Option<Cell> {
    let door = site::door(b.pos, t.book.profile(b).footprint);
    if t.map.land_reachable(door)
        || !t.map.walk(door)
        || t.map.obstruction(door)
        || t.map.wall(door)
        || t.w.units.iter().any(|u| u.pos == door)
        || t.w.bases.iter().chain(t.w.targets.values()).any(|&o| {
            let (x, y) = t.book.profile(o).footprint;
            (0..x).contains(&(door.0 - o.pos.0)) && (0..y).contains(&(door.1 - o.pos.1))
        })
    {
        return None;
    }
    Some(door)
}

fn opens(t: &Turn, b: Object, code: &str) -> bool {
    let Some(door) = exit(t, b) else {
        return false;
    };
    let unit = t.book.get(code, "vehicle", 0, None);
    t.intel.targets.iter().any(|e| {
        e.enemy
            && e.object.category == "infantry"
            && e.danger > 0
            && e.center().d(door) <= REACH * REACH
            && unit.hit(&e.stats).damage > 0
            && t.intel.directive.operation.land_link(door, e.center()) == Some(true)
    })
}

fn retained(t: &Turn, report: &Assessment, b: &Object) -> bool {
    report.acquired.contains(&b.pos)
        && b.pos.d(t.w.home) > FIELD * FIELD
        && !t.map.land_reachable(b.pos)
}

fn supported(t: &Turn, m: &Investment, report: &Assessment) -> bool {
    if report.acquired.is_empty() || m.selling || m.recovering().is_some() {
        return false;
    }
    let w = t.w;
    let alarm = report.shore(t);
    !alarm.near_vehicle
        && !alarm.near_infantry
        && w.surplus.is_some_and(|p| p >= 0)
        && m.active > 0
        && w.bases
            .iter()
            .any(|b| t.book.kind(b.code) == Kind::Dock && b.pos.d(w.home) <= FIELD * FIELD)
}

/// A second war factory can hold up the radar and lab. Release it only
/// while a retained line actually works and the buyer wants no second one.
pub(super) fn replaces(t: &Turn, m: &Investment, report: &Assessment, code: &str) -> bool {
    code == FACTORY
        && doctrine(t) == Doctrine::Soviet
        && t.policy.knobs.on("yard-order")
        && supported(t, m, report)
        && report.bids(t, m).is_some_and(|bids| !bids.keeps(code))
        && served(t, code, |b| {
            retained(t, report, b)
                && b.can("set_rally")
                && b.raw["online"] == true
                && b.raw["underConstruction"] == false
                && exit(t, *b).is_some()
        })
}

pub(super) fn permit(
    t: &Turn,
    m: &Investment,
    report: &Assessment,
    bids: &mut nominations::Procurement,
) {
    let Some(code) = assault::reinforcement(t) else {
        return;
    };
    if !supported(t, m, report) {
        return;
    }
    let w = t.w;
    let available = |code, category| {
        let price = t.book.get(code, category, 0, None).price;
        price > 0
            && w.cash.is_some_and(|cash| cash >= price.saturating_mul(3))
            && w.count(&[code]) == 0
            && w.offers
                .iter()
                .any(|x| x["kind"] == "produce" && x["type"] == code)
    };
    // At most one item can compete with home purchases at a time.
    // Neither permit requests a unit or places a gun on its own.
    let queue = list(w.view, "production");
    if queue.iter().any(|q| [GUN, code].contains(&text(q, "type"))) {
        return;
    }
    if available(code, "vehicle")
        && served(t, FACTORY, |b| retained(t, report, b) && opens(t, *b, code))
    {
        bids.admit(code, 5);
    } else if available(GUN, "building")
        && !queue.iter().any(|q| q["category"] == "defense")
        && w.bases.iter().any(|b| {
            b.code == "NACNST"
                && retained(t, report, b)
                && t.intel
                    .targets
                    .iter()
                    .any(|e| e.enemy && e.stats.building && e.center().d(b.pos) < 100)
        })
    {
        bids.admit(GUN, 5);
    }
}

#[cfg(test)]
mod tests;
