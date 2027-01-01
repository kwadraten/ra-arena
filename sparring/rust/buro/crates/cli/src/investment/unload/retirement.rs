//! An old depot is an option to unload and an anchor for construction.
//! Sell only after a replacement has actually worked and the outstanding
//! cost of a stalled order can be met from this one sale.
use super::*;
use crate::{knowledge::Faction, production::Production};

/// No sale to create a speculative cash buffer. The current queue must
/// need the refund even after near-term ordinary income. Do not compete
/// with a placement, a hold, a recovery sale or a worker being ordered.
fn gap(t: &Turn, p: &Production, out: &Plan) -> Option<i32> {
    let w = t.w;
    let cash = w.cash.filter(|&n| n >= 0)?;
    if !p.settled(w.frame)
        || out.iter().any(|(_, order)| match order {
            Intent::Offered(a) => {
                matches!(
                    text(a, "kind"),
                    "sell" | "cancel" | "hold" | "place" | "undeploy"
                ) || a["kind"] == "produce" && t.book.has_role(text(a, "type"), Role::Miner)
            }
            Intent::Interact(_, "enter", b) => t.book.kind(b.code) == Kind::Refinery,
            _ => false,
        })
        || t.book
            .codes_of_role(Role::Miner)
            .iter()
            .chain(t.book.codes_of_kind(Kind::Refinery))
            .any(|code| p.requested(code))
        || !p.arrivals().is_empty()
    {
        return None;
    }
    let queue = list(w.view, "production");
    if queue.iter().any(|q| {
        matches!(text(q, "category"), "building" | "defense")
            || t.book.has_role(text(q, "type"), Role::Miner)
    }) {
        return None;
    }
    let debt = queue
        .iter()
        .filter(|q| {
            matches!(text(q, "state"), "paused" | "building")
                && num(q, "progress").is_some_and(|done| (1..100).contains(&done))
                && p.ready_in(t, text(q, "type"), text(q, "category"))
                    .is_none()
        })
        .filter_map(|q| p.balance_due(text(q, "category"), text(q, "type")))
        .min()?;
    let budget = p.forecast(t, 192);
    (debt > cash && budget.stalled > 0 && budget.free < 0)
        .then_some((debt - cash).max(budget.shortfall))
}

impl Investment {
    /// Protect ore and active assignments on the old side. Unknown stock
    /// at a listed field still has value. A tie isn't a better alternative.
    fn still_serves(&self, t: &Turn, gate: Cell, working: &BTreeMap<Cell, usize>) -> bool {
        let depends = |p: Cell| {
            let old = gate.d(p);
            old <= 18 * 18 && working.keys().all(|q| q.d(p) >= old)
        };
        self.dispatch.iter().any(|&(p, n)| n > 0 && depends(p))
            || t.w.ores.iter().any(|&(p, _)| depends(p))
            || t.policy.knobs.on("ore-memory") && t.map.ore.keys().any(|&p| depends(p))
            || t.map
                .atlas
                .deposits
                .iter()
                .any(|&p| depends(p) && self.remaining(p).is_none_or(|(left, _, _)| left > 0))
    }

    fn redundant<'a>(&self, t: &Turn<'_, 'a>, p: &Production, a: &Activity) -> Option<Object<'a>> {
        let w = t.w;
        let ports = w
            .bases
            .iter()
            .filter(|b| t.book.kind(b.code) == Kind::Refinery)
            .map(|&b| Some((b, p.dock_service(t, b)?)))
            .collect::<Option<Vec<_>>>()?;
        let &(old, past) = ports.iter().min_by_key(|(b, s)| (s.opened, b.pos))?;
        let family = crate::knowledge::yard_links_by_refinery(old.code)?;
        let capacity = t.book.harvesters_per_refinery[match family.faction {
            Faction::Alliance => 0,
            Faction::Soviet => 1,
            Faction::Yuri => return None,
        }];
        let mature = (t.book.builds as u32 + 48).max(160);
        // Keep every technology provider. A different country's refinery,
        // a new foundation, or a deployed crew mine cannot be its substitute.
        if ports.len() < 2
            || capacity == 0
            || ports
                .iter()
                .any(|(b, s)| b.code != old.code || w.frame.saturating_sub(s.opened) < mature)
            || a.colony.holds(old.pos)
            || a.extension.needs_anchor(t, old)
            || !t.map.visible(old.pos)
            || danger(t, old.pos) != 0
            || w.units.iter().any(|u| {
                u.pos.d(past.gate) <= 4
                    || u.raw["target"] == old.id
                    || u.destination().is_some_and(|p| p.d(past.gate) <= 4)
            })
            || [family.yard, family.factory].iter().any(|&code| {
                !w.bases.iter().any(|b| {
                    b.code == code
                        && b.hp.is_some_and(|n| n > 0)
                        && b.raw["online"] == true
                        && b.raw["underConstruction"] == false
                })
            })
        {
            return None;
        }

        // Every real worker must already have a closer, working option.
        // Never redirect a truck to make this counterfactual true.
        let mut working = BTreeMap::new();
        for (&id, &u) in &t.ids.units {
            if !t.book.has_role(u.code, Role::Miner) {
                continue;
            }
            let s = t.book.profile(u);
            let cargo = num(u.raw, "cargo")?;
            if u.code != family.worker
                || !(1..=100).contains(&s.storage)
                || !(0..s.storage).contains(&cargo)
                || safety::loaded(cargo, s.storage)
                || s.speed <= 0
                || u.hp.is_none_or(|n| n < 50)
                || a.occupied.contains(&id)
                || !t.ids.previous.contains_key(&id)
                || u.raw["parasite"] == true
                || !matches!(
                    text(u.raw, "mission"),
                    "Harvest" | "Guard" | "Area_Guard" | "Move"
                )
            {
                return None;
            }
            let &(home, port) = ports
                .iter()
                .filter(|(b, _)| b.pos != old.pos)
                .min_by_key(|(_, s)| (s.gate.d(u.pos), s.gate))?;
            let cycle = growth::truck_cycle(
                s.storage,
                t.book.gather,
                travel(u.pos, port.gate, s.speed),
                t.book.teleporter(u.code),
            ) as u32;
            if port.opened <= past.opened
                || port.gate.d(u.pos) >= past.gate.d(u.pos)
                || port.gate.d(u.pos) <= 1
                || !port.access(t, u.pos)
                || !clear(t, u, home)
                || w.frame.saturating_sub(past.used) < cycle
                || w.frame.saturating_sub(port.emptied?) > cycle
            {
                return None;
            }
            let assigned = working.entry(port.gate).or_insert(0usize);
            *assigned += 1;
            if *assigned > capacity {
                return None;
            }
        }
        (working.values().sum::<usize>() == self.active
            && !self.still_serves(t, past.gate, &working))
        .then_some(old)
    }

    pub(crate) fn retire_depot<'a>(
        &self,
        t: &Turn<'_, 'a>,
        p: &Production,
        a: &mut Activity,
        out: &mut Plan<'a>,
        would_replace: impl FnOnce(&str, i32) -> bool,
    ) {
        if !t.policy.knobs.on("depot-retire")
            || !t.policy.knobs.on("economy")
            || t.w.limit == 0
            || t.w.surplus.is_none_or(|n| n < 0)
            || self.active < 2
            || self.imminent
            || self.recovering().is_some()
            || self.selling
            || self.transfer.is_some()
            || self.destination.is_some()
            || self.request.is_some()
            || self.field_staging()
            || self.field_depot().is_some()
            || self.escort_goal(t.w.frame).is_some()
            || a.reserve.pending()
            || a.extension.request.is_some()
            || a.extension.prefer_chain
            || a.colony.need.is_some()
            || !a.retiring.is_empty()
        {
            return;
        }
        let Some(gap) = gap(t, p, out) else { return };
        let Some(old) = self.redundant(t, p, a) else {
            return;
        };
        let Some(sell) = t.w.actions(old).find(|o| o["kind"] == "sell") else {
            return;
        };
        let s = t.book.profile(old);
        let Some(refund) = t.book.refund(s).filter(|&n| s.refund_base > 0 && n >= gap) else {
            return;
        };
        if would_replace(old.code, refund) {
            return;
        }
        // Dispatch alone starts Production's settlement window. This
        // proposal doesn't change the forecast, ownership or cash.
        a.retiring.insert(old.pos);
        a.events.push("idle_depot_offer");
        out.push((225, Intent::Offered(sell)));
    }
}
