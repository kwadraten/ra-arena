use super::*;
use prost::Message;
use serde_json::{json, Value};
use std::io::BufRead;
fn dec<T: serde::de::DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}
fn world(out: &Path) -> World {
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
    w.refresh_specs(out, pid, &init);
    w.init_terrain(&MapData::decode(&*fetch("terrain.pb")).unwrap());
    w
}
fn scene(snap: &mut Snap, q: &Value) {
    for g in q["groups"].as_array().unwrap() {
        snap.troops.list.push(units::Troop {
            id: dec(&g[0]),
            owner: dec(&g[1]),
            domain: dec(&g[2]),
            members: dec(&g[3]),
        });
    }
    snap.troops.frame = Some(snap.s.current_frame);
    snap.allies.ready = q["ready"] == true;
    snap.allies.teams = dec(&q["teams"]);
}
#[test]
fn defense_valley() {
    let Some(root) = std::env::var_os("NX_EVIDENCE") else {
        return;
    };
    let out = Path::new(&root).join("rooms/valley-cash-a");
    let mut w = world(&out);
    let expected: Vec<Value> =
        serde_json::from_slice(&std::fs::read(out.join("defense-baseline.json")).unwrap()).unwrap();
    let mut groups = HashMap::new();
    for l in std::io::BufReader::new(std::fs::File::open(out.join("groups.jsonl")).unwrap()).lines()
    {
        let q: Value = serde_json::from_str(&l.unwrap()).unwrap();
        let f: u32 = dec(&q["f"]);
        if expected.iter().any(|r| r["f"] == f) {
            groups.insert(f, q);
        }
    }
    let mut fp = std::io::BufReader::new(std::fs::File::open(out.join("decisions.bin")).unwrap());
    let mut head = [0u8; 4];
    let mut n = 0;
    let mut delta = vec![];
    let mut results = vec![];
    use std::io::Read;
    while fp.read_exact(&mut head).is_ok() {
        let mut data = vec![0; u32::from_le_bytes(head) as usize];
        fp.read_exact(&mut data).unwrap();
        let s = GameState::decode(&*data).unwrap();
        let f = s.current_frame;
        let Some(q) = groups.get(&f) else { continue };
        w.refresh_fields(&s);
        let intel = Default::default();
        let mut snap = Snap::new(&intel, &w, &s, &[], [0; 4], 0, vec![]);
        scene(&mut snap, q);
        for r in expected.iter().filter(|r| r["f"] == f) {
            let h = s.houses.iter().find(|h| r["h"] == h.array_index).unwrap();
            let mut v = View::build(&snap, h);
            v.populate(&w.nav.route(v.home, &[]));
            let targets: Vec<u32> = dec(&r["targets"]);
            let got = sensors(&v, &targets, false).unwrap();
            let mut bad = vec![];
            for (k, x) in r["sensors"].as_object().unwrap() {
                let want = x
                    .as_f64()
                    .unwrap_or_else(|| x.as_bool().unwrap() as u8 as f64);
                if got.values.get(k.as_str()) != Some(&want) {
                    bad.push(json!([k, want, got.values.get(k.as_str())]));
                }
            }
            if json!(got.threats) != r["threats"] {
                bad.push(json!([r["threats"], got.threats]));
            }
            if !bad.is_empty() {
                delta.push(json!([f, h.array_index, got.closest, bad]));
            }
            results.push(json!([
                f,
                h.array_index,
                got.closest,
                got.threats,
                got.values
            ]));
            n += 1;
        }
    }
    std::fs::write(
        out.join("defense-actual.json"),
        serde_json::to_vec_pretty(&json!({"frames":results,"delta":delta})).unwrap(),
    )
    .unwrap();
    eprintln!(
        "defense requests {n} differences {} {:?}",
        delta.len(),
        delta.iter().take(3).collect::<Vec<_>>()
    );
    assert_eq!(n, expected.len());
    assert!(delta.is_empty());
}

#[test]
fn defense_live_and_gates() {
    use std::io::Read;
    let Some(root) = std::env::var_os("NX_EVIDENCE") else {
        return;
    };
    let out = Path::new(&root).join("rooms/valley-cash-def");
    let mut w = world(&out);
    let lines = |name: &str| {
        std::io::BufReader::new(std::fs::File::open(out.join(name)).unwrap())
            .lines()
            .map(|l| serde_json::from_str::<Value>(&l.unwrap()).unwrap())
    };
    let mut groups = lines("groups.jsonl")
        .map(|q| (dec::<u32>(&q["f"]), q))
        .collect::<HashMap<_, _>>();
    let samples = lines("production.jsonl")
        .filter(|x| x["f"] == x["defense"]["frame"])
        .map(|x| ((dec::<u32>(&x["f"]), dec::<i32>(&x["seat"])), x))
        .collect::<HashMap<_, _>>();
    let expected: Vec<Value> =
        serde_json::from_slice(&std::fs::read(out.join("defense-decisions.json")).unwrap())
            .unwrap();
    let mut frames = HashMap::<u32, Vec<&Value>>::new();
    for r in &expected {
        frames.entry(dec(&r[0])).or_default().push(r);
    }
    let mut fp = std::io::BufReader::new(std::fs::File::open(out.join("decisions.bin")).unwrap());
    let mut head = [0u8; 4];
    let mut n = 0;
    let mut score = 0;
    let mut mismatches = vec![];
    let mut dirs = HashMap::<i32, Director>::new();
    let mut beliefs = HashMap::new();
    let mut gate = Brain::new(4, 0);
    let mut seen = vec![];
    let mut near = vec![];
    let mut passed = vec![];
    while fp.read_exact(&mut head).is_ok() {
        let mut data = vec![0; u32::from_le_bytes(head) as usize];
        fp.read_exact(&mut data).unwrap();
        let s = GameState::decode(&*data).unwrap();
        let f = s.current_frame;
        let chosen = frames.remove(&f).unwrap_or_default();
        if chosen.is_empty()
            && !matches!(
                f,
                1010 | 1014 | 1017 | 1664 | 1694 | 3082 | 3109 | 4661 | 4704
            )
        {
            continue;
        }
        w.refresh_fields(&s);
        let intel = Default::default();
        let mut snap = Snap::new(&intel, &w, &s, &[], [0; 4], 0, vec![]);
        if let Some(g) = groups.remove(&f) {
            scene(&mut snap, &g);
        }
        let h = s.houses.iter().find(|h| h.array_index == 4).unwrap();
        gate.ptr = h.self_;
        let v = View::build(&snap, h);
        if f == 1010 {
            let gun = w.by("GAPILL").unwrap();
            gate.defenses.held = Some(gun.pointer_self);
            gate.defenses.last = Some(f);
            gate.sent(Order::factory(4, gun, 1), f);
        }
        if f == 1014 || f == 1017 {
            let gun = w.by("GAPILL").unwrap();
            if f == 1017 {
                gate.ack(
                    f,
                    &Receipt {
                        order: Order::factory(4, gun, 1),
                        frame: 1010,
                        status: 1,
                        code: 0,
                        age: 0.,
                    },
                    &w,
                );
            }
            let busy = gate.producing.contains_key(&gun.pointer_self)
                || v.factories.iter().any(|t| defense(t.2))
                || v.pending().iter().any(|t| defense(t));
            gate.defenses.reserve = Some(gun.pointer_self);
            gate.defenses.check(&v, busy, &mut Plan::default());
            assert_eq!(gate.defenses.held, Some(gun.pointer_self), "reserve f{f}");
            passed.push(f);
        }
        if matches!(f, 1664 | 3082 | 4661) {
            let (_, obj, t) = v
                .factories
                .iter()
                .find(|a| a.0.completed && a.2.reg_id == "E1")
                .unwrap();
            assert!(gate.deliveries.offer(obj));
            gate.deliveries.sent(t.pointer_self, f);
            gate.deliveries.completed(t.pointer_self, f);
        }
        if matches!(f, 1694 | 3109 | 4704) {
            let born = gate.deliveries.emerging(&v);
            let mut before = clearance::Exits::default();
            let mut p = Plan::default();
            before.inspect(&v, &mut p, &Default::default(), &Default::default());
            gate.exits.inspect_arrivals(
                &v,
                &mut p,
                &Default::default(),
                &Default::default(),
                &born,
            );
            for (ptr, uid) in born {
                let u = snap.index[&ptr];
                seen.push(uid);
                if !before.claimed(u) {
                    near.push((f, uid));
                }
                assert!(gate.exits.claimed(u), "first live step at {f} unit {uid}");
            }
        }
        for r in chosen {
            let seat: i32 = dec(&r[1]);
            let sample = &samples[&(f, seat)];
            let expected = &r[2];
            let h = s.houses.iter().find(|h| h.array_index == seat).unwrap();
            let mut v = View::build(&snap, h);
            let route = beliefs
                .entry((seat, v.home))
                .or_insert_with(|| w.nav.route(v.home, &[]));
            v.populate(route);
            let fc = &sample["cash_model"];
            v.facts.vars.extend([
                ("CashAfterT", dec(&fc[1])),
                ("CashGapT", dec(&fc[4])),
                (
                    "CashShortfallFrames",
                    fc[3]
                        .as_f64()
                        .map_or(f64::INFINITY, |x| (x - f as f64).max(0.)),
                ),
            ]);
            let d = dirs.entry(seat).or_default();
            d.stamp = Some((s.economy_session_id, h.self_, f));
            d.targets = dec(&sample["defense"]["assigned"]);
            let signs = sensors(
                &v,
                &d.targets,
                sample["defense"]["signals"]["WallTarget"] == 1.,
            )
            .unwrap();
            let brain = Brain::new(seat, h.self_);
            d.score(&mut v, &brain, signs).unwrap();
            let got = d.trace();
            n += 1;
            score += d.scores.len();
            for (k, x) in expected.as_object().unwrap() {
                if k == "signals" {
                    for (key, wanted) in x.as_object().unwrap() {
                        let want = wanted
                            .as_f64()
                            .unwrap_or_else(|| wanted.as_bool().unwrap() as u8 as f64);
                        if got[k][key].as_f64() != Some(want) {
                            mismatches.push(json!([f, seat, k, key, wanted, got[k][key]]));
                        }
                    }
                } else if k == "idle" {
                    if dec::<HashSet<String>>(x) != d.idle {
                        mismatches.push(json!([f, seat, k, x, got[k]]));
                    }
                } else if got[k] != *x {
                    mismatches.push(json!([f, seat, k, x, got[k]]));
                }
            }
        }
    }
    eprintln!("defense {n} snapshots {score} scores, checks {passed:?}, door {seen:?} newly protected {near:?}, errors {}",mismatches.len());
    if !mismatches.is_empty() {
        eprintln!("{:?}", &mismatches[..3.min(mismatches.len())]);
    }
    assert_eq!(n, expected.len());
    assert_eq!(seen, [1255848, 1255978, 1256358]);
    assert_eq!(passed, [1014, 1017]);
    assert!(mismatches.is_empty());
}

fn defense_fixture() -> Option<World> {
    let dir = std::env::var_os("NX_EVIDENCE")?;
    Some(world(&Path::new(&dir).join("rooms/valley-cash-a")))
}
fn building(w: &World, reg: &str, key: Key) -> Object {
    Object {
        pointer_self: key.0,
        unique_id: key.1,
        pointer_house: 2,
        pointer_technotypeclass: w.by(reg).unwrap().pointer_self,
        health: 250,
        current_mission: 5,
        on_map: true,
        object_type: 6,
        ..Default::default()
    }
}
fn test_state(country: &str, cash: i32) -> GameState {
    GameState {
        current_frame: 100,
        tech_level: 10,
        houses: vec![House {
            self_: 2,
            array_index: 1,
            faction: country.into(),
            available_money: cash,
            money: cash,
            ..Default::default()
        }],
        ..Default::default()
    }
}
fn inspect<T>(w: &World, s: &GameState, mixed: bool, run: impl FnOnce(&mut View) -> T) -> T {
    let intel = Default::default();
    let snap = Snap::new(
        &intel,
        w,
        s,
        &[],
        [0, 0, 0, if mixed { 2 } else { 0 }],
        0,
        vec![],
    );
    run(&mut View::build(&snap, &s.houses[0]))
}
#[test]
fn defense_commit_and_technology() {
    let Some(mut w) = defense_fixture() else {
        return;
    };
    let mut s = test_state("Arabs", 2000);
    let tower = w.by("NALASR").unwrap().pointer_self;
    let alt = w.by("TESLA").unwrap().pointer_self;
    let yard = w.by("NACNST").unwrap().array_index;
    w.types.get_mut(&tower).unwrap().prerequisites = vec![-3, yard];
    w.types.get_mut(&alt).unwrap().prerequisites = vec![yard];
    let director = || Director {
        scores: IndexMap::from([(tower, 100.)]),
        selected: Some(tower),
        ..Default::default()
    };
    s.objects.push(building(&w, "NACNST", (11, 62)));
    let mut lost = director();
    let mut retry = director();
    retry.scores.insert(alt, 50.);
    retry.last = Some(100);
    inspect(&w, &s, false, |v| {
        lost.choices(v);
        assert_eq!(lost.pick(v), None);
        assert_eq!((lost.selected, lost.last), (None, None));
        let mut replacement = director();
        replacement.scores.insert(alt, 50.);
        replacement.choices(v);
        assert_eq!(replacement.pick(v), Some((alt, false)));
        assert_eq!(
            (replacement.selected, replacement.last),
            (Some(alt), Some(100))
        );
        retry.choices(v);
        assert_eq!(retry.pick(v), None);
    });
    s.current_frame += 1;
    inspect(&w, &s, false, |v| {
        retry.choices(v);
        assert_eq!(retry.pick(v), Some((alt, false)));
    });
    s.objects.push(building(&w, "NAHAND", (12, 63)));
    inspect(&w, &s, false, |v| {
        lost.choices(v);
        assert_eq!(lost.pick(v), Some((tower, false)));
        let mut valid = director();
        valid.scores.insert(alt, 200.);
        valid.choices(v);
        assert_eq!(valid.normal, Some(alt));
        assert_eq!(valid.pick(v), Some((tower, false)));
        assert_eq!(valid.selected, Some(tower));
        assert!(valid.pick(v).is_none());
    });
    let mut q = test_state("Arabs", 2000);
    let mut lab = w.by("GATECH").unwrap().clone();
    lab.tech_level = 8;
    lab.build_limit = 1;
    lab.prerequisites = vec![112];
    let allowed = |s: &GameState, t: &Type, mixed| inspect(&w, s, mixed, |v| v.buildable(t));
    assert!(!allowed(&q, &lab, false));
    assert!(allowed(&q, &lab, true));
    q.houses[0].current_player = true;
    assert!(!allowed(&q, &lab, true));
    q.houses[0].current_player = false;
    for level in [-1, 11] {
        lab.tech_level = level;
        assert!(!allowed(&q, &lab, true));
    }
    lab.tech_level = 8;
    q.objects.push(building(&w, "GATECH", (99, 111)));
    assert!(!allowed(&q, &lab, true));
}
#[test]
fn defense_cancellation_and_release() {
    let Some(w) = defense_fixture() else { return };
    let mut s = test_state("Arabs", 2000);
    let t = w.by("NALASR").unwrap();
    let tp = t.pointer_self;
    let key = (16, 81);
    let intruder = (55, 78);
    let mut product = building(&w, "NALASR", key);
    product.on_map = false;
    product.in_limbo = true;
    s.objects.push(product.clone());
    s.factories.push(Factory {
        object: key.0,
        owner: 2,
        ..Default::default()
    });
    let held = || Director {
        held: Some(tp),
        reserve: Some(tp),
        releases: HashMap::from([(tp, intruder)]),
        ..Default::default()
    };
    let mut d = held();
    inspect(&w, &s, false, |v| {
        let mut p = Plan::default();
        d.check(v, true, &mut p);
        assert_eq!(d.identity, Some(key));
        assert!(d.may_place(t, Some(&product)));
        let mut reused = product.clone();
        reused.unique_id += 1;
        assert!(!d.may_place(t, Some(&reused)));
        d.shortfall = true;
        assert!(!d.may_place(t, Some(&product)));
        d.shortfall = false;
        d.place_offered(tp, key);
        d.placed(tp, key, false);
        assert!(d.temporary.is_empty());
        assert_eq!(d.held, Some(tp));
        d.place_offered(tp, key);
        d.placed(tp, key, true);
        assert_eq!(d.temporary[&key], intruder);
        assert_eq!(d.release(tp), None);
        assert!(d.held.is_none());
        for ok in [false,true]{
            let mut brain=Brain::new(1,2);
            brain.defenses=held();
            brain.defenses.reserve=None;
            brain.defenses.identity=Some(key);
            brain.layout.test_offered_product((key.0,key.1,tp));
            let order=Order{op:2,target:tp,x:768,y:256,..Default::default()};
            brain.sent(order,9583);
            assert!(!brain.layout.placing(key.0,key.1+1,tp));
            let mut plan=Plan::default();
            brain.check_reserve(v,true,&mut plan);
            assert!(plan.orders.is_empty()&&brain.defenses.cancel.is_none());
            brain.placement_feedback(order,9685,ok,None);
            brain.check_reserve(v,true,&mut plan);
            if ok{assert!(plan.orders.is_empty()&&brain.defenses.held.is_none());}
            else{assert_eq!(plan.orders.len(),1);assert_eq!(plan.orders[0].op,8);}
        }
        let mut promoted = held();
        promoted.normal = Some(tp);
        promoted.check(v, true, &mut p);
        assert_eq!((promoted.selected, promoted.held), (Some(tp), None));
        assert!(p.orders.is_empty());
        let mut b = Brain::new(1, 2);
        b.defenses = held();
        b.defense_received(tp, false);
        assert_eq!(b.defenses.held, None);
    });
    // Match the observed late cancel replies. Failed writes do not create
    // an in-flight command. Do not extend the documented 60 frame retry.
    for (first,second,end) in [(3878,3939,3958),(6948,7012,7081),(7750,7817,7886),(8059,8145,8178),(9448,9516,9637)]{
        let mut brain=Brain::new(1,2);
        brain.defenses=held();brain.defenses.reserve=None;
        let orders=|b:&mut Brain,f:u32|{
            let mut input=s.clone();input.current_frame=f;
            inspect(&w,&input,false,|v|{
                let mut plan=Plan::default();b.check_reserve(v,true,&mut plan);
                plan.orders
            })
        };
        let batch=orders(&mut brain,first);
        assert_eq!(batch.len(),1);
        let order=batch[0];brain.sent(order,first);
        let receipt=|frame,status|Receipt{order,status,frame,code:if status==1{0}else{-3},age:1.};
        brain.ack(second,&receipt(first-1,1),&w);
        assert!(orders(&mut brain,second).is_empty(),"duplicate cancel while outstanding {first} -> {second}");
        brain.ack(end,&receipt(first,2),&w);
        let retry=orders(&mut brain,end);
        assert_eq!(retry.len(),1);
        brain.sent(retry[0],end);
        brain.ack(end+1,&receipt(first,1),&w);
        assert!(orders(&mut brain,end+60).is_empty());
        brain.ack(end+61,&receipt(end,1),&w);
        assert!(orders(&mut brain,end+62).is_empty());
        assert!(brain.defenses.held.is_none());
        brain.defenses=held();brain.defenses.reserve=None;
        let q=orders(&mut brain,end+100)[0];
        brain.sent(q,end+100);
        let mut other=s.clone();other.current_frame=end+165;
        other.objects[0].unique_id+=1;
        inspect(&w,&other,false,|v|{
            let mut plan=Plan::default();brain.check_reserve(v,true,&mut plan);
            assert!(plan.orders.is_empty()&&brain.defenses.held.is_none());
        });
    }
    let mut c = held();
    c.normal = Some(w.by("TESLA").unwrap().pointer_self);
    for (f, n) in [(100, 1), (101, 0), (159, 0), (160, 1)] {
        s.current_frame = f;
        inspect(&w, &s, false, |v| {
            let mut p = Plan::default();
            c.check(v, true, &mut p);
            assert_eq!(p.orders.len(), n);
            if n > 0 {
                let q = &p.orders[0];
                assert_eq!((q.op, q.actor, q.x, q.seat), (8, key.0, key.1 as i32, 1));
            }
            assert!(!c.may_place(t, Some(&product)));
        });
    }
    s.objects[0].unique_id += 1;
    inspect(&w, &s, false, |v| c.check(v, true, &mut Plan::default()));
    assert!(c.held.is_none());
    assert!(c.cancel.is_none());
}

#[test]
fn defense_policy_score_and_reload() {
    let Some(mut w) = defense_fixture() else {
        return;
    };
    let mut s = test_state("Arabs", 3000);
    let ptr = |r: &str| w.by(r).unwrap().pointer_self;
    let (reserve, flak, iron, nuke) = (ptr("NALASR"), ptr("NAFLAK"), ptr("NAIRON"), ptr("NAMISL"));
    let d = &mut Director::default();
    let brain = Brain::new(1, 2);
    for (isolated, cash, x, y, pull) in
        [(true, 3000., 110., 80., 80.), (false, 999., 20., -80., 10.)]
    {
        inspect(&w, &s, false, |v| {
            v.facts.vars.insert("CashAfterT", cash);
            let mut signals = Signals::default();
            for key in [
                "HomeLosing",
                "UnhandledIntruder",
                "NavalBombardmentLosing",
                "FrenchOrYuriEnemy",
            ] {
                signals.set(key, true);
            }
            signals.set("NoEnemyLandConnection", isolated);
            signals.values.insert("EnemyMobileAirValue", 5000.);
            signals
                .threats
                .extend([("HomeLosing", (70, 140)), ("UnhandledIntruder", (71, 141))]);
            d.score(v, &brain, signals).unwrap();
            assert!(!d.scores.contains_key(&reserve));
            assert!(d.reserves.contains_key(&reserve));
            assert_eq!(d.release(reserve), Some((71, 141)));
            assert_eq!(
                (
                    d.scores[&flak],
                    d.scores[&iron],
                    d.scores[&nuke],
                    d.pull("NATECH")
                ),
                (60., x, y, pull)
            );
            assert!(!v.defenses().contains_key("YAPSYT*"));
        });
    }
    inspect(&w, &s, true, |v| {
        let rows = v.defenses();
        assert_eq!(rows["NALASR*"], "Arabs.NALASR*");
        for name in ["YAPSYT*", "GAPILL*", "NAFLAK"] {
            assert!(rows.contains_key(name));
        }
    });
    s.objects.push(building(&w, "NAMISL", (6, 70)));
    inspect(&w, &s, false, |v| {
        v.facts.vars.insert("CashAfterT", 5000.);
        let mut signals = Signals::default();
        signals.set("NoEnemyLandConnection", true);
        signals.set("FrenchOrYuriEnemy", false);
        d.score(v, &brain, signals).unwrap();
        assert!(!d.scores.contains_key(&nuke));
        assert_eq!(d.pull("NATECH"), 30.);
    });
    // Original cap fixture registers only NAMISL in c.T.
    w.types.remove(&iron);
    inspect(&w, &s, false, |v| {
        v.facts.vars.insert("CashAfterT", 5000.);
        let mut signals = Signals::default();
        signals.set("NoEnemyLandConnection", true);
        d.score(v, &brain, signals).unwrap();
        assert!(!d.scores.contains_key(&nuke));
        assert!(d.pulls.is_empty());
    });
    let dir = std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap())
        .join("reload-receipts")
        .join(format!(
            "defense-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Defense.ini");
    let reload = |w: &mut World, text: &str| {
        std::fs::write(&file, text).unwrap();
        w.listener.update_defense(&dir, &mut w.cfg);
    };
    let custom="[Settings]\nEnabled=yes\n[Default.NAFLAK]\nBase=100\n[Nod.NAFLAK]\nBase=101\n[Arabs.NAFLAK]\nBase=102\n[Arabs.NALASR*]\nBase=0\n";
    let before = w.listener.defense_rev;
    let tp = w.types.get_mut(&reserve).unwrap();
    tp.prerequisites.clear();
    for (round, expected) in [102., 2090.].into_iter().enumerate() {
        reload(&mut w, &custom.replace("102", &expected.to_string()));
        inspect(&w, &s, false, |v| {
            d.score(v, &brain, Signals::default()).unwrap();
            assert_eq!(d.scores[&flak], expected);
            assert_eq!(d.reserve, Some(reserve));
            v.facts.vars.insert("CashGapT", 1.);
            d.score(v, &brain, Signals::default()).unwrap();
            assert!(d.reserve.is_none());
            v.facts.vars.insert("CashGapT", 0.);
            v.facts.vars.insert("CashShortfallFrames", 0.);
            d.score(v, &brain, Signals::default()).unwrap();
            assert!(d.reserve.is_none());
        });
        assert_eq!(w.listener.defense_rev, before + 1 + round as u64);
    }
    s.houses[0].current_player = true;
    inspect(&w, &s, false, |v| {
        d.score(v, &brain, Signals::default()).unwrap();
        assert!(d.reserve.is_none());
    });
    reload(&mut w, "[Settings]\nEnabled=no\n");
    inspect(&w, &s, false, |v| {
        d.score(v, &brain, Signals::default()).unwrap();
        assert!(d.scores.is_empty() && d.reserves.is_empty() && d.normal.is_none());
    });
}
#[test]
fn defense_idle_and_identity() {
    let Some(mut w) = defense_fixture() else {
        return;
    };
    let mut s = test_state("YuriCountry", 0);
    let key = (5, 81);
    let target = (8, 9);
    let tower = building(&w, "YAPSYT", key);
    s.objects.push(tower.clone());
    let mut d = Director::default();
    let brain = Brain::new(1, 2);
    let refresh = |w: &World, s: &GameState, d: &mut Director, theft: bool, threat: f64| {
        inspect(w, s, false, |v| {
            d.stamp = Some((v.snap.s.economy_session_id, v.h.self_, v.f));
            let mut signals = Signals::default();
            signals.set("HomeSeverelyLosing", false);
            signals.set("UnhandledTheft20", theft);
            signals.values.insert("Threat", threat);
            d.score(v, &brain, signals).unwrap();
        });
    };
    let sales = |w: &World, s: &GameState, d: &mut Director| {
        inspect(w, s, false, |v| {
            let mut p = Plan::default();
            d.track(v, &mut p);
            for q in &p.orders {
                assert_eq!(
                    (q.op, q.seat, q.kind, q.actor, q.x, q.y),
                    (5, 1, 2, 5, 81, 250)
                );
            }
            p.orders.len()
        })
    };
    refresh(&w, &s, &mut d, false, 0.);
    assert!(d.idle.contains("YAPSYT*") && !d.idle.contains("YAPSYT"));
    assert_eq!(sales(&w, &s, &mut d), 0);
    d.temporary.insert(key, target);
    for _ in 0..2 {
        assert_eq!(sales(&w, &s, &mut d), 1);
        assert_eq!(d.temporary.get(&key), Some(&target));
    }
    refresh(&w, &s, &mut d, true, 0.);
    assert_eq!(sales(&w, &s, &mut d), 0);
    s.houses[0].available_money = 20;
    refresh(&w, &s, &mut d, false, 0.);
    assert_eq!(sales(&w, &s, &mut d), 0);
    s.houses[0].available_money = 0;
    refresh(&w, &s, &mut d, false, 0.);
    s.houses[0].available_money = 20;
    assert_eq!(sales(&w, &s, &mut d), 0);
    s.houses[0].available_money = 0;
    s.houses.push(House {
        array_index: 2,
        self_: 12,
        name: "Enemy".into(),
        ..Default::default()
    });
    s.objects.push(Object {
        pointer_house: 12,
        target_object: 5,
        ..building(&w, "GACNST", (3, 88))
    });
    assert_eq!(sales(&w, &s, &mut d), 0);
    s.objects[1].health = 0;
    assert_eq!(sales(&w, &s, &mut d), 0);
    s.objects[1].health = 250;
    s.objects[1].on_map = false;
    assert_eq!(sales(&w, &s, &mut d), 0);
    s.objects[1].in_limbo = true;
    assert_eq!(sales(&w, &s, &mut d), 1);
    s.objects[1].in_limbo = false;
    s.houses[1].allies_mask = 1 << 1;
    assert_eq!(sales(&w, &s, &mut d), 1);
    s.houses[1].allies_mask = 0;
    s.houses[1].faction = "Neutral".into();
    assert_eq!(sales(&w, &s, &mut d), 1);
    s.houses[1].faction = "Arabs".into();
    s.objects[1].pointer_technotypeclass = 0;
    assert_eq!(sales(&w, &s, &mut d), 1);
    s.objects.pop();
    s.objects[0].health = 0;
    assert_eq!(sales(&w, &s, &mut d), 0);
    assert_eq!(d.temporary.get(&key), Some(&target));
    s.objects[0].health = 250;
    s.objects[0].on_map = false;
    assert_eq!(sales(&w, &s, &mut d), 0);
    assert_eq!(d.temporary.get(&key), Some(&target));
    s.objects[0].on_map = true;
    assert_eq!(sales(&w, &s, &mut d), 1);
    s.current_frame += 1;
    assert_eq!(sales(&w, &s, &mut d), 0);
    s.houses[0].money = 5;
    s.factories.push(Factory {
        owner: 2,
        object: 17,
        balance: 1400,
        ..Default::default()
    });
    for (hold, suspended, funds, sell) in [
        (false, false, 5, 0),
        (true, true, 5, 0),
        (true, false, 40, 0),
        (true, false, 5, 1),
        (true, false, 25, 0),
        (true, false, 24, 1),
    ] {
        s.factories[0].on_hold = hold;
        s.factories[0].is_suspended = suspended;
        s.houses[0].available_money = funds;
        refresh(&w, &s, &mut d, false, 0.);
        assert_eq!(sales(&w, &s, &mut d), sell);
    }
    s.houses[0].money = 0;
    s.houses[0].available_money = 0;
    s.factories[0].object = 5;
    s.objects.clear();
    assert_eq!(sales(&w, &s, &mut d), 0);
    assert_eq!(d.temporary.get(&key), Some(&target));
    s.factories.clear();
    assert_eq!(sales(&w, &s, &mut d), 0);
    assert!(d.temporary.is_empty());
    s.objects.push(tower);
    let row = w.cfg.defense.get_mut("YuriCountry.YAPSYT").unwrap();
    for (k, val) in [
        ("SellWhenIdle", "yes"),
        ("Bonus", "Threat>2:10"),
        ("Cap", "1"),
    ] {
        row.insert(k.into(), val.into());
    }
    for (threat, expected) in [(3., 0), (1., 1)] {
        refresh(&w, &s, &mut d, false, threat);
        assert_eq!(sales(&w, &s, &mut d), expected);
    }
}

#[test]
fn idle23_wait_for_matching_sale_only() {
    let Some(root)=std::env::var_os("NX_EVIDENCE") else{return};
    let dir=Path::new(&root).join("rooms/watch23-owns-long13");
    let mut w=world(&dir);
    let data:Value=serde_json::from_slice(&std::fs::read(dir.join("own23-late.json")).unwrap()).unwrap();
    let s=GameState::decode(&*std::fs::read(dir.join("own23-late.pb")).unwrap()).unwrap();
    w.refresh_fields(&s);
    let intel=Default::default();
    let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    let first=dec::<u32>(&data["earlier"][1]);
    let actor=dec::<u32>(&data["earlier"][9]);
    let seat=dec::<i32>(&data["earlier"][2]);
    let uid=dec::<u32>(&data["earlier"][7]);
    let me=s.houses.iter().find(|h|h.array_index==seat).unwrap();
    let v=View::build(&snap,me);
    assert!(first<v.f);
    let mut brain=Brain::new(seat,1);
    let d=&mut brain.defenses;
    d.stamp=Some((s.economy_session_id,me.self_,v.f));
    d.blocked=dec(&data["row"]["blocked"]);
    d.idle=dec(&data["row"]["idle"]);
    d.temporary=dec::<Vec<(Key,Key)>>(&data["row"]["temporary"]).into_iter().collect();
    let issue=|brain:&mut Brain|{
        let mut p=Plan::default();
        brain.defenses.track(&v,&mut p);
        p.orders
    };
    let q=issue(&mut brain)[0];
    assert_eq!((q.op,q.kind,q.actor,q.x as u32),(5,2,actor,uid));
    // Planning alone never creates a lease. The ring must have accepted the order.
    assert_eq!(issue(&mut brain).len(),1);
    brain.sent(q,first);
    assert!(issue(&mut brain).is_empty());
    let ack=|order,frame,status,code|Receipt{order,frame,status,code,age:0.};
    for stale in [ack(q,first-1,1,0),ack(Order{x:q.x+1,..q},first,1,0),
        ack(Order{actor:q.actor+1,..q},first,1,0),ack(Order{seat:seat+1,..q},first,1,0)]{
        brain.ack(v.f,&stale,&w);
        assert!(issue(&mut brain).is_empty());
    }
    brain.ack(v.f,&ack(q,first,2,-8),&w);
    assert_eq!(issue(&mut brain).len(),1);
    brain.sent(q,v.f);
    brain.ack(v.f,&ack(q,first,1,0),&w);
    assert!(issue(&mut brain).is_empty());
    brain.ack(v.f,&ack(q,v.f,1,0),&w);
    assert_eq!(brain.defenses.pending_idle,None);
}

#[test]
fn defense24_recheck_limits_at_publication_between_refreshes() {
    let Some(mut w)=defense_fixture() else{return};
    let first=w.by("YAPPET").unwrap().pointer_self;
    let other=w.by("YAPSYT").unwrap().pointer_self;
    for t in [first,other]{w.types.get_mut(&t).unwrap().prerequisites.clear();}
    assert_eq!(w.types[&first].build_limit,1);
    for mixed in [false,true]{
        let mut s=test_state("YuriCountry",10000);
        let mut d=Director{
            scores:IndexMap::from([(first,60.),(other,30.)]),selected:Some(first),
            reserves:IndexMap::from([(other,10.)]),
            caps:HashMap::from([((other,false),1),((other,true),2)]),
            ..Default::default()
        };
        let choose=|d:&mut Director,s:&GameState|inspect(&w,s,mixed,|v|{
            d.choices(v);
            let selected=d.pick(v);
            if selected.is_some(){assert_eq!(d.pick(v),None)}
            selected
        });
        let mut o=building(&w,"YAPPET",(501,601));o.in_limbo=true;o.on_map=false;
        s.objects.push(o);
        assert_eq!(choose(&mut d,&s),Some((first,false)));
        s.current_frame+=1;
        s.objects[0].in_limbo=false;s.objects[0].on_map=true;s.objects[0].current_mission=18;
        assert_eq!(choose(&mut d,&s),Some((other,false)));
        s.current_frame+=1;
        s.objects.push(building(&w,"YAPSYT",(502,602)));
        assert_eq!(choose(&mut d,&s),Some((other,true)));
        s.current_frame+=1;
        s.objects.push(building(&w,"YAPSYT",(503,603)));
        assert_eq!(choose(&mut d,&s),None);
        s.current_frame+=1;
        s.objects[0].health=0;
        assert_eq!(choose(&mut d,&s),Some((first,false)));
        s.current_frame+=1;
        s.objects[0].health=250;s.objects[0].pointer_house=3;
        assert_eq!(choose(&mut d,&s),Some((first,false)));
    }
}

#[test]
fn defense24_diplomatic_roster_and_bonuses(){
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let room=root.join("rooms/cross24-eg-force-full-a");
    let mut w=world(&room);
    let rows:Vec<(u32,u32,bool,String,String,bool,bool)>=serde_json::from_slice(
        &std::fs::read(root.join("resume24/defense24/roster.json")).unwrap()).unwrap();
    assert_eq!(rows.len(),240);
    let orig=GameState::decode(&*std::fs::read(room.join("initial.pb")).unwrap()).unwrap();
    let mut me=orig.houses[0].clone();
    let mut other=orig.houses[1].clone();
    for (a,b,dead,name,country,same,expected) in rows{
        me.allies_mask=a;other.allies_mask=b;
        other.defeated=dead;other.name=name;other.faction=country;
        assert_eq!(situation::diplomatic_enemy(&me,if same{&me}else{&other}),expected);
        if dead{assert!(!situation::economic_enemy(&me,&other));}
    }
    // Replay every original Egypt country-flag observation with the real
    // roster. No tactical target may be introduced for the spectator.
    let expected:Vec<Value>=serde_json::from_slice(&std::fs::read(room.join("defense-decisions.json")).unwrap()).unwrap();
    let frames=expected.iter().map(|r|(dec::<u32>(&r[0]),&r[2])).collect::<HashMap<_,_>>();
    let mut fp=std::io::BufReader::new(std::fs::File::open(room.join("decisions.bin")).unwrap());
    use std::io::Read;
    let mut head=[0u8;4];let mut n=0;
    while fp.read_exact(&mut head).is_ok(){
        let mut row=vec![0;u32::from_le_bytes(head)as usize];
        fp.read_exact(&mut row).unwrap();
        let s=GameState::decode(&*row).unwrap();
        let Some(want)=frames.get(&s.current_frame)else{continue};
        let observer=&s.houses[0];
        assert!(observer.defeated&&observer.current_player);
        let info=Default::default();w.refresh_fields(&s);
        let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[2]);
        assert!(!v.enemy.iter().any(|o|o.pointer_house==observer.self_));
        assert_eq!(sensors(&v,&[],false).unwrap().active("FrenchOrYuriEnemy"),want["signals"]["FrenchOrYuriEnemy"]);
        n+=1;
    }
    assert_eq!(n,534);
}

#[test]
fn defense24_roster_without_live_defenders(){
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let p=root.join("resume24/defense24/attack11289");
    let x:Value=serde_json::from_slice(&std::fs::read(p.join("evidence.json")).unwrap()).unwrap();
    let mut w=world(&root.join("rooms").join(x["tag"].as_str().unwrap()));
    let cases:Vec<(String,Value)>=serde_json::from_slice(&std::fs::read(p.join("variants.json")).unwrap()).unwrap();
    assert_eq!(cases.len(),5);
    let uid=&x["predictions"][0]["ours"][0][0];
    for (path,item)in cases{
        let s=GameState::decode(&*std::fs::read(p.join(&path)).unwrap()).unwrap();
        w.refresh_fields(&s);
        let info=Default::default();
        let mut snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
        scene(&mut snap,&x["groups"]);
        let h=s.houses.iter().find(|t|x["seat"]==t.array_index).unwrap();
        let mut v=View::build(&snap,h);
        assert!(!v.own.iter().any(|o|o.unique_id==*uid));
        v.populate(&w.nav.route(v.home,&[]));
        let got=sensors(&v,&dec::<Vec<u32>>(&item["targets"]),item["sensors"]["WallTarget"]==true).unwrap();
        for (k,expect) in item["sensors"].as_object().unwrap(){
            let n=expect.as_f64().unwrap_or_else(||expect.as_bool().unwrap()as u8 as f64);
            assert_eq!(got.values.get(k.as_str()),Some(&n),"{path} {k}");
        }
        assert_eq!(json!(got.threats),item["threats"]);
        assert_eq!(got.closest.unwrap().2,None);
    }
}

#[test]
fn defense24_ordered_nearby_buildings(){
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let items:Vec<Value>=serde_json::from_slice(&std::fs::read(root.join("resume24/defense24/near/near.json")).unwrap()).unwrap();
    let point=|x:&Value|(f64::from_bits(dec(&x[0])),f64::from_bits(dec(&x[1])));
    let mut counts=[0usize;3];
    for z in items{
        let buildings=z["buildings"].as_array().unwrap().iter().map(point).collect::<Vec<_>>();
        for row in z["units"].as_array().unwrap(){
            let u=point(&row[0]);counts[0]+=1;
            for (k,r)in [(1,15.),(2,20.)]{
                let shortlist=buildings.iter().enumerate().filter(|&(_,b)|near_main(u,*b,r)).map(|(i,_)|i).collect::<Vec<_>>();
                if k==1{
                    counts[1]+=shortlist.len();counts[2]+=buildings.len();
                    if z["method"]=="test_distant_bases_are_not_sent_to_exact_distance_or_path_queries"{
                        assert!(shortlist.len()<buildings.len()/4);
                    }
                }
                // Match Python's "not greater than", including unordered NaN comparisons.
                let kept=shortlist.into_iter().filter(|&i|{
                    let b=buildings[i];!((b.0-u.0).hypot(b.1-u.1)/256.>r)
                }).collect::<Vec<_>>();
                assert_eq!(kept,dec::<Vec<usize>>(&row[k]),"{} {:?} {r}",z["method"],u);
            }
        }
    }
    assert_eq!(counts[0],4133);eprintln!("nearby points, exact distances, previous distances {counts:?}");
}

#[test]
fn defense24_sensor_matrix(){
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let path=root.join("resume24/defense24/matrix3");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(path.join("matrix.json")).unwrap()).unwrap();
    assert_eq!(cases.len(),248);
    let mut w=world(&root.join("rooms/valley-cash-corner24a"));
    let info=Default::default();
    let (mut n,mut mismatches)=(0,0);
    for case in cases{
        let name=case["name"].as_str().unwrap();
        let s=GameState::decode(&*std::fs::read(path.join(case["path"].as_str().unwrap())).unwrap()).unwrap();
        let h=s.houses.iter().find(|h|h.array_index==case["seat"]).unwrap();
        let mut masks=[0;4];if case["all"]==true{masks[3]=1<<h.array_index;}
        w.refresh_fields(&s);
        let mut snap=Snap::new(&info,&w,&s,&[],masks,0,vec![]);
        scene(&mut snap,&case["groups"]);
        let mut v=View::build(&snap,h);v.populate(&w.nav.route(v.home,&[]));
        let reference=&case["main"];
        let got=sensors(&v,&dec::<Vec<u32>>(&reference["targets"]),case["wall"]==true).unwrap();
        let mut wrong=vec![];
        for (k,x) in reference["sensors"].as_object().unwrap(){
            let need=x.as_f64().unwrap_or_else(||x.as_bool().unwrap()as u8 as f64);
            if got.values.get(k.as_str())!=Some(&need){
                wrong.push(format!("{k} expected {need} got {:?}",got.values.get(k.as_str())));
            }
            n+=1;
        }
        if json!(got.threats)!=reference["threats"]{
            wrong.push(format!("targets want {} got {}",reference["threats"],json!(got.threats)));
        }
        if !wrong.is_empty(){mismatches+=1;eprintln!("difference {name} {}",wrong.join(", "));}
    }
    eprintln!("sensor fields {n} identities 248 mismatched cases {mismatches}");
    assert_eq!(mismatches,0);
}

#[test]
fn defense24_idle_inputs(){
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let folder=root.join("resume24/defense24/idle3");
    let mut w=world(&root.join("rooms/valley-cash-corner24a"));
    let cases:Vec<(usize,i32,bool,bool,bool,i32,bool)>=serde_json::from_slice(&std::fs::read(folder.join("cases.json")).unwrap()).unwrap();
    let cold:Value=serde_json::from_slice(&std::fs::read(folder.join("cold.json")).unwrap()).unwrap();
    let row=&cold["row"];
    let s=GameState::decode(&*std::fs::read(folder.parent().unwrap().join("matrix3").join(row["path"].as_str().unwrap())).unwrap()).unwrap();
    let mut maps=std::mem::take(&mut w.seas);
    let info=Default::default();
    {
        let mut snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
        scene(&mut snap,&row["groups"]);
        let h=s.houses.iter().find(|h|h.array_index==row["seat"]).unwrap();
        let v=View::build(&snap,h);
        let got=sensors(&v,&[],false).unwrap();
        assert_eq!(got.values.len(),5);
        for(k,x)in &got.values{
            let actual=&cold["cold"][k];
            assert_eq!(*x,actual.as_f64().unwrap_or_else(||actual.as_bool().unwrap()as u8 as f64),"{k}");
        }
        assert!(got.threats.is_empty()&&got.closest.is_none());
    }
    let brain=Brain::new(1,2);
    let mut director=Director::default();let mut errors=vec![];
    assert_eq!(cases.len(),864);
    for (n,cash,ready,home,theft,threat,expected) in cases{
        if ready==w.seas.land.is_empty(){std::mem::swap(&mut maps,&mut w.seas);}
        let r=w.cfg.defense.get_mut("YuriCountry.YAPSYT*").unwrap();
        r.clear();
        for line in std::fs::read_to_string(folder.join(format!("case{n}.ini"))).unwrap().lines().skip(3){
            let (k,v)=line.split_once('=').unwrap();r.insert(k.trim().into(),v.trim().into());
        }
        let s=test_state("YuriCountry",cash);
        inspect(&w,&s,false,|v|{
            let mut signals=Signals::default();
            signals.set("HomeSeverelyLosing",home);signals.set("UnhandledTheft20",theft);
            signals.values.insert("Threat",threat as f64);
            director.score(v,&brain,signals).unwrap();
            assert_eq!(director.blocked,cash==0);
            if director.idle.contains("YAPSYT*")!=expected{errors.push((n,cash,ready,home,theft,threat,expected));}
        });
    }
    eprintln!("idle 864 failures {} cases {:?}",errors.len(),errors.iter().map(|a|a.0).collect::<std::collections::BTreeSet<_>>());
    assert!(errors.is_empty());
}

#[test]
fn defense24_naval_participants() {
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let folder=root.join("resume24/defense24/boats2");
    let inputs:Vec<Value>=serde_json::from_slice(&std::fs::read(folder.join("cases.json")).unwrap()).unwrap();
    assert_eq!(inputs.len(),369);
    let mut w=world(&root.join("rooms/valley-cash-corner24a"));
    let info=Default::default();
    let mut total=[0;3];
    let mut diff=BTreeMap::new();
    for case in inputs {
        let name=case["name"].as_str().unwrap();
        let s=GameState::decode(&*std::fs::read(folder.join(case["path"].as_str().unwrap())).unwrap()).unwrap();
        let h=s.houses.iter().find(|h|h.array_index==6).unwrap();
        let mut changed=vec![];
        for u in &s.objects{
            if let Some(cost)=case["costs"].get(w.name(u)){
                let p=u.pointer_technotypeclass;
                let ty=w.types.get_mut(&p).unwrap();
                changed.push((p,ty.cost));
                ty.cost=dec(cost);
            }
        }
        if let Some(guns)=case["guns"].as_str(){
            w.cfg.defense.get_mut("Settings").unwrap().insert("NavalBombardment".into(),guns.into());
        }
        w.refresh_fields(&s);
        let mut snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
        scene(&mut snap,&case["scene"]);
        let mut v=View::build(&snap,h);
        v.sea_enemies=dec(&case["connected"]);
        let mut forecast_calls=vec![];
        let mut routes=vec![];
        let got=sensor_inputs(&v,&[],false,|u,b,radius|{
            assert_eq!(radius,15.);
            let pair=case["distances"].as_array().unwrap().iter().find(|r|
                r[0]==u.pointer_self&&r[1]==b.pointer_self).unwrap_or_else(||panic!("{name} route {:?} {:?}",id(u),id(b)));
            routes.push(pair.clone());
            pair[2].as_f64().unwrap_or(f64::INFINITY)
        },|a,b|{
            forecast_calls.push(json!([a,b].map(|list|list.iter().map(|u|u.pointer_self).collect::<Vec<_>>())));
            Ok(dec(&case["grade"]))
        }).unwrap();
        total[0]+=forecast_calls.len();
        total[1]+=routes.len();
        let mut bad=vec![];
        for (k,x) in case["signals"].as_object().unwrap(){
            let expected=x.as_f64().unwrap_or_else(||x.as_bool().unwrap()as u8 as f64);
            if got.values.get(k.as_str())!=Some(&expected){
                bad.push(format!("{k} wanted {expected} got {:?}",got.values.get(k.as_str())));
            }
            total[2]+=1;
        }
        if json!(got.threats)!=case["threats"]{
            bad.push(format!("targets wanted {} got {}",case["threats"],json!(got.threats)));
        }
        if json!(routes)!=case["distances"]{
            bad.push(format!("routes wanted {} got {}",case["distances"],json!(routes)));
        }
        if json!(forecast_calls)!=case["calls"]{
            bad.push(format!("predict wanted {} got {}",case["calls"],json!(forecast_calls)));
        }
        if !bad.is_empty(){diff.insert(name.to_string(),bad);}
        for (p,cost) in changed.into_iter().rev(){w.types.get_mut(&p).unwrap().cost=cost;}
    }
    for (name,msg) in &diff{eprintln!("naval diff {name} {}", msg.join(", "));}
    eprintln!("naval: forecast, distance, signals {total:?} wrong {}",diff.len());
    assert!(diff.is_empty());
    assert_eq!(total,[299,8,1845]);
}

#[test]
fn defense_reserve_errors_protect_an_existing_factory_order(){
    let Some(w)=defense_fixture() else{return};
    let mut s=test_state("Arabs",2000);
    let t=w.by("NALASR").unwrap().pointer_self;
    let key=(16,81);
    let mut product=building(&w,"NALASR",key);
    product.on_map=false;product.in_limbo=true;
    s.objects.push(product);
    s.factories.push(Factory{object:key.0,owner:2,..Default::default()});
    inspect(&w,&s,false,|v|{
        for bad_flag in [false,true]{
            let mut d=Director{held:Some(t),bad_policy:bad_flag,..Default::default()};
            if !bad_flag{
                d.invalid_bases.insert(t,"bad number".into());d.reserve_error=Some(t);
            }
            let mut p=Plan::default();
            d.check(v,true,&mut p);
            assert!(p.orders.is_empty()&&d.cancel.is_none());
            assert_eq!(d.held,Some(t));
            if !bad_flag{assert_eq!(d.problem.as_deref(),Some("bad number"));}
            d.bad_policy=false;
            d.clear_scores();
            d.reserve=Some(t);
            d.check(v,true,&mut p);
            assert!(p.orders.is_empty()&&d.held==Some(t));
            d.reserve=None;
            d.check(v,true,&mut p);
            assert_eq!(p.orders.len(),1);
            assert_eq!(p.orders[0].op,8);
            assert_eq!((p.orders[0].actor,p.orders[0].x as u32),key);
        }
        let mut normal=Director{held:Some(t),reserve_error:Some(t),normal:Some(t),..Default::default()};
        normal.invalid_bases.insert(t,"bad reserve".into());
        let mut orders=Plan::default();normal.check(v,true,&mut orders);
        assert_eq!(normal.selected,Some(t));assert!(normal.held.is_none()&&orders.orders.is_empty());
    });
}

#[test]
fn mp_building_orders_retry_by_queue_and_receipt() {
    let Some(mut w) = defense_fixture() else { return };
    let mut s = test_state("British", 0);
    let index = |name:&str| w.by(name).unwrap().pointer_self;
    let main=index("GAREFN");
    let turret=index("NALASR");
    let alternate=index("GAPOWR");
    let home=index("GACNST");
    for (n,reg) in ["GACNST","GAPOWR","GAPILE","NACNST","NAHAND"].iter().enumerate() {
        let mut o=building(&w,reg,(100+n as u32,200+n as u32));
        o.coordinates=Some(ground::xy((2560,2560)));
        s.objects.push(o);
    }
    let yard=w.by("NACNST").unwrap().array_index;
    w.types.get_mut(&turret).unwrap().prerequisites=vec![-3,yard];
    w.types.get_mut(&main).unwrap().prerequisites.clear();
    for ptr in [main,alternate] {
        let t=w.types.get_mut(&ptr).unwrap();
        t.required_houses=-1;
        t.forbidden_houses=-1;
    }
    assert_eq!(queue(&w.types[&main]),0);
    assert_eq!(queue(&w.types[&turret]),1);
    let inspect_order=|b:&mut Brain,s:&GameState,ptr:u32| {
        inspect(&w,s,false,|v| {
            let mut p=Plan::default();
            if ptr==turret {
                b.defenses.selected=Some(turret);
                b.defenses.scores.insert(turret,100.);
                b.defense_order(v,&mut p,b.busy_queues(v)[1]);
            } else if !b.busy_queues(v)[0] {
                b.start(v,&w.types[&ptr],&mut p);
            }
            p.orders.into_iter().map(|q|{assert_eq!((q.op,q.target),(1,ptr));q}).next()
        })
    };
    let receipt=|order,frame,status,code|Receipt{order,frame,status,code,age:0.};
    let mut bad=vec![];
    let mut count=0;
    for (ptr,other,begin) in [(main,turret,500u32),(turret,main,100)] {
        for delay in [0,1,3,4,11,12,180] {
            for (status,code) in [(2,-2),(2,-5),(2,-32),(1,0)] {
                s.current_frame=begin;
                let mut b=Brain::new(1,2);
                let first=inspect_order(&mut b,&s,ptr).expect("first order");
                b.sent(first,begin);
                assert!(inspect_order(&mut b,&s,ptr).is_none());
                b.ack(begin,&receipt(first,begin-1,2,-5),&w);
                assert_eq!(b.producing.get(&ptr),Some(&begin));
                s.current_frame=begin+delay;
                assert!(inspect_order(&mut b,&s,ptr).is_none());
                let parallel=inspect_order(&mut b,&s,other).is_some();
                b.ack(s.current_frame,&receipt(first,begin,status,code),&w);
                let held=inspect_order(&mut b,&s,ptr).is_some();
                if held!=(delay>0 && status!=1) || !parallel {
                    bad.push((ptr,delay,status,code,"receipt",parallel,held));
                }
                if held {count+=1;continue}
                if ptr==main && inspect_order(&mut b,&s,alternate).is_some() {
                    bad.push((ptr,delay,status,code,"other building",parallel,held));
                }
                s.current_frame+=1;
                let retry=inspect_order(&mut b,&s,ptr);
                if let Some(next)=retry {
                    b.sent(next,s.current_frame);
                    b.ack(s.current_frame,&receipt(first,begin,2,-5),&w);
                    assert_eq!(b.producing.get(&ptr),Some(&s.current_frame));
                    b.ack(s.current_frame,&receipt(next,s.current_frame,1,0),&w);
                    assert!(!b.producing.contains_key(&ptr));
                }else{
                    bad.push((ptr,delay,status,code,"next",parallel,held));
                }
                count+=1;
            }
        }
    }
    assert!(s.objects.iter().any(|x|x.pointer_technotypeclass==home));
    eprintln!("independent queues {count} cases, {} mismatched observations",bad.len());
    assert!(bad.is_empty(),"{:?}",&bad[..bad.len().min(8)]);
}

#[test]
fn building_receipts_preserve_policy_and_rescue_boundaries() {
    let Some(w)=defense_fixture() else {return};
    let normal=w.by("GAREFN").unwrap();
    let grinder=w.by("YAGRND").unwrap();
    let mut cases=0;
    for t in [normal,grinder] {
        for emergency in [false,true] {
            for delay in [0,1,3,8,151] {
                for (status,code) in [(1,0),(2,-2),(2,-5),(2,-32)] {
                    let mut b=Brain::new(1,2);
                    b.rescue.funding=emergency;
                    b.timers.insert((12,0),104);
                    b.power.wait=Some(t.pointer_self);
                    b.power.candidate(t.pointer_self,t.pointer_self);
                    let q=Order::factory(1,t,1);
                    b.sent(q,100);
                    b.ack(100+delay,&Receipt{order:q,frame:100,code,status,age:0.},&w);
                    assert_eq!(b.due(12,0,100+delay.max(1)),status==2 || delay>=4);
                    assert!(!b.due(12,0,100));
                    assert_eq!(b.power.wait.is_none(),status==1 || code== -5);
                    let blocked=emergency && t.pointer_self==grinder.pointer_self && code== -5;
                    assert_eq!(b.unavailable.get(&t.pointer_self).copied(),blocked.then_some(250+delay));
                    assert_eq!(b.accepted_queue[0],(status==1).then_some(100+delay));
                    cases+=1;
                }
            }
        }
    }
    assert_eq!(cases,80);
}

#[test]
fn mp_building_failure_is_visible_to_next_economy_pass() {
    let Some(mut w)=defense_fixture() else {return};
    let mut s=test_state("British",0);
    s.houses[0].type_array_index=1;
    let ptr=w.ids["GAREFN"];
    let t=w.types.get_mut(&ptr).unwrap();
    t.prerequisites.clear();t.required_houses=-1;t.forbidden_houses=-1;
    for (i,n) in ["GACNST","GAPOWR","GAPILE"].iter().enumerate(){
        let mut o=building(&w,n,(100+i as u32,200+i as u32));
        o.coordinates=Some(ground::xy((40000,55040)));
        s.objects.push(o);
    }
    for (code,delay) in [(-2,0),(-5,0),(-32,1),(-5,2),(-2,4)]{
        let mut b=Brain::new(1,2);
        b.settled=true;
        let attempt=|b:&mut Brain,s:&GameState|inspect(&w,s,false,|v|{
            let mut p=Plan::default();
            b.economy(v,&mut p);
            p.orders.into_iter().filter(|q|q.op==1 && q.target==ptr).collect::<Vec<_>>()
        });
        s.current_frame=500;
        let first=attempt(&mut b,&s);
        assert_eq!(first.len(),1,"initial refinery");
        b.sent(first[0],500);
        assert!(attempt(&mut b,&s).is_empty());
        b.ack(500+delay,&Receipt{order:first[0],frame:500,status:2,code,age:0.},&w);
        assert!(attempt(&mut b,&s).is_empty());
        s.current_frame=500+delay.max(1);
        let next=attempt(&mut b,&s);
        assert_eq!(next.len(),1,"retry after {code} delay {delay}");
        b.sent(next[0],s.current_frame);
        b.ack(s.current_frame,&Receipt{order:next[0],frame:s.current_frame,status:1,code:0,age:0.},&w);
        assert!(attempt(&mut b,&s).is_empty());
    }
}

#[test]
fn draw_again_only_after_success_among_highest_legal_towers() {
    let Some(mut w) = defense_fixture() else { return };
    let mut s = test_state("Russians", 10000);
    let [a, b, c] = ["YAGGUN", "GTGCAN", "GAGAP"].map(|n| w.ids[n]);
    for id in [a,b,c] {
        let t = w.types.get_mut(&id).unwrap();
        t.prerequisites.clear();
        t.required_houses = -1;
        t.forbidden_houses = -1;
        t.build_limit = 5;
    }
    s.objects.push(building(&w,"NACNST",(11,62)));
    let mut d=Director {scores:IndexMap::from([(a,20.),(b,20.),(c,19.)]),..Default::default()};
    let mut count = 0;
    for i in 0..128 {
        s.current_frame += 1;
        let (tp,false) = inspect(&w,&s,false,|v|{d.choices(v);d.pick(v).unwrap()}) else { panic!() };
        assert!(tp==a || tp==b);
        count += i32::from(tp==a);
        let saved = d.tie_draw.clone();
        d.placed(tp,(31,i),false);
        s.current_frame += 1;
        inspect(&w,&s,false,|v|{d.choices(v);assert_eq!(d.pick(v),Some((tp,false)));});
        assert_eq!(d.tie_draw,saved);
        d.placed(tp,(31,i),true);
        assert_eq!(d.selected,None);
    }
    assert!((32..96).contains(&count),"{count}");
    d.caps.insert((a,false),0);
    s.current_frame+=1;
    inspect(&w,&s,false,|v|{d.choices(v);assert_eq!(d.pick(v),Some((b,false)));});
    d.placed(b,(31,999),true);
    w.types.get_mut(&b).unwrap().build_limit=1;
    s.objects.push(building(&w,"GTGCAN",(31,999)));
    s.current_frame+=1;
    inspect(&w,&s,false,|v|{d.choices(v);assert_eq!(d.pick(v),Some((c,false)));});
}
