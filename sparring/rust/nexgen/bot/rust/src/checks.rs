use crate::{brain::controlled, bridge::Order, config::*, wire::ra2yr::*};
#[test]
fn no_human_or_observer() {
    let ai = House {
        array_index: 1,
        self_: 42,
        faction: "Russians".into(),
        ..Default::default()
    };
    assert!(controlled(&ai));
    for h in [
        House {
            array_index: 0,
            ..ai.clone()
        },
        House {
            is_human_player: true,
            ..ai.clone()
        },
        House {
            current_player: true,
            ..ai.clone()
        },
        House {
            faction: "Special".into(),
            ..ai.clone()
        },
        House {
            defeated: true,
            ..ai.clone()
        },
        House {
            is_game_over: true,
            ..ai.clone()
        },
        House {
            faction: "Neutral".into(),
            ..ai
        },
    ] {
        assert!(!controlled(&h))
    }
}
#[test]
fn pointer_and_id_pairs_survive_orders() {
    let obj = Object {
        unique_id: 8,
        pointer_self: 0xf0100100,
        ..Default::default()
    };
    let target = Object {
        unique_id: 185,
        pointer_self: 0x11001,
        ..Default::default()
    };
    let order = Order::unit(3, &obj, 0x78).aim(&target);
    assert_eq!((order.actor, order.heap), (obj.pointer_self, obj.unique_id));
    assert_eq!(
        (order.target, order.flag),
        (target.pointer_self, target.unique_id)
    );
}
#[test]
fn formula_caps() {
    let mut f = Facts::default();
    f.own.insert("MTNK", 3);
    f.own.insert("MGTK", 1);
    assert_eq!(
        f.eval("1.5 * (OwnCount(\"MTNK\") + OwnCount(\"ROBO\") + OwnCount(\"MGTK\"))"),
        Some(6.)
    );
    assert_eq!(f.eval("not_supported(1)"), None);
}
#[test]
fn workbook_and_building_identity() {
    let Some(g) = std::env::var_os("NX_TEST_GAME") else {
        return;
    };
    let cfg = Config::read(std::path::Path::new(&g)).unwrap();
    for n in [
        "Germans",
        "Americans",
        "British",
        "Alliance",
        "French",
        "Arabs",
        "Africans",
        "Confederation",
        "Russians",
        "YuriCountry",
    ] {
        assert!(rows(&cfg.mode, n)
            .iter()
            .any(|r| cell(r, 0) == "Opening" && cell(r, 3).contains("OrderRich")));
        assert!(rows(&cfg.dev, n).len() > 3);
        assert!(rows(&cfg.unit, n).len() > 5);
    }
    assert_eq!(side("Germans"), "GDI");
    assert_eq!(side("Arabs"), "Nod");
}
