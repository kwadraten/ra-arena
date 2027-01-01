//! A successful power infiltration affects one whole house. The generator
//! and the powered defense that holds up our attack need not be neighbors.
use super::*;
use crate::combat::combatant;
use buro_search::SCALE;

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
                    && x.object.raw["underConstruction"] != true
                    && x.danger > 0
            })
            .take(24)
        {
            let owner = text(x.object.raw, "owner");
            if owner.is_empty() {
                continue;
            }
            let at = x.center();
            let exposed = t
                .w
                .units
                .iter()
                .filter(|u| {
                    let distance = u.pos.d(at);
                    if distance > 20 * 20 || !combatant(t.book, u.code) || u.hp.unwrap_or(0) < 35 {
                        return false;
                    }
                    let unit = t.book.profile(**u);
                    let hit = x.stats.hit(&unit);
                    let reach = (hit.range / SCALE + 4).clamp(1, 20);
                    hit.damage > 0
                        && distance <= reach * reach
                        && (hit.min == 0
                            || crate::ballistics::structure_center_distance(
                                u.pos,
                                at,
                                x.stats.footprint,
                            ) >= hit.min)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
        world::World,
    };
    use serde_json::json;

    #[test]
    fn a_remote_cut_needs_two_troops_outside_the_blind_spot_of_a_live_gun() {
        let book = compile(
            "[General]\nSpyPowerBlackout=1000\n[BuildingTypes]\n3=GTGCAN\n\
            [GTGCAN]\nPower=-50\nPowered=yes\nPrimary=Gun\nStrength=1000\n[Gun]\nMinimumRange=3",
        );
        let map = Geography::default();
        for (x, building, expected) in [
            (44, false, true),
            (45, false, false),
            (44, true, false),
            (44, false, true),
        ] {
            let v = json!({"tick":1,"frame":16,"rally":[2,2],"terrain":[],"production":[],
            "buildings":[],"neutralBuildings":[],"actions":[],
            "units":[{"id":"a","category":"vehicle","type":"APOC","x":43,"y":10,"health":100},
                {"id":"b","category":"vehicle","type":"APOC","x":x,"y":10,"health":100}],
            "enemies":[{"id":"gun","category":"building","type":"GTGCAN","owner":"red",
                "health":100,"x":47,"y":10,"underConstruction":building}]});
            let w = World::read(&v).unwrap();
            let ids = Registry::default().advance(&w, &book);
            let intel = Intel::read(&w, &book, Default::default());
            let t = Turn {
                w: &w,
                ids: &ids,
                map: &map,
                intel: &intel,
                book: &book,
                policy: Default::default(),
            };
            let grid = Windows::read(&t);
            assert_eq!(
                grid.remote(Benefit::Power, "red", Cell(15, 11), 80),
                expected,
                "{v}"
            );
        }
    }
}
