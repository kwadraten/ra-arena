//! Mutable state is private to one rollout. Damage, owner transitions and
//! status durations are projected separately; none of them authorizes orders.
use super::evidence::{Ability, Evidence, Reply, STEP};
use super::formation::Exchange;
use super::{Effect, EffectKind, Link};
use crate::{
    Act, Blast, Hit, MAX_ACTORS, Point, SCALE,
    rollout::{Piece, contact, sequence, supply},
};
mod behavior;
mod choices;
mod drive;
mod fire;
mod motion;
mod projectiles;
use projectiles::Volley;
mod status;
#[cfg(test)]
mod tests;

/// At most one approach shot per actor. Keep the allocation with the scene,
/// outside the simulated state copied for each continuation.
#[derive(Default)]
pub(super) struct Approaches(Vec<Volley>);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Events {
    pub kites: usize,
    pub unsupported: i64,
    pub clocks: usize,
    pub delayed: usize,
    pub incoming: usize,
    pub controls: usize,
    pub releases: usize,
    pub effects: usize,
    pub suppressions: usize,
    pub suppressed_losses: usize,
    pub fragments: usize,
    pub quarry: usize,
    pub regroups: usize,
    pub reliefs: usize,
    pub retreats: usize,
}

#[derive(Clone, Copy)]
struct Impact {
    actor: usize,
    target: usize,
    due: i32,
    damage: i32,
    rounds: i32,
}
#[derive(Clone, Copy)]
struct Held {
    by: usize,
    limit: i32,
}
#[derive(Clone, Copy)]
struct Condition {
    effect: Effect,
    next: i32,
    end: i32,
    suppressed_until: i32,
}

#[derive(Clone, Copy, Default)]
struct Warp {
    emitters: u64,
    remaining: i32,
}

#[derive(Clone)]
pub(super) struct Sim {
    pieces: [Piece; MAX_ACTORS],
    heading: [i16; MAX_ACTORS],
    alive: u64,
    hostile: u64,
    native: u64,
    occupied: [u8; MAX_ACTORS],
    held: [Option<Held>; MAX_ACTORS],
    affected: [Option<Condition>; MAX_ACTORS],
    warps: [Warp; MAX_ACTORS],
    warped: u64,
    aloft: u64,
    hidden: u64,
    crossed: u64,
    grid: [i32; 2],
    pending: Vec<Impact>,
    fire: fire::Cover,
    calibrated: [Option<(usize, i32)>; MAX_ACTORS],
    /// Direct fire resolved during the previous interval, by victim.
    attackers: [u64; MAX_ACTORS],
    net: i64,
    pub events: Events,
    pub exchange: Exchange,
}
fn bit(i: usize) -> u64 {
    1u64 << i
}
fn destruction_bonus(b: crate::Body) -> i64 {
    i64::from(b.value) * 30 + i64::from(b.threat) * 8
}

/// While a link holds, the original side has lost the *remaining* asset,
/// including its elimination bonus. Its captor also has a usable, reversible
/// asset, discounted to 70% of the remaining HP value. Damage to a captive
/// cannot generate a second profit by converting the denial to a kill.
fn transfer_value(b: crate::Body, hp: i32) -> i64 {
    destruction_bonus(b) + i64::from(b.value) * 170 * i64::from(hp) / i64::from(b.full)
}

fn direction(is_hostile: bool) -> i64 {
    if is_hostile { 1 } else { -1 }
}
fn distance_sq(a: Point, b: Point) -> i64 {
    let x = i64::from(a.0 - b.0);
    let y = i64::from(a.1 - b.1);
    x * x + y * y
}
fn sq(x: i32) -> i64 {
    i64::from(x) * i64::from(x)
}

impl Sim {
    pub fn new(e: &Evidence, model: Reply) -> Self {
        let mut pieces = [Piece::default(); MAX_ACTORS];
        for (i, (p, b)) in pieces.iter_mut().zip(&e.b.actors).enumerate() {
            p.at = b.pos;
            p.hp = b.hp;
            p.ready = if model.adverse() {
                b.ready
            } else {
                b.ready.max(e.acquisition[i])
            };
        }
        let alive = bit(e.n) - 1;
        let hostile = alive & !(bit(e.b.friendly) - 1);
        let mut s = Self {
            pieces,
            heading: [drive::UNKNOWN; MAX_ACTORS],
            alive,
            hostile,
            native: hostile,
            grid: e.b.margins,
            occupied: [0; MAX_ACTORS],
            held: [None; MAX_ACTORS],
            affected: [None; MAX_ACTORS],
            warps: [Warp::default(); MAX_ACTORS],
            warped: 0,
            aloft: 0,
            hidden: 0,
            crossed: 0,
            pending: Vec::new(),
            fire: fire::Cover::default(),
            calibrated: [None; MAX_ACTORS],
            net: 0,
            attackers: [0; MAX_ACTORS],
            events: Events::default(),
            exchange: Exchange::default(),
        };
        s.observe_heading(e);
        for row in e
            .initial
            .iter()
            .chain(e.possible.iter().filter(|_| model.adverse()))
        {
            s.attach(*row);
        }
        if model.adverse() {
            s.airborne(e);
        }
        s.cadence(e, model);
        s
    }
    fn side(&self, i: usize) -> usize {
        usize::from(self.hostile & bit(i) != 0)
    }
    fn same(&self, i: usize, j: usize) -> bool {
        self.side(i) == self.side(j)
    }
    fn mobile(&self, e: &Evidence, i: usize) -> bool {
        let a = e.b.actors[i];
        a.mobile && a.speed > 0 && self.held[i].is_none()
    }
    fn active(&self, e: &Evidence, i: usize) -> bool {
        self.alive & bit(i) != 0
            && self.hidden & bit(i) == 0
            && (!e.b.actors[i].powered || self.grid[self.side(i)] >= 0)
    }
    fn handoff(&mut self, e: &Evidence, j: usize) {
        let side = self.side(j);
        let delta = supply(e.b.actors[j], self.pieces[j].hp);
        self.grid[side] -= delta;
        self.grid[1 - side] += delta;
        self.hostile ^= bit(j);
        self.pieces[j].order = Act::Guard;
        self.calibrated[j] = None;
    }
    fn valid_cast(&self, i: usize, j: usize, a: Ability) -> bool {
        if self.same(i, j) || self.aloft & bit(j) != 0 || self.warped & bit(i) != 0 {
            return false;
        }
        if self.warped & bit(j) != 0 {
            return matches!(a,Ability::Special(r) if r.kind==EffectKind::Erase)
                && self.warps[j].emitters & bit(i) == 0;
        }
        match a {
            Ability::Control(r) => {
                self.occupied[i] < r.capacity
                    && self.held[j].is_none()
                    && self.held[i].is_none()
                    && self.occupied[j] == 0
            }
            Ability::Special(_) => self.affected[j].is_none(),
        }
    }
    #[inline]
    fn hit(&self, e: &Evidence, i: usize, j: usize) -> Hit {
        if self.warped & bit(j) != 0 {
            Hit::default()
        } else if self.aloft & bit(j) != 0 {
            e.raised(i, j)
        } else {
            e.b.hit(i, j)
        }
    }
    #[inline]
    fn available(&self, e: &Evidence, i: usize, j: usize) -> bool {
        if self.warped & bit(j) != 0 {
            return matches!(e.ability(i,j),Some(Ability::Special(r)) if r.kind==EffectKind::Erase);
        }
        self.aloft & bit(j) == 0 || e.raised(i, j).damage > 0
    }
    fn choose(
        &self,
        e: &Evidence,
        i: usize,
        model: Reply,
        stationary: bool,
        mad: bool,
    ) -> Option<usize> {
        self.choose_in(
            e,
            i,
            model,
            stationary,
            mad,
            (e.auto[i] & !self.aloft) | (e.lifted_auto[i] & self.aloft),
        )
    }
    fn choose_in(
        &self,
        e: &Evidence,
        i: usize,
        model: Reply,
        stationary: bool,
        mad: bool,
        eligible: u64,
    ) -> Option<usize> {
        let mask = if mad {
            !bit(i)
        } else if self.side(i) == 1 {
            !self.hostile
        } else {
            self.hostile
        };
        let mut candidates = eligible & self.alive & !self.hidden & mask;
        let p = self.pieces[i].at;
        let mut best = None;
        let focused = !mad && matches!(model, Reply::Focus | Reply::Kite);
        if !focused && e.direct & bit(i) != 0 && self.warped | self.aloft == 0 {
            let mut minimum = i64::MAX;
            while candidates != 0 {
                let j = candidates.trailing_zeros() as usize;
                candidates &= candidates - 1;
                let d = distance_sq(p, self.pieces[j].at);
                if d < minimum && (!stationary || d <= sq(e.b.hit(i, j).range)) {
                    minimum = d;
                    best = Some(j);
                }
            }
            return best;
        }
        let mut highest = i64::MIN;
        while candidates != 0 {
            let j = candidates.trailing_zeros() as usize;
            candidates &= candidates - 1;
            if !self.available(e, i, j) {
                continue;
            }
            let h = self.hit(e, i, j);
            let range = e.reach(i, j, h);
            let d = distance_sq(p, self.pieces[j].at);
            if d < sq(h.min) || ((stationary || e.blocked[i] & bit(j) != 0) && d > sq(range)) {
                continue;
            }
            if let Some(edge) = e.ability(i, j)
                && (!self.valid_cast(i, j, edge)
                    || matches!(edge, Ability::Control(_)) && d > sq(range))
            {
                continue;
            }
            let value = if focused {
                let target = e.b.actors[j];
                let health = self.pieces[j].hp.max(1);
                let damage = if e.ability(i, j).is_some() {
                    health
                } else if h.suicide {
                    e.b.payload(i, j, h, d.isqrt() as i32).min(health)
                } else {
                    h.damage.min(health)
                };
                let link = i64::from(self.occupied[j]) * 1500;
                let priority = i64::from(target.threat) + 100 + i64::from(target.value) / 12 + link;
                // Only a strict improvement wins. Before paying for division,
                // reject even a perfect approach that would at best tie.
                let gross = priority * i64::from(damage);
                let hp = i64::from(health);
                if highest >= 0 && gross < (highest + 1) * hp {
                    continue;
                }
                let gain = gross / hp;
                if d > sq(range) {
                    // A lead of k is exhausted at floor(sqrt(d)) >= range + 3k.
                    // A first candidate has no incumbent and may score below zero.
                    if best.is_some() {
                        let cutoff = i64::from(range) + 3 * (gain - highest);
                        if d >= cutoff * cutoff {
                            continue;
                        }
                    }
                    gain - (d.isqrt() - i64::from(range)) / 3
                } else {
                    gain
                }
            } else {
                -d
            };
            if value > highest {
                highest = value;
                best = Some(j);
            }
        }
        best
    }
    fn opponent(&mut self, e: &Evidence, i: usize, model: Reply, now: i32) -> Act {
        // A newly seen attacker need not have acquired a target yet. Only
        // the late-contact replies delay the choice, and never a known ROF.
        if !model.adverse() && now < e.acquisition[i] {
            return Act::Guard;
        }
        let mobile = self.mobile(e, i) && !e.controller(i);
        let hold = !mobile || model == Reply::Hold;
        if mobile
            && !hold
            && let Some(j) = self.crush_contact(e, i)
        {
            return Act::Cross(j, self.pieces[j].at);
        }
        let old = self.pieces[i].order;
        if !mobile && self.pieces[i].ready > now {
            return old;
        }
        if mobile
            && e.c.doctrine
            && let Some(order) = self.behavior(e, i, model)
        {
            return order;
        }
        if matches!(model, Reply::Nearest | Reply::Focus)
            && let Act::Pursue(j) = old
            && !self.same(i, j)
            && self.alive & bit(j) != 0
            && self.hidden & bit(j) == 0
            && self.available(e, i, j)
            && (mobile && e.blocked[i] & bit(j) == 0
                || distance_sq(self.pieces[i].at, self.pieces[j].at) <= sq(self.hit(e, i, j).range))
            && e.ability(i, j).is_none()
            && (model == Reply::Focus || e.b.hit(i, j).locked)
        {
            return old;
        }
        let Some(j) = self.choose(e, i, model, hold, false) else {
            return Act::Guard;
        };
        if model == Reply::Kite && mobile {
            let goal = self.pieces[j].at;
            let p = self.pieces[i];
            let h = self.hit(e, i, j);
            let reply = self.hit(e, j, i);
            if reply.damage > 0
                && !reply.suicide
                && p.ready > now
                && p.at.distance(goal) <= h.range + SCALE
                && (h.range > reply.range || p.hp * 2 < e.b.actors[i].full)
            {
                let dx = (p.at.0 - goal.0).signum();
                let dy = (p.at.1 - goal.1).signum();
                let clamp = |v: i32| v.clamp(0, 512 * SCALE - 1);
                return Act::Move(Point(
                    clamp(p.at.0 + dx * 3 * SCALE),
                    clamp(p.at.1 + dy * 3 * SCALE),
                ));
            }
        }
        Act::Pursue(j)
    }
    /// The initial choice is binding. Later orders are considered only if
    /// this unit and its intended target still have compatible ownership.
    fn crush_contact(&self, e: &Evidence, i: usize) -> Option<usize> {
        if e.crush[i] == 0 || e.b.actors[i].speed <= 0 {
            return None;
        }
        let reach = e.b.actors[i].speed * STEP + SCALE / 2;
        let from = self.pieces[i].at;
        let mut candidates = e.crush[i] & self.alive & !(self.hidden | self.warped | self.aloft);
        let mut best = None;
        let mut distance = i32::MAX;
        while candidates != 0 {
            let j = candidates.trailing_zeros() as usize;
            candidates &= candidates - 1;
            if self.same(i, j) || self.pieces[j].hp <= 0 {
                continue;
            }
            let d = from.distance(self.pieces[j].at);
            if d <= reach && d < distance {
                distance = d;
                best = Some(j);
            }
        }
        best
    }
    pub fn orders(&mut self, e: &Evidence, actions: &[u8], previous: Option<&[u8]>) {
        for (i, &slot) in actions.iter().take(e.b.menus.len()).enumerate() {
            if previous.is_some_and(|p| p[i] == slot)
                || self.side(i) != 0
                || self.alive & bit(i) == 0
            {
                continue;
            }
            let act = e.b.menus[i].legal[slot as usize];
            let order = match act {
                Act::Pursue(j) | Act::Cross(j, _)
                    if self.same(i, j) || self.alive & bit(j) == 0 =>
                {
                    Act::Guard
                }
                _ => act,
            };
            if self.calibrated[i]
                .is_some_and(|(j, _)| order != Act::Guard && order != Act::Pursue(j))
            {
                self.calibrated[i] = None;
            }
            if let Act::Cross(j, _) = order
                && self.crossed & bit(i) == 0
            {
                self.crossed |= bit(i);
                self.net -= i64::from(e.b.actors[j].value) * 25 + 1500;
            }
            self.pieces[i].order = order;
        }
    }
    #[cfg(test)]
    fn step(&mut self, e: &Evidence, model: Reply, tick: usize) {
        self.step_with(e, model, tick, &mut Approaches::default());
    }
    pub fn step_with(&mut self, e: &Evidence, model: Reply, tick: usize, scratch: &mut Approaches) {
        let now = tick as i32 * STEP;
        let mut loss = [0i32; MAX_ACTORS];
        let mut next = [Point::default(); MAX_ACTORS];
        let mut heading = self.heading;
        let mut cast = [None; MAX_ACTORS];
        let mut attackers = [0u64; MAX_ACTORS];
        let mut kites = [u8::MAX; crate::MAX_FRIENDS];
        let mut crossings = [None; MAX_ACTORS];
        self.release(e);
        if !self.pending.is_empty() {
            self.arrivals(e, now, tick, &mut loss, &mut attackers);
        }
        let mut erased = 0;
        let frozen = self.conditions(e, model, now, &mut loss, &mut erased);
        let untouchable = self.warped | self.aloft;
        let entering = &mut scratch.0;
        entering.clear();
        for i in 0..e.n {
            let a = e.b.actors[i];
            let p = self.pieces[i];
            next[i] = p.at;
            if !self.active(e, i) || frozen & bit(i) != 0 {
                continue;
            }
            let enemy = self.side(i) == 1;
            let turning = now == 0 && model.adverse() && e.turning & bit(i) != 0;
            let mad = self.affected[i]
                .is_some_and(|s| s.effect.kind == EffectKind::Frenzy && s.next <= now);
            let mut order = if mad {
                self.choose(e, i, Reply::Nearest, !a.mobile, true)
                    .map_or(Act::Guard, Act::Pursue)
            } else if enemy {
                self.opponent(e, i, model, now)
            } else {
                p.order
            };
            if let Act::Cross(j, end) = order {
                if e.crush[i] & bit(j) != 0 {
                    crossings[i] = Some((j, end));
                } else {
                    order = Act::Guard;
                }
            }
            let auto = if enemy { model } else { Reply::Nearest };
            let scan = if model.adverse() {
                e.drives[i].latest
            } else {
                e.drives[i].earliest
            };
            let passive_wait = !enemy && p.ready == 0 && now < scan;
            let chosen = match order {
                Act::Pursue(j)
                    if self.alive & !self.hidden & bit(j) != 0
                        && self.available(e, i, j)
                        && (mad || !self.same(i, j)) =>
                {
                    Some(j)
                }
                Act::Pursue(_) => {
                    let j = self.choose(e, i, auto, !self.mobile(e, i) || e.controller(i), false);
                    order = j.map_or(Act::Guard, Act::Pursue);
                    j
                }
                Act::Move(to) | Act::Cross(_, to) => {
                    let (facing, wait) = self.steer(e, model, i, to);
                    heading[i] = facing;
                    next[i] =
                        self.project(e, model, i, p.at.toward(to, a.speed * (STEP - wait)), order);
                    if p.ready > now || passive_wait || (turning && to != p.at) {
                        continue;
                    }
                    let mask = if to == p.at {
                        (e.auto[i] & !self.aloft) | (e.lifted_auto[i] & self.aloft)
                    } else {
                        (e.moving[i] & !self.aloft) | (e.lifted_moving[i] & self.aloft)
                    };
                    self.choose_in(e, i, Reply::Nearest, true, false, mask)
                }
                Act::Guard => {
                    if p.ready > now || passive_wait {
                        continue;
                    }
                    if enemy {
                        None
                    } else {
                        self.choose(e, i, auto, true, false)
                    }
                }
            };
            self.pieces[i].order = order;
            let Some(j) = chosen else {
                continue;
            };
            let h = self.hit(e, i, j);
            let edge = if self.aloft & bit(j) != 0 {
                None
            } else {
                e.ability(i, j)
            };
            if !h.triggers() && edge.is_none() {
                continue;
            }
            let at = self.pieces[j].at;
            let d = p.at.distance(at);
            let range = e.reach(i, j, h);
            let mut fire_at = now;
            let mut wait = 0;
            if d > range {
                if !self.mobile(e, i)
                    || e.controller(i)
                    || e.blocked[i] & bit(j) != 0
                    || !matches!(order, Act::Pursue(_))
                {
                    continue;
                }
                let gap = d - range;
                (heading[i], wait) = self.steer(e, model, i, at);
                let advance = p.at.toward(at, (a.speed * (STEP - wait)).min(gap + 1));
                next[i] = self.project(e, model, i, advance, order);
                let arrival = wait + (gap + a.speed - 1) / a.speed;
                if turning || next[i] != advance || edge.is_some() || !h.locked || arrival >= STEP {
                    continue;
                }
                fire_at += arrival;
            }
            if d < h.min || p.ready > fire_at || (d <= range && !h.moving && next[i] != p.at) {
                continue;
            }
            if let Some(edge) = edge {
                if self.valid_cast(i, j, edge) {
                    cast[i] = Some(edge);
                    self.pieces[i].ready = now
                        + match edge {
                            Ability::Control(a) => a.reload,
                            Ability::Special(a) => a.reload,
                        };
                }
                continue;
            }
            let flight = e.flight(i, j, d.min(range));
            // On acquiring a fresh target, passive fire is not the same as
            // a direct order. In the withdrawal reply a wounded runner can
            // leave range during the turn, before the first shot. Already
            // airborne projectiles never pass through this gate.
            if !enemy
                && tick == 0
                && model.adverse()
                && flight > 0
                && p.ready == 0
                && next[i] != p.at
                && matches!(order, Act::Move(_) | Act::Cross(..))
            {
                let reach = next[i].distance(at);
                let escape = if model == Reply::Kite
                    && e.c.doctrine
                    && self.mobile(e, j)
                    && self.pieces[j].hp * 2 < e.b.actors[j].full
                {
                    e.b.actors[j].speed * STEP
                } else {
                    0
                };
                if reach < h.min || reach.max(d) + escape > range {
                    continue;
                }
            }
            let shot = Volley {
                actor: i,
                target: j,
                at: fire_at,
                flight,
                wait,
            };
            if fire_at > now {
                entering.push(shot);
                continue;
            }
            if tick == 0
                && i < e.b.menus.len()
                && !h.suicide
                && h.reload >= 2 * STEP
                && h.moving
                && !h.no_auto
                && matches!(order, Act::Move(_))
                && next[i] != p.at
            {
                let answer = e.b.hit(j, i);
                if e.b.actors[i].speed > e.b.actors[j].speed
                    && h.range > answer.range
                    && e.b.payload(j, i, answer, d) > 0
                    && (answer.min..=answer.range).contains(&d)
                {
                    kites[i] = j as u8;
                }
            }
            self.emit(e, model, now, shot, &mut loss, &mut attackers);
        }
        if !entering.is_empty() {
            self.entries(
                e,
                model,
                now,
                entering,
                &mut next,
                (&mut loss, &mut attackers),
            );
        }
        for i in 0..e.n {
            let Some((j, end)) = crossings[i] else {
                continue;
            };
            if self.alive & bit(i) == 0 {
                continue;
            }
            let side = self.side(i);
            let from = self.pieces[i].at;
            let to = next[i];
            if from == to {
                continue;
            }
            let mut candidates = e.crush[i] & self.alive & !untouchable;
            while candidates != 0 {
                let k = candidates.trailing_zeros() as usize;
                candidates &= candidates - 1;
                if self.side(k) == side {
                    continue;
                }
                if contact(from, to, self.pieces[k].at, next[k]) {
                    loss[k] = loss[k].max(self.pieces[k].hp);
                }
            }
            if i < e.b.menus.len() && (self.pieces[j].hp <= loss[j] || to == end) {
                self.pieces[i].order = Act::Guard;
            }
        }
        if (1..=7).contains(&tick) && !e.c.squads.is_empty() {
            for (i, &fire) in attackers.iter().enumerate().take(e.b.menus.len()) {
                self.exchange.attacked[tick - 1][i] |= fire;
            }
        }
        self.attackers = attackers;
        self.heading = heading;
        self.resolve(e, tick, loss, &next, erased);
        for edge in cast.into_iter().take(e.n).flatten() {
            self.apply(e, edge, now);
        }
        self.release(e);
        self.exchange.survivors = self.alive & !self.hostile;
        if tick == 2 && e.supporting != 0 && !e.c.fire_cycles {
            self.events.unsupported = self.unsupported(e);
        }
        if tick == 0 {
            self.opening(e, frozen, &kites);
        }
    }

    /// The empirical offset is applied to damage arrival once. The shooter's
    /// independent cooldown still advances by the original reload period.
    fn delay(
        &mut self,
        e: &Evidence,
        model: Reply,
        i: usize,
        j: usize,
        now: i32,
        ready: i32,
    ) -> Option<i32> {
        let initial = e.b.actors[i].ready;
        if now - initial < STEP
            && matches!(self.pieces[i].order, Act::Pursue(_) | Act::Guard)
            && self.pieces[i].at == e.b.actors[i].pos
            && ready == initial
            && let Some(clock) = e.clock(i, j)
        {
            let predicted = if model.adverse() {
                clock.high
            } else {
                clock.center
            };
            if !clock.phase && initial > 0 {
                return None;
            }
            let delay = (predicted - initial).max(0);
            self.calibrated[i] = Some((j, delay));
            self.events.clocks += 1;
        }
        let (target, delay) = self.calibrated[i]?;
        (target == j).then_some(delay)
    }
    fn splash(&self, e: &Evidence, i: usize, j: usize, h: Hit, count: i32, loss: &mut [i32]) {
        for (k, v) in loss.iter_mut().enumerate().take(e.n) {
            if k == i
                || k == j
                || self.alive & !self.hidden & !self.warped & !self.aloft & bit(k) == 0
            {
                continue;
            }
            let recipient = e.b.hit(i, k);
            let shock = Blast {
                damage: if recipient.suicide {
                    0
                } else {
                    recipient.damage
                },
                radius: h.splash,
                edge: h.edge,
            };
            *v += count * shock.at(self.pieces[k].at.distance(self.pieces[j].at));
        }
    }

    fn resolve(
        &mut self,
        e: &Evidence,
        tick: usize,
        mut loss: [i32; MAX_ACTORS],
        next: &[Point],
        erased: u64,
    ) {
        let mut dead = 0;
        for (i, &damage) in loss.iter().enumerate().take(e.n) {
            if self.alive & bit(i) != 0 && damage >= self.pieces[i].hp {
                dead |= bit(i);
            }
        }
        while dead != 0 {
            let i = dead.trailing_zeros() as usize;
            dead &= dead - 1;
            if erased & bit(i) != 0 {
                continue;
            }
            for (j, x) in loss.iter_mut().enumerate().take(e.n) {
                if *x >= self.pieces[j].hp || (self.hidden | self.warped | self.aloft) & bit(j) != 0
                {
                    continue;
                }
                let blast = e.b.blast(i, j);
                if blast.damage == 0 {
                    continue;
                }
                *x += blast.at(self.pieces[i].at.distance(self.pieces[j].at));
                if *x >= self.pieces[j].hp {
                    dead |= bit(j);
                }
            }
        }
        for i in 0..e.n {
            let side = self.side(i);
            let p = &mut self.pieces[i];
            if p.hp == 0 {
                continue;
            }
            p.at = next[i];
            if loss[i] == 0 {
                continue;
            }
            let b = e.b.actors[i];
            let prev = p.hp;
            p.hp = (prev - loss[i]).max(0);
            self.grid[side] += supply(b, p.hp) - supply(b, prev);
            let damage = i64::from(prev - p.hp) * i64::from(b.value) * 100 / i64::from(b.full);
            let kill = if p.hp == 0 {
                self.alive &= !bit(i);
                self.fire.lost(i, (tick as i32 + 1) * STEP - 1);
                destruction_bonus(b)
            } else {
                0
            };
            self.net +=
                direction(self.native & bit(i) != 0) * (damage + kill) * (100 - 3 * tick as i64)
                    / 100;
        }
    }

    pub fn value(&self, e: &Evidence) -> i64 {
        let mut net = self.net - self.brink(e) - self.events.unsupported;
        for (i, a) in e.b.actors.iter().copied().enumerate() {
            let p = self.pieces[i];
            let side = self.side(i);
            let mine = side == 0;
            let dir = direction(!mine);
            // Reversible ownership is valued only while both pieces survive.
            // A release removes the projection instead of crediting a kill.
            let start = usize::from(i >= e.b.friendly);
            if (self.native & bit(i) != 0) != (start == 1) {
                net += direction(start == 1) * transfer_value(a, a.hp);
            }
            if p.hp <= 0 {
                continue;
            }
            if self.held[i].is_some() {
                net -= dir * transfer_value(a, p.hp);
            }
            if a.powered && self.grid[side] < 0 && e.b.margins[side] >= 0 {
                net += dir * i64::from(a.value) * 24;
            }
            if i >= e.b.menus.len() || !mine {
                continue;
            }
            if e.controller(i) {
                net -= self.exposure(e, i);
                continue;
            }
            // All candidates for an actor must measure displacement against
            // the same goal. Otherwise merely changing the first action can
            // erase a retreat penalty for an identical terminal position.
            let to = e.b.goal.or_else(|| match e.b.menus[i].scripts[0] {
                Act::Pursue(j) => Some(e.b.actors[j].pos),
                _ => None,
            });
            if let Some(q) = to {
                let progress = (a.pos.distance(q) - p.at.distance(q)).clamp(-8 * SCALE, 8 * SCALE);
                net += i64::from(progress) * i64::from(a.value.min(1500)) / 1600;
            }
        }
        net
    }

    fn exposure(&self, e: &Evidence, i: usize) -> i64 {
        let mut danger = 0i64;
        let a = e.b.actors[i];
        for j in 0..e.n {
            if self.same(i, j) || !self.active(e, j) {
                continue;
            }
            let h = e.b.hit(j, i);
            let d = self.pieces[i].at.distance(self.pieces[j].at);
            if e.b.payload(j, i, h, d) == 0 {
                continue;
            }
            let gap = (h.range + e.b.actors[j].speed * 32 + SCALE - d).clamp(0, 4 * SCALE);
            danger = danger.max(i64::from(gap) * i64::from(a.value) * 8 / i64::from(SCALE));
        }
        danger
    }
}
