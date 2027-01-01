//! Estimate time to first useful intervention. A recent loss of HP is
//! evidence of danger at a location, never attribution to a particular gun.
use super::*;
use crate::ballistics::closing;
use buro_search::SCALE;

pub(super) struct Stakes<'a> {
    foe: Target<'a>,
    value: i32,
    pub(super) injury: i32,
}

pub(super) struct Estimate {
    pub(super) lag: u32,
    pub(super) value: i32,
    pub(super) credit: (P, i32),
}

fn operational(building: Object) -> bool {
    building.hp != Some(0)
        && building.raw["online"] == true
        && building.raw["underConstruction"] == false
}

fn launch(t: &Turn, foe: Target, s: &Stats, cat: &str, from: Cell) -> Result<i32, &'static str> {
    let target = foe.center();
    if crate::airsea::aa_along_path(t, from, target) > 0
        || crate::airsea::hazardous_air_route(t, from, target, s, s.full)
    {
        return Err("defended");
    }
    // A recruit still stands on the ground at the barracks door.
    let d = point(from).distance(point(target));
    if cat == "infantry"
        && (d <= foe.stats.primary.range.saturating_add(2 * SCALE)
            || t.intel.knowledge.hazards.iter().any(|h| h.contains(from)))
    {
        return Err("takeoffRisk");
    }
    Ok(d)
}

/// A new bid needs a clear route from every producer. Displacing the
/// existing claim requires stronger evidence: no clear or unknown exit.
pub(super) fn exposed_launch(t: &Turn, foe: Target, code: &str, cat: &str) -> bool {
    let s = t.book.get(code, cat, 0, None);
    if !t.book.known(code) || !s.body_known || !(s.aircraft || s.air) {
        return false;
    }
    let mut plants =
        t.w.bases
            .iter()
            .copied()
            .filter(|&b| t.book.profile(b).factory == cat)
            .peekable();
    plants.peek().is_some()
        && plants.all(|b| operational(b) && launch(t, foe, &s, cat, b.pos).is_err())
}

pub(super) fn covered(t: &Turn, foe: Target, a: &Activity) -> bool {
    if a.assessment.field(t).drones > 0 {
        return true;
    }
    t.w.units.iter().copied().any(|u| {
        if u.code == knowledge::DRONE_CODE || !responders().any(|(c, _)| c == u.code) {
            return false;
        }
        let Some(s) = field::responder(t, a, u, foe) else {
            return false;
        };
        if s.air || s.aircraft {
            s.selected(&foe.stats)
                .is_some_and(|slot| slot.damage(&foe.stats) > 0)
                && crate::airsea::aa_along_path(t, u.pos, foe.center()) == 0
                && !crate::airsea::hazardous_air_route(t, u.pos, foe.center(), &s, s.hp(u))
        } else {
            screening::fits(&s, &foe.stats)
        }
    })
}

pub(super) fn stakes<'a>(t: &Turn, foe: Target<'a>) -> Stakes<'a> {
    let mut exposed = 0;
    let mut injury = 0;
    for &u in &t.w.units {
        if u.category != "infantry" || u.pos.d(foe.center()) > 18 * 18 {
            continue;
        }
        let s = t.book.profile(u);
        if !s.body_known || s.rad_immune() || s.air || !s.cost_known {
            continue;
        }
        let price = s.price.clamp(0, 2000);
        let mut hurt = 0;
        if (1..=32).contains(&t.ids.elapsed)
            && let Some(&(old, Some(then), _)) = t.ids.previous.get(&t.ids.id(u))
            && old.d(foe.center()) <= 18 * 18
            && let Some(now) = u.hp
        {
            hurt = price * (then - now).clamp(0, 100) / 100;
        }
        if hurt > 0
            || crate::memory::in_striking_distance(u.pos, foe.center(), foe.stats)
            || t.intel
                .knowledge
                .hazards
                .iter()
                .any(|zone| zone.contains(u.pos))
        {
            exposed = (exposed + price).min(3000);
            injury = (injury + hurt).min(2000);
        }
    }
    let value = foe.stats.price.clamp(0, 2500) + exposed + injury;
    Stakes { foe, value, injury }
}

impl Stakes<'_> {
    pub(super) fn estimate(
        &self,
        t: &Turn,
        code: &str,
        s: Stats,
        cat: &str,
        plant: Option<Stats>,
        cost: i32,
    ) -> Result<Estimate, &'static str> {
        let foe = self.foe;
        let target = foe.center();
        let gun = s.selected(&foe.stats).ok_or("weapon")?;
        let hit = gun.damage(&foe.stats).saturating_mul(gun.burst.max(1));
        if hit <= 0 || s.speed <= 0 || cost <= 0 {
            return Err("damage");
        }
        let air = s.air || s.aircraft;
        let jump = code == knowledge::DRONE_CODE;
        if jump {
            if !screening::intercepts(&s, &foe.stats) {
                return Err("intercept");
            }
        } else if air {
            if !(s.aircraft && cat == "aircraft" || cat == "infantry" && s.air) {
                return Err("airType");
            }
        } else if cat != "vehicle"
            || !t.policy.knobs.on("hounds")
            || !screening::fits(&s, &foe.stats)
        {
            return Err("screen");
        }
        // A prospective producer has no known footprint. Use the yard for
        // travel only. No new barracks can certify a safe takeoff cell.
        let projected = plant.is_some_and(|b| b.factory == cat);
        if projected && cat == "infantry" && air {
            return Err("takeoffSite");
        }
        let from = if projected { "building" } else { cat };
        let mut distance = None;
        for &b in
            t.w.bases
                .iter()
                .filter(|&&b| operational(b) && t.book.profile(b).factory == from)
        {
            let d = if air {
                launch(t, foe, &s, cat, b.pos)?
            } else {
                if t.intel.directive.operation.land_link(b.pos, target) == Some(false)
                    || t.policy.maritime()
                        && !(t.map.land_reachable(b.pos) && t.map.land_reachable(target))
                {
                    return Err("land");
                }
                point(b.pos).distance(point(target))
            };
            distance = Some(distance.unwrap_or(0).max(d));
        }
        let travel = closing(distance.ok_or("origin")?, gun.min, gun.range, s.speed)
            .ok_or("range")?
            .max(0) as u32;
        let hp = foe.stats.hp(foe.object).max(1);
        let rounds = ((hp - 1) / hit) as u32;
        if s.ammo > 0 && rounds >= s.ammo as u32 && s.aircraft {
            return Err("ammo");
        }
        let wait = if jump {
            32
        } else {
            rounds
                .saturating_mul(s.reload(&gun) as u32)
                .saturating_add(16)
        };
        // Matching building eligibility alone cannot justify sending an
        // unarmed vehicle through a bodyguard that can kill it on approach.
        let escort = !air
            && t.intel.targets.iter().any(|e| {
                e.enemy
                    && e.object.id != foe.object.id
                    && e.object.hp != Some(0)
                    && crate::memory::in_striking_distance(target, e.center(), e.stats)
                    && e.stats.selected(&s).is_some_and(|w| w.damage(&s) > 0)
            });
        // Only credit a priceable, legal and reachable response. Offline
        // measurements may discount the opportunity. They grant no orders,
        // ownership, income, immunity, damage or production speed.
        let key = match (jump, air, escort) {
            (true, _, true) => P::CounterJumpGuard,
            (true, _, false) => P::CounterJump,
            (_, true, _) if cat == "aircraft" => P::CounterPlane,
            (_, true, _) => P::CounterFlyer,
            (_, _, true) => P::CounterCarGuard,
            (_, _, false) => P::CounterCar,
        };
        let credit = t.policy.knobs.get(key);
        let wear = if jump || air {
            0
        } else {
            let damage = foe.stats.primary.damage(&s).max(0);
            let per = foe.stats.primary.reload.max(1) as u32;
            let lost = i64::from(damage) * i64::from(wait.div_ceil(per));
            (i64::from(cost) * lost.min(i64::from(s.full)) / i64::from(s.full.max(1))) as i32
        };
        // A surviving responder retains three quarters of its value as
        // mobile reserve. The shared production ledger charges its full bill.
        let value = self.value * credit / 1000 - wear - cost / 4;
        if value <= 0 {
            return Err("utility");
        }
        Ok(Estimate {
            lag: travel.saturating_add(wait),
            value,
            credit: (key, credit),
        })
    }
}
