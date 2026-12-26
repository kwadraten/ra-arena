use super::*;
use crate::{
    execute,
    geography::Geography,
    options::{Options, Policy},
    tracking::Registry,
};
use serde_json::{Value, json};

const RULES: &str = "[General]\nBuildupTime=.06\n[VehicleTypes]\n0=CMIN\n1=HARV\n[BuildingTypes]\n0=GAREFN\n1=NAREFN\n[CMIN]\nTeleporter=yes\nSpeed=4\nStorage=20\nHarvester=yes\nDock=NAREFN,GAREFN\n[HARV]\nSpeed=4\nStorage=40\nHarvester=yes\nDock=NAREFN,GAREFN\n[GAREFN]\nDockUnload=yes\nNumberOfDocks=1\nFreeUnit=CMIN\n[NAREFN]\nDockUnload=yes\nNumberOfDocks=1\nFreeUnit=HARV\n";
struct Trial {
    inv: Investment,
    production: crate::production::Production,
    bank: [i32; 8],
    map: Geography,
    ids: Registry,
    book: crate::rules::Book,
    v: Value,
    policy: Policy,
}
impl Trial {
    fn new(unit: &str, depot: &str) -> Self {
        let v = json!({"tick":0,"frame":0,"maxOrdersPerStep":4,"rally":[8,9],"terrain":[
 {"x":57,"y":84,"kind":0},{"x":60,"y":85,"kind":0}],"enemies":[],"neutralBuildings":[],
 "economy":{"credits":540,"powerOutput":300,"powerDrain":150},
 "buildings":[{"id":"ref","x":57,"y":84,"type":depot,"category":"building","health":100}],
 "units":[{"id":"one","type":unit,"x":59,"y":90,"category":"vehicle","cargo":1,"health":100,"capabilities":["enter"]}],
 "production":[],"actions":[]});
        Self {
            v,
            book: crate::rules::tests::compile(RULES),
            inv: Investment::default(),
            production: Default::default(),
            bank: [0; 8],
            ids: Registry::default(),
            map: Geography::default(),
            policy: Policy::default(),
        }
    }
    fn step(&mut self, now: u32, cargo: i32) -> (Vec<String>, Activity) {
        self.v["frame"] = now.into();
        self.v["tick"] = (now / 16).into();
        self.v["units"][0]["cargo"] = cargo.into();
        let w = World::read(&self.v).unwrap();
        let ids = self.ids.advance(&w, &self.book);
        self.map.update(&w);
        let intel = Intel::read(&w, &self.book, self.policy);
        let t = Turn {
            w: &w,
            book: &self.book,
            ids: &ids,
            map: &self.map,
            intel: &intel,
            policy: self.policy,
        };
        let mut a = Activity::default();
        let mut plan = Vec::new();
        self.production.observe(&t);
        self.bank = self.production.schedule_bank(&t, 0, false);
        self.inv.safety.plan(&t, &mut a, &mut plan);
        self.inv.distribute(&t, &mut a, &mut plan);
        let orders = execute::resolve(&w, plan);
        self.inv.submitted(&t, &orders);
        self.inv
            .mining_receipts(&t, &execute::dispatched(&t, &orders));
        (orders, a)
    }
    fn prime(&mut self, cap: i32) {
        for f in (16..=208).step_by(16) {
            assert!(self.step(f, cap - 1).0.is_empty());
        }
    }
}
#[test]
fn two_real_families_get_one_first_full_request_and_confirmation_in_separate_turns() {
    for (unit, depot, n) in [("CMIN", "GAREFN", 20), ("HARV", "NAREFN", 40)] {
        let mut s = Trial::new(unit, depot);
        s.prime(n);
        s.v["units"][0]["id"] = "fresh".into();
        s.v["buildings"][0]["id"] = "current".into();
        let (orders, a) = s.step(224, n);
        assert_eq!(orders, ["r:14:enter:fresh:current"], "{unit}");
        assert!(!a.events.contains(&"miner_emptied"));
        for f in (240..=544).step_by(16) {
            assert!(s.step(f, n).0.is_empty(), "{unit} {f}");
        }
        let (orders, a) = s.step(560, 0);
        assert!(orders.is_empty() && a.events.contains(&"miner_emptied"));
        assert!(s.step(576, n - 1).0.is_empty());
        assert_eq!(s.step(592, n).0.len(), 1);
    }
}
#[test]
fn parsed_storage_and_free_unit_pairing_replace_the_fixed_capacity_table() {
    let mut s = Trial::new("CMIN", "GAREFN");
    s.book = crate::rules::tests::compile(&RULES.replace("Storage=20", "Storage=30"));
    s.prime(30);
    s.v["units"][0]["id"] = "fresh".into();
    s.v["buildings"][0]["id"] = "current".into();
    assert_eq!(s.step(224, 30).0, ["r:14:enter:fresh:current"]);

    let mut wrong = Trial::new("CMIN", "GAREFN");
    wrong.book = crate::rules::tests::compile(&RULES.replace("FreeUnit=CMIN", "FreeUnit=HARV"));
    for f in (16..=208).step_by(16) {
        assert!(wrong.step(f, 19).0.is_empty(), "{f}");
    }
    assert!(wrong.step(224, 20).0.is_empty());
}
#[test]
fn missed_deadline_ambiguous_reservation_or_unavailable_pad_use_automatic_service() {
    for case in [
        "occupied",
        "remote",
        "budget",
        "late",
        "relocated",
        "shroud",
        "tree",
        "arrived",
        "wrong",
        "missing",
        "disabled",
        "mod",
        "power",
        "hurt",
        "jump",
        "ability",
    ] {
        let mut s = Trial::new("CMIN", "GAREFN");
        if case != "late" {
            s.prime(20)
        }
        match case {
            "occupied" => s.v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"other","category":"vehicle","type":"MTNK","x":60,"y":85})),
            "remote" => s.v["units"].as_array_mut().unwrap().push(
                json!({"id":"other","category":"vehicle","type":"CMIN","cargo":0,"x":33,"y":18}),
            ),
            "budget" => s.v["maxOrdersPerStep"] = 0.into(),
            "late" => {}
            "relocated" => s.v["buildings"][0]["x"] = 58.into(),
            "tree" => s.v["terrain"][1]["object"] = "TREE01".into(),
            "shroud" => s.v["terrain"] = json!([]),
            "arrived" => s.v["units"][0]["y"] = 85.into(),
            "wrong" => s.v["buildings"][0]["type"] = "NAREFN".into(),
            "missing" => {
                s.v["units"][0]["cargo"] = Value::Null;
                s.inv.miners.clear();
            }
            "disabled" => {
                s.policy = Options::parse(["--ablate".into(), "unload".into()])
                    .unwrap()
                    .policy
            }
            "mod" => {
                s.book = crate::rules::tests::compile(
                    &RULES.replace("Dock=NAREFN,GAREFN", "Dock=NAREFN"),
                )
            }
            "power" => s.v["economy"]["powerOutput"] = 0.into(),
            "hurt" => s.v["buildings"][0]["health"] = 75.into(),
            "ability" => s.v["units"][0]["capabilities"] = json!([]),
            "jump" => {}
            _ => unreachable!(),
        }
        let f = if case == "jump" { 272 } else { 224 };
        assert!(s.step(f, 20).0.is_empty(), "{case}");
        s.v["maxOrdersPerStep"] = 1.into();
        assert!(
            s.step(f + 16, 20).0.is_empty(),
            "{case} must not execute late"
        );
    }
}

#[test]
fn incoming_load_changes_only_later_search_dates_and_expires_without_payment() {
    let mut s = Trial::new("CMIN", "GAREFN");
    s.prime(20);
    assert_eq!(s.bank, [540; 8]);
    s.step(224, 20);
    assert_eq!(s.bank, [540, 540, 915, 915, 915, 915, 915, 915]);
    s.step(240, 20);
    assert_eq!(s.bank[1], 540);
    for f in (256..=480).step_by(16) {
        s.step(f, 20);
    }
    assert_eq!(s.bank, [540; 8], "no progress, no credit");
    s.v["economy"]["credits"] = 1040.into();
    s.step(496, 0);
    assert_eq!(s.bank, [1040; 8], "one observed deposit, no second payment");
}
#[test]
fn disabled_interrupted_or_contested_returns_do_not_pay_the_beam() {
    for case in [
        "partial", "tree", "other", "lost", "jump", "unknown", "blocked", "changed", "disabled",
    ] {
        let mut s = Trial::new("CMIN", "GAREFN");
        s.prime(20);
        let (mut f, mut n) = (224, 20);
        match case {
            "partial" => n = 19,
            "tree" => s.v["terrain"][1]["object"] = "TREE01".into(),
            "other" => s.v["units"].as_array_mut().unwrap().push(
                json!({"id":"rival","x":60,"y":85,"category":"vehicle","type":"HARV","cargo":40}),
            ),
            "lost" => s.v["buildings"] = json!([]),
            "jump" => f = 304,
            "unknown" => s.v["terrain"] = json!([]),
            "blocked" => s.v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"ally","x":60,"y":85,"category":"vehicle","type":"MTNK"})),
            "changed" => {
                s.book =
                    crate::rules::tests::compile(&RULES.replace("Teleporter=yes", "Teleporter=no"))
            }
            "disabled" => {
                s.policy = Options::parse(["--ablate".into(), "haul".into()])
                    .unwrap()
                    .policy
            }
            _ => unreachable!(),
        }
        s.step(f, n);
        assert_eq!(s.bank, [540; 8], "{case}");
    }
}
#[test]
fn ordinary_truck_needs_motion_and_a_clear_path_and_is_not_a_teleporter() {
    for blocked in [false, true] {
        let mut s = Trial::new("HARV", "NAREFN");
        s.v["units"][0]["x"] = 60.into();
        for y in 86..=90 {
            s.v["terrain"]
                .as_array_mut()
                .unwrap()
                .push(json!({"x":60,"y":y,"kind":0}));
        }
        if blocked {
            s.v["terrain"][3]["object"] = "TREE01".into();
        }
        s.prime(40);
        s.step(224, 40);
        assert_eq!(s.bank, [540; 8], "not yet moving");
        s.v["units"][0]["y"] = 89.into();
        s.step(240, 40);
        let late = if blocked { 540 } else { 1290 };
        assert_eq!(s.bank, [540, 540, 540, 540, late, late, late, late]);
    }
}

#[test]
fn inbound_and_past_receipts_are_competing_estimates_of_one_stream() {
    let mut s = Trial::new("CMIN", "GAREFN");
    for f in (16..=304).step_by(16) {
        s.v["economy"]["credits"] =
            (540 + if f >= 128 { 160 } else { 0 } + if f >= 256 { 160 } else { 0 }).into();
        s.step(f, if f == 304 { 20 } else { 19 });
    }
    // Two 160 receipts in 288 frames discounted to half-rate. At 192
    // the truck dominates, at 768 the historical projection dominates.
    assert_eq!(s.bank[2], 860 + 375);
    assert_eq!(s.bank[4], 860 + 426);
}
fn incursion(unit: &str, depot: &str, damage: i32) -> Trial {
    let mut s = Trial::new(unit, depot);
    s.book = crate::rules::tests::compile(&format!(
        "{RULES}\n[VehicleTypes]\n2=HTNK\n[{unit}]\nStrength=900\nArmor=medium\n[HTNK]\nStrength=400\nCost=900\nSpeed=6\nPrimary=Gun\n[Gun]\nDamage={damage}\nROF=50\nRange=6\nProjectile=Bullet\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n"
    ));
    s.v["exploredTerrain"] = json!([]);
    s.v["units"][0]["x"] = 32.into();
    s.v["units"][0]["y"] = 85.into();
    s.v["units"][0]["capabilities"] = json!(["march", "enter"]);
    s.v["enemies"] = json!([{"id":"t","type":"HTNK","category":"vehicle","x":27,"y":85,"health":100,"owner":"p2"}]);
    for (x, y) in [(63, 85), (60, 88), (60, 82), (57, 88)] {
        s.v["terrain"]
            .as_array_mut()
            .unwrap()
            .push(json!({"x":x,"y":y,"kind":0}));
    }
    s
}
#[test]
fn mineral_convoy_only_counts_observed_separation_and_subsequent_cargo_change() {
    let mut s = incursion("HARV", "NAREFN", 140);
    s.v["maxOrdersPerStep"] = 0.into();
    let (o, a) = s.step(0, 21);
    assert!(o.is_empty() && a.events.contains(&"miner_at_risk"));
    assert!(s.inv.safety.unsafe_field(Cell(32, 85)));
    s.v["maxOrdersPerStep"] = 4.into();
    s.v["units"][0]["id"] = "fresh".into();
    let (o, a) = s.step(16, 21);
    assert_eq!(o.len(), 1);
    assert!(o[0].starts_with("r:1:march:fresh:"));
    assert_eq!(a.breaking.len(), 1);
    assert!(s.step(32, 21).0.is_empty());
    s.v["enemies"] = json!([]);
    for i in 1..=8 {
        s.v["units"][0]["x"] = (32 + i).into();
        let (_, a) = s.step(32 + i * 16, 21);
        assert_eq!(a.events.contains(&"miner_disengaged"), i == 8);
    }
    assert!(s.step(176, 21).1.occupied.is_empty());
    assert!(
        s.step(192, 22)
            .1
            .events
            .contains(&"miner_cargo_changed_after_escape")
    );
    assert!(
        !s.step(208, 23)
            .1
            .events
            .contains(&"miner_cargo_changed_after_escape")
    );
    s.step(800, 23);
    assert!(!s.inv.safety.unsafe_field(Cell(32, 85)));
}
#[test]
fn full_warp_return_and_light_damage_do_not_force_a_panic_move() {
    for (code, depot, cargo, damage) in [("CMIN", "GAREFN", 20, 140), ("HARV", "NAREFN", 17, 4)] {
        let mut s = incursion(code, depot, damage);
        let (o, a) = s.step(0, cargo);
        assert!(o.is_empty() && a.breaking.is_empty(), "{code}");
    }
}
#[test]
fn a_closed_or_threatened_depot_and_an_ablated_run_do_not_claim_an_escape() {
    for case in ["incompatible", "danger", "disabled", "lost"] {
        let mut s = incursion("HARV", "NAREFN", 140);
        match case {
            "incompatible" => s.v["buildings"][0]["type"] = "YAREFN".into(),
            "danger" => s.v["enemies"].as_array_mut().unwrap().push(
                json!({"id":"other","type":"HTNK","category":"vehicle","x":59,"y":88,"owner":"p2"}),
            ),
            "disabled" => {
                s.policy = Options::parse(["--ablate", "miner-safety"].map(Into::into))
                    .unwrap()
                    .policy
            }
            "lost" => {
                assert_eq!(s.step(0, 15).0.len(), 1);
                s.v["units"][0]["capabilities"] = json!([]);
            }
            _ => unreachable!(),
        }
        let (o, a) = s.step(16, 15);
        assert!(o.is_empty() && a.breaking.is_empty(), "{case}");
        assert!(!a.events.contains(&"miner_disengaged"));
    }
}

fn stranded() -> Trial {
    let mut s = incursion("HARV", "NAREFN", 140);
    assert_eq!(s.step(0, 24).0.len(), 1);
    s.v["enemies"] = json!([]);
    for i in 1..=8 {
        s.v["units"][0]["x"] = (32 + i).into();
        let (_, a) = s.step(i * 16, 24);
        assert_eq!(a.events.contains(&"miner_disengaged"), i == 8);
    }
    for f in (144..256).step_by(16) {
        assert!(s.step(f, 24).0.is_empty());
    }
    s.v["terrain"].as_array_mut().unwrap().extend([
        json!({"x":37,"y":85,"kind":5,"gems":true}),
        json!({"x":45,"y":85,"kind":5}),
        json!({"x":44,"y":85,"kind":0}),
    ]);
    s.v["actions"] = json!([
        {"id":"unsafe","kind":"harvest","unit":"one","x":37,"y":85},
        {"id":"safe","kind":"harvest","unit":"one","x":45,"y":85}]);
    s
}

#[test]
fn interrupted_partial_load_can_resume_then_deliver_exactly_once() {
    let mut s = stranded();
    s.v["maxOrdersPerStep"] = 0.into();
    let (o, a) = s.step(256, 24);
    assert!(o.is_empty() && a.events.contains(&"miner_restart_offer"));
    s.v["maxOrdersPerStep"] = 4.into();
    let (o, a) = s.step(320, 24);
    assert_eq!(o, ["safe"]);
    assert!(!a.events.contains(&"miner_loading_again"));
    assert!(s.step(384, 24).0.is_empty());
    let (o, a) = s.step(400, 25);
    assert!(o.is_empty() && a.events.contains(&"miner_loading_again"));
    let (_, a) = s.step(416, 26);
    assert!(!a.events.contains(&"miner_loading_again"));
    assert!(
        s.step(432, 0)
            .1
            .events
            .contains(&"miner_unloaded_after_retreat")
    );
    assert!(
        !s.step(448, 0)
            .1
            .events
            .contains(&"miner_unloaded_after_retreat")
    );
}

#[test]
fn no_local_interaction_approaches_safe_ore_once_without_fabricating_entry() {
    let mut s = stranded();
    s.v["actions"] = json!([]);
    let (o, a) = s.step(256, 24);
    assert!(a.events.contains(&"miner_rejoin_approach"));
    assert_eq!(o, ["r:16:march:one:44:85"]);
    assert!(s.step(320, 24).0.is_empty());
}

#[test]
fn no_route_into_an_alarm_no_order_to_a_fresh_or_unmatched_truck() {
    for state in ["alarm", "lost", "incompatible", "disabled"] {
        let mut s = stranded();
        match state {
            "alarm" => s.v["terrain"]
                .as_array_mut()
                .unwrap()
                .retain(|p| p["x"] != 45),
            "lost" => s.v["units"][0]["capabilities"] = json!([]),
            "incompatible" => s.v["buildings"][0]["type"] = "YAREFN".into(),
            _ => {
                s.policy = Options::parse(["--ablate", "miner-restart"].map(Into::into))
                    .unwrap()
                    .policy
            }
        }
        assert!(s.step(256, 24).0.is_empty(), "{state}");
    }
}

fn dry_worker() -> Trial {
    let mut s = incursion("HARV", "NAREFN", 140);
    s.v["enemies"] = json!([]);
    s.v["units"][0]["x"] = 40.into();
    s.v["terrain"].as_array_mut().unwrap().extend([
        json!({"x":45,"y":85,"kind":5}),
        json!({"x":44,"y":85,"kind":0}),
    ]);
    for f in (0..384).step_by(16) {
        assert!(s.step(f, 0).0.is_empty(), "premature from {f}");
    }
    s
}

#[test]
fn empty_stationary_miner_approaches_with_no_offer_then_accepts_the_real_harvest() {
    let mut s = dry_worker();
    s.v["maxOrdersPerStep"] = 0.into();
    let (orders, activity) = s.step(384, 0);
    assert!(orders.is_empty() && activity.events.contains(&"miner_empty_retry"));
    s.v["maxOrdersPerStep"] = 4.into();
    for f in (400..448).step_by(16) {
        assert!(s.step(f, 0).0.is_empty());
    }
    let (orders, activity) = s.step(448, 0);
    assert!(activity.events.contains(&"miner_rejoin_approach"));
    assert_eq!(orders, ["r:28:march:one:44:85"]);
    for f in (464..640).step_by(16) {
        s.v["units"][0]["x"] = json!((40 + (f - 448) / 32).min(44));
        assert!(s.step(f, 0).0.is_empty(), "{f}");
    }
    s.v["actions"] = json!([{"id":"now","kind":"harvest","unit":"one","x":45,"y":85}]);
    let (orders, activity) = s.step(640, 0);
    assert_eq!(orders, ["now"]);
    assert!(!activity.events.contains(&"miner_empty_retry"));
    assert!(s.step(656, 1).0.is_empty());
    assert!(s.step(672, 2).0.is_empty());
}

#[test]
fn empty_miner_needs_a_continuous_stop_and_a_safe_destination() {
    for why in [
        "gap", "motion", "mined", "gone", "no_dock", "disabled", "claimed", "threat",
    ] {
        let mut s = dry_worker();
        let mut now = 384;
        match why {
            "motion"=>s.v["units"][0]["x"]=41.into(),
            "gap"=>now=448,
            "gone"=>s.v["terrain"].as_array_mut().unwrap().retain(|q|q["x"]!=45),
            "no_dock"=>s.v["buildings"]=json!([]),
            "disabled"=>s.policy=Options::parse(["--ablate","empty-miner"].map(Into::into)).unwrap().policy,
            "claimed"=>s.v["units"].as_array_mut().unwrap().push(json!({"id":"two","x":45,"y":85,"type":"HARV","category":"vehicle","cargo":1,"health":100})),
            "threat"=>s.v["enemies"]=json!([{"id":"foe","type":"HTNK","owner":"red","x":46,"y":85,"health":100,"category":"vehicle"}]),
            _=>{}
        }
        let (orders, activity) = s.step(now, i32::from(why == "mined"));
        assert!(
            !activity.events.contains(&"miner_empty_retry")
                && !activity.events.contains(&"miner_rejoin_approach"),
            "{why} {orders:?}"
        );
    }
}

fn parked(cargo: i32) -> Trial {
    let mut s = incursion("HARV", "NAREFN", 140);
    s.v["enemies"] = json!([]);
    s.v["terrain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"x":37,"y":85,"kind":5}));
    s.v["actions"] = json!([{"id":"mine","kind":"harvest","unit":"one","x":37,"y":85}]);
    for f in (0..384).step_by(16) {
        assert!(s.step(f, cargo).0.is_empty());
    }
    s
}
#[test]
fn dormant_partial_load_requires_continuity_and_new_cargo_ends_the_retry() {
    let mut s = parked(9);
    let (o, a) = s.step(384, 9);
    assert_eq!(o, ["mine"]);
    assert!(a.events.contains(&"miner_idle_retry"));
    assert!(!a.events.contains(&"miner_disengaged"));
    for f in (400..=864).step_by(16) {
        let (o, a) = s.step(f, 9 + ((f - 384) / 80) as i32);
        assert!(o.is_empty() && !a.events.contains(&"miner_idle_retry"));
    }
}
#[test]
fn automatic_service_or_uncertain_progress_keeps_the_idle_watchdog_quiet() {
    for why in ["full", "changed", "moved", "gap", "no-offer", "disabled"] {
        let cargo = if why == "full" { 40 } else { 7 };
        let mut s = parked(cargo);
        let mut now = 384;
        match why {
            "moved" => s.v["units"][0]["x"] = 33.into(),
            "gap" => now = 768,
            "no-offer" => s.v["actions"] = json!([]),
            "disabled" => {
                s.policy = Options::parse(["--ablate", "miner-cycle"].map(Into::into))
                    .unwrap()
                    .policy
            }
            _ => {}
        }
        let (o, a) = s.step(now, cargo + i32::from(why == "changed"));
        assert!(
            o.is_empty() && !a.events.contains(&"miner_idle_retry"),
            "{why} {o:?}"
        );
    }
}
#[test]
fn a_delivered_retreat_does_not_bounce_between_two_safe_pads() {
    let mut s = incursion("HARV", "NAREFN", 140);
    s.v["buildings"].as_array_mut().unwrap().push(
        json!({"id":"other","x":75,"y":84,"type":"NAREFN","category":"building","health":100}),
    );
    s.v["terrain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"x":81,"y":85,"kind":0}));
    let (o, _) = s.step(0, 16);
    assert_eq!(o.len(), 1);
    s.v["enemies"] = json!([]);
    for i in 1..=24 {
        s.v["units"][0]["x"] = (32 + 2 * i.min(14)).into();
        let (o, _) = s.step(i * 16, 16);
        assert!(o.iter().all(|a| !a.contains(":81:85")), "{o:?}");
    }
}

#[test]
fn a_threatened_hauler_takes_a_good_load_into_the_refinery() {
    let mut s = incursion("HARV", "NAREFN", 140);
    let (o, a) = s.step(0, 37);
    assert_eq!(o.len(), 1);
    assert!(o[0].starts_with("r:0:enter:"), "{o:?}");
    assert!(a.events.contains(&"miner_cash_in"));
    // Under way it needs no second order.
    s.v["units"][0]["mission"] = "Enter".into();
    s.v["units"][0]["x"] = 33.into();
    let (o, a) = s.step(16, 37);
    assert!(o.is_empty() && a.breaking.len() == 1, "{o:?}");
}
#[test]
fn a_poor_load_a_threatened_refinery_or_the_old_rule_mean_a_retreat() {
    for case in ["poor", "danger", "disabled"] {
        let mut s = incursion("HARV", "NAREFN", 140);
        match case {
            "danger" => s.v["enemies"].as_array_mut().unwrap().push(
                json!({"id":"other","type":"HTNK","category":"vehicle","x":59,"y":88,"owner":"p2"}),
            ),
            "disabled" => {
                s.policy = Options::parse(["--ablate", "cash-in"].map(Into::into))
                    .unwrap()
                    .policy
            }
            _ => {}
        }
        let (o, a) = s.step(0, if case == "poor" { 15 } else { 37 });
        assert!(o.iter().all(|o| !o.contains(":enter:")), "{case}: {o:?}");
        assert!(!a.events.contains(&"miner_cash_in"), "{case}");
    }
}
