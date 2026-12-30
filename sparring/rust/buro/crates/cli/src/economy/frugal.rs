//! An opening that looks before it insures itself. Ten riflemen and a pillbox
//! cost as much as two workers. Bought blindly, they left four tanks against
//! nine at frame 11,000. A dog reaches the rival's yard by frame 3,700, and a
//! crowd of soldiers needs three thousand frames more for the way.
use super::*;
use crate::{investment::Investment, knowledge::BASIC_INFANTRY_CODES, production::Production};

/// Enough to stop engineers, dogs and a few scouts.
const PICKET: usize = 5;
/// Without news from the dog the usual insurance is bought from then on.
const NEWS: u32 = 4_200;
/// By then the usual rules know the rival.
const UNTIL: u32 = 7_000;
/// Soldiers of a rival who does not come with a crowd.
const HANDFUL: usize = 8;
/// On a shorter way a crowd arrives before the answer to it.
const FAR: i32 = 60;
/// On this one no crowd arrives while the yard is on its way.
const LONG: i32 = 90;
/// Workers that come before the second tank.
const HANDS: usize = 4;
/// Workers in the end, and the frame until which one of them still pays before
/// the first column comes. A worker earns 500 credits in 900 frames. A tank
/// army whose drivers earned a third more met four workers in every lost game.
const MANY: usize = 6;
const LATE: u32 = 8_500;
/// A factory, its first tank, two miners and a small repair margin.
const EQUIP: i32 = 6_000;

/// A Soviet barracks cannot deploy a row of Guardian GIs. Keep its short
/// range support affordable until the first armored column has left the bay.
/// All queues still bid through the usual pricing and admission pass.
pub(super) fn column(t: &Turn) -> bool {
    t.w.frame < 16_000
        && t.policy.style == Style::Balanced
        && t.policy.knobs.on("armor-output")
        && !crate::swarm::active(t)
        && !t.intel.directive.trade.active()
        && !t.map.atlas.oil_only
        && t.intel.directive.country.soviet()
        && crate::campaign::land_duel(t.w, t.policy)
        && !crate::campaign::rushing(t)
        && t.w.count(&["HTNK"]) < 8
}

/// A spent opening leaves one driver paying for several barracks. Fighting
/// can keep the army's estimated odds low even between waves. A second
/// worker pays for the next defence when the actual approaches are clear.
fn backfill(t: &Turn, m: &Investment) -> bool {
    m.active == 1
        && !m.imminent
        && m.recovering().is_none()
        && t.w.frame >= UNTIL
        && t.policy.style == Style::Balanced
        && t.policy.knobs.on("early-miner")
        && t.policy.knobs.get(P::EconomyIndustryMiners) >= 2
        && t.intel.directive.country.allied()
        && !t.map.atlas.oil_only
        && !t.intel.directive.trade.active()
        && !crate::swarm::active(t)
        && crate::campaign::land_duel(t.w, t.policy)
        && industry::lull(t)
        && industry::supports_pair(t, m, "CMIN")
}

/// A worker at the head holds the entire factory. Finish it even if a new
/// tank is already waiting behind it and the barracks could spend first.
pub(super) fn factory_weight(t: &Turn, m: &Investment, code: &str) -> Option<i32> {
    if code == "CMIN" && backfill(t, m) {
        // A fresh 1400-credit worker beats a new soldier at 500 / 8,
        // but leaves a near-complete soldier or an urgent scout in front.
        return Some(24);
    }
    if code == "CMIN" && !m.selling && !m.imminent && m.active < HANDS && establishing(t) {
        return Some(16);
    }
    if !matches!(code, "HARV" | "HTNK") || !column(t) || m.selling {
        return None;
    }
    match code {
        "HARV" if m.active < 5 => Some(16),
        "HTNK" => Some(12),
        _ => None,
    }
}

fn saves_for_factory(t: &Turn, m: &Investment, r: &Request) -> bool {
    if m.selling || m.imminent || t.w.cash.is_none_or(|c| c >= EQUIP) || !column(t) {
        return false;
    }
    let tanks = t.w.count(&["HTNK"]);
    let safe = t.intel.directive.local_pressure == 0;
    match r.code.as_str() {
        "DOG" => r.scout != crate::fronts::ScoutBid::Vacancy && safe && t.w.count(SCOUT) > 0,
        "E2" => safe && t.w.count(BASIC_INFANTRY_CODES) >= 3,
        "SHK" => crew_ready(t),
        "HARV" => m.active >= 5 && tanks < 6,
        "NAREFN" => {
            safe && tanks < 6
                && m.active >= 2
                && m.destination.is_none()
                && !t.w.ores.is_empty()
                && count_kind(t.w, t.book, Kind::Refinery) >= 2
                && t.w.cash.is_some_and(|c| c < 3500)
        }
        code @ "NALASR" => safe && m.landing_gun() != Some(code) && tanks < 4,
        "NARADR" | "NADEPT" => {
            safe && tanks < 4
                && t.intel
                    .knowledge
                    .contacts
                    .iter()
                    .all(|c| c.code != "DRON" && c.category != "aircraft")
        }
        _ => false,
    }
}

/// The barracks must not evict an engineer or another useful purchase for
/// a fourth short-range escort when admission would defer that escort.
pub(super) fn crew_ready(t: &Turn) -> bool {
    t.w.count(&["SHK"]) >= (1 + t.w.count(&["HTNK"])).min(4)
        && t.w.cash.is_some_and(|c| c < EQUIP)
        && t.intel.directive.local_pressure == 0
        && column(t)
}

#[derive(Clone, Copy, Debug, Default)]
struct Look {
    frame: u32,
    /// The rival's yard or a production building was seen.
    seen: bool,
    /// Cells to the rival.
    way: Option<i32>,
    crowd: usize,
    /// Fighting value close to home, other than single scouts.
    near: usize,
}

fn quiet(l: Look) -> bool {
    l.frame < if l.seen { UNTIL } else { NEWS } && l.way.is_some_and(|d| d >= FAR) && peaceful(l)
}

fn peaceful(l: Look) -> bool {
    l.crowd < HANDFUL && l.near < 3
}

/// The opening moved a yard for a richer ore field. This shortened the
/// measured walk to the other base while the barracks were going up. Once
/// actually on the pad, fund the worker before a blind wave. A failed
/// journey, a new alarm or the normal end of the opening releases the money.
pub(super) fn establishing(t: &Turn) -> bool {
    t.intel.directive.opening == crate::campaign::Opening::ForwardIndustry
        && t.intel.directive.country.allied()
        && t.policy.knobs.on("first-look")
        && t.w.frame < UNTIL
        && t.intel.directive.local_pressure == 0
        && !t.w.bases.is_empty()
        && t.map
            .atlas
            .heart
            .is_some_and(|(_, pad)| pad.d(t.w.home) <= 8 * 8)
        && usual(t)
        && {
            let observed = look(t);
            observed.way.is_some_and(|d| d >= 40) && peaceful(observed)
        }
}

fn look(t: &Turn) -> Look {
    let foes = &t.intel.knowledge.enemies;
    let p = t.intel.knowledge.primary();
    Look {
        frame: t.w.frame,
        seen: p.is_some_and(|p| p.capital.is_some() || p.production_seen),
        way: p
            .and_then(|p| p.capital)
            .or(t.map.atlas.opposite)
            .map(|q| q.d(t.w.home).isqrt()),
        crowd: foes.values().map(|p| p.foot.max(p.crowd)).sum(),
        near: t
            .intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy && !e.stats.building && e.danger > 0 && e.center().d(t.w.home) <= 30 * 30
            })
            .count(),
    }
}

/// Whether nothing speaks for an early attack. Houses of the engine are known
/// to send one, and at sea other rules hold.
pub(crate) fn calm(t: &Turn) -> bool {
    t.policy.knobs.on("first-look") && usual(t) && quiet(look(t))
}

/// Whether the yard may leave with a single tank although no dog came through.
/// In four matches an enemy dog stopped the scout, and the yard waited 2,500
/// frames for a second tank. Three of them were lost. The four that left at
/// once were won.
pub(crate) fn remote(t: &Turn) -> bool {
    t.policy.knobs.on("lone-march") && usual(t) && unreachable(look(t))
}

fn unreachable(l: Look) -> bool {
    l.frame < UNTIL && l.way.is_some_and(|d| d >= LONG) && peaceful(l)
}

fn usual(t: &Turn) -> bool {
    !t.policy.maritime()
        && !t.w.multiple_rivals()
        && !engine::mechanical(t)
        && !crate::campaign::rushing(t)
        && !matches!(
            engine::response(t),
            engine::Reply::Hold { .. } | engine::Reply::AntiFoot | engine::Reply::AntiArmor
        )
}

/// Purchases that wait for the news.
pub(super) fn defers(t: &Turn, m: &Investment, r: &Request) -> bool {
    if saves_for_factory(t, m, r) {
        return true;
    }
    let code = r.code.as_str();
    let man = BASIC_INFANTRY_CODES.contains(&code);
    let gun = t.w.offers.iter().any(|a| {
        a["kind"] == "produce" && text(a, "type") == code && text(a, "category") == "defense"
    });
    if !man && !gun
        || m.landing_gun() == Some(code)
        || crate::swarm::charging(t, code)
        || !(calm(t) || !m.imminent && !m.selling && establishing(t))
    {
        return false;
    }
    gun || t.w.count(BASIC_INFANTRY_CODES) + crate::shelters::crew(t) >= PICKET
}

/// Workers before tanks as long as nobody comes. The first tank leaves with
/// the yard, so it only waits for the second worker.
fn hands(tanks: usize, docks: usize) -> usize {
    if tanks == 0 { 2 } else { HANDS.min(2 * docks) }
}

/// Whether tanks far away are no reason to stop at four workers.
fn prospers(l: Look) -> bool {
    l.frame < LATE && l.way.is_some_and(|d| d >= FAR) && peaceful(l)
}

/// The number of workers up to which another one comes before the army.
pub(super) fn staff(t: &Turn) -> usize {
    let more = t.policy.knobs.on("more-hands")
        && t.policy.knobs.on("early-miner")
        && !t.policy.maritime()
        && !t.w.multiple_rivals()
        && !engine::mechanical(t)
        && !crate::campaign::rushing(t)
        && t.w.count(TANK) > 0
        && count_kind(t.w, t.book, Kind::Refinery) >= 2
        && prospers(look(t));
    if more && column(t) {
        5
    } else if more {
        MANY
    } else {
        HANDS
    }
}

pub(super) fn worker(t: &Turn, m: &Investment, p: &Production) -> bool {
    let docks = count_kind(t.w, t.book, Kind::Refinery);
    let staff = staff(t);
    let goal = if staff > HANDS {
        staff
    } else {
        hands(t.w.count(TANK), docks)
    };
    t.policy.knobs.on("early-miner")
        && !t.map.atlas.oil_only
        && !m.selling
        && docks > 0
        && !role_codes(t.book, Role::Miner)
            .iter()
            .any(|c| p.requested(c))
        && m.active < goal
        && (staff > HANDS
            || calm(t)
            || backfill(t, m)
            || !m.imminent && establishing(t)
            || !m.imminent && t.policy.knobs.on("first-look") && column(t) && prospers(look(t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_industry_funds_the_arrived_factory_and_releases_on_danger() {
        use crate::{
            campaign::{Country, Opening},
            combat::Activity,
            geography::Geography,
            options::{Options, Policy},
            rules::tests::compile,
            strategic::Intel,
            tracking::Registry,
        };
        use serde_json::json;

        let book = compile(
            "[BuildingTypes]\n1=GAREFN\n[VehicleTypes]\n1=CMIN\n[InfantryTypes]\n1=E1\n2=ADOG\n\
             [GAREFN]\nDockUnload=yes\nNumberOfDocks=1\n[CMIN]\nHarvester=yes\n\
             [E1]\nCost=200\nSpeed=4\nStrength=125\n[ADOG]\nCost=200\nSpeed=8\n",
        );
        for (name, distance, arrived, danger, ablate, save) in [
            ("already at pad", 55, true, 0, false, true),
            ("short walk", 39, true, 0, false, false),
            ("near limit", 40, true, 0, false, true),
            ("still at home", 55, false, 0, false, false),
            ("under attack", 55, true, 900, false, false),
            ("stood down", 55, true, 0, false, true),
            ("blind reserve off", 55, true, 0, true, false),
        ] {
            let mut g = Geography::default();
            g.atlas.opposite = Some(Cell(20 + distance, 20));
            g.atlas.heart = Some((
                Cell(25, 25),
                if arrived { Cell(20, 20) } else { Cell(65, 20) },
            ));
            let mut units = (0..PICKET)
                .map(|i| json!({"id":format!("u{i}"),"type":"E1","category":"infantry","x":21+i,"y":22}))
                .collect::<Vec<_>>();
            units.push(json!({"id":"worker","type":"CMIN","category":"vehicle","x":22,"y":20}));
            let view = json!({"tick":275,"frame":4400,"rally":[20,20],"units":units,
                "players":[{"own":true,"country":"Americans"},{"own":false,"human":true,"country":"Arabs"}],
                "buildings":[{"id":"ref","type":"GAREFN","category":"building","x":20,"y":20}],
                "actions":[{"id":"make","kind":"produce","category":"infantry","type":"E1"}],
                "production":[],"terrain":[],"neutralBuildings":[],"enemies":[],"economy":{"credits":2500}});
            let policy = Policy {
                short_game: Some(true),
                knobs: if ablate {
                    Options::parse(["--ablate", "first-look"].map(Into::into).to_vec())
                        .unwrap()
                        .policy
                        .knobs
                } else {
                    Policy::default().knobs
                },
                ..Policy::default()
            };
            let w = World::read(&view).unwrap();
            let ids = Registry::default().advance(&w, &book);
            let mut intel = Intel::read(&w, &book, policy);
            intel.directive.country = Country::America;
            intel.directive.opening = Opening::ForwardIndustry;
            intel.directive.local_pressure = danger;
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &g,
                book: &book,
                policy,
            };
            let mut m = Investment::default();
            m.active = 1;
            assert_eq!(
                defers(&t, &m, &Request::from_pair((220, "E1"))),
                save,
                "{name} infantry"
            );
            assert_eq!(
                worker(&t, &m, &Production::default()),
                save,
                "{name} worker"
            );
            assert_eq!(
                factory_weight(&t, &m, "CMIN"),
                save.then_some(16),
                "{name} queue"
            );
            assert_eq!(Activity::default().gathering(&t) == 0, save, "{name} wave");
            assert!(
                !defers(&t, &m, &Request::from_pair((220, "GGI"))),
                "{name} anti-armor squad"
            );
            m.imminent = true;
            assert_eq!(factory_weight(&t, &m, "CMIN"), None, "{name} emergency");
            assert!(
                !defers(&t, &m, &Request::from_pair((220, "E1"))),
                "{name} emergency"
            );
            m.imminent = false;
            m.active = HANDS;
            assert!(!worker(&t, &m, &Production::default()), "{name} staffed");
            assert_eq!(factory_weight(&t, &m, "CMIN"), None, "{name} staffed");
        }
    }

    #[test]
    fn delayed_factory_builds_its_worker_before_buying_more_patrols() {
        use crate::{
            campaign::Country,
            geography::Geography,
            options::{Options, Policy},
            rules::tests::compile,
            strategic::Intel,
            tracking::Registry,
        };
        use serde_json::json;
        let book = compile(
            "[BuildingTypes]\n1=NAREFN\n[VehicleTypes]\n1=HTNK\n2=HARV\n[InfantryTypes]\n1=E2\n2=DOG\n[NAREFN]\nDockUnload=yes\nNumberOfDocks=1\n[HARV]\nHarvester=yes\n[HTNK]\nCost=900\n",
        );
        let mut g = Geography::default();
        g.atlas.opposite = Some(Cell(110, 20));
        let p = Policy {
            short_game: Some(true),
            ..Policy::default()
        };
        for (ablate, cash, imminent, save, staff) in [
            (None, 2000, false, true, true),
            (None, EQUIP, false, false, true),
            (None, 2000, true, false, false),
            (Some("armor-output"), 2000, false, false, false),
            (Some("early-miner"), 2000, false, true, false),
        ] {
            let v = json!({"tick":275,"frame":4400,"rally":[20,20],"units":[
                {"id":"a","type":"HARV","category":"vehicle","x":20,"y":22},
                {"id":"d","type":"DOG","category":"infantry","x":26,"y":20},
                {"id":"b","type":"E2","category":"infantry","x":26,"y":23},
                {"id":"c","type":"E2","category":"infantry","x":26,"y":24},
                {"id":"e","type":"E2","category":"infantry","x":26,"y":25}],
                "players":[{"own":true,"country":"Russians"},{"own":false,"human":true,"country":"Arabs"}],
                "buildings":[{"id":"ref","type":"NAREFN","category":"building","x":19,"y":20}],
                "actions":[],"terrain":[],"neutralBuildings":[],"enemies":[],"production":[],
                "economy":{"credits":cash}});
            let policy = ablate.map_or(p, |k| Policy {
                knobs: Options::parse(["--ablate", k].map(Into::into).to_vec())
                    .unwrap()
                    .policy
                    .knobs,
                ..p
            });
            let w = World::read(&v).unwrap();
            let ids = Registry::default().advance(&w, &book);
            let mut intel = Intel::read(&w, &book, policy);
            intel.directive.country = Country::Russia;
            let t = Turn {
                w: &w,
                ids: &ids,
                map: &g,
                book: &book,
                intel: &intel,
                policy,
            };
            let mut m = Investment::default();
            m.active = 1;
            m.imminent = imminent;
            assert!(!calm(&t), "no news after the ordinary deadline");
            for code in ["DOG", "E2", "NALASR"] {
                assert_eq!(
                    defers(&t, &m, &Request::from_pair((220, code))),
                    save,
                    "{ablate:?}, {cash}, {imminent}, {code}"
                );
            }
            assert_eq!(
                worker(&t, &m, &Production::default()),
                staff,
                "{ablate:?}, {cash}, {imminent}"
            );
            m.active = 2;
            assert!(!worker(&t, &m, &Production::default()));
        }
    }

    #[test]
    fn the_factory_budget_tracks_actual_workers_and_releases_in_a_home_emergency() {
        use crate::{
            campaign::Country,
            geography::Geography,
            options::{Options, Policy},
            rules::tests::compile,
            strategic::Intel,
            tracking::Registry,
        };
        use serde_json::json;
        let book = compile(
            "[VehicleTypes]\n1=HTNK\n2=HARV\n[InfantryTypes]\n1=SHK\n[HARV]\nHarvester=yes\n[HTNK]\nCost=900\n[SHK]\nCost=500\n",
        );
        let g = Geography::default();
        let allowed = Policy {
            short_game: Some(true),
            ..Policy::default()
        };
        let disabled = Options::parse(["--ablate", "armor-output"].map(Into::into).to_vec())
            .unwrap()
            .policy;
        for (name, country, frame, policy, active) in [
            ("forming", Country::Russia, 9_000, allowed, true),
            ("late", Country::Russia, 16_000, allowed, false),
            ("allied", Country::America, 9_000, allowed, false),
            (
                "island",
                Country::Cuba,
                9_000,
                Policy {
                    sealed: true,
                    ..allowed
                },
                false,
            ),
            (
                "ablation",
                Country::Iraq,
                9_000,
                Policy {
                    knobs: disabled.knobs,
                    ..allowed
                },
                false,
            ),
            (
                "unknown room",
                Country::Russia,
                9_000,
                Policy::default(),
                false,
            ),
        ] {
            let v = json!({"tick":frame/16,"frame":frame,"rally":[10,20],"units":[
                {"id":"a","type":"HTNK","category":"vehicle","x":15,"y":25},
                {"id":"b","type":"SHK","category":"infantry","x":16,"y":23},
                {"id":"c","type":"SHK","category":"infantry","x":16,"y":24}],
                "players":[{"own":true,"country":"Russians"},{"own":false,"human":true,"country":"Arabs"}],
                "actions":[],"buildings":[],"terrain":[],"neutralBuildings":[],"enemies":[],"production":[],
                "economy":{"credits":850}});
            let w = World::read(&v).unwrap();
            let ids = Registry::default().advance(&w, &book);
            let mut intel = Intel::read(&w, &book, policy);
            intel.directive.country = country;
            let t = Turn {
                w: &w,
                ids: &ids,
                map: &g,
                book: &book,
                intel: &intel,
                policy,
            };
            let mut m = Investment::default();
            m.active = 4;
            assert_eq!(column(&t), active, "{name}");
            assert_eq!(crew_ready(&t), active, "{name} barracks");
            assert_eq!(
                factory_weight(&t, &m, "HARV"),
                active.then_some(16),
                "{name}"
            );
            assert_eq!(
                factory_weight(&t, &m, "HTNK"),
                active.then_some(12),
                "{name}"
            );
            assert!(
                !defers(&t, &m, &Request::from_pair((220, "HARV"))),
                "{name} worker missing"
            );
            m.active = 5;
            assert_eq!(factory_weight(&t, &m, "HARV"), None, "{name} staffed");
            assert_eq!(
                defers(&t, &m, &Request::from_pair((220, "HARV"))),
                active,
                "{name} excess"
            );
            for imminent in [false, true, false] {
                m.imminent = imminent;
                assert_eq!(
                    defers(&t, &m, &Request::from_pair((220, "SHK"))),
                    active && !imminent,
                    "{name} imminent {imminent}"
                );
                assert!(
                    !defers(&t, &m, &Request::from_pair((220, "HTNK"))),
                    "{name}"
                );
            }
        }
    }

    const FAR_AWAY: Look = Look {
        frame: 2_000,
        seen: false,
        way: Some(100),
        crowd: 2,
        near: 0,
    };

    #[test]
    fn a_distant_rival_with_a_handful_of_soldiers_is_no_reason_for_insurance() {
        assert!(quiet(FAR_AWAY));
        assert!(quiet(Look {
            frame: UNTIL - 1,
            seen: true,
            ..FAR_AWAY
        }));
    }

    #[test]
    fn on_a_long_way_the_yard_needs_no_news_to_leave() {
        // The dog did not come through, and its time is over.
        let silent = Look {
            frame: NEWS + 1_000,
            way: Some(LONG),
            ..FAR_AWAY
        };
        assert!(unreachable(silent) && !quiet(silent));
        for l in [
            Look {
                frame: UNTIL,
                ..silent
            },
            Look {
                way: Some(LONG - 1),
                ..silent
            },
            Look {
                way: None,
                ..silent
            },
            Look {
                crowd: HANDFUL,
                ..silent
            },
            Look { near: 3, ..silent },
        ] {
            assert!(!unreachable(l), "{l:?}");
        }
    }

    #[test]
    fn workers_come_until_the_last_that_pays() {
        let tanks_seen = Look {
            frame: LATE - 1,
            seen: true,
            ..FAR_AWAY
        };
        assert!(prospers(tanks_seen) && !quiet(tanks_seen));
        for l in [
            Look {
                frame: LATE,
                ..FAR_AWAY
            },
            Look {
                near: 3,
                ..FAR_AWAY
            },
            Look {
                crowd: HANDFUL,
                ..FAR_AWAY
            },
            Look {
                way: Some(FAR - 1),
                ..FAR_AWAY
            },
        ] {
            assert!(!prospers(l), "{l:?}");
        }
    }

    #[test]
    fn a_crowd_or_a_short_way_brings_the_usual_insurance_back() {
        assert!(!quiet(Look {
            crowd: HANDFUL,
            ..FAR_AWAY
        }));
        assert!(!quiet(Look {
            way: Some(FAR - 1),
            ..FAR_AWAY
        }));
        assert!(!quiet(Look {
            near: 3,
            ..FAR_AWAY
        }));
        assert!(!quiet(Look {
            way: None,
            ..FAR_AWAY
        }));
    }

    #[test]
    fn a_dog_that_never_arrives_does_not_leave_the_yard_open() {
        assert!(quiet(Look {
            frame: NEWS - 1,
            ..FAR_AWAY
        }));
        assert!(!quiet(Look {
            frame: NEWS,
            ..FAR_AWAY
        }));
        assert!(!quiet(Look {
            frame: UNTIL,
            seen: true,
            ..FAR_AWAY
        }));
    }

    #[test]
    fn the_first_tank_waits_for_one_worker_and_the_second_for_a_crew() {
        assert_eq!(hands(0, 1), 2);
        assert_eq!(hands(0, 2), 2, "the yard must leave");
        assert_eq!(hands(1, 1), 2, "one dock feeds two");
        assert_eq!(hands(1, 2), HANDS);
        assert_eq!(hands(3, 3), HANDS);
    }
}
