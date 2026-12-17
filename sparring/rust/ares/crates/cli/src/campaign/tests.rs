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
