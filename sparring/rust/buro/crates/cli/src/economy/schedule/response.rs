//! Propose ways to cover a current local threat. Only this decision's menu
//! supplies first actions. A projected product has no order ID. The regular
//! six-queue scheduler owns admission, cash, tie breaks and dispatch.
use super::*;
use crate::{combat::screening, knowledge, rules::Stats, strategic::Target};
use production::{Continuation, Delivery, MAX_PATHS};
mod audit;
mod effect;
#[cfg(test)]
mod tests;

/// A request without an independent sponsor should earn nothing until the
/// scheduler can actually fund the complete route.
const CONTINGENT: u8 = 169;
const ESCORT: u8 = 246;

#[derive(Default)]
pub(super) struct Routes {
    audit: audit::Audit,
    bids: Vec<Bid>,
    car: Option<String>,
    loss: i32,
}

struct Bid {
    start: String,
    unit: &'static str,
    follow: Option<Item>,
    effect: effect::Estimate,
}

#[derive(Default)]
pub(super) struct Pricing {
    pub(super) paths: Vec<Continuation>,
    units: Vec<(&'static str, P, i32)>,
}

fn responders() -> impl Iterator<Item = (&'static str, &'static str)> {
    std::iter::once((knowledge::DRONE_CODE, "vehicle"))
        .chain(kennel::cars().map(|c| (c, "vehicle")))
        .chain([("JUMPJET", "infantry")])
        .chain(knowledge::PLANE_CODES.iter().map(|&c| (c, "aircraft")))
}

/// The capacity estimate prices observed work. It cannot tell whether a
/// missing head is an unconfirmed order, or a visible one has stopped.
fn wait(t: &Turn, p: &Production, code: &str, cat: &str) -> Option<u32> {
    let mut lane = list(t.w.view, "production")
        .iter()
        .filter(|q| q["category"] == cat)
        .peekable();
    if lane.peek().is_none() {
        return p.ready_in(t, code, cat).map(|_| 0);
    }
    let mut head = false;
    for row in lane {
        let product = text(row, "type");
        if row["state"] == "queued" {
            if num(row, "queued").is_none_or(|n| n <= 0) || p.period(t, product, cat, 0) == 0 {
                return None;
            }
        } else {
            if head || row["state"] == "ready" {
                return None;
            }
            p.balance_due(cat, product)?;
            p.ready_in(t, product, cat)?;
            head = true;
        }
    }
    head.then(|| crate::capacity::held(t, p, cat).1.clamp(0, 30000) as u32)
}

impl Offers<'_, '_> {
    pub(in crate::economy) fn consider(
        &mut self,
        t: &Turn,
        m: &Investment,
        a: &Activity,
        requests: &mut Vec<Request>,
    ) {
        if m.selling || m.recovering().is_some() || m.field_staging() {
            return;
        }
        let field = a.assessment.field(t);
        let Some(foe) = field.target(t) else {
            return;
        };
        if t.policy.record_economy {
            self.response.audit.begin(foe, field.drones);
        }
        let p = self.production;
        let access = t.book.unlocks(t.w, t.policy.superweapons);
        // A pending order keeps its claim until the observed producer has
        // a real head and every possible launch is exposed. Its remaining
        // bill still belongs to Production, even if another lane can help.
        let mut ground_only = false;
        for (code, cat) in responders() {
            if !p.requested(code) && !access.queued(code) {
                continue;
            }
            if matches!(cat, "aircraft" | "infantry")
                && !p.queued_this_frame(cat, t.w.frame)
                && p.balance_due(cat, code).is_some_and(|due| due > 0)
                && p.ready_in(t, code, cat).is_some()
                && list(t.w.view, "production")
                    .iter()
                    .any(|q| q["category"] == cat && q["type"] == code && q["state"] == "building")
                && effect::exposed_launch(t, foe, code, cat)
            {
                self.response.audit.note(code, None, "exposedLaunch");
                ground_only = true;
                continue;
            }
            self.response.audit.stop("pending");
            self.response.audit.note(code, None, "pending");
            return;
        }
        if effect::covered(t, foe, a) {
            self.response.audit.stop("covered");
            return;
        }
        let stakes = effect::stakes(t, foe);
        self.response.loss = stakes.injury;
        self.response.car = a
            .assessment
            .escort(t)
            .wanted()
            .filter(|code| {
                kennel::cars().any(|c| c == *code)
                    && screening::fits(&t.book.get(code, "vehicle", 0, None), &foe.stats)
            })
            .filter(|code| {
                requests
                    .iter()
                    .any(|r| r.priority == ESCORT && r.code == *code)
            })
            .map(str::to_owned);
        // A paid defense shares the grid even while awaiting placement.
        let spare =
            t.w.surplus
                .and_then(|power| match crate::takeover::ready(t) {
                    Some(c) if t.book.known(c) => {
                        Some(power.saturating_add(t.book.get(c, "building", 0, None).power.min(0)))
                    }
                    Some(_) => None,
                    None => Some(power),
                });
        let mut delayed = [None; LANES];
        for (code, cat) in responders() {
            // Quote at most one other lane. No second aircraft or building
            // programme on the strength of a transient obstruction.
            if ground_only && (cat != "vehicle" || self.get(code).is_none()) {
                self.response.audit.note(code, None, "directGroundOnly");
                continue;
            }
            if !t.book.known(code) {
                self.response.audit.note(code, None, "unknown");
                continue;
            }
            if !p.can_request(cat)
                || p.queued_this_frame(cat, t.w.frame)
                || list(t.w.view, "production")
                    .iter()
                    .any(|q| q["category"] == cat && q["state"] == "paused")
            {
                self.response.audit.note(code, None, "lane");
                continue;
            }
            let s = t.book.get(code, cat, 0, None);
            if !s.body_known || !s.cost_known || s.price <= 0 || s.full <= 0 {
                self.response.audit.note(code, None, "rules");
                continue;
            }
            let Some(lane) = CATEGORIES.iter().position(|&c| c == cat) else {
                self.response.audit.note(code, None, "category");
                continue;
            };
            if let Some(menu) = self.get(code) {
                // A current offer is authoritative. Never synthesize a missing
                // queue head or estimate a clock from an unknown producer.
                if text(menu, "category") != cat || p.period(t, code, cat, 0) == 0 {
                    self.response.audit.note(code, None, "period");
                    continue;
                }
                let Some(held) = *delayed[lane].get_or_insert_with(|| wait(t, p, code, cat)) else {
                    self.response.audit.note(code, None, "wait");
                    continue;
                };
                let Some(cost) = p.quote(t, code, cat) else {
                    self.response.audit.note(code, None, "cost");
                    continue;
                };
                let result = stakes.estimate(t, code, s, cat, None, cost);
                self.response.audit.quote(code, None, &result);
                if let Ok(mut effect) = result {
                    effect.lag = effect.lag.saturating_add(held);
                    self.response.bids.push(Bid {
                        start: code.to_owned(),
                        unit: code,
                        follow: None,
                        effect,
                    });
                }
                continue;
            }
            // No second-leg estimate through a saturated lane. On the next
            // observation a busy plant may free up and the route is rebuilt.
            if list(t.w.view, "production")
                .iter()
                .any(|q| q["category"] == "building" || q["category"] == cat)
            {
                self.response.audit.note(code, None, "occupied");
                continue;
            }
            let mut reachable = false;
            for (&building, &action) in &self.actions {
                if action["category"] != "building"
                    || p.requested(building)
                    || access.queued(building)
                    || !access.opens(code, &[building])
                {
                    continue;
                }
                reachable = true;
                let plant = t.book.get(building, "building", 0, None);
                if !plant.building
                    || !plant.cost_known
                    || plant.price <= 0
                    || spare.is_none_or(|left| left.saturating_add(plant.power) < 0)
                    || p.ready_in(t, building, "building").is_none()
                {
                    self.response.audit.note(code, Some(building), "plant");
                    continue;
                }
                let Some(cost) = p.quote(t, code, cat) else {
                    self.response.audit.note(code, Some(building), "cost");
                    continue;
                };
                let cycle = p.period(t, code, cat, usize::from(plant.factory == cat));
                let next = Item {
                    lane,
                    cost,
                    cycle,
                    duration: cycle.saturating_mul(54),
                    ..Item::default()
                };
                if !next.valid() {
                    self.response.audit.note(code, Some(building), "cycle");
                    continue;
                }
                let result = stakes.estimate(t, code, s, cat, Some(plant), cost);
                self.response.audit.quote(code, Some(building), &result);
                if let Ok(effect) = result {
                    self.response.bids.push(Bid {
                        start: building.to_owned(),
                        unit: code,
                        follow: Some(next),
                        effect,
                    });
                }
            }
            if !reachable {
                self.response.audit.note(code, None, "noUnlock");
            }
        }
        self.response
            .bids
            .retain(|b| b.effect.lag < production::DATES[production::DATES.len() - 1]);
        self.response
            .bids
            .sort_by_key(|b| (b.follow.is_some(), Reverse(b.effect.value), b.effect.lag));
        self.response.bids.truncate(MAX_PATHS);
        for bid in &self.response.bids {
            if !requests.iter().any(|r| r.code == bid.start) {
                requests.push(Request::from_pair((CONTINGENT, bid.start.as_str())));
            }
        }
    }
}

impl Routes {
    pub(super) fn price(
        &self,
        t: &Turn,
        report: &Assessment,
        choices: &mut [(u8, &Value)],
        items: &mut [Item],
    ) -> Pricing {
        let mut result = Pricing::default();
        if self.bids.is_empty() {
            return result;
        }
        let index = |name: &str| choices.iter().position(|(_, a)| a["type"] == name);
        let lead = self
            .car
            .as_deref()
            .and_then(index)
            .filter(|&i| choices[i].0 == ESCORT && items[i].required);
        // Pricing can only see the subset admitted by the normal filters.
        // No replacement is allowed to jump ahead of a recovery or a miner.
        for bid in &self.bids {
            let Some(root) = choices.iter().position(|(_, a)| a["type"] == bid.start) else {
                continue;
            };
            let speculative = choices[root].0 == CONTINGENT;
            let mut replaces = None;
            if let Some(old) = lead
                && old < root
                && bid.follow.is_none()
                && choices[root].0 < ESCORT
                && bid.unit == knowledge::DRONE_CODE
            {
                let offer = Item {
                    required: true,
                    ..items[root]
                };
                if offer.same_claim(items[old]) {
                    items[root] = items[old];
                    choices[root].0 = ESCORT;
                    replaces = Some(old);
                }
            }
            if speculative && replaces.is_none() {
                // A tuned urgency threshold cannot grant emergency credit to
                // a quote without a sponsor. The ledger still decides when to pay.
                items[root].required = false;
                items[root].worth = if bid.follow.is_some() {
                    -items[root].cost / 2
                } else {
                    0
                };
            }
            result.paths.push(Continuation {
                root,
                replaces,
                follow: bid.follow,
                lag: bid.effect.lag,
                value: bid.effect.value,
            });
            let (key, credit) = bid.effect.credit;
            result.units.push((bid.unit, key, credit));
        }
        if self.loss > 0 && result.paths.iter().any(|p| p.follow.is_none()) {
            for ((_, a), item) in choices.iter().zip(items.iter_mut()) {
                if !item.required
                    && a["category"] == "infantry"
                    && report.exposed_recruit(t, text(a, "type"))
                {
                    item.worth = item
                        .worth
                        .saturating_sub(self.loss.min(item.cost * 2))
                        .max(-5_000_000);
                }
            }
        }
        result
    }
}

impl Pricing {
    pub(super) fn record(&self, choices: &[(u8, &Value)], pick: Option<Delivery>) -> Value {
        let paths = self.paths.iter().zip(&self.units).map(|(p,(u,key,credit))|{
            json!({"root":choices[p.root].1["type"],"unit":u,"credit":key.name(),"permille":credit,"secondCost":p.follow.map(|q|q.cost),
                "lag":p.lag,"value":p.value,"replaces":p.replaces.map(|i| &choices[i].1["type"])})
        }).collect::<Vec<_>>();
        json!({"paths":paths, "projected":pick.map(|d| json!({"path":d.path, "secondStart":d.next_start,
            "effective":d.effective,"value":d.value}))})
    }
}
