use super::*;
use crate::{
    geography::Geography, options::Options, rules::tests::compile, strategic::Intel,
    tracking::Registry,
};
const RULES: &str = r#"
[General]
BuildSpeed=.7
MultipleFactory=.8
[BuildingTypes]
10=HQ
11=NAWEAP
12=GAPILE
[HQ]
Factory=BuildingType
Strength=800
[NAWEAP]
Cost=1000
Strength=800
Factory=UnitType
Power=-20
Prerequisite=HQ
[InfantryTypes]
11=DESO
12=JUMPJET
[DESO]
Cost=600
Speed=4
Armor=plate
Strength=150
Deployer=yes
DeployFire=yes
Primary=Beam
Secondary=Zone
[Beam]
Damage=125
Range=6
ROF=50
Warhead=Direct
[Direct]
Verses=100%,100%,100%,20%,15%,10%,0%,0%,0%,100%,100%
[Zone]
Damage=1
Range=1
ROF=60
RadLevel=500
Warhead=Field
[Field]
CellSpread=10
Radiation=yes
[VehicleTypes]
11=HTK
[DRON]
Cost=500
Armor=light
Strength=100
Speed=10
ImmuneToRadiation=yes
Prerequisite=NAWEAP
[Jump]
Range=1.8
ROF=60
[HTK]
Cost=500
Strength=180
Speed=8
Armor=light
Primary=FlakGun
Prerequisite=NAWEAP
[FlakGun]
Damage=25
Range=5
ROF=25
Warhead=BB
[BB]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
[GAPILE]
Factory=InfantryType
Strength=400
[JUMPJET]
Cost=600
Strength=125
Armor=none
Speed=9
BalloonHover=yes
Primary=FlakGun
"#;

fn scene() -> Value {
    json!({"tick":500,"frame":8000,"rally":[20,20],"terrain":[],"units":[],
        "players":[{"own":true,"country":"Local"}],
        "buildings":[{"id":"hq","type":"HQ","category":"building","x":21,"y":20,"online":true,"underConstruction":false,"health":100},
                     {"id":"works","type":"NAWEAP","category":"building","x":20,"y":20,"online":true,"underConstruction":false,"health":100}],
        "production":[], "neutralBuildings":[],
        "enemies":[{"id":"danger","owner":"red","type":"DESO","category":"infantry","x":25,"y":20,"health":100}],
        "actions":[{"id":"v","kind":"produce","type":"HTK","category":"vehicle"},
                   {"id":"a","kind":"produce","type":"DRON","category":"vehicle"}],
        "economy":{"credits":3000,"powerOutput":100,"powerDrain":40}})
}

fn run(v: &Value, rules: &str, settings: &[&str]) -> (Vec<String>, Value) {
    let book = compile(rules);
    decide(v, &book, settings)
}
fn decide(v: &Value, book: &Book, settings: &[&str]) -> (Vec<String>, Value) {
    with_queue(v, book, settings, &mut Production::default(), &[])
}

fn with_queue(
    v: &Value,
    book: &Book,
    settings: &[&str],
    p: &mut Production,
    sent: &[String],
) -> (Vec<String>, Value) {
    let (picks, record, _) = inspect(v, book, settings, p, sent, false);
    (picks, record)
}

fn inspect(
    v: &Value,
    book: &Book,
    settings: &[&str],
    p: &mut Production,
    sent: &[String],
    occupied: bool,
) -> (Vec<String>, Value, Option<String>) {
    let w = World::read(v).unwrap();
    let ids = Registry::default().advance(&w, book);
    let map = Geography::default();
    let mut policy = Options::parse(settings.iter().map(|&s| s.into()))
        .unwrap()
        .policy;
    policy.record_economy = true;
    let intel = Intel::read(&w, book, policy);
    let t = Turn {
        w: &w,
        book,
        map: &map,
        ids: &ids,
        intel: &intel,
        policy,
    };
    p.observe(&t);
    p.submitted(&t, sent);
    let mut offers = Offers::read(t.w, EconomyPolicy::read(&t.policy.knobs), p);
    let mut m = Investment::default();
    m.active = 2;
    let mut a = Activity::default();
    if occupied {
        a.occupied.extend(ids.units.keys().copied());
    }
    let tactics = crate::tactics::Tactics::default();
    a.assess_drones(&t, |u, e| tactics.drone_free_for(&t, u, e));
    let wanted = a.assessment.escort(&t).wanted();
    let mut req = wanted
        .map(|code| Request::from_pair((ESCORT, code)))
        .into_iter()
        .collect();
    offers.consider(&t, &m, &a, &mut req);
    let mut picks = vec![];
    let result = offers
        .suggest(
            &t,
            &m,
            &a,
            &crate::relay::Requests::default(),
            &mut req,
            &mut picks,
        )
        .unwrap_or_default();
    let ids = picks
        .into_iter()
        .map(|(_, intent)| {
            let Offered(q) = intent else { panic!() };
            text(q, "type").to_owned()
        })
        .collect();
    (ids, result, wanted.map(str::to_owned))
}

#[test]
#[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
fn retail_counter_paths_are_local_and_house_specific() {
    let Some(path) = std::env::var_os("BURO_RULES_INI") else {
        eprintln!("SKIP missing BURO_RULES_INI");
        return;
    };
    let book = Book::load(
        &crate::rules::Sources {
            base: Some(path.into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    // Products actually granted this turn. For a new airfield the subsequent
    // order must be legal under the country's own prerequisites as well.
    for (house, yard, plant, unit) in [
        ("Americans", "GACNST", "AMRADR", "ORCA"),
        ("Alliance", "GACNST", "GAAIRC", "BEAG"),
        ("French", "GACNST", "GAAIRC", "ORCA"),
        ("Germans", "GACNST", "GAAIRC", "ORCA"),
        ("British", "GACNST", "GAAIRC", "ORCA"),
        ("Africans", "NACNST", "NAWEAP", "DRON"),
        ("Arabs", "NACNST", "NAWEAP", "DRON"),
        ("Confederation", "NACNST", "NAWEAP", "DRON"),
        ("Russians", "NACNST", "NAWEAP", "DRON"),
        ("YuriCountry", "YACNST", "YAWEAP", "YTNK"),
    ] {
        let mut v = scene();
        v["players"][0]["country"] = json!(house);
        v["buildings"][0]["type"] = json!(yard);
        v["buildings"][1]["type"] = json!(plant);
        let category = if yard == "GACNST" {
            "aircraft"
        } else {
            "vehicle"
        };
        v["actions"] = json!([{"id":"u","kind":"produce","type":unit,"category":category}]);
        let (orders, schedule) = decide(&v, &book, &[]);
        assert_eq!(orders, [unit], "{house} {schedule}");
        assert!(
            schedule["response"]["projected"].is_object(),
            "{house} {schedule}"
        );
        if category == "aircraft" {
            v["buildings"].as_array_mut().unwrap().pop();
            v["economy"]["powerOutput"] = json!(1000);
            v["actions"] = json!([{"id":"z","kind":"produce","type":plant,"category":"building"}]);
            let (_, report) = decide(&v, &book, &[]);
            let paths = report["response"]["paths"]
                .as_array()
                .unwrap_or_else(|| panic!("{house} {report}"));
            assert_eq!(paths.len(), 1, "{house} {report}");
            assert_eq!(paths[0]["unit"], unit, "{house} {report}");
        }
    }
}

#[test]
fn measurements_change_credit_but_cannot_restore_forbidden_products() {
    let mut v = scene();
    let unaided = ["--tune", "counter.jump=0"];
    let aided = ["--tune", "counter.jump=900", "--tune", "counter.car=300"];
    assert_eq!(run(&v, RULES, &unaided).0, ["HTK"]);
    let (selected, record) = run(&v, RULES, &aided);
    assert_eq!(selected, ["DRON"], "{record}");
    let plan = &record["response"];
    let bid = &plan["paths"][plan["projected"]["path"].as_u64().unwrap() as usize];
    assert_eq!(bid["credit"], "counter.jump");
    assert_eq!(bid["permille"], 900);
    v["actions"].as_array_mut().unwrap().pop();
    assert_eq!(run(&v, RULES, &aided).0, ["HTK"]);
    let disallowed = Options::parse(["--tune", "counter.jump=1001"].map(Into::into));
    assert!(disallowed.is_err());
}

#[test]
fn a_single_forecast_can_reassign_an_identical_vehicle_slot_without_extra_debt() {
    let mut v = scene();
    let (sent, diag) = run(&v, RULES, &[]);
    assert_eq!(sent, ["DRON"], "{diag}");
    let track = &diag["response"];
    let chosen = track["projected"]["path"].as_u64().unwrap() as usize;
    assert_eq!(track["paths"][chosen]["replaces"], "HTK");
    assert_eq!(diag["net"][7], 2500);
    for name in [
        "counter-orders",
        "field-intercept",
        "production-search",
        "specials",
    ] {
        assert_eq!(run(&v, RULES, &["--ablate", name]).0, ["HTK"], "{name}");
    }
    assert_eq!(
        run(
            &v,
            &RULES.replace("Radiation=yes\nPrerequisite", "Radiation=no\nPrerequisite"),
            &[]
        )
        .0,
        ["HTK"]
    );
    v["actions"].as_array_mut().unwrap().pop();
    assert_eq!(
        run(&v, RULES, &[]).0,
        ["HTK"],
        "a quote never restores a missing order"
    );
    v["actions"] = scene()["actions"].clone();
    v["enemies"][0]["x"] = json!(44);
    assert!(run(&v, RULES, &[]).1["response"].is_null());
    v["enemies"].as_array_mut().unwrap().clear();
    assert!(run(&v, RULES, &[]).0.is_empty());
}

#[test]
fn preparing_the_factory_never_sends_or_carries_a_future_order_id() {
    let mut v = scene();
    v["buildings"].as_array_mut().unwrap().pop();
    v["actions"] = json!([{"id":"w","kind":"produce","type":"NAWEAP","category":"building"}]);
    // There is real exposed value to protect. Uncontested construction
    // still has a cost and must not earn a bonus without a second leg.
    v["units"] = json!([{"id":"g","type":"DESO","category":"infantry","x":24,"y":20,"health":100},
                      {"id":"h","type":"DESO","category":"infantry","x":25,"y":19,"health":100},
                      {"id":"i","type":"DESO","category":"infantry","x":25,"y":18,"health":100}]);
    let (sent, diag) = run(&v, RULES, &[]);
    assert_eq!(sent, ["NAWEAP"], "{diag}");
    let next = &diag["response"]["projected"];
    assert!(next["secondStart"].as_u64().unwrap() >= 594);
    assert_eq!(
        diag["net"][7], 2000,
        "hypothetical bill does not leave the bank"
    );
    for (key, value) in [("credits", 1499), ("powerOutput", 55)] {
        let mut test = v.clone();
        test["economy"][key] = json!(value);
        let (out, trace) = run(&test, RULES, &[]);
        assert!(out.is_empty(), "{key} {trace}");
    }
    let mut short = v.clone();
    short["economy"]["credits"] = json!(1499);
    let (unfunded, trace) = run(
        &short,
        RULES,
        &["--tune", "economy.allocate_urgent_priority=169"],
    );
    assert!(
        unfunded.is_empty(),
        "a conditional factory is optional: {trace}"
    );
    let tower =
        format!("{RULES}\n[BuildingTypes]\n13=HELD\n[HELD]\nPower=-40\nCost=300\nStrength=350");
    let mut pending = v.clone();
    pending["production"] =
        json!([{"type":"HELD","category":"defense","state":"ready","progress":100}]);
    // 40 already consumed, 40 for the paid tower, 20 for the new factory.
    for (output, allowed) in [(100, true), (99, false), (100, true)] {
        pending["economy"]["powerOutput"] = json!(output);
        let (orders, trace) = run(&pending, &tower, &[]);
        assert_eq!(orders == ["NAWEAP"], allowed, "output={output} {trace}");
    }
    v["enemies"] = json!([]);
    assert!(run(&v, RULES, &[]).0.is_empty());
}

#[test]
fn a_contingent_unit_does_not_inherit_emergency_credit_from_a_threshold() {
    let mut v = scene();
    v["actions"].as_array_mut().unwrap().remove(0);
    let settings = ["--tune", "economy.allocate_urgent_vehicle_priority=169"];
    for cash in [0, 500] {
        v["economy"]["credits"] = json!(cash);
        let (orders, trace) = run(&v, RULES, &settings);
        assert_eq!(trace["offers"][0][7], false, "cash={cash} {trace}");
        assert_eq!(orders == ["DRON"], cash == 500, "cash={cash} {trace}");
    }
}

#[test]
fn a_counter_waits_for_a_credible_clock_and_recovers_with_the_queue() {
    let book = compile(RULES);
    let mut p = Production::default();
    let mut v = scene();
    v["actions"] = json!([{"id":"prior","kind":"produce","category":"vehicle","type":"APOC"}]);
    with_queue(&v, &book, &[], &mut p, &["prior".into()]);
    v["actions"] = json!([{"id":"new","kind":"produce","category":"vehicle","type":"DRON"}]);
    for (frame, head, progress, allowed) in [
        (8016, "", 0, false),
        (8032, "", 0, true),
        (8048, "APOC", 50, true),
        (8112, "APOC", 50, false),
        (8128, "APOC", 51, true),
        (8144, "UNKNOWN", 50, false),
        (8160, "", 0, true),
    ] {
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        v["production"] = if head.is_empty() {
            json!([])
        } else {
            json!([{"type":head,"category":"vehicle","state":"building","progress":progress}])
        };
        let (orders, trace) = with_queue(&v, &book, &[], &mut p, &[]);
        assert_eq!(orders == ["DRON"], allowed, "frame={frame} {head} {trace}");
    }
}

#[test]
fn protected_airspace_and_a_clear_door_are_required_for_a_new_flyer() {
    let mut v = scene();
    v["buildings"][1]["type"] = json!("GAPILE");
    v["actions"] = json!([{"id":"f","kind":"produce","category":"infantry","type":"JUMPJET"}]);
    for (x, expected) in [(24, false), (32, true), (24, false)] {
        v["enemies"][0]["x"] = json!(x);
        let (sent, diag) = run(&v, RULES, &[]);
        assert_eq!(sent == ["JUMPJET"], expected, "x={x}, {diag}");
    }
    v["enemies"][0]["x"] = json!(32);
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"aa","type":"APOC","category":"vehicle","owner":"red","x":31,"y":19,"health":100}));
    assert!(run(&v, RULES, &[]).0.is_empty());
    v["enemies"].as_array_mut().unwrap().pop();
    let missing = RULES.replace("Armor=none", "");
    let (sent, diag) = run(&v, &missing, &[]);
    assert!(sent.is_empty(), "{diag}");
    assert!(
        diag["counterAudit"]["outcomes"]
            .as_array()
            .unwrap()
            .contains(&json!(["JUMPJET", null, "rules"]))
    );
    assert_eq!(run(&v, RULES, &[]).0, ["JUMPJET"]);
}

#[test]
fn occupied_and_paused_lines_never_claim_a_new_interceptor() {
    let mut v = scene();
    for (code, state) in [("DRON", "building"), ("HTK", "paused")] {
        v["production"] = json!([{"type":code,"category":"vehicle","state":state,"progress":50}]);
        let (sent, d) = run(&v, RULES, &[]);
        assert!(sent.is_empty(), "{code} {d}");
        assert!(d["response"].is_null(), "{d}");
    }
    v["production"] = json!([]);
    assert_eq!(run(&v, RULES, &[]).0, ["DRON"]);
}

fn exposed_barracks() -> Value {
    let mut v = scene();
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"door","type":"GAPILE","category":"building","x":19,"y":20,
        "online":true,"underConstruction":false,"health":100
    }));
    // No conventional escort sponsor. Only a priced direct intervention
    // can justify this vehicle.
    v["actions"].as_array_mut().unwrap().remove(0);
    v["actions"].as_array_mut().unwrap().push(json!({
        "id":"f","kind":"produce","category":"infantry","type":"JUMPJET"
    }));
    v["production"] = json!([{
        "type":"JUMPJET","category":"infantry","state":"building","progress":50
    }]);
    v
}

#[test]
fn an_exposed_launch_allows_one_funded_direct_ground_response_after_acknowledgement() {
    let mut v = exposed_barracks();
    let book = compile(RULES);
    let mut p = Production::default();
    v["production"] = json!([]);
    let (sent, d) = with_queue(&v, &book, &[], &mut p, &["f".into()]);
    assert!(sent.is_empty(), "{d}");
    assert_eq!(d["counterAudit"]["status"], "pending");

    v["frame"] = json!(8016);
    v["tick"] = json!(501);
    v["production"] = exposed_barracks()["production"].clone();
    v["production"][0]["progress"] = json!(3);
    let (sent, d) = with_queue(&v, &book, &[], &mut p, &[]);
    assert!(p.accepted_at("JUMPJET", 8000));
    assert_eq!(sent, ["DRON"], "{d}");
    assert_eq!(d["response"]["paths"].as_array().unwrap().len(), 1);
    let (sent, d) = with_queue(&v, &book, &[], &mut p, &["a".into()]);
    assert!(sent.is_empty(), "{d}");
    assert_eq!(d["counterAudit"]["status"], "pending");

    let mut v = exposed_barracks();
    let (sent, d) = decide(&v, &book, &[]);
    assert_eq!(sent, ["DRON"], "{d}");
    // 26 charged stages remain at 11 credits plus the last 17 remainders.
    assert_eq!(d["base"][7], 2697, "{d}");
    assert_eq!(d["net"][7], 2197, "{d}");
    v["economy"]["credits"] = json!(802);
    assert!(decide(&v, &book, &[]).0.is_empty());
}

#[test]
fn a_safe_exit_or_uncertain_head_retains_the_original_interceptor_claim() {
    let mut v = exposed_barracks();
    let book = compile(RULES);
    let run = |v: &Value| decide(v, &book, &[]);
    for (state, x, allowed) in [
        ("building", 32, false),
        ("building", 25, true),
        ("paused", 25, false),
        ("queued", 25, false),
        ("building", 25, true),
    ] {
        v["production"][0]["state"] = json!(state);
        v["enemies"][0]["x"] = json!(x);
        let (sent, d) = run(&v);
        assert_eq!(sent == ["DRON"], allowed, "{state} x={x} {d}");
    }
    v["enemies"][0]["x"] = json!(32);
    v["enemies"].as_array_mut().unwrap().push(json!({
        "id":"aa","type":"APOC","category":"vehicle","owner":"red","x":31,"y":19,"health":100
    }));
    let (_, d) = run(&v);
    assert!(
        d["counterAudit"]["outcomes"]
            .as_array()
            .unwrap()
            .contains(&json!(["JUMPJET", null, "exposedLaunch"])),
        "{d}"
    );
    v["enemies"].as_array_mut().unwrap().pop();
    v["enemies"][0]["x"] = json!(25);
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"safe","type":"GAPILE","category":"building","x":5,"y":20,
        "online":true,"underConstruction":false,"health":100
    }));
    assert!(run(&v).0.is_empty());
    v["buildings"].as_array_mut().unwrap().pop();
    v["buildings"].as_array_mut().unwrap().remove(1);
    v["actions"] = json!([{"id":"new","kind":"produce","category":"building","type":"NAWEAP"}]);
    let (sent, d) = run(&v);
    assert!(sent.is_empty() && d["response"].is_null(), "{d}");
}

#[test]
fn only_live_local_drones_count_toward_the_escort_quota() {
    let mut v = scene();
    let book = compile(RULES);
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"miner","owner":"red","type":"HARV","category":"vehicle","x":65,"y":50,"health":100}));
    for (case, x, hp, mission, target, occupied, wanted) in [
        ("distant", 60, 100, "Attack", "miner", false, true),
        ("near but raiding", 26, 100, "Attack", "miner", false, true),
        ("too hurt", 26, 39, "Guard", "", false, true),
        ("boundary", 43, 40, "Guard", "", false, false),
        ("beyond", 44, 100, "Guard", "", false, true),
        ("held", 26, 100, "Guard", "", true, true),
        ("intercept", 26, 100, "Attack", "danger", true, false),
        ("idle", 26, 100, "Guard", "", false, false),
    ] {
        let drone = |id: &str, x: i32, y: i32| {
            json!({
                "id":id,"type":"DRON","category":"vehicle","x":x,"y":y,
                "health":hp,"mission":mission,"target":target
            })
        };
        v["units"] = json!([drone("d", x, 20), drone("f", 25, x - 5)]);
        let (orders, record, claim) =
            inspect(&v, &book, &[], &mut Production::default(), &[], occupied);
        assert_eq!(claim.as_deref(), wanted.then_some("HTK"), "{case}");
        let audit = &record["counterAudit"];
        assert_eq!(audit["target"], "danger", "{case}");
        assert_eq!(
            audit["status"],
            if wanted { "priced" } else { "covered" },
            "{case}"
        );
        assert_eq!(
            audit["availableDrones"].as_u64().unwrap() > 0,
            !wanted,
            "{case}"
        );
        assert_eq!(orders == ["DRON"], wanted, "{case} x={x} {record}");
        assert_eq!(orders.is_empty(), !wanted, "{case} x={x} {orders:?}");
    }
    let (legacy, _) = run(&v, RULES, &["--ablate", "counter-orders"]);
    assert_eq!(legacy, ["HTK"]);
}

#[test]
fn a_counter_audit_survives_an_empty_menu_and_does_not_create_an_order() {
    let mut v = scene();
    v["actions"] = json!([]);
    let (act, record) = run(&v, RULES, &[]);
    assert!(act.is_empty());
    assert!(record["response"].is_null());
    assert_eq!(record["picks"], json!([]));
    let audit = &record["counterAudit"];
    assert_eq!(audit["type"], "DESO");
    assert_eq!(audit["cell"], json!([25, 20]));
    assert_eq!(audit["bids"], json!([]));
    assert!(
        audit["outcomes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row == &json!(["DRON", null, "noUnlock"])),
        "{audit}"
    );
    assert!(run(&v, RULES, &["--ablate", "counter-orders"]).1["counterAudit"].is_null());
    v["enemies"] = json!([]);
    assert!(run(&v, RULES, &[]).1["counterAudit"].is_null());
}

#[test]
fn counter_quotes_distinguish_lack_of_value_from_unavailable_routes() {
    let (orders, d) = run(&scene(), RULES, &["--tune", "counter.jump=0"]);
    assert_eq!(orders, ["HTK"]);
    let audit = &d["counterAudit"];
    let reasons = audit["outcomes"].as_array().unwrap();
    assert!(
        reasons.contains(&json!(["DRON", null, "utility"])),
        "{audit}"
    );
    assert!(reasons.contains(&json!(["HTK", null, "quoted"])), "{audit}");
    assert!(
        audit["bids"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row[1] != "DRON")
    );
}
