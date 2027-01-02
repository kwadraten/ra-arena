//! Forward production is verified at the door. Order capabilities, producer
//! selection and unit delivery belong to different decision frames.
use crate::{
    combat::{Activity, Turn},
    economy::SCOUT,
    execute::{Intent, Plan},
    options::Entry,
    rules::{Book, Kind, Role},
    strategic::{Target, point},
    world::*,
};
use buro_search::SCALE;
use buro_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Requests {
    pub escort: bool,
    pub engineer: bool,
    pub carrier: Option<&'static str>,
    pub staging: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct Site {
    at: Cell,
    code: String,
    owner: String,
}
impl Site {
    fn new(u: Object) -> Self {
        Self {
            at: u.pos,
            code: u.code.to_owned(),
            owner: text(u.raw, "owner").to_owned(),
        }
    }
    fn matches(&self, u: Object) -> bool {
        self.at == u.pos && self.code == u.code
    }
    fn held(&self, t: &Turn) -> bool {
        t.w.bases.iter().any(|&b| self.matches(b))
    }
}
struct Attempt {
    target: Site,
    actor: Actor,
    at: u32,
    progress: u32,
    best: i32,
}
impl Attempt {
    fn ongoing(&self, t: &Turn) -> bool {
        let now = t.w.frame;
        now.saturating_sub(self.at) < 192
            || t.policy.knobs.on("relay-pace") && now.saturating_sub(self.progress) < 96
    }
}
struct Post {
    site: Site,
    since: u32,
    primary: Option<u32>,
    requested: usize,
    delivered: usize,
    last_delivery: u32,
    blocked: u32,
}
struct Courier {
    // current engineer track and final objective
    actor: Actor,
    target: Cell,
    start: u32,
    last_order: Option<u32>,
    waypoint: Option<Cell>,
    shield: Option<Actor>,
    arrived: Option<u32>,
    last_progress: u32,
    best: i32,
}
impl Courier {
    fn needs_step(&self, now: u32, pos: Cell, pace: bool) -> bool {
        let Some(sent) = self.last_order else {
            return true;
        };
        let age = now.saturating_sub(sent);
        let Some(next) = self.waypoint.filter(|_| pace) else {
            return age >= 80;
        };
        // Separate arrival at a short routed leg from a stalled journey.
        if next == pos {
            return next != self.target;
        }
        age >= 80
            && (self.last_progress <= sent
                || now.saturating_sub(self.last_progress) >= 64
                || age >= 240)
    }
}
#[derive(Default)]
pub struct Relay {
    initial: Option<Cell>,
    previous: BTreeSet<Cell>,
    watched: BTreeMap<Cell, (String, u32)>,
    post: Option<Post>,
    active: Option<Courier>,
    ride: Option<ride::Ride>,
    attempts: Vec<Attempt>,
    blocked: BTreeMap<Cell, u32>,
    next: u32,
    restore: Option<(Cell, u32)>,
    issued: BTreeMap<Actor, Site>,
    primary: Option<Cell>,
    bookings: usize,
}
mod course;
pub(crate) use course::{Approach, Course};
pub(crate) mod ride;
mod travel;

fn cover<'a>(t: &Turn<'_, 'a>, a: &mut Activity, p: Cell, out: &mut Plan<'a>) -> bool {
    let w = t.w;
    if !t.policy.knobs.on("escort")
        || t.policy.entry == Entry::Direct
        || w.frame > 3600
        || defended(t, p)
        || t.intel
            .targets
            .iter()
            .any(|e| e.enemy && (e.stats.spy || e.stats.engineer) && e.center().d(w.home) < 256)
    {
        return false;
    }
    let mut used = BTreeSet::new();
    let mut count = 0;
    for (&id, &u) in &t.ids.units {
        if count >= 2
            || a.occupied.contains(&id)
            || !SCOUT.contains(&u.code)
            || !u.can("march")
            || t.intel.knowledge.avoid(u.pos, p)
        {
            continue;
        }
        count += 1;
        a.occupied.insert(id);
        if w.frame % 48 >= 16 {
            continue;
        }
        let target = w
            .actions(u)
            .filter(|v| v["kind"] == "attack")
            .filter_map(|v| Some((v, t.intel.by_id(text(v, "target"))?)))
            .filter(|(_, e)| {
                e.enemy
                    && e.object.category == "infantry"
                    && e.center().d(p) < 144
                    && !used.contains(e.object.id)
            })
            .min_by_key(|(_, e)| u.pos.d(e.center()));
        if let Some((order, e)) = target {
            used.insert(e.object.id);
            out.push((200, Intent::Offered(order)));
            a.events.push("relay_screen_target");
        } else if u.pos.d(p) > 9
            && let Some(cmd) = command(t, u, p)
        {
            out.push((176, cmd));
            a.events.push("relay_escort");
        }
    }
    count < 2 && w.frame < 1744
}
fn offered_engineer(t: &Turn) -> bool {
    t.book.codes_of_role(Role::Engineer).iter().any(|code| {
        t.w.offers
            .iter()
            .any(|a| a["kind"] == "produce" && a["type"] == code.as_str())
    })
}
fn soldier(t: &Turn, u: Object) -> bool {
    t.book.has_role(u.code, Role::Engineer) && t.book.profile(u).engineer
}

fn defended(t: &Turn, at: Cell) -> bool {
    let sample = t.book.get("ENGINEER", "infantry", 0, None);
    t.intel.targets.iter().any(|e| {
        if !e.enemy || !e.stats.building {
            return false;
        }
        let h = e.stats.hit(&sample);
        h.damage > 0 && h.range > 0 && at.d(e.center()) <= (h.range / SCALE + 3).clamp(3, 22).pow(2)
    }) || t.intel.knowledge.hazards.iter().any(|h| h.contains(at))
}
fn asset(t: &Turn, o: Target) -> bool {
    o.enemy
        && (o.stats.building || crate::strategic::building(o.object))
        && (o.stats.capturable
            || t.w.view["actions"].as_array().is_some_and(|a| {
                a.iter()
                    .any(|x| x["kind"] == "capture" && x["target"] == o.object.id)
            }))
}
// An early arrival can precede the first production building. Give the
// observed owner a short construction window only when waiting is safe.
fn near_opening(t: &Turn, u: Object, e: Target) -> bool {
    if t.book.kind(e.object.code) != Kind::ConYard
        || u.hp.unwrap_or(0) < 80
        || t.w.frame > 1800
        || e.center().d(u.pos) <= 4
        || t.w.cash.unwrap_or(0) < 250
    {
        return false;
    }
    let owner = text(e.object.raw, "owner");
    let foot = t.book.profile(u);
    if t.intel.targets.iter().any(|g| {
        if !g.enemy {
            return false;
        }
        let h = g.stats.hit(&foot);
        h.damage > 0
            && point(g.center()).distance(point(u.pos)) <= h.range + g.stats.speed * 64 + SCALE
            || text(g.object.raw, "owner") == owner
                && matches!(t.book.kind(g.object.code), Kind::Barracks | Kind::Factory)
    }) {
        return false;
    }
    let barracks = match e.object.code {
        "GACNST" => "GAPILE",
        "NACNST" => "NAHAND",
        "YACNST" => "YABRCK",
        _ => return false,
    };
    let s = t.book.get(barracks, "building", 0, None);
    let period = crate::production::period_for(t.book, s, 1, (1, 0));
    if period == 0 {
        return false;
    }
    t.intel.knowledge.contacts.iter().any(|g| {
        g.owner == owner
            && t.book.kind(&g.code) == Kind::Power
            && g.cell.d(e.center()) < 256
            && t.w.frame.saturating_sub(g.seen) <= 64
            && t.w.frame.saturating_sub(g.first) <= period * 54 + t.book.builds as u32 + 176
    })
}
fn value(b: &Book, code: &str) -> i32 {
    match b.kind(code) {
        Kind::ConYard => 10000,
        Kind::Factory => 7300,
        Kind::Refinery => 6500,
        Kind::Power => 5700,
        Kind::Barracks => 5200,
        Kind::Lab => 4800,
        Kind::Radar => 3900,
        Kind::Oil => 3300,
        _ => 1600,
    }
}

fn command<'a>(t: &Turn<'_, 'a>, u: Object<'a>, target: Cell) -> Option<Intent<'a>> {
    if !t.map.atlas.inside(target) || t.intel.knowledge.avoid(u.pos, target) {
        return None;
    }
    if u.can("march") && t.w.view["exploredTerrain"].is_array() {
        return Some(Intent::Route(u, target, false));
    }
    t.w.actions(u)
        .filter(|a| a["kind"] == "move")
        .filter_map(|a| Some((Cell::at(a)?, a)))
        .filter(|(p, _)| p.d(target) < u.pos.d(target))
        .min_by_key(|(p, _)| p.d(target))
        .map(|(_, a)| Intent::Offered(a))
}

impl Relay {
    pub(crate) fn guide(&mut self, t: &Turn, lanes: &crate::navigation::corridors::Network) {
        if let Some(ride) = self.ride.as_mut() {
            ride.guide(t, ride.goal, lanes, &[]);
        }
    }
    pub fn unstarted(&self) -> bool {
        self.bookings == 0 && self.active.is_none() && self.ride.is_none() && self.post.is_none()
    }

    fn observe(&mut self, t: &Turn, a: &mut Activity, deliveries: &[Actor]) {
        let w = t.w;
        self.issued.clear();
        self.primary = None;
        self.blocked.retain(|_, until| w.frame < *until);
        self.watched
            .retain(|_, r| w.frame.saturating_sub(r.1) < 640);
        for e in &t.intel.targets {
            if e.enemy && t.book.kind(e.object.code) == Kind::Barracks {
                self.watched
                    .insert(e.center(), (e.object.code.to_owned(), w.frame));
            }
        }
        self.attempts.retain_mut(|q| {
            if q.target.held(t) {
                a.verified += 1;
                a.events
                    .push(if t.book.kind(&q.target.code) == Kind::Barracks {
                        "relay_barracks_owned"
                    } else {
                        "relay_capture_observed"
                    });
                return false;
            }
            if let Some(u) = t.ids.get(q.actor) {
                let d = u.pos.d(q.target.at);
                if d < q.best {
                    q.best = d;
                    q.progress = w.frame
                }
            }
            let changed = t.intel.targets.iter().any(|e| {
                e.center() == q.target.at && e.stats.building && Site::new(e.object) != q.target
            });
            if changed
                || w.frame.saturating_sub(q.at) > 1600
                || w.frame.saturating_sub(q.progress) > 208
                || t.ids.get(q.actor).is_none() && w.frame.saturating_sub(q.at) > 64
            {
                a.interrupted += 1;
                a.events.push("relay_capture_unconfirmed");
                return false;
            }
            // A submitted capture can outlive the barracks which delivered
            // the engineer. Prevent march, ordinary capture and friendly fire
            // from changing the objective until it stalls or changes owner.
            if !defended(t, q.target.at) || q.best <= 9 {
                a.assault_sites.insert(q.target.at);
                if self.active.as_ref().is_none_or(|c| c.actor != q.actor) && q.ongoing(t) {
                    a.occupied.insert(q.actor);
                }
            }
            true
        });
        let home = *self.initial.get_or_insert(w.home);
        let mut owned = BTreeSet::new();
        for &b in &w.bases {
            if t.book.kind(b.code) != Kind::Barracks {
                continue;
            }
            owned.insert(b.pos);
            if self.previous.contains(&b.pos)
                || b.pos.d(home) < 81
                || self.watched.get(&b.pos).is_none_or(|(k, _)| k != b.code)
            {
                continue;
            }
            if self.post.is_none() {
                self.post = Some(Post {
                    site: Site::new(b),
                    since: w.frame,
                    primary: None,
                    requested: 0,
                    delivered: 0,
                    last_delivery: w.frame,
                    blocked: 0,
                });
                self.active = None;
                self.restore = None;
                a.events.push("relay_post_open");
            }
        }
        self.previous = owned;
        if let Some(post) = &mut self.post {
            for &id in deliveries {
                let Some(u) = t.ids.get(id) else {
                    continue;
                };
                if !soldier(t, u) {
                    continue;
                }
                if u.pos.d(post.site.at) <= 49 {
                    post.delivered += 1;
                    post.last_delivery = w.frame;
                    a.events.push("relay_local_delivery");
                    a.verified += 1;
                } else {
                    a.events.push("relay_remote_delivery");
                }
            }
            let now = w.frame;
            let lost = !post.site.held(t);
            let threat = defended(t, post.site.at);
            post.blocked = if threat { post.blocked + 1 } else { 0 };
            let exhausted = post.requested >= 4 && now.saturating_sub(post.last_delivery) > 384;
            let empty = !t
                .intel
                .targets
                .iter()
                .any(|&e| asset(t, e) && e.center().d(post.site.at) <= 400);
            if lost
                || post.blocked >= 4
                || exhausted
                || now.saturating_sub(post.since) > 2400
                || now.saturating_sub(post.last_delivery) > 880
                || empty && now.saturating_sub(post.since) > 144
            {
                if lost {
                    a.interrupted += 1;
                }
                a.events.push(if lost {
                    "relay_post_lost"
                } else {
                    "relay_return_home"
                });
                if let Some(b) = w
                    .bases
                    .iter()
                    .filter(|b| t.book.kind(b.code) == Kind::Barracks && b.pos != post.site.at)
                    .min_by_key(|b| b.pos.d(home))
                {
                    self.restore = Some((b.pos, now.saturating_add(224)));
                }
                self.post = None;
                self.next = now.saturating_add(480);
            }
        }
    }

    fn select<'a>(
        &self,
        t: &Turn<'_, 'a>,
        u: Object<'a>,
        first: bool,
        a: &Activity,
    ) -> Option<Target<'a>> {
        let id = t.ids.id(u);
        t.intel
            .targets
            .iter()
            .filter(|&&e| {
                asset(t, e)
                    && (!a.assault_sites.contains(&e.center())
                        || self
                            .attempts
                            .iter()
                            .any(|q| q.actor == id && q.target == Site::new(e.object)))
                    && !self.blocked.contains_key(&e.center())
                    && !self
                        .attempts
                        .iter()
                        .any(|q| q.actor != t.ids.id(u) && q.target.matches(e.object))
            })
            .filter_map(|&e| {
                let p = e.center();
                let kind = t.book.kind(e.object.code);
                if first && !matches!(kind, Kind::Barracks | Kind::ConYard) {
                    return None;
                }
                // Compare the actual walk to the wall, including approaches
                // from the far side of a large foundation.
                let d = crate::ballistics::edge(p, e.stats.footprint, u.pos)
                    .d(u.pos)
                    .isqrt();
                if !first && d > 19 || d > 64 || defended(t, p) && d > 3 {
                    return None;
                }
                let guards = t
                    .intel
                    .targets
                    .iter()
                    .filter(|g| {
                        g.enemy
                            && !g.stats.building
                            && g.center().d(p) < 36
                            && g.stats.hit(&t.book.profile(u)).damage > 0
                    })
                    .take(6)
                    .count() as i32;
                let mut score = value(t.book, e.object.code) - d * 135 - guards * 1050;
                if self.attempts.iter().any(|q| {
                    q.actor == id
                        && q.target == Site::new(e.object)
                        && t.w.frame.saturating_sub(q.progress) < 160
                }) {
                    score += 14000;
                }
                if first && kind == Kind::Barracks {
                    // A forward producer is worth about four extra cells
                    // over a yard, not a detour across the enemy base.
                    score += 5400;
                }
                if d < 4 {
                    score += 2300;
                }
                (score > 0).then_some((score, e))
            })
            .max_by_key(|(s, e)| (*s, std::cmp::Reverse(e.center())))
            .map(|v| v.1)
    }

    fn send<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        u: Object<'a>,
        target: Target<'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
    ) -> bool {
        let id = t.ids.id(u);
        let place = Site::new(target.object);
        if let Some(old) = self
            .attempts
            .iter()
            .find(|q| q.actor == id && q.target == place)
            && old.ongoing(t)
        {
            a.occupied.insert(id);
            a.events.push("relay_capture_continued");
            a.assault_sites.insert(place.at);
            return true;
        }
        let cmd = if let Some(order) =
            t.w.actions(u)
                .find(|v| v["kind"] == "capture" && v["target"] == target.object.id)
        {
            self.issued.insert(id, place.clone());
            a.events.push("relay_capture_candidate");
            Intent::Offered(order)
        } else if let Some(cmd) = command(t, u, place.at) {
            cmd
        } else {
            return false;
        };
        a.occupied.insert(id);
        a.assault_sites.insert(place.at);
        out.push((246, cmd));
        true
    }

    fn forward<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) -> Requests {
        let Some(post) = &self.post else {
            return Requests::default();
        };
        let now = t.w.frame;
        let at = post.site.at;
        if a.retiring.contains(&at) {
            return Requests {
                staging: true,
                ..Default::default()
            };
        }
        a.forward = Some(at);
        let room = post.requested < 4;
        let mut demand = 0;
        for &e in &t.intel.targets {
            if asset(t, e) && e.center().d(at) <= 361 && !defended(t, e.center()) {
                demand += 1;
            }
        }
        let ready = now.saturating_sub(post.since) < 1760
            && room
            && post.blocked == 0
            && t.w
                .bases
                .iter()
                .any(|b| b.pos == at && b.hp.is_none_or(|hp| hp >= 30));
        if ready
            && demand > 0
            && post.primary.is_none_or(|f| now.saturating_sub(f) > 96)
            && let Some(&b) =
                t.w.bases
                    .iter()
                    .find(|b| b.pos == at && b.can("primary_factory"))
        {
            self.primary = Some(at);
            out.push((251, Intent::Stance(b, "primary_factory")));
        }
        // Reserve local engineers for objectives in the immediate vicinity.
        // A repair or a different high-priority task may already own an actor.
        let mut present = 0;
        for (&id, &u) in &t.ids.units {
            if !soldier(t, u) || a.occupied.contains(&id) || u.pos.d(at) > 256 {
                continue;
            }
            present += 1;
            if let Some(e) = self.select(t, u, false, a) {
                self.send(t, u, e, a, out);
            }
        }
        let affordable =
            t.w.cash
                .is_some_and(|cash| cash >= 500 || demand > 0 && cash >= 200);
        Requests {
            engineer: ready && demand > present && present < 2 && affordable && offered_engineer(t),
            staging: true,
            escort: false,
            carrier: None,
        }
    }

    fn recruit<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        goal: Cell,
        preferred: Actor,
    ) -> bool {
        if self.active.is_some() {
            return true;
        }
        let w = t.w;
        let candidate = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| {
                !a.occupied.contains(id)
                    && soldier(t, **u)
                    && !a.deploying.blocks(u.pos, 25)
                    && u.hp.unwrap_or(100) >= 30
                    && u.pos.d(goal) <= 64 * 64
            })
            .min_by_key(|(id, u)| (**id != preferred, u.pos.d(goal)));
        if let Some((&id, &u)) = candidate {
            a.events.push("relay_runner");
            a.opportunities += 1;
            self.active = Some(Courier {
                actor: id,
                target: goal,
                start: w.frame,
                last_order: None,
                waypoint: None,
                shield: None,
                arrived: None,
                last_progress: w.frame,
                best: u.pos.d(goal),
            });
            return true;
        }
        false
    }

    fn run<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        let Some(mut c) = self.active.take() else {
            return;
        };
        let now = t.w.frame;
        let Some(u) = t.ids.get(c.actor) else {
            self.next = now.saturating_add(288);
            a.interrupted += 1;
            a.events.push("relay_runner_lost");
            return;
        };
        let d = u.pos.d(c.target);
        if d < c.best {
            c.last_progress = now;
            c.best = d;
        }
        if a.occupied.contains(&c.actor)
            || now.saturating_sub(c.start) > 1792
            || now.saturating_sub(c.last_progress) > 272
            || defended(t, c.target)
                && d > 9
                && t.policy.knobs.get(crate::params::P::RelayEngineerRush) == 0
        {
            self.blocked.insert(c.target, now.saturating_add(384));
            self.next = now.saturating_add(384);
            a.interrupted += 1;
            a.events.push("relay_abort");
            return;
        }
        if let Some(e) = self.select(t, u, true, a)
            && (t.book.kind(e.object.code) == Kind::Barracks || !near_opening(t, u, e))
        {
            if c.target != e.center() {
                c.target = e.center();
                c.last_progress = now;
                c.best = c.target.d(u.pos);
            }
            if !self.send(t, u, e, a, out) {
                return;
            }
        } else if d <= 36
            && let Some(e) = self.select(t, u, false, a)
        {
            let elapsed = now.saturating_sub(*c.arrived.get_or_insert(now));
            if elapsed < 112 && near_opening(t, u, e) {
                a.events.push("relay_watch_door");
                a.assault_sites.insert(e.center());
            } else {
                // A step towards the door or a proposal that lost arbitration
                // must keep its courier. Release only on the exact receipt.
                self.send(t, u, e, a, out);
            }
        } else if c.needs_step(now, u.pos, t.policy.knobs.on("relay-pace")) {
            if let Some(cmd) = command(t, u, c.target) {
                out.push((203, cmd));
                a.events.push("relay_approach");
            } else {
                return;
            }
        }
        a.occupied.insert(c.actor);
        self.active = Some(c);
    }

    fn stage_camp(t: &Turn, goal: Cell, home: Cell, cells: i32) -> Option<Cell> {
        let dx = home.0 - goal.0;
        let dy = home.1 - goal.1;
        let span = dx.abs().max(dy.abs()).max(1);
        for dist in [cells, cells - 8, cells + 8, cells - 16] {
            if dist <= 4 {
                continue;
            }
            let p = Cell(goal.0 + dx * dist / span, goal.1 + dy * dist / span);
            if t.map.atlas.inside(p)
                && (!t.map.has_terrain() || t.map.walk(p))
                && !t.intel.knowledge.avoid(home, p)
                && t.w.bases.iter().all(|b| b.pos.d(p) > 16)
            {
                return Some(p);
            }
        }
        None
    }
    pub fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        production: &crate::production::Production,
        nav: &mut crate::navigation::Navigation,
        out: &mut Plan<'a>,
    ) -> Requests {
        let w = t.w;
        let mode = t.policy.entry;
        if mode == Entry::Direct || !t.policy.knobs.on("specials") {
            return Requests::default();
        }
        self.observe(t, a, &production.deliveries);
        for (id, at) in std::mem::take(&mut a.raid_entries) {
            if let Some(u) = t.ids.get(id).filter(|&u| soldier(t, u))
                && let Some(&site) = t
                    .intel
                    .targets
                    .iter()
                    .find(|&&e| e.center() == at && asset(t, e))
            {
                self.send(t, u, site, a, out);
            }
        }
        if self.post.is_some() {
            return self.forward(t, a, out);
        }
        if let Some((at, until)) = self.restore {
            if w.frame >= until {
                self.restore = None;
            } else if let Some(&o) = w
                .bases
                .iter()
                .find(|b| b.pos == at && b.can("primary_factory"))
            {
                self.primary = Some(at);
                out.push((244, Intent::Stance(o, "primary_factory")));
            }
        }
        let live = t
            .intel
            .targets
            .iter()
            .filter(|&&e| {
                e.enemy
                    && matches!(
                        t.book.kind(e.object.code),
                        Kind::ConYard | Kind::Factory | Kind::Barracks
                    )
                    && e.center().d(w.home) >= 81
                    && asset(t, e)
                    && !self.blocked.contains_key(&e.center())
            })
            .min_by_key(|e| {
                (
                    w.home.d(e.center()),
                    t.book.kind(e.object.code) != Kind::ConYard,
                )
            })
            .map(|e| e.center());
        let home = self.initial.unwrap_or(w.home);
        let objective = live
            .or(t.map.atlas.opposite)
            .or(t.intel.knowledge.stale_goal);
        let stage_cells = t
            .policy
            .knobs
            .get(crate::params::P::RelayStageCells)
            .max(10);
        let activate = t
            .policy
            .knobs
            .get(crate::params::P::RelayStageActivateCells)
            .max(10);
        let friendly_near = objective.is_some_and(|p| {
            t.ids
                .units
                .values()
                .filter(|&&u| {
                    let s = t.book.profile(u);
                    crate::operations::is_ours(t, u)
                        && !s.spy
                        && !s.engineer
                        && !ride::carrier(t, u.code)
                        && (s.primary.base > 0 || crate::strategic::threat(s) > 0)
                        && u.pos.d(p) <= activate * activate
                })
                .take(2)
                .count()
                >= 2
        });
        let waiting = mode == Entry::Ride
            && self.active.is_none()
            && self.ride.as_ref().is_none_or(|ride| !ride.unloading())
            && self.post.is_none()
            && t.policy.knobs.get(crate::params::P::RelayRideWithAssault) != 0
            && !t.intel.directive.operation.engaged
            && !friendly_near;
        if waiting {
            let has_engineer = w.units.iter().any(|&u| soldier(t, u));
            let has_carrier = w.units.iter().any(|&u| ride::carrier(t, u.code));
            let req = Requests {
                engineer: !has_engineer,
                carrier: if !has_carrier { ride::order(t) } else { None },
                ..Default::default()
            };
            if self.ride.is_none()
                && self.active.is_none()
                && let Some(target) = objective
                && let Some(camp) = Self::stage_camp(t, target, home, stage_cells)
            {
                let eng = t
                    .ids
                    .units
                    .iter()
                    .filter(|(id, u)| soldier(t, **u) && !a.occupied.contains(id))
                    .min_by_key(|(_, u)| u.pos.d(home))
                    .map(|(&id, &u)| (id, u));
                let car = t
                    .ids
                    .units
                    .iter()
                    .filter(|(id, u)| {
                        ride::carrier(t, u.code) && ride::car(t, **u) && !a.occupied.contains(id)
                    })
                    .min_by_key(|(_, u)| u.pos.d(home))
                    .map(|(&id, &u)| (id, u));
                if let (Some((eid, eu)), Some((cid, _))) = (eng, car) {
                    self.ride = Some(ride::Ride::new(t, cid, eid, eu.code, camp, home));
                    self.bookings += 1;
                    a.events.push("relay_stage_claim");
                }
            }
            if let Some(mut r) = self.ride.take() {
                a.forward = Some(r.goal);
                match r.advance(t, a, out, objective, true) {
                    ride::Status::Working => self.ride = Some(r),
                    ride::Status::Passenger(id) => {
                        self.active = Some(Courier {
                            actor: id,
                            target: objective.unwrap_or(r.goal),
                            start: w.frame,
                            last_order: None,
                            waypoint: None,
                            shield: r.screen(t),
                            arrived: None,
                            last_progress: w.frame,
                            best: i32::MAX,
                        });
                    }
                    ride::Status::Failed => {
                        a.events.push("relay_stage_failed");
                    }
                }
            } else {
                for (&id, &u) in &t.ids.units {
                    if (soldier(t, u) || ride::carrier(t, u.code)) && u.pos.d(home) <= 49 * 49 {
                        a.occupied.insert(id);
                    }
                }
            }
            return req;
        }
        let forced = matches!(mode, Entry::Relay | Entry::Ride);
        if mode == Entry::Ride
            && self.ride.is_none()
            && self.active.is_none()
            && w.frame < 5350
            && self.bookings == 0
            && objective.is_some()
            && !w
                .units
                .iter()
                .any(|&u| soldier(t, u) && u.pos.d(home) < 196)
            && let Some((&id, _)) =
                t.ids.units.iter().find(|(_, v)| {
                    ride::carrier(t, v.code) && v.pos.d(home) < 225 && !w.loaded(**v)
                })
        {
            a.occupied.insert(id);
        }
        let ready_pair = w.count_codes(t.book.codes_of_role(Role::Engineer)) > 0
            && w.units.iter().any(|u| ride::carrier(t, u.code));
        let early_pair = ready_pair
            && w.frame < 800
            && w.cash.unwrap_or(0) >= 1200
            && t.policy.style != crate::options::Style::Economy
            && t.map.atlas.starts.len() == 2
            && t.map.atlas.opposite.is_some_and(|p| {
                !t.map.visible(p)
                    || t.intel.targets.iter().any(|e| {
                        e.enemy
                            && e.center().d(p) <= 36
                            && (t.book.kind(e.object.code) == Kind::ConYard
                                || t.book.yard_for(e.object.code).is_some())
                    })
            });
        let open = forced
            || early_pair
            || ready_pair && w.frame < 5000 && live.is_some()
            || t.intel.directive.early_entry(w.frame)
            || live.is_some_and(|p| {
                w.frame < 8000
                    && t.w
                        .units
                        .iter()
                        .any(|&u| soldier(t, u) && p.d(u.pos) <= 169)
            });
        if let Some(p) = objective
            && w.frame >= self.next
            && open
            && w.frame
                < t.policy
                    .knobs
                    .get(crate::params::P::RelayRideWindowFrames)
                    .max(1000) as u32
            && home.d(p).isqrt() <= t.policy.knobs.get(crate::params::P::RelayMaxDistanceCells)
            && (mode == Entry::Ride || !defended(t, p))
            && self.active.is_none()
            && self.ride.is_none()
            && self.bookings < 2
            && (live.is_some()
                || early_pair
                || !t.map.visible(p)
                || forced && w.frame < 1400
                || mode == Entry::Ride)
            && (w.count_codes(t.book.codes_of_kind(Kind::Barracks)) > 0 || ready_pair)
            && (ready_pair || !a.deploying.blocks(w.home, 36))
        {
            let pick = travel::choose(t, a, p, production, nav);
            let carrier = ride::order(t);
            let prefer = mode == Entry::Ride
                && w.frame < 5350
                && (carrier.is_some()
                    || w.units.iter().any(|u| ride::carrier(t, u.code))
                    || w.count_codes(t.book.codes_of_kind(Kind::Factory)) == 0
                        && w.frame < 3800
                        && w.count(&[crate::knowledge::yard_links_for(
                            crate::knowledge::Faction::Yuri,
                        )
                        .yard])
                            == 0);
            if let travel::Pick::Go(r) = pick {
                self.ride = Some(*r);
                self.bookings += 1;
                a.opportunities += 1;
                a.events.push("relay_ride_claim");
            } else if let travel::Pick::Wait { rider, order, meet } = pick {
                a.occupied.insert(rider);
                a.forward = Some(p);
                a.events.push("relay_wait_car");
                if let Some(u) = t.ids.get(rider)
                    && u.pos.d(meet) > 4
                    && w.frame % 64 < 16
                    && let Some(cmd) = command(t, u, meet)
                {
                    out.push((221, cmd))
                }
                return Requests {
                    staging: true,
                    carrier: order,
                    ..Default::default()
                };
            } else if prefer && w.frame < 5350 {
                a.forward = Some(p);
                let has_car = w.units.iter().any(|u| ride::carrier(t, u.code));
                let soon = has_car
                    || carrier.is_some()
                    || list(w.view, "production")
                        .iter()
                        .any(|q| ride::carrier(t, text(q, "type")));
                if soon
                    && let Some((&id, _)) = t.ids.units.iter().find(|(id, u)| {
                        !a.occupied.contains(id) && soldier(t, **u) && u.pos.d(home) < 196
                    })
                {
                    a.occupied.insert(id);
                    a.events.push("relay_wait_car");
                }
                return Requests {
                    staging: true,
                    engineer: soon
                        && !w
                            .units
                            .iter()
                            .any(|&u| soldier(t, u) && u.pos.d(home) < 196),
                    escort: false,
                    carrier: if has_car { None } else { carrier },
                };
            } else if let travel::Pick::Walk(id) = pick
                && self.recruit(t, a, p, id)
            {
                self.bookings += 1;
            }
        }
        if let Some(mut ride) = self.ride.take() {
            if let Some(goal) = live.or(objective) {
                ride.retarget(goal);
            }
            a.forward = Some(ride.goal);
            match ride.advance(t, a, out, live, false) {
                ride::Status::Working => self.ride = Some(ride),
                ride::Status::Passenger(id) => {
                    self.active = Some(Courier {
                        actor: id,
                        target: live.unwrap_or(ride.goal),
                        start: w.frame,
                        last_order: None,
                        waypoint: None,
                        shield: ride.screen(t),
                        arrived: None,
                        last_progress: w.frame,
                        best: i32::MAX,
                    });
                    self.run(t, a, out);
                }
                ride::Status::Failed => {
                    a.events.push("relay_ride_interrupted");
                    a.interrupted += 1;
                    self.next = w.frame.saturating_add(320);
                }
            }
            return Requests {
                staging: true,
                ..Default::default()
            };
        }
        if let Some(c) = &self.active {
            a.forward = Some(c.target);
            let screened = c
                .shield
                .is_some_and(|id| ride::screen_after(t, a, out, id, c.target));
            let escort = !screened && cover(t, a, c.target, out);
            self.run(t, a, out);
            return Requests {
                staging: true,
                escort,
                ..Default::default()
            };
        }
        let eligible = forced
            && self.bookings == 0
            && w.frame < 3600
            && objective.is_some()
            && w.count_codes(t.book.codes_of_kind(Kind::Barracks)) > 0
            && w.count_codes(t.book.codes_of_role(Role::Engineer)) == 0;
        Requests {
            engineer: eligible,
            ..Default::default()
        }
    }
    pub fn submitted(
        &mut self,
        t: &Turn,
        orders: &[String],
        dispatched: &crate::execute::Dispatch,
        a: &mut Activity,
    ) {
        let w = t.w;
        let sent = |id: &str| orders.iter().any(|s| s == id);
        if let Some(pos) = self.primary.take()
            && let Some(b) = w.bases.iter().find(|b| b.pos == pos)
            && orders.iter().any(|s| {
                s.starts_with("r:")
                    && s.split(':').nth(2) == Some("primary_factory")
                    && s.split(':').nth(3) == Some(b.id)
            })
        {
            if let Some(post) = &mut self.post
                && post.site.at == pos
            {
                post.primary = Some(w.frame);
                a.events.push("relay_primary_sent");
            } else {
                self.restore = None;
                a.events.push("relay_primary_restored");
            }
        }
        if let Some(p) = &mut self.post
            && w.offers.iter().any(|o| {
                o["kind"] == "produce"
                    && t.book.has_role(text(o, "type"), Role::Engineer)
                    && sent(text(o, "id"))
            })
        {
            p.requested += 1;
            a.events.push("relay_train_sent");
        }
        if let Some(c) = &mut self.active
            && let Some(&cmd) = dispatched.get(&c.actor)
        {
            c.last_order = Some(w.frame);
            c.waypoint = match cmd {
                crate::execute::Issued::Move(p) | crate::execute::Issued::March(p, false) => {
                    Some(p)
                }
                _ => None,
            };
        }
        // A different actual order supersedes even a still-progressing capture.
        self.attempts.retain(|q| !dispatched.contains_key(&q.actor));
        for (id, site) in std::mem::take(&mut self.issued) {
            if let Some(u) = t.ids.get(id)
                && w.actions(u).any(|x| {
                    x["kind"] == "capture"
                        && sent(text(x, "id"))
                        && w.targets
                            .get(text(x, "target"))
                            .is_some_and(|&b| Site::new(b) == site)
                })
            {
                if t.book.kind(&site.code) != Kind::Barracks
                    && self.active.as_ref().is_some_and(|c| c.actor == id)
                {
                    self.active = None;
                    self.next = w.frame.saturating_add(288);
                }
                self.attempts.retain(|q| q.actor != id);
                self.attempts.push(Attempt {
                    actor: id,
                    best: u.pos.d(site.at),
                    progress: w.frame,
                    target: site,
                    at: w.frame,
                });
                a.events.push("relay_capture_sent");
            }
        }
        if let Some(r) = &mut self.ride {
            r.submitted(t, orders, dispatched, a);
        }
    }
}

#[cfg(test)]
#[test]
fn the_courier_keeps_the_door_until_its_own_capture_is_sent() {
    use serde_json::json;
    let book = crate::rules::tests::compile(
        "[BuildingTypes]\n1=NAWEAP\n[NAWEAP]\nFactory=UnitType\nCapturable=yes\nStrength=1000\n[InfantryTypes]\n1=ENGINEER\n[ENGINEER]\nEngineer=yes\nStrength=100\n",
    );
    let v = json!({"tick":500,"frame":8000,"rally":[2,3],"maxOrdersPerStep":4,
    "units":[{"id":"u","category":"infantry","type":"ENGINEER","x":35,"y":7,"health":100}],
    "enemies":[{"id":"w","owner":"foe","type":"NAWEAP","category":"building","x":37,"y":7,"health":100},
    {"id":"other","owner":"foe","type":"NAWEAP","category":"building","x":46,"y":7,"health":100}],
    "actions":[{"id":"right","unit":"u","kind":"capture","target":"w"},{"id":"wrong","unit":"u","kind":"capture","target":"other"}],
    "buildings":[],"terrain":[],"neutralBuildings":[],"production":[]});
    let w = World::read(&v).unwrap();
    let map = crate::geography::Geography::default();
    let ids = crate::tracking::Registry::default().advance(&w, &book);
    let intel = crate::strategic::Intel::read(&w, &book, Default::default());
    let t = Turn {
        w: &w,
        map: &map,
        book: &book,
        ids: &ids,
        intel: &intel,
        policy: Default::default(),
    };
    let mut relay = Relay {
        active: Some(Courier {
            actor: ids.id(w.units[0]),
            target: Cell(37, 7),
            start: 8000,
            last_order: None,
            waypoint: None,
            shield: None,
            arrived: None,
            last_progress: 8000,
            best: i32::MAX,
        }),
        ..Default::default()
    };
    for order in ["", "wrong", "right"] {
        let mut a = Activity::default();
        let mut plan = vec![];
        relay.run(&t, &mut a, &mut plan);
        assert_eq!(crate::execute::resolve(&w, plan), ["right"], "{order}");
        let chosen = (!order.is_empty())
            .then(|| order.to_owned())
            .into_iter()
            .collect::<Vec<_>>();
        relay.submitted(
            &t,
            &chosen,
            &crate::execute::dispatched(&t, &chosen),
            &mut a,
        );
        assert_eq!(relay.active.is_none(), order == "right", "{order}");
        assert_eq!(
            relay.attempts.len(),
            usize::from(order == "right"),
            "{order}"
        );
    }
}
