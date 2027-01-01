//! The opening race and later economic moves share one yard and escort.
//! A predicted enemy rush cancels the race instead of selling the yard.
use super::*;
use crate::navigation::Navigation;
use crate::params::P;
mod relocation;
#[cfg(test)]
pub(super) mod tests;

#[derive(Clone, Copy, Debug)]
struct Site {
    ore: Cell,
    pad: Cell,
    share: i64,
    eta: i32,
    enemy_eta: i32,
    opposition: i64,
    escort: usize,
    vehicle: &'static str,
    relocation: Option<relocation::Quote>,
}

#[derive(Default)]
pub(super) struct Race {
    site: Option<Site>,
    check: u32,
    next_review: u32,
    skipped: Option<Cell>,
    pub(super) moving: bool,
    done: bool,
    reconcile_until: u32,
    hold: u32,
    target: Option<Cell>,
    pub(super) staging: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RaceOrders {
    pub goal: Cell,
    pub focus: Option<Cell>,
    pub escort: Option<Cell>,
    pub scout: bool,
    /// Minimum in reference-tank equivalents, including infantry fire.
    pub demand: usize,
    /// Where the yard will stand.
    pub pad: Cell,
}

impl Activity {
    pub(crate) fn field_escort(&self) -> Option<RaceOrders> {
        self.race.filter(|r| !r.scout)
    }
}

impl Race {
    pub(super) fn routine(&self) -> bool {
        self.relocation().is_some()
    }
    pub(super) fn committed(&self) -> bool {
        self.moving || self.staging
    }
    pub(super) fn cancel(&mut self) {
        self.moving = false;
        self.staging = false;
        self.done = true;
        self.reconcile_until = 0;
        self.hold = 0;
        self.target = None;
        self.site = None;
    }
    pub(super) fn finish(&mut self, now: u32, deployed: bool) {
        self.moving = false;
        self.done = true;
        if deployed {
            self.reconcile_until = 0;
            self.hold = now + 1800;
        } else {
            self.reconcile_until = now + 384;
        }
    }
    fn reconcile(&mut self, now: u32, yard: Option<Cell>) -> bool {
        if now >= self.reconcile_until {
            self.reconcile_until = 0;
            return false;
        }
        if let Some(site) = self.site
            && yard.is_some_and(|p| p.d(site.pad) <= 36)
        {
            self.finish(now, true);
            return true;
        }
        false
    }
    pub(super) fn diagnostic(&self) -> Option<serde_json::Value> {
        let s = self.site?;
        Some(
            serde_json::json!({"ore":[s.ore.0,s.ore.1],"pad":[s.pad.0,s.pad.1],
            "relocation":s.relocation.map(|q|q.diagnostic()),
            "shareBps":s.share,"eta":s.eta,"enemyEta":s.enemy_eta,"opposition":s.opposition,
            "escort":s.escort,"moving":self.moving,"staging":self.staging,"hold":self.hold,
            "target":self.target.map(|p|[p.0,p.1])}),
        )
    }
}

// Project each economy hypothesis separately. Cash in one world cannot fund
// idle factory slots in another. Only units ready in time to arrive count.
fn reinforcement(e: &crate::memory::Estimate, frames: i32) -> i64 {
    let f = i64::from(frames.max(0));
    let b = &e.belief;
    if b.hypotheses.is_empty() {
        return e.hidden
            + (e.income900 * f / 900 + e.plausible_reserve).min(e.production900 * f / 900);
    }
    b.hypotheses
        .iter()
        .map(|h| {
            let built = (h.capacity900 * f / 900).min(h.estimated_cash + h.income900 * f / 900);
            (h.constrained_hidden_army + built.max(0)) * i64::from(h.prob_bps)
        })
        .sum::<i64>()
        / 10000
}

fn opposition(t: &Turn, ore: Cell, eta: i32, speed: i32) -> (i64, i32, i64) {
    let intel = &t.intel.knowledge;
    let mut arrival = i32::MAX;
    let mut power = 0;
    let mut prior = 0;
    for (owner, e) in &intel.enemies {
        let origin = intel
            .contacts
            .iter()
            .filter(|c| {
                c.owner == *owner
                    && c.fixed
                    && t.book.kind(&c.code) == Kind::Factory
                    && c.quality >= 40
            })
            .min_by_key(|c| c.cell.d(ore))
            .map(|c| c.cell)
            .or(e.capital)
            .or(t.map.atlas.opposite);
        let trip = origin.map_or(eta, |p| travel(p, ore, speed));
        arrival = arrival.min(trip);
        // Unseen reinforcements are uncertainty, not observed combat power.
        let share = if trip > eta {
            1
        } else if e.belief.inferred_aggression_bps >= 6000 {
            4
        } else {
            2
        };
        prior += reinforcement(e, eta - trip) * share / 10;
        for c in intel.contacts.iter().filter(|c| c.owner == *owner) {
            let s = t.book.get(&c.code, &c.category, 0, None);
            let near = c.cell.d(ore) <= 196 || !c.fixed && travel(c.cell, ore, s.speed) <= eta;
            if !near {
                continue;
            }
            let observed = if threat(s) > 0 {
                i64::from(crate::valuation::strength(s, c.health))
            } else if c.fixed
                && (matches!(t.book.kind(&c.code), Kind::ConYard | Kind::Factory)
                    || !s.factory.is_empty())
            {
                // A foothold yard or production building implies defenders
                // even when its own weapons are not the threat.
                i64::from(price(s)) / 2
            } else {
                0
            };
            power += observed * i64::from(c.quality) / 100;
        }
    }
    if intel.enemies.is_empty() {
        // A start is a travel-time prior only. It cannot authorize a sale.
        arrival = t.map.atlas.opposite.map_or(eta, |p| travel(p, ore, speed));
    }
    (power, arrival, prior)
}

// Require space beyond a single yard slot. Evaluate disjoint plots on the
// same plateau and leave the yard and a traffic lane between them.
fn open(t: &Turn, pad: Cell) -> bool {
    let z = t.map.surface(pad).map(|v| v.1);
    let mut plots = 0;
    let mut rejected = 0;
    for x in [-6, 0, 6] {
        for y in [-6, 0, 6] {
            if x == 0 && y == 0 {
                continue;
            }
            let p = Cell(pad.0 + x - 1, pad.1 + y - 1);
            if t.map.surface(p).map(|v| v.1) == z && t.map.buildable(t.w, p, (4, 4)) {
                plots += 1;
                if plots == 3 {
                    return true;
                }
            } else {
                rejected += 1;
                if rejected == 6 {
                    return false;
                }
            }
        }
    }
    false
}

impl Investment {
    fn field_bid(&self, t: &Turn, yard: Object, nav: &mut Navigation) -> Option<Site> {
        let w = t.w;
        let atlas = &t.map.atlas;
        let links = crate::knowledge::yard_links(yard.code)?;
        let vehicle = links.mcv;
        let speed = t.book.get(vehicle, "vehicle", 0, None).speed;
        if speed <= 0 || t.book.yard_for(vehicle) != Some(yard.code) {
            return None;
        }
        let tank = t.book.get(links.tank, "vehicle", 0, None);
        let value = |f: Field| {
            let (o, g) = volume(atlas, f);
            o * i64::from(t.book.ore) + g * i64::from(t.book.gems)
        };
        let total = atlas.fields.iter().copied().map(value).sum::<i64>();
        if total == 0 {
            return None;
        }
        let mut bids = Vec::new();
        let min_share = t.policy.knobs.get(P::FieldRaceMinShareBps).clamp(0, 10000) as i64;
        let min_value = t.policy.knobs.get(P::FieldRaceMinValue).max(0) as i64;
        let max_eta = t.policy.knobs.get(P::FieldRaceMaxEta).max(0);
        let max_escort = t.policy.knobs.get(P::FieldRaceMaxEscort).max(0) as usize;
        for &f in &atlas.fields {
            let left = self
                .remaining(f.pos)
                .map_or(f.cells, |s| s.0.clamp(0, f.cells));
            let v = value(f) * i64::from(left) / i64::from(f.cells.max(1));
            let share = v * 10000 / total;
            if share < min_share
                || v < min_value
                || yard.pos.d(f.pos) < 18 * 18
                || w.bases
                    .iter()
                    .any(|b| t.book.kind(b.code) == Kind::Refinery && b.pos.d(f.pos) <= 144)
            {
                continue;
            }
            let shape = crate::construction::shape(t, yard.code);
            let Some(pad) = t.map.landing_for(
                w,
                f.pos,
                shape,
                yard.pos,
                Some(&|p| !t.intel.knowledge.hazards.iter().any(|h| h.contains(p)) && open(t, p)),
            ) else {
                continue;
            };
            let Some(exit) = expansion::exit(t, yard, pad) else {
                continue;
            };
            let car = Object {
                code: vehicle,
                category: "vehicle",
                pos: exit,
                ..yard
            };
            let Some((trip, certain)) = nav.travel(t, car, pad, speed) else {
                continue;
            };
            if !expansion::connected(t, nav, car, pad, f.pos) {
                continue;
            }
            // The navigator estimates unobstructed drive time. Allow for
            // acceleration, turns and queuing in the escorted column. Keep
            // the enemy's fastest response as the conservative bound.
            let eta = trip.saturating_mul(2) + 2 * t.book.builds + if certain { 0 } else { 320 };
            let (enemy, enemy_eta, prior) = opposition(t, f.pos, eta, tank.speed.max(speed));
            let escort = 1 + (enemy / i64::from(price(tank).max(500))) as usize;
            // Discount the portion we cannot exploit before a response. The
            // unseen-force prior only adds risk when an enemy is actually seen.
            let risk = if enemy > 0 { prior / 20 } else { 0 };
            let score = v * 900 / (900 + i64::from(eta))
                - enemy
                - risk
                - i64::from((eta - enemy_eta).max(0)) * 2;
            crate::learn::record_field_race(
                eta.max(0) as u32,
                enemy_eta.max(0) as u32,
                enemy,
                share,
                score,
            );
            if score > 0 && escort <= max_escort && eta < max_eta {
                bids.push((
                    score,
                    Site {
                        ore: f.pos,
                        pad,
                        share,
                        eta,
                        enemy_eta,
                        opposition: enemy,
                        escort,
                        vehicle,
                        relocation: None,
                    },
                ));
            }
        }
        bids.into_iter().max_by_key(|b| b.0).map(|b| b.1)
    }

    /// Test the proposed route against this turn's campaign survey
    /// before committing any of its force budget.
    pub(crate) fn field_reachable(
        &self,
        t: &Turn,
        blocked: bool,
        connected: impl Fn(Cell, Cell) -> bool,
    ) -> bool {
        if !self.race.staging {
            return true;
        }
        !blocked
            && self.race.site.is_some_and(|s| {
                (!t.map.has_terrain() && s.relocation.is_none())
                    || t.w.bases.iter().any(|&yard| {
                        t.book.kind(yard.code) == Kind::ConYard
                            && expansion::exit(t, yard, s.pad)
                                .is_some_and(|exit| connected(exit, s.pad))
                    })
            })
    }
    pub fn field_staging(&self) -> bool {
        self.race.committed()
    }

    /// Whether the yard has time for one more building before it leaves. The
    /// escort needs a tank after the other from one factory, and two of them
    /// take as long as a refinery.
    pub fn idle_yard(&self, w: &World) -> bool {
        self.race.staging
            && !self.race.moving
            && self
                .race
                .site
                .is_some_and(|s| w.count(TANK) + LEISURE <= s.escort)
    }
    pub fn field_depot(&self) -> Option<Cell> {
        self.race.site.filter(|_| self.race.hold > 0).map(|s| s.ore)
    }

    pub(super) fn plan_race(&mut self, t: &Turn, a: &mut Activity, nav: &mut Navigation) {
        let w = t.w;
        let now = w.frame;
        // Disabling an opening bid must not strand a later move already
        // accepted by the engine or suppress its deployment observation.
        let active = self.race.moving || self.race.hold > 0 || self.race.reconcile_until > 0;
        if !active
            && (crate::campaign::mobile_mines(t)
                || !t.policy.knobs.on("field-race")
                || !t.policy.knobs.on("expansion")
                || !t.map.has_terrain() && t.map.atlas.heart.is_none())
        {
            return;
        }
        if now >= self.race.hold {
            self.race.hold = 0;
        }
        let yard = w
            .bases
            .iter()
            .find(|u| t.book.kind(u.code) == Kind::ConYard)
            .copied();
        let observed = yard.filter(|b| self.race.matches_yard(t, *b));
        if self.race.reconcile(now, observed.map(|b| b.pos)) {
            a.events.push("field_late_deployment");
            a.verified += 1;
        }
        if !self.race.moving && !self.race.done {
            // The book march waits for its tanks, a bid for what it has seen.
            let booked = t.map.atlas.heart.is_some() && !t.map.has_terrain();
            if now > if booked { MARCH } else { 6400 }
                || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) != 1
                || self.transfer.is_some()
                || self.imminent
                || w.count_codes(t.book.codes_of_role(Role::Mcv)) > 0
                || now < self.cooldown
                || t.intel.directive.trade.active()
                || crate::campaign::rushing(t)
            {
                return;
            }
            let Some(base) = yard else {
                return;
            };
            if now >= self.race.check {
                self.race.site = match t.map.atlas.heart {
                    Some((ore, pad)) if !t.map.has_terrain() => march(t, base, ore, pad),
                    _ => self.field_bid(t, base, nav),
                };
                self.race.check = now + 192;
            }
        } else if !self.race.moving && self.race.hold == 0 {
            // Closing the opening bid must not silence a later convoy.
            return;
        }
        if let Some(s) = self.race.site {
            self.detail(t, a, s, yard);
        }
    }

    fn detail(&mut self, t: &Turn, a: &mut Activity, s: Site, yard: Option<Object>) {
        let w = t.w;
        let now = w.frame;
        let knowledge = &t.intel.knowledge;
        let post = knowledge
            .contacts
            .iter()
            .filter(|c| {
                c.fixed
                    && t.book.kind(&c.code) == Kind::ConYard
                    && c.quality >= 40
                    && c.cell.d(s.ore) <= 18 * 18
            })
            .min_by_key(|c| c.cell.d(s.ore))
            .map(|c| c.cell);
        let incoming = knowledge.contacts.iter().find(|c| {
            advancing(t, c, s.ore)
                && t.map.atlas.starts.iter().all(|p| p.d(c.cell) > 64)
                && c.cell.d(s.ore) <= 32 * 32
                && c.cell.d(s.ore) > 16
                && !knowledge.contacts.iter().any(|b| {
                    b.fixed
                        && b.owner == c.owner
                        && t.book.kind(&b.code) == Kind::ConYard
                        && b.quality >= 60
                        && now.saturating_sub(b.seen) <= 96
                })
        });
        self.race.target = post.or_else(|| incoming.map(|c| c.cell));
        let mut orders = RaceOrders {
            // Keep the footprint clear while construction and the convoy
            // controller negotiate the last few tiles.
            goal: s.ore,
            focus: self.race.target,
            escort: None,
            scout: false,
            demand: s.escort,
            pad: s.pad,
        };
        if !self.race.moving && self.race.hold == 0 {
            let ready = w.count_codes(t.book.codes_of_kind(Kind::Factory)) > 0
                && w.count_codes(t.book.codes_of_kind(Kind::Refinery)) > 0
                && self.active > 0;
            if !ready {
                orders.scout = true;
                a.race = Some(orders);
                return;
            }
            if t.policy.redeploy != Some(true) || !t.policy.knobs.on("fronts") {
                return;
            }
            // Meet at the packing yard, then follow the actual vehicle.
            // The requested sector remains the ore, not this rendezvous.
            orders.escort = yard.map(|u| u.pos);
            self.race.staging = true;
        }
        if self.race.moving {
            orders.escort = self
                .transfer
                .as_ref()
                .and_then(|j| j.driver(t))
                .map(|u| u.pos)
                .or_else(|| yard.map(|u| u.pos))
                .filter(|p| p.d(s.pad) > 49);
        }
        if let Some(p) = post {
            orders.goal = p;
        }
        if !self.imminent || self.race.moving {
            a.race = Some(orders);
        }
    }

    /// A bid reserves strength, never permission to pack a construction yard.
    /// Check the exclusive, live roster after local alarms, repairs and retreats.
    pub(crate) fn launch_race<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let routine = self.race.staging && self.race.routine();
        if !routine || self.permit_relocation(t, a, out) {
            self.attempt(t, a, out);
        }
        if routine && !self.race.moving {
            self.withdraw_relocation(t.w.frame);
            a.expansion = self.destination.or(self.next_field);
            a.race = None;
        }
    }

    fn attempt<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        if !self.race.staging
            || self.transfer.is_some()
            || a.race.is_none()
            || a.rear_alarm.is_some()
            || list(t.w.view, "production")
                .iter()
                .any(|q| matches!(text(q, "category"), "building" | "defense"))
        {
            return;
        }
        let Some(s) = self.race.site else { return };
        let Some(yard) =
            t.w.bases
                .iter()
                .copied()
                .find(|u| t.book.kind(u.code) == Kind::ConYard)
        else {
            return;
        };
        if a.deploying.fold_reserved(yard.pos)
            || !t.w.actions(yard).any(|x| x["kind"] == "undeploy")
        {
            return;
        }
        let op = &t.intel.directive.operation;
        let Some(tank) = op.tank else { return };
        let mut armor = false;
        let mut strength = 0;
        for (&id, job) in &a.assignments {
            if !job.escort() || a.occupied.contains(&id) {
                continue;
            }
            let Some((u, value)) = crate::operations::assigned_power(t, a, id, tank) else {
                continue;
            };
            // Riflemen who went ahead count when they are there in time.
            let speed = t.book.profile(u).speed;
            let ahead = t.policy.knobs.on("vanguard")
                && u.category == "infantry"
                && job.goal.d(s.pad) <= 100
                && travel(u.pos, s.pad, speed) <= s.eta;
            if u.pos.d(yard.pos) > crate::operations::ESCORT_RADIUS2 && !ahead {
                continue;
            }
            armor |= TANK.contains(&u.code);
            strength += value;
        }
        // With fewer riflemen the second tank came 2,700 frames later, and the
        // yard stood idle for it. A dog has looked, or nobody can be here yet.
        let count = if s.relocation.is_some() {
            op.escort_count.max(s.escort) as i32
        } else if crate::economy::calm(t) || crate::economy::remote(t) {
            1
        } else {
            op.escort_count as i32
        };
        if !armor || strength < tank.price * count {
            return;
        }
        self.race.staging = false;
        self.race.moving = true;
        self.convoy.reset();
        self.convoy.progress = None;
        self.transfer = Some(Journey {
            actor: None,
            vehicle: s.vehicle.to_owned(),
            yard: yard.pos,
            goal: s.pad,
            until: t.w.frame.saturating_add(s.eta as u32 + 896),
            mobile: false,
            issued: None,
            coast: false,
            returning: false,
        });
        a.events.push(if s.relocation.is_some() {
            "yard_relocation"
        } else if a.race.is_some_and(|r| r.focus == Some(r.goal)) {
            "field_contest"
        } else {
            "field_first_yard"
        });
        self.stage(t, a, out);
    }
}

/// Tanks that the book march waits for. The third came a thousand frames
/// later, and by then the first column of the rival stood on the road.
const BRISK: usize = 2;

/// Tanks whose building time covers a refinery.
const LEISURE: usize = 2;

/// Later than this the middle belongs to somebody.
const MARCH: u32 = 9_600;

/// The march that the map book names. Nothing on the way has been seen yet, so
/// only the length of the way and the known guns at its end count.
fn march(t: &Turn, yard: Object, ore: Cell, pad: Cell) -> Option<Site> {
    let vehicle = crate::knowledge::yard_links(yard.code)?.mcv;
    let speed = t.book.get(vehicle, "vehicle", 0, None).speed;
    if speed <= 0 || yard.pos.d(pad) < 18 * 18 {
        return None;
    }
    let eta = travel(yard.pos, pad, speed) * 3 / 2 + 2 * t.book.builds;
    let (enemy, enemy_eta, _) = opposition(t, ore, eta, speed);
    let most = t.policy.knobs.get(P::FieldRaceMaxEscort).clamp(1, 3) as usize;
    let escort = if t.policy.knobs.on("brisk-march") {
        most.min(BRISK)
    } else {
        most
    };
    (enemy < 3000).then_some(Site {
        ore,
        pad,
        share: 0,
        eta,
        enemy_eta,
        opposition: enemy,
        escort,
        vehicle,
        relocation: None,
    })
}

fn advancing(t: &Turn, c: &crate::memory::Contact, ore: Cell) -> bool {
    !c.fixed
        && c.seen == t.w.frame
        && t.book.yard_for(&c.code).is_some()
        && t.intel
            .targets
            .iter()
            .any(|x| x.enemy && x.center() == c.cell && x.object.code == c.code)
        && c.previous.is_some_and(|p| approaching(p, c.cell, ore))
        && c.trail.gap <= 32
}

fn approaching(prev: Cell, now: Cell, goal: Cell) -> bool {
    let dot = (now.0 - prev.0) * (goal.0 - now.0) + (now.1 - prev.1) * (goal.1 - now.1);
    dot > 0 && 2 * i64::from(dot).pow(2) >= i64::from(prev.d(now)) * i64::from(goal.d(now))
}
