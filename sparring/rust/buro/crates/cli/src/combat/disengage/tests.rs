//! Current-observation standoff scenarios.

use super::*;
use crate::{
    fronts::Commander, geography::Geography, options::Options, rules::tests::compile,
    tracking::Registry,
};

const RULES: &str = r#"
[BuildingTypes]
20=NACNST
[NACNST]
ConstructionYard=yes
[VehicleTypes]
10=LINE
11=BACK
12=GUARD
13=CASTER
[CASTER]
Speed=5
Strength=500
Armor=heavy
Cost=1750
Primary=MC
[MC]
Range=8
Damage=1
Warhead=Control
ROF=30
[LINE]
Speed=7
ROT=5
Strength=400
Armor=heavy
Cost=900
Primary=Near
OpportunityFire=yes
[Near]
Damage=100
Range=5
ROF=65
Projectile=P
Warhead=WH
[BACK]
Speed=5
Strength=150
Armor=heavy
Cost=1200
WeaponCount=1
TurretCount=1
Weapon1=Long
[Long]
Range=10
Damage=100
ROF=70
Projectile=Beam
Warhead=WH
[Beam]
Inviso=yes
ShrapnelCount=5
ShrapnelWeapon=Split
[Split]
Damage=30
Range=3
ROF=30
Warhead=WH
Projectile=P
[GUARD]
Speed=7
Armor=heavy
Strength=300
Cost=700
Primary=Near
"#;

fn exercise(variant: &str, test: impl FnOnce(&Turn, &mut Activity)) {
    let config = match variant {
        "short" => "[Long]\nRange=5",
        "cover-stopped" => "[LINE]\nOpportunityFire=no",
        "cover-no-loss" => "[LINE]\nOpportunityFire=no\nStrength=5000",
        v if v.starts_with("mass") || v == "outnumbered" => {
            "[Long]\nRange=5\n[GUARD]\nPrimary=GuardGun\n[GuardGun]\nDamage=105\nRange=5\nROF=50\nWarhead=WH\nProjectile=P"
        }
        "immune" => "[Long]\nWarhead=No\n[No]\nVerses=0%,0%,0%,0%,0%,0%",
        "no-chain" => "[Beam]\nShrapnelCount=0",
        _ => "",
    };
    let plants = if variant.starts_with("mass-post") {
        // PLANT in the shared fixture is an explosive power station.
        "[BuildingTypes]\n31=ORE\n32=WORKS\n[ORE]\nRefinery=yes\nNumberOfDocks=1\nDockUnload=yes\nCost=2000\nStrength=800\n[WORKS]\nFactory=UnitType\nCost=2000\nStrength=900"
    } else {
        ""
    };
    let book = compile(&format!("{RULES}\n{config}\n{plants}"));
    let mut v = json!({"frame":160,"tick":10,"maxOrdersPerStep":12,"rally":[40,22],
      "units":[],"buildings":[],"neutralBuildings":[],"terrain":[],"production":[],"actions":[],"enemies":[],
      "exploredTerrain":(0..52).map(|y|json!({"x":0,"y":y,"cells":"g".repeat(64)})).collect::<Vec<_>>()});
    if variant == "protect" {
        v["buildings"] =
            json!([{"id":"base","type":"BASE","category":"building","x":24,"y":21,"health":100}]);
    }
    if variant.starts_with("mass-post") {
        let code = if variant == "mass-post-factory" {
            assert_eq!(book.kind("WORKS"), crate::rules::Kind::Factory);
            "WORKS"
        } else {
            "ORE"
        };
        let rear = if variant == "mass-post-exposed" {
            22
        } else {
            5
        };
        v["buildings"] = json!([
            {"id":"post","category":"building","type":code,"x":23,"y":21,"health":100,"online":true,"underConstruction":false},
            {"id":"rear","category":"building","type":code,"x":rear,"y":24,"health":100,"online":true,"underConstruction":false},
            {"id":"yard","category":"building","type":"NACNST","x":4,"y":20,"health":100,"online":true,"underConstruction":false}
        ]);
        match variant {
            "mass-post-sole" => {
                v["buildings"].as_array_mut().unwrap().remove(1);
            }
            "mass-post-offline" => v["buildings"][1]["online"] = json!(false),
            "mass-post-construction" => v["buildings"][1]["underConstruction"] = json!(true),
            "mass-post-low" => v["buildings"][1]["health"] = json!(15),
            "mass-post-other" => v["buildings"][1]["type"] = json!("WORKS"),
            "mass-post-yard" => v["buildings"][2]["x"] = json!(21),
            "mass-post-no-orders" => v["maxOrdersPerStep"] = json!(0),
            _ => {}
        }
    }
    if matches!(
        variant,
        "yard" | "remote" | "rally" | "perimeter" | "mass-home" | "under-fire"
    ) {
        let x = match variant {
            "remote" => 3,
            "perimeter" => 17,
            "under-fire" => 21,
            _ => 23,
        };
        v["buildings"] =
            json!([{"id":"yard","type":"NACNST","category":"building","x":x,"y":19,"health":100}]);
    }
    let mut targets = vec![(
        "BACK",
        if variant == "passing" {
            23
        } else if matches!(
            variant,
            "near" | "hurt" | "held" | "ambiguous-start" | "cover-stopped" | "cover-no-loss"
        ) {
            24
        } else {
            29
        },
        22,
        if variant == "hurt" { 25 } else { 100 },
    )];
    if variant == "ambiguous-start" {
        targets.push(("BACK", 23, 22, 100));
    }
    if variant != "isolated" {
        targets.extend([
            ("GUARD", 25, 20, 100),
            ("GUARD", 25, 21, 100),
            ("GUARD", 25, 22, 100),
            ("GUARD", 25, 23, 100),
            ("GUARD", 25, 24, 100),
        ]);
    }
    if variant.starts_with("mass") || variant == "outnumbered" {
        targets = (17..=26)
            .map(|y| {
                (
                    "GUARD",
                    if variant == "mass-ready" { 24 } else { 25 },
                    y,
                    if variant == "mass-weak" { 10 } else { 100 },
                )
            })
            .collect();
        if variant == "mass-duel" {
            targets.truncate(2);
        }
    }
    for (i, &(code, x, y, hp)) in targets.iter().enumerate() {
        v["enemies"].as_array_mut().unwrap().push(json!({"id":format!("e{i}"),"type":code,"category":"vehicle","x":x,"y":y,"owner":"orange","health":hp}));
    }
    for i in 0..4 {
        let id = format!("a{i}");
        let y = if variant == "separate" {
            16 + 4 * i
        } else {
            20 + i
        };
        v["units"].as_array_mut().unwrap().push(
            json!({"id":id,"type":"LINE","category":"vehicle","x":20,"y":y,"health":100,
            "capabilities":["march","guard","stop","attack_march"]}),
        );
        for j in 0..targets.len() {
            if variant == "hidden" && j == 0 {
                continue;
            }
            v["actions"].as_array_mut().unwrap().push(json!({"id":format!("fire-{i}-{j}"),"kind":"attack","unit":id,"target":format!("e{j}")}));
        }
    }
    if variant == "mass-caster" {
        v["units"].as_array_mut().unwrap().push(json!({"id":"controller","type":"CASTER","category":"vehicle","x":18,"y":21,"health":100}));
        v["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"control","kind":"attack","unit":"controller","target":"e4"}));
    }
    let flags = if variant == "mass-post-disabled" {
        vec!["--ablate", "post-fallback"]
    } else if matches!(variant, "fragments" | "disengage" | "outnumbered") {
        vec!["--ablate", variant]
    } else {
        vec![]
    };
    let mut policy = Options::parse(flags.iter().map(std::ffi::OsString::from))
        .unwrap()
        .policy;
    policy.record_economy = true;
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let mut intel = Intel::read(&w, &book, policy);
    if variant == "race" {
        intel.directive.trade.choice = buro_strategy::race::Choice::Race;
        intel.directive.trade.goal = Some(Cell(39, 22));
        intel
            .directive
            .trade
            .force
            .extend(ids.units.keys().copied());
    }
    let mut map = Geography::default();
    map.update(&w);
    let t = Turn {
        w: &w,
        ids: &ids,
        intel: &intel,
        book: &book,
        map: &map,
        policy,
    };
    let mut a = Activity::default();
    Commander::default().plan(&t, &mut a);
    if variant == "mass-caster" {
        let id = ids
            .units
            .iter()
            .find(|(_, o)| o.id == "controller")
            .unwrap()
            .0;
        a.assignments.remove(id);
        a.psychic.insert(*id, "e4".to_string());
    }
    assert_eq!(a.assignments.len(), 4, "{variant}");
    for o in a.assignments.values_mut() {
        o.role = match variant {
            "protect" => Role::Intercept,
            "rally" => Role::Rally,
            "withdraw" => Role::Withdraw,
            _ => Role::Blockade,
        };
        o.group = Some(44);
    }
    test(&t, &mut a)
}
fn probe(t: &Turn, a: &mut Activity) -> (Value, Vec<String>) {
    let mut c = Combat::default();
    let mut r = Report::default();
    let mut out = Vec::new();
    plan(&c, t, a, &mut r, &mut out);
    let sent = r.resolve(t.w, out);
    c.submitted(t, &sent, &mut r);
    let info = r.forecast.diagnostic().unwrap_or(Value::Null);
    (info["disengage"][0].clone(), sent)
}

#[test]
fn a_visible_screen_makes_a_long_pursuit_costlier_than_a_coordinated_release() {
    for case in [
        "screen",
        "hidden",
        "short",
        "immune",
        "isolated",
        "protect",
        "yard",
        "rally",
        "remote",
        "race",
        "disengage",
        "withdraw",
    ] {
        exercise(case, |t, a| {
            let (q, sent) = probe(t, a);
            match case {
                "screen" | "hidden" | "remote" => {
                    assert_eq!(q["mode"], "disengage", "{q}");
                    assert_eq!(q["accepted"], 4, "{q}");
                    assert_eq!(a.breaking.len(), 4);
                    assert_eq!(a.breaking_goals.len(), 4);
                    assert!(
                        a.breaking
                            .iter()
                            .all(|id| a.breaking_goals[id] == a.breaks[&44])
                    );
                    assert!(a.breaks.contains_key(&44));
                    assert!(sent.iter().all(|s| s.contains(":march:")), "{sent:?}");
                    let positions = sent
                        .iter()
                        .map(|s| s.split(':').skip(4).collect::<Vec<_>>())
                        .collect::<BTreeSet<_>>();
                    assert_eq!(positions.len(), 4);
                    assert!(q["beforeFirst"].as_i64().unwrap() > 0);
                    assert!(q["loss"].as_i64().unwrap() > q["withdrawLoss"].as_i64().unwrap());
                }
                "protect" | "isolated" | "yard" | "rally" => {
                    assert_eq!(q["mode"], "hold", "{case} {q}")
                }
                "short" | "immune" => {
                    // The rear unit brings no range advantage against the
                    // current armor. Its escort can be evaluated, but it
                    // must not provoke a special attack or an exit.
                    assert_eq!(q["mode"], "hold", "{case} {q}");
                    assert_eq!(q["target"][0], "GUARD");
                    assert!(q["outnumbered"].is_object());
                    assert!(q["followValue"].as_i64().unwrap() > 0);
                    assert!(a.site_defense.is_empty());
                    assert!(sent.is_empty());
                    assert!(a.breaking_goals.is_empty());
                }
                _ => assert_eq!(q, Value::Null, "{case} {q}"),
            }
        })
    }
}

#[test]
fn point_blank_focus_spends_only_enough_ready_shots_and_never_pursues() {
    for case in ["near", "hurt"] {
        exercise(case, |t, a| {
            let (q, sent) = probe(t, a);
            assert!(
                matches!(q["mode"].as_str(), Some("strike" | "focus")),
                "{q}"
            );
            let primary = sent
                .iter()
                .filter(|s| s.starts_with("fire-") && s.ends_with("-0"))
                .count();
            assert_eq!(primary, if case == "hurt" { 1 } else { 2 }, "{q}");
            assert_eq!(
                sent.len(),
                primary + q["coverAccepted"].as_u64().unwrap() as usize
            );
            assert!(sent.iter().all(|s| s.starts_with("fire-")));
            if case == "near" {
                assert_eq!(q["coverAccepted"], 2, "{q}");
                assert_eq!(sent.len(), 4, "{q}");
            }
            assert!(a.breaks.is_empty());
        })
    }
}
#[test]
fn fragments_follow_the_rule_file_and_the_actual_shape_of_the_column() {
    let mut damage = Vec::new();
    for case in ["screen", "separate", "fragments", "no-chain"] {
        exercise(case, |t, a| {
            let (q, _) = probe(t, a);
            damage.push(q["fragmentLoss"].as_i64().unwrap());
        })
    }
    assert!(damage[0] > damage[1], "{damage:?}");
    assert_eq!(&damage[2..], &[0, 0]);
}
#[test]
fn higher_priority_orders_remove_credit_for_interrupted_escape_commands() {
    exercise("screen", |t, a| {
        let mut c = Combat::default();
        let mut r = Report::default();
        let mut out = Vec::new();
        plan(&c, t, a, &mut r, &mut out);
        out.push((240, Intent::Stance(t.w.units[0], "stop")));
        let sent = r.resolve(t.w, out);
        c.submitted(t, &sent, &mut r);
        let p = r.forecast.diagnostic().unwrap();
        assert_eq!(p["disengage"][0]["ordered"], 4);
        assert_eq!(p["disengage"][0]["accepted"], 3);
    })
}

fn sequence(t: &Turn, a: &Activity, variant: &str) -> Vec<(Value, Vec<String>, usize)> {
    let mut registry = Registry::default();
    let mut c = Combat::default();
    let mut result = Vec::new();
    let mut policy = t.policy;
    if matches!(variant, "strike-exit" | "memory" | "peel") {
        policy = Options::parse(["--ablate", variant].map(std::ffi::OsString::from))
            .unwrap()
            .policy;
    }
    policy.record_economy = variant != "silent";
    for n in 0..=4 {
        let mut v = t.w.view.clone();
        v["frame"] = json!(160 + n * 16);
        v["tick"] = json!(10 + n);
        if n > 0 {
            let target = &mut v["enemies"][0];
            target["id"] = json!(format!("alias-{n}"));
            for act in v["actions"].as_array_mut().unwrap() {
                if act["target"] == "e0" {
                    act["target"] = json!(format!("alias-{n}"))
                }
            }
            match variant {
                "lost" | "silent" | "partial" | "memory" | "strike-exit" => {
                    v["enemies"] = json!([]);
                    v["actions"] = json!([]);
                }
                "deferred" | "reassigned" | "far" | "local" => {
                    v["enemies"] = json!([]);
                    v["actions"] = json!([]);
                }
                vrs if vrs.starts_with("peel") => match n {
                    1 => (),
                    2 => {
                        v["enemies"][0]["health"] = match variant {
                            "peel-none" => Value::Null,
                            "peel-resists" => json!(95),
                            _ => json!(25),
                        };
                        for u in v["units"].as_array_mut().unwrap() {
                            u["health"] = if variant == "peel-healthy" {
                                json!(95)
                            } else {
                                json!(65)
                            };
                        }
                    }
                    _ => {
                        v["enemies"] = json!([]);
                        v["actions"] = json!([]);
                    }
                },
                "ambiguous" => {
                    let mut other = v["enemies"][0].clone();
                    other["id"] = json!("double");
                    other["x"] = json!(23);
                    v["enemies"].as_array_mut().unwrap().push(other);
                }
                "owner" => v["enemies"][0]["owner"] = json!("red"),
                "renumber" => v["units"][0]["health"] = json!(5),
                "risk" => {
                    for u in v["units"].as_array_mut().unwrap() {
                        u["health"] = json!(5)
                    }
                }
                "unavailable" => v["actions"] = json!([]),
                "escaped" => v["enemies"][0]["x"] = json!(24 + n),
                "interrupt" if n > 1 => {
                    v["enemies"] = json!([]);
                    v["actions"] = json!([]);
                }
                _ => v["enemies"][0]["health"] = json!(0),
            }
        }
        let w = World::read(&v).unwrap();
        let mut ids = registry.advance(&w, t.book);
        if variant == "full-relabel" && n == 1 {
            ids.units = ids
                .units
                .into_iter()
                .map(|(id, u)| (Actor(id.0 + 100), u))
                .collect();
            ids.previous.clear();
        }
        let intel = Intel::read(&w, t.book, policy);
        let turn = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            book: t.book,
            map: t.map,
            policy,
        };
        let mut active = Activity {
            assignments: a.assignments.clone(),
            ..Default::default()
        };
        for &id in ids.units.keys() {
            active
                .assignments
                .entry(id)
                .or_insert(*a.assignments.values().next().unwrap());
        }
        let first = *ids.units.keys().next().unwrap();
        let last = *ids.units.keys().last().unwrap();
        match (variant, n) {
            ("whole", 1) => {
                for o in active.assignments.values_mut() {
                    o.group = None;
                    o.role = Role::Withdraw;
                }
            }
            ("deferred", 1) => {
                active.occupied.insert(first);
            }
            ("reassigned", 1) => {
                let o = active.assignments.get_mut(&first).unwrap();
                o.role = Role::Withdraw;
                o.group = Some(72);
            }
            ("local" | "far", 0) => {
                active.assignments.get_mut(&last).unwrap().role = Role::Withdraw
            }
            ("local" | "far", 1) => {
                let o = active.assignments.get_mut(&last).unwrap();
                o.role = Role::Cover;
                o.goal = if variant == "far" {
                    Cell(40, 40)
                } else {
                    Cell(21, 22)
                };
            }
            _ => (),
        }
        let mut report = Report::default();
        let mut out = Vec::new();
        plan(&c, &turn, &mut active, &mut report, &mut out);
        if n == 1 && matches!(variant, "full-relabel" | "whole") {
            assert_eq!(active.breaking_goals.len(), 4);
        }
        if variant == "partial" && n == 0 || variant == "interrupt" && n == 1 {
            let actor = if n == 0 {
                report.claims[0]
            } else {
                *c.last.keys().next().unwrap()
            };
            out.push((230, Intent::Stance(ids.get(actor).unwrap(), "stop")));
        }
        if n == 1 && matches!(variant, "deferred" | "reassigned" | "local" | "far") {
            assert_eq!(
                active.breaking_goals.len(),
                if variant == "far" { 3 } else { 4 },
                "{variant}"
            );
            assert_eq!(active.breaking_goals.contains_key(&last), variant != "far");
        }
        let sent = report.resolve(&w, out);
        c.submitted(&turn, &sent, &mut report);
        let p = report.forecast.diagnostic().unwrap_or(Value::Null);
        result.push((p["disengage"][0].clone(), sent, active.breaking.len()));
        if n > 0
            && !matches!(variant, "deadline" | "escaped")
            && (variant != "interrupt" || n >= 2)
            && (!variant.starts_with("peel") || n >= 3)
        {
            break;
        }
        if !active.breaking.is_empty() {
            break;
        }
    }
    result
}
#[test]
fn strike_tracks_only_a_unique_current_contact_and_leaves_if_authority_or_vision_lapses() {
    exercise("near", |t, a| {
        for (variant, cause) in [
            ("lost", "lost"),
            ("ambiguous", "ambiguous"),
            ("owner", "lost"),
            ("risk", "risk"),
            ("unavailable", "unavailable"),
            ("deadline", "deadline"),
            ("escaped", "escaped"),
        ] {
            let q = sequence(t, a, variant);
            assert_eq!(q[0].0["mode"], "strike", "{q:?}");
            assert_eq!(q[0].0["accepted"], 2);
            assert_eq!(q[0].0["retained"], true);
            for (obs, sent, breaking) in &q[1..q.len() - 1] {
                assert_eq!(obs["mode"], "watch", "{variant} {q:?}");
                assert_eq!(obs["held"], 2);
                assert_eq!(obs["retained"], true);
                assert_eq!(*breaking, 0);
                assert!(sent.is_empty());
            }
            let (event, sent, breaking) = q.last().unwrap();
            assert_eq!(event["mode"], "disengage", "{variant} {q:?}");
            assert_eq!(event["originFrame"], 160);
            assert_eq!(event["cause"], cause, "{variant} {q:?}");
            assert_eq!(
                event["targetVisible"],
                !matches!(cause, "lost" | "ambiguous")
            );
            assert!(event.get("kill").is_none());
            assert_eq!(*breaking, 4);
            assert_eq!(sent.len(), 4);
            assert!(sent.iter().all(|s| s.contains(":march:")));
            if variant == "deadline" {
                assert_eq!(q.len(), 5, "a living 0% bucket is not death")
            }
        }
    })
}

#[test]
fn strike_requires_a_complete_submission_and_does_not_depend_on_diagnostics() {
    exercise("near", |t, a| {
        let normal = sequence(t, a, "lost");
        let silent = sequence(t, a, "silent");
        for (n, s) in normal.iter().zip(&silent) {
            assert_eq!(n.1, s.1);
            assert_eq!(n.2, s.2);
            assert!(s.0.is_null())
        }
        for variant in ["partial", "interrupt", "memory", "strike-exit"] {
            let q = sequence(t, a, variant);
            if variant == "partial" {
                assert_eq!(q[0].0["retained"], false);
                assert_eq!(q[0].0["accepted"], 1)
            }
            if variant == "interrupt" {
                assert_eq!(q[1].0["retained"], false);
                assert_eq!(q[1].0["mode"], "watch")
            }
            if matches!(variant, "memory" | "strike-exit") {
                assert_eq!(q[0].0["mode"], "focus", "{q:?}");
                assert_eq!(
                    q[0].1,
                    normal[0]
                        .1
                        .iter()
                        .filter(|s| s.ends_with("-0"))
                        .cloned()
                        .collect::<Vec<_>>()
                );
            }
            assert_eq!(q.last().unwrap().2, 0, "{variant} {q:?}");
        }
    })
}
#[test]
fn new_tracking_numbers_may_join_only_the_current_withdrawal() {
    exercise("near", |t, a| {
        let q = sequence(t, a, "renumber");
        assert_eq!(q[1].0["cause"], "incomplete", "{q:?}");
        assert_eq!(q[1].0["joined"], 1);
        assert_eq!(q[1].2, 4);
        assert!(q[1].1.iter().all(|s| s.contains(":march:")));
    })
}
#[test]
fn ambiguous_targets_allow_immediate_fire_without_a_lease() {
    exercise("ambiguous-start", |t, a| {
        let (q, sent) = probe(t, a);
        assert_eq!(q["mode"], "focus", "{q}");
        assert_eq!(sent.len(), 2);
        assert!(q["deadline"].is_null());
        assert!(q["scores"][1].is_null());
    })
}
#[test]
fn a_known_approach_heading_can_absorb_a_gap_but_an_unknown_turn_may_not() {
    exercise("near", |t, a| {
        let g = group(
            t,
            44,
            available(&Combat::default(), t, a).remove(&44).unwrap(),
        )
        .unwrap();
        let e = g
            .enemies
            .iter()
            .find(|e| e.target.object.code == "BACK")
            .unwrap()
            .target;
        let mut m = g.members[0];
        m.s.speed = 16;
        m.s.rot = 5;
        let delayed = forecast::upper(t, m, e, 32);
        assert!(delayed > strike::window(32));
        let mut ids = Registry::default().advance(t.w, t.book);
        ids.elapsed = 16;
        ids.previous.insert(m.id, (Cell(19, 20), Some(100), 0));
        let aligned = Turn { ids: &ids, ..*t };
        assert!(forecast::upper(&aligned, m, e, 32) <= strike::window(32));
    });
}

#[test]
fn an_exposed_shooter_leaves_a_tick_ahead_only_with_confirmed_damage_and_cover() {
    exercise("near", |t, a| {
        for variant in [
            "peel-on",
            "peel",
            "peel-resists",
            "peel-none",
            "peel-healthy",
        ] {
            let q = sequence(t, a, variant);
            assert_eq!(q.len(), 4, "{q:?}");
            assert_eq!(q[1].0["mode"], "watch");
            let (p, sent, b) = &q[2];
            assert_eq!(*b, 0);
            assert_eq!(p["retained"], true);
            if variant == "peel-on" {
                assert_eq!(p["mode"], "peel", "{q:?}");
                assert_eq!(p["held"], 1);
                assert_eq!(p["accepted"], 1);
                assert_eq!(sent.len(), 1);
                assert!(sent[0].contains(":march:"));
            } else {
                assert_eq!(p["mode"], "watch", "{q:?}");
                assert_eq!(p["held"], 2);
                assert!(sent.is_empty());
            }
            assert_eq!(q[3].0["cause"], "lost");
            assert_eq!(q[3].2, 4);
        }
    })
}

#[test]
fn handoff_keeps_preempted_and_locally_reassigned_actors_without_stealing_other_tasks() {
    exercise("near", |t, a| {
        for variant in ["deferred", "reassigned", "local", "far"] {
            let q = sequence(t, a, variant);
            let p = &q[1].0;
            assert_eq!(p["mode"], "disengage", "{q:?}");
            assert_eq!(p["joined"], if variant == "local" { 1 } else { 0 }, "{q:?}");
            assert_eq!(
                p["accepted"],
                if variant == "local" { 4 } else { 3 },
                "{q:?}"
            );
            assert_eq!(
                p["deferred"].as_array().unwrap().len(),
                usize::from(matches!(variant, "deferred" | "reassigned"))
            );
        }
    })
}

#[test]
fn home_intercept_and_local_search_share_the_same_alert_without_a_long_chase() {
    exercise("perimeter", |t, a| {
        for o in a.assignments.values_mut() {
            o.role = Role::Intercept;
            o.goal = Cell(29, 22);
        }
        let (r, _) = probe(t, a);
        assert_eq!(r["mode"], "hold", "{r}");
        assert_eq!(r["defending"].as_array().unwrap().len(), 4);
        assert!(a.breaking_goals.is_empty());
        for (&id, &u) in &t.ids.units {
            let stats = t.book.profile(u);
            assert_eq!(a.site_defense[&id].0, Cell(17, 19));
            let duty = pursuit::Duty::for_actor(t, a, id, stats).unwrap();
            let f = Fighter {
                id,
                u,
                stats,
                targets: attack(t.book, u, stats, t.w, t.intel, t.policy),
                ready: 0,
                cross: false,
            };
            let far = *f
                .targets
                .iter()
                .find(|c| c.t.object.code == "BACK")
                .unwrap();
            assert!(!duty.extra(t, a, &f, far));
            let close = *f
                .targets
                .iter()
                .find(|c| c.t.object.code == "GUARD" && c.d <= c.h.range)
                .unwrap();
            assert!(duty.extra(t, a, &f, close));
        }
    })
}

#[test]
fn total_track_break_can_rejoin_an_exit_but_never_restore_a_strike() {
    exercise("near", |t, a| {
        let new = sequence(t, a, "full-relabel");
        let (p, sent, breaking) = &new[1];
        assert_eq!(p["cause"], "incomplete", "{new:?}");
        assert_eq!(p["recovered"], 4);
        assert_eq!(*breaking, 4);
        assert!(sent.iter().all(|x| x.contains(":march:")));
        let old = sequence(t, a, "whole");
        let (p, sent, breaking) = &old[1];
        assert_eq!(p["cause"], "interrupted");
        assert_eq!(p["deferred"].as_array().unwrap().len(), 4);
        assert!(sent.is_empty());
        assert_eq!(*breaking, 0);
    })
}

#[test]
fn a_conventional_firing_line_can_force_an_exit_without_a_range_advantage() {
    for case in [
        "mass",
        "mass-home",
        "mass-weak",
        "mass-duel",
        "outnumbered",
        "mass-ready",
    ] {
        exercise(case, |t, a| {
            let (p, sent) = probe(t, a);
            if case == "mass" {
                assert_eq!(p["mode"], "disengage", "{p}");
                assert!(p["outnumbered"].is_object());
                assert_eq!(a.breaking_goals.len(), 4);
                assert!(sent.iter().all(|s| s.contains(":march:")));
            } else {
                if case == "mass-ready" {
                    assert_eq!(p["outnumbered"]["hold"], 1, "{p}");
                    assert_eq!(p["mode"], "hold", "{p}");
                }
                assert!(a.breaking_goals.is_empty(), "{case} {p}");
                assert!(sent.is_empty(), "{case} {p}");
            }
        });
    }
}

#[test]
fn a_covered_second_site_can_give_ground_but_never_the_last_producer() {
    for case in [
        "mass-post",
        "mass-post-factory",
        "mass-post-sole",
        "mass-post-other",
        "mass-post-low",
        "mass-post-exposed",
        "mass-post-offline",
        "mass-post-construction",
        "mass-post-yard",
        "mass-post-disabled",
        "mass-post-no-orders",
    ] {
        exercise(case, |t, a| {
            let (p, orders) = probe(t, a);
            let should_move = matches!(case, "mass-post" | "mass-post-factory");
            assert_eq!(!orders.is_empty(), should_move, "{case} {p}");
            if should_move {
                assert!(
                    orders.iter().all(|q| q.contains(":march:")),
                    "{case} {orders:?}"
                );
                assert_eq!(p["mode"], "disengage", "{case} {p}");
                assert_eq!(p["postFallback"], true, "{case} {p}");
                assert_eq!(p["accepted"], orders.len(), "{case}");
            } else if case != "mass-post-no-orders" {
                assert!(a.breaking_goals.is_empty(), "{case} {p}");
            }
        })
    }
}

#[test]
fn a_real_shot_on_the_yard_allows_a_bounded_counter_by_a_healthy_tank() {
    exercise("under-fire", |t, a| {
        let (p, _) = probe(t, a);
        assert_eq!(p["mode"], "hold");
        for (&id, &u) in &t.ids.units {
            let stats = t.book.profile(u);
            let duty = pursuit::Duty::for_actor(t, a, id, stats).unwrap();
            let mut f = Fighter {
                id,
                u,
                stats,
                targets: attack(t.book, u, stats, t.w, t.intel, t.policy),
                ready: 0,
                cross: false,
            };
            let back = *f
                .targets
                .iter()
                .find(|c| c.t.object.code == "BACK")
                .unwrap();
            assert!(
                duty.extra(t, a, &f, back),
                "missed legal response at {:?} speed={}",
                u.pos,
                stats.speed
            );
            f.ready = 96;
            assert!(!duty.extra(t, a, &f, back));
            f.ready = 0;
            f.stats.speed = 8;
            assert!(!duty.extra(t, a, &f, back));
            f.stats.speed = stats.speed;
            f.u.hp = Some(35);
            assert!(!duty.extra(t, a, &f, back));
        }
    });
}

#[test]
fn conventional_holding_may_not_claim_shots_that_require_an_advance() {
    exercise("mass", |t, a| {
        let (p, _) = probe(t, a);
        // Only one LINE already has the exact range of five cells.
        // Its two shots before f128 cannot kill a 300HP GUARD.
        assert!(p["first"].is_number(), "{p}");
        assert!(p["kill"].is_null(), "{p}");
    });
}

fn exit_orders(a: &mut Activity) {
    for o in a.assignments.values_mut() {
        o.role = Role::Withdraw;
        o.goal = Cell(5, 28);
    }
}

#[test]
fn withdrawal_cover_needs_a_complete_immediate_volley_and_never_repeats() {
    exercise("cover-stopped", |t, a| {
        exit_orders(a);
        let mut c = Combat::default();
        let mut r = Report::default();
        let mut out = Vec::new();
        plan(&c, t, a, &mut r, &mut out);
        let sent = r.resolve(t.w, out);
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert!(
            sent.iter()
                .all(|x| x.starts_with("fire-") && x.ends_with("-0"))
        );
        assert_eq!(a.breaking_goals.len(), 4);
        assert!(a.occupied.is_empty());
        c.submitted(t, &sent, &mut r);
        let q = r.forecast.diagnostic().unwrap();
        assert_eq!(q["exitCover"][0]["accepted"], 2);
        a.breaking_goals.clear();
        a.events.clear();
        let mut repeat = Vec::new();
        plan(&c, t, a, &mut Report::default(), &mut repeat);
        assert!(repeat.is_empty());
    });
}

#[test]
fn interrupted_cover_falls_back_to_routes_and_cannot_force_a_partial_volley() {
    exercise("cover-stopped", |t, a| {
        exit_orders(a);
        let c = Combat::default();
        let mut r = Report::default();
        let mut out = Vec::new();
        plan(&c, t, a, &mut r, &mut out);
        assert_eq!(out.len(), 2);
        let Intent::Offered(o) = out[0].1 else {
            panic!("not direct")
        };
        let actor = *t
            .ids
            .units
            .values()
            .find(|u| u.id == text(o, "unit"))
            .unwrap();
        out.push((250, Intent::Stance(actor, "guard")));
        for &u in t.ids.units.values() {
            out.push((160, Intent::Route(u, Cell(5, 28), false)));
        }
        let sent = r.resolve(t.w, out);
        assert_eq!(sent.len(), 4);
        assert_eq!(sent.iter().filter(|s| s.contains(":march:")).count(), 3);
        assert!(!sent.iter().any(|s| s.starts_with("fire-")));
    });
}

#[test]
fn withdrawal_never_reopens_for_a_chase_or_steals_occupied_actors() {
    for case in [
        "screen",
        "isolated",
        "near",
        "cover-stopped",
        "cover-no-loss",
    ] {
        exercise(case, |t, a| {
            exit_orders(a);
            if case == "cover-stopped" {
                a.occupied.extend(t.ids.units.keys().take(3));
            }
            let (_, sent) = probe(t, a);
            assert!(sent.is_empty(), "{case} {sent:?}");
            assert!(a.breaking_goals.is_empty());
        });
    }
}

#[test]
fn conventional_cover_does_not_leave_the_controller_alone_on_the_capture_tick() {
    exercise("mass-caster", |t, a| {
        let (p, sent) = probe(t, a);
        assert_eq!(p["mode"], "hold", "{p}");
        assert_eq!(p["outnumbered"]["controller"], true);
        assert!(sent.is_empty() && a.breaking_goals.is_empty());
        a.psychic.clear();
        let (p, sent) = probe(t, a);
        assert_eq!(p["mode"], "disengage", "{p}");
        assert_eq!(sent.len(), 4);
    });
}

#[test]
fn passing_tanks_provide_only_an_in_range_moving_fire_margin() {
    for (kind, mobile) in [
        ("passing", true),
        ("near", false),
        ("screen", false),
        ("cover-stopped", false),
    ] {
        exercise(kind, |t, a| {
            let c = Combat::default();
            for o in a.assignments.values_mut().skip(2) {
                o.role = Role::Withdraw;
            }
            let g = group(t, 44, available(&c, t, a).remove(&44).unwrap()).unwrap();
            let (assets, margin) = forecast::passing(&c, t, a, &g);
            assert_eq!(assets > 0, mobile, "{kind} {assets}");
            assert_eq!(margin > 0, mobile, "{kind} {margin}");
            if mobile {
                // The two crossing units share a single 150HP target.
                assert_eq!(margin, 1200);
                a.static_damage.insert("e0".into(), 150);
                assert_eq!(forecast::passing(&c, t, a, &g), (0, 0));
                a.static_damage.clear();
            }
            assert!(a.occupied.is_empty());
            a.occupied.extend(a.assignments.keys().skip(2));
            assert_eq!(forecast::passing(&c, t, a, &g), (0, 0));
        });
    }
}
