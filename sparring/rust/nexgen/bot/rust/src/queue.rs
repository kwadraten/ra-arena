//! Sale continuations from upstream live.rs, also used by its offline tests.
use crate::{brain::Brain, bridge::Order};
use std::time::Instant;
type UtilityId = Option<(u32, i32)>;
type Follow = (Order, UtilityId, Instant);
#[derive(Default)]
pub(crate) struct DrainSales(Vec<(Order, Instant, std::collections::VecDeque<Follow>)>);
impl DrainSales {
    pub(crate) fn defer(&mut self, q: Order, charge: UtilityId, at: Instant) -> bool {
        if q.drain.is_none() && !(q.op == 9 && q.kind == 1) {
            return false;
        }
        let Some((_, _, tail)) = self.0.iter_mut().find(|e| e.0.seat == q.seat) else {
            return false;
        };
        if !tail.iter().any(|(o, c, _)| match (q.drain, o.drain) {
            (Some((n, _, _)), Some((m, _, _))) => o.actor == q.actor && n == m,
            (None, None) => charge.is_some() && charge == *c && o.heap == q.heap,
            _ => false,
        }) {
            tail.push_back((q, charge, at));
        }
        true
    }
    pub(crate) fn submitted(&mut self, q: Order, at: Instant) {
        if q.drain.is_some_and(|(_, _, left)| left > 1) {
            self.0.push((q, at, Default::default()));
        }
    }
    // Call after Brain::ack. A refusal advances to the next pair in
    // the original snapshot even if the settings changed in the meantime.
    pub(crate) fn resume(
        &mut self,
        q: Order,
        b: &mut Brain,
        mut issue: impl FnMut(&mut Brain, Order, UtilityId, Instant) -> bool,
    ) {
        let Some(i) = self
            .0
            .iter()
            .position(|e| e.0.seat == q.seat && e.0.actor == q.actor && e.0.drain == q.drain)
        else {
            return;
        };
        let (_, at, mut tail) = self.0.swap_remove(i);
        if let Some(next) = b.take_drain_retry(q) {
            tail.push_front((next, None, at));
        }
        while let Some((next, id, when)) = tail.pop_front() {
            if issue(b, next, id, when) && next.drain.is_some() {
                self.0.push((next, when, tail));
                break;
            }
        }
    }
}
