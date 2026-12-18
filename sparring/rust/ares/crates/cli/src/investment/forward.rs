//! A diversion is a new economic/defensive decision, not permission to
//! sacrifice the last construction yard. Confirmation uses a submitted
//! deploy and a later matching owned building, never an inferred alias.
use super::*;
use crate::{
    construction::{origin, shape},
    navigation::Navigation,
    production::Production,
};

#[derive(Default)]
pub(super) struct Front {
    planned: Option<Cell>,
    crush: bool,
    expected: Option<(Cell, String, u32, bool)>,
    confirmed: Option<(Cell, String, u32, bool)>,
}

impl Investment {
    pub fn bridgehead(&self) -> Option<Cell> {
        self.front
            .confirmed
            .as_ref()
            .map(|s| s.0)
            .or(self.front.planned)
    }
    pub fn bridgehead_ready(&self) -> bool {
        self.front.confirmed.is_some()
    }
    pub fn bridgehead_crush(&self) -> bool {
        self.front
            .confirmed
            .as_ref()
            .map_or(self.front.crush, |s| s.3)
    }
    pub(super) fn record_front(&mut self, t: &Turn, orders: &[String]) {
        if t.w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0
            || !t.policy.knobs.on("expansion")
        {
            return;
        }
        // Construction may finish the job after route expiry or a safe
        // withdrawal. Recover a real forward deployment by its anchor.
        for &u in &t.w.units {
            let Some(yard) = t.book.yard_for(u.code) else {
                continue;
            };
            if !t
                .w
                .actions(u)
                .any(|a| a["kind"] == "deploy" && orders.iter().any(|s| a["id"] == *s))
            {
                continue;
            }
            let at = origin(u.pos, shape(t, yard));
            if t.w
                .bases
                .iter()
                .any(|b| t.book.kind(b.code) == Kind::ConYard && b.pos.d(at) <= 100)
            {
                continue;
            }
            let planned = self
                .transfer
                .as_ref()
                .is_some_and(|j| j.actor == Some(t.ids.id(u)));
            if planned
                || self
                    .reserve
                    .live
                    .iter()
                    .any(|f| f.cells >= 12 && f.pos.d(at) <= 196)
            {
                self.front.expected =
                    Some((at, yard.into(), t.w.frame, planned && self.front.crush));
                break;
            }
        }
    }
    pub(super) fn protect<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        prod: &Production,
        nav: &mut Navigation,
    ) {
        let w = t.w;
        if !t.policy.knobs.on("expansion") || !t.policy.knobs.on("economy") {
            self.front = Front::default();
            return;
        }
        self.front.refresh(w, tasks);
        if w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0 {
            self.front = Front::default();
            return;
        }
        self.respond(t, tasks, out, prod, nav);
        if let Some(j) = &self.transfer
            && w.frame < j.until
            && let Some(code) = t.book.yard_for(&j.vehicle)
        {
            let p = origin(j.goal, shape(t, code));
            if w.bases
                .iter()
                .filter(|b| t.book.kind(b.code) == Kind::ConYard)
                .all(|b| p.d(b.pos) > 100)
            {
                self.front.planned = Some(p);
            }
        }
    }
}
impl Front {
    fn refresh(&mut self, w: &World, tasks: &mut Activity) {
        self.planned = None;
        self.crush = false;
        let present = |p: Cell, code: &str| w.bases.iter().any(|b| b.pos == p && b.code == code);
        if let Some((p, code, at, crush)) = &self.expected {
            if w.frame.saturating_sub(*at) > 128 {
                self.expected = None;
            } else if present(*p, code) {
                self.confirmed = Some((*p, code.clone(), w.frame.saturating_add(2400), *crush));
                self.expected = None;
                tasks.events.push("bridgehead_observed");
            }
        }
        if self
            .confirmed
            .as_ref()
            .is_some_and(|(p, code, until, _)| w.frame >= *until || !present(*p, code))
        {
            self.confirmed = None;
        }
    }
}
impl Investment {
    fn respond<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        prod: &Production,
        nav: &mut Navigation,
    ) {
        let w = t.w;
        if self
            .transfer
            .as_ref()
            .is_some_and(|j| j.returning || crate::campaign::rushing(t))
        {
            return;
        }
        let u = if let Some(j) = &self.transfer {
            if j.until <= w.frame {
                return;
            }
            j.actor.and_then(|id| t.ids.get(id)).or_else(|| {
                (!j.mobile)
                    .then(|| {
                        w.units
                            .iter()
                            .copied()
                            .find(|u| u.code == j.vehicle && u.pos.d(j.yard) <= 16)
                    })
                    .flatten()
            })
        } else {
            w.units.iter().copied().find(|&u| {
                t.book.yard_for(u.code).is_some()
                    && u.pos.d(w.home) > 100
                    && !tasks.occupied.contains(&t.ids.id(u))
            })
        };
        let Some(u) = u else { return };
        let Some(yard) = t.book.yard_for(u.code) else {
            return;
        };
        let current = u.pos;
        let goal = self.transfer.as_ref().map_or(current, |j| j.goal);
        let local = threat(t, current);
        let route = threat(t, goal) || t.intel.knowledge.avoid(current, goal);
        if !local && !route {
            // Deploy at the first usable unserved field along a long
            // journey. Do not continue across a valuable deposit only
            // because the original static target happened to be gems.
            if goal.d(current) > 100
                && current.d(w.home) > 225
                && w.actions(u).any(|a| a["kind"] == "deploy")
                && let Some(&f) = self
                    .reserve
                    .live
                    .iter()
                    .filter(|f| {
                        f.cells >= 28
                            && f.pos.d(current) <= 100
                            && self.remaining(f.pos).is_some_and(|(_, n, last)| {
                                n >= 8 && w.frame.saturating_sub(last) <= 384
                            })
                            && safe_field(t, f.pos)
                            && !w.bases.iter().any(|&b| {
                                t.book.kind(b.code) == Kind::Refinery && dock(b).d(f.pos) < 196
                            })
                    })
                    .min_by_key(|f| f.pos.d(current))
                && super::expansion::connected(t, nav, u, current, f.pos)
            {
                self.reserve.planned = Some(f.pos);
                self.next_field = Some(f.pos);
                self.stretch = Some(f.pos);
                self.divert(t, u, current, 512);
                tasks.events.push("bridgehead_early");
            }
            return;
        }
        if let Some((_, _, _, crush)) = self
            .front
            .expected
            .as_ref()
            .filter(|(p, c, _, _)| *p == origin(current, shape(t, yard)) && c == yard)
        {
            // No conflicting movement while the engine is turning to deploy.
            self.front.crush = *crush;
            return;
        }
        let m = t.book.profile(u);
        let base = t.book.get(yard, "building", 0, None);
        let can = w.actions(u).any(|a| a["kind"] == "deploy");
        let time = t.book.builds + 48;
        let hp = m.hp(u);
        let pre = loss(t, current, m, 48);
        let hold = |frames: i32| {
            let left = hp.saturating_sub(pre);
            let health = i64::from(left) * i64::from(base.full) / i64::from(m.full.max(1));
            pre < hp && health > i64::from(loss(t, current, base, time + frames)) * 5 / 4
        };
        if local && can && current.d(w.home) > 100 && hold(16) {
            let cash = prod.forecast(t, 384).free.min(w.cash.unwrap_or_default());
            let crush = infantry_only(t, current) && refinery(t, yard, cash).is_some_and(hold);
            let support = w
                .units
                .iter()
                .filter(|a| TANK.contains(&a.code) && a.pos.d(current) <= 100)
                .count();
            let stocked = stocked(t, current, cash, support);
            if crush
                || stocked.is_some_and(hold)
                || support >= 2 && hold(192) && w.surplus.is_some_and(|p| p >= 0)
            {
                tasks.events.push(if crush {
                    "bridgehead_harvester"
                } else {
                    "bridgehead_hold"
                });
                self.front.crush = crush;
                self.divert(t, u, current, 512);
                return;
            }
        }
        // If we can still pass the original route, don't start a new
        // journey merely because an enemy is near the point of departure.
        if !route
            && goal != current
            && hp > loss(t, current, m, 96)
            && can_leave(t, u, goal)
            && nav
                .travel(t, u, goal, m.speed)
                .is_some_and(|(_, certain)| certain)
        {
            return;
        }
        if hp > pre && u.can("march") && w.view["exploredTerrain"].is_array() {
            let mut other = self
                .reserve
                .live
                .iter()
                .filter(|f| {
                    f.cells >= 10
                        && Some(f.pos) != self.reserve.planned
                        && f.pos.d(current) <= 40 * 40
                        && safe_field(t, f.pos)
                        && !threat(t, f.pos)
                        && !t.intel.knowledge.avoid(current, f.pos)
                })
                .collect::<Vec<_>>();
            other.sort_by_key(|f| {
                (
                    cells(current, f.pos) * 5 - f.gems.min(40) - f.cells.min(80) / 4,
                    f.pos,
                )
            });
            for f in other.into_iter().take(2) {
                let Some(g) = t.map.landing(w, f.pos, landing_shape(t, yard), current) else {
                    continue;
                };
                if threat(t, g)
                    || !can_leave(t, u, g)
                    || g.d(w.home) <= 100
                    || t.intel.knowledge.avoid(current, g)
                {
                    continue;
                }
                let Some((duration, true)) = nav.travel(t, u, g, m.speed) else {
                    continue;
                };
                if duration > 1600
                    || !super::expansion::connected(t, nav, u, g, f.pos)
                    || interceptor(t, g, m).is_some_and(|(_, eta)| eta <= duration + time)
                {
                    continue;
                }
                self.reserve.planned = Some(f.pos);
                self.next_field = Some(f.pos);
                self.stretch = Some(f.pos);
                self.divert(t, u, g, (duration as u32) * 2 + 640);
                tasks.events.push("bridgehead_divert");
                return;
            }
        }
        // If there is no acceptable forward option, do not let ordinary
        // construction spend the same turn dropping an undefendable yard.
        self.transfer = None;
        self.cooldown = w.frame.saturating_add(384);
        self.reserve.planned = None;
        tasks.events.push("bridgehead_withdraw");
        if local && u.can("march") && w.view["exploredTerrain"].is_array() {
            tasks.occupied.insert(t.ids.id(u));
            if let Some(home) = w
                .bases
                .iter()
                .filter(|a| t.book.kind(a.code) == Kind::ConYard)
                .min_by_key(|a| a.pos.d(current))
            {
                out.push((249, Intent::Route(u, home.pos, false)));
            }
        }
    }

    fn divert(&mut self, t: &Turn, u: Object, goal: Cell, limit: u32) {
        self.transfer = Some(Journey {
            actor: Some(t.ids.id(u)),
            vehicle: u.code.into(),
            yard: u.pos,
            goal,
            until: t.w.frame.saturating_add(limit),
            mobile: true,
            issued: None,
            coast: false,
            returning: false,
        });
    }
}

fn threat(t: &Turn, p: Cell) -> bool {
    t.intel.targets.iter().any(|o| {
        o.enemy
            && ((o.stats.engineer && p.d(o.center()) <= 100)
                || (o.danger > 0
                    && p.d(o.center())
                        <= (o.stats.primary.range.max(o.stats.secondary.range) / 256 + 4)
                            .max(10)
                            .pow(2)))
    })
}

/// The earliest nearby unit able to hurt an MCV. Observing an enemy
/// across the map does not establish intent to leave its base. Count an
/// approach of up to 20 cells beyond reach, plus any weapon already in range.
pub(super) fn interceptor(t: &Turn, p: Cell, m: Stats) -> Option<(String, i32)> {
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy)
        .filter_map(|e| {
            let s = e.stats;
            let hit = s.hit(&m);
            let special = s.can_parasite(&m) || s.can_control(&m);
            if hit.damage <= 0 && !special && !s.engineer {
                return None;
            }
            let reach = if s.engineer {
                384
            } else if special {
                s.primary.range
            } else {
                hit.range
            };
            let gap = (point(p).distance(point(e.center())) - reach).max(0);
            if gap > 20 * 256 || gap > 0 && s.speed <= 0 {
                return None;
            }
            Some((gap / s.speed.max(1), e.object.code))
        })
        .min()
        .map(|(at, code)| (code.to_owned(), at))
}

/// A missing art layer defaults to 1x1. Reserve a conservative footprint
/// for travel planning only. Actual placement still needs the host offer.
pub(super) fn landing_shape(t: &Turn, yard: &str) -> (i32, i32) {
    match shape(t, yard) {
        (1, 1) if t.book.kind(yard) == Kind::ConYard => (4, 4),
        other => other,
    }
}
fn can_leave(t: &Turn, u: Object, goal: Cell) -> bool {
    u.can("march")
        && t.w.view["exploredTerrain"].is_array()
        && t.map.walk(goal)
        && !t.intel.knowledge.avoid(u.pos, goal)
}

// Upper pressure scenario: every visible attacker turns immediately, has
// a ready first shot, takes a straight approach and never misses. Hidden
// reinforcements, disabled units and projectile delays are unknown.
fn loss(t: &Turn, p: Cell, d: Stats, frames: i32) -> i32 {
    let mut amount = 0i32;
    for e in t.intel.targets.iter().filter(|e| e.enemy) {
        let dist = point(e.center()).distance(point(p));
        if e.stats.engineer && d.building && dist <= (e.stats.speed.max(0) * frames + 512) {
            return i32::MAX;
        }
        let hit = e.stats.hit(&d);
        let gap = (dist - hit.range - if d.building { 512 } else { 0 }).max(0);
        if hit.damage <= 0 || gap > 0 && e.stats.speed <= 0 {
            continue;
        }
        let arrive = gap / e.stats.speed.max(1);
        if arrive > frames {
            continue;
        }
        let rounds = if hit.suicide {
            1
        } else {
            1 + (frames - arrive) / hit.reload.max(1)
        };
        amount = amount.saturating_add(
            hit.damage
                .saturating_mul(i32::from(hit.burst.max(1)))
                .saturating_mul(rounds),
        );
    }
    amount
}

fn infantry_only(t: &Turn, p: Cell) -> bool {
    let mut count = 0;
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && p.d(e.center()) <= 144)
    {
        if e.stats.building && e.danger == 0 {
            continue;
        }
        count += 1;
        if count > 3
            || e.object.category != "infantry"
            || !e.stats.crushable
            || !e.stats.deployed_crushable
            || e.stats.engineer
            || e.stats.explodes
            || e.stats.air
            || !t.map.can_cross(p, e.center())
        {
            return false;
        }
    }
    count > 0
}
fn ready(t: &Turn, code: &str) -> bool {
    list(t.w.view, "production")
        .iter()
        .any(|q| q["type"] == code && q["state"] == "ready")
        || t.w
            .offers
            .iter()
            .any(|a| a["kind"] == "place" && a["type"] == code)
}
fn refinery(t: &Turn, yard: &str, cash: i32) -> Option<i32> {
    let code = crate::knowledge::yard_links(yard)
        .filter(|links| links.faction != crate::knowledge::Faction::Yuri)
        .map(|links| links.refinery)?;
    let gift = t.book.free_unit(code)?;
    let s = t.book.get(code, "building", 0, None);
    if !t.book.has_role(gift, Role::Miner)
        || t.book.mine_crew(gift).is_some()
        || !t.book.get(gift, "vehicle", 0, None).crusher()
        || t.w.surplus?.saturating_add(s.power) < 0
    {
        return None;
    }
    let delay = if ready(t, code) {
        0
    } else if let Some(q) = list(t.w.view, "production")
        .iter()
        .find(|q| q["type"] == code && q["state"] == "building")
    {
        // The public percentage is quantized. Allow an extra production
        // step and use cash on hand, not cash net of this very commitment.
        let remaining = (101 - num(q, "progress")?.clamp(0, 100)).min(100);
        let due = i64::from(s.price) * i64::from(remaining);
        if !s.cost_known || i64::from(t.w.cash?) * 100 < due {
            return None;
        }
        t.book
            .duration(s, t.w.count_codes(t.book.codes_of_kind(Kind::ConYard)))?
            * remaining
            / 100
            + 54
    } else {
        if !s.cost_known
            || cash < s.price
            || !t
                .w
                .offers
                .iter()
                .any(|a| a["type"] == code && a["kind"] == "produce")
            || list(t.w.view, "production")
                .iter()
                .any(|q| q["category"] == "building")
        {
            return None;
        }
        t.book
            .duration(s, t.w.count_codes(t.book.codes_of_kind(Kind::ConYard)))?
    };
    // Two decision windows for actual placement and gift contact.
    Some(delay + t.book.builds + 32)
}
// A ready production building is useful only with resources to produce
// units and escorts to bridge the delivery gap.
fn stocked(t: &Turn, p: Cell, cash: i32, support: usize) -> Option<i32> {
    let mut result = None;
    let spare = t.w.surplus?;
    for code in list(t.w.view, "production")
        .iter()
        .filter(|q| q["state"] == "ready")
        .map(|q| text(q, "type"))
        .chain(
            t.w.offers
                .iter()
                .filter(|a| a["kind"] == "place")
                .map(|a| text(a, "type")),
        )
        .take(32)
    {
        let s = t.book.get(code, "building", 0, None);
        if spare.saturating_add(s.power) < 0 {
            continue;
        }
        let delay = if t
            .intel
            .targets
            .iter()
            .any(|e| e.enemy && p.d(e.center()) <= 144 && s.hit(&e.stats).damage > 0)
        {
            t.book.builds + 48
        } else if support > 0
            && matches!(t.book.kind(code), Kind::Factory | Kind::Barracks)
            && cash >= 1000
        {
            t.book.builds + 384
        } else {
            continue;
        };
        result = Some(result.map_or(delay, |n: i32| n.min(delay)));
    }
    result
}
