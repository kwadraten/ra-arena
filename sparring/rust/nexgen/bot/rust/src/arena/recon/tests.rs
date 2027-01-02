use super::*;

fn open_board() -> Terrain {
    let mut t = Terrain::default();
    let rows = (5..=40).map(|y| [y, 5, 56, 67, 1]).collect::<Vec<_>>();
    t.install(&json!({"rows":rows})).unwrap();
    t
}

fn reveal(t: &mut Terrain, (x, y): Pos, radius: i32) {
    let rows = (-radius..=radius)
        .map(|dy| {
            let r = f64::from(radius * radius - dy * dy).sqrt() as i32;
            let lo = (x - r).max(5);
            let hi = (x + r).min(60);
            json!({"x":lo,"y":y+dy,"cells":"g".repeat((hi-lo+1) as usize)})
        })
        .filter(|r| (5..=40).contains(&int(&r["y"])))
        .collect::<Vec<_>>();
    t.update(
        &packet(json!({"exploredTerrain":rows})),
        &Catalog::default(),
        &GameState::default(),
    )
    .unwrap();
}

#[test]
fn raised_map_edges_bound_both_vision_and_scout_routes() {
    let mut t = Terrain::default();
    t.restrict(40, 40, [3, 5, 34, 20]).unwrap();
    // At level five the first playable sum is 56, the last is 97.
    // A ramp on the first row moves the cutoff one more cell inland.
    t.install(
        &json!({"rows":[[27,29,1,67,5],[29,26,3,67,5],[48,49,2,67,5]],
                      "ramps":[[27,29],[49,48],[50,48]]}),
    )
    .unwrap();
    assert!(!t.playable((26, 29)));
    assert!(!t.playable((27, 29)));
    assert!(t.playable((28, 29)));
    assert!(t.playable((29, 27)));
    assert!(t.playable((49, 48)));
    assert!(!t.playable((50, 48)));
    assert!(!t.adjacent((28, 29), (27, 29), false));
    assert_eq!(t.coverage(), (0, 3));
    assert_eq!(t.dark_cells().count(), 3);
    t.update(
        &packet(json!({"exploredTerrain":[{"x":26,"y":29,"cells":"ggg"},
            {"x":49,"y":48,"cells":"gg"}]})),
        &Catalog::default(),
        &GameState::default(),
    )
    .unwrap();
    assert_eq!(t.coverage(), (2, 3));
    assert_eq!(t.dark_cells().collect::<Vec<_>>(), [(29, 27)]);
    let route = route::find(
        &t,
        &PublicMap::default(),
        (28, 29),
        Travel::Air,
        6,
        route::Goal::Explore(Some((26, 29)), &[]),
        &BTreeMap::new(),
    );
    assert!(
        route.is_none(),
        "adjacent cells outside the playfield must not be waypoints"
    );
}

#[test]
fn atlas_sight_and_fog_are_distinct() {
    let mut t = open_board();
    assert_eq!(t.coverage(), (0, 56 * 36));
    assert!(t.unexplored((8, 7)));
    let update = |t: &mut Terrain, cells: &str| {
        t.update(
            &packet(json!({"exploredTerrain":[{"x":7,"y":7,"cells":cells}]})),
            &Catalog::default(),
            &GameState::default(),
        )
        .unwrap()
    };
    update(&mut t, "fg0abr");
    assert_eq!(t.coverage(), (5, 56 * 36));
    assert!(t.visible((8, 7)));
    assert!(t.visible((12, 7)));
    assert!(!t.visible((9, 7)));
    update(&mut t, "f00ab0");
    assert_eq!(t.coverage(), (5, 56 * 36));
    assert!(!t.visible((8, 7)));
    assert!(!t.unexplored((8, 7)));
    update(&mut t, "rg0abr");
    assert_eq!(t.coverage(), (6, 56 * 36));
}

#[test]
fn standard_ten_have_land_air_and_sea_choices() {
    for n in 0..10 {
        let pair = match n {
            0..=4 => ("ADOG", "JUMPJET"),
            5..=8 => ("DOG", "SCHP"),
            _ => ("INIT", "DISK"),
        };
        assert_eq!((unit(n, Travel::Land), unit(n, Travel::Air)), pair);
        assert_eq!(
            unit(n, Travel::Sea),
            match n {
                0..=4 => "DEST",
                5..=8 => "SUB",
                _ => "BSUB",
            }
        );
    }
}

#[test]
fn scout_choices_exist_in_the_installed_rules_and_move_in_the_expected_domain() {
    let Some(game) = std::env::var_os("NX_TEST_GAME") else {
        return;
    };
    let catalog = Catalog::read(std::path::Path::new(&game)).unwrap();
    for country in 0..10 {
        for (travel, domain) in [(Travel::Land, 1), (Travel::Air, 3), (Travel::Sea, 2)] {
            let code = unit(country, travel);
            let model = catalog.models.get(code).unwrap_or_else(|| {
                panic!("scout type {code} for country {country} is missing from the rules")
            });
            assert_eq!(model.movement, domain, "{country} {code}");
        }
    }
}

#[test]
fn scout_turns_away_and_keeps_sweeping_after_contact() {
    let mut t = open_board();
    let enemy = (51, 22);
    let map = PublicMap {
        starts: vec![(10, 22), enemy],
        ..Default::default()
    };
    let mut here = (10, 22);
    let mut zones = BTreeMap::new();
    let mut at_contact = None;
    for _ in 0..90 {
        reveal(&mut t, here, 9);
        if t.visible(enemy) && at_contact.is_none() {
            at_contact = Some(t.coverage().0);
            zones.insert(
                enemy,
                Zone {
                    radius: 10,
                    until: u32::MAX,
                },
            );
        }
        let prior = at_contact.is_none().then_some(enemy);
        let Some(r) = route::find(
            &t,
            &map,
            here,
            Travel::Land,
            9,
            route::Goal::Explore(prior, &[]),
            &zones,
        ) else {
            break;
        };
        if at_contact.is_some() {
            if dist(here, enemy) <= 100 {
                assert!(r.evade);
                assert!(dist(r.waypoint, enemy) > dist(here, enemy));
            } else {
                assert!(route::straight(here, r.waypoint, |_, p| dist(p, enemy) > 100));
            }
        }
        here = r.waypoint;
    }
    assert!(t.coverage().0 > at_contact.unwrap() + 500);
    assert!(t.coverage().0 * 100 >= t.coverage().1 * 90);
}

#[test]
fn equal_escape_routes_keep_direction_but_a_new_threat_can_force_a_turn() {
    let mut t = open_board();
    let here = (25, 20);
    reveal(&mut t, here, 12);
    let map = PublicMap::default();
    let fire = Zone {
        radius: 9,
        until: 240,
    };
    let enemy = (28, 20);
    let exit = |heading, threats: &BTreeMap<_, _>| {
        let r = route::find(
            &t,
            &map,
            here,
            Travel::Land,
            9,
            route::Goal::Escape(heading),
            threats,
        )
        .unwrap();
        assert!(r.evade && r.waypoint.0 < here.0);
        assert!(dist(r.waypoint, enemy) > fire.radius * fire.radius);
        r.waypoint
    };
    let mut threats = BTreeMap::from([(enemy, fire)]);
    let north = exit((-1, -1), &threats);
    let south = exit((-1, 1), &threats);
    assert!(north.1 < here.1 && south.1 > here.1);
    assert_eq!(dist(here, north), dist(here, south));
    threats.insert(
        north,
        Zone {
            radius: 4,
            until: 240,
        },
    );
    assert_eq!(exit((-1, -1), &threats), south);
}

#[test]
fn nearby_tank_takes_priority_over_an_unexplored_flank() {
    let mut t = open_board();
    let here = (25, 20);
    let tank = (34, 18);
    let flank = (34, 30);
    reveal(&mut t, here, 9);
    let map = PublicMap {
        starts: vec![flank],
        ..Default::default()
    };
    let dangers = BTreeMap::from([(
        tank,
        Zone {
            radius: 10,
            until: 240,
        },
    )]);
    for travel in [Travel::Land, Travel::Air] {
        for prior in [None, Some(flank)] {
            let r = route::find(
                &t,
                &map,
                here,
                travel,
                9,
                route::Goal::Explore(prior, &[]),
                &dangers,
            )
            .unwrap();
            assert!(r.evade && r.waypoint.0 < here.0, "{r:?}");
            assert!(dist(r.waypoint, tank) > 100);
            assert!(dist(r.waypoint, here) <= 18);
        }
    }
}

#[test]
fn reopens_after_threat_leaves_and_finishes_map() {
    let mut t = open_board();
    let map = PublicMap::default();
    let mut here = (10, 22);
    for _ in 0..110 {
        reveal(&mut t, here, 8);
        let Some(r) = route::find(
            &t,
            &map,
            here,
            Travel::Land,
            8,
            route::Goal::Explore(None, &[]),
            &BTreeMap::new(),
        ) else {
            break;
        };
        here = r.waypoint;
    }
    assert_eq!(t.coverage().0, t.coverage().1);
    assert_eq!(t.dark_cells().count(), 0);
}

#[test]
fn water_blocks_infantry_but_air_avoids_the_known_battery() {
    let mut t = Terrain::default();
    let rows = (8..=40)
        .flat_map(|y| [[y, 5, 19, 67, 1], [y, 24, 9, 4, 0], [y, 33, 28, 67, 1]])
        .collect::<Vec<_>>();
    t.install(&json!({"rows":rows})).unwrap();
    let map = PublicMap::default();
    let start = (10, 24);
    let target = (52, 24);
    let zones = BTreeMap::from([(
        (28, 24),
        Zone {
            radius: 9,
            until: 300,
        },
    )]);
    let land = route::find(
        &t,
        &map,
        start,
        Travel::Land,
        8,
        route::Goal::Explore(Some(target), &[]),
        &zones,
    )
    .unwrap();
    assert!(land.post.0 < 24);
    let air = route::find(
        &t,
        &map,
        start,
        Travel::Air,
        8,
        route::Goal::Explore(Some(target), &[]),
        &zones,
    )
    .unwrap();
    assert!(dist(air.post, target) <= 25);
    assert!(route::straight(start, air.waypoint, |_, p| dist(
        p,
        (28, 24)
    ) > 81));
}

#[test]
fn a_blind_shore_cannot_pin_the_scout_between_two_posts() {
    let mut t = Terrain::default();
    t.install(&json!({"rows":[[8,5,16,4,0],[9,8,1,67,2]]}))
        .unwrap();
    let map = PublicMap::default();
    let hill = Some((8, 9));
    let mut survey = route::Survey::default();
    let mut here = (8, 8);
    let danger = BTreeMap::new();
    // Withhold all new sight, even after reaching the two tempting posts.
    // Traversing the old observation cells is still necessary to leave.
    for x in 5..=10 {
        survey.visit((x, 8), 4);
    }
    let mut last = None;
    for _ in 0..10 {
        let goal = survey.explore(hill);
        let leg = route::find(&t, &map, here, Travel::Sea, 4, goal, &danger).unwrap();
        assert!(leg.post.0 > 10);
        assert_ne!(Some(leg.post), last);
        last = Some(leg.post);
        here = leg.post;
        survey.visit(here, 4);
    }
    assert!(route::find(
        &t,
        &map,
        here,
        Travel::Sea,
        4,
        survey.explore(hill),
        &danger
    )
    .is_none());
    assert!(route::find(
        &t,
        &map,
        here,
        Travel::Sea,
        8,
        survey.explore(hill),
        &danger
    )
    .is_some());
    let mut danger = danger;
    danger.insert(
        here,
        Zone {
            radius: 2,
            until: 80,
        },
    );
    assert!(
        route::find(
            &t,
            &map,
            here,
            Travel::Sea,
            4,
            survey.explore(hill),
            &danger
        )
        .unwrap()
        .evade
    );
}

#[test]
fn ship_scout_stays_in_its_sea_and_seeks_the_enemy_shore() {
    let mut t = Terrain::default();
    let rows = (8..=40)
        .flat_map(|y| [[y, 5, 8, 67, 1], [y, 13, 29, 4, 0], [y, 42, 19, 67, 1]])
        .collect::<Vec<_>>();
    t.install(&json!({"rows":rows})).unwrap();
    let map = PublicMap::default();
    let start = (15, 24);
    let end = (46, 24);
    let leg = route::find(
        &t,
        &map,
        start,
        Travel::Sea,
        8,
        route::Goal::Explore(Some(end), &[]),
        &BTreeMap::new(),
    )
    .unwrap();
    assert!((37..42).contains(&leg.post.0), "{leg:?}");
    assert!(!route::step(&t, start, (41, 24), (42, 24), Travel::Sea));
    assert!(!route::step(&t, start, (13, 24), (12, 24), Travel::Sea));
    assert!(route::straight(start, leg.waypoint, |a, b| route::step(
        &t,
        start,
        a,
        b,
        Travel::Sea
    )));
}

#[test]
fn scout_uses_a_reachable_overlook_and_flees_before_observing() {
    let mut t = open_board();
    let map = PublicMap::default();
    let start = (17, 22);
    // A high-value post behind a visible defense must not win.
    let posts = BTreeMap::from([((43, 22), 110), ((21, 19), 10)]);
    let mut danger = BTreeMap::from([(
        (43, 21),
        Zone {
            radius: 8,
            until: 900,
        },
    )]);
    let route = route::find(
        &t,
        &map,
        start,
        Travel::Land,
        8,
        route::Goal::Shore(&posts),
        &danger,
    )
    .unwrap();
    assert_eq!(route.post, (21, 19));
    danger.insert(
        (22, 22),
        Zone {
            radius: 6,
            until: 600,
        },
    );
    let escape = route::find(
        &t,
        &map,
        start,
        Travel::Land,
        8,
        route::Goal::Shore(&posts),
        &danger,
    )
    .unwrap();
    assert!(escape.evade && escape.waypoint.0 < start.0);
    t.occupied.insert((21, 19));
    danger.remove(&(22, 22));
    assert!(route::find(
        &t,
        &map,
        start,
        Travel::Land,
        8,
        route::Goal::Shore(&posts),
        &danger
    )
    .is_none());
}

#[test]
fn finish_the_last_two_cells_before_switching_shores() {
    let mut t = Terrain::default();
    t.install(&json!({"rows":[[8,5,10,67,1],[8,15,6,4,0]]}))
        .unwrap();
    t.update(
        &packet(json!({"exploredTerrain":[{"x":5,"y":8,"cells":"g".repeat(15)}]})),
        &Catalog::default(),
        &GameState::default(),
    )
    .unwrap();
    let r = route::find(
        &t,
        &PublicMap::default(),
        (12, 8),
        Travel::Land,
        9,
        route::Goal::Explore(None, &[]),
        &BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(r.waypoint, (14, 8));
}

#[test]
fn scout_can_exit_a_clipped_corner_but_never_routes_into_it() {
    let mut t = Terrain::default();
    t.install(&json!({"rows":[[8,5,10,67,1],[8,15,1,16,2],[8,16,15,67,1]]}))
        .unwrap();
    let start = (15, 8);
    let next = (16, 8);
    assert!(!t.adjacent(start, next, false));
    assert!(route::step(&t, start, start, next, Travel::Land));
    assert!(!route::step(&t, next, next, start, Travel::Land));
    assert!(!route::step(&t, next, start, next, Travel::Land));
    let r = route::find(
        &t,
        &PublicMap::default(),
        start,
        Travel::Land,
        6,
        route::Goal::Explore(Some((29, 8)), &[]),
        &BTreeMap::new(),
    )
    .unwrap();
    assert!(r.waypoint.0 > start.0);
}

#[test]
fn a_blocked_corridor_will_not_become_a_suicide_order() {
    let mut t = Terrain::default();
    t.install(&json!({"rows":[[8,5,45,67,1]]})).unwrap();
    let map = PublicMap::default();
    t.update(
        &packet(json!({"exploredTerrain":[{"x":5,"y":8,"cells":"g".repeat(30)}]})),
        &Catalog::default(),
        &GameState::default(),
    )
    .unwrap();
    let danger = BTreeMap::from([(
        (23, 8),
        Zone {
            radius: 8,
            until: 1000,
        },
    )]);
    assert!(route::find(
        &t,
        &map,
        (10, 8),
        Travel::Land,
        9,
        route::Goal::Explore(Some((44, 8)), &[]),
        &danger
    )
    .is_none());
    assert!(route::find(
        &t,
        &map,
        (10, 8),
        Travel::Land,
        9,
        route::Goal::Explore(Some((44, 8)), &[]),
        &BTreeMap::new()
    )
    .is_some());
}
