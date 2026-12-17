//! Conditional arrivals for the production beam. Never authorize an order,
//! a sale or a hard reservation on the strength of a future delivery.
//! Calibration and restrictions: research/rules/SETTLEMENT.md.
use super::*;
use crate::rules::{Kind, Role};
use crate::world::{Cell, Object};
use ares_search::SCALE;

#[derive(Clone, Copy)]
struct Load {
    gate: Cell,
    cargo: i32,
    dist2: i32,
    progressed: u32,
    due: Option<u32>,
}
#[derive(Default)]
pub(super) struct Hauls {
    seen: Option<u32>,
    depots: BTreeMap<Cell, (u32, bool)>,
    track: BTreeMap<Actor, Load>,
    // One forecast per compatible gate. Unknown order or contenders
    // mean a wait of unknown duration, not multiple immediate payments.
    incoming: BTreeMap<Cell, (u32, i32)>,
}
fn clear(t: &Turn, u: Object, gate: Cell) -> bool {
    !t.map.obstruction(gate)
        && t.map.walk(gate)
        && t.map.visible(gate)
        && t.w.units.iter().all(|o| o.id == u.id || o.pos != gate)
        && !t.w.targets.values().any(|o| o.pos == gate)
        && !t.intel.knowledge.avoid(u.pos, gate)
        && !t.intel.targets.iter().any(|e| {
            e.enemy && e.danger > 0 && (e.center().d(gate) <= 100 || e.center().d(u.pos) <= 100)
        })
}
fn road(t: &Turn, from: Cell, to: Cell) -> Option<u32> {
    let mut p = from;
    let mut length = 0;
    for _ in 0..=16 {
        if p == to {
            return Some(length);
        }
        let (x, y) = ((to.0 - p.0).signum(), (to.1 - p.1).signum());
        let q = Cell(p.0 + x, p.1 + y);
        let ok = |z: Cell| {
            t.map.can_cross(p, z)
                && !t.map.obstruction(z)
                && !t.w.bases.iter().any(|&b| {
                    let (w, h) = t.book.profile(b).footprint;
                    (0..w).contains(&(z.0 - b.pos.0)) && (0..h).contains(&(z.1 - b.pos.1))
                })
        };
        if !ok(q) {
            return None;
        }
        length += if x != 0 && y != 0 {
            if !ok(Cell(p.0 + x, p.1)) || !ok(Cell(p.0, p.1 + y)) {
                return None;
            }
            363
        } else {
            SCALE as u32
        };
        p = q;
    }
    None
}

/// Conservative automatic windows with one extra interval for mixed loads.
/// The first receipt can be smaller than total cargo. The planning discount
/// is an explicit heuristic and is not a guaranteed lower bound.
fn delay(t: &Turn, u: Object, gate: Cell, moving: bool, new_full: bool) -> Option<u32> {
    if u.pos == gate {
        return Some(144);
    }
    let s = t.book.profile(u);
    let links = crate::knowledge::yard_links_for;
    if u.code == links(crate::knowledge::Faction::Alliance).worker && t.book.teleporter(u.code) {
        return (new_full
            && u.pos.d(gate) <= 45 * 45
            && t.map.surface(u.pos)?.1.abs_diff(t.map.surface(gate)?.1) <= 1)
            .then_some(192);
    }
    if !moving || s.speed <= 0 || u.code != links(crate::knowledge::Faction::Soviet).worker {
        return None;
    }
    let trip = road(t, u.pos, gate)?.div_ceil(s.speed as u32).div_ceil(16) * 16;
    Some((trip * 3).div_ceil(32) * 16 + 224)
}

impl Hauls {
    pub(super) fn observe(&mut self, t: &Turn) {
        let w = t.w;
        let now = w.frame;
        self.incoming.clear();
        if !t.policy.knobs.on("economy")
            || !t.policy.knobs.on("haul")
            || w.cash.is_none()
            || w.count_codes(t.book.codes_of_role(Role::Miner)) > 32
            || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) > 12
        {
            *self = Self::default();
            return;
        }
        if self.seen.is_none_or(|n| n.checked_add(16) != Some(now)) || t.ids.elapsed != 16 {
            self.depots.clear();
            self.track.clear();
        }
        self.seen = Some(now);
        let old = std::mem::take(&mut self.depots);
        let allied_links = crate::knowledge::yard_links_for(crate::knowledge::Faction::Alliance);
        let soviet_links = crate::knowledge::yard_links_for(crate::knowledge::Faction::Soviet);
        let refineries = [allied_links.refinery, soviet_links.refinery];
        for b in w
            .bases
            .iter()
            .filter(|b| refineries.contains(&b.code) && b.hp == Some(100))
        {
            let gate = crate::knowledge::unloading_pad(t.book, b.code, b.pos);
            let allied = b.code == allied_links.refinery;
            let since = old
                .get(&gate)
                .filter(|k| k.1 == allied)
                .map_or(now, |k| k.0);
            self.depots.insert(gate, (since, allied));
        }
        let prev = std::mem::take(&mut self.track);
        let mut demand = BTreeMap::<Cell, u32>::new();
        for (&id, &u) in &t.ids.units {
            if !t.book.has_role(u.code, Role::Miner) || t.book.mine_crew(u.code).is_some() {
                continue;
            }
            let s = t.book.profile(u);
            if !(1..=100).contains(&s.storage) {
                continue;
            }
            let mut closest = None;
            for &gate in self.depots.keys() {
                let depot = if self.depots[&gate].1 {
                    allied_links.refinery
                } else {
                    soviet_links.refinery
                };
                if !t.book.deposits_at(u.code, depot) {
                    continue;
                }
                let d = (u.pos.d(gate), gate);
                if closest.is_none_or(|old| d < old) {
                    closest = Some(d);
                }
            }
            let Some((dist2, gate)) = closest else {
                continue;
            };
            let Some(cargo) = num(u.raw, "cargo").filter(|x| (0..=s.storage).contains(x)) else {
                *demand.entry(gate).or_default() += 1;
                continue;
            };
            let prior = prev
                .get(&id)
                .filter(|r| r.gate == gate && t.ids.previous.contains_key(&id));
            let started = prior.is_some_and(|r| r.cargo < cargo);
            let moving = prior.is_some_and(|r| r.dist2 > dist2);
            let progressed = prior
                .filter(|r| r.cargo == cargo && r.dist2 == dist2)
                .map_or(now, |r| r.progressed);
            let row = Load {
                gate,
                dist2,
                cargo,
                progressed,
                due: None,
            };
            self.track.insert(id, row);
            if cargo != s.storage {
                if cargo > 0 && (dist2 <= 1 || moving) {
                    *demand.entry(gate).or_default() += 1;
                }
                continue;
            }
            *demand.entry(gate).or_default() += 1;
            let Some(last) = prior else {
                continue;
            };
            if now.saturating_sub(self.depots[&gate].0) < (t.book.builds as u32 + 16).max(80)
                || u.hp.is_none_or(|hp| hp < 50)
                || !clear(t, u, gate)
                || now.saturating_sub(progressed) > if dist2 == 0 { 112 } else { 64 }
                || dist2 > last.dist2 && !started
            {
                continue;
            }
            let value = t
                .book
                .load_value(&s, cargo, 0)
                .unwrap_or(0)
                .min(cargo * t.book.gems);
            if value <= 0 {
                continue;
            }
            let new = delay(t, u, gate, moving, started).map(|n| now.saturating_add(n));
            let carried = last.due.filter(|_| last.cargo == cargo && !moving);
            let Some(eta) = new.into_iter().chain(carried).min().filter(|&e| e > now) else {
                continue;
            };
            self.track.insert(
                id,
                Load {
                    due: Some(eta),
                    ..row
                },
            );
            self.incoming.insert(gate, (eta, value * 3 / 4));
        }
        self.incoming.retain(|p, _| demand.get(p) == Some(&1));
    }
    pub(super) fn estimate(&self, now: u32, frames: u32) -> i32 {
        if self.seen != Some(now) {
            return 0;
        }
        self.incoming
            .values()
            .filter(|r| r.0 <= now.saturating_add(frames))
            .map(|r| r.1)
            .sum()
    }
    pub(super) fn details(&self) -> Vec<(i32, i32, u32, i32)> {
        self.incoming
            .iter()
            .map(|(p, &(eta, amount))| (p.0, p.1, eta, amount))
            .collect()
    }
}
