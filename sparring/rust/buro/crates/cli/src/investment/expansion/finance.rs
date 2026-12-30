//! A positive remote site can justify retaining cash across several
//! production offers. This is a bounded preference, not an issued purchase.
use super::*;

#[derive(Clone, Copy)]
struct Project {
    pos: Cell,
    mcv: &'static str,
    unlock: &'static str,
    price: i32,
    start: u32,
    verified: u32,
}
#[derive(Default)]
pub(super) struct Fund {
    project: Option<Project>,
    retry: u32,
}

impl Fund {
    pub(super) fn bonus(&self, p: Cell, now: u32, net: i64) -> i64 {
        if self
            .project
            .is_some_and(|v| v.pos == p && now >= v.start && now - v.start < 1536)
        {
            (net / 4).clamp(0, 3000)
        } else {
            0
        }
    }
    pub(super) fn status(&self) -> Option<(i32, i32, &'static str, u32, u32)> {
        self.project
            .map(|v| (v.pos.0, v.pos.1, v.mcv, v.start, v.verified))
    }
}

impl Investment {
    /// Budget concurrent purchases against a temporary interruption to ore
    /// returns. We must be able to identify the actual expansion order. An
    /// idle field proposal or a replacement for the last yard does not count.
    pub fn protect_expansion(&self, t: &Turn) -> bool {
        let w = t.w;
        convoy::enabled(t)
            && t.policy.knobs.on("expansion-cash")
            && t.policy.knobs.on("economy")
            && w.count_codes(t.book.codes_of_kind(Kind::ConYard)) > 0
            && !self.selling
            && !t.intel.directive.trade.active()
            && self.reserve.planned.is_some()
            && w.frame < self.reserve.until
            && (pending_role(w, t.book, Role::Mcv)
                || self
                    .request
                    .is_some_and(|r| t.book.has_role(r.1, Role::Mcv)))
    }

    pub(super) fn early_fund(
        &self,
        t: &Turn,
        price: i32,
        quote: &crate::production::Forecast,
    ) -> bool {
        let w = t.w;
        t.policy.knobs.on("early-fund")
            && t.policy.knobs.on("expansion-fund")
            && t.policy.knobs.on("economy")
            && convoy::enabled(t)
            && self.active >= 3
            && w.count(TANK) >= 5
            && self.reserve.certain
            && self.reserve.net >= 2 * i64::from(price)
            && w.cash.is_some_and(|v| v >= 1000)
            && quote.income >= price / 4
            && quote.free >= price / 2 + 300
            && quote.shortfall == 0
            && quote.stalled == 0
    }
    pub fn funded_unlock(&self) -> Option<&'static str> {
        let project = self.reserve.fund.project?;
        self.request
            .filter(|r| r.1 == project.unlock && self.capital() >= project.price)
            .map(|r| r.1)
    }
    pub(super) fn review_fund(&mut self, t: &Turn, p: &Production) {
        let w = t.w;
        let now = w.frame;
        let enabled = convoy::enabled(t)
            && t.policy.knobs.on("expansion-fund")
            && t.policy.knobs.on("economy");
        if !enabled {
            self.reserve.fund = Fund::default();
            return;
        }
        let flag = |x: &str| w.count(&[x]) > 0;
        let opportunity = self.convoy.capital;
        self.convoy.capital = 0;
        if self.imminent
            || self.selling
            || self.transfer.is_some()
            || t.intel.directive.trade.active()
            || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) != 1
            || w.count_codes(t.book.codes_of_role(Role::Mcv)) > 0
            || pending_role(w, t.book, Role::Mcv)
            || w.count(TANK) < 4
            || self.active < 2
            || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) == 0
            || w.surplus.is_none_or(|x| x < 0)
            || w.cash.is_none_or(|x| x < 500)
        {
            self.reserve.fund.project = None;
            return;
        }
        let mut active = self.reserve.fund.project;
        if let Some(old) = active {
            if now < old.start || now - old.start >= 1536 {
                self.reserve.fund.project = None;
                self.reserve.fund.retry = now.saturating_add(384);
                return;
            }
            let (_, factory, _, _) = REBUILD
                .iter()
                .find(|line| line.3 == old.mcv)
                .expect("recorded line");
            let absent = !self
                .reserve
                .live
                .iter()
                .any(|f| f.pos == old.pos && f.cells >= 12);
            let blocked = self.reserve.retry.get(&old.pos).is_some_and(|&n| n > now)
                || danger(t, old.pos) > 0
                || t.intel.knowledge.avoid(w.home, old.pos)
                || w.bases
                    .iter()
                    .any(|&b| t.book.kind(b.code) == Kind::Refinery && dock(b).d(old.pos) <= 100);
            if absent
                || blocked
                || !flag(factory)
                || now - old.verified > 256
                || self.reserve.focus == Some(old.pos) && self.reserve.net <= 1500
            {
                active = None;
            }
        }
        if now >= self.reserve.fund.retry
            && opportunity > 0
            && self.reserve.certain
            && self.reserve.net > 1500
            && let Some(goal) = self.reserve.focus
            && let Some(&(_, _, unlock, mcv)) =
                REBUILD.iter().find(|&&(y, f, _, _)| flag(y) && flag(f))
            && let Some((price, _)) = cost(t, mcv, "vehicle")
            && (flag(unlock)
                || pending(w, &[unlock])
                || offered(t, unlock)
                || offered(t, mcv)
                || list(w.view, "production")
                    .iter()
                    .any(|q| q["category"] == "building"))
        {
            let quote = p.forecast(t, 1200);
            let same = active.filter(|s| s.pos == goal && s.mcv == mcv);
            if same.is_some()
                || self.early_fund(t, price, &quote)
                || quote.free >= price.saturating_add(400)
                    && quote.shortfall == 0
                    && w.cash.is_some_and(|v| v >= price / 2 + 600)
            {
                active = Some(Project {
                    pos: goal,
                    mcv,
                    unlock,
                    price: price.min(3000),
                    start: same.map_or(now, |s| s.start),
                    verified: now,
                });
            }
        }
        self.reserve.fund.project = active;
        if let Some(v) = active {
            // Cash was already collected. When it falls, never earmark
            // the last emergency reserve or treat expected ore as balance.
            self.convoy.capital = v.price.min((w.cash.unwrap_or(0) - 500).max(0));
        }
    }
}
