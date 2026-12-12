use super::{abi::*, model::BotView, seat::Seat};
use vera20k_wasm_ext::{self as upstream, Area, Order, Query, SimHost, Status};

fn view() -> BotView {
    serde_json::from_str(include_str!("../../../../tests/protocol/moon-opening.json")).unwrap()
}

#[test]
fn generated_ids_match_compiled_abi() {
    let table: serde_json::Value =
        serde_json::from_str(include_str!("../../../../protocol/generated/wasm-abi.json")).unwrap();
    assert_eq!(table["module"], upstream::SIM_IMPORT_MODULE);
    assert_eq!(
        table["properties"].as_object().unwrap().len(),
        upstream::PROPERTIES.len()
    );
    for (id, &name) in upstream::PROPERTIES.iter().enumerate() {
        assert_eq!(table["properties"][name], id, "{name}");
    }
    assert_eq!(
        table["imports"].as_object().unwrap().len(),
        upstream::IMPORTS.len()
    );
    for &(name, signature) in upstream::IMPORTS {
        assert_eq!(table["imports"][name], signature, "{name}");
    }
    assert_eq!(MAX_SCAN, upstream::MAX_SCAN);
    assert_eq!(MAX_UNITS, Order::MAX_UNITS as u64);
}

fn query() -> Query {
    Query {
        scope: SCOPE_OBJECTS,
        area: Area::Map,
        type_ref: 0,
        owner: 0,
        viewpoint: REF_HOUSE,
        after: 0,
        clauses: vec![],
        max_scan: MAX_SCAN,
    }
}

#[test]
fn visibility_and_ownership_invalidate_handles() {
    let mut seat = Seat::default();
    let mut visible = view();
    let mut contact = visible.units[0].clone();
    contact.id = "contact".into();
    visible.enemies.push(contact);
    seat.observe(visible.clone());
    let mut q = query();
    q.max_scan = 1;
    let (page, status) = seat.find(&q, 32).unwrap();
    assert_eq!(status, Status::Ok);
    assert_eq!((page.scanned, page.skipped, page.resume), (1, 0, Some(2)));
    q.after = page.resume.unwrap();
    assert_eq!(seat.find(&q, 32).unwrap().0.found, [(2, 2)]);
    q.viewpoint += 1;
    assert_eq!(seat.find(&q, 32).unwrap().1, Status::Refused);
    seat.observe(view());
    assert_eq!(seat.get(2, PROP_CELL).unwrap(), (0, Status::Gone));
    assert_eq!(seat.get(1, PROP_OWNER).unwrap(), (REF_HOUSE, Status::Ok));
    seat.observe(visible.clone());
    assert_eq!(seat.find(&query(), 32).unwrap().0.found, [(1, 1), (3, 3)]);
    visible.enemies[0].owner = Some("another".into());
    seat.observe(visible);
    assert_eq!(seat.get(3, PROP_TYPE).unwrap(), (0, Status::Gone));
}

#[test]
fn atomic_rejection_and_expanded_count() {
    let mut seat = Seat::default();
    let mut v = view();
    v.max_orders_per_step = 1;
    let mut order = Order {
        kind: CMD_DEPLOY_MCV,
        target: 0,
        value: 0,
        units: vec![1],
    };
    seat.observe(v.clone());
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
    assert_eq!(seat.pending, ["a0_0"]);
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    assert!(seat.pending.is_empty() && seat.refused);
    seat.observe(v);
    order.units.push(2);
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    assert!(seat.pending.is_empty() && seat.refused);
}

#[test]
fn reject_start_imports_and_oversize_before_compilation() {
    for (section, reason) in [
        (&b"\x08\x01\x00"[..], "start section"),
        (&b"\x02\x07\x01\x01x\x01y\x00\x00"[..], "unsupported import"),
        (&b"\x05\x04\x01\x00\x81\x04"[..], "invalid bot memory"),
    ] {
        let data = [b"\0asm\x01\0\0\0".as_slice(), section].concat();
        assert!(
            super::load(&data)
                .err()
                .unwrap()
                .to_string()
                .contains(reason)
        );
    }
    assert!(super::load(&vec![0; FILE_BYTES as usize + 1]).is_err());
}
