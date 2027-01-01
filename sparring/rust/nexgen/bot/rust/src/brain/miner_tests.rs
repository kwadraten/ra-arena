use super::*;
use prost::Message;
use serde_json::{json, Value};
fn dec<T: serde::de::DeserializeOwned>(r: &Value) -> T {
    serde_json::from_value(r.clone()).unwrap()
}
fn root() -> Option<std::path::PathBuf> {
    std::env::var_os("NX_EVIDENCE").map(Into::into)
}
fn read(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(root().unwrap().join(name)).unwrap()).unwrap()
}
#[test]
fn refund_after_rescue_cancellation_uses_the_selected_miner() {
    use std::io::Read;
    let Some(base) = root() else { return };
    let dir = base.join("rooms/cross24-valley-force-ak1-a");
    let bytes = |name: &str| std::fs::read(dir.join(name)).unwrap();
    let types = GameState::decode(&*bytes("initial.pb")).unwrap();
    let map = NavalMapQuery::decode(&*bytes("map.pb")).unwrap();
    let mut w = World::new(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),
        &types,
        &map,
    )
    .unwrap();
    w.init_terrain(&MapData::decode(&*bytes("terrain.pb")).unwrap());
    let mut fp = std::io::BufReader::new(std::fs::File::open(dir.join("decisions.bin")).unwrap());
    let pairs = [
        (16184, 16210),
        (16387, 16418),
        (16554, 16577),
        (16723, 16758),
        (16911, 16945),
        (17064, 17087),
        (17179, 17197),
        (17318, 17353),
        (17475, 17503),
    ];
    let mut states = std::collections::BTreeMap::new();
    let mut miner = None;
    let me = types
        .houses
        .iter()
        .find(|h| h.array_index == 2)
        .unwrap()
        .self_;
    loop {
        let mut h = [0u8; 4];
        fp.read_exact(&mut h).unwrap();
        let mut data = vec![0; u32::from_le_bytes(h) as usize];
        fp.read_exact(&mut data).unwrap();
        let s = GameState::decode(&*data).unwrap();
        let f = s.current_frame;
        if f < 16113 && miner.is_none() {
            miner = s
                .objects
                .iter()
                .find(|o| {
                    o.pointer_house == me
                        && w.name(o) == "CMIN"
                        && o.health > 0
                        && o.on_map
                        && !o.in_limbo
                })
                .cloned();
        }
        if pairs.iter().any(|&(a, b)| f == a || f == b) {
            states.insert(f, s);
        }
        if f >= 17503 {
            break;
        }
    }

    for (before, after) in pairs {
        for variant in 0..6 {
            let mut brain = Brain::new(2, me);
            brain.opened = true;
            brain.settled = true;
            let run = |b: &mut Brain, w: &mut World, s: &GameState| {
                w.refresh_fields(s);
                let intel = crate::special::Intel::default();
                let snap = Snap::new(&intel, w, s, &[], [0; 4], 0, vec![]);
                let h = s.houses.iter().find(|h| h.self_ == me).unwrap();
                let mut v = View::build(&snap, h);
                let mut plan = Plan::default();
                b.economy(&mut v, &mut plan);
                let ops = plan
                    .orders
                    .iter()
                    .filter(|o| o.op == 1 && o.kind == 40)
                    .map(|o| w.types[&o.target].reg_id.clone())
                    .collect::<Vec<_>>();
                let chosen = b.production.orders[3].as_ref().map(|o| o.reg.clone());
                json!([
                    s.current_frame,
                    b.rescue.waiting,
                    ops,
                    chosen,
                    h.available_money,
                    plan.unit_setting_error
                ])
            };
            let first = run(&mut brain, &mut w, &states[&before]);
            let mut state = states[&after].clone();
            match variant {
                0 => (),
                1 => brain.rescue.waiting = false,
                2 => brain.accepted_queue[3] = Some(after),
                3 => {
                    brain
                        .unavailable
                        .insert(w.by("CMIN").unwrap().pointer_self, after + 30);
                }
                4 => {
                    state.objects.push(miner.clone().unwrap());
                }
                _ => brain.production.orders[3] = None,
            }
            let second = run(&mut brain, &mut w, &state);

            assert_eq!(first, json!([before, true, [], "CMIN", first[4], false]));
            assert_eq!(second[1], false);
            assert_eq!(second[5], false);
            assert!(second[4].as_i64().unwrap() > first[4].as_i64().unwrap());
            if variant == 0 {
                assert_eq!(second[2], json!(["CMIN"]));
                assert_eq!(second[3], "CMIN");
            } else {
                assert!(matches!(second[3].as_str(), Some("FV" | "MTNK")));
                let expected = if variant == 2 {
                    json!([])
                } else {
                    json!([second[3]])
                };
                assert_eq!(second[2], expected, "case {before} variant {variant}");
            }
        }
    }
}

#[test]
fn miner_target_replay() {
    let Some(root) = root() else { return };
    let cases = read("miners-real.json");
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
            let f = r[0].as_u64().unwrap();
            let ore = r[1].as_str().unwrap();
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
            let snap = Snap::new(&intel, &w, &s, &[], [0; 4], 0, vec![]);
            let mut v = View::build(&snap, h);
            if b.origin != v.home || b.route.is_empty() {
                b.origin = v.home;
                b.route = w.nav.route(v.home, &[]);
            }
            v.populate(&b.route);
            b.mining.observe(&v);
            b.mining.update(&mut v);
            let reg = v.roles()[6];
            let capacity = b.mining.limits.get(reg).copied().flatten();
            let pressure = v.facts.vars.get("SurvivalPressure").copied();
            let target = b.mining.target;
            let expected = &r[4];
            let pairs = [
                ("eaten", json!(v.eaten()), expected[0].clone()),
                ("target", json!(target), expected[4].clone()),
                ("pressure", json!(pressure), expected[3].clone()),
                ("cap", json!(capacity), expected[5][reg].clone()),
                (
                    "distance",
                    json!(v.facts.vars.get("InitialEnemyLandDistance")),
                    r[3].clone(),
                ),
                (
                    "own",
                    json!(v.facts.var("OwnAndAlliedLandArmyValue")),
                    expected[1].clone(),
                ),
                (
                    "enemy",
                    json!(v.facts.var("EnemyLandArmyValue")),
                    expected[2].clone(),
                ),
            ];
            for (k, a, z) in pairs {
                if a != z
                    && !a
                        .as_f64()
                        .zip(z.as_f64())
                        .is_some_and(|(x, y)| (x - y).abs() < 1e-8)
                {
                    let key = format!("{name}/{k}");
                    let n = errors.entry(key).or_insert(0);
                    if *n < 1 {
                        eprintln!("{name} f={f} {k} saw {a} need {z}");
                    }
                    *n += 1;
                }
            }
            count += 1;
        }
    }
    eprintln!("miner replay {count} frames {errors:?}");
    assert_eq!(count, 99);
    assert!(errors.is_empty());
}

#[test]
fn miner_target_variations() {
    if root().is_none() {
        return;
    }
    let rows = read("miners-variants.json");
    let mut checked = 0;
    let mut errors = BTreeMap::new();
    for row in rows.as_array().unwrap() {
        let nation = row[1].as_str().unwrap();
        let mut data = Data::new();
        let mut rules = vec![];
        for (lo, hi, n) in dec::<Vec<(f64, Option<f64>, f64)>>(&row[3]) {
            rules.push(vec![
                "DistancePressure".into(),
                String::new(),
                lo.to_string(),
                hi.map(|v| v.to_string()).unwrap_or_default(),
                n.to_string(),
            ]);
        }
        for (k, v) in dec::<Vec<(String, String)>>(&row[4]) {
            rules.push(vec![k, v]);
        }
        data.insert("Rules".into(), rules);
        data.insert("Miners".into(), vec![dec(&row[2])]);
        let policy = mining::Policy::read(&data).unwrap();
        let mut obs = mining::Observations::default();
        for r in row[5].as_array().unwrap() {
            let mut f = Facts::default();
            for (i, key) in [
                "InitialEnemyLandDistance",
                "EatenFieldsValue",
                "OwnAndAlliedLandArmyValue",
                "EnemyLandArmyValue",
            ]
            .into_iter()
            .enumerate()
            {
                if r[i] == "inf" {
                    f.vars.insert(key, f64::INFINITY);
                } else if let Some(x) = r[i].as_f64() {
                    f.vars.insert(key, x);
                }
            }
            let pressure = policy.evaluate(nation, &f, &mut obs);
            let same = pressure == r[4].as_f64()
                || pressure
                    .zip(r[4].as_f64())
                    .is_some_and(|(a, b)| (a - b).abs() < 1e-9);
            if !same
                || json!(obs.target) != r[5]
                || json!(obs.limits) != r[6]
                || json!(obs.target.unwrap_or(17)) != r[7]
            {
                let n = errors.entry(row[0].to_string()).or_insert(0);
                if *n < 2 {
                    eprintln!(
                        "{} {nation} {r} got {pressure:?} {:?} {:?}",
                        row[0], obs.target, obs.limits
                    );
                }
                *n += 1;
            }
            checked += 1;
        }
    }
    eprintln!("target formulas {checked} cases {errors:?}");
    assert_eq!(checked, 3996);
    assert!(errors.is_empty());
}

#[test]
fn mutant24_score_priority_and_supplement(){
    use crate::brain::directions::{tests::replay_setup,fixtures::{map,state}};
    let Some((mut w,dir))=replay_setup()else{return};
    let cases=read("resume24/mutant24-score.json");
    assert!(dir.exists());
    map(&mut w,false);
    let mut diff=0;
    let mut count=0;
    for r in cases.as_array().unwrap(){
        let (need,station,factory,prev,busy,slot,surplus):(bool,bool,bool,bool,bool,bool,i32)=dec(&json!(r.as_array().unwrap()[..7].to_vec()));
        let mut units=vec![];
        for (i,name) in ["YAPOWR","YACNST","YABRCK","YAREFN","YAWEAP","YAGRND"].into_iter().enumerate(){
            if name=="YAWEAP"&&!factory || name=="YAGRND"&&!station{continue}
            units.push(json!([101+i,201+i,1,name,1,2688+i*1024,2688,900,1000,5,0,false,false]));
        }
        let mut s=state(&mut w,&json!({"frame":1800,"houses":[[1,1,false,2],[2,2,false,4]],"units":units}));
        s.tech_level=10;
        let h=&mut s.houses[0];
        h.type_array_index=9;h.faction="YuriCountry".into();
        h.power_output=250;h.power_drain=250-surplus;h.available_money=25000;
        w.cfg.dev.clear();
        if prev{w.cfg.dev.insert("YuriCountry".into(),vec![vec!["".into(),"NAPSIS".into(),"0".into()]]);}
        let mut info=crate::special::Intel::default();info.frame=s.current_frame;
        if slot{info.reactors.push((101,201,1,0,5));}
        let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
        let mut v=View::build(&snap,&s.houses[0]);
        let mut b=Brain::new(1,1);b.opened=true;b.set_mutant_demand_for_test(need);
        b.route=w.nav.route(v.home,&[]);
        v.populate(&b.route);
        if prev{b.power.wait=Some(w.ids["NAPSIS"]);}
        let mut p=Plan::default();
        if busy{
            b.accepted_queue[0]=Some(v.f);
            b.economy(&mut v,&mut p);
        }else{b.building_policy=BuildPolicy::Score;b.check_development_wait(&v);b.construction(&v,&mut p);}
        let issued=p.orders.iter().find(|o|o.op==1&&o.kind==7&&!defense(&w.types[&o.target]))
            .map(|o|w.types[&o.target].reg_id.as_str());
        let wait=b.power.wait.map(|t|w.types[&t].reg_id.as_str());
        let got=json!([issued,b.power.requested,wait]);
        let want=json!([r[7],r[8],r[9]]);
        if got!=want{if diff<5{eprintln!("score {r} got {got}");}diff+=1;}
        count+=1;
    }
    eprintln!("mutant24-score {count} mismatches {diff}");
    assert_eq!((count,diff),(512,0));
}

#[test]
fn miner_wide_bounds_apply_before_field_cap() {
    let mut table = Data::new();
    table.insert("Rules".into(), vec![
        ["DistancePressure", "", "0", "", "0"].map(String::from).to_vec(),
        ["SurvivalPressure", "DistancePressure"].map(String::from).to_vec(),
    ]);
    for (lo, hi, cap, want) in [
        ("2147483648", "1e21", "10", Some(10_i64)),
        ("4294967296", "", "4294967297", Some(4294967296)),
        ("1e21", "2e21", "3", Some(3)),
        ("", "4294967296", "4294967297", Some(3)),
        ("1e21", "9e20", "10", None),
        ("1.25", "", "10", None),
        ("", "inf", "10", None),
        ("-1", "", "10", None),
    ] {
        table.insert("Miners".into(), vec![[
            "Arabs", "HARV", "3", cap, "", "BaseCount", lo, hi
        ].map(String::from).to_vec()]);
        let policy = mining::Policy::read(&table);
        let Some(target) = want else {
            assert!(policy.is_err(), "{lo} {hi}");
            continue;
        };
        let mut obs = mining::Observations::default();
        let mut f = Facts::default();
        f.vars.insert("InitialEnemyLandDistance", 120.);
        assert_eq!(policy.unwrap().evaluate("Arabs", &f, &mut obs), Some(0.));
        assert_eq!(obs.target, Some(target));
        assert_eq!(obs.limits["HARV"], Some(cap.parse().unwrap()));
    }
}
