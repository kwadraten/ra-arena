use super::*;
use crate::{combat::Turn, memory::Memory, provenance::Census, strategic::Intel};
mod descent;

struct Run {
    map: geography::Geography,
    book: rules::Book,
    registry: tracking::Registry,
    memory: Memory,
    census: Census,
}
impl Default for Run {
    fn default() -> Self {
        Self {
            map: Default::default(),
            book: rules::tests::compile(
                "[BuildingTypes]\n3=GAREFN\n4=NAHAND\n[InfantryTypes]\n3=SCOUT\n[I]\nSpeed=8\n[SCOUT]\nAgent=yes\nInfiltrate=yes\nSpeed=8\n[GAREFN]\nCost=2000\nSpyable=yes\n[NAHAND]\nFactory=InfantryType\nCost=500\n",
            ),
            registry: Default::default(),
            memory: Default::default(),
            census: Default::default(),
        }
    }
}
fn item(id: &str, code: &str, x: i32, category: &str) -> Value {
    let mut o = obj(id, code, x);
    o["category"] = json!(category);
    o["health"] = json!(100);
    o
}
fn sample(t: u32, x: Option<i32>) -> Value {
    let mut v = view();
    advance(&mut v, t);
    v["buildings"] = json!([item("ref", "GAREFN", 12, "building")]);
    v["enemies"] = json!([item("b", "NAHAND", 28, "building")]);
    if let Some(x) = x {
        v["units"] = json!([item(&format!("u{t}"), "I", x, "infantry")]);
    }
    v
}
impl Run {
    fn next(&mut self, v: Value, grouped: bool, drop: bool) -> crate::provenance::Report {
        let w = World::read(&v).unwrap();
        self.map.update(&w);
        let ids = self.registry.advance(&w, &self.book);
        let policy = Default::default();
        let mut intel = Intel::read(&w, &self.book, policy);
        self.memory
            .observe(&w, &self.map, &self.book, &mut intel, policy);
        let t = Turn {
            w: &w,
            map: &self.map,
            book: &self.book,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let report = self
            .census
            .observe(&t, drop.then_some((Cell(28, 7), 16, 48, "I")), |_| grouped);
        // Legal ownership and current visibility are untouched by inference.
        assert!(
            w.units
                .iter()
                .all(|o| !w.enemy(o.id) && t.intel.by_id(o.id).is_none())
        );
        report
    }
}
#[test]
fn approaching_from_an_enemy_exit_prompts_a_watch_and_cannot_authorize_force_fire() {
    let mut r = Run::default();
    r.next(sample(0, None), false, false);
    for (tick, x) in [(1, 28), (2, 26), (3, 24)] {
        let s = r.next(sample(tick, Some(x)), false, false);
        assert_eq!(s.from_exit, 1);
        assert_eq!(s.alert.map(|w| w.site), (tick == 3).then_some(Cell(12, 7)));
    }
    assert!(r.next(sample(4, None), false, false).alert.is_none());
    assert!(r.next(sample(64, Some(20)), false, false).alert.is_none());
}
#[test]
fn normal_arrivals_and_grouped_infantry_do_not_alarm() {
    for case in [
        "initial",
        "exit",
        "sell",
        "landing",
        "boarding",
        "formation",
        "local",
        "new_cohort",
    ] {
        let mut r = Run::default();
        for n in 0..6 {
            let mut v = sample(n, (n > 0 || case == "initial").then_some(30 - 2 * n as i32));
            if case == "exit" || n == 0 && case == "sell" {
                v["buildings"]
                    .as_array_mut()
                    .unwrap()
                    .push(item("ours", "NAHAND", 26, "building"));
            }
            if case == "boarding" && n == 0 {
                v["units"] = json!([item("ride", "FV", 26, "vehicle")]);
            }
            if case == "local" && n == 0 {
                v["units"] = json!([item("tank", "APOC", 28, "vehicle")]);
            }
            if case == "new_cohort" && n == 1 {
                v["units"]
                    .as_array_mut()
                    .unwrap()
                    .push(item("plane", "PDPLANE", 28, "aircraft"));
            }
            if case == "formation" {
                v["enemies"] = json!([]);
            }
            let s = r.next(
                v,
                case == "formation",
                matches!(case, "landing" | "new_cohort") && n >= 2,
            );
            assert!(s.alert.is_none(), "{case} tick {n}");
        }
    }
}
#[test]
fn a_visible_infiltrator_leaving_sight_weights_the_guard_only_for_a_short_window() {
    for forward in [true, false] {
        let mut r = Run::default();
        for (n, x) in [(0, 27), (1, 25), (2, 23)] {
            let mut v = sample(n, None);
            let x = if forward { x } else { 50 - x };
            v["enemies"].as_array_mut().unwrap().push(item(
                &format!("e{n}"),
                "SCOUT",
                x,
                "infantry",
            ));
            r.next(v, false, false);
        }
        let s = r.next(sample(3, None), false, false);
        assert_eq!(s.alert.map(|v| v.site), forward.then_some(Cell(12, 7)));
        assert!(r.next(sample(21, None), false, false).alert.is_none());
    }
}
