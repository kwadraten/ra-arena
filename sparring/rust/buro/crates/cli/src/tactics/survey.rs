//! Uncommitted engineers are not disposable scouts. An unexplored
//! landmark offers a survey, never a capture token or proof of ownership.
use super::*;
use crate::execute::{Dispatch, Issued};
use crate::rules::Stats;

#[derive(Default)]
pub(super) struct Surveys {
    pending: BTreeMap<Actor, Trip>,
    rest: BTreeMap<Cell, u32>,
}

struct Trip {
    site: Cell,
    pos: Cell,
    last_step: u32,
    started: u32,
    sent: Option<(Cell, u32)>,
    offered: bool,
}

fn landmark(t: &Turn, from: Cell, code: &str, p: Cell) -> Option<(i32, Cell)> {
    let w = t.w;
    // Some launches provide a static atlas without a local rule set.
    // An existing engineer can still reveal a nearby site. A partial rule
    // set which removed the interaction must not take this fallback.
    let scout = t.book.registered.is_empty() && from.d(p) <= 18 * 18;
    if !TECH.contains(&code)
        || !scout && !t.book.known(code)
        || !scout
            && t.book.kind(code) == Kind::Oil
            && t.policy.knobs.on("oil-race")
            && t.policy.knobs.on("economy")
        || !t.map.in_playfield(p)
        || t.map.visible(p)
        || t.map.age(p, w.frame).is_some()
        || w.bases.iter().any(|b| b.pos == p)
        || w.targets
            .values()
            .any(|o| o.pos == p && o.category == "building")
        || t.intel
            .knowledge
            .contacts
            .iter()
            .any(|c| c.fixed && c.cell == p)
    {
        return None;
    }
    let s = t.book.get(code, "building", 0, None);
    if !scout && !s.capturable {
        return None;
    }
    let dist = from.d(p).isqrt();
    let held = t
        .intel
        .directive
        .operation
        .ownership(p)
        .is_some_and(|(ours, _)| ours);
    let near_enemy = t
        .map
        .atlas
        .starts
        .iter()
        .any(|&q| q.d(w.home) > 144 && q.d(p).isqrt() + 6 < w.home.d(p).isqrt());
    if dist > 48
        || !held && dist > 18 && (near_enemy || w.home.d(p) > 48 * 48)
        || t.intel
            .targets
            .iter()
            .any(|e| e.enemy && e.danger > 0 && e.center().d(p) <= 144)
    {
        return None;
    }
    let bonus = crate::knowledge::survey_bonus(t.book.kind(code), code)
        .filter(|row| !row.requires_power || w.surplus.is_some_and(|pw| pw < 40) && s.power > 0)
        .map_or(0, |row| row.bonus);
    let door = oil::approach(t, from, p, s)?;
    Some((dist - bonus, door))
}

pub(super) fn on_home(t: &Turn, p: Cell) -> bool {
    [
        p,
        Cell(p.0 + 1, p.1),
        Cell(p.0 - 1, p.1),
        Cell(p.0, p.1 + 1),
        Cell(p.0, p.1 - 1),
    ]
    .into_iter()
    .any(|c| t.map.land_reachable(c))
}

/// Barracks may be useful before a route is open. An island engineer
/// needs one now, and the oil office already counts its own jobs.
pub(crate) fn can_hire(t: &Turn, code: &str, p: Cell) -> bool {
    !oil::island(t)
        || t.policy.megawealth()
        || (t.book.kind(code) != Kind::Oil || !oil::active(t))
            && on_home(t, p)
            && t.book.get(code, "building", 0, None).capturable
}

pub(crate) fn needs_survey(t: &Turn) -> bool {
    t.policy.knobs.on("specials")
        && !t.book.registered.is_empty()
        && t.map.atlas.sites.iter().take(128).any(|(code, p)| {
            // The page vouches for a building that lies somewhat farther out.
            (t.w.home.d(*p) <= 30 * 30 || t.map.atlas.tech.contains(p))
                && can_hire(t, code, *p)
                && landmark(t, t.w.home, code, *p).is_some()
        })
}

impl Surveys {
    pub(super) fn advance(&mut self, t: &Turn, a: &Activity) {
        let now = t.w.frame;
        self.rest.retain(|_, end| now < *end);
        self.pending.retain(|id, j| {
            let Some(u) = t
                .ids
                .get(*id)
                .filter(|u| t.book.has_role(u.code, UnitRole::Engineer))
            else {
                return false;
            };
            j.offered = false;
            if a.occupied.contains(id)
                || a.forward.is_some()
                || !u.can("march")
                || t.map.visible(j.site)
                || t.w.bases.iter().any(|b| b.pos == j.site)
                || t.w
                    .targets
                    .values()
                    .any(|b| b.pos == j.site && b.category == "building")
            {
                return false;
            }
            if u.pos != j.pos {
                j.pos = u.pos;
                j.last_step = now;
            }
            if now.saturating_sub(j.last_step) >= 640 || now.saturating_sub(j.started) >= 4800 {
                self.rest.insert(j.site, now.saturating_add(1600));
                return false;
            }
            true
        });
    }

    pub(super) fn walk<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        u: Object<'a>,
        oil: &oil::Claims,
        out: &mut Plan<'a>,
    ) {
        let id = t.ids.id(u);
        let now = t.w.frame;
        let prior = self.pending.remove(&id);
        let s: Stats = t.book.profile(u);
        if !u.can("march")
            || (!s.engineer || s.speed <= 0) && !t.book.registered.is_empty()
            || a.forward.is_some()
            || !t.w.view["exploredTerrain"].is_array()
            || a.deploying.blocks(u.pos, 25)
        {
            return;
        }
        let eligible = a.rear_alarm.is_none()
            && !t.intel.directive.operation.recall
            && !oil::danger(t, u.pos, &s);
        let raid = t
            .intel
            .directive
            .early_entry(now)
            .then_some(t.map.atlas.opposite)
            .flatten()
            .filter(|&p| {
                t.map.in_playfield(p)
                    && u.pos.d(p) > 9
                    && !t.intel.knowledge.avoid(u.pos, p)
                    && (!t.map.has_terrain() || t.intel.directive.operation.connected(u.pos, p))
            });
        let goal = if !eligible {
            None
        } else {
            raid.map(|p| (p, p)).or_else(|| {
                t.map
                    .atlas
                    .sites
                    .iter()
                    .take(128)
                    .filter(|(_, p)| {
                        !self.rest.contains_key(p)
                            && !oil.resting(*p)
                            && !a.assault_sites.contains(p)
                            && !self.pending.values().any(|j| j.site == *p)
                    })
                    .filter_map(|(code, p)| {
                        let (cost, door) = landmark(t, u.pos, code, *p)?;
                        Some((
                            prior.as_ref().is_none_or(|old| old.site != *p),
                            cost,
                            *p,
                            door,
                        ))
                    })
                    .min()
                    .map(|(_, _, p, door)| (p, door))
            })
        };
        let Some((site, door)) = goal else {
            if prior.is_some_and(|j| j.sent.is_some()) && u.can("guard") {
                out.push((151, Stance(u, "guard")));
                a.events.push("engineer_survey_abort");
            }
            return;
        };
        let trip = self.pending.entry(id).or_insert_with(|| {
            prior.filter(|j| j.site == site).unwrap_or(Trip {
                site,
                pos: u.pos,
                last_step: now,
                started: now,
                sent: None,
                offered: false,
            })
        });
        a.occupied.insert(id);
        if u.pos != door
            && trip
                .sent
                .is_none_or(|(p, f)| p == u.pos || now.saturating_sub(f.max(trip.last_step)) >= 192)
        {
            if trip.sent.is_none() && raid.is_none() && t.policy.knobs.on("direct-approach") {
                a.direct_legs.insert(id, door);
            }
            trip.offered = true;
            a.events.push("engineer_survey");
            out.push((151, Route(u, door, false)));
        }
    }
    pub(super) fn submitted(&mut self, now: u32, dispatch: &Dispatch) {
        for (id, j) in &mut self.pending {
            if j.offered
                && let Some(Issued::March(p, false)) = dispatch.get(id)
            {
                j.sent = Some((*p, now));
            }
        }
    }
    pub(super) fn release(&mut self, id: Actor) {
        self.pending.remove(&id);
    }
}
