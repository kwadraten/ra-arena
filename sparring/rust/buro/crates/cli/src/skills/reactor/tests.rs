use super::*;
use crate::{
    execute, geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
};
use serde_json::{Value, json};

const RULES: &str = "[InfantryTypes]\n1=INIT\n2=E2\n3=YENGINEER\n\
    [INIT]\nCost=200\nStrength=100\nSpeed=4\nOccupier=yes\n\
    [E2]\nCost=100\nStrength=125\nSpeed=4\nOccupier=yes\n\
    [YENGINEER]\nCost=100\nStrength=100\nSpeed=4\nEngineer=yes\n\
    [BuildingTypes]\n1=YAPOWR\n2=PLANT\n\
    [PLANT]\nPower=150\nStrength=700\n\
    [YAPOWR]\nPower=150\nStrength=700\nPassengers=5\nInfantryAbsorb=yes\nExtraPower=100\n";

fn view(frame: u32) -> Value {
    json!({"frame":frame,"tick":frame/16,"rally":[5,5],"maxOrdersPerStep":2,
        "economy":{"powerOutput":150,"powerDrain":160},
        "units":[{"id":"u","type":"INIT","category":"infantry","x":5,"y":5,
            "health":100,"mission":"Guard","moving":false,"capabilities":["enter","guard"]}],
        "buildings":[{"id":"b","type":"YAPOWR","category":"building","x":6,"y":5,"health":100}],
        "terrain":[],"enemies":[],"neutralBuildings":[],"production":[],"actions":[]})
}

#[derive(Default)]
struct Rig {
    manager: Manager,
    ids: Registry,
}

impl Rig {
    fn step(&mut self, v: Value, case: &str) -> (Vec<String>, Activity) {
        self.using(&compile(RULES), v, case)
    }
    fn using(&mut self, b: &crate::rules::Book, v: Value, case: &str) -> (Vec<String>, Activity) {
        let w = World::read(&v).unwrap();
        let ids = self.ids.advance(&w, b);
        let map = Geography::default();
        let intel = Intel::read(&w, b, Default::default());
        let t = Turn {
            w: &w,
            ids: &ids,
            book: b,
            map: &map,
            intel: &intel,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        let mut plan = vec![];
        if let Some(&u) = w.units.first() {
            let id = ids.id(u);
            match case {
                "held" => {
                    a.occupied.insert(id);
                }
                "guard" => {
                    a.site_defense.insert(id, (Cell(5, 5), Cell(7, 5)));
                }
                "under orders" => plan.push((1, Intent::Stance(u, "guard"))),
                "passenger" => {
                    a.riders.insert(id, "ride".into());
                }
                "alarm" => a.rear_alarm = Some(w.home),
                _ => {}
            }
        }
        self.manager.restore_power(&t, &mut a, &mut plan);
        match case {
            "denied" => plan.push((235, Intent::Stance(w.units[0], "guard"))),
            "elsewhere" => plan.push((235, Intent::Interact(w.units[0], "enter", w.bases[1]))),
            _ => {}
        }
        let orders = execute::resolve(&w, plan);
        self.manager
            .submitted(&t, &orders, &execute::dispatched(&t, &orders));
        (orders, a)
    }
}

#[test]
#[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
fn stock_absorption_requires_a_unit_and_supported_generator() {
    let Some(file) = std::env::var_os("BURO_RULES_INI") else {
        return;
    };
    let b = crate::rules::Book::load(
        &crate::rules::Sources {
            base: Some(file.into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(b.infantry_power("YAPOWR"), 100);
    assert_eq!(b.infantry_power("NAPOWR"), 0);
    let mut v = view(16);
    assert_eq!(
        Rig::default().using(&b, v.clone(), "stock").0,
        ["r:1:enter:u:b"]
    );
    v["buildings"][0]["type"] = json!("NAPOWR");
    assert!(Rig::default().using(&b, v, "stock").0.is_empty());
}

#[test]
fn a_capability_only_intake_waits_for_the_real_grid() {
    let mut rig = Rig::default();
    let (orders, a) = rig.step(view(16), "first");
    assert_eq!(orders, ["r:1:enter:u:b"]);
    assert!(a.events.contains(&"reactor_entry_request"));
    let mut v = view(32);
    v["units"][0]["mission"] = "Enter".into();
    v["units"][0]["moving"] = true.into();
    v["units"][0]["x"] = 6.into();
    let (orders, a) = rig.step(v, "entering");
    assert!(orders.is_empty() && a.occupied.len() == 1 && a.events.is_empty());
    let mut v = view(48);
    v["units"] = json!([]);
    v["economy"]["powerOutput"] = 250.into();
    let (orders, a) = rig.step(v, "back");
    assert!(orders.is_empty() && a.occupied.is_empty());
    assert_eq!(a.events, ["reactor_grid_restored"]);
    assert!(rig.manager.reactor.sent.is_none());
}

#[test]
fn an_interrupted_intake_releases_the_guard_without_spending_another_soldier() {
    for failure in ["denied", "elsewhere"] {
        let mut rig = Rig::default();
        let mut v = view(16);
        v["buildings"].as_array_mut().unwrap().push(
            json!({"id":"other","type":"PLANT","category":"building","x":7,"y":5,"health":100}),
        );
        rig.step(v, failure);
        assert!(rig.manager.reactor.sent.is_none());
        assert_eq!(rig.step(view(32), "retry").0, ["r:2:enter:u:b"]);
        let (orders, a) = rig.step(view(48), "interrupted");
        assert!(orders.is_empty() && a.occupied.is_empty());
        let mut v = view(448);
        v["units"][0]["mission"] = "Enter".into();
        let (orders, a) = rig.step(v, "stuck");
        assert!(orders.is_empty() && a.occupied.is_empty());
        let mut v = view(464);
        v["units"] = json!([]);
        assert!(rig.step(v, "gone").1.events.is_empty());
        let mut v = view(480);
        v["economy"]["powerDrain"] = 140.into();
        assert!(rig.step(v, "load removed").1.events.is_empty());
        assert_eq!(rig.step(view(496), "fresh").0, ["r:31:enter:u:b"]);
    }
}

#[test]
fn an_absorber_requires_a_live_spare_and_one_valid_target() {
    for case in [
        "no capability",
        "not ours",
        "ordinary plant",
        "unfinished",
        "full",
        "senior",
        "moving",
        "fighting",
        "held",
        "passenger",
        "guard",
        "alarm",
        "under orders",
        "zero",
        "missing",
        "balanced",
        "too little",
        "engineer",
        "other troop",
        "offered",
        "named first",
        "wrong target",
        "far",
    ] {
        let mut v = view(16);
        match case {
            "no capability" => v["units"][0]["capabilities"] = json!([]),
            "not ours" => {
                v["neutralBuildings"] = v["buildings"].take();
                v["buildings"] = json!([]);
            }
            "ordinary plant" => v["buildings"][0]["type"] = "PLANT".into(),
            "unfinished" => v["buildings"][0]["underConstruction"] = true.into(),
            "full" => v["buildings"][0]["occupants"] = 5.into(),
            "senior" => v["units"][0]["veterancy"] = 1.into(),
            "moving" => v["units"][0]["moving"] = true.into(),
            "fighting" => v["units"][0]["targetInRange"] = true.into(),
            "zero" => v["economy"]["powerOutput"] = 0.into(),
            "missing" => v["economy"] = json!({}),
            "balanced" => v["economy"]["powerDrain"] = 150.into(),
            "too little" => v["economy"]["powerDrain"] = 251.into(),
            "engineer" => v["units"][0]["type"] = "YENGINEER".into(),
            "other troop" => v["units"][0]["type"] = "E2".into(),
            "far" => v["units"][0]["x"] = 30.into(),
            "offered" | "named first" | "wrong target" => {
                let mut other = v["units"][0].clone();
                other["id"] = "second".into();
                other["x"] = 3.into();
                other["type"] = "E2".into();
                other["capabilities"] = json!([]);
                if case != "named first" {
                    v["units"] = json!([]);
                }
                v["units"].as_array_mut().unwrap().push(other);
                let target = if case == "wrong target" { "no" } else { "b" };
                v["actions"] =
                    json!([{"id":"inside","kind":"enter","unit":"second","target":target}]);
            }
            _ => {}
        }
        let (orders, a) = Rig::default().step(v, case);
        match case {
            "offered" | "named first" => assert_eq!(orders, ["inside"]),
            "under orders" => assert_eq!(orders, ["r:1:guard:u"]),
            _ => assert!(
                orders.is_empty() && a.events.is_empty(),
                "{case} {orders:?}"
            ),
        }
    }
    for disabled in [
        "InfantryAbsorb=no",
        "Passengers=0",
        "ExtraPower=0",
        "ExtraPower=-1",
    ] {
        let book = compile(&format!("{RULES}\n[YAPOWR]\n{disabled}\n"));
        assert_eq!(book.infantry_power("YAPOWR"), 0, "{disabled}");
    }
}
