use super::*;
use crate::{
    execute::{dispatched, resolve},
    geography::Geography,
    rules::tests::compile,
    strategic::Intel,
    tracking::Registry,
};
use serde_json::{Value, json};

const RULES: &str = r#"
[BuildingTypes]
5=CAOILD
6=NACNST
7=NAREFN
[InfantryTypes]
4=SENGINEER
[SENGINEER]
Cost=500
Engineer=yes
Speed=4
[NACNST]
ConstructionYard=yes
[NAREFN]
DockUnload=yes
NumberOfDocks=1
[CAOILD]
Capturable=yes
ProduceCashStartup=1000
ProduceCashDelay=100
ProduceCashAmount=20
"#;
fn view(tick: u32, count: usize) -> Value {
    let mut v = json!({"tick":tick,"frame":tick*16,"maxOrdersPerStep":8,"rally":[61,65],
        "units":[],"buildings":[{"id":"yard","type":"NACNST","category":"building","x":10,"y":10},{"id":"ref","type":"NAREFN","category":"building","x":15,"y":10}],
        "production":[],"neutralBuildings":[],"enemies":[],"terrain":[],"exploredTerrain":[],
        "actions":[{"id":"train","kind":"produce","category":"infantry","type":"SENGINEER"}]});
    v["units"]=Value::Array((0..count).map(|i|json!({"id":format!("u{tick}_{i}"),"type":"SENGINEER","category":"infantry","x":12+i*4,"y":10,"capabilities":["march"]})).collect());
    v
}
#[derive(Default)]
struct Scene {
    state: Claims,
    registry: Registry,
    map: Geography,
    change: &'static str,
    off: bool,
    uncharted: bool,
    island: bool,
    lift: Option<Cell>,
}
impl Scene {
    fn step(&mut self, v: Value) -> (Vec<String>, Activity) {
        let b = compile(&format!("{RULES}\n{}", self.change));
        let w = World::read(&v).unwrap();
        self.map.atlas.sites = [Cell(68, 10), Cell(76, 16), Cell(138, 12)]
            .map(|p| ("CAOILD".into(), p))
            .into();
        self.map.atlas.starts = vec![Cell(10, 10), Cell(160, 10)];
        if self.uncharted {
            self.map.atlas.sites.clear();
        }
        self.map.update(&w);
        let mut policy = if self.off {
            crate::options::Options::parse(["--ablate", "oil-race"].map(Into::into))
                .unwrap()
                .policy
        } else {
            Default::default()
        };
        if self.island {
            policy.mode = crate::options::MatchMode::NavalWar;
        }
        let mut intel = Intel::read(&w, &b, policy);
        if self.island {
            intel.directive.opening = crate::campaign::Opening::Island;
        }
        let ids = self.registry.advance(&w, &b);
        let t = Turn {
            w: &w,
            book: &b,
            ids: &ids,
            map: &self.map,
            intel: &intel,
            policy,
        };
        let (mut plan, mut a) = (vec![], Activity::default());
        self.state.plan(
            &t,
            &mut a,
            &BTreeMap::new(),
            &mut plan,
            self.lift.map(crate::airsea::outing::OilLift::single),
        );
        let sent = resolve(&w, plan);
        self.state.submitted(&t, &sent, &dispatched(&t, &sent));
        (sent, a)
    }
}
#[test]
fn soviet_island_jobs_require_a_walkable_door_or_a_pilot_waiting_for_that_well() {
    let mut s = Scene {
        island: true,
        ..Default::default()
    };
    let row = |tick, count, n: usize| {
        let mut v = view(tick, count);
        v["exploredTerrain"] = json!([{"x":10,"y":10,"cells":"0".repeat(n)}]);
        v["units"].as_array_mut().unwrap().push(json!({
            "id":"boat","type":"SAPC","x":12,"y":13,"category":"naval","occupants":0}));
        v
    };
    assert_eq!(s.step(row(0, 0, 57)).1.assessment.oil_jobs, 0);
    assert_eq!(s.step(row(10, 0, 58)).1.assessment.oil_jobs, 1);
    assert!(!s.map.land_reachable(Cell(68, 10)));
    let (orders, a) = s.step(row(20, 1, 58));
    assert_eq!(a.assessment.oil_jobs, 1);
    assert_eq!(orders, ["r:20:march:u20_0:67:10"]);
    s.lift = Some(Cell(76, 16));
    assert_eq!(s.step(row(30, 1, 59)).1.assessment.oil_jobs, 2);
    s.lift = Some(Cell(68, 10));
    assert_eq!(
        s.step(row(40, 1, 59)).1.assessment.oil_jobs,
        1,
        "one job per site"
    );
    s.lift = None;
    assert_eq!(s.step(row(50, 1, 59)).1.assessment.oil_jobs, 1);
}

#[test]
fn wealth_hiring_needs_current_ownership_and_a_land_approach() {
    let book = compile(RULES);
    let site = Cell(18, 10);
    for (case, owner, reachable, expected) in [
        ("deep_water", "neutral", false, false),
        ("sandstorm_fog", "unknown", true, false),
        ("sandstorm_seen", "neutral", true, true),
        ("arctic_lost", "enemy", true, false),
        ("arctic_gone", "unknown", true, false),
        ("arctic_reopened", "neutral", true, true),
    ] {
        let mut v = view(80, 0);
        let well =
            json!({"id":"well","type":"CAOILD","category":"building","x":18,"y":10,"health":100});
        if owner == "neutral" {
            v["neutralBuildings"] = json!([well]);
        } else if owner == "enemy" {
            v["enemies"] = json!([well]);
            v["enemies"][0]["owner"] = json!("p2");
        }
        let w = World::read(&v).unwrap();
        assert_eq!(
            hire_site(&w, &book, site, reachable),
            expected,
            "{case} {owner} {reachable}"
        );
    }
}

#[test]
fn plot_live_home_well_survives_a_partial_atlas_and_no_refinery() {
    let mut s = Scene::default();
    s.map.atlas.map_hash = "static".into();
    for (tick, count, x, expected) in [(1, 0, 19, 1), (2, 1, 19, 0), (3, 0, 20, 0)] {
        let mut v = view(tick, count);
        v["players"] = json!([{"own":true,"defeated":false},{"own":false,"defeated":false},{"own":false,"defeated":false}]);
        v["allies"] = json!([]);
        v["buildings"].as_array_mut().unwrap().truncate(1);
        v["neutralBuildings"] =
            json!([{"id":"well","type":"CAOILD","category":"building","x":x,"y":10}]);
        if count > 0 {
            v["actions"] = json!([{"id":"take","kind":"capture","unit":"u2_0","target":"well"}]);
        }
        let (orders, a) = s.step(v);
        assert_eq!(a.assessment.oil_jobs, expected, "tick={tick} x={x}");
        if count > 0 {
            assert_eq!(orders, ["take"]);
        }
    }
}

#[test]
fn oil_only_opening_uses_a_visible_local_well_without_a_page() {
    for (case, expected) in [
        ("local", true),
        ("distant", false),
        ("secured", false),
        ("close-yard", false),
        ("enemy-side", false),
        ("hire", false),
        ("opening-ended", false),
        ("disabled", false),
        ("duel", false),
        ("last-rival", false),
        ("ally", false),
        ("unknown-allies", false),
        ("unknown-players", false),
    ] {
        let mut s = Scene {
            uncharted: true,
            off: case == "disabled",
            ..Default::default()
        };
        let mut v = view(64, 1);
        v["players"] = json!([
            {"own":true,"defeated":false},
            {"own":false,"defeated":false},
            {"own":false,"defeated":false}]);
        v["allies"] = json!([]);
        match case {
            "duel" => v["players"].as_array_mut().unwrap().truncate(2),
            "last-rival" => v["players"][2]["defeated"] = json!(true),
            "ally" => v["allies"] = json!([{"id":"other"}]),
            "unknown-allies" => v["allies"] = json!(null),
            "unknown-players" => v["players"] = json!(null),
            _ => {}
        }
        v["buildings"].as_array_mut().unwrap().truncate(1);
        v["neutralBuildings"] = json!([
            {"id":"near","type":"CAOILD","category":"building","x":if case=="distant" {20} else {18},"y":10},
            {"id":"far","type":"CAOILD","category":"building","x":40,"y":10}]);
        v["actions"] = json!([{"id":"claim","kind":"capture","unit":"u64_0","target":"near"}]);
        if case == "enemy-side" {
            // No competing capture action. The well itself is too exposed.
            v["enemies"] = json!([{"id":"other","owner":"p2","type":"NACNST","category":"building","x":19,"y":10}]);
        }
        if case == "hire" {
            let supply = view(64, 0);
            for key in ["buildings", "actions", "units"] {
                v[key] = supply[key].clone();
            }
        }
        if case == "opening-ended" {
            v["tick"] = json!(238);
            v["frame"] = json!(3808);
        }
        if case == "secured" {
            v["buildings"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"mine","type":"CAOILD","category":"building","x":8,"y":10}));
        }
        if case == "close-yard" {
            v["enemies"] = json!([{"id":"other","owner":"p2","type":"NACNST","category":"building","x":9,"y":10}]);
            v["actions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"steal","kind":"capture","unit":"u64_0","target":"other"}));
        }
        let (orders, a) = s.step(v);
        assert_eq!(orders == ["claim"], expected, "{case} {orders:?}");
        assert_eq!(a.assessment.oil_jobs, usize::from(case == "hire"), "{case}");
        assert_eq!(a.verified, 0);
        if expected {
            let mut got = view(65, 0);
            got["buildings"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"ours","type":"CAOILD","category":"building","x":18,"y":10}));
            assert_eq!(s.step(got).1.verified, 1);
            assert!(s.state.running.is_empty());
        }
    }
}
#[test]
fn map_sites_buy_only_survey_orders_and_two_workers_do_not_share_a_lease() {
    let mut s = Scene::default();
    assert_eq!(s.step(view(0, 0)).1.assessment.oil_jobs, 2);
    let (o, a) = s.step(view(1, 2));
    assert_eq!(o.len(), 2);
    assert_eq!(
        a.assault_sites,
        BTreeSet::from([Cell(68, 10), Cell(76, 16)])
    );
    assert!(o.iter().all(|x| x.starts_with("r:1:march:")));
    assert!(s.step(view(2, 2)).0.is_empty());
    assert!(s.step(view(10, 2)).0.is_empty());
    assert_eq!(s.step(view(11, 2)).0.len(), 2);
    assert!(s.step(view(12, 2)).0.is_empty());
    assert!(s.step(view(43, 2)).0.is_empty());
    assert!(s.state.running.is_empty());
    assert_eq!(s.state.rest.len(), 2);
}
#[test]
fn no_order_receipt_means_no_retry_delay_and_capture_requires_a_current_token() {
    let mut s = Scene::default();
    let mut v = view(0, 1);
    v["maxOrdersPerStep"] = json!(0);
    assert!(s.step(v).0.is_empty());
    assert_eq!(s.step(view(1, 1)).0, ["r:1:march:u1_0:67:10"]);
    let site = json!({"id":"oil","type":"CAOILD","category":"building","x":68,"y":10});
    let mut observed = view(2, 1);
    observed["neutralBuildings"] = json!([site]);
    observed["actions"] = json!([{"id":"enter","kind":"capture","unit":"u2_0","target":"oil"}]);
    let (o, a) = s.step(observed);
    assert_eq!(o, ["enter"]);
    assert_eq!(a.verified, 0);
    assert!(s.step(view(3, 1)).0.is_empty());
    let mut got = view(4, 0);
    got["buildings"].as_array_mut().unwrap().push(site);
    let (_, a) = s.step(got);
    assert_eq!(a.verified, 1);
    assert!(a.events.contains(&"oil_acquired"));
    assert_eq!(a.assessment.oil_jobs, 1);
    assert!(s.state.running.is_empty());
}
#[test]
fn two_crossing_sites_share_one_armed_escort_and_a_dropped_move_is_retried() {
    let mut s = Scene {
        change: "[InfantryTypes]\n5=E2\n[E2]\nPrimary=Gun\nStrength=125\nCost=100\nSpeed=4",
        ..Default::default()
    };
    let squad = |i, n| {
        let mut v = view(i, 2);
        for j in 0..n {
            v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":format!("rifle{i}_{j}"),"x":15,"y":4+j,
                 "type":"E2","health":100,"category":"infantry","capabilities":["march"]}));
        }
        v
    };
    assert_eq!(s.step(squad(0, 2)).0.len(), 2);
    let mut blocked = squad(1, 4);
    blocked["maxOrdersPerStep"] = json!(0);
    let (orders, a) = s.step(blocked);
    assert!(orders.is_empty());
    assert!(a.events.contains(&"oil_escort_claim"));
    let (o, a) = s.step(squad(2, 4));
    assert_eq!(o.len(), 1);
    assert!(o[0].starts_with("r:2:march:rifle2_"));
    assert_eq!(a.occupied.len(), 3);
    assert!(s.step(squad(3, 4)).0.is_empty());
    let mut danger = squad(4, 4);
    danger["enemies"] =
        json!([{"id":"e","type":"APOC","category":"vehicle","health":100,"x":14,"y":8}]);
    assert_eq!(s.step(danger).1.occupied.len(), 2);
}

#[test]
fn altered_rules_a_cleared_or_enemy_site_and_ablation_change_the_bid() {
    for change in [
        "[CAOILD]\nCapturable=no",
        "[CAOILD]\nProduceCashDelay=0",
        "[CAOILD]\nProduceCashAmount=1",
        "[SENGINEER]\nEngineer=no",
        "[SENGINEER]\nCost=6000",
    ] {
        let mut s = Scene {
            change,
            ..Default::default()
        };
        assert_eq!(s.step(view(1, 1)).1.assessment.oil_jobs, 0, "{change}");
    }
    let mut s = Scene {
        off: true,
        ..Default::default()
    };
    assert!(s.step(view(1, 1)).0.is_empty());
    let mut s = Scene::default();
    let mut v = view(0, 1);
    v["terrain"] = json!([{"x":68,"y":10,"kind":0}]);
    v["enemies"] =
        json!([{"id":"oil","owner":"p2","category":"building","type":"CAOILD","x":76,"y":16}]);
    let (o, a) = s.step(v);
    assert!(o.is_empty());
    assert_eq!(a.assessment.oil_jobs, 0);
}
#[derive(Default)]
struct District {
    tactics: Tactics,
    registry: Registry,
    map: Geography,
}
impl District {
    fn step(&mut self, v: Value, code: &str, p: Cell) -> (Vec<String>, Activity, bool) {
        let b = compile(&format!(
            "{RULES}\n[BuildingTypes]\n8=CAAIRP\n[CAAIRP]\nCapturable=yes\n"
        ));
        let w = World::read(&v).unwrap();
        self.map.atlas.sites = vec![(code.into(), p)];
        self.map.atlas.starts = vec![Cell(10, 10), Cell(160, 10)];
        self.map.update(&w);
        let policy = Default::default();
        let intel = Intel::read(&w, &b, policy);
        let ids = self.registry.advance(&w, &b);
        let turn = Turn {
            w: &w,
            book: &b,
            ids: &ids,
            map: &self.map,
            intel: &intel,
            policy,
        };
        let mut a = Activity::default();
        let mut plan = vec![];
        let fund = survey::needs_survey(&turn);
        self.tactics.plan_income(&turn, &mut a, &mut plan, None);
        self.tactics.plan(&turn, &mut a, &mut plan);
        let sent = resolve(&w, plan);
        self.tactics
            .submitted(&turn, &sent, &dispatched(&turn, &sent));
        (sent, a, fund)
    }
}
#[test]
fn an_unfunded_distant_derrick_cannot_reappear_as_an_exploration_order() {
    let mut scene = District::default();
    let (o, a, fund) = scene.step(view(4, 2), "CAOILD", Cell(94, 10));
    assert_eq!(a.assessment.oil_jobs, 0);
    assert!(!fund && o.is_empty());
    let (o, a, _) = scene.step(view(8, 2), "CAOILD", Cell(36, 10));
    assert_eq!(o.len(), 1);
    assert_eq!(a.assessment.oil_jobs, 1);
    assert!(!a.events.contains(&"engineer_survey"));
}
#[test]
fn an_airfield_gets_one_surveyor_and_only_a_receipt_starts_the_clock() {
    let mut d = District::default();
    let p = Cell(34, 10);
    let mut blocked = view(0, 2);
    blocked["maxOrdersPerStep"] = json!(0);
    let (o, a, fund) = d.step(blocked, "CAAIRP", p);
    assert!(fund && o.is_empty());
    assert_eq!(a.occupied.len(), 1);
    let (o, _, _) = d.step(view(1, 2), "CAAIRP", p);
    assert_eq!(o, ["r:1:march:u1_0:33:10"]);
    for i in [2, 4, 8, 12] {
        assert!(d.step(view(i, 2), "CAAIRP", p).0.is_empty());
    }
    assert_eq!(d.step(view(13, 2), "CAAIRP", p).0.len(), 1);
    let mut enter = view(14, 1);
    enter["neutralBuildings"] =
        json!([{"id":"airport","type":"CAAIRP","category":"building","x":34,"y":10}]);
    enter["actions"] = json!([{"id":"enter","unit":"u14_0","target":"airport","kind":"capture"}]);
    let (o, a, fund) = d.step(enter, "CAAIRP", p);
    assert_eq!(o, ["enter"]);
    assert!(!fund && a.events.contains(&"engineer_claim"));
    let mut done = view(15, 0);
    done["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"new","type":"CAAIRP","category":"building","x":34,"y":10}));
    let (o, a, fund) = d.step(done, "CAAIRP", p);
    assert!(o.is_empty() && !fund);
    assert_eq!(a.verified, 1);
}
#[test]
fn a_stalled_survey_releases_its_worker_and_recovers_after_a_rest() {
    let mut d = District::default();
    let p = Cell(28, 10);
    assert_eq!(d.step(view(0, 1), "CAAIRP", p).0.len(), 1);
    for i in 1..40 {
        d.step(view(i, 1), "CAAIRP", p);
    }
    let (o, a, _) = d.step(view(40, 1), "CAAIRP", p);
    assert!(o.is_empty() && a.occupied.is_empty());
    assert!(d.step(view(128, 1), "CAAIRP", p).0.is_empty());
    assert_eq!(d.step(view(140, 1), "CAAIRP", p).0.len(), 1);
}

#[test]
fn soviet_hiring_uses_the_claim_through_production_without_a_port_or_oil_page() {
    use crate::{
        campaign::{Country, Opening},
        options::{MatchMode, Policy},
    };
    let book = compile(&format!(
        "{RULES}\n[BuildingTypes]\n8=NAHAND\n9=CAAIRP\n[NAHAND]\nFactory=InfantryType\n[CAAIRP]\nCapturable=yes\n"
    ));
    let goal = Cell(28, 10);
    for (case, water, lift, cash, job, hire) in [
        ("remote", true, None, 3500, 0, false),
        ("pilot", true, Some(goal), 3500, 1, true),
        ("other trip", true, Some(Cell(30, 11)), 3500, 0, false),
        ("road", false, None, 3500, 1, true),
        ("reserve", false, None, 999, 1, false),
        ("in queue", false, None, 3500, 1, false),
        ("no offer", false, None, 3500, 0, false),
        ("offer restored", false, None, 3500, 1, true),
    ] {
        let mut v = view(800, 0);
        v["players"] = json!([{"own":true,"country":"Arabs"},{"own":false,"country":"French"}]);
        v["economy"] = json!({"credits":cash,"powerOutput":300,"powerDrain":100});
        v["buildings"].as_array_mut().unwrap().push(json!({
            "id":"b","type":"NAHAND","category":"building","x":12,"y":12,"health":100}));
        v["exploredTerrain"] = json!([{"x":10,"y":10,"cells":if water {"000000022222200000000"} else {"000000000000000000000"}}]);
        v["neutralBuildings"] =
            json!([{"id":"well","type":"CAOILD","category":"building","x":28,"y":10,"health":100}]);
        if case == "in queue" {
            v["production"] =
                json!([{"type":"SENGINEER","category":"infantry","status":"building"}]);
        }
        if case == "no offer" {
            v["actions"] = json!([]);
        }
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        let ids = Registry::default().advance(&w, &book);
        let policy = Policy {
            mode: MatchMode::NavalWar,
            ..Default::default()
        };
        let mut intel = Intel::read(&w, &book, policy);
        intel.directive.country = Country::read(&w);
        intel.directive.opening = Opening::Island;
        let t = Turn {
            w: &w,
            book: &book,
            ids: &ids,
            map: &map,
            intel: &intel,
            policy,
        };
        let mut tasks = Activity::default();
        let mut plan = vec![];
        Tactics::default().plan_income(
            &t,
            &mut tasks,
            &mut plan,
            lift.map(crate::airsea::outing::OilLift::single),
        );
        assert_eq!(tasks.assessment.oil_jobs, job, "{case}");
        crate::economy::plan(
            &t,
            &Default::default(),
            &Default::default(),
            Default::default(),
            &Default::default(),
            &mut tasks,
            &mut plan,
        );
        assert_eq!(tasks.assessment.oil_jobs, job, "{case}");
        let orders = resolve(&w, plan);
        assert_eq!(
            orders.iter().any(|o| o == "train"),
            hire,
            "{case}: {orders:?}"
        );
        assert!(!survey::can_hire(&t, "CAOILD", goal));
        assert_eq!(survey::can_hire(&t, "CAAIRP", goal), !water);
        let land = Turn {
            policy: Policy::default(),
            ..t
        };
        assert!(survey::can_hire(&land, "CAOILD", goal));
    }
}
