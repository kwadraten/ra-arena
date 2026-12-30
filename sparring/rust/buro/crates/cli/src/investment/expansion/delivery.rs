//! Keep an expansion vehicle out of the generic spare-yard deployer during
//! factory exit and a bounded replan. A quoted purchase never owns a unit.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Delivery {
    vehicle: &'static str,
    site: Cell,
    seen: u32,
    queued: bool,
    driver: Option<(Actor, u32)>,
}
impl Delivery {
    pub(super) fn driver(self) -> Option<Actor> {
        self.driver.map(|s| s.0)
    }

    fn advance(mut self, t: &Turn) -> Option<Self> {
        let w = t.w;
        if w.frame < self.seen || w.frame - self.seen > 96 {
            return None;
        }
        if pending(w, &[self.vehicle]) {
            if self.driver.is_some() || w.count_codes(t.book.codes_of_role(Role::Mcv)) > 0 {
                return None;
            }
            self.queued = true;
            self.seen = w.frame;
            return Some(self);
        }
        if self.driver.is_none() && w.count_codes(t.book.codes_of_role(Role::Mcv)) == 0 {
            return Some(self);
        }
        if !self.queued || w.count_codes(t.book.codes_of_role(Role::Mcv)) != 1 {
            return None;
        }
        let u = *w.units.iter().find(|o| o.code == self.vehicle)?;
        let id = t.ids.id(u);
        let (actor, start) = self.driver.unwrap_or((id, w.frame));
        if id != actor
            || w.frame.saturating_sub(start) >= 832
            || u.hp.is_some_and(|hp| hp < 65)
            || t.book.yard_for(u.code).is_none()
            || danger(t, u.pos) > 0
            || self.driver.is_none()
                && !w
                    .bases
                    .iter()
                    .any(|b| t.book.kind(b.code) == Kind::Factory && b.pos.d(u.pos) <= 64)
        {
            return None;
        }
        self.driver = Some((id, start));
        self.seen = w.frame;
        Some(self)
    }

    pub(super) fn leaving(self, t: &Turn) -> bool {
        let Some((id, start)) = self.driver else {
            return false;
        };
        let Some(u) = t.ids.get(id) else {
            return false;
        };
        if t.w.frame.saturating_sub(start) >= 192 {
            return false;
        }
        t.w.bases.iter().copied().any(|b| {
            if t.book.kind(b.code) != Kind::Factory {
                return false;
            }
            let (x, y) = t.book.profile(b).footprint;
            (0..x.clamp(1, 10)).contains(&(u.pos.0 - b.pos.0))
                && (0..y.clamp(1, 10)).contains(&(u.pos.1 - b.pos.1))
        })
    }
}

impl Investment {
    pub(in crate::investment) fn record_delivery(&mut self, t: &Turn, orders: &[String]) {
        if !convoy::enabled(t) || !t.policy.knobs.on("mcv-handoff") {
            return;
        }
        let Some((_, vehicle)) = self.request.filter(|q| t.book.has_role(q.1, Role::Mcv)) else {
            return;
        };
        let Some(site) = self.reserve.planned else {
            return;
        };
        if t.w.offers.iter().any(|o| {
            o["kind"] == "produce"
                && o["type"] == vehicle
                && o["category"] == "vehicle"
                && orders.iter().any(|key| o["id"] == *key)
        }) {
            self.reserve.delivery = Some(Delivery {
                vehicle,
                site,
                seen: t.w.frame,
                queued: false,
                driver: None,
            });
        }
    }

    pub(super) fn advance_delivery(&mut self, t: &Turn) {
        let Some(last) = self.reserve.delivery.take() else {
            return;
        };
        if !convoy::enabled(t)
            || !t.policy.knobs.on("economy")
            || !t.policy.knobs.on("mcv-handoff")
            || self.selling
            || t.w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0
            || t.w.count_codes(t.book.codes_of_kind(Kind::Refinery)) == 0
            || self.transfer.is_some()
            || t.intel.directive.trade.active()
            || !self
                .reserve
                .live
                .iter()
                .any(|f| f.pos == last.site && f.cells >= 12)
        {
            return;
        }
        self.reserve.delivery = last.advance(t);
    }
}
