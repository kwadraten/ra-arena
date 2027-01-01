use super::*;
use crate::{
    execute::resolve,
    geography::Geography,
    rules::{Book, tests::compile},
    strategic::Intel,
    tracking::Registry,
    world::World,
};
use serde_json::json;

fn book(extra: &str) -> Book {
    compile(&format!(
        r#"
[InfantryTypes]
4=E1
5=GGI
6=DESO
[E1]
Strength=120
Speed=5
Cost=200
Primary=Base
Secondary=Strong
DeployFire=yes
Deployer=yes
Crushable=yes
[GGI]
Strength=150
Speed=4
Cost=400
Primary=Base
Secondary=Guard
DeployFire=yes
Deployer=yes
Crushable=yes
DeployedCrushable=no
[DESO]
Strength=150
Speed=4
Cost=600
Primary=Base
Secondary=Zone
DeployFire=yes
Deployer=yes
Crushable=no
[Base]
Damage=15
Range=4
ROF=20
[Strong]
Damage=25
Range=5
ROF=15
[Guard]
Damage=40
Range=8
ROF=40
Warhead=Small
Projectile=Both
[Both]
AA=yes
AG=yes
[Small]
CellSpread=.5
[Zone]
Damage=1
Range=4
ROF=60
RadLevel=500
Warhead=Field
[Field]
CellSpread=10
[APOC]
Speed=6
Crusher=yes
{extra}"#
    ))
}

struct Test {
    book: Book,
    reg: Registry,
    map: Geography,
    state: Posture,
}
impl Default for Test {
    fn default() -> Self {
        Self {
            book: book(""),
            reg: Default::default(),
            map: Default::default(),
            state: Default::default(),
        }
    }
}
fn enemy(code: &str, category: &str, x: i32) -> Value {
    json!({"id":format!("foe{x}"),"type":code,"x":x,"y":10,"category":category,"health":100})
}
fn v(code: &str, i: u32, mobile: bool) -> Value {
    let id = format!("u{i}");
    let mut actions = vec![json!({"id":format!("d{i}"),"kind":"deploy","unit":id})];
    if mobile {
        actions.push(json!({"id":format!("m{i}"),"kind":"move","unit":id,"x":9,"y":10}));
    }
    let enemies = match code {
        "GGI" => vec![enemy("APOC", "vehicle", 17)],
        "DESO" => vec![
            enemy("I", "infantry", 12),
            enemy("I", "infantry", 13),
            enemy("I", "infantry", 14),
        ],
        _ => vec![enemy("I", "infantry", 15)],
    };
    json!({"tick":i,"frame":i*16,"maxOrdersPerStep":4,"rally":[4,10],"units":[{"id":id,"type":code,
        "x":10,"y":10,"category":"infantry","health":100,"veterancy":0}],"allies":[],
        "buildings":[],"actions":actions,"enemies":enemies,"neutralBuildings":[],"production":[],
        "terrain":[{"x":9,"y":10,"kind":0}],"exploredTerrain":[]})
}
impl Test {
    fn step(&mut self, v: Value, lock: bool, send: bool) -> (Vec<String>, Activity) {
        let w = World::read(&v).unwrap();
        self.map.update(&w);
        let ids = self.reg.advance(&w, &self.book);
        let intel = Intel::read(&w, &self.book, Default::default());
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            book: &self.book,
            map: &self.map,
            policy: Default::default(),
        };
        let mut tasks = Activity::default();
        if lock {
            tasks.occupied.insert(ids.id(w.units[0]));
        }
        let mut plan = w
            .offers
            .iter()
            .filter(|a| a["kind"] == "produce")
            .flat_map(|&a| vec![(160, Intent::Offered(a)); 8])
            .collect();
        self.state.plan(&t, &mut tasks, &mut plan);
        let orders = resolve(&w, plan);
        let sent = crate::execute::dispatched(&t, if send { &orders } else { &[] });
        self.state.submitted(&t, &sent);
        (orders, tasks)
    }
    fn play(&mut self, v: Value) -> Vec<String> {
        self.step(v, false, true).0
    }
}

#[test]
fn roles_and_deploy_fire_rules() {
    for code in ["E1", "GGI", "DESO"] {
        assert_eq!(Test::default().play(v(code, 0, true)), ["d0"], "{code}");
        assert!(Test::default().play(v(code, 0, false)).is_empty(), "{code}");
        let mut s = Test {
            book: book(&format!("[{code}]\nDeployFire=no")),
            ..Default::default()
        };
        assert!(s.play(v(code, 0, true)).is_empty(), "{code}");
    }
    let mut air = v("GGI", 0, true);
    air["enemies"] = json!([enemy("A", "aircraft", 18)]);
    assert_eq!(Test::default().play(air), ["d0"]);
    let mut wrong = v("GGI", 0, true);
    wrong["enemies"] = json!([enemy("I", "infantry", 14)]);
    assert!(Test::default().play(wrong).is_empty());
}

#[test]
fn one_toggle_then_release_once_and_confirm_mobility() {
    let mut s = Test::default();
    assert_eq!(s.play(v("GGI", 0, true)), ["d0"]);
    for i in 1..=3 {
        let (orders, a) = s.step(v("GGI", i, false), false, true);
        assert!(
            orders.is_empty() && a.occupied.len() == 1 && a.verified == 0,
            "i={i}"
        );
    }
    let mut empty = v("GGI", 4, false);
    empty["enemies"] = json!([]);
    assert_eq!(s.play(empty), ["d4"]);
    assert!(s.play(v("GGI", 5, false)).is_empty());
    let (orders, activity) = s.step(v("GGI", 6, true), false, true);
    assert!(orders.is_empty() && activity.occupied.is_empty());
    assert_eq!(activity.events, ["mobility_offer_returned"]);
    assert!(s.play(v("GGI", 7, true)).is_empty());
}

fn idle_guard(code: &str, tick: u32) -> Value {
    let mut obs = v(code, tick, false);
    obs["enemies"] = json!([]);
    let u = &mut obs["units"][0];
    u["mission"] = json!("Guard");
    u["deployed"] = json!(true);
    u["moving"] = json!(false);
    u["targetInRange"] = json!(false);
    u["canFireAtTarget"] = json!(false);
    obs
}

#[test]
fn idle_rifles_recover_after_losing_the_deployment_track() {
    for code in ["E1", "GGI"] {
        let mut s = Test::default();
        let (orders, tasks) = s.step(idle_guard(code, 0), false, true);
        assert_eq!(orders, ["d0"], "{code}");
        assert_eq!(tasks.events, ["release_claim"], "{code}");
        assert!(s.play(idle_guard(code, 1)).is_empty(), "{code} animation");
        let (_, tasks) = s.step(v(code, 2, true), false, true);
        assert_eq!(tasks.events, ["mobility_offer_returned"], "{code}");
        assert!(s.play(v(code, 3, true)).is_empty(), "{code} cooldown");
    }
}

#[test]
fn recovery_does_not_interrupt_an_order_or_toggle_on_missing_move_alone() {
    for case in [
        "animation",
        "unknown",
        "capture",
        "moving",
        "target",
        "fire",
        "near",
        "locked",
        "field",
        "no offer",
    ] {
        let mut obs = idle_guard(if case == "field" { "DESO" } else { "E1" }, 0);
        match case {
            "animation" => obs["units"][0]["deployed"] = json!(false),
            "unknown" => obs["units"][0]["deployed"] = Value::Null,
            "capture" => obs["units"][0]["mission"] = json!("Capture"),
            "moving" => obs["units"][0]["moving"] = json!(true),
            "target" => obs["units"][0]["targetInRange"] = json!(true),
            "fire" => obs["units"][0]["canFireAtTarget"] = json!(true),
            "near" => obs["enemies"] = json!([enemy("I", "infantry", 15)]),
            "no offer" => obs["actions"] = json!([]),
            _ => {}
        }
        assert!(
            Test::default()
                .step(obs, case == "locked", true)
                .0
                .is_empty(),
            "{case}"
        );
    }
}

#[test]
fn ordinary_crush_window_differs_by_posture() {
    for (code, x, should) in [
        ("E1", 14, false),
        ("GGI", 14, true),
        ("GGI", 12, false),
        ("GGI", 19, false),
    ] {
        let mut obs = v(code, 0, true);
        obs["enemies"] = json!([enemy("APOC", "vehicle", x)]);
        assert_eq!(!Test::default().play(obs).is_empty(), should, "{code} {x}");
    }
}

#[test]
fn riflemen_at_home_lie_down_before_the_tanks_are_on_them() {
    for (house, x, should) in [
        (Some(4), 14, true),
        (Some(4), 13, true),
        (Some(4), 12, false), // it would run him over
        (None, 14, false),    // in the open he keeps his legs
        (Some(60), 14, false),
    ] {
        let mut obs = v("E1", 0, true);
        obs["enemies"] = json!([enemy("APOC", "vehicle", x)]);
        if let Some(at) = house {
            obs["buildings"] = json!([{"id":"h","type":"HOUSE","x":at,"y":10,
                "category":"building","health":100}]);
        }
        assert_eq!(
            !Test::default().play(obs).is_empty(),
            should,
            "{house:?} {x}"
        );
    }
}

#[test]
fn crowd_and_field_counterexamples() {
    for k in [
        "friend", "ally", "ore", "base", "neutral", "few", "missing", "no-rad",
    ] {
        let mut obs = v("DESO", 0, true);
        let mut s = Test::default();
        match k {
            "friend" => obs["units"]
                .as_array_mut()
                .unwrap()
                .push(enemy("I", "infantry", 20)),
            "ally" => obs["allies"] = json!([enemy("I", "infantry", 20)]),
            "ore" => obs["terrain"][0]["kind"] = json!(5),
            "base" => obs["buildings"] = json!([enemy("BASE", "building", 20)]),
            "neutral" => obs["neutralBuildings"] = json!([enemy("BASE", "building", 20)]),
            "few" => obs["enemies"].as_array_mut().unwrap().truncate(2),
            "missing" => obs["allies"] = Value::Null,
            "no-rad" => s.book = book("[Zone]\nRadLevel=0"),
            _ => unreachable!(),
        }
        assert!(s.play(obs).is_empty(), "{k}");
    }
    let mut danger = v("GGI", 0, true);
    danger["units"]
        .as_array_mut()
        .unwrap()
        .push(enemy("I", "infantry", 16));
    assert!(Test::default().play(danger).is_empty());
}

const RAD_RULES: &str = "[Radiation]\nRadLevelMax=500\nRadLevelDelay=90\nRadDurationMultiple=1\nRadLevelFactor=0.2\nRadApplicationDelay=16\nRadSiteWarhead=Site\n[Site]\nRadiation=yes\nVerses=100%,100%,100%,50%,10%,10%,0%,0%,0%,100%,100%\n[Field]\nRadiation=yes\nVerses=100%,100%,100%,20%,10%,10%,0%,0%,0%,100%,100%\n[DESO]\nImmuneToRadiation=yes\nDeployedCrushable=no";

fn crowd(tick: u32, deployed: bool) -> Value {
    let mut obs = v("DESO", tick, !deployed);
    obs["units"][0]["deployed"] = json!(deployed);
    // At home only the crowd controller will propose a toggle.
    obs["buildings"] = json!([enemy("BASE", "building", 5)]);
    obs["enemies"]
        .as_array_mut()
        .unwrap()
        .push(enemy("I", "infantry", 15));
    obs["actions"].as_array_mut().unwrap().push(json!({
        "id":format!("beam{tick}"),"unit":format!("u{tick}"),"kind":"attack","target":"foe12"
    }));
    obs
}

impl Test {
    fn contest(
        &mut self,
        fronts: &mut crate::fronts::Commander,
        obs: Value,
    ) -> (bool, Option<Issued>) {
        let w = World::read(&obs).unwrap();
        self.map.update(&w);
        let ids = self.reg.advance(&w, &self.book);
        let intel = Intel::read(&w, &self.book, Default::default());
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            book: &self.book,
            map: &self.map,
            policy: Default::default(),
        };
        let id = ids.id(w.units[0]);
        let mut tasks = Activity::default();
        let mut plan = Vec::new();
        fronts.eruption(&t, &mut tasks, &mut plan);
        self.state.plan(&t, &mut tasks, &mut plan);
        let held = tasks.occupied.contains(&id);
        let report = crate::combat::Combat::default().plan(&t, &mut tasks, &mut plan);
        let orders = report.resolve(&w, plan);
        let sent = crate::execute::dispatched(&t, &orders);
        fronts.submitted(&t, &tasks, &sent);
        self.state.submitted(&t, &sent);
        (held, sent.get(&id).copied())
    }
}

#[test]
fn a_crowd_toggle_keeps_the_beam_out_of_the_animation_and_the_field() {
    let mut s = Test {
        book: book(RAD_RULES),
        ..Default::default()
    };
    let mut fronts = crate::fronts::Commander::default();
    assert_eq!(
        s.contest(&mut fronts, crowd(0, false)),
        (true, Some(Issued::Deploy))
    );
    for tick in 1..=7 {
        let mut obs = crowd(tick, tick >= 3);
        if tick == 2 {
            // A short walk to the deployment cell is allowed.
            obs["units"][0]["x"] = json!(11);
        }
        assert_eq!(s.contest(&mut fronts, obs), (true, None), "tick {tick}");
    }
    let mut clear = crowd(8, true);
    clear["enemies"] = json!([]);
    clear["actions"].as_array_mut().unwrap().truncate(1);
    assert_eq!(s.contest(&mut fronts, clear), (true, Some(Issued::Deploy)));
    let mut free = crowd(9, false);
    free["enemies"].as_array_mut().unwrap().truncate(1);
    assert_eq!(
        s.contest(&mut fronts, free),
        (true, None),
        "release must also finish"
    );
    let mut fields = Vec::new();
    s.state.mark_fields(160, &mut fields);
    assert!(
        fields
            .iter()
            .any(|h| h.center == Cell(10, 10) && h.age == 160)
    );
    fields.clear();
    s.state.mark_fields(516, &mut fields);
    assert!(fields.is_empty(), "release cannot start another field");
}

#[test]
fn a_lost_or_stale_field_order_does_not_lock_the_next_actor() {
    for case in ["no budget", "expired", "skipped", "replaced"] {
        let mut s = Test {
            book: book(RAD_RULES),
            ..Default::default()
        };
        let mut fronts = crate::fronts::Commander::default();
        let mut start = crowd(0, false);
        if case == "no budget" {
            start["maxOrdersPerStep"] = json!(0);
        }
        let receipt = s.contest(&mut fronts, start).1;
        if case == "no budget" {
            assert!(s.state.fields.is_empty());
        }
        assert_eq!(
            receipt,
            (case != "no budget").then_some(Issued::Deploy),
            "{case}"
        );
        let tick = match case {
            "expired" => {
                for i in 1..6 {
                    assert_eq!(
                        s.contest(&mut fronts, crowd(i, false)),
                        (true, None),
                        "{case} {i}"
                    );
                }
                6
            }
            "skipped" => 4,
            _ => 1,
        };
        let mut now = crowd(tick, false);
        if case == "replaced" {
            now["units"][0]["x"] = json!(40);
        }
        let (held, sent) = s.contest(&mut fronts, now);
        if case == "replaced" {
            assert!(!held, "{case}");
        } else {
            assert!(held, "{case}");
            assert_eq!(sent, Some(Issued::Deploy), "{case}");
        }
    }
}

#[test]
fn a_new_field_interrupts_incoming_infantry_without_stranding_immune_units() {
    let book = book(&format!("{RAD_RULES}\n[HARV]\nImmuneToRadiation=yes"));
    let mut posture = Posture::default();
    let mut fronts = crate::fronts::Commander::default();
    let mut reg = Registry::default();
    let mut map = Geography::default();
    for (tick, blocked) in [(0, true), (1, true), (2, true), (32, false)] {
        let mut obs = crowd(tick, false);
        obs["maxOrdersPerStep"] = json!(12);
        if tick > 0 {
            obs["enemies"] = json!([]);
            obs["actions"] = json!([]);
        }
        for (name, code, category, x) in [
            ("line", "E1", "infantry", 24),
            ("miner", "HARV", "vehicle", 25),
            ("spare", "DESO", "infantry", 32),
            ("wing", "E1", "infantry", 27),
        ] {
            obs["units"].as_array_mut().unwrap().push(json!({
                "id":format!("{name}{tick}"),"type":code,"category":category,"x":x,"y":10,
                "health":100,"mission":"Move","moving":name=="line","destinationX":6,"destinationY":10,
                "capabilities":["march","stop","attack_move_target"]
            }));
        }
        if tick == 0 {
            let wing = &mut obs["units"][4];
            wing["mission"] = json!("Attack");
            wing["moving"] = json!(true);
            wing["target"] = json!("foe12");
            wing["targetInRange"] = json!(false);
        }
        let w = World::read(&obs).unwrap();
        map.update(&w);
        let ids = reg.advance(&w, &book);
        let mut intel = Intel::read(&w, &book, Default::default());
        if tick == 2 {
            intel.knowledge.hazards.push(crate::memory::Hazard {
                center: Cell(10, 10),
                reach: 4,
                age: 0,
                visible: false,
            });
        }
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            book: &book,
            map: &map,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        posture.mark_fields(w.frame, &mut a.radiation);
        let mut plan = Vec::new();
        fronts.eruption(&t, &mut a, &mut plan);
        let line = w.units[1];
        a.daring.insert(ids.id(line));
        for &u in &w.units[1..] {
            plan.push((150, Intent::Route(u, Cell(6, 10), false)));
        }
        if tick == 0 {
            plan.push((
                171,
                Intent::Interact(line, "attack_move_target", w.targets["foe12"]),
            ));
        }
        crate::watch::screen(&t, &mut a, &mut plan);
        let sent = crate::execute::dispatched(&t, &resolve(&w, plan));
        let cmd = |i: usize| sent.get(&ids.id(w.units[i])).copied();
        if tick == 0 {
            assert_eq!(cmd(0), Some(Issued::Deploy));
        }
        let march = Some(Issued::March(Cell(6, 10), false));
        assert_eq!(
            cmd(1),
            if blocked { Some(Issued::Stop) } else { march },
            "line {tick}"
        );
        let wing = match tick {
            0 => Some(Issued::Stop),
            1 | 2 => None,
            _ => march,
        };
        assert_eq!(cmd(4), wing, "wing {tick}");
        for i in [2, 3] {
            assert_eq!(
                cmd(i),
                if tick == 2 { None } else { march },
                "immune {i} {tick}"
            );
        }
        fronts.submitted(&t, &a, &sent);
        posture.submitted(&t, &sent);
    }
}

#[test]
fn observed_field_position_allows_an_exit_or_a_shot_but_not_a_return() {
    let book = book(RAD_RULES);
    let mut obs = crowd(1, true);
    obs["units"][0]["x"] = json!(12);
    obs["units"].as_array_mut().unwrap().push(json!({
        "id":"guard","type":"E1","category":"infantry","x":18,"y":10,"health":100,
        "capabilities":["march","attack_move_target","stop"],"mission":"Move",
        "moving":true,"destinationX":11,"destinationY":10
    }));
    let w = World::read(&obs).unwrap();
    let mut map = Geography::default();
    map.update(&w);
    let ids = Registry::default().advance(&w, &book);
    let intel = Intel::read(&w, &book, Default::default());
    let t = Turn {
        w: &w,
        ids: &ids,
        book: &book,
        map: &map,
        intel: &intel,
        policy: Default::default(),
    };
    let mut a = Activity::default();
    crate::fronts::Commander::default().eruption(&t, &mut a, &mut Vec::new());
    assert!(a.radiation.iter().any(|h| h.center == Cell(12, 10)));
    let u = w.units[1];
    for (intent, expected) in [
        (
            Intent::Route(u, Cell(25, 10), false),
            Issued::March(Cell(25, 10), false),
        ),
        (Intent::Route(u, Cell(0, 10), false), Issued::Stop),
        (
            Intent::Interact(u, "attack_move_target", w.targets["foe15"]),
            Issued::Fire(Some(Cell(15, 10))),
        ),
    ] {
        let mut plan = vec![(150, intent)];
        crate::watch::screen(&t, &mut a, &mut plan);
        let sent = crate::execute::dispatched(&t, &resolve(&w, plan));
        assert_eq!(sent.get(&ids.id(u)), Some(&expected), "{expected:?}");
    }
}

#[test]
fn deployed_field_accounts_for_persistent_damage_friendly_immunity_and_rereading_the_rules() {
    for (case, change, active) in [
        ("heavy column", "", true),
        (
            "slow pulses",
            "\n[Radiation]\nRadApplicationDelay=120",
            false,
        ),
        ("immune vehicles", "\n[APOC]\nImmuneToRadiation=yes", false),
        (
            "zero versus",
            "\n[Site]\nVerses=1,1,1,1,1,0,0,0,0,1,1",
            false,
        ),
        (
            "missing site",
            "\n[Radiation]\nRadSiteWarhead=Absent",
            false,
        ),
        ("vulnerable escort", "\n[DESO]\nImmuneToRadiation=no", false),
        ("changed blast", "\n[Field]\nRadiation=no", false),
        ("friendly in field", "", false),
        ("outside field", "", true),
        ("no value", "\n[Radiation]\nRadLevelFactor=0", false),
        ("danger", "", false),
    ] {
        let mut s = Test {
            book: book(&format!("{RAD_RULES}{change}")),
            ..Default::default()
        };
        let mut obs = v("DESO", 0, true);
        let mut escort = enemy("DESO", "infantry", 7);
        escort["id"] = json!("partner");
        obs["units"].as_array_mut().unwrap().push(escort);
        if matches!(case, "friendly in field" | "outside field") {
            obs["units"].as_array_mut().unwrap().push(enemy(
                "I",
                "infantry",
                if active { 22 } else { 20 },
            ));
        }
        obs["enemies"] = json!([
            enemy("APOC", "vehicle", if case == "danger" { 11 } else { 12 }),
            enemy("APOC", "vehicle", 13),
            enemy("APOC", "vehicle", 14)
        ]);
        if case == "danger" {
            s.book = book(&format!("{RAD_RULES}\n[DESO]\nCrushable=yes"));
        }
        assert_eq!(s.play(obs) == ["d0"], active, "{case}");
    }
}

#[test]
fn broken_observations_no_repeat_or_stale_toggle() {
    let mut s = Test::default();
    assert_eq!(s.play(v("E1", 0, true)), ["d0"]);
    assert!(s.play(v("E1", 1, true)).is_empty());
    let (_, a) = s.step(v("E1", 2, true), false, true);
    assert_eq!(a.events, ["deploy_unconfirmed"]);
    assert!(s.play(v("E1", 3, true)).is_empty());
    assert!(s.play(v("E1", 18, false)).is_empty());
    assert_eq!(s.play(v("E1", 19, true)), ["d19"]);
    let mut gone = v("E1", 20, true);
    gone["units"] = json!([]);
    gone["actions"] = json!([]);
    let (_, a) = s.step(gone, false, true);
    assert_eq!(a.events, ["posture_lost"]);
    assert!(s.state.states.is_empty());
}

#[test]
fn zero_budget_lost_budget_and_conflict() {
    let mut s = Test::default();
    let mut blocked = v("E1", 0, true);
    blocked["maxOrdersPerStep"] = json!(0);
    assert!(s.play(blocked).is_empty());
    assert!(s.step(v("E1", 1, true), true, true).0.is_empty());
    assert_eq!(s.step(v("E1", 2, true), false, false).0, ["d2"]);
    assert!(s.state.states.is_empty());
    assert_eq!(s.play(v("E1", 3, true)), ["d3"]);
    let (orders, tasks) = s.step(v("E1", 4, false), true, true);
    assert!(orders.is_empty());
    assert_eq!(tasks.events, ["posture_interrupted"]);
}

fn low(i: u32, hp: i32, rank: i32) -> Value {
    let mut obs = v("E1", i, true);
    obs["units"][0]["health"] = json!(hp);
    obs["units"][0]["veterancy"] = json!(rank);
    obs["enemies"] = json!([enemy("APOC", "vehicle", 16)]);
    obs
}

#[test]
fn retreat_only_improves_exposure_and_does_not_compete_with_service() {
    for (hp, rank, lock, expect) in [
        (18, 0, false, true),
        (19, 0, false, false),
        (50, 3, false, true),
        (51, 3, false, false),
        (30, 1, true, false),
    ] {
        let (orders, _) = Test::default().step(low(0, hp, rank), lock, true);
        assert_eq!(orders == ["m0"], expect, "{hp} {rank} {lock}");
    }
    let mut unsafe_goal = low(0, 15, 3);
    unsafe_goal["actions"][1]["x"] = json!(11);
    unsafe_goal["terrain"][0]["x"] = json!(11);
    assert!(Test::default().play(unsafe_goal).is_empty());
}

#[test]
fn saving_a_veteran_or_deploying_can_displace_lower_priority_duplicate_bids() {
    for (mut obs, expected) in [(low(0, 45, 3), "m0"), (v("E1", 0, true), "d0")] {
        obs["maxOrdersPerStep"] = json!(1);
        obs["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"p","kind":"produce","category":"infantry","type":"E1"}));
        assert_eq!(Test::default().play(obs), [expected]);
    }
}

#[test]
fn preserve_observe_then_rejoin_and_release() {
    let mut s = Test::default();
    assert_eq!(s.play(low(0, 45, 3)), ["m0"]);
    for i in 1..=2 {
        let mut obs = low(i, 45, 3);
        obs["units"][0]["x"] = json!(9);
        obs["units"]
            .as_array_mut()
            .unwrap()
            .push(enemy("I", "infantry", 5));
        obs["enemies"] = json!([]);
        obs["actions"][1]["x"] = json!(8);
        obs["terrain"][0]["x"] = json!(8);
        let (orders, a) = s.step(obs, false, true);
        if i == 1 {
            assert!(orders.is_empty() && a.occupied.len() == 1);
            assert_eq!(a.events, ["preserve_moved"]);
        } else {
            assert_eq!(orders, ["m2"]);
            assert_eq!(a.events, ["rejoin_claim"]);
        }
    }
    assert!(s.play(low(3, 45, 3)).is_empty());
}

#[test]
fn armor_clears_an_economic_radiation_field_before_deploy_and_can_cancel() {
    for (case, lock, allow) in [
        ("open", false, true),
        ("busy", true, false),
        ("blocked", false, false),
        ("aborted", false, true),
    ] {
        let mut s = Test {
            book: book(RAD_RULES),
            ..Default::default()
        };
        let scene = |i: u32, x: i32| {
            let mut obs = v("DESO", i, true);
            obs["enemies"] = json!([
                enemy("APOC", "vehicle", 12),
                enemy("APOC", "vehicle", 13),
                enemy("APOC", "vehicle", 14)
            ]);
            obs["units"].as_array_mut().unwrap().push(
                json!({"id":"tank","type":"APOC","category":"vehicle","health":90,"x":x,"y":10}),
            );
            obs["exploredTerrain"] = json!([{"x":16,"y":10,"cells":"ggggggggg"}]);
            if case != "blocked" {
                obs["actions"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":"exit","unit":"tank","kind":"move","x":22,"y":10}));
            }
            obs
        };
        let (orders, _) = s.step(scene(0, 19), lock, true);
        assert_eq!(orders == ["exit"], allow, "{case}");
        if !allow {
            assert!(orders.is_empty());
            continue;
        }
        let mut after = scene(1, 22);
        if case == "aborted" {
            after["enemies"] = json!([]);
        }
        let (orders, tasks) = s.step(after, false, true);
        assert_eq!(orders == ["d1"], case != "aborted", "{case}");
        assert_eq!(tasks.radiation.is_empty(), case == "aborted", "{case}");
        let mut hazards = vec![];
        s.state.mark_fields(32, &mut hazards);
        assert_eq!(
            hazards.iter().any(|h| h.contains(Cell(10, 10))),
            case != "aborted"
        );
        hazards.clear();
        s.state.mark_fields(516, &mut hazards);
        assert!(hazards.is_empty());
    }
}

fn injuries(case: &str) -> Option<Value> {
    let extra = match case {
        "immune" => "\n[E1]\nImmuneToRadiation=yes",
        "no field" => "\n[Zone]\nRadLevel=0",
        "no rule" => "\n[Radiation]\nRadSiteWarhead=Missing",
        _ => "",
    };
    let book = book(&format!("{RAD_RULES}\n[E1]\nArmor=none{extra}"));
    let scene = |i| {
        let mut view = v("E1", i, true);
        let mut peer = enemy("E1", "infantry", if case == "outside" { 2 } else { 6 });
        peer["id"] = json!(format!("other{i}"));
        view["units"].as_array_mut().unwrap().push(peer);
        view["enemies"] = json!([enemy("DESO", "infantry", 14)]);
        view
    };
    let before = scene(0);
    let mut now = scene(if case == "skipped" { 2 } else { 1 });
    now["units"][0]["health"] = json!(70);
    now["units"][1]["health"] = json!(85);
    match case {
        "ordinary gun" => now["enemies"] = json!([enemy("E1", "infantry", 14)]),
        "lost" => now["enemies"] = json!([]),
        "one" => now["units"][1]["health"] = json!(100),
        "missing" => now["units"][1]["health"] = Value::Null,
        "off" => now["enemies"][0]["deployed"] = json!(false),
        "on" => now["enemies"][0]["deployed"] = json!(true),
        "quiet" => now["enemyProjectiles"] = json!([]),
        "shell" => now["enemyProjectiles"] = json!([{"x":2560,"y":2560,"z":0}]),
        _ => {}
    }
    let mut reg = Registry::default();
    reg.advance(&World::read(&before).unwrap(), &book);
    let w = World::read(&now).unwrap();
    let ids = reg.advance(&w, &book);
    let mut map = Geography::default();
    map.update(&w);
    let intel = Intel::read(&w, &book, Default::default());
    let t = Turn {
        w: &w,
        ids: &ids,
        intel: &intel,
        book: &book,
        map: &map,
        policy: Default::default(),
    };
    let mut tasks = Activity::default();
    let first = t.ids.id(w.units[0]);
    tasks.occupied.insert(first);
    tasks.authors.insert(first, "combat");
    let orders = Dispatch::from([(first, Issued::Guard)]);
    let report = field_audit(&t, &tasks, &orders);
    assert!(tasks.occupied.contains(&first) && orders[&first] == Issued::Guard);
    assert!(tasks.events.is_empty() && intel.knowledge.hazards.is_empty());
    report
}

#[test]
fn field_audit_reports_coincident_injuries_without_claiming_a_source_or_actor() {
    for (case, bit) in [
        ("absent", Value::Null),
        ("off", json!(false)),
        ("on", json!(true)),
        ("shell", Value::Null),
        ("quiet", Value::Null),
    ] {
        let report = injuries(case).unwrap_or_else(|| panic!("{case}"));
        assert_eq!(report["deployed"], bit, "{case}");
        let rows = report["injuries"].as_array().unwrap();
        assert_eq!(rows.len(), 2, "{case}");
        assert_eq!(rows[0]["hp"], json!([100, 70]), "{case}");
        assert_eq!(rows[0]["orderOwner"], "combat", "{case}");
        assert_eq!(rows[0]["issued"], "Guard", "{case}");
        assert_eq!(rows[0]["low"], false, "{case}");
        let nearby = match case {
            "shell" => json!(1),
            "quiet" => json!(0),
            _ => Value::Null,
        };
        assert_eq!(rows[0]["projectiles"], nearby, "{case}");
    }
    for case in [
        "ordinary gun",
        "one",
        "missing",
        "lost",
        "outside",
        "immune",
        "no field",
        "no rule",
        "skipped",
    ] {
        assert!(injuries(case).is_none(), "{case}");
    }
}
