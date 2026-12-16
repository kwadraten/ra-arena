//! Opportunistic crate collection. Only a live terrain overlay identifies a crate.
//! A missing row or a movement order is not evidence of a reward.
use crate::{
    combat::{Activity, Turn},
    economy::{ENGINEER, MINER, SCOUT},
    execute::{Intent, Plan},
    world::*,
};
use ares_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Salvage {
    claims: BTreeMap<Cell, Claim>,
    proposals: Vec<(Cell, Actor)>,
    spent: BTreeMap<Cell, u32>,
}

struct Claim {
    id: Actor,
    since: u32,
    issued: u32,
    nearest: i32,
    progress: u32,
}

fn danger(t: &Turn, u: Object, dest: Cell) -> bool {
    t.intel.knowledge.avoid(u.pos, dest)
        || t.intel.targets.iter().any(|e| {
            if !e.enemy {
                return false;
            }
            let reach = (e.stats.primary.range.max(e.stats.secondary.range) / 256 + 2).clamp(4, 26);
            e.center().d(dest) <= 9
                || e.danger > 0 && e.center().d(dest).min(e.center().d(u.pos)) <= reach * reach
        })
}
fn eligible(t: &Turn, u: Object, at: Cell, water: bool, emergency: bool) -> Option<i32> {
    let s = t.book.profile(u);
    if t.book.yard_for(u.code).is_some()
        || ENGINEER.contains(&u.code)
        || MINER.contains(&u.code)
        || s.air
        || s.aircraft
        || s.spy
        || s.engineer
        || s.demolition
        || s.seats > 0
        || s.explodes
        || (!s.amphibious && s.naval != water)
        || u.hp.is_some_and(|hp| hp < 50)
        || num(u.raw, "veterancy") == Some(3)
        || (!emergency && s.price > 1100)
        || !matches!(u.category, "vehicle" | "infantry" | "naval")
    {
        return None;
    }
    let d = u.pos.d(at);
    let radius = if emergency {
        54
    } else if SCOUT.contains(&u.code) {
        25
    } else if s.price > 600 {
        10
    } else {
        16
    };
    if d == 0 || d > radius * radius || danger(t, u, at) {
        return None;
    }
    let cost = (d as u32).isqrt() as i32 * 100 / s.speed.clamp(3, 50);
    Some(cost + s.price.clamp(0, 5000) / 40 - i32::from(SCOUT.contains(&u.code)) * 10)
}
fn go<'a>(t: &Turn<'_, 'a>, u: Object<'a>, p: Cell) -> Option<Intent<'a>> {
    t.w.actions(u)
        .find(|a| a["kind"] == "move" && Cell::at(a) == Some(p))
        .map(Intent::Offered)
        .or_else(|| {
            (u.can("march") && t.w.view["exploredTerrain"].is_array())
                .then_some(Intent::Route(u, p, false))
        })
}
impl Salvage {
    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = t.w;
        self.proposals.clear();
        self.spent.retain(|_, until| *until > w.frame);
        let mut seen = BTreeSet::new();
        let mut crates = BTreeMap::new();
        for row in list(w.view, "terrain") {
            let Some(p) = Cell::at(row) else { continue };
            if self.claims.contains_key(&p) {
                seen.insert(p);
            }
            if let Some(water) = t.book.water_crate(text(row, "overlay"))
                && t.map.atlas.inside(p)
                && crates.len() < 64
            {
                crates.insert(p, water);
            }
        }
        let emergency = w.bases.is_empty()
            && !w.units.iter().any(|u| t.book.yard_for(u.code).is_some())
            && t.policy.short_game != Some(true);
        self.claims.retain(|&p, claim| {
            let Some(u) = t.ids.get(claim.id) else {
                tasks.interrupted += 1;
                return false;
            };
            let d = u.pos.d(p);
            if seen.contains(&p) && !crates.contains_key(&p) {
                if d.min(claim.nearest) <= 4 {
                    tasks.events.push("crate_gone_near_picker");
                } else {
                    tasks.events.push("crate_gone");
                    tasks.interrupted += 1;
                }
                return false;
            }
            if d < claim.nearest {
                claim.nearest = d;
                claim.progress = w.frame;
            }
            if w.frame.saturating_sub(claim.progress) >= 144
                || w.frame.saturating_sub(claim.since) > 736
                || tasks.occupied.contains(&claim.id)
                || danger(t, u, p)
            {
                self.spent.insert(p, w.frame + 256);
                tasks.interrupted += 1;
                tasks.events.push("crate_release");
                return false;
            }
            // Sampled terrain can omit a crate even in a lit cell. No invisible reorders.
            if !crates.contains_key(&p) && (d <= 2 || w.frame.saturating_sub(claim.issued) > 96) {
                return false;
            }
            tasks.occupied.insert(claim.id);
            if crates.contains_key(&p)
                && d > 0
                && w.frame.saturating_sub(claim.issued) >= 96
                && let Some(intent) = go(t, u, p)
            {
                out.push((162, intent));
                self.proposals.push((p, claim.id));
            }
            true
        });
        if crates.is_empty() {
            return;
        }
        tasks.events.push("crate_visible");
        let count = if t.policy.crates { 2 } else { 1 };
        if self.claims.len() >= count {
            return;
        }
        let mut free = count - self.claims.len();
        for (p, water) in crates {
            if self.claims.contains_key(&p) || self.spent.contains_key(&p) {
                continue;
            }
            tasks.opportunities += 1;
            let selection = t
                .ids
                .units
                .iter()
                .take(160)
                .filter(|(id, _)| !tasks.occupied.contains(id))
                .filter_map(|(&id, &u)| {
                    Some((eligible(t, u, p, water, emergency)?, id, go(t, u, p)?))
                })
                .min_by_key(|x| (x.0, x.1));
            if let Some((_, id, intent)) = selection {
                tasks.occupied.insert(id);
                out.push((if emergency { 235 } else { 162 }, intent));
                self.proposals.push((p, id));
                tasks.events.push("crate_route");
                free -= 1;
                if free == 0 {
                    break;
                }
            }
        }
    }
    pub fn submitted(&mut self, t: &Turn, orders: &[String]) {
        let w = t.w;
        for (p, id) in self.proposals.drain(..) {
            let Some(u) = t.ids.get(id) else { continue };
            let success = orders.iter().any(|s| {
                s.starts_with("r:")
                    && s.split(':').nth(2) == Some("march")
                    && s.split(':').nth(3) == Some(u.id)
            }) || w.actions(u).any(|a| {
                a["kind"] == "move"
                    && Cell::at(a) == Some(p)
                    && orders.iter().any(|s| a["id"] == *s)
            });
            if success {
                self.claims
                    .entry(p)
                    .or_insert(Claim {
                        id,
                        since: w.frame,
                        issued: w.frame,
                        nearest: u.pos.d(p),
                        progress: w.frame,
                    })
                    .issued = w.frame;
            }
        }
    }
}
