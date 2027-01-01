use super::*;
mod air;
mod arrival;
mod factory;
mod hierarchy;
mod return_time;
use crate::{
    atlas::Field, campaign::Phase, execute::resolve, fronts, geography::Geography,
    options::Options, rules::tests::compile, strategic::Intel, tracking::Registry,
};
const HOME: Cell = Cell(8, 20);
const SITE: Cell = Cell(31, 27);
const OBJECTIVE: Cell = Cell(90, 20);

#[test]
fn a_timing_window_does_not_create_a_reservation_or_cancel_a_recall() {
    let mut order = Directive {
        goal: Some(OBJECTIVE),
        window_open_at: Some(4_800),
        required: 6,
        available: 6,
        ready: true,
        ..Default::default()
    };
    assert_eq!(order.funded_window(), None, "unallocated");
    order.allocation.now.assault = true;
    assert_eq!(order.funded_window(), Some(4_800));
    for (case, update) in [
        (
            "recall",
            Directive {
                recall: true,
                ..order.clone()
            },
        ),
        (
            "route lost",
            Directive {
                blocked: true,
                ..order.clone()
            },
        ),
        (
            "goal lost",
            Directive {
                goal: None,
                ..order.clone()
            },
        ),
        (
            "unpriced",
            Directive {
                required: 0,
                ..order.clone()
            },
        ),
        (
            "window closed",
            Directive {
                window_open_at: None,
                ..order.clone()
            },
        ),
        (
            "still assembling",
            Directive {
                ready: false,
                ..order.clone()
            },
        ),
    ] {
        assert_eq!(update.funded_window(), None, "{case}");
    }
    order.window_open_at = Some(6_400);
    assert_eq!(order.funded_window(), Some(6_400), "new window");
    order.escort_count = 1;
    order.committed = 1;
    assert_eq!(order.funded_window(), None, "escort reserved");
    order.available += 1;
    assert_eq!(
        order.funded_window(),
        Some(6_400),
        "same escort counted once"
    );
    order.guard_count = 1;
    assert_eq!(order.funded_window(), None, "home takes precedence");
    order.available += 1;
    assert_eq!(order.funded_window(), Some(6_400), "both covered");
}

fn with_legacy_gates(opt: &[&str]) -> Vec<std::ffi::OsString> {
    let mut args = opt.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
    for (key, value) in [
        ("operations.caution_pct", "100"),
        ("operations.requirement_pct", "100"),
        ("operations.minimum_units", "0"),
        ("operations.home_reserve_pct", "0"),
        ("fronts.gate_risk_pct", "100"),
        ("fronts.launch_units", "1"),
        ("fronts.launch_frame", "0"),
        ("fronts.follow_cells", "48"),
        ("fronts.sustain_units", "64"),
        ("fronts.pace_cells", "0"),
        ("fronts.chokepoint", "0"),
        ("fronts.assault_intercepts", "1"),
        ("squads.clear_assault_alarms", "0"),
        ("operations.repulse_loss_pct", "33"),
        ("squads.clear_alarms_advancing", "0"),
        ("timing.gate_discount_cap_pct", "28"),
    ] {
        if opt.iter().any(|arg| arg.contains(key)) {
            continue;
        }
        args.push("--tune".into());
        args.push(format!("{key}={value}").into());
    }
    args
}
fn board(island: bool) -> Geography {
    let mut g = Geography::default();
    g.atlas.map_hash = "c".repeat(64);
    g.atlas.rules_hash = "a".repeat(64);
    g.atlas.opposite = Some(OBJECTIVE);
    let mut rows = Vec::new();
    for y in 1..48 {
        rows.extend([
            [y, 1, 46, 65, 0],
            [y, 47, 4, if island { 4 } else { 65 }, 0],
            [y, 51, 55, 65, 0],
        ]);
    }
    g.import(&json!({"schema":1,"theater":"SYN","source":g.atlas.map_hash,"rules":g.atlas.rules_hash,"rows":rows})).unwrap();
    g
}
fn field(g: &mut Geography, p: Cell, n: i32) {
    g.atlas.fields.push(Field {
        pos: p,
        cells: n,
        gems: 0,
    });
    g.atlas.bales_by_region.insert(p, (n * 6, 0));
}
fn scenario(ours: usize, theirs: usize) -> Value {
    let mut state = json!({"frame":4800,"tick":300,"rally":[55,20],"units":[],"production":[],"actions":[],"terrain":[],"exploredTerrain":[],"neutralBuildings":[],"maxOrdersPerStep":64,
        "buildings":[{"id":"yard","type":"NACNST","category":"building","x":HOME.0,"y":HOME.1,"health":100}],
        "enemies":[{"id":"redbase","type":"GACNST","owner":"red","category":"building","x":OBJECTIVE.0,"y":OBJECTIVE.1,"health":100}]});
    state["exploredTerrain"] = json!(
        (5..36)
            .map(|y| json!({"x":74,"y":y,"cells":"g".repeat(31)}))
            .collect::<Vec<_>>()
    );
    for i in 0..ours {
        state["units"].as_array_mut().unwrap().push(json!({"id":format!("u{i}"),"type":"HTNK","category":"vehicle","x":10+i%4,"y":19+i/4,"health":100,"capabilities":["march","attack_march","guard"]}));
    }
    for i in 0..theirs {
        state["enemies"].as_array_mut().unwrap().push(json!({"id":format!("e{i}"),"type":"HTNK","owner":"red","category":"vehicle","x":88+i%4,"y":23+i/4,"health":100}));
    }
    state
}
#[derive(Default)]
struct Bench {
    chain: Option<(
        crate::campaign::Director,
        crate::grand::development::Planner,
    )>,
    maneuver: Option<buro_strategy::outlook::Goal>,
    labs: usize,
    algorithms: buro_strategy::Algorithms,
    planner: Commander,
    registry: Registry,
    fronts: fronts::Commander,
    market: Investment,
    opt: Vec<&'static str>,
    preassigned: usize,
    reserved: usize,
    allow: bool,
    retreat: bool,
    finish: bool,
    enemy_output: i64,
    bridgehead: Option<Cell>,
    rush: bool,
}
struct ResultRow {
    phase: Phase,
    strategy: crate::grand::development::Decision,
    op: Directive,
    roles: Vec<Role>,
    goals: Vec<Cell>,
    orders: Vec<String>,
    sent: crate::execute::Dispatch,
    escorts: usize,
    events: Vec<&'static str>,
}
impl Bench {
    fn live() -> Self {
        Self {
            chain: Some(Default::default()),
            allow: true,
            ..Self::default()
        }
    }
    fn book() -> crate::rules::Book {
        let mut b = compile(
            "[General]\nBaseUnit=RIG\n[VehicleTypes]\n12=HTNK\n13=HTK\n14=RIG\n[RIG]\nCost=3000\nDeploysInto=GACNST\n[HTK]\nSpeed=8\nCost=500\nStrength=180\nArmor=light\nPrimary=Gun\nSecondary=Flak\n[HTNK]\nSpeed=6\nCost=900\nStrength=400\nArmor=heavy\nPrimary=Gun\n[BuildingTypes]\n10=NACNST\n11=GACNST\n12=NASAM\n13=NAWEAP\n14=NAREFN\n15=POST\n[POST]\nCost=500\nStrength=400\nPrimary=Gun\n[NASAM]\nCost=900\nStrength=400\nPrimary=Flak\n[NAWEAP]\nCost=2000\nStrength=1000\nFactory=UnitType\n[NAREFN]\nDockUnload=yes\nNumberOfDocks=1\nCost=2000\nStrength=800\n[NACNST]\nConstructionYard=yes\nArmor=wood\nStrength=1000\nCost=3000\n[GACNST]\nConstructionYard=yes\nArmor=wood\nStrength=1000\nCost=3000\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1",
        );
        b.ore = 25;
        b
    }
    fn step(&mut self, g: &mut Geography, v: &Value) -> ResultRow {
        self.observed(g, v, |_| {})
    }
    fn observed(
        &mut self,
        g: &mut Geography,
        v: &Value,
        observe: impl FnOnce(&mut Intel),
    ) -> ResultRow {
        let w = World::read(v).unwrap();
        let b = Self::book();
        let ids = self.registry.advance(&w, &b);
        let mut policy = Options::parse(with_legacy_gates(&self.opt)).unwrap().policy;
        if self.chain.is_some() {
            policy = Options::parse(self.opt.iter().map(std::ffi::OsString::from))
                .unwrap()
                .policy;
        }
        policy.algorithms = self.algorithms;
        g.update(&w);
        let mut intel = Intel::read(&w, &b, policy);
        observe(&mut intel);
        if self.enemy_output > 0 {
            intel.knowledge.enemies.insert(
                "red".into(),
                crate::memory::Estimate {
                    field: 5000,
                    production900: self.enemy_output,
                    ..Default::default()
                },
            );
        }
        intel.directive = crate::campaign::Directive {
            phase: if self.finish {
                Phase::Finish
            } else {
                Phase::Advance
            },
            push: 4,
            objective: Some(OBJECTIVE),
            home: Some(HOME),
            field: 10000,
            ..Default::default()
        };
        if let Some((director, _)) = &mut self.chain {
            if self.labs > 0 {
                intel.knowledge.enemies.insert(
                    "red".into(),
                    crate::memory::Estimate {
                        observed_labs: self.labs,
                        belief: buro_strategy::belief::BeliefFilter::new(true).summarize(),
                        ..Default::default()
                    },
                );
            }
            intel.directive = director.decide(&w, g, &b, &intel, policy);
        }
        intel.directive.development.goal = self.maneuver;
        if self.rush {
            intel.directive.counter = crate::memory::Strategy::Rush;
        }
        let mut a = Activity {
            bridgehead: self.bridgehead,
            ..Default::default()
        };
        let t = Turn {
            w: &w,
            ids: &ids,
            map: g,
            book: &b,
            intel: &intel,
            policy,
        };
        for u in w.units.iter().take(self.preassigned) {
            a.occupied.insert(ids.id(*u));
        }
        if let Some((director, strategist)) = &mut self.chain {
            let mut production = crate::production::Production::default();
            production.observe(&t);
            let (operation, development) =
                self.planner
                    .coordinate(&t, &self.market, &a, strategist, &production);
            director.commit(w.frame, &mut intel.directive, operation, development);
        } else {
            intel.directive.operation = self.planner.plan(&t, &self.market, &a);
        }
        // Simulate late tactical preemption between the campaign bid and
        // live assignment. Earlier claims are tested separately.
        for u in w.units.iter().take(self.reserved) {
            a.occupied.insert(ids.id(*u));
        }

        let t = Turn {
            w: &w,
            ids: &ids,
            map: g,
            book: &b,
            intel: &intel,
            policy,
        };
        self.fronts.plan(&t, &mut a);
        let mut q = vec![];
        self.fronts.march(&t, &a, &mut Default::default(), &mut q);
        let orders = if self.allow {
            resolve(&w, q)
        } else {
            Vec::new()
        };
        if self.retreat {
            for job in a.assignments.values_mut() {
                job.group = Some(171);
            }
            a.breaks.insert(171, Cell(59, 20));
            self.retreat = false;
        }
        let submitted = crate::execute::dispatched(&t, &orders);
        self.fronts.submitted(&t, &a, &submitted);
        self.planner.submitted(&t, &a, &submitted);
        ResultRow {
            phase: intel.directive.phase,
            strategy: intel.directive.development,
            op: intel.directive.operation,
            orders,
            sent: submitted,
            events: a.events,
            roles: a.assignments.values().map(|o| o.role).collect(),
            goals: a.assignments.values().map(|o| o.goal).collect(),
            escorts: a.assignments.values().filter(|o| o.escort()).count(),
        }
    }
}
#[test]
fn predicted_rush_near_home_concentrates_free_units_on_one_defense_post() {
    let mut g = board(false);
    let mut state = scenario(8, 3);
    for i in 1..4 {
        state["enemies"][i]["x"] = json!(14 + i);
        state["enemies"][i]["y"] = json!(20);
    }
    let row = Bench {
        allow: true,
        rush: true,
        ..Default::default()
    }
    .step(&mut g, &state);
    assert!(!row.op.allocation.now.assault);
    assert!(row.events.contains(&"rush_defense"), "{:?}", row.events);
    assert_eq!(row.roles.len(), 8);
    assert!(
        row.roles.iter().all(|r| *r == Role::Intercept),
        "{:?}",
        row.roles
    );
    let post = row.goals[0];
    assert!(row.goals.iter().all(|p| *p == post), "{:?}", row.goals);
    assert!(post.d(HOME) < 32 * 32, "{post:?}");
    let detail = row.op.diagnostic().expect("rush defense diagnostic");
    assert_eq!(detail["rushDefense"]["anchor"], json!([post.0, post.1]));
    assert_eq!(detail["rushDefense"]["focus"], json!([15, 20]));
    assert!(row.orders.iter().all(|o| o.contains("attack_march")));

    let off = Bench {
        allow: true,
        rush: true,
        opt: vec!["--tune", "fronts.rush_defense=0"],
        ..Default::default()
    }
    .step(&mut g, &state);
    assert!(!off.events.contains(&"rush_defense"));
    assert!(
        off.op.diagnostic().unwrap()["rushDefense"].is_null(),
        "{:?}",
        off.op.diagnostic()
    );
}
#[test]
fn rush_prediction_alone_does_not_pull_an_army_off_far_enemy_positions() {
    let row = Bench {
        allow: true,
        rush: true,
        ..Default::default()
    }
    .step(&mut board(false), &scenario(8, 3));
    assert!(!row.events.contains(&"rush_defense"));
    assert!(
        row.op.allocation.now.assault || row.roles.contains(&Role::Advance),
        "{:?} {:?}",
        row.roles,
        row.op.diagnostic()
    );
}
#[test]
fn predicted_rush_defense_prefers_connected_high_ground() {
    fn high_board() -> Geography {
        let mut g = Geography::default();
        g.atlas.map_hash = "c".repeat(64);
        g.atlas.rules_hash = "a".repeat(64);
        g.atlas.opposite = Some(OBJECTIVE);
        let mut rows = Vec::new();
        for y in 1..48 {
            let z = match y {
                1..=16 => 4,
                17 => 3,
                18 => 2,
                19 => 1,
                _ => 0,
            };
            rows.extend([[y, 1, 46, 65, z], [y, 51, 55, 65, 0]]);
        }
        g.import(&json!({"schema":1,"theater":"SYN","source":g.atlas.map_hash,"rules":g.atlas.rules_hash,"rows":rows})).unwrap();
        g
    }
    let mut g = high_board();
    let mut state = scenario(8, 3);
    for i in 1..4 {
        state["enemies"][i]["x"] = json!(14 + i);
        state["enemies"][i]["y"] = json!(20);
    }
    let row = Bench {
        rush: true,
        ..Default::default()
    }
    .step(&mut g, &state);
    let post = row.goals[0];
    assert_eq!(post, Cell(13, 16));
    assert_eq!(g.elevation(post), Some(4));
    let flat = Bench {
        rush: true,
        opt: vec!["--tune", "formation.high_ground_weight=0"],
        ..Default::default()
    }
    .step(&mut g, &state);
    assert_eq!(flat.goals[0], Cell(13, 20));
}
#[test]
fn outmatched_column_takes_near_mine_and_never_enters_unready_blockade() {
    let mut g = board(false);
    field(&mut g, SITE, 130);
    field(&mut g, Cell(60, 26), 120);
    let mut c = Bench {
        allow: true,
        ..Default::default()
    };
    let row = c.step(&mut g, &scenario(5, 9));
    assert!(
        row.op.required > row.op.available,
        "{:?}",
        row.op.diagnostic()
    );
    assert_eq!(row.op.sector, Some(SITE));
    assert!(row.roles.contains(&Role::Patrol));
    assert!(
        !row.roles
            .iter()
            .any(|r| matches!(r, Role::Advance | Role::Blockade | Role::Raid | Role::Sweep))
    );
    assert!(!row.orders.iter().any(|s| s.contains("attack_march")));
}
#[test]
fn separate_island_cannot_be_assaulted_or_used_to_open_mine() {
    let mut g = board(true);
    field(&mut g, Cell(64, 28), 250);
    field(&mut g, SITE, 75);
    let row = Bench::default().step(&mut g, &scenario(9, 0));
    assert!(row.op.blocked);
    assert!(!row.op.allocation.now.assault);
    assert_eq!(row.op.sector, Some(SITE));
    assert!(!row.op.connected(HOME, OBJECTIVE));
    let log = row.op.diagnostic().unwrap();
    assert!(log["districts"]["sea"][1].as_i64().unwrap() > 0);
}
#[test]
fn a_mass_of_tanks_cannot_override_a_cut_route() {
    for (island, count) in [(true, 6), (true, 20), (true, 59), (false, 20)] {
        let mut b = Bench {
            allow: true,
            ..Default::default()
        };
        let row = b.step(&mut board(island), &scenario(count, 0));
        assert_eq!(row.op.blocked, island);
        assert_eq!(
            row.op.allocation.now.assault, !island,
            "island={island}, count={count}"
        );
        assert_eq!(row.op.diagnostic().unwrap()["assault"], !island);
        if island {
            assert!(!row.roles.contains(&Role::Advance), "count={count}");
        }
    }
}

#[test]
fn precommitted_and_distant_units_do_not_complete_a_wave() {
    let mut state = scenario(4, 2);
    let early = Bench {
        preassigned: 3,
        allow: true,
        ..Default::default()
    }
    .step(&mut board(false), &state);
    assert_eq!(early.op.available, 1);
    assert!(!early.op.allocation.now.assault);
    assert_eq!(early.roles.len(), 1);
    assert!(!early.roles.contains(&Role::Advance));
    for (x, reserved) in [(10, 3), (61, 0)] {
        let mut bench = Bench {
            allow: true,
            reserved,
            ..Default::default()
        };
        for j in 0..2 {
            state["units"][j]["x"] = json!(x + j);
        }
        let row = bench.step(&mut board(false), &state);
        assert!(row.op.allocation.now.assault, "{:?}", row.op.diagnostic());
        assert!(!row.roles.contains(&Role::Advance), "{x} {reserved}");
        assert_eq!(row.roles.len(), 4 - reserved);
    }
}
#[test]
fn a_separate_group_can_escort_during_an_assault_and_only_real_orders_commit() {
    for allow in [true, false] {
        let mut c = Bench {
            allow,
            ..Default::default()
        };
        c.market.destination = Some(SITE);
        let mut g = board(false);
        field(&mut g, SITE, 130);
        let mut v = scenario(10, 0);
        let row = c.step(&mut g, &v);
        assert!(
            row.op.allocation.now.assault && row.escorts > 0 && row.roles.contains(&Role::Advance),
            "{:?} {:?}",
            row.roles,
            row.op.diagnostic()
        );
        assert_eq!(row.orders.iter().any(|o| o.contains("attack_march")), allow);
        v["frame"] = json!(4816);
        let next = c.step(&mut g, &v);
        assert_eq!(next.op.advancing, allow);
        assert!(next.op.committed >= 1 && next.op.nearby == 0);
    }
}
#[test]
fn occupation_requires_presence_and_expires_when_the_column_leaves() {
    let mut c = Bench::default();
    let mut g = board(false);
    field(&mut g, SITE, 130);
    let mut v = scenario(4, 10);
    for dt in [0, 16, 80, 96] {
        v["frame"] = json!(4800 + dt);
        let p = if dt == 16 || dt == 80 { SITE } else { HOME };
        v["units"][0]["x"] = json!(p.0);
        v["units"][0]["y"] = json!(p.1);
        let tick = c.step(&mut g, &v);
        assert_eq!(tick.op.ownership(SITE), Some((dt == 80, 0)), "dt={dt}");
    }
}
#[test]
fn same_place_rebuff_increases_target_without_counting_changed_ids_as_losses() {
    let mut c = Bench {
        allow: true,
        ..Default::default()
    };
    let mut g = board(false);
    let mut v = scenario(7, 0);
    for i in 0..7 {
        v["units"][i]["x"] = json!(71 + i % 3);
    }
    let issued = c.step(&mut g, &v);
    assert!(issued.orders.iter().any(|s| s.contains("attack_march")));
    v["frame"] = json!(4816);
    for (j, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
        u["id"] = json!(format!("new{j}"));
    }
    assert_eq!(c.step(&mut g, &v).op.losses, 0);
    v["frame"] = json!(4848);
    v["units"].as_array_mut().unwrap().truncate(3);
    let lost = c.step(&mut g, &v);
    assert_eq!(lost.op.losses, 1);
    assert!(lost.op.pause);
    assert!(lost.op.required > issued.op.required);
    assert!(!lost.roles.contains(&Role::Advance));
    v["frame"] = json!(6100);
    let skipped = c.step(&mut g, &v);
    assert!(!skipped.op.pause && skipped.op.losses == 0);
}
#[test]
fn disabling_campaign_returns_to_existing_commander() {
    let row = Bench {
        opt: vec!["--ablate", "campaign-search"],
        ..Default::default()
    }
    .step(&mut board(false), &scenario(10, 0));
    assert_eq!(row.op.required, 0);
    assert!(row.op.diagnostic().is_none());
    assert!(row.roles.contains(&Role::Advance));
}

#[test]
fn losing_sight_is_not_a_favorable_exchange_and_fresh_coverage_can_relax() {
    let mut bench = Bench::default();
    let mut g = board(false);
    let mut v = scenario(4, 6);
    v["exploredTerrain"] = json!([]);
    let a = bench.step(&mut g, &v);
    v["enemies"].as_array_mut().unwrap().truncate(1);
    v["frame"] = json!(4816);
    let b = bench.step(&mut g, &v);
    assert!(!a.op.allocation.now.assault && !b.op.allocation.now.assault);
    assert!(b.op.enemy.persistence >= 5000);
    for i in 2..16 {
        v["frame"] = json!(4800 + 16 * i);
        assert!(!bench.step(&mut g, &v).op.allocation.now.assault);
    }
    v = scenario(4, 0);
    v["frame"] = json!(5072);
    let clear = bench.step(&mut g, &v);
    assert!(clear.op.allocation.now.assault);
    assert_eq!(clear.op.enemy.persistence, 0);
}

#[test]
fn speculative_start_is_neither_an_empty_capital_nor_a_forward_camp() {
    let mut v = scenario(4, 0);
    v["frame"] = json!(320);
    v["enemies"] = json!([]);
    v["exploredTerrain"] = json!([]);
    let mut g = board(false);
    field(&mut g, Cell(59, 27), 160);
    let d = Bench::default().step(&mut g, &v).op;
    assert!(!d.allocation.now.assault);
    assert_ne!(d.sector, Some(Cell(59, 27)));
    assert!(
        d.staging.is_some_and(|p| p.d(HOME) < 32 * 32),
        "{:?}",
        d.diagnostic()
    );
}

#[test]
fn observed_damage_changes_the_return_corridor_then_fades() {
    let mut g = board(false);
    let mut bench = Bench::default();
    let mut v = scenario(1, 0);
    let from = Cell(65, 20);
    v["units"][0]["x"] = json!(54);
    let cold = bench.step(&mut g, &v).op.homeward(from).unwrap();
    assert_eq!(cold.target, HOME);
    assert!(!cold.detour, "{cold:?}");
    v["frame"] = json!(4816);
    v["units"][0]["health"] = json!(60);
    let hot = bench.step(&mut g, &v).op.homeward(from).unwrap();
    assert!(hot.detour && hot.step != cold.step, "{hot:?} {cold:?}");
    for dt in 1..=6 {
        v["frame"] = json!(4816 + dt * 128);
        bench.step(&mut g, &v);
    }
    v["frame"] = json!(5712);
    let clear = bench.step(&mut g, &v).op;
    assert_eq!(clear.homeward(from).unwrap().step, cold.step);
    assert_eq!(clear.diagnostic().unwrap()["districts"]["hotspots"], 0);
    let island = Bench::default().step(&mut board(true), &v).op;
    assert!(island.homeward(from).is_none());
}

#[test]
fn a_rearward_bend_is_not_the_end_of_a_long_retreat() {
    let mut g = board(false);
    let mut bench = Bench {
        retreat: true,
        allow: true,
        ..Default::default()
    };
    let mut v = scenario(4, 9);
    for i in 0..=60 {
        let x = 68 - i;
        v["frame"] = json!(4800 + 16 * i);
        for j in 0..4 {
            v["units"][j]["x"] = json!(x + (j as i32) % 2);
            v["units"][j]["y"] = json!(20 + (j as i32) / 2);
        }
        let step = bench.step(&mut g, &v);
        if i > 0 && x > 20 {
            assert_eq!(
                step.roles.iter().filter(|o| **o == Role::Withdraw).count(),
                4,
                "{i} {:?}",
                step.roles
            );
            assert!(!step.orders.iter().any(|s| s.contains("attack_march")));
        }
        if i == 60 {
            assert!(!step.roles.contains(&Role::Withdraw));
        }
    }
}

#[test]
fn scouting_contact_cannot_mark_an_unarrived_wave_as_engaged() {
    let mut g = board(false);
    let mut c = Bench {
        allow: true,
        opt: vec!["--tune", "fronts.follow_cells=512"],
        ..Default::default()
    };
    let mut v = scenario(9, 0);
    v["units"][0]["x"] = json!(84);
    let first = c.step(&mut g, &v);
    assert!(first.roles.contains(&Role::Advance));
    v["frame"] = json!(4816);
    let step = c.step(&mut g, &v);
    assert!(step.op.advancing && !step.op.engaged);
    c.reserved = 9;
    for dt in (32..=144).step_by(16) {
        v["frame"] = json!(4800 + dt);
        let step = c.step(&mut g, &v);
        if dt == 144 {
            assert_eq!(step.op.event, Some("preempted"));
            assert!(!step.op.advancing && step.op.pause);
            assert!(!step.op.recall);
            assert_eq!(first.op.staging, step.op.staging);
            assert_eq!(step.op.losses, 0);
        }
    }
    c.reserved = 0;
    v["frame"] = json!(5056);
    let resumed = c.step(&mut g, &v);
    assert!(resumed.roles.contains(&Role::Advance));
    assert!(!resumed.op.advancing && !resumed.op.pause);
}

#[test]
fn protect_unguarded_yard_with_free_flak_then_release_after_static_coverage() {
    let mut g = board(false);
    let mut bench = Bench::default();
    let mut v = scenario(9, 12);
    v["units"][0]["type"] = json!("HTK");
    let first = bench.step(&mut g, &v);
    assert!(
        first.events.contains(&"campaign_air_guard"),
        "events {:?} roles {:?} {:?}",
        first.events,
        first.roles,
        first.op.diagnostic()
    );
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"sam","type":"NASAM","category":"building","x":11,"y":16,"health":100}));
    v["frame"] = json!(4816);
    let fixed = bench.step(&mut g, &v);
    assert!(!fixed.events.contains(&"campaign_air_guard"));
    v["buildings"].as_array_mut().unwrap().pop();
    bench.reserved = 1;
    v["frame"] = json!(4832);
    assert!(
        !bench
            .step(&mut g, &v)
            .events
            .contains(&"campaign_air_guard")
    );
    bench.reserved = 0;
    v["frame"] = json!(4848);
    assert!(
        bench
            .step(&mut g, &v)
            .events
            .contains(&"campaign_air_guard")
    );
}

#[test]
fn losing_yard_does_not_void_an_operating_factory_or_refinery() {
    let mut g = board(false);
    let mut bench = Bench {
        finish: true,
        ..Default::default()
    };
    let mut v = scenario(5, 11);
    v["buildings"][0]["type"] = json!("NAWEAP");
    v["buildings"].as_array_mut().unwrap().push(
        json!({"id":"refinery","type":"NAREFN","category":"building","x":5,"y":16,"health":100}),
    );
    v["economy"] = json!({"credits":0});
    let growing = bench.step(&mut g, &v);
    assert!(growing.events.contains(&"campaign_build"));
    assert!(!growing.roles.contains(&Role::Advance));
    v["buildings"].as_array_mut().unwrap().pop();
    v["frame"] = json!(4816);
    assert!(!bench.step(&mut g, &v).events.contains(&"campaign_build"));
    v["economy"]["credits"] = json!(2700);
    v["frame"] = json!(4832);
    assert!(bench.step(&mut g, &v).events.contains(&"campaign_build"));
}

#[test]
fn an_assessment_exposes_observed_control_before_spending_any_units() {
    let site = Cell(34, 23);
    let mut g = board(false);
    field(&mut g, site, 80);
    let mut v = scenario(1, 5);
    v["units"][0]["x"] = json!(31);
    v["units"][0]["y"] = json!(26);
    let b = Bench::book();
    let mut tracks = Registry::default();
    let mut planner = Commander::default();
    let mut shifted = None;
    for (f, held) in [(4800, false), (4880, true), (4896, false), (5248, false)] {
        v["frame"] = json!(f);
        v["tick"] = json!(f / 16);
        if f == 4896 {
            shifted = v["units"].as_array_mut().unwrap().pop();
        } else if f == 5248 {
            v["units"] = json!([shifted.take().unwrap()]);
        }
        let w = World::read(&v).unwrap();
        g.update(&w);
        let ids = tracks.advance(&w, &b);
        let mut intel = Intel::read(&w, &b, Default::default());
        intel.directive.phase = Phase::Advance;
        intel.directive.objective = Some(OBJECTIVE);
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &b,
            intel: &intel,
            map: &g,
            policy: Default::default(),
        };
        let assessment = planner.assess(&t, &Investment::default(), &Activity::default());
        assert_eq!(
            assessment.facts.ownership(site),
            Some((held, 0)),
            "before frame {f}"
        );
        assert_eq!(assessment.facts.sector, None, "no chosen sector at {f}");
        assert!(!assessment.facts.allocation.now.assault);
        let op = planner.allocate(&t, assessment, &Default::default());
        assert_eq!(op.ownership(site), Some((held, 0)), "after frame {f}");
    }
}

#[test]
fn a_patrol_covers_the_ore_across_a_grid_boundary_but_not_an_island() {
    for (site, post, island, expected) in [
        (Cell(34, 23), Cell(31, 26), false, true),
        (Cell(34, 23), Cell(25, 13), false, false),
        (Cell(46, 23), Cell(51, 23), true, false),
    ] {
        let mut b = Bench::default();
        let mut g = board(island);
        field(&mut g, site, 80);
        let mut v = scenario(1, 5);
        v["units"][0]["x"] = json!(post.0);
        v["units"][0]["y"] = json!(post.1);
        let first = b.step(&mut g, &v);
        assert_eq!(first.op.ownership(site), Some((false, 0)));
        v["frame"] = json!(4880);
        let held = b.step(&mut g, &v);
        assert_eq!(
            held.op.ownership(site),
            Some((expected, 0)),
            "{site:?} {post:?}"
        );
        v["frame"] = json!(4896);
        v["units"] = json!([]);
        assert_eq!(b.step(&mut g, &v).op.ownership(site), Some((false, 0)));
    }
}

#[test]
fn a_reserved_neighbor_cannot_stand_in_for_distant_or_lost_escorts() {
    let mut g = board(false);
    let mut b = Bench {
        reserved: 1,
        ..Default::default()
    };
    b.market.destination = Some(SITE);
    let mut v = scenario(8, 2);
    v["units"][0]["x"] = json!(SITE.0);
    v["units"][0]["y"] = json!(SITE.1);
    let first = b.step(&mut g, &v);
    assert!(first.escorts > 0 && !first.op.screened);
    v["frame"] = json!(4816);
    let remote = b.step(&mut g, &v);
    assert!(remote.op.committed > 0 && remote.op.nearby == 0);
    v["frame"] = json!(4832);
    v["units"].as_array_mut().unwrap().truncate(1);
    let lost = b.step(&mut g, &v);
    assert!(!lost.op.screened && lost.op.committed == 0);
}

#[test]
fn priority_changes_only_for_a_reachable_unsupported_outpost() {
    for (x, island, home_guards, forward_guards, chosen) in [
        (30, false, 9, 0, true),
        (30, false, 9, 8, false),
        (77, false, 9, 0, false),
        (60, true, 9, 0, false),
        (30, false, 0, 0, false),
    ] {
        let mut g = board(island);
        let mut v = scenario(5, home_guards);
        let target = Cell(x, 20);
        v["exploredTerrain"] = json!(
            (5..36)
                .map(|y| json!({"x":5,"y":y,"cells":"g".repeat(100)}))
                .collect::<Vec<_>>()
        );
        v["enemies"].as_array_mut().unwrap().push(json!({"id":"site","owner":"red","type":"NAREFN","category":"building","x":x,"y":20,"health":100}));
        for j in 0..forward_guards {
            v["enemies"].as_array_mut().unwrap().push(json!({"id":format!("guard{j}"),"owner":"red","type":"HTNK","category":"vehicle","x":x+j%4,"y":21+j/4,"health":100}));
        }
        let mut c = Bench {
            allow: true,
            ..Default::default()
        };
        let a = c.step(&mut g, &v);
        assert_eq!(
            a.op.goal.is_some_and(|p| p.d(target) <= 9),
            chosen,
            "{x} {home_guards} {forward_guards} {:?}",
            a.op.diagnostic()
        );
        if chosen {
            assert!(a.op.allocation.now.assault && a.roles.contains(&Role::Advance));
            assert!(a.op.enemy.capital_requirement > a.op.required);
            v["frame"] = json!(4816);
            v["enemies"]
                .as_array_mut()
                .unwrap()
                .retain(|e| e["id"] != "site");
            let after = c.step(&mut g, &v);
            assert!(
                !after.op.allocation.now.assault
                    && after.op.goal.is_some_and(|p| p.d(OBJECTIVE) <= 9)
            );
        }
    }
}

#[test]
fn advance_intent_requires_a_submitted_current_order_on_the_assigned_front() {
    fn advance_order(w: &World, u: Object, goal: Cell, orders: &[String], foreign: bool) -> bool {
        let id = buro_tasks::Actor(1);
        crate::execute::receipts(w, orders, [(id, u)])
            .get(&id)
            .is_some_and(|cmd| cmd.advances(u.pos, goal, foreign))
    }
    let mut v = scenario(2, 0);
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"distant","type":"NAREFN","category":"building","x":15,"y":15}));
    v["actions"] = json!([
        {"id":"fire","kind":"attack","unit":"u0","target":"redbase"},
        {"id":"foreign","kind":"attack","unit":"u1","target":"redbase"},
        {"id":"former","kind":"attack","unit":"u0","target":"distant"},
        {"id":"aim","kind":"force_attack","unit":"u0","x":90,"y":20},
        {"id":"hold","kind":"guard","unit":"u0"}
    ]);
    let w = World::read(&v).unwrap();
    for (order, expected) in [
        ("fire", true),
        ("foreign", false),
        ("former", false),
        ("aim", true),
        ("hold", false),
        ("unoffered", false),
        ("r:300:march:u0:17:22", true),
        ("r:300:march_path:u0:17:22:18:24", true),
        ("r:300:attack_march_path:u0:17:22:18:24", true),
        ("r:299:attack_march_path:u0:17:22:18:24", false),
        ("r:300:march_path:u1:17:22:18:24", false),
        ("r:299:march:u0:17:22", false),
        ("r:300:attack_march:u1:17:22", false),
        ("r:300:guard:u0", false),
        ("r:300:attack_move_target:u0:redbase", true),
        ("r:300:attack_move_target:u0:distant", false),
    ] {
        assert_eq!(
            advance_order(&w, w.units[0], OBJECTIVE, &[order.into()], false),
            expected,
            "{order}"
        );
    }
    assert!(!advance_order(&w, w.units[0], OBJECTIVE, &[], false));
    // A shell or a fight moves the tank on somebody else's account. Only a
    // step towards the goal is part of the attack then.
    let u = w.units[0];
    let step = |dx: i32| {
        let ahead = (OBJECTIVE.0 - u.pos.0).signum();
        let order = format!("r:300:march:u0:{}:{}", u.pos.0 + dx * ahead, u.pos.1);
        advance_order(&w, u, OBJECTIVE, &[order], true)
    };
    assert!(step(3));
    assert!(!step(-3));
    assert!(!step(0));
}

#[test]
fn nearby_outpost_takes_spare_firepower_then_releases_it_for_the_mine() {
    let mut g = board(false);
    let deposit = Cell(33, 44);
    field(&mut g, deposit, 200);
    let mut v = scenario(6, 10);
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"site","owner":"red","type":"NAREFN","category":"building","x":20,"y":17,"health":100}));
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"adjacent","owner":"red","type":"NAREFN","category":"building","x":24,"y":17,"health":100}));
    v["exploredTerrain"] = json!(
        (1..48)
            .map(|y| json!({"x":1,"y":y,"cells":"g".repeat(105)}))
            .collect::<Vec<_>>()
    );
    let mut c = Bench {
        allow: true,
        ..Default::default()
    };
    let first = c.step(&mut g, &v);
    assert!(
        first.op.allocation.now.assault && first.op.goal.unwrap().d(Cell(20, 17)) <= 9,
        "{:?}",
        first.op.diagnostic()
    );
    assert_eq!(first.op.allocation.now.home, 1);
    assert_eq!(
        first.op.allocation.now.primary,
        5,
        "{:?}",
        first.op.diagnostic()
    );
    v["frame"] = json!(4816);
    v["enemies"].as_array_mut().unwrap().truncate(11);
    let after = c.step(&mut g, &v);
    assert!(!after.op.allocation.now.assault);
    assert_eq!(
        after.op.sector,
        Some(deposit),
        "{:?}",
        after.op.diagnostic()
    );
}

#[test]
fn opposed_flanks_with_the_same_eta_need_a_physical_rendezvous() {
    let mut b = Bench {
        allow: true,
        ..Default::default()
    };
    let mut g = board(false);
    let mut v = scenario(4, 2);
    for i in 0..4 {
        v["units"][i]["x"] = json!(26 + i % 2);
        v["units"][i]["y"] = json!(if i < 2 { 3 } else { 37 });
    }
    let separate = b.step(&mut g, &v);
    assert!(
        separate.op.allocation.now.assault && !separate.roles.contains(&Role::Advance),
        "{:?}",
        separate.op.diagnostic()
    );
    let rally = separate.op.staging.unwrap();
    for i in 0..4 {
        v["units"][i]["x"] = json!(rally.0 + (i as i32) % 2);
        v["units"][i]["y"] = json!(rally.1 + (i as i32) / 2);
    }
    v["frame"] = json!(4816);
    assert!(b.step(&mut g, &v).roles.contains(&Role::Advance));
}

#[test]
fn an_unready_camp_keeps_supply_and_moves_when_the_position_becomes_unsafe() {
    let mut b = Bench::default();
    let mut g = board(false);
    let mut v = scenario(8, 7);
    let first = b.step(&mut g, &v);
    let post = first.op.staging.unwrap();
    assert!(
        !first.op.allocation.now.assault && post.d(HOME) <= 23 * 23,
        "{:?}",
        first.op.diagnostic()
    );
    v["frame"] = json!(4816);
    v["enemies"][0]["y"] = json!(25);
    assert_eq!(b.step(&mut g, &v).op.staging, Some(post));
    v["frame"] = json!(4832);
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"raider","type":"HTNK","owner":"red","category":"vehicle","x":post.0,"y":post.1,"health":100}));
    let damaged = b.step(&mut g, &v);
    assert_ne!(damaged.op.staging, Some(post));
    assert!(!damaged.roles.contains(&Role::Advance));
    v["frame"] = json!(4848);
    v["enemies"] = json!([v["enemies"][0]]);
    // The uncertainty reserve must decay after several fresh observations.
    assert!(!b.step(&mut g, &v).op.allocation.now.assault);
    for dt in (64..=288).step_by(16) {
        v["frame"] = json!(4800 + dt);
        let recovered = b.step(&mut g, &v);
        if dt == 288 {
            assert!(
                recovered.op.allocation.now.assault,
                "{:?}",
                recovered.op.diagnostic()
            );
        }
    }
}

#[test]
fn mobility_distinguishes_the_local_guard_a_returning_raid_and_water() {
    for (x, goal, island, guard, relief, cut, away) in [
        (88, 90, false, 900, 0, 0, 0),
        (35, 90, false, 0, 630, 0, 0),
        (10, 90, false, 0, 315, 0, 585),
        (35, 90, true, 0, 0, 900, 0),
        (46, 51, true, 900, 0, 0, 0),
    ] {
        let mut v = scenario(2, 1);
        v["enemies"][0]["x"] = json!(goal);
        v["enemies"][1]["x"] = json!(x);
        v["enemies"][1]["y"] = json!(20);
        let op = Bench::default().step(&mut board(island), &v).op;
        let a = &op.enemy.relief;
        assert_eq!(
            (a.local, a.reinforce, a.cut_off, a.other_front),
            (guard, relief, cut, away),
            "{x}/{goal} {island} {:?}",
            op.diagnostic()
        );
        assert_eq!(op.enemy.input.mobile, guard + relief);
    }
}

#[test]
fn distant_third_parties_only_reinforce_when_closing_on_the_objective() {
    let book = compile(
        "[VehicleTypes]\n12=HTNK\n[HTNK]\nSpeed=6\nCost=900\nStrength=400\nArmor=heavy\nPrimary=Gun\n[BuildingTypes]\n11=GACNST\n[GACNST]\nConstructionYard=yes\nStrength=1000\nCost=3000",
    );
    let tank = book.get("HTNK", "vehicle", 0, None);
    // Full local value is 900. A distant reinforcement in the first
    // arrival window is worth 70% of that. Heading is from the last sighting.
    for (case, yard, owner, x, previous, local, support, away) in [
        ("idle", "red", "blue", 35, None, 0, 0, 900),
        ("leaving", "red", "blue", 35, Some(36), 0, 0, 900),
        ("closing", "red", "blue", 35, Some(34), 0, 630, 0),
        ("near", "red", "blue", 88, Some(89), 900, 0, 0),
        ("owner", "red", "red", 35, None, 0, 630, 0),
        ("unknown-unit", "red", "", 35, None, 0, 630, 0),
        ("unknown-yard", "", "blue", 35, None, 0, 630, 0),
    ] {
        let mut v = scenario(2, 1);
        v["enemies"][0]["owner"] = json!(yard);
        let unit = &mut v["enemies"][1];
        unit["owner"] = json!(owner);
        unit["x"] = json!(x);
        unit["y"] = json!(20);
        let w = World::read(&v).unwrap();
        let g = Geography::default();
        let ids = Registry::default().advance(&w, &book);
        let policy = Default::default();
        let mut intel = Intel::read(&w, &book, policy);
        crate::memory::Memory::default().observe(&w, &g, &book, &mut intel, policy);
        for c in intel.knowledge.contacts.iter_mut().filter(|c| !c.fixed) {
            c.previous = previous.map(|p| Cell(p, 20));
        }
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &g,
            book: &book,
            intel: &intel,
            policy,
        };
        let foes = forces::scan(&t, tank);
        let target = foes.iter().find(|e| e.fixed).unwrap();
        let enemy = forces::estimate(&t, &foes, tank, Some(target), 1800, None, &[]);
        let r = &enemy.relief;
        assert_eq!(
            (r.local, r.reinforce, r.other_front, enemy.input.mobile),
            (local, support, away, local + support),
            "{case}: yard={yard}, owner={owner}, x={x}, previous={previous:?}"
        );
    }
}

#[test]
fn recruits_must_arrive_and_a_bad_armor_match_is_not_extra_hidden_stock() {
    for (x, island, delivers) in [(88, false, true), (35, false, true), (35, true, false)] {
        let mut v = scenario(2, 0);
        v["enemies"].as_array_mut().unwrap().push(json!({"id":"factory","owner":"red","type":"NAWEAP","category":"building","x":x,"y":20,"health":100}));
        let mut c = Bench {
            enemy_output: 3000,
            ..Default::default()
        };
        let op = c.step(&mut board(island), &v).op;
        assert_eq!(op.enemy.input.hidden, 0, "{:?}", op.diagnostic());
        assert_eq!(
            op.enemy.input.delivery == 0,
            x == 88,
            "{:?}",
            op.diagnostic()
        );
        assert_eq!(
            op.requirement.reinforcements > 0,
            delivers,
            "{x} {island} {:?}",
            op.diagnostic()
        );
    }
}

#[test]
fn rejoin_a_committed_front_without_waiving_the_assault_gate() {
    let mut b = Bench {
        allow: true,
        ..Default::default()
    };
    let mut g = board(false);
    let mut v = scenario(7, 3);
    let first = b.step(&mut g, &v);
    assert!(
        first.events.contains(&"campaign_launch"),
        "{:?}",
        first.op.diagnostic()
    );
    for j in 0..3 {
        v["units"][j]["x"] = json!(60 + j);
    }
    for dt in (16..=160).step_by(16) {
        v["frame"] = json!(4800 + dt);
        let split = b.step(&mut g, &v);
        assert!(
            split.op.advancing && split.events.contains(&"campaign_join"),
            "{dt} {:?} {:?} {:?}",
            split.events,
            split.roles,
            split.op.diagnostic()
        );
        assert!(!split.roles.contains(&Role::Advance));
        assert!(!split.op.engaged);
    }
    for j in 3..7 {
        v["units"][j]["x"] = json!(59 + j % 3);
    }
    v["frame"] = json!(4976);
    let fit = b.step(&mut g, &v);
    assert!(
        fit.op.advancing && fit.roles.contains(&Role::Advance),
        "{:?} {:?}",
        fit.events,
        fit.op.diagnostic()
    );
    v["frame"] = json!(4992);
    b.reserved = 7;
    let unavailable = b.step(&mut g, &v);
    assert!(!unavailable.events.contains(&"campaign_join"));
}

#[test]
fn assault_takes_fire_without_losing_its_own_members_to_a_duplicate_guard() {
    for base in [false, true] {
        let mut v = scenario(11, 2);
        let mut b = Bench {
            allow: true,
            ..Default::default()
        };
        let mut g = board(false);
        for j in 1..8 {
            v["units"][j]["x"] = json!(73 + j % 3);
        }
        if base {
            v["buildings"].as_array_mut().unwrap().push(json!({"id":"forward","type":"NAWEAP","category":"building","x":73,"y":17,"health":100}));
        }
        let first = b.step(&mut g, &v);
        assert!(
            first.events.contains(&"campaign_launch"),
            "{:?}",
            first.op.diagnostic()
        );
        v["frame"] = json!(4816);
        v["units"][2]["health"] = json!(90);
        v["enemies"][1]["x"] = json!(80);
        let hit = b.step(&mut g, &v);
        assert_eq!(
            hit.events.contains(&"campaign_front_contact"),
            !base,
            "{base} {:?} {:?}",
            hit.events,
            hit.roles
        );
        if base {
            assert!(hit.roles.contains(&Role::Intercept));
            assert!(
                hit.events.contains(&"campaign_local_guard"),
                "{:?} {:?} {:?}",
                hit.events,
                hit.roles,
                hit.op.diagnostic()
            );
        } else {
            assert!(
                hit.roles.iter().filter(|&&r| r == Role::Advance).count() >= 5,
                "{:?}",
                hit.roles
            );
        }
    }
}

#[test]
fn rear_losses_are_not_a_failed_siege_or_a_source_of_instant_replacements() {
    for change in ["alias", "home", "reinforcement", "damaged", "reassigned"] {
        let mut b = Bench {
            allow: true,
            ..Default::default()
        };
        let mut g = board(false);
        let mut v = scenario(14, 0);
        for i in 0..8 {
            v["units"][i]["x"] = json!(72 + i % 4);
        }
        let first = b.step(&mut g, &v);
        assert!(
            first.events.contains(&"campaign_launch"),
            "{:?}",
            first.op.diagnostic()
        );
        v["frame"] = json!(4816);
        let engaged = b.step(&mut g, &v);
        assert!(engaged.op.engaged, "{:?}", engaged.op.diagnostic());
        assert!(engaged.op.impact.checked > 0 && engaged.op.impact.lost == 0);
        v["frame"] = json!(4832);
        let units = v["units"].as_array_mut().unwrap();
        match change {
            "home" => units.truncate(8),
            "reinforcement" => {
                // Four fresh main battle tanks at home replace the exact
                // *global* value of the four lost at the objective.
                for (j, u) in units.iter_mut().take(4).enumerate() {
                    u["x"] = json!(8 + j);
                    u["y"] = json!(26);
                }
            }
            "damaged" => {
                for u in units.iter_mut().take(8) {
                    u["health"] = json!(60);
                }
            }
            "reassigned" => {
                for u in units.iter_mut().take(8) {
                    u["mode"] = json!("repair");
                }
            }
            _ => {}
        }
        for (j, u) in units.iter_mut().enumerate() {
            u["id"] = json!(format!("changed{j}"));
        }
        let x = b.step(&mut g, &v);
        let failed = matches!(change, "reinforcement" | "damaged");
        assert_eq!(
            x.op.event == Some("repulsed"),
            failed,
            "{change} {:?}",
            x.op.diagnostic()
        );
        assert_eq!(
            x.op.impact.lost > 0,
            failed,
            "{change} {:?}",
            x.op.diagnostic()
        );
        assert_eq!(x.op.losses, usize::from(failed));
    }
}

#[test]
fn a_shortfall_preserves_a_safe_forward_camp_only_for_the_same_goal_and_time_window() {
    let camp = Cell(43, 20);
    for change in ["time", "fire", "goal"] {
        let mut b = Bench::default();
        let mut g = board(false);
        let mut v = scenario(5, 4);
        b.planner.stage = Some(camp);
        b.planner.stage_goal = Some(OBJECTIVE);
        b.planner.stage_ready = Some(4800);
        for dt in [0, 160, 320] {
            v["frame"] = json!(4800 + dt);
            let step = b.step(&mut g, &v);
            assert_eq!(
                step.op.staging,
                Some(camp),
                "{change} {dt} {:?}",
                step.op.diagnostic()
            );
            assert!(!step.op.allocation.now.assault);
            if dt == 0 && change != "time" {
                break;
            }
        }
        v["frame"] = json!(4816);
        match change {
            "time" => {
                v["frame"] = json!(5136);
            }
            "fire" => {
                v["enemies"].as_array_mut().unwrap().push(json!({"id":"raider","type":"HTNK","owner":"red","category":"vehicle","x":camp.0,"y":camp.1,"health":100}));
            }
            _ => {
                b.planner.stage_goal = Some(Cell(12, 33));
            }
        }
        let step = b.step(&mut g, &v);
        assert_ne!(
            step.op.staging,
            Some(camp),
            "{change} {:?}",
            step.op.diagnostic()
        );
        assert!(!step.roles.contains(&Role::Advance));
    }
}

#[test]
fn only_an_issued_exit_in_an_overmatched_district_outranks_a_new_damage_alarm() {
    for (allow, disabled) in [(true, false), (false, false), (true, true)] {
        let mut g = board(false);
        let mut b = Bench {
            allow,
            ..Default::default()
        };
        if disabled {
            b.opt = vec!["--ablate", "disengage"];
        }
        let mut v = scenario(3, 5);
        for i in 0..3 {
            v["units"][i]["x"] = json!(82 + i);
        }
        let first = b.step(&mut g, &v);
        assert!(
            first.op.required > first.op.available,
            "{:?}",
            first.op.diagnostic()
        );
        let sent = first
            .orders
            .iter()
            .filter(|v| v.contains(":march:"))
            .count();
        assert_eq!(sent > 0, allow, "{:?} {:?}", first.orders, first.roles);
        v["frame"] = json!(4816);
        v["units"][1]["health"] = json!(75);
        let second = b.step(&mut g, &v);
        assert_eq!(
            second.events.contains(&"column_campaign_return"),
            allow && !disabled,
            "{:?} {:?}",
            second.events,
            second.roles
        );
        if allow && !disabled {
            assert_eq!(
                second
                    .roles
                    .iter()
                    .filter(|&&o| o == Role::Withdraw)
                    .count(),
                sent
            );
        } else {
            assert!(
                second.roles.contains(&Role::Intercept),
                "{:?}",
                second.roles
            );
        }
    }
}

#[test]
fn a_recent_combat_handoff_still_counts_once_until_the_column_leaves_contact() {
    for threat in [true, false] {
        let mut b = Bench {
            allow: true,
            ..Default::default()
        };
        let mut g = board(false);
        let mut v = scenario(5, 0);
        for i in 0..5 {
            v["units"][i]["x"] = json!(72 + i);
        }
        let start = b.step(&mut g, &v);
        assert!(start.events.contains(&"campaign_launch"));
        b.reserved = 5;
        if threat {
            v["enemies"].as_array_mut().unwrap().push(json!({"id":"relief","type":"HTNK","owner":"red","category":"vehicle","x":80,"y":21,"health":100}));
        }
        for (dt, hp) in [(16, 100), (32, 80), (48, 80), (64, 55)] {
            v["frame"] = json!(4800 + dt);
            for u in v["units"].as_array_mut().unwrap() {
                u["health"] = json!(hp);
            }
            let step = b.step(&mut g, &v);
            if dt == 48 {
                assert_eq!(
                    step.op.impact.lost,
                    if threat { 900 } else { 0 },
                    "{:?}",
                    step.op.diagnostic()
                );
            }
            if dt == 64 {
                assert_eq!(
                    step.op.event == Some("repulsed"),
                    threat,
                    "{:?}",
                    step.op.diagnostic()
                );
            }
        }
    }
}

#[test]
fn the_previous_withdrawal_cannot_pay_for_a_new_assault() {
    let mut g = board(false);
    let mut b = Bench {
        allow: true,
        retreat: true,
        ..Default::default()
    };
    let mut v = scenario(8, 1);
    for i in 0..8 {
        v["units"][i]["x"] = json!(60 + i % 4);
    }
    let first = b.step(&mut g, &v);
    assert!(first.events.contains(&"campaign_launch"));
    v["frame"] = json!(4816);
    let second = b.step(&mut g, &v);
    assert!(second.op.allocation.now.assault);
    assert_eq!(
        second
            .roles
            .iter()
            .filter(|&&r| r == Role::Withdraw)
            .count(),
        8
    );
    assert!(second.events.contains(&"column_breakoff_held"));
    assert!(
        !second.events.iter().any(|e| matches!(
            *e,
            "campaign_launch" | "campaign_sustain" | "campaign_control" | "campaign_escort"
        )),
        "{:?}",
        second.events
    );
}

fn frontier_force() -> Value {
    let mut v = scenario(12, 16);
    v["enemies"].as_array_mut().unwrap().push(json!({
        "id":"extractor","owner":"red","type":"NAREFN","category":"building","x":65,"y":20,"health":100
    }));
    v
}

#[test]
fn side_pressure_requires_marginal_loss_and_keeps_the_siege_closed() {
    for (code, premium, cut, adjustment, unsafe_blast, expected) in [
        ("BASE", 2200, false, 0, false, true),
        ("BASE", 0, false, 0, false, false),
        ("BASE", 2200, false, 0, true, false),
        ("PLANT", 0, true, 800, false, true),
        ("PLANT", 0, false, 800, false, false),
        ("PLANT", 0, true, 0, false, false),
    ] {
        let mut v = frontier_force();
        let site = Cell(65, 20);
        v["enemies"].as_array_mut().unwrap().last_mut().unwrap()["type"] = json!(code);
        let r = Bench::default().observed(&mut board(false), &v, |intel| {
            let e = intel
                .targets
                .iter_mut()
                .find(|e| e.center() == site)
                .unwrap();
            e.technology = premium;
            e.would_cut_power = cut;
            e.disruption.adjustment = adjustment;
            if unsafe_blast {
                e.chain = -e.value - 1;
            }
        });
        assert!(!r.op.allocation.now.assault && !r.roles.contains(&Role::Advance));
        let post = r.op.pressure.filter(|p| p.focus == "technology");
        assert_eq!(
            post.is_some(),
            expected,
            "{code} {premium} {cut} {adjustment} {:?}",
            r.op.diagnostic()
        );
        if let Some(mut p) = post {
            assert_eq!(p.goal, site);
            assert_eq!(p.fire_target(), None);
            p.step = Cell(60, 20);
            assert_eq!(p.fire_target(), Some(site));
        }
    }
}
#[test]
fn a_paid_march_can_keep_nearby_rear_armor_but_never_a_distant_reserve() {
    for (name, delta, disable, expected) in [
        ("close", 10, false, true),
        ("far", 17, false, false),
        ("legacy", 10, true, false),
    ] {
        let mut g = board(false);
        let mut b = Bench {
            allow: true,
            ..Default::default()
        };
        if disable {
            b.opt = vec!["--ablate", "campaign-muster"];
        }
        let mut v = scenario(16, 10);
        for i in 2..16 {
            // Distinct observed cells on both ranks let the registry
            // retain the stationary rear while the front moves three cells.
            v["units"][i]["x"] = json!(if i < 12 { 52 } else { 45 });
            v["units"][i]["y"] = json!(if i < 12 { 13 + i } else { 6 + i });
        }
        let first = b.step(&mut g, &v);
        assert!(
            first.events.contains(&"campaign_launch"),
            "{name} {:?} {:?}",
            first.events,
            first.op.diagnostic()
        );
        assert!(first.orders.iter().any(|s| s.contains("march")));
        v["frame"] = json!(4864);
        // The two actual guards remain home. Ten leaders advance and
        // the remaining four encounter a small or large delay.
        for i in 2..16 {
            v["units"][i]["x"] = json!(55 - if i >= 12 { delta } else { 0 });
        }
        let next = b.step(&mut g, &v);
        assert_eq!(
            next.events.contains(&"campaign_close_rear"),
            expected,
            "{name} {:?} {:?} {:?}",
            next.events,
            next.roles,
            next.op.diagnostic()
        );
        assert_eq!(
            next.roles.contains(&Role::Advance),
            expected,
            "{name} {:?}",
            next.roles
        );
    }
}

#[test]
fn brief_assembly_keeps_only_the_original_close_rear() {
    for (name, elapsed, disabled, keep) in [
        ("short", 16, false, true),
        ("stale", 176, false, false),
        ("old", 16, true, false),
    ] {
        let mut g = board(false);
        let mut b = Bench {
            allow: true,
            ..Default::default()
        };
        if disabled {
            b.opt = vec!["--ablate", "column-memory"];
        }
        let mut v = scenario(16, 10);
        for i in 2..16 {
            v["units"][i]["x"] = json!(if i < 12 { 52 } else { 45 });
            v["units"][i]["y"] = json!(if i < 12 { 13 + i } else { 6 + i });
        }
        let open = b.step(&mut g, &v);
        assert!(open.events.contains(&"campaign_launch"), "{name}");
        // Ten lead tanks move out of reach for a single decision. The four
        // slower ones stay still and retain their unique public tracks.
        for f in (4816..=4800 + elapsed).step_by(16) {
            v["frame"] = json!(f);
            for i in 2..12 {
                v["units"][i]["x"] = json!(59);
            }
            let wait = b.step(&mut g, &v);
            assert!(
                wait.events.contains(&"campaign_join"),
                "{name} {f} {:?}",
                wait.events
            );
            assert!(!wait.roles.contains(&Role::Advance));
        }
        v["frame"] = json!(4816 + elapsed);
        for i in 2..12 {
            v["units"][i]["x"] = json!(55);
        }
        let joined = b.step(&mut g, &v);
        assert_eq!(
            joined.roles.contains(&Role::Advance),
            keep,
            "{name} {:?} {:?}",
            joined.events,
            joined.roles
        );
    }
}

#[test]
fn funded_wave_recalls_the_pressure_line_until_a_real_muster() {
    let mut g = board(false);
    let mut b = Bench {
        allow: true,
        ..Default::default()
    };
    let mut v = scenario(16, 10);
    v["enemies"].as_array_mut().unwrap().push(json!({
        "id":"extractor","owner":"red","type":"NAREFN","category":"building","x":65,"y":20,"health":100
    }));
    for i in 12..16 {
        v["units"][i]["x"] = json!(46 + i % 2);
    }
    let mut old = Bench {
        allow: true,
        opt: vec!["--ablate", "campaign-muster"],
        ..Default::default()
    };
    let legacy = old.step(&mut board(false), &v);
    assert!(
        legacy.roles.contains(&Role::Blockade),
        "events {:?} roles {:?} {:?}",
        legacy.events,
        legacy.roles,
        legacy.op.diagnostic()
    );
    let first = b.step(&mut g, &v);
    assert!(first.events.contains(&"campaign_assemble"));
    assert!(
        first.op.allocation.now.assault && !first.roles.contains(&Role::Advance),
        "{:?} {:?} {:?}",
        first.events,
        first.roles,
        first.op.diagnostic()
    );
    assert!(
        first.roles.contains(&Role::Rally) && !first.roles.contains(&Role::Blockade),
        "{:?} {:?} {:?}",
        first.events,
        first.roles,
        first.op.diagnostic()
    );
    let site = first.op.staging.unwrap();
    v["frame"] = json!(4816);
    for i in 0..16 {
        v["units"][i]["x"] = json!(site.0 + i as i32 % 4);
        v["units"][i]["y"] = json!(site.1 + i as i32 / 4);
    }
    let after = b.step(&mut g, &v);
    assert!(
        after.roles.contains(&Role::Advance),
        "{:?} {:?}",
        after.events,
        after.op.diagnostic()
    );
}

#[test]
fn pressure_is_a_separate_bounded_task_and_never_waives_the_siege_gate() {
    for (disabled, reserved, blocked) in [
        (false, 0, false),
        (true, 0, false),
        (false, 9, false),
        (false, 0, true),
    ] {
        let mut g = board(blocked);
        let mut c = Bench {
            allow: true,
            reserved,
            ..Default::default()
        };
        if disabled {
            c.opt = vec!["--ablate", "campaign-pressure"];
        }
        c.opt.extend(["--tune", "fronts.chokepoint=1"]);
        let r = c.step(&mut g, &frontier_force());
        assert!(!r.op.allocation.now.assault && !r.roles.contains(&Role::Advance));
        assert!(!r.events.contains(&"campaign_chokepoint"), "{:?}", r.roles);
        let expected = !disabled && reserved == 0 && !blocked;
        assert_eq!(
            r.roles.contains(&Role::Blockade),
            expected,
            "{disabled} {reserved} {blocked} {:?} {:?}",
            r.events,
            r.op.diagnostic()
        );
        if expected {
            let post = r.op.pressure.unwrap();
            assert_eq!(post.goal, Cell(65, 20));
            assert_eq!(post.focus, "producer");
            assert!(post.step.0 > 18 && post.step.0 < 34);
            assert!(r.orders.iter().any(|s| s.contains(":march:")));
            assert!(
                r.roles.contains(&Role::Cover),
                "events {:?} roles {:?} {:?}",
                r.events,
                r.roles,
                r.op.diagnostic()
            );
        }
    }
}

#[test]
fn an_exposed_first_leg_cannot_promise_a_shot_inside_a_factory_reserve() {
    let mut v = frontier_force();
    v["enemies"].as_array_mut().unwrap().push(json!({
        "id":"reserve","owner":"red","type":"NAWEAP","category":"building",
        "x":67,"y":23,"health":100
    }));
    let r = Bench::default().step(&mut board(false), &v);
    assert!(
        r.op.pressure.is_none_or(|p| p.goal != Cell(65, 20)),
        "{:?}",
        r.op.diagnostic()
    );
    assert!(!r.roles.contains(&Role::Advance));
}

#[test]
fn release_the_next_post_only_after_the_column_arrives_and_holds() {
    let mut c = Bench {
        allow: true,
        ..Default::default()
    };
    let mut g = board(false);
    let mut v = frontier_force();
    let first = c.step(&mut g, &v).op.pressure.unwrap();
    for f in [16, 32, 48, 64, 80, 96, 112, 128, 144, 160] {
        v["frame"] = json!(4800 + f);
        v["tick"] = json!(300 + f / 16);
        if f == 96 {
            for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
                u["x"] = json!(first.step.0 + i as i32 % 4 - 2);
                u["y"] = json!(first.step.1 + i as i32 / 4 - 1);
            }
        }
        let r = c.step(&mut g, &v);
        let post = r.op.pressure.unwrap();
        if f < 160 {
            assert_eq!(post.step, first.step, "{f}");
        } else {
            assert!(post.step.0 > first.step.0 + 5 && post.step.0 < first.step.0 + 19);
            assert_eq!(post.goal, first.goal);
        }
        assert!(!r.op.advancing);
    }
}

#[test]
fn an_arriving_enemy_group_invalidates_the_same_pressure_leg() {
    let mut c = Bench {
        allow: true,
        ..Default::default()
    };
    let mut g = board(false);
    let mut v = frontier_force();
    let first = c.step(&mut g, &v).op.pressure.unwrap();
    for i in 0..12 {
        v["enemies"].as_array_mut().unwrap().push(json!({
            "id":format!("intercept{i}"),"owner":"red","type":"HTNK","category":"vehicle",
            "x":first.step.0+i%4,"y":first.step.1+i/4,"health":100
        }));
    }
    v["frame"] = json!(4816);
    let r = c.step(&mut g, &v);
    assert!(r.op.pressure.is_none_or(|p| p.step.d(first.step) > 144));
    assert!(!r.roles.contains(&Role::Advance));
}

#[test]
fn try_a_safe_detour_before_holding_the_last_supported_post() {
    for guards in [8, 12] {
        let mut c = Bench {
            allow: true,
            ..Default::default()
        };
        let mut g = board(false);
        let mut v = frontier_force();
        let initial = c.step(&mut g, &v).op.pressure.unwrap();
        for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
            u["x"] = json!(initial.step.0 + i as i32 % 4 - 2);
            u["y"] = json!(initial.step.1 + i as i32 / 4 - 1);
        }
        for f in [16, 32, 48, 64, 80] {
            v["frame"] = json!(4800 + f);
            v["tick"] = json!(300 + f / 16);
            if f == 80 {
                // Eight tanks still permit the northern detour. Cover both
                // next legs without threatening the post already occupied.
                for i in 0..guards {
                    v["enemies"].as_array_mut().unwrap().push(json!({
                    "id":format!("reserves{i}"),"owner":"red","type":"HTNK","category":"vehicle",
                    "x":initial.step.0+24+i%3,"y":initial.step.1+i/3,"health":100
                }));
                }
            }
            let r = c.step(&mut g, &v);
            let p =
                r.op.pressure
                    .unwrap_or_else(|| panic!("{f} {guards} {:?}", r.op.diagnostic()));
            if guards == 8 && f == 80 {
                assert!(p.step.0 > initial.step.0 && p.step.1 + 5 < initial.step.1);
                assert!(p.minimum <= r.op.allocation.now.primary as i32 * r.op.unit_price());
                continue;
            }
            assert_eq!(p.step, initial.step, "{f} {:?}", r.op.diagnostic());
            assert_eq!(p.goal, initial.goal);
            if f == 80 {
                assert!(p.held >= 64 && p.peak > 0);
            }
        }
    }
}

#[test]
fn confirmed_capacity_loss_changes_reassessment_but_not_the_stop_loss() {
    for case in [
        "gone", "intact", "fog", "brief", "replaced", "mobile", "disabled",
    ] {
        let mut c = Bench {
            allow: true,
            ..Default::default()
        };
        if case == "disabled" {
            c.opt = vec!["--ablate", "campaign-gains"];
        }
        let mut g = board(false);
        let mut v = scenario(7, 0);
        for i in 0..7 {
            v["units"][i]["x"] = json!(71 + i % 3);
        }
        v["enemies"].as_array_mut().unwrap().push(json!({"id":"extractor","owner":"red","type":"NAREFN","category":"building","x":87,"y":24,"health":100}));
        let start = c.step(&mut g, &v);
        assert!(start.op.allocation.now.assault);
        for f in [16, 32, 48, 64] {
            v["frame"] = json!(4800 + f);
            v["tick"] = json!(300 + f / 16);
            if f == 32 && case != "intact" {
                v["enemies"][0]["health"] = json!(15);
            }
            if f == 48 {
                v["enemies"].as_array_mut().unwrap().remove(0);
                if case == "fog" {
                    v["exploredTerrain"] = json!([]);
                }
                if case == "mobile" {
                    // A rules-defined deployment vehicle just outside the
                    // 24-cell factory window can still be the lost yard.
                    v["enemies"].as_array_mut().unwrap().push(json!({"id":"rig","type":"RIG","owner":"red","category":"vehicle","x":62,"y":22,"health":15}));
                }
                if case == "replaced" {
                    v["enemies"].as_array_mut().unwrap().push(json!({"id":"replacement","type":"GACNST","owner":"red","category":"building","x":91,"y":22,"health":100}));
                }
            }
            let finish = f == if case == "brief" { 48 } else { 64 };
            if finish {
                v["units"].as_array_mut().unwrap().truncate(4);
            }
            let r = c.step(&mut g, &v);
            if finish {
                let progress = case == "gone";
                assert_eq!(
                    r.op.event,
                    Some(if progress { "consolidate" } else { "repulsed" }),
                    "{case} {:?}",
                    r.op.diagnostic()
                );
                assert!(r.op.pause && r.op.recall && !r.op.allocation.now.assault);
                assert_eq!(r.op.losses, usize::from(!progress));
                assert_eq!(r.op.gains.major, usize::from(progress));
                break;
            }
        }
    }
}

#[test]
fn hypothetical_mine_cannot_steal_the_last_vehicle_from_an_active_column() {
    // The loss forecast can lift a four-vehicle requirement to five.
    // Keep that veto, then isolate the handoff at exactly four vehicles.
    let mut plain = Bench {
        allow: true,
        ..Default::default()
    };
    let waiting = plain.step(&mut board(false), &scenario(4, 3));
    assert_eq!(waiting.op.required, 4);
    assert_eq!(waiting.op.gate_final, 5);
    assert!(!waiting.op.allocation.now.assault && !waiting.roles.contains(&Role::Advance));
    for case in [
        "plan", "queued", "mobile", "risk", "disabled", "extra", "transfer",
    ] {
        let mut c = Bench {
            allow: true,
            opt: vec!["--tune", "operations.gate_max=4"],
            ..Default::default()
        };
        if case == "disabled" {
            c.opt.extend(["--ablate", "campaign-follow"]);
        }
        let mut g = board(false);
        let mut v = scenario(4, 3);
        let first = c.step(&mut g, &v);
        assert!(
            first.roles.contains(&Role::Advance),
            "{:?}",
            first.op.diagnostic()
        );
        assert_eq!(first.op.required, 4, "{:?}", first.op.diagnostic());
        field(&mut g, SITE, 128);
        c.market.plan_field(SITE, 6400);
        v["frame"] = json!(4816);
        v["tick"] = json!(301);
        let reinforce = |v: &mut Value| {
            v["units"]
                .as_array_mut()
                .unwrap()
                .push(scenario(5, 0)["units"][4].clone());
        };
        match case {
            "queued" => {
                v["production"] = json!([{
                    "category":"vehicle", "type":"RIG","progress":15,"state":"building"
                }]);
            }
            "mobile" => {
                v["units"].as_array_mut().unwrap().push(json!({
                    "id":"mobile","type":"RIG","category":"vehicle","x":18,"y":25,"health":100
                }));
            }
            "risk" => {
                v["enemies"].as_array_mut().unwrap().push(json!({
                    "id":"guard","type":"HTNK","owner":"red","category":"vehicle",
                    "x":32,"y":27,"health":100
                }));
            }
            "extra" => reinforce(&mut v),
            "transfer" => c.market.destination = Some(SITE),
            _ => {}
        }
        let step = c.step(&mut g, &v);
        let hold = case == "plan";
        let diag = step.op.diagnostic().unwrap();
        assert!(step.op.advancing, "{case} {diag}");
        assert_eq!(diag["escortDelayed"], hold, "{case} {diag}");
        assert_eq!(step.op.allocation.now.escort == 0, hold, "{case} {diag}");
        assert_eq!(
            step.roles.contains(&Role::Advance),
            hold || case == "extra",
            "{case} {:?} {diag}",
            step.roles
        );
        if hold {
            assert_eq!(step.escorts, 0);
            assert!(!step.op.screened && step.op.committed == 0);
            assert_eq!(step.op.escort, Some(SITE));
            assert_eq!(diag["later"][1], 1);

            v["frame"] = json!(4832);
            v["tick"] = json!(302);
            reinforce(&mut v);
            let arrived = c.step(&mut g, &v);
            assert!(arrived.op.allocation.now.assault && arrived.escorts == 1);
            assert_eq!(arrived.op.diagnostic().unwrap()["escortDelayed"], false);

            // Losing a fraction of our mobile strength may break the
            // main assault. It cannot return an already staffed escort
            // to the pool of speculative assignments.
            v["frame"] = json!(4848);
            v["tick"] = json!(303);
            for u in v["units"].as_array_mut().unwrap() {
                u["health"] = json!(90);
            }
            let staffed = c.step(&mut g, &v);
            assert_eq!(staffed.op.available, 4);
            assert!(staffed.op.allocation.now.escort > 0 && !staffed.op.allocation.now.assault);
            assert_eq!(staffed.op.diagnostic().unwrap()["escortDelayed"], false);
        }
    }
}

#[test]
fn an_established_escort_holds_a_new_yard_until_real_defenses_take_over() {
    for case in [
        "hold",
        "disabled",
        "planned",
        "armed",
        "withdrawn",
        "other_site",
    ] {
        let mut c = Bench {
            allow: true,
            ..Default::default()
        };
        if case == "disabled" {
            c.opt = vec!["--ablate", "steady-posts"];
        }
        let mut g = board(false);
        let mut v = scenario(5, 10);
        c.market.destination = Some(SITE);
        for i in 0..2 {
            v["units"][i]["x"] = json!(28 + i);
            v["units"][i]["y"] = json!(26 + i);
        }
        let escort = c.step(&mut g, &v);
        assert!(escort.escorts > 0, "{case} {:?}", escort.op.diagnostic());
        c.market.destination = None;
        c.bridgehead = Some(if case == "other_site" {
            Cell(60, 20)
        } else {
            SITE
        });
        if case != "planned" {
            v["buildings"].as_array_mut().unwrap().push(json!({
                "id":"forward","type":"NACNST","category":"building","x":31,"y":27,"health":100
            }));
        }
        if case == "withdrawn" {
            c.reserved = 2;
        }
        let tower =
            json!({"id":"gun","type":"POST","category":"building","x":35,"y":27,"health":100});
        if case == "armed" {
            v["buildings"].as_array_mut().unwrap().push(tower.clone());
        }
        for n in 1..=3 {
            v["frame"] = json!(4800 + 16 * n);
            v["tick"] = json!(300 + n);
            if n == 3 && case == "hold" {
                v["buildings"].as_array_mut().unwrap().push(tower.clone());
            }
            let step = c.step(&mut g, &v);
            let post = step
                .events
                .iter()
                .filter(|&&e| e == "campaign_bridge_guard")
                .count();
            assert_eq!(
                post,
                usize::from(case == "hold" && n < 3),
                "{case} {n} {:?} {:?}",
                step.events,
                step.op.diagnostic()
            );
            if post > 0 {
                assert!(step.roles.contains(&Role::Cover));
                assert_eq!(step.escorts, 0);
            }
        }
    }
}
#[test]
fn ground_spawner_counts_toward_assault_power() {
    let book = crate::rules::tests::compile(
        "[VehicleTypes]\n5=HTNK\n6=V3\n[HTNK]\nCost=900\nArmor=heavy\nStrength=400\nSpeed=6\nPrimary=Gun\n[Gun]\nDamage=90\nROF=45\nRange=5\n[V3]\nCost=800\nArmor=light\nStrength=150\nSpeed=4\nPrimary=Launch\nSpawns=V3ROCKET\nSpawnsNumber=1\n[Launch]\nDamage=1\nSpawner=yes\nRange=18\nMinimumRange=5\nROF=150\n[Splash]\nVerses=1,1,1,1,1,1,1,1,1,1,0",
    );
    let v = json!({
        "tick": 16, "frame": 16, "rally": [10, 10],
        "units": [
            {"id": "v1", "type": "V3", "category": "vehicle", "x": 10, "y": 10, "health": 100, "capabilities": ["march"]},
            {"id": "v2", "type": "V3", "category": "vehicle", "x": 11, "y": 10, "health": 20, "capabilities": ["march"]}
        ],
        "buildings": [], "enemies": [], "neutralBuildings": [], "actions": [], "terrain": [], "production": [],
        "economy": {"credits": 1000, "powerOutput": 100, "powerDrain": 20}
    });
    let w = World::read(&v).unwrap();
    let mut reg = Registry::default();
    let ids = reg.advance(&w, &book);
    let map = Geography::default();
    let intel = Intel::read(&w, &book, Default::default());
    let turn = Turn {
        w: &w,
        map: &map,
        book: &book,
        intel: &intel,
        ids: &ids,
        policy: Default::default(),
    };
    let ref_tank = book.get("HTNK", "vehicle", 0, None);
    assert!(power(w.units[0], book.profile(w.units[0]), ref_tank) > 0);
    assert_eq!(power(w.units[1], book.profile(w.units[1]), ref_tank), 0);
    let _ = turn;
}

#[test]
fn gate_discount_has_one_cap_for_muster_count_and_operation_gate() {
    use crate::options::Options;
    use buro_strategy::campaign::Requirement;
    use buro_strategy::timing::TimingReport;

    let policy = |args: &[&str]| {
        Options::parse(args.iter().map(std::ffi::OsString::from))
            .unwrap()
            .policy
    };
    let stored = |p: &crate::options::Policy, window| Directive {
        timing: TimingReport {
            gate_discount_bps: super::gate_discount_bps(p, &window),
            ..Default::default()
        },
        requirement: Requirement {
            cost: 10_000,
            ..Default::default()
        },
        ..Default::default()
    };
    // Windows the analyzer can produce against caps below, at and above them.
    for window in [1_200_u32, 1_800, 2_200, 2_500] {
        for (cap, knob) in [
            (0, "0"),
            (1_000, "10"),
            (2_000, "20"),
            (2_500, "25"),
            (2_800, "28"),
            (3_000, "30"),
        ] {
            let p = policy(&["--tune", &format!("timing.gate_discount_cap_pct={knob}")]);
            let report = TimingReport {
                gate_discount_bps: window,
                ..Default::default()
            };
            let expected = window.min(cap);
            assert_eq!(
                super::gate_discount_bps(&p, &report),
                expected,
                "window {window} cap {knob}"
            );
            // The stored report, the muster count and the operation gate use the same value.
            let directive = stored(&p, report);
            assert_eq!(directive.timing.gate_discount_bps, expected);
            assert_eq!(
                directive.gate(),
                10_000 - expected as i32,
                "window {window} cap {knob}"
            );
        }
    }
    // Cap zero and an ablated timing module both disable the discount.
    for p in [
        policy(&["--tune", "timing.gate_discount_cap_pct=0"]),
        policy(&["--ablate", "timing-windows"]),
    ] {
        let report = TimingReport {
            gate_discount_bps: 2_500,
            ..Default::default()
        };
        assert_eq!(super::gate_discount_bps(&p, &report), 0);
        assert_eq!(stored(&p, report).gate(), 10_000);
    }
}

#[test]
fn scale_muster_gate_applies_and_gates_director_reaction_and_pomcp() {
    use buro_strategy::{
        director::{StrategicAllocation, StrategicPosture},
        lanchester::BattlePrediction,
        pomcp::{EventTrigger, PomcpPlan},
        reactions::ReactionReport,
        timing::TimingReport,
    };

    let book = crate::rules::tests::compile("[VehicleTypes]\n1=HTNK\n[HTNK]\nCost=900");
    let v = json!({
        "tick": 1, "frame": 16, "rally": [10, 10],
        "units": [], "buildings": [], "enemies": [], "neutralBuildings": [],
        "actions": [], "terrain": [], "production": [],
        "economy": {"credits": 1000, "powerOutput": 100, "powerDrain": 20}
    });
    let w = World::read(&v).unwrap();
    let mut reg = Registry::default();
    let ids = reg.advance(&w, &book);
    let map = Geography::default();

    struct Case {
        id: &'static str,
        ablate: &'static [&'static str],
        need: usize,
        scale_bps: u32,
        cvar_penalty: i64,
        pomcp_root: StrategicPosture,
        pomcp_value: i64,
        pomcp_sims: u32,
        pomcp_trigger: Option<EventTrigger>,
        expected: usize,
    }
    let cases = [
        Case {
            id: "baseline_defaults_unchanged",
            ablate: &[],
            need: 10,
            scale_bps: 0,
            cvar_penalty: 0,
            pomcp_root: StrategicPosture::Wait,
            pomcp_value: 0,
            pomcp_sims: 0,
            pomcp_trigger: None,
            expected: 10,
        },
        Case {
            id: "pomcp_attack_discount",
            ablate: &[],
            need: 10,
            scale_bps: 10_000,
            cvar_penalty: 0,
            pomcp_root: StrategicPosture::Attack,
            pomcp_value: 400,
            pomcp_sims: 64,
            pomcp_trigger: Some(EventTrigger::WindowOpened),
            expected: 9,
        },
        Case {
            id: "pomcp_attack_nonpositive_value_counterexample",
            ablate: &[],
            need: 10,
            scale_bps: 10_000,
            cvar_penalty: 0,
            pomcp_root: StrategicPosture::Attack,
            pomcp_value: 0,
            pomcp_sims: 64,
            pomcp_trigger: Some(EventTrigger::WindowOpened),
            expected: 10,
        },
        Case {
            id: "pomcp_defend_under_attack_caution",
            ablate: &[],
            need: 10,
            scale_bps: 10_000,
            cvar_penalty: 0,
            pomcp_root: StrategicPosture::Defend,
            pomcp_value: 200,
            pomcp_sims: 64,
            pomcp_trigger: Some(EventTrigger::BaseUnderAttack),
            expected: 11,
        },
        Case {
            id: "pomcp_wait_new_tech_caution",
            ablate: &[],
            need: 10,
            scale_bps: 10_000,
            cvar_penalty: 0,
            pomcp_root: StrategicPosture::Wait,
            pomcp_value: 100,
            pomcp_sims: 64,
            pomcp_trigger: Some(EventTrigger::NewEnemyTech),
            expected: 11,
        },
        Case {
            id: "pomcp_defend_window_opened_counterexample",
            ablate: &[],
            need: 10,
            scale_bps: 10_000,
            cvar_penalty: 0,
            pomcp_root: StrategicPosture::Defend,
            pomcp_value: 200,
            pomcp_sims: 64,
            pomcp_trigger: Some(EventTrigger::WindowOpened),
            expected: 10,
        },
        Case {
            id: "pomcp_missing_trigger_or_zero_sims_counterexample",
            ablate: &[],
            need: 10,
            scale_bps: 10_000,
            cvar_penalty: 0,
            pomcp_root: StrategicPosture::Defend,
            pomcp_value: 200,
            pomcp_sims: 0,
            pomcp_trigger: Some(EventTrigger::BaseUnderAttack),
            expected: 10,
        },
        Case {
            id: "pomcp_ablated_counterexample",
            ablate: &["--ablate", "strategic-pomcp"],
            need: 10,
            scale_bps: 10_000,
            cvar_penalty: 0,
            pomcp_root: StrategicPosture::Defend,
            pomcp_value: 200,
            pomcp_sims: 64,
            pomcp_trigger: Some(EventTrigger::BaseUnderAttack),
            expected: 10,
        },
        Case {
            id: "gate_clamped_lower_bound_2_and_upper_bound_128",
            ablate: &[],
            need: 2,
            scale_bps: 7_000,
            cvar_penalty: 0,
            pomcp_root: StrategicPosture::Attack,
            pomcp_value: 500,
            pomcp_sims: 64,
            pomcp_trigger: Some(EventTrigger::WindowOpened),
            expected: 2,
        },
        Case {
            id: "gate_clamped_upper_bound_128",
            ablate: &[],
            need: 120,
            scale_bps: 12_500,
            cvar_penalty: 2_000,
            pomcp_root: StrategicPosture::Defend,
            pomcp_value: 500,
            pomcp_sims: 64,
            pomcp_trigger: Some(EventTrigger::MajorBattleLoss),
            expected: 128,
        },
    ];

    let timing = TimingReport::default();
    let prediction = BattlePrediction::default();
    for c in cases {
        let policy = Options::parse(c.ablate.iter().map(std::ffi::OsString::from))
            .unwrap()
            .policy;
        let mut intel = Intel::read(&w, &book, policy);
        intel.directive.development.allocation = StrategicAllocation {
            muster_gate_scale_bps: c.scale_bps,
            ..Default::default()
        };
        intel.directive.development.reaction = ReactionReport {
            cvar_penalty: c.cvar_penalty,
            ..Default::default()
        };
        intel.directive.development.pomcp = PomcpPlan {
            best_root: c.pomcp_root,
            root_value: c.pomcp_value,
            simulations: c.pomcp_sims,
            trigger: c.pomcp_trigger,
        };
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            intel: &intel,
            ids: &ids,
            policy,
        };
        let got = scale_muster_gate(
            c.need,
            &t,
            &timing,
            &prediction,
            &t.intel.directive.development.pomcp,
        );
        assert_eq!(got, c.expected, "case {}", c.id);
    }
}

#[test]
fn operations_plan_assault_respects_director_reaction_and_pomcp_gates() {
    use buro_strategy::{
        director::{StrategicAllocation, StrategicPosture},
        pomcp::{EventTrigger, PomcpPlan},
        reactions::ReactionReport,
    };

    let run = |ablate: &[&str], scale_bps: u32, cvar_penalty: i64, pomcp: PomcpPlan| -> Directive {
        let mut g = board(false);
        field(&mut g, SITE, 120);
        let mut v = scenario(8, 5);
        v["buildings"] = json!([
            {"id":"yard","type":"NACNST","category":"building","x":HOME.0,"y":HOME.1,"health":100},
            {"id":"fac","type":"NAWEAP","category":"building","x":HOME.0 + 2,"y":HOME.1,"health":100}
        ]);
        let w = World::read(&v).unwrap();
        let mut b = compile(
            "[VehicleTypes]\n12=HTNK\n[HTNK]\nSpeed=6\nCost=900\nStrength=400\nArmor=heavy\nPrimary=Gun\n[BuildingTypes]\n10=NACNST\n11=GACNST\n13=NAWEAP\n[NAWEAP]\nCost=2000\nStrength=1000\nFactory=UnitType\n[NACNST]\nArmor=wood\nStrength=1000\nCost=3000\n[GACNST]\nConstructionYard=yes\nArmor=wood\nStrength=1000\nCost=3000\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1",
        );
        b.ore = 25;
        let mut reg = Registry::default();
        let ids = reg.advance(&w, &b);
        let base = ["--ablate", "lanchester-power", "--ablate", "timing-windows"];
        let opt = base
            .into_iter()
            .chain(ablate.iter().copied())
            .collect::<Vec<_>>();
        let policy = Options::parse(with_legacy_gates(&opt)).unwrap().policy;
        g.update(&w);
        let mut intel = Intel::read(&w, &b, policy);
        intel.directive = crate::campaign::Directive {
            phase: Phase::Advance,
            push: 4,
            objective: Some(OBJECTIVE),
            home: Some(HOME),
            field: 7200,
            ..Default::default()
        };
        intel.directive.development.allocation = StrategicAllocation {
            muster_gate_scale_bps: scale_bps,
            ..Default::default()
        };
        intel.directive.development.reaction = ReactionReport {
            cvar_penalty,
            ..Default::default()
        };
        intel.directive.development.pomcp = pomcp;
        let mut planner = Commander::default();
        let activity = Activity::default();
        let market = Investment::default();
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &g,
            book: &b,
            intel: &intel,
            policy,
        };
        planner.plan(&t, &market, &activity)
    };

    // Baseline: 8 tanks (7 free after guard=1) vs 5 enemy tanks + GACNST -> required=7, assault=true.
    let baseline = run(&[], 10_000, 0, PomcpPlan::default());
    assert!(
        baseline.allocation.now.assault,
        "{:?}",
        baseline.diagnostic()
    );

    // POMCP Defend under BaseUnderAttack raises gate and blocks assault unless ablated.
    let pomcp_defend = PomcpPlan {
        best_root: StrategicPosture::Defend,
        root_value: 250,
        simulations: 64,
        trigger: Some(EventTrigger::BaseUnderAttack),
    };
    let cautious_pomcp = run(&[], 10_000, 0, pomcp_defend.clone());
    assert!(
        !cautious_pomcp.allocation.now.assault,
        "{:?}",
        cautious_pomcp.diagnostic()
    );
    let ablated_pomcp = run(&["--ablate", "strategic-pomcp"], 10_000, 0, pomcp_defend);
    assert!(
        ablated_pomcp.allocation.now.assault,
        "{:?}",
        ablated_pomcp.diagnostic()
    );
}

#[test]
fn guard_and_escort_latches_hold_reductions_but_allow_immediate_increases() {
    let mut hold = 0usize;
    let mut at = None;
    let mut changes = 0u32;
    assert_eq!(latch(2, &mut hold, &mut at, 100, 240, &mut changes), 2);
    assert_eq!(changes, 1);
    assert_eq!(latch(1, &mut hold, &mut at, 116, 240, &mut changes), 2);
    assert_eq!(changes, 1);
    assert_eq!(latch(3, &mut hold, &mut at, 132, 240, &mut changes), 3);
    assert_eq!(changes, 2);
    assert_eq!(latch(1, &mut hold, &mut at, 300, 240, &mut changes), 3);
    assert_eq!(changes, 2);
    assert_eq!(latch(1, &mut hold, &mut at, 372, 240, &mut changes), 1);
    assert_eq!(changes, 3);
    assert_eq!(latch(0, &mut hold, &mut at, 380, 0, &mut changes), 0);
    assert_eq!(changes, 4);
}

#[test]
fn ready_latch_requires_streak_and_releases_below_eighty_five_percent() {
    let mut latched = false;
    let mut streak = 0u8;
    assert!(!ready_state(true, 10, 10, 2, 85, &mut latched, &mut streak));
    assert!(!latched);
    assert!(ready_state(true, 10, 10, 2, 85, &mut latched, &mut streak));
    assert!(latched);
    assert!(ready_state(true, 9, 10, 2, 85, &mut latched, &mut streak));
    assert!(latched);
    assert!(!ready_state(true, 8, 10, 2, 85, &mut latched, &mut streak));
    assert!(!latched);
    assert!(!ready_state(true, 10, 10, 2, 85, &mut latched, &mut streak));
    assert!(ready_state(true, 10, 10, 2, 85, &mut latched, &mut streak));
    assert!(!ready_state(
        false,
        20,
        10,
        2,
        85,
        &mut latched,
        &mut streak
    ));
}

#[test]
fn latest_departure_window_lowers_the_gate_only_at_or_after_the_deadline() {
    use buro_strategy::timing::{TimingReport, TimingWindow, WindowKind};
    let policy = |pct: &str| {
        crate::options::Options::parse([
            "--tune".into(),
            format!("timing.latest_departure_pct={pct}").into(),
        ])
        .unwrap()
        .policy
    };
    let report = TimingReport {
        windows: vec![TimingWindow {
            kind: WindowKind::PowerSpike,
            closes_at_frame: 1_200,
            latest_departure_frame: 1_000,
            wait_cost_per_900: 0,
            urgency_bps: 7_000,
            gate_discount_bps: 1_500,
        }],
        ..Default::default()
    };
    let p = policy("70");
    assert_eq!(departure_pct(&p, &report, 999), 100);
    assert_eq!(departure_pct(&p, &report, 1_000), 70);
    assert_eq!(departure_pct(&p, &report, 1_100), 70);
    assert_eq!(departure_pct(&policy("55"), &report, 1_000), 55);
    assert_eq!(departure_pct(&p, &TimingReport::default(), 1_100), 100);
}

#[test]
fn regional_weakness_decays_stale_mobile_contacts_and_ignores_far_ones() {
    use crate::memory::Contact;
    let book = crate::rules::tests::compile(
        "[VehicleTypes]
1=HTNK
[HTNK]
Cost=900
Armor=heavy
Strength=400
Speed=6
Primary=Gun
[Gun]
Damage=90
Range=5
ROF=45",
    );
    let v = json!({
        "tick": 300, "frame": 4800, "rally": [10, 10],
        "units": [], "buildings": [], "enemies": [], "neutralBuildings": [],
        "actions": [], "terrain": [], "production": [],
        "economy": {"credits": 1000, "powerOutput": 100, "powerDrain": 20}
    });
    let w = World::read(&v).unwrap();
    let mut reg = Registry::default();
    let ids = reg.advance(&w, &book);
    let map = Geography::default();
    let policy = Options::parse([
        "--tune".into(),
        "operations.weakness_base=2200".into(),
        "--tune".into(),
        "operations.weakness_decay_frames=960".into(),
    ])
    .unwrap()
    .policy;
    let mut intel = Intel::read(&w, &book, policy);
    let eval = |intel: &Intel| {
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            intel,
            ids: &ids,
            policy,
        };
        super::approach::Approach::weakness(&t, &[], Cell(30, 20), "red")
    };
    let base = eval(&intel);
    assert_eq!(base, 2200);
    intel.knowledge.contacts.push(Contact {
        trail: Default::default(),
        owner: "red".into(),
        code: "HTNK".into(),
        cell: Cell(30, 20),
        previous: None,
        seen: 4700,
        first: 4500,
        fixed: false,
        quality: 100,
        health: 100,
        value: 1000,
        category: "vehicle".into(),
    });
    let fresh = eval(&intel);
    assert!(fresh < base, "{fresh} {base}");
    intel.knowledge.contacts[0].seen = 3800;
    let stale = eval(&intel);
    assert_eq!(stale, base);
    intel.knowledge.contacts[0].seen = 4700;
    intel.knowledge.contacts[0].cell = Cell(60, 20);
    let far = eval(&intel);
    assert_eq!(far, base);
}

#[test]
fn gate_risk_safety_and_expedition_wave_gate_are_separate_parameters() {
    let run = |opt: &[&'static str]| {
        let mut g = board(false);
        field(&mut g, SITE, 130);
        field(&mut g, Cell(60, 26), 120);
        let mut c = Bench {
            allow: true,
            opt: opt.to_vec(),
            ..Default::default()
        };
        c.step(&mut g, &scenario(5, 9)).op.gate()
    };
    let full = run(&["--tune", "fronts.gate_risk_pct=1"]);
    let safe = run(&["--tune", "fronts.gate_risk_pct=100"]);
    assert_eq!(full, safe);
    assert!(full > 0);
    let half = run(&[
        "--tune",
        "fronts.gate_risk_pct=1",
        "--tune",
        "fronts.wave_gate_pct=50",
    ]);
    assert!(half < full, "half={half} full={full}");
    assert_eq!(half, full / 2);
}

#[test]
fn contested_neighbours_need_actual_pressure_to_recall_the_column() {
    for (label, x, other_alive, allied, recall) in [
        ("idle garrison", 25, true, false, false),
        ("home breach", 14, true, false, true),
        ("last rival", 25, false, false, true),
        ("allied sight", 25, true, true, true),
    ] {
        let mut state = scenario(8, 1);
        state["enemies"][1]["x"] = json!(x);
        state["enemies"][1]["y"] = json!(20);
        state["players"] = json!([{"name":"me","own":true},{"name":"red","own":false,"defeated":false},{"name":"blue","own":false,"defeated":!other_alive}]);
        state["allies"] = if allied {
            json!([{"owner":"blue"}])
        } else {
            json!([])
        };
        let row = Bench {
            allow: true,
            rush: true,
            ..Default::default()
        }
        .step(&mut board(false), &state);
        assert_eq!(row.events.contains(&"rush_defense"), recall, "{label}");
    }
}

#[test]
fn contested_home_pressure_follows_the_march_and_releases_on_retreat() {
    let mut g = board(false);
    let b = compile(
        "[VehicleTypes]\n1=HTNK\n[HTNK]\nSpeed=6\nCost=900\nStrength=400\nArmor=heavy\nPrimary=Gun\n[BuildingTypes]\n1=NACNST\n[NACNST]\nConstructionYard=yes\nStrength=1000\nCost=3000",
    );
    let policy = Options::parse(with_legacy_gates(&[])).unwrap().policy;
    let mut memory = crate::memory::Memory::default();
    for (i, (x, near)) in [
        (25, false),
        (24, true),
        (25, false),
        (16, true),
        (17, false),
    ]
    .into_iter()
    .enumerate()
    {
        let mut state = scenario(2, 1);
        state["frame"] = json!(4800 + 16 * i);
        state["tick"] = json!(300 + i);
        state["players"] = json!([{"name":"me","own":true},{"name":"red","own":false,"defeated":false},{"name":"blue","own":false,"defeated":false}]);
        state["allies"] = json!([]);
        state["enemies"][1]["x"] = json!(x);
        state["enemies"][1]["y"] = json!(20);
        let w = World::read(&state).unwrap();
        g.update(&w);
        let mut intel = Intel::read(&w, &b, policy);
        memory.observe(&w, &g, &b, &mut intel, policy);
        assert_eq!(
            intel.knowledge.enemies["red"].pressure > 0,
            near,
            "step {i}"
        );
    }
}

#[test]
fn a_one_round_aircraft_cannot_repeat_a_strike_at_launcher_rof() {
    // Compare with a conventional gun of identical damage and known cycle.
    // A 0.3-minute pad cycle is 270 simulation frames, before travel.
    let force = |general: &str, aircraft: &str, reload: i32| {
        let b = compile(&format!(
            "[General]\n{general}\n[A]\nPrimary=Strike\nStrength=200\nArmor=light\nCost=1000\n{aircraft}\n[Strike]\nProjectile=P\nDamage=200\nROF={reload}\nRange=6\nWarhead=WH"
        ));
        let plane = b.get("A", "aircraft", 0, None);
        let tank = b.get("APOC", "vehicle", 0, None);
        against(plane, tank, 100)
    };
    let pad = "AirportBound=yes\nAmmo=1";
    let plain = force("", "Ammo=1", 10);
    let slow = force("", "Ammo=1", 270);
    assert!(plain > slow && slow > 0);
    for (label, g, unit, expect) in [
        ("pad", "ReloadRate=.3", pad, slow),
        (
            "aircraft override",
            "ReloadRate=.5",
            "AirportBound=yes\nAmmo=1\nReloadRate=.3",
            slow,
        ),
        ("launcher slower", "ReloadRate=.001", pad, plain),
        ("unknown rate", "", pad, plain),
        ("mobile reload", "ReloadRate=.3", "Ammo=1", plain),
        (
            "unlimited",
            "ReloadRate=.3",
            "AirportBound=yes\nAmmo=-1",
            plain,
        ),
        (
            "multi-round",
            "ReloadRate=.3",
            "AirportBound=yes\nAmmo=4",
            plain,
        ),
    ] {
        assert_eq!(force(g, unit, 10), expect, "{label}");
    }
}

#[test]
fn assault_respects_the_allocated_home_reserve() {
    for (force, expected) in [(6, 1), (16, 2)] {
        let mut b = Bench {
            allow: true,
            ..Default::default()
        };
        let r = b.step(&mut board(false), &scenario(force, 0));
        assert!(r.op.allocation.now.assault, "force={force}");
        assert_eq!(r.op.allocation.now.home, expected);
        assert_eq!(
            r.roles.iter().filter(|&&r| r == Role::Cover).count(),
            expected,
            "force={force}, roles={:?}",
            r.roles
        );
    }
}

#[test]
fn replacing_the_allocator_cannot_dispatch_more_units_or_cross_water() {
    let run = |campaign, island| {
        let mut b = Bench {
            allow: true,
            ..Default::default()
        };
        b.algorithms.campaign = campaign;
        b.step(&mut board(island), &scenario(10, 0))
    };
    let guard_all: buro_strategy::campaign::Allocator = |s, _| {
        Some(Distribution {
            now: Split {
                home: s.force,
                ..Default::default()
            },
            ..Default::default()
        })
    };
    let held = run(guard_all, false);
    assert_eq!(held.op.allocation.now.home, 10);
    assert!(!held.roles.contains(&Role::Advance));
    for island in [false, true] {
        let bad = run(
            |s, _| {
                Some(Distribution {
                    now: Split {
                        home: s.guard,
                        primary: if s.permit { s.force } else { s.force - s.guard },
                        assault: true,
                        ..Default::default()
                    },
                    ..Default::default()
                })
            },
            island,
        );
        assert_eq!(bad.op.event, Some("allocation_rejected"));
        assert!(!bad.roles.contains(&Role::Advance));
    }
    let recovered = run(buro_strategy::Algorithms::default().campaign, false);
    assert!(recovered.op.allocation.now.assault);
}
