//! A successful power infiltration affects one whole house. The generator
//! and the powered defense that holds up our attack need not be neighbors.
use super::*;
use crate::combat::combatant;
use ares_search::SCALE;

#[derive(Default)]
pub(super) struct Windows {
    fights: Vec<(String, Cell)>,
    latest: i32,
}

impl Windows {
    pub(super) fn read(t: &Turn) -> Self {
        if !t.policy.knobs.on("spy-grid")
            || t.book.spy_blackout == 0
            || t.w.units.len() > 512
            || t.intel.targets.len() > 256
        {
            return Self::default();
        }
        // A future ground assault is not guaranteed to wait for the spy.
        // Consider only a visible, short opportunity for our present units.
        let mut fights = Vec::new();
        for x in t
            .intel
            .targets
            .iter()
            .filter(|x| {
                x.enemy
                    && x.stats.building
                    && x.stats.powered
                    && x.stats.power < 0
                    && x.object.hp != Some(0)
                    && x.danger > 0
            })
            .take(24)
        {
            let owner = text(x.object.raw, "owner");
            if owner.is_empty() {
                continue;
            }
            let at = x.center();
            let exposed =
                t.w.units
                    .iter()
                    .filter(|u| {
                        let distance = u.pos.d(at);
                        if distance > 20 * 20 || !combatant(u.code) || u.hp.unwrap_or(0) < 35 {
                            return false;
                        }
                        let unit = t.book.profile(**u);
                        let hit = x.stats.hit(&unit);
                        let reach = (hit.range / SCALE + 4).clamp(1, 20);
                        hit.damage > 0
                            && distance <= reach * reach
                            && (unit.hit(&x.stats).damage > 0 || crate::strategic::threat(unit) > 0)
                    })
                    .take(2)
                    .count();
            if exposed == 2 {
                fights.push((owner.to_owned(), at));
            }
        }
        Self {
            fights,
            latest: (t.book.spy_blackout.min(960) / 2) as i32,
        }
    }
    pub(super) fn remote(&self, kind: Benefit, owner: &str, site: Cell, eta: i32) -> bool {
        kind == Benefit::Power
            && eta <= self.latest
            && self
                .fights
                .iter()
                .any(|(house, position)| house == owner && position.d(site) > 400)
    }
}
