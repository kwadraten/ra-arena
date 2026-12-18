use crate::{
    combat::{Activity, Turn},
    economy::*,
    execute::{Intent, Plan},
    navigation::{Navigation, RouteKind, RouteStatus},
    rules::Role,
};
/// Limit waypoint work to strategic moves. A set of short tactical moves,
/// current movement candidates and precise specialist requests retain their contracts.
pub fn adjust(
    nav: &mut Navigation,
    t: &Turn,
    tasks: &mut Activity,
    orders: &mut Plan,
    fronts: &crate::fronts::Commander,
) -> crate::execute::paths::Candidates {
    let mut candidates = crate::execute::paths::Candidates::default();
    orders.sort_by_key(|(v, _)| std::cmp::Reverse(*v));
    if !orders.iter().any(|(_, x)| matches!(x, Intent::Route(..))) {
        return candidates;
    }
    // Keep arbitration order intact, but give withdrawing units first use
    // of the A* budget. A losing bid may still be a fallback if the winning
    // joint action is cancelled later, so leave it in the plan unchanged.
    let mut assigned = std::collections::BTreeSet::new();
    let mut work = Vec::new();
    let mut keep = vec![true; orders.len()];
    for (index, &(_, intent)) in orders.iter().enumerate() {
        if let Intent::Route(_, dest, _) = intent
            && !t.map.in_playfield(dest)
        {
            keep[index] = false;
            continue;
        }
        let Some(alias) = crate::execute::recipient(t.w, intent) else {
            continue;
        };
        if !assigned.insert(alias) {
            if matches!(intent, Intent::Route(..)) {
                tasks.events.push("route_preempted");
            }
            continue;
        }
        let Intent::Route(u, dest, attack) = intent else {
            continue;
        };
        let withdrawing = t.policy.knobs.on("safe-return")
            && !attack
            && t.ids.current(u).is_some_and(|id| {
                tasks
                    .assignments
                    .get(&id)
                    .is_some_and(|a| a.role == crate::fronts::Role::Withdraw)
                    || t.policy.knobs.on("exit-corridor") && tasks.breaking.contains(&id)
            });
        let hurt = u.hp.is_some_and(|hp| hp <= 35) && dest.d(t.w.home) < u.pos.d(t.w.home);
        if !withdrawing
            && !hurt
            && !attack
            && t.ids.current(u).is_some_and(|id| {
                tasks
                    .assignments
                    .get(&id)
                    .is_some_and(|a| a.role == crate::fronts::Role::Scout)
            })
        {
            tasks.events.push("scout_engine_route");
            continue;
        }
        if !withdrawing
            && !hurt
            && !attack
            && t.ids
                .current(u)
                .is_some_and(|id| tasks.direct_legs.get(&id) == Some(&dest))
            && !t.intel.knowledge.avoid(u.pos, dest)
        {
            tasks.events.push("engine_route");
            continue;
        }
        work.push((index, withdrawing, hurt));
    }
    work.sort_by_key(|&(_, withdrawing, hurt)| !(withdrawing || hurt));
    for (index, withdrawing, retreat) in work {
        let (priority, x) = &mut orders[index];
        let Intent::Route(u, dest, attack) = x else {
            continue;
        };
        if u.pos.d(*dest) <= if withdrawing { 4 } else { 25 }
            || !t.map.has_terrain() && t.map.age(u.pos, t.w.frame).is_none()
        {
            continue;
        }
        let specialist = t.book.has_role(u.code, Role::Engineer)
            || t.book.has_role(u.code, Role::Miner)
            || SCOUT.contains(&u.code)
            || u.code == crate::knowledge::DRONE_CODE
            || crate::knowledge::contains_code(crate::knowledge::CodeSet::Spy, u.code);
        let bypass = t.ids.current(*u).is_some_and(|id| {
            tasks
                .assignments
                .get(&id)
                .is_some_and(|a| a.role == crate::fronts::Role::Advance && a.bypass)
        });
        let style = if retreat || withdrawing {
            RouteKind::Retreat
        } else if bypass || specialist || !*attack && *priority >= 140 {
            RouteKind::Safe
        } else {
            RouteKind::Fast
        };
        let convoy = t.ids.current(*u).filter(|id| {
            !(*attack || withdrawing || retreat) && tasks.transit.get(id) == Some(dest)
        });
        let goal = match nav.route(t, *u, *dest, style) {
            Some(p) if p != u.pos && t.map.in_playfield(p) => p,
            _ if matches!(nav.last, RouteStatus::Blocked | RouteStatus::Arrived) => {
                if nav.last == RouteStatus::Blocked {
                    tasks.events.push("route_blocked");
                }
                keep[index] = false;
                continue;
            }
            _ if withdrawing => {
                let Some(step) = nav.exit_step(t, *u, *dest) else {
                    tasks.events.push("withdraw_no_safe_step");
                    keep[index] = false;
                    continue;
                };
                tasks.events.push("withdraw_short_step");
                step
            }
            _ => continue,
        };
        if let Some(id) = convoy {
            if t.policy.knobs.on("native-paths") && u.can("march_path") {
                let route = nav.convoy_line(t, *u);
                if route.len() >= 2 {
                    *dest = route[0];
                    candidates.propose(id, *dest, false, route);
                    continue;
                }
            }
            // A clear straight or an older client needs one final click.
            // Keep A*'s evasive step when a known firing zone intervenes.
            if !t.intel.knowledge.avoid(u.pos, *dest) {
                tasks.events.push("convoy_direct");
                continue;
            }
        }
        if style != RouteKind::Retreat
            && t.policy.knobs.on("native-paths")
            && u.hp.is_none_or(|hp| hp > 35)
            && t.policy.knobs.on("fronts")
            && u.can(if *attack {
                "attack_march_path"
            } else {
                "march_path"
            })
            && let Some(id) = t.ids.current(*u)
            && fronts.path_candidate(tasks, id, *priority)
        {
            candidates.propose(id, goal, *attack, nav.itinerary(t, *u));
        }
        if goal != *dest {
            tasks.events.push(if withdrawing {
                "withdraw_waypoint"
            } else if specialist {
                "specialist_waypoint"
            } else {
                "route_waypoint"
            });
            *dest = goal;
        }
    }
    let mut mask = keep.into_iter();
    orders.retain(|_| mask.next().unwrap_or(false));
    candidates
}
