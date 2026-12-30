//! Missile men wait where the enemy came ashore. On an island there is no way
//! by land, so the chokepoint of a land war lies in some empty corner. Three
//! men once drove a Tesla tank off and were then sent there. They came back
//! one by one when the next tank landed, and the base burned down.
use super::{TRANSPORT, busy, landing::afar, water};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    world::{Cell, Object},
};

/// Men that hit a tank from farther away than it can shoot.
const MEN: &[&str] = &["GGI"];
/// Cells around a house in which an enemy counts as ashore.
const REACH: i32 = 15;
/// Cells from their post at which they are free to fight.
const SIGHT: i32 = 14;
/// Cells in front of the nearest house at which they dig in.
const FRONT: i32 = 2;

#[derive(Default)]
pub(super) struct Beach {
    /// Where the last boat or the last tank was first seen near our houses.
    /// A visitor who drives on through the base does not move the post.
    door: Option<Cell>,
    visited: bool,
}

/// Boats that can carry a tank, and armed vehicles, near one of our houses.
fn visitor(t: &Turn) -> Option<Cell> {
    (t.intel.targets.iter())
        .filter(|e| e.enemy && e.object.category == "vehicle" && !e.stats.air)
        .filter(|e| {
            TRANSPORT.contains(&e.object.code) || !e.stats.naval && e.stats.primary.base > 0
        })
        .map(|e| e.center())
        .filter(|&c| t.w.bases.iter().any(|b| !afar(b.pos, c, REACH)))
        .min_by_key(|&c| (c.d(t.w.home), c))
}

/// The ground between the door and the house which stands closest to it.
fn post(t: &Turn, door: Cell) -> Cell {
    let house = (t.w.bases.iter())
        .map(|b| b.pos)
        .min_by_key(|p| (p.d(door), *p))
        .unwrap_or(t.w.home);
    let way = house.d(door).isqrt().max(1);
    let step = |from: i32, to: i32| from + (to - from) * FRONT.min(way) / way;
    let wish = Cell(step(house.0, door.0), step(house.1, door.1));
    (-3..=3)
        .flat_map(|x| (-3..=3).map(move |y| Cell(wish.0 + x, wish.1 + y)))
        .filter(|&c| t.map.land_reachable(c) && !water(t.map, c) && !t.map.obstruction(c))
        .min_by_key(|&c| (c.d(wish), c))
        .unwrap_or(house)
}

/// A swimmer can demolish a yard before the first submarine leaves it.
/// Cover both the bank and the approaches to the buildings behind it.
fn watch_dock<'a>(t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
    let Some(yard) =
        t.w.bases
            .iter()
            .find(|b| b.code == crate::knowledge::YURI_LINKS.naval)
    else {
        return;
    };
    for post in [yard.pos, t.w.home] {
        let Some((&id, &u)) = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| u.code == "VIRUS" && !busy(**id, **u, tasks, out))
            .min_by_key(|(id, u)| (u.pos.d(post), **id))
        else {
            break;
        };
        let reach = (t.book.profile(u).primary.range / buro_search::SCALE).clamp(1, 24);
        if let Some(e) = t
            .intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy && e.object.category == "infantry" && e.center().d(u.pos) <= reach * reach
            })
            .min_by_key(|e| (e.object.code != "GHOST", e.center().d(post), e.center()))
            && super::bombard::attack(t, u, e, out)
        {
            tasks.occupied.insert(id);
            tasks.events.push("beach_snipe");
        } else if u.pos.d(post) <= 25 && u.raw["moving"] != true {
            tasks.occupied.insert(id);
        } else if u.can("march")
            && t.w.view["exploredTerrain"].is_array()
            && let Some(c) = (-8..=8)
                .flat_map(|x| (-8..=8).map(move |y| Cell(post.0 + x, post.1 + y)))
                .filter(|&c| t.map.land_reachable(c) && t.map.walk(c) && !t.map.obstruction(c))
                .min_by_key(|&c| (c.d(post), c.d(u.pos)))
        {
            tasks.occupied.insert(id);
            if u.pos.d(c) > 4
                && !u.moving_to(c)
                && (u.raw["moving"] != true || t.w.frame.is_multiple_of(160))
            {
                out.push((206, Intent::Route(u, c, false)));
                tasks.events.push("beach_watch");
            }
        }
    }
}

impl Beach {
    pub(super) fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("beach-watch") || !crate::campaign::island::active(t) {
            return;
        }
        if crate::campaign::island::doctrine(t) == crate::campaign::island::Doctrine::Yuri {
            watch_dock(t, tasks, out);
        }
        let seen = visitor(t);
        if !self.visited && seen.is_some() {
            self.door = seen;
        }
        self.visited = seen.is_some();
        let Some(door) = self.door else { return };
        let to = post(t, door);
        let foes: Vec<Cell> = (t.intel.targets.iter())
            .filter(|e| e.enemy && !e.stats.naval && !e.stats.building)
            .filter(|e| e.stats.primary.base > 0)
            .map(|e| e.center())
            .collect();
        let men: Vec<(_, Object<'a>)> = (t.ids.units.iter())
            .filter(|(id, u)| MEN.contains(&u.code) && !busy(**id, **u, tasks, out))
            .map(|(&id, &u)| (id, u))
            .collect();
        for (id, u) in men {
            // Whoever sees an enemy digs in and fires, and that is not our job.
            if foes.iter().any(|&f| !afar(f, u.pos, SIGHT)) || !t.map.land_reachable(u.pos) {
                continue;
            }
            tasks.occupied.insert(id);
            if afar(u.pos, to, 3) {
                tasks.events.push("beach_watch");
                out.push((206, Intent::Route(u, to, false)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::Policy;

    /// Where the man at `at` is sent after an enemy of this kind was seen at
    /// `first` and then stood at `then`.
    fn sent(
        at: i32,
        first: Option<(&str, i32)>,
        then: Option<(&str, i32)>,
        on: bool,
    ) -> Option<Cell> {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=GGI\n2=E2\n[VehicleTypes]\n1=TTNK\n2=SAPC\n[BuildingTypes]\n\
             1=GACNST\n[GGI]\nStrength=100\nSpeed=3\n[E2]\nStrength=125\nPrimary=Gun\n\
             [TTNK]\nStrength=300\nSpeed=6\nPrimary=Gun\n\
             [SAPC]\nStrength=300\nSpeed=6\nNaval=yes\nPassengers=12\n\
             [Gun]\nDamage=100\nROF=60\nRange=4\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,\
             100%,100%,100%,100%,100%,100%,100%\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n",
        );
        let mut beach = Beach::default();
        let mut found = None;
        for (tick, foe) in [first, then].into_iter().enumerate() {
            let foes: Vec<_> = (foe.iter())
                .map(|(code, x)| {
                    let class = if *code == "E2" { "infantry" } else { "vehicle" };
                    serde_json::json!({"id":"e","type":code,"category":class,"x":x,"y":5,
                        "health":100})
                })
                .collect();
            let v = serde_json::json!({"tick":600 + tick,"frame":9_600 + 16 * tick,"rally":[30,5],
                "units":[{"id":"m","type":"GGI","category":"infantry","x":at,"y":5,"health":100,
                    "capabilities":["march"]}],
                "actions":[],"neutralBuildings":[],"production":[],"terrain":[],"enemies":foes,
                "exploredTerrain":(0..12).map(|y| serde_json::json!({"x":0,"y":y,
                    "cells":format!("{}{}", "0".repeat(60), "2".repeat(10))})).collect::<Vec<_>>(),
                "buildings":[{"id":"h","type":"GACNST","category":"building","x":30,"y":5,
                    "health":100}]});
            let w = crate::world::World::read(&v).unwrap();
            let mut map = crate::geography::Geography::default();
            map.update(&w);
            let ids = crate::tracking::Registry::default().advance(&w, &book);
            let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
            intel.directive.opening = crate::campaign::Opening::Island;
            let switches: &[&str] = if on {
                &[]
            } else {
                &["--ablate", "beach-watch"]
            };
            let policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
                .unwrap()
                .policy;
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &map,
                book: &book,
                policy: Policy {
                    sealed: true,
                    ..policy
                },
            };
            let mut out = vec![];
            beach.plan(&t, &mut Activity::default(), &mut out);
            found = out.iter().find_map(|(_, o)| match o {
                Intent::Route(_, to, _) => Some(*to),
                _ => None,
            });
        }
        found
    }

    #[test]
    fn they_wait_in_front_of_the_house_that_the_boat_came_to() {
        let to = sent(50, Some(("TTNK", 20)), None, true).unwrap();
        assert!((26..30).contains(&to.0), "{to:?}");
        assert!(sent(50, Some(("SAPC", 20)), None, true).is_some());
        assert_eq!(
            sent(28, Some(("TTNK", 20)), None, true),
            None,
            "he is there"
        );
        assert_eq!(sent(50, Some(("TTNK", 20)), None, false), None);
    }

    #[test]
    fn nobody_is_posted_without_a_landing() {
        assert_eq!(sent(50, None, None, true), None);
        assert_eq!(sent(50, Some(("TTNK", 5)), None, true), None, "far away");
        let foot = sent(50, Some(("E2", 20)), None, true);
        assert_eq!(foot, None, "a pillbox deals with those");
    }

    #[test]
    fn whoever_sees_the_enemy_is_left_to_fight() {
        assert_eq!(sent(38, Some(("TTNK", 20)), Some(("TTNK", 26)), true), None);
        // The tank drives on, but the door stays where the boat came to.
        let to = sent(55, Some(("TTNK", 20)), Some(("TTNK", 36)), true).unwrap();
        assert!(to.0 < 30, "{to:?}");
    }

    #[test]
    fn a_swimmer_is_engaged_only_by_a_free_guard_at_a_live_dock() {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=VIRUS\n2=GHOST\n[VIRUS]\nStrength=100\nSpeed=4\nPrimary=Gun\n[GHOST]\nStrength=125\nSpeed=5\n[Gun]\nDamage=125\nRange=10\nROF=100\n[BuildingTypes]\n1=YAYARD\n[YAYARD]\nNaval=yes\nStrength=1500",
        );
        let mut v = serde_json::json!({"tick":310,"frame":4960,"maxOrdersPerStep":3,"rally":[20,8],
            "units":[{"id":"guard","type":"VIRUS","category":"infantry","x":14,"y":8}],
            "buildings":[{"id":"dock","type":"YAYARD","category":"building","x":16,"y":8}],
            "enemies":[{"id":"swimmer","type":"GHOST","category":"infantry","x":21,"y":8}],
            "production":[],"terrain":[],"exploredTerrain":[],"neutralBuildings":[],
            "actions":[{"id":"fire","kind":"attack","unit":"guard","target":"swimmer"}]});
        let guard = |v: &serde_json::Value, assigned: bool| {
            let w = crate::world::World::read(v).unwrap();
            let mut g = crate::geography::Geography::default();
            g.update(&w);
            let ids = crate::tracking::Registry::default().advance(&w, &book);
            let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
            intel.directive.country = crate::campaign::Country::Yuri;
            intel.directive.opening = crate::campaign::Opening::Island;
            let policy = Policy {
                mode: crate::options::MatchMode::NavalWar,
                ..Policy::default()
            };
            let t = Turn {
                w: &w,
                ids: &ids,
                map: &g,
                book: &book,
                intel: &intel,
                policy,
            };
            let mut a = Activity::default();
            if assigned {
                a.occupied.insert(ids.id(w.units[0]));
            }
            let mut out = vec![];
            Beach::default().plan(&t, &mut a, &mut out);
            crate::execute::resolve(&w, out)
        };
        assert_eq!(guard(&v, false), ["fire"]);
        assert!(guard(&v, true).is_empty());
        v["units"][0]["target"] = "swimmer".into();
        assert!(guard(&v, false).is_empty());
        v["units"][0]["target"] = serde_json::Value::Null;
        v["actions"][0]["id"] = "again".into();
        assert_eq!(guard(&v, false), ["again"]);
        // A second swimmer can bypass the yard on the far side of the base.
        v["units"].as_array_mut().unwrap().push(serde_json::json!(
            {"id":"rear","type":"VIRUS","category":"infantry","x":33,"y":8}
        ));
        v["enemies"].as_array_mut().unwrap().push(serde_json::json!(
            {"id":"second","type":"GHOST","category":"infantry","x":40,"y":8}
        ));
        v["actions"].as_array_mut().unwrap().push(serde_json::json!(
            {"id":"cover","kind":"attack","unit":"rear","target":"second"}
        ));
        let both = guard(&v, false);
        assert_eq!(both.len(), 2);
        assert!(both.iter().any(|id| id == "cover") && both.iter().any(|id| id == "again"));
        assert_eq!(guard(&v, true), ["cover"]);
        v["buildings"] = serde_json::json!([]);
        assert!(guard(&v, false).is_empty());
    }
}
