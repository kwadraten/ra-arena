//! Price only current legal production offers. The strategic and tactical
//! layers still nominate products. The beam decides which queues can overlap.
use super::*;
use crate::{combat::Activity, production::Production};
use buro_strategy::production::{self, Item, LANES, Ledger, Terms};
use serde_json::{Value, json};
use std::cmp::Reverse;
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
        }
    }
    pub(super) fn get(&self, code: &str) -> Option<&'a Value> {
        self.actions.get(code).copied()
    }
}

/// Megawealth constrains the same scheduler as the other modes. It can
/// reserve an engineer's wage but never picks or charges a queue itself.
struct Wealth {
    cash: i32,
    held: i32,
    claim: bool,
    ferry: bool,
    income: bool,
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
    let income = w.bases.iter().any(|&b| {
        if b.hp == Some(0) || book.kind(b.code) != Kind::Oil {
            return false;
        }
        let s = book.profile(b);
        s.frequency > 0 && s.income > 0
    });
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
    let scouting = available
        && !income
        && !ferry
        && staff == 0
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
    }
}

fn recovery(t: &Turn, m: &Investment, code: &str) -> bool {
    m.active == 0
        && (t.book.role(code) == Role::Miner && count_kind(t.w, t.book, Kind::Refinery) > 0
            || code == crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri).refinery)
}

impl<'a, 'p> Offers<'a, 'p> {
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
                let observed = i64::from(p.forecast(t, 1200).income);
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
        requests.sort_by_key(|r| Reverse(r.priority));
        for r in requests.iter() {
            let code = r.code.as_str();
            let colony = colony_order == Some(code);
            // All modes admit the same unique set of legal, available offers.
            if p.requested(code) {
                continue;
            }
            let reject = if mobile_mines.is_some_and(|needs| !needs.keeps(code)) {
                "yuri"
            } else if armor::premature(t, code)
                || kennel::premature(t, m.active, code)
                || frugal::defers(t, m, code)
            {
                "opening"
            } else if !colony && harbour && !harbour::keeps(t, m, &a.assessment, code) {
                "harbour"
            } else if !colony && liquidating && !liquidate::keeps(t, code) {
                "liquidate"
            } else if crate::raiders::defers(t, code) || crate::swarm::defers(t, code) {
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
                if item.cost
                    > if hire {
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
                item.release = if hire { f.held } else { 0 };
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
        let protect = funds.is_none() && m.protect_expansion(t);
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
        let Some(plan) = ledger.solve(t.policy.algorithms.production, &items) else {
            return (t.policy.record_economy && !rejected.is_empty())
                .then(|| json!({"rejected":rejected,"offers":[],"picks":[]}));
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
        Some(
            json!({"terms":format!("{:?}",ledger.terms),"dates":production::DATES,"base":ledger.cash,"protectMCV":protect,"reserve":ledger.reserve,"repair":repair,
        "net":plan.net,"score":plan.value,"evaluations":plan.evaluations,"pruned":plan.pruned,
        "offers":offers,"picks":picks,"rejected":rejected}),
        )
    }
}
#[cfg(test)]
mod tests;
