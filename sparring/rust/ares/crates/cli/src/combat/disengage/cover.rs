//! At most one in-place volley while the front is already withdrawing.
//! The movement candidate remains available if any shooter is preempted.
use super::*;

pub(in crate::combat) struct Cover {
    pub(in crate::combat) keys: Vec<String>,
    pub(in crate::combat) data: Value,
    pub(in crate::combat) at: Cell,
}
impl Cover {
    pub(in crate::combat) fn accepted(&self, orders: &[String]) -> bool {
        !self.keys.is_empty() && self.keys.iter().all(|k| orders.contains(k))
    }
}

pub(super) fn screen<'a>(
    combat: &Combat,
    t: &Turn<'_, 'a>,
    a: &mut Activity,
    r: &mut Report,
    out: &mut Plan<'a>,
) {
    if !t.policy.knobs.on("cover-exit")
        || !t.policy.knobs.on("memory")
        || t.intel.directive.trade.active()
        || !a.breaking_goals.is_empty()
        || !r.strikes.is_empty()
    {
        return;
    }
    let mut groups = BTreeMap::<Cell, Vec<Member>>::new();
    for (&id, o) in a.assignments.iter().take(256) {
        if o.role != Role::Withdraw
            || a.occupied.contains(&id)
            || a.riders.contains_key(&id)
            || a.psychic.contains_key(&id)
            || t.intel.knowledge.links.reversible.contains(&id)
        {
            continue;
        }
        let Some(m) = member(combat, t, id) else {
            continue;
        };
        if m.u.can("march") && m.u.pos.d(o.goal) > 16 {
            groups.entry(o.goal).or_default().push(m);
        }
    }
    for (goal, members) in groups.into_iter().take(GROUPS) {
        if !(2..=MEMBERS).contains(&members.len())
            || !t
                .intel
                .targets
                .iter()
                .any(|&e| e.enemy && standoff(e, &members))
        {
            continue;
        }
        let id = a.assignments[&members[0].id].group.unwrap_or(0);
        let Some(g) = group(t, id, members) else {
            continue;
        };
        if g.conventional
            || protect(t, a, &g)
            || combat.covered.iter().any(|&(at, p)| {
                t.w.frame.checked_sub(at).is_some_and(|dt| dt <= 256) && p.d(g.at) <= 18 * 18
            })
        {
            continue;
        }
        let Some(choice) = forecast::screen(t, a, &g, goal) else {
            continue;
        };
        let e = g.enemies[choice.target].target;
        let keys: Vec<_> = choice
            .shots
            .iter()
            .filter_map(|&(_, cmd)| resolve(t.w, vec![(0, cmd)]).pop())
            .collect();
        if keys.len() != choice.shots.len() || keys.len() > t.w.limit {
            continue;
        }
        for &(i, cmd) in &choice.shots {
            let m = g.members[i];
            out.push((172, cmd));
            r.claims.push(m.id);
            let reserved = a.static_damage.entry(e.object.id.to_owned()).or_default();
            *reserved = reserved.saturating_add(m.s.hit(&e.stats).damage);
        }
        // Keep the front planner's march in the command portfolio, even
        // for shooters. A missed seat cancels the whole volley in resolve.
        for m in &g.members {
            a.breaking_goals.insert(m.id, goal);
        }
        a.events.push("standoff_cover");
        r.forecast.exit_cover.push(Cover {
            data: json!({"target":[e.object.code,e.center().0,e.center().1],
                "shooters":choice.shots.iter().map(|&(i,_)|g.members[i].id.0).collect::<Vec<_>>(),
                "ordered":keys.len(),"accepted":0,"limit":STEP,"impact":choice.impact,
                "members":g.members.iter().map(|m|m.id.0).collect::<Vec<_>>(),
                "withdrawLoss":choice.retreat,"coverLoss":choice.covered}),
            keys,
            at: g.at,
        });
    }
}
