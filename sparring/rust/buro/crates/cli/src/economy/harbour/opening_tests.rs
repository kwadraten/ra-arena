//! Contract between the production requests, the veto and the force that can leave.
use super::*;
use crate::options::{MatchMode, Options};
use serde_json::json;

struct Island<'a> {
    frame: u32,
    credits: i32,
    robots: usize,
    raiders: usize,
    surplus: i32,
    waits: bool,
    finale: Option<u32>,
    homes: &'a [&'a str],
    offer: Option<&'a str>,
    seen: Option<bool>,
    opposite: Option<Cell>,
    ablate: &'a [&'a str],
}

const READY: Island<'_> = Island {
    frame: 3_000,
    credits: 5_000,
    robots: 0,
    raiders: 0,
    surplus: 300,
    waits: false,
    finale: None,
    homes: &["GACNST", "GAPOWR", "GAPILE", "GAREFN", "CAOILD", "CAOILD"],
    offer: Some("GAAIRC"),
    seen: None,
    opposite: Some(Cell(120, 70)),
    ablate: &[],
};

impl Island<'_> {
    fn inspect(&self, check: impl FnOnce(&Turn)) {
        self.arranged(|_| {}, check)
    }

    fn arranged(&self, arrange: impl FnOnce(&mut Value), check: impl FnOnce(&Turn)) {
        let book = crate::rules::tests::compile(
            "[General]\nPrerequisiteTech=GATECH\n\
             [BuildingTypes]\n1=GACNST\n2=GAPOWR\n3=GAPILE\n4=GAREFN\n5=CAOILD\n6=GAWEAP\n\
             7=GAAIRC\n8=AMRADR\n9=GAROBO\n10=GAYARD\n11=GATECH\n[InfantryTypes]\n1=GHOST\n2=GGI\n[VehicleTypes]\n1=ROBO\n2=HTNK\n[HTNK]\nCost=900\nStrength=400\nArmor=heavy\nSpeed=5\nPrimary=Gun\n[Gun]\nRange=6\nROF=60\nDamage=90\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n\
             [GATECH]\nStrength=500\nCost=2000\nPower=-100\n\
             [GAYARD]\nStrength=1000\nNaval=yes\nFactory=UnitType\nCost=1000\n\
             [GACNST]\nConstructionYard=yes\nFactory=BuildingType\n[GAPOWR]\nPower=200\n\
             [GAPILE]\nFactory=InfantryType\n[GAREFN]\nRefinery=yes\nDockUnload=yes\nNumberOfDocks=1\n\
             [CAOILD]\nCapturable=yes\nProduceCashAmount=20\n[GAWEAP]\nFactory=UnitType\nPower=-25\n\
             [GAAIRC]\nRadar=yes\nPower=-50\n[AMRADR]\nRadar=yes\nPower=-50\n[GAROBO]\nPower=-100\nCost=600\n\
             [GGI]\nCost=400\nStrength=100\nSpeed=4\n[GHOST]\nCost=1000\n[ROBO]\nCost=600\n",
        );
        let houses: Vec<_> = self
            .homes
            .iter()
            .enumerate()
            .map(|(i, c)| {
                json!({"id":format!("b{i}"),"type":c,"category":"building",
                     "x":5,"y":5+3*i,"health":100})
            })
            .collect();
        let mut offers: Vec<_> = self
            .offer
            .iter()
            .map(|code| {
                json!({"id":"build","type":code,
                       "category":"building","kind":"produce"})
            })
            .collect();
        let units = (0..self.robots).map(|n|
            json!({"id": format!("tank-{n}"), "type":"ROBO","category":"vehicle","x":16,"y":7+n,"health":100})
        ).collect::<Vec<_>>();
        if self.offer == Some("GATECH") {
            offers
                .push(json!({"id":"power","type":"GAPOWR","category":"building","kind":"produce"}));
        }
        let raiders = (0..self.raiders).map(|i|
            json!({"id":format!("foe-{i}"),"owner":"foe","type":"HTNK","category":"vehicle","x":20+i,"y":15,"health":100})
        ).collect::<Vec<_>>();
        let mut v = json!({"tick":self.frame / 16,"frame":self.frame,"rally":[5,5],"units":units,
            "actions":offers,"buildings":houses,"neutralBuildings":[],"production":[],
            "enemies":raiders,"terrain":[],"players":[{"own":true,"name":"me","human":true},
                {"own":false,"name":"foe","country":"Arabs","human":true}],
            "economy":{"credits":self.credits,"powerOutput":400,"powerDrain":400-self.surplus}});
        arrange(&mut v);
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        map.atlas.opposite = self.opposite;
        map.atlas.finale = self.finale;
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let args = self
            .ablate
            .iter()
            .flat_map(|&key| ["--ablate".into(), key.into()]);
        let mut policy = Options::parse(args).unwrap().policy;
        policy.sealed = true;
        policy.mode = MatchMode::NavalWar;
        let mut intel = crate::strategic::Intel::read(&w, &book, policy);
        if self.raiders > 0 {
            crate::memory::Memory::default().observe(&w, &map, &book, &mut intel, policy);
        }
        intel.directive.opening = Opening::Island;
        intel.shore = self.seen;
        intel.lurker.waits = self.waits;
        check(&Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        });
    }
}

#[test]
fn a_remote_pump_cannot_consume_the_army_of_an_island_that_cannot_reach_it() {
    // The same armed contact beside a local base, a distant well or a
    // second factory. Only an actual route makes the well a local alarm.
    for (case, x, house, route, present, alarm) in [
        ("at the yard", 6, "CAOILD", false, true, true),
        ("islet", 65, "CAOILD", false, true, false),
        ("connected", 65, "CAOILD", true, true, true),
        ("route lost", 65, "CAOILD", false, true, false),
        ("local factory", 65, "GAWEAP", false, true, true),
        ("raider gone", 6, "CAOILD", false, false, false),
    ] {
        Island {
            raiders: usize::from(present),
            ..READY
        }
        .arranged(
            |v| {
                let row = &mut v["buildings"][4];
                row["type"] = json!(house);
                row["x"] = json!(x);
                row["y"] = json!(5);
                if present {
                    v["enemies"][0]["x"] = json!(x + 2);
                    v["enemies"][0]["y"] = json!(5);
                }
                if route {
                    v["terrain"] = json!(
                        (5..=x + 2)
                            .map(|i| json!({"x":i,"y":5,"kind":0}))
                            .collect::<Vec<_>>()
                    );
                }
            },
            |t| {
                let report = Assessment::default();
                assert_eq!(report.shore(t).landed, alarm, "{case} alarm");
                assert_eq!(
                    report.shore(t).armour,
                    usize::from(alarm),
                    "{case} anti-tank"
                );
                let mut m = Investment::default();
                m.imminent = true;
                assert_eq!(keeps(t, &m, &report, "HTNK"), alarm, "{case} budget");
            },
        );
    }
}

#[test]
fn a_crossing_requires_a_buyer_and_an_available_landing_commander() {
    let mut homes = READY.homes.to_vec();
    homes.extend(["GAWEAP", CONTROL]);
    for (id, off, enabled) in [
        ("ordinary", &[][..], true),
        ("no special units", &["specials"][..], false),
        ("no landing", &["sea-landing"][..], false),
        ("no robots", &["robot-tanks"][..], false),
        ("generic buyer", &["dolphins"][..], false),
        ("no island plan", &["sea-chain"][..], false),
        ("recovered", &[][..], true),
    ] {
        Island {
            homes: &homes,
            ablate: off,
            ..READY
        }
        .inspect(|t| {
            assert_eq!(rush(t), enabled, "campaign {id}");
            assert_eq!(hover_factory(t), enabled, "production {id}");
            let m = Investment::default();
            let prices = Assessment::default();
            let needs = requests(t, &m, &prices);
            assert_eq!(
                needs.iter().any(|(_, c)| c == ROBOT),
                enabled,
                "order {id}: {needs:?}"
            );
            if enabled {
                assert!(keeps(t, &m, &prices, ROBOT), "admission {id}");
            }
        });
    }
}

#[test]
fn a_spare_control_centre_must_fit_the_grid_and_stay_orderable_during_a_sweep() {
    for (id, robots, controls, surplus, ablate, reserve) in [
        ("too few", 3, 1, 160, &[][..], false),
        ("dark", 8, 1, 99, &[][..], false),
        ("covered", 8, 2, 160, &[][..], false),
        ("order", 8, 1, 100, &[][..], true),
        ("no backup", 8, 1, 160, &["spare-control"][..], false),
        ("rebuild", 8, 1, 120, &[][..], true),
    ] {
        let mut homes = READY.homes.to_vec();
        homes.extend(["GAWEAP", "GAAIRC"]);
        homes.extend(std::iter::repeat_n(CONTROL, controls));
        Island {
            frame: 14_400,
            homes: &homes,
            robots,
            surplus,
            credits: 1_200,
            ablate,
            finale: Some(14_000),
            offer: Some(CONTROL),
            ..READY
        }
        .inspect(|t| {
            let report = Assessment::default();
            let m = Investment::default();
            assert_eq!(report.fleet(t).spare, reserve, "protection {id}");
            let wanted = requests(t, &m, &report);
            assert_eq!(
                wanted.iter().any(|(_, c)| c == CONTROL),
                reserve,
                "bid {id}"
            );
            if reserve {
                assert!(keeps(t, &m, &report, CONTROL), "admission {id}");
                assert_eq!(weight(t, &m, &report, CONTROL), Some(9), "budget {id}");
            }
        });
    }
}

#[test]
fn a_sweeping_force_protects_its_link_only_while_it_can_order_and_land() {
    let mut homes = READY.homes.to_vec();
    homes.extend(["GAWEAP", "GAAIRC", CONTROL]);
    for (case, finale, off, offer, landing, protect) in [
        ("quiet", None, &[][..], Some(CONTROL), false, false),
        ("sweep", Some(14_000), &[], Some(CONTROL), false, true),
        (
            "locked",
            Some(14_000),
            &["sea-landing"],
            Some(CONTROL),
            false,
            false,
        ),
        ("withdrawn", Some(14_000), &[], None, false, false),
        ("sell only", Some(14_000), &[], Some(CONTROL), false, false),
        ("home first", Some(14_000), &[], Some(CONTROL), true, false),
        ("resumed", Some(14_000), &[], Some(CONTROL), false, true),
    ] {
        Island {
            homes: &homes,
            frame: 14_400,
            robots: 8,
            surplus: 100,
            credits: 1_200,
            ablate: off,
            finale,
            offer,
            raiders: usize::from(landing),
            ..READY
        }
        .arranged(
            |v| {
                if case == "sell only" {
                    v["actions"][0]["kind"] = json!("sell");
                }
                if landing {
                    v["enemies"][0]["x"] = json!(8);
                    v["enemies"][0]["y"] = json!(5);
                    v["actions"].as_array_mut().unwrap().push(
                        json!({"id":"defend","type":HUNTER,"kind":"produce","category":"infantry"}),
                    );
                }
            },
            |t| {
                let step = Activity::default();
                let report = &step.assessment;
                let m = Investment::default();
                let needs = report.requests(t, &m);
                assert_eq!(report.shore(t).overrun, landing, "{case} coast");
                assert_eq!(
                    needs.iter().any(|(_, c)| c == HUNTER),
                    landing,
                    "{case} guards {needs:?}"
                );
                assert_eq!(report.fleet(t).spare, protect, "{case} protection");
                assert_eq!(
                    needs.iter().any(|(_, c)| c == CONTROL),
                    protect,
                    "{case} requests {needs:?}"
                );
                let production = crate::production::Production::default();
                let mut bids = needs
                    .into_iter()
                    .map(Request::from_pair)
                    .collect::<Vec<_>>();
                let mut out = vec![];
                schedule::Offers::read(t.w, EconomyPolicy::read(&t.policy.knobs), &production)
                    .suggest(t, &m, &step, &Default::default(), &mut bids, &mut out);
                let selected = |code: &str| {
                    out.iter()
                        .any(|(_, q)| matches!(q, Offered(v) if v["type"] == code))
                };
                assert_eq!(selected(CONTROL), protect, "{case} schedule");
                assert_eq!(selected(HUNTER), landing, "{case} landing defence");
            },
        );
    }
}

#[test]
fn either_airfield_satisfies_the_radar_prerequisite_before_the_lab() {
    let mut harbours = READY.homes.to_vec();
    harbours.extend(["GAWEAP", CONTROL, YARD]);
    for field in ["AMRADR", "GAAIRC"] {
        for built in [false, true, false] {
            let mut homes = harbours.clone();
            if built {
                homes.push(field);
            }
            let next = if built { "GATECH" } else { field };
            Island {
                frame: 11_312,
                homes: &homes,
                offer: Some(next),
                ..READY
            }
            .inspect(|t| {
                let market = Investment::default();
                let report = Assessment::default();
                let orders = report.requests(t, &market);
                assert!(
                    orders.iter().any(|(_, c)| c == next),
                    "{field} built={built}: {orders:?}"
                );
                assert!(keeps(t, &market, &report, next), "{field} built={built}");
                assert_eq!(
                    keeps(t, &market, &report, field),
                    !built,
                    "{field} built={built}"
                );
            });
        }
    }
}

#[test]
fn a_lab_keeps_power_in_reserve_for_the_robots_and_the_next_missile_site() {
    let mut homes = READY.homes.to_vec();
    homes.extend(["GAWEAP", "GAAIRC", CONTROL, YARD]);
    for (id, surplus, robots, disabled, build) in [
        ("before site", 115, 8, &[][..], false),
        ("one short", 199, 2, &[][..], false),
        ("new plant", 200, 2, &[][..], true),
        ("no robots", 115, 0, &[][..], true),
        ("no reserve", 115, 8, &["robot-power"][..], true),
    ] {
        Island {
            frame: 11_312,
            homes: &homes,
            robots,
            surplus,
            offer: Some("GATECH"),
            ablate: disabled,
            ..READY
        }
        .inspect(|t| {
            assert_eq!(t.w.surplus, Some(surplus), "setup {id}");
            assert_eq!(t.book.kind("GATECH"), Kind::Lab, "catalog {id}");
            assert_eq!(missing(t), Some(Kind::Lab), "chain {id}");
            let report = Assessment::default();
            let m = Investment::default();
            assert_eq!(keeps(t, &m, &report, "GATECH"), build, "permit {id}");
            let issued = requests(t, &m, &report);
            assert_eq!(issued.iter().any(|(_, c)| c == "GATECH"), build, "ask {id}");
            if !build {
                assert!(issued.iter().any(|(_, c)| c == "GAPOWR"), "repair {id}");
                assert!(keeps(t, &m, &report, "GAPOWR"), "allow repair {id}");
            }
        });
    }
}

#[test]
fn a_sunk_yard_cannot_be_reordered_by_a_second_buyer_until_the_coast_clears() {
    let mut homes = READY.homes.to_vec();
    homes.extend(["GAWEAP", "GAAIRC", CONTROL]);
    for (id, waits, last, disabled, allow) in [
        ("available", false, None, &[][..], true),
        ("second loss", true, None, &[][..], false),
        ("no pause", true, None, &["yard-patience"][..], true),
        ("sweep", false, Some(20_000), &[][..], false),
        ("no robot", false, Some(20_000), &["robot-tanks"][..], true),
        ("recovery", false, None, &[][..], true),
    ] {
        Island {
            frame: 20_640,
            credits: 1_600,
            homes: &homes,
            waits,
            finale: last,
            ablate: disabled,
            offer: Some(YARD),
            ..READY
        }
        .inspect(|t| {
            let report = Assessment::default();
            let m = Investment::default();
            assert_eq!(t.book.kind(YARD), Kind::Dock, "setup {id}");
            assert_eq!(missing(t) == Some(Kind::Dock), allow, "request {id}");
            assert_eq!(keeps(t, &m, &report, YARD), allow, "veto {id}");
            if !allow {
                assert!(keeps(t, &m, &report, ROBOT), "factory {id}");
            }
        });
    }
}

#[test]
fn a_budget_and_its_landing_use_only_this_observations_control_centre() {
    for (frame, built, order) in [
        (4_160, false, CONTROL),
        (5_168, true, ROBOT),
        (5_200, false, CONTROL),
        (5_792, true, ROBOT),
    ] {
        let mut homes = READY.homes.to_vec();
        homes.extend(["GAWEAP", "GAAIRC"]);
        if built {
            homes.push(CONTROL);
        }
        Island {
            frame,
            homes: &homes,
            offer: Some(order),
            ..READY
        }
        .inspect(|t| {
            let step = Activity::default();
            let report = &step.assessment;
            let m = Investment::default();
            assert!(report.fleet.get().is_none(), "carried data into {frame}");
            let offers = requests(t, &m, report);
            assert_eq!(report.fleet.get().unwrap().control, built, "frame {frame}");
            let requested: Vec<_> = offers
                .iter()
                .map(|(_, c)| c.as_str())
                .filter(|c| [ROBOT, CONTROL].contains(c))
                .collect();
            assert_eq!(requested, [order], "frame {frame}, offers {offers:?}");
            assert!(keeps(t, &m, report, order), "vetoed at {frame}");
            assert_eq!(report.crowd(t), 0, "invented opponents at {frame}");
        });
    }
}

#[test]
fn wait_for_the_whole_group_only_with_confirmed_income_and_a_goal() {
    let no_second = &READY.homes[..5];
    for (id, home, goal, disabled, watch) in [
        ("funded", READY.homes, READY.opposite, &[][..], false),
        ("lost well", no_second, READY.opposite, &[][..], true),
        ("unlocated", READY.homes, None, &[][..], true),
        (
            "declined",
            READY.homes,
            READY.opposite,
            &["mass-landing"][..],
            true,
        ),
        (
            "no scout",
            no_second,
            READY.opposite,
            &["hover-scout"][..],
            false,
        ),
        ("recovered", READY.homes, READY.opposite, &[][..], false),
    ] {
        Island {
            homes: home,
            opposite: goal,
            ablate: disabled,
            seen: Some(false),
            ..READY
        }
        .inspect(|t| {
            assert_eq!(probes(t), watch, "probe {id}");
            assert_eq!(rush(t), !watch, "observation contract {id}");
            assert!(!raid(t), "no premature swimmer squad {id}");
        });
    }
}

#[test]
fn a_land_reservation_cannot_freeze_the_island_tech_chain() {
    for (case, raiders, ablate, hold) in [
        ("no chain", 5, &["sea-chain"][..], true),
        ("island buyer", 5, &[][..], false),
        ("chain released", 5, &["sea-chain"][..], true),
        ("no raiders", 0, &["sea-chain"][..], false),
    ] {
        Island {
            raiders,
            ablate,
            offer: Some("GATECH"),
            ..READY
        }
        .inspect(|t| {
            assert_eq!(
                armor::premature(t, &Assessment::default(), "GATECH"),
                hold,
                "{case}"
            );
        });
    }
}
