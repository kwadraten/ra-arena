//! Restore a missing unloading point. Only money in the public balance can
//! finance starts. Sale/refund estimates justify a rescue, never prove it.
use super::*;
use crate::production::Production;
use serde_json::{Value, json};

#[derive(Clone, Copy)]
enum Pending {
    Cancel(&'static str),
    Sale(&'static str, Cell),
}
struct Attempt {
    order: Pending,
    frame: u32,
    balance: i32,
}
#[derive(Default)]
pub(super) struct Recovery {
    // Occupied seats are real previous observations, never future alias strings.
    depot: Option<&'static str>,
    window: Option<u32>,
    loads: BTreeMap<Actor, (i32, u32)>,
    reopened: Option<u32>,
    dock_requested: bool,
    disputed: bool,
    alternate: Option<Actor>,
    awaiting: Option<Attempt>,
    retries: usize,
    retry_after: u32,
    /// The house that was sold last for a nearly finished refinery.
    sold: Option<(u32, Cell)>,
    pub(super) lock: Option<&'static str>,
    pub(super) report: Option<Value>,
}
fn refinery(w: &World) -> Option<&'static str> {
    [
        crate::knowledge::yard_links_for(crate::knowledge::Faction::Soviet).refinery,
        crate::knowledge::yard_links_for(crate::knowledge::Faction::Alliance).refinery,
    ]
    .into_iter()
    .find(|&r| w.count(&[r]) > 0)
}
fn compatible(unit: &str, depot: &str) -> bool {
    crate::knowledge::yard_links_by_worker(unit)
        .filter(|links| links.faction != crate::knowledge::Faction::Yuri)
        .is_some_and(|links| links.refinery == depot)
}
fn buildings(q: &Value) -> bool {
    q["category"] == "building" && q["state"] != "queued"
}

fn control<'a>(w: &World<'a>, q: &Value, kind: &str) -> Option<&'a Value> {
    w.offers
        .iter()
        .copied()
        .find(|a| a["kind"] == kind && a["category"] == q["category"] && a["type"] == q["type"])
}
fn spare(s: &str) -> Option<&'static str> {
    FACTORY.iter().copied().find(|&c| c == s)
}
/// Houses that nobody needs before the first miner works again.
const LUXURY: &[&str] = &["GAAIRC", "AMRADR", "NARADR", "GATECH", "NATECH"];
/// Credits up to which a begun refinery comes before everything else, even
/// before the guns.
const MILE: i32 = 1_000;

pub(super) fn on(t: &Turn) -> bool {
    t.policy.knobs.on("economy") && t.policy.knobs.on("recovery")
}

impl Recovery {
    /// Finishes the refinery that is nearly paid while no other one stands. It
    /// brings a miner along, so an empty field is no reason to wait. One lay at
    /// ninety-four percent for a thousand frames, a hundred and twenty credits
    /// short, beside a radar worth five hundred, until the yard was lost.
    fn finish<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        p: &Production,
        last: &'static str,
    ) {
        let w = t.w;
        let queue = list(w.view, "production");
        let begun = queue.iter().find(|q| buildings(q) && q["type"] == last);
        if !t.policy.knobs.on("last-mile")
            || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0
            || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) > 0
            || begun.is_none_or(|q| num(q, "progress").unwrap_or(0) <= 0)
        {
            return;
        }
        let (Some(due), Some(cash)) = (p.balance_due("building", last), w.cash) else {
            return;
        };
        if due <= 0 || due > MILE {
            return;
        }
        self.lock = Some(last);
        if cash >= due {
            return;
        }
        for q in queue {
            if q["category"] != "building"
                && matches!(text(q, "state"), "building" | "paused")
                && let Some(cmd) = control(w, q, "hold")
            {
                out.push((239, Intent::Offered(cmd)));
            }
        }
        // One house at a time. The money of the last one is still on its way.
        let coming = self.sold.is_some_and(|(at, pos)| {
            let age = w.frame.saturating_sub(at);
            age < 32 || age < 256 && w.bases.iter().any(|b| b.pos == pos)
        });
        if coming {
            return;
        }
        let gap = due - cash;
        let sale = (w.bases.iter())
            .filter(|b| LUXURY.contains(&b.code) && !a.retiring.contains(&b.pos))
            .filter_map(|&b| {
                let sell = w.actions(b).find(|o| o["kind"] == "sell")?;
                let credit = t.book.refund(t.book.profile(b)).filter(|&n| n > 0)?;
                // The cheapest one that suffices, or else the dearest.
                let key = (credit < gap, if credit < gap { -credit } else { credit });
                Some((key, b.pos, sell))
            })
            .min_by_key(|x| (x.0, x.1));
        if let Some((_, pos, sell)) = sale {
            out.push((252, Intent::Offered(sell)));
            a.retiring.insert(pos);
            self.sold = Some((w.frame, pos));
            a.events.push("recovery_last_mile");
        }
    }

    fn stop(&mut self) {
        self.window = None;
        self.loads.clear();
        self.reopened = None;
        self.awaiting = None;
        self.lock = None;
        self.retries = 0;
        self.dock_requested = false;
        self.disputed = false;
        self.alternate = None;
        self.retry_after = 0;
    }
    fn reconcile(&mut self, t: &Turn, a: &mut Activity) {
        let Some(p) = &self.awaiting else {
            return;
        };
        let w = t.w;
        let elapsed = w.frame.saturating_sub(p.frame);
        let (done, event) = match p.order {
            Pending::Sale(code, pos) => (
                !w.bases.iter().any(|b| b.code == code && b.pos == pos),
                "recovery_line_gone",
            ),
            Pending::Cancel(cat) => (
                !list(w.view, "production")
                    .iter()
                    .any(|row| text(row, "category") == cat),
                "recovery_lane_empty",
            ),
        };
        if done {
            a.events.push(event);
            if w.cash.is_some_and(|x| x > p.balance) {
                a.events.push("recovery_credit_up");
            }
            self.retry_after = w.frame.saturating_add(16);
            self.awaiting = None;
        } else if elapsed > 256 {
            // Do not chain sales while a reverse animation may still be running.
            self.retry_after = w.frame.saturating_add(256);
            self.awaiting = None;
            self.retries += 1;
            a.interrupted += 1;
            a.events.push("recovery_no_effect");
        }
    }
    fn capture(&mut self, t: &Turn, depot: &str) {
        for (&id, &u) in &t.ids.units {
            if !compatible(u.code, depot) {
                continue;
            }
            if let Some(cargo) = num(u.raw, "cargo") {
                let cap = t.book.profile(u).storage;
                if (1..=100).contains(&cap) && (1..=cap).contains(&cargo) {
                    self.loads.entry(id).or_insert((cargo, 0));
                }
            }
        }
    }
    fn dock<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        depot: &'static str,
    ) {
        let w = t.w;
        if self.window.is_none() {
            return;
        }
        let opened = *self.reopened.get_or_insert_with(|| {
            a.events.push("recovery_depot_seen");
            w.frame
        });
        // A second customer may already have reserved this new depot, even
        // if its load is later empty or the customer leaves our observation.
        let miners = t
            .ids
            .units
            .iter()
            .filter(|(_, u)| t.book.has_role(u.code, Role::Miner));
        let mut other = None;
        self.disputed |= self.loads.len() != 1
            || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) != 1
            || w.count_codes(t.book.codes_of_role(Role::Miner)) > 2
            || miners.clone().count() != w.count_codes(t.book.codes_of_role(Role::Miner));
        for (&id, &u) in miners {
            if !self.loads.contains_key(&id) {
                self.disputed |= num(u.raw, "cargo") != Some(0);
                other = Some(id);
            }
        }
        self.disputed |= self.alternate.is_some() && self.alternate != other;
        self.alternate = other;
        self.loads.retain(|&id, (old, sent)| {
            let Some(u) = t.ids.get(id) else {
                return false;
            };
            match num(u.raw, "cargo") {
                Some(0) if *old > 0 => {
                    a.events.push(if *sent > 0 {
                        "recovery_return_emptied"
                    } else {
                        "recovery_auto_emptied"
                    });
                    false
                }
                Some(n) if n > 0 => true,
                _ => false,
            }
        });
        if self.loads.is_empty() || w.frame.saturating_sub(opened) > 2048 {
            self.stop();
            return;
        }
        // A moving miner can reserve a refinery from several cells away.
        // The public enter bit alone cannot prove the berth is free. Restrict
        // intervention to one full, stationary, previously orphaned truck in
        // the opening window. Never resubmit into an unobserved reservation.
        if self.dock_requested
            || self.loads.len() != 1
            || self.disputed
            || !((80_u32.max(t.book.builds as u32 + 16))..=192)
                .contains(&w.frame.saturating_sub(opened))
            || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) != 1
            || w.count_codes(t.book.codes_of_role(Role::Miner)) > 2
            || w.surplus.is_none_or(|p| p < 0)
        {
            return;
        }
        let Some(&home) = w
            .bases
            .iter()
            .find(|b| b.code == depot && b.hp == Some(100) && danger(t, b.pos) == 0)
        else {
            return;
        };
        let nearest = self
            .loads
            .iter()
            .filter_map(|(&id, &(_, sent))| {
                let u = t.ids.get(id)?;
                let n = num(u.raw, "cargo")?;
                let cap = t.book.profile(u).storage;
                let d = u.pos.d(dock(home));
                (compatible(u.code, depot)
                    && u.can("enter")
                    && (1..=100).contains(&cap)
                    && n == cap
                    && t.ids.previous.get(&id).is_some_and(|&(p, _, _)| p == u.pos)
                    && !a.occupied.contains(&id)
                    && sent == 0
                    && unload::clear(t, u, home)
                    && !t.intel.knowledge.avoid(u.pos, home.pos)
                    && danger(t, u.pos) == 0)
                    .then_some((d, id))
            })
            .min();
        if let Some((_, id)) = nearest
            && let Some(u) = t.ids.get(id)
            && !w.units.iter().any(|v| {
                v.id != u.id
                    && t.book.has_role(v.code, Role::Miner)
                    && num(v.raw, "cargo") != Some(0)
            })
        {
            out.push((224, Intent::Interact(u, "enter", home)));
            a.occupied.insert(id);
            a.events.push("recovery_return_attempt");
        }
    }

    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        p: &Production,
    ) {
        self.restore(t, a, out, p);
        if on(t)
            && self.lock.is_none()
            && self.awaiting.is_none()
            && let Some(last) = self.depot
        {
            self.finish(t, a, out, p, last);
        }
    }

    /// The rule for a loaded miner that has nowhere to unload.
    fn restore<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        p: &Production,
    ) {
        self.lock = None;
        self.report = None;
        if !on(t) {
            self.stop();
            return;
        }
        let w = t.w;
        self.reconcile(t, a);
        if let Some(last) = refinery(w) {
            self.depot = Some(last);
            self.dock(t, a, out, last);
            return;
        }
        if self.reopened.is_some() {
            self.stop();
        }
        // A newly attached observer can identify a blocked economy from
        // the current full load and compatible yard alone. A starting MCV or
        // an empty crate miner is insufficient evidence for selling anything.
        let inferred = || {
            let mut kinds = crate::knowledge::YARD_LINKS
                .iter()
                .filter(|links| links.faction != crate::knowledge::Faction::Yuri)
                .filter(|links| {
                    w.count(&[links.yard]) > 0
                        && w.units.iter().any(|&u| {
                            u.code == links.worker
                                && t.book.profile(u).storage > 0
                                && num(u.raw, "cargo") == Some(t.book.profile(u).storage)
                        })
                });
            let candidate = kinds.next()?.refinery;
            kinds.next().is_none().then_some(candidate)
        };
        let Some(last) = self.depot.or_else(inferred) else {
            return;
        };
        self.depot = Some(last);
        let Some(cash) = w.cash else {
            return;
        };
        if w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0
            || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) > 0
            || w.count(&[crate::knowledge::OIL_DEFAULT]) > 0
            || w.count_codes(t.book.codes_of_kind(Kind::Power)) == 0
            || w.count_codes(t.book.codes_of_role(Role::Miner)) == 0
        {
            self.stop();
            return;
        }
        let now = w.frame;
        let start = *self.window.get_or_insert(now);
        self.capture(t, last);
        if self.loads.is_empty() || now.saturating_sub(start) > 5600 || self.retries >= 2 {
            return;
        }
        let queue = list(w.view, "production");
        let top = queue.iter().find(|q| buildings(q));
        let pending = top.is_some_and(|q| q["type"] == last);
        let offered = w
            .offers
            .iter()
            .any(|o| o["kind"] == "produce" && o["type"] == last && o["category"] == "building");
        let direct = crate::knowledge::yard_links_by_refinery(last)
            .filter(|links| links.faction != crate::knowledge::Faction::Yuri)
            .is_some_and(|links| w.count(&[links.yard]) > 0);
        if !pending && !offered && !(direct && top.is_some()) {
            return;
        }
        let Some(cost) = p.quote(t, last, "building").filter(|&x| x > 0) else {
            return;
        };
        if !t.book.known(last) {
            return;
        }
        let bill = if pending {
            p.balance_due("building", last).unwrap_or(cost)
        } else {
            cost
        };
        let gap = bill.saturating_sub(cash).max(0);
        // Never sacrifice the last factory of any country or a facility
        // about to be evacuated. Each resale is reconsidered after settlement.
        let mut sales = Vec::new();
        let mut total = 0i32;
        let mut copies = FACTORY
            .iter()
            .map(|&code| (code, w.count(&[code]).saturating_sub(1)))
            .collect::<BTreeMap<_, _>>();
        for &b in &w.bases {
            let Some(code) = spare(b.code) else {
                continue;
            };
            let Some(sell) = w.actions(b).find(|o| o["kind"] == "sell") else {
                continue;
            };
            let Some(credit) = t.book.refund(t.book.profile(b)).filter(|&n| n > 0) else {
                continue;
            };
            if a.retiring.contains(&b.pos) || !t.book.known(code) {
                continue;
            }
            sales.push((credit, b, sell));
        }
        sales
            .sort_by_key(|&(credit, b, _)| (std::cmp::Reverse(credit), b.hp.unwrap_or(100), b.pos));
        sales.retain(|(_, b, _)| {
            if let Some(n) = copies.get_mut(b.code)
                && *n > 0
            {
                *n -= 1;
                true
            } else {
                false
            }
        });
        for (value, _, _) in sales.iter().take(3) {
            total = total.saturating_add(*value);
        }
        let cancel = top
            .filter(|q| {
                !pending
                    && num(q, "queued").unwrap_or(0) == 0
                    && !matches!(t.book.kind(text(q, "type")), Kind::Power | Kind::Refinery)
                    && !queue
                        .iter()
                        .any(|o| o["category"] == "building" && o["state"] == "queued")
            })
            .and_then(|q| {
                Some((
                    control(w, q, "cancel")?,
                    p.refundable(t, "building", text(q, "type"))?,
                ))
            });
        let expected = cancel.map_or(0, |(_, credit)| credit);
        let viable = total.saturating_add(expected) >= gap;
        if t.policy.record_economy {
            self.report = Some(json!({"depot":last,"due":bill,"cash":cash,"shortfall":gap,
            "release":expected,"lines":total,"attempt":self.awaiting.is_some(),"viable":viable,
            "since":start,"loaded":self.loads.len()}));
        }
        if !viable && self.awaiting.is_none() {
            return;
        }
        if top.is_some() && !pending && cancel.is_none() {
            return;
        }
        self.lock = Some(last);
        // Reserve the restoration budget even if it will be paid in instalments.
        // A manually held lane gets a resume once placement has actually occurred.
        if cash
            < p.forecast(t, 1400)
                .due
                .saturating_add(if pending { 0 } else { cost })
        {
            for q in queue.iter().filter(|q| {
                q["category"] != "building" && matches!(text(q, "state"), "building" | "paused")
            }) {
                if let Some(cmd) = control(w, q, "hold") {
                    out.push((239, Intent::Offered(cmd)));
                }
            }
        }
        if self.awaiting.is_some() || now < self.retry_after {
            return;
        }
        if let Some((cmd, _)) = cancel {
            out.push((253, Intent::Offered(cmd)));
            a.events.push("recovery_unlock_queue");
        } else if gap > 0
            && (pending || offered)
            && let Some(&(_, b, cmd)) = sales.first()
        {
            out.push((252, Intent::Offered(cmd)));
            a.retiring.insert(b.pos);
            a.events.push("recovery_fund_depot");
        }
    }

    pub(super) fn submitted(&mut self, t: &Turn, orders: &[String]) {
        let w = t.w;
        if self.reopened.is_some() {
            for s in orders {
                let mut bits = s.split(':');
                if bits.next() != Some("r") || bits.nth(1) != Some("enter") {
                    continue;
                }
                let id = bits.next();
                for (&actor, (_, sent)) in &mut self.loads {
                    if let Some(u) = t.ids.get(actor)
                        && Some(u.id) == id
                    {
                        *sent = w.frame;
                        self.dock_requested = true;
                    }
                }
            }
        }
        if self.lock.is_none() || self.awaiting.is_some() {
            return;
        }
        for q in list(w.view, "actions") {
            if !orders.iter().any(|s| q["id"] == *s) {
                continue;
            }
            let action = match text(q, "kind") {
                "cancel" if q["category"] == "building" => Pending::Cancel("building"),
                "sell" => {
                    let Some(b) = w.bases.iter().find(|b| b.id == text(q, "unit")) else {
                        continue;
                    };
                    let Some(code) = spare(b.code) else {
                        continue;
                    };
                    Pending::Sale(code, b.pos)
                }
                _ => continue,
            };
            self.awaiting = Some(Attempt {
                order: action,
                frame: w.frame,
                balance: w.cash.unwrap_or(0),
            });
            break;
        }
    }
}

#[cfg(test)]
mod tests;
