//! Compare the earliest plausible infantry pressure with the time to open
//! a new yard and field a screen. Nothing here assigns a unit or grants a
//! build right. The normal build order remains the only consumer of cash.
use super::*;
use crate::{
    ballistics::approach_delay,
    knowledge::{BASIC_INFANTRY_CODES, yard_links_for},
    operations::{against, contact_time},
    rules::Stats,
    strategic::point,
};
use buro_search::SCALE;

const GROUP: i32 = 4;
const SETTLE: i32 = 96;

struct Start {
    plant: i32,
    soldier: Stats,
    cycle: i32,
}
fn start(b: &Book, c: Country, own: bool) -> Option<Start> {
    let faction = c.faction()?;
    let yard = yard_links_for(faction);
    let code = *BASIC_INFANTRY_CODES.get(faction.slot())?;
    if own
        && [yard.power, yard.barracks, code]
            .iter()
            .any(|id| !b.permitted(id))
    {
        return None;
    }
    let power = b.get(yard.power, "building", 0, None);
    let barracks = b.get(yard.barracks, "building", 0, None);
    let soldier = b.get(code, "infantry", 0, None);
    if !power.body_known || !barracks.body_known || !soldier.body_known || soldier.speed <= 0 {
        return None;
    }
    Some(Start {
        plant: b.duration(power, 1)? + b.duration(barracks, 1)?,
        soldier,
        cycle: b.duration(soldier, 1)?,
    })
}

fn needed(ours: Stats, theirs: Stats) -> Option<i32> {
    let attack = against(theirs, theirs, 100);
    let defense = against(ours, theirs, 100);
    if defense <= 0 || attack <= 0 {
        return None;
    }
    let count = (GROUP * attack + defense - 1) / defense;
    Some(count.clamp(2, 8))
}

fn margin(own: &Start, foe: &Start, march: i32, approach: i32) -> Option<i32> {
    let screen = needed(own.soldier, foe.soldier)?;
    // Adjacent queues can start firing before the last member of a large wave.
    // Price walking and deployment up front, and allow a decision to settle.
    let defender = march + SETTLE + own.plant + own.cycle * screen;
    let raiders = foe.plant + foe.cycle * GROUP + approach;
    Some(raiders - defender)
}

pub(super) fn ready(w: &World, g: &Geography, b: &Book, p: Policy, country: Country) -> bool {
    let Some(enemy) = human_land(w, p) else {
        return false;
    };
    let Some((_ore, pad)) = g.atlas.heart else {
        return false;
    };
    let Some(unit) = w.units.first() else {
        return false;
    };
    let speed = b.profile(*unit).speed;
    let (Some(own), Some(rival)) = (start(b, country, true), start(b, enemy, false)) else {
        return false;
    };
    if speed <= 0 {
        return false;
    }
    let march = approach_delay(point(w.home).distance(point(pad)), speed);
    let close = g
        .atlas
        .leads
        .iter()
        .filter(|(_, p)| *p >= buro_strategy::seat::UNIT / 8)
        .map(|(p, _)| *p);
    let earliest = g
        .atlas
        .opposite
        .into_iter()
        .chain(close)
        .map(|from| contact_time(from, pad, &rival.soldier))
        .min();
    earliest
        .and_then(|arrival| margin(&own, &rival, march, arrival))
        .is_some_and(|d| d >= 0)
}

/// An actual sighting overrides a safe opening prior. Only break an
/// unescorted initial march if there is a deploy action right here.
pub(crate) fn stop_march(t: &crate::combat::Turn, u: Object, goal: Cell) -> bool {
    if !t.policy.knobs.on("camp-safety")
        || !t.w.bases.is_empty()
        || !t.w.actions(u).any(|a| a["kind"] == "deploy")
        || u.pos.d(goal) <= 4
        || t.intel.directive.opening != Opening::ForwardIndustry
    {
        return false;
    }
    let mover = t.book.profile(u);
    if mover.speed <= 0 {
        return true;
    }
    let delay = approach_delay(point(u.pos).distance(point(goal)), mover.speed) + SETTLE;
    let mut rifles = 0;
    for enemy in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && !e.stats.building)
    {
        let s = enemy.stats;
        if s.speed <= 0 || s.naval && !s.amphibious {
            continue;
        }
        let now = contact_time(enemy.center(), u.pos, &s);
        let at_pad = contact_time(enemy.center(), goal, &s);
        if now.min(at_pad) > delay || now < at_pad && now > SETTLE {
            continue;
        }
        if s.engineer && at_pad <= delay {
            return true;
        }
        let Some(gun) = s
            .guns(false)
            .filter(|w| w.damage(&mover) > 0)
            .max_by_key(|w| w.damage(&mover))
        else {
            continue;
        };
        if gun.range >= SCALE * 4 && gun.damage(&mover).saturating_mul(8) >= mover.full.max(1) {
            return true;
        }
        rifles += 1;
        if rifles >= 2 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests;
