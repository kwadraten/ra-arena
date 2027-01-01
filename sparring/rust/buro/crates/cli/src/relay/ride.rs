//! Carry one engineer. With a confirmed own manifest, an idle unit at the
//! door may share the ride to counter a visible guard or infiltrate nearby.
use super::course::{Course, Step};
use super::*;
#[cfg(test)]
mod tests;
pub(crate) enum Status {
    Working,
    Passenger(Actor),
    Failed,
}
struct Guest {
    actor: Actor,
    alias: String,
    sent: Option<u32>,
    aboard: bool,
}
pub(crate) struct Ride {
    dedicated: bool,
    course: Course,
    next: Option<(u32, Cell, Step)>,
    car: Actor,
    rider: Actor,
    code: String,
    // The own-unit manifest returns the same passenger alias on exit.
    // Use it for identification only. Orders always use the current view.
    engineer: Option<String>,
    guest: Option<Guest>,
    pub(super) goal: Cell,
    began: u32,
    sent: Option<u32>,
    moving: Option<u32>,
    unloaded: Option<u32>,
    aboard: bool,
    retreat: bool,
    meet: Cell,
    last_cross: Option<(u32, Cell)>,
    passes: u8,
}
impl Relay {
    pub(crate) fn commitments(&self, t: &Turn, booked: &mut BTreeSet<Actor>) {
        if let Some(ride) = &self.ride {
            booked.extend([ride.car, ride.rider]);
            booked.extend(ride.guest.iter().map(|guest| guest.actor));
        }
        if let Some(courier) = &self.active {
            booked.insert(courier.actor);
            booked.extend(courier.shield);
        }
        booked.extend(
            self.attempts
                .iter()
                .filter(|q| q.ongoing(t))
                .map(|q| q.actor),
        );
    }
}

pub(crate) fn carrier(t: &Turn, code: &str) -> bool {
    let s = t.book.get(code, "vehicle", 0, None);
    t.book.facts(code).is_crew_carrier
        && !s.fortress()
        && !s.explodes
        && s.seats > 0
        && s.speed > 0
        && !s.air
        && !s.naval
}
pub(crate) fn car(t: &Turn, u: Object) -> bool {
    carrier(t, u.code)
        && !t.book.has_role(u.code, Role::Miner)
        && t.book.yard_for(u.code).is_none()
        && u.can("march")
        && u.hp.unwrap_or(100) >= 55
        && !t.w.loaded(u)
}
pub(super) fn order(t: &Turn) -> Option<&'static str> {
    let s = t.book.get("ENGINEER", "infantry", 0, None);
    crate::knowledge::group_codes(crate::knowledge::Group::CrewCarrier)
        .iter()
        .copied()
        .find(|&k| {
            let facts = t.book.facts(k);
            let c = t.book.get(k, "vehicle", 0, None);
            t.book.known(k)
                && crate::knowledge::group(facts, crate::knowledge::Group::CrewCarrier)
                && carrier(t, k)
                && c.may_board(&s)
                && c.speed > s.speed
                && !c.explodes
                && t.w
                    .offers
                    .iter()
                    .any(|v| v["kind"] == "produce" && v["type"] == k)
        })
}
fn counters(t: &Turn, u: Object, x: Target) -> bool {
    if !x.enemy || x.stats.air || !t.book.known(x.object.code) {
        return false;
    }
    let s = t.book.profile(u);
    if SCOUT.contains(&u.code) {
        x.object.category == "infantry"
            && !x.stats.spy
            && !x.stats.engineer
            && (x.stats.primary.base > 0 || SCOUT.contains(&x.object.code))
            && s.primary.damage(&x.stats) > 0
    } else {
        u.code == crate::knowledge::DRONE_CODE
            && x.object.category == "vehicle"
            && !x.miner
            && x.stats.primary.base > 0
            && s.can_parasite(&x.stats)
    }
}

fn companion<'a>(
    t: &Turn<'_, 'a>,
    a: &Activity,
    v: Object,
    goal: Cell,
) -> Option<(Actor, Object<'a>, Intent<'a>)> {
    if !t.policy.knobs.on("escort")
        || a.rear_alarm.is_some()
        || t.intel.knowledge.provenance.alert.is_some()
        || v.pos.d(goal) <= 25
        || v.hp? < 55
        || v.occupants()? != 1
    {
        return None;
    }
    let car = t.book.profile(v);
    let free = car
        .seats
        .min(num(v.raw, "capacity")?)
        .saturating_sub(num(v.raw, "passengerSizeUsed").unwrap_or(1).max(1));
    if free < 1 {
        return None;
    }
    let site = t
        .intel
        .targets
        .iter()
        .find(|&&x| x.center() == goal && asset(t, x))?;
    let owner = text(site.object.raw, "owner");
    let near = || {
        t.intel
            .targets
            .iter()
            .filter(|x| x.enemy && x.center().d(goal) <= 64)
    };
    t.ids
        .units
        .iter()
        .filter_map(|(&id, &u)| {
            if !(SCOUT.contains(&u.code)
                || u.code == crate::knowledge::DRONE_CODE
                || t.book.has_role(u.code, Role::Spy))
                || u.pos.d(v.pos) > 4
                || a.occupied.contains(&id)
                || a.riders.contains_key(&id)
                || u.hp? < 60
                || u.raw["moving"] == true
                || !matches!(text(u.raw, "mission"), "" | "None" | "Guard" | "Area_Guard")
            {
                return None;
            }
            let s = t.book.profile(u);
            if s.size > free || !car.may_board(&s) {
                return None;
            }
            let board = crate::execute::board(t, u, v)?;
            let priority = if s.spy && t.book.has_role(u.code, Role::Spy) {
                if !t.policy.knobs.on("infiltration")
                    || owner.is_empty()
                    || defended(t, goal)
                    || near().any(|x| {
                        !t.book.known(x.object.code) || x.stats.detector || x.stats.primary.base > 0
                    })
                    || !near().any(|&x| {
                        x.center() != goal
                            && text(x.object.raw, "owner") == owner
                            && crate::infiltration::safe_destination(t, goal, x)
                    })
                {
                    return None;
                }
                65
            } else {
                near()
                    .filter(|&&x| counters(t, u, x))
                    .map(|x| x.center().d(goal))
                    .min()?
            };
            Some(((priority, u.pos.d(v.pos), id), u, board))
        })
        .min_by_key(|q| q.0)
        .map(|((_, _, id), u, o)| (id, u, o))
}

fn can_screen(t: &Turn, v: Object) -> bool {
    let s = t.book.profile(v);
    s.crusher()
        && !s.air
        && !s.naval
        && s.speed > 0
        && v.can("move_target")
        && v.hp.unwrap_or(0) > 55
        && t.policy.knobs.on("ferry-crush")
}

fn obstruction<'a>(t: &Turn<'_, 'a>, v: Object<'a>, dest: Cell) -> Option<Object<'a>> {
    if !can_screen(t, v) {
        return None;
    }
    let car = t.book.profile(v);
    let at = v.pos;
    // Leave room for the dismount. Only divert for a blocker on the route or
    // next to the intended dismount, never chase a fleeing scout.
    let line = point(at).distance(point(dest));
    let target = t
        .intel
        .targets
        .iter()
        .filter(|g| {
            let p = g.center();
            g.enemy
                && !g.stats.air
                && !g.stats.explodes
                && car.definitely_crushes(&g.stats)
                && (1..=16).contains(&at.d(p))
                && t.map.can_cross(at, p)
                && (p.d(dest) < at.d(dest) || p.d(dest) <= 4)
                && point(at).distance(point(p)) + point(p).distance(point(dest)) <= line + 2 * SCALE
                && !t.intel.knowledge.avoid(at, p)
        })
        .min_by_key(|g| {
            (
                at.d(g.center()) + g.center().d(dest).min(16),
                std::cmp::Reverse(g.danger),
                g.center(),
            )
        })?;
    let to = target.center();
    let eta = (point(at).distance(point(to)) / car.speed + 24).clamp(16, 96);
    let incoming = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.center().d(to) < 484)
        .map(|e| {
            let hit = e.stats.hit(&car);
            if hit.damage <= 0
                || hit.range <= 0
                || point(to).distance(point(e.center())) > hit.range + eta * e.stats.speed
            {
                return 0;
            }
            hit.damage.min(100000) * (1 + eta / hit.reload.max(1))
        })
        .take(32)
        .sum::<i32>();
    (incoming < car.hp(v) * 2 / 3).then_some(target.object)
}

impl Ride {
    pub(crate) fn new(
        t: &Turn,
        car: Actor,
        rider: Actor,
        code: &str,
        goal: Cell,
        meet: Cell,
    ) -> Self {
        Self {
            dedicated: false,
            course: Course::default(),
            next: None,
            car,
            rider,
            code: code.to_owned(),
            engineer: None,
            guest: None,
            goal,
            began: t.w.frame,
            sent: None,
            moving: None,
            unloaded: None,
            aboard: false,
            retreat: false,
            meet,
            last_cross: None,
            passes: 0,
        }
    }
    pub(crate) fn dedicated(mut self) -> Self {
        self.dedicated = true;
        self
    }
    pub(crate) fn driver(&self) -> Actor {
        self.car
    }
    pub(crate) fn guide(
        &mut self,
        t: &Turn,
        at: Cell,
        lanes: &crate::navigation::corridors::Network,
        others: &[Cell],
    ) -> Option<Cell> {
        if self.unloaded.is_some() || self.retreat || !self.loaded(t) {
            return None;
        }
        let car = t.ids.get(self.car)?;
        let spy = t.book.has_role(&self.code, Role::Spy);
        let step = self.course.next(t, car, at, lanes, others, spy);
        self.next = Some((t.w.frame, at, step));
        if let Step::Walk(p) = step {
            Some(p)
        } else {
            None
        }
    }
    pub(crate) fn available(&self, t: &Turn, a: &Activity) -> bool {
        let permanent = |u: Object| {
            let cells = &t.intel.knowledge.links.reversible_cells;
            cells.is_empty() || !cells.contains(&(u.pos, u.code.to_owned()))
        };
        t.ids.get(self.car).is_some_and(permanent)
            && (self.aboard
                || (!a.occupied.contains(&self.rider)
                    && !a.riders.contains_key(&self.rider)
                    && t.ids
                        .get(self.rider)
                        .is_none_or(|u| u.code == self.code && permanent(u))))
    }
    pub(crate) fn loaded(&self, t: &Turn) -> bool {
        self.aboard || t.ids.get(self.car).is_some_and(|v| t.w.loaded(v))
    }
    pub(crate) fn abort(&mut self) {
        self.retreat = true;
    }
    pub(crate) fn pause(&mut self, t: &Turn) {
        self.course.veto = Some(t.w.frame);
    }
    pub(crate) fn unloading(&self) -> bool {
        self.unloaded.is_some()
    }
    pub(super) fn screen(&self, t: &Turn) -> Option<Actor> {
        t.ids
            .get(self.car)
            .filter(|&v| can_screen(t, v))
            .map(|_| self.car)
    }
}
pub(super) fn screen_after<'a>(
    t: &Turn<'_, 'a>,
    a: &mut Activity,
    out: &mut Plan<'a>,
    id: Actor,
    goal: Cell,
) -> bool {
    let Some(v) = t.ids.get(id) else { return false };
    if !can_screen(t, v) || a.occupied.contains(&id) || v.pos.d(goal) > 64 {
        return false;
    }
    if let Some(blocker) = obstruction(t, v, goal) {
        a.occupied.insert(id);
        if t.w.frame % 48 < 16 {
            out.push((223, Intent::Interact(v, "move_target", blocker)));
            a.events.push("relay_vehicle_screen");
        }
    }
    true
}

pub(super) fn stop(t: &Turn, p: Cell, from: Cell) -> Cell {
    let mut best = None;
    let mut floor = i32::MAX;
    for x in -3..=4 {
        for y in -3..=4 {
            if (0..3).contains(&x) && (0..3).contains(&y) {
                continue;
            }
            let q = Cell(p.0 + x, p.1 + y);
            if !t.map.atlas.inside(q)
                || !t.map.walk(q) && t.map.has_terrain()
                || t.intel.knowledge.avoid(from, q)
            {
                continue;
            }
            let guards = t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && e.danger > 0 && e.center().d(q) <= 25)
                .count()
                .min(6) as i32;
            let rush = t.policy.knobs.get(crate::params::P::RelayEngineerRush) != 0;
            let cost = from.d(q).isqrt() * 2
                + q.d(p) * if rush { 10 } else { 3 }
                + guards * if rush { 10 } else { 60 };
            if cost < floor {
                best = Some(q);
                floor = cost;
            }
        }
    }
    best.unwrap_or(p)
}

impl Ride {
    pub(super) fn retarget(&mut self, goal: Cell) {
        self.goal = goal;
    }
    fn waiting_for_guest(&mut self, t: &Turn, v: Object, a: &mut Activity) -> bool {
        let Some(g) = &mut self.guest else {
            return false;
        };
        if g.aboard {
            return false;
        }
        if let Some(at) = g.sent {
            if list(v.raw, "passengers").iter().any(|id| id == &g.alias) {
                g.aboard = true;
                a.events.push("relay_guest_aboard");
                return false;
            }
            if t.w.frame.saturating_sub(at) < 64
                && v.hp.is_some_and(|hp| hp >= 55)
                && t.ids
                    .get(g.actor)
                    .is_some_and(|u| u.id == g.alias && u.pos.d(v.pos) <= 4)
                && !a.riders.contains_key(&g.actor)
                && a.occupied.insert(g.actor)
            {
                return true;
            }
        }
        // One offer only. A lost arbitration or a slow board must not keep
        // the engineer parked, nor cause a different passenger to be counted.
        self.guest = None;
        a.events.push("relay_guest_released");
        false
    }
    fn dismount<'a>(&mut self, t: &Turn<'_, 'a>, v: Object, a: &mut Activity, out: &mut Plan<'a>) {
        let Some(g) = &self.guest else {
            return;
        };
        let Some((&id, &u)) = t.ids.units.iter().find(|(_, u)| u.id == g.alias) else {
            return;
        };
        self.guest = None;
        // Leave spies to infiltration. Guards only engage fresh, nearby
        // blockers; other targets and follow-up actions belong to tactics.
        if self.retreat
            || a.occupied.contains(&id)
            || a.riders.contains_key(&id)
            || u.pos.d(v.pos) > 25
            || !(SCOUT.contains(&u.code) || u.code == crate::knowledge::DRONE_CODE)
        {
            return;
        }
        if let Some((_, o)) = t
            .intel
            .targets
            .iter()
            .filter_map(|&x| {
                let d = x.center().d(u.pos);
                if d > 36 || x.center().d(self.goal) > 64 || !counters(t, u, x) {
                    return None;
                }
                Some((d, crate::tower::direct(t.w, u, x)?))
            })
            .min_by_key(|q| q.0)
        {
            out.push((240, Intent::Offered(o)));
            a.occupied.insert(id);
            a.events.push("relay_guest_screen");
        }
    }
    pub(crate) fn advance<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        live: Option<Cell>,
        hold: bool,
    ) -> Status {
        let now = t.w.frame;
        let Some(v) = t.ids.get(self.car) else {
            let near = t.ids.get(self.rider).map_or(t.w.home, |u| u.pos);
            if !self.dedicated
                && !self.aboard
                && let Some((&id, _)) = t
                    .ids
                    .units
                    .iter()
                    .filter(|(id, u)| {
                        !a.occupied.contains(id)
                            && carrier(t, u.code)
                            && car(t, **u)
                            && u.pos.d(near) <= 64 * 64
                    })
                    .min_by_key(|(_, u)| u.pos.d(near))
            {
                self.car = id;
                a.occupied.extend([self.car, self.rider]);
                self.sent = None;
                self.aboard = false;
                a.events.push("relay_car_retarget");
                return Status::Working;
            }
            a.events.push("relay_fail_missing_car");
            return Status::Failed;
        };
        if now.saturating_sub(self.began)
            > t.policy
                .knobs
                .get(crate::params::P::RelayRideMaxFrames)
                .max(160) as u32
        {
            a.events.push("relay_fail_ride_timeout");
            return Status::Failed;
        }
        if !hold && let Some(goal) = live {
            self.goal = goal;
        }
        let unload = t.w.actions(v).find(|x| x["kind"] == "unload");
        let seated = t.w.loaded(v);
        let listed = v.raw["passengers"]
            .as_array()
            .zip(self.engineer.as_ref())
            .map(|(ids, alias)| ids.iter().any(|id| id == alias));
        if self.aboard && self.unloaded.is_none() && listed == Some(false) {
            a.events.push("relay_fail_no_rider");
            return Status::Failed;
        }
        let rider = t.ids.get(self.rider);
        if !self.aboard {
            if rider.is_none()
                && self.sent.is_some_and(|f| now.saturating_sub(f) <= 160)
                && listed.unwrap_or(seated)
            {
                self.aboard = true;
                a.events.push("relay_aboard_inferred");
                if !self.dedicated
                    && listed == Some(true)
                    && let Some((id, u, order)) = companion(t, a, v, live.unwrap_or(self.goal))
                {
                    self.guest = Some(Guest {
                        actor: id,
                        alias: u.id.to_owned(),
                        sent: None,
                        aboard: false,
                    });
                    a.occupied.extend([self.car, id]);
                    out.push((231, order));
                    a.events.push("relay_guest_candidate");
                    return Status::Working;
                }
                if listed.is_none() {
                    self.engineer = None;
                }
            } else if let Some(u) = rider {
                if now.saturating_sub(self.began)
                    > t.policy
                        .knobs
                        .get(crate::params::P::RelayRidePickupFrames)
                        .max(160) as u32
                {
                    a.events.push("relay_fail_pickup_timeout");
                    return Status::Failed;
                }
                a.occupied.extend([self.car, self.rider]);
                if self.sent.is_some_and(|f| now.saturating_sub(f) < 112) {
                    return Status::Working;
                }
                if let Some(order) = crate::execute::board(t, u, v) {
                    out.push((246, order));
                } else if now % 64 < 16 || now == self.began {
                    let close = v.pos.d(u.pos) <= 9;
                    let waiting = now.saturating_sub(self.began);
                    // If no board capability appears, change the pickup tile instead
                    // of repeatedly stopping on a blocked cell.
                    if close && waiting >= 64 && waiting % 192 < 80 {
                        let step = stop(t, u.pos, v.pos);
                        if step != v.pos
                            && let Some(o) = command(t, v, step)
                        {
                            out.push((227, o))
                        }
                    } else if !close
                        && self.meet.d(v.pos) > 2
                        && let Some(o) = command(t, v, self.meet)
                    {
                        out.push((226, o))
                    } else if v.can("stop") {
                        out.push((226, Intent::Stance(v, "stop")));
                    }
                    let approach = if close || self.meet.d(u.pos) < 2 {
                        v.pos
                    } else {
                        self.meet
                    };
                    if let Some(o) = command(t, u, approach) {
                        out.push((225, o));
                    }
                }
                return Status::Working;
            } else if self.sent.is_some_and(|f| now.saturating_sub(f) <= 112) {
                a.occupied.insert(self.car);
                return Status::Working;
            } else {
                a.events.push("relay_fail_no_rider");
                return Status::Failed;
            }
        }
        a.occupied.insert(self.car);
        if self.waiting_for_guest(t, v, a) {
            return Status::Working;
        }
        if hold {
            if v.pos.d(self.goal) > 4 {
                if self.moving.is_none_or(|m| now.saturating_sub(m) >= 80)
                    && let Some(cmd) = command(t, v, self.goal)
                {
                    out.push((229, cmd));
                }
            } else if v.can("stop") && now % 64 < 16 {
                out.push((233, Intent::Stance(v, "stop")));
            }
            return Status::Working;
        }
        if let Some(f) = self.unloaded {
            self.dismount(t, v, a, out);
            if !listed.unwrap_or(seated) {
                let mut nearby = t.ids.units.iter().filter(|(id, u)| {
                    u.code == self.code
                        && self.engineer.as_ref().is_none_or(|alias| u.id == alias)
                        && !a.occupied.contains(id)
                        && u.pos.d(v.pos) <= 25
                        && (self.engineer.is_some() || !t.ids.previous.contains_key(id))
                });
                if let Some((&id, _)) = nearby.next()
                    && nearby.next().is_none()
                {
                    a.verified += 1;
                    a.events.push("relay_unloaded_nearby");
                    return if self.retreat {
                        Status::Failed
                    } else {
                        Status::Passenger(id)
                    };
                }
                if now.saturating_sub(f) > 96 {
                    a.events.push("relay_fail_unload_timeout");
                    return Status::Failed;
                }
            }
            if now.saturating_sub(f) < 112 || text(v.raw, "mission") == "Unload" {
                return Status::Working;
            }
        }
        // Relay can receive a fresh objective after the lane survey.
        // Re-evaluate the new segment instead of resuming an old drive.
        if self
            .next
            .is_some_and(|(f, g, _)| f == now && g != self.goal)
        {
            self.guide(t, self.goal, &Default::default(), &[]);
        }
        let drive = match self.next {
            Some((f, g, Step::Walk(p))) if f == now && g == self.goal => Some(p),
            Some((f, _, _)) if f == now => None,
            _ => Some(self.goal),
        };
        if !self.retreat
            && self.unloaded.is_none()
            && let Some(leg) = drive
        {
            if let Some((at, goal)) = self.last_cross {
                let passed = t.ids.previous.get(&self.car).is_some_and(|&(p, ..)| {
                    let (dx, dy) = (v.pos.0 - p.0, v.pos.1 - p.1);
                    let (x, y) = (goal.0 - p.0, goal.1 - p.1);
                    let dot = dx * x + dy * y;
                    p.d(v.pos) <= 16 && dot > 0 && dot < p.d(v.pos) && x * dy == y * dx
                });
                if !passed && v.pos != goal && now.saturating_sub(at) < 64 {
                    return Status::Working;
                }
                a.events.push(if v.pos == goal {
                    "relay_cross_cell_observed"
                } else if passed {
                    "relay_cross_segment"
                } else {
                    "relay_cross_timeout"
                });
                self.last_cross = None;
                self.moving = None;
            }
            if self.passes < 2
                && let Some(e) = obstruction(t, v, leg)
            {
                out.push((248, Intent::Interact(v, "move_target", e)));
                return Status::Working;
            }
        }
        if !self.retreat
            && self.unloaded.is_none()
            && v.hp.unwrap_or(100) >= 35
            && let Some((at, goal, step)) = self.next
            && at == now
            && goal == self.goal
        {
            match step {
                Step::Walk(p) => {
                    let moving = self.moving.is_some_and(|m| now.saturating_sub(m) < 64);
                    let redirect = v.destination().is_some_and(|q| q.d(p) > 36)
                        || self.course.redirect(p)
                        || v.raw["moving"] == false;
                    if (!moving || redirect)
                        && let Some(cmd) = command(t, v, p)
                    {
                        out.push((229, cmd));
                        a.events.push("relay_flank");
                    }
                    return Status::Working;
                }
                Step::Hold => {
                    if v.can("stop")
                        && (v.raw["moving"] == true
                            || self.moving.is_some_and(|f| now.saturating_sub(f) < 64))
                    {
                        out.push((235, Intent::Stance(v, "stop")));
                    }
                    a.events.push("relay_wait_screen");
                    return Status::Working;
                }
                Step::Recall => self.retreat = true,
                Step::Exit => {
                    if let Some(o) = unload {
                        out.push((249, Intent::Offered(o)))
                    } else if v.can("stop") {
                        out.push((233, Intent::Stance(v, "stop")))
                    }
                    return Status::Working;
                }
            }
        }
        let close = v.pos.d(self.goal) <= 25;
        if !close && defended(t, self.goal) && t.policy.entry != Entry::Ride
            || now.saturating_sub(self.began)
                > t.policy
                    .knobs
                    .get(crate::params::P::RelayRideMaxFrames)
                    .max(160) as u32
        {
            self.retreat = true;
        }
        if close || self.retreat || v.hp.is_some_and(|hp| hp < 35) {
            if let Some(o) = unload {
                out.push((249, Intent::Offered(o)));
            } else if v.can("stop") && self.moving.is_none_or(|m| now.saturating_sub(m) > 32) {
                out.push((233, Intent::Stance(v, "stop")));
            }
        } else if self.moving.is_none_or(|m| now.saturating_sub(m) >= 80) {
            let dest = stop(t, self.goal, v.pos);
            if let Some(cmd) = command(t, v, dest) {
                out.push((229, cmd));
            } else {
                self.retreat = true;
            }
        }
        Status::Working
    }
    pub(crate) fn submitted(
        &mut self,
        t: &Turn,
        orders: &[String],
        sent: &crate::execute::Dispatch,
        a: &mut Activity,
    ) {
        let w = t.w;
        if let Some(v) = t.ids.get(self.car) {
            let boarded = |u| crate::execute::board_sent(t, u, v, orders);
            if !self.aboard
                && let Some(u) = t.ids.get(self.rider)
                && boarded(u)
            {
                self.sent = Some(w.frame);
                self.engineer = Some(u.id.to_owned());
                a.events.push("relay_board_sent");
            }
            if let Some(g) = &mut self.guest
                && g.sent.is_none()
                && t.ids.get(g.actor).is_some_and(boarded)
            {
                g.sent = Some(w.frame);
                a.events.push("relay_guest_sent");
            }
            if self.aboard
                && let Some(target) = orders.iter().find_map(|s| {
                    let mut fields = s.split(':');
                    if fields.next()? != "r"
                        || fields.nth(1)? != "move_target"
                        || fields.next()? != v.id
                    {
                        return None;
                    }
                    w.targets.get(fields.next()?)
                })
            {
                self.last_cross = Some((w.frame, target.pos));
                self.passes += 1;
                a.events.push("relay_cross_sent");
            }
            if w.actions(v)
                .any(|o| o["kind"] == "unload" && orders.iter().any(|s| o["id"] == *s))
            {
                self.unloaded = Some(w.frame);
                a.events.push("relay_unload_sent");
            }
            if let Some(crate::execute::Issued::March(p, false) | crate::execute::Issued::Move(p)) =
                sent.get(&self.car)
            {
                self.moving = Some(w.frame);
                if self.aboard {
                    self.course.sent(v.pos, *p, w.frame);
                }
                a.events.push("relay_drive_sent");
            } else if matches!(sent.get(&self.car), Some(crate::execute::Issued::Stop)) {
                self.moving = None;
            }
        }
    }
}
