//! Finish a short engagement already in progress. An offered attack on a
//! transport alone says nothing about a firing solution or its passengers.
use super::*;
use crate::{
    airsea::{beach, bombard},
    strategic::point,
    world::text,
};

/// Observed spacing between the first and twelfth visible infantry was
/// 160 frames. Round down and count only the unused part of that window.
/// This is a limit on holding fire on the hull, not an unloading clock.
const STEP: i32 = 14;
const WINDOW: i32 = 160;

fn impact(u: Object, s: &Stats, ship: &Target) -> Option<i32> {
    let gun = s.selected(&ship.stats)?;
    let hit = s.hit(&ship.stats);
    if !ship.stats.body_known
        || hit.damage <= 0
        || hit.burst != 1
        || hit.reload <= 0
        || hit.suicide
        || !bombard::in_range(u, ship.center(), gun)
    {
        return None;
    }
    // Upper edge of the health bucket as in sortie selection. Allow a
    // complete reload even if the previous shell is already in flight.
    let hp = ship
        .stats
        .full
        .checked_mul((ship.object.hp? + 5).min(100))?
        .checked_add(99)?
        / 100;
    let shots = hp.checked_sub(1)?.checked_div(hit.damage)?.checked_add(1)?;
    if !(1..=2).contains(&shots) || s.ammo > 0 && u.raw["ammo"].as_i64()? < i64::from(shots) {
        return None;
    }
    let cycles = match u.raw["weaponReady"].as_bool()? {
        true if u.raw["canFireAtTarget"] == true => shots - 1,
        true => return None,
        false => shots,
    };
    let distance = point(u.pos).distance(point(ship.center()));
    hit.reload
        .checked_mul(cycles)?
        .checked_add(gun.flight(distance)?)
}

pub(super) fn holds(t: &Turn, u: Object, s: &Stats) -> bool {
    if u.code != ROBOT
        || t.w.limit == 0
        || !t.policy.knobs.on("robot-guard")
        || !t.policy.knobs.on("beach-watch")
        || u.hp.is_none_or(|h| h <= 50)
        || u.raw["online"] == false
        || u.raw["mission"] != "Attack"
        || u.raw["targetInRange"] != true
    {
        return false;
    }
    let Some(ship) = t.intel.by_id(text(u.raw, "target")) else {
        return false;
    };
    if !beach::near_ferry(t, &ship) || !fuse::may(t, u, s, &ship) {
        return false;
    }
    let Some(eta) = impact(u, s, &ship) else {
        return false;
    };
    let now = t.w.frame;
    let p = ship.center();
    let Some(track) = t.intel.knowledge.current_track(ship, now) else {
        return false;
    };
    if track.previous != Some(p)
        || track.trail.velocity != Some(Cell(0, 0))
        || track.trail.gap != 16
        || track
            .trail
            .origin
            .is_none_or(|q| q.d(t.w.home) <= p.d(t.w.home))
    {
        return false;
    }
    // No retained aliases. Require fresh evidence of the same owner's
    // infantry beside a stopped hull. An old beach fight is not enough.
    let mut fresh = false;
    let mut oldest = now;
    for c in t.intel.knowledge.contacts.iter().filter(|c| {
        c.owner == track.owner
            && c.seen == now
            && c.quality == 100
            && c.category == "infantry"
            && c.cell.d(p) <= 9
    }) {
        fresh |= now.saturating_sub(c.first) <= 16;
        oldest = oldest.min(c.first);
    }
    if !fresh || now.saturating_sub(oldest) >= WINDOW.saturating_sub(eta).max(0) as u32 {
        return false;
    }
    let mut room = ship.stats.seats;
    let mut health = s.hp(u);
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.object.hp != Some(0))
    {
        if !e.stats.air
            && !e.stats.naval
            && !e.stats.building
            && text(e.object.raw, "owner") == track.owner
            && !afar(e.center(), p, TREAD)
        {
            room = room.saturating_sub(e.stats.size.max(1));
        }
        // Keep an emergency defence against capture or a lethal volley.
        if !afar(e.center(), u.pos, SIGHT)
            && (e.stats.engineer
                || COMMANDOS.contains(&e.object.code)
                || e.stats.can_control(s)
                || e.stats.can_parasite(s))
        {
            return false;
        }
        let h = e.stats.hit(s);
        if h.damage > 0 && point(u.pos).distance(point(e.center())) <= h.range {
            let rounds = 1 + eta / h.reload.max(1);
            health = health.saturating_sub(
                h.damage
                    .saturating_mul(i32::from(h.burst.max(1)))
                    .saturating_mul(rounds),
            );
            if health <= 0 {
                return false;
            }
        }
    }
    let cargo = ship.object.occupants();
    if cargo.is_none()
        && (!ship.object.raw["occupants"].is_null() || !ship.object.raw["passengers"].is_null())
    {
        return false;
    }
    let left = room.min(cargo.unwrap_or(room));
    left >= 2 && eta < left.saturating_mul(STEP)
}
