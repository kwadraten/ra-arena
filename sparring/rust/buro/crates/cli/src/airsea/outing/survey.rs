//! A berth can sponsor a second engineer only as the first one arrives.
//! A pair shares one landing. An empty seat alone never delays departure.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct OilLift {
    pub(crate) goal: Cell,
    pub(crate) adjacent: Option<Cell>,
}

impl OilLift {
    pub(crate) fn single(goal: Cell) -> Self {
        Self {
            goal,
            adjacent: None,
        }
    }
}

/// Return local ownership only for sites still competitive from home.
/// The pilot and the recruiter must agree on a distant survey's prospects.
pub(crate) fn oil_race(t: &Turn, site: Cell) -> Option<bool> {
    let home = t.w.home;
    let distance = home.d(site).isqrt();
    let controlled = t
        .intel
        .directive
        .operation
        .ownership(site)
        .is_some_and(|(ours, _)| ours);
    let nearest = t
        .map
        .atlas
        .starts
        .iter()
        .copied()
        .filter(|s| s.d(home) > 144)
        .map(|s| s.d(site).isqrt())
        .min();
    if !controlled && distance > 25 && nearest.is_some_and(|them| them + 6 < distance) {
        return None;
    }
    Some(controlled)
}

fn neighbor(t: &Turn, goal: Cell, sites: &[Cell]) -> Option<Cell> {
    if !t.policy.megawealth()
        || !t.policy.knobs.on("first-ferry")
        || !t.map.atlas.wells.is_empty()
        || t.intel.directive.local_pressure > 0
        || !crate::economy::harbour::early(t)
    {
        return None;
    }
    // Even an unload on the opposite side of the first derrick should
    // still be within walking distance of the other.
    sites
        .iter()
        .copied()
        .filter(|&p| p != goal && !afar(goal, p, GROUP - DOOR))
        .min_by_key(|&p| (p.d(goal), p))
}

fn fits(t: &Turn, ship: Object, first: &crate::rules::Stats, other: &crate::rules::Stats) -> bool {
    let hull = t.book.profile(ship);
    let capacity = crate::world::num(ship.raw, "capacity")
        .unwrap_or(hull.seats)
        .min(hull.seats);
    hull.may_board(first)
        && hull.may_board(other)
        && first.size.saturating_add(other.size) <= capacity
}

pub(super) fn extra_job(
    t: &Turn,
    tasks: &Activity,
    out: &Plan,
    ship: Object,
    goal: Cell,
    sites: &[Cell],
) -> Option<Cell> {
    let site = neighbor(t, goal, sites)?;
    let rider = t.ids.units.iter().find_map(|(&id, &u)| {
        (t.book.has_role(u.code, Role::Engineer)
            && !busy(id, u, tasks, out)
            && u.can("march")
            && t.map.land_reachable(u.pos)
            && !afar(u.pos, ship.pos, GROUP))
        .then(|| t.book.profile(u))
    })?;
    t.w.offers
        .iter()
        .any(|a| {
            let code = text(a, "type");
            if a["kind"] != "produce"
                || a["category"] != "infantry"
                || !t.book.has_role(code, Role::Engineer)
            {
                return false;
            }
            let e = t.book.get(code, "infantry", 0, None);
            e.engineer
                && e.speed > 0
                && e.price > 0
                && t.w.cash.is_some_and(|n| n >= e.price)
                && fits(t, ship, &rider, &e)
        })
        .then_some(site)
}

/// The spending decision is upstream. Wait only for a real recruit on a
/// running line or one already walking up, never a proposal from this tick.
pub(super) fn crew(
    t: &Turn,
    ship: Object,
    trip: &[Cell],
    waiting: &[(Actor, Object)],
    aboard: usize,
) -> usize {
    if neighbor(t, trip[0], trip).is_none() {
        return 1;
    }
    let mut nearby = waiting
        .iter()
        .filter(|(_, u)| !afar(u.pos, ship.pos, GROUP));
    let first = nearby.next().map(|&(_, u)| t.book.profile(u));
    if aboard == 0 {
        return if let (Some(a), Some(&(_, b))) = (first, nearby.next())
            && fits(t, ship, &a, &t.book.profile(b))
        {
            2
        } else {
            1
        };
    }
    if aboard >= 2 {
        return 2;
    }
    let extra = first.or_else(|| {
        crate::world::list(t.w.view, "production")
            .iter()
            .find_map(|q| {
                let code = text(q, "type");
                (q["category"] == "infantry"
                    && q["state"] == "building"
                    && t.book.has_role(code, Role::Engineer))
                .then(|| t.book.get(code, "infantry", 0, None))
            })
    });
    1 + usize::from(extra.is_some_and(|e| fits(t, ship, &e, &e)))
}

pub(super) struct Lead {
    boat: Actor,
    rider: Actor,
    alias: String,
}

impl Outing {
    /// Match a 0 -> 1 manifest transition to the actual board receipt
    /// before the ordinary receipt cleanup drops the missing rider.
    pub(super) fn follow_lead(&mut self, t: &Turn, id: Actor, boat: Object) {
        let alias = boat.raw["passengers"][0].as_str();
        if boat.occupants() != Some(1) || alias.is_none() || !t.ids.previous.contains_key(&id) {
            self.lead = None;
            return;
        }
        if self.aboard == 0 {
            self.lead = self.boarding.iter_mut().find_map(|(&rider, r)| {
                if r.boat != id || r.first.as_deref() != alias || t.ids.get(rider).is_some() {
                    return None;
                }
                Some(Lead {
                    boat: id,
                    rider,
                    alias: r.first.take()?,
                })
            });
        } else if self.lead.as_ref().is_some_and(|p| {
            p.boat != id || Some(p.alias.as_str()) != alias || t.ids.get(p.rider).is_some()
        }) {
            self.lead = None;
        }
    }

    /// Two receipted attempts from the same dry cell have not changed
    /// the manifest. Give the second engineer a different ramp once.
    pub(super) fn change_side(
        &self,
        t: &Turn,
        tasks: &Activity,
        boat: Object,
        rid: Actor,
        rider: Object,
        ground: &Ground,
    ) -> Option<Cell> {
        let lead = self.lead.as_ref()?;
        let r = self.boarding.get(&rid)?;
        let now = t.w.frame;
        let target = text(rider.raw, "target");
        if r.boat != lead.boat
            || self.surveyor != Some(lead.boat)
            || rid == lead.rider
            || !t.ids.previous.contains_key(&rid)
            || r.from != Some(rider.pos)
            || r.shore.is_some()
            || r.since < self.since
            || r.at <= r.since
            || now.saturating_sub(r.since) < HAIL
            || !(64..=STEP).contains(&now.saturating_sub(r.at))
            || now.saturating_sub(self.since) >= PATIENCE - STEP
            || !t.policy.knobs.on("fresh-berth")
            || !berth_open(t, tasks, boat)
            || boat.raw["moving"] == true
            || rider.raw["moving"] == true
            || !matches!(text(rider.raw, "mission"), "" | "Guard" | "Area_Guard")
            || !target.is_empty() && target != boat.id
            || !t
                .w
                .actions(rider)
                .any(|a| a["kind"] == "board" && a["target"] == boat.id)
            || t.w.units.iter().any(|u| {
                u.id != rider.id
                    && text(u.raw, "mission") == "Enter"
                    && (text(u.raw, "target") == boat.id || u.pos.d(boat.pos) <= 8 * 8)
            })
            || !clear(t, rider.pos)
            || t.intel
                .targets
                .iter()
                .any(|e| e.enemy && e.danger > 0 && e.center().d(rider.pos) <= (GUNS + 1).pow(2))
        {
            return None;
        }
        ground.pickup(t, rider.pos, boat.pos, &self.deaf, true)
    }

    pub(super) fn pickup(
        &self,
        t: &Turn,
        boat: Object,
        rid: Actor,
        rider: Object,
        ground: &Ground,
    ) -> Option<Cell> {
        let r = self.boarding.get(&rid)?;
        let target = text(rider.raw, "target");
        if self.surveyor != Some(r.boat)
            || r.boat != t.ids.id(boat)
            || r.from != Some(rider.pos)
            || r.shore.is_some()
            || t.w.frame.saturating_sub(r.since) < HAIL
            || !t.policy.knobs.on("fresh-berth")
            || !boat.can("march")
            || boat.raw["moving"] == true
            || rider.raw["moving"] == true
            || !target.is_empty() && target != boat.id
            || afar(rider.pos, boat.pos, HAND)
            || !ferry::free_except(t, boat, Some(rider.id))
        {
            return None;
        }
        ground.pickup(t, rider.pos, boat.pos, &self.deaf, false)
    }

    /// Observed cargo growth must be covered by distinct dispatches to
    /// this ship. A stray passenger cannot turn a troop ferry into a pilot.
    pub(super) fn confirmed(&self, t: &Turn, id: Actor, boat: Object) -> bool {
        let Some(n @ 1..=2) = boat.occupants() else {
            return false;
        };
        let receipts = self
            .boarding
            .iter()
            .filter(|&(&rid, r)| {
                r.boat == id
                    && r.at <= t.w.frame
                    && t.w.frame - r.at < 256
                    && t.ids.get(rid).is_none()
            })
            .count();
        (n as usize) >= self.aboard && (n as usize) - self.aboard <= receipts
    }
}
