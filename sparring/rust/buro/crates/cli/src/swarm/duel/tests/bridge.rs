use super::*;

fn fight(frame: u32, where_: i32) -> Value {
    let mut v = scenario(frame, 13);
    v["players"][0]["country"] = "Americans".into();
    for (j, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
        u["type"] = "E1".into();
        u["x"] = if j == 12 { 35 } else { 78 }.into();
        u["y"] = (30 + j % 3).into();
        u["deployed"] = (j != 11).into();
    }
    v["enemies"] = json!([{"id":"hall","type":"NAHAND","category":"building",
        "owner":"red","health":70,"x":where_,"y":30}]);
    v["actions"] = json!([{"id":"edge","kind":"deploy","unit":"u11"}]);
    v
}

fn rules() -> crate::rules::Book {
    compile(
        "[BuildingTypes]\n1=NACNST\n2=NAHAND\n3=NAREFN\n4=NAPOWR\n[InfantryTypes]\n1=E1\n\
        [NACNST]\nConstructionYard=yes\n[NAHAND]\nFactory=InfantryType\nStrength=500\nCost=500\n\
        [NAREFN]\nRefinery=yes\n[NAPOWR]\nPower=150\n[E1]\nStrength=125\nSpeed=4\nCost=200\nPrimary=Rifle\n\
        [Rifle]\nDamage=20\nRange=4\nROF=20\n",
    )
}

#[test]
fn securing_the_factory_keeps_only_the_firing_line_for_a_short_time() {
    let b = rules();
    let g = board(60);
    let p = policy();
    let mut director = Director::default();
    let mut swarm = Swarm::default();
    for (frame, goal, continue_here) in [
        (4096, None, true),
        (4112, Some(Goal::Secure), true),
        (4128, Some(Goal::Secure), true),
        (4144, Some(Goal::Contain), false),
        (4160, Some(Goal::Secure), false),
        (4176, Some(Goal::Attack), true),
        (4192, Some(Goal::Secure), true),
    ] {
        let v = fight(frame, 80);
        let w = World::read(&v).unwrap();
        let tracks = Registry::default().advance(&w, &b);
        let mut intel = Intel::read(&w, &b, p);
        intel.objective = Some(Cell(80, 30));
        intel.directive = director.decide(&w, &g, &b, &intel, p);
        director.commit(
            frame,
            &mut intel.directive,
            Default::default(),
            Decision {
                goal,
                ..Default::default()
            },
        );
        assert_eq!(
            intel.directive.volley.is_some(),
            continue_here,
            "contact {frame}"
        );
        let t = Turn {
            w: &w,
            map: &g,
            book: &b,
            ids: &tracks,
            intel: &intel,
            policy: p,
        };
        let mut tasks = Activity::default();
        let escort = tracks.id(w.units[0]);
        tasks.occupied.insert(escort);
        let mut moves = vec![];
        let order = swarm.plan(&t, &mut tasks, &mut moves);
        assert!(!tasks.daring.contains(&escort));
        if goal == Some(Goal::Secure) {
            assert!(!order && !active(&t) && !intel.directive.permits_detachments());
            assert_eq!(intel.directive.raid_limit(), 0);
            assert!(!tasks.occupied.contains(&tracks.id(w.units[12])));
            assert_eq!(
                tasks.daring.len(),
                if continue_here { 11 } else { 0 },
                "roster {frame}"
            );
            assert!(!moves.iter().any(|(_, m)| matches!(m, Intent::Route(..))));
            assert_eq!(
                moves
                    .iter()
                    .any(|(_, m)| matches!(m,Intent::Offered(a) if a["id"]=="edge")),
                continue_here,
                "stance {frame}"
            );
        }
    }
}

#[test]
fn a_firing_line_needs_a_fresh_unchanged_target_and_a_continuous_permission() {
    let b = rules();
    let g = board(60);
    for (label, advance, expected) in [
        ("same", 16, true),
        ("edge", 48, true),
        ("missed", 64, false),
        ("rewind", -16, false),
        ("duplicate", 0, false),
        ("other", 16, false),
        ("lost", 16, false),
        ("base", 16, false),
        ("threat", 16, false),
        ("route", 16, false),
        ("recall", 16, false),
        ("stale", 16, false),
        ("ablate", 16, false),
        ("never", 16, false),
        ("casualties", 16, false),
    ] {
        let mut p = policy();
        if label == "ablate" {
            p.knobs = Options::parse(["--ablate", "volley-anchor"].map(Into::into))
                .unwrap()
                .policy
                .knobs;
        }
        let mut director = Director::default();
        for second in [false, true] {
            let now = if second {
                (4160i32 + advance) as u32
            } else {
                4160
            };
            let mut v = fight(now, if second && label == "other" { 81 } else { 80 });
            if second {
                match label {
                    "lost" => v["enemies"] = json!([]),
                    "base" => v["buildings"][0]["health"] = 40.into(),
                    "casualties" => v["units"].as_array_mut().unwrap().truncate(4),
                    _ => (),
                }
            }
            let w = World::read(&v).unwrap();
            let mut i = Intel::read(&w, &b, p);
            i.objective = Some(Cell(80, 30));
            let mut d = director.decide(&w, &g, &b, &i, p);
            let mut op = crate::operations::Directive::default();
            op.recall = second && label == "recall";
            op.blocked = second && label == "route";
            let goal = (second || label == "never").then_some(Goal::Secure);
            let pressure = i32::from(second && label == "threat");
            let shift = if second && label == "stale" { 16 } else { 0 };
            director.commit(
                now + shift,
                &mut d,
                op,
                Decision {
                    goal,
                    pressure,
                    ..Default::default()
                },
            );
            if second {
                assert_eq!(d.volley.is_some(), expected, "{label}");
            }
        }
    }
}

#[test]
fn securing_does_not_renew_the_expiry_on_each_observation() {
    let b = rules();
    let g = board(60);
    let p = policy();
    let mut director = Director::default();
    for delta in (0..=416).step_by(16) {
        let now = 4160 + delta;
        let v = fight(now, 80);
        let w = World::read(&v).unwrap();
        let mut i = Intel::read(&w, &b, p);
        i.objective = Some(Cell(80, 30));
        let mut d = director.decide(&w, &g, &b, &i, p);
        director.commit(
            now,
            &mut d,
            Default::default(),
            Decision {
                goal: (delta > 0).then_some(Goal::Secure),
                ..Default::default()
            },
        );
        assert_eq!(d.volley.is_some(), delta <= 384, "frame {now}");
    }
}

#[test]
fn a_nearer_temporary_defense_cannot_expire_the_ongoing_engagement() {
    let b = rules();
    let p = policy();
    let g = board(60);
    let mut director = Director::default();
    for (now, extra) in [(4160, false), (4176, true), (4192, false)] {
        let mut v = fight(now, 80);
        if extra {
            v["enemies"].as_array_mut().unwrap().push(json!({
                "type":"NAHAND","id":"temp","category":"building","owner":"red","x":76,"y":31,"health":20
            }));
        }
        let w = World::read(&v).unwrap();
        let mut i = Intel::read(&w, &b, p);
        i.objective = Some(Cell(80, 30));
        let mut d = director.decide(&w, &g, &b, &i, p);
        director.commit(
            now,
            &mut d,
            Default::default(),
            Decision {
                goal: (now > 4160).then_some(Goal::Secure),
                ..Default::default()
            },
        );
        if now > 4160 {
            assert_eq!(
                d.volley.and_then(|v| v.hold),
                Some(Cell(80, 30)),
                "frame {now}"
            );
        }
    }
}
