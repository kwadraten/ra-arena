//! A protocol receipt is keyed by its origin, not this tick's alias.
//! Stale 'submitted' placements/deploys must resolve or expire.
use super::view::at;
use super::*;
pub struct Pending {
    tick: i32,
    index: usize,
    frame: u32,
    q: Order,
    origin: Option<(Pos, u32)>,
    submitted: bool,
    pub service: bool,
}
impl Pending {
    pub fn new(tick: i32, index: usize, frame: u32, q: Order, s: &Snap) -> Self {
        let origin = s
            .index
            .get(&q.actor)
            .map(|u| (at(u), u.pointer_technotypeclass));
        Self {
            tick,
            index,
            frame,
            q,
            origin,
            submitted: false,
            service: false,
        }
    }
    pub(super) fn cancelled(&self, d: &Value) -> Option<u32> {
        (self.q.op == 8
            && array(d, "orderResults").iter().any(|r| {
                r["tick"] == self.tick
                    && r["index"] == self.index
                    && r["status"] == "admitted"
                    && r["event"] != "OrderRefused"
            }))
        .then_some(self.q.target)
    }
    pub(super) fn changed(&self, s: &GameState, c: &Catalog) -> bool {
        let q = self.q;
        let own = || {
            s.objects
                .iter()
                .filter(|o| o.pointer_house == OWN && o.on_map)
        };
        match q.op {
            2 => own()
                .any(|o| o.pointer_technotypeclass == q.target && at(o) == (q.x / 256, q.y / 256)),
            3 => self.origin.is_some_and(|(p, ty)| {
                if q.kind != 0 {
                    return own().any(|o| o.pointer_self == q.actor && o.deployed == (q.kind == 1));
                }
                let was = c.model(ty).map(|m| m.kind);
                let old = c.name(ty);
                let new = match old {
                    "SMCV" => "NACNST",
                    "AMCV" => "GACNST",
                    "PCV" => "YACNST",
                    "NACNST" => "SMCV",
                    "GACNST" => "AMCV",
                    "YACNST" => "PCV",
                    _ => "",
                };
                if !new.is_empty() {
                    own().any(|o| {
                        Some(o.object_type) != was
                            && c.name(o.pointer_technotypeclass) == new
                            && crate::nav::dist(p, at(o)) <= 16
                    })
                } else {
                    own().any(|o| o.pointer_self == q.actor && (o.deployed || o.unloading))
                        || own().all(|o| o.pointer_self != q.actor)
                            && own().any(|o| {
                                Some(o.object_type) != was && crate::nav::dist(p, at(o)) <= 8
                            })
                }
            }),
            _ => false,
        }
    }
    pub fn finish(
        &mut self,
        d: &Value,
        gs: &GameState,
        c: &Catalog,
        counts: &mut BTreeMap<String, usize>,
    ) -> Option<Receipt> {
        let f = gs.current_frame;
        let row = array(d, "orderResults")
            .iter()
            .find(|r| r["tick"] == self.tick && r["index"] == self.index);
        let q = self.q;
        let event = row.map_or("", |r| string(&r["event"]));
        let state = row.map_or("", |r| string(&r["status"]));
        if !self.submitted && row.is_some() {
            let key = if state == "refused" {
                format!("refused:{}", string(&row.unwrap()["reason"]))
            } else if event == "OrderRefused" {
                format!("event:{}", string(&row.unwrap()["eventReason"]))
            } else {
                state.to_owned()
            };
            *counts.entry(key).or_default() += 1;
        }
        let stale = f.saturating_sub(self.frame) >= 96;
        if state == "submitted" {
            self.submitted = true;
        }
        let (status, code) = if state == "refused" || event == "OrderRefused" {
            (2, -5)
        } else if matches!(q.op, 2 | 3) {
            if self.changed(gs, c) {
                *counts.entry(format!("observed:{}", q.op)).or_default() += 1;
                (1, 0)
            } else if stale {
                *counts.entry(format!("expired:{}", q.op)).or_default() += 1;
                (2, -14)
            } else {
                return None;
            }
        } else if state == "admitted" {
            (1, 0)
        } else if stale || self.submitted {
            (2, -14)
        } else {
            return None;
        };
        Some(Receipt {
            order: q,
            status,
            code,
            frame: self.frame,
            age: f.saturating_sub(self.frame) as f64,
        })
    }
}

/// Empirical correction to geometric probes. Seeing the exact same unit on
/// the same cell after *several admitted* ordinary moves is evidence about
/// that leg only. A congestion report must not change the static map, poison
/// other units' routes, suppress attack orders or claim a referee rejection.
#[derive(Default)]
pub(super) struct Movement {
    legs: HashMap<(u32, Pos), Attempt>,
}
struct Attempt {
    from: Pos,
    uid: u32,
    since: u32,
    sent: u32,
    count: u32,
}
impl Movement {
    pub fn receipt(&mut self, p: &Pending, admitted: bool) {
        let q = p.q;
        if !admitted || q.op != 7 || !matches!(q.kind, 2 | 0x77) || q.z == 0x484f4c44 || q.heap == 0
        {
            return;
        }
        let Some((from, _)) = p.origin else { return };
        let to = (q.x.div_euclid(256), q.y.div_euclid(256));
        // Recon sometimes needs the very last cell for sight. Keep the
        // receipt even when ordinary movement tolerates stopping adjacent.
        if from == to {
            return;
        }
        let attempt = || Attempt {
            from,
            uid: q.heap,
            since: p.frame,
            sent: p.frame,
            count: 1,
        };
        let e = self.legs.entry((q.actor, to)).or_insert_with(attempt);
        if e.uid != q.heap || e.from != from || p.frame.saturating_sub(e.sent) > 160 {
            *e = attempt();
        } else if p.frame > e.sent {
            e.sent = p.frame;
            e.count = e.count.saturating_add(1);
        }
    }
    pub fn observe(&mut self, ix: &HashMap<u32, &Object>, f: u32) {
        self.legs.retain(|(unit, _), e| {
            f.saturating_sub(e.sent) <= 160
                && ix.get(unit).is_some_and(|o| {
                    o.on_map && o.pointer_house == OWN && o.unique_id == e.uid && at(o) == e.from
                })
        });
    }
    pub fn stalled(&self, u: &Object, to: Pos, f: u32) -> bool {
        !u.airborne
            && u.speed_percentage == 0.
            && crate::nav::dist(at(u), to) > 1
            && self.motionless(u, to, f)
    }
    // The protocol's moving flag can outlive actual progress. A scout
    // gives a pending march twice as long to leave the cell. observe()
    // discards the evidence on any observed displacement or identity loss.
    pub fn motionless(&self, u: &Object, to: Pos, f: u32) -> bool {
        let grace = if u.speed_percentage > 0. { 192 } else { 96 };
        self.legs.get(&(u.pointer_self, to)).is_some_and(|e| {
            e.uid == u.unique_id
                && e.from == at(u)
                && e.count >= 3
                && f.saturating_sub(e.since) >= grace
                && f.saturating_sub(e.sent) <= 160
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn production_receipt_has_one_deadline_in_game_frames() {
        let order = || Pending {
            tick: 7,
            index: 2,
            frame: 112,
            q: Order {
                op: 1,
                target: 65541,
                ..Default::default()
            },
            origin: None,
            submitted: false,
            service: false,
        };
        let c = Catalog::default();
        let mut counts = BTreeMap::new();
        let mut gs = GameState::default();
        let mut missing = order();
        let wrong = json!({"orderResults":[{"tick":8,"index":2,"status":"admitted"}]});
        for f in [128, 144, 160, 176, 192, 207] {
            gs.current_frame = f;
            assert!(missing.finish(&wrong, &gs, &c, &mut counts).is_none());
        }
        gs.current_frame = 208;
        let expired = missing.finish(&wrong, &gs, &c, &mut counts).unwrap();
        assert_eq!((expired.status, expired.code, expired.frame), (2, -14, 112));
        // A real receipt at the boundary takes priority over expiration.
        let actual = json!({"orderResults":[{"tick":7,"index":2,"status":"admitted"}]});
        let accepted = order().finish(&actual, &gs, &c, &mut counts).unwrap();
        assert_eq!(
            (accepted.status, accepted.code, accepted.frame),
            (1, 0, 112)
        );
    }

    #[test]
    fn only_confirmed_stalled_leg_expires_on_motion_or_timeout() {
        let mut m = Movement::default();
        let mut u = Object {
            pointer_self: 17,
            unique_id: 17,
            pointer_house: OWN,
            on_map: true,
            coordinates: Some(view::loc((40, 55))),
            ..Default::default()
        };
        let q = Order::unit(1, &u, 0x77).pos(38 * 256 + 128, 52 * 256 + 128);
        let p = |f| Pending {
            tick: 0,
            index: 0,
            frame: f,
            q,
            origin: Some(((40, 55), 5)),
            submitted: false,
            service: false,
        };
        for f in [0, 32] {
            m.receipt(&p(f), true);
        }
        m.receipt(&p(64), false);
        assert!(!m.stalled(&u, (38, 52), 100));
        m.receipt(&p(80), true);
        assert!(!m.stalled(&u, (38, 52), 85));
        assert!(m.stalled(&u, (38, 52), 100));
        // An active move mission with no observed progress gets extra
        // time. Only the scout may abandon this leg while still moving.
        u.speed_percentage = 1.;
        assert!(!m.motionless(&u, (38, 52), 191));
        assert!(m.motionless(&u, (38, 52), 192));
        assert!(!m.stalled(&u, (38, 52), 192));
        u.speed_percentage = 0.;
        u.airborne = true;
        assert!(m.motionless(&u, (38, 52), 100));
        assert!(!m.stalled(&u, (38, 52), 100));
        u.airborne = false;
        assert!(!m.stalled(&u, (37, 52), 100));
        assert!(!m.stalled(&u, (38, 52), 245));
        // An adjacent destination counts as reached for a regular move,
        // but a scout requesting exact line of sight needs that last step.
        for frame in [0, 64, 128] {
            let mut leg = p(frame);
            leg.q.x = 39 * 256 + 128;
            leg.q.y = 55 * 256 + 128;
            m.receipt(&leg, true);
        }
        assert!(m.motionless(&u, (39, 55), 144));
        assert!(!m.stalled(&u, (39, 55), 144));
        u.coordinates = Some(view::loc((39, 55)));
        m.observe(&HashMap::from([(17, &u)]), 160);
        u.coordinates = Some(view::loc((40, 55)));
        assert!(!m.stalled(&u, (38, 52), 176));
        assert!(!m.motionless(&u, (39, 55), 176));
    }
}
