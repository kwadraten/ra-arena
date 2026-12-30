//! A legal board offer competes with a local contribution to shore defence.
//! Use the ferry's ordinary receipt path, including a real overseas destination.
use super::*;

fn crossing_book() -> Book {
    compile(&format!(
        "{GUARD_RULES}\n[InfantryTypes]\n3=E1\n4=INIT\n5=ENGINEER\n\
         [E1]\nStrength=100\nSpeed=4\nPrimary=Gun\n[E2]\nSpeed=4\n\
         [INIT]\nStrength=100\nSpeed=4\nPrimary=Gun\n[ENGINEER]\nStrength=75\nSpeed=4\nEngineer=yes\n\
         [BuildingTypes]\n3=GAPILL\n4=CAOILD\n[GAPILL]\nIsBaseDefense=yes\nCost=500\nStrength=400\nPrimary=Gun\n\
         [CAOILD]\nStrength=500\nCapturable=yes\nProduceCashAmount=20\nProduceCashDelay=30"
    ))
}

fn passage(i: i32, code: &str, ships: bool) -> Value {
    let mut v = boarding_view(i, true, 0, true);
    v["economy"] = json!({"credits":1000,"powerOutput":200,"powerDrain":80});
    v["units"][1]["type"] = json!(code);
    if ships {
        for x in [18, 19] {
            v["enemies"].as_array_mut().unwrap().push(json!({
                "id":format!("boat-{i}-{x}"),"type":"SAPC","category":"vehicle","owner":"foe",
                "x":x,"y":5,"health":100
            }));
        }
    }
    v
}

#[derive(Default)]
struct Crossing {
    ids: Registry,
    beach: beach::Beach,
    ferry: ferry::Ferry,
}

impl Crossing {
    fn step(&mut self, book: &Book, v: &Value, expect: Option<&str>) {
        observe(book, &mut self.ids, v, |t| {
            let mut a = Activity::default();
            let mut out = vec![];
            let screen = self.beach.screen(t, &a, &out);
            assert!(a.occupied.is_empty() && out.is_empty());
            self.ferry
                .plan(t, &mut a, &mut out, true, &Default::default(), &screen);
            let orders = resolve(t.w, out);
            let boarded = orders
                .iter()
                .find(|o| matches!(o.as_str(), "join" | "oil" | "extra"));
            assert_eq!(
                boarded.map(String::as_str),
                expect,
                "f{} {orders:?} {:?}",
                t.w.frame,
                a.events
            );
            assert!(!a.events.contains(&"ferry_rider_released"));
            self.ferry.submitted(t, &orders);
        });
    }
}

#[test]
fn a_pair_keeps_existing_local_guns_through_brief_fog_only() {
    let b = crossing_book();
    for code in ["E1", "E2", "INIT"] {
        let mut f = Crossing::default();
        for i in 0..=7 {
            let v = passage(i, code, i <= 1);
            f.step(&b, &v, (i == 7).then_some("join"));
        }
    }
    // Changing the aliases of the same visible pair cannot extend the watch.
    let mut f = Crossing::default();
    for i in [0, 1, 19, 20] {
        f.step(&b, &passage(i, "E2", true), (i == 20).then_some("join"));
    }
}

#[test]
fn empty_ships_replacement_in_fog_and_completed_posts_release_the_ferry() {
    let b = crossing_book();
    for case in [
        "empty",
        "replacement",
        "gun",
        "two guns",
        "posts in fog",
        "specialists",
        "moving",
        "extra",
        "oil",
    ] {
        let mut f = Crossing::default();
        f.step(&b, &passage(0, "E2", true), None);
        let mut v = passage(1, "E2", !matches!(case, "replacement" | "posts in fog"));
        let mut expected = Some("join");
        match case {
            "empty" => {
                v["enemies"][1]["occupants"] = json!(0);
                v["enemies"][2]["occupants"] = json!(0);
            }
            "replacement" => v["units"][1]["type"] = json!("INIT"),
            "moving" => v["units"][1]["moving"] = json!(true),
            "specialists" => {
                for i in 0..=1 {
                    v["units"].as_array_mut().unwrap().push(seal(i));
                }
            }
            "gun" | "two guns" | "posts in fog" => {
                for x in 7..=if case == "gun" { 7 } else { 8 } {
                    v["buildings"].as_array_mut().unwrap().push(json!({
                        "id":format!("gun-{x}"),"type":"GAPILL","category":"building",
                        "x":x,"y":7,"health":100
                    }));
                }
                if case == "gun" {
                    expected = None;
                }
            }
            "extra" => {
                for x in [8, 10] {
                    v["units"].as_array_mut().unwrap().push(json!({
                        "id":format!("u{x}"),"type":"E2","category":"infantry","x":x,"y":5,"health":100
                    }));
                }
                v["actions"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":"extra","kind":"board","unit":"u10","target":"hull"}));
                expected = Some("extra");
            }
            "oil" => {
                v["neutralBuildings"] = json!([{"id":"well","type":"CAOILD","category":"building","x":61,"y":7,"health":100}]);
                v["units"].as_array_mut().unwrap().push(json!({
                    "id":"e","type":"ENGINEER","category":"infantry","x":8,"y":5,"health":100
                }));
                v["actions"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":"oil","kind":"board","unit":"e","target":"hull"}));
                expected = Some("oil");
            }
            _ => unreachable!(),
        }
        f.step(&b, &v, expected);
    }
}

#[test]
fn existing_boarding_receipt_does_not_change_owners_on_warning() {
    let b = crossing_book();
    let mut f = Crossing::default();
    for i in 0..=5 {
        let v = passage(i, "E2", i >= 2);
        // At 64 frames the original boarding can retry.
        f.step(&b, &v, matches!(i, 1 | 5).then_some("join"));
    }
}
