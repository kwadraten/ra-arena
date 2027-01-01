//! Missile men wait where the enemy came ashore. On an island there is no way
//! by land, so the chokepoint of a land war lies in some empty corner. Three
//! men once drove a Tesla tank off and were then sent there. They came back
//! one by one when the next tank landed, and the base burned down.
use super::{
    TRANSPORT, available,
    landing::{COMMANDOS, HOME, ROBOT, afar},
    swimmers, water,
};
use crate::{
    combat::{Activity, Turn},
    economy::harbour::ShoreCover,
    execute::{Intent, Plan},
    strategic::Target,
    world::{Cell, Object},
};
use buro_tasks::Actor;

/// Men that hit a tank from farther away than it can shoot.
const MEN: &[&str] = &["GGI"];
/// Cells around a house in which an enemy counts as ashore.
const REACH: i32 = 15;
/// Cells from their post at which they are free to fight.
const SIGHT: i32 = 14;
/// Cells in front of the nearest house at which they dig in.
const FRONT: i32 = 2;

#[derive(Default)]
pub(super) struct Beach {
    /// Where the last boat or the last tank was first seen near our houses.
    /// A visitor who drives on through the base does not move the post.
    door: Option<Cell>,
    visited: bool,
    /// First and last frame of the current warning, never ship aliases.
    warning: Option<(u32, u32)>,
    /// Our own basic defenders counted by the harbour on this warning.
    cover: ShoreCover,
    /// One robot already on our side, its post and the start of its watch.
    /// No passenger assumption or ship alias survives the observation.
    picket: Option<(Actor, Cell, u32)>,
}

/// Boats that can carry a tank, and armed vehicles, near one of our houses.
fn visitor(t: &Turn) -> Option<Cell> {
    (t.intel.targets.iter())
        .filter(|e| e.enemy && e.object.category == "vehicle" && !e.stats.air)
        .filter(|e| {
            TRANSPORT.contains(&e.object.code) || !e.stats.naval && e.stats.primary.base > 0
        })
        .map(|e| e.center())
        .filter(|&c| t.w.bases.iter().any(|b| !afar(b.pos, c, REACH)))
        .min_by_key(|&c| (c.d(t.w.home), c))
}

/// The ground between the door and the house which stands closest to it.
fn post(t: &Turn, door: Cell) -> Cell {
    let house = (t.w.bases.iter())
        .map(|b| b.pos)
        .min_by_key(|p| (p.d(door), *p))
        .unwrap_or(t.w.home);
    let way = house.d(door).isqrt().max(1);
    let step = |from: i32, to: i32| from + (to - from) * FRONT.min(way) / way;
    let wish = Cell(step(house.0, door.0), step(house.1, door.1));
    (-3..=3)
        .flat_map(|x| (-3..=3).map(move |y| Cell(wish.0 + x, wish.1 + y)))
        .filter(|&c| t.map.land_reachable(c) && !water(t.map, c) && !t.map.obstruction(c))
        .min_by_key(|&c| (c.d(wish), c))
        .unwrap_or(house)
}

/// A better target without an attack order must not hide a live shot.
/// Each guard retains its own patrol limits. Keep confirmed fire and
/// rationed direct attacks under the same arbitration as the fleet.
pub(super) fn intercept<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    out: &mut Plan<'a>,
    rank: impl Fn(&Target) -> Option<i32>,
) -> bool {
    let mut shots = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.object.hp != Some(0) && swimmers::soldier(e))
        .filter_map(|e| {
            let commando = COMMANDOS.contains(&e.object.code);
            Some(((!commando, rank(e)?, e.center()), e))
        })
        .collect::<Vec<_>>();
    shots.sort_by_key(|x| x.0);
    shots
        .into_iter()
        .any(|(_, e)| super::bombard::attack(t, u, e, out))
}

/// A swimmer can demolish a yard before the first submarine leaves it.
/// Cover both the bank and the approaches to the buildings behind it.
fn watch_dock<'a>(t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
    let Some(yard) =
        t.w.bases
            .iter()
            .find(|b| b.code == crate::knowledge::YURI_LINKS.naval)
    else {
        return;
    };
    for post in [yard.pos, t.w.home] {
        let Some((&id, &u)) = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| u.code == "VIRUS" && available(**id, **u, tasks, out))
            .min_by_key(|(id, u)| (u.pos.d(post), **id))
        else {
            break;
        };
        let reach = (t.book.profile(u).primary.range / buro_search::SCALE).clamp(1, 24);
        if intercept(t, u, out, |e| {
            (e.center().d(u.pos) <= reach * reach).then(|| e.center().d(post))
        }) {
            tasks.occupied.insert(id);
            tasks.events.push("beach_snipe");
        } else if u.pos.d(post) <= 25 && u.raw["moving"] != true {
            tasks.occupied.insert(id);
        } else if u.can("march")
            && t.w.view["exploredTerrain"].is_array()
            && let Some(c) = (-8..=8)
                .flat_map(|x| (-8..=8).map(move |y| Cell(post.0 + x, post.1 + y)))
                .filter(|&c| t.map.land_reachable(c) && t.map.walk(c) && !t.map.obstruction(c))
                .min_by_key(|&c| (c.d(post), c.d(u.pos)))
        {
            tasks.occupied.insert(id);
            if u.pos.d(c) > 4
                && !u.moving_to(c)
                && (u.raw["moving"] != true || t.w.frame.is_multiple_of(160))
            {
                out.push((206, Intent::Route(u, c, false)));
                tasks.events.push("beach_watch");
            }
        }
    }
}

/// For how long two ships of unknown load justify holding a patrol. A brief
/// interruption of sight or a change of public aliases cannot restart the wait.
const ALERT: u32 = 320;

/// A one-step reservation, not an order. The normal crews retain responsibility
/// for legal targets, avoiding explosions, and actually commanding their men.
#[derive(Default)]
pub(super) struct Screen {
    /// No transport, escort or wave authority outside the island operation.
    local_only: bool,
    pub(super) boat: Option<Cell>,
    robots: Vec<Actor>,
    /// Exclude only from new boarding. Their land orders remain free.
    pub(super) cover: ShoreCover,
    pub(super) picket: Option<(Actor, Cell)>,
    men: Vec<Actor>,
    post: Option<Cell>,
}

impl Screen {
    pub(super) fn held(&self, id: Actor) -> bool {
        self.robots.contains(&id)
            || self.men.contains(&id)
            || self.picket.is_some_and(|(guard, _)| guard == id)
    }

    /// Outside the crossing only a real local duty can displace a rider.
    /// Settle that here, before Ferry looks at reservations. If no legal
    /// shot or post exists the ordinary land and transport chains stay free.
    pub(super) fn local<'a>(
        self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        committed: impl Fn(Actor) -> bool,
    ) -> Self {
        if !self.local_only {
            return self;
        }
        for (&id, &u) in &t.ids.units {
            let held = self.held(id);
            let escort = u.code == "HYD";
            if !held && u.code != "VIRUS" && !escort
                || !available(id, u, tasks, out)
                || committed(id)
                || !local_unit(t, u)
                || !held && u.raw["moving"] == true
                || escort && !t.policy.knobs.on("coast-patrol")
            {
                continue;
            }
            let s = t.book.profile(u);
            if s.engineer || super::fuse::duty(t, u, &s).is_some() {
                continue;
            }
            // Preserve an actual shot without moving, firing again or
            // acquiring a different target. A stale aim is not a post.
            let aimed = u.raw["targetInRange"] == true;
            let reaches = |e: &Target| {
                let same = u.pursues(e.object.id);
                (!aimed || same)
                    && (!same || u.raw["targetInRange"] != false)
                    && s.hit(&e.stats).damage > 0
                    && s.selected(&e.stats)
                        .is_some_and(|gun| super::bombard::in_range(u, e.center(), gun))
            };
            // No movement of a patrol vessel. A current anti-air shot has
            // precedence even if that actor has no recorded mission yet.
            if escort
                && t.intel
                    .targets
                    .iter()
                    .any(|e| e.enemy && e.stats.air && reaches(e))
            {
                continue;
            }
            let robot = u.code == ROBOT;
            let firing = if robot {
                t.intel
                    .targets
                    .iter()
                    .filter(|e| near_ferry(t, e) && water(t.map, e.center()) && reaches(e))
                    .any(|e| super::bombard::attack(t, u, e, out))
            } else {
                intercept(t, u, out, |e| {
                    let d = e.center().d(t.w.home);
                    (d <= REACH * REACH
                        && reaches(e)
                        && (!escort || COMMANDOS.contains(&e.object.code)))
                    .then_some(d)
                })
            };
            if firing {
                tasks.occupied.insert(id);
                tasks.events.push("shore_fire");
                continue;
            }
            if aimed {
                continue;
            }
            let at = if robot {
                self.boat.map(|p| super::landing::berth(t, p, t.w.home))
            } else {
                self.sentry(id)
            };
            if let Some(at) = at
                && station(t, u, at, out)
            {
                tasks.occupied.insert(id);
                tasks.events.push("shore_intercept");
            }
        }
        Self::default()
    }

    pub(super) fn passenger(&self, id: Actor, u: Object, tasks: &Activity, out: &Plan) -> bool {
        !self.held(id) && available(id, u, tasks, out)
    }

    pub(super) fn sentry(&self, id: Actor) -> Option<Cell> {
        self.post.filter(|_| self.men.contains(&id))
    }
}

/// A previous march across the sea outlives its assignment. Do not stop a
/// shot in progress or a move that already ends close to the post.
pub(super) fn halt<'a>(t: &Turn, u: Object<'a>, to: Cell, out: &mut Plan<'a>) {
    let boarding = u.raw["mission"] == "Enter"
        && t.w
            .units
            .iter()
            .any(|b| u.raw["target"] == b.id && TRANSPORT.contains(&b.code));
    if u.can("stop") && (boarding || u.destination().is_some_and(|p| afar(p, to, 6))) {
        out.push((207, Intent::Stance(u, "stop")));
    }
}

fn local_unit(t: &Turn, u: Object) -> bool {
    u.hp != Some(0)
        && !afar(u.pos, t.w.home, HOME)
        && u.raw["online"] != false
        && u.raw["mission"] != "Enter"
        && (u.raw["targetInRange"] != true
            || u.code != "HYD"
                && t.w.enemy(crate::world::text(u.raw, "target"))
                && (u.raw["canFireAtTarget"] != false || u.raw["weaponReady"] == false))
        && !t.w.loaded(u)
}

fn station<'a>(t: &Turn, u: Object<'a>, at: Cell, out: &mut Plan<'a>) -> bool {
    if afar(at, t.w.home, HOME)
        || !t.map.in_playfield(at)
        || t.map.obstruction(at)
        || !(water(t.map, at) || t.map.walk(at))
        || !t.w.view["exploredTerrain"].is_array()
        || !u.can("march")
    {
        return false;
    }
    if u.moving_to(at) {
        return true;
    }
    if afar(u.pos, at, 3) {
        out.push((207, Intent::Route(u, at, false)));
    } else if u.raw["moving"] == true {
        if !u.can("stop") || u.destination().is_none() {
            return false;
        }
        halt(t, u, at, out);
    }
    true
}

fn coast(t: &Turn) -> bool {
    t.policy.knobs.on("beach-watch")
        && (crate::campaign::island::crossing(t)
            || t.w.bases.iter().any(|b| {
                !afar(b.pos, t.w.home, HOME)
                    && b.hp != Some(0)
                    && b.raw["underConstruction"] != true
                    && b.raw["online"] != false
                    && t.book.kind(b.code) == crate::rules::Kind::Dock
            }))
}

/// Oil income keeps its own budget and opening. Only the local guard can
/// be shared with the fleet, and only on a crossing or at a working dock.
pub(crate) fn shore_guard(t: &Turn) -> bool {
    if t.policy.megawealth() {
        coast(t)
    } else {
        crate::campaign::island::active(t) && t.policy.knobs.on("beach-watch")
    }
}

/// A transport close enough to put a party ashore here. Absence of a
/// manifest does not establish either passengers or an empty ship.
pub(super) fn near_ferry(t: &Turn, e: &Target) -> bool {
    e.enemy
        && e.object.hp != Some(0)
        && TRANSPORT.contains(&e.object.code)
        && !afar(e.center(), t.w.home, HOME)
        && e.object.occupants() != Some(0)
}

/// One ship on a confirmed inbound course or a pair near home.
pub(crate) fn incoming(t: &Turn) -> Option<(Cell, Option<Cell>)> {
    let home = t.w.home;
    // Off the island chain two vehicles crossing land do not establish
    // a naval incident, even when one has already reached water.
    let mut boats = t.intel.targets.iter().filter(|e| {
        near_ferry(t, e) && (water(t.map, e.center()) || crate::campaign::island::active(t))
    });
    let first = boats.next()?;
    let key = |p: Cell| (p.d(home), p);
    let mut lead = key(first.center());
    let mut second = None;
    for ship in boats {
        let next = key(ship.center());
        let tail = lead.max(next);
        lead = lead.min(next);
        second = Some(second.map_or(tail, |old| tail.min(old)));
    }
    if let Some((_, other)) = second {
        Some((lead.1, Some(other)))
    } else {
        crate::campaign::island::approach(t, first)?;
        Some((first.center(), None))
    }
}

/// Before a landing is close enough to sound the alarm, one trailing
/// member of a crossing can still cover the near end of the waterway.
/// Compare the first shot and the ship's passage in frames, not cells.
fn picket(
    t: &Turn,
    old: Option<(Actor, Cell, u32)>,
    ready: impl Fn(Actor, Object) -> bool,
) -> Option<(Actor, Cell, u32)> {
    use crate::{ballistics, campaign::island, strategic::point};
    use buro_search::SCALE;
    let home = t.w.home;
    if !t.policy.knobs.on("beach-watch")
        || !t.w.view["exploredTerrain"].is_array()
        || !t
            .w
            .units
            .iter()
            .any(|u| u.code == ROBOT && u.hp != Some(0) && afar(u.pos, home, HOME))
    {
        return None;
    }
    let fit = |id, u: Object| {
        u.code == ROBOT
            && u.hp.is_some_and(|h| h > 25)
            && u.raw["mission"] != "Attack"
            && u.raw["targetInRange"] != true
            && u.can("march")
            && ready(id, u)
    };
    let now = t.w.frame;
    let mut seen = false;
    let ferry = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && TRANSPORT.contains(&e.object.code))
        .inspect(|_| seen = true)
        .filter(|e| afar(e.center(), home, HOME) && e.object.occupants() != Some(0))
        .filter(|e| {
            island::ferry_course(t, e)
                .is_some_and(|next| island::closing_on(e.center(), next, home))
        })
        .min_by_key(|e| (e.center().d(home), e.center()));
    if !seen {
        // In fog only an already observed move (or arrival) continues. A
        // rejected order, changed actor or handoff leaves no replacement.
        let (id, at, since) = old?;
        let &u = t.ids.units.get(&id)?;
        return (now.checked_sub(since)? < ALERT
            && fit(id, u)
            && !afar(at, home, HOME)
            && (u.moving_to(at) || !afar(u.pos, at, 2) && u.destination().is_none()))
        .then_some((id, at, since));
    }
    let e = ferry?;
    let gate = super::bombard::stand(e.center(), home, HOME - 2);
    let at = super::landing::berth(t, gate, home);
    if afar(at, home, HOME)
        || !t.map.in_playfield(at)
        || t.map.obstruction(at)
        || !(water(t.map, at) || t.map.walk(at))
    {
        return None;
    }
    let line = point(e.center()).distance(point(home)) - HOME * SCALE;
    let pass = ballistics::approach_delay(point(e.center()).distance(point(at)), e.stats.speed);
    let (_, id) = t
        .ids
        .units
        .iter()
        .filter(|(id, u)| fit(**id, **u))
        .filter_map(|(&id, &u)| {
            let s = t.book.profile(u);
            let hit = s.hit(&e.stats);
            if hit.damage <= 0
                || ballistics::approach_delay((line - hit.range).max(0), e.stats.speed)
                    > ALERT as i32
            {
                return None;
            }
            let travel = ballistics::closing(point(u.pos).distance(point(at)), 0, 0, s.speed)?;
            let shot = ballistics::opening(u, &s, travel, hit.reload)?
                + ballistics::aim_delay(s.selected(&e.stats)?.inviso);
            (shot <= pass.min(ALERT as i32)).then_some((shot, id))
        })
        .min()?;
    let since = old.map_or(now, |(_, _, since)| since);
    (now.checked_sub(since)? < ALERT).then_some((id, at, since))
}

impl Beach {
    pub(super) fn screen(&mut self, t: &Turn, tasks: &Activity, out: &Plan) -> Screen {
        let mut guard = Screen::default();
        let prior_cover = std::mem::take(&mut self.cover);
        let local = !crate::campaign::island::active(t);
        if t.w.bases.is_empty()
            || local && (t.intel.targets.is_empty() && self.warning.is_none() || !coast(t))
        {
            self.warning = None;
            self.picket = None;
            return guard;
        }
        let now = t.w.frame;
        let contact = incoming(t).map(|(at, other)| (at, 1 + usize::from(other.is_some())));
        if self.warning.is_some_and(|(_, last)| {
            now < last || contact.is_none() && now.saturating_sub(last) >= 96
        }) {
            self.warning = None;
        }
        let boat = contact.filter(|_| {
            let (start, last) = self.warning.get_or_insert((now, now));
            *last = now;
            now.saturating_sub(*start) < ALERT
        });
        if shore_guard(t) {
            if boat.is_some() {
                self.cover = tasks.assessment.shore_cover(t);
            } else if contact.is_none()
                && self
                    .warning
                    .is_some_and(|(since, _)| now.saturating_sub(since) < ALERT)
                && !t
                    .intel
                    .targets
                    .iter()
                    .any(|e| e.enemy && TRANSPORT.contains(&e.object.code))
            {
                // A visible empty or departing ship is not a loss of sight.
                self.cover = prior_cover.in_fog(t);
            }
            guard.cover = self.cover;
        }
        let home = t.w.home;
        let prior = self.picket.take();
        if local {
            // A land battle beside a dock is not a landing. A visible
            // swimmer or the short existing ferry warning is required.
            if t.w.limit == 0
                || !(self
                    .warning
                    .is_some_and(|(since, _)| now.saturating_sub(since) < ALERT)
                    || t.intel.targets.iter().any(|e| {
                        e.enemy
                            && e.object.hp != Some(0)
                            && COMMANDOS.contains(&e.object.code)
                            && swimmers::soldier(e)
                            && !afar(e.center(), home, REACH)
                            && water(t.map, e.center())
                    }))
            {
                return guard;
            }
            guard.local_only = true;
        }
        let ready = |id, u: Object| {
            u.hp != Some(0)
                && !afar(u.pos, home, HOME)
                && (!local
                    || local_unit(t, u)
                        && (u.raw["targetInRange"] == true
                            || u.can("march")
                            || t.w.actions(u).any(|a| a["kind"] == "attack")
                            || t.w.rationed
                                && t.policy.knobs.on("direct-attack")
                                && u.can("attack_move_target")))
                && t.book.profile(u).armed_on_ground()
                && available(id, u, tasks, out)
        };
        if (local || t.policy.knobs.on("sea-landing")) && t.policy.knobs.on("robot-guard") {
            if let Some((p, count)) = boat {
                guard.boat = Some(p);
                // Do not release the second gun to scout when a second
                // ship arrives, or count a cripple ahead of a fit guard.
                let mut robots: Vec<_> = t
                    .ids
                    .units
                    .iter()
                    .filter(|(id, u)| u.code == ROBOT && ready(**id, **u))
                    .map(|(&id, u)| (u.hp.is_none_or(|h| h <= 25), u.pos.d(p), id))
                    .collect();
                robots.sort_unstable();
                guard.robots = robots
                    .into_iter()
                    .take(count)
                    .map(|(_, _, id)| id)
                    .collect();
            } else if !local && contact.is_none() {
                self.picket = picket(t, prior, ready);
                guard.picket = self.picket.map(|(id, p, _)| (id, p));
            }
        }
        if !t.policy.knobs.on("sea-commandos") || !t.policy.knobs.on("beach-watch") {
            return guard;
        }
        // After unloading, the actual intruders matter even if both ships leave.
        let landed = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && e.object.hp != Some(0) && swimmers::soldier(e))
            .filter(|e| e.danger > 0 || e.stats.engineer || COMMANDOS.contains(&e.object.code))
            .map(|e| e.center())
            .filter(|&p| !afar(p, home, REACH))
            .min_by_key(|&p| (home.d(p), p));
        let immediate = landed.or(boat.map(|(p, _)| p));
        let staging =
            if !local && immediate.is_none() && t.intel.targets.len() >= super::landing::CROWD {
                tasks.assessment.landing_reserve(t)
            } else {
                0
            };
        if let Some(p) = immediate.or_else(|| (staging > 0).then_some(home)) {
            let mut men: Vec<_> = t
                .ids
                .units
                .iter()
                .filter(|(id, u)| {
                    COMMANDOS.contains(&u.code) && ready(**id, **u) && !water(t.map, u.pos)
                })
                .map(|(&id, u)| (u.pos.d(p), id))
                .collect();
            men.sort_unstable();
            guard.men = men
                .into_iter()
                .take(if staging > 0 {
                    staging.min(swimmers::GUARD)
                } else {
                    swimmers::GUARD
                })
                .map(|(_, id)| id)
                .collect();
            if !guard.men.is_empty() {
                guard.post = Some(post(t, p));
            }
        }
        guard
    }

    pub(super) fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("beach-watch") || !crate::campaign::island::active(t) {
            return;
        }
        if crate::campaign::island::doctrine(t) == crate::campaign::island::Doctrine::Yuri {
            watch_dock(t, tasks, out);
        }
        let seen = visitor(t);
        if !self.visited && seen.is_some() {
            self.door = seen;
        }
        self.visited = seen.is_some();
        let Some(door) = self.door else { return };
        let to = post(t, door);
        let foes: Vec<Cell> = (t.intel.targets.iter())
            .filter(|e| e.enemy && !e.stats.naval && !e.stats.building)
            .filter(|e| e.stats.primary.base > 0)
            .map(|e| e.center())
            .collect();
        let men: Vec<(_, Object<'a>)> = (t.ids.units.iter())
            .filter(|(id, u)| MEN.contains(&u.code) && available(**id, **u, tasks, out))
            .map(|(&id, &u)| (id, u))
            .collect();
        for (id, u) in men {
            // Whoever sees an enemy digs in and fires, and that is not our job.
            if foes.iter().any(|&f| !afar(f, u.pos, SIGHT)) || !t.map.land_reachable(u.pos) {
                continue;
            }
            tasks.occupied.insert(id);
            if afar(u.pos, to, 3) {
                tasks.events.push("beach_watch");
                out.push((206, Intent::Route(u, to, false)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::Policy;

    /// Where the man at `at` is sent after an enemy of this kind was seen at
    /// `first` and then stood at `then`.
    fn sent(
        at: i32,
        first: Option<(&str, i32)>,
        then: Option<(&str, i32)>,
        on: bool,
    ) -> Option<Cell> {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=GGI\n2=E2\n[VehicleTypes]\n1=TTNK\n2=SAPC\n[BuildingTypes]\n\
             1=GACNST\n[GGI]\nStrength=100\nSpeed=3\n[E2]\nStrength=125\nPrimary=Gun\n\
             [TTNK]\nStrength=300\nSpeed=6\nPrimary=Gun\n\
             [SAPC]\nStrength=300\nSpeed=6\nNaval=yes\nPassengers=12\n\
             [Gun]\nDamage=100\nROF=60\nRange=4\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,\
             100%,100%,100%,100%,100%,100%,100%\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n",
        );
        let mut beach = Beach::default();
        let mut found = None;
        for (tick, foe) in [first, then].into_iter().enumerate() {
            let foes: Vec<_> = (foe.iter())
                .map(|(code, x)| {
                    let class = if *code == "E2" { "infantry" } else { "vehicle" };
                    serde_json::json!({"id":"e","type":code,"category":class,"x":x,"y":5,
                        "health":100})
                })
                .collect();
            let v = serde_json::json!({"tick":600 + tick,"frame":9_600 + 16 * tick,"rally":[30,5],
                "units":[{"id":"m","type":"GGI","category":"infantry","x":at,"y":5,"health":100,
                    "capabilities":["march"]}],
                "actions":[],"neutralBuildings":[],"production":[],"terrain":[],"enemies":foes,
                "exploredTerrain":(0..12).map(|y| serde_json::json!({"x":0,"y":y,
                    "cells":format!("{}{}", "0".repeat(60), "2".repeat(10))})).collect::<Vec<_>>(),
                "buildings":[{"id":"h","type":"GACNST","category":"building","x":30,"y":5,
                    "health":100}]});
            let w = crate::world::World::read(&v).unwrap();
            let mut map = crate::geography::Geography::default();
            map.update(&w);
            let ids = crate::tracking::Registry::default().advance(&w, &book);
            let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
            intel.directive.opening = crate::campaign::Opening::Island;
            let switches: &[&str] = if on {
                &[]
            } else {
                &["--ablate", "beach-watch"]
            };
            let policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
                .unwrap()
                .policy;
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &map,
                book: &book,
                policy: Policy {
                    sealed: true,
                    ..policy
                },
            };
            let mut out = vec![];
            beach.plan(&t, &mut Activity::default(), &mut out);
            found = out.iter().find_map(|(_, o)| match o {
                Intent::Route(_, to, _) => Some(*to),
                _ => None,
            });
        }
        found
    }

    #[test]
    fn they_wait_in_front_of_the_house_that_the_boat_came_to() {
        let to = sent(50, Some(("TTNK", 20)), None, true).unwrap();
        assert!((26..30).contains(&to.0), "{to:?}");
        assert!(sent(50, Some(("SAPC", 20)), None, true).is_some());
        assert_eq!(
            sent(28, Some(("TTNK", 20)), None, true),
            None,
            "he is there"
        );
        assert_eq!(sent(50, Some(("TTNK", 20)), None, false), None);
    }

    #[test]
    fn nobody_is_posted_without_a_landing() {
        assert_eq!(sent(50, None, None, true), None);
        assert_eq!(sent(50, Some(("TTNK", 5)), None, true), None, "far away");
        let foot = sent(50, Some(("E2", 20)), None, true);
        assert_eq!(foot, None, "a pillbox deals with those");
    }

    #[test]
    fn whoever_sees_the_enemy_is_left_to_fight() {
        assert_eq!(sent(38, Some(("TTNK", 20)), Some(("TTNK", 26)), true), None);
        // The tank drives on, but the door stays where the boat came to.
        let to = sent(55, Some(("TTNK", 20)), Some(("TTNK", 36)), true).unwrap();
        assert!(to.0 < 30, "{to:?}");
    }

    #[test]
    fn a_swimmer_is_engaged_only_by_a_free_guard_at_a_live_dock() {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=VIRUS\n2=GHOST\n[VIRUS]\nStrength=100\nSpeed=4\nPrimary=Gun\n[GHOST]\nStrength=125\nSpeed=5\n[Gun]\nDamage=125\nRange=10\nROF=100\n[BuildingTypes]\n1=YAYARD\n[YAYARD]\nNaval=yes\nStrength=1500",
        );
        let mut v = serde_json::json!({"tick":310,"frame":4960,"maxOrdersPerStep":3,"rally":[20,8],
            "units":[{"id":"guard","type":"VIRUS","category":"infantry","x":14,"y":8}],
            "buildings":[{"id":"dock","type":"YAYARD","category":"building","x":16,"y":8}],
            "enemies":[{"id":"swimmer","type":"GHOST","category":"infantry","x":21,"y":8}],
            "production":[],"terrain":[],"exploredTerrain":[],"neutralBuildings":[],
            "actions":[{"id":"fire","kind":"attack","unit":"guard","target":"swimmer"}]});
        let guard = |v: &serde_json::Value, assigned: bool| {
            let w = crate::world::World::read(v).unwrap();
            let mut g = crate::geography::Geography::default();
            g.update(&w);
            let ids = crate::tracking::Registry::default().advance(&w, &book);
            let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
            intel.directive.country = crate::campaign::Country::Yuri;
            intel.directive.opening = crate::campaign::Opening::Island;
            let policy = Policy {
                mode: crate::options::MatchMode::NavalWar,
                ..Policy::default()
            };
            let t = Turn {
                w: &w,
                ids: &ids,
                map: &g,
                book: &book,
                intel: &intel,
                policy,
            };
            let mut a = Activity::default();
            if assigned {
                a.occupied.insert(ids.id(w.units[0]));
            }
            let mut out = vec![];
            Beach::default().plan(&t, &mut a, &mut out);
            crate::execute::resolve(&w, out)
        };
        assert_eq!(guard(&v, false), ["fire"]);
        assert!(guard(&v, true).is_empty());
        v["units"][0]["target"] = "swimmer".into();
        assert!(guard(&v, false).is_empty());
        v["units"][0]["target"] = serde_json::Value::Null;
        v["actions"][0]["id"] = "again".into();
        assert_eq!(guard(&v, false), ["again"]);
        let mut blocked = v.clone();
        blocked["enemies"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!(
                {"id":"near","type":"GHOST","category":"infantry","x":17,"y":8}
            ));
        assert_eq!(
            guard(&blocked, false),
            ["again"],
            "the closer swimmer has no attack offer"
        );
        blocked["actions"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!(
                {"id":"near-fire","kind":"attack","unit":"guard","target":"near"}
            ));
        assert_eq!(guard(&blocked, false), ["near-fire"]);
        // A second swimmer can bypass the yard on the far side of the base.
        v["units"].as_array_mut().unwrap().push(serde_json::json!(
            {"id":"rear","type":"VIRUS","category":"infantry","x":33,"y":8}
        ));
        v["enemies"].as_array_mut().unwrap().push(serde_json::json!(
            {"id":"second","type":"GHOST","category":"infantry","x":40,"y":8}
        ));
        v["actions"].as_array_mut().unwrap().push(serde_json::json!(
            {"id":"cover","kind":"attack","unit":"rear","target":"second"}
        ));
        let both = guard(&v, false);
        assert_eq!(both.len(), 2);
        assert!(both.iter().any(|id| id == "cover") && both.iter().any(|id| id == "again"));
        assert_eq!(guard(&v, true), ["cover"]);
        v["buildings"] = serde_json::json!([]);
        assert!(guard(&v, false).is_empty());
    }
}
