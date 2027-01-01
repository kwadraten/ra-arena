//! A stopped transport is already under fire. The first man on the bank
//! provides a tempting, immediately legal alternative to that shot.
use super::*;

fn weapons(case: &str) -> Book {
    let rules = GUARD_RULES
        .replace("[ROBO]\n", "[ROBO]\nArmor=light\nCrusher=yes\n")
        .replace("[SAPC]\n", "[SAPC]\nArmor=heavy\n")
        .replace(
            "[E2]\nStrength=125\nPrimary=Gun",
            "[E2]\nStrength=125\nPrimary=Rifle",
        );
    let damage = if case == "lethal" { 400 } else { 12 };
    let reload = if case == "slow" { 70 } else { 60 };
    let accuracy = if case == "unknown flight" {
        "yes"
    } else {
        "no"
    };
    compile(&format!(
        "{rules}\n[Gun]\nROF={reload}\n[Rifle]\nDamage={damage}\nROF=30\nRange=5\nWarhead=AP\nProjectile=Shell\n[Shell]\nInaccurate={accuracy}\n"
    ))
}

fn view(i: u32, case: &str) -> Value {
    let boat = format!("boat{i}");
    let ready = case == "ready";
    let mut v = scene(
        json!([{"id":"r","type":"ROBO","category":"vehicle","x":7,"y":5,"health":100,
        "mission":"Attack","target":boat,"moving":true,"targetInRange":true,
        "weaponReady":ready,"canFireAtTarget":ready,"capabilities":["move_target","march"]}]),
    );
    v["frame"] = json!(2000 + i * 16);
    v["tick"] = json!(125 + i);
    let x = if i == 0 { 12 } else { 11 };
    let hp = if case == "bucket" { 40 } else { 35 };
    v["enemies"] =
        json!([{"id":boat,"type":"SAPC","owner":"foe","category":"naval","x":x,"y":6,"health":hp}]);
    if i < 2 {
        return v;
    }
    let man = format!("man{i}");
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":man,"type":"E2","owner":"foe",
        "category":"infantry","x":10,"y":6,"health":100}));
    v["actions"] = json!([{"id":"shot","kind":"attack","unit":"r","target":man},
        {"id":"hull","kind":"attack","unit":"r","target":boat}]);
    match case {
        "empty" => v["enemies"][0]["occupants"] = json!(0),
        "late" => v["enemies"][0]["occupants"] = json!(2),
        "withdrawn" => v["enemies"][0]["x"] = json!(12),
        "stale" => v["units"][0]["target"] = json!("old"),
        "unconfirmed" => v["units"][0]["targetInRange"] = json!(false),
        "no timer" => v["units"][0]["weaponReady"] = Value::Null,
        "blocked" => v["units"][0]["weaponReady"] = json!(true),
        "wounded" => v["units"][0]["health"] = json!(40),
        _ => {}
    }
    v
}

#[test]
fn the_first_rifleman_does_not_interrupt_a_timely_follow_up_on_the_hull() {
    // Four and a fraction cells, 65 per hit, 300 HP. The upper bucket at
    // 35% is 120 HP. At 40% it is 135, requiring a third shell.
    for (case, keep) in [
        ("cooling", true),
        ("ready", true),
        ("bucket", false),
        ("slow", false),
        ("unknown flight", false),
        ("lethal", false),
        ("empty", false),
        ("late", false),
        ("withdrawn", false),
        ("stale", false),
        ("unconfirmed", false),
        ("no timer", false),
        ("blocked", false),
        ("wounded", false),
        ("busy", false),
        ("expired", false),
    ] {
        let b = weapons(case);
        let mut reg = Registry::default();
        let mut history = crate::memory::Memory::default();
        let mut landing = landing::Landing::default();
        let last = if case == "expired" { 5 } else { 2 };
        for i in 0..=last {
            let v = view(i, case);
            tracked(&b, &mut reg, &v, Some(&mut history), |t| {
                if i != last {
                    return;
                }
                let mut a = Activity::default();
                let id = t.ids.id(t.w.units[0]);
                if case == "busy" {
                    a.breaking.insert(id);
                }
                let mut out = vec![];
                landing.plan(t, &mut a, &mut out, &Default::default(), 0);
                let sent = resolve(t.w, out);
                assert_eq!(
                    a.events.contains(&"landing_lock"),
                    keep,
                    "{case} {sent:?} {:?}",
                    a.events
                );
                if keep || case == "busy" {
                    assert!(sent.is_empty(), "{case} {sent:?}");
                    assert_eq!(a.occupied.contains(&id), keep, "{case}");
                } else {
                    assert!(
                        sent.iter()
                            .any(|o| o == "shot" || o.ends_with(":man2") || o.ends_with(":man5")),
                        "{case} {sent:?} {:?}",
                        a.events
                    );
                }
            });
        }
    }
}

#[test]
fn a_stale_lock_releases_immediately_even_before_the_landing_window_closes() {
    let b = weapons("cooling");
    let mut reg = Registry::default();
    let mut history = crate::memory::Memory::default();
    let mut landing = landing::Landing::default();
    for i in 0..5 {
        let v = view(i, if i == 3 { "empty" } else { "cooling" });
        tracked(&b, &mut reg, &v, Some(&mut history), |t| {
            if i < 2 {
                return;
            }
            let mut a = Activity::default();
            let mut out = vec![];
            landing.plan(t, &mut a, &mut out, &Default::default(), 0);
            let sent = resolve(t.w, out);
            assert_eq!(
                a.events.contains(&"landing_lock"),
                i == 2,
                "{i} {sent:?} {:?}",
                a.events
            );
            assert_eq!(sent.is_empty(), i == 2, "{i} {sent:?}");
        });
    }
}
