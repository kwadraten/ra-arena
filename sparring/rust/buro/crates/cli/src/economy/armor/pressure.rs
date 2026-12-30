use super::*;
use crate::{
    geography::Geography, memory::Memory, options::Options, rules::tests::compile,
    strategic::Intel, tracking::Registry,
};
use serde_json::{Value, json};

fn scene(code: &str, men: usize, tank: i32, field: i32, cash: i32, armor: &str) -> (Book, Value) {
    let book = compile(&format!(
        "[General]\nBuildSpeed=.7\n[VehicleTypes]\n1=HTNK\n[HTNK]\nCost=900\nStrength=400\nArmor=heavy\nSpeed=6\nPrimary=Gun\n\
         [Gun]\nRange=6\nROF=60\nDamage=90\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n\
         [InfantryTypes]\n1={code}\n2=DESO\n[{code}]\nCost=500\nStrength=125\nSpeed=4\nPrimary=Gun\n{armor}\n\
         [DESO]\nCost=600\nStrength=150\nArmor=plate\nDeployer=yes\nDeployFire=yes\nPrimary=Gun\nSecondary=Field\n\
         [Field]\nDamage=1\nROF=60\nRange=1\nRadLevel=500\nWarhead=Rad\n\
         [Rad]\nCellSpread=10\nRadiation=yes\nVerses=100%,100%,100%,50%,10%,10%,0%,0%,0%,100%,100%\n\
         [BuildingTypes]\n1=NAHAND\n2=NAWEAP\n[NAHAND]\nFactory=InfantryType\nStrength=500\n[NAWEAP]\nFactory=UnitType\nStrength=1000"
    ));
    let units = (0..men).map(|i| json!({"id":format!("s{i}"),"type":code,"x":20+i,"y":23,"category":"infantry","health":100})).collect::<Vec<_>>();
    let mut enemies = (0..6).map(|i| json!({"id":format!("v{i}"),"owner":"red","type":"HTNK","category":"vehicle","x":20+tank+i,"y":20,"health":100})).collect::<Vec<_>>();
    enemies.push(json!({"id":"d","owner":"red","type":"DESO","category":"infantry","x":20,"y":20+field,"health":100}));
    let v = json!({"tick":1080,"frame":17280,"rally":[20,20],"units":units,"terrain":[],"neutralBuildings":[],
        "buildings":[{"id":"b","type":"NAHAND","category":"building","x":20,"y":20,"health":100},
                     {"id":"w","type":"NAWEAP","category":"building","x":14,"y":20,"health":100}],
        "enemies":enemies,"production":[{"type":"HTNK","category":"vehicle","progress":9,"state":"building"}],
        "actions":[{"id":"man","kind":"produce","type":code,"category":"infantry"}],
        "economy":{"credits":cash,"powerOutput":100,"powerDrain":50}});
    (book, v)
}

fn at(
    book: &Book,
    v: &Value,
    options: &[&str],
    memory: &mut Memory,
    test: impl FnOnce(&Turn, &Production),
) {
    let w = World::read(v).unwrap();
    let map = Geography::default();
    let ids = Registry::default().advance(&w, book);
    let mut policy = Options::parse(options.iter().map(|&x| x.into()))
        .unwrap()
        .policy;
    policy.record_economy = true;
    let mut intel = Intel::read(&w, book, policy);
    memory.observe(&w, &map, book, &mut intel, policy);
    let t = Turn {
        w: &w,
        book,
        map: &map,
        ids: &ids,
        intel: &intel,
        policy,
    };
    let mut p = Production::default();
    p.observe(&t);
    test(&t, &p)
}

#[test]
fn exposed_recruits_must_use_the_ordinary_budget_even_during_an_alarm() {
    for (cash, tank, men, priority, submit) in [
        (75, 8, 7, 206, false),
        (75, 9, 1, 206, false),
        (75, 8, 1, 241, true),
        (75, 8, 2, 206, false),
        (3000, 8, 2, 206, true),
    ] {
        let (book, v) = scene("SHK", men, tank, 18, cash, "Armor=plate");
        at(&book, &v, &[], &mut Memory::default(), |t, p| {
            let case = (cash, tank, men);
            let alarm = priority == 241;
            let a = Activity::default();
            let report = &a.assessment;
            assert!(report.armor.get().is_none());
            assert_eq!(
                request(t, report, p),
                Some((priority, "SHK".to_owned())),
                "{case:?}"
            );
            assert_eq!(
                [
                    urgent(t, report, "SHK"),
                    pending(t, report, "SHK"),
                    missing(t, report),
                    short(t, report)
                ],
                [alarm; 4],
                "{case:?}"
            );
            assert!(report.armor.get().is_some());
            let mut m = Investment::default();
            m.imminent = true;
            m.active = 3;
            let weight = focus::weight(t, &m, report, "SHK", "infantry", true);
            assert_eq!(weight, if alarm { 8 } else { 2 }, "{case:?}");
            let mut out = vec![];
            let mut requests = [Request::from_pair(request(t, report, p).unwrap())];
            let report = schedule::Offers::read(t.w, EconomyPolicy::read(&t.policy.knobs), p)
                .suggest(
                    t,
                    &m,
                    &a,
                    &crate::relay::Requests::default(),
                    &mut requests,
                    &mut out,
                )
                .unwrap();
            assert_eq!(report["offers"][0][7], alarm, "{case:?} {report}");
            let ids = crate::execute::resolve(t.w, out);
            assert_eq!(ids.contains(&"man".to_owned()), submit, "{case:?} {report}");
        })
    }
}

#[test]
fn only_a_live_threat_at_the_barracks_can_release_the_reservation() {
    for (case, distance, priority) in [
        ("near", 18, 206),
        ("far", 19, 241),
        ("dead", 18, 241),
        ("alternative", 18, 241),
        ("immune", 18, 241),
        ("unknown", 18, 241),
        ("neutral", 18, 241),
        ("ablation", 18, 241),
        ("recruit-only", 18, 241),
        ("remote-men", 18, 241),
        ("missing", 18, 241),
    ] {
        let armor = match case {
            "immune" => "Armor=plate\nImmuneToRadiation=yes",
            "unknown" => "",
            _ => "Armor=plate",
        };
        let (book, mut v) = scene("GGI", 2, 8, distance, 75, armor);
        let mut options: &[&str] = &[];
        match case {
            "dead" => v["enemies"][6]["health"] = json!(0),
            "neutral" => {
                let target = v["enemies"].as_array_mut().unwrap().pop().unwrap();
                v["neutralBuildings"] = json!([target]);
            }
            "alternative" => v["buildings"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"rear","type":"NAHAND","category":"building","x":2,"y":3})),
            "ablation" => options = &["--ablate", "field-caution"],
            "recruit-only" => options = &["--ablate", "recruit-safety"],
            "remote-men" => v["units"][1]["x"] = json!(76),
            "missing" => v["actions"] = json!([]),
            _ => {}
        }
        let mut memory = Memory::default();
        at(&book, &v, options, &mut memory, |t, p| {
            let expected = (case != "missing").then(|| (priority, "GGI".to_owned()));
            assert_eq!(request(t, &Assessment::default(), p), expected, "{case}");
        });
        v["tick"] = json!(1090);
        v["frame"] = json!(17440);
        v["enemies"].as_array_mut().unwrap().truncate(6);
        v["neutralBuildings"] = json!([]);
        v["actions"] = json!([{"id":"fresh","kind":"produce","type":"GGI","category":"infantry"}]);
        at(&book, &v, options, &mut memory, |t, p| {
            assert_eq!(
                request(t, &Assessment::default(), p),
                Some((241, "GGI".to_owned())),
                "{case}"
            );
        });
    }
}
