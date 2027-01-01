//! A single opportunity and purchase budget per observation. The roster
//! determines available tools. Recent resistance determines what leaves.
use super::*;
use crate::economy::{Assessment, flood};
use crate::investment::Investment;
use buro_strategy::garrison;

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Brief {
    pub(super) crew: usize,
    pub(super) pickup: Option<(Actor, Actor)>,
    pub(super) opening: Option<Cell>,
    pub(crate) spy: Option<Cell>,
    pub(super) wants: (bool, bool),
    pub(super) scout: bool,
    pub(super) hold: bool,
    pub(super) armor: bool,
    pub(super) mass: bool,
}

/// A gun or a guarded building is not an invitation to train a courier.
/// Keep an entry for each observed house. Adjacent factories may have
/// different screens, even if the middle of the base is under fire.
pub(crate) fn exposed(t: &Turn, at: Cell, spy: bool) -> bool {
    if t.intel.knowledge.hazards.iter().any(|h| h.contains(at)) {
        return false;
    }
    if spy
        && t.intel
            .knowledge
            .hidden_detectors
            .iter()
            .any(|h| h.contains(at))
    {
        return false;
    }
    for e in &t.intel.targets {
        if !e.enemy || e.object.hp == Some(0) {
            continue;
        }
        let d = at.d(e.center());
        if d > 24 * 24 {
            continue;
        }
        if e.stats.detector && spy && d <= (e.stats.detect_range.max(4) + 2).pow(2) {
            return false;
        }
        if e.danger <= 0 && !e.stats.detector {
            continue;
        }
        let range = crate::valuation::range_cells(e.stats, false);
        if range > 0
            && d <= (range + if e.stats.building { 3 } else { 2 })
                .clamp(5, 24)
                .pow(2)
        {
            return false;
        }
    }
    true
}

fn crowded(t: &Turn, at: Cell) -> bool {
    let mut seen = garrison::Look {
        at: t
            .map
            .age(at, t.w.frame)
            .map(|age| t.w.frame.saturating_sub(age)),
        ..Default::default()
    };
    for c in &t.intel.knowledge.contacts {
        if c.fixed && !far(c.cell, at, BASE) {
            seen.factories += usize::from(t.book.kind(&c.code) == Kind::Factory);
            seen.guns += usize::from(crate::outpost::fortify::ground_gun(t, &c.code));
        }
    }
    // The historical prior alone cannot release the tank budget.
    seen.factories == 0
        && garrison::crowded(seen) >= 0.75
        && t.intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy
                    && e.object.category == "infantry"
                    && e.danger > 0
                    && !far(e.center(), at, BASE)
            })
            .take(8)
            .count()
            == 8
}

fn enough(t: &Turn, code: &str, category: &str, allowance: i32) -> bool {
    let s = t.book.get(code, category, 0, None);
    s.cost_known && s.price > 0 && s.price <= allowance
}

pub(super) use crate::relay::ride::carrier as car_type;

pub(super) fn vacant(t: &Turn, u: Object) -> bool {
    u.category == "vehicle" && crate::relay::ride::car(t, u) && u.occupants() == Some(0)
}

pub(super) fn eligible(t: &Turn, a: &Activity) -> bool {
    t.policy.entry == crate::options::Entry::Adaptive
        && !t.policy.maritime()
        && t.policy.knobs.on("hollow-base")
        && t.policy.knobs.on("specials")
        && !crate::swarm::active(t)
        && !t.map.atlas.oil_only
        && !a.deploying.blocks(t.w.home, 36)
        && t.w.units.len() <= 512
        && t.intel.targets.len() <= 256
}

impl Raiders {
    pub(crate) fn assess(
        &self,
        t: &Turn,
        a: &Activity,
        m: &Investment,
        booked: &BTreeSet<Actor>,
    ) -> Brief {
        let mut plan = Brief::default();
        let w = t.w;
        if !eligible(t, a) {
            return plan;
        }
        let Some(at) = seat(t) else { return plan };
        plan.mass = t.intel.knowledge.enemies.values().any(flood);
        plan.hold = m.raids.contact || a.assessment.pickets(t).under_attack();
        if plan.hold
            || m.selling
            || m.active == 0
            || w.surplus.is_some_and(|p| p < 0)
            || w.count_codes(t.book.codes_of_kind(Kind::Barracks)) == 0
        {
            return plan;
        }
        plan.armor = plan.mass && w.frame < 9_000 && w.count(TANKS) < 10 && crowded(t, at);
        if plan.armor
            || Assessment::anti_air_gap(t)
            || a.assessment.air_threat(t)
            || m.raids.count > 0 && !a.assessment.pickets(t).established() && w.count(TANKS) < 3
        {
            return plan;
        }
        let factory = w.count_codes(t.book.codes_of_kind(Kind::Factory)) > 0;
        let mut count = 0;
        let mut best = None;
        for &e in &t.intel.targets {
            if !objective(t, e, at)
                || a.assault_sites.contains(&e.center())
                || !exposed(t, e.center(), false)
            {
                continue;
            }
            let kind = t.book.kind(e.object.code);
            let priority = worth(kind)
                + if kind == Kind::Barracks && plan.mass {
                    48
                } else {
                    0
                }
                + e.denial_value(t.book).clamp(0, 2000) / 100;
            count += 1;
            best = best.max(Some((priority, std::cmp::Reverse(e.center()))));
        }
        plan.opening = best.map(|(_, q)| q.0);
        let cash = w.cash.unwrap_or_default();
        plan.scout = plan.opening.is_none()
            && w.frame >= 900
            && w.frame < 4_800
            && cash >= 800
            && !plan.mass
            && !t.map.visible(at)
            && far(at, w.home, HOME);
        if !factory
            || self.last.is_some_and(|x| w.frame.saturating_sub(x) < 1_200)
            || !self.jobs.is_empty()
            || !self.landed.is_empty()
            || !far(at, w.home, HOME)
        {
            return plan;
        }
        if let Some(pair) = pickup::district(t, a, booked, at, plan) {
            return pair;
        }
        let home = |u: Object| !far(u.pos, w.home, HOME);
        let free = |id: &Actor| !a.occupied.contains(id) && !a.riders.contains_key(id);
        let cars = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| free(id) && home(**u) && vacant(t, **u))
            .count();
        let men = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| free(id) && home(**u) && soldier(t, **u))
            .count();
        // A short opportunity may expire before training finishes. One
        // existing car can collect a rider before the main column departs.
        let staging = !w.multiple_rivals()
            && cars > 0
            && (plan.mass || m.raids.count > 0 || t.intel.directive.operation.engaged)
            && (w.count(TANKS) >= 2 || cars >= 2 || a.assessment.pickets(t).established());
        if cars > 0 && t.policy.knobs.on("infiltration") && t.policy.gains.committed.is_none() {
            let own = t
                .ids
                .units
                .iter()
                .find(|(id, u)| free(id) && home(**u) && operative(t, **u));
            let buy = crate::infiltration::available(t)
                .filter(|(_, price)| cash >= price.saturating_add(900));
            let passenger = own
                .map(|(_, u)| t.book.profile(*u))
                .or_else(|| buy.map(|(code, _)| t.book.get(code, "infantry", 0, None)));
            if let Some(p) = passenger
                && let Some(v) = t
                    .ids
                    .units
                    .iter()
                    .filter(|(id, u)| free(id) && home(**u) && vacant(t, **u))
                    .map(|(_, u)| t.book.profile(*u))
                    .find(|v| v.may_board(&p))
            {
                let target = targets::spy_target(t, a, at, w.home, v.speed, None);
                // An existing spy can stage before a building comes into
                // sight. Reserve a purchase only against a useful live site.
                if let Some((site, value)) = target
                    && (own.is_some() || value >= p.price && (men == 0 || cars > 1))
                {
                    plan.spy = Some(site);
                } else if own.is_some()
                    && !w.multiple_rivals()
                    && !t.map.visible(at)
                    && (staging || t.intel.directive.operation.advancing || cars > 1)
                {
                    plan.spy = Some(at);
                }
                if plan.spy.is_some() {
                    plan.crew = 1 + men.min(cars - 1).min(count).min(TEAM - 1);
                    return plan;
                }
            }
        }
        if count == 0 && !staging {
            return plan;
        }
        let allowance = cash.saturating_sub(600);
        let offers = |c: &str| {
            w.offers
                .iter()
                .any(|o| o["kind"] == "produce" && o["type"] == c)
        };
        let rider = t
            .book
            .codes_of_role(Role::Engineer)
            .iter()
            .any(|c| offers(c) && enough(t, c, "infantry", allowance));
        let vehicle = w.offers.iter().any(|o| {
            o["kind"] == "produce"
                && car_type(t, text(o, "type"))
                && !t.book.facts(text(o, "type")).open_top
                && enough(t, text(o, "type"), "vehicle", allowance)
        });
        if (men == 0 && !rider) || (cars == 0 && !vehicle) {
            return plan;
        }
        let crew = count
            .clamp(1, TEAM)
            .min(cars.max(1).max(if cash >= 3500 { 2 } else { 1 }));
        let (hire, order) = lacks(crew, men, cars, 0);
        let queued = |f: fn(&Turn, &str) -> bool| {
            list(w.view, "production")
                .iter()
                .any(|q| f(t, text(q, "type")))
        };
        plan.crew = crew;
        plan.wants = (
            hire && rider
                && !queued(|t, c| t.book.has_role(c, Role::Engineer))
                && (cars > 0 || allowance >= 1200),
            order && vehicle && !queued(car_type) && (men > 0 || allowance >= 1200),
        );
        plan
    }
}
