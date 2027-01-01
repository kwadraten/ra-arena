//! Service, isolation and recovery against the shared command budget.
use super::*;

/// The report is useful even on the first observation. The command
/// limit lets a higher priority order displace the proposed move.
fn exposed(frame: u32, flag: Option<bool>) -> Value {
    let mut v = scene(frame, false, 90);
    v["units"] = json!([
        {"id":"car","type":"FV","category":"vehicle","x":10,"y":7,"health":100,"parasite":false},
        {"id":"tank","type":"APOC","category":"vehicle","x":11,"y":7,"health":90,"capabilities":["march","stop"]}
    ]);
    if let Some(reported) = flag {
        v["units"][1]["parasite"] = reported.into();
    }
    v["actions"] = json!([
        {"id":"toward","unit":"tank","kind":"move","x":10,"y":8},
        {"id":"away","unit":"tank","kind":"move","x":12,"y":7}
    ]);
    v
}

#[test]
fn a_current_parasite_report_separates_the_vehicle_until_cleared() {
    let mut b = Test::default();
    for (now, flag, separate) in [
        (16, Some(true), true),
        (32, Some(true), true),
        (48, Some(false), false),
        (64, Some(true), true),
        (80, None, false),
        (96, Some(true), true),
    ] {
        let sent = b.step(&exposed(now, flag));
        assert_eq!(
            sent.iter().any(|o| o == "away"),
            separate,
            "{now}: {sent:?}"
        );
        assert_eq!(b.manager.risk.len(), usize::from(separate));
    }
}

#[test]
fn isolation_yields_to_service_and_existing_claims_and_retries_rejected_moves() {
    let mut b = Test {
        conflict: Some("tank"),
        ..Default::default()
    };
    assert!(b.step(&exposed(16, Some(true))).is_empty());
    b.conflict = None;
    let mut service = scene(32, true, 40);
    service["units"][1]["parasite"] = true.into();
    service["units"][1]["capabilities"] = json!(["march"]);
    service["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"away","unit":"tank","kind":"move","x":12,"y":7}));
    assert_eq!(b.step(&service), ["fix"]);

    let mut b = Test::default();
    let mut urgent = exposed(48, Some(true));
    urgent["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"urgent","kind":"produce","category":"building","type":"PLANT"}));
    assert_eq!(b.step(&urgent), ["urgent"]);
    assert_eq!(b.step(&exposed(64, Some(true))), ["away"]);
    let mut moving = exposed(80, Some(true));
    moving["units"][1]["moving"] = true.into();
    moving["units"][1]["mission"] = "Move".into();
    moving["units"][1]["destinationX"] = 12.into();
    moving["units"][1]["destinationY"] = 7.into();
    assert!(b.step(&moving).is_empty());
    assert_eq!(b.step(&exposed(96, Some(true))), ["away"]);
}

#[test]
fn a_current_repair_offer_clears_the_carrier_without_a_pad_or_a_health_gain() {
    for has_pad in [false, true] {
        let mut b = Test::default();
        for (now, hp, signal) in [
            (16, 45, Some(true)),
            (32, 50, Some(true)),
            (48, 40, None),
            (64, 35, Some(false)),
        ] {
            let mut v = scene(now, true, hp);
            v["units"][1]["capabilities"] = json!(["march", "enter"]);
            if let Some(flag) = signal {
                v["units"][1]["parasite"] = flag.into();
            }
            if has_pad {
                v["economy"] = json!({"credits":600,"powerOutput":100,"powerDrain":80});
                v["buildings"] = json!([{"id":"pad","type":"NADEPT","category":"building","health":100,"x":15,"y":12}]);
            }
            let orders = b.step(&v);
            assert_eq!(
                orders.iter().any(|s| s == "fix"),
                now == 16,
                "{now}: {orders:?}"
            );
            assert!(b.manager.bay.is_empty());
            assert_eq!(b.manager.healing.is_empty(), now == 64);
            assert_eq!(b.events.contains(&"parasite_removed"), now == 64);
            assert!(!b.events.contains(&"repair_hp_up"));
        }
    }
}

#[test]
fn an_interrupted_repair_retries_after_the_offer_returns_for_the_right_recipient() {
    let mut b = Test::default();
    for (now, expect) in [(16, "urgent"), (32, ""), (48, "repair"), (64, "")] {
        let mut v = scene(now, true, 85);
        v["units"][1]["parasite"] = true.into();
        v["units"][1]["id"] = format!("target-{now}").into();
        v["actions"][1]["target"] = v["units"][1]["id"].clone();
        v["actions"][1]["id"] = "repair".into();
        if now == 16 {
            v["actions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"urgent","kind":"produce","category":"building","type":"PLANT"}));
        }
        if now == 32 {
            v["units"].as_array_mut().unwrap().push(
                json!({"id":"other","type":"APOC","category":"vehicle","health":85,"x":10,"y":10}),
            );
            v["actions"][1]["target"] = "other".into();
        }
        let orders = b.step(&v);
        assert_eq!(
            orders.first().map(String::as_str).unwrap_or(""),
            expect,
            "{now}"
        );
    }
}

#[test]
fn an_unsubmitted_or_busy_medic_cannot_claim_a_cure() {
    for conflict in [false, true] {
        let mut b = Test::default();
        let mut v = scene(16, true, 85);
        v["units"][1]["parasite"] = true.into();
        if conflict {
            b.conflict = Some("car");
        } else {
            v["actions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"urgent","kind":"produce","category":"building","type":"PLANT"}));
        }
        assert!(!b.step(&v).iter().any(|s| s == "fix"));
        let mut v = scene(32, true, 85);
        v["units"][1]["parasite"] = false.into();
        assert!(b.step(&v).is_empty());
        assert!(!b.events.contains(&"parasite_removed"));
        assert!(b.manager.healing.is_empty());
    }
}

#[test]
fn only_an_available_doctor_can_replace_a_local_emergency_crew() {
    for case in ["ready", "distant", "busy", "no offer"] {
        let mut b = Test::default();
        let mut v = scene(16, false, 85);
        v["units"][1]["parasite"] = true.into();
        let x = if case == "distant" { 67 } else { 13 };
        v["units"].as_array_mut().unwrap().push(json!({
           "id":"ambulance","type":"FV","category":"vehicle","mode":"repair","health":100,"x":x,"y":7
        }));
        if case == "busy" {
            b.conflict = Some("ambulance");
        }
        if matches!(case, "ready" | "busy") {
            v["actions"].as_array_mut().unwrap().push(json!({
              "id":"direct","unit":"ambulance","kind":"repair_vehicle","target":"tank"
            }));
        }
        let direct = case == "ready";
        let sent = b.step(&v);
        assert_eq!(sent, [if direct { "direct" } else { "ride" }], "{case}");
        assert_eq!(b.manager.field.is_none(), direct, "{case}");
        assert_eq!(b.manager.healing.len(), usize::from(direct), "{case}");
    }
}

#[test]
fn the_medic_with_the_matching_offer_wins_over_an_idle_nearer_vehicle() {
    let mut b = Test::default();
    let mut v = scene(16, true, 85);
    v["units"][1]["parasite"] = true.into();
    v["units"].as_array_mut().unwrap().push(json!({"id":"other","type":"FV","category":"vehicle","mode":"repair","x":14,"y":7,"health":100}));
    v["actions"][1]["unit"] = "other".into();
    assert_eq!(b.step(&v), ["fix"]);
}

#[test]
fn isolation_preserves_an_automatic_return_only_for_a_real_delivery() {
    for (code, mission, cargo, dock, keep_harvesting) in [
        ("CMIN", "Harvest", 19, true, true),
        ("CMIN", "Move", 20, true, true),
        ("CMIN", "Move", 9, true, false),
        ("CMIN", "Harvest", 0, true, false),
        ("CMIN", "Harvest", 19, false, false),
        ("HARV", "Harvest", 39, true, false),
    ] {
        let mut v = exposed(32, Some(true));
        v["units"][1]["type"] = code.into();
        v["units"][1]["mission"] = mission.into();
        v["units"][1]["cargo"] = cargo.into();
        if dock {
            v["buildings"] = json!([{"id":"home","type":"GAREFN","category":"building","health":100,"x":15,"y":12}]);
        }
        let sent = Test::default().step(&v);
        assert_eq!(
            sent.iter().any(|s| s == "away"),
            !keep_harvesting,
            "{code} {mission} {cargo} {dock}"
        );
    }
}

#[test]
fn a_fresh_parasite_report_can_interrupt_a_routine_repair_cooldown() {
    let mut b = Test::default();
    for (now, infected, issued) in [
        (16, true, true),
        (32, false, false),
        (48, true, true),
        (64, true, false),
    ] {
        let mut v = scene(now, true, 85);
        v["units"][1]["parasite"] = infected.into();
        let orders = b.step(&v);
        assert_eq!(
            orders.iter().any(|s| s == "fix"),
            issued,
            "{now} {orders:?}"
        );
    }
}

#[test]
fn a_blocked_approach_cannot_keep_renewing_itself_on_an_infected_vehicle() {
    let mut b = Test::default();
    for now in [16, 176, 336, 496, 656, 672, 688] {
        let mut v = scene(now, true, 85);
        v["units"][1]["parasite"] = true.into();
        v["units"][0]["capabilities"] = json!(["march"]);
        v["units"][0]["x"] = 8.into();
        if now < 688 {
            v["actions"].as_array_mut().unwrap().pop();
        }
        let sent = b.step(&v);
        if now < 656 {
            assert_eq!(
                sent,
                [format!("r:{}:march:car:11:7", now / 16)],
                "frame {now}"
            );
        } else if now < 688 {
            assert!(sent.is_empty(), "{now}: {sent:?}");
            assert!(b.manager.healing.is_empty());
            assert!(!b.events.contains(&"service_claim"));
        } else {
            assert_eq!(sent, ["fix"]);
        }
        assert_eq!(b.events.contains(&"service_interrupted"), now == 656);
    }
}

#[test]
fn a_medic_under_treatment_only_takes_another_job_after_release() {
    let mut b = Test::default();
    for now in [16, 32, 48] {
        let mut v = scene(now, true, if now == 48 { 35 } else { 25 });
        v["units"][1]["type"] = "FV".into();
        if now > 16 {
            v["units"][1]["mode"] = "repair".into();
            v["units"].as_array_mut().unwrap().push(json!({
                "id":"other","type":"APOC","category":"vehicle","x":12,"y":7,"health":85,"parasite":true
            }));
            v["actions"][1] =
                json!({"id":"second","kind":"repair_vehicle","unit":"tank","target":"other"});
        }
        let sent = b.step(&v);
        match now {
            16 => assert_eq!(sent, ["fix"]),
            32 => assert!(sent.is_empty(), "{sent:?}"),
            _ => assert_eq!(sent, ["second"]),
        }
        assert_eq!(b.manager.healing.len(), 1, "frame {now}");
        assert_eq!(b.events.contains(&"repair_hp_up"), now == 48, "frame {now}");
    }
}

#[test]
fn an_idle_repair_vehicle_retries_the_approach_until_a_real_order_can_be_issued() {
    let mut b = Test::default();
    for (now, command) in [
        (16, "urgent"),
        (32, "r:2:march:car:11:7"),
        (48, ""),
        (64, "fix"),
        (80, ""),
    ] {
        let mut v = scene(now, true, 85);
        v["units"][1]["parasite"] = true.into();
        v["units"][0]["capabilities"] = json!(["march"]);
        v["units"][0]["x"] = 8.into();
        if now < 64 {
            v["actions"].as_array_mut().unwrap().pop();
        }
        if now == 16 {
            v["actions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"urgent","kind":"produce","category":"building","type":"PLANT"}));
        }
        if now == 48 {
            v["units"][0]["moving"] = true.into();
            v["units"][0]["mission"] = "Move".into();
            v["units"][0]["destinationX"] = 11.into();
            v["units"][0]["destinationY"] = 7.into();
        }
        let orders = b.step(&v);
        assert_eq!(
            orders.first().map(String::as_str).unwrap_or(""),
            command,
            "{now}"
        );
    }
}

#[test]
fn a_borrowed_crew_does_not_compete_with_a_pad_for_the_same_patient() {
    let mut b = Test::default();
    for now in [16, 32] {
        let mut v = scene(now, false, 45);
        v["economy"] = json!({"credits":600,"powerOutput":100,"powerDrain":80});
        v["buildings"] =
            json!([{"id":"pad","type":"NADEPT","category":"building","health":100,"x":15,"y":12}]);
        v["units"][1]["capabilities"] = json!(["march", "enter"]);
        let sent = b.step(&v);
        assert_eq!(sent.iter().any(|s| s == "r:1:enter:tank:pad"), now == 16);
        assert!(!sent.iter().any(|s| s == "ride"));
        assert!(b.manager.field.is_none());
        assert!(!b.events.contains(&"field_claim"));
    }
}

#[test]
fn a_late_boarding_observation_cannot_take_a_patient_back_from_another_medic() {
    let mut b = Test::default();
    assert_eq!(b.step(&scene(16, false, 45)), ["ride"]);
    for now in [32, 48, 64, 80, 96, 112, 128] {
        let mut v = scene(now, now == 128, 45);
        v["units"].as_array_mut().unwrap().push(json!({
          "id":"ambulance","type":"FV","category":"vehicle","mode":"repair","health":100,"x":13,"y":7
        }));
        v["actions"].as_array_mut().unwrap().push(json!({
          "id":"ready","unit":"ambulance","kind":"repair_vehicle","target":"tank"
        }));
        let sent = b.step(&v);
        match now {
            32 => assert_eq!(sent, ["ready"]),
            128 => assert_eq!(sent, ["exit"]),
            _ => assert!(sent.is_empty(), "frame {now} {sent:?}"),
        }
        assert!(b.manager.field.is_some());
        assert_eq!(b.manager.healing.len(), 1);
        assert!(!b.events.contains(&"service_interrupted"));
        assert!(!b.events.contains(&"repair_hp_up"));
    }
}

#[test]
fn a_pending_board_keeps_its_return_duty_if_the_patient_cannot_wait() {
    for case in ["lost", "fit", "assigned", "not submitted"] {
        let mut b = Test::default();
        let submitted = case != "not submitted";
        let mut boarding = scene(16, false, 45);
        if !submitted {
            boarding["actions"].as_array_mut().unwrap().push(json!({
                "id":"priority","kind":"produce","category":"building","type":"PLANT"
            }));
        }
        assert_eq!(
            b.step(&boarding),
            [if submitted { "ride" } else { "priority" }],
            "{case}"
        );
        for now in [32, 48] {
            let seated = now == 48;
            let mut v = scene(now, seated, if case == "fit" { 100 } else { 45 });
            if case == "assigned" {
                b.conflict = Some("tank");
            } else if case != "fit" {
                v["units"].as_array_mut().unwrap().remove(1);
                if seated {
                    v["actions"].as_array_mut().unwrap().pop();
                }
            }
            let sent = b.step(&v);
            assert_eq!(b.manager.field.is_some(), submitted, "{case} at {now}");
            if seated && submitted {
                assert_eq!(sent, ["exit"], "{case}");
            } else {
                assert!(sent.is_empty(), "{case} at {now}: {sent:?}");
            }
            assert!(!b.events.contains(&"repair_hp_up"));
        }
        b.conflict = None;
        assert!(b.step(&scene(64, false, 100)).is_empty(), "{case}");
        assert_eq!(
            b.events.contains(&"field_return_observed"),
            submitted,
            "{case}"
        );
        assert!(b.manager.field.is_none());
    }
}

#[test]
fn a_borrowed_engineer_returns_when_the_report_clears() {
    let mut b = Test::default();
    for (now, command) in [(16, "ride"), (32, "fix"), (48, "exit")] {
        let mut v = scene(now, now != 16, 85);
        v["units"][1]["parasite"] = (now != 48).into();
        assert_eq!(b.step(&v), [command]);
        assert_eq!(b.events.contains(&"parasite_removed"), now == 48);
        assert!(b.manager.healing.is_empty());
    }
}

fn clinic(frame: u32, hp: i32, flag: Option<bool>) -> Value {
    let mut v = exposed(frame, flag);
    v["economy"] = json!({"credits":600,"powerOutput":100,"powerDrain":80});
    v["buildings"] =
        json!([{"id":"pad","type":"NADEPT","category":"building","health":100,"x":15,"y":12}]);
    v["units"][1]["capabilities"] = json!(["march", "enter"]);
    v["units"][1]["health"] = hp.into();
    v
}

#[test]
fn a_pad_must_be_ready_before_reserving_a_vehicle_or_a_command() {
    for (field, value) in [("online", false), ("underConstruction", true)] {
        let mut b = Test::default();
        let mut v = clinic(16, 30, None);
        v["buildings"][0][field] = value.into();
        assert!(b.step(&v).is_empty());
        assert!(b.manager.bay.is_empty());
        assert_eq!(b.step(&clinic(32, 30, None)), ["r:2:enter:tank:pad"]);
    }
}

#[test]
fn a_short_cash_gap_cannot_fail_a_usable_pad_or_admit_an_extra_patient() {
    for case in [
        "waiting",
        "admitted",
        "unavailable",
        "reassigned",
        "lost",
        "departed",
    ] {
        let mut b = Test::default();
        assert_eq!(b.step(&clinic(16, 45, None)), ["r:1:enter:tank:pad"]);
        let mut v = clinic(32, 45, None);
        v["economy"]["credits"] = 120.into();
        match case {
            "admitted" => v["units"][1]["mission"] = "Enter".into(),
            "unavailable" => v["buildings"] = json!([]),
            "lost" => {
                v["units"].as_array_mut().unwrap().pop();
                v["actions"] = json!([]);
            }
            "departed" => v["units"][1]["mission"] = "Move".into(),
            "reassigned" => {
                v["economy"]["credits"] = 600.into();
                b.conflict = Some("tank");
            }
            _ => v["units"][1]["mission"] = "Guard".into(),
        }
        assert!(b.step(&v).is_empty(), "{case}");
        assert_eq!(
            b.events.contains(&"depot_failed"),
            case == "unavailable",
            "{case}"
        );
        assert_eq!(b.manager.bay.is_empty(), case != "admitted", "{case}");
        assert!(!b.events.contains(&"depot_done"));
        b.conflict = None;
        let next = b.step(&clinic(48, 45, None));
        assert_eq!(
            next.iter().any(|id| id == "r:3:enter:tank:pad"),
            !matches!(case, "unavailable" | "admitted"),
            "{case}: {next:?}"
        );
    }
}

#[test]
fn the_depot_retry_window_also_applies_to_a_cash_gap_at_the_door() {
    let mut b = Test::default();
    for now in (16..=240).step_by(16) {
        let mut v = clinic(now, 45, None);
        v["units"][1]["mission"] = "Enter".into();
        if now == 224 {
            v["economy"]["credits"] = 110.into();
        }
        let sent = b.step(&v);
        assert_eq!(
            sent.len(),
            usize::from(matches!(now, 16 | 208)),
            "frame {now}: {sent:?}"
        );
        assert_eq!(b.manager.bay.len(), 1, "frame {now}");
        assert!(!b.events.contains(&"depot_deferred"));
        assert!(!b.events.contains(&"depot_done"));
    }
}

#[test]
fn a_docked_car_needs_recent_progress_and_observed_health_to_finish() {
    for progress in [false, true] {
        let mut b = Test::default();
        for now in (16..=224).step_by(16) {
            let hp = if !progress || now < 176 {
                45
            } else if now < 224 {
                52
            } else {
                95
            };
            let mut v = clinic(now, hp, None);
            // The observed service position is (+2,+1). The south-east
            // corner catches a second translation of the building origin.
            let (x, y) = if progress { (9, 6) } else { (8, 5) };
            v["buildings"][0]["x"] = x.into();
            v["buildings"][0]["y"] = y.into();
            v["units"][1]["mission"] = "Guard".into();
            v["units"][1]["moving"] = false.into();
            if now > 16 && now < 224 {
                v["economy"]["credits"] = 100.into();
            }
            let sent = b.step(&v);
            let start = now == 16 || !progress && now == 224;
            assert_eq!(
                sent.len(),
                usize::from(start),
                "progress {progress} frame {now}: {sent:?}"
            );
            assert_eq!(b.events.contains(&"depot_done"), progress && now == 224);
            assert_eq!(
                b.events.contains(&"depot_deferred"),
                !progress && now == 208
            );
            assert!(!b.events.contains(&"depot_failed"));
        }
    }
}

#[test]
fn a_parasite_report_does_not_bypass_the_depot_or_the_command_limit() {
    for hp in [45, 85] {
        let mut b = Test::default();
        let mut urgent = clinic(16, hp, Some(true));
        urgent["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"urgent","kind":"produce","category":"building","type":"PLANT"}));
        assert_eq!(b.step(&urgent), ["urgent"]);
        assert_eq!(
            b.step(&clinic(32, hp, Some(true))),
            ["r:2:enter:tank:pad"],
            "health {hp}"
        );
        assert!(b.step(&clinic(48, hp, Some(true))).is_empty());
        assert!(b.step(&clinic(64, 95, Some(false))).is_empty());
        assert!(b.events.contains(&"depot_done"));
        assert!(b.manager.bay.is_empty());
    }
    let mut b = Test::default();
    assert!(b.step(&clinic(16, 85, None)).is_empty());
    assert!(b.step(&clinic(32, 85, Some(false))).is_empty());
    let mut b = Test {
        disabled: Some("parasite-report"),
        ..Default::default()
    };
    assert!(b.step(&clinic(16, 85, Some(true))).is_empty());
    let mut b = Test {
        disabled: Some("depot-repair"),
        ..Default::default()
    };
    assert_eq!(b.step(&clinic(16, 85, Some(true))), ["away"]);
    let mut b = Test::default();
    let mut miner = clinic(16, 85, Some(true));
    miner["units"][1]["type"] = "HARV".into();
    assert_eq!(b.step(&miner), ["away"]);
}

#[test]
fn one_paid_visit_can_clear_a_confirmed_parasite_near_an_open_pad() {
    // Synthetic APOC costs 1750 for 800 HP, over 100 steps. At 15%
    // each visit costs floor(floor(1750 / 100) * .15) = 2.
    let view = |now, cash: i32| {
        let mut v = clinic(now, 85, Some(true));
        v["buildings"][0]["x"] = json!(13);
        v["buildings"][0]["y"] = json!(9);
        v["economy"]["credits"] = json!(cash);
        v
    };
    let mut b = Test::default();
    assert_eq!(b.step(&view(16, 2)), ["r:1:enter:tank:pad"]);
    assert!(b.step(&view(32, 2)).is_empty());
    assert_eq!(b.manager.bay.len(), 1);
    let mut clear = view(48, 0);
    clear["units"][1]["health"] = json!(90);
    clear["units"][1]["parasite"] = json!(false);
    assert!(b.step(&clear).is_empty());
    assert!(b.manager.risk.is_empty() && b.manager.bay.is_empty());
    assert!(!b.events.contains(&"depot_done"));

    for case in [
        "short", "missing", "distant", "offline", "enemy", "busy", "medic", "disabled",
    ] {
        let mut v = view(16, 2);
        let mut b = Test::default();
        match case {
            "short" => v["economy"]["credits"] = json!(1),
            "missing" => v["units"][1]["parasite"] = Value::Null,
            "distant" => v["buildings"][0]["x"] = json!(30),
            "offline" => v["buildings"][0]["online"] = json!(false),
            "enemy" => {
                v["enemies"] = json!([{"id":"foe","type":"APOC","category":"vehicle","x":14,"y":8,"health":100}])
            }
            "busy" => b.conflict = Some("tank"),
            "medic" => {
                v["units"][0]["mode"] = json!("repair");
                v["actions"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":"fix","kind":"repair_vehicle","unit":"car","target":"tank"}));
            }
            "disabled" => b.disabled = Some("parasite-report"),
            _ => unreachable!(),
        }
        let orders = b.step(&v);
        assert!(
            !orders.iter().any(|s| s.contains(":enter:")) && b.manager.bay.is_empty(),
            "{case} {orders:?} {:?}",
            b.events
        );
        if case == "medic" {
            assert_eq!(orders, ["fix"]);
        }
    }
}

#[test]
fn a_single_paid_visit_must_not_fund_a_second_car_or_a_second_pad() {
    let mut b = Test::default();
    let mut v = clinic(16, 80, Some(true));
    v["maxOrdersPerStep"] = json!(8);
    v["economy"]["credits"] = json!(2);
    let mut car = v["units"][1].clone();
    car["id"] = json!("second");
    car["x"] = json!(13);
    car["y"] = json!(9);
    v["units"].as_array_mut().unwrap().push(car);
    v["buildings"] = json!([
        {"id":"first","type":"NADEPT","category":"building","health":100,"x":10,"y":9},
        {"id":"other","type":"NADEPT","category":"building","health":100,"x":15,"y":10}
    ]);
    let orders = b.step(&v);
    assert_eq!(
        orders.iter().filter(|s| s.contains(":enter:")).count(),
        1,
        "{orders:?}"
    );
    assert_eq!(b.manager.bay.len(), 1);
}

#[test]
fn a_negative_parasite_report_clears_a_lost_contact_but_an_absent_bit_preserves_the_estimate() {
    for clear in [false, true] {
        let mut b = Test::default();
        let mut v = exposed(16, None);
        v["enemies"] = json!([{"id":"foe","owner":"red","category":"vehicle","type":"DRON","health":100,"x":12,"y":7}]);
        b.step(&v);
        b.step(&exposed(32, clear.then_some(false)));
        assert_eq!(b.events.contains(&"drone_contact_lost"), !clear);
        b.step(&exposed(48, Some(false)));
        assert!(b.manager.risk.is_empty());
    }
}
