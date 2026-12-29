//! Tactical responses to the observed build. The original controller and
//! country rules below are retained only for paired ablation.
use super::*;
use crate::memory::Estimate;
use ares_strategy::style::Style as Build;

pub(super) fn adaptive(t: &Turn) -> bool {
    t.policy.knobs.on("adaptive-opponent")
}

pub(super) fn flood(p: &Estimate) -> bool {
    p.foot.max(p.crowd) >= 12
        || p.recruits.is_some_and(|r| r >= 12)
        || p.style
            .as_ref()
            .is_some_and(|s| s.odds(Build::Flood) >= crate::memory::STYLE_SURE)
}

/// A low count in fog is inconclusive. Positive threats veto the opening
/// immediately, including when the style posterior has not caught up.
pub(super) fn light(p: &Estimate) -> bool {
    p.recruits.is_some_and(|r| r <= 4) && unopposed(p)
}

fn unopposed(p: &Estimate) -> bool {
    p.foot.max(p.crowd) <= 8
        && p.grounds <= 1
        && p.air == 0
        && p.ground_guns <= 1
        && p.pressure == 0
        && !flood(p)
        && p.style.as_ref().is_none_or(|s| {
            [Build::Armor, Build::Turtle, Build::Air]
                .iter()
                .all(|&k| s.odds(k) < crate::memory::STYLE_SURE)
        })
}

/// A single sighting is not proof of a duel. Match by owner so that a
/// defeated player's memory cannot justify a raid on a different base.
fn sole_rival(players: &[serde_json::Value], owner: &str) -> bool {
    let mut live = players
        .iter()
        .filter(|p| p["own"] == false && p["defeated"] != true);
    live.next()
        .is_some_and(|p| text(p, "name") == owner && !owner.is_empty())
        && live.next().is_none()
}

fn rival<'a>(t: &'a Turn) -> Option<&'a Estimate> {
    let mut enemies = t.intel.knowledge.enemies.iter();
    let (owner, p) = enemies.next()?;
    (enemies.next().is_none() && sole_rival(list(t.w.view, "players"), owner)).then_some(p)
}

pub(super) fn inspected<'a>(t: &'a Turn) -> Option<&'a Estimate> {
    rival(t).filter(|p| p.recruits.is_some())
}

/// Short-lived preferences. Only the usual production and wave planners
/// can spend credits, take units or issue orders. No extra persistent task.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Reply {
    #[default]
    Unknown,
    Hold {
        infantry: bool,
    },
    AntiFoot,
    AntiArmor,
    Probe,
    Grow,
}

impl Reply {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Hold { .. } => "hold",
            Self::AntiFoot => "anti-foot",
            Self::AntiArmor => "anti-armor",
            Self::Probe => "probe",
            Self::Grow => "grow",
        }
    }

    fn select(p: &Estimate) -> Self {
        let b = p.behavior;
        // An approaching tank must not switch the infantry wave back on
        // when it enters the home perimeter. Keep both defensive signals.
        if b.armor {
            return Self::AntiArmor;
        }
        if b.pressure {
            return Self::Hold {
                infantry: b.infantry,
            };
        }
        if b.infantry {
            return if b.staged {
                Self::Unknown
            } else {
                Self::AntiFoot
            };
        }
        // A fast positive sighting can veto the slow channel. It cannot
        // contradict a measured recruitment surge or erase remembered guns.
        if !unopposed(p) || p.ships > 0 || p.recruits.is_some_and(|r| r > 4) {
            return Self::Unknown;
        }
        // A forward barracks and a refinery say nothing about the goal
        // of the wave. Nor do miners in isolation establish a safe opening.
        let watched = b.light
            && b.site
                .zip(p.capital)
                .is_some_and(|(a, c)| a.d(c) <= 16 * 16);
        if watched && p.grounds == 0 && p.ground_guns == 0 && p.guardians == 0 {
            return if b.expansion { Self::Grow } else { Self::Probe };
        }
        Self::Unknown
    }

    pub(super) fn stops_wave(self) -> bool {
        matches!(self, Self::Hold { .. } | Self::AntiArmor)
    }
}

pub(super) fn early_rival<'a>(t: &'a Turn) -> Option<&'a Estimate> {
    if t.w.frame < t.policy.response_from || !adaptive(t) || !t.policy.knobs.on("early-response") {
        return None;
    }
    rival(t)
}

pub(crate) fn response(t: &Turn) -> Reply {
    early_rival(t).map_or(Reply::Unknown, Reply::select)
}

pub(super) fn growth(t: &Turn) -> bool {
    if !adaptive(t) {
        return mechanical(t);
    }
    match response(t) {
        Reply::Hold { .. } | Reply::AntiArmor | Reply::AntiFoot => false,
        Reply::Grow => true,
        Reply::Unknown | Reply::Probe => inspected(t).is_some_and(|p| light(p) && p.ships == 0),
    }
}

pub(super) fn exposed(p: &Estimate) -> bool {
    bare(p) && p.ships == 0
}

/// Whether a group can take the other shore, by what the first robot saw there.
/// A crowd that was met anywhere else ends the crossing as well.
pub(super) fn watched(t: &Turn) -> Option<bool> {
    let crowd = rival(t).is_some_and(flood);
    if crowd { Some(false) } else { t.intel.shore }
}

/// Nothing on land that stops a robot, whatever swims in front of it.
pub(super) fn bare(p: &Estimate) -> bool {
    light(p) && p.guardians == 0 && p.ground_guns == 0
}

/// Whether every rival still standing is run by the engine. The players' list
/// says so in public, and the belief about the rival's bank rests on it too.
pub(crate) fn mechanical(t: &Turn) -> bool {
    engine_run(list(t.w.view, "players"))
}

fn engine_run(players: &[serde_json::Value]) -> bool {
    let mut foes = players
        .iter()
        .filter(|p| p["own"] == false && p["defeated"] != true)
        .peekable();
    foes.peek().is_some() && foes.all(|p| p["human"] == false)
}

/// Whether such a house belongs to a side that trains conscripts. Its barracks
/// turns out one every 64 frames from the first minute on.
pub(crate) fn conscripts(t: &Turn) -> bool {
    mechanical(t) && drills(list(t.w.view, "players"))
}

/// Whether a living rival comes from a side that builds terror drones.
pub(crate) fn soviets(t: &Turn) -> bool {
    drills(list(t.w.view, "players"))
}

pub(super) fn drills(players: &[serde_json::Value]) -> bool {
    players
        .iter()
        .any(|p| p["own"] == false && p["defeated"] != true && soviet(text(p, "country")))
}

pub(crate) fn soviet(country: &str) -> bool {
    ["Russians", "Confederation", "Africans", "Arabs"].contains(&country)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_forward_plant_cannot_license_a_smaller_attack_on_the_capital() {
        let mut p = Estimate::default();
        p.behavior.light = true;
        p.behavior.site = Some(Cell(80, 20));
        assert_eq!(Reply::select(&p), Reply::Unknown, "unknown capital");
        p.capital = Some(Cell(97, 20));
        assert_eq!(Reply::select(&p), Reply::Unknown, "forward plant");
        p.capital = Some(Cell(96, 20));
        assert_eq!(Reply::select(&p), Reply::Probe, "near capital");
        p.behavior.expansion = true;
        assert_eq!(Reply::select(&p), Reply::Grow);
        p.behavior.light = false;
        assert_eq!(Reply::select(&p), Reply::Unknown, "miners alone");
        p.behavior.light = true;
        p.ground_guns = 1;
        assert_eq!(Reply::select(&p), Reply::Unknown, "remembered gun");
        p.ground_guns = 0;
        p.recruits = Some(5);
        assert_eq!(Reply::select(&p), Reply::Unknown, "new soldiers");
        p.recruits = Some(4);
        assert_eq!(Reply::select(&p), Reply::Grow, "inspection recovers");
    }

    #[test]
    fn the_defense_stays_armed_when_a_column_reaches_home() {
        let mut p = Estimate::default();
        p.behavior.infantry = true;
        assert_eq!(Reply::select(&p), Reply::AntiFoot);
        p.behavior.staged = true;
        assert_eq!(Reply::select(&p), Reply::Unknown);
        p.behavior.pressure = true;
        assert_eq!(Reply::select(&p), Reply::Hold { infantry: true });
        assert!(Reply::select(&p).stops_wave());
        p.behavior.armor = true;
        for near in [false, true, false] {
            p.behavior.pressure = near;
            assert_eq!(Reply::select(&p), Reply::AntiArmor, "near={near}");
            assert!(Reply::select(&p).stops_wave());
        }
        p.behavior = Default::default();
        assert!(!Reply::select(&p).stops_wave());
    }

    #[test]
    fn guns_release_the_build_budget_but_a_tank_column_also_stops_departure() {
        use crate::{
            geography::Geography, options::Options, rules::tests::compile, strategic::Intel,
            tracking::Registry,
        };
        let book = compile(
            "[InfantryTypes]\n4=E2\n[E2]\nCost=100\nStrength=125\nArmor=none\nSpeed=4\nPrimary=Gun",
        );
        let mut map = Geography::default();
        map.atlas.opposite = Some(Cell(45, 5));
        let view = json!({"tick":200,"frame":3200,"rally":[5,5],
            "players":[{"own":true,"name":"me"},{"own":false,"name":"foe"}],
            "units":[{"id":"man","type":"E2","category":"infantry","x":6,"y":5,"health":100}],
            "buildings":[],"enemies":[],"neutralBuildings":[],"actions":[],"production":[],
            "terrain":[],"exploredTerrain":[],"maxOrdersPerStep":64,
            "economy":{"credits":5000,"powerOutput":100,"powerDrain":20}});
        let w = World::read(&view).unwrap();
        let mut registry = Registry::default();
        let ids = registry.advance(&w, &book);
        for (args, stopped) in [
            ("", true),
            ("--ablate engine-storm", true),
            ("--ablate adaptive-opponent", false),
            ("--ablate early-response", false),
            ("--response-from 3201", false),
            ("--response-from 3200", true),
            ("--response-from 3199", true),
            ("--response-from 3200 --ablate early-response", false),
        ] {
            let policy = Options::parse(args.split_whitespace().map(Into::into))
                .unwrap()
                .policy;
            let mut intel = Intel::read(&w, &book, policy);
            for guns in [0, 1, 2, 3, 1] {
                intel
                    .knowledge
                    .enemies
                    .entry("foe".into())
                    .or_default()
                    .ground_guns = guns;
                let t = Turn {
                    w: &w,
                    map: &map,
                    ids: &ids,
                    book: &book,
                    intel: &intel,
                    policy,
                };
                assert_eq!(
                    crate::combat::Activity::default().gathering(&t) == 0,
                    stopped && guns >= 2,
                    "args={args} guns={guns}"
                );
                // Ordinary defenders may still attack if they have the firepower.
                assert!(muster::wave_opposition(&t, 16, 40, 10, 20).is_some());
            }
            let p = intel.knowledge.enemies.entry("foe".into()).or_default();
            p.ground_guns = 0;
            p.behavior.armor = true;
            p.behavior.pressure = true;
            p.grounds = 3;
            let turn = Turn {
                w: &w,
                map: &map,
                ids: &ids,
                book: &book,
                intel: &intel,
                policy,
            };
            assert_eq!(
                muster::wave_opposition(&turn, 16, 40, 10, 20).is_none(),
                stopped,
                "args={args}"
            );
            assert_eq!(
                crate::combat::Activity::default().gathering(&turn) == 0,
                stopped,
                "args={args}"
            );
        }
    }

    #[test]
    fn one_visible_opponent_does_not_make_a_duel() {
        let red = json!({"own":false,"name":"red"});
        let mut blue = json!({"own":false,"name":"blue"});
        assert!(!sole_rival(&[], "red"));
        assert!(!sole_rival(std::slice::from_ref(&red), "blue"));
        assert!(!sole_rival(&[red.clone(), blue.clone()], "red"));
        blue["defeated"] = json!(true);
        assert!(sole_rival(&[red, blue], "red"));
    }

    #[test]
    fn a_weak_shore_needs_eyes_and_stops_being_weak_at_first_contact() {
        let mut p = Estimate::default();
        assert!(!light(&p));
        p.recruits = Some(0);
        assert!(light(&p) && exposed(&p));
        p.ships = 1;
        assert!(!exposed(&p));
        p.ships = 0;
        p.guardians = 1;
        assert!(!exposed(&p));
        p.guardians = 0;
        p.ground_guns = 1;
        assert!(light(&p) && !exposed(&p));
        p.ground_guns = 0;
        p.crowd = 20;
        assert!(flood(&p) && !light(&p));
        p.crowd = 0;
        p.pressure = 1;
        assert!(!light(&p));
        p.pressure = 0;
        assert!(exposed(&p));
        p.recruits = Some(16);
        assert!(flood(&p) && !light(&p));
    }

    #[test]
    fn conscripts_come_from_soviet_houses_only() {
        let foe = |country: &str| json!({"own": false, "human": false, "country": country});
        let own = json!({"own": true, "human": true, "country": "Arabs"});
        assert!(drills(&[own.clone(), foe("Russians")]));
        assert!(!drills(&[own.clone(), foe("Americans")]));
        assert!(!drills(&[own.clone(), foe("YuriCountry")]));
        assert!(
            !drills(std::slice::from_ref(&own)),
            "the own side does not count"
        );
        let mut gone = foe("Arabs");
        gone["defeated"] = json!(true);
        assert!(!drills(&[own, gone, foe("French")]));
    }

    #[test]
    fn only_a_field_of_engine_houses_counts() {
        let own = json!({"own": true, "human": true});
        let engine = json!({"own": false, "human": false});
        let bot = json!({"own": false, "human": true});
        let gone = json!({"own": false, "human": true, "defeated": true});
        assert!(engine_run(&[own.clone(), engine.clone()]));
        assert!(!engine_run(&[own.clone(), bot.clone()]));
        assert!(!engine_run(&[own.clone(), engine.clone(), bot]));
        assert!(engine_run(&[own.clone(), engine, gone]));
        assert!(!engine_run(&[own]), "nobody is left to judge");
    }
    /// Feed the ordinary world, contacts, belief filter and opening rules.
    /// A scout sees the same base for a whole sampling interval.
    #[derive(Debug, PartialEq, Eq)]
    struct Response {
        rate: Option<u32>,
        save_for_industry: bool,
        early_crossing: bool,
        gather: usize,
        opposition: Option<i64>,
    }
    fn observe(human: bool, country: &str, growth: usize, watch: bool, legacy: bool) -> Response {
        use crate::{
            campaign::Opening, geography::Geography, memory::Memory, options::Options,
            rules::tests::compile, strategic::Intel, tracking::Registry,
        };
        let book = compile(
            "[BuildingTypes]\n3=NACNST\n4=NAHAND\n[NACNST]\nCost=3000\nStrength=1000\nArmor=wood\nConstructionYard=yes\n[NAHAND]\nFactory=InfantryType\nArmor=wood\nStrength=500\nCost=500\n[InfantryTypes]\n4=E2\n[E2]\nCost=100\nStrength=125\nArmor=none\nSpeed=4\nPrimary=Gun",
        );
        let args = if legacy {
            vec!["--ablate", "adaptive-opponent"]
        } else {
            vec![]
        };
        let mut policy = Options::parse(args.into_iter().map(Into::into))
            .unwrap()
            .policy;
        policy.sealed = true;
        policy.mode = crate::options::MatchMode::NavalWar;
        let mut memory = Memory::default();
        let mut map = Geography::default();
        map.atlas.opposite = Some(Cell(105, 5));
        let mut registry = Registry::default();
        let mut response = None;
        for step in 0..=4 {
            let frame = 3000 + step * 64;
            let mut enemies = vec![
                json!({"id":"hq","type":"NACNST","category":"building","owner":"foe","x":105,"y":5,"health":100}),
            ];
            if watch {
                enemies.push(json!({"id":"b","type":"NAHAND","category":"building","owner":"foe","x":103,"y":9,"health":100}));
            }
            for n in 0..(2 + growth * step) {
                enemies.push(json!({"id":format!("e{n}"),"type":"E2","category":"infantry","owner":"foe","x":100+n,"y":10,"health":100}));
            }
            let v = json!({"tick":frame/16,"frame":frame,"rally":[5,5],
                "players":[{"own":true,"name":"me","human":true},{"own":false,"name":"foe","country":country,"human":human}],
                "units":[{"id":"man","type":"E2","category":"infantry","x":6,"y":5,"health":100}],
                "buildings":[{"id":"y","type":"NACNST","category":"building","x":5,"y":5,"health":100}],
                "enemies":enemies,"neutralBuildings":[],"actions":[],"production":[],
                "terrain":[],"exploredTerrain":[],"maxOrdersPerStep":64,"economy":{"credits":5000,"powerOutput":100,"powerDrain":20}});
            let w = World::read(&v).unwrap();
            let mut intel = Intel::read(&w, &book, policy);
            memory.observe(&w, &map, &book, &mut intel, policy);
            intel.directive.opening = Opening::Island;
            let ids = registry.advance(&w, &book);
            let t = Turn {
                w: &w,
                map: &map,
                ids: &ids,
                book: &book,
                intel: &intel,
                policy,
            };
            if step == 4 && !legacy && !watch {
                assert_eq!(
                    muster::wave_opposition(&t, 16, 100, 10, 20),
                    None,
                    "long walk under fog"
                );
            }
            response = Some(Response {
                rate: intel.knowledge.enemies["foe"].recruits,
                save_for_industry: super::growth(&t),
                early_crossing: harbour::rush(&t),
                gather: crate::combat::Activity::default().gathering(&t),
                opposition: muster::wave_opposition(&t, 16, 64, 10, 20),
            });
        }
        response.unwrap()
    }

    #[test]
    fn equal_observations_lead_to_equal_orders_for_both_controller_types() {
        let light = Response {
            rate: Some(0),
            save_for_industry: true,
            early_crossing: true,
            gather: 42,
            opposition: Some(20),
        };
        let growing = Response {
            rate: Some(16),
            save_for_industry: false,
            early_crossing: false,
            gather: 0,
            opposition: Some(180),
        };
        for (human, country) in [
            (true, "Russians"),
            (false, "Russians"),
            (true, "French"),
            (false, "French"),
        ] {
            assert_eq!(
                observe(human, country, 0, true, false),
                light,
                "quiet {human} {country}"
            );
            assert_eq!(
                observe(human, country, 1, true, false),
                growing,
                "growing {human} {country}"
            );
        }
    }

    #[test]
    fn robots_visit_a_commanded_soviet_shore_unseen_until_guns_show_up() {
        let crosses =
            |country, growth, watch| observe(true, country, growth, watch, false).early_crossing;
        for country in ["Russians", "Arabs"] {
            assert!(crosses(country, 0, false), "{country}");
            assert!(crosses(country, 0, true), "{country}: nobody is at home");
            assert!(!crosses(country, 1, true), "{country}: a crowd gathers");
        }
        assert!(!crosses("French", 0, false), "tank hunters may wait there");
        assert!(!crosses("YuriCountry", 0, false));
    }

    #[test]
    fn incomplete_scouting_does_not_license_a_long_walk_or_landing() {
        let unseen = observe(false, "Americans", 0, false, false);
        assert_eq!(
            unseen,
            Response {
                rate: None,
                save_for_industry: false,
                early_crossing: false,
                gather: 0,
                opposition: Some(20)
            }
        );
        let old = observe(false, "Russians", 0, true, true);
        assert!(old.early_crossing && old.save_for_industry && old.opposition.is_none());
        let old = observe(true, "Russians", 0, true, true);
        assert!(!old.early_crossing && !old.save_for_industry && old.gather == 0);
    }
}
