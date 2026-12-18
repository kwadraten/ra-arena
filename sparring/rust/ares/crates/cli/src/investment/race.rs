//! One-shot opening race for a large, developable share of the map's ore.
//! Only a visible inward MCV track can authorize liquidation.
use super::*;
use crate::navigation::Navigation;
use crate::params::P;
#[cfg(test)]
mod tests;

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
}

#[derive(Default)]
pub(super) struct Race {
    site: Option<Site>,
    check: u32,
    pub(super) moving: bool,
    done: bool,
    reconcile_until: u32,
    hold: u32,
    rush: u32,
    pending: bool,
    target: Option<Cell>,
    staging: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RaceOrders {
    pub goal: Cell,
    pub focus: Option<Cell>,
    pub escort: Option<Cell>,
    pub scout: bool,
    pub all_in: bool,
}

impl Race {
    pub(super) fn committed(&self) -> bool {
        self.moving || self.staging || self.pending || self.rush > 0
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
            "shareBps":s.share,"eta":s.eta,"enemyEta":s.enemy_eta,"opposition":s.opposition,
            "escort":s.escort,"moving":self.moving,"staging":self.staging,"hold":self.hold,"rush":self.rush,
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
    for x in [-6, 0, 6] {
        for y in [-6, 0, 6] {
            if x == 0 && y == 0 {
                continue;
            }
            let p = Cell(pad.0 + x - 1, pad.1 + y - 1);
            if t.map.surface(p).map(|v| v.1) == z && t.map.buildable(t.w, p, (4, 4)) {
                plots += 1;
            }
        }
    }
    plots >= 3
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
            if !t.intel.directive.operation.connected(exit, pad) {
                continue;
            }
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
                    },
                ));
            }
        }
        bids.into_iter().max_by_key(|b| b.0).map(|b| b.1)
    }

    pub fn field_staging(&self) -> bool {
        self.race.staging || self.race.moving
    }
    pub fn field_rush(&self) -> bool {
        self.race.pending || self.race.rush > 0
    }
    pub fn field_depot(&self) -> Option<Cell> {
        self.race.site.filter(|_| self.race.hold > 0).map(|s| s.ore)
    }

    pub(super) fn plan_race<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        nav: &mut Navigation,
    ) {
        let w = t.w;
        let now = w.frame;
        self.race.staging = false;
        if !t.policy.knobs.on("field-race")
            || !t.policy.knobs.on("expansion")
            || !t.map.has_terrain()
        {
            return;
        }
        if now >= self.race.hold {
            self.race.hold = 0;
        }
        if now >= self.race.rush {
            self.race.rush = 0;
        }
        if self.race.pending && self.sale.is_none() {
            self.race.pending = false;
            if w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0
                && a.events
                    .iter()
                    .any(|s| matches!(*s, "yard_absent" | "yard_absent_cash_up"))
            {
                self.race.done = true;
                self.race.rush = now + 3600;
                a.events.push("field_rush_confirmed");
            }
        }
        let yard = w
            .bases
            .iter()
            .find(|u| t.book.kind(u.code) == Kind::ConYard)
            .copied();
        if self.race.reconcile(now, yard.map(|b| b.pos)) {
            a.events.push("field_late_deployment");
            a.verified += 1;
        }
        if !self.race.moving && !self.race.done && !self.race.pending {
            if now > 6400
                || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) != 1
                || self.transfer.is_some()
                || self.imminent
                || w.count_codes(t.book.codes_of_role(Role::Mcv)) > 0
                || now < self.cooldown
                || t.intel.directive.trade.active()
                || t.intel.directive.operation.cut_off()
            {
                return;
            }
            let Some(base) = yard else {
                return;
            };
            if now >= self.race.check {
                self.race.site = self.field_bid(t, base, nav);
                self.race.check = now + 192;
            }
        } else if self.race.done && self.race.hold == 0 && self.race.rush == 0 {
            return;
        }
        let Some(s) = self.race.site else {
            return;
        };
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
            !c.fixed
                && c.seen == now
                && t.book.yard_for(&c.code).is_some()
                && t.intel
                    .targets
                    .iter()
                    .any(|x| x.enemy && x.center() == c.cell && x.object.code == c.code)
                && c.previous.is_some_and(|p| approaching(p, c.cell, s.ore))
                && c.trail.gap <= 32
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
            all_in: false,
        };
        if !self.race.moving && !self.race.done && !self.race.pending {
            let Some(yard) = yard else {
                return;
            };
            let ready = w.count_codes(t.book.codes_of_kind(Kind::Factory)) > 0
                && w.count_codes(t.book.codes_of_kind(Kind::Refinery)) > 0
                && self.active > 0;
            if !ready {
                orders.scout = true;
                orders.goal = s.ore;
                a.race = Some(orders);
                return;
            }
            let power = w
                .surplus
                .is_some_and(|p| p - output(t.book.profile(yard), yard) >= 0);
            let idle = !list(w.view, "production")
                .iter()
                .any(|q| matches!(text(q, "category"), "building" | "defense"));
            if post.is_none()
                && let Some(c) = incoming
                && power
                && w.count_codes(t.book.codes_of_kind(Kind::Barracks)) > 0
                && t.book.refund(t.book.profile(yard)).is_some_and(|v| v > 0)
                && let Some(sell) = w.actions(yard).find(|a| a["kind"] == "sell")
                && intercept(t, c, s, yard)
            {
                self.race.pending = true;
                self.selling = true;
                a.events.push("field_sell_intercept");
                out.push((252, Intent::Offered(sell)));
            } else if t.policy.redeploy == Some(true) {
                self.race.staging = true;
                if idle
                    && w.count(TANK) >= s.escort
                    && w.actions(yard).any(|a| a["kind"] == "undeploy")
                {
                    self.race.moving = true;
                    self.convoy.reset();
                    self.transfer = Some(Journey {
                        actor: None,
                        vehicle: s.vehicle.to_owned(),
                        yard: yard.pos,
                        goal: s.pad,
                        until: now + s.eta as u32 + 896,
                        mobile: false,
                        issued: None,
                        coast: false,
                    });
                    a.events.push(if post.is_some() {
                        "field_contest"
                    } else {
                        "field_first_yard"
                    });
                }
            } else {
                return;
            }
        }
        if self.field_rush() {
            orders.all_in = true;
            orders.goal = self.race.target.unwrap_or_else(|| {
                // Once the column reaches a visibly cleared field, pursue
                // remaining production rather than waiting on the ore.
                if t.map.visible(s.ore)
                    && w.units
                        .iter()
                        .any(|u| TANK.contains(&u.code) && u.pos.d(s.ore) < 144)
                {
                    knowledge
                        .contacts
                        .iter()
                        .filter(|c| {
                            c.fixed && matches!(t.book.kind(&c.code), Kind::ConYard | Kind::Factory)
                        })
                        .min_by_key(|c| c.cell.d(s.ore))
                        .map(|c| c.cell)
                        .or(t.map.atlas.opposite)
                        .unwrap_or(s.ore)
                } else {
                    s.ore
                }
            });
        } else if self.race.moving {
            orders.escort = w
                .units
                .iter()
                .find(|u| u.code == s.vehicle)
                .map(|u| u.pos)
                .or_else(|| yard.map(|u| u.pos))
                .filter(|p| p.d(s.pad) > 49);
            if let Some(p) = post {
                orders.goal = p;
            }
        } else if let Some(p) = post {
            orders.goal = p;
        }
        if !self.imminent || self.race.moving {
            a.race = Some(orders);
        }
    }
}

fn approaching(prev: Cell, now: Cell, goal: Cell) -> bool {
    let dot = (now.0 - prev.0) * (goal.0 - now.0) + (now.1 - prev.1) * (goal.1 - now.1);
    dot > 0 && 2 * i64::from(dot).pow(2) >= i64::from(prev.d(now)) * i64::from(goal.d(now))
}

fn intercept(t: &Turn, c: &crate::memory::Contact, s: Site, yard: Object) -> bool {
    let tank = crate::knowledge::mcv_tank(s.vehicle)
        .unwrap_or_else(|| crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri).tank);
    let stats = t.book.get(tank, "vehicle", 0, None);
    if t.book.requires(tank, yard.code) || stats.speed <= 0 || stats.price <= 0 {
        return false;
    }
    let moving = travel(c.cell, s.ore, t.book.get(&c.code, "vehicle", 0, None).speed);
    let first =
        t.w.units
            .iter()
            .filter(|u| TANK.contains(&u.code))
            .map(|&u| travel(u.pos, s.ore, t.book.profile(u).speed))
            .min();
    let build = t.book.duration(stats, 1).unwrap_or(900);
    let Some(factory) =
        t.w.bases
            .iter()
            .filter(|b| t.book.kind(b.code) == Kind::Factory)
            .min_by_key(|b| b.pos.d(s.ore))
    else {
        return false;
    };
    let eta = first.unwrap_or_else(|| build + travel(factory.pos, s.pad, stats.speed));
    let (screen, _, _) = opposition(t, s.ore, eta, stats.speed);
    // The first wave can also catch a yard during its build-up and
    // initial refinery cycle. Do not sell into an established screen.
    eta <= moving + 2 * build + t.book.builds && screen <= i64::from(stats.price) * 2
}
