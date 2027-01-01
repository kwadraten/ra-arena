use super::*;
use crate::{
    execute::resolve, geography::Geography, rules::tests::compile, strategic::Intel,
    tracking::Registry, world::World,
};
use serde_json::{Value, json};

#[derive(Default)]
struct Field {
    ids: Registry,
    crew: Crew,
}

impl Field {
    fn step(&mut self, v: &Value) -> (Vec<String>, Activity) {
        let b = compile(
            "[VehicleTypes]\n4=BFRT\n[BFRT]\nStrength=600\nCost=2000\nSpeed=4\nPrimary=Gun\nOmniCrusher=yes\nOpenTopped=yes\nPassengers=5\nSizeLimit=2\n[InfantryTypes]\n3=GGI\n[GGI]\nSize=1\nStrength=120\nSpeed=4\nPrimary=Rifle\n[Rifle]\nDamage=50\nRange=7\nROF=20\nProjectile=P",
        );
        let w = World::read(v).unwrap();
        let ids = self.ids.advance(&w, &b);
        let intel = Intel::read(&w, &b, Default::default());
        let map = Geography::default();
        let turn = Turn {
            ids: &ids,
            w: &w,
            intel: &intel,
            map: &map,
            book: &b,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        let mut out = vec![];
        self.crew.observe(&turn, &mut a);
        self.crew.plan(&turn, &mut a, &mut out);
        let orders = resolve(&w, out);
        self.crew.submitted(&turn, &orders);
        (orders, a)
    }
}

fn view(i: u32) -> Value {
    let mut v = json!({"frame":i*16,"tick":i,"maxOrdersPerStep":8,"rally":[20,20],"actions":[],"allies":[],"buildings":[],"production":[],"enemies":[],"neutralBuildings":[],"terrain":[],"exploredTerrain":[],
        "units":[{"id":"car","type":"BFRT","category":"vehicle","health":100,"x":20,"y":20,"occupants":0,"capacity":5,"passengers":[],"capabilities":["stop"]}]});
    for (j, (x, y)) in [(21, 20), (19, 21), (20, 21), (20, 19), (19, 20)]
        .into_iter()
        .enumerate()
    {
        v["units"].as_array_mut().unwrap().push(json!({"id":format!("g{j}"),"type":"GGI","category":"infantry","x":x,"y":y,"health":100,"capabilities":["board"]}));
    }
    v
}

#[test]
fn parallel_pickup_only_counts_submitted_riders_in_the_manifest() {
    for limit in [1, 5] {
        let mut f = Field::default();
        let mut start = view(0);
        start["maxOrdersPerStep"] = json!(limit);
        let (orders, _) = f.step(&start);
        assert_eq!(orders.len(), limit);
        assert!(orders.iter().all(|o| o.starts_with("r:0:board:g")));
        let mut after = view(1);
        after["units"].as_array_mut().unwrap().truncate(1);
        after["units"][0]["passengers"] = json!(["g1", "g4", "g0", "g2", "g3"]);
        after["units"][0]["occupants"] = json!(5);
        let (o, a) = f.step(&after);
        assert!(o.is_empty() && a.occupied.is_empty());
        assert_eq!(
            a.events.iter().filter(|&&e| e == "crew_boarded").count(),
            limit
        );
        assert_eq!(a.mounted.len(), 1);
        assert_eq!(a.riders.len(), 1);
    }
}

#[test]
fn an_ambiguous_count_is_not_five_confirmations() {
    for listed in [true, false] {
        let mut f = Field::default();
        assert_eq!(f.step(&view(0)).0.len(), 5);
        let mut after = view(1);
        after["units"].as_array_mut().unwrap().truncate(1);
        after["units"][0]["occupants"] = json!(1);
        if listed {
            after["units"][0]["passengers"] = json!(["g1"]);
        } else {
            after["units"][0]
                .as_object_mut()
                .unwrap()
                .remove("passengers");
        }
        let (_, a) = f.step(&after);
        assert_eq!(
            a.events.iter().filter(|&&e| e == "crew_boarded").count(),
            usize::from(listed)
        );
        assert_eq!(a.riders.len(), usize::from(listed));
    }
}

#[test]
fn boarding_obeys_size_and_releases_the_queue_on_contact() {
    let mut f = Field::default();
    let mut start = view(0);
    start["units"][0]["occupants"] = json!(2);
    start["units"][0]["passengers"] = json!(["vest", "dog"]);
    start["units"][0]["passengerSizeUsed"] = json!(3);
    assert_eq!(f.step(&start).0.len(), 2);
    let mut next = view(1);
    next["units"] = start["units"].clone();
    next["enemies"] = json!([{"id":"tank","category":"vehicle","type":"APOC","health":100,"x":23,"y":20,"owner":"p2"}]);
    let (orders, a) = f.step(&next);
    assert!(orders.is_empty() && a.occupied.is_empty());
    assert_eq!(
        a.events.iter().filter(|&&e| e == "crew_released").count(),
        2
    );
    let mut held = BTreeSet::new();
    f.crew.commitments(&mut held);
    assert!(held.is_empty());
}

#[test]
fn purchases_reuse_only_an_identified_single_gunner_with_a_current_seat() {
    let mut m = crate::skills::Manager::default();
    let b = compile("[FV]\nSpeed=10\nStrength=200");
    let map = Geography::default();
    let mut reg = Registry::default();
    for (i, (n, expected)) in [(1, true), (0, false), (1, true)].into_iter().enumerate() {
        let mut v = view(i as u32);
        v["units"] = json!([{"id":"car","type":"FV","category":"vehicle","x":15,"y":15,"health":100,"occupants":n}]);
        let w = World::read(&v).unwrap();
        let ids = reg.advance(&w, &b);
        let intel = Intel::read(&w, &b, Default::default());
        let t = Turn {
            w: &w,
            map: &map,
            ids: &ids,
            intel: &intel,
            book: &b,
            policy: Default::default(),
        };
        let car = ids.id(w.units[0]);
        let mut a = Activity::default();
        if i == 0 {
            m.observe_crew(&t, &mut a);
            assert!(a.riders.is_empty());
        }
        m.crew.carriers.insert(
            car,
            Track {
                passengers: vec!["I".into()],
                used_size: 1,
                pending: vec![],
                failed_riders: BTreeSet::new(),
            },
        );
        m.observe_crew(&t, &mut a);
        assert_eq!(
            a.riders.get(&car).map(String::as_str),
            expected.then_some("I"),
            "step {i}"
        );
        assert!(a.occupied.is_empty());
    }
}
