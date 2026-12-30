//! One Boomer carries both torpedoes and cruise missiles. The two ranges
//! barely touch. Keep the fleet together for contact, then open the range
//! against land targets and leave a launched salvo alone while it reloads.
use super::{bombard, fuse, spot::Watch, water};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    knowledge::YURI_LINKS as LINKS,
    rules::Kind,
    strategic::Target,
    world::{Cell, Object},
};

#[derive(Default)]
pub(super) struct Group {
    last: Option<u32>,
    /// Commitment to the crossing survives losses until the fleet
    /// sees an escort too large to approach or loses its last boat.
    sailing: bool,
}

fn rank(t: &Turn, code: &str) -> i32 {
    match t.book.kind(code) {
        Kind::ConYard => 800,
        Kind::Dock => 700,
        Kind::Factory => 580,
        Kind::Power => 450,
        Kind::Barracks => 400,
        Kind::Refinery => 350,
        _ => 200,
    }
}

/// Sight ends where the cruise missile's dead zone ends. A recent
/// sighting can survive the withdrawal into firing position. Seek a new
/// observation after a few salvos, even if the old cell is still dark.
fn remembered(t: &Turn, center: Cell) -> Option<Cell> {
    bombard::battery_memory(t)
        .filter(|c| t.book.kind(&c.code) != Kind::Dock)
        .max_by_key(|c| {
            (
                rank(t, &c.code) - center.d(c.cell).isqrt() * 5,
                c.seen,
                c.cell,
            )
        })
        .map(|c| fuse::middle(c.cell, &t.book.get(&c.code, &c.category, 0, None)))
}

fn group_center(boats: &[Object]) -> Cell {
    let sx = boats.iter().map(|u| u.pos.0).sum::<i32>();
    let sy = boats.iter().map(|u| u.pos.1).sum::<i32>();
    let n = boats.len().max(1) as i32;
    Cell(sx / n, sy / n)
}

/// Torpedoes are faster at sinking an enemy which several boats already
/// have in range. A lone scout does not drag the whole group off course.
fn focus<'a, 's>(t: &'s Turn<'_, 'a>, boats: &[Object], center: Cell) -> Option<&'s Target<'a>> {
    t.intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && !e.stats.air
                && !e.stats.building
                && (e.stats.naval || water(t.map, e.center()))
                && (boats.iter().any(|u| u.pos.d(e.center()) <= 64)
                    || e.stats.naval
                        && (center.d(e.center()) <= 20 * 20 || t.w.home.d(e.center()) <= 30 * 30))
        })
        .max_by_key(|e| {
            let at = e.center();
            let shots = boats.iter().filter(|u| u.pos.d(at) <= 7 * 7).count() as i32;
            let danger = match e.object.code {
                "DLPH" | "SUB" | "BSUB" | "SQD" | "DEST" => 350,
                "DRED" | "CARRIER" => 300,
                _ => 100,
            };
            (
                shots * 180 + danger - center.d(at).isqrt() * 14 - e.object.hp.unwrap_or(100),
                at,
            )
        })
}

/// A submarine which is already on the enemy shore cannot rescue the
/// yard in time. Leave that fight to the reinforcements. A ship that can
/// reach it with torpedoes still takes precedence over the shore.
fn intercept(here: Cell, foe: Cell, home: Cell, shore: Option<Cell>, waiting: bool) -> bool {
    here.d(foe) <= 10 * 10
        || if waiting {
            home.d(foe) <= 20 * 20
        } else {
            shore.is_none_or(|at| here.d(home) <= here.d(at))
        }
}

fn sail<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    goal: impl FnOnce() -> Cell,
    out: &mut Plan<'a>,
) -> bool {
    if !u.can("march") || !t.w.view["exploredTerrain"].is_array() {
        return false;
    }
    if u.raw["moving"] != true || t.w.frame.is_multiple_of(160) {
        let to = bombard::chart(t, u, goal());
        if u.pos.d(to) >= 2 && !u.moving_to(to) {
            out.push((206, Intent::Route(u, to, false)));
        }
    }
    true
}

fn muster<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    home: Cell,
    out: &mut Plan<'a>,
) -> (bool, &'static str) {
    (
        u.pos.d(home) < 100 || sail(t, u, || home, out),
        "boomer_muster",
    )
}

fn strike<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    base: Option<&Target<'a>>,
    at: Cell,
    gather: Option<Cell>,
    out: &mut Plan<'a>,
) -> (bool, &'static str) {
    let dock = base.is_some_and(|e| t.book.kind(e.object.code) == Kind::Dock);
    let hull = t.book.profile(u);
    let gun = if dock { hull.primary } else { hull.secondary };
    let engages = |e| {
        if dock && gather.is_none() {
            bombard::attack(t, u, e, out)
        } else {
            bombard::strike(t, u, e, gun, out)
        }
    };
    if base.is_some_and(engages)
        || !dock
            && gun.spawner
            && t.policy.knobs.on("blind-fire")
            && bombard::shell(t, u, at, gun, out)
    {
        return (true, "boomer_siege");
    }
    if let Some(home) = gather {
        return muster(t, u, home, out);
    }
    let station = || {
        let reach = (gun.range / buro_search::SCALE - if dock { 2 } else { 4 }).clamp(1, 32);
        bombard::position(t, u, at, gun, reach).unwrap_or_else(|| bombard::stand(u.pos, at, reach))
    };
    (sail(t, u, station, out), "boomer_approach")
}

impl Group {
    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        spot: &mut Watch,
    ) {
        if !t.policy.knobs.on("yuri-boomers") {
            return;
        }
        let now = t.w.frame;
        let boats = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| u.code == "BSUB" && super::available(**id, **u, a, out))
            .map(|(_, u)| *u)
            .take(24)
            .collect::<Vec<_>>();
        if self.last.is_none_or(|last| now <= last || now - last > 96) || boats.is_empty() {
            self.sailing = false;
        }
        self.last = Some(now);
        if boats.is_empty() {
            return;
        }
        let center = group_center(&boats);
        let sea = focus(t, &boats, center);
        let base = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && e.stats.building)
            .max_by_key(|e| {
                (
                    rank(t, e.object.code)
                        + (fuse::prize(t, e.object.code, e.center()) / 8).clamp(0, 1800) as i32
                        - center.d(e.center()).isqrt() * 5
                        - e.object.hp.unwrap_or(100),
                    e.center(),
                )
            });
        let aim = base
            .map(|e| fuse::middle(e.center(), &e.stats))
            .or_else(|| {
                boats
                    .iter()
                    .any(|u| u.can("fire_ground"))
                    .then(|| remembered(t, center))
                    .flatten()
            });
        // A captured building can keep the enemy coast in view long
        // after its escort has sunk the fleet. Let the survivors fire
        // in range, but gather replacements before crossing again.
        let yard = t.w.count(&[LINKS.naval]) > 0;
        let waiting = yard && boats.len() < 6 && {
            let own = boats
                .iter()
                .map(|u| {
                    i64::from(crate::valuation::strength(
                        t.book.profile(*u),
                        u.hp.unwrap_or(100),
                    ))
                })
                .sum();
            super::pack::regroup(t, own, !self.sailing).0
        };
        self.sailing = !waiting && (self.sailing || boats.len() >= 2 || now >= 7_200 || !yard);
        // Once the fleet is under way and all firing solutions have
        // expired, an empty ferry can return from oil duty for another
        // sweep. The watch still honours boarding and landing claims.
        if let Some(seat) = t.map.atlas.opposite {
            spot.assign(t, a, out, "YHVR", seat, |id| {
                t.ids.fresh(id) || self.sailing && aim.is_none()
            });
        }
        let home =
            t.w.bases
                .iter()
                .find(|o| o.code == LINKS.naval)
                .map_or(t.w.home, |o| o.pos);
        for u in boats {
            let id = t.ids.id(u);
            let (action, duty) =
                if let Some(e) = sea.filter(|e| intercept(u.pos, e.center(), home, aim, waiting)) {
                    (
                        bombard::torpedo(t, u, e, out) || sail(t, u, || e.center(), out),
                        "boomer_intercept",
                    )
                } else if let Some(at) = aim {
                    strike(t, u, base, at, waiting.then_some(home), out)
                } else if !self.sailing {
                    muster(t, u, home, out)
                } else if let Some(p) = t.map.atlas.opposite {
                    (sail(t, u, || p, out), "boomer_scout")
                } else {
                    continue;
                };
            if action {
                a.occupied.insert(id);
                a.events.push(duty);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        execute::resolve,
        geography::Geography,
        options::{Options, Policy},
        rules::tests::compile_art,
        strategic::Intel,
        tracking::Registry,
        world::World,
    };
    use serde_json::{Value, json};

    fn view() -> Value {
        json!({"tick":200,"frame":3200,"rally":[32,8],"maxOrdersPerStep":3,
            "buildings":[{"id":"dock","type":"YAYARD","category":"building","x":6,"y":8}],
            "units":[{"id":"boat","type":"BSUB","category":"naval","x":10,"y":8,
                "health":100,"capabilities":["march"]}],
            "actions":[{"id":"fire","kind":"attack","unit":"boat","target":"ship"}],
            "production":[],"terrain":[],"exploredTerrain":[],"neutralBuildings":[],
            "enemies":[{"id":"ship","type":"SUB","x":16,"y":8,"category":"naval","health":100}]})
    }

    fn tell(g: &mut Group, v: &Value, busy: bool, policy: Policy) -> Vec<String> {
        test_plan(
            g,
            v,
            busy,
            policy,
            None,
            &mut Registry::default(),
            &mut Watch::default(),
        )
    }
    fn test_plan(
        g: &mut Group,
        v: &Value,
        busy: bool,
        policy: Policy,
        seen: Option<u32>,
        registry: &mut Registry,
        spot: &mut Watch,
    ) -> Vec<String> {
        let book = compile_art(
            "[VehicleTypes]\n0=BSUB\n1=SUB\n2=YHVR\n[YHVR]\nStrength=300\nNaval=yes\nSpeed=6\nPassengers=12\n[BuildingTypes]\n0=YAYARD\n1=NACNST\n[BSUB]\nStrength=900\nNaval=yes\nSpeed=5\nPrimary=Torpedo\nSecondary=Missile\n[Torpedo]\nRange=7\nDamage=25\nROF=100\n[Missile]\nDamage=25\nRange=20\nMinimumRange=8\nSpawner=yes\nROF=50\n[SUB]\nStrength=500\nNaval=yes\nSpeed=4\n[YAYARD]\nNaval=yes\nFactory=UnitType\nStrength=1200\n[NACNST]\nConstructionYard=yes\nStrength=1100",
            "[NACNST]\nFoundation=4x4",
        );
        let policy = Policy {
            mode: crate::options::MatchMode::NavalWar,
            ..policy
        };
        let w = World::read(v).unwrap();
        let mut map = Geography::default();
        map.atlas.opposite = Some(Cell(65, 9));
        map.update(&w);
        let ids = registry.advance(&w, &book);
        let mut intel = Intel::read(&w, &book, policy);
        crate::memory::Memory::default().observe(&w, &map, &book, &mut intel, policy);
        intel.directive.opening = crate::campaign::Opening::Island;
        if let Some(frame) = seen {
            let mut c = crate::memory::Contact::house("NACNST", Cell(22, 8));
            c.seen = frame;
            c.quality = 60;
            intel.knowledge.contacts.push(c);
        }
        let t = Turn {
            w: &w,
            map: &map,
            ids: &ids,
            intel: &intel,
            book: &book,
            policy,
        };
        let mut tasks = Activity::default();
        if busy {
            tasks.occupied.insert(ids.id(w.units[0]));
        }
        let mut plan = vec![];
        g.plan(&t, &mut tasks, &mut plan, spot);
        resolve(&w, plan)
    }

    #[test]
    fn a_single_defender_reacts_once_and_waits_for_its_wing() {
        let mut group = Group::default();
        let mut v = view();
        assert_eq!(tell(&mut group, &v, false, Policy::default()), ["fire"]);
        v["units"][0]["target"] = "ship".into();
        v["frame"] = 3216.into();
        assert!(tell(&mut group, &v, false, Policy::default()).is_empty());
        v["enemies"] = json!([]);
        v["actions"] = json!([]);
        v["frame"] = 3232.into();
        assert!(tell(&mut group, &v, false, Policy::default()).is_empty());
        assert!(!group.sailing);
    }

    #[test]
    fn a_home_boat_uses_a_clear_ferry_shot_without_stealing_the_group_focus() {
        let mut v = view();
        v["exploredTerrain"] = json!([{"x":10,"y":8,"cells":"2222222"}]);
        v["enemies"].as_array_mut().unwrap().push(json!(
            {"id":"transport","type":"YHVR","category":"naval","x":13,"y":8,"health":100}
        ));
        let direct = v["actions"][0].clone();
        v["actions"] = json!([{"id":"save","kind":"attack","unit":"boat","target":"transport"}]);
        let orders = |v: &Value| tell(&mut Group::default(), v, false, Policy::default());
        assert_eq!(orders(&v), ["save"]);
        v["actions"].as_array_mut().unwrap().push(direct);
        assert_eq!(
            orders(&v),
            ["fire"],
            "a real shot at the submarine still takes priority"
        );
        v["actions"].as_array_mut().unwrap().pop();
        v["exploredTerrain"][0]["cells"] = json!("2202222");
        assert!(
            !orders(&v).iter().any(|o| o == "save"),
            "blocked by a headland"
        );
    }

    #[test]
    fn a_torpedo_changes_angle_only_at_a_confirmed_barrier() {
        let mut v = view();
        v["units"][0]["y"] = 9.into();
        v["enemies"][0]["x"] = 14.into();
        v["exploredTerrain"] = json!([{"x":10,"y":9,"cells":"iiiii"}]);
        let mut fleet = Group::default();
        assert_eq!(tell(&mut fleet, &v, false, Policy::default()), ["fire"]);
        v["exploredTerrain"]
            .as_array_mut()
            .unwrap()
            .push(json!({"x":10,"y":8,"cells":"ggggi"}));
        let off = Options::parse(["--ablate", "torpedo-angles"].map(Into::into))
            .unwrap()
            .policy;
        assert_eq!(tell(&mut fleet, &v, false, off), ["fire"]);
        v["units"][0]["target"] = "ship".into();
        assert_eq!(
            tell(&mut fleet, &v, false, Policy::default()),
            ["r:200:march:boat:13:9"]
        );
        v["units"][0]["x"] = 13.into();
        v["units"][0]["target"] = Value::Null;
        v["actions"][0]["id"] = "ready".into();
        assert_eq!(tell(&mut fleet, &v, false, Policy::default()), ["ready"]);
        v["units"][0]["x"] = 10.into();
        v["exploredTerrain"][0]["cells"] = "igggi".into();
        assert_eq!(
            tell(&mut fleet, &v, false, Policy::default()),
            ["ready"],
            "no observed station"
        );
    }

    #[test]
    fn a_swimmer_alone_does_not_recall_the_whole_fleet() {
        let mut g = Group::default();
        let mut v = view();
        v["enemies"][0]["type"] = "GHOST".into();
        v["enemies"][0]["category"] = "infantry".into();
        v["terrain"] = json!([{"x":16,"y":8,"kind":2},{"x":24,"y":8,"kind":2}]);
        assert_eq!(tell(&mut g, &v, false, Policy::default()), ["fire"]);
        v["enemies"][0]["x"] = 24.into();
        v["frame"] = 3216.into();
        assert!(tell(&mut g, &v, false, Policy::default()).is_empty());
        v["enemies"][0]["type"] = "SUB".into();
        v["enemies"][0]["category"] = "naval".into();
        v["frame"] = 3232.into();
        assert_eq!(tell(&mut g, &v, false, Policy::default()), ["fire"]);
    }

    #[test]
    fn only_nearby_attackers_call_the_bombardment_off() {
        let home = Cell(8, 8);
        let base = Cell(90, 8);
        let assault = Cell(74, 8);
        let raider = Cell(15, 8);
        assert!(!intercept(assault, raider, home, Some(base), false));
        assert!(intercept(home, raider, home, Some(base), false));
        assert!(intercept(assault, Cell(78, 8), home, Some(base), false));
        assert!(intercept(assault, raider, home, None, false));
        assert!(!intercept(home, Cell(78, 8), home, Some(base), true));
        assert!(intercept(home, raider, home, None, true));
        assert!(intercept(assault, Cell(78, 8), home, None, true));
    }

    #[test]
    fn arbitration_ablation_and_fresh_aliases() {
        let mut group = Group::default();
        let mut v = view();
        let off = Options::parse(["--ablate", "yuri-boomers"].map(Into::into))
            .unwrap()
            .policy;
        assert!(tell(&mut group, &v, false, off).is_empty());
        assert!(tell(&mut group, &v, true, Policy::default()).is_empty());
        v["maxOrdersPerStep"] = 0.into();
        assert!(tell(&mut group, &v, false, Policy::default()).is_empty());
        v["actions"][0]["id"] = "fresh".into();
        v["frame"] = 3216.into();
        v["maxOrdersPerStep"] = 1.into();
        assert_eq!(tell(&mut group, &v, false, Policy::default()), ["fresh"]);
    }
    #[test]
    fn a_late_replacement_can_search_alone_but_a_restart_regroups() {
        let mut group = Group::default();
        let mut v = view();
        v["enemies"] = json!([]);
        v["actions"] = json!([]);
        v["frame"] = 8000.into();
        assert!(!tell(&mut group, &v, false, Policy::default()).is_empty());
        assert!(group.sailing);
        v["frame"] = 3200.into();
        assert!(tell(&mut group, &v, false, Policy::default()).is_empty());
        assert!(!group.sailing);
    }

    #[test]
    fn a_sighted_shore_overrides_an_unreachable_cell_in_the_dark() {
        let mut group = Group::default();
        let mut v = view();
        v["frame"] = 8000.into();
        v["enemies"] = json!([]);
        v["actions"] = json!([]);
        v["terrain"] = json!([{"x":55,"y":9,"kind":2}]);
        assert_eq!(
            tell(&mut group, &v, false, Policy::default()),
            ["r:200:march:boat:55:9"]
        );
        v["units"][0]["x"] = 55.into();
        v["units"][0]["y"] = 9.into();
        v["frame"] = 8016.into();
        v["tick"] = 501.into();
        assert_eq!(
            tell(&mut group, &v, false, Policy::default()),
            ["r:501:march:boat:65:9"]
        );
    }

    #[test]
    fn a_confirmed_route_survives_the_refresh_but_an_interruption_retries() {
        let mut group = Group::default();
        let mut v = view();
        v["frame"] = 8000.into();
        v["enemies"] = json!([]);
        v["actions"] = json!([]);
        v["terrain"] = json!([{"x":55,"y":9,"kind":2}]);
        let u = &mut v["units"][0];
        u["moving"] = true.into();
        u["mission"] = "Move".into();
        u["destinationX"] = 55.into();
        u["destinationY"] = 9.into();
        assert!(tell(&mut group, &v, false, Policy::default()).is_empty());
        v["frame"] = 8016.into();
        v["tick"] = 501.into();
        v["units"][0]["moving"] = false.into();
        assert_eq!(
            tell(&mut group, &v, false, Policy::default()),
            ["r:501:march:boat:55:9"]
        );
    }

    #[test]
    fn an_entity_order_reaches_the_edge_but_a_coordinate_order_checks_its_cell() {
        let mut v = view();
        let mut g = Group::default();
        v["units"][0]["capabilities"] = json!(["march", "fire_ground"]);
        v["enemies"] =
            json!([{"id":"ship","type":"NACNST","category":"building","x":30,"y":8,"health":100}]);
        // Near edge exactly twenty cells away, 4x4 centre beyond range.
        assert_eq!(tell(&mut g, &v, false, Policy::default()), ["fire"]);
        v["frame"] = 3216.into();
        v["actions"] = json!([]);
        let orders = tell(&mut g, &v, false, Policy::default());
        assert!(
            orders.iter().all(|o| !o.contains(":fire_ground:")),
            "{orders:?}"
        );
        v["frame"] = 3232.into();
        v["units"][0]["x"] = 14.into();
        assert_eq!(
            tell(&mut g, &v, false, Policy::default()),
            ["r:200:fire_ground:boat:32:10"]
        );
    }

    #[test]
    fn backing_off_uses_a_recent_sighting_and_never_an_old_alias() {
        let mut v = view();
        v["enemies"] = json!([]);
        v["actions"] = json!([]);
        v["units"][0]["capabilities"] = json!(["march", "fire_ground"]);
        let run = |seen, off| {
            let policy = if off {
                Options::parse(["--ablate", "blind-fire"].map(Into::into))
                    .unwrap()
                    .policy
            } else {
                Policy::default()
            };
            test_plan(
                &mut Group::default(),
                &v,
                false,
                policy,
                Some(seen),
                &mut Registry::default(),
                &mut Watch::default(),
            )
        };
        assert!(run(0, false).is_empty());
        assert!(run(3000, true).is_empty());
        assert_eq!(run(3000, false), ["r:200:fire_ground:boat:24:10"]);
    }

    #[test]
    fn a_glimpse_of_the_settlement_starts_a_survey_of_its_surroundings() {
        let mut g = Group::default();
        let mut v = view();
        v["actions"] = json!([]);
        v["enemies"] = json!([]);
        v["units"].as_array_mut().unwrap().push(json!({"id":"skiff","type":"YHVR","occupants":0,"category":"vehicle","x":68,"y":10,"health":100,"capabilities":["march"]}));
        v["exploredTerrain"] = json!([{"x":65,"y":9,"cells":"g"}]);
        let orders = tell(&mut g, &v, false, Policy::default());
        assert_eq!(orders, ["r:200:march:skiff:64:9"]);
    }

    #[test]
    fn an_unloaded_spotter_retries_and_releases_when_passengers_arrive() {
        let mut g = Group::default();
        let mut registry = Registry::default();
        let mut spot = Watch::default();
        let mut v = view();
        v["actions"] = json!([]);
        v["enemies"] = json!([]);
        v["units"].as_array_mut().unwrap().push(json!({"id":"skiff","type":"YHVR","occupants":0,"category":"vehicle","x":7,"y":8,"health":100,"capabilities":["march"]}));
        v["maxOrdersPerStep"] = 0.into();
        let mut step = |v: &Value| {
            test_plan(
                &mut g,
                v,
                false,
                Policy::default(),
                None,
                &mut registry,
                &mut spot,
            )
        };
        assert!(step(&v).is_empty());
        v["tick"] = 201.into();
        v["frame"] = 3216.into();
        v["maxOrdersPerStep"] = 2.into();
        v["units"][1]["id"] = "fresh".into();
        assert_eq!(step(&v), ["r:201:march:fresh:65:9"]);
        v["tick"] = 202.into();
        v["frame"] = 3232.into();
        v["units"][1]["occupants"] = 1.into();
        assert!(step(&v).is_empty());
        v["tick"] = 203.into();
        v["frame"] = 3248.into();
        v["units"][1]["occupants"] = 0.into();
        assert!(step(&v).is_empty());
        let mut boat = v["units"][0].clone();
        boat["id"] = "second".into();
        boat["x"] = 11.into();
        v["units"].as_array_mut().unwrap().push(boat);
        v["frame"] = 3264.into();
        v["tick"] = 204.into();
        let orders = step(&v);
        assert_eq!(orders.len(), 2);
        assert!(!orders.iter().any(|o| o.contains(":fresh:")));
        v["maxOrdersPerStep"] = 3.into();
        v["frame"] = 3280.into();
        v["tick"] = 205.into();
        let orders = step(&v);
        assert!(
            orders.iter().any(|o| o == "r:205:march:fresh:65:9"),
            "the ferry retries after the fleet used both slots: {orders:?}"
        );
    }

    #[test]
    fn a_large_escort_waits_for_reinforcements_only_if_the_yard_can_help() {
        let mut v = view();
        v["frame"] = 8000.into();
        v["tick"] = 500.into();
        v["actions"] = json!([]);
        v["enemies"] = json!(
            (0..10)
                .map(|i| json!({
                    "id": format!("sub{i}"), "x": 55+i, "y": 9, "owner": "red",
                    "type": "SUB", "category": "naval", "health": 100
                }))
                .collect::<Vec<_>>()
        );
        let mut fleet = Group::default();
        let orders = tell(&mut fleet, &v, false, Policy::default());
        assert!(orders.is_empty() && !fleet.sailing, "{orders:?}");
        v["enemies"].as_array_mut().unwrap().push(json!({
            "id": "yard", "x": 65, "y": 9, "owner": "red",
            "type":"NACNST", "category":"building", "health":100
        }));
        v["actions"] = json!([{"id":"salvo","unit":"boat","kind":"attack","target":"yard"}]);
        assert!(
            tell(&mut fleet, &v, false, Policy::default()).is_empty(),
            "a distant sighting does not send a lone replacement across"
        );
        v["enemies"][10]["x"] = 24.into();
        assert_eq!(
            tell(&mut fleet, &v, false, Policy::default()),
            ["salvo"],
            "a ship in range still fires"
        );
        assert!(!fleet.sailing);
        v["enemies"][10]["x"] = 65.into();
        let off = Options::parse(["--ablate", "pack-muster"].map(Into::into))
            .unwrap()
            .policy;
        assert!(!tell(&mut fleet, &v, false, off).is_empty());
        v["buildings"] = json!([]);
        assert!(!tell(&mut fleet, &v, false, Policy::default()).is_empty());
    }
}
