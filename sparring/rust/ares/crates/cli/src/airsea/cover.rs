//! Visible suppressors are attack preferences only. An apparent power cut
//! never grants air clearance. Recent unseen contacts can only veto an order.
use super::*;
use crate::strategic::{building, point};

#[derive(Default)]
pub(super) struct Cover {
    zones: BTreeMap<(Cell, String, String), Zone>,
    planes: usize,
    hold_until: u32,
}
struct Zone {
    radius: i32,
    fixed: bool,
    seen: u32,
}

fn fixed(x: Target) -> bool {
    building(x.object) || x.stats.building
}

impl Cover {
    pub(super) fn refresh(
        &mut self,
        t: &Turn,
        live: &BTreeMap<Actor, Mission>,
        tasks: &mut Activity,
    ) {
        if !t.policy.knobs.on("air-cover") {
            *self = Self::default();
            return;
        }
        let w = t.w;
        let now = w.frame;
        self.zones.retain(|(p, _, _), z| {
            let limit = if z.fixed { 320 } else { 64 };
            now.saturating_sub(z.seen) < limit
                && !t.map.visible(*p)
                && !w.bases.iter().any(|b| b.pos == *p)
                && !w
                    .targets
                    .values()
                    .any(|o| o.pos == *p && (building(*o) || !z.fixed))
        });
        for q in t.intel.targets.iter().copied().filter(|q| q.enemy) {
            let radius = air_defence(q.stats);
            if radius <= 0 {
                continue;
            }
            let key = (
                q.center(),
                q.object.code.to_owned(),
                text(q.object.raw, "owner").to_owned(),
            );
            if self.zones.len() < 128 || self.zones.contains_key(&key) {
                self.zones.insert(
                    key,
                    Zone {
                        radius,
                        fixed: fixed(q),
                        seen: now,
                    },
                );
            }
        }
        let planes = w.units.iter().filter(|u| PLANES.contains(&u.code)).count();
        if planes < self.planes
            && live
                .iter()
                .any(|(&id, m)| m.role == Role::Plane && t.ids.get(id).is_none())
        {
            self.hold_until = now.saturating_add(256);
            tasks.events.push("wing_attrition_pause");
        }
        self.planes = planes;
    }
    pub(super) fn memory(&self, t: &Turn, from: Cell, to: Cell) -> bool {
        self.zones.iter().any(|((p, _, _), z)| {
            z.seen != t.w.frame
                && distance_to_path(*p, from, to, z.radius + if z.fixed { 0 } else { 2 })
        })
    }
    pub(super) fn restrict(&self, t: &Turn, u: Object) -> bool {
        t.policy.knobs.on("air-cover")
            && PLANES.contains(&u.code)
            && (self.hold_until > t.w.frame || u.hp.is_none_or(|hp| hp < 70))
    }
    pub(super) fn guide(&self, t: &Turn, a: &mut Activity, out: &Plan) {
        if !t.policy.knobs.on("air-cover") {
            return;
        }
        let mut priorities = BTreeMap::new();
        let mut examined = 0;
        let mut paths = 0;
        let mut available = false;
        // Bounded scan of viable strike corridors. Never use last frame's alias.
        for (&id, &plane) in &t.ids.units {
            if !PLANES.contains(&plane.code)
                || role(plane, t.book.profile(plane)) != Some(Role::Plane)
                || a.occupied.contains(&id)
                || a.riders.contains_key(&id)
                || pad(t, plane).is_none_or(|p| plane.pos.d(p) > 25)
            {
                continue;
            }
            let mut unsafe_path = false;
            let mut open = false;
            for order in
                t.w.actions(plane)
                    .take(96)
                    .filter(|o| o["kind"] == "attack")
            {
                let Some(x) = t.intel.by_id(text(order, "target")).filter(|x| x.enemy) else {
                    continue;
                };
                if paths >= 256 {
                    unsafe_path = true;
                    open = false;
                    break;
                }
                paths += 1;
                let p = x.center();
                let blocked = threatened(t, plane.pos, p) || self.memory(t, plane.pos, p);
                if !blocked {
                    open = true;
                    continue;
                }
                unsafe_path = true;
                if examined >= 12
                    || !building(x.object)
                    || x.object.hp == Some(0)
                    || !t.book.known(x.object.code)
                    || t.book.profile(plane).hit(&x.stats).damage <= 0
                {
                    continue;
                }
                examined += 1;
                available |= !self.restrict(t, plane);
                self.corridor(t, plane.pos, p, &mut priorities);
            }
            if self.restrict(t, plane) || unsafe_path && !open {
                a.occupied.insert(id);
                a.events.push("wing_protected");
            }
        }
        if !priorities.is_empty() {
            if available
                && t.policy.knobs.on("air-priority")
                && local_priority(t, a, out, &mut priorities)
            {
                a.events.push("wing_local_priority");
            }
            a.events.push("wing_ground_request");
            a.air_targets.extend(priorities);
        }
    }
    fn corridor(&self, t: &Turn, from: Cell, to: Cell, out: &mut BTreeMap<String, i32>) {
        let mut group = None;
        let mut powered_only = !self.memory(t, from, to);
        let mut count = 0i32;
        for x in t.intel.targets.iter().copied().filter(|x| x.enemy) {
            let r = air_defence(x.stats);
            if r == 0 || !distance_to_path(x.center(), from, to, r) {
                continue;
            }
            if !t.book.known(x.object.code) || x.object.hp == Some(0) || x.stats.air {
                powered_only = false;
                continue;
            }
            let owner = text(x.object.raw, "owner");
            if owner.is_empty()
                || !fixed(x)
                || !x.stats.powered
                || x.stats.power >= 0
                || group.is_some_and(|g| g != owner)
            {
                powered_only = false;
            }
            group = Some(owner);
            count += 1;
            // A mobile or self-powered blocker must be dealt with directly.
            let delta = if fixed(x) && x.stats.powered && x.stats.power < 0 {
                1650
            } else {
                2200
            };
            out.entry(x.object.id.to_owned())
                .and_modify(|v| *v = (*v).max(delta))
                .or_insert(delta);
        }
        if !powered_only || count == 0 {
            return;
        }
        // Enemy HP is rounded down. A nearly-full second generator and
        // hidden bio-reactor passengers may keep the *visible* grid alive.
        let mut supply = 0i64;
        let mut load = 0i64;
        let mut plants = Vec::new();
        for x in t
            .intel
            .targets
            .iter()
            .copied()
            .filter(|x| x.enemy && fixed(*x) && Some(text(x.object.raw, "owner")) == group)
        {
            if !t.book.known(x.object.code) {
                return;
            }
            let power = i64::from(x.stats.power);
            if power <= 0 {
                load -= power;
                continue;
            }
            let ceiling = i64::from(
                x.object
                    .hp
                    .unwrap_or(100)
                    .clamp(0, 100)
                    .saturating_add(5)
                    .min(100),
            );
            let bound = if x.object.code == "YAPOWR" {
                i64::from(i32::MAX)
            } else {
                (power * ceiling + 99) / 100
            };
            supply += bound;
            plants.push((x, bound));
        }
        for (x, bound) in plants {
            if !x.outage || supply - bound >= load {
                continue;
            }
            if !t.book.known(x.object.code)
                || x.object.hp.is_none_or(|hp| hp <= 0)
                || Some(text(x.object.raw, "owner")) != group
            {
                continue;
            }
            // Visible grid arithmetic supplies a preference, never a proof.
            let delta = if count >= 2 { 2500 } else { 1450 };
            out.entry(x.object.id.to_owned())
                .and_modify(|v| *v = (*v).max(delta))
                .or_insert(delta);
        }
    }
}

/// A recommendation for the common allocator, never a claim on the tank.
/// The base corridor weights remain available even in the ablated version.
fn local_priority(
    t: &Turn,
    a: &Activity,
    out: &Plan,
    priorities: &mut BTreeMap<String, i32>,
) -> bool {
    let mut improved = false;
    for (&id, &u) in t
        .ids
        .units
        .iter()
        .filter(|(_, u)| TANK.contains(&u.code))
        .take(12)
    {
        if busy(id, u, a, out)
            || a.assignments.contains_key(&id)
            || u.hp.is_none_or(|v| v < 70)
            || !t.book.known(u.code)
            || t.intel.knowledge.avoid(u.pos, u.pos)
        {
            continue;
        }
        let tank = t.book.profile(u);
        if tank.air
            || tank.naval
            || t.intel.targets.iter().filter(|x| x.enemy).any(|x| {
                let d = point(u.pos).distance(point(x.center()));
                if !t.book.known(x.object.code) {
                    return d <= 8 * ares_search::SCALE;
                }
                let hit = x.stats.hit(&tank);
                let reach = if x.stats.can_control(&tank) || x.stats.can_parasite(&tank) {
                    x.stats.primary.range
                } else if hit.damage > 0 {
                    hit.range
                } else {
                    return false;
                };
                d <= reach.saturating_add(ares_search::SCALE)
            })
        {
            continue;
        }
        for order in t.w.actions(u).take(64).filter(|o| o["kind"] == "attack") {
            let target = text(order, "target");
            let Some(base) = priorities.get_mut(target) else {
                continue;
            };
            let Some(x) = t.intel.by_id(target).filter(|x| x.enemy) else {
                continue;
            };
            let h = tank.hit(&x.stats);
            let d = point(u.pos).distance(point(x.center()));
            if h.damage <= 0 || h.suicide || d < h.min || d > h.range {
                continue;
            }
            // Removing the blocker remains more reliable than a putative
            // power cut except for a shared supply feeding multiple batteries.
            let bonus = if air_defence(x.stats) > 0 || *base >= 2500 {
                2600
            } else {
                1850
            };
            if *base < bonus {
                *base = bonus;
                improved = true;
            }
        }
    }
    improved
}
