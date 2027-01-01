//! One observation of the home line shared by the buyer and the queues.
use super::*;

pub(super) const CROWD: usize = 10;
const DETAIL: usize = 3;

#[derive(Default)]
pub(crate) struct Pickets {
    pub(super) approaches: Vec<assault::Approach>,
    pub(super) rush: bool,
    pub(super) at_gate: bool,
    pub(super) target: usize,
    pub(super) ready: usize,
    pub(super) posts: usize,
    houses: usize,
    empty: bool,
    confirmed: bool,
}

/// Only personnel the shelter can actually reach and that do not already
/// belong to a different mission count toward the new crew.
pub(super) fn crew(t: &Turn, a: &Activity) -> bool {
    t.ids
        .units
        .iter()
        .filter(|&(&id, &u)| {
            u.category == "infantry"
                && u.hp != Some(0)
                && u.pos.d(t.w.home) <= 12 * 12
                && available(t, a, id)
                && u.can("garrison")
                && t.book.profile(u).occupier
        })
        .take(DETAIL)
        .count()
        == DETAIL
}

impl Pickets {
    pub(crate) fn under_attack(&self) -> bool {
        self.approaches.len() >= 6
    }
    pub(crate) fn alert(&self) -> bool {
        self.confirmed
    }
    pub(crate) fn established(&self) -> bool {
        self.ready >= 3
    }
    pub(super) fn houses_missing(&self) -> bool {
        self.houses == 0
    }

    pub(crate) fn read(t: &Turn) -> Self {
        let near = assault::Approach::incoming(t);
        let seen = t
            .intel
            .knowledge
            .enemies
            .values()
            .map(|p| p.crowd)
            .max()
            .unwrap_or(0)
            .max(near.len());
        let at_gate = gate(t, near.len());
        let rush = battery(t) || t.policy.knobs.on("rush-sentries") && near.len() >= CROWD;
        let usual = t.policy.knobs.get(P::EconomyFortifyCount).max(0) as usize;
        let mut line = Self {
            rush,
            at_gate,
            target: rush_target(rush, usual, seen),
            confirmed: rush && seen >= CROWD,
            approaches: near,
            ..Default::default()
        };
        for &b in &t.w.bases {
            if b.pos.d(t.w.home) > 28 * 28 || b.hp == Some(0) {
                continue;
            }
            let house = bunker(t, b.code);
            if !house && !ground_gun(t, b.code) {
                continue;
            }
            line.posts += 1;
            if house {
                line.houses += 1;
                line.empty |= b.occupants().unwrap_or(0) <= 0;
            }
            let Some(gun) = crate::shelters::armed(t, b) else {
                continue;
            };
            let range = crate::valuation::range_cells(gun, false);
            if range <= 0 {
                continue;
            }
            // A shorter distance than the yard does not imply a shot.
            // Use the same arc and approach as the placement decision.
            if line.approaches.len() >= CROWD
                && !line.approaches.iter().any(|a| a.covered(t, &gun, b.pos))
            {
                continue;
            }
            line.ready += 1;
        }
        line
    }

    /// Three affordable posts before secondary investment. Larger reserves
    /// become urgent only once a mass reaches the perimeter.
    pub(crate) fn urgent(&self, t: &Turn, code: &str) -> bool {
        self.confirmed
            && self.ready < self.target
            && (!self.established() || self.at_gate)
            && (crate::knowledge::barracks_emplacements().any(|(_, c)| c == code)
                && ground_gun(t, code)
                || t.book.facts(code).is_building && bunker(t, code))
    }

    pub(crate) fn hold_gun(&self, t: &Turn, code: &str) -> bool {
        self.at_gate && self.urgent(t, code) && ground_gun(t, code)
    }

    pub(super) fn house(&self, t: &Turn, a: &Activity, price: i32) -> bool {
        if self.empty || !housed(self.houses, self.posts) || self.at_gate {
            return false;
        }
        if crew(t, a) {
            return true;
        }
        // With time to spare, the first bunker can be built concurrently
        // with its crew. A second never borrows the first one's soldiers.
        self.houses == 0
            && t.w.offers.iter().any(|o| {
                let c = text(o, "type");
                if o["kind"] != "produce" || !crate::knowledge::BASIC_INFANTRY_CODES.contains(&c) {
                    return false;
                }
                let s = t.book.get(c, "infantry", 0, None);
                s.occupier
                    && s.cost_known
                    && s.price > 0
                    && t.w.cash.is_some_and(|n| {
                        n >= price.saturating_add(s.price.saturating_mul(DETAIL as i32))
                    })
            })
    }
}
