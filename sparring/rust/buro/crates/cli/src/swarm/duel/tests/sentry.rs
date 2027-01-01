use super::*;

fn rules() -> crate::rules::Book {
    compile(
        "[BuildingTypes]\n1=NACNST\n2=NAHAND\n3=NAREFN\n4=NAPOWR\n5=POST\n6=SECOND\n\
         [NACNST]\nConstructionYard=yes\n[NAHAND]\nFactory=InfantryType\n[NAREFN]\nRefinery=yes\n[NAPOWR]\nPower=150\n\
         [POST]\nStrength=500\nCost=500\nArmor=wood\nPrimary=Gun\n[SECOND]\nStrength=500\nCost=500\nArmor=wood\nPrimary=Gun\n\
         [InfantryTypes]\n1=E2\n2=INIT\n[E2]\nArmor=none\nStrength=125\nSpeed=4\nCost=100\nPrimary=Gun\n\
         [INIT]\nArmor=none\nStrength=125\nSpeed=4\nCost=200\nPrimary=Gun",
    )
}

fn firing(frame: u32, hp: i32, soldier: &str) -> Value {
    let mut v = scenario(frame, 12);
    if soldier == "INIT" {
        v["players"][0]["country"] = "YuriCountry".into();
    }
    let target = format!("post{frame}");
    v["enemies"] = json!([{"id":target,"type":"POST","category":"building",
        "owner":"red","health":hp,"x":80,"y":30}]);
    for (n, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
        u["type"] = soldier.into();
        u["x"] = (77 + n % 3).into();
        u["y"] = (29 + n / 3).into();
        u["target"] = target.clone().into();
        u["mission"] = "Attack".into();
        u["moving"] = false.into();
        u["targetInRange"] = true.into();
    }
    // The first soldier has another task. The last two cannot maintain fire.
    v["units"][10]["targetInRange"] = false.into();
    v["units"][11]["moving"] = true.into();
    v
}

#[test]
fn the_paid_line_can_finish_the_same_falling_gun_without_chasing_or_training() {
    let b = rules();
    let g = board(60);
    for soldier in ["E2", "INIT"] {
        let mut director = Director::default();
        let mut swarm = Swarm::default();
        let policy = policy();
        for (step, hp, secure, hold) in [
            (0, 65, false, false),
            (1, 60, false, false),
            (2, 50, true, true),
            (3, 45, true, true),
            (4, 45, true, false),
            (5, 30, true, false),
            (6, 30, false, false),
            (7, 25, false, false),
            (8, 10, true, true),
        ] {
            let frame = 3168 + 16 * step;
            let v = firing(frame, hp, soldier);
            let w = World::read(&v).unwrap();
            let ids = Registry::default().advance(&w, &b);
            let mut intel = Intel::read(&w, &b, policy);
            intel.objective = Some(Cell(80, 30));
            intel.directive = director.decide(&w, &g, &b, &intel, policy);
            director.commit(
                frame,
                &mut intel.directive,
                Default::default(),
                Decision {
                    goal: secure.then_some(Goal::Secure),
                    ..Default::default()
                },
            );
            let tag = format!("{soldier} {frame}");
            assert_eq!(
                intel.directive.volley.and_then(|v| v.hold),
                hold.then_some(Cell(80, 30)),
                "{tag}"
            );
            if !secure {
                continue;
            }
            let t = Turn {
                w: &w,
                map: &g,
                book: &b,
                ids: &ids,
                intel: &intel,
                policy,
            };
            let mut tasks = Activity::default();
            tasks.occupied.insert(ids.id(w.units[0]));
            let mut orders = vec![];
            assert!(!swarm.plan(&t, &mut tasks, &mut orders));
            assert!(orders.is_empty() && requests(&t).is_empty(), "{tag}");
            assert_eq!(tasks.occupied.len(), if hold { 10 } else { 1 }, "{tag}");
            assert!(!tasks.occupied.contains(&ids.id(w.units[10])));
            assert!(!tasks.occupied.contains(&ids.id(w.units[11])));
            if hold {
                let mut other = Activity::default();
                for u in &w.units[..6] {
                    other.occupied.insert(ids.id(*u));
                }
                assert!(!swarm.plan(&t, &mut other, &mut orders));
                assert_eq!(other.occupied.len(), 6, "only four available: {tag}");
                assert!(orders.is_empty());
            }
        }
    }
}

#[test]
fn a_probe_cannot_convert_damage_into_an_unconditional_advance() {
    let b = rules();
    let g = board(60);
    for case in [
        "healthy",
        "repair",
        "one drop",
        "expired",
        "missing owner",
        "different owner",
        "replacement",
        "shift",
        "hidden",
        "ambiguous",
        "unknown hp",
        "lost aim",
        "obstructed",
        "target changed",
        "home",
        "recall",
        "blocked",
        "disabled",
        "training",
        "losses",
        "pressure",
    ] {
        let mut policy = policy();
        if case == "disabled" {
            policy.knobs = Options::parse(["--ablate", "volley-sentry"].map(Into::into))
                .unwrap()
                .policy
                .knobs;
        }
        let mut director = Director::default();
        for step in 0..=2 {
            let secure = step == 2;
            let start = if case == "training" { 1200 } else { 3168 };
            let now = start + 16 * step + if secure && case == "expired" { 48 } else { 0 };
            let mut v = firing(now, [80, 65, 50][step as usize], "E2");
            if case == "one drop" && step == 1 {
                v["enemies"][0]["health"] = 80.into();
            }
            if secure {
                match case {
                    "healthy" => v["enemies"][0]["health"] = 55.into(),
                    "repair" => v["enemies"][0]["health"] = 70.into(),
                    "missing owner" => v["enemies"][0]["owner"] = Value::Null,
                    "different owner" => v["enemies"][0]["owner"] = "green".into(),
                    "replacement" => v["enemies"][0]["type"] = "SECOND".into(),
                    "shift" => v["enemies"][0]["x"] = 81.into(),
                    "hidden" => v["enemies"] = json!([]),
                    "ambiguous" => {
                        let mut duplicate = v["enemies"][0].clone();
                        duplicate["id"] = "another".into();
                        v["enemies"].as_array_mut().unwrap().push(duplicate);
                    }
                    "unknown hp" => v["enemies"][0]["health"] = Value::Null,
                    "lost aim" | "target changed" | "obstructed" => {
                        for u in &mut v["units"].as_array_mut().unwrap()[4..] {
                            if case == "lost aim" {
                                u["targetInRange"] = Value::Null;
                            } else if case == "obstructed" {
                                u["canFireAtTarget"] = false.into();
                                u["weaponReady"] = true.into();
                            } else {
                                u["target"] = "stale".into();
                            }
                        }
                    }
                    "home" => v["buildings"][0]["health"] = 40.into(),
                    _ => (),
                }
            }
            let w = World::read(&v).unwrap();
            let mut i = Intel::read(&w, &b, policy);
            i.objective = Some(Cell(80, 30));
            let mut d = director.decide(&w, &g, &b, &i, policy);
            let mut op = crate::operations::Directive::default();
            if secure {
                op.recall = case == "recall";
                op.blocked = case == "blocked";
                if case == "losses" {
                    d.phase = Phase::Regroup;
                }
            }
            director.commit(
                now,
                &mut d,
                op,
                Decision {
                    goal: secure.then_some(Goal::Secure),
                    pressure: i32::from(secure && case == "pressure"),
                    ..Default::default()
                },
            );
            if secure {
                assert!(d.volley.is_none(), "{case}");
            }
        }
    }
}

#[test]
fn even_an_uninterrupted_finish_gets_only_one_salvo() {
    let b = rules();
    let g = board(60);
    let p = policy();
    let mut director = Director::default();
    for delta in (0..=128).step_by(16) {
        let now = 3168 + delta;
        let v = firing(now, 60 - (delta / 16) as i32 * 5, "INIT");
        let w = World::read(&v).unwrap();
        let mut i = Intel::read(&w, &b, p);
        i.objective = Some(Cell(80, 30));
        let mut d = director.decide(&w, &g, &b, &i, p);
        director.commit(
            now,
            &mut d,
            Default::default(),
            Decision {
                goal: (delta >= 32).then_some(Goal::Secure),
                ..Default::default()
            },
        );
        assert_eq!(d.volley.is_some(), delta <= 112, "frame {now}");
    }
}

#[test]
fn a_paid_probe_yields_a_losing_contact_to_the_regular_army() {
    let b = rules();
    let g = board(60);
    let p = policy();
    let mut swarm = Swarm::default();
    let mut registry = Registry::default();
    let mut fronts = crate::fronts::Commander::default();
    let mut memory = crate::memory::Memory::default();
    // Ten fighters here, five recruits at home and one committed escort.
    // At equal health 15 defenders are the exact break-even threshold.
    for (case, frame, count, close, health, released) in [
        ("unopposed", 2400, 0, 0, 100, false),
        ("split", 2416, 22, 10, 100, false),
        ("wounded", 2432, 16, 16, 25, false),
        ("boundary", 2448, 15, 15, 100, false),
        ("overrun", 2464, 16, 16, 100, true),
        ("lost sight", 2480, 0, 0, 100, true),
        ("seen again", 2880, 16, 16, 100, true),
    ] {
        let mut v = scenario(frame, 16);
        for u in &mut v["units"].as_array_mut().unwrap()[..11] {
            u["x"] = json!(u["x"].as_i64().unwrap() + 38);
        }
        v["enemies"] = json!(
            (0..count)
                .map(|i| json!({
                    "id":format!("e{frame}_{i}"),"type":"E2","owner":"P2","category":"infantry",
                    "x":if i < close {76+i%4} else {94+i%4},"y":30+i/4,"health":health
                }))
                .collect::<Vec<_>>()
        );
        let w = World::read(&v).unwrap();
        let ids = registry.advance(&w, &b);
        let mut intel = Intel::read(&w, &b, p);
        memory.observe(&w, &g, &b, &mut intel, p);
        intel.directive.volley = Volley::offer(&w, &g, p, Country::Russia);
        assert_eq!(intel.directive.volley.unwrap().wave.train, 0, "{case}");
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &g,
            book: &b,
            intel: &intel,
            policy: p,
        };
        let mut a = Activity::default();
        let escort = ids.id(w.units[0]);
        a.occupied.insert(escort);
        let mut out = vec![];
        assert!(!swarm.plan(&t, &mut a, &mut out), "{case}");
        assert_eq!(
            a.events.contains(&"swarm_over"),
            case == "overrun",
            "{case}"
        );
        assert_eq!(a.daring.len(), if released { 0 } else { 15 }, "{case}");
        assert!(!a.daring.contains(&escort), "{case}");
        if released {
            assert!(out.is_empty() && swarm.stormed.is_none(), "{case}");
            assert_eq!(a.occupied.len(), 1, "{case}");
            fronts.plan(&t, &mut a);
            assert!(!a.assignments.is_empty(), "{case}");
            assert!(!a.assignments.contains_key(&escort), "{case}");
            assert!(!a.events.contains(&"first_wave"), "{case}");
        }
    }
}

#[test]
fn ending_a_probe_preserves_authorized_sentry_fire_and_full_waves() {
    let b = rules();
    let g = board(60);
    let policy = policy();
    for (soldier, marching) in [("E2", 0), ("INIT", 11)] {
        let mut director = Director::default();
        let mut swarm = Swarm::default();
        for (step, hp, hold) in [
            (0, 65, false),
            (1, 60, false),
            (2, 50, true),
            (3, 45, false),
        ] {
            let frame = 3168 + 16 * step;
            let mut v = firing(frame, hp, soldier);
            v["enemies"]
                .as_array_mut()
                .unwrap()
                .extend((0..22).map(|i| {
                json!({
                    "id": format!("e{i}"), "type": soldier, "owner": "red", "category": "infantry",
                    "x": 82 + i%4, "y": 28 + i/4, "health": 100
                })
            }));
            let w = World::read(&v).unwrap();
            let ids = Registry::default().advance(&w, &b);
            let mut intel = Intel::read(&w, &b, policy);
            intel.objective = Some(Cell(80, 30));
            intel.directive = director.decide(&w, &g, &b, &intel, policy);
            director.commit(
                frame,
                &mut intel.directive,
                Default::default(),
                Decision {
                    goal: hold.then_some(Goal::Secure),
                    ..Default::default()
                },
            );
            let tag = format!("{soldier} {frame}");
            assert_eq!(
                intel.directive.volley.unwrap().hold.is_some(),
                hold,
                "{tag}"
            );
            let t = Turn {
                w: &w,
                ids: &ids,
                map: &g,
                book: &b,
                intel: &intel,
                policy,
            };
            let mut a = Activity::default();
            a.occupied.insert(ids.id(w.units[0]));
            let mut orders = vec![];
            swarm.plan(&t, &mut a, &mut orders);
            assert_eq!(a.daring.len(), if hold { 0 } else { marching }, "{tag}");
            assert_eq!(
                a.occupied.len(),
                if hold { 10 } else { 1 + marching },
                "{tag}"
            );
            if hold || marching == 0 {
                assert!(orders.is_empty(), "{tag}");
            }
        }
    }
}

fn screen(frame: u32, men: usize, guards: usize) -> Value {
    let mut v = scenario(frame, men);
    v["players"][1]["name"] = json!("red");
    v["enemies"] = json!(
        (0..guards)
            .map(|j| json!({
                "id":format!("e{j}"), "owner":"red", "type":"E2", "category":"infantry",
                "x":77+j%7, "y":28+j/7, "health":100
            }))
            .collect::<Vec<_>>()
    );
    v
}

#[test]
fn a_scout_can_release_the_whole_opening_before_the_column_arrives() {
    let b = rules();
    let g = board(60);
    let p = policy();
    let mut director = Director::default();
    let mut swarm = Swarm::default();
    let mut fronts = crate::fronts::Commander::default();
    let mut registry = Registry::default();
    for (frame, men, guards, released) in [
        (1248, 8, 21, false), // funding for fourteen, not just the eight in sight
        (1264, 8, 22, true),
        (1280, 8, 0, true),
        (2496, 32, 0, true), // sufficient for the fallback ordinary wave
        (2512, 32, 34, true),
        (1248, 8, 0, false), // a fresh match
    ] {
        let v = screen(frame, men, guards);
        let w = World::read(&v).unwrap();
        let ids = registry.advance(&w, &b);
        let mut intel = Intel::read(&w, &b, p);
        intel.directive = director.decide(&w, &g, &b, &intel, p);
        assert_eq!(intel.directive.volley.is_none(), released, "bid at {frame}");
        director.commit(
            frame,
            &mut intel.directive,
            Default::default(),
            Decision {
                goal: Some(Goal::Attack),
                ..Default::default()
            },
        );
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &g,
            book: &b,
            intel: &intel,
            policy: p,
        };
        let mut a = Activity::default();
        let mut out = vec![];
        let escort = ids.id(w.units[0]);
        a.occupied.insert(escort);
        assert!(!swarm.plan(&t, &mut a, &mut out));
        assert_eq!(a.wave_goal(&t).is_none(), released, "fallback at {frame}");
        assert_eq!(a.daring.is_empty(), released, "march at {frame}");
        if released {
            assert!(out.is_empty() && swarm.stormed.is_none());
            assert!(!active(&t) && requests(&t).is_empty());
            assert_eq!(a.gathering(&t), 0);
            assert_eq!(a.occupied.len(), 1);
            assert!(
                intel.directive.permits_detachments(),
                "ordinary campaign at {frame}"
            );
            fronts.plan(&t, &mut a);
            assert!(!a.events.contains(&"first_wave"));
            assert!(!a.assignments.contains_key(&escort));
        }
    }
}

#[test]
fn a_scout_prices_mixed_armor_and_does_not_abandon_a_favorable_exchange() {
    let board = board(60);
    // Half the incoming infantry wear a different armor. Self damage
    // cannot establish the outcome when the warhead favors one class.
    for (verses, mixed, cancel) in [
        (100, true, true),
        (100, false, true),
        (400, true, false),
        (400, false, false),
        (25, false, true),
    ] {
        let b = compile(&format!(
            "[BuildingTypes]\n1=NACNST\n2=NAHAND\n3=NAREFN\n4=NAPOWR\n\
             [NACNST]\nConstructionYard=yes\n[NAHAND]\nFactory=InfantryType\n[NAREFN]\nRefinery=yes\n[NAPOWR]\nPower=150\n\
             [InfantryTypes]\n1=E2\n2=E1\n[E2]\nArmor=none\nStrength=125\nSpeed=4\nCost=100\nPrimary=Rifle\n\
             [E1]\nArmor=flak\nStrength=125\nSpeed=4\nCost=200\nPrimary=Rifle\n\
             [Rifle]\nDamage=20\nROF=30\nRange=4\nWarhead=Bullet\n\
             [Bullet]\nVerses=100%,{verses}%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n"
        ));
        let mut v = screen(2496, 16, 26);
        for (i, e) in v["enemies"].as_array_mut().unwrap().iter_mut().enumerate() {
            if !mixed || i % 2 == 0 {
                e["type"] = json!("E1");
            }
        }
        let w = World::read(&v).unwrap();
        let i = Intel::read(&w, &b, policy());
        let d = Director::default().decide(&w, &board, &b, &i, policy());
        assert_eq!(d.volley.is_none(), cancel, "{verses}% mixed={mixed}");
    }
}

#[test]
fn a_distant_veto_needs_a_coherent_guard_and_an_uncommitted_approach() {
    let b = rules();
    let mut g = board(60);
    for (case, cancel) in [
        ("paid", true),
        ("full wave", true),
        ("split", false),
        ("flank", false),
        ("unsettled", false),
        ("wounded", false),
        ("already inside", false),
        ("engaged", false),
        ("reinforcements", false),
        ("another owner", false),
        ("not soldiers", false),
    ] {
        let mut v = screen(2496, 16, if case == "full wave" { 37 } else { 25 });
        g.atlas.unsettled = case == "unsettled";
        match case {
            "full wave" => {
                v["players"][0]["country"] = json!("YuriCountry");
                v["actions"][0]["type"] = json!("INIT");
                for u in v["units"].as_array_mut().unwrap() {
                    u["type"] = json!("INIT");
                }
            }
            "split" => v["enemies"][0]["y"] = json!(52),
            "already inside" => v["units"][0]["x"] = json!(78),
            "engaged" => v["units"][0]["targetInRange"] = json!(true),
            "reinforcements" => {
                v["production"] = json!(
                [{"type":"E2","category":"infantry","state":"building"}])
            }
            _ => {}
        }
        for e in v["enemies"].as_array_mut().unwrap() {
            match case {
                "flank" => e["y"] = json!(52),
                "wounded" => e["health"] = json!(25),
                "another owner" => e["owner"] = json!("blue"),
                "not soldiers" => e["category"] = json!("vehicle"),
                _ => {}
            }
        }
        let w = World::read(&v).unwrap();
        let intel = Intel::read(&w, &b, policy());
        let d = Director::default().decide(&w, &g, &b, &intel, policy());
        assert_eq!(d.volley.is_none(), cancel, "{case}");
    }
}
