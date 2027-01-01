use super::*;
mod pulse;
use crate::{
    evasion::Evasion, execute::resolve, geography::Geography, rules::tests::compile,
    strategic::Intel, tracking::Registry,
};
use serde_json::{Value, json};

struct Sim {
    book: crate::rules::Book,
    g: Geography,
    registry: Registry,
    c: Command,
    evasion: Evasion,
}
impl Sim {
    fn new(change: &str) -> Self {
        let rules = "[InfantryTypes]\n7=PTROOP\n[VehicleTypes]\n8=MIND\n9=CAOS\n[YURI]\nCost=800\nSpeed=5\nArmor=flak\nStrength=100\nPrimary=MC\n[PTROOP]\nCost=1000\nSpeed=5\nArmor=flak\nStrength=100\nPrimary=MC\nElitePrimary=MCElite\n[MIND]\nCost=1750\nSpeed=5\nArmor=heavy\nStrength=500\nPrimary=Multi\n[MC]\nWarhead=Control\nRange=7\nDamage=1\nROF=200\n[MCElite]\nWarhead=Control\nRange=14\nDamage=10\nROF=200\n[Multi]\nInfiniteMindControl=yes\nWarhead=Control\nRange=6\nDamage=3\nROF=10\n[CAOS]\nPrimary=Cloud\n[Cloud]\nWarhead=Gas\nRange=3\nDamage=600\nROF=45\n[Gas]\nPsychedelic=yes\n[APOC]\nSpeed=6\n[HARV]\nImmuneToPsionics=yes\n";
        Self {
            book: compile(&(rules.to_owned() + change)),
            g: Default::default(),
            registry: Default::default(),
            c: Default::default(),
            evasion: Default::default(),
        }
    }
    fn run(&mut self, v: Value, submit: bool) -> (Vec<String>, Activity, Links) {
        let w = World::read(&v).unwrap();
        self.g.update(&w);
        let ids = self.registry.advance(&w, &self.book);
        let mut intel = Intel::read(&w, &self.book, Default::default());
        let policy = Default::default();
        let obs = Turn {
            w: &w,
            book: &self.book,
            map: &self.g,
            ids: &ids,
            intel: &intel,
            policy,
        };
        intel.knowledge.links = self.c.observe(&obs);
        let t = Turn {
            w: &w,
            book: &self.book,
            map: &self.g,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let mut a = Activity::default();
        let mut plan = vec![];
        self.evasion.plan(&t, &mut a, &mut plan);
        self.c.plan(&t, &mut a, &mut plan);
        for (id, key) in &a.psychic {
            let actor = ids.get(*id).unwrap();
            let order = w.actions(actor).find(|o| o["target"] == *key).unwrap();
            plan.push((172, Intent::Offered(order)));
        }
        let actual = resolve(&w, plan);
        self.c.submitted(&t, if submit { &actual } else { &[] });
        (actual, a, intel.knowledge.links)
    }
}
fn body(id: &str, code: &str, x: i32) -> Value {
    json!({"id":id,"category":if code=="YURI"{"infantry"}else{"vehicle"},"type":code,"x":x,"y":7,"health":100,"veterancy":0})
}
fn scene(n: u32, code: &str, targets: &[(&str, i32)], converted: &[i32]) -> Value {
    let tag = format!("new{n}");
    let mut v = json!({"tick":n,"frame":n*16,"rally":[20,7],"maxOrdersPerStep":8,
        "units":[body(&tag,code,10)],"buildings":[{"id":"home","type":"BASE","category":"building","x":2,"y":7}],
        "actions":[{"id":"retreat","kind":"move","unit":tag,"x":9,"y":7},
                   {"id":"charge","kind":"move","unit":tag,"x":11,"y":7},
                   {"id":"side","kind":"move","unit":tag,"x":10,"y":8}],
        "production":[],"neutralBuildings":[],"enemies":[],"exploredTerrain":[],
        "terrain":[{"x":9,"y":7,"kind":0},{"x":11,"y":7,"kind":0},{"x":10,"y":8,"kind":0}]});
    for (i, &(kind, x)) in targets.iter().enumerate() {
        let name = format!("t{i}-{n}");
        v["enemies"]
            .as_array_mut()
            .unwrap()
            .push(body(&name, kind, x));
        v["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":format!("cast{i}"),"kind":"attack","unit":tag,"target":name}));
    }
    for (j, &x) in converted.iter().enumerate() {
        v["units"]
            .as_array_mut()
            .unwrap()
            .push(body(&format!("got{n}_{j}"), "APOC", x));
    }
    v
}
#[test]
fn never_chase_ignore_immune_and_wait_for_transfer_instead_of_claiming_a_kill() {
    let mut game = Sim::new("");
    let (orders, a, l) = game.run(scene(0, "YURI", &[("HARV", 13), ("APOC", 18)], &[]), true);
    assert!(
        a.psychic.is_empty()
            && !orders
                .iter()
                .any(|x| x.starts_with("cast") || x == "charge")
    );
    assert_eq!(l.value, 0);
    let (o, _, l) = game.run(scene(1, "YURI", &[("APOC", 16)], &[]), true);
    assert_eq!(o, ["cast0"]);
    assert_eq!(l.value, 0);
    let (o, a, l) = game.run(scene(2, "YURI", &[("APOC", 13)], &[16]), true);
    assert_eq!(l.value, 1750);
    assert_eq!(l.reversible.len(), 1);
    let subject = *l.reversible.first().unwrap();
    assert_eq!(l.controller(subject), Some(Actor(1)));
    assert!(a.psychic.is_empty());
    assert_eq!(o, ["retreat"]);
    let (_, _, l) = game.run(scene(3, "YURI", &[], &[]), true);
    assert_eq!(l.value, 0);
}
#[test]
fn ruling_out_ambiguity_time_gaps_and_range_limited_releases() {
    for (n, extras) in [(1, vec![15, 16]), (5, vec![16]), (1, vec![])] {
        let mut sim = Sim::new("");
        sim.run(scene(0, "YURI", &[("APOC", 16)], &[]), true);
        assert!(
            sim.run(scene(n, "YURI", &[], &extras), true)
                .2
                .reversible
                .is_empty()
        );
    }
    for (rule, retained) in [("", true), ("[YURI]\nMindControlRangeLimit=6", false)] {
        let mut sim = Sim::new(rule);
        sim.run(scene(0, "YURI", &[("APOC", 16)], &[]), true);
        let (o, _, l) = sim.run(scene(1, "YURI", &[], &[16]), true);
        assert_eq!(l.value, 1750);
        if !retained {
            assert!(!o.contains(&"retreat".to_owned()));
        }
        assert_eq!(
            sim.run(scene(2, "YURI", &[], &[17]), true).2.value > 0,
            retained
        );
    }
}
#[test]
fn no_budget_no_receipt_and_no_auto_acquire_create_no_link() {
    let mut sim = Sim::new("[YURI]\nCanPassiveAquire=no");
    sim.run(scene(0, "YURI", &[("APOC", 16)], &[]), false);
    assert_eq!(sim.run(scene(1, "YURI", &[], &[16]), true).2.value, 0);
}
#[test]
fn unlimited_manager_stops_manual_orders_at_safe_capacity() {
    let mut sim = Sim::new("");
    for n in 0..=3 {
        let targets = &[("APOC", 13 + n as i32)];
        let prev = (0..n).map(|i| 13 + i as i32).collect::<Vec<_>>();
        let (orders, _, links) = sim.run(scene(n, "MIND", targets, &prev), true);
        assert_eq!(links.count(Host::Unit(Actor(1))), n as usize);
        assert_eq!(orders.iter().any(|o| o == "cast0"), n < 3, "{n} {orders:?}");
    }
}
#[test]
fn value_tracks_current_hp_across_diagonal_motion_and_releases_on_controller_loss() {
    let mut game = Sim::new("");
    game.run(scene(0, "YURI", &[("APOC", 16)], &[]), true);
    assert_eq!(game.run(scene(1, "YURI", &[], &[16]), true).2.value, 1750);
    let mut v = scene(2, "YURI", &[], &[18]);
    v["units"][1]["y"] = json!(9);
    v["units"][1]["health"] = json!(40);
    let links = game.run(v, true).2;
    assert_eq!((links.value, links.reversible.len()), (700, 1));
    let mut v = scene(3, "YURI", &[], &[18]);
    v["units"].as_array_mut().unwrap().remove(0);
    v["actions"] = json!([]);
    assert_eq!(game.run(v, true).2.value, 0);
}
#[test]
fn crowded_capture_manager_evades_excess_passive_targets_even_when_nominally_free() {
    let mut sim = Sim::new("");
    sim.run(scene(0, "MIND", &[("APOC", 13)], &[]), true);
    let (o, a, l) = sim.run(
        scene(
            1,
            "MIND",
            &[("APOC", 14), ("APOC", 15), ("APOC", 16)],
            &[13],
        ),
        true,
    );
    assert_eq!(l.held.values().sum::<usize>(), 1);
    assert!(a.psychic.is_empty());
    assert_eq!(o, ["retreat"]);
}
#[test]
fn rank_does_not_create_a_capture_manager_or_add_link_capacity() {
    let sim = Sim::new("");
    let s = sim.book.get("PTROOP", "infantry", 3, None);
    assert_eq!((s.primary.range, s.control_slots), (14 * SCALE, 1));
    let c = sim.book.get("CAOS", "vehicle", 0, None);
    assert_eq!(c.hit(&s).damage, 0);
    assert_eq!(crate::strategic::threat(c), 0);
}
#[test]
fn observed_incoming_path_can_override_a_cast_without_identifying_a_target() {
    let mut sim = Sim::new("");
    for n in 0..3 {
        let mut v = scene(n, "YURI", &[("APOC", 16)], &[]);
        v["enemyProjectiles"] = json!([{"x":(168-60+20*n)*16,"y":120*16,"z":0}]);
        let (orders, a, _) = sim.run(v, false);
        if n == 2 {
            assert_eq!(orders, ["side"]);
            assert!(a.events.contains(&"mind_evade"));
        }
    }
}

#[test]
fn a_captured_vehicle_cannot_be_the_only_reason_to_keep_its_controller_exposed() {
    let mut game = Sim::new("");
    let (sent, _, _) = game.run(scene(1, "YURI", &[("APOC", 17)], &[]), true);
    assert_eq!(sent, ["cast0"]);
    let (sent, a, links) = game.run(scene(2, "YURI", &[], &[17]), true);
    assert_eq!(links.reversible.len(), 1);
    assert!(a.psychic.is_empty());
    assert_eq!(sent, ["retreat"]);
    assert!(a.events.contains(&"mind_preserve"));
    let mut limited = Sim::new("[YURI]\nMindControlRangeLimit=7");
    limited.run(scene(1, "YURI", &[("APOC", 17)], &[]), true);
    let (held, _, links) = limited.run(scene(2, "YURI", &[], &[17]), true);
    assert_eq!(links.reversible.len(), 1);
    assert!(!held.contains(&"retreat".to_owned()));
}

#[test]
fn a_psionics_immune_parasite_threatens_a_caster_even_without_regular_damage() {
    for (armor, retreat) in [("100%", true), ("0%", false)] {
        let mut game = Sim::new(&format!(
            "[DRON]\nImmuneToPsionics=yes\nSpeed=10\nCrusher=no\n[Jump]\nRange=1.5\nROF=15\nProjectile=P\n[Para]\nVerses=100%,{armor},100%,100%,100%,100%"
        ));
        let caster = game.book.get("YURI", "infantry", 0, None);
        let drone = game.book.get("DRON", "vehicle", 0, None);
        assert_eq!(drone.hit(&caster).damage, 0);
        assert_eq!(drone.can_parasite(&caster), retreat);
        let (sent, a, _) = game.run(scene(1, "YURI", &[("DRON", 12)], &[]), true);
        assert!(a.psychic.is_empty());
        assert_eq!(
            sent.contains(&"retreat".to_owned()),
            retreat,
            "{armor} {sent:?}"
        );
    }
}

#[test]
fn one_screened_extra_link_balances_defense_and_passive_overload() {
    for case in [
        "protected",
        "wounded",
        "rear",
        "ambiguous",
        "rapid",
        "burst",
        "delayed",
        "weak",
        "suppressed",
    ] {
        let changed = match case {
            "rapid" => "[Multi]\nROF=7",
            "burst" => "[Multi]\nBurst=2",
            "delayed" => "[Beam]\nInviso=no",
            "weak" => "[APOC]\nCost=120",
            "suppressed" => "[Gun]\nWarhead=NoAP\n[NoAP]\nVerses=0%,0%,0%,0%,0%,0%",
            _ => "",
        };
        let mut sim = Sim::new(&format!(
            "\n[Multi]\nProjectile=Beam\n[Beam]\nInviso=yes\n{changed}"
        ));
        let covered = |mut v: Value| {
            let x = if case == "rear" { 8 } else { 12 };
            v["units"]
                .as_array_mut()
                .unwrap()
                .push(body("escort", "APOC", x));
            v
        };
        sim.run(covered(scene(0, "MIND", &[("APOC", 13)], &[])), true);
        let mut v = covered(scene(
            1,
            "MIND",
            &[("APOC", 14), ("APOC", 15), ("APOC", 16)],
            &[13],
        ));
        if case == "wounded" {
            v["units"][0]["health"] = json!(60);
        }
        if case == "ambiguous" {
            v["units"]
                .as_array_mut()
                .unwrap()
                .push(body("new", "APOC", 15));
        }
        let (o, a, l) = sim.run(v, true);
        let follow = case == "protected";
        if case != "ambiguous" {
            assert_eq!(l.held.values().sum::<usize>(), 1, "{case}");
        }
        assert_eq!(a.events.contains(&"mind_follow"), follow, "{case} {o:?}");
        assert_eq!(
            o.iter().any(|q| q.starts_with("cast")),
            follow,
            "{case} {o:?}"
        );
        assert!(!o.iter().any(|q| q == "charge"));
        if follow {
            let q = covered(scene(2, "MIND", &[("APOC", 15), ("APOC", 16)], &[13, 14]));
            let (o, a, l) = sim.run(q, true);
            assert_eq!(l.held.values().sum::<usize>(), 2);
            assert!(a.psychic.is_empty());
            assert_eq!(o, ["retreat"]);
        }
    }
}

#[test]
fn screened_spare_caster_approaches_or_joins_instead_of_holding() {
    let mut sim = Sim::new("");
    let mut near = scene(0, "YURI", &[("APOC", 18)], &[]);
    near["units"].as_array_mut().unwrap().push(json!({
        "id": "screen", "category": "vehicle", "type": "APOC",
        "x": 11, "y": 6, "health": 100, "veterancy": 0
    }));
    let (orders, a, _) = sim.run(near, true);
    assert!(a.events.contains(&"mind_approach"));
    assert_eq!(orders, ["charge"]);

    let mut far = scene(1, "YURI", &[("APOC", 40)], &[]);
    far["units"].as_array_mut().unwrap().push(json!({
        "id": "screen", "category": "vehicle", "type": "APOC",
        "x": 11, "y": 6, "health": 100, "veterancy": 0
    }));
    let (orders, a, _) = sim.run(far, true);
    assert!(a.events.contains(&"mind_join"));
    assert!(a.psychic.is_empty());
    assert!(orders.is_empty());
}
