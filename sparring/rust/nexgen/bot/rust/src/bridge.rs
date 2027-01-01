use crate::wire::ra2yr::*;
#[derive(Clone, Copy, Default, Debug)]
pub struct Order {
    pub op: u8,
    pub seat: i32,
    pub kind: i32,
    pub heap: u32,
    pub flag: u32,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub actor: u32,
    pub target: u32,
    // Local receipt metadata, kept out of the native command payload.
    pub drain: Option<(u32, u32, usize)>,
    pub capture: u32,
}
impl Order {
    pub fn factory(h: i32, t: &ObjectTypeClass, op: u8) -> Self {
        Self {
            op,
            seat: h,
            kind: t.r#type,
            heap: t.array_index as u32,
            flag: t.naval as u32,
            target: t.pointer_self,
            ..Default::default()
        }
    }
    // The engine's deploy event is a toggle. Specify a stance for infantry
    // so a step completed between planning and execution cannot reverse it.
    // Operation zero retains the vehicle and construction yard command.
    pub fn posture(h: i32, o: &Object, deployed: bool) -> Self {
        let kind = if o.object_type != 15 {
            0
        } else if deployed {
            1
        } else {
            2
        };
        Self {
            op: 3,
            seat: h,
            kind,
            actor: o.pointer_self,
            heap: o.unique_id,
            ..Default::default()
        }
    }
    pub fn unit(h: i32, o: &Object, mission: i32) -> Self {
        Self {
            op: 7,
            seat: h,
            kind: mission,
            heap: o.unique_id,
            actor: o.pointer_self,
            ..Default::default()
        }
    }
    pub fn aim(mut self, t: &Object) -> Self {
        self.target = t.pointer_self;
        self.flag = t.unique_id;
        self
    }
    pub fn pos(mut self, x: i32, y: i32) -> Self {
        self.x = x;
        self.y = y;
        self
    }
    fn payload(self) -> [u32; 10] {
        [
            self.seat as _,
            self.kind as _,
            self.heap,
            self.flag,
            self.x as _,
            self.y as _,
            self.z as _,
            self.actor,
            0,
            self.target,
        ]
    }
}
/// The native handler must check the source yard UID, physical overlap,
/// destination clearance and a private route before accepting this move.
pub const YARD_EXIT: i32 = 0x45584954;
// A protected Move with no target can carry a per-escape token in the
// existing argument word. The end message is never an engine mission.
pub const CHRONO_GUARD_CAP: u32 = 1 << 13;
pub const ORE_ESCAPE_CAP: u32 = 1 << 12;
pub const ORE_ESCAPE_TAG: u32 = 0x4000_0000;
pub const ORE_ESCAPE_END: i32 = 0x7f;
pub struct Receipt {
    pub order: Order,
    pub status: u8,
    pub code: i32,
    pub frame: u32,
    pub age: f64,
}
impl Receipt {
    // Guarded sale replies may acknowledge processing but explicitly
    // decline the operation. Keep both raw fields for diagnostics.
    pub(crate) fn accepted(&self) -> bool {
        self.status == 1 && (self.order.op != 5 || self.code == 0)
    }
}
pub(crate) type Marker = (i32, u32, i32, i32, u32);

pub(crate) type FlightAmmo = (u32, u32, u32, i32);
// A v1 header can announce one service before the rest. Read the live ready
// word first. Inspecting ownership alone must never authorize command writes.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct NativeServices {
    ready: bool,
    mask: u32,
}
impl NativeServices {
    pub(crate) fn read(reader: impl Fn(usize) -> Option<u32>) -> Self {
        let ready = reader(8) == Some(1);
        Self {
            ready,
            mask: if ready { reader(24).unwrap_or(0) } else { 0 },
        }
    }
    pub(crate) fn miners(self) -> bool {
        self.ready && self.mask & 1 != 0
    }
    pub(crate) fn repairs(self) -> bool {
        self.ready && self.mask & 2 != 0
    }
    fn required(self) -> bool {
        self.miners() && self.repairs() && self.mask & 1024 != 0
    }
}

// A standalone player receives no multiplayer team markers.
#[cfg(not(test))]
pub(crate) struct MarkerView<'a>(pub &'a [Marker]);
#[cfg(not(test))]
impl MarkerView<'_> {
    pub(crate) fn rows(&self) -> Option<Vec<Marker>> {
        Some(self.0.to_vec())
    }
}

#[cfg(test)]
pub(crate) use offline::{ChronoArrivals, MarkerView};
#[cfg(test)]
mod offline {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::Acquire};
    #[derive(Default)]
    pub(crate) struct ChronoArrivals {
        session: u64,
        latest: u32,
        pending: Vec<ChronoTrip>,
        pub(crate) carriers: Vec<Order>,
    }
    struct ChronoTrip {
        seat: i32,
        owner: u32,
        ptr: u32,
        uid: u32,
        sent: u32,
        dest: (i32, i32),
        arrived: Option<u32>,
    }
    impl ChronoTrip {
        fn matches(&self, seat: i32, u: &Object, sent: u32, dest: (i32, i32)) -> bool {
            (
                self.seat, self.owner, self.ptr, self.uid, self.sent, self.dest,
            ) == (
                seat,
                u.pointer_house,
                u.pointer_self,
                u.unique_id,
                sent,
                dest,
            )
        }
    }
    impl ChronoArrivals {
        pub(crate) fn active(&self) -> bool {
            !self.pending.is_empty()
        }
        fn vehicle(u: &Object) -> bool {
            u.object_type == 1
                && u.health > 0
                && u.on_map
                && !u.in_limbo
                && u.transporter == 0
                && !u.mind_controlled
                && u.pointer_self != 0
                && u.unique_id != 0
                && u.pointer_house != 0
        }
        pub(crate) fn watch(&mut self, seat: i32, u: &Object, sent: u32, dest: (i32, i32)) {
            if self.session == 0 || sent > self.latest || !Self::vehicle(u) {
                return;
            }
            self.pending.retain(|q| {
                q.seat != seat || q.ptr != u.pointer_self || q.matches(seat, u, sent, dest)
            });
            if self.pending.iter().any(|q| q.matches(seat, u, sent, dest)) {
                return;
            }
            self.pending.push(ChronoTrip {
                seat,
                owner: u.pointer_house,
                ptr: u.pointer_self,
                uid: u.unique_id,
                sent,
                dest,
                arrived: None,
            });
        }
        pub(crate) fn observe(&mut self, s: &GameState) {
            let f = s.current_frame;
            if self.session != s.economy_session_id || f < self.latest {
                self.pending.clear();
                self.carriers.clear();
                self.session = s.economy_session_id;
            }
            self.latest = f;
            if self.pending.is_empty() {
                return;
            }
            self.pending.retain_mut(|q| {
                if f <= q.sent {
                    return true;
                }
                if !s
                    .houses
                    .iter()
                    .any(|h| h.self_ == q.owner && h.array_index == q.seat && !h.defeated)
                {
                    return false;
                }
                let Some(u) = s.objects.iter().find(|o| o.pointer_self == q.ptr) else {
                    return q.arrived.is_none() && f - q.sent < 150;
                };
                if u.unique_id != q.uid
                    || u.pointer_house != q.owner
                    || u.health <= 0
                    || u.mind_controlled
                    || u.object_type != 1
                {
                    return false;
                }
                if q.arrived.is_none()
                    && f - q.sent <= 150
                    && Self::vehicle(u)
                    && u.coordinates.is_some_and(|p| {
                        (f64::from(p.x) - f64::from(q.dest.0))
                            .hypot(f64::from(p.y) - f64::from(q.dest.1))
                            <= 5. * 256.
                    })
                {
                    q.arrived = Some(f);
                }
                q.arrived.is_some() || f - q.sent < 150
            });
        }
        pub(crate) fn arrived(
            &self,
            seat: i32,
            u: &Object,
            sent: u32,
            dest: (i32, i32),
            frame: u32,
        ) -> bool {
            Self::vehicle(u)
                && self.pending.iter().any(|q| {
                    q.matches(seat, u, sent, dest) && q.arrived.is_some_and(|at| at <= frame)
                })
        }
        pub(crate) fn finish(&mut self, seat: i32, frame: u32) {
            self.pending
                .retain(|q| q.seat != seat || frame.saturating_sub(q.sent) < 150);
        }
    }
    const MARKER_START: usize = 8140;
    // A scoped, read-only view of the sequence, header and sixteen markers.
    // Workers can read the latest publication without access to the writer.
    pub(crate) struct MarkerView<'a>([&'a AtomicU32; 83]);
    impl<'a> MarkerView<'a> {
        pub(crate) fn new(word: impl Fn(usize) -> &'a AtomicU32) -> Self {
            Self(std::array::from_fn(word))
        }
        pub(crate) fn rows(&self) -> Option<Vec<Marker>> {
            marker_publication(|n| self.0[(n - MARKER_START) / 4].load(Acquire)).map(|r| r.1)
        }
    }
    fn marker_publication(read: impl Fn(usize) -> u32) -> Option<(u32, Vec<Marker>)> {
        const START: usize = MARKER_START;
        for _ in 0..3 {
            let seq = read(START);
            if seq == 0 || seq & 1 != 0 {
                continue;
            }
            let stamp = read(START + 4);
            let count = read(START + 8) as usize;
            if count > 16 {
                continue;
            }
            let rows = (0..count)
                .map(|i| {
                    let o = START + 12 + i * 20;
                    (
                        read(o) as i32,
                        read(o + 4),
                        read(o + 8) as i32,
                        read(o + 12) as i32,
                        read(o + 16),
                    )
                })
                .collect();
            if read(START) == seq {
                return Some((stamp, rows));
            }
        }
        None
    }
}
