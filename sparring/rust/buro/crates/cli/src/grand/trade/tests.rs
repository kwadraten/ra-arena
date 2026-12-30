use super::*;
use crate::{
    geography::Geography, options::Policy, rules::tests::compile, strategic::Intel,
    territory::Picture, tracking::Registry,
};
fn scene() -> Value {
    let mut v = json!({"frame":1600,"tick":100,"rally":[10,10],"units":[],"production":[],"terrain":[],"actions":[],
        "buildings":[{"id":"home","type":"NACNST","category":"building","x":10,"y":10,"health":100}],
        "enemies":[
            {"id":"hub","type":"GACNST","category":"building","owner":"red","x":54,"y":10,"health":100},
            {"id":"foe","type":"APOC","category":"vehicle","owner":"red","x":15,"y":10,"health":100}],
        "exploredTerrain":[],"neutralBuildings":[]});
    for i in 0..5 {
        v["units"].as_array_mut().unwrap().push(json!({"id":format!("u{i}"),"type":"APOC",
            "category":"vehicle","x":50,"y":9+i,"health":100,"capabilities":["march","attack_march"]}));
    }
    v
}
fn book() -> Book {
    compile(
        "[General]\nBaseUnit=AMCV,SMCV,PCV\n[BuildingTypes]\n10=NACNST\n11=GACNST\n12=CAOILD\n[NACNST]\nConstructionYard=yes\nArmor=wood\nStrength=750\nCost=3000\n[GACNST]\nConstructionYard=yes\nArmor=wood\nStrength=750\nCost=3000\n[CAOILD]\nArmor=wood\nStrength=1000\nCost=1500\nInsignificant=yes\n[VehicleTypes]\n10=SMCV\n[SMCV]\nCost=3000\nArmor=heavy\nStrength=1000\nSpeed=5\n[APOC]\nSpeed=6\n[Gun]\nDamage=75\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1",
    )
}
fn proposal(v: &Value, short: Option<bool>, rivals: usize, forgotten: bool) -> Proposal {
    let w = World::read(v).unwrap();
    let b = book();
    let ids = Registry::default().advance(&w, &b);
    let g = Geography::default();
    let policy = Policy {
        short_game: short,
        ..Default::default()
    };
    let mut intel = Intel::read(&w, &b, policy);
    intel.directive.position = std::rc::Rc::new(Picture {
        rivals,
        ..Default::default()
    });
    if forgotten {
        intel.knowledge.contacts.push(crate::memory::Contact {
            trail: Default::default(),
            owner: "red".into(),
            code: "GACNST".into(),
            cell: Cell(80, 40),
            previous: None,
            seen: 1488,
            first: 1248,
            fixed: true,
            quality: 70,
            health: 70,
            value: 2000,
            category: "building".into(),
        });
    }
    search(&Turn {
        w: &w,
        map: &g,
        book: &b,
        intel: &intel,
        ids: &ids,
        policy,
    })
}
#[test]
fn lead_can_race_then_must_revalidate_ownership_and_terminal_gates() {
    let mut v = scene();
    let a = proposal(&v, Some(true), 1, false);
    assert_eq!(a.choice, Choice::Race, "{a:?}");
    assert_eq!(a.force.len(), 5);
    assert_eq!(a.goal, Some(Cell(54, 10)));
    assert_eq!(proposal(&v, Some(true), 1, true).choice, Choice::Defend);
    assert_eq!(proposal(&v, Some(true), 2, false).choice, Choice::Defend);
    assert_eq!(proposal(&v, None, 1, false).choice, Choice::Defend);
    assert_eq!(proposal(&v, Some(false), 1, false).choice, Choice::Defend);
    let units = v["units"].clone();
    v["units"] = json!([]);
    assert!(!proposal(&v, Some(true), 1, false).active());
    v["units"] = units;
    v["enemies"][0]["owner"] = json!("green");
    assert_eq!(proposal(&v, Some(true), 1, false).choice, Choice::Defend);
}
#[test]
fn tech_capture_is_not_a_terminal_gate_but_mobile_base_is() {
    let mut v = scene();
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"extra","x":94,"y":40,"health":100,
        "category":"building","owner":"red","type":"CAOILD"}));
    assert!(proposal(&v, Some(true), 1, false).active());
    v["enemies"][2]["type"] = json!("SMCV");
    v["enemies"][2]["category"] = json!("vehicle");
    let blocked = proposal(&v, Some(true), 1, false);
    assert_eq!(blocked.balance.attack.clear, None);
    assert!(!blocked.active());
    v["enemies"].as_array_mut().unwrap().pop();
    assert!(proposal(&v, Some(true), 1, false).active());
}

fn memory_step(v: &Value, reg: &mut Registry, mem: &mut Memory, active_raw: bool) -> Proposal {
    memory_with(v, reg, mem, |t| {
        if active_raw {
            search(t)
        } else {
            Proposal::default()
        }
    })
}

fn memory_with(
    v: &Value,
    reg: &mut Registry,
    mem: &mut Memory,
    latest: impl FnOnce(&Turn) -> Proposal,
) -> Proposal {
    let w = World::read(v).unwrap();
    let b = book();
    let ids = reg.advance(&w, &b);
    let g = Geography::default();
    let policy = Policy {
        short_game: Some(true),
        ..Default::default()
    };
    let mut intel = Intel::read(&w, &b, policy);
    intel.directive.position = std::rc::Rc::new(Picture {
        rivals: 1,
        ..Default::default()
    });
    let t = Turn {
        w: &w,
        map: &g,
        book: &b,
        intel: &intel,
        ids: &ids,
        policy,
    };
    mem.update(&t, latest(&t))
}

#[test]
fn a_visible_escaping_mcv_revokes_a_held_finish_until_the_field_is_clear() {
    let mut v = scene();
    let mut reg = Registry::default();
    let mut mem = Memory::default();
    let start = memory_step(&v, &mut reg, &mut mem, true);
    assert_eq!(start.choice, Choice::Race);
    v["frame"] = json!(1616);
    v["tick"] = json!(101);
    v["enemies"].as_array_mut().unwrap().push(json!({
        "id":"remote","x":94,"y":40,"health":100,
        "category":"vehicle","owner":"red","type":"SMCV"
    }));
    let cancelled = memory_with(&v, &mut reg, &mut mem, |t| {
        let raw = search(t);
        assert!(Memory::goal_alive(t, &start));
        assert_eq!(raw.owner, start.owner);
        assert_eq!(raw.balance.attack.clear, None);
        assert_eq!(raw.choice, Choice::Defend);
        raw
    });
    assert!(!cancelled.active(), "{cancelled:?}");
    assert_eq!((mem.exits, mem.held), (1, 0));

    v["frame"] = json!(1632);
    v["tick"] = json!(102);
    v["enemies"].as_array_mut().unwrap().pop();
    let resumed = memory_step(&v, &mut reg, &mut mem, true);
    assert_eq!(resumed.choice, Choice::Race);
    assert_eq!(resumed.since, 1632);
    assert_eq!((mem.flips, mem.entries, mem.exits), (3, 2, 1));
}

#[test]
fn a_narrower_timing_margin_alone_still_gets_the_hold() {
    let mut v = scene();
    let mut reg = Registry::default();
    let mut mem = Memory::default();
    assert_eq!(
        memory_step(&v, &mut reg, &mut mem, true).choice,
        Choice::Race
    );
    v["frame"] = json!(1616);
    v["tick"] = json!(101);
    let held = memory_with(&v, &mut reg, &mut mem, |t| {
        let mut raw = search(t);
        assert!(raw.balance.attack.clear.is_some());
        raw.balance.uncertainty = race::HORIZON;
        raw.choice = raw.balance.choice();
        assert_eq!(raw.choice, Choice::Defend);
        raw
    });
    assert!(held.held && held.active(), "{held:?}");
    assert_eq!((held.since, mem.exits, mem.held), (1600, 0, 1));
}

#[test]
fn fresh_survivor_evidence_is_scoped_to_the_current_race() {
    let start = proposal(&scene(), Some(true), 1, false);
    assert_eq!(start.choice, Choice::Race);
    assert!(!start.finish_lost(&Proposal::default()));
    let mut fresh = start.clone();
    fresh.balance.rebuilding = true;
    assert!(start.finish_lost(&fresh));
    fresh.owner = "green".into();
    assert!(!start.finish_lost(&fresh), "another house's factory");
    fresh.balance.rivals = 2;
    assert!(start.finish_lost(&fresh));
    fresh.balance.rivals = 1;
    fresh.balance.short_game = Some(false);
    assert!(start.finish_lost(&fresh));
    fresh.choice = Choice::Exchange;
    assert!(!fresh.finish_lost(&start), "ordinary exchange");
}

#[test]
fn losing_the_finish_can_leave_a_viable_production_exchange() {
    let mut v = scene();
    let mut reg = Registry::default();
    let mut mem = Memory::default();
    assert_eq!(
        memory_step(&v, &mut reg, &mut mem, true).choice,
        Choice::Race
    );
    v["frame"] = json!(1616);
    v["tick"] = json!(101);
    let exchange = memory_with(&v, &mut reg, &mut mem, |t| {
        let mut raw = search(t);
        let b = &mut raw.balance;
        b.attack.clear = None;
        b.fallback = true;
        b.relief = None;
        b.attack.value = 5000;
        b.threat.value = 1500;
        b.attack.first_at = Some(128);
        b.threat.first_at = Some(240);
        raw.choice = b.choice();
        assert_eq!(raw.choice, Choice::Exchange, "{raw:?}");
        raw
    });
    assert_eq!(exchange.choice, Choice::Exchange);
    assert!(!exchange.held);
    assert_eq!((exchange.since, mem.flips), (1616, 2));
}

#[test]
fn widened_arrival_window_trades_against_approaching_not_only_doorstep_invaders() {
    let mut v = scene();
    v["enemies"][1]["x"] = json!(35);
    let approaching = proposal(&v, Some(true), 1, false);
    assert!(approaching.active(), "{approaching:?}");
    v["enemies"][1]["x"] = json!(90);
    let distant = proposal(&v, Some(true), 1, false);
    assert!(!distant.active(), "{distant:?}");
}

#[test]
fn trade_memory_holds_active_commitment_and_releases_after_confirmation() {
    let mut v = scene();
    let mut reg = Registry::default();
    let mut mem = Memory::default();
    let first = memory_step(&v, &mut reg, &mut mem, true);
    assert!(first.active(), "{first:?}");
    assert_eq!(first.since, 1600);
    assert_eq!(mem.flips, 1);

    v["frame"] = json!(1616);
    v["tick"] = json!(101);
    let held = memory_step(&v, &mut reg, &mut mem, false);
    assert!(held.active() && held.held, "{held:?}");
    assert_eq!(mem.flips, 1);

    v["frame"] = json!(1776);
    v["tick"] = json!(111);
    let held_again = memory_step(&v, &mut reg, &mut mem, false);
    assert!(held_again.active() && held_again.held, "{held_again:?}");
    v["frame"] = json!(1856);
    v["tick"] = json!(116);
    let still = memory_step(&v, &mut reg, &mut mem, false);
    assert!(still.active() && still.held, "{still:?}");
    assert_eq!(mem.flips, 1);

    v["frame"] = json!(1920);
    v["tick"] = json!(120);
    let released = memory_step(&v, &mut reg, &mut mem, false);
    assert!(!released.active(), "{released:?}");
    assert_eq!((mem.flips, mem.entries, mem.exits), (2, 1, 1));

    v["frame"] = json!(1936);
    v["tick"] = json!(121);
    let resumed = memory_step(&v, &mut reg, &mut mem, true);
    assert!(resumed.active(), "{resumed:?}");
    assert_eq!((mem.flips, mem.entries, mem.exits), (3, 2, 1));
}

#[test]
fn trade_memory_releases_immediately_when_the_target_is_gone() {
    let mut v = scene();
    let mut reg = Registry::default();
    let mut mem = Memory::default();
    assert!(memory_step(&v, &mut reg, &mut mem, true).active());
    v["frame"] = json!(1616);
    v["tick"] = json!(101);
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .retain(|e| e["id"] != "hub");
    let gone = memory_step(&v, &mut reg, &mut mem, false);
    assert!(!gone.active(), "{gone:?}");
    assert!(mem.exits >= 1);
}

#[test]
fn advancing_column_counts_as_trade_attackers_within_the_window() {
    let mut v = scene();
    for i in 0..5 {
        v["units"][i]["x"] = json!(30);
        v["units"][i]["y"] = json!(9 + i);
    }
    let active = proposal(&v, Some(true), 1, false);
    assert_eq!(active.trials, 1);
    assert_eq!(active.force.len(), 5);
    assert!(active.balance.attack.first_at.is_some(), "{active:?}");
    for i in 0..5 {
        v["units"][i]["x"] = json!(15);
        v["units"][i]["y"] = json!(30 + i);
    }
    let far = proposal(&v, Some(true), 1, false);
    assert!(far.force.is_empty(), "{far:?}");
    assert!(!far.active(), "{far:?}");
}

#[test]
fn rush_with_an_empty_enemy_home_suppresses_base_trade() {
    let v = scene();
    let w = World::read(&v).unwrap();
    let b = book();
    let ids = Registry::default().advance(&w, &b);
    let g = Geography::default();
    let policy = Policy {
        short_game: Some(true),
        ..Default::default()
    };
    let mut intel = Intel::read(&w, &b, policy);
    intel.directive.counter = crate::memory::Strategy::Rush;
    let t = Turn {
        w: &w,
        map: &g,
        book: &b,
        intel: &intel,
        ids: &ids,
        policy,
    };
    let p = search(&t);
    assert_eq!(p.choice, Choice::Defend, "{p:?}");
    assert!(!p.active());
    intel.directive.counter = crate::memory::Strategy::Unknown;
    assert!(
        search(&Turn {
            w: &w,
            map: &g,
            book: &b,
            intel: &intel,
            ids: &ids,
            policy,
        })
        .active()
    );
}
