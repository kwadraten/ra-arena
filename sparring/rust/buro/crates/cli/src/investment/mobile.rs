//! A slave mine temporarily changes type while looking for fresh ore.
//! Charge a convoy as capital once. Only the deployed crew supplies a load.
use super::*;
use crate::knowledge::YURI_LINKS as LINKS;

#[derive(Default)]
pub(super) struct Mines {
    orders: BTreeMap<Actor, Delivery>,
    retry: BTreeMap<Cell, u32>,
    transit: BTreeMap<Actor, (Cell, u32)>,
    pub(super) ready: usize,
    deployed: usize,
    pub(super) installed: usize,
    pub(super) enabled: bool,
    pub(super) cycle: Option<(i32, i32)>,
}

impl Mines {
    pub(super) fn observe(&mut self, t: &Turn, a: &mut Activity) {
        let b = &t.book.mines;
        self.enabled = t.policy.knobs.on("slave-mining") && b.convertible;
        self.ready = 0;
        self.installed = 0;
        self.cycle = None;
        self.deployed = 0;
        if !self.enabled {
            self.transit.clear();
            self.orders.clear();
            self.retry.clear();
            return;
        }
        let now = t.w.frame;
        if t.ids.elapsed == 0 || t.ids.elapsed > 192 {
            self.transit.clear();
            self.orders.clear();
        }
        self.retry.retain(|_, until| now < *until);
        self.orders.retain(|id, j| {
            if t.ids
                .get(*id)
                .is_some_and(|u| u.code == LINKS.worker && u.hp != Some(0))
            {
                return true;
            }
            if t.w
                .bases
                .iter()
                .any(|b| b.code == LINKS.refinery && b.pos.d(j.site) <= 100)
            {
                a.events.push("slave_mine_site_observed");
            }
            false
        });
        self.transit.retain(|id, _| {
            t.ids
                .get(*id)
                .is_some_and(|u| u.code == LINKS.worker && u.hp != Some(0))
        });
        // A fresh deployment may sit still during a recall/kick. Never give a
        // stopped mobile mine an indefinite lease on an emergency replacement.
        let grace = b
            .wake_delay
            .saturating_add(t.book.builds.max(0) as u32)
            .clamp(384, 1800);
        for (&id, u) in t
            .ids
            .units
            .iter()
            .filter(|(_, u)| u.code == LINKS.worker && u.hp != Some(0))
        {
            let track = self.transit.entry(id).or_insert((u.pos, now));
            if track.0 != u.pos {
                *track = (u.pos, now);
            }
            if now.saturating_sub(track.1) < grace {
                self.ready += 1;
            }
        }
        self.deployed =
            t.w.bases
                .iter()
                .filter(|u| u.code == LINKS.refinery && u.hp != Some(0))
                .count();
        self.installed = self.deployed + self.transit.len();
        if self.ready > 0 {
            a.events.push("mine_relocating");
        }
        if self.transit.len() > self.ready {
            a.events.push("mine_stalled");
        }
    }

    pub(super) fn diagnostic(&self) -> Option<serde_json::Value> {
        (self.enabled && self.installed>0).then(||serde_json::json!({
            "deployed":self.deployed,"moving":self.ready,"stalled":self.transit.len()-self.ready,
            "payloadAndPeriod":self.cycle,"routes":self.orders.values().map(|d|[d.site.0,d.site.1]).collect::<Vec<_>>()
        }))
    }

    /// Each independently deployed refinery may service only one worker group.
    /// Sharing the same field does not multiply its remaining stock.
    pub(super) fn chart(&mut self, t: &Turn, fields: &[Field], served: &mut Vec<Cell>) {
        let scan = t.book.mines.work_radius;
        let mut periods = Vec::new();
        for b in
            t.w.bases
                .iter()
                .filter(|b| b.code == LINKS.refinery && b.hp != Some(0))
                .take(12)
        {
            let Some((d, _, f)) = fields
                .iter()
                .filter(|f| f.cells > 0)
                .map(|f| (cells(dock(*b), f.pos), f.pos, f))
                .filter(|&(d, _, _)| d <= scan)
                .min_by_key(|&(d, pos, _)| (d, pos))
            else {
                continue;
            };
            if !served.contains(&f.pos) {
                served.push(f.pos);
            }
            if let Some((payload, period)) = t.book.mine_cycle(d) {
                let worth = payload_value(t, *f, payload);
                if worth > 0 {
                    periods.push((worth, period));
                }
            }
        }
        // Estimate the representative operating period, keeping a fallback for
        // fields whose centre is outside the radius of nearby mineable cells.
        periods.sort_unstable_by_key(|&(load, period)| i64::from(load) * 3600 / i64::from(period));
        self.cycle = periods.get(periods.len() / 2).copied();
    }
}

impl Investment {
    /// A factory-built mine must leave the bay, travel, then deploy.
    pub(super) fn mobile_delay(&self, t: &Turn) -> Option<i32> {
        let speed = t.book.get(LINKS.worker, "vehicle", 0, None).speed;
        if !self.mines.enabled || speed <= 0 || t.book.mines.long_scan <= 0 {
            return None;
        }
        let first =
            t.w.bases
                .iter()
                .filter(|b| b.code == LINKS.factory && b.hp != Some(0))
                .take(8)
                .filter_map(|b| {
                    self.reserve
                        .live
                        .iter()
                        .filter(|f| f.cells >= 4)
                        .map(|f| (cells(b.pos, f.pos), f.pos))
                        .filter(|&(d, _)| d <= t.book.mines.long_scan)
                        .filter(|&(_, p)| t.intel.directive.operation.connected(b.pos, p))
                        .min()
                        .filter(|&(_, p)| {
                            danger(t, p) == 0
                                && !self.safety.unsafe_field(p)
                                && !t.intel.knowledge.avoid(b.pos, p)
                                && !t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
                        })
                        .map(|(d, _)| d)
                })
                .min()?;
        Some(128 + t.book.builds.clamp(0, 3000) + first * 256 / speed)
    }

    /// The alternate PROC prerequisite is separate from eventual earnings.
    pub fn procurement_sites(&self, t: &Turn) -> usize {
        t.w.count_codes(t.book.codes_of_kind(Kind::Refinery))
            + if t.book.mines.alternate {
                self.mines.ready
            } else {
                0
            }
    }

    pub fn slave_budget(&self, t: &Turn) -> Option<(usize, i64)> {
        if !self.mines.enabled {
            return None;
        }
        let (payload, period) = self.mines.cycle.or_else(|| {
            t.book
                .mine_cycle((t.book.mines.short_scan / 2).max(1))
                .map(|(qty, period)| (qty.saturating_mul(t.book.ore), period))
        })?;
        Some((
            self.mines.deployed,
            i64::from(payload.max(0)) * 3600 / i64::from(period),
        ))
    }

    /// The building and vehicle queues can deliver the same income stream.
    /// Allow both only for two independently funded, stock-limited investments.
    pub fn mine_choice<'a>(
        &self,
        t: &Turn,
        offers: impl Iterator<Item = (u8, &'a str)>,
    ) -> Option<&'a str> {
        if !self.mines.enabled {
            return None;
        }
        let mine = |code: &str| code == LINKS.worker || code == LINKS.refinery;
        if list(t.w.view, "production")
            .iter()
            .any(|q| mine(text(q, "type")))
            || self.mines.ready > 0 && self.mines.deployed == 0 && t.book.mines.alternate
        {
            return Some("");
        }
        if self.second_income_order().is_some() {
            return None;
        }
        let chosen = self.income_order();
        offers
            .filter(|&(_, code)| mine(code))
            .max_by_key(|&(priority, code)| {
                (
                    priority >= 240,
                    chosen == Some(code),
                    priority,
                    code == LINKS.refinery,
                )
            })
            .map(|(_, code)| code)
    }
}

pub(super) fn payload_value(t: &Turn, field: Field, amount: i32) -> i32 {
    let (ore, gems) = volume(&t.map.atlas, field);
    let stock = ore + gems;
    if stock <= 0 {
        return 0;
    }
    let funds = ore * i64::from(t.book.ore) + gems * i64::from(t.book.gems);
    (funds.saturating_mul(i64::from(amount.max(0))) / stock).clamp(0, 1_000_000) as i32
}

/// A purchase must pay for the vehicle over its whole working horizon.
/// A paid spare crew can move again when a small gem seam runs out. For
/// that choice give more weight to receipts during the first half.
fn proceeds(delay: i32, period: i32, stock: i64, price: i64, spare: bool) -> i64 {
    let revenue = |horizon: i32| i64::from((horizon - delay).max(0) / period).min(stock) * price;
    let full = revenue(7200);
    if spare {
        (full + 3 * revenue(3600)) / 4
    } else {
        full
    }
}

#[cfg(test)]
#[test]
fn only_a_spare_crew_prices_early_gems_ahead_of_a_deep_seam() {
    // Four gem loads pay more before the second factory comes online.
    // Across a full purchase horizon, the nearer ore is worth more.
    let gems = |spare| proceeds(600, 700, 4, 1000, spare);
    let ore = |spare| proceeds(160, 700, 20, 500, spare);
    assert!(gems(true) > ore(true));
    assert!(gems(false) < ore(false));
    assert!(proceeds(3300, 700, 4, 1000, true) < ore(true));
    assert_eq!(proceeds(160, 700, 0, 1000, true), 0);
}

#[derive(Clone, Copy)]
struct Delivery {
    site: Cell,
    until: u32,
    sent: Option<(u32, bool)>,
    pending: Option<bool>,
}

impl Mines {
    pub(super) fn receipts(&mut self, t: &Turn, issued: &[String]) {
        for (id, j) in &mut self.orders {
            let (Some(terminal), Some(u)) = (j.pending.take(), t.ids.get(*id)) else {
                continue;
            };
            let accepted = if terminal {
                t.w.actions(u).any(|o| {
                    (o["kind"] == "deploy"
                        || o["kind"] == "harvest" && Cell::at(o).is_some_and(|p| p.d(j.site) <= 64))
                        && issued.iter().any(|token| o["id"] == *token)
                })
            } else {
                issued.iter().any(|token| {
                    let mut fields = token.split(':').skip(2);
                    matches!(fields.next(), Some("march" | "march_path"))
                        && fields.next() == Some(u.id)
                })
            };
            if accepted {
                j.sent = Some((t.w.frame, terminal));
            }
        }
    }
}

impl Investment {
    // A mobile mine takes no yard with it. Score only the worker cycles
    // possible after arrival, without any lane-control or build-radius credit.
    fn mine_destinations(
        &self,
        t: &Turn,
        from: Cell,
        actor: Option<Actor>,
        delay: i32,
    ) -> Vec<(i64, Cell)> {
        let speed = t.book.get(LINKS.worker, "vehicle", 0, None).speed;
        let Some((payload, period)) = t.book.mine_cycle(2) else {
            return vec![];
        };
        if speed <= 0 {
            return vec![];
        }
        let spare = actor.is_some() && self.mines.deployed > 0 && crate::campaign::mobile_mines(t);
        let mut sites = Vec::new();
        for &f in &self.reserve.live {
            let q = f.pos;
            if f.cells < 5
                || self.safety.unsafe_field(q)
                || self.mines.retry.contains_key(&q)
                || self
                    .mines
                    .orders
                    .iter()
                    .any(|(id, j)| Some(*id) != actor && j.site.d(q) < 64)
                || t.w.bases.iter().any(|b| {
                    b.code == LINKS.refinery && b.pos.d(q) <= t.book.mines.short_scan.max(3).pow(2)
                })
                || t.intel.knowledge.avoid(from, q)
                || danger(t, q) > 0
                || t.intel
                    .directive
                    .operation
                    .ownership(q)
                    .is_some_and(|(_, risk)| risk > 450)
                || !t.intel.directive.operation.connected(from, q)
                || t.intel
                    .knowledge
                    .contacts
                    .iter()
                    .any(|c| c.fixed && c.quality >= 50 && q.d(c.cell) < 196)
            {
                continue;
            }
            let eta = travel(from, q, speed);
            let (ore, gems) = volume(&t.map.atlas, f);
            let revenue = proceeds(
                delay + eta + t.book.builds,
                period,
                (ore + gems) / i64::from(payload),
                i64::from(payload_value(t, f, payload)),
                spare,
            );
            // Penalize time away from the home economy, and prefer fields
            // away from the nearest opponent when operating in close quarters.
            let mut value = revenue - i64::from(eta / 4);
            if let Some(s) = t.intel.directive.position.ratings.get(&q) {
                value = value * (100 + i64::from(s.direction.min(0))) / 100;
            }
            if value > 0 {
                sites.push((value, q))
            }
        }
        sites.sort_by_key(|&(v, p)| (std::cmp::Reverse(v), p));
        sites
    }

    pub(super) fn mobile_fields<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        nav: &mut crate::navigation::Navigation,
        production: &crate::production::Production,
    ) {
        let w = t.w;
        if !self.mines.enabled || !t.policy.knobs.on("expansion") || !t.policy.knobs.on("economy") {
            self.mines.orders.clear();
            return;
        }
        let now = w.frame;
        let speed = t.book.get(LINKS.worker, "vehicle", 0, None).speed;
        if speed <= 0 {
            return;
        }
        // Buy a separate crew only for profitable unserved stock. Factory
        // exit time and mining radius are independent of the MCV build chain.
        if self.mines.deployed > 0
            && self.mines.installed == self.mines.deployed
            && self.active < self.desired
            && !self.imminent
            && !self.selling
            && self.recovering().is_none()
            && self.request.is_none()
            && self.transfer.is_none()
            && !t.intel.directive.trade.active()
            && w.count(TANK) >= 2
            && w.surplus.is_some_and(|s| s >= 0)
            && !list(w.view, "production").iter().any(|o| {
                let code = text(o, "type");
                code == LINKS.worker || code == LINKS.refinery
            })
            && w.offers
                .iter()
                .any(|o| o["kind"] == "produce" && o["type"] == LINKS.worker)
            && let Some(price) = production.quote(t, LINKS.worker, "vehicle")
            && production.forecast(t, 384).free.min(w.cash.unwrap_or(0)) >= price + 900
            && let Some(build) = t
                .book
                .duration(t.book.get(LINKS.worker, "vehicle", 0, None), 1)
            && let Some(factory) = w.bases.iter().find(|b| b.code == LINKS.factory)
            && let Some(&(gain, p)) = self
                .mine_destinations(t, factory.pos, None, build + 128)
                .first()
            && gain > i64::from(price + 400)
            && (t.map.visible(p) || t.map.has_terrain())
        {
            self.request = Some((235, LINKS.worker));
            a.events.push("slave_mine_invest");
        }
        for (&id, &u) in t
            .ids
            .units
            .iter()
            .filter(|(_, u)| u.code == LINKS.worker)
            .take(12)
        {
            if a.occupied.contains(&id) {
                continue;
            }
            let prior = self.mines.orders.get(&id).copied();
            let sites = self.mine_destinations(t, u.pos, Some(id), 0);
            if let Some(j) = prior
                && (now >= j.until
                    || !sites.iter().any(|&(_, q)| q == j.site)
                    || u.hp.is_some_and(|hp| hp < 45)
                    || danger(t, u.pos) > 0)
            {
                self.mines.orders.remove(&id);
                a.events.push(if now >= j.until {
                    "slave_mine_timeout"
                } else if u.hp.is_some_and(|hp| hp < 45) || danger(t, u.pos) > 0 {
                    "slave_mine_threat"
                } else {
                    "slave_mine_field_lost"
                });
                self.mines.retry.insert(j.site, now.saturating_add(480));
                if j.sent.is_some()
                    && u.can("march")
                    && w.view["exploredTerrain"].is_array()
                    && u.pos.d(w.home) > 100
                    && !t.intel.knowledge.avoid(u.pos, w.home)
                {
                    out.push((225, Intent::Route(u, w.home, false)));
                    a.occupied.insert(id);
                } else if j.sent.is_some() && u.can("stop") {
                    out.push((221, Intent::Stance(u, "stop")));
                    a.occupied.insert(id);
                }
                a.events.push("slave_mine_abort");
                continue;
            }
            if u.hp.is_some_and(|hp| hp < 45) || danger(t, u.pos) > 0 {
                continue;
            }
            let Some(goal) = prior.map(|j| j.site).or_else(|| sites.first().map(|s| s.1)) else {
                continue;
            };
            let radius = t.book.mines.short_scan.clamp(2, 8);
            let near = u.pos.d(goal) <= radius * radius;
            let direct = w
                .actions(u)
                .filter(|o| o["kind"] == "harvest")
                .filter_map(|o| {
                    let p = Cell::at(o)?;
                    let rich = w.ore_at(p)?;
                    (p.d(goal) <= 64 && danger(t, p) == 0 && !t.intel.knowledge.avoid(u.pos, p))
                        .then_some(((!rich, p.d(goal), p), o))
                })
                .min_by_key(|o| o.0)
                .map(|o| o.1);
            let deploy = near
                && w.ores
                    .iter()
                    .any(|(p, _)| p.d(goal) <= 64 && p.d(u.pos) <= radius * radius);
            let terminal = direct.or_else(|| {
                deploy
                    .then(|| w.actions(u).find(|o| o["kind"] == "deploy"))
                    .flatten()
            });
            let done = terminal.is_some();
            if prior.and_then(|j| j.sent).is_some_and(|(f, was_terminal)| {
                let elapsed = now.saturating_sub(f);
                let progressing = self
                    .mines
                    .transit
                    .get(&id)
                    .is_some_and(|&(_, last)| last > f && now.saturating_sub(last) <= 96);
                (was_terminal && elapsed < 320)
                    || (!done && (elapsed < 192 || progressing && elapsed < 640))
            }) {
                a.occupied.insert(id);
                continue;
            }
            let mut eta = travel(u.pos, goal, speed);
            let order = if let Some(o) = terminal {
                Intent::Offered(o)
            } else {
                if !u.can("march") || !w.view["exploredTerrain"].is_array() || u.pos.d(goal) < 4 {
                    continue;
                }
                let Some(duration) = super::expansion::approach(t, nav, u, goal, speed) else {
                    if nav.last == crate::navigation::RouteStatus::Blocked {
                        self.mines.retry.insert(goal, now.saturating_add(256));
                    }
                    continue;
                };
                eta = duration;
                Intent::Route(u, goal, false)
            };
            let j = self.mines.orders.entry(id).or_insert(Delivery {
                site: goal,
                until: now.saturating_add((eta * 2 + 960).clamp(960, 7200) as u32),
                sent: None,
                pending: None,
            });
            j.pending = Some(done);
            a.occupied.insert(id);
            out.push((198, order));
            a.events.push(if done {
                "slave_mine_work"
            } else {
                "slave_mine_route"
            });
        }
    }
}
