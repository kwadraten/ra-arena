//! Yuri's slave miners gather without a refinery queue for trucks. Their
//! factory can add a third crew while the yard completes the lab.
//! The common production ledger prices the offers and observes the queues.
use super::{nominations::Procurement, *};
use crate::knowledge::YURI_LINKS as LINKS;

const FIRST: u8 = 254;
const BOOMER: &str = "BSUB";
const INDUSTRY: u8 = 228;
const CONTROL: &str = "YAPSYT";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tower {
    None,
    Buy,
    Ready,
}

/// During the infantry opening its owner handles the production lanes.
/// The yard and its crews retain the same mobility throughout the game.
pub(super) fn land(t: &Turn) -> bool {
    crate::campaign::mobile_mines(t) && !crate::swarm::active(t)
}

fn beach_threat(t: &Turn) -> bool {
    t.intel.targets.iter().any(|e| {
        e.enemy
            && e.center().d(t.w.home) < 900
            && (e.object.code == "ROBO" || e.object.code == "GHOST" && t.w.count(&["VIRUS"]) == 0)
    })
}

/// Rank the one next building by its missing prerequisites. An interrupted
/// chain starts at the first lost link, including loss of the last mine.
fn project(t: &Turn, m: &Investment, seaborne: bool, tower: Tower) -> Option<(u8, &'static str)> {
    let w = t.w;
    let n = |code| w.count(&[code]);
    let mines = m.active;
    let cash = w.cash.unwrap_or(0);
    // The completed tower waits on the defense lane. Its bill is paid
    // but the grid will not show its load until it is placed.
    let mut power = w.surplus.unwrap_or(0);
    if tower == Tower::Ready {
        power = power.saturating_add(t.book.get(CONTROL, "building", 0, None).power.min(0));
    }
    // While a tower is in reserve let the scheduler defer growth.
    let growth = |priority| {
        if tower == Tower::Ready {
            INDUSTRY
        } else {
            priority
        }
    };
    let afloat = n(BOOMER);
    let dry = harbour::grounded(t);
    let pier = seaborne && n(LINKS.naval) == 0 && !dry;
    // A swimmer can destroy a new dock before its first ship. Against
    // opponents without swimmers, prepare the ferry while radar goes up.
    let early_pier = pier && t.w.faces_soviets();
    let job = if n(LINKS.power) == 0 || power < 0 {
        (FIRST, LINKS.power)
    } else if seaborne && n(LINKS.barracks) == 0 && n(LINKS.radar) == 0 && w.frame < 2000 {
        // Find the shoreline and collect local wells while the mine is built.
        (FIRST, LINKS.barracks)
    } else if mines == 0 || t.book.mines.alternate && m.procurement_sites(t) == 0 {
        (FIRST, LINKS.refinery)
    } else if n(LINKS.barracks) == 0 {
        (250, LINKS.barracks)
    } else if seaborne && !early_pier && n(LINKS.radar) == 0 {
        (251, LINKS.radar)
    } else if pier {
        (250, LINKS.naval)
    } else if mines < 2 && w.frame < 18_000 {
        (248, LINKS.refinery)
    } else if seaborne && n(LINKS.naval) == 1 && afloat > 0 && cash >= 3_000 {
        (239, LINKS.naval)
    } else if n(LINKS.factory) == 0 && (!seaborne || dry || beach_threat(t)) {
        (241, LINKS.factory)
    } else if n(LINKS.radar) == 0 && in_tree(t, LINKS.radar) {
        (241, LINKS.radar)
    } else if tower == Tower::Buy {
        (251, CONTROL)
    } else if n(LINKS.factory) > 0
        && n(LINKS.lab) == 0
        && !seaborne
        && in_tree(t, LINKS.lab)
        && (n(LINKS.radar) > 0 || in_tree(t, LINKS.radar))
    {
        (growth(241), LINKS.lab)
    } else if mines < 3 && w.frame < 15_000 && cash >= 1200 {
        (growth(237), LINKS.refinery)
    } else if !seaborne && n(LINKS.factory) < 3 && cash > 3500 {
        (INDUSTRY, LINKS.factory)
    } else {
        return None;
    };
    if power.saturating_add(t.book.get(job.1, "building", 0, None).power) < 0
        && job.1 != LINKS.power
    {
        Some((252, LINKS.power))
    } else {
        Some(job)
    }
}

/// One list for starts, permissions and queue priority. A request still
/// needs the scheduler's legal offer, credit and available production lane.
pub(super) fn procurement(t: &Turn, m: &Investment, report: &Assessment) -> Procurement {
    let mut plan = Procurement::default();
    let sea = t.policy.maritime();
    let w = t.w;
    let n = |code| w.count(&[code]);
    // A column which leaves the far factory reaches us faster than
    // the barracks can train and position three independent controllers.
    let column = !sea && armor::column(t);
    let tower = if !column || n(CONTROL) > 0 {
        Tower::None
    } else if crate::takeover::ready(t) == Some(CONTROL) {
        Tower::Ready
    } else if !in_tree(t, CONTROL) || n(LINKS.radar) == 0 && !in_tree(t, LINKS.radar) {
        Tower::None
    } else {
        Tower::Buy
    };
    if let Some((priority, code)) = project(t, m, sea, tower) {
        let rank = if [LINKS.refinery, LINKS.naval, LINKS.power].contains(&code) {
            12
        } else {
            5
        };
        plan.ask(code, priority, rank);
    }
    // The oil and relocation planners alone decide how many to send.
    for role in [Role::Mcv, Role::Engineer] {
        for code in t.book.codes_of_role(role) {
            plan.admit(code, 5);
        }
    }
    let radar = n(LINKS.radar) > 0;
    let local = |code: &str| {
        t.intel
            .targets
            .iter()
            .filter(|e| e.enemy && e.object.code == code && e.center().d(w.home) < 40 * 40)
            .count()
    };
    if sea {
        let skiffs = n(BOOMER);
        let landing = crate::campaign::island::assault::manifest(t);
        let booked = landing.as_ref().is_some_and(|task| task.boat.is_some());
        let enlist = landing.as_ref().and_then(|task| task.recruit);
        if let Some(task) = landing {
            for code in [task.boat, task.recruit].into_iter().flatten() {
                plan.ask(code, 253, 12);
            }
        } else if skiffs >= 2
            && n("YHVR") == 0
            && t.policy.knobs.on("yuri-boomers")
            && crate::campaign::island::scout_ferry(t)
            && t.map.atlas.opposite.is_some()
            && !t
                .intel
                .targets
                .iter()
                .any(|e| e.enemy && e.stats.building && !e.stats.naval)
        {
            plan.ask("YHVR", 252, 5);
        }
        if !booked
            && n(LINKS.naval) > 0
            && radar
            && skiffs < 12
            && (enlist.is_none() || w.cash.unwrap_or(0) >= 3_000)
        {
            plan.ask(BOOMER, 251, 12);
        }
        if n("INIT") == 0 && harbour::grounded(t) {
            plan.ask("INIT", 250, 5);
        }
        if local("ROBO") > 0 && n("BRUTE") < 4 {
            plan.ask("BRUTE", 249, 5);
        }
        if beach_threat(t) && n("YTNK") < 4 {
            plan.ask("YTNK", 247, 5);
        }
        let unclaimed = t
            .map
            .atlas
            .wells
            .iter()
            .any(|&p| !w.bases.iter().any(|b| b.pos == p));
        if radar
            && enlist.is_none()
            && !unclaimed
            && (!t.w.faces_soviets() || local("GHOST") > 0)
            && n("VIRUS") < 2
        {
            plan.ask("VIRUS", 248, 5);
        } else if radar && n("VIRUS") == 0 {
            report.shore_recruit(t, LINKS, "VIRUS", &mut plan);
        }
    } else {
        for code in armor::ranged_recruits() {
            plan.admit(code, 5);
        }
        // Captured lanes can supply a different main gun.
        for &code in TANK {
            plan.admit(code, 5);
        }
        let laboratory =
            n(LINKS.lab) > 0 || in_tree(t, LINKS.lab) && (radar || in_tree(t, LINKS.radar));
        let air = laboratory && in_tree(t, "DISK") && report.airspace(t).admits("DISK");
        let control = laboratory && in_tree(t, "MIND");
        // A future lab cannot cover an exposed factory. A real tank quote
        // keeps a ground option open while advanced units are still locked
        // or their prerequisites have just been lost.
        let offered = |code: &str| {
            w.offers
                .iter()
                .any(|o| o["kind"] == "produce" && o["type"] == code)
        };
        // Support a line we have or can buy, or meet an independent
        // threat. A car offered alone is no reason to spend the next
        // crew's wages. A specific escort order is admitted below.
        if w.count(TANK) > 0
            || w.offers
                .iter()
                .any(|o| o["kind"] == "produce" && TANK.contains(&text(o, "type")))
            || report.air_threat(t)
            || counter::screening(t)
            || Assessment::anti_air_gap(t)
        {
            for code in kennel::cars() {
                plan.admit(code, 5);
            }
        }
        let exposed = (column || m.imminent || crate::campaign::rushing(t))
            && w.count(TANK) == 0
            && offered(LINKS.tank)
            && !(control && offered("MIND") || air && offered("DISK"));
        let need_line = exposed
            || if column {
                !control || !air && n("MIND") > 0
            } else {
                !air
            };
        if n(LINKS.factory) > 0 && need_line && in_tree(t, LINKS.tank) {
            // Counter infantry and aircraft through the normal higher
            // priority requests. Tanks answer the enemy's armour first.
            let priority = if exposed || column && w.count(TANK) == 0 {
                247
            } else {
                229
            };
            plan.ask(LINKS.tank, priority, 5);
        }
        let hunter = report.escort(t).wanted();
        if let Some(code) = hunter {
            plan.admit(code, 5);
        }
        // Once the opening is over, only the investment officer has
        // enough information to order a spare crew. A quiet factory
        // admits that request, but does not reproduce it on later turns.
        if !m.imminent && !column && hunter.is_none() && t.policy.knobs.on("slave-mining") {
            if m.request.is_some_and(|(_, c)| c == LINKS.worker) || m.income_value(LINKS.worker) > 0
            {
                plan.admit(LINKS.worker, 5);
            } else if n(LINKS.lab) == 0
                && n(LINKS.factory) > 0
                && m.active == 2
                && w.frame < 10_000
                && w.cash.unwrap_or(0) >= 1900
            {
                plan.ask(LINKS.worker, 243, 5);
            }
        }
        if n(LINKS.lab) == 0 {
            if n("INIT") < 2 {
                plan.ask("INIT", 230, 5);
            }
        } else if hunter.is_none() && tower != Tower::Buy {
            // A finished turret may wait in reserve for the direction
            // of attack. Its bill is paid even before the site is chosen.
            // An infantry controller with no tank screen waits beside
            // the barracks. Count captured tanks as soon as they appear.
            if column && w.count(TANK) == 0 && w.count(&["MIND", "YURI"]) > 0 {
                plan.ask(LINKS.tank, 249, 7);
            } else if column && control && n("MIND") == 0 {
                plan.ask("MIND", 247, 5);
            } else if air && n("DISK") < 8 {
                plan.ask("DISK", 247, 5);
            }
        }
    }
    if radar && n("VIRUS") < 2 && (local("DESO") > 0 || local("E2") >= 2) {
        plan.ask("VIRUS", 249, 5);
    }
    // A controller cannot intercept radiation. Keep his wage for a
    // Disk until armour is sighted or a plane can protect the line.
    let tanks = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && TANK.contains(&e.object.code) && e.center().d(w.home) < 40 * 40)
        .count();
    if radar
        && in_tree(t, "YURI")
        && (tanks > 0 || column && n("DISK") >= 2)
        && n("YURI") < (tanks + 1).clamp(2, 7)
    {
        plan.ask("YURI", 248, if m.imminent { 10 } else { 5 });
    }
    if n(LINKS.factory) > 0 && local("DRON") > 0 && n("YTNK") < 3 {
        plan.ask("YTNK", 249, 5);
    }
    if n(LINKS.barracks) > 0
        && n("YAGGUN") < 2
        && (local("DRED") + local("CARRIER") > 0
            || t.intel
                .targets
                .iter()
                .any(|e| e.enemy && e.stats.air && e.danger > 0 && e.center().d(w.home) < 35 * 35))
    {
        plan.ask("YAGGUN", 244, 5);
    }
    plan
}

#[cfg(test)]
mod tests;
