//! Moving the only yard is a way of paying for a new mining district.
//! Price the lost construction time before asking operations for an escort.
//! The bid, the submitted pack and an observed new yard are distinct states.
use super::*;
use crate::{knowledge::YardLinks, production::Production};

#[cfg(test)]
mod tests;

const REVIEW: u32 = 192;

#[derive(Clone, Copy, Debug)]
pub(super) struct Quote {
    frame: u32,
    from: Cell,
    cost: i32,
    gain: i64,
    rival: Option<i32>,
    previous: (Option<Cell>, i64),
}

impl Quote {
    pub(super) fn diagnostic(self) -> serde_json::Value {
        serde_json::json!({"frame":self.frame,"from":[self.from.0,self.from.1],
            "downtimeCost":self.cost,"gain":self.gain,"rivalYardEta":self.rival})
    }
}

impl Race {
    pub(in crate::investment) fn matches_yard(&self, t: &Turn, b: Object) -> bool {
        !self.routine()
            || self.site.is_some_and(|s| {
                t.book.yard_for(s.vehicle) == Some(b.code)
                    && b.raw["underConstruction"] != true
                    && b.hp.is_some_and(|v| v > 0)
            })
    }

    // A missing sample leaves the chart intact. Only a survey that removes
    // its last deposit can invalidate a district here.
    pub(in crate::investment) fn depleted(&self, t: &Turn) -> bool {
        self.routine() && !t.map.atlas.authored() && t.map.atlas.fields.is_empty()
    }

    pub(super) fn relocation(&self) -> Option<Quote> {
        self.site?.relocation
    }
}

fn enabled(t: &Turn) -> bool {
    t.policy.redeploy == Some(true)
        && [
            "yard-relocation",
            "expansion",
            "economy",
            "fronts",
            "campaign-search",
        ]
        .iter()
        .all(|k| t.policy.knobs.on(k))
        && !crate::campaign::mobile_mines(t)
        && !t.policy.sealed
}

// A moving rival must actually be approaching the field. An existing
// production district is already a presence, no matter how far its capital.
fn rival_yard(t: &Turn, ore: Cell) -> Option<i32> {
    t.intel
        .knowledge
        .contacts
        .iter()
        .filter_map(|c| {
            if c.fixed {
                return (c.quality >= 60
                    && c.cell.d(ore) <= 14 * 14
                    && matches!(
                        t.book.kind(&c.code),
                        Kind::Factory | Kind::Refinery | Kind::ConYard
                    ))
                .then_some(0);
            }
            if !advancing(t, c, ore) {
                return None;
            }
            let speed = t.book.get(&c.code, &c.category, 0, None).speed;
            // Count the near edge of the construction district. The enemy
            // can deploy short of the ore and still contest its approach.
            let distance = point(c.cell).distance(point(ore));
            (speed > 0).then(|| (distance - 8 * buro_search::SCALE).max(0) / speed + t.book.builds)
        })
        .min()
}

// Value that disappears by waiting one review. A credible rival can close
// this window, but can never increase the realized income in the bid.
fn expiring(gain: i64, later: i64, eta: i32, rival: Option<i32>) -> i64 {
    if rival.is_some_and(|at| eta < at && eta.saturating_add(REVIEW as i32) >= at) {
        gain
    } else {
        (gain - later.max(0)).max(0)
    }
}

struct Depot {
    links: &'static YardLinks,
    price: i32,
    delay: i32,
    speed: i32,
}
impl Depot {
    fn available(t: &Turn, yard: Object, p: &Production) -> Option<Self> {
        let w = t.w;
        let links = crate::knowledge::yard_links(yard.code)?;
        let refinery = t.book.get(links.refinery, "building", 0, None);
        let speed = t.book.get(links.mcv, "vehicle", 0, None).speed;
        let online = |code: &str| {
            w.bases.iter().any(|b| {
                b.code == code
                    && b.hp.is_some_and(|v| v > 0)
                    && b.raw["underConstruction"] != true
                    && b.raw["online"] != false
            })
        };
        if !online(links.factory)
            || !online(links.refinery)
            || !online(yard.code)
            || w.surplus?.saturating_add(refinery.power) < 0
            || speed <= 0
            || t.book.yard_for(links.mcv) != Some(links.yard)
            || t.book.free_unit(links.refinery) != Some(links.worker)
            || !w.actions(yard).any(|o| o["kind"] == "undeploy")
            || !w.offers.iter().any(|o| {
                o["kind"] == "produce" && o["type"] == links.refinery && o["category"] == "building"
            })
            || list(w.view, "production").iter().any(|q| {
                matches!(text(q, "category"), "building" | "defense")
                    || t.book.has_role(text(q, "type"), Role::Mcv)
            })
            || t.book
                .codes_of_role(Role::Mcv)
                .iter()
                .any(|c| p.requested(c))
            || t.book
                .codes_where(|f| f.is_building)
                .iter()
                .any(|c| p.requested(c))
        {
            return None;
        }
        let (price, time) = expansion::cost(t, links.refinery, "building")?;
        Some(Self {
            links,
            price,
            delay: time + t.book.builds,
            speed,
        })
    }

    // Existing workers keep their old jobs. Credit precisely the free
    // harvester and the shorter trips on this finite stock.
    fn margin(
        &self,
        t: &Turn,
        field: Field,
        gate: Cell,
        local: Cell,
        assigned: usize,
        wait: i32,
    ) -> i64 {
        let old = patch(t, self.links.worker, gate, field, 0);
        let next = patch(t, self.links.worker, local, field, self.delay + wait);
        expansion::marginal(next, old, assigned, 1, self.price)
    }

    // What a currently served ore field loses when its next useful
    // refinery starts after the move. An idle building lane can cost zero.
    fn lost(&self, t: &Turn, market: &Investment, wait: i32) -> i32 {
        market
            .dispatch
            .iter()
            .filter_map(|&(at, n)| {
                let f = *market.reserve.live.iter().find(|f| f.pos == at)?;
                let gate =
                    t.w.bases
                        .iter()
                        .filter(|b| b.code == self.links.refinery)
                        .map(|&b| dock(b))
                        .min_by_key(|p| p.d(at))?;
                let gain = |delay| self.margin(t, f, gate, gate, n, delay).max(0);
                Some((gain(0) - gain(wait)).clamp(0, i64::from(i32::MAX)) as i32)
            })
            .max()
            .unwrap_or(0)
    }
}

impl Investment {
    /// One field and one time origin for comparison with a building chain.
    /// Either choice still has to pay for its refinery after gaining access.
    pub(crate) fn relocation_quote(&self, goal: Cell) -> Option<(i32, i32)> {
        let s = self.race.site?;
        let q = s.relocation?;
        (self.race.staging
            && self.transfer.is_none()
            && goal == s.ore
            && self.next_field == Some(goal))
        .then_some((q.cost, s.eta))
    }

    /// A funded construction chain has won the comparison. Release
    /// the staging lock before the economy allocates the building lane.
    pub(crate) fn prefer_chain(&mut self, t: &Turn, a: &mut Activity) {
        if a.extension.prefer_chain && self.race.staging && self.race.routine() {
            self.withdraw_relocation(t.w.frame);
            a.expansion = self.destination.or(self.next_field);
            a.race = None;
            a.events.push("yard_relocation_chain");
        }
    }

    fn assigned_at(&self, p: Cell) -> usize {
        self.dispatch
            .iter()
            .filter(|(at, _)| *at == p)
            .map(|(_, n)| *n)
            .sum()
    }

    pub(in crate::investment) fn propose_relocation(
        &mut self,
        t: &Turn,
        a: &mut Activity,
        p: &Production,
        nav: &mut Navigation,
    ) {
        let w = t.w;
        if !enabled(t)
            || self.race.committed()
            || a.race.is_some()
            || self.race.hold != 0
            || self.race.reconcile_until != 0
            || self.transfer.is_some()
            || self.escort_goal(w.frame).is_some()
            || self.capital() > 0
            || self.bridgehead().is_some()
            || self.selling
            || self.active == 0
            || w.frame < self.cooldown.max(self.race.next_review)
            || self.imminent
            || a.rear_alarm.is_some()
            || t.intel.directive.trade.active()
            || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) != 1
            || w.count_codes(t.book.codes_of_role(Role::Mcv)) != 0
            || self.reserve.live.is_empty()
        {
            return;
        }
        let Some(yard) = w
            .bases
            .iter()
            .copied()
            .find(|b| t.book.kind(b.code) == Kind::ConYard)
        else {
            return;
        };
        // Don't idle the construction lane while a guard is still being built.
        if !w.units.iter().any(|u| {
            TANK.contains(&u.code)
                && u.pos.d(yard.pos) <= crate::operations::ESCORT_RADIUS2
                && !a.occupied.contains(&t.ids.id(*u))
        }) {
            return;
        }
        let Some(depot) = Depot::available(t, yard, p) else {
            return;
        };
        self.race.next_review = w.frame.saturating_add(REVIEW);
        let previous = self.race.skipped.take();
        let best = self
            .reserve
            .live
            .iter()
            .copied()
            .filter_map(|f| {
                if f.cells < 12
                    || previous == Some(f.pos)
                    || !safe_field(t, f.pos)
                    || self.safety.unsafe_field(f.pos)
                    || t.intel.knowledge.avoid(yard.pos, f.pos)
                    || w.bases
                        .iter()
                        .any(|&b| t.book.profile(b).base_normal && b.pos.d(f.pos) <= 14 * 14)
                    || self
                        .remaining(f.pos)
                        .is_none_or(|(_, n, at)| n == 0 || w.frame.saturating_sub(at) > 960)
                {
                    return None;
                }
                let gate = w
                    .bases
                    .iter()
                    .filter(|b| t.book.kind(b.code) == Kind::Refinery)
                    .map(|&b| dock(b))
                    .min_by_key(|p| p.d(f.pos))?;
                if gate.d(f.pos) < 18 * 18 {
                    return None;
                }
                let trip = travel(yard.pos, f.pos, depot.speed) * 5 / 4 + 2 * t.book.builds + 96;
                let margin =
                    |delay| depot.margin(t, f, gate, f.pos, self.assigned_at(f.pos), delay);
                let gain = margin(trip);
                let rival = rival_yard(t, f.pos);
                if gain <= 0 || rival == Some(0) {
                    return None;
                }
                let loss = expiring(gain, margin(trip + REVIEW as i32), trip, rival);
                let score = t
                    .intel
                    .directive
                    .position
                    .expansion(f.pos, gain.saturating_add(loss));
                (score > 0).then_some((score, f, gate, rival))
            })
            .max_by_key(|(score, f, _, _)| (*score, std::cmp::Reverse(f.pos)));
        let Some((_, f, gate, rival)) = best else {
            return;
        };
        // Only one path search candidate per review. A failed route gives
        // the next field a chance before retrying this one.
        self.race.skipped = Some(f.pos);
        let Some(
            site @ Site {
                relocation: Some(q),
                ..
            },
        ) = self.quote_relocation(t, &depot, yard, (f, gate, rival), p, nav)
        else {
            return;
        };
        self.race.skipped = None;
        self.race.site = Some(site);
        self.detail(t, a, site, Some(yard));
        self.next_field = Some(site.ore);
        self.extension_gain = q.gain;
        a.events.push("yard_relocation_bid");
    }

    fn quote_relocation(
        &self,
        t: &Turn,
        d: &Depot,
        yard: Object,
        bid: (Field, Cell, Option<i32>),
        p: &Production,
        nav: &mut Navigation,
    ) -> Option<Site> {
        let (f, gate, rival) = bid;
        let shape = forward::landing_shape(t, yard.code);
        let pad = t
            .map
            .relocation_site(t, f.pos, yard.pos, shape, d.links.refinery)?;
        let car = Object {
            pos: expansion::exit(t, yard, pad)?,
            code: d.links.mcv,
            category: "vehicle",
            ..yard
        };
        let drive = expansion::approach(t, nav, car, pad, d.speed)?;
        let trip = drive.saturating_mul(5) / 4;
        let deploy = 2 * t.book.builds + 96;
        let eta = trip + deploy;
        if eta >= t.policy.knobs.get(P::FieldRaceMaxEta)
            || t.intel.knowledge.avoid(car.pos, pad)
            || danger(t, pad) > 0
            || !expansion::connected(t, nav, car, pad, f.pos)
        {
            return None;
        }
        let budget = p.forecast(t, (eta + d.delay) as u32);
        if budget.stalled != 0 || budget.shortfall > 0 || budget.free < d.price {
            return None;
        }
        let tank = t.book.get(d.links.tank, "vehicle", 0, None);
        let (enemy, estimate, prior) = opposition(t, f.pos, eta, tank.speed.max(d.speed));
        let intercept = forward::interceptor(t, pad, t.book.profile(car))
            .map_or(i32::MAX, |v| v.1)
            .min(rival.unwrap_or(i32::MAX));
        let cost = d.lost(t, self, eta);
        let gain = d.margin(t, f, gate, pad, self.assigned_at(f.pos), eta);
        let case = MoveCase {
            gain,
            lost: i64::from(cost) + enemy + prior / 20,
            travel: trip,
            deploy,
            support: 0,
            intercept,
            admitted: true,
            site: true,
            extension: true,
        };
        if !case.worthwhile() {
            return None;
        }
        let escort = 1 + (enemy / i64::from(price(tank).max(500))) as usize;
        if escort > t.policy.knobs.get(P::FieldRaceMaxEscort).max(0) as usize {
            return None;
        }
        let quote = Quote {
            frame: t.w.frame,
            from: yard.pos,
            cost,
            gain,
            rival,
            previous: (self.next_field, self.extension_gain),
        };
        Some(Site {
            ore: f.pos,
            pad,
            share: 0,
            eta,
            enemy_eta: estimate.min(intercept),
            opposition: enemy,
            escort,
            vehicle: d.links.mcv,
            relocation: Some(quote),
        })
    }

    /// A rendezvous alone does not fund a move. The detachment planner
    /// draws from the current allocation, before checking its actual roster.
    pub(in crate::investment) fn can_stage(&self, t: &Turn, a: &Activity) -> bool {
        let op = &t.intel.directive.operation;
        if op.recall || op.escort.is_none() {
            return false;
        }
        let Some(q) = self.race.relocation() else {
            return true;
        };
        enabled(t)
            && q.frame == t.w.frame
            && !self.imminent
            && !self.selling
            && !t.intel.directive.trade.active()
            && op.rush_defense.is_none()
            && a.rear_alarm.is_none()
            && op.escort == Some(q.from)
            && op.tank.is_some()
            && op.allocation.now.escort > 0
    }

    pub(super) fn permit_relocation(&self, t: &Turn, a: &Activity, out: &Plan) -> bool {
        let Some(q) = self.race.relocation() else {
            return false;
        };
        self.can_stage(t, a)
            && !a.extension.prefer_chain
            && !out.iter().any(|(_, i)| {
                let Intent::Offered(x) = i else { return false };
                match text(x, "kind") {
                    "produce" | "place" | "resume" | "cancel" | "pause" => {
                        matches!(text(x, "category"), "building" | "defense")
                            || t.book.facts(text(x, "type")).is_building
                    }
                    "sell" | "undeploy" | "repair" => {
                        t.w.bases
                            .iter()
                            .any(|b| b.pos == q.from && b.id == text(x, "unit"))
                    }
                    _ => false,
                }
            })
    }

    pub(in crate::investment) fn withdraw_relocation(&mut self, now: u32) {
        if let Some(q) = self.race.relocation() {
            if q.frame == now {
                (self.next_field, self.extension_gain) = q.previous;
            }
            self.race.staging = false;
            self.race.target = None;
            self.race.site = None;
        }
    }

    // Return command ownership to Construction before it runs. It can
    // deploy on a legal current pad or clear and reposition on the next one.
    pub(in crate::investment) fn recheck_relocation(&mut self, t: &Turn, a: &mut Activity) {
        let Some(s) = self.race.site.filter(|s| s.relocation.is_some()) else {
            return;
        };
        let w = t.w;
        if !self.race.moving {
            if self.race.depleted(t)
                || self.race.hold > 0
                    && (w.frame >= self.race.hold
                        || !w
                            .bases
                            .iter()
                            .any(|b| self.race.matches_yard(t, *b) && b.pos.d(s.pad) <= 36))
            {
                self.race.cancel();
            } else if self.race.hold == 0 && self.race.reconcile_until == 0 {
                self.race.site = None;
            }
            return;
        }
        let Some(j) = &self.transfer else { return };
        let Some(u) = j.driver(t) else {
            return;
        };
        let id = t.ids.id(u);
        if a.deploying.turning(id) {
            return;
        }
        let stalled = self.convoy.progress.is_some_and(|(who, goal, was, at)| {
            who == id
                && goal == s.pad
                && cells(u.pos, goal) >= cells(was, goal)
                && w.frame.saturating_sub(at) >= 512
        });
        if !enabled(t)
            || self.race.depleted(t)
            || self.imminent
            || self.active == 0
            || stalled
            || danger(t, s.pad) > 0
            || rival_yard(t, s.ore) == Some(0)
            || t.intel.knowledge.avoid(u.pos, s.pad)
            || self.remaining(s.ore).is_some_and(|(left, _, _)| left == 0)
        {
            self.race.cancel();
            self.transfer = None;
            self.destination = None;
            self.convoy.reset();
            self.cooldown = w.frame.saturating_add(1280);
            a.interrupted += 1;
            a.events.push("yard_relocation_stop");
        }
    }
}
