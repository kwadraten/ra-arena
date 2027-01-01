//! Single-seat equivalent of live.rs's publication order. Commands are rebuilt
//! from current aliases. Never store an Arena action id across observations.
use super::{output::Io, *};
use crate::live::DrainSales;

#[derive(Default)]
pub(super) struct Dispatch {
    moves: BTreeMap<u32, (Order, u32)>,
    sales: DrainSales,
    pub utility: crate::special::UtilityReceipts,
    grants: BTreeMap<u32, (String, i32)>,
    partners: Vec<Order>,
    resumes: Vec<Order>,
}
fn live_sale(q: Order, io: &Io) -> bool {
    let Some((uid, at, _)) = q.drain else {
        return false;
    };
    io.frame >= at
        && io.objects.get(&q.actor).is_some_and(|o| {
            o.unique_id == uid
                && o.pointer_house == OWN
                && o.health > 0
                && o.object_type == 6
                && o.on_map
                && !o.in_limbo
                && !matches!(o.current_mission, 18 | 19)
        })
}
fn charge(q: Order, grants: &BTreeMap<u32, (String, i32)>) -> Option<(u32, i32)> {
    if q.op != 9 || q.kind != 1 {
        return None;
    }
    grants.get(&q.heap).map(|(_, since)| (q.heap, *since))
}
impl Dispatch {
    pub fn published(&mut self, q: Order, frame: u32) {
        if let Some(key) = charge(q, &self.grants) {
            self.utility.sent(&q, key, frame);
        }
    }
    pub fn acknowledge(&mut self, receipt: Receipt, gs: &GameState, b: &mut Brain, w: &World) {
        let q = receipt.order;
        if q.op == 2 {
            b.placement_feedback(q, receipt.frame, receipt.status == 1, Some(gs))
        }
        // partner() consumes the still-live reservation. ack() releases it.
        if let Some((other, _)) = b.partner(w, &receipt) {
            self.partners.push(other)
        }
        b.ack(gs.current_frame, &receipt, w);
        if b.capture_waiting(q.capture) || q.drain.is_some() {
            self.resumes.push(q)
        }
    }
    pub fn resume(&mut self, b: &mut Brain, w: &World, snap: &Snap, io: &mut Io) -> Result<()> {
        let old = std::mem::take(&mut self.grants);
        for (name, s) in io.c.utilities(io.d) {
            let since = old
                .get(&s.index)
                .filter(|(s, _)| s == name)
                .map_or(io.tick, |(_, t)| *t);
            self.grants.insert(s.index, (name.to_owned(), since));
            let q = Order {
                op: 9,
                kind: 1,
                seat: s.seat,
                heap: s.index,
                ..Default::default()
            };
            if self.utility.duplicate(&q, (s.index, since)).is_some() {
                io.consumed.insert(s.index);
            }
        }
        for q in self.resumes.drain(..) {
            if b.capture_waiting(q.capture) {
                let first = io.orders.len();
                b.resume_capture(q.capture, snap, io)?;
                for &next in &io.orders[first..] {
                    b.sent(next, io.frame)
                }
            }
            if q.drain.is_some() {
                self.sales.resume(q, b, |b, next, id, _| {
                    if next.drain.is_some() && !live_sale(next, io) {
                        return false;
                    }
                    if next.op == 9 && (id.is_none() || id != charge(next, &self.grants)) {
                        return false;
                    }
                    if !io.submit(next, "resume sale") {
                        return false;
                    }
                    b.sent(next, io.frame);
                    true
                });
            }
        }
        for q in self.partners.drain(..) {
            if io.submit(q, "task partner") {
                b.sent(q, io.frame)
            } else {
                b.task_unpublished(w, q.target)
            }
        }
        Ok(())
    }
    pub fn independent(&self, b: &mut Brain, orders: &[Order], io: &mut Io) -> usize {
        let mut n = 0;
        for &q in orders {
            if q.op != 1
                || q.drain.is_some()
                || !b.independent_start(q.target)
                || !io.submit(q, "independent start")
            {
                break;
            }
            b.sent(q, io.frame);
            n += 1;
        }
        n
    }
    pub fn cancel(&mut self, actors: &[u32]) {
        for ptr in actors {
            self.moves.remove(ptr);
        }
    }
    pub fn enqueue(&mut self, q: Order, f: u32) {
        let (old, at) = self.moves.entry(q.actor).or_insert((q, f));
        if (old.kind, old.target, old.flag, old.heap) != (q.kind, q.target, q.flag, q.heap) {
            *at = f;
        }
        *old = q;
    }
    pub fn publish(
        &mut self,
        b: &mut Brain,
        w: &World,
        snap: &Snap,
        gs: &GameState,
        io: &mut Io,
        orders: impl Iterator<Item = Order>,
        now: Instant,
    ) {
        let f = io.frame;
        for q in orders {
            if snap.berserk_actor(q) {
                continue;
            }
            if q.op == 7 {
                self.enqueue(q, f);
                continue;
            }
            if q.drain.is_some() && !live_sale(q, io) {
                continue;
            }
            if q.op == 2 && !b.confirm_placement(gs, q.target) {
                continue;
            }
            if q.op == 1 && b.task_deferred(q.target) {
                b.hold_partner(q, now);
                continue;
            }
            if self.sales.defer(q, charge(q, &self.grants), now) {
                continue;
            }
            if q.op == 8 && !b.cancel_attempt(q, f, true) {
                continue;
            }
            if io.submit(q, "plan") {
                self.sales.submitted(q, now);
                b.sent(q, f)
            } else if q.op == 1 {
                b.task_unpublished(w, q.target)
            }
        }
        self.moves
            .retain(|_, (q, at)| b.keep_deferred(snap, *q, *at) && !snap.berserk_actor(*q));
        let mut queue: Vec<_> = self.moves.values().copied().collect();
        queue.sort_by_key(|(q, at)| {
            let urgent = matches!(q.kind, 1 | 120 | 118 | 7) || f.saturating_sub(*at) >= 16;
            let last = b.last.get(&q.actor).map_or(0, |e| e.1);
            (!urgent, *at, last)
        });
        for (q, _) in queue {
            if !io.available(q.actor) {
                continue;
            }
            if io.submit(q, "plan") {
                self.moves.remove(&q.actor);
                b.sent(q, f);
                if b.is_opening_trip(q) {
                    b.opening_clock(f, gs.economy_session_id, gs)
                }
            }
        }
    }
}
