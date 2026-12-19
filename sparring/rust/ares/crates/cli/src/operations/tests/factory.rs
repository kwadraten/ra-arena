use super::*;

#[test]
fn product_aliases_expire_and_never_disable_a_shipyard_or_order_a_hidden_unit() {
    let mut reg = Registry::default();
    let art = "[PLANT]\nFoundation=5x3";
    let mut state = scenario(3, 0);
    state["buildings"].as_array_mut().unwrap().push(
        json!({"id":"plant","category":"building","x":18,"y":18,"health":100,"type":"PLANT"}),
    );
    state["units"][0]["x"] = 20.into();
    state["units"][0]["y"] = 19.into();
    state["units"][1]["x"] = 23.into();
    state["units"][1]["y"] = 19.into();
    state["actions"] =
        json!([{"id":"request","kind":"produce","category":"vehicle","type":"HTNK"}]);
    for (index, (key, bay, shape, sea, hold)) in [
        ("normal", true, art, false, true),
        ("off", true, art, false, false),
        ("unknown", true, "", false, false),
        ("naval", true, art, true, false),
        ("not-a-bay", false, art, false, false),
        ("again", true, art, false, true),
    ]
    .into_iter()
    .enumerate()
    {
        state["frame"] = json!(4800 + 16 * index);
        state["units"][0]["id"] = json!(format!("v{index}"));
        let w = World::read(&state).unwrap();
        let book = workshop(bay, shape, sea);
        let ids = reg.advance(&w, &book);
        let map = board(false);
        let policy = if key == "off" {
            Options::parse(["--ablate", "factory-exit"].map(Into::into))
                .unwrap()
                .policy
        } else {
            Default::default()
        };
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let mut a = Activity::default();
        let mut plan = vec![(150, crate::execute::Intent::Offered(&state["actions"][0]))];
        for &u in &w.units {
            plan.push((170, crate::execute::Intent::Route(u, SITE, false)));
        }
        crate::construction::protect_products(&t, &mut a);
        crate::construction::preserve_unload(&t, &mut plan);
        assert_eq!(a.occupied.contains(&ids.id(w.units[0])), hold, "{key}");
        assert!(!a.occupied.contains(&ids.id(w.units[1])));
        let orders = resolve(&w, plan);
        assert_eq!(orders.len(), 4 - usize::from(hold), "{key} {orders:?}");
        assert!(orders.iter().any(|o| o == "request"));
    }
}
use crate::rules::tests::compile_art;

fn workshop(weapons: bool, art: &str, naval: bool) -> crate::rules::Book {
    compile_art(
        &format!(
            r#"
[VehicleTypes]
12=HTNK
[HTNK]
Cost=900
Strength=400
Speed=6
Armor=heavy
Primary=Gun
[BuildingTypes]
3=PLANT
4=NACNST
5=GACNST
[PLANT]
Factory=UnitType
WeaponsFactory={}
Naval={}
Strength=1000
Cost=2000
[NACNST]
Strength=1000
Cost=3000
[GACNST]
Armor=wood
Strength=1000
Cost=3000
[WH]
Verses=1,1,1,1,1,1,1,1,1,1,1
"#,
            if weapons { "yes" } else { "no" },
            if naval { "yes" } else { "no" }
        ),
        art,
    )
}

#[test]
fn fallback_factory_prior_protects_tanks_until_they_leave_its_foundation() {
    for (key, x, y, dead, protected) in [
        ("origin", 18, 18, false, true),
        ("centre", 20, 19, false, true),
        ("last_cell", 22, 20, false, true),
        ("east_outside", 23, 20, false, false),
        ("south_outside", 20, 21, false, false),
        ("destroyed_factory", 20, 19, true, false),
    ] {
        let mut state = scenario(1, 0);
        state["units"][0]["x"] = json!(x);
        state["units"][0]["y"] = json!(y);
        state["buildings"].as_array_mut().unwrap().push(json!({
            "id":"shop","type":"NAWEAP","category":"building",
            "x":18,"y":18,"health":if dead {0} else {100}
        }));
        let w = World::read(&state).unwrap();
        let book = crate::rules::Book::default();
        let ids = Registry::default().advance(&w, &book);
        let u = w.units[0];
        assert_eq!(ids.unloading.contains(u.id), protected, "{key}");
        let policy = Default::default();
        let intel = Intel::read(&w, &book, policy);
        let map = board(false);
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &map,
            book: &book,
            intel: &intel,
            policy,
        };
        let mut a = Activity::default();
        crate::construction::protect_products(&t, &mut a);
        assert_eq!(a.occupied.contains(&ids.id(u)), protected, "{key}");
        let mut plan = vec![(150, crate::execute::Intent::Route(u, SITE, false))];
        crate::construction::preserve_unload(&t, &mut plan);
        let orders = resolve(&w, plan);
        assert_eq!(orders.is_empty(), protected, "{key} {orders:?}");
    }
}

#[test]
fn overlapping_products_inside_a_land_factory_are_not_two_field_tanks() {
    let art = "[PLANT]\nFoundation=5x3";
    let book = workshop(true, art, false);
    let mut reg = Registry::default();
    let mut commander = Commander::default();
    let mut map = board(false);
    let mut state = scenario(6, 0);
    state["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"shop","category":"building","x":18,"y":18,"health":100,"type":"PLANT"}));
    for i in 0..2 {
        state["units"][i]["x"] = 20.into();
        state["units"][i]["y"] = 19.into();
    }
    for (id, x, open) in [(0, 20, 4), (1, 22, 4), (2, 23, 5), (3, 24, 6)] {
        state["frame"] = json!(4800 + id * 16);
        state["tick"] = json!(300 + id);
        state["units"][0]["x"] = x.into();
        if id == 3 {
            state["buildings"].as_array_mut().unwrap().pop();
        }
        let w = World::read(&state).unwrap();
        let ids = reg.advance(&w, &book);
        map.update(&w);
        let policy = Default::default();
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &map,
            book: &book,
            intel: &intel,
            policy,
        };
        let row = commander.plan(&t, &Investment::default(), &Default::default());
        assert_eq!(row.available, open, "step {id} {:?}", row.diagnostic());
    }
}
