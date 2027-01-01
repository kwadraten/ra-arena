use super::*;
use flate2::read::GzDecoder;
use prost::Message;
use serde_json::{json, Value};
use std::io::Read;
fn root() -> Option<std::path::PathBuf> {
    std::env::var_os("NX_EVIDENCE").map(Into::into)
}
fn dec<T: serde::de::DeserializeOwned>(x: &Value) -> T {
    serde_json::from_value(x.clone()).unwrap()
}
fn array(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().unwrap().iter()
}
fn seq(v: &Value) -> Vec<Batch> {
    array(v)
        .map(|b| Batch {
            cost: dec(&b[0]),
            rate: dec(&b[1]),
            delay: dec(&b[2]),
            count: dec(&b[3]),
            pointer: dec(&b[4]),
        })
        .collect()
}
fn lanes(v: &Value) -> Vec<Lane> {
    array(v)
        .map(|a| Lane {
            balance: dec(&a[0]),
            rate: dec(&a[1]),
            wait: dec(&a[2]),
            pending: dec(&a[3]),
            sequence: seq(&a[4]),
        })
        .collect()
}
fn budget(v: &Value) -> Budget {
    Budget {
        passive: dec(&v[0]),
        continued: dec(&v[1]),
        orders: v[2]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, q)| (k.parse().unwrap(), seq(q)))
            .collect(),
        pointers: dec(&v[3]),
    }
}
fn sample(s: &Value) -> Sample {
    Sample {
        house: dec(&s["house"]),
        frame: dec(&s["frame"]),
        session: dec(&s["session"]),
        native: dec(&s["native"]),
        money: dec(&s["money"]),
        spent: dec(&s["spent"]),
        signature: dec(&s["signature"]),
        present: dec(&s["present"]),
        slaves: dec(&s["slaves"]),
        buildings: array(&s["buildings"])
            .map(|b| Building {
                ptr: dec(&b[0]),
                name: dec(&b[1]),
                mission: dec(&b[2]),
                hp: dec(&b[3]),
                strength: dec(&b[4]),
                cost: dec(&b[5]),
                slave_mine: dec(&b[6]),
                yard:b[1].as_str().unwrap().contains("Construction Yard"),
                refinery:b[1].as_str().unwrap().contains("Refinery"),
            })
            .collect(),
        miners: array(&s["miners"])
            .map(|m| Miner {
                ptr: dec(&m[0]),
                uid: dec(&m[1]),
                kind: dec(&m[2]),
                cargo: dec(&m[3]),
                unloading: dec(&m[4]),
                harvesting: dec(&m[5]),
                capacity: dec(&m[6]),
                amount: dec(&m[7]),
            })
            .collect(),
        jobs: array(&s["jobs"])
            .map(|j| Job {
                queue: dec(&j[0]),
                object: dec(&j[1]),
                product: dec(&j[2]),
                progress: dec(&j[3]),
                completed: dec(&j[4]),
                cost: dec(&j[5]),
                balance: dec(&j[6]),
                original: dec(&j[7]),
                total: dec(&j[8]),
                manual: dec(&j[9]),
                suspended: dec(&j[10]),
                rate: dec(&j[11]),
                step: dec(&j[12]),
                time: dec(&j[13]),
            })
            .collect(),
    }
}
fn row(x: &Forecast) -> Value {
    let names = ["building", "", "infantry", "vehicle", "naval", "aircraft"];
    let mut flags = names
        .iter()
        .enumerate()
        .filter(|(q, _)| x.provisional[*q])
        .map(|(_, k)| *k)
        .collect::<Vec<_>>();
    flags.sort();
    let mut detail = "previous selected policy; existing income assets only".to_string();
    if !flags.is_empty() {
        detail += "; last native rate pending refresh: ";
        detail += &flags.join(",");
    }
    if x.parallel {
        detail += "; parallel native slots: existing debt only until next snapshot";
    }
    json!([
        x.money,
        x.after,
        x.low,
        x.first,
        x.gap,
        x.income,
        x.desired,
        x.income_rate,
        x.spend_rate,
        x.confidence,
        x.source,
        x.actual,
        x.observed_income,
        x.observed_spend,
        x.unexplained,
        detail
    ])
}
fn compare(delta: &mut BTreeMap<String, usize>, name: &str, frame: u32, a: &Value, e: &Value) {
    assert_eq!(a.as_array().unwrap().len(), e.as_array().unwrap().len());
    for (i, (got, expected)) in a
        .as_array()
        .unwrap()
        .iter()
        .zip(e.as_array().unwrap())
        .enumerate()
    {
        if got == expected
            || got
                .as_f64()
                .zip(expected.as_f64())
                .is_some_and(|(a, b)| (a - b).abs() <= 1e-7)
        {
            continue;
        }
        let size = delta.len();
        let n = delta.entry(format!("{name}-{i}")).or_default();
        if *n == 0 && size < 15 {
            eprintln!("{name} frame {frame} index {i} got {got} vs {expected}");
        }
        *n += 1;
    }
}
#[test]
fn cash_native_and_policy() {
    let Some(d) = root() else { return };
    let data: Value = serde_json::from_reader(GzDecoder::new(
        std::fs::File::open(d.join("cash-contracts.json.gz")).unwrap(),
    ))
    .unwrap();
    let mut models: HashMap<u32, Model> = HashMap::new();
    let mut errors = BTreeMap::new();
    let mut count = 0;
    // Optional offline round trip through the original assertion bodies.
    // Save only values returned by this implementation, never the oracle.
    let output = std::env::var_os("NX_CASH_RESULTS");
    let mut results = Vec::new();
    for (name, cases) in data[0].as_object().unwrap() {
        for r in cases.as_array().unwrap() {
            let m = models.entry(dec(&r[0])).or_default();
            let sample = sample(&r[2]);
            let b = budget(&r[3]);
            let actual = m.update(&sample, &b, dec(&r[1]));
            if output.is_some() { results.push(json!(["model",name,row(actual)])); }
            compare(&mut errors, name, sample.frame, &row(actual), &r[4]);
            count += 1;
        }
    }
    let mut sums = 0;
    for (name, cases) in data[1].as_object().unwrap() {
        for (i, r) in cases.as_array().unwrap().iter().enumerate() {
            let out = project(
                dec(&r[0]),
                &dec::<Vec<f64>>(&r[1]),
                &lanes(&r[2]),
                dec(&r[3]),
            );
            if output.is_some() && name != "extra" { results.push(json!(["step",name,out])); }
            compare(&mut errors, name, i as u32, &json!(out), &r[4]);
            sums += 1;
        }
    }
    eprintln!("native {count} snapshots, {sums} budgets. differences {errors:?}");
    assert_eq!((count, sums), (121, 1760));
    assert!(errors.is_empty());
    if let Some(path) = output {
        let file = std::fs::File::create_new(path).unwrap();
        serde_json::to_writer(file,&results).unwrap();
    }
}
#[test]
fn cash_real() {
    let Some(dir) = root() else { return };
    let mut count = 0;
    let mut delta = BTreeMap::new();
    let mut old = [0; 3];
    let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    for name in [
        "heck-reactor-after",
        "valley-sense",
        "heck-miner-long",
        "arctic-alliance-after",
        "heck-level-entry",
    ] {
        let room = dir.join("rooms").join(name);
        let load = |n: &str| std::fs::read(room.join(n)).unwrap();
        let w = World::new(
            &game,
            &GameState::decode(&*load("initial.pb")).unwrap(),
            &NavalMapQuery::decode(&*load("map.pb")).unwrap(),
        )
        .unwrap();
        let cash = dir.join("cash");
        let data: Vec<Value> =
            serde_json::from_slice(&std::fs::read(cash.join(format!("{name}.json"))).unwrap())
                .unwrap();
        let mut stream =
            GzDecoder::new(std::fs::File::open(cash.join(format!("{name}.bin.gz"))).unwrap());
        let orders: Vec<Value> = serde_json::from_slice(
            &std::fs::read(cash.join(format!("{name}.orders.json"))).unwrap(),
        )
        .unwrap();
        let mut models: [[Model; 3]; 4] = Default::default();
        assert_eq!(orders.len(), data.len());
        for (r, controlled) in data.into_iter().zip(orders) {
            let mut len = [0; 4];
            stream.read_exact(&mut len).unwrap();
            let mut bytes = vec![0; u32::from_le_bytes(len) as usize];
            stream.read_exact(&mut bytes).unwrap();
            let s = GameState::decode(&*bytes).unwrap();
            assert_eq!(r[0], s.current_frame);
            let h = s.houses.iter().find(|h| h.array_index == 1).unwrap();
            let info = Default::default();
            let snap = Snap::new(&info, &w, &s, &[], [0; 4], 0, vec![]);
            let v = View::build(&snap, h);
            let x = Sample::current(&v);
            for i in 0..3 {
                let mut units = production::Selection::default();
                if i == 1 {
                    for (q, id, num) in [
                        (3, "HTK", 1),
                        (3, "HARV", 2),
                        (3, "HTNK", -1),
                        (3, "LTNK", 3),
                        (2, "E2", 2),
                        (2, "E1", 3),
                        (2, "INIT", -1),
                        (5, "BEAG", 3),
                        (4, "SUB", -1),
                        (4, "DLPH", -1),
                    ] {
                        units.budget[q].push(production::Choice {
                            reg: id.into(),
                            value: 1.,
                            count: (num >= 0).then_some(num),
                        });
                    }
                }
                let offer = if i != 0
                    && x.buildings
                        .iter()
                        .any(|b| b.hp > 0 && b.name.contains("Construction Yard"))
                {
                    ["NAPOWR", "GAPOWR", "YAPOWR", "NAWEAP"]
                        .into_iter()
                        .filter_map(|n| w.by(n))
                        .find(|t| t.cost > 0 && v.prerequisites(t))
                        .map(|t| (t.pointer_self, i == 2))
                } else {
                    None
                };
                let mut plan = Budget::build(&x, &v, offer, &units);
                if i == 0 {
                    plan.passive = 0.;
                }
                let want = budget(&r[2][i][0]);
                for q in 0..6 {
                    let export = |b: &Budget| {
                        json!(b
                            .orders
                            .get(&q)
                            .into_iter()
                            .flatten()
                            .map(|item| (
                                item.cost,
                                item.rate,
                                item.delay,
                                item.count,
                                item.pointer
                            ))
                            .collect::<Vec<_>>())
                    };
                    if export(&plan) != export(&want) {
                        let n = delta.entry(format!("{name}/{i} plan {q}")).or_default();
                        if *n == 0 {
                            eprintln!(
                                "{name} f{} plan {i} q{q}: {} vs {}",
                                x.frame,
                                export(&plan),
                                export(&want)
                            );
                        }
                        *n += 1;
                    }
                }
                assert_eq!(plan.passive, want.passive);
                let present = x.jobs.iter().map(|j| j.queue).collect::<HashSet<_>>();
                let mut keys = plan.continued.clone();
                keys.sort();
                let mut original = want.continued.clone();
                original.sort();
                assert_eq!(keys, original);
                for k in 0..4 {
                    // Replay the original publication sequence and then the
                    // three independently recorded set traversals. All must pass.
                    let expected = if k == 0 {
                        plan.continued = want.continued.clone();
                        &r[2][i][1]
                    } else {
                        let mut order: Vec<usize> = dec(&controlled[i][k - 1][0]);
                        order.extend(keys.iter().copied().filter(|q| present.contains(q)));
                        let mut sorted = order.clone();
                        sorted.sort();
                        assert_eq!(sorted, keys);
                        plan.continued = order;
                        &controlled[i][k - 1][1]
                    };
                    let out = models[k][i].update(&x, &plan, 1260);
                    compare(
                        &mut delta,
                        &format!("{name}/{i}/order{k}"),
                        x.frame,
                        &row(out),
                        expected,
                    );
                }
                if (r[1].as_f64().unwrap() - r[2][i][1][1].as_f64().unwrap()).abs() > 1e-6 {
                    old[i] += 1;
                }
                count += 1;
            }
        }
        assert_eq!(stream.read(&mut [0; 1]).unwrap(), 0);
    }
    eprintln!("cash real {count} x 4 sequences old {old:?}, differences {delta:?}");
    assert_eq!(count, 2178);
    assert!(delta.is_empty());
}

#[test]
fn dev24_policy_memory_and_busy_transitions(){
    use economy::BuildPolicy::*;
    let Some((w,dir))=crate::brain::directions::tests::replay_setup()else{return};
    let raw:Value=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("resume24/dev24/history1.json")).unwrap()).unwrap();
    let id=|n:&Value|n.as_str().map(|s|w.ids[s]);
    let mut histories=0;
    for row in array(&raw["sequences"]){
        let mut m=Model::default();
        for step in array(row){
            let case=&raw["cases"][step[0].as_u64().unwrap()as usize];
            let names=&case[2];
            let pair=[id(&names[0]),id(&names[1])];
            let policy=match case[0].as_str().unwrap(){
                "FixedOrder"=>Fixed(w.ids["NAPOWR"]),
                "ExpandNewBase" if case[4]==true=>ExpandDepot(pair[0],w.ids["NADEPT"]),
                "BuildDepotAndRepairMiner"=>RepairDepot(pair[0],w.ids["NADEPT"]),
                "ScoreBuild"|"ExpandNewBase"=>Score,
                _=>None,
            };
            m.keep(policy,pair,case[1]==1,id(&case[3]));
            let actual=m.building.map(|p|p.0).into_iter().chain(m.alternate)
                .map(|p|w.types[&p].reg_id.as_str()).collect::<Vec<_>>();
            assert_eq!(json!(actual),step[1],"{row}");
            assert_eq!(json!(m.building.is_some_and(|p|p.1)),step[2],"{row}");
            histories+=1;
        }
    }
    assert_eq!(histories,2700);
}

fn plan24_export(b:&Budget)->Value{
    let mut orders=json!({});
    let mut types=json!({});
    for (q,batches) in &b.orders{
        let key=q.to_string();
        orders[&key]=json!(batches.iter().map(|x|(x.cost,x.rate,x.delay,x.count,x.pointer)).collect::<Vec<_>>());
        types[&key]=json!(batches[0].pointer);
    }
    let mut queues=b.continued.clone();
    queues.sort_unstable();
    json!([b.passive,queues,orders,types])
}

#[test]
fn plan24_original_published_batches(){
    let Some(dir)=root() else{return};
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let d=dir.join("rooms/heck-reactor-after");
    let g=GameState::decode(&*std::fs::read(d.join("initial.pb")).unwrap()).unwrap();
    let mut w=World::new(&game,&g,&NavalMapQuery::decode(&*std::fs::read(d.join("map.pb")).unwrap()).unwrap()).unwrap();
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.join("resume24/plan24-raw1-plans.json")).unwrap()).unwrap();
    assert_eq!(cases.len(),2);
    let mut data=vec![];
    for case in cases{
        let x=&case[0];let sample=sample(&x["w"]);
        assert_eq!(x["intent"],"normal");
        assert_eq!(x["action"],"ScoreBuild");
        assert_eq!(x["build"],json!([]));
        w.ids.clear();w.types.clear();
        for (id,t) in x["types"].as_object().unwrap(){
            let key=dec(&t[0]);
            w.types.insert(key,Type{reg_id:id.clone(),pointer_self:key,r#type:dec(&t[1]),naval:dec(&t[2]),
                cost:dec(&t[3]),build_limit:dec(&t[4]),..Default::default()});
            w.ids.insert(id.clone(),key);
        }
        let mut selection=production::Selection::default();
        for (k,items) in x["budget"].as_object().unwrap(){
            selection.budget[k.parse::<usize>().unwrap()]=array(items).map(|i|
                production::Choice{reg:dec(&i[0]),value:dec(&i[1]),count:dec(&i[2])}).collect();
        }
        let info=Default::default();
        let mut s=GameState::default();
        s.houses.push(House{self_:sample.house,array_index:1,..Default::default()});
        let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let b=Budget::build(&sample,&v,None,&selection);
        let plan=plan24_export(&b);
        let mut expected=case[1].clone();
        expected[1].as_array_mut().unwrap().sort_by_key(|x|x.as_u64().unwrap());
        assert_eq!(plan[1],expected[1]);assert_eq!(plan[3],expected[3]);
        for (q,batches) in b.orders.iter(){
            let key=q.to_string();
            assert_eq!(plan[2][&key].as_array().unwrap().len(),expected[2][&key].as_array().unwrap().len());
            for (i,z) in batches.iter().enumerate(){
                let e=&expected[2][&key][i];
                assert!((z.cost-e[0].as_f64().unwrap()).abs()<1e-9);
                assert!((z.rate-e[1].as_f64().unwrap()).abs()<1e-9);
                assert_eq!(z.delay,e[2].as_f64().unwrap());
                assert_eq!(json!(z.count),e[3]);assert_eq!(json!(z.pointer),e[4]);
            }
        }
        let mut m=Model::default();
        let fc=m.update(&sample,&b,1260);
        if sample.money==3000. {
            assert!((fc.desired-3800.).abs()<1e-7 && fc.actual==3000. && fc.after==0.);
        }
        data.push(json!([x,plan,row(fc)]));
    }
    if let Some(path)=std::env::var_os("NX_PLAN_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&data).unwrap();
    }
}

#[test]
fn bill24_real_rosters_and_access(){
    let Some(dir)=root()else{return};
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let trial=dir.join("resume24/bill24types2");
    let rows:Vec<(String,String,i32,String,usize,Vec<u32>)>=serde_json::from_slice(&std::fs::read(trial.join("allow.json")).unwrap()).unwrap();
    let mut total=0;let mut diffs=Vec::new();
    for name in ["bill24a-oil71","valley-cash-bill24a"]{
        let d=dir.join("rooms").join(name);
        let g=GameState::decode(&*std::fs::read(d.join("initial.pb")).unwrap()).unwrap();
        let w=World::new(&game,&g,&NavalMapQuery::decode(&*std::fs::read(d.join("map.pb")).unwrap()).unwrap()).unwrap();
        for (_,path,h,mode,n,expected)in rows.iter().filter(|x|x.0==name){
            let mut s=GameState::decode(&*std::fs::read(trial.join(path)).unwrap()).unwrap();
            for p in &mut s.houses{p.current_player=if mode=="local"{p.array_index==*h}else{p.array_index==0};}
            let info=Default::default();
            let mut mask=[0;4];if mode!="normal"{mask[3]=1<<*h;}
            let snap=Snap::new(&info,&w,&s,&[],mask,0,vec![]);
            let mut v=View::build(&snap,s.houses.iter().find(|x|x.array_index==*h).unwrap());
            v.populate(&[]);
            let all=w.types.values().filter(|t|matches!(t.r#type,3|7|16|40)).collect::<Vec<_>>();
            assert_eq!(all.len(),*n);
            total+=*n;
            // bill24_types injects commander.all_tech directly, even for a
            // local player. Keep those exact expectations and also exercise
            // the real commander's player gate on the same candidate types.
            let active_expected=if mode=="local"{
                &rows.iter().find(|r|r.0==name&&r.1==*path&&r.2==*h&&r.3=="normal").unwrap().5
            }else{expected};
            assert_eq!(production::all_tech(&v),mode=="access");
            for t in all{
                assert_eq!(Budget::can_plan(&v,t),active_expected.binary_search(&t.pointer_self).is_ok(),
                    "live forecast {path} {h} {mode} {}",t.reg_id);
                if Budget::can_plan_with_access(&v,t,mode!="normal")!=expected.binary_search(&t.pointer_self).is_ok(){
                    diffs.push((path,h,mode,t.reg_id.clone(),t.tech_level,t.build_limit,t.prerequisites.clone()));
                }
            }
        }
    }
    eprintln!("cash eligibility {total} differences {} first {:?}",diffs.len(),&diffs[..diffs.len().min(10)]);
    assert_eq!(total,116076);
    assert!(diffs.is_empty());
}

#[test]
fn bill24_estimated_and_native_costs(){
    let Some(dir)=root()else{return};
    let samples:Vec<(i32,String,Vec<(usize,u32,i32,i32,i32,i32)>,Value)>=serde_json::from_slice(
        &std::fs::read(dir.join("resume24/bill24-prices1.json")).unwrap()).unwrap();
    let mut diff=Vec::new();
    for (price,multiplier,jobs,expected) in &samples{
        let x=Sample{signature:[multiplier.parse().unwrap(),1.,0.,0.],
            jobs:jobs.iter().map(|&(queue,product,total,original,rate,step)|Job{
                queue,product,total:total.into(),original:original.into(),rate,step,..Default::default()
            }).collect(),..Default::default()};
        let t=Type{pointer_self:301,cost:*price,..Default::default()};
        let b=x.batch(3,&t,Some(2));
        if b.cost!=dec::<f64>(&expected[0])||(b.rate-dec::<f64>(&expected[1])).abs()>1e-12||
            b.delay!=dec::<f64>(&expected[2])||b.count!=dec(&expected[3])||b.pointer!=dec::<u32>(&expected[4]){
            diff.push((price,multiplier,jobs,expected,b));
        }
    }
    eprintln!("price and speed {} differences {} examples {:?}",samples.len(),diff.len(),&diff[..diff.len().min(2)]);
    assert_eq!(samples.len(),550);
    assert!(diff.is_empty());
}

// The original tests construct a caller without a UnitProduction object.
// Translate only that retired interface to Selection here. The live path
// always supplies real selections and never makes a second policy choice.
#[test]
fn bill24_missing_policy_contract(){
    let Some(dir)=root()else{return};
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let d=dir.join("rooms/heck-reactor-after");
    let g=GameState::decode(&*std::fs::read(d.join("initial.pb")).unwrap()).unwrap();
    let mut w=World::new(&game,&g,&NavalMapQuery::decode(&*std::fs::read(d.join("map.pb")).unwrap()).unwrap()).unwrap();
    let rows:Vec<Value>=serde_json::from_slice(&std::fs::read(dir.join("resume24/bill24-legacy1-rows.json")).unwrap()).unwrap();
    let mut result=vec![];
    for r in &rows{
        let x=&r[1];
        if r[0]=="project"{
            result.push(json!(["project",x,project(dec(&x[0]),&dec::<Vec<f64>>(&x[1]),&lanes(&x[2]),dec(&x[3]))]));
            continue
        }
        assert_eq!(r[0],"plan");
        let (c,e,action,intent,build)=(&x[0],&x[1],&x[2],&x[3],&x[4]);
        let wm=&c["wm"];let me=&wm["me"];
        assert!(c["prod"].get("units").is_none());
        let mut state=GameState{current_frame:dec(&wm["frame"]),economy_session_id:47,..Default::default()};
        let h=House{array_index:1,self_:dec(&me["ptr"]),money:dec(&e["money"]),cost_multiplier:dec(&me["cost_multiplier"]),..Default::default()};
        state.houses.push(h.clone());
        w.ids.clear();w.types.clear();w.groups=Default::default();
        for (name,t)in c["T"].as_object().unwrap(){
            let ptr=dec(&t["pointer_self"]);
            w.ids.insert(name.clone(),ptr);
            w.types.insert(ptr,Type{reg_id:name.clone(),pointer_self:ptr,cost:dec(&t["cost"]),
                prerequisites:dec(&t["prerequisites"]),r#type:if matches!(name.as_str(),"rhino"|"miner"|"mcv"){40}else{7},..Default::default()});
        }
        let sc=&c["state"]["sc"];
        if !sc.is_null(){w.groups.power=dec(&sc["prerequisite_map"]["-1"]);}
        for (i,b) in array(&wm["my_buildings"]).enumerate(){
            let ptr=b["raw"]["pointer_technotypeclass"].as_u64().unwrap_or(500+i as u64)as u32;
            let idx=sc["ttc_map"][ptr.to_string()]["array_index"].as_i64().unwrap_or(-50)as i32;
            w.types.insert(ptr,Type{pointer_self:ptr,reg_id:format!("building{i}"),r#type:7,name:dec(&b["type_name"]),array_index:idx,..Default::default()});
            state.objects.push(Object{pointer_self:800+i as u32,pointer_house:h.self_,pointer_technotypeclass:ptr,object_type:6,on_map:true,health:100,..Default::default()});
        }
        let id=|k:&str|w.ids.get(k).copied();
        let mut sample=Sample{signature:[h.cost_multiplier,1.,0.,0.],..Default::default()};
        for a in array(&wm["factories"]).filter(|t|t["owner_ptr"]==me["ptr"]){
            sample.jobs.push(Job{queue:match a["category"].as_str().unwrap(){"vehicle"=>3,"building"=>0,_=>unreachable!()},
                object:dec(&a["object_ptr"]),product:dec(&a["type_ptr"]),total:a["total_cost"].as_f64().unwrap_or_default(),
                original:dec(&a["original_balance"]),rate:dec(&a["production_rate"]),step:dec(&a["production_step"]),..Default::default()});
        }
        let info=Default::default();let snap=Snap::new(&info,&w,&state,&[],[0;4],0,vec![]);
        let mut v=View::build(&snap,&h);
        v.facts.own.insert("CAOILD",dec(&e["n_oil"]));
        let mut orders=production::Selection::default();
        let count=|k:&str|sample.jobs.iter().filter(|a|a.object!=0&&Some(a.product)==id(k)).count()as i32;
        let mut unit=|name:&str,n:Option<i32>|orders.budget[3].push(production::Choice{reg:name.into(),count:n.map(i64::from),value:1.});
        let stage=&c["expansion"]["state"];
        if dec::<i32>(&e["n_war_factories"])>0{
            let need=dec::<i32>(&e["miner_target"]);
            let have=dec::<i32>(&e["n_miners"])+count("miner");
            let missing=(need-have).max(0);
            let yard=array(&wm["my_buildings"]).any(|b|b["type_name"].as_str().unwrap().contains("Construction Yard"));
            let vehicle=array(&wm["my_units"]).any(|a|a["type_name"].as_str().unwrap().contains("Construction Vehicle")&&a["deployed"]==false);
            match intent.as_str().unwrap(){
                "only_miners" if missing>0=>unit("miner",Some(missing)),
                "force_mcv" if !yard&&!vehicle&&stage=="IDLE"&&count("mcv")==0=>unit("mcv",Some(1)),
                "normal"=>{
                    let target=(0.7*need.max(1)as f64).ceil()as i32;
                    if missing>0&&have<target&&dec::<i32>(&e["best_field_lifetime_frames"])>=1800&&
                        w.by("miner").is_some_and(|t|Budget::can_plan(&v,t)){
                        unit("miner",Some(missing.min(target-have)));
                    }else{unit("rhino",None)}
                }
                _=>()
            }
        }
        let mut model=Model::default();
        model.session=Some((state.economy_session_id,h.self_));
        model.policy_owner=Some((h.self_,h.type_array_index));
        let mut keys=array(build).filter_map(|t|id(t.as_str().or_else(||t[0].as_str())?));
        let selected=[keys.next(),keys.next()];
        assert!(keys.next().is_none());
        let strategy=match action.as_str().unwrap(){
            "ScoreBuild"=>economy::BuildPolicy::Score,
            "ExpandNewBase"=>economy::BuildPolicy::ExpandDepot(selected[0],selected[1].or(selected[0]).unwrap()),
            _=>unreachable!()
        };
        model.keep(strategy,selected,false,None);
        model.predict(&mut v,&orders,stage=="PACKING");
        let b=Budget::build(&sample,&v,model.used,&orders);
        let plan=plan24_export(&b);
        assert_eq!(plan[3],r[2][3]);
        result.push(json!(["plan",x,plan]));
    }
    assert_eq!(result.len(),33);
    if let Some(path)=std::env::var_os("NX_BILL_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&result).unwrap();
    }
}

#[test]
fn execution24_published_explicit_infantry_and_ship(){
    let Some(dir)=root() else{return};
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let d=dir.join("rooms/heck-reactor-after");
    let g=GameState::decode(&*std::fs::read(d.join("initial.pb")).unwrap()).unwrap();
    let mut w=World::new(&game,&g,&NavalMapQuery::decode(&*std::fs::read(d.join("map.pb")).unwrap()).unwrap()).unwrap();
    let mut units=production::Selection::default();
    w.ids.clear();w.types.clear();
    for (k,n,q,kind,score) in [(4,"E2",2,16,20.),(6,"SUB",4,40,25.)]{
        w.ids.insert(n.to_string(),k);
        w.types.insert(k,Type{reg_id:n.into(),pointer_self:k,r#type:kind,naval:q==4,cost:100,tech_level:1,..Default::default()});
        let item=production::Choice::one(n,score);
        units.orders[q]=Some(item.clone());
        units.budget[q].push(item);
    }
    let h=House{array_index:1,self_:1,faction:"Arabs".into(),money:10000,cost_multiplier:1.,..Default::default()};
    let s=GameState{current_frame:100,houses:vec![h.clone()],..Default::default()};
    let meta=Default::default();let snap=Snap::new(&meta,&w,&s,&[],[0;4],0,vec![]);
    let mut v=View::build(&snap,&h);
    let mut model=Model::default();
    model.predict(&mut v,&units,false);
    let actual=Budget::build(&Sample::current(&v),&v,model.used,&units);
    let plan=plan24_export(&actual);
    assert_eq!(plan[1],json!([2,4]));
    assert_eq!(plan[3],json!({"2":4,"4":6}));
    for k in ["2","4"]{
        assert_eq!(plan[2][k].as_array().unwrap().len(),1);
        assert_eq!(plan[2][k][0][3],1);
    }
    if let Some(path)=std::env::var_os("NX_EXECUTION_RESULTS"){
        let path=std::path::PathBuf::from(path).with_extension("budget.json");
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&plan).unwrap();
    }
}

#[test]
fn budget_preserves_fractional_receipts_over_all_bins() {
    let mut model = Model::default();
    let sample = Sample { session: 1, house: 2, frame: 100, native: true, money: 1000., ..Default::default() };
    let budget = Budget { passive: 1000. / 1800., ..Default::default() };
    let forecast = model.update(&sample, &budget, 1260);
    assert_eq!(forecast.income.to_bits(), 700f64.to_bits());
    assert_eq!(forecast.income_rate.to_bits(), (700f64 / 1260.).to_bits());
}

#[test]
fn initial_confidence_uses_positive_zero() {
    let budget = Budget::default();
    for native in [false, true] {
        let mut model = Model::default();
        for (session, frame) in [(61, 100), (61, 100), (61, 99), (62, 101)] {
            let x = Sample { session, house: 2, frame, native, money: 3000., ..Default::default() };
            let result = model.update(&x, &budget, 1260);
            assert_eq!(result.confidence.to_bits(), 0);
        }
    }
}

#[test]
fn mode_income_survives_limbo_and_releases_a_missing_miner() {
    let mut rate = ModeIncome::default();
    let p = 1234;
    let name = "Chrono Miner";
    assert_eq!(rate.cargo(0, p, name, 1000.), 0.);
    rate.publish(0, 0, 0., |_| false);
    rate.publish(30, 30, 0., |_| false);
    assert!(rate.miners.contains_key(&p));
    let amount = rate.cargo(60, p, name, 0.);
    rate.publish(60, 30, amount, |_| false);
    assert_eq!(amount, 1000.);
    assert!(rate.value() > 0.);
    assert!(!rate.miners[&p].armed);
    assert_eq!(rate.cargo(90, p, name, 0.), 0.);
    let mut stale = ModeIncome::default();
    stale.cargo(0, p, name, 1000.);
    stale.publish(180, 180, 0., |_| false);
    assert!(stale.miners.contains_key(&p));
    stale.publish(181, 1, 0., |_| false);
    assert!(!stale.miners.contains_key(&p));
}

#[test]
fn mode_income_counts_each_drop_once_and_resets_on_transfer() {
    let mut rate = ModeIncome::default();
    let name = "War Miner";
    for (i, (value, want)) in [(399.,0.), (0.,0.), (400.,0.), (101.,0.), (100.,400.),
        (1.,0.), (0.,0.), (2000.,0.), (500.,2000.), (100.,0.)].into_iter().enumerate() {
        assert_eq!(rate.cargo(i as u32, 1, name, value), want);
    }
    rate.cargo(30, 1, name, 700.);
    rate.publish(60, 30, 0., |p| p == 1);
    assert_eq!(rate.cargo(90, 1, name, 0.), 0.);
    rate.cargo(120, 1, name, 800.);
    assert_eq!(rate.cargo(150, 1, "Chrono Miner", 0.), 0.);
    rate.oil = 2;
    assert_eq!(rate.value(), 0.40);
}


#[test]
fn mode_miners_are_domestic_but_unload_income_includes_captures() {
    let Some((w,_))=directions::tests::replay_setup() else {return};
    let intel=Default::default();
    for (nation,n) in [("Arabs",1),("Alliance",1),("YuriCountry",2)] {
        let mut model=Model::default();
        for (frame,visible) in [(0,true),(4,false),(8,true),(30,true)] {
            let mut s=GameState{current_frame:frame,economy_session_id:1,..Default::default()};
            s.houses.push(House{self_:10,array_index:1,faction:nation.into(),..Default::default()});
            if visible {
                for (i,k) in ["CMIN","HARV","SMIN","YAREFN"].into_iter().enumerate(){
                    s.objects.push(Object{pointer_self:100+i as u32,unique_id:500+i as u32,pointer_house:10,
                        pointer_technotypeclass:w.ids[k],object_type:if i==3{6}else{1},
                        health:100,on_map:true,coordinates:Some(ground::xy((10+4*i as i32,10))),
                        stored_tiberium:if frame==0 {900}else{0},..Default::default()});
                }
            }
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let mut v=View::build(&snap,&s.houses[0]);
            model.predict(&mut v,&production::Selection::default(),false);
            assert_eq!(model.mode_miners(&v),if visible {n}else{0},"{nation} frame {frame}");
            assert_eq!(v.facts.var("Income"),if frame==30 {90.}else{0.});
        }
    }
}


#[test]
fn difficulty_zero_discount_is_free_only_with_telemetry(){
    let t=Type{cost:2000,pointer_self:3,..Default::default()};
    let mut x=Sample::default();
    assert_eq!(x.batch(0,&t,None).cost,2000.);
    x.native=true;
    assert_eq!(x.batch(0,&t,None).cost,0.);
    x.signature[0]=0.5;
    assert_eq!(x.batch(0,&t,None).cost,1000.);
}
