//! Optional Arena adaptation for fixed orders that presuppose hosted tech
//! privileges. Use the live rules, never fabricate an engine entitlement.
//! Resolve complete branches before reserving money. Rebuild from observed
//! property every pass so a loss or capture changes the next purchase.
use super::*;

pub(super) fn matches(g: &PrerequisiteGroups, p: i32, id: i32) -> bool {
    if p >= 0 {
        return id == p;
    }
    match p {
        -1 => &g.power,
        -2 => &g.factory,
        -3 => &g.barracks,
        -4 => &g.radar,
        -5 => &g.tech,
        -6 => &g.proc,
        _ => return false,
    }
    .contains(&id)
}

#[derive(Clone, Default)]
struct PlanState {
    have: HashSet<i32>,
    steps: Vec<u32>,
    cost: i64,
}

struct Search<'v, 'w> {
    v: &'v View<'w>,
    graph: Vec<&'w Type>,
    remaining: usize,
}

impl<'v, 'w> Search<'v, 'w> {
    fn new(v: &'v View<'w>) -> Self {
        let mut graph: Vec<_> = v.w.types.values().filter(|t| t.r#type == 7).collect();
        graph.sort_by_key(|t| (t.array_index, t.pointer_self));
        Self {
            v,
            graph,
            remaining: 4096,
        }
    }
    fn expand(
        &mut self,
        t: &Type,
        mut state: PlanState,
        parents: &mut Vec<i32>,
    ) -> Option<PlanState> {
        if t.r#type != 7 {
            return None;
        }
        if state.have.contains(&t.array_index) {
            return Some(state);
        }
        // An MCV placement or capture must really have happened. A yard
        // can itself have no tech requirements but is not a purchase.
        if self.remaining == 0
            || parents.len() >= 32
            || parents.contains(&t.array_index)
            || self.v.w.yard(&t.reg_id)
            || !self.v.permitted(t)
        {
            return None;
        }
        self.remaining -= 1;
        let domestic = self.v.roles();
        for &p in &t.prerequisites {
            let fits = |id| matches(&self.v.w.groups, p, id);
            if state.have.iter().copied().any(fits) {
                continue;
            }
            let mut best = None;
            parents.push(t.array_index);
            for i in 0..self.graph.len() {
                let next = self.graph[i];
                if !fits(next.array_index) {
                    continue;
                }
                if let Some(branch) = self.expand(next, state.clone(), parents) {
                    let rank = (
                        branch.cost,
                        branch.steps.len(),
                        !domestic.contains(&next.reg_id.as_str()),
                        next.array_index,
                    );
                    if best.as_ref().is_none_or(|(key, _)| rank < *key) {
                        best = Some((rank, branch))
                    }
                }
            }
            parents.pop();
            state = best?.1;
        }
        if state.have.insert(t.array_index) {
            state.cost += debt(self.v, t);
            state.steps.push(t.pointer_self);
        }
        Some(state)
    }
    // Role substitution applies to top-level requests only. A literal
    // GACNST inside GAWEAP can never be satisfied by a Soviet yard.
    fn fallback(&self, t: &Type) -> Option<&'w Type> {
        let w = self.v.w;
        let i = [0, 1, 2, 3, 4, 5, 8, 10]
            .into_iter()
            .find(|&i| w.ident.member(i, &t.reg_id) || i == 0 && t.power_bonus > 0)?;
        let other = w.by(w.ident.choice(&self.v.h.faction, i))?;
        (other.pointer_self != t.pointer_self).then_some(other)
    }
}

pub(in crate::brain) fn next_opening(
    v: &View,
    policy: &str,
    initial: i32,
    out: Option<&mut Vec<u32>>,
) -> Option<(u32, i64)> {
    let Some(steps) = out else {
        let t = fixed_building(v, policy, initial)?;
        return Some((t.pointer_self, reserve_order(v, policy, initial)));
    };
    steps.clear();
    let mut state = PlanState::default();
    for obj in v.own.iter().filter(|o| o.object_type == 6 && !o.in_limbo) {
        let t = &v.w.types[&obj.pointer_technotypeclass];
        state.have.insert(t.array_index);
    }
    let mut search = Search::new(v);
    let roles = v.roles();
    for part in ordered_parts(policy, initial) {
        let Some(goal) = v.w.by(fixed_role(part).map_or(part, |i| roles[i])) else {
            continue;
        };
        let solved = search.expand(goal, state.clone(), &mut vec![]).or_else(|| {
            let role = search.fallback(goal)?;
            search.expand(role, state.clone(), &mut vec![])
        });
        if let Some(next) = solved {
            state = next
        }
    }
    *steps = state.steps;
    let &next = steps.first()?;
    Some((
        next,
        if reserve_enabled(v, policy, initial) {
            state.cost
        } else {
            0
        },
    ))
}
