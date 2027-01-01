//! Coordinate the next expansion with the sector commander without taking
//! units away from a defense, an active offensive or a different convoy.
use super::*;
use buro_strategy::expansion::{self, Action, Estimate, Evidence};

#[derive(Default)]
pub(super) struct Convoy {
    screen: Option<Screen>,
    pub assessment: Estimate,
    pub committed: i32,
    pub source: Option<Cell>,
    pub support: i32,
    pub capital: i32,
    pub escort: Option<(Cell, u32)>,
    pub route: Option<(Cell, Cell, String)>,
    pub progress: Option<(Actor, Cell, Cell, u32)>,
}
/// Only a live vehicle can ask for additional guards. Price the unprotected
/// part of the route in the commander's local reference units. This number
/// reserves capacity, it does not certify the presence of any guard.
#[derive(Clone, Copy)]
struct Screen {
    actor: Actor,
    site: Cell,
    checked: u32,
    value: i32,
}

impl Investment {
    pub(crate) fn convoy_strength(&self, t: &Turn, center: Cell, reference: i32) -> usize {
        let Some(q) = self.convoy.screen else {
            return 0;
        };
        if reference <= 0
            || !enabled(t)
            || !t.policy.knobs.on("convoy-strength")
            || self.escort_goal(t.w.frame) != Some(q.site)
            || t.w.frame < q.checked
            || t.w.frame - q.checked > 32
            || t.w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0
            || self
                .transfer
                .as_ref()
                .is_some_and(|j| j.actor != Some(q.actor) || t.w.frame >= j.until)
        {
            return 0;
        }
        let Some(u) = t.ids.get(q.actor) else {
            return 0;
        };
        if u.pos != center || u.hp == Some(0) || t.book.yard_for(u.code).is_none() {
            return 0;
        }
        (q.value.max(0) as usize)
            .div_ceil(reference as usize)
            .min(3)
    }
}

pub fn enabled(t: &Turn) -> bool {
    t.policy.knobs.on("expansion") && t.policy.knobs.on("convoy")
}
impl Convoy {
    pub(super) fn reset(&mut self) {
        self.assessment = Estimate::default();
        self.source = None;
        self.support = 0;
        self.committed = 0;
        self.capital = 0;
    }

    // Bounded lease. A dead or unsuitable site cannot continuously consume
    // the next field army merely because it was once our richest patch.
    pub(super) fn ask(&mut self, now: u32, p: Cell, duration: u32) {
        if self.escort.is_none_or(|(q, until)| q != p || now >= until) {
            self.escort = Some((p, now.saturating_add(duration)));
        }
    }
    pub(super) fn guard(
        &mut self,
        t: &Turn,
        src: Cell,
        goal: Cell,
        vehicle: &str,
        travel: i32,
        net: i64,
    ) -> Action {
        let d = &t.intel.directive.operation;
        let w = t.w;
        let mut mobile = 0i32;
        let mut local = 0i32;
        let mut near = 0i32;
        for &u in w.units.iter().filter(|o| TANK.contains(&o.code)).take(192) {
            let s = t.book.profile(u);
            if u.hp.is_some_and(|h| h < 40)
                || s.speed <= 0
                || t.policy.knobs.on("factory-exit") && t.ids.unloading.contains(u.id)
            {
                continue;
            }
            let amount = i64::from(if s.cost_known { s.price } else { 750 })
                * i64::from(u.hp.unwrap_or(100))
                / 100;
            let v = amount.clamp(0, 2500) as i32;
            mobile += v;
            if u.pos.d(goal) <= 121 {
                local += v;
            } else if u.pos.d(src) <= 196 {
                near += v;
            }
        }
        let (owned, risk) = d.ownership(goal).unwrap_or((false, 0));
        let known = t.map.visible(goal) || t.map.age(goal, w.frame).is_some_and(|age| age <= 512);
        let hostile = danger(t, goal);
        let response = hostile.max(risk.clamp(0, 12000));
        let reference = d.unit_price().max(700);
        // The actual local group is dominant. A campaign promise by itself
        // will not make distant armor materialize beside an unguarded MCV.
        let reserved = if d.required > 0 {
            (d.allocation.now.home
                + if d.allocation.now.assault || d.advancing {
                    d.allocation.now.primary
                } else {
                    0
                })
            .min(128) as i32
        } else {
            0
        };
        let spare = (mobile - reserved * reference).max(0);
        let nearby = if d.escort.is_some_and(|c| c.d(src) <= 121) && d.committed > 0 {
            if t.policy.knobs.on("convoy-strength") {
                near.min(d.escort_value)
            } else {
                near.min(d.nearby.min(128) as i32 * reference)
            }
        } else {
            near
        };
        self.committed = spare;
        self.support = local + nearby;
        self.source = Some(src);
        self.assessment = expansion::assess(Evidence {
            surplus: net,
            travel,
            price: price(t.book.get(vehicle, "vehicle", 0, None)),
            response,
            existing: local,
            accompanying: nearby,
            excess: spare,
            owned,
            confirmed: known,
            exposed: !owned && (risk > 0 || d.losses > 0),
            corridor: !t.intel.knowledge.avoid(src, goal),
            urgent: t.intel.directive.trade.active(),
            reserve: w.count_codes(t.book.codes_of_kind(Kind::ConYard)) > 0,
            danger: hostile > 0
                || t.intel
                    .targets
                    .iter()
                    .any(|e| e.enemy && e.stats.engineer && e.center().d(goal) <= 100),
        });
        // The campaign allocates just before expansion runs, so carry the
        // shortfall to the next observation. A remote producer, an unfunded
        // plan and an unsafe corridor cannot reserve another tank here.
        self.screen = if t.policy.knobs.on("convoy-strength")
            && matches!(self.assessment.action, Action::Assemble | Action::Move)
            && self.assessment.safety > local
            && let Some((site, until)) = self.escort
            && w.frame < until
            && w.count(&[vehicle]) == 1
            && let Some(&u) = w.units.iter().find(|o| o.pos == src && o.code == vehicle)
            && t.book.yard_for(u.code).is_some()
        {
            Some(Screen {
                actor: t.ids.id(u),
                site,
                checked: w.frame,
                value: self.assessment.safety - local,
            })
        } else {
            None
        };
        self.assessment.action
    }
    // Progress, rather than a fixed trip timeout alone, keeps long routes
    // alive. A stopped or oscillating vehicle never refreshes its lease.
    pub fn update(&mut self, now: u32, id: Actor, at: Cell, dest: Cell, until: &mut u32) {
        if let Some(q) = self
            .screen
            .as_mut()
            .filter(|s| s.actor == id && now >= s.checked && now - s.checked <= 32)
        {
            q.checked = now;
        }
        let stamp = self.progress.get_or_insert((id, dest, at, now));
        if stamp.0 != id || stamp.1 != dest {
            *stamp = (id, dest, at, now);
        }
        if cells(at, dest) + 2 <= cells(stamp.2, dest) {
            *stamp = (id, dest, at, now);
            *until = (*until).max(now.saturating_add(896));
        }
    }
}

pub(super) fn score(t: &Turn, q: Cell, net: i64, fresh: bool, spare: bool) -> i64 {
    let op = &t.intel.directive.operation;
    let (held, risk) = op.ownership(q).unwrap_or((false, 0));
    let distance =
        t.w.bases
            .iter()
            .filter(|b| {
                matches!(
                    t.book.kind(b.code),
                    Kind::ConYard | Kind::Refinery | Kind::Factory
                )
            })
            .map(|b| cells(q, b.pos))
            .min()
            .unwrap_or_else(|| cells(q, t.w.home));
    let priority = op.sector.is_some_and(|p| p.d(q) <= 81) || held;
    expansion::value(net, distance, risk.max(0), priority, fresh, spare)
}

// A live, idle, deployable spare can come from a crate or an allied/captured
// yard. Preserve the main construction yard whenever another one is eligible.
pub(super) fn source<'a>(
    t: &Turn<'_, 'a>,
    to: Cell,
) -> Option<(Object<'a>, &'static str, &'static str)> {
    let w = t.w;
    if !enabled(t) || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0 {
        return None;
    }
    let driver = w.units.iter().filter(|u| u.can("march"));
    let structures = w.bases.iter().filter(|b| {
        w.count_codes(t.book.codes_of_kind(Kind::ConYard)) > 1
            && t.policy.redeploy == Some(true)
            && w.actions(**b).any(|q| q["kind"] == "undeploy")
    });
    driver
        .chain(structures)
        .filter_map(|&b| {
            let &(yard, _, _, vehicle) = REBUILD
                .iter()
                .find(|&&(y, _, _, v)| b.code == v || b.code == y)?;
            if t.book.yard_for(vehicle) != Some(yard)
                || t.book.get(vehicle, "vehicle", 0, None).speed <= 0
                || b.hp.is_some_and(|h| h < 65)
                || danger(t, b.pos) > 0
            {
                return None;
            }
            let pack = b.code == yard;
            if pack
                && b.pos == w.home
                && w.bases.iter().any(|x| {
                    x.pos != b.pos
                        && t.book.kind(x.code) == Kind::ConYard
                        && x.hp.is_none_or(|hp| hp >= 65)
                        && x.pos.d(b.pos) > 100
                })
            {
                return None;
            }
            Some((b, yard, vehicle))
        })
        .min_by_key(|(u, _, v)| (u.code != *v, u.pos == w.home, u.pos.d(to), u.pos))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_long_route_requires_progress_not_clock_or_detour() {
        let mut c = Convoy::default();
        let id = Actor(4);
        let mut until = 1100;
        let q = Cell(40, 0);
        c.update(0, id, Cell(0, 0), q, &mut until);
        c.update(800, id, Cell(0, 7), q, &mut until);
        assert_eq!(until, 1100);
        c.update(992, id, Cell(7, 7), q, &mut until);
        assert_eq!(until, 1888);
        c.update(1280, id, Cell(6, 7), q, &mut until);
        assert_eq!(until, 1888);
    }
}
