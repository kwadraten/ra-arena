use super::*;
use crate::{
    geography::Geography,
    options::Policy,
    rules::{Book, tests::compile},
    strategic::Intel,
    tracking::Registry,
    world::World,
};

fn view(frame: u32, hp: i32) -> Value {
    json!({"tick":frame/16,"frame":frame,"rally":[4,5],"units":[{"id":"u","type":"APOC","category":"vehicle","x":2,"y":5,"health":100}],
 "buildings":[],"actions":[{"id":"go","unit":"u","kind":"attack","target":"t"}],"production":[],"terrain":[],
 "enemies":[{"id":"t","type":"APOC","owner":"Other","category":"vehicle","x":5,"y":5,"health":hp}],"neutralBuildings":[]})
}
struct Run {
    reg: Registry,
    book: Book,
    model: Calibration,
    map: Geography,
}
impl Run {
    fn new(change: &str) -> Self {
        Self {
            reg: Registry::default(),
            book: compile(change),
            model: Calibration::default(),
            map: Geography::default(),
        }
    }
    fn step(&mut self, v: Value, order: &str) {
        self.probe(v, order);
    }
    fn probe(&mut self, v: Value, order: &str) -> Option<Estimate> {
        let w = World::read(&v).unwrap();
        let ids = self.reg.advance(&w, &self.book);
        let policy = Policy::default();
        let intel = Intel::read(&w, &self.book, policy);
        let t = Turn {
            w: &w,
            map: &self.map,
            book: &self.book,
            policy,
            ids: &ids,
            intel: &intel,
        };
        self.model.observe(&t);
        if !order.is_empty() {
            self.model.submitted(&t, &[order.to_owned()]);
        }
        let target = intel.by_id("t")?;
        self.model.estimate(&t, t.ids.id(*w.units.first()?), target)
    }
}

const CLOCK: &str =
    "[P]\nInviso=yes\n[BASE]\nStrength=500\nArmor=heavy\nClickRepairable=no\n[Gun]\nROF=60";
fn stationary(frame: u32, hp: i32) -> Value {
    let mut v = view(frame, hp);
    v["enemies"][0]["category"] = json!("building");
    v["enemies"][0]["type"] = json!("BASE");
    v
}
#[test]
fn timing_requires_complete_static_evidence_and_resets_on_gap() {
    let mut run = Run::new(CLOCK);
    run.step(stationary(0, 100), "go");
    for now in [16, 32, 48] {
        assert!(
            run.probe(stationary(now, if now < 48 { 100 } else { 90 }), "")
                .is_none()
        );
    }
    let phase = run.probe(stationary(64, 90), "go").unwrap();
    assert!(phase.phase);
    assert_eq!(
        (phase.earliest, phase.latest, phase.delay),
        (28, 44, Some(36))
    );
    assert_eq!(run.model.diagnostics()["clock"]["predictions"][0][6], true);
    assert!(run.probe(stationary(96, 90), "").is_none());
    assert_eq!(run.model.diagnostics()["clock"]["phase"], 0);
}

#[test]
fn learning_binds_to_effective_rules_not_static_unit_names() {
    let mut run = Run::new(CLOCK);
    for start in [0, 80] {
        let mut first = stationary(start, 100);
        if start == 80 {
            first["enemies"][0]["x"] = json!(4);
        }
        let probe = run.probe(first, "go");
        if start == 80 {
            assert!(probe.unwrap().delay.is_none());
        }
        for dt in [16, 32, 48, 64] {
            let mut v = stationary(start + dt, if dt < 48 { 100 } else { 90 });
            if start == 80 {
                v["enemies"][0]["x"] = json!(4);
            }
            run.step(v, "");
        }
    }
    let est = run.probe(stationary(160, 100), "").unwrap();
    assert_eq!((est.phase, est.delay, est.samples), (false, Some(40), 2));
    run.book = compile(&format!("{CLOCK}\nROF=74"));
    assert!(run.probe(stationary(176, 100), "").is_none());
    run.book = compile(CLOCK);
    run.map.atlas.rules_hash = "new".to_owned();
    assert!(run.probe(stationary(192, 100), "").is_none());
    run.map.atlas.rules_hash.clear();
    assert!(run.probe(stationary(0, 100), "").is_none());
}

#[test]
fn movement_and_unobserved_damage_do_not_produce_a_phase() {
    for mode in ["move", "no_change", "excess"] {
        let mut run = Run::new(CLOCK);
        run.step(stationary(0, 100), "go");
        for now in [16, 32, 48, 64] {
            let mut v = stationary(
                now,
                if now <= 32 || mode == "no_change" {
                    100
                } else if mode == "move" {
                    90
                } else {
                    55
                },
            );
            if mode == "move" && now == 32 {
                v["units"][0]["y"] = json!(6);
            }
            assert!(run.probe(v, "").is_none_or(|p| p.delay.is_none()));
        }
        assert_eq!(run.model.diagnostics()["clock"]["phase"], 0);
        assert_eq!(run.model.diagnostics()["clock"]["ready"], 0);
    }
}
#[test]
fn flooring_boundaries() {
    assert_eq!(bucket(100, 0), Some((1, 4)));
    assert_eq!(bucket(350, 95), Some((333, 349)));
    assert_eq!(bucket(350, 100), Some((350, 350)));
    assert_eq!(bucket(100, 99), None);
    assert_eq!(bucket(10, 5), None);
    assert_eq!(loss(800, 100, 95), Some((1, 40)));
    assert_eq!(loss(800, 90, 95), None);
}

#[test]
fn one_order_across_four_windows_no_alias_reuse() {
    let mut run = Run::new("[P]\nInviso=yes");
    run.step(view(0, 100), "go");
    assert_eq!(
        run.model.diagnostics()["forecast"][0][3],
        json!([40, 40, 80, 80])
    );
    for (f, hp) in [(16, 95), (32, 95), (48, 90), (64, 90)] {
        let mut v = view(f, hp);
        v["units"][0]["id"] = json!(format!("u{f}"));
        v["enemies"][0]["id"] = json!(format!("t{f}"));
        run.step(v, "");
    }
    assert_eq!(run.model.started, 1);
    assert_eq!(run.model.windows[0], [1, 0, 1, 0, 1, 0, 1]);
    assert_eq!(run.model.windows[2], [1, 0, 1, 0, 0, 1, 1]);
    assert!(run.model.pending.is_empty());
}

#[test]
fn overrun_and_uncertain_arrivals_stay_separate() {
    let mut arc = Run::new("[P]\nArcing=yes");
    arc.step(view(0, 100), "go");
    arc.step(view(16, 100), "");
    assert_eq!(arc.model.windows[0], [1, 0, 0, 0, 0, 0, 0]);
    let mut far = Run::new("[P]\nArcing=yes");
    for f in [0, 16] {
        let mut v = view(f, 100);
        v["enemies"][0]["x"] = json!(8);
        far.step(v, if f == 0 { "go" } else { "" });
    }
    assert_eq!(far.model.windows[0], [1, 1, 0, 0, 0, 0, 0]);
    let mut run = Run::new("[P]\nInviso=yes");
    run.step(view(0, 100), "go");
    run.step(view(16, 80), "");
    assert_eq!(run.model.windows[0], [1, 0, 1, 1, 0, 0, 0]);
}

#[test]
fn rejected_cases_do_not_count_as_kills() {
    for why in [
        "lost_contact",
        "lost_actor",
        "healing",
        "ambiguous",
        "multiple",
        "gap",
        "moved",
    ] {
        let mut run = Run::new("[P]\nInviso=yes");
        let mut start = view(0, 90);
        if why == "moved" {
            start["enemies"][0]["x"] = json!(8);
        }
        run.step(start, "go");
        let mut v = view(16, 85);
        match why {
            "lost_contact" => v["enemies"] = json!([]),
            "lost_actor" => v["units"] = json!([]),
            "healing" => v["enemies"][0]["health"] = json!(95),
            "ambiguous" => {
                let mut another = v["enemies"][0].clone();
                another["id"] = json!("other");
                v["enemies"].as_array_mut().unwrap().push(another);
            }
            "multiple" => v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"another","type":"APOC","x":4,"y":5,"category":"vehicle"})),
            "gap" => v["frame"] = json!(32),
            "moved" => v["units"][0]["x"] = json!(0),
            _ => unreachable!(),
        }
        if why == "moved" {
            v["enemies"][0]["x"] = json!(8);
        }
        run.step(v, "");
        assert!(run.model.pending.is_empty(), "{why}");
        assert_eq!(run.model.windows[0], [0; 7], "{why}");
        assert_eq!(run.model.drops.get(why), Some(&1), "{why}");
    }
}
#[test]
fn stale_order_cancellation_and_recovery() {
    let mut run = Run::new("[P]\nInviso=yes");
    run.step(view(0, 100), "stale");
    assert_eq!(run.model.submitted, 0);
    run.step(view(16, 100), "go");
    run.step(view(32, 95), "r:2:stop:u");
    assert_eq!(run.model.drops["new_order"], 1);
    run.step(view(48, 95), "go");
    run.step(view(64, 90), "");
    assert_eq!(run.model.windows[0][0], 2);
    assert_eq!(run.model.windows[1][0], 0);
    run.step(view(0, 100), "");
    assert_eq!(run.model.started, 0);
}
#[test]
fn special_and_ambiguous_emission_excluded() {
    for change in [
        "[P]\nInaccurate=yes\nArcing=yes",
        "[Gun]\nBurst=2",
        "[P]\nROT=1\nInviso=yes",
        "[P]\nAA=yes",
    ] {
        let mut run = Run::new(change);
        run.step(view(0, 100), "go");
        assert_eq!(run.model.started, 0, "{change}");
    }
}

#[test]
fn possible_repair_is_not_reclassified_as_a_confirmed_hit() {
    let mut run = Run::new("[P]\nInviso=yes\n[PLANT]\nStrength=750\nArmor=heavy\nCost=800");
    for (frame, hp) in [(0, 100), (16, 95)] {
        let mut v = view(frame, hp);
        v["enemies"][0]["type"] = json!("PLANT");
        v["enemies"][0]["category"] = json!("building");
        run.step(v, if frame == 0 { "go" } else { "" });
    }
    assert_eq!(run.model.repair_compatible[0], 1);
    assert_eq!(run.model.windows[0][6], 0);
}
