//! Visible suppressors are attack preferences only. An apparent power cut
//! never grants air clearance. Recent unseen contacts can only veto an order.
use super::*;
use crate::strategic::building;

mod exposure;

/// An empty contact list permits reconnaissance. A denied sortie does not.
pub(super) enum Flight<'w, 'a> {
    Unassigned,
    Denied,
    Open {
        target: &'w Target<'a>,
        destination: Cell,
        diverted: bool,
    },
}

/// Keep the caller's mission and objective ranking. Test a few distinct
/// approaches before standing down. Several buildings in the same flak
/// pocket cannot spend the whole route budget.
pub(super) fn select<'w, 'a: 'w, K: Ord>(
    candidates: impl Iterator<Item = (K, &'w Target<'a>)>,
    destination: impl Fn(&Target<'a>) -> Option<Cell>,
    blocked: impl Fn(Cell) -> bool,
) -> Flight<'w, 'a> {
    let mut ranked = candidates.collect::<Vec<_>>();
    ranked.sort_by(|a, b| b.0.cmp(&a.0));
    let mut rejected = [Cell(0, 0); 4];
    let mut n = 0;
    for (_, target) in ranked {
        let Some(p) = destination(target) else {
            continue;
        };
        if rejected[..n].iter().any(|q| p.d(*q) <= 6 * 6) {
            continue;
        }
        if !blocked(p) {
            return Flight::Open {
                target,
                destination: p,
                diverted: n > 0,
            };
        }
        rejected[n] = p;
        n += 1;
        if n == rejected.len() {
            break;
        }
    }
    if n == 0 {
        Flight::Unassigned
    } else {
        Flight::Denied
    }
}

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

impl Zone {
    fn fresh(fixed: bool, seen: u32, now: u32) -> bool {
        now.saturating_sub(seen) < if fixed { 320 } else { 64 }
    }
    fn recent(&self, t: &Turn, p: Cell) -> bool {
        Self::fresh(self.fixed, self.seen, t.w.frame)
            && !t.map.visible(p)
            && !t.w.bases.iter().any(|b| b.pos == p)
            && !t
                .w
                .targets
                .values()
                .any(|o| o.pos == p && (building(*o) || !self.fixed))
    }
    fn crosses(&self, p: Cell, from: Cell, to: Cell) -> bool {
        distance_to_path(p, from, to, self.radius + if self.fixed { 0 } else { 2 })
    }
}

/// Last credible positions of anti-air guns, subject to the same limited
/// lifetime and vacancy checks for procurement and actual interception.
fn remembered<'a>(t: &'a Turn<'_, '_>) -> impl Iterator<Item = (Cell, Zone, Stats)> + 'a {
    t.intel.knowledge.contacts.iter().filter_map(move |c| {
        if c.seen >= t.w.frame
            || c.health <= 0
            || c.quality <= 0
            || !Zone::fresh(c.fixed, c.seen, t.w.frame)
        {
            return None;
        }
        let s = t.book.get(&c.code, &c.category, 0, None);
        let zone = Zone {
            radius: air_defence(s),
            fixed: c.fixed,
            seen: c.seen,
        };
        (zone.radius > 0 && zone.recent(t, c.cell)).then_some((c.cell, zone, s))
    })
}

pub(super) fn screened(t: &Turn, flyer: &Stats) -> bool {
    let damages = |s: Stats| s.hit(flyer).damage > 0;
    t.intel
        .targets
        .iter()
        .any(|e| e.enemy && e.object.hp != Some(0) && air_defence(e.stats) > 0 && damages(e.stats))
        || remembered(t).any(|(_, _, s)| damages(s))
}

/// A conservative estimate for a single airframe, shared by procurement and
/// sortie planning. No credit for escorts, hypothetical power cuts or other
/// aircraft drawing fire. A remembered gun can veto but never authorize fire.
pub(crate) fn hazardous_air_route(
    t: &Turn,
    from: Cell,
    to: Cell,
    flyer: &Stats,
    durability: i32,
) -> bool {
    if !t.policy.knobs.on("air-cover") || !flyer.air {
        return false;
    }
    if lethal(t, from, to, flyer, durability) {
        return true;
    }
    remembered(t).any(|(at, zone, _)| zone.crosses(at, from, to))
}

/// Only visible guns with a defined weapon, armour and flight speed can
/// support a damage estimate. A missing Strength defaults to one in Book.
pub(super) fn lethal(t: &Turn, from: Cell, to: Cell, flyer: &Stats, durability: i32) -> bool {
    if !t.policy.knobs.on("air-cover") || !flyer.air || !flyer.body_known || flyer.speed <= 0 {
        return false;
    }
    let path = exposure::Leg::new(from, to);
    let mut loss = 0i64;
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.object.hp != Some(0))
    {
        loss += path.round_trip(t.book, e.object.code, e.center(), &e.stats, flyer);
        if loss >= i64::from(durability.max(1)) {
            return true;
        }
    }
    false
}

impl Cover {
    /// A rejected route may already be inside the screen. A safe exit
    /// then outranks waiting under fire. Otherwise answer an in-range gun
    /// or stop an earlier approach. True denotes a suppressive shot.
    pub(super) fn hold<'a>(&self, t: &Turn<'_, 'a>, u: Object<'a>, out: &mut Plan<'a>) -> bool {
        let flyer = t.book.profile(u);
        let home = t.w.home;
        if HEAVY_AIR.contains(&u.code)
            && t.policy.knobs.on("air-cover")
            && u.can("march")
            && u.pos.d(home) > 81
            && t.w.view["exploredTerrain"].is_array()
            && t.map.in_playfield(home)
            && crate::operations::is_ours(t, u)
            && t.intel.targets.iter().any(|e| {
                let r = air_defence(e.stats);
                e.enemy
                    && e.object.hp != Some(0)
                    && r > 0
                    && e.center().d(u.pos) <= r * r
                    && e.stats.hit(&flyer).damage > 0
            })
            && self.homeward(t, u.pos, home)
            && !threatened(t, home, home)
            && !remembered(t).any(|(p, z, _)| z.crosses(p, u.pos, home))
        {
            if !u.moving_to(home) {
                out.push((194, Intent::Route(u, home, false)));
            }
            return false;
        }
        let counter = t
            .intel
            .targets
            .iter()
            .filter(|&&e| {
                e.enemy
                    && e.object.hp != Some(0)
                    && e.acceptable_blast()
                    && air_target(u, flyer, e)
                    && e.stats.hit(&flyer).damage > 0
                    && flyer.hit(&e.stats).damage > 0
                    && flyer
                        .selected(&e.stats)
                        .is_some_and(|gun| bombard::in_range(u, e.center(), gun))
            })
            .min_by_key(|e| (u.pos.d(e.center()), e.center()));
        if counter.is_some_and(|e| bombard::attack(t, u, e, out)) {
            return true;
        }
        let target = text(u.raw, "target");
        if u.can("stop")
            && !u.moving_to(t.w.home)
            && (u.raw["moving"] == true
                || !target.is_empty() && u.pursues(target) && u.raw["targetInRange"] != true)
        {
            out.push((194, Intent::Stance(u, "stop")));
        }
        false
    }

    /// A direct route out of the current battery is allowed only if the
    /// distance to it never decreases. New and remembered screens still veto.
    pub(super) fn homeward(&self, t: &Turn, from: Cell, to: Cell) -> bool {
        !self.memory(t, from, to)
            && !t.intel.targets.iter().filter(|e| e.enemy).any(|e| {
                let p = e.center();
                let r = air_defence(e.stats);
                r > 0
                    && distance_to_path(p, from, to, r)
                    && (p.d(from) > r * r || p.d(to) < p.d(from) + from.d(to))
            })
    }

    pub(super) fn local_defence(&self, t: &Turn, u: Object, e: Target) -> bool {
        e.enemy
            && !e.stats.building
            && e.object.hp != Some(0)
            && (crate::combat::screening::local_field(t, e)
                || crate::memory::in_striking_distance(t.w.home, e.center(), e.stats))
            && self.homeward(t, u.pos, e.center())
    }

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
        self.zones.retain(|(p, _, _), z| z.recent(t, *p));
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
        self.zones
            .iter()
            .any(|((p, _, _), z)| z.seen != t.w.frame && z.crosses(*p, from, to))
    }
    pub(super) fn restrict(&self, t: &Turn, u: Object) -> bool {
        t.policy.knobs.on("air-cover")
            && PLANES.contains(&u.code)
            && (self.hold_until > t.w.frame || u.hp.is_none_or(|hp| hp < 70))
    }
    pub(super) fn guide(&self, t: &Turn, a: &mut Activity, _out: &Plan) {
        if !t.policy.knobs.on("air-cover") {
            return;
        }
        let mut priorities = BTreeMap::new();
        let mut examined = 0;
        let mut paths = 0;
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
                self.corridor(t, plane.pos, p, &mut priorities);
            }
            if self.restrict(t, plane) || unsafe_path && !open {
                a.occupied.insert(id);
                a.events.push("wing_protected");
            }
        }
        if !priorities.is_empty() {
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
            if !x.would_cut_power || supply - bound >= load {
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
