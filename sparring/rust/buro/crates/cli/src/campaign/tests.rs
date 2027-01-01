use super::*;
fn after_loss(assets: &[&str], credits: i32, army: usize, hp: i32) -> Phase {
    let buildings = assets
        .iter()
        .enumerate()
        .map(|(i, c)| json!({"type":c,"id":format!("b{i}"),"x":3+i,"y":2,"health":hp}))
        .collect::<Vec<_>>();
    let units = (0..army)
        .map(|i| json!({"id":format!("u{i}"),"type":"HTNK","x":i+4,"y":5}))
        .collect::<Vec<_>>();
    let v = json!({"tick":1000,"frame":16000,"rally":[8,7],"units":units,"buildings":buildings,
        "actions":[],"production":[],"terrain":[],"enemies":[],"neutralBuildings":[],"economy":{"credits":credits}});
    let w = World::read(&v).unwrap();
    let b = crate::rules::tests::compile(
        "[VehicleTypes]\n12=HTNK\n[HTNK]\nSpeed=6\nCost=900\nPrimary=Gun\n",
    );
    let policy = Policy::default();
    let intel = Intel::read(&w, &b, policy);
    Director::default()
        .decide(&w, &Geography::default(), &b, &intel, policy)
        .phase
}
#[test]
fn existing_funded_lines_outlive_their_construction_yard() {
    assert_eq!(after_loss(&["NAWEAP"], 3000, 3, 100), Phase::Regroup);
    assert_eq!(after_loss(&["NAWEAP"], 3000, 6, 100), Phase::Advance);
    assert_eq!(after_loss(&["NAWEAP"], 3000, 6, 50), Phase::Contain);
    assert_eq!(after_loss(&["NAHAND", "CAOILD"], 0, 1, 100), Phase::Regroup);
    assert_eq!(
        after_loss(&["NAWEAP", "NADEPT"], 3000, 6, 100),
        Phase::Rebuild
    );
    assert_eq!(after_loss(&["NAWEAP"], 0, 2, 100), Phase::Finish);
    assert_eq!(after_loss(&[], 3000, 2, 100), Phase::Finish);
}

fn view(home: Cell, opponent: &str) -> Value {
    json!({"tick":0,"frame":0,"rally":[home.0,home.1],"units":[],
        "buildings":[{"id":"y","type":"NACNST","category":"building","x":home.0,"y":home.1}],
        "actions":[],"production":[],"terrain":[],"enemies":[],"neutralBuildings":[],
        "players":[{"name":"us","own":true,"country":"Americans"},
            {"name":"foe","own":false,"country":opponent}]})
}
fn board(opposite: Option<Cell>, oil: &[Cell]) -> Geography {
    let mut g = Geography::default();
    g.atlas.opposite = opposite;
    g.atlas.sites = oil
        .iter()
        .map(|&p| (crate::knowledge::OIL_DEFAULT.to_owned(), p))
        .collect();
    g
}
fn policy(style: Style, tunes: &[(&str, i32)]) -> Policy {
    let mut policy = Policy {
        style,
        ..Default::default()
    };
    for &(name, value) in tunes {
        policy.knobs.params.set(name, value).unwrap();
    }
    policy
}
fn decide_opening(
    home: Cell,
    opposite: Option<Cell>,
    oil: &[Cell],
    nation: Country,
    style: Style,
    tunes: &[(&str, i32)],
) -> Opening {
    let v = view(home, "Americans");
    let w = World::read(&v).unwrap();
    let g = board(opposite, oil);
    opening(&w, &g, policy(style, tunes), nation)
}

#[test]
fn opening_defaults_reproduce_policy_thresholds() {
    type Case = (
        &'static str,
        Option<Cell>,
        Vec<Cell>,
        Style,
        Country,
        Opening,
    );
    let home = Cell(10, 10);
    let cases: Vec<Case> = vec![
        (
            "pressure_inside_3600",
            Some(Cell(70, 10)),
            vec![],
            Style::Pressure,
            Country::America,
            Opening::Infiltration,
        ),
        (
            "pressure_outside_3600",
            Some(Cell(71, 10)),
            vec![],
            Style::Pressure,
            Country::America,
            Opening::Factory,
        ),
        (
            "economy_oil_in_radius",
            None,
            vec![Cell(40, 10)],
            Style::Economy,
            Country::America,
            Opening::Oil,
        ),
        (
            "economy_oil_outside_radius",
            None,
            vec![Cell(41, 10)],
            Style::Economy,
            Country::America,
            Opening::Industry,
        ),
        (
            "france_strongpoint_inside_2500",
            Some(Cell(58, 10)),
            vec![],
            Style::Balanced,
            Country::France,
            Opening::Strongpoint,
        ),
        (
            "korea_airfield_at_1600",
            Some(Cell(50, 10)),
            vec![],
            Style::Balanced,
            Country::Korea,
            Opening::Airfield,
        ),
        (
            "close_infiltration_inside_2100",
            Some(Cell(46, 10)),
            vec![],
            Style::Balanced,
            Country::America,
            Opening::Infiltration,
        ),
        (
            "far_industry_at_5184",
            Some(Cell(82, 10)),
            vec![],
            Style::Balanced,
            Country::America,
            Opening::Industry,
        ),
        (
            "mid_distance_factory",
            Some(Cell(56, 10)),
            vec![],
            Style::Balanced,
            Country::America,
            Opening::Factory,
        ),
    ];
    for (id, opposite, oil, style, nation, expected) in cases {
        assert_eq!(
            decide_opening(home, opposite, &oil, nation, style, &[]),
            expected,
            "scene {id}"
        );
    }
}

#[test]
fn opening_parameters_change_only_their_own_decision() {
    type Case = (
        &'static str,
        Option<Cell>,
        &'static str,
        i32,
        Style,
        Country,
        Opening,
        Opening,
    );
    let home = Cell(10, 10);
    let cases: Vec<Case> = vec![
        (
            "pressure_distance",
            Some(Cell(58, 10)),
            "campaign.opening_pressure_distance",
            1000,
            Style::Pressure,
            Country::America,
            Opening::Infiltration,
            Opening::Factory,
        ),
        (
            "france_strongpoint",
            Some(Cell(58, 10)),
            "campaign.opening_france_strongpoint_distance",
            1000,
            Style::Balanced,
            Country::France,
            Opening::Strongpoint,
            Opening::Factory,
        ),
        (
            "korea_airfield",
            Some(Cell(58, 10)),
            "campaign.opening_korea_airfield_distance",
            3000,
            Style::Balanced,
            Country::Korea,
            Opening::Airfield,
            Opening::Factory,
        ),
        (
            "close_infiltration",
            Some(Cell(50, 10)),
            "campaign.opening_close_infiltration_distance",
            1000,
            Style::Balanced,
            Country::America,
            Opening::Infiltration,
            Opening::Factory,
        ),
        (
            "far_industry",
            Some(Cell(82, 10)),
            "campaign.opening_far_industry_distance",
            6000,
            Style::Balanced,
            Country::America,
            Opening::Industry,
            Opening::Factory,
        ),
        (
            "oil_radius",
            None,
            "campaign.opening_oil_radius",
            899,
            Style::Balanced,
            Country::America,
            Opening::Oil,
            Opening::Factory,
        ),
    ];
    for (id, opposite, name, value, style, nation, default, tuned) in cases {
        let oil = if id == "oil_radius" {
            vec![Cell(40, 10)]
        } else {
            vec![]
        };
        assert_eq!(
            decide_opening(home, opposite, &oil, nation, style, &[]),
            default,
            "scene {id} default"
        );
        assert_eq!(
            decide_opening(home, opposite, &oil, nation, style, &[(name, value)]),
            tuned,
            "scene {id} tuned"
        );
    }
}

#[test]
fn only_an_eligible_industrial_column_can_take_a_longer_initial_route() {
    use crate::{options::Options, playbook::Playbook};
    let mut book = Playbook::default();
    book.announce(&json!({"map":{"name":"XMP32S8.MAP"},"initialOptions":{"unitCount":0}}));
    book.brief = true;
    let midway = Some((Cell(92, 125), Cell(79, 122)));
    let middle = Some((Cell(93, 89), Cell(83, 96)));
    for (case, expected) in [
        ("alone", middle),
        ("allied", middle),
        ("mobile", middle),
        ("mobile disabled", midway),
        ("normal", midway),
        ("unknown", midway),
        ("no stop", None),
        ("too far", Some((Cell(139, 136), Cell(148, 140)))),
        ("deployed", midway),
        ("unlisted", None),
        ("no cash", midway),
        ("disabled", midway),
        ("retry", middle),
    ] {
        let start = match case {
            "too far" => Cell(119, 152),
            "unlisted" => Cell(75, 75),
            _ => Cell(87, 157),
        };
        book.halfway = case != "no stop";
        let mut v = view(start, "Arabs");
        let (country, mcv) = match case {
            "unknown" => ("neutral", "SMCV"),
            "allied" => ("French", "AMCV"),
            "mobile" | "mobile disabled" => ("YuriCountry", "PCV"),
            _ => ("Russians", "SMCV"),
        };
        v["players"][0]["country"] = country.into();
        v["players"][1]["human"] = true.into();
        v["units"] = json!([{"id":"u","type":mcv,"x":start.0,"y":start.1,"category":"vehicle"}]);
        if case != "deployed" {
            v["buildings"] = json!([]);
        }
        v["economy"] = json!({"credits":if case=="no cash" {8500}else{10000}});
        let mut p = Policy {
            short_game: Some(true),
            redeploy: Some(true),
            ..Default::default()
        };
        if let Some(key) = match case {
            "normal" => Some("forward-industry"),
            "disabled" => Some("camp-range"),
            "mobile disabled" => Some("yuri-economy"),
            _ => None,
        } {
            p.knobs = Options::parse(["--ablate", key].map(Into::into))
                .unwrap()
                .policy
                .knobs;
        }
        let w = World::read(&v).unwrap();
        assert_eq!(
            field_route(&w, &Geography::default(), p, &book),
            expected,
            "{case}"
        );
    }
}

#[test]
fn land_planning_is_available_to_either_controller_and_respects_the_room() {
    let policy = Policy {
        short_game: Some(true),
        ..Default::default()
    };
    for (country, soviet) in [
        ("Arabs", true),
        ("Americans", false),
        ("YuriCountry", false),
    ] {
        for human in [Some(false), Some(true), None] {
            let mut v = view(Cell(20, 30), country);
            v["players"][1]["human"] = json!(human);
            let w = World::read(&v).unwrap();
            assert!(land_rival(&w, policy).is_some(), "{country} {human:?}");
            assert_eq!(land_duel(&w, policy), soviet, "{country} {human:?}");
            assert!(
                land_rival(
                    &w,
                    Policy {
                        short_game: Some(false),
                        ..policy
                    }
                )
                .is_none()
            );
            v["players"][1]["defeated"] = json!(true);
            assert!(land_rival(&World::read(&v).unwrap(), policy).is_none());
        }
    }
}
#[test]
fn forward_industry_takes_only_a_reachable_booked_first_camp() {
    use crate::options::{MatchMode, Options};
    let mut v = view(Cell(20, 30), "Arabs");
    v["players"][1]["human"] = json!(true);
    v["players"][0]["country"] = json!("Russians");
    v["units"] = json!([{"id":"u","type":"SMCV","x":20,"y":30,"category":"vehicle"}]);
    v["buildings"] = json!([]);
    v["economy"] = json!({"credits":10000});
    let p = Policy {
        short_game: Some(true),
        redeploy: Some(true),
        ..Policy::default()
    };
    let w = World::read(&v).unwrap();
    let choose = |d: i32, gap: i32, p: Policy, c| {
        let mut map = Geography::default();
        map.atlas.heart = Some((Cell(20 + d, 30 + gap), Cell(20 + d, 30)));
        opening(&w, &map, p, c) == Opening::ForwardIndustry
    };
    for (d, gap, expected) in [
        (17, 8, false),
        (18, 8, true),
        (64, 16, true),
        (65, 8, false),
        (38, 17, false),
    ] {
        assert_eq!(
            choose(d, gap, p, Country::Russia),
            expected,
            "distance {d}, field gap {gap}"
        );
    }
    assert!(choose(50, 8, p, Country::Yuri));
    assert!(!choose(50, 8, p, Country::Unknown));
    let off = Options::parse(["--ablate", "yuri-economy"].map(Into::into))
        .unwrap()
        .policy;
    let off = Policy {
        knobs: off.knobs,
        ..p
    };
    assert!(!choose(50, 8, off, Country::Yuri));
    assert!(choose(50, 8, p, Country::America));
    for other in [
        Policy {
            mode: MatchMode::NavalWar,
            ..p
        },
        Policy { sealed: true, ..p },
        Policy {
            style: Style::Control,
            ..p
        },
        Policy {
            short_game: None,
            ..p
        },
        Policy {
            redeploy: Some(false),
            ..p
        },
    ] {
        assert!(!choose(50, 8, other, Country::Russia));
    }
    for name in [
        "forward-industry",
        "field-race",
        "opening-mcv",
        "expansion",
        "map-book",
        "fronts",
        "campaign-search",
    ] {
        let disabled = Options::parse(["--ablate", name].map(Into::into).to_vec())
            .unwrap()
            .policy;
        assert!(
            !choose(
                50,
                8,
                Policy {
                    knobs: disabled.knobs,
                    ..p
                },
                Country::Russia
            ),
            "{name}"
        );
    }
}
