//! Submarines hold the water. A missile ship is valuable precisely because
//! it can reach past a shore battery without entering that battery's range.
use super::{
    bombard::{attack, battery_memory, chart, in_range, known, position, shell, stand, strike},
    busy, pack, survey, water,
};
use crate::{
    combat::{Activity, Turn},
    economy::harbour::soviet as fleet,
    execute::{Intent, Plan},
    memory::Contact,
    rules::Kind,
    strategic::Target,
    world::{Cell, Object},
};
use std::cmp::Reverse;

fn bombardment<'t>(t: &'t Turn, from: Cell) -> Option<&'t Contact> {
    known(t)
        .filter(|c| c.quality == 100)
        .chain(battery_memory(t))
        .min_by_key(|c| {
            let kind = t.book.kind(&c.code);
            let house = t.book.get(&c.code, &c.category, 0, None);
            let priority = i64::from(pack::worth(kind, house.primary.base > 0));
            let bonus =
                super::fuse::prize(t, &c.code, c.cell) + super::blackout::prize(t, &c.code, c.cell);
            (
                c.quality < 100,
                priority * 1_000_i64 - bonus,
                c.health,
                from.d(c.cell),
                c.cell,
            )
        })
}

fn torpedo<'t, 'a>(
    t: &'t Turn<'_, 'a>,
    u: Object,
    subs: &[Object],
    guard: Option<Cell>,
    lead: Option<Cell>,
) -> Option<&'t Target<'a>> {
    let gun = t.book.profile(u).primary;
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy && (pack::afloat(t, e) || t.book.kind(e.object.code) == Kind::Dock))
        // A robot tank can cross a whole sea faster than a submarine.
        // Intercept it locally without pulling every boat after it.
        .filter(|e| {
            e.stats.naval
                || e.stats.building
                || u.pos.d(e.center()) <= 12 * 12
                || lead.is_some_and(|p| p.d(e.center()) <= 12 * 12)
        })
        .filter(|e| {
            guard.is_none_or(|p| p.d(e.center()) <= 19 * 19 || in_range(u, e.center(), gun))
        })
        .min_by_key(|e| {
            let pos = e.center();
            let d = u.pos.d(pos);
            let close = subs.iter().filter(|s| s.pos.d(pos) <= 8 * 8).count();
            (
                !in_range(u, pos, gun),
                // A light patrol passing on the far side of the island
                // should not draw the fleet away from a nearby dock.
                d > 12 * 12,
                !matches!(
                    e.object.code,
                    "SUB" | "DLPH" | "DEST" | "SQD" | "BSUB" | "DRED" | "CARRIER"
                ),
                t.book.kind(e.object.code) != Kind::Dock,
                e.object.hp.unwrap_or(100),
                Reverse(close),
                d,
                pos,
            )
        })
}

pub(super) fn plan<'a>(
    t: &Turn<'_, 'a>,
    tasks: &mut Activity,
    out: &mut Plan<'a>,
    spot: &mut super::spot::Watch,
    salvo: &mut super::bombard::Salvo,
) {
    let ships = t
        .ids
        .units
        .iter()
        .filter(|(id, u)| matches!(u.code, "SUB" | "DRED" | "HYD") && !busy(**id, **u, tasks, out))
        .map(|(&id, &u)| (id, u))
        .collect::<Vec<_>>();
    if ships.is_empty() {
        *salvo = Default::default();
        return;
    }
    let subs = ships
        .iter()
        .filter_map(|(_, u)| (u.code == "SUB").then_some(*u))
        .collect::<Vec<_>>();
    let yard = t.w.bases.iter().find(|b| t.book.kind(b.code) == Kind::Dock);
    let dock = yard.map_or(t.w.home, |b| b.pos);
    let house = bombardment(t, dock);
    let base = house
        .map(|c| super::fuse::middle(c.cell, &t.book.get(&c.code, &c.category, 0, None)))
        .or(t.map.atlas.opposite)
        .unwrap_or(t.w.rally);
    let port = stand(base, dock, 8);
    let ready = subs.len() >= fleet::screen(t) || t.w.count(&["DRED"]) > 0 || yard.is_none();
    // A robot tank can fire into the launch slip while the outer
    // screen is still crossing back. Cover it from the water.
    let (control, robot) = crate::knowledge::ROBO_CONTROL;
    let pickets = if yard.is_some()
        && t.policy.knobs.on("coast-patrol")
        && t.intel
            .knowledge
            .contacts
            .iter()
            .any(|c| c.code == control || c.code == robot)
    {
        let mut near = ships
            .iter()
            .filter(|(_, u)| u.code == "SUB")
            .map(|(id, u)| (u.pos.d(dock), *id))
            .collect::<Vec<_>>();
        near.sort_unstable();
        near.truncate((near.len() / 2).min(fleet::ESCORT));
        near
    } else {
        Vec::new()
    };
    // A known seat can be out of sight by the time the first missiles
    // arrive. If an empty ferry is free, give it the inland search.
    let search = if house.is_none()
        && crate::campaign::island::scout_ferry(t)
        && let Some(seat) = t.map.atlas.opposite.filter(|&p| !survey::open(t, p))
    {
        let hired = t.policy.knobs.on("dreadnoughts")
            && ships.iter().any(|(_, u)| u.code == "DRED")
            && spot.assign(t, tasks, out, "SAPC", seat, |_| true).is_some();
        if !hired && ready && !subs.is_empty() && t.policy.knobs.on("torpedo-pack") {
            survey::edge(t, seat, dock, |at| water(t.map, at))
        } else {
            None
        }
    } else {
        None
    };
    // The range of a torpedo exceeds the sight of its submarine. Close
    // until one boat can see the dock again and call in the rest.
    let shore = known(t)
        .filter(|c| t.book.kind(&c.code) == Kind::Dock)
        .min_by_key(|c| (c.cell.d(dock), c.cell))
        .map(|c| stand(dock, c.cell, 3))
        .or(search)
        .unwrap_or_else(|| stand(dock, base, 12));
    let battery = stand(dock, base, 21);
    // A commando can sink a whole line of launchers, one after another.
    // Cover the lead ship. Keep the closest spare patrol at the home dock.
    let lead = ships
        .iter()
        .filter_map(|(_, u)| (u.code == "DRED").then_some(u.pos))
        .min_by_key(|&p| (p.d(base), p));
    let patrols = ships.iter().filter(|(_, u)| u.code == "HYD");
    let sentry = if patrols.clone().count() > fleet::ESCORT {
        patrols
            .min_by_key(|(id, u)| (u.pos.d(dock), *id))
            .map(|(id, _)| *id)
    } else {
        None
    };
    let last_boat = t
        .intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| {
            !c.fixed
                && matches!(
                    c.code.as_str(),
                    "SUB" | "DLPH" | "DEST" | "DRED" | "CARRIER" | "HYD" | "BSUB" | "SQD"
                )
                && t.w.frame.saturating_sub(c.seen) < 480
        })
        .min_by_key(|c| (Reverse(c.seen), c.cell.d(dock), c.cell))
        .map(|c| c.cell);
    let mut held = 0;
    for (id, u) in ships {
        let next = if u.code == "HYD" {
            if !t.policy.knobs.on("coast-patrol") {
                continue;
            }
            tasks.occupied.insert(id);
            let convoy = lead.filter(|_| Some(id) != sentry);
            let cover = convoy.unwrap_or(dock);
            if let Some(e) = t
                .intel
                .targets
                .iter()
                .filter(|e| {
                    e.enemy
                        && super::landing::COMMANDOS.contains(&e.object.code)
                        && (e.center().d(cover) < 19 * 19 || e.center().d(u.pos) <= 10 * 10)
                })
                .min_by_key(|e| (e.center().d(u.pos), e.center()))
                && attack(t, u, e, out)
            {
                tasks.events.push("coast_intercept");
                continue;
            }
            convoy.map_or(port, |p| stand(base, p, 3))
        } else if u.code == "SUB" {
            if !t.policy.knobs.on("torpedo-pack") {
                continue;
            }
            tasks.occupied.insert(id);
            // A fight by the dock takes precedence. Ships already across
            // the sea finish the engagement even after a casualty.
            let guard = (!ready && u.pos.d(dock) <= 24 * 24
                || pickets.iter().any(|&(_, keep)| keep == id))
            .then_some(dock);
            if let Some(e) = torpedo(t, u, &subs, guard, lead) {
                let before = out.len();
                if super::bombard::torpedo(t, u, e, out) {
                    // The normal controller owns target choice, confirmed
                    // obstructions and any shot or movement it just proposed.
                    if guard.is_none() && out.len() == before && u.pursues(e.object.id) {
                        held += 1;
                    }
                    tasks.events.push("torpedo_focus");
                    continue;
                }
                e.center()
            } else if let Some(p) = last_boat.filter(|&p| guard.is_none() || p.d(dock) <= 19 * 19) {
                p
            } else if guard.is_some() {
                port
            } else {
                shore
            }
        } else {
            if !t.policy.knobs.on("dreadnoughts") {
                continue;
            }
            tasks.occupied.insert(id);
            let gun = t.book.profile(u).primary;
            if let Some(c) = house {
                if let Some(e) = t
                    .intel
                    .targets
                    .iter()
                    .find(|e| e.enemy && e.stats.building && e.center() == c.cell)
                    && strike(t, u, e, gun, out)
                {
                    tasks.events.push("dreadnought_strike");
                    continue;
                }
                if t.policy.knobs.on("blind-fire") && shell(t, u, base, gun, out) {
                    tasks.events.push("dreadnought_salvo");
                    continue;
                }
            }
            position(t, u, base, gun, 21).unwrap_or(battery)
        };
        let next = chart(t, u, next);
        // A cell short of maximum range may still be too far for a shot.
        let room = if u.code == "DRED" { 0 } else { 3 * 3 };
        if u.pos.d(next) > room && u.can("march") && !u.moving_to(next) {
            out.push((216, Intent::Route(u, next, false)));
            tasks.events.push("soviet_sail");
        }
    }
    if held == subs.len() {
        salvo.review(t, &subs, tasks, out);
    } else {
        *salvo = Default::default();
    }
}
