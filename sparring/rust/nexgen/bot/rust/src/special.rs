use std::collections::HashMap;
#[derive(Clone, Copy, Debug)]
pub struct Super {
    pub seat: i32,
    pub index: u32,
    pub kind: u32,
    pub ready: bool,
    pub radius: f64,
}
// Native Genetic Mutator event. Product identities are recorded by the
// engine and cannot be inferred from a nearby infantry type or owner.
pub type Mutation = (u32, u32, i32, i32, i32, Vec<(u32, u32)>);
#[derive(Clone, Default)]
pub struct Intel {
    pub mutations: Vec<Mutation>,
    pub controllers: Vec<Controller>,
    pub infiltration: HashMap<(u32, u32), (bool, bool)>,
    pub frame: u32,
    pub pid: u32,
    pub walls: Vec<(i32, i32, i32)>,
    pub shields: HashMap<u32, u32>,
    pub shield_time: HashMap<(u32, u32), i32>,
    pub buildings: HashMap<u32, (u32, i32, bool)>,
    pub supers: Vec<Super>,
    pub utility_charges: HashMap<(i32, u32), (u32, i32)>,
    pub hazards: Vec<(i32, i32, i32, f64, u32)>,
    pub reactors: Vec<(u32, u32, i32, i32, i32)>,
}
#[derive(Clone)]
pub struct Controller {
    pub house: i32,
    pub ptr: u32,
    pub uid: u32,
    pub count: usize,
    pub red: i32,
    pub owned: Vec<(u32, u32)>,
}

// The wire decoder remains in tests only. No shared-memory adapter.
#[cfg(test)]
pub(crate) struct Feed;
#[cfg(test)]
use serde_json::Value;
#[cfg(test)]
impl Feed {
    pub(crate) fn decode(f: u32, pid: u32, bytes: &[u8]) -> Option<Intel> {
        let data: Value = serde_json::from_slice(bytes).ok()?;
        if pid == 0 || data["pid"].as_u64()? != pid as u64 {
            return None;
        }
        let frame = u32::try_from(data["frame"].as_u64()?).ok()?;
        if f.abs_diff(frame) > 150 {
            return None;
        }
        let mut intel = Intel {
            frame,
            pid: data["pid"].as_u64().unwrap_or(0) as u32,
            walls: data["walls"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| {
                    Some((
                        a[0].as_i64()? as i32,
                        a[1].as_i64()? as i32,
                        a[2].as_i64()? as i32,
                    ))
                })
                .collect(),
            ..Default::default()
        };
        for key in [
            "supers",
            "utility_charges",
            "units",
            "buildings",
            "hazards",
            "reactors",
            "mutations",
            "captives",
        ] {
            let Some(items) = data[key].as_array() else {
                continue;
            };
            for item in items {
                let at = |i: usize| item[i].as_i64().unwrap_or_default() as i32;
                match key {
                    "mutations" => {
                        if let Ok(event) = serde_json::from_value::<Mutation>(item.clone()) {
                            intel.mutations.push(event);
                        }
                    }
                    "captives" => {
                        if let Some(list) = item[5].as_array() {
                            let owned = list
                                .iter()
                                .filter_map(|s| {
                                    Some((s[0].as_u64()? as u32, s[1].as_u64()? as u32))
                                })
                                .collect();
                            intel.controllers.push(Controller {
                                house: at(0),
                                ptr: at(1) as _,
                                uid: at(2) as _,
                                count: at(3).max(0) as _,
                                red: at(4),
                                owned,
                            });
                        }
                    }
                    "utility_charges" => {
                        if let (Some(seat), Some(index), Some(uid), Some(ready)) = (
                            item[0].as_i64(),
                            item[1].as_u64(),
                            item[2].as_u64(),
                            item[3].as_i64(),
                        ) {
                            if uid != 0 {
                                intel
                                    .utility_charges
                                    .insert((seat as _, index as _), (uid as _, ready as _));
                            }
                        }
                    }
                    "supers" => {
                        if let (Some(seat), Some(index), Some(kind), Some(ready), Some(radius)) = (
                            item[0].as_i64(),
                            item[1].as_u64(),
                            item[2].as_u64(),
                            item[3].as_i64(),
                            item[4].as_f64(),
                        ) {
                            intel.supers.push(Super {
                                seat: seat as _,
                                index: index as _,
                                kind: kind as _,
                                ready: ready > 0,
                                radius,
                            });
                        }
                    }
                    "units" => {
                        intel.shields.insert(at(0) as _, at(1) as _);
                        intel.shield_time.insert((at(0) as _, at(1) as _), at(3));
                    }
                    "buildings" => {
                        intel
                            .infiltration
                            .insert((at(0) as _, at(1) as _), (at(6) != 0, at(7) != 0));
                        intel.buildings.insert(
                            at(0) as _,
                            (
                                at(1) as _,
                                if at(2) == 0 { 0 } else { at(3) - at(4) },
                                at(5) != 0,
                            ),
                        );
                    }
                    "hazards" => intel.hazards.push((
                        at(1),
                        at(3),
                        at(4),
                        item[5].as_f64().unwrap_or(0.),
                        at(6) as u32,
                    )),
                    "reactors" => {
                        if item
                            .as_array()
                            .is_some_and(|v| v.len() >= 5 && v[..5].iter().all(|n| n.is_i64()))
                        {
                            intel
                                .reactors
                                .push((at(0) as _, at(1) as _, at(2), at(3), at(4)));
                        }
                    }
                    _ => {}
                }
            }
        }
        Some(intel)
    }
}

// Track actual command publication, not a decision timer. Recalculate on every
// task tick. Other seats, types and fresh charges remain immediately eligible.
#[derive(Default)]
pub(crate) struct UtilityReceipts {
    entries: HashMap<(i32, u32), Charge>,
}
#[derive(Clone, Copy)]
struct Charge {
    identity: (u32, i32),
    sent: u32,
    consumed: bool,
}
impl UtilityReceipts {
    pub fn identity(intel: &Intel, q: &crate::bridge::Order) -> Option<(u32, i32)> {
        if q.op != 9 || q.kind != 1 {
            return None;
        }
        intel.utility_charges.get(&(q.seat, q.heap)).copied()
    }
    pub fn duplicate(
        &self,
        q: &crate::bridge::Order,
        identity: (u32, i32),
    ) -> Option<&'static str> {
        let e = self.entries.get(&(q.seat, q.heap))?;
        (e.identity == identity).then_some(if e.consumed { "consumed" } else { "in flight" })
    }
    pub fn sent(&mut self, q: &crate::bridge::Order, identity: (u32, i32), sent: u32) {
        self.entries.insert(
            (q.seat, q.heap),
            Charge {
                identity,
                sent,
                consumed: false,
            },
        );
    }
    pub fn receipt(&mut self, r: &crate::bridge::Receipt) {
        let q = r.order;
        if q.op != 9 || q.kind != 1 {
            return;
        }
        let key = (q.seat, q.heap);
        let Some(e) = self.entries.get_mut(&key) else {
            return;
        };
        if e.sent != r.frame || e.consumed {
            return;
        }
        if r.status == 1 {
            e.consumed = true;
        } else {
            self.entries.remove(&key);
        }
    }
}

#[test]
fn charge23_native_identity_and_receipts() {
    use crate::bridge::{Order, Receipt};
    let read = |data: &[u8]| Feed::decode(1203, 10, data).unwrap();
    let mut book = UtilityReceipts::default();
    let q = Order {
        op: 9,
        kind: 1,
        seat: 1,
        heap: 6,
        x: 100,
        y: 100,
        ..Default::default()
    };
    let old = read(br#"{"frame":1200,"pid":10,"supers":[[1,6,4,1,0]]}"#);
    assert_eq!(old.supers.len(), 1);
    assert_eq!(UtilityReceipts::identity(&old, &q), None);
    let pub1=read(br#"{"frame":1200,"pid":10,"supers":[[1,6,4,1,0]],"utility_charges":[[1,6,42,1198],[2,6,31,1199],[1,11,55,1197]]}"#);
    let cycle = UtilityReceipts::identity(&pub1, &q).unwrap();
    assert!(book.duplicate(&q, cycle).is_none());
    let reply = |frame, status| Receipt {
        order: q,
        status,
        code: if status == 1 { 0 } else { -20 },
        frame,
        age: 0.0,
    };
    book.sent(&q, cycle, 1203);
    assert_eq!(
        book.duplicate(&Order { x: 821, ..q }, cycle),
        Some("in flight")
    );
    for other in [Order { seat: 2, ..q }, Order { heap: 11, ..q }] {
        assert!(book
            .duplicate(&other, UtilityReceipts::identity(&pub1, &other).unwrap())
            .is_none());
    }
    for other in [
        Order { kind: 2, ..q },
        Order { kind: 0, ..q },
        Order { op: 7, ..q },
    ] {
        assert!(UtilityReceipts::identity(&pub1, &other).is_none());
    }
    book.receipt(&reply(1203, 2));
    assert!(book.duplicate(&q, cycle).is_none());
    book.sent(&q, cycle, 1204);
    book.receipt(&reply(1203, 1));
    assert_eq!(book.duplicate(&q, cycle), Some("in flight"));
    book.receipt(&reply(1204, 1));
    book.receipt(&reply(1204, 2));
    assert_eq!(book.duplicate(&q, cycle), Some("consumed"));
    assert!(book.duplicate(&q, (43, 1198)).is_none());
    assert!(book.duplicate(&q, (42, 1205)).is_none());
    book.sent(&q, (42, 1205), 1206);
    book.receipt(&reply(1204, 2));
    assert_eq!(book.duplicate(&q, (42, 1205)), Some("in flight"));
}
