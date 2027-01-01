//! Price only current legal production offers. The strategic and tactical
//! layers still nominate products. The beam decides which queues can overlap.
use super::*;
use crate::{combat::Activity, production::Production};
use buro_strategy::production::{self, Item, LANES, Ledger, Terms};
use serde_json::{Value, json};
use std::cmp::Reverse;
mod response;
const CATEGORIES: [&str; LANES] = [
    "building", "vehicle", "infantry", "defense", "aircraft", "naval",
];

pub(super) fn repair_reserve(turn: &Turn) -> i32 {
    turn.w
        .bases
        .iter()
        .filter(|b| {
            b.hp.is_some_and(|hp| hp < 95) && crate::emergency::importance(turn.book, b.code) >= 3
        })
        .map(|&b| {
            let s = turn.book.profile(b);
            if !s.click_repair {
                return 0;
            }
            crate::emergency::installment(turn.book, s)
                .saturating_mul(8)
                .clamp(30, 120)
        })
        .max()
        .unwrap_or(0)
}

/// Index legal actions once, retaining the engine's first offer on a tie.
/// The solver only sees the numeric quotation at each candidate index.
pub(super) struct Offers<'a, 'p> {
    actions: std::collections::BTreeMap<&'a str, &'a Value>,
    production: &'p Production,
    response: response::Routes,
    pub(super) policy: EconomyPolicy,
}
impl<'a, 'p> Offers<'a, 'p> {
    pub(super) fn read(w: &World<'a>, policy: EconomyPolicy, production: &'p Production) -> Self {
        let mut actions = std::collections::BTreeMap::new();
        for &action in &w.offers {
            if action["kind"] == "produce" {
                actions.entry(text(action, "type")).or_insert(action);
            }
        }
        Self {
            actions,
            policy,
            production,
            response: response::Routes::default(),
        }
    }
    pub(super) fn screen(&mut self, space: &crate::airsea::Airspace) {
        self.actions.retain(|code, _| space.admits(code));
    }
    pub(super) fn get(&self, code: &str) -> Option<&'a Value> {
        self.actions.get(code).copied()
    }
}

fn oil_income(t: &Turn) -> bool {
    t.w.bases.iter().any(|&b| {
        if b.hp == Some(0) || t.book.kind(b.code) != Kind::Oil {
            return false;
        }
        let s = t.book.profile(b);
        s.frequency > 0 && s.income > 0
    })
}

/// Defer only the scouting nomination, before requests for the same soldier
/// merge. A proposed port cannot prove that the coast has been found.
pub(super) fn defer_scout(t: &Turn, a: &Activity, p: &Production, code: &str) -> bool {
    let dock = |q: &Value| {
        let port = text(q, "type");
        q["category"] == "building"
            && t.book.kind(port) == Kind::Dock
            && match text(q, "state") {
                "building" => {
                    num(q, "progress").is_some_and(|n| (1..100).contains(&n))
                        && p.ready_in(t, port, "building").is_some_and(|left| left > 0)
                }
                "ready" => {
                    t.w.offers
                        .iter()
                        .any(|o| o["kind"] == "place" && o["type"] == port)
                }
                _ => false,
            }
    };
    t.policy.megawealth()
        && !oil_income(t)
        && (t
            .w
            .bases
            .iter()
            .any(|b| b.hp != Some(0) && t.book.kind(b.code) == Kind::Dock)
            || list(t.w.view, "production").iter().any(dock))
        && crate::airsea::outing::opening_survey(t, a)
        && a.covers_hunt(t, code)
}

/// Megawealth constrains the same scheduler as the other modes. It can
/// reserve an engineer's wage but never picks or charges a queue itself.
struct Wealth {
    cash: i32,
    held: i32,
    claim: bool,
    ferry: bool,
    income: bool,
    first_crossing: bool,
}
fn wealth(
    t: &Turn,
    m: &Investment,
    p: &Production,
    a: &Activity,
    relay: &crate::relay::Requests,
    requests: &mut [Request],
    cash: i32,
) -> Wealth {
    let jobs = if relay.staging {
        0
    } else {
        a.assessment.oil_jobs
    };
    let transport = relay.engineer
        || a.colony
            .need
            .as_ref()
            .is_some_and(|c| t.book.has_role(c, Role::Engineer));
    let w = t.w;
    let book = t.book;
    let income = oil_income(t);
    let engineer = |code: &str| book.has_role(code, Role::Engineer);
    let staff = w
        .units
        .iter()
        .filter(|u| u.hp != Some(0) && engineer(u.code))
        .count();
    let types = book.codes_of_role(Role::Engineer);
    let queue = list(w.view, "production");
    let pending = types.iter().any(|code| p.requested(code))
        || queue.iter().any(|q| engineer(text(q, "type")));
    let available = !pending && !m.selling && !m.imminent && m.recovering().is_none();
    let claim = available && jobs > staff;
    let ferry = available && transport && staff == 0;
    let unstaffed = available && !income && !ferry && staff == 0;
    let scouting = unstaffed
        && w.frame < 3000
        && w.count(SCOUT) > 0
        && t.map.has_terrain()
        && t.map.atlas.sites.iter().any(|(code, site)| {
            book.kind(code) == Kind::Oil && !t.map.visible(*site) && t.map.land_reachable(*site)
        });
    let busy = !p.can_request("infantry")
        || p.queued_this_frame("infantry", w.frame)
        || queue.iter().any(|q| q["category"] == "infantry");
    let mut held = 0;
    if count_kind(w, book, Kind::Barracks) > 0
        && (scouting || claim && (busy || requests.iter().any(|r| engineer(&r.code))))
    {
        let wage = types
            .iter()
            .filter_map(|code| p.quote(t, code, "infantry"))
            .filter(|&cost| cost > 0)
            .min()
            .unwrap_or(0);
        if income || wage <= cash {
            held = wage;
        }
    }
    for r in requests.iter_mut() {
        if claim && engineer(&r.code) {
            r.priority = if income { 244 } else { 250 };
        }
    }
    Wealth {
        cash,
        held,
        claim,
        ferry,
        income,
        // The boat can still be in the yard after the opening scout's
        // deadline. An idle transport must not lock a wage indefinitely.
        first_crossing: unstaffed
            && (w.frame < 3000
                || count_kind(w, book, Kind::Dock) > 0 && w.count(crate::airsea::TRANSPORT) == 0)
            && !claim
            && !relay.staging
            && count_kind(w, book, Kind::Barracks) > 0
            && w.surplus.is_some_and(|n| n >= 0),
    }
}

fn recovery(t: &Turn, m: &Investment, code: &str) -> bool {
    m.active == 0
        && (t.book.role(code) == Role::Miner && count_kind(t.w, t.book, Kind::Refinery) > 0
            || code == crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri).refinery)
}

impl<'a, 'p> Offers<'a, 'p> {
    /// Give the existing shore scout a bounded chance to reveal the dock.
    /// A menu entry alone guarantees neither water nor a placeable yard.
    fn surveying(&self, t: &Turn, choices: &[(u8, &Value)], cash: i32, wage: i32) -> bool {
        let w = t.w;
        let b = t.book;
        if !t.policy.knobs.on("runtime-island")
            || t.map.has_terrain()
            || t.map.frontier(w.home, w.rally).is_none()
            || crate::airsea::has_coast(t)
        {
            return false;
        }
        let can_scout = |code: &str| {
            let s = b.get(code, "infantry", 0, None);
            !s.engineer && !s.air && !s.naval && s.speed > 0
        };
        let exploring = w
            .units
            .iter()
            .any(|u| u.category == "infantry" && u.can("march") && can_scout(u.code))
            || list(w.view, "production").iter().any(|q| {
                q["category"] == "infantry"
                    && q["state"] == "building"
                    && can_scout(text(q, "type"))
            })
            || choices
                .iter()
                .any(|(_, q)| q["category"] == "infantry" && can_scout(text(q, "type")));
        if !exploring {
            return false;
        }
        let cycle = |code: &str| {
            self.production
                .period(t, code, "building", 0)
                .saturating_mul(54)
        };
        let factory = choices
            .iter()
            .map(|(_, a)| text(a, "type"))
            .filter(|c| b.kind(c) == Kind::Factory)
            .map(cycle)
            .min()
            .unwrap_or_default();
        factory > 0
            && b.codes_of_kind(Kind::Dock).iter().any(|code| {
                let s = b.get(code, "building", 0, None);
                let dock = cycle(code);
                self.get(code).is_some()
                    && dock > 0
                    && w.frame < factory.saturating_add(dock)
                    && w.surplus.is_some_and(|n| n.saturating_add(s.power) >= 0)
                    && self
                        .production
                        .quote(t, code, "building")
                        .is_some_and(|cost| cost > 0 && cost.saturating_add(wage) <= cash)
            })
    }

    fn supply_for(&self, t: &Turn, funds: Option<&Wealth>, code: &str) -> Option<Request> {
        if self.get(code)?["category"] != "building" || self.production.requested(code) {
            return None;
        }
        let quote = |c: &str| self.production.quote(t, c, "building").filter(|n| *n > 0);
        let cost = quote(code)?;
        let power = grid::plant(t)?;
        let price = quote(power)?;
        (self.get(power)?["category"] == "building"
            && t.book.get(power, "building", 0, None).power > 0
            && funds.is_none_or(|f| {
                f.income || price.saturating_add(cost) <= f.cash.saturating_sub(f.held)
            }))
        .then(|| Request::from_pair((246, power)))
    }

    /// Inspect the admitted, priced choices. A speculative dock cannot
    /// preempt the factory that unlocks it. A hull bid is not a paid boat.
    fn first_crossing(
        &self,
        t: &Turn,
        a: &Activity,
        out: &Plan,
        f: &mut Wealth,
        choices: &mut Vec<(u8, &'a Value)>,
        items: &mut Vec<Item>,
    ) {
        use crate::airsea::{AIR_TRANSPORT, TRANSPORT, outing};
        let w = t.w;
        let book = t.book;
        if !f.first_crossing
            || w.count(AIR_TRANSPORT) > 0
            || AIR_TRANSPORT.iter().any(|c| self.production.requested(c))
            || choices
                .iter()
                .any(|(_, action)| flak::urgent(t, text(action, "type")))
            || !outing::awaiting_crew(t, a, out)
        {
            return;
        }
        let dock = count_kind(w, book, Kind::Dock) > 0;
        let sailing = dock
            && (w.count(TRANSPORT) > 0
                || list(w.view, "production").iter().any(|q| {
                    let code = text(q, "type");
                    q["category"] == "naval"
                        && q["state"] == "building"
                        && TRANSPORT.contains(&code)
                        && self.production.ready_in(t, code, "naval").is_some()
                }));
        let Some(wage) = book
            .codes_of_role(Role::Engineer)
            .iter()
            .filter(|c| self.get(c).is_some())
            .filter_map(|c| self.production.quote(t, c, "infantry"))
            .filter(|&n| n > 0 && n <= f.cash)
            .min()
        else {
            return;
        };
        if sailing {
            f.held = f.held.max(wage);
            return;
        }
        let bid = choices
            .iter()
            .zip(items.iter())
            .filter(|((_, action), _)| {
                let code = text(action, "type");
                if dock {
                    TRANSPORT.contains(&code)
                } else {
                    book.kind(code) == Kind::Dock
                }
            })
            .map(|(_, item)| item.cost)
            .min();
        if bid.is_none() && (dock || !self.surveying(t, choices, f.cash, wage)) {
            return;
        }
        // Protect the passenger in the same solve as the hull, before
        // simultaneous vehicle and infantry starts can spend the last wage.
        let trip = bid.unwrap_or_default().saturating_add(wage);
        if dock && f.cash >= trip {
            f.held = f.held.max(wage);
        }
        for i in (0..choices.len()).rev() {
            // Radar can otherwise displace an admitted dock even after a
            // factory is built, and may itself force an extra generator.
            let kind = book.kind(text(choices[i].1, "type"));
            if (kind == Kind::Factory || bid.is_some() && matches!(kind, Kind::Lab | Kind::Radar))
                && (!dock || f.cash - items[i].cost < trip)
            {
                choices.remove(i);
                items.remove(i);
            }
        }
    }

    fn price(
        &self,
        t: &Turn,
        m: &Investment,
        a: &Activity,
        r: &Request,
        lane: usize,
    ) -> Option<Item> {
        let p = self.production;
        let code = r.code.as_str();
        let category = CATEGORIES[lane];
        // A rules-free observation still offers valid actions. Use the book's
        // priors only until the first actual price table is available.
        let cost = match p.quote(t, code, category) {
            Some(price) => price,
            None if !t.policy.megawealth() && t.book.uses_price_priors() => {
                t.book.get(code, category, 0, None).price
            }
            None => return None,
        };
        let (cycle, real) = p.billing(t, code, category);
        // A missing production clock cannot justify credit. Cash terms
        // charge the whole offer immediately, independent of its duration.
        let cycle = cycle.max(1);
        let mut duration = real.max(1).saturating_mul(54);
        if matches!(category, "building" | "defense") {
            duration = duration.saturating_add(t.book.builds.max(0) as u32);
        }
        let w = t.w;
        let op = &t.intel.directive.operation;
        let worker = t.book.role(code) == Role::Miner;
        let refinery = t.book.kind(code) == Kind::Refinery;
        let stats = t.book.get(code, category, 0, None);
        let profile = stats.lanchester_profile(0);
        let combat = !stats.building
            && !matches!(category, "building" | "defense")
            && !t.book.has_role(code, Role::Miner)
            && !t.book.has_role(code, Role::Engineer)
            && !stats.spy
            && !stats.engineer
            && !stats.repair
            && (profile.can_hit_ground
                || profile.can_hit_air
                || profile.control_slots > 0
                || profile.parasite
                || stats.primary.spawner
                || stats.secondary.spawner
                || stats.demolition
                || (!stats.body_known && stats.primary.range == 0 && stats.secondary.range == 0));
        let expansion = m.request.is_some_and(|(_, c)| code == c);
        let replacement = combat && op.required > op.available && !op.allocation.now.assault;
        let mut worth = (i32::from(r.priority) - 170) * 20;
        // Credit the incremental, time-weighted operating surplus only.
        // Queue billing still gates starts. Do not borrow hypothetical deposits.
        let surplus = m.income_value(code);
        if surplus > 0 {
            worth += surplus.min(2600);
        }
        if replacement {
            worth += 130;
        }
        if expansion {
            worth += 240;
        }
        let mut floor = if m.imminent && !combat && category != "defense" {
            450
        } else {
            0
        };
        // A redundant production line needs positive *funded* throughput.
        // A new country's unlock or an explicit walking-base request has other value.
        if t.book.kind(code) == Kind::Factory && w.count(&[code]) > 0 && !expansion {
            let extra = count_kind(w, t.book, Kind::Factory);
            let worker_shortage = m.active < extra + 1 && count_kind(w, t.book, Kind::Oil) == 0;
            let extension = a.extension.request.is_some_and(|(_, c)| c == code);
            if !extension {
                let v = a.outlook.unit_price.max(450);
                let added = p.forecast(t, 3600).free.saturating_sub(cost).max(0) / v;
                let material = extra.saturating_mul(3).min(100) as i32;
                if worker_shortage || added < material {
                    worth -= if worker_shortage { 1800 } else { 1200 };
                }
                floor = floor.max(v.min(3000));
            }
        }
        let mut income = 0;
        let mut stock = 0;
        if (worker || refinery) && surplus == 0 {
            // The refinery may deliver its own miner. Attribute incremental
            // deposits to one lane only. No phantom income from an unserved patch.
            if m.active > 0 && m.active < m.desired && !m.imminent {
                let budget = &a.outlook;
                let active = m.active.clamp(1, 64) as i64;
                let observed = i64::from(p.receipt_estimate(1200));
                let local = (budget.income - budget.oils).max(0) / 3;
                if budget.known && local > 0 && observed > 0 && budget.local > local {
                    income = (local.min(observed) / active).min(1500) as i32;
                    stock = (budget.local - local).min(1_000_000) as i32;
                    duration = duration.saturating_add(384);
                }
            }
        }
        // Recovery, a live threat or a last small field army should not freeze
        // while waiting on thin evidence for the next deposit.
        let required = i32::from(r.priority) >= self.policy.urgent_priority
            || recovery(t, m, code)
            || combat
                && (m.imminent || w.count(TANK) < 2)
                && i32::from(r.priority) >= self.policy.urgent_vehicle_priority;
        let release = if expansion
            && m.funded_unlock() != Some(code)
            && (t.book.role(code) == Role::Mcv || crate::knowledge::is_repair_depot(code))
        {
            cost
        } else {
            0
        };
        Some(Item {
            lane,
            cost,
            cycle,
            duration,
            worth,
            income,
            stock,
            release,
            required,
            floor,
        })
    }

    pub(super) fn suggest(
        &self,
        t: &Turn<'_, 'a>,
        m: &Investment,
        a: &Activity,
        relay: &crate::relay::Requests,
        requests: &mut [Request],
        out: &mut Plan<'a>,
    ) -> Option<Value> {
        let plan = self.solve(t, m, a, relay, requests, out);
        self.response.record(plan)
    }

    fn solve(
        &self,
        t: &Turn<'_, 'a>,
        m: &Investment,
        a: &Activity,
        relay: &crate::relay::Requests,
        requests: &mut [Request],
        out: &mut Plan<'a>,
    ) -> Option<Value> {
        let p = self.production;
        if requests.is_empty() {
            return None;
        }
        let w = t.w;
        let book = t.book;
        let forecast = t.policy.knobs.on("economy") && t.policy.knobs.on("production-search");
        let repair = repair_reserve(t);
        let cash = || {
            w.cash
                .unwrap_or(0)
                .saturating_sub(p.forecast(t, self.policy.allocate_window).committed.max(0))
                .saturating_sub(repair)
                .max(0)
        };
        let mut funds = t
            .policy
            .megawealth()
            .then(|| wealth(t, m, p, a, relay, requests, cash()));
        let liquidating = liquidate::over(t, p);
        let harbour = harbour::active(t);
        let colony_order = a.colony.request(m);
        let mobile_mines = if harbour {
            None
        } else {
            a.assessment.bids(t, m)
        };
        let mut rejected = Vec::new();
        let mut counts = [0usize; LANES];
        let mut blocked = [false; LANES];
        let mut choices = Vec::<(u8, &Value)>::new();
        let mut items = Vec::new();
        let mut waiting_for_pair = false;
        let spare = grid::guarded_slack(t);
        // Keep the prerequisite in the same lane and admission path. The
        // completed plant must be observed before a radar can follow it.
        if spare.is_some() && !m.selling && m.recovering().is_none() {
            for r in requests.iter_mut() {
                if grid::disconnects(t, spare, &r.code)
                    && let Some(plant) = self.supply_for(t, funds.as_ref(), &r.code)
                {
                    *r = plant;
                }
            }
        }
        requests.sort_by_key(|r| Reverse(r.priority));
        for r in requests.iter() {
            let code = r.code.as_str();
            let colony = colony_order == Some(code);
            // All modes admit the same unique set of legal, available offers.
            if p.requested(code) {
                continue;
            }
            // Share the very same emergency test with the buyer and the
            // hold/resume allocator. Economy savings cannot veto its own
            // response to the first wave. All lane and cost checks remain.
            let guard = a.assessment.pickets(t).urgent(t, code);
            let reject = if grid::disconnects(t, spare, code) {
                "power"
            } else if !guard && mobile_mines.is_some_and(|needs| !needs.keeps(code)) {
                "yuri"
            } else if !guard
                && (armor::premature(t, &a.assessment, code)
                    || a.assessment.escort(t).premature(t, m.active, code)
                    || frugal::defers(t, m, r))
            {
                "opening"
            } else if !colony && harbour && !harbour::keeps(t, m, &a.assessment, code) {
                "harbour"
            } else if !colony && liquidating && !liquidate::keeps(t, code) {
                "liquidate"
            } else if r.scout != crate::fronts::ScoutBid::Advance && crate::swarm::defers(t, code) {
                "raid"
            } else if t.policy.knobs.on("no-airstrike") && calls_planes(book, code) {
                "airstrike"
            } else if funds.as_ref().is_some_and(|f| {
                book.kind(code) == Kind::Refinery
                    || book.has_role(code, Role::Miner)
                    || code == "GAOREP"
                    || book.has_role(code, Role::Engineer) && !f.claim && !f.ferry
            }) {
                "wealth"
            } else {
                ""
            };
            if !reject.is_empty() {
                if t.policy.record_economy && rejected.len() < 24 {
                    rejected.push((code, reject));
                }
                continue;
            }
            let Some(action) = self.get(code) else {
                continue;
            };
            let cat = text(action, "category");
            if !p.can_request(cat)
                || p.queued_this_frame(cat, t.w.frame)
                || list(w.view, "production")
                    .iter()
                    .any(|q| text(q, "category") == cat && text(q, "state") == "paused")
            {
                continue;
            }
            let Some(lane) = CATEGORIES.iter().position(|&c| c == cat) else {
                continue;
            };
            if blocked[lane]
                || counts[lane] >= production::PER_LANE
                || choices.iter().any(|(_, q)| q["type"] == code)
            {
                continue;
            }
            let Some(mut item) = self.price(t, m, a, r, lane).filter(|q| q.valid()) else {
                // An unpriced recovery offer must not turn into an unrelated
                // purchase on the same production line. Keep other lanes alive.
                blocked[lane] =
                    i32::from(r.priority) >= self.policy.urgent_priority || recovery(t, m, code);
                continue;
            };
            if let Some(f) = &mut funds {
                let hire = f.claim && book.has_role(code, Role::Engineer);
                // A submarine at the dock can sound the general alarm.
                // Recheck landings before setting aside any shore funds.
                let saving = if cat == "defense"
                    && counts[lane] == 0
                    && f.income
                    && !f.claim
                    && !f.ferry
                    && !m.selling
                    && m.recovering().is_none()
                    && !a.assessment.landing_alert(t)
                {
                    flak::save_for_site(t, code, item.cost - f.cash, p, a.outlook.oils)
                } else {
                    None
                };
                waiting_for_pair |= matches!(saving, Some(flak::Saving::Pair));
                let site = matches!(saving, Some(flak::Saving::Site));
                if site {
                    f.held = f.held.max(item.cost.min(f.cash));
                }
                if item.cost
                    > if hire || site {
                        f.cash
                    } else {
                        f.cash.saturating_sub(f.held)
                    }
                {
                    if f.income
                        && !m.imminent
                        && (hire
                            || matches!(cat, "vehicle" | "naval" | "aircraft")
                                && i32::from(r.priority) >= self.policy.urgent_vehicle_priority
                            || book.kind(code) == Kind::Factory
                                && count_kind(w, book, Kind::Factory) == 0)
                    {
                        f.held = f.cash;
                    }
                    continue;
                }
                item.release = if hire {
                    f.held
                } else if site {
                    item.cost
                } else {
                    0
                };
            }
            // An urgent defensive response must not push a higher-priority
            // mandatory recovery out of its queue.
            if counts[lane] > 0 && i32::from(r.priority) < self.policy.urgent_priority {
                item.required = false;
            }
            counts[lane] += 1;
            items.push(item);
            choices.push((r.priority, action));
        }
        if let Some(f) = &mut funds {
            // A priority tie must not let a tank consume the next tower.
            // Remove only the competing land bid, in either nomination order.
            if waiting_for_pair {
                for i in (0..choices.len()).rev() {
                    let code = text(choices[i].1, "type");
                    if TANK.contains(&code) && !book.facts(code).is_aa {
                        choices.remove(i);
                        items.remove(i);
                    }
                }
            }
            self.first_crossing(t, a, out, f, &mut choices, &mut items);
        }
        // Preserve expansion policy tracing even when every bid was filtered.
        let protect = funds.is_none() && m.protect_expansion(t);
        let no_plan = || {
            (t.policy.record_economy && !rejected.is_empty())
                .then(|| json!({"rejected":rejected,"offers":[],"picks":[]}))
        };
        if items.is_empty() {
            return no_plan();
        }
        let ledger = if let Some(f) = funds {
            Ledger {
                cash: [f.cash; production::DATES.len()],
                reserve: f.held,
                terms: Terms::Cash,
            }
        } else if book.uses_price_priors() {
            Ledger {
                cash: [cash(); production::DATES.len()],
                reserve: m.capital(),
                terms: Terms::Cash,
            }
        } else {
            Ledger {
                cash: p.schedule_bank(t, repair, protect),
                reserve: m.capital(),
                terms: if forecast {
                    Terms::Forecast
                } else {
                    Terms::Immediate
                },
            }
        };
        let pricing = self
            .response
            .price(t, &a.assessment, &mut choices, &mut items);
        let Some(plan) = ledger.solve_with(t.policy.algorithms.production, &items, &pricing.paths)
        else {
            return no_plan();
        };
        for pick in &plan.actions {
            if pick.start == 0 {
                let (priority, action) = choices[pick.number];
                out.push((priority, Offered(action)));
            }
        }
        if !forecast {
            return None;
        }
        if !t.policy.record_economy {
            return Some(Value::Null);
        }
        let picks = plan
            .actions
            .iter()
            .map(|k| {
                let (_, action) = choices[k.number];
                json!({"id":action["id"],"type":action["type"],"start":k.start})
            })
            .collect::<Vec<_>>();
        let offers = choices
            .iter()
            .zip(items)
            .map(|((priority, action), q)| {
                json!([
                    action["type"],
                    priority,
                    q.cost,
                    q.cycle,
                    q.duration,
                    q.worth,
                    q.income,
                    q.required,
                    q.floor,
                    q.release
                ])
            })
            .collect::<Vec<_>>();
        let mut record = json!({"terms":format!("{:?}",ledger.terms),"dates":production::DATES,"base":ledger.cash,"protectMCV":protect,"reserve":ledger.reserve,"repair":repair,
        "net":plan.net,"score":plan.value,"evaluations":plan.evaluations,"pruned":plan.pruned,
        "offers":offers,"picks":picks,"rejected":rejected});
        if !pricing.paths.is_empty() {
            record["response"] = pricing.record(&choices, plan.delivery);
        }
        Some(record)
    }
}
#[cfg(test)]
mod tests;
