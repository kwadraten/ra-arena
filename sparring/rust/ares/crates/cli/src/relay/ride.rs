//! Carry a single engineer. A missing passenger alone never proves boarding.
use super::*;
pub(super) enum Status {
    Working,
    Passenger(Actor),
    Failed,
}
pub(super) struct Ride {
    car: Actor,
    rider: Actor,
    code: String,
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
pub(super) fn car(t: &Turn, u: Object) -> bool {
    let s = t.book.profile(u);
    !s.air
        && !s.naval
        && s.speed > 0
        && s.seats > 0
        && !s.explodes
        && !t.book.has_role(u.code, Role::Miner)
        && t.book.yard_for(u.code).is_none()
        && u.can("march")
        && u.hp.unwrap_or(100) >= 55
        && text(u.raw, "mode") != "repair"
        && !t.w.actions(u).any(|v| v["kind"] == "unload")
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
                && c.may_board(&s)
                && c.speed > s.speed
                && !c.explodes
                && t.w
                    .offers
                    .iter()
                    .any(|v| v["kind"] == "produce" && v["type"] == k)
        })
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
    pub(super) fn new(
        t: &Turn,
        car: Actor,
        rider: Actor,
        code: &str,
        goal: Cell,
        meet: Cell,
    ) -> Self {
        Self {
            car,
            rider,
            code: code.to_owned(),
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
    pub(super) fn advance<'a>(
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
            if let Some((&id, _)) = t
                .ids
                .units
                .iter()
                .filter(|(_, u)| t.book.facts(u.code).is_crew_carrier && u.pos.d(near) <= 64 * 64)
                .min_by_key(|(_, u)| u.pos.d(near))
            {
                self.car = id;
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
        let seated = unload.is_some() || text(v.raw, "mode") == "repair";
        let rider = t.ids.get(self.rider);
        if !self.aboard {
            if rider.is_none() && self.sent.is_some_and(|f| now.saturating_sub(f) <= 160) && seated
            {
                self.aboard = true;
                a.events.push("relay_aboard_inferred");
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
                if let Some(x) =
                    t.w.actions(u)
                        .find(|x| x["kind"] == "board" && x["target"] == v.id)
                {
                    out.push((246, Intent::Offered(x)));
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
            if !seated {
                let mut nearby = t.ids.units.iter().filter(|(id, u)| {
                    u.code == self.code
                        && !a.occupied.contains(id)
                        && u.pos.d(v.pos) <= 25
                        && !t.ids.previous.contains_key(id)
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
            if now.saturating_sub(f) < 112 {
                return Status::Working;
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
        if !self.retreat && self.unloaded.is_none() {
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
                && let Some(e) = obstruction(t, v, self.goal)
            {
                out.push((248, Intent::Interact(v, "move_target", e)));
                return Status::Working;
            }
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
    pub(super) fn submitted(&mut self, t: &Turn, orders: &[String], a: &mut Activity) {
        let w = t.w;
        if let Some(u) = t.ids.get(self.rider)
            && w.actions(u)
                .any(|o| o["kind"] == "board" && orders.iter().any(|s| o["id"] == *s))
        {
            self.sent = Some(w.frame);
            a.events.push("relay_board_sent");
        }
        if let Some(v) = t.ids.get(self.car) {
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
            if orders.iter().any(|s| {
                s.starts_with("r:")
                    && s.split(':').nth(3) == Some(v.id)
                    && s.split(':').nth(2) == Some("march")
            }) {
                self.moving = Some(w.frame);
                a.events.push("relay_drive_sent");
            }
        }
    }
}
