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
    p.recruits.is_some_and(|r| r <= 4)
        && p.foot.max(p.crowd) <= 8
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

pub(super) fn inspected<'a>(t: &'a Turn) -> Option<&'a Estimate> {
    let mut enemies = t.intel.knowledge.enemies.iter();
    let (owner, p) = enemies.next()?;
    (p.recruits.is_some()
        && enemies.next().is_none()
        && sole_rival(list(t.w.view, "players"), owner))
    .then_some(p)
}

pub(super) fn growth(t: &Turn) -> bool {
    if !adaptive(t) {
        return mechanical(t);
    }
    inspected(t).is_some_and(|p| light(p) && p.ships == 0)
}

pub(super) fn exposed(p: &Estimate) -> bool {
    light(p) && p.ships == 0 && p.guardians == 0 && p.ground_guns == 0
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

pub(super) fn drills(players: &[serde_json::Value]) -> bool {
    const SOVIET: [&str; 4] = ["Russians", "Confederation", "Africans", "Arabs"];
    players
        .iter()
        .any(|p| p["own"] == false && p["defeated"] != true && SOVIET.contains(&text(p, "country")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
                gather: muster::gathering(&t),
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
