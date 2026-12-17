//! Price only current legal production offers. The strategic and tactical
//! layers still nominate products. The beam decides which queues can overlap.
use super::*;
use crate::{combat::Activity, production::Production};
use ares_strategy::production::{self, Item, LANES, Ledger};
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

struct Candidate<'a> {
    action: &'a Value,
    priority: u8,
    item: Item,
}

fn price(
    t: &Turn,
    m: &Investment,
    p: &Production,
    a: &Activity,
    r: &Request,
    lane: usize,
) -> Option<Item> {
    let code = r.code.as_str();
    let category = CATEGORIES[lane];
    let cost = p.quote(t, code, category)?;
    let (cycle, real) = p.billing(t, code, category);
    let mut duration = real.saturating_mul(54);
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
    let replacement = combat && op.required > op.available && !op.assault;
    let restore = worker && m.active == 0 && count_kind(w, t.book, Kind::Refinery) > 0
        || code == crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri).refinery
            && m.active == 0;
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
    let required = r.priority >= 235
        || restore
        || combat && (m.imminent || w.count(TANK) < 2) && r.priority >= 220;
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

pub(super) fn suggest<'a>(
    t: &Turn<'_, 'a>,
    m: &Investment,
    p: &Production,
    a: &Activity,
    requests: &mut [Request],
    out: &mut Plan<'a>,
) -> Option<Value> {
    if !t.policy.knobs.on("production-search")
        || !t.policy.knobs.on("economy")
        || requests.is_empty()
        || t.w.cash.is_none()
    {
        return None;
    }
    let w = t.w;
    let mut counts = [0usize; LANES];
    let mut blocked = [false; LANES];
    let mut choices: Vec<Candidate> = Vec::new();
    requests.sort_by_key(|r| Reverse(r.priority));
    for r in requests.iter() {
        let Some(&action) = w
            .offers
            .iter()
            .find(|q| q["kind"] == "produce" && q["type"] == r.code.as_str())
        else {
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
            || counts[lane] >= 4
            || choices.iter().any(|c| c.action["type"] == r.code.as_str())
        {
            continue;
        }
        let Some(mut item) = price(t, m, p, a, r, lane).filter(|q| q.valid()) else {
            // An unpriced recovery offer must not turn into an unrelated
            // purchase on the same production line. Keep other lanes alive.
            blocked[lane] = r.priority >= 235
                || m.active == 0
                    && (t.book.role(r.code.as_str()) == Role::Miner
                        && count_kind(w, t.book, Kind::Refinery) > 0
                        || r.code
                            == crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri)
                                .refinery);
            continue;
        };
        // An urgent defensive response must not push a higher-priority
        // mandatory recovery out of its queue.
        if counts[lane] > 0 && r.priority < 235 {
            item.required = false;
        }
        counts[lane] += 1;
        choices.push(Candidate {
            action,
            priority: r.priority,
            item,
        });
    }
    let repair = repair_reserve(t);
    let protect = m.protect_expansion(t);
    let ledger = Ledger {
        cash: p.schedule_bank(t, repair, protect),
        reserve: m.capital(),
    };
    let items: Vec<_> = choices.iter().map(|c| c.item).collect();
    let plan = production::schedule(ledger, &items)?;
    for pick in &plan.actions {
        if pick.start == 0 {
            let choice = &choices[pick.number];
            out.push((choice.priority, Offered(choice.action)));
        }
    }
    if !t.policy.record_economy {
        return Some(Value::Null);
    }
    let picks = plan
        .actions
        .iter()
        .map(|k| {
            let choice = &choices[k.number];
            json!({"id":choice.action["id"],"type":choice.action["type"],"start":k.start})
        })
        .collect::<Vec<_>>();
    let offers = choices
        .iter()
        .zip(items)
        .map(|(c, q)| {
            json!([
                c.action["type"],
                c.priority,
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
        json!({"dates":production::DATES,"base":ledger.cash,"protectMCV":protect,"reserve":ledger.reserve,"repair":repair,
        "net":plan.net,"score":plan.value,"evaluations":plan.evaluations,"pruned":plan.pruned,
        "offers":offers,"picks":picks}),
    )
}

#[cfg(test)]
mod tests;
