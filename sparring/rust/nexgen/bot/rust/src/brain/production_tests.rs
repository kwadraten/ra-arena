use super::*;
use prost::Message;
use serde_json::{json, Value};
fn dec<T: serde::de::DeserializeOwned>(r: &Value) -> T {
    serde_json::from_value(r.clone()).unwrap()
}
#[test]
fn queue26_invalid_flag_must_not_reserve_an_order() {
    let Some(root)=root() else{return};
    let room=root.join("rooms/valley-cash-gas25a");
    let load=|f:&str|std::fs::read(room.join(f)).unwrap();
    let initial=GameState::decode(&*load("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let mut w=World::new(&root.join("reference/YURI"),&initial,&map).unwrap();
    let meta=load("nx_building_specs.txt");
    let pid=std::str::from_utf8(meta.split(|&b|b==9).nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&room,pid,&initial);
    let mut s=GameState::decode(&*std::fs::read(root.join("queue26-early.pb")).unwrap()).unwrap();
    let intel=Default::default();
    for (setting,bad) in [(Some("no"),false),(None,false),(Some("true"),false),(Some("0"),false),
                        (Some("maybe"),true),(Some(""),true),(Some("yes ;text"),true)] {
        let mut b=Brain::new(s.houses[0].array_index,s.houses[0].self_);
        for f in [101,102] {
            s.current_frame=f;
            let cfg=w.cfg.special.entry("Settings".into()).or_default();
            cfg.remove("Enabled");
            if let Some(flag)=if f==101{setting}else{Some("ON")}{cfg.insert("Enabled".into(),flag.into());}
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            assert!(v.unit_eligible(w.producible("FV").unwrap()));
            b.tasks.refresh(&v,&mut b.operations);
            b.production.orders[3]=Some(Choice::one("FV",1.));
            let mut busy=b.busy_queues(&v);
            let mut p=Plan::default();
            b.order_tasks(&v,&mut p,&mut busy);
            b.submit_units(&v,&mut p,&busy);
            let orders=p.orders.iter().filter(|o|o.op==1&&v.w.types[&o.target].reg_id=="FV").count();
            assert_eq!(orders,usize::from(f==102||!bad),"{setting:?} f={f}");
        }
    }
}

fn root() -> Option<std::path::PathBuf> {
    std::env::var_os("NX_EVIDENCE").map(Into::into)
}
fn read(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(root().unwrap().join(name)).unwrap()).unwrap()
}
#[test]
fn production_replay() {
    let Some(root) = root() else { return };
    let cases = read("production-real.json");
    let mut count = 0;
    let mut errors = BTreeMap::new();
    for (name, frames) in cases.as_object().unwrap() {
        let out = root.join("rooms").join(name);
        let data = root.join("miner-replay").join(name);
        let fetch = |n: &str| std::fs::read(out.join(n)).unwrap();
        let q = NavalMapQuery::decode(&*fetch("map.pb")).unwrap();
        let init = GameState::decode(&*fetch("initial.pb")).unwrap();
        let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
        let mut w = World::new(&game, &init, &q).unwrap();
        let meta = fetch("nx_building_specs.txt");
        let pid = std::str::from_utf8(meta.split(|&b| b == b'\t').nth(2).unwrap())
            .unwrap()
            .parse()
            .unwrap();
        w.refresh_specs(&out, pid, &init);
        w.init_terrain(&MapData::decode(&*fetch("terrain.pb")).unwrap());
        let mut b = Brain::default();
        let mut last = String::new();
        for r in frames.as_array().unwrap() {
            let f = r["frame"].as_u64().unwrap();
            let ore = r["ore"].as_str().unwrap();
            if last != ore {
                w.update_minerals(MapData::decode(&*fetch(ore)).unwrap());
                last = ore.into();
            }
            let s =
                GameState::decode(&*std::fs::read(data.join(format!("{f}.pb"))).unwrap()).unwrap();
            w.refresh_fields(&s);
            let h = s.houses.iter().find(|h| h.array_index == 1).unwrap();
            b.id = 1;
            b.ptr = h.self_;
            let intel = Default::default();
            let snap = Snap::new(
                &intel,
                &w,
                &s,
                &[],
                [0, 0, 0, if r["all"] == true { 2 } else { 0 }],
                0,
                vec![],
            );
            let mut v = View::build(&snap, h);
            if b.origin != v.home || b.route.is_empty() {
                b.origin = v.home;
                b.route = w.nav.route(v.home, &[]);
            }
            v.populate(&b.route);
            b.mining.observe(&v);
            b.mining.update(&mut v);
            let excluded = dec::<HashSet<u32>>(&r["excluded"]);
            b.operations.members = s
                .objects
                .iter()
                .filter(|o| excluded.contains(&o.pointer_self))
                .map(task_book::id)
                .collect();
            assert!(w.listener.unit_rev > 0, "unit sheets not loaded");
            let input = Inventory::observe(&v, &b, r["cash"].as_f64());
            let ev = Evaluation::refresh(&input, &h.faction, all_tech(&v));
            let backlog = Queued::current(&v, &b);
            let mut eligible = w
                .types
                .values()
                .filter(|t| matches!(t.r#type, 3 | 16 | 40) && v.unit_eligible(t))
                .map(|t| &t.reg_id)
                .collect::<Vec<_>>();
            eligible.sort();
            let selection = ev.choose(
                &w,
                &h.faction,
                all_tech(&v),
                &b.mining,
                &backlog.regular,
                Intent::Normal,
                None,
                |t| v.unit_eligible(t),
            );
            let mut check = |key: &str, got: Value, want: &Value| {
                if !same(&got, want) {
                    let n = errors.entry(format!("{name}/{key}")).or_insert(0);
                    if *n == 0 {
                        eprintln!("{name} f={f} all={} {key} {}", r["all"], delta(&got, want));
                    }
                    *n += 1;
                }
            };
            for (k, value) in r["inputs"].as_object().unwrap() {
                let actual = match k.as_str() {
                    "OwnCounts" => json!(input.facts.own),
                    "EnemyCounts" => json!(input.facts.enemy),
                    _ => json!(input.variable(k)),
                };
                check(k, actual, value);
            }
            for (key, got) in [
                ("allowed", json!(eligible)),
                ("pending", json!(backlog.regular)),
                (
                    "scores",
                    json!(ev.scores.iter().collect::<BTreeMap<_, _>>()),
                ),
                (
                    "targets",
                    json!(ev.targets.iter().collect::<BTreeMap<_, _>>()),
                ),
                ("limits", json!(ev.limits)),
                ("bands", json!(ordinary_bands(ev.bands.as_deref().unwrap_or_default()))),
                ("miner", json!(b.mining.target)),
                ("caps", json!(b.mining.limits)),
            ] {
                check(key, got, &r[key]);
            }
            for (key, got) in export(&selection) {
                check(key, got, &r[key]);
            }
            count += 1;
        }
    }
    eprintln!("production {count} cases {errors:?}");
    assert_eq!(count, 297);
    assert!(errors.is_empty());
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_bool().map(flag))
}
fn same(a: &Value, b: &Value) -> bool {
    if let Some((x, y)) = number(a).zip(number(b)) {
        return (x - y).abs() < 1e-9;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, a)| y.get(k).is_some_and(|b| same(a, b)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b))
        }
        _ => a == b,
    }
}
fn delta(a: &Value, b: &Value) -> String {
    if let (Some(x), Some(y)) = (a.as_object(), b.as_object()) {
        return x
            .keys()
            .chain(y.keys())
            .filter(|k| !same(&a[*k], &b[*k]) || x.contains_key(*k) != y.contains_key(*k))
            .take(5)
            .map(|k| format!("{k} {} vs {}", a[k], b[k]))
            .collect::<Vec<_>>()
            .join(", ");
    }
    format!("{a} vs {b}")
}
fn export(s: &Selection) -> [(&'static str, Value); 4] {
    let mut o = json!({});
    let mut b = json!({});
    for q in 2..6 {
        if let Some(c) = &s.orders[q] {
            o[q.to_string()] = json!([c.reg, c.value]);
        }
        if !s.budget[q].is_empty() {
            b[q.to_string()] = json!(s.budget[q]
                .iter()
                .map(|c| json!([c.reg, c.value, c.count]))
                .collect::<Vec<_>>());
        }
    }
    [
        ("orders", o),
        ("budget", b),
        ("load", json!(s.loadout)),
        ("priority", json!(s.counter_loadout)),
    ]
}
#[test]
fn production_changed_conditions() {
    let Some(dir) = root() else { return };
    let path = dir.join("rooms/heck-reactor-after");
    let load = |n: &str| std::fs::read(path.join(n)).unwrap();
    let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let s = GameState::decode(&*load("initial.pb")).unwrap();
    let w = World::new(&game, &s, &NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
    assert!(w.listener.unit_rev > 0);
    let data: Vec<Value> = serde_json::from_reader(flate2::read::GzDecoder::new(
        std::fs::File::open(dir.join("production-cases.json.gz")).unwrap(),
    ))
    .unwrap();
    let mut errors = BTreeMap::new();
    for (i, r) in data.iter().enumerate() {
        let allowed: HashSet<String> = dec(&r["allowed"]);
        let mut obs = mining::Observations::default();
        obs.target = dec(&r["miner"]);
        obs.limits = dec(&r["caps"]);
        let ev = Evaluation {
            targets: dec::<HashMap<_, _>>(&r["targets"]).into_iter().collect(),
            scores: dec::<HashMap<_, _>>(&r["scores"]).into_iter().collect(),
            limits: dec(&r["limits"]),
            own: dec(&r["own"]),
            ..Default::default()
        };
        let intent = match r["intent"].as_str().unwrap() {
            "force_mcv" => Intent::Replace(r["needs"] == true),
            "only_miners" => Intent::Miners,
            "stop" => Intent::Stop,
            _ => Intent::Normal,
        };
        let selected = ev.choose(
            &w,
            r["nation"].as_str().unwrap(),
            r["all"] == true,
            &obs,
            &dec(&r["pending"]),
            intent,
            dec(&r["cap"]),
            |t| allowed.contains(&t.reg_id),
        );
        for (key, got) in export(&selected) {
            if !same(&got, &r[key]) {
                let n = errors.entry(key).or_insert(0);
                if *n < 3 {
                    eprintln!(
                        "case {i} nation={} {key} {}",
                        r["nation"],
                        delta(&got, &r[key])
                    );
                }
                *n += 1;
            }
        }
    }
    eprintln!("selection {} inputs {errors:?}", data.len());
    assert_eq!(data.len(), 1800);
    assert!(errors.is_empty());
}

fn test_world() -> Option<World> {
    let path = root()?.join("rooms/heck-reactor-after");
    let load = |n: &str| std::fs::read(path.join(n)).unwrap();
    let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    Some(
        World::new(
            &game,
            &GameState::decode(&*load("initial.pb")).unwrap(),
            &NavalMapQuery::decode(&*load("map.pb")).unwrap(),
        )
        .unwrap(),
    )
}
fn fixture(w: &World) -> Inventory<'_> {
    let mut facts = Facts::default();
    facts.countries.push("Arabs");
    facts.vars.extend([
        ("CashAfterT", 5000.),
        ("NoEnemyLandConnection", 0.),
        ("EnemyHasInfantryKillers", 0.),
        ("EatenFieldsValue", 0.),
        ("EnemyLandArmyValue", 0.),
        ("OwnAndAlliedLandArmyValue", 0.),
        ("InitialEnemyLandDistance", 150.),
    ]);
    Inventory {
        owner: 0, w,
        facts,
        bases: vec![],
        foes: vec![],
        infantry: Default::default(),
        killers: Default::default(),
        allied: false,
    }
}
#[test]
fn production_revisions() {
    let Some(mut w) = test_world() else { return };
    let out = root().unwrap().join("unit-swaps");
    let steps: Vec<(String, u64, f64, String, f64, String)> =
        dec(&read("unit-swaps/manifest.json"));
    let mut listener = reload::Listener::default();
    for (i, (name, revision, base, limit, rate, condition)) in steps.into_iter().enumerate() {
        // Different directories are independent simulated workbook publications.
        let game = out.join(i.to_string());
        listener.update_units(&game, &mut w.cfg, &w.catalog.countries);
        assert_eq!(listener.unit_rev, revision, "{name}");
        listener.update_units(&game, &mut w.cfg, &w.catalog.countries);
        assert_eq!(listener.unit_rev, revision);
        let rule = listener.production.scores["Nod"]
            .iter()
            .find(|r| r.unit == "HTNK")
            .unwrap();
        let input = fixture(&w);
        assert_eq!(rule.score(&input, 0), Some(base));
        assert_eq!(rule.limit.is_some(), !limit.is_empty());
        assert_eq!(
            cell(&w.cfg.counter["Nod"][0], 5).parse::<f64>().unwrap(),
            rate
        );
        assert_eq!(cell(&w.cfg.counter["Nod"][0], 6), condition);
        let mut input = fixture(&w);
        input.facts.enemy.insert("JUMPJET", 4);
        let rows = counters::policies(&w.cfg.counter, &w.catalog.countries, "Russians", false);
        let values = counters::calculate(&input.facts, &rows, |s| {
            listener.production.conditions[s].evaluate(&input).unwrap() != 0.
        });
        assert_eq!(
            values.get("HTK").copied().unwrap_or_default(),
            if condition.is_empty() {
                (4. * rate).ceil() as i32
            } else {
                0
            }
        );
    }
    eprintln!("17 workbook pairs, 6 valid revisions, 11 rejected pairs, conditioned targets and column order");
}
#[test]
fn production_early4() {
    let Some(w) = test_world() else { return };
    for nation in ["Americans", "French", "Alliance"] {
        let rule = w
            .listener
            .production
            .rows(&w.catalog.countries, nation, false)
            .into_iter()
            .find(|r| r.unit == "JUMPJET")
            .unwrap();
        assert_eq!(rule.base.evaluate(&fixture(&w)), Some(20.));
        assert_eq!(ordinary_bands(rule.bands.as_deref().unwrap()), [(7560, 3), (12600, 6)]);
    }
    assert_eq!(w.cfg.passengers["DESOHTK"].vehicle, "HTK");
    assert_eq!(w.cfg.passengers["DESOHTK"].crew, ["DESO"]);
    assert!(parse_bands("[0,3T],3\n(4T,6T],6").is_err());
    let bands = &parse_bands("[0,6T],3\n(6T,10T],6").unwrap();
    let mut stage = Admissions::default();
    assert_eq!(stage.remaining((1, 10), 7561, 0, bands), Some(6));
    for _ in 0..6 {
        stage.admitted();
    }
    assert_eq!(stage.remaining((1, 10), 12600, 0, bands), Some(0));
    assert_eq!(stage.remaining((1, 10), 12601, 0, bands), None);
    assert_eq!(stage.remaining((1, 10), 5, 0, bands), Some(3));
    assert_eq!(stage.remaining((1, 11), 7560, 1, bands), Some(2));
    assert_eq!(stage.remaining((1, 11), 7561, 0, bands), Some(5));
    assert_eq!(stage.remaining((2, 11), 7561, 0, bands), Some(6));
    let mut batches = Selection::default();
    for (id, count) in [
        ("JUMPJET", Some(2)),
        ("E1", Some(5)),
        ("JUMPJET", None),
        ("JUMPJET", Some(5)),
    ] {
        batches.budget[2].push(Choice {
            reg: id.into(),
            count,
            value: 1.,
        });
    }
    batches.cap(3);
    assert_eq!(
        batches.budget[2]
            .iter()
            .map(|c| c.count)
            .collect::<Vec<_>>(),
        [Some(2), Some(5), Some(1)]
    );
}
#[test]
fn production_house_choices() {
    let Some(mut w) = test_world() else { return };
    if w.by("SUB").is_none() {
        let mut t = w.by("SQD").unwrap().clone();
        t.reg_id = "SUB".into();
        t.pointer_self = u32::MAX;
        w.types.insert(u32::MAX, t);
        w.ids.insert("SUB".into(), u32::MAX);
    }
    let mut ev = Evaluation::default();
    let mut obs = mining::Observations::default();
    ev.scores.extend(
        [
            ("HTNK", 70.),
            ("HTK", 50.),
            ("E2", 20.),
            ("DOG", 10.),
            ("SUB", 25.),
        ]
        .map(|(s, v)| (s.into(), v)),
    );
    let run = |ev: &Evaluation, m: &mining::Observations, intent: Intent, pending: Counts| {
        ev.choose(&w, "Arabs", false, m, &pending, intent, None, |_| true)
    };
    let regular =
        |ev: &Evaluation, m: &mining::Observations| run(ev, m, Intent::Normal, Counts::new());
    let vehicle = |ev: &Evaluation, m: &mining::Observations| {
        regular(ev, m).orders[3].as_ref().unwrap().reg.clone()
    };
    ev.targets.insert("HTK".into(), 4);
    ev.own.extend([("HTK".into(), 6), ("HTNK".into(), 7)]);
    assert_eq!(vehicle(&ev, &obs), "HTK");
    ev.own.insert("HTK".into(), 10);
    assert_eq!(vehicle(&ev, &obs), "HTNK");
    ev.own.clear();
    obs.target = Some(3);
    let s = regular(&ev, &obs);
    assert_eq!(
        s.orders
            .iter()
            .flatten()
            .map(|c| c.reg.as_str())
            .collect::<Vec<_>>(),
        ["E2", "HTK", "SUB"]
    );
    ev.own.insert("HTK".into(), 4);
    assert_eq!(vehicle(&ev, &obs), "HARV");
    ev.own.insert("HARV".into(), 3);
    assert_eq!(vehicle(&ev, &obs), "HTNK");
    ev.own.insert("HTK".into(), 3);
    assert_eq!(vehicle(&ev, &obs), "HTK");
    ev.targets.insert("HTK".into(), 100);
    for (intent, queued, expected) in [
        (Intent::Stop, 0, None),
        (Intent::Miners, 0, Some("HARV")),
        (Intent::Replace(false), 0, None),
        (Intent::Replace(true), 1, None),
        (Intent::Replace(true), 0, Some("SMCV")),
    ] {
        let selection = run(&ev, &obs, intent, Counts::from([("SMCV".into(), queued)]));
        assert_eq!(
            selection
                .orders
                .iter()
                .flatten()
                .map(|c| c.reg.as_str())
                .collect::<Vec<_>>(),
            expected.into_iter().collect::<Vec<_>>()
        );
    }
    ev.own.clear();
    ev.targets.clear();
    obs.target = None;
    ev.scores.retain(|s, _| s.starts_with("HT"));
    for _ in 0..120 {
        let id = vehicle(&ev, &obs);
        *ev.own.entry(id).or_default() += 1;
    }
    assert_eq!(
        ev.own,
        Counts::from([("HTNK".into(), 70), ("HTK".into(), 50)])
    );
    ev.scores.insert("HTNK".into(), 0.);
    ev.scores.insert("HTK".into(), -20.);
    assert!(regular(&ev, &obs).orders.iter().all(Option::is_none));
}
#[test]
fn production_dog_limits() {
    let Some(w) = test_world() else { return };
    let mut input = fixture(&w);
    let check = |f: &mut Inventory, rhinos, dogs, pending_dogs, pending_rhinos, quota| {
        f.facts.own = HashMap::from([("HTNK", rhinos), ("DOG", dogs)]);
        let mut ev = Evaluation::refresh(f, "Arabs", false);
        if quota {
            ev.targets.insert("DOG".into(), 20);
            ev.scores.insert("E2".into(), 10.);
        }
        let pending = Counts::from([
            ("DOG".into(), pending_dogs),
            ("HTNK".into(), pending_rhinos),
        ]);
        let selection = ev.choose(
            &w,
            "Arabs",
            false,
            &Default::default(),
            &pending,
            Intent::Normal,
            None,
            |t| t.reg_id == "DOG" || quota && t.reg_id == "E2",
        );
        (
            ev.limits["DOG"].unwrap(),
            ev.scores["DOG"],
            selection.orders[2].as_ref().map(|r| r.reg.clone()),
            selection.budget[2]
                .iter()
                .filter(|c| c.reg == "DOG")
                .map(|c| c.count.unwrap())
                .sum::<i64>(),
        )
    };
    for (rhinos, limit) in [(0, 0), (1, 1), (2, 3), (3, 4), (5, 7), (10, 15)] {
        for dogs in [0, (limit - 1i32).max(0), limit, limit + 1] {
            let (actual, _, order, _) = check(&mut input, rhinos, dogs, 0, 0, false);
            assert_eq!(actual, i64::from(limit));
            assert_eq!(order.as_deref(), (dogs < limit).then_some("DOG"));
        }
    }
    assert_eq!(
        check(&mut input, 3, 3, 0, 0, false).2.as_deref(),
        Some("DOG")
    );
    assert_eq!(check(&mut input, 3, 3, 1, 0, false).2, None);
    assert_eq!(check(&mut input, 1, 1, 0, 1, false).2, None);
    for q in [false, true] {
        assert_eq!(check(&mut input, 3, 1, 1, 0, q).3, 2);
    }
    for (r, q, expected) in [(2, false, "DOG"), (1, true, "E2"), (2, false, "DOG")] {
        assert_eq!(check(&mut input, r, 2, 0, 0, q).2.unwrap(), expected);
    }
    assert_eq!(check(&mut input, 20, 25, 0, 0, false), (30, 0., None, 0));
}

#[test]
fn uq23_same_queue_cannot_repeat_between_publication_and_receipt(){
    let Some(root)=root()else{return};
    let out=root.join("rooms/valley-cash-guard7");
    let read=|n:&str|std::fs::read(out.join(n)).unwrap();
    let init=GameState::decode(&*read("initial.pb")).unwrap();
    let q=NavalMapQuery::decode(&*read("map.pb")).unwrap();
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut w=World::new(&game,&init,&q).unwrap();
    let meta=read("nx_building_specs.txt");
    let pid=std::str::from_utf8(meta.split(|&b|b==9).nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&out,pid,&init);
    let data:Value=serde_json::from_slice(&read("uq23-pairs.json")).unwrap();
    let pairs=data["pairs"].as_array().unwrap();
    assert_eq!(pairs.len(),7);
    let mut duplicated=vec![];
    for pair in pairs {
        let a=&pair[0];let b=&pair[1];
        let f:u32=dec(&a["f"]);let next:u32=dec(&b["f"]);
        assert!(next>f && next<dec(&a["ack"]));
        let s=GameState::decode(&*read(&format!("uq23-{next}.pb"))).unwrap();
        let seat:i32=dec(&a["seat"]);
        let h=s.houses.iter().find(|h|h.array_index==seat).unwrap();
        let ty=w.by(a["reg"].as_str().unwrap()).unwrap();
        let q=Order::factory(seat,ty,1);
        let mut brain=Brain::new(seat,h.self_);
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,h);
        let mut p=Plan::default();
        assert!(brain.start(&v,ty,&mut p),"positive control {a}");
        p.orders.clear();
        brain.sent(q,f);
        if brain.start(&v,ty,&mut p){duplicated.push((seat,f,next));}
        p.orders.clear();
        let reply=Receipt{order:q,frame:f,status:1,code:0,age:0.0};
        brain.ack(dec(&a["ack"]),&reply,&w);
        assert!(brain.start(&v,ty,&mut p),"release after the matching receipt {a}");
    }
    assert!(duplicated.is_empty(),"duplicated {duplicated:?}");
}

#[test]
fn fighter_boundaries_and_pending_match_workbook() {
    let Some(w) = test_world() else {return};
    let data=read("air23-original.json");
    let row=w.listener.production.scores["Alliance"].iter().find(|r|r.unit=="BEAG").unwrap();
    let mut ctx=fixture(&w);
    assert_eq!(row.score(&ctx,0),None,"without strategic observation the score is unavailable");
    let samples:Vec<(i32,Option<f64>,bool,i32,i32)>=dec(&data["score"]);
    assert_eq!(samples.len(),320);
    for (cash,distance,sea,grade,want) in samples {
        ctx.facts.vars.extend([("CashAfterT",cash as f64),("NoEnemyLandConnection",flag(sea)),
          ("EnemyBuildingLandDistance",distance.unwrap_or(f64::INFINITY)),("TeamBattleGrade",grade as f64)]);
        assert_eq!(row.score(&ctx,0).unwrap().max(0.).floor(),want as f64);
    }
    let samples:Vec<(i32,i32,i32,f64)>=dec(&data["bonus"]);
    assert_eq!(samples.len(),243);
    for (demand,owned,docks,want) in samples {
        assert_eq!(fighters::bonus(f64::from(demand),owned,docks,row.penalty),want)
    }
    // Keep other aircraft occupying a berth. Queued planes do not spend
    // the same berth twice. Test both normal radar and American radar.
    ctx.facts.vars.extend([("CashAfterT",8000.),("NoEnemyLandConnection",1.),
        ("EnemyBuildingLandDistance",70.),("TeamBattleGrade",2.)]);
    for pads in 0..=2 {
        for own in 0..=8 {
            for other in [0,1] {
                for in_flight in 0..=1 {
                    for airport in ["GAAIRC","AMRADR"] {
                        ctx.facts.own=HashMap::from([(airport,pads),("BEAG",own),("ORCA",other)]);
                        let ev=Evaluation::refresh(&ctx,"Alliance",false);
                        let pending=Counts::from([("BEAG".into(),in_flight)]);
                        let choice=ev.choose(&w,"Alliance",false,&Default::default(),&pending,Intent::Normal,None,|t|t.reg_id=="BEAG");
                        let need=(4*pads-own-other-in_flight).max(0);
                        assert_eq!(choice.orders[5].is_some(),need>0);
                        assert_eq!(choice.budget[5].iter().filter(|c|c.reg=="BEAG").map(|c|c.count.expect("fighter budget must be finite")).sum::<i64>(),i64::from(need));
                    }
                }
            }
        }
    }
}

#[test]
fn fighter_original_frames() {
    let Some(root)=root() else{return};
    let inputs=read("fighter23-inputs/inputs.json");
    let mut checked=0;
    for tag in inputs.as_object().unwrap().keys() {
        let out=root.join("rooms").join(tag);
        let load=|path:&str|std::fs::read(out.join(path)).unwrap();
        let init=GameState::decode(&*load("initial.pb")).unwrap();
        let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
        let mut w=World::new(&game,&init,&NavalMapQuery::decode(&*load("map.pb")).unwrap()).unwrap();
        w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
        let meta=load("nx_building_specs.txt");
        let pid=std::str::from_utf8(meta.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
        w.refresh_specs(&out,pid,&init);
        let cases:Value=serde_json::from_slice(&load("air23-check.json")).unwrap();
        let mut b=Brain::default();
        for row in cases.as_array().unwrap(){
            let f=row["f"].as_u64().unwrap();
            let bytes=std::fs::read(root.join("fighter23-inputs").join(tag).join(format!("{f}.pb"))).unwrap();
            let s=GameState::decode(&*bytes).unwrap();
            w.refresh_fields(&s);
            let h=s.houses.iter().find(|h|h.array_index==1).unwrap();
            b.id=1;b.ptr=h.self_;
            let intel=Default::default();
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let mut v=View::build(&snap,h);
            if b.origin!=v.home || b.route.is_empty(){
                b.origin=v.home;
                b.route=w.nav.route(v.home,&[]);
            }
            v.populate(&b.route);
            let ctx=&row["context"];
            let cash=ctx["CashAfterT"].as_f64().unwrap();
            v.facts.vars.insert("CashAfterT",cash);
            assert_eq!(v.facts.var("NoEnemyLandConnection")!=0.,ctx["NoEnemyLandConnection"].as_bool().unwrap());
            b.fighters.update(&mut v);
            let input=Inventory::observe(&v,&b,Some(cash));
            let ev=Evaluation::refresh(&input,&h.faction,false);
            b.fighters.evaluated(&ev);
            let trace=b.fighters.trace().unwrap();
            let id=row["reg"].as_str().unwrap();
            for (a,z) in [(&trace["docks"],&row["docks"]),(&trace["owned"],&row["owned"]),
                (&trace["demand"][id],&row["demand"]),(&trace["limits"][id],&row["limit"]),
                (&trace["pull"],&row["pull"]),(&trace["distance"],&ctx["EnemyBuildingLandDistance"]),
                (&trace["grade"],&ctx["TeamBattleGrade"])] {
                assert!(same(a,z),"{tag} frame {f} got {a} vs {z} trace {trace}");
            }
            checked+=1;
        }
    }
    assert_eq!(checked,163);
}


#[test]
fn unit_facts_from_reference() {
    if root().is_none() { return }
    check_unit_facts("egypt-fortorders10", &read("facts23-ref.json"), (182, 42626));
}

#[test]
fn unit_facts_loaded_vehicles() {
    if root().is_none() { return }
    let captured = read("facts23-vehicles.json");
    let rooms = captured.as_object().unwrap();
    assert_eq!(rooms.len(), 8);
    for (room, snapshots) in rooms {
        check_unit_facts(room, snapshots, (4, 144));
    }
}

fn check_unit_facts(room: &str, cases: &Value, expected: (usize, usize)) {
    let root = root().unwrap();
    let mut errors = BTreeMap::new();
    let mut checked = 0;
    let mut samples = 0;
    let out = root.join("rooms").join(room);
    let fetch = |n: &str| std::fs::read(out.join(n)).unwrap();
    let q = NavalMapQuery::decode(&*fetch("map.pb")).unwrap();
    let init = GameState::decode(&*fetch("initial.pb")).unwrap();
    let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut w = World::new(&game,&init,&q).unwrap();
    let meta = fetch("nx_building_specs.txt");
    let pid = std::str::from_utf8(meta.split(|&b| b == b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&out,pid,&init);
    w.init_terrain(&MapData::decode(&*fetch("terrain.pb")).unwrap());
    assert!(w.listener.unit_rev > 0);
    assert_eq!(w.cfg.passengers.len(),6);
    for r in cases.as_array().unwrap() {
        let data = r["data"].as_str().unwrap();
        let raw:Vec<_>=(0..data.len()).step_by(2).map(|i|u8::from_str_radix(&data[i..i+2],16).unwrap()).collect();
        let s = GameState::decode(&*raw).unwrap();
        let h = s.houses.iter().find(|h| h.array_index == 1).unwrap();
        let mut b = Brain::default();
        b.id = 1;
        b.ptr = h.self_;
        let intel = Default::default();
        let snap = Snap::new(&intel,&w,&s,&[],[0,0,0,if r["all"]==true{2}else{0}],0,vec![]);
        let mut v = View::build(&snap,h);
        b.origin = v.home;
        b.route = w.nav.route(v.home,&[]);
        v.populate(&b.route);
        b.mining.observe(&v);
        b.mining.update(&mut v);
        let excluded = dec::<HashSet<u32>>(&r["excluded"]);
        b.operations.members = s.objects.iter().filter(|o|excluded.contains(&o.pointer_self)).map(task_book::id).collect();
        let input = Inventory::observe(&v,&b,None);
        let mut check = |key:&str,args:&Value,got:Value,want:&Value| {
            if !same(&got,want) {
                let n = errors.entry(key.to_owned()).or_insert(0);
                if *n < 4 { eprintln!("case {} {}{} {}",r["label"],key,args,delta(&got,want)); }
                *n+=1;
            }
        };
        for (k,val) in r["vals"].as_object().unwrap() {
            let got=match k.as_str() {
                "OwnCounts"=>json!(input.facts.own),
                "EnemyCounts"=>json!(input.facts.enemy),
                _=>json!(input.variable(k)),
            };
            check(k,&Value::Null,got,val);
        }
        for op in r["calls"].as_array().unwrap() {
            let name=op[0].as_str().unwrap();
            let args:Vec<_>=op[1].as_array().unwrap().iter().map(|x|match x.as_str(){
                Some(s)=>formula::Value::Text(s.into()),
                None=>formula::Value::Number(x.as_f64().unwrap())
            }).collect();
            check(name,&op[1],json!(input.invoke(name,&args)),&op[2]);
            checked+=1;
        }
        samples+=1;
    }
    assert_eq!((samples,checked),expected);
    assert!(errors.is_empty(),"{errors:?}");
}

#[test]
fn lan_factory_receipt_and_old_snapshot_cannot_queue_a_second_unit(){
    let Some(root)=root()else{return};
    let d=root.join("rooms/lan23-soviet38");
    let load=|name:&str|std::fs::read(d.join(name)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&map).unwrap();
    let meta=load("p0/nx_building_specs.txt");
    let pid=std::str::from_utf8(meta.split(|&b|b==9).nth(2).unwrap()).unwrap().parse().unwrap();
    assert!(w.refresh_specs(&d.join("p0"),pid,&init));
    let old=GameState::decode(&*load("factory1828.pb")).unwrap();
    let next=GameState::decode(&*load("factory1832.pb")).unwrap();
    let house=|s:&GameState|s.houses.iter().position(|h|h.array_index==2).unwrap();
    let ty=w.by("E2").unwrap();
    let q=Order::factory(2,ty,1);
    let intel=Default::default();
    let snap=Snap::new(&intel,&w,&old,&[],[0;4],0,vec![]);
    let v=View::build(&snap,&old.houses[house(&old)]);
    assert!(v.factories.iter().all(|(_,_,t)|queue(t)!=queue(ty)));
    let later=Snap::new(&intel,&w,&next,&[],[0;4],0,vec![]);
    let after=View::build(&later,&next.houses[house(&next)]);
    assert!(after.factories.iter().any(|(_,o,t)|t.reg_id=="E2"&&o.unique_id==1073302));
    let mut b=Brain::new(2,v.h.self_);
    let start=|b:&mut Brain,t:&Type|b.start(&v,t,&mut Plan::default());
    assert!(start(&mut b,ty));
    let reply=|frame,status|Receipt{order:q,frame,status,code:if status==1{0}else{-32},age:0.0};
    b.sent(q,1816);
    b.ack(1828,&reply(1815,1),&w);
    assert_eq!(b.producing.get(&ty.pointer_self),Some(&1816));
    b.ack(1828,&reply(1816,2),&w);
    assert!(start(&mut b,ty),"rejections permit a normal retry");
    let mut b=Brain::new(2,v.h.self_);
    b.sent(q,1816);
    assert!(!start(&mut b,ty));
    b.ack(1828,&reply(1816,1),&w);
    assert!(b.producing.is_empty());
    assert!(!start(&mut b,ty),"old map and new successful receipt");
    let other=w.types.values().find(|t|queue(t)==2 && t.pointer_self!=ty.pointer_self &&
        start(&mut Brain::new(2,v.h.self_),t)).expect("other buildable infantry");
    assert!(!start(&mut b,other));
    assert!(b.accepted_queue.iter().enumerate().all(|(k,f)|*f==if k==2{Some(1828)}else{None}));
    let mut free=old.clone();
    free.current_frame+=1;
    let fresh=Snap::new(&intel,&w,&free,&[],[0;4],0,vec![]);
    assert!(b.start(&View::build(&fresh,&free.houses[house(&free)]),ty,&mut Plan::default()),
        "next free observation can issue at once");
}

#[test]
fn lan_superseded_move_keeps_new_order_and_normal_failure_still_retries(){
    let Some(root)=root()else{return};
    let d=root.join("rooms/lan23-beam-before");
    let load=|name:&str|std::fs::read(d.join(name)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&map).unwrap();
    let mut b=Brain::new(3,init.houses.iter().find(|h|h.array_index==3).unwrap().self_);
    let actor=init.objects.iter().find(|o|o.unique_id==1073197).unwrap().pointer_self;
    let old=Order{op:7,kind:0x77,seat:3,actor,heap:1073197,x:136*256+128,y:124*256+128,..Default::default()};
    let latest=Order{x:135*256+128,y:125*256+128,..old};
    b.sent(old,257);
    b.sent(latest,263);
    b.ack(276,&Receipt{order:latest,frame:263,status:1,code:0,age:0.0},&w);
    b.ack(282,&Receipt{order:old,frame:257,status:2,code:-33,age:0.0},&w);
    assert_eq!((b.last[&actor].0.x,b.last[&actor].1),(latest.x,263));
    assert!(!b.timers.contains_key(&(7,actor)));
    b.sent(latest,282);
    b.ack(288,&Receipt{order:latest,frame:282,status:2,code:-12,age:0.0},&w);
    assert!(!b.last.contains_key(&actor));
    assert_eq!(b.timers[&(7,actor)],304);
}

#[test]
fn scored_mcv_is_not_a_replacement_request() {
    let Some(root)=root() else {return};
    let rooms=root.join("rooms/valley-cash-layout24a");
    let data=root.join("resume24/mcv24a");
    let load=|n:&str| std::fs::read(rooms.join(n)).unwrap();
    let r=read("resume24/mcv24a/reference.json");
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let q=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&q).unwrap();
    let pid=std::str::from_utf8(load("nx_building_specs.txt").split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&rooms,pid,&init);
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let mut n=0;
    for row in r.as_array().unwrap().iter().filter(|x|x["example"]==true && x["ingame"][0]=="AMCV") {
        let f:u32=dec(&row["f"]);
        let s=GameState::decode(&*std::fs::read(data.join(format!("{f}.pb"))).unwrap()).unwrap();
        w.update_minerals(MapData::decode(&*load(row["ore"].as_str().unwrap())).unwrap());
        w.refresh_fields(&s);
        let h=s.houses.iter().find(|h|h.array_index==3).unwrap();
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let mut v=View::build(&snap,h);
        assert!(v.own.iter().any(|o|w.yard(w.name(o))) && row["replace"]==false);
        let mut b=Brain::new(h.array_index,h.self_);
        b.origin=v.home;
        b.route=w.nav.route(v.home,&[]);
        v.populate(&b.route);
        b.mining.observe(&v);
        b.mining.update(&mut v);
        b.operations.members=dec(&row["reserved"]);
        v.facts.vars.insert("CashAfterT",dec(&row["cash"]));
        b.choose_units(&v,Intent::Normal);
        let ty=w.by(row["expected"].as_str().unwrap()).unwrap();
        assert_eq!(ty.reg_id,"AMCV");
        assert!(row["sends"].as_array().unwrap().contains(&json!("AMCV")));
        let choice=b.production.orders[3].as_ref().unwrap();
        assert_eq!(choice.reg,ty.reg_id,"f={f}");
        assert!(same(&json!(choice.value),&row["score"]));
        let busy=[false;6];
        let mut p=Plan::default();
        let count=|p:&Plan|p.orders.iter().filter(|o|o.op==1&&o.target==ty.pointer_self).count();
        b.submit_units(&v,&mut p,&busy);
        assert_eq!(count(&p),1,"eligible scored order must reach factory f={f}");
        b.submit_units(&v,&mut p,&busy);
        assert_eq!(count(&p),1);
        let mut block=busy;block[3]=true;
        let mut empty=Plan::default();
        b.submit_units(&v,&mut empty,&block);
        assert_eq!(count(&empty),0);
        b.choose_units(&v,Intent::Replace(false));
        b.submit_units(&v,&mut empty,&busy);
        assert_eq!(count(&empty),0);
        b.choose_units(&v,Intent::Replace(true));
        b.submit_units(&v,&mut empty,&busy);
        assert_eq!(count(&empty),0,"recheck a stale explicit replacement request");
        n+=1;
    }
    assert!(n>=10);eprintln!("scored MCV: {n} real observations with a construction yard");
}

#[test]
fn select24_original_order_and_quota() {
    let Some(mut w) = test_world() else {return};
    let rows = read("resume24/py-select24b-cases.json");
    let outputs=choose24_recorded(&mut w,&rows);
    assert_eq!(outputs.len(),147);
    if let Some(path)=std::env::var_os("NX_SELECT_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&outputs).unwrap();
    }
}

fn choose24_recorded(w:&mut World,rows:&Value)->Vec<Value>{
    let mut outputs = Vec::new();
    for (index,row) in rows.as_array().unwrap().iter().enumerate(){
        let x=&row[0];
        let nation=x["nation"].as_str().unwrap();
        let allowed:HashSet<String>=dec(&x["allowed"]);
        w.ids.clear();
        w.types.clear();
        for (name,v) in x["types"].as_object().unwrap() {
            let ptr=dec(&v[0]);
            w.ids.insert(name.clone(),ptr);
            w.types.insert(ptr,Type{pointer_self:ptr,reg_id:name.clone(),r#type:dec(&v[1]),naval:dec(&v[2]),
                cost:dec(&v[3]),build_limit:dec(&v[4]),..Default::default()});
        }
        w.listener.production.scores.insert(nation.into(),x["penalty"].as_object().unwrap().iter().map(|(k,v)|
            Score{unit:k.clone(),base:Expr::compile("0").unwrap(),bonuses:vec![],penalty:dec(v),limit:None,bands:None}).collect());
        let mut m=mining::Observations::default();
        m.target=dec(&x["miner"]);m.limits=dec(&x["caps"]);
        let ev=Evaluation{
            targets:dec::<HashMap<_,_>>(&x["targets"]).into_iter().collect(),
            scores:dec::<HashMap<_,_>>(&x["scores"]).into_iter().collect(),
            limits:dec(&x["limits"]),own:dec(&x["own"]),..Default::default()
        };
        let intent=match x["intent"].as_str().unwrap(){
            "normal"=>Intent::Normal,"only_miners"=>Intent::Miners,"force_mcv"=>Intent::Replace(dec(&x["needs"])),
            "stop"=>Intent::Stop, other=>panic!("{other}")
        };
        let s=ev.choose(w,nation,false,&m,&dec(&x["pending"]),intent,None,|t|allowed.contains(&t.reg_id));
        let mut got=json!({"reason":{}});
        for (k,v) in export(&s){got[k]=v;}
        for (q,c) in s.orders.iter().enumerate(){
            let Some(c)=c else {continue};
            let key=q.to_string();
            got["orders"][&key].as_array_mut().unwrap().push(json!(c.count));
            got["reason"][&key]=if s.counter_queue[q] {json!("counter")}
                else if s.miner_queue[q]{json!("miners")}
                else if intent==Intent::Normal {json!(format!("regular_count={}",s.regular_surplus[&c.reg]))}
                else{json!(x["intent"])};
        }
        for (k,e) in row[1].as_object().unwrap(){
            assert!(same(&got[k],e),"case {index} {} {k} {}",x["case"],delta(&got[k],e));
        }
        outputs.push(json!([x,got]));
    }
    outputs
}

#[test]
fn quota24_miner_and_dog_contracts(){
    let Some(dir)=root()else{return};
    let Some(mut w)=test_world()else{return};
    let rows=read("resume24/quota24a/steps.json");
    let mut refreshed=vec![];
    let mut last="";
    for (i,row) in rows.as_array().unwrap().iter().enumerate(){
        let x=&row[0];let oracle=&row[1];
        let name=x["test"].as_str().unwrap();
        if last!=name{
            w.listener=reload::Listener::default();last=name;
        }
        let sheet=dir.join("resume24/quota24a").join(x["files"].as_str().unwrap());
        w.listener.update_units(&sheet,&mut w.cfg,&w.catalog.countries);
        let mut m=mining::Observations::default();
        let mut inv=fixture(&w);
        let f=&mut inv.facts;
        f.own.clear();
        for (n,v) in x["own"].as_object().unwrap(){f.own.insert(n.as_str(),dec(v));}
        for (n,k)in [("ore","EatenFieldsValue"),("army","OwnAndAlliedLandArmyValue"),("enemy","EnemyLandArmyValue"),("distance","InitialEnemyLandDistance")]{
            if x[n].is_null(){f.vars.remove(k);}
            else{f.vars.insert(k,if x[n]=="inf"{f64::INFINITY}else{dec(&x[n])});}
        }
        let mut policy=w.listener.mining.clone();
        if !x["min"].is_null()||!x["max"].is_null(){
            let mut data=w.cfg.counter.clone();
            let line=data.get_mut("Miners").unwrap().iter_mut().find(|r|cell(r,1)=="HARV").unwrap();
            line.resize(line.len().max(8),String::new());
            for (i,key)in [(6,"min"),(7,"max")]{line[i]=x[key].as_i64().map(|n|n.to_string()).unwrap_or_default();}
            policy=mining::Policy::read(&data).unwrap();policy.validate(&w.catalog.countries).unwrap();
        }
        if let Some(p)=policy.evaluate("Arabs",f,&mut m){f.vars.insert("SurvivalPressure",p);}
        let mut got=json!({"target":m.target,"caps":m.limits,"forecast":m.target.unwrap_or_else(||dec(&x["miners"])),
            "revision":w.listener.unit_rev,"ok":w.listener.unit_rev>0});
        if x["dog"]==true{
            let ev=Evaluation::refresh(&inv,"Arabs",false);
            got["dog_score"]=json!(ev.scores.get("DOG"));
            got["dog_limit"]=json!({});
            if let Some(cap)=ev.limits.get("DOG"){got["dog_limit"]["DOG"]=json!(cap);}
        }
        for (k,o) in got.as_object().unwrap(){
            assert!(same(o,&oracle[k]),"refresh {i} {name} {k} got {o} expected {}",oracle[k]);
        }
        refreshed.push(got);
    }
    let choices=read("resume24/quota24a/cases.json");
    let selected=choose24_recorded(&mut w,&choices);
    assert_eq!((refreshed.len(),selected.len()),(63,56));
    if let Some(file)=std::env::var_os("NX_QUOTA_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(file).unwrap(),&json!({"refresh":refreshed,"select":selected})).unwrap();
    }
}

#[test]
fn execution24_busy_ship_partial_cash_and_completed_units(){
    let Some(mut w)=test_world()else{return};
    let regs=["HTNK","HTK","HARV","E2","DOG","SUB","SMCV","DESO"];
    for (i,n)in regs.iter().enumerate(){
        let p=w.by(n).unwrap().pointer_self;
        let t=w.types.get_mut(&p).unwrap();
        t.cost=if *n=="HTK"{1000}else{100};
        t.build_limit=0;
        t.array_index=i as i32;
        t.tech_level=1;
        t.prerequisites.clear();
    }
    w.listener.mining=Default::default();
    w.listener.unit_rev=1;
    w.listener.production.scores.insert("Arabs".into(),
        [("HTNK",70),("HTK",50),("E2",20),("DOG",10),("SUB",25)].into_iter()
        .map(|(n,s)|Score{unit:n.into(),base:Expr::compile(&s.to_string()).unwrap(),bonuses:vec![],penalty:0.,limit:None,bands:None}).collect());
    let mut result=json!({});
    for case in ["busy","partial","completed"]{
        let h=House{array_index:3,self_:100,money:if case=="partial"{500}else{10000},
            cost_multiplier:1.,faction:"Arabs".into(),..Default::default()};
        let mut s=GameState{current_frame:100,tech_level:10,houses:vec![h.clone()],..Default::default()};
        for (i,n)in ["NAWEAP","NAHAND","NAYARD","CAOILD"].iter().enumerate(){
            let p=w.by(n).unwrap().pointer_self;
            s.objects.push(Object{pointer_self:20+i as u32,unique_id:220+i as u32,pointer_house:100,pointer_technotypeclass:p,
                object_type:6,on_map:true,health:100,..Default::default()});
        }
        for &n in match case {"partial"=> &[][..],"completed"=>&["E2","SUB"][..],_=>&["SUB"][..]}{
            let t=w.by(n).unwrap();
            let id=300+s.objects.len()as u32;
            s.objects.push(Object{pointer_self:id,unique_id:id,pointer_house:100,pointer_technotypeclass:t.pointer_self,
                object_type:if t.naval{1}else{15},in_limbo:true,health:100,..Default::default()});
            s.factories.push(Factory{owner:100,object:id,completed:case=="completed",..Default::default()});
        }
        let intel=Default::default();let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let mut v=View::build(&snap,&h);
        let mut b=Brain::new(3,100);b.opened=true;
        b.origin=v.home;b.route=w.nav.route(v.home,&[]);
        let mut p=Plan::default();
        let export=|q:&Order|json!([w.types[&q.target].reg_id,q.op,q.seat,q.kind,q.flag]);
        if case=="partial"{
            let ev=Evaluation{targets:[("HTK".to_string(),4)].into_iter().collect(),
                scores:[("HTNK",70.),("HTK",50.),("E2",20.),("DOG",10.),("SUB",25.)].into_iter().map(|(k,n)|(k.to_string(),n)).collect(),..Default::default()};
            b.production=ev.choose(&w,"Arabs",false,&b.mining,&Counts::default(),Intent::Normal,None,|t|v.unit_eligible(t));
            b.submit_units(&v,&mut p,&[false;6]);
            result[case]=json!(p.orders.iter().map(export).collect::<Vec<_>>());
            assert_eq!(result[case][0][0],"HTK");
            assert_eq!(result[case][1][0],"E2");
            assert!(p.orders.iter().all(|a|a.target!=w.by("HTNK").unwrap().pointer_self));
        }else{
            b.economy(&mut v,&mut p);
            if case=="busy"{
                let issued=p.orders.iter().filter(|a|a.op==1).copied().collect::<Vec<_>>();
                assert_eq!(issued.iter().map(|a|w.types[&a.target].reg_id.as_str()).collect::<Vec<_>>(),["HTNK","E2"]);
                result[case]=json!(issued.iter().map(export).collect::<Vec<_>>());
                for q in issued{b.sent(q,100);}
                p.orders.clear();
                let mut occupied=[false;6];
                for &(_,_,t)in &v.factories{occupied[queue(t)]=true;}
                b.submit_units(&v,&mut p,&occupied);
                result["repeat"]=json!(p.orders.iter().map(export).collect::<Vec<_>>());
                assert!(p.orders.is_empty());
            }else{
                let delivered=p.orders.iter().filter(|a|a.op==4).map(export).collect::<Vec<_>>();
                assert_eq!(delivered,json!([["E2",4,3,16,0],["SUB",4,3,40,1]]).as_array().unwrap().clone());
                result[case]=json!(delivered);
                p.orders.clear();
                assert!(b.start(&v,w.by("SUB").unwrap(),&mut p));
                result["direct"]=export(&p.orders[0]);
                assert_eq!(result["direct"],json!(["SUB",1,3,40,1]));
            }
        }
    }
    if let Some(file)=std::env::var_os("NX_EXECUTION_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(file).unwrap(),&result).unwrap();
    }
}

// Feed the same sea ranking and unit facts as the original per-country tests.
// Commander's ore observations are in leptons, the terrain map uses cells.
#[test]
fn facts24_original_teams_fields_and_profiles(){
    let Some(mut w)=test_world()else{return};
    let cases=read("resume24/facts24-raw1-cases.json");
    let initial=w.listener.mining.clone();
    let mut prior=String::new();
    let mut b=Brain::new(1,1);
    let mut output=vec![];
    let mut errors=0;
    let info=Default::default();
    w.ground.terrain.insert((0,0));w.map_failed=false;
    for (i,line)in cases.as_array().unwrap().iter().enumerate(){
        let (x,expected)=(&line[0],&line[1]);
        let name=x["name"].as_str().unwrap();
        if name!=prior{b=Brain::new(1,1);prior=name.to_string();}
        let mut actual=json!({});
        if x["op"]=="select"{
            let mut m=mining::Observations::default();m.target=dec(&x["target"]);m.limits=dec(&x["cap"]);
            let ev=Evaluation{own:dec(&x["own"]),scores:dec::<HashMap<_,_>>(&x["scores"]).into_iter().collect(),
                targets:dec::<HashMap<_,_>>(&x["targets"]).into_iter().collect(),limits:dec(&x["limits"]),..Default::default()};
            let chosen=ev.choose(&w,"Arabs",false,&m,&Counts::new(),Intent::Normal,None,|_|true);
            actual["vehicle"]=json!(chosen.orders[3].as_ref().map(|t|t.reg.as_str()));
        }else{
            let mut s=GameState{current_frame:dec(&x["frame"]),tech_level:10,..Default::default()};
            for pl in x["players"].as_array().unwrap(){
                s.houses.push(House{self_:dec(&pl[0]),name:format!("p{}",pl[0]),array_index:dec(&pl[1]),
                    faction:dec(&pl[2]),allies_mask:dec(&pl[3]),money:10000,..Default::default()});
            }
            for row in x["objects"].as_array().unwrap(){
                let n=row[1].as_str().unwrap();let ptr=w.ids[n];
                w.types.get_mut(&ptr).unwrap().cost=dec(&row[6]);
                let obj=Object{pointer_self:dec(&row[0]),unique_id:dec(&row[0]),pointer_house:dec(&row[3]),health:100,
                    pointer_technotypeclass:ptr,object_type:dec(&row[2]),is_harvester:n=="HARV",on_map:true,
                    coordinates:Some(Coordinates{x:dec(&row[4]),y:dec(&row[5]),..Default::default()}),..Default::default()};
                if obj.object_type==6{
                    let mut size=w.size(ptr);size.base=true;w.specs.insert(ptr,size);
                }
                s.objects.push(obj);
            }
            w.ore_ready=x["fields"].is_array();
            w.deposits.clear();let mut order=vec![];
            if let Some(rows)=x["fields"].as_array(){
                for cell in rows{
                    let k=(dec::<i32>(&cell[0])/256,dec::<i32>(&cell[1])/256);
                    order.push(k);w.deposits.insert(k,dec(&cell[2]));
                }
            }
            w.fields=fields::cluster(&w.deposits,&order);
            w.fields_dirty=true;
            w.refresh_fields(&s);
            w.listener.mining=initial.clone();
            if x.get("dist").is_some(){
                let mut data=w.cfg.counter.clone();
                let line=data.get_mut("Miners").unwrap().iter_mut().find(|r|cell(r,1)=="HARV").unwrap();
                line.resize(line.len().max(8),String::new());line[3]=dec(&x["limit"]);line[4]=dec(&x["feedback"]);
                for (j,key)in [(6,"minimum"),(7,"maximum")]{line[j]=x[key].as_i64().map(|n|n.to_string()).unwrap_or_default();}
                w.listener.mining=mining::Policy::read(&data).unwrap();w.listener.mining.validate(&w.catalog.countries).unwrap();
            }
            let mut rank=sea::Ranking{disconnected:dec(&x["island"]),..Default::default()};
            for (number,area)in x["seas"].as_array().unwrap().iter().enumerate(){
                rank.areas.push(sea::Area{number,score:dec(&area[1]),linked:dec(&area[0]),enemies:dec(&area[2]),
                    yards:0,resources:vec![],bridge:false,island:false});
            }
            let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
            let mut v=View::build(&snap,&s.houses[0]);
            b.mining.observe(&v);
            if x["op"]=="start"{
                for h in &s.houses{
                    if let Some(p)=b.mining.anchor(h.self_){actual[h.self_.to_string()]=json!(p);}
                }
            }else{
                v.populate_ranked(&w.nav.route(v.home,&[]),rank);
                b.mining.update(&mut v);
                if x.get("dist").is_some(){
                    let mut f=Facts::default();
                    let dist=if x["dist"]=="inf"{f64::INFINITY}else{dec(&x["dist"])};
                    f.vars.extend([("InitialEnemyLandDistance",dist),("OwnAndAlliedLandArmyValue",0.),("EnemyLandArmyValue",0.)]);
                    for (name,v) in x["own"].as_object().unwrap(){f.own.insert(name.as_str(),dec(v));}
                    w.listener.mining.evaluate("Arabs",&f,&mut b.mining);
                }
                let obs=Inventory::observe(&v,&b,dec(&x["cash"]));
                if x["op"]=="score"{
                    let ev=Evaluation::refresh(&obs,"Arabs",false);
                    actual["scores"]=json!({});
                    for n in expected["scores"].as_object().unwrap().keys(){actual["scores"][n]=json!(ev.scores.get(n));}
                    if expected.get("HTK").is_some(){actual["HTK"]=json!(ev.targets.get("HTK"));}
                    if expected.get("target").is_some(){actual["target"]=json!(b.mining.target);}
                    if expected.get("forecast").is_some(){actual["forecast"]=json!(b.mining.target.unwrap_or_else(||dec(&x["count"])));}
                }else{
                    for k in expected.as_object().unwrap().keys(){
                        let arg=|v:&str|formula::Value::Text(v.to_string());
                        actual[k]=match k.as_str(){
                            "tanks"=>json!(obs.invoke("EnemyCount",&[arg("HTNK")])),
                            "Arab"=>json!(obs.invoke("EnemyPlayers",&[arg("Arabs")])),
                            "ally"=>json!(obs.invoke("EnemyPlayers",&[arg("Alliance")])),
                            "sub"=>json!(obs.invoke("OwnCount",&[arg("SUB")])),
                            "ConnectedSeaHasAlliedEnemy"=>json!(obs.variable(k).map(|v|v!=0.)),
                            _=>json!(obs.variable(k)),
                        };
                    }
                }
            }
        }
        if !same(&actual,expected){errors+=1;eprintln!("case {i} {name}: {actual} expected {expected}");}
        output.push(actual);
    }
    if let Some(path)=std::env::var_os("NX_FACTS_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&output).unwrap();
    }
    assert_eq!((output.len(),errors),(28,0));
}

#[test]
fn config24_counters_reload_pressure_and_expressions(){
    use calamine::{Reader,Xlsx,open_workbook};
    let Some(mut w)=test_world()else{return};
    let dir=root().unwrap().join("resume24/config24-raw1");
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut output=vec![];let mut errors=0;
    let rows=read("resume24/config24-raw1/cases.json");
    let mut updates=reload::Listener::default();
    for (i,pair)in rows.as_array().unwrap().iter().enumerate(){
        let x=&pair[0];
        let actual=match x[0].as_str().unwrap(){
            "sheets"=>{
                let mut names=vec![];
                for name in ["UnitScore.xlsx","CounterProduction.xlsx"]{
                    let mut book:Xlsx<_>=open_workbook(game.join(name)).unwrap();
                    let sheets=book.sheet_names();
                    for s in &sheets{
                        let content=book.worksheet_range(s).unwrap();
                        let expressions=book.worksheet_formula(s).unwrap();
                        assert!(expressions.rows().flatten().all(String::is_empty));
                        for value in content.rows().flatten(){
                            assert!(!value.to_string().chars().any(|c|('\u{4e00}'..='\u{9fff}').contains(&c)));
                        }
                    }
                    names.push(sheets);
                }
                let m=&w.cfg.counter["Miners"][0];
                let dog=w.cfg.unit["Arabs"].iter().find(|line|cell(line,1)=="DOG").unwrap();
                let maybe=|i|if cell(m,i).is_empty(){Value::Null}else{json!(cell(m,i).parse::<i32>().unwrap())};
                json!([names,w.listener.production.scores["Arabs"].len(),w.cfg.counter["Arabs"].len(),
                    maybe(7),maybe(6),cell(m,4),cell(m,3),cell(dog,5)])
            }
            "pressure"=>{
                let mut f=Facts::default();
                let raw=x[1].as_str().unwrap();
                if raw!="None"{f.vars.insert("InitialEnemyLandDistance",raw.parse::<f64>().unwrap());}
                f.vars.extend([("EnemyLandArmyValue",dec(&x[3])),("OwnAndAlliedLandArmyValue",dec(&x[2])),("EatenFieldsValue",80000.)]);
                let mut table=w.cfg.counter.clone();
                if x[4]==false{table.get_mut("Rules").unwrap().retain(|r|cell(r,0)!="DistancePressure"||cell(r,2)!="101");}
                let mut policy=mining::Policy::read(&table).unwrap();
                policy.validate(&w.catalog.countries).unwrap();
                json!(policy.evaluate("Arabs",&f,&mut mining::Observations::default()))
            }
            "counter"=>{
                let mut f=Facts::default();
                for (k,n)in x[1].as_object().unwrap(){f.enemy.insert(k.as_str(),dec(n));}
                let c=counters::policies(&w.cfg.counter,&w.catalog.countries,"Arabs",false);
                let a=counters::calculate(&f,&c,|_|false);
                json!(a.get("HTK"))
            }
            "reload"=>{
                let path=dir.join(x[1].to_string());let prior=updates.unit_rev;
                updates.update_units(&path,&mut w.cfg,&w.catalog.countries);
                let rule=updates.production.scores["Arabs"].iter().find(|r|r.unit=="HTNK").unwrap();
                let score=rule.score(&fixture(&w),0);
                json!({"revision":updates.unit_rev,"ok":updates.unit_rev>0,"change":updates.unit_rev!=prior,
                    "base":score,"counters":w.cfg.counter["Arabs"].len()})
            }
            "select"=>{
                let row=updates.production.scores["Arabs"].iter().find(|r|r.unit=="HTNK").unwrap();
                let base=row.score(&fixture(&w),0).unwrap();
                assert_eq!(base,x[1]["HTNK"].as_f64().unwrap());
                let mut ev=Evaluation::default();
                ev.scores.insert("HTNK".into(),base);
                ev.scores.insert("HTK".into(),dec(&x[1]["HTK"]));
                let selected=ev.choose(&w,"Arabs",false,&mining::Observations::default(),&Counts::default(),Intent::Normal,None,|_|true);
                json!(selected.orders[3].as_ref().map(|q|&q.reg))
            }
            "expr"=>{
                let mut f=fixture(&w);
                f.facts.countries=vec!["YuriCountry";3];
                match Expr::compile(x[1].as_str().unwrap()){
                    Err(_)=>json!("invalid"),
                    Ok(expr)=>match expr.evaluate(&f){
                        Some(n)if pair[1].is_boolean()=>json!(n!=0.),
                        Some(n)=>json!(n),
                        None=>json!("missing"),
                    }
                }
            }
            _=>panic!("{x}"),
        };
        if !same(&actual,&pair[1]){errors+=1;eprintln!("case {i} {x}: {actual} expected {}",pair[1]);}
        output.push(actual);
    }
    if let Some(p)=std::env::var_os("NX_CONFIG_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(p).unwrap(),&output).unwrap();
    }
    assert_eq!((output.len(),errors),(50,0));
}

#[test]
fn grid24_facts_motion_aliases_and_pressure(){grid24_compare(false)}
#[test]
fn grid24_facts_anchors_stages_and_water(){grid24_compare(true)}
fn grid24_compare(extra:bool){
    let Some(dir)=root()else{return};
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let g=GameState::decode(&*std::fs::read(dir.join("rooms/heck-reactor-after/initial.pb")).unwrap()).unwrap();
    let map=NavalMapQuery::decode(&*std::fs::read(dir.join("bridges.pb")).unwrap()).unwrap();
    let mut w=World::new(&game,&g,&map).unwrap();
    w.ground.terrain.insert((0,0));w.map_failed=false;
    let set=if extra{"grid24c"}else{"grid24b"};
    let grid=|name:&str|read(&format!("resume24/{set}/{name}.json"));
    let keys:Vec<String>=dec(&grid("keys"));
    let functions=grid("calls");
    let calls=functions.as_array().unwrap().iter().map(|f|{
        let args=f.as_array().unwrap()[1..].iter().map(|x|if let Some(s)=x.as_str(){
            formula::Value::Text(s.to_string())
        }else{formula::Value::Number(x.as_f64().unwrap())}).collect::<Vec<_>>();
        (f[0].as_str().unwrap(),args)
    }).collect::<Vec<_>>();
    let info=Default::default();
    let mut brain=Brain::new(1,1);
    let mut errors=BTreeMap::new();let mut total=0;
    let mut compare=|i:usize,name:&str,got:Value,reference:&Value|{
        total+=1;
        if !same(&got,reference){
            let qty=errors.entry(name.to_string()).or_insert(0);
            if *qty<2{eprintln!("case {i} {name} got {got} expected {reference}");}
            *qty+=1;
        }
    };
    if extra{
        for (i,item)in grid("aa").as_array().unwrap().iter().enumerate(){
            let rules:Ini=dec(&item[0]);
            compare(i,"projectile stages",json!(anti_air(&rules,"AA_SEQUENCE")),&item[1]);
        }
    }else{
        for (n,r)in grid("aa").as_object().unwrap(){
            compare(0,"air capability",json!(anti_air(&w.cfg.rules,n)),r);
        }
    }
    for group in ["history","samples"]{
        if extra&&group=="history"{continue}
        let rows=grid(group);
        for (i,line)in rows.as_array().unwrap().iter().enumerate(){
            let (x,reference)=(&line[0],&line[1]);
            let mut s=GameState{current_frame:dec(&x["tick"]),economy_session_id:dec(&x["session"]),tech_level:10,..Default::default()};
            for pl in x["players"].as_array().unwrap(){
                s.houses.push(House{self_:dec(&pl[0]),name:format!("p{}",pl[0]),array_index:dec(&pl[1]),
                    faction:dec(&pl[2]),allies_mask:dec(&pl[3]),defeated:dec(&pl[4]),money:10000,..Default::default()});
            }
            brain.operations.members.clear();
            for o in x["objects"].as_array().unwrap(){
                let n=o[1].as_str().unwrap();let ptr=w.ids[n];
                w.types.get_mut(&ptr).unwrap().cost=dec(&o[6]);
                let obj=Object{pointer_self:dec(&o[0]),unique_id:dec(&o[0]),pointer_house:dec(&o[3]),health:dec(&o[7]),
                    pointer_technotypeclass:ptr,object_type:dec(&o[2]),is_harvester:dec(&o[9]),on_map:o[8]==false,
                    transporter:dec(&o[10]),in_limbo:dec(&o[8]),
                    coordinates:Some(Coordinates{x:dec(&o[4]),y:dec(&o[5]),..Default::default()}),..Default::default()};
                if obj.object_type==6&&obj.pointer_house==x["owner"]{
                    let mut size=w.size(ptr);size.base=dec(&o[11]);w.specs.insert(ptr,size);
                }
                if o[12]==true{brain.operations.members.insert((obj.pointer_self,obj.unique_id));}
                s.objects.push(obj);
            }
            if extra{w.ore_ready=x["ore"]==true;}
            let snap=Snap::new(&info,&w,&s,&[],[0,0,0,if x["all"]==true{2}else{0}],0,vec![]);
            let mut v=View::build(&snap,s.houses.iter().find(|t|t.self_==x["owner"]).unwrap());
            brain.mining.observe(&v);
            if group=="history"||x["setup"]==true{
                let mut data=json!({});
                for h in &s.houses{
                    if let Some(p)=brain.mining.anchor(h.self_){data[h.self_.to_string()]=json!(p);}
                }
                compare(i,"starts",data,reference);
                continue;
            }
            if extra{
                let mut rank=sea::Ranking{disconnected:dec(&x["island"]),..Default::default()};
                for (number,area)in x["seas"].as_array().unwrap().iter().enumerate(){
                    rank.areas.push(sea::Area{number,score:dec(&area[1]),linked:dec(&area[0]),enemies:dec(&area[2]),
                        yards:0,resources:vec![],bridge:false,island:false});
                }
                v.populate_ranked(&w.nav.route(v.home,&[]),rank);
            }
            brain.mining.update(&mut v);
            let inv=Inventory::observe(&v,&brain,if extra{x["cash"].as_f64()}else{Some(900.)});
            let mut actual=json!({});
            for (&k,&n) in &inv.facts.own{if n!=0{actual[k]=json!(n);}}
            compare(i,"owned",actual,&reference[0]);
            for (j,k)in keys.iter().enumerate(){
                let value=inv.variable(k);
                compare(i,k,if value==Some(f64::INFINITY){json!("inf")}else{json!(value)},&reference[1][j]);
            }
            for (j,(k,args))in calls.iter().enumerate(){
                compare(i,k,json!(inv.invoke(k,args)),&reference[2][j]);
            }
        }
    }
    eprintln!("facts grid {total} errors {errors:?}");
    assert_eq!(total,if extra{252+180*(1+1+18+234)}else{559+10+360*(1+12+234)});
    assert!(errors.is_empty());
}

#[test]
fn near24_context_refresh_mutation_and_choices(){
    let Some(dir)=root()else{return};
    let init=GameState::decode(&*std::fs::read(dir.join("rooms/heck-reactor-after/initial.pb")).unwrap()).unwrap();
    // The original fixture has an observed map without a single walkable cell.
    let map=NavalMapQuery{cells:vec![NavalTerrainCell{x:900,y:900,water:true,..Default::default()}],..Default::default()};
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&map).unwrap();
    w.ground.terrain.insert((900,900));w.map_failed=false;
    let data=read("resume24/near24b/data.json");
    // The source fixture omits native build limits (getattr default 0).
    for ty in w.types.values_mut(){ty.build_limit=0;}
    let mut output=json!({"rows":[],"queries":[],"productions":[],"cases":[]});
    let mut errors=BTreeMap::new();
    let mut compare=|name:&str,i:usize,got:Value,r:&Value|{
        if !same(&got,r){
            let count=errors.entry(name.to_owned()).or_insert(0usize);
            if *count<2{eprintln!("near {name} {i} {}",delta(&got,r));}
            *count+=1;
        }
        got
    };
    let mut b=Brain::new(1,1);
    let intel=Default::default();
    let rows=data["rows"].as_array().unwrap();
    let queries=data["queries"].as_array().unwrap();
    let mut answered=vec![None;queries.len()];
    for (i,row)in rows.iter().enumerate(){
        let mut states=vec![(&row[0],None)];
        for (j,q)in queries.iter().enumerate(){
            if q[0]==i&&!q[1].is_null(){states.push((&q[1],Some(j)));}
        }
        for (x,mutation)in states{
            w.cfg.rules.get_mut("HTNK").unwrap().insert("JumpJet".into(),dec(&x["jump"]));
            w.cfg.rules.get_mut("SCHP").unwrap().insert("MovementZone".into(),dec(&x["zone"]));
            let mut state=GameState{current_frame:dec(&x["frame"]),economy_session_id:dec::<u64>(&x["seq"])+1,tech_level:10,..Default::default()};
            for h in x["players"].as_array().unwrap(){
                state.houses.push(House{self_:dec(&h[0]),name:format!("p{}",h[0]),array_index:dec(&h[1]),faction:dec(&h[2]),
                    allies_mask:dec(&h[3]),defeated:dec(&h[4]),money:10000,..Default::default()});
            }
            // Multiple objects of one reg in the Python fixture intentionally
            // have different costs or base flags. Give them private type records.
            for a in x["units"].as_array().unwrap(){
                let reg=a[1].as_str().unwrap();
                let uid:u32=dec(&a[0]);let tp=0x7f000000+uid;
                let mut tc=w.by(reg).unwrap().clone();
                tc.pointer_self=tp;tc.cost=dec(&a[6]);
                w.weapons.insert(tp,crate::brain::tactics::weapon(&w.cfg,reg));
                if w.armies.contains(&w.ids[reg]){w.armies.insert(tp);}else{w.armies.remove(&tp);}
                w.aa_types.remove(&tp);w.flyers.remove(&tp);
                if anti_air(&w.cfg.rules,reg){w.aa_types.insert(tp);}
                if air_types(&w.cfg.rules,&tc){w.flyers.insert(tp);}
                w.specs.remove(&tp);
                if let Some(base)=a[10].as_bool(){
                    let mut size=w.size(w.ids[reg]);size.base=base;w.specs.insert(tp,size);
                }
                w.types.insert(tp,tc);
                state.objects.push(Object{pointer_self:uid,unique_id:uid,pointer_house:dec(&a[3]),health:dec(&a[7]),pointer_technotypeclass:tp,
                    object_type:dec(&a[2]),in_limbo:dec(&a[8]),on_map:a[8]==false,is_harvester:dec(&a[9]),
                    coordinates:Some(Coordinates{x:dec(&a[4]),y:dec(&a[5]),..Default::default()}),..Default::default()});
            }
            let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
            let mut v=View::build(&snap,&state.houses[0]);
            let mut rank=sea::Ranking::default();
            for (number,score)in [25.,1000.].into_iter().enumerate(){
                rank.areas.push(sea::Area{number,score,linked:number==0,enemies:if number==0{vec![3]}else{vec![]},
                    yards:0,resources:vec![],bridge:false,island:false});
            }
            v.populate_ranked(&w.nav.route(v.home,&[]),rank);
            b.mining.observe(&v);b.mining.update(&mut v);
            let input=Inventory::observe(&v,&b,x["cash"].as_f64());
            for (j,q)in queries.iter().enumerate(){
                if q[0]!=i||!match mutation{None=>q[1].is_null(),Some(k)=>j==k}{continue}
                let k=q[2].as_str().unwrap();
                let args=q[3].as_array().unwrap().iter().map(|a|match a.as_str(){
                    Some("inf")=>formula::Value::Number(f64::INFINITY),
                    Some("nan")=>formula::Value::Number(f64::NAN),
                    Some(s)=>formula::Value::Text(s.to_owned()),
                    None=>formula::Value::Number(a.as_f64().unwrap())
                }).collect::<Vec<_>>();
                let value=input.invoke(k,&args);
                assert_eq!(q[5].is_null(),value.is_some(),"{i} {j} {k}");
                answered[j]=Some(compare(k,j,json!(value),&q[4]));
            }
            if mutation.is_some(){continue}
            let mut got=json!({});
            for (k,r)in row[1].as_object().unwrap(){
                let val=match k.as_str(){
                    "OwnCounts"=>json!(input.facts.own),
                    "EnemyCounts"=>json!(input.facts.enemy),
                    _=>match input.variable(k){Some(f64::INFINITY)=>json!("inf"),a=>json!(a)}
                };
                got[k]=compare(k,i,val,r);
            }
            output["rows"].as_array_mut().unwrap().push(got);
            for (index,update)in data["productions"].as_array().unwrap().iter().enumerate().filter(|(_,p)|p[0]==i){
                let ev=Evaluation::refresh(&input,"Arabs",false);
                let forecast=b.mining.target.unwrap_or_else(||dec(&update[1]));
                let status=if b.mining.target.is_some(){"Ready"}else if b.mining.limits.get("HARV")==Some(&None)
                    &&input.variable("EatenFieldsValue").is_none(){"EatenFieldsValue"}else{"unavailable"};
                let refresh=json!({"targets":ev.targets.iter().collect::<BTreeMap<_,_>>(),"scores":ev.scores.iter().collect::<BTreeMap<_,_>>(),
                    "limits":ev.limits,"caps":b.mining.limits,"miner":b.mining.target,"status":status,"forecast":forecast,"ok":w.listener.unit_rev>0});
                let got=compare("policy",index,refresh,&update[2]);
                output["productions"].as_array_mut().unwrap().push(got);
                for (j,case)in data["cases"].as_array().unwrap().iter().enumerate().filter(|(_,q)|q[0]["index"]==index){
                    let p=&case[0];
                    let blocked:HashSet<String>=dec(&p["blocked"]);
                    let intent=match p["intent"].as_str().unwrap(){
                        "normal"=>Intent::Normal,"stop"=>Intent::Stop,"only_miners"=>Intent::Miners,
                        "force_mcv"=>Intent::Replace(dec(&p["needs"])),a=>panic!("{a}")
                    };
                    let pending:Counts=dec(&p["pending"]);
                    // These fixtures construct T with registrations only. Preserve the
                    // explicit absence of miner/mcv role aliases in override selections.
                    let role=p["role"].as_str();
                    let s=ev.choose(&w,"Arabs",false,&b.mining,&pending,intent,None,|t|{
                        !blocked.contains(&t.reg_id)&&(intent==Intent::Normal||role==Some(t.reg_id.as_str()))
                    });
                    let mut chosen=json!({"orders":{},"budget":{}});
                    for k in 2..6{
                        let key=k.to_string();
                        if let Some(c)=&s.orders[k]{
                            let reason=if intent!=Intent::Normal{format!("ModeSelect override: {}",p["intent"].as_str().unwrap())}
                            else if s.counter_queue[k]{
                                format!("counter {}/{}",n(&ev.own,&c.reg)+n(&pending,&c.reg),ev.targets[&c.reg])
                            }else{
                                let note=ev.limits.get(&c.reg).copied().flatten().map(|cap|format!(" count_limit={cap}")).unwrap_or_default();
                                format!("score={} regular_count={}{note}",c.value,s.regular_surplus[&c.reg])
                            };
                            chosen["orders"][&key]=json!([c.reg,c.value,c.count,reason]);
                        }
                        if !s.budget[k].is_empty(){
                            chosen["budget"][&key]=json!(s.budget[k].iter().enumerate().map(|(l,c)|{
                                let reason=if l==0&&s.counter_queue[k]{"counter budget"}else{"regular production budget"};
                                json!([c.reg,c.value,c.count,reason])
                            }).collect::<Vec<_>>());
                        }
                    }
                    let got=compare("queue",j,chosen,&case[1]);
                    output["cases"].as_array_mut().unwrap().push(got);
                }
            }
        }
    }
    output["queries"]=json!(answered.into_iter().map(Option::unwrap).collect::<Vec<_>>());
    for key in ["rows","productions","queries","cases"]{assert_eq!(output[key].as_array().unwrap().len(),data[key].as_array().unwrap().len());}
    eprintln!("near24 rows={} queries={} errors {errors:?}",rows.len(),queries.len());
    assert!(errors.is_empty());
    if let Some(path)=std::env::var_os("NX_NEAR_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&output).unwrap();
    }
}

#[test]
fn flight24_observed_categories(){
    let Some(mut w)=test_world()else{return};
    let rows=read("resume24/flight24-facts.json");
    let ptr=w.ids["HTNK"];let mut errors=0;let mut count=0;
    for row in rows.as_array().unwrap(){
        let map=w.cfg.rules.get_mut("HTNK").unwrap();
        for (key,value)in row[0].as_object().unwrap(){map.insert(key.clone(),dec(value));}
        let derived=air_types(&w.cfg.rules,&w.types[&ptr]);
        if derived!=row[1]{
            if errors<3{eprintln!("flight {derived} vs {row}");}
            errors+=1;
        }
        count+=1;
    }
    eprintln!("flight cases {count} errors {errors}");
    assert_eq!((count,errors),(448,0));
}

#[test]
fn allied25_original_production_and_losses(){
    let Some(mut w)=test_world()else{return};
    let rows=read("resume25/allyprod-cap1-cases.json");
    let mut output=vec![];
    let mut failures=0;
    let info=Default::default();
    w.ground.terrain.insert((0,0));w.map_failed=false;
    for (i,row)in rows.as_array().unwrap().iter().enumerate(){
        let (x,y)=(&row[0],&row[1]);
        let nation=x["nation"].as_str().unwrap();
        let mut m=mining::Observations::default();
        let got=match x["op"].as_str().unwrap(){
            "mine"=>{
                let mut f=Facts::default();
                f.vars.extend([("InitialEnemyLandDistance",dec(&x["distance"])),("OwnAndAlliedLandArmyValue",dec(&x["ours"])),
                    ("EnemyLandArmyValue",dec(&x["enemy"])),("EatenFieldsValue",dec(&x["ore"]))]);
                w.listener.mining.evaluate(nation,&f,&mut m);
                json!(m.target)
            }
            "choose"=>{
                m.target=dec(&x["miner"]);
                let allowed:HashSet<String>=dec(&x["allowed"]);
                let e=Evaluation{own:dec(&x["own"]),scores:dec::<HashMap<_,_>>(&x["scores"]).into_iter().collect(),
                    targets:dec::<HashMap<_,_>>(&x["targets"]).into_iter().collect(),limits:dec(&x["limits"]),..Default::default()};
                json!(e.choose(&w,nation,false,&m,&Counts::new(),Intent::Normal,None,|t|allowed.contains(&t.reg_id)).loadout)
            }
            "score"=>{
                let mut s=directions::fixtures::state(&mut w,x);
                for (h,n)in s.houses.iter_mut().zip(x["nations"].as_array().unwrap()){h.faction=dec(n);h.money=10000;}
                for (o,r)in s.objects.iter_mut().zip(x["extra"].as_array().unwrap()){
                    // Each object has its own type address and cost in this fixture.
                    let tp=o.pointer_technotypeclass;
                    w.weapons.insert(tp,crate::brain::tactics::weapon(&w.cfg,&w.types[&tp].reg_id));
                    o.in_limbo=dec(&r[0]);o.on_map=!o.in_limbo;o.transporter=dec(&r[1]);
                }
                let mut b=Brain::new(1,1);
                let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
                let mut v=View::build(&snap,&s.houses[0]);
                b.mining.observe(&v);
                v.populate_ranked(&w.nav.route(v.home,&[]),Default::default());
                b.mining.update(&mut v);
                let obs=Inventory::observe(&v,&b,dec(&x["cash"]));
                let ev=Evaluation::refresh(&obs,nation,false);
                let r=&w.cfg.passengers["SNIPEFV"];
                let mut g=json!({"scores":{},"own":{},"value":obs.variable("EnemyNonDesoInfantryValue"),
                    "limit":ev.limits.get("SNIPEFV"),"recipe":[r.vehicle,r.crew]});
                for key in ["ENGIFV","FV","SNIPEFV"]{g["own"][key]=json!(ev.own.get(key).copied().unwrap_or(0));}
                for reg in dec::<Vec<String>>(&x["regs"]){
                    if let Some(score)=ev.scores.get(&reg){g["scores"][&reg]=json!(score);}
                }
                g
            }
            other=>panic!("{other}")
        };
        if !same(&got,y){eprintln!("row {i} {} {got} need {y}",x["name"]);failures+=1;}
        output.push(got);
    }
    if let Some(path)=std::env::var_os("NX_ALLYPROD_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&output).unwrap();
    }
    assert_eq!((output.len(),failures),(39,0));
}

// The three queues below contain the exact serialized messages passed to the
// original manager. Supply its choice at the same boundary as the Python mock.
#[test]
fn pending_orders25_original() {
    use crate::brain::directions::{tests::replay_setup,fixtures::map};
    let Some((mut w,_dir))=replay_setup()else{return};
    let cases=read("resume25/queue-in2-cases.json");
    let decode=|r:&Value|{
        let lists: [Vec<Vec<u8>>;3]=dec(&r["events"]);
        let [out_list,do_list,megamission_list]=lists.map(|v|v.into_iter()
            .map(|b|Event::decode(b.as_slice()).unwrap()).collect());
        GameState{current_frame:dec(&r["frame"]),tech_level:10,economy_session_id:1,
            out_list,do_list,megamission_list,
            houses:vec![House{self_:1,array_index:r["h"].as_i64().unwrap_or(0)as i32,
                type_array_index:3,faction:"Russians".into(),..Default::default()}],..Default::default()}
    };
    let mut events=vec![];
    let mut queues=vec![];
    let intel=crate::special::Intel::default();
    let types=std::mem::take(&mut w.types);
    for r in cases["events"].as_array().unwrap(){
        let s=decode(r);
        w.types.clear();
        for row in r["types"].as_array().unwrap(){
            let key:u32=dec(&row[0]);
            w.types.insert(key,Type{pointer_self:key,reg_id:dec(&row[1]),r#type:dec(&row[2]),
                array_index:dec(&row[3]),naval:row[4]==1,build_category:dec(&row[5]),..Default::default()});
        }
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let got:Vec<_>=v.pending().iter().map(|t|t.pointer_self).collect();
        let busy=Brain::new(v.h.array_index,1).busy_queues(&v);
        if r["name"].as_str().unwrap().ends_with("building_queues_remain_separate"){
            let installed:Vec<u32>=dec(&r["want"]);
            assert_eq!([busy[0],busy[1]],[installed.contains(&100),installed.contains(&101)]);
        }
        events.push(json!({"name":r["name"],"want":r["want"],"got":got,"busy":busy}));
    }
    w.types=types;
    map(&mut w,false);
    let slot=["structure","defense","infantry","vehicle","naval","aircraft"];
    let mut name=Value::Null;
    let mut b=Brain::new(0,1);
    let mut ordered=0;
    for r in cases["queues"].as_array().unwrap(){
        let mut s=decode(r);
        if name!=r["name"] {
            name=r["name"].clone();
            b=Brain::new(0,1);
            ordered=0;
        }
        for t in w.types.values_mut(){if t.r#type==40||t.r#type==16{t.array_index= -1;}}
        for row in r["types"].as_array().unwrap(){
            let reg=row[1].as_str().unwrap();
            let t=w.types.get_mut(&w.ids[reg]).unwrap();
            assert_eq!(t.r#type,dec::<i32>(&row[2]));assert_eq!(t.naval,row[4]==1);
            t.array_index=dec(&row[3]);
            t.prerequisites.clear();t.tech_level=1;t.required_houses= -1;t.forbidden_houses= -1;
        }
        let make=|p,reg:&str|Object{pointer_self:p,unique_id:p+1000,pointer_house:1,pointer_technotypeclass:w.ids[reg],
            object_type:6,on_map:true,health:500,coordinates:Some(ground::xy((2560,2560))),..Default::default()};
        for (i,reg) in ["NAHAND","NAWEAP","NAYARD"].iter().enumerate(){
            s.objects.push(make(100+i as u32,reg));
        }
        for (i,reg)in r["factories"].as_array().unwrap().iter().enumerate(){
            let id=200+i as u32;
            s.objects.push(Object{object_type:1,on_map:false,in_limbo:true,..make(id,reg.as_str().unwrap())});
            s.factories.push(Factory{owner:1,object:id,..Default::default()});
        }
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut p=Plan::default();
        let mut busy=b.busy_queues(&v);
        let regular=Queued::current(&v,&b).regular;
        b.production=Default::default();
        for (label,entry) in r["selected"].as_object().unwrap(){
            let reg=entry[0].as_str().unwrap();
            let n=queue(w.by(reg).unwrap());
            assert_eq!(slot[n],label);
            if entry[1].as_str().unwrap().starts_with("SpecialTask:"){
                if !b.tasks.tasks.contains_key("example") {
                    let mut task=task_book::example("Capture",reg,(5,8),(6,2));
                    task.name="example".into();task.requests[0].unit=None;
                    task.requests[0].state=task_book::State::Waiting;
                    b.tasks.tasks.insert(task.name.clone(),task);
                }
            }else{
                b.production.orders[n]=Some(Choice::one(reg,1.));
            }
        }
        if !b.tasks.tasks.is_empty(){b.order_tasks(&v,&mut p,&mut busy);}
        b.submit_units(&v,&mut p,&busy);
        let mut accepted=vec![];
        for order in p.orders{
            let t=&w.types[&order.target];
            accepted.push(&t.reg_id);
            b.sent(order,v.f);
            b.ack(v.f,&Receipt{order,frame:v.f,status:1,code:0,age:0.0},&w);
            if b.tasks.tasks.get("example").is_some_and(|t|t.requests[0].state==task_book::State::Ordered){
                ordered+=1;
            }
        }
        let after:BTreeMap<_,_>=b.accepted_queue.iter().enumerate()
            .filter_map(|(i,f)|f.map(|f|(slot[i],f))).collect();
        queues.push(json!({"name":name,"frame":v.f,"accepted":accepted,"regular":regular,"after":after,"ordered":ordered}));
    }
    let result=json!({"events":events,"queues":queues});
    if let Some(path)=std::env::var_os("NX_QUEUE_RESULTS"){
        use std::io::Write;
        std::fs::File::create_new(path).unwrap().write_all(result.to_string().as_bytes()).unwrap();
    }
    assert_eq!((events.len(),queues.len()),(19,6));
    for row in events{assert_eq!(row["got"],row["want"],"{}",row["name"]);}
    for (i,row)in queues.iter().enumerate(){
        for key in ["frame","accepted","regular","after","ordered"]{
            assert_eq!(row[key],cases["queues"][i][key],"case {i} {key} {}",row["name"]);
        }
    }
}

#[test]
fn uq26_hard_denial_rechecks_units_on_next_snapshot() {
    use crate::brain::directions::{tests::replay_setup,fixtures::map};
    let Some((mut w,_)) = replay_setup() else { return };
    map(&mut w,false);
    for n in ["E2","HTNK","HARV","ORCA","SUB"] {
        let t = w.types.get_mut(&w.ids[n]).unwrap();
        t.prerequisites.clear();
        t.tech_level = 1;
        t.required_houses = -1;
        t.forbidden_houses = -1;
    }
    let mut s = GameState{current_frame:100,tech_level:10,economy_session_id:1,
        houses:vec![House{self_:1,array_index:0,faction:"Arabs".into(),
            money:8000,type_array_index:3,..Default::default()}],..Default::default()};
    for (i,reg) in ["NAHAND","NAWEAP","NAYARD","GAAIRC","NACNST"].iter().enumerate() {
        let p = 100 + i as u32;
        s.objects.push(Object{pointer_self:p,unique_id:p+1000,pointer_house:1,
            pointer_technotypeclass:w.ids[*reg],object_type:6,on_map:true,health:500,
            coordinates:Some(ground::xy((2560,2560))),..Default::default()});
    }
    let intel = crate::special::Intel::default();
    for reg in ["HTNK","HARV","E2","SUB","ORCA"] {
        let t = w.producible(reg).unwrap();
        let k = queue(t);
        for delta in [0,1,4,75,149,150,151] {
            let mut b = Brain::new(0,1);
            for (first,f) in [(true,100),(false,100+delta)] {
                s.current_frame = f;
                let snap = Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
                let v = View::build(&snap,&s.houses[0]);
                let mut p = Plan::default();
                b.production.orders[k] = Some(Choice::one(reg,1.));
                let busy = b.busy_queues(&v);
                assert!(!busy[k] && v.unit_eligible(t),"{reg} at {f}");
                b.submit_units(&v,&mut p,&busy);
                assert_eq!(p.orders.len(),usize::from(first || delta != 0),"{reg} first={first} delta={delta}");
                if first {
                    let q = p.orders[0];
                    assert_eq!((q.op,q.target),(1,t.pointer_self));
                    b.sent(q,f);
                    b.ack(f,&Receipt{order:q,frame:f,status:2,code:-5,age:0.},&w);
                }
            }
        }
    }
    let mut b = Brain::new(0,1);
    let building = w.by("NAWEAP").unwrap();
    let q = Order::factory(0,building,1);
    b.sent(q,100);
    b.ack(101,&Receipt{order:q,frame:100,status:2,code:-5,age:0.},&w);
    assert!(!b.unavailable.contains_key(&building.pointer_self));
}

#[test]
fn mp_orders25_submission_and_receipt(){
    use crate::brain::directions::{tests::replay_setup,fixtures::map};
    use task_book::{State,Stage};
    let Some((mut w,_))=replay_setup()else{return};
    map(&mut w,false);
    for n in ["E2","HTNK","HTK","ORCA","SUB"]{
        let t=w.types.get_mut(&w.ids[n]).unwrap();
        t.prerequisites.clear(); t.tech_level=1;t.required_houses= -1;t.forbidden_houses= -1;
    }
    let cases=read("resume25/mpq-in3-cases.json");
    let mut rows=vec![];
    let slot=["structure","defense","infantry","vehicle","naval","aircraft"];
    let mut b=Brain::new(0,1);
    let mut last=None;
    let mut attempts=BTreeMap::new();
    for r in cases.as_array().unwrap(){
        let id=dec::<u32>(&r["id"]);
        if last!=Some(id){
            b=Brain::new(0,1);
            last=Some(id);
            attempts.clear();
        }
        let mut s=GameState{current_frame:dec(&r["frame"]),tech_level:10,economy_session_id:1,
            houses:vec![House{self_:1,array_index:0,faction:"Arabs".into(),
                money:dec(&r["money"]),type_array_index:3,..Default::default()}],..Default::default()};
        let object=|p,reg:&str|Object{pointer_self:p,unique_id:p+1000,pointer_house:1,pointer_technotypeclass:w.ids[reg],
            object_type:6,on_map:true,health:500,coordinates:Some(ground::xy((2560,2560))),..Default::default()};
        for (i,reg) in ["NAHAND","NAWEAP","NAYARD","GAAIRC"].iter().enumerate(){
            s.objects.push(object(100+i as u32,reg));
        }
        for (i,k)in r["factories"].as_array().unwrap().iter().enumerate(){
            let id=200+i as u32;
            s.objects.push(Object{object_type:1,on_map:false,in_limbo:true,..object(id,k.as_str().unwrap())});
            s.factories.push(Factory{owner:1,object:id,..Default::default()});
        }
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut p=Plan::default();
        b.production=Default::default();
        let mut busy=b.busy_queues(&v);
        let task=r["code"].is_number();
        let mut group=task_book::example("Capture","E2",(1,1),(1,1));
        group.name="test".into();group.requests.clear();
        for (name,choices)in r["offers"].as_object().unwrap(){
            let q=slot.iter().position(|s|*s==name).unwrap();
            b.production.budget[q]=choices.as_array().unwrap().iter()
                .map(|n|Choice::one(n.as_str().unwrap(),1.)).collect();
        }
        for (name,value)in r["selected"].as_object().unwrap(){
            let reg=value[0].as_str().unwrap();
            let q=queue(w.by(reg).unwrap());
            assert_eq!(slot[q],name);
            if value[1].as_str().unwrap().starts_with("SpecialTask:"){
                let mut req=task_book::example("Capture",reg,(1,1),(1,1)).requests.remove(0);
                req.state=State::Waiting;req.unit=None;
                group.requests.push(req);
            }else{
                let pick=Choice::one(reg,1.);
                b.production.orders[q]=Some(pick.clone());
            }
        }
        if task{
            b.tasks.tasks.insert(group.name.clone(),group);
            b.order_tasks(&v,&mut p,&mut busy);
        }
        b.submit_units(&v,&mut p,&busy);
        let mut sent=vec![];let mut replies=vec![];
        let mut ok=vec![];
        // Match the live sender, which can only release the partner after
        // a positive, correlated response to the first publication.
        for q in p.orders{
            if b.task_deferred(q.target){
                b.hold_partner(q,std::time::Instant::now());
                continue;
            }
            let ty=&w.types[&q.target];
            sent.push(&ty.reg_id);attempts.insert(slot[queue(ty)],v.f);
            b.sent(q,v.f);
            let code:i32=dec(&r["responses"][replies.len()]);
            replies.push(Receipt{order:q,frame:v.f,status:if code==0{1}else{2},code,age:0.});
        }
        for reply in replies{
            assert!(b.partner(&w,&reply).is_none());
            b.ack(v.f,&reply,&w);
            ok.push(reply.status==1);
        }
        let closed=b.tasks.tasks.get("test").is_some_and(|t|t.stage==Stage::Done);
        // A closed task keeps its last submission in the audit record. Only
        // a live request can own a factory product or reserve a queue.
        let ordered=b.tasks.tasks.get("test").filter(|t|t.stage==Stage::Active)
            .map_or(0,|t|t.requests.iter().filter(|r|r.state==State::Ordered).count());
        if task{
            for reg in ["HTNK","E2"]{
                let mut product=View::build(&snap,&s.houses[0]);
                let factory=Factory::default();
                let produced=object(410,reg);
                product.factories.push((&factory,&produced,w.by(reg).unwrap()));
                assert_eq!(Queued::current(&product,&b).regular.get(reg),Some(&1));
            }
        }
        let mut forecast:Vec<_>=b.production.budget.iter().enumerate()
            .filter_map(|(n,orders)|(!orders.is_empty()).then_some(slot[n])).collect();
        forecast.sort();
        rows.push(json!({"id":id,"frame":v.f,"sent":sent,"ok":ok,"ordered":ordered,"after":attempts,
            "rejected":usize::from(closed),"forecast":forecast}));
    }
    if let Some(path)=std::env::var_os("NX_MP_QUEUE_RESULTS"){
        use std::io::Write;
        std::fs::File::create_new(path).unwrap().write_all(json!(rows).to_string().as_bytes()).unwrap();
    }
    assert_eq!(rows.len(),10);
    for (i,row)in rows.iter().enumerate(){
        for (k,v)in row.as_object().unwrap(){assert_eq!(v,&cases[i][k],"turn {i} {k}");}
    }
}

#[test]
fn counts25_population_and_physical_limits(){
    let Some(base)=root()else{return};
    let cases=read("resume25/counts1/cases.json");
    let room=base.join("rooms").join(cases["room"].as_str().unwrap());
    let get=|f:&str|std::fs::read(room.join(f)).unwrap();
    let cfg=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let initial=GameState::decode(get("initial.pb").as_slice()).unwrap();
    let map=NavalMapQuery::decode(get("map.pb").as_slice()).unwrap();
    let mut w=World::new(&cfg,&initial,&map).unwrap();
    let meta=get("nx_building_specs.txt");
    let pid=std::str::from_utf8(meta.split(|&b|b==9).nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&room,pid,&initial);
    let regs:Vec<String>=dec(&cases["regs"]);
    let aa:BTreeMap<_,_>=regs.iter().map(|n|(n,anti_air(&w.cfg.rules,n))).collect();
    let bytes=std::fs::read(base.join("resume25/counts1/states.bin")).unwrap();
    let mut raw=bytes.as_slice();
    let mut failures=vec![];
    let mut got=vec![];
    for r in cases["rows"].as_array().unwrap(){
        let size=u32::from_le_bytes(raw[..4].try_into().unwrap())as usize;
        let s=GameState::decode(&raw[4..4+size]).unwrap();
        raw=&raw[4+size..];
        let h=&s.houses[0];
        let mut b=Brain::new(h.array_index,h.self_);
        let active:HashMap<String,Vec<(u32,u32)>>=dec(&r["excluded"]);
        for (role,list)in active{
            for id in list{
                match role.as_str(){
                    "mutant"=>{b.operations.mutants.insert(id);},
                    "captive"=>{b.operations.captives.insert(id,17);},
                    "recycler"=>b.operations.recycler=Some(id),
                    "task"=>{b.operations.members.insert(id);},
                    _=>panic!("unknown exclusion {role}"),
                }
            }
        }
        let mut reset=vec![];
        for key in ["level","limit"]{
            if let Some((reg,num))=dec::<Option<(String,i32)>>(&r[key]){
                let t=w.types.get_mut(&w.ids[&reg]).unwrap();
                reset.push((t.pointer_self,t.tech_level,t.build_limit));
                if key=="level"{t.tech_level=num;}else{t.build_limit=num;}
            }
        }
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&s,&[],[0,0,0,if r["all"]==true{1<<h.array_index}else{0}],0,vec![]);
        let v=View::build(&snap,h);
        let input=Inventory::observe(&v,&b,None);
        let eligible:Vec<_>=regs.iter().filter(|reg|w.producible(reg).is_some_and(|ty|v.unit_eligible(ty))).collect();
        let mut facts=BTreeMap::new();
        for (key,val)in r["counts"].as_object().unwrap(){
            let actual=match key.as_str(){
                "OwnCounts"=>json!(input.facts.own),
                "EnemyCounts"=>json!(input.facts.enemy),
                _=>json!(input.variable(key)),
            };
            if !same(&actual,val){failures.push(json!([r["label"],key,val,actual]));}
            facts.insert(key,actual);
        }
        if json!(eligible)!=r["eligible"]{failures.push(json!([r["label"],"eligible",r["eligible"],eligible]));}
        got.push(json!({"label":r["label"],"counts":facts,"eligible":eligible}));
        for (tp,level,limit)in reset{
            let t=w.types.get_mut(&tp).unwrap();
            t.tech_level=level;t.build_limit=limit;
        }
    }
    if let Some(path)=std::env::var_os("NX_COUNTS_RESULTS"){
        use std::io::Write;
        let result=json!({"got":got,"aa":aa,"failures":failures});
        std::fs::File::create_new(path).unwrap().write_all(result.to_string().as_bytes()).unwrap();
    }
    assert_eq!((regs.len(),got.len(),raw.len()),(159,574,0));
    assert_eq!(json!(aa),cases["aa"]);
    assert!(failures.is_empty(),"{} differences, first {:?}",failures.len(),failures.first());
}

#[test]
fn counts25_actual_policies_and_factories(){
    let Some(base)=root()else{return};
    let cfg=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut rows=vec![];let mut mismatches=vec![];
    for folder in ["ct1","ct2"]{
        let src=base.join("resume25").join(folder);
        let data:Value=serde_json::from_slice(&std::fs::read(src.join("cases.json")).unwrap()).unwrap();
        let room=base.join("rooms").join(data["room"].as_str().unwrap());
        let get=|n:&str|std::fs::read(room.join(n)).unwrap();
        let initial=GameState::decode(get("initial.pb").as_slice()).unwrap();
        let map=NavalMapQuery::decode(get("map.pb").as_slice()).unwrap();
        let mut w=World::new(&cfg,&initial,&map).unwrap();
        let meta=get("nx_building_specs.txt");
        let pid=std::str::from_utf8(meta.split(|&b|b==9).nth(2).unwrap()).unwrap().parse().unwrap();
        w.refresh_specs(&room,pid,&initial);
        w.init_terrain(&MapData::decode(get("terrain.pb").as_slice()).unwrap());
        let regs:Vec<String>=dec(&data["regs"]);
        let states=std::fs::read(src.join("states.bin")).unwrap();
        let mut raw=states.as_slice();
        for row in data["rows"].as_array().unwrap(){
            let size=u32::from_le_bytes(raw[..4].try_into().unwrap())as usize;
            let s=GameState::decode(&raw[4..4+size]).unwrap();
            raw=&raw[4+size..];
            let h=s.houses.iter().find(|h|row[1]==h.array_index).unwrap();
            assert_eq!(row[0],s.current_frame);assert_eq!(row[2],h.faction);
            let intel=Default::default();
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let mut v=View::build(&snap,h);
            let b=Brain::new(h.array_index,h.self_);
            v.populate(&w.nav.route(v.home,&[]));
            let input=Inventory::observe(&v,&b,None);
            let ev=Evaluation::refresh(&input,&h.faction,false);
            let eligible:Vec<_>=regs.iter().filter(|reg|w.producible(reg).is_some_and(|ty|v.unit_eligible(ty))).collect();
            assert!(w.producible("___absent___").is_none());
            let got=json!([input.variable("NoEnemyLandConnection"),eligible,input.facts.enemy,ev.targets.iter().collect::<BTreeMap<_,_>>()]);
            for j in 0..4{
                if !same(&got[j],&row[4+j]){mismatches.push(json!([folder,row[0],row[1],j,&got[j],&row[4+j]]));}
            }
            assert_eq!(row[7],row[8],"measured counter differed");
            rows.push(json!([folder,row[0],row[1],got]));
        }
        assert!(raw.is_empty());
    }
    if let Some(path)=std::env::var_os("NX_LIVE_COUNTS"){
        use std::io::Write;
        std::fs::File::create_new(path).unwrap().write_all(json!({"rows":rows,"mismatches":mismatches}).to_string().as_bytes()).unwrap();
    }
    assert_eq!(rows.len(),126);
    assert!(mismatches.is_empty(),"{} mismatch entries, first {:?}",mismatches.len(),mismatches.first());
}

#[test]
fn counts25_identity_and_counter_conditions(){
    let Some(base)=root()else{return};
    let cases=read("resume25/id1/cases.json");
    let room=base.join("rooms").join(cases["room"].as_str().unwrap());
    let get=|f:&str|std::fs::read(room.join(f)).unwrap();
    let cfg=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let initial=GameState::decode(get("initial.pb").as_slice()).unwrap();
    let map=NavalMapQuery::decode(get("map.pb").as_slice()).unwrap();
    let mut w=World::new(&cfg,&initial,&map).unwrap();
    let meta=get("nx_building_specs.txt");
    let pid=std::str::from_utf8(meta.split(|&b|b==9).nth(2).unwrap()).unwrap().parse().unwrap();
    let bytes=std::fs::read(base.join("resume25/id1/states.bin")).unwrap();
    let mut raw=bytes.as_slice();
    let mut got=vec![];let mut failed=vec![];
    for r in cases["rows"].as_array().unwrap(){
        let size=u32::from_le_bytes(raw[..4].try_into().unwrap())as usize;
        let s=GameState::decode(&raw[4..4+size]).unwrap();raw=&raw[4+size..];
        let mut catalog=GameState{object_types:initial.object_types.clone(),..Default::default()};
        let ptr:u32=dec(&r["ptr"]);
        let row=catalog.object_types.iter_mut().find(|t|t.pointer_self==ptr).unwrap();
        assert_eq!(r["reg"],row.reg_id);
        match r["change"].as_str().unwrap(){
            "intact"|"restored"=>{},
            "space"=>row.reg_id=format!(" {}  ",row.reg_id),
            "fallback"=>row.reg_id.clear(),
            "ambiguous"=>{
                row.reg_id.clear();let mut alias=row.clone();alias.array_index=30001;alias.pointer_self=98123;
                catalog.object_types.push(alias);
            }
            "no_name"=>{row.reg_id.clear();row.name="no-match".into();}
            "new"=>row.reg_id=format!("UNREGISTERED_{}",row.reg_id),
            "absent"=>catalog.object_types.retain(|t|t.pointer_self!=ptr),
            _=>unreachable!(),
        }
        w.refresh_specs(&room,pid,&catalog);
        let resolved=w.types.get(&ptr).map(|t|t.reg_id.as_str()).unwrap_or("");
        let intel=Default::default();let h=&s.houses[0];
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,h);
        let b=Brain::new(h.array_index,h.self_);
        let mut input=Inventory::observe(&v,&b,None);let mut goals=vec![];
        for flag in [0.,1.]{
            input.facts.vars.insert("NoEnemyLandConnection",flag);
            let ev=Evaluation::refresh(&input,&h.faction,false);
            goals.push(json!(ev.targets.iter().collect::<BTreeMap<_,_>>()));
        }
        if resolved!=r["resolved"] || json!(input.facts.enemy)!=r["enemy"] || json!(goals)!=r["goals"]{
            failed.push(got.len());
        }
        got.push(json!({"reg":r["reg"],"change":r["change"],"resolved":resolved,"enemy":input.facts.enemy,"goals":goals}));
    }
    if let Some(path)=std::env::var_os("NX_ID25_RESULTS"){
        use std::io::Write;
        std::fs::File::create_new(path).unwrap().write_all(json!(got).to_string().as_bytes()).unwrap();
    }
    assert!(raw.is_empty());
    assert_eq!(got.len(),40);
    assert!(failed.is_empty(),"identity/count/counter mismatch {failed:?}");
}

#[test]
fn pending_orders25_mixed_tasks_and_aircraft(){
    let Some(base)=root()else{return};
    let cases=read("resume25/pending1/cases.json");
    let room=base.join("rooms").join(cases["room"].as_str().unwrap());
    let get=|f:&str|std::fs::read(room.join(f)).unwrap();
    let cfg=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let initial=GameState::decode(get("initial.pb").as_slice()).unwrap();
    let map=NavalMapQuery::decode(get("map.pb").as_slice()).unwrap();
    let mut w=World::new(&cfg,&initial,&map).unwrap();
    let meta=get("nx_building_specs.txt");
    let pid=std::str::from_utf8(meta.split(|&b|b==9).nth(2).unwrap()).unwrap().parse().unwrap();
    let bytes=std::fs::read(base.join("resume25/pending1/states.bin")).unwrap();
    let mut raw=bytes.as_slice();
    let mut got=vec![];let mut failed=vec![];let mut last=None;
    for (idx,r)in cases["rows"].as_array().unwrap().iter().enumerate(){
        let size=u32::from_le_bytes(raw[..4].try_into().unwrap())as usize;
        let s=GameState::decode(&raw[4..4+size]).unwrap();raw=&raw[4+size..];
        let unknown=r["unknown"].as_str().unwrap();
        if last!=Some(unknown){
            let mut catalog=GameState{object_types:initial.object_types.clone(),..Default::default()};
            if !unknown.is_empty(){
                let row=catalog.object_types.iter_mut().find(|t|t.reg_id==unknown).unwrap();
                row.reg_id.clear();row.name="unknown".into();
            }
            w.refresh_specs(&room,pid,&catalog);last=Some(unknown);
        }
        let intel=Default::default();let h=&s.houses[0];
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,h);
        let mut b=Brain::new(h.array_index,h.self_);
        for (k,n)in r["task"].as_array().unwrap().iter().enumerate(){
            let name=n.as_str().unwrap();
            let act=if name=="DRON"{"Iron"}else{"Capture"};
            let mut t=task_book::example(act,name,(8,9),(6,2));
            t.name=format!("Test{k}");
            t.requests[0].state=if idx%2==0{task_book::State::Ordered}else{task_book::State::Producing};
            b.tasks.tasks.insert(t.name.clone(),t);
        }
        let cur=Queued::current(&v,&b);
        let busy=b.busy_queues(&v);
        if json!(cur.all)!=r["all"] || json!(cur.regular)!=r["regular"]{failed.push(idx);}
        for field in ["events","products"]{
            for reg in r[field].as_array().unwrap(){
                let ty=initial.object_types.iter().find(|t|reg==&t.reg_id).unwrap();
                let q=queue(ty);if q>=2{assert!(busy[q],"missing occupancy in {idx} for {reg}");}
            }
        }
        got.push(json!({"all":cur.all,"regular":cur.regular,"busy":busy}));
    }
    if let Some(path)=std::env::var_os("NX_PENDING25_RESULTS"){
        use std::io::Write;
        std::fs::File::create_new(path).unwrap().write_all(json!(got).to_string().as_bytes()).unwrap();
    }
    assert!(raw.is_empty());
    assert_eq!(got.len(),525);
    assert!(failed.is_empty(),"held task, factory and network counts {failed:?}");
}

fn ordinary_bands(bands: &[Band]) -> Vec<(u64, i64)> {
    bands.iter().map(|(end, limit)| {
        let (BandNumber::Small(f), BandNumber::Small(n)) = (end, limit) else {
            panic!("expected fixed-width caps")
        };
        (*f, i64::try_from(*n).unwrap())
    }).collect()
}

#[test]
fn jumpjet_exact_t_frames_and_admission_debits() {
    use BandNumber::{Large, Small};
    let max = i64::MAX;
    let bands = parse_bands(
        "[0,1T],9223372036854775808\n(1T,18446744073709551616T],18446744073709551616"
    ).unwrap();
    assert_eq!(bands[0], (Small(1260), Small(1 << 63)));
    assert_eq!(bands[1], (Large("23242897532874035036160".into()), Large("18446744073709551616".into())));
    let mut a = Admissions::default();
    assert_eq!(a.remaining((2, 1), 1260, 4, &bands), Some(max - 3));
    assert_eq!(a.remaining((2, 1), 1261, 4, &bands), Some(max));
    assert_eq!(a.remaining((2, 1), u32::MAX, 4, &bands), Some(max));

    let huge = format!("1{}", "0".repeat(4299));
    let wide = parse_bands(&format!("[0,{huge}T],{huge}")).unwrap();
    assert_eq!(wide[0], (Large(format!("1260{}", "0".repeat(4299)).into()), Large(huge.into())));
}

#[test]
fn jumpjet_bands_accept_decimal_digits_and_large_limits() {
    for (input, end, cap) in [
        ("[0,６T],３", 7560, 3),
        ("[0,1T],２", 1260, 2),
        ("[0,1T],2147483648", 1260, 2147483648),
        ("[0,3408705T],2", 4294968300, 2),
        ("[०,٠١T],٠٢", 1260, 2),
    ] {
        let bands = parse_bands(input).unwrap();
        assert_eq!(ordinary_bands(&bands), [(end, cap)]);
        let mut a = Admissions::default();
        let left = a.remaining((1, 2), 0, 0, &bands);
        assert_eq!(left, Some(cap));
        let mut b = Selection::default();
        b.budget[2].push(Choice { reg: "JUMPJET".into(), value: 1., count: None });
        b.cap(left.unwrap());
        assert_eq!(b.budget[2][0].count, Some(cap));
    }
    for sep in ["\n", "\r", "\r\n", "\u{2028}", "\x1c"] {
        let input = format!("[0, ６T], ３{sep}(06T, 10T], 6{sep}");
        assert_eq!(ordinary_bands(&parse_bands(&input).unwrap()), [(7560, 3), (12600, 6)]);
    }
    for bad in ["[0,3T],3\n(4T,6T],6", "[0,3T],-1", "[0,3T],+1",
                "[0,3T],1_0", "[0,1T],²", "[0,1T],1.0",
                "[0,1T],1\n\n(1T,3T],2", "[0,1T],3\n(1T,3T],2"] {
        assert!(parse_bands(bad).is_err(), "{bad}");
    }
    let large = "９".repeat(4300);
    assert!(parse_bands(&format!("[0,1T],{large}")).is_ok());
    assert!(parse_bands(&format!("[0,1T],{large}0")).is_err());
    let huge = "9".repeat(30);
    assert!(parse_bands(&format!("[0,{huge}T],3\n({huge}T,{huge}0T],4")).is_ok());
    assert!(parse_bands(&format!("[0,1T],{huge}1\n(1T,2T],{huge}0")).is_err());
}

#[test]
fn jumpjet_count_only_if_capped_at_submission() {
    let mut a = Admissions::default();
    let bands = parse_bands("[0,6T],3\n(6T,10T],6").unwrap();
    let extended = parse_bands("[0,6T],3\n(6T,11T],7").unwrap();
    let session = (7, 20);
    assert_eq!(a.remaining(session, 12600, 5, &bands), Some(1));
    a.pending_cap = Some(a.active);
    assert_eq!(a.remaining(session, 12601, 0, &bands), None);
    a.admitted();
    assert_eq!(a.accepted, 6);
    a.pending_cap = Some(a.active);
    assert_eq!(a.remaining(session, 12851, 0, &extended), Some(1));
    a.admitted();
    assert_eq!(a.remaining(session, 12852, 0, &extended), Some(1));
    a.pending_cap = Some(a.active);
    a.admitted();
    assert_eq!(a.remaining(session, 13860, 0, &extended), Some(0));
    assert_eq!(a.remaining(session, 13861, 0, &extended), None);
    a.pending_cap = Some(true);
    assert_eq!(a.remaining((8, 20), 50, 1, &bands), Some(2));
    a.admitted();
    assert_eq!(a.accepted, 1);
    assert_eq!(a.remaining((8, 20), 2, 0, &bands), Some(3));
}


#[test]
fn score_cell_lines_and_wide_caps_reach_production_budget() {
    let Some(mut w) = test_world() else { return };
    for t in w.types.values_mut() {
        t.build_limit = 0;
    }
    for eol in ["\n", "\r", "\r\n", "\u{85}", "\u{2028}", "\u{2029}", "\x1c", "\x1e"] {
        let mut rows = Data::new();
        let bonus = format!("True : 12{eol}  {eol}False : MissingValue{eol} True : 11");
        rows.insert("Arabs".into(), vec![vec![
            "tank".into(), "HTNK".into(), "1".into(), bonus, "0".into(), "2147483648.875".into(),
        ]]);
        w.listener.production = Policy::read(&rows, &Data::new()).unwrap();
        let mut ev = Evaluation::refresh(&fixture(&w), "Arabs", false);
        assert_eq!(ev.limits["HTNK"], Some(2147483648));
        assert_eq!(ev.scores["HTNK"], 24.);
        ev.targets.insert("HTNK".into(), 4);
        let pending = Counts::from([("HTNK".into(), 1)]);
        let select = |m: &mining::Observations| ev.choose(&w, "Arabs", false, m, &pending, Intent::Normal, None, |_| true);
        let mut m = mining::Observations::default();
        let selection = select(&m);
        assert_eq!(selection.orders[3].as_ref().unwrap().reg, "HTNK");
        assert_eq!(selection.budget[3].iter().map(|c| c.count).collect::<Vec<_>>(),
                   [Some(3), Some(2147483644)]);
        m.limits.insert("HTNK".into(), Some(6));
        assert_eq!(select(&m).budget[3][1].count, Some(2));
        m.limits.insert("HTNK".into(), None);
        assert!(select(&m).orders[3].is_none());
    }
}

#[test]
fn recipe_can_build_once_per_type_and_still_counts_every_seat() {
    let Some(w) = test_world() else { return };
    for (priority, stocked, allowed) in [(false, 1, true), (true, 1, false), (true, 2, true)] {
        let mut ev = Evaluation::default();
        ev.own.insert("E1".into(), stocked);
        if priority {
            ev.targets.insert("BFRT1".into(), 1);
        } else {
            ev.scores.insert("BFRT1".into(), 90.);
        }
        let received = std::cell::RefCell::new(Vec::new());
        let chosen = ev.choose(&w, "British", false, &Default::default(), &Counts::new(),
                               Intent::Normal, None, |t| {
            received.borrow_mut().push(t.reg_id.clone());
            t.reg_id != "E1"
        });
        let mut want = vec!["BFRT", "E1"];
        if allowed { want.push("GGI"); }
        assert_eq!(received.into_inner(), want);
        assert_eq!(chosen.loadout.as_deref(), allowed.then_some("BFRT1"));
        assert_eq!(chosen.counter_loadout.as_deref(), (allowed && priority).then_some("BFRT1"));
        assert!(chosen.orders.iter().all(Option::is_none));
    }
}

#[test]
fn workbook_formulas_preserve_integer_products_groups_and_node_boundaries() {
    let Some(w) = test_world() else { return };
    let a = fixture(&w);
    let number = |s: &str| Expr::compile(s).unwrap().evaluate(&a).unwrap().to_bits();
    for expr in ["(1 < 2) < 2", "(2 < 1) == 0", "9007199254740993 - 9007199254740992",
                 "9007199254740993 > 9007199254740992.", "True or Unknown()"] {
        assert_eq!(number(expr), 1f64.to_bits(), "{expr}");
    }
    assert_eq!(number("1 < 2 < 2"), 0f64.to_bits());
    assert_eq!(number("-12 * EnemyCount('YTNK')"), 0f64.to_bits());
    assert_eq!(number("-12.0 * EnemyCount('YTNK')"), (-0f64).to_bits());
    assert_eq!(number("min(-0.0,0)"), (-0f64).to_bits());
    assert_eq!(number("max(0,-0.0)"), 0f64.to_bits());
    assert_eq!(number("0xF_F + 0o7 + 0b100 + 1_000"), 1266f64.to_bits());
    for bad in ["1__2", "1_e9", "1e+_1", "1._2", "0_1", "012", "0o9", "0x__F"] {
        assert!(Expr::compile(bad).is_err(), "{bad}");
    }
    for (term, sep, max) in [("1", "+", 50), ("x", "+", 37), ("1", " and ", 147),
                             ("x", "<", 49), ("True", " or ", 147)] {
        assert!(Expr::compile(&vec![term; max].join(sep)).is_ok());
        assert!(Expr::compile(&vec![term; max+1].join(sep)).is_err());
    }
}

#[test]
fn jumpjet_tasks_respect_bands_and_late_receipts() {
    use crate::brain::directions::{tests::replay_setup, fixtures::map};
    let Some((mut w, _)) = replay_setup() else { return };
    map(&mut w, false);
    for n in ["JUMPJET", "FV"] {
        let t = w.types.get_mut(&w.ids[n]).unwrap();
        t.prerequisites.clear();
        t.tech_level = 1;
        t.required_houses = -1;
        t.forbidden_houses = -1;
    }
    w.cfg.passengers.insert("Crew".into(), crate::config::Recipe {
        vehicle: "FV".into(), crew: vec!["JUMPJET".into()],
    });
    let mut s = GameState { current_frame: 12600, tech_level: 10, economy_session_id: 1,
        houses: vec![House { self_: 1, array_index: 1, faction: "Americans".into(),
            money: 8000, ..Default::default() }], ..Default::default() };
    for (i, reg) in ["GAPILE", "GAWEAP", "GAAIRC"].iter().enumerate() {
        let p = 100 + i as u32;
        s.objects.push(Object { pointer_self: p, unique_id: p + 1000, pointer_house: 1,
            pointer_technotypeclass: w.ids[*reg], object_type: 6, on_map: true, health: 500,
            coordinates: Some(ground::xy((2560, 2560))), ..Default::default() });
    }
    let intel = crate::special::Intel::default();
    let snap = Snap::new(&intel, &w, &s, &[], [0; 4], 0, vec![]);
    let v = View::build(&snap, &s.houses[0]);
    let bands = parse_bands("[0,6T],3\n(6T,10T],6").unwrap();
    for mode in ["raid", "load", "counter", "stale"] {
        for paid in [5, 6] {
            let mut b = Brain::new(1, 1);
            let left = b.jumpjet.remaining((1, 1), v.f, paid, &bands);
            b.production.current = Some((v.f, Intent::Normal, None, left));
            if mode == "raid" {
                b.tasks.refresh(&v, &mut b.operations);
                b.tasks.tasks.retain(|name, _| name == "AlliedTheft");
                let t = &mut b.tasks.tasks["AlliedTheft"];
                t.row.insert("Passengers".into(), "JUMPJET".into());
                t.stage = task_book::Stage::Scheduled;
                t.due = Some(v.f);
            } else if mode == "stale" {
                let chosen = Choice::one("JUMPJET", 1.);
                b.production.orders[2] = Some(chosen.clone());
                b.production.budget[2].push(chosen);
            } else {
                b.production.loadout = Some("Crew".into());
                if mode == "counter" {
                    b.production.counter_loadout = Some("Crew".into());
                    b.counter_targets.insert("Crew".into(), 1);
                }
            }
            let mut busy = [false; 6];
            let mut p = Plan::default();
            b.order_tasks(&v, &mut p, &mut busy);
            b.submit_units(&v, &mut p, &busy);
            assert!(p.schedule_error.is_none());
            if paid == 6 {
                assert!(p.orders.is_empty() && b.production.budget[2].is_empty(), "{mode}");
                if mode == "raid" {
                    assert_eq!(b.tasks.tasks["AlliedTheft"].stage, task_book::Stage::Done);
                } else {
                    assert!(b.tasks.tasks.is_empty());
                }
                continue;
            }
            assert_eq!(p.orders.len(), if mode == "stale" { 1 } else { 2 });
            let q = *p.orders.last().unwrap();
            assert_eq!(q.target, w.ids["JUMPJET"]);
            b.sent(q, v.f);
            assert_eq!(b.jumpjet.remaining((1, 1), v.f + 1, 0, &bands), None);
            let reply = Receipt { order: q, frame: v.f, status: 1, code: 0, age: 0. };
            b.ack(v.f + 1, &reply, &w);
            b.ack(v.f + 2, &reply, &w);
            assert_eq!(b.jumpjet.accepted, 6, "{mode}");
        }
    }
}

#[test]
fn miner_worksheet_uses_the_current_production_inventory() {
    let Some(mut w) = test_world() else { return };
    let mut data = Data::new();
    data.insert("Rules".into(), vec![
        ["DistancePressure", "", "0", "", "1"].map(String::from).to_vec(),
        ["SurvivalPressure", "DistancePressure - 2 * EnemyPlayers('Arabs')"].map(String::from).to_vec(),
    ]);
    let mut obs = mining::Observations::default();
    for (cap, goal, expected) in [
        ("OwnCount('HARV') + 4", "1 - SurvivalPressure", Some(2)),
        ("EnemyCount('UNREGISTERED')", "BaseCount", None),
        ("6", "EnemyCount('YTNK', 1)", None),
        ("6", "BaseCount + EnemyHasAny('YTNK,DISK')", Some(3)),
    ] {
        data.insert("Miners".into(), vec![[
            "Arabs", "HARV", "3", cap, "", goal, "", ""
        ].map(String::from).to_vec()]);
        w.listener.mining = mining::Policy::read(&data).unwrap();
        assert!(w.listener.mining.needs_inventory());
        let mut a = fixture(&w);
        a.facts.vars.insert("SurvivalPressure", 77.);
        let p = a.refresh_miners("Arabs", &mut obs);
        assert_eq!(p, if cap.contains("UNREGISTERED") { None } else { Some(-1.) });
        assert_eq!(p, a.variable("SurvivalPressure"));
        assert_eq!(obs.target, expected);
    }
    let mut a = fixture(&w);
    a.facts.vars.extend([("CashAfterT", 1.), ("EnemyLandArmyValue", 1.)]);
    let v = |s: &str| Expr::compile(s).unwrap().evaluate(&a).unwrap().to_bits();
    assert_eq!(v("9007199254740992 + EnemyLandArmyValue > 9007199254740992"), 1f64.to_bits());
    assert_eq!(v("9007199254740992 + CashAfterT > 9007199254740992"), 0f64.to_bits());
    assert_eq!(v("-2 * EatenFieldsValue"), 0f64.to_bits());
    assert_eq!(v("-2.0 * EatenFieldsValue"), (-0f64).to_bits());
}

#[test]
fn same_type_receipts_keep_each_houses_spending_state(){
    let Some((w,_))=crate::brain::directions::tests::replay_setup()else{return};
    let t=w.by("NAWEAP").unwrap();
    for swap in [false,true] {
        let mut seats=[Brain::new(1,101),Brain::new(2,102)];
        let orders=[Order::factory(1,t,1),Order::factory(2,t,1)];
        for (b,q) in seats.iter_mut().zip(orders) {
            b.sent(q,300);
            b.timers.insert((12,0),304);
        }
        for i in if swap{[1,0]}else{[0,1]} {
            let (status,code)=if i==0{(2,-5)}else{(1,0)};
            let r=Receipt{order:orders[i],status,code,frame:300,age:0.};
            let seat=r.order.seat as usize-1;
            let untouched=seats[1-seat].producing.clone();
            seats[seat].ack(301,&r,&w);
            assert_eq!(seats[1-seat].producing,untouched);
        }
        assert!(seats.iter().all(|b|b.producing.is_empty()));
        assert_eq!(seats[0].accepted_queue[0],None);
        assert_eq!(seats[1].accepted_queue[0],Some(301));
        assert!(seats[0].due(12,0,301));
        assert!(!seats[1].due(12,0,301));
    }
}

#[test]
fn difficulty_scores_follow_enemy_composition_and_land_access(){
    let Some(mut w)=test_world() else{return};
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut reader=reload::Listener::default();
    reader.tier=Some("Hard");
    reader.update_units(&game,&mut w.cfg,&w.catalog.countries);
    assert_eq!(reader.unit_rev,1);
    let rules=&reader.production.scores["Default"];
    let mut input=fixture(&w);
    let score=|id:&str,x:&Inventory,n:i32|rules.iter().find(|r|r.unit==id).unwrap().score(x,n).unwrap();
    assert_eq!(score("HTNK",&input,0),200.);
    assert_eq!(score("YTNK",&input,0),50.);
    assert_eq!(score("JUMPJET",&input,10),100.);
    input.facts.countries=vec!["Arabs","Russians","French","YuriCountry"];
    assert_eq!(score("APOC",&input,0),-12.5);
    assert_eq!(score("YTNK",&input,0),75.);
    input.facts.countries.push("Americans");
    assert_eq!(score("HTNK",&input,0),170.);
    input.facts.countries=vec!["Arabs","French","French"];
    assert_eq!(score("HTNK",&input,0),140.);
    input.facts.countries=vec!["French"];
    input.facts.vars.insert("NoEnemyLandConnection",1.);
    assert_eq!(score("HTNK",&input,0),0.);
    assert_eq!(score("TELE",&input,0),50.);
    assert_eq!(score("DISK",&input,0),110.);
    assert_eq!(score("APOC",&input,0),-950.);
    assert_eq!(score("DESO",&input,2),60.);
}
