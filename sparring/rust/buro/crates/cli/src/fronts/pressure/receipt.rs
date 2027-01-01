//! Both guns must have been dispatched against the same worker before
//! it crossed the one-gun threshold. A fresh order below it buys no time.
use super::*;
use crate::execute::{Dispatch, Issued};

pub(in crate::fronts) struct Receipt {
    pub(super) guns: [Actor; 2],
    owner: String,
    code: String,
    first: u32,
    site: Cell,
    seen: u32,
    issued: u32,
}

impl Receipt {
    pub(super) fn remaining(&self, t: &Turn, enemy: Target) -> Option<u32> {
        let now = t.w.frame;
        let c = t.intel.knowledge.current_track(enemy, now)?;
        if now.checked_sub(self.seen)? != STEP as u32
            || c.first != self.first
            || c.previous != Some(self.site)
            || c.owner != self.owner
            || c.code != self.code
            || t.ids.elapsed != STEP as u32
            || !self.guns.iter().all(|id| t.ids.previous.contains_key(id))
        {
            return None;
        }
        // Same outer bound as a stalled front route.
        192u32.checked_sub(now.checked_sub(self.issued)?)
    }
}

pub(in crate::fronts) fn accepted(
    t: &Turn,
    a: &Activity,
    orders: &Dispatch,
    routes: &BTreeMap<Actor, Route>,
    prior: Option<Receipt>,
) -> Option<Receipt> {
    if !a.events.contains(&"raid_miner") {
        return None;
    }
    let mut raids = a.assignments.iter().filter(|(_, o)| o.role == Role::Raid);
    let (&left, lead) = raids.next()?;
    let (&right, wing) = raids.next()?;
    let site = lead.focus?;
    if raids.next().is_some() || wing.focus != Some(site) {
        return None;
    }
    // Fire retains a cell only. An overlapping target makes the recipient
    // of that shot ambiguous, even when only one worker is present.
    let mut targets = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.center() == site);
    let &enemy = targets.next()?;
    if !enemy.miner || enemy.object.hp.is_none() || targets.next().is_some() {
        return None;
    }
    let guns = [left, right];
    let now = t.w.frame;
    let mut both = true;
    for id in guns {
        match orders.get(&id) {
            Some(Issued::Fire(Some(p))) if *p == site => {}
            Some(Issued::March(_, _))
                if routes.get(&id).is_some_and(|r| {
                    r.sent == now && r.mission.role == Role::Raid && r.mission.focus == Some(site)
                }) => {}
            None => both = false,
            _ => return None,
        }
    }
    if both && enemy.stats.hp(enemy.object) > REMAINDER {
        let c = t.intel.knowledge.current_track(enemy, now)?;
        return Some(Receipt {
            guns,
            owner: c.owner.clone(),
            code: c.code.clone(),
            first: c.first,
            site,
            seen: now,
            issued: now,
        });
    }
    let mut kept = prior.filter(|r| r.guns == guns)?;
    kept.remaining(t, enemy)?;
    kept.seen = now;
    kept.site = site;
    Some(kept)
}
