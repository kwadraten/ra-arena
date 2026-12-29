use super::*;
use crate::{
    geography::Geography, memory::Memory, rules::tests::compile, strategic::Intel,
    tracking::Registry,
};
use serde_json::json;

const BASE: State = State {
    frame: 8_000,
    cash: 600,
    yards: 1,
    factories: 1,
    depots: 0,
    docks: 2,
    workers: 3,
    near: false,
};

#[test]
fn the_depot_comes_after_the_income_and_before_the_first_column() {
    assert_eq!(need(BASE), Some(Need::Depot));
    for s in [
        State {
            frame: FROM - 1,
            ..BASE
        },
        State { docks: 1, ..BASE },
        State { workers: 2, ..BASE },
        State {
            factories: 0,
            ..BASE
        },
        State { depots: 1, ..BASE },
        State { near: true, ..BASE },
    ] {
        assert_eq!(need(s), None, "{s:?}");
    }
    let rich = State {
        near: true,
        cash: BOTH,
        ..BASE
    };
    assert_eq!(need(rich), Some(Need::Depot), "money for both");
}

#[test]
fn a_lost_yard_is_replaced_whatever_happens() {
    let lost = State {
        yards: 0,
        depots: 1,
        near: true,
        ..BASE
    };
    assert_eq!(need(lost), Some(Need::Vehicle));
    assert_eq!(need(State { yards: 1, ..lost }), None, "it is on its way");
    assert_eq!(need(State { depots: 0, ..lost }), None, "nobody sells it");
    assert_eq!(
        need(State {
            factories: 0,
            ..lost
        }),
        None
    );
    assert_eq!(need(State { workers: 0, ..lost }), None, "income first");
    assert_eq!(
        need(State {
            cash: START - 1,
            ..lost
        }),
        None
    );
}

/// What is ordered while these buildings stand.
fn order(buildings: &[&str], options: &[&str]) -> Option<(u8, String)> {
    let book = compile(
        "[General]\nBaseUnit=AMCV,SMCV\n[VehicleTypes]\n1=AMCV\n2=CMIN\n[AMCV]\nDeploysInto=GACNST\nCost=3000\nStrength=1000\n[CMIN]\nCost=1400\nHarvester=yes\nStrength=1000\n[BuildingTypes]\n1=GACNST\n2=GAREFN\n3=GAWEAP\n4=GADEPT\n[GACNST]\nConstructionYard=yes\n[GAREFN]\nRefinery=yes\nDockUnload=yes\nNumberOfDocks=1\nCost=2000\n[GAWEAP]\nFactory=UnitType\nCost=2000\n[GADEPT]\nUnitRepair=yes\nCost=800",
    );
    let stand = (buildings.iter().enumerate())
        .map(|(i, c)| json!({"id":format!("b{i}"),"type":c,"category":"building","x":20+4*i,"y":20,"health":100}))
        .collect::<Vec<_>>();
    let miners = (0..3)
        .map(|i| json!({"id":format!("m{i}"),"type":"CMIN","category":"vehicle","x":22+i,"y":26,"health":100}))
        .collect::<Vec<_>>();
    let v = json!({"tick":600,"frame":9600,"rally":[20,20],"units":miners,"terrain":[],"neutralBuildings":[],
        "buildings":stand,"enemies":[],"maxOrdersPerStep":64,"production":[],
        "actions":[{"id":"pad","kind":"produce","type":"GADEPT","category":"building"},
                   {"id":"car","kind":"produce","type":"AMCV","category":"vehicle"}],
        "economy":{"credits":900,"powerOutput":100,"powerDrain":50}});
    let w = World::read(&v).unwrap();
    let policy = crate::options::Options::parse(options.iter().map(|&x| x.into()))
        .unwrap()
        .policy;
    let mut map = Geography::default();
    map.update(&w);
    let mut intel = Intel::read(&w, &book, policy);
    Memory::default().observe(&w, &map, &book, &mut intel, policy);
    let ids = Registry::default().advance(&w, &book);
    let t = Turn {
        w: &w,
        ids: &ids,
        intel: &intel,
        map: &map,
        book: &book,
        policy,
    };
    assert!(!urgent(&t, "CMIN"));
    let found = request(&t, &Production::default());
    if let Some((_, code)) = &found {
        assert!(urgent(&t, code));
    }
    found
}

#[test]
fn orders_follow_what_stands() {
    let full = ["GACNST", "GAREFN", "GAREFN", "GAWEAP"];
    assert_eq!(order(&full, &[]), Some((240, "GADEPT".into())));
    assert_eq!(order(&full, &["--ablate", "spare-yard"]), None);
    let lost = ["GADEPT", "GAREFN", "GAREFN", "GAWEAP"];
    assert_eq!(order(&lost, &[]), Some((251, "AMCV".into())));
    assert_eq!(
        order(&["GADEPT", "GAREFN", "GAREFN", "GAWEAP", "GACNST"], &[]),
        None
    );
}
