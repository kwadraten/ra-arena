//! The service queue owns recoverable vehicles. A visible parasite inside a
//! doomed host can threaten its neighbours on release. VERA's damage prefix
//! arms suppression on a *raw* hit above the parasite threshold. Only a
//! lethal hit in that interval prevents the land parasite from escaping.
use super::*;

#[cfg(test)]
mod tests;

/// The ordinary profile has no passenger override. A loaded IFV can have
/// a different weapon or even explode. Missing or contradictory manifests
/// cannot establish the damage of a friendly shot.
fn unladen(t: &Turn, u: Object, s: &Stats) -> bool {
    let carrier = s.seats > 0
        || s.gunner
        || s.open_topped()
        || !u.raw["occupants"].is_null()
        || !u.raw["passengers"].is_null();
    !t.w.loaded(u)
        && (!carrier || u.occupants() == Some(0))
        && (u.raw["passengerSizeUsed"].is_null() || num(u.raw, "passengerSizeUsed") == Some(0))
}

pub(super) fn last_resort<'a>(
    t: &Turn<'_, 'a>,
    a: &mut Activity,
    out: &mut Plan<'a>,
    host: Object<'a>,
    confirmed: bool,
    neighbors: impl Iterator<Item = Object<'a>>,
) {
    if !confirmed
        || care::parasite(t, host) != Some(true)
        || t.w.limit == 0
        || !t.policy.knobs.on("parasite-denial")
    {
        return;
    }
    let id = t.ids.id(host);
    let own = t.book.profile(host);
    if !care::free(t, a, id)
        || host.category != "vehicle"
        || t.book.base_unit(host.code)
        || !t.book.known(host.code)
        || !own.body_known
        || num(host.raw, "veterancy") != Some(0)
        || own.explodes
        || own.naval
        || own.air
        || t.book.has_role(host.code, UnitRole::Miner)
        || !unladen(t, host, &own)
        || host.hp.is_none_or(|hp| hp > 15)
    {
        return;
    }
    let Some((_, lethal)) = host
        .hp
        .and_then(|hp| crate::calibration::bucket(own.full, hp))
    else {
        return;
    };
    let drone = t.book.get(crate::knowledge::DRONE_CODE, "vehicle", 0, None);
    if !drone.can_parasite(&own)
        || drone
            .selected(&own)
            .is_none_or(|bite| bite.grapple || bite.damage(&own) < lethal)
        || t.w.units.iter().any(|&o| medic(t, o))
        || t.w.bases.iter().any(|&o| t.book.profile(o).repair)
    {
        return;
    }
    // A precautionary separation may consider every vehicle. A friendly
    // shot requires two distinct, living and currently susceptible peers.
    let mut exposed = neighbors.filter(|&u| {
        let s = t.book.profile(u);
        care::parasite(t, u) == Some(false)
            && u.hp.is_some_and(|hp| hp > 0)
            && s.body_known
            && !s.naval
            && !s.air
            && drone.can_parasite(&s)
            && t.intel.directive.operation.connected(host.pos, u.pos)
    });
    if exposed.nth(1).is_none() {
        return;
    }
    let mut safe = t.impact_filter(host);
    let shot = t
        .ids
        .units
        .iter()
        .filter_map(|(&shooter, &u)| {
            if shooter == id
                || crate::posture::reserved(shooter, u, a, out)
                || t.intel.directive.trade.force.contains(&shooter)
                || u.raw["weaponReady"] != true
                || t.book.has_role(u.code, UnitRole::Miner)
            {
                return None;
            }
            let offer =
                t.w.actions(u)
                    .find(|x| x["kind"] == "force_attack" && x["target"] == host.id)?;
            let profile = t.book.profile(u);
            if !t.book.known(u.code)
                || !profile.body_known
                || !matches!(num(u.raw, "veterancy"), Some(0 | 1 | 3))
                || !unladen(t, u, &profile)
            {
                return None;
            }
            let gun = profile.selected(&own)?;
            let gap = point(u.pos).distance(point(host.pos));
            let hit = profile.hit(&own);
            if gun.effect != Effect::Damage
                || !safe(gun)
                || (gun.radius > 0 && host.raw["moving"] != false)
                || gun.inaccurate
                || gun.spawner
                || gun.suicide
                || gun.burst > 1
                || gun.base <= drone.suppression
                || hit.damage < lethal
                || !(hit.min..=hit.range).contains(&gap)
            {
                return None;
            }
            let flight = gun.flight(gap)?;
            (flight <= 16).then_some(((flight, gap, shooter), offer))
        })
        .min_by_key(|(key, _)| *key);
    if let Some(((_, _, shooter), offer)) = shot {
        a.occupied.extend([id, shooter]);
        a.events.push("isolation_last_resort");
        out.push((234, Intent::Offered(offer)));
    }
}
