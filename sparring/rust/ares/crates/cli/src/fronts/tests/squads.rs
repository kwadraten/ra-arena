use super::*;
fn districts(left: bool, right: bool, hp: i32) -> Value {
    let mut v = troops(16);
    v["buildings"][0]["health"] = json!(hp);
    v["buildings"].as_array_mut().unwrap().push(
        json!({"id":"base-east","type":"NAWEAP","category":"building","x":57,"y":19,"health":100}),
    );
    for j in 0..16 {
        let kind = if j % 8 == 7 { "E2" } else { "APOC" };
        let x = if j >= 8 { 54 } else { 9 };
        v["units"][j] = unit(j, kind, x + (j % 2) as i32, 17 + (j % 8 / 2) as i32);
    }
    let mut foes = Vec::new();
    for (on, x) in [(left, 2), (right, 61)] {
        if on {
            for y in 17..22 {
                foes.push(enemy(foes.len(), x, y));
            }
        }
    }
    v["enemies"] = json!(foes);
    v
}
fn frame(
    c: &mut Commander,
    root: &Turn,
    mut v: Value,
    elapsed: u32,
    claimed: Option<usize>,
) -> (Activity, Value) {
    v["frame"] = json!(4800 + elapsed);
    v["tick"] = json!(300 + elapsed / 16);
    let w = World::read(&v).unwrap();
    let frame = Registry::default().advance(&w, root.book);
    let mut p = root.policy;
    p.record_economy = true;
    let mut intel = Intel::read(&w, root.book, p);
    intel.directive = Directive {
        phase: Phase::Advance,
        push: 4,
        objective: Some(TARGET),
        home: Some(HOME),
        field: 12000,
        ..Default::default()
    };
    let t = Turn {
        w: &w,
        map: root.map,
        book: root.book,
        ids: &frame,
        intel: &intel,
        policy: p,
    };
    let mut a = Activity::default();
    if let Some(index) = claimed {
        a.occupied.insert(frame.id(w.units[index]));
    }
    c.plan(&t, &mut a);
    let mut out = vec![];
    c.march(&t, &a, &mut out);
    let orders = resolve(&w, out);
    c.submitted(&t, &a, &crate::execute::dispatched(&t, &orders));
    (a, c.groups())
}
fn local(s: &Value) -> Vec<&Value> {
    list(s, "units")
        .iter()
        .filter(|r| r[7] == "local")
        .collect()
}

#[test]
fn two_districts_form_two_mixed_groups_without_stealing_a_specialist() {
    with_map(&base(), &[], |t| {
        let mut c = Commander::default();
        frame(&mut c, t, districts(false, false, 100), 0, None);
        let (a, g) = frame(&mut c, t, districts(true, true, 95), 16, Some(0));
        let mut teams = BTreeMap::<u64, BTreeSet<String>>::new();
        let mut at = BTreeSet::new();
        assert!(!a.assignments.contains_key(&Actor(1)));
        for row in local(&g) {
            assert_ne!(row[0], 1);
            let x = row[2].as_i64().unwrap();
            let goal = row[9].as_i64().unwrap();
            assert_eq!(x < 25, goal < 25, "{row}");
            let group = row[5].as_u64().unwrap();
            teams
                .entry(group)
                .or_default()
                .insert(row[6].as_str().unwrap().to_owned());
            let o = &a.assignments[&Actor(row[0].as_u64().unwrap())];
            assert_eq!(o.role, Role::Intercept);
            if let Some(p) = o.station {
                assert!(at.insert(p), "station {p:?}");
            }
        }
        assert_eq!(teams.len(), 2, "{g}");
        assert!(
            teams
                .values()
                .all(|names| names.contains("armor") && names.contains("infantry")),
            "{g}"
        );
        assert!(at.len() >= 8);
    });
}
#[test]
fn damage_without_contact_draws_a_local_screen_then_restores_the_previous_job() {
    with_map(&base(), &[], |t| {
        let mut c = Commander::default();
        let (_, initial) = frame(&mut c, t, districts(false, false, 100), 0, None);
        let prev = list(&initial, "units")
            .iter()
            .map(|v| (v[0].as_u64().unwrap(), v[5].as_u64().unwrap()))
            .collect::<BTreeMap<_, _>>();
        let (a, alert) = frame(&mut c, t, districts(false, false, 85), 16, None);
        assert!(!local(&alert).is_empty(), "{alert}");
        for row in local(&alert) {
            let actor = row[0].as_u64().unwrap();
            assert_eq!(row[8], prev[&actor]);
            assert!(row[2].as_i64().unwrap() < 25);
            let job = a.assignments[&Actor(actor)];
            assert_eq!(job.role, Role::Cover);
            assert_eq!(job.focus, None);
        }
        let (_, hold) = frame(&mut c, t, districts(false, false, 85), 64, None);
        assert!(!local(&hold).is_empty());
        let (_, back) = frame(&mut c, t, districts(false, false, 85), 112, None);
        assert!(local(&back).is_empty());
        assert!(
            list(&back, "units")
                .iter()
                .any(|x| x[7] == "rejoin" && x[5] == x[8])
        );
        let (_, rest) = frame(&mut c, t, districts(false, false, 85), 192, None);
        assert!(list(&rest, "units").iter().all(|x| x[7] == "mission"));
    });
}
#[test]
fn local_alarm_prefers_one_coherent_squad() {
    with_map(&base(), &[], |t| {
        let mut c = Commander::default();
        let (_, initial) = frame(&mut c, t, districts(false, false, 100), 0, None);
        let team = list(&initial, "units")
            .iter()
            .map(|v| {
                (
                    v[0].as_u64().unwrap(),
                    (v[5].as_u64().unwrap(), v[2].as_i64().unwrap()),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let (_, alert) = frame(&mut c, t, districts(false, false, 85), 16, None);
        let rows = local(&alert);
        assert!(!rows.is_empty(), "{alert}");
        let homes = rows
            .iter()
            .map(|r| {
                let actor = r[0].as_u64().unwrap();
                assert_eq!(r[2].as_i64().unwrap(), team[&actor].1, "{r}");
                team[&actor].0
            })
            .collect::<BTreeSet<_>>();
        assert_eq!(homes.len(), 1, "alarm split across squads: {alert}");
    });
}

#[test]
fn no_cross_district_pull_after_relief_and_stale_orders_fall_out() {
    with_map(&base(), &[], |t| {
        let mut c = Commander::default();
        let (_, west) = frame(&mut c, t, districts(true, false, 100), 0, None);
        assert!(local(&west).iter().all(|r| r[2].as_i64().unwrap() < 25));
        let (_, east) = frame(&mut c, t, districts(false, true, 100), 16, None);
        assert!(
            local(&east)
                .iter()
                .any(|r| r[2].as_i64().unwrap() > 25 && r[9].as_i64().unwrap() > 25)
        );
        let (_, clear) = frame(&mut c, t, districts(false, false, 100), 640, None);
        assert!(local(&clear).is_empty());
        assert!(list(&clear, "units").iter().all(|x| x[7] == "mission"));
    });
}
