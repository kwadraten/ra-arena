//! Coastal MCV relocation when land paths are cut off and no base reaches open water.
use super::{Investment, Journey, danger};
use crate::{
    airsea::water,
    campaign::Opening,
    combat::{Activity, Turn},
    economy::{FACTORY, REFINERY, YARD},
    strategic::REBUILD,
    world::{Cell, list},
};

const PORT: &[&str] = &["GAYARD", "NAYARD", "YAYARD"];

fn wide_water_seed(t: &Turn, p: Cell) -> bool {
    if !t.map.in_playfield(p) || !water(t.map, p) {
        return false;
    }
    (-1..=1).all(|dx| (-1..=1).all(|dy| water(t.map, Cell(p.0 + dx, p.1 + dy))))
}

pub(super) fn nearest_coast_land(t: &Turn, from: Cell) -> Option<Cell> {
    let mut seeds = Vec::new();
    for p in
        t.w.view
            .get("terrain")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(Cell::at)
            .take(512)
    {
        if wide_water_seed(t, p) {
            seeds.push(p);
            if seeds.len() >= 16 {
                break;
            }
        }
    }
    if seeds.is_empty() {
        let mut probed = 0;
        'outer: for y in (2_i32..254).step_by(4) {
            for x in (2_i32..254).step_by(4) {
                probed += 1;
                if probed > 4096 {
                    break 'outer;
                }
                let p = Cell(x, y);
                if wide_water_seed(t, p) {
                    seeds.push(p);
                    if seeds.len() >= 16 {
                        break 'outer;
                    }
                }
            }
        }
    }
    let mut best: Option<(i32, Cell)> = None;
    for seed in seeds {
        for dy in -9_i32..=9 {
            for dx in -9_i32..=9 {
                let d2 = dx * dx + dy * dy;
                if !(9..=81).contains(&d2) {
                    continue;
                }
                let c = Cell(seed.0 + dx, seed.1 + dy);
                if !t.map.in_playfield(c) || water(t.map, c) {
                    continue;
                }
                let passable = t.map.surface(c).is_some_and(|(flags, _, land)| {
                    flags & (4 | 8 | 16 | 32) == 0
                        && land.is_none_or(|k| matches!(k, 0 | 1 | 5 | 6 | 7 | 9))
                });
                if !passable
                    || (t.map.visible(c) && !t.map.walk(c))
                    || !t.intel.directive.operation.connected(from, c)
                    || t.w.bases.iter().any(|b| b.pos.d(c) <= 9)
                    || danger(t, c) > 0
                {
                    continue;
                }
                let opp = t.map.atlas.opposite.map_or(0, |o| c.d(o) / 8);
                let score = from.d(c) + opp;
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, c));
                }
            }
        }
    }
    best.map(|x| x.1)
}

impl Investment {
    pub(super) fn plan_coast(&mut self, turn: &Turn, tasks: &mut Activity) {
        let w = turn.w;
        if !turn.policy.knobs.on("amphibious")
            || !(turn.intel.directive.opening == Opening::Island
                || turn.intel.directive.operation.cut_off())
            || w.count(PORT) > 0
            || crate::airsea::has_coast(turn)
            || self.transfer.is_some()
            || self.cooldown > w.frame
            || self.imminent
            || self.selling
            || w.count(YARD) == 0
            || w.count(FACTORY) == 0
        {
            return;
        }
        let Some(&existing) = w.bases.iter().find(|b| YARD.contains(&b.code)) else {
            return;
        };
        let Some(&(yard, _, _, mcv)) = REBUILD.iter().find(|&&(y, _, _, _)| y == existing.code)
        else {
            return;
        };
        let _ = yard;
        let Some(goal) = nearest_coast_land(turn, w.home) else {
            return;
        };
        let mobile = w.units.iter().find(|u| u.code == mcv).copied();
        if let Some(u) = mobile {
            self.transfer = Some(Journey {
                actor: Some(turn.ids.id(u)),
                vehicle: mcv.to_owned(),
                yard: existing.pos,
                goal,
                until: w.frame + 2400,
                mobile: true,
                issued: None,
                coast: true,
            });
            tasks.events.push("coast_mcv_transfer");
            return;
        }
        let cash = w.cash.unwrap_or(0);
        if cash >= 2200
            && w.offers
                .iter()
                .any(|a| a["kind"] == "produce" && a["type"] == mcv)
        {
            self.request = Some((236, mcv));
            tasks.events.push("coast_mcv_request");
            return;
        }
        if cash < 2500
            && w.count(YARD) == 1
            && w.count(REFINERY) > 0
            && self.active >= 1
            && !list(w.view, "production")
                .iter()
                .any(|q| q["category"] == "building" || q["category"] == "defense")
            && w.actions(existing).any(|a| a["kind"] == "undeploy")
        {
            self.transfer = Some(Journey {
                actor: None,
                vehicle: mcv.to_owned(),
                yard: existing.pos,
                goal,
                until: w.frame + 2400,
                mobile: false,
                issued: None,
                coast: true,
            });
            tasks.events.push("coast_yard_undeploy");
        }
    }
}
