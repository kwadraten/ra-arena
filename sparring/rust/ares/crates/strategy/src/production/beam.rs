//! Default search. All funding and start-time constraints live in Problem.
use super::*;
use std::cmp::Reverse;
pub(super) const WIDTH: usize = 12;

fn rank(s: &State) -> (Reverse<i64>, Reverse<i64>, [Option<Pick>; LANES]) {
    (Reverse(s.score), Reverse(s.balance[3]), s.action)
}
pub fn beam(problem: &Problem<'_>) -> Option<Plan> {
    let ledger = problem.ledger;
    let items = problem.items;
    let lanes = &problem.lanes;
    let mut beam = vec![problem.initial()];
    let mut out = Plan::default();
    for &lane in &problem.order {
        let forced = problem.forced(lane);
        let starts = problem.starts(forced);
        let mut children = Vec::with_capacity(beam.len() * (1 + lanes[lane].len() * starts.len()));
        for s in &beam {
            if forced.is_none() || ledger.terms == Terms::Cash {
                children.push(*s);
            }
            for &number in &lanes[lane] {
                if forced.is_some_and(|i| i != number) {
                    continue;
                }
                for &start in starts {
                    out.evaluations += 1;
                    if let Some(child) = s.add(ledger, Pick { number, start }, items[number]) {
                        children.push(child);
                    } else {
                        out.pruned += 1;
                    }
                }
            }
        }
        children.sort_by_key(rank);
        out.pruned += children.len().saturating_sub(WIDTH);
        children.truncate(WIDTH);
        beam = children;
    }
    let best = beam.first()?;
    out.actions = best.action.iter().flatten().copied().collect();
    out.value = best.score;
    out.net = best.balance;
    Some(out)
}
