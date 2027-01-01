//! Moving the yard can leave both production lines behind. A short,
//! actionable pickup there needs neither a purchase nor a staging order.
use super::*;

fn local_work(t: &Turn, u: Object) -> bool {
    crate::skills::near_priority_job(t, u.pos)
        || t.w.actions(u).any(|o| {
            o["kind"] == "engineer_repair"
                && t.w.bases.iter().any(|b| {
                    b.id == text(o, "target")
                        && b.hp.is_some_and(|hp| hp < 100)
                        && gap(b.pos, t.book.profile(*b).footprint, u.pos) <= 12
                })
        })
}

pub(super) fn district(
    t: &Turn,
    a: &Activity,
    booked: &BTreeSet<Actor>,
    at: Cell,
    mut plan: Brief,
) -> Option<Brief> {
    let spy = t.policy.knobs.on("infiltration") && t.policy.gains.committed.is_none();
    let roads = &t.intel.directive.operation;
    let idle = |id: Actor, u: Object, producer: Kind| {
        !booked.contains(&id)
            && a.free_for_front(id)
            && !a.riders.contains_key(&id)
            && !a.deploying.reserved(id)
            && !t.intel.directive.trade.force.contains(&id)
            && text(u.raw, "mission") == "Guard"
            && u.raw["moving"] != true
            && text(u.raw, "target").is_empty()
            && t.w.bases.iter().any(|b| {
                b.hp.is_some_and(|hp| hp > 0)
                    && !far(u.pos, b.pos, 8)
                    && t.book.kind(b.code) == producer
            })
    };
    let mut riders = Vec::new();
    for (&id, &u) in &t.ids.units {
        let agent = operative(t, u);
        if !(agent && spy || soldier(t, u) && plan.opening.is_some())
            || !idle(id, u, Kind::Barracks)
            || !exposed(t, u.pos, agent)
        {
            continue;
        }
        let ready = if agent {
            crate::infiltration::disguise(t, u, "").is_some()
        } else {
            !local_work(t, u)
        };
        if ready {
            riders.push((!agent, id));
        }
    }
    // As in the home column, give a live spy the first seat. Bound the
    // more expensive car and destination checks to one team.
    riders.sort_unstable();
    let sites = std::cell::OnceCell::new();
    for (engineer, rider) in riders.into_iter().take(TEAM) {
        let u = t.ids.get(rider)?;
        let car = t
            .ids
            .units
            .iter()
            .filter_map(|(&id, &v)| {
                let d = u.pos.d(v.pos);
                (d <= 14 * 14
                    && (far(u.pos, t.w.home, HOME) || far(v.pos, t.w.home, HOME))
                    && vacant(t, v)
                    && idle(id, v, Kind::Factory)
                    && t.book.profile(v).may_board(&t.book.profile(u))
                    && roads.connected(u.pos, v.pos)
                    && exposed(t, v.pos, !engineer)
                    && if engineer {
                        !t.intel.knowledge.avoid(u.pos, v.pos)
                    } else {
                        !crate::infiltration::blocked(t, u.pos, v.pos)
                    }
                    && crate::execute::board(t, u, v).is_some())
                .then_some((d, id))
            })
            .min();
        let Some((_, car)) = car else { continue };
        let v = t.ids.get(car)?;
        let (action, site) = if engineer {
            let list = sites.get_or_init(|| goals(t, a, at));
            ("capture", targets::capture(t, a, list, v, plan.opening?))
        } else {
            (
                "infiltrate",
                targets::spy_target(t, a, at, v.pos, t.book.profile(v).speed, None).map(|x| x.0),
            )
        };
        let Some(site) = site else { continue };
        if !roads.connected(v.pos, site)
            || !t.w.actions(u).any(|o| {
                o["kind"] == action
                    && t.w
                        .targets
                        .get(text(o, "target"))
                        .is_some_and(|b| b.pos == site)
            })
        {
            continue;
        }
        plan.crew = 1;
        plan.pickup = Some((rider, car));
        if engineer {
            plan.opening = Some(site);
        } else {
            plan.spy = Some(site);
        }
        return Some(plan);
    }
    None
}
