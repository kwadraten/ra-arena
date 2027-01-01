//! Synthetic fixtures. No map book, game, referee or live aliases needed.
use super::*;
use super::{
    output::Io,
    static_map::PublicMap,
    view::{at, Track},
};
use crate::wire::{commands::PlaceQuery, ra2yr::ObjectTypeClass};
const TY: u32 = 65536;
fn fixture() -> Catalog {
    let mut c = Catalog::default();
    for (k, ty) in [("NAPOWR", 7), ("HTNK", 40), ("E2", 16), ("SMCV", 40)] {
        let ptr = TY + c.types.len() as u32;
        c.names.insert(ptr, k.to_owned());
        let kind = match ty {
            7 => 6,
            40 => 1,
            _ => 15,
        };
        c.types.push(ObjectTypeClass {
            pointer_self: ptr,
            reg_id: k.into(),
            strength: 100,
            cost: 500,
            r#type: ty,
            ..Default::default()
        });
        c.models.insert(
            k.into(),
            catalog::Model {
                kind,
                ptr,
                speed: 7,
                max_hp: 100,
                frames: 352,
                movement: 1,
                ..Default::default()
            },
        );
        if ty == 7 {
            c.shapes.insert(
                ptr,
                catalog::Shape {
                    w: 2,
                    h: 2,
                    adj: 2,
                    body: vec![(0, 0), (0, 1), (1, 0), (1, 1)],
                    provider: true,
                    naval: false,
                    refines: false,
                    exit: (0, 0, 0),
                },
            );
        }
    }
    c
}
fn seat() -> Value {
    json!({"tick":17,"frame":272,"players":[{"own":true,"name":"A","country":"Russians"},{"own":false,"name":"B","country":"British"}],
      "units":[{"id":"u2","x":6,"y":5,"type":"HTNK","health":88,"capabilities":["march","stop"]}],
      "economy":{"credits":500},"maxOrdersPerStep":4,"actions":[{"kind":"produce","type":"E2","category":"infantry","id":"a17_2"}],
      "exploredTerrain":[{"x":2,"y":9,"cells":"ggg"}]})
}
fn state<'a>(v: &'a Value, c: &Catalog, t: &mut Track) -> (GameState, view::Seen<'a>) {
    t.frame(v, &packet(v.clone()).terrain, c, 9, 10000, 10)
        .unwrap()
}
#[test]
fn visible_tile_decoder_preserves_unknowns_and_nonterrain_payloads() {
    let mut view = seat();
    view["matchInfo"] = json!({"map":{"sourceSha256":"0123"},"version":u64::MAX});
    view["terrain"] = json!([
        {"x":2,"y":3,"kind":4,"height":null,"bridgeDeck":1,"ore":null,"zones":[1,2]},
        {"x":3,"y":3,"kind":0,"height":7,"gems":true,"passable":9,
        "siteFlags":1048576,"obstructed":false,"ore":0}
    ]);
    let p: Packet = serde_json::from_str(&view.to_string()).unwrap();
    view.as_object_mut().unwrap().remove("terrain");
    assert_eq!(p.data, view);
    assert_eq!(p.terrain.len(), 2);
    let a = &p.terrain[0];
    let b = &p.terrain[1];
    assert_eq!((a.height, a.ore, a.obstructed), (None, None, None));
    assert_eq!((a.x, a.y, a.kind, a.bridge_deck), (2, 3, 4, Some(1)));
    assert_eq!(
        (b.ore, b.obstructed, b.gems),
        (Some(0), Some(false), Some(true))
    );
    assert_eq!(
        (b.height, b.passable, b.site_flags),
        (Some(7), Some(9), Some(1 << 20))
    );
    assert!(packet(view).terrain.is_empty());
}
#[test]
fn slope_evidence_only_republishes_changed_land_links() {
    let mut t = Terrain::default();
    t.install(&json!({"rows":[[10,10,1,67,0],[10,11,1,67,1]]}))
        .unwrap();
    let at = (10, 10);
    let next = (11, 10);
    let update = |t: &mut Terrain, flags: u32| {
        t.update(
            &packet(json!({"terrain":[
                {"x":10,"y":10,"kind":0,"height":0,"siteFlags":256},
                {"x":11,"y":10,"kind":0,"height":1,"siteFlags":flags}
            ]})),
            &fixture(),
            &GameState::default(),
        )
        .unwrap();
    };
    assert!(t.adjacent(at, next, false));
    let (before, _) = t.publish_map(0);
    update(&mut t, 256);
    assert!(!t.adjacent(at, next, false));
    assert!(!t.due(143) && t.due(144));
    let (flat, _) = t.publish_map(144);
    assert_ne!(before.cells[0].land_edges, 0);
    assert_eq!(flat.cells[0].land_edges, 0);
    update(&mut t, 256 | (1 << 19));
    assert!(!t.due(288));
    update(&mut t, 1);
    assert!(t.due(288) && t.adjacent(at, next, false));
    let (ramp, _) = t.publish_map(288);
    assert_eq!(ramp.cells[0].land_edges, before.cells[0].land_edges);
}

#[test]
fn visible_facts_override_static_tiles() {
    let mut t = Terrain::default();
    t.install(&json!({"rows":[[12,20,4,67,1],[13,20,4,4,0]]}))
        .unwrap();
    assert_eq!(t.cells(), 8);
    assert!(t.can_build((20, 12), false));
    assert!(t.can_build((22, 13), true));
    assert!(!t.can_build((20, 11), false));
    t.minerals.insert((20, 12), (350, true));
    t.minerals.insert((21, 12), (150, false));
    t.update(
        &packet(
            json!({"terrain":[{"x":20,"y":12,"ore":0,"kind":0,"height":1,"siteFlags":256},
        {"x":22,"y":12,"ore":0,"kind":0,"siteFlags":131328,"obstructed":true}]}),
        ),
        &fixture(),
        &GameState::default(),
    )
    .unwrap();
    assert!(!t.minerals.contains_key(&(20, 12)));
    assert_eq!(t.minerals[&(21, 12)].0, 150);
    assert!(t.can_build((20, 12), false));
    assert!(!t.can_build((22, 12), false));
    assert!(t.route((20, 12), (23, 12), 1, 0., 5., 50).is_none());
    assert!(t.route((20, 13), (23, 13), 2, 0., 4., 50).is_some());
    let (_, m) = t.publish_map(1);
    assert_eq!(m.width, 24);
    assert_eq!(t.ore().cells[0].index, 12 * 24 + 21);
}
#[test]
fn malformed_terrain_and_announcements_fail() {
    for a in [
        json!([]),
        json!([[512, 1, 3, 1, 0]]),
        json!([[2, 510, 3, 1, 0]]),
        json!([[3, 1, 1, -1, 0]]),
        json!([[2, 2, 5, 1, 0], [2, 3, 1, 1, 0]]),
        json!([[2, 1, 0, 1, 0]]),
        json!([[2, 1, 1, 1, 129]]),
    ] {
        assert!(
            Terrain::default().install(&json!({"rows":a})).is_err(),
            "{a}"
        );
    }
    let a = PublicMap {
        name: "CASE.MAP".into(),
        width: 6,
        height: 7,
        theater: "SNOW".into(),
        ..Default::default()
    };
    let mut v = json!({"name":"case.map","width":6,"height":7,"theater":"Snow"});
    assert!(a.check(&v).is_ok());
    v["width"] = json!(7);
    assert!(a.check(&v).is_err());
}
#[test]
fn static_terrain_cannot_authorize_a_placement() {
    let t = &mut Terrain::default();
    t.install(&json!({"rows":[[3,5,6,67,0],[4,5,6,67,0]]}))
        .unwrap();
    let c = fixture();
    let mut tr = Track::default();
    let mut v = seat();
    let candidate =
        json!({"kind":"place","id":"a17_1","category":"building","type":"NAPOWR","x":6,"y":3});
    let ready = json!({"category":"building","state":"ready","type":"NAPOWR","progress":100});
    v["actions"].as_array_mut().unwrap().push(candidate);
    v["placeable"] = json!([{"category":"building","type":"NAPOWR","keys":[1544]}]);
    v["production"] = json!([ready]);
    let (s, seen) = state(&v, &c, &mut tr);
    let ix = s.objects.iter().map(|o| (o.pointer_self, o)).collect();
    let mut io = Io::new(&v, &c, t, &ix, &seen, false);
    let q = PlaceQuery {
        type_class: TY,
        house_class: OWN,
        terrain_only: true,
        coordinates: (6..9).map(|x| view::loc((x, 3))).collect(),
    };
    assert_eq!(io.place(q.clone()).unwrap().coordinates.len(), 3);
    assert_eq!(
        io.place(PlaceQuery {
            terrain_only: false,
            ..q
        })
        .unwrap()
        .coordinates
        .len(),
        2
    );
    let obj = s.factories[0].object;
    assert_eq!(io.pending(OWN, (obj, obj, TY)).unwrap(), Some((true, 272)));
    assert_eq!(io.pending(OWN, (obj, 123, TY)).unwrap(), Some((false, 272)));
    let place = |x| Order::factory(1, &c.types[0], 2).pos(256 * x, 768);
    assert!(!io.submit(place(7), "no permit"));
    assert!(io.submit(place(8), "extended"));
    assert!(!io.submit(place(6), "queue busy"));
    assert_eq!(io.ids, ["r:17:place:NAPOWR:8:3"]);
    let mut io = Io::new(&v, &c, t, &ix, &seen, false);
    assert!(io.submit(place(6), "stock"));
    assert_eq!(io.ids, ["a17_1"]);
    v["production"][0]["state"] = json!("building");
    let (s, seen) = state(&v, &c, &mut tr);
    let ix = s.objects.iter().map(|o| (o.pointer_self, o)).collect();
    let mut io = Io::new(&v, &c, t, &ix, &seen, false);
    assert!(!io.submit(place(6), "not ready yet"));
}
#[test]
fn scout_production_sees_only_current_offers() {
    let c = fixture();
    let mut tr = Track::default();
    let t = Terrain::default();
    let mut v = seat();
    for granted in [true, false] {
        if !granted {
            v["actions"] = json!([]);
        }
        let (s, seen) = state(&v, &c, &mut tr);
        let ix = s.objects.iter().map(|o| (o.pointer_self, o)).collect();
        let io = Io::new(&v, &c, &t, &ix, &seen, false);
        assert_eq!(io.can_produce("E2"), granted);
        assert!(!io.can_produce("HTNK"));
        assert!(!io.can_produce("unknown"));
        assert!(io.ids.is_empty());
    }
}

#[test]
fn alias_rebinding_loss_and_no_hidden_targets() {
    let mut v = seat();
    let c = fixture();
    let mut tr = Track::default();
    let t = Terrain::default();
    v["enemies"] = json!([{"id":"e1","x":8,"y":5,"type":"E2","health":100}]);
    let (first, _) = state(&v, &c, &mut tr);
    let q = Order::unit(1, &first.objects[0], 2).pos(86 * 256, 91 * 256);
    let attack = Order::unit(1, &first.objects[0], 1).aim(&first.objects[1]);
    v["tick"] = json!(18);
    v["frame"] = json!(288);
    v["enemies"] = json!([]);
    v["units"][0]["x"] = json!(7);
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"E2","x":6,"y":5,"id":"u3","health":100}));
    let (gs, seen) = state(&v, &c, &mut tr);
    assert_eq!(gs.objects.len(), 2);
    assert_eq!(at(&gs.objects[0]), (7, 5));
    let ix = gs.objects.iter().map(|o| (o.pointer_self, o)).collect();
    let mut io = Io::new(&v, &c, &t, &ix, &seen, false);
    assert!(!io.submit(attack, "no target"));
    assert!(io.submit(q, "scout"));
    assert!(!io.submit(q, "duplicate"));
    assert_eq!(io.ids, ["r:18:march:u2:86:91"]);
    v["units"] = json!([]);
    state(&v, &c, &mut tr);
    let fresh = seat();
    let (_, seen) = state(&fresh, &c, &mut tr);
    assert!(!seen.raw.contains_key(&q.actor));
}

#[test]
fn map_restrictions_yield_to_public_room_rules() {
    let mut c = fixture();
    c.load_layer(&json!({"NAPOWR":{"TechLevel":"11","Cost":"900","Power":"-70","BuildLimit":"3"},"Neutral":{"TechLevel":"1"}})).unwrap();
    let t = &c.types[0];
    assert_eq!(
        (t.tech_level, t.cost, t.power_drain, t.build_limit),
        (11, 900, 70, 3)
    );
    c.update(&json!({"matchInfo":{"typeRules":[{"code":"NAPOWR","techLevel":5,"price":450,"power":75,"access":"banned"}]}}));
    let t = &c.types[0];
    assert_eq!(
        (
            t.tech_level,
            t.cost,
            t.power_drain,
            t.power_bonus,
            t.build_limit
        ),
        (5, 450, 0, 75, 3)
    );
    assert_eq!(c.allowed.get(&TY), Some(&false));
    assert!(c.load_layer(&json!({"NAPOWR":{"TechLevel":"?"}})).is_err());
}
#[test]
fn public_starts_are_not_a_roster() {
    let mut a = PublicMap {
        starts: vec![(6, 5), (62, 72), (70, 21)],
        ..Default::default()
    };
    let mut c = fixture();
    let mut tr = Track::default();
    let mut v = seat();
    v["units"][0]["type"] = json!("SMCV");
    let (mut gs, _) = state(&v, &c, &mut tr);
    a.resolve_starts(&mut tr.starts, &gs, &c);
    assert_eq!(tr.starts, HashMap::from([(OWN, (6, 5))]));
    let mut sight = gs.objects[0].clone();
    sight.pointer_house = 2;
    sight.coordinates = Some(view::loc((62, 72)));
    gs.objects.push(sight);
    a.resolve_starts(&mut tr.starts, &gs, &c);
    assert_eq!(tr.starts.len(), 1);
    gs.objects[1].pointer_technotypeclass = TY;
    c.names.insert(TY, "NACNST".into());
    gs.current_frame = 4000;
    a.resolve_starts(&mut tr.starts, &gs, &c);
    assert_eq!(tr.starts.len(), 1);
    gs.current_frame = 1024;
    a.resolve_starts(&mut tr.starts, &gs, &c);
    assert_eq!(tr.starts[&2], (62, 72));
    tr.starts.remove(&2);
    gs.objects.pop();
    a.starts.swap_remove(1);
    a.resolve_starts(&mut tr.starts, &gs, &c);
    assert_eq!(tr.starts[&2], (70, 21));
}

#[test]
fn an_early_yard_can_correct_a_custom_draw_but_a_late_move_cannot_rewrite_history() {
    let a = PublicMap {
        starts: vec![(6, 5), (62, 72), (70, 21)],
        pairs: vec![((6, 5), (70, 21))],
        ..Default::default()
    };
    let mut c = fixture();
    let mut tr = Track::default();
    let mut v = seat();
    v["units"][0]["x"] = json!(40);
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"m","x":6,"y":5,"type":"SMCV","health":100}));
    let (mut gs, seen) = state(&v, &c, &mut tr);
    a.resolve_starts(&mut tr.starts, &gs, &c);
    assert_eq!(tr.starts[&OWN], (6, 5));
    assert_eq!(tr.starts[&2], (70, 21));
    assert_eq!(seen.id.len(), 2);
    assert_eq!(gs.objects.len(), 2);
    c.names.insert(TY, "YACNST".into());
    let mut yard = gs.objects[0].clone();
    yard.pointer_house = 2;
    yard.pointer_technotypeclass = TY;
    yard.coordinates = Some(view::loc((62, 72)));
    gs.objects.push(yard);
    a.resolve_starts(&mut tr.starts, &gs, &c);
    assert_eq!(tr.starts[&2], (62, 72));
    gs.current_frame = 8000;
    gs.objects[2].coordinates = Some(view::loc((70, 21)));
    a.resolve_starts(&mut tr.starts, &gs, &c);
    assert_eq!(tr.starts[&2], (62, 72));
}

#[test]
fn utility_needs_a_current_cell_grant_and_one_channel() {
    let t = Terrain::default();
    let mut c = fixture();
    c.grants.insert("SpyPlaneSpecial".into(), (6, 6.));
    c.grants.insert("ParaDropSpecial".into(), (4, 0.));
    let mut tr = Track::default();
    let mut v = seat();
    v["superweapons"] = json!([{"type":"NukeSpecial","target":"cell"},{"type":"SpyPlaneSpecial","target":"cell"},{"type":"ParaDropSpecial","target":"cell"}]);
    let (s, seen) = state(&v, &c, &mut tr);
    let ix = s.objects.iter().map(|o| (o.pointer_self, o)).collect();
    let mut io = Io::new(&v, &c, &t, &ix, &seen, false);
    assert_eq!(
        c.utilities(&v).map(|(_, s)| s.kind).collect::<Vec<_>>(),
        [6, 4]
    );
    let launch = |i| Order {
        seat: OWN as i32,
        op: 9,
        kind: 1,
        heap: i,
        x: 11 * 256 + 128,
        y: 24 * 256 + 128,
        ..Default::default()
    };
    assert!(!io.submit(launch(1), "DLL-only"));
    assert!(io.submit(launch(2), "scout"));
    assert!(!io.submit(launch(3), "another launch"));
    assert_eq!(io.ids, ["r:17:superweapon:SpyPlaneSpecial:11:24"]);
    v["superweapons"] = json!([]);
    let (s, seen) = state(&v, &c, &mut tr);
    let ix = s.objects.iter().map(|o| (o.pointer_self, o)).collect();
    let mut io = Io::new(&v, &c, &t, &ix, &seen, false);
    assert!(!io.submit(launch(2), "revoked"));
}

#[test]
fn exit_with_no_attack_capability_uses_move_only() {
    let t = Terrain::default();
    let mut c = fixture();
    c.models.get_mut("HTNK").unwrap().hits[0] = (7 * 256, true, false);
    let mut tr = Track::default();
    let v = seat();
    let (s, seen) = state(&v, &c, &mut tr);
    let ix = s.objects.iter().map(|o| (o.pointer_self, o)).collect();
    let mut io = Io::new(&v, &c, &t, &ix, &seen, false);
    let exit = Order::unit(1, &s.objects[0], 0x79).pos(10 * 256, 17 * 256);
    assert!(io.submit(exit, "egress"));
    assert_eq!(io.ids, ["r:17:march:u2:10:17"]);
}

#[test]
fn two_vehicles_cross_and_a_replacement_gets_a_distinct_identity() {
    let mut v = seat();
    v["units"] = json!([
        {"id":"u1","type":"HTNK","x":6,"y":3,"health":100},
        {"id":"u2","type":"HTNK","x":8,"y":3,"health":100}]);
    let mut tr = Track::default();
    let c = fixture();
    let (_, a) = state(&v, &c, &mut tr);
    let old = (a.id["u1"], a.id["u2"]);
    v["units"][0]["x"] = json!(8);
    v["units"][1]["x"] = json!(6);
    let (_, b) = state(&v, &c, &mut tr);
    assert_eq!(old, (b.id["u1"], b.id["u2"]));
    v["units"][0]["id"] = json!("u3");
    let (_, b) = state(&v, &c, &mut tr);
    assert_ne!(old.0, b.id["u3"]);
    assert!(!b.raw.contains_key(&old.0));
}
#[test]
fn known_passengers_keep_identity_but_cannot_issue_orders() {
    let mut v = seat();
    let mut c = fixture();
    c.models.get_mut("HTNK").unwrap().gunner = true;
    c.models.get_mut("E2").unwrap().ifv_mode = 3;
    let mut tr = Track::default();
    let rider = json!({"type":"E2","x":6,"y":6,"id":"u17","health":70,"capabilities":["march"]});
    v["units"].as_array_mut().unwrap().push(rider.clone());
    let (old, seen) = state(&v, &c, &mut tr);
    let truck = seen.id["u2"];
    let id = seen.id["u17"];
    let q = Order::unit(1, &old.objects[1], 2).pos(9 * 256, 11 * 256);
    v["units"].as_array_mut().unwrap().truncate(1);
    v["units"][0]["passengers"] = json!(["u17", "u99"]);
    let (gs, s) = state(&v, &c, &mut tr);
    assert_eq!(gs.objects.len(), 2);
    assert_eq!(gs.objects[0].current_weapon_number, 3);
    assert_eq!(gs.objects[1].transporter, truck);
    assert!(gs.objects[1].in_limbo && !gs.objects[1].on_map);
    assert_eq!(gs.objects[1].pointer_self, id);
    let ix = gs.objects.iter().map(|o| (o.pointer_self, o)).collect();
    let t = Terrain::default();
    assert!(!Io::new(&v, &c, &t, &ix, &s, false).submit(q, "rider"));
    v["units"][0]["passengers"] = json!([]);
    v["units"].as_array_mut().unwrap().push(rider);
    let (gs, s) = state(&v, &c, &mut tr);
    assert_eq!(gs.objects[1].transporter, 0);
    assert_eq!(s.id["u17"], id);
    assert_eq!(gs.objects[0].current_weapon_number, 0);
}

#[test]
fn job_receipt_distinguishes_the_delivery_from_a_clone_and_identical_next_job() {
    let c = fixture();
    let mut tr = Track::default();
    let mut v = seat();
    v["production"] = json!([{"category":"infantry","state":"building","type":"E2","progress":12}]);
    v["identityEvents"] = json!([{"kind":"snapshot","frame":272}]);
    v["productionJobs"] = json!([
        {"category":"infantry","type":"E2","state":"building","jobId":"j1","products":[]},
        {"category":"infantry","type":"E2","state":"queued","jobId":"j2","products":[]}
    ]);
    let pending = state(&v, &c, &mut tr).0.factories[0].object;
    v["identityEvents"] = json!([{"kind":"interval","frame":272}]);
    v["tick"] = json!(18);
    v["frame"] = json!(288);
    v["production"][0]["progress"] = json!(5);
    assert_eq!(state(&v, &c, &mut tr).0.factories[0].object, pending);
    v["identityEvents"][0]["frame"] = json!(288);
    v["tick"] = json!(19);
    v["frame"] = json!(304);
    v["productionJobs"][0]["state"] = json!("released");
    v["productionJobs"][0]["products"] = json!(["u81"]);
    v["productionJobs"][1]["state"] = json!("building");
    v["units"] = json!([
        {"id":"u80","type":"E2","x":6,"y":6,"health":100},
        {"id":"u81","type":"E2","x":7,"y":6,"health":100}
    ]);
    let (s, seen) = state(&v, &c, &mut tr);
    assert_eq!(seen.id["u81"], pending);
    assert_ne!(seen.id["u80"], pending);
    assert_ne!(s.factories[0].object, pending);
}

#[test]
fn job_gaps_interruptions_and_missing_products_do_not_authorize_guessing() {
    let c = fixture();
    for scenario in [
        "gap",
        "skipped",
        "cancelled",
        "interrupted",
        "empty",
        "other",
        "absent",
    ] {
        let mut tr = Track::default();
        let mut v = seat();
        v["production"] =
            json!([{"category":"infantry","state":"building","type":"E2","progress":90}]);
        v["identityEvents"] = json!([{"kind":"snapshot","frame":272}]);
        v["productionJobs"] = json!([{"category":"infantry","type":"E2","state":"building","jobId":"j1","products":[]}]);
        let pending = state(&v, &c, &mut tr).0.factories[0].object;
        v["tick"] = json!(18);
        v["frame"] = json!(288);
        v["identityEvents"] = json!([{"kind":"interval","frame":272}]);
        v["production"] = json!([]);
        v["units"] = json!([{"id":"u80","type":"E2","x":6,"y":6,"health":100}]);
        v["productionJobs"][0]["state"] = json!("released");
        v["productionJobs"][0]["products"] = json!(["u80"]);
        match scenario {
            "gap" => v["identityEvents"][0]["kind"] = json!("gap"),
            "skipped" => v["tick"] = json!(19),
            "cancelled" | "interrupted" => {
                v["productionJobs"][0]["state"] = json!(scenario);
                v["productionJobs"][0]["products"] = json!([]);
            }
            "empty" => v["productionJobs"][0]["products"] = json!([]),
            "other" => v["productionJobs"][0]["jobId"] = json!("j2"),
            _ => v["productionJobs"] = Value::Null,
        }
        assert_ne!(state(&v, &c, &mut tr).1.id["u80"], pending, "{scenario}");
    }
}

#[test]
fn task_owns_the_product_through_delivery_but_not_a_clone_or_replacement() {
    let c = fixture();
    let mut v = seat();
    let mut tr = Track::default();
    v["production"] = json!([{"category":"infantry","state":"building","type":"E2","progress":56}]);
    let (s, _) = state(&v, &c, &mut tr);
    let pending = s.factories[0].object;
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"u42","type":"E2","x":6,"y":6,"health":100}));
    v["production"][0]["progress"] = json!(96);
    let (s, seen) = state(&v, &c, &mut tr);
    let clone = seen.id["u42"];
    assert_ne!(pending, clone);
    assert_eq!(s.factories[0].object, pending);
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"u43","type":"E2","x":8,"y":6,"health":100}));
    v["production"][0]["progress"] = json!(1);
    let (s, seen) = state(&v, &c, &mut tr);
    assert_eq!(seen.id["u42"], clone);
    assert_eq!(seen.id["u43"], pending);
    assert_ne!(s.factories[0].object, pending);
    assert!(s
        .objects
        .iter()
        .any(|o| o.pointer_self == pending && o.on_map && !o.in_limbo));
    let cancelled = s.factories[0].object;
    tr.cancelled(c.models["E2"].ptr);
    v["production"] = json!([]);
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"u44","type":"E2","x":8,"y":6,"health":100}));
    let (_, seen) = state(&v, &c, &mut tr);
    assert_ne!(seen.id["u44"], cancelled);
}

#[test]
fn public_site_keeps_task_but_never_authorizes_capture() {
    let mut c = fixture();
    c.models.get_mut("NAPOWR").unwrap().capturable = true;
    let mut v = seat();
    let mut tr = Track::default();
    tr.remember_sites(&[("NAPOWR".into(), (7, 11))], &c);
    let (s, seen) = state(&v, &c, &mut tr);
    let t = Terrain::default();
    let site = s.objects[1].pointer_self;
    let enter = Order::unit(1, &s.objects[0], 7).aim(&s.objects[1]);
    let ix = s.objects.iter().map(|o| (o.pointer_self, o)).collect();
    assert!(intel::snapshot(&v, &seen, &c, &s).buildings[&site].2);
    assert!(!seen.raw.contains_key(&site));
    assert!(!Io::new(&v, &c, &t, &ix, &seen, false).submit(enter, "not visible"));
    v["neutralBuildings"] = json!([{"id":"n2","type":"NAPOWR","x":7,"y":11,"health":95}]);
    v["actions"] = json!([{"id":"a17_3","kind":"capture","unit":"u2","target":"n2"}]);
    let (s, seen) = state(&v, &c, &mut tr);
    assert_eq!(s.objects.len(), 2);
    assert_eq!(seen.id["n2"], site);
    assert_eq!(s.objects[1].health, 95);
    let ix = s.objects.iter().map(|o| (o.pointer_self, o)).collect();
    let mut io = Io::new(&v, &c, &t, &ix, &seen, false);
    assert!(io.submit(enter, "capture"));
    assert_eq!(io.ids, ["a17_3"]);
    v["neutralBuildings"] = json!([]);
    v["actions"] = json!([]);
    let (s, _) = state(&v, &c, &mut tr);
    assert_eq!(s.objects.len(), 1);
}
#[test]
fn unseen_site_can_trigger_a_scout_move_only_and_clear_ground_retires_it() {
    let mut c = fixture();
    c.models.get_mut("NAPOWR").unwrap().capturable = true;
    let mut tr = Track::default();
    tr.remember_sites(&[("NAPOWR".into(), (7, 7))], &c);
    let mut v = seat();
    v["units"][0]["type"] = json!("E2");
    let (s, seen) = state(&v, &c, &mut tr);
    let mut t = Terrain::default();
    t.install(&json!({"rows":[[4,4,9,67,1],[5,4,9,67,1],[6,4,9,67,1],
        [7,4,9,67,1],[8,4,9,67,1],[9,4,9,67,1]]}))
        .unwrap();
    let ix = s.objects.iter().map(|o| (o.pointer_self, o)).collect();
    let mut io = Io::new(&v, &c, &t, &ix, &seen, false);
    let enter = Order::unit(1, &s.objects[0], 7).aim(&s.objects[1]);
    assert!(!io.submit(enter, "approach"));
    assert_eq!(io.orders.len(), 1);
    assert_eq!(io.orders[0].kind, 2);
    assert_eq!(io.orders[0].target, 0);
    assert!(io.ids[0].starts_with("r:17:march:u2:"));
    v["terrain"] = json!([{"x":8,"y":7,"obstructed":false}]);
    assert_eq!(state(&v, &c, &mut tr).0.objects.len(), 2);
    v["terrain"] = json!([{"x":8,"y":7,"obstructed":false},{"x":8,"y":8,"obstructed":false}]);
    assert_eq!(state(&v, &c, &mut tr).0.objects.len(), 1);
    v["terrain"] = json!([]);
    assert_eq!(state(&v, &c, &mut tr).0.objects.len(), 1);
}

#[test]
fn optional_building_actions_use_the_right_target_relation() {
    let mut c = fixture();
    c.models.get_mut("NAPOWR").unwrap().can_c4 = true;
    let mut v = seat();
    v["units"][0]["capabilities"] = json!(["garrison", "plant_c4", "enter", "recycle"]);
    v["neutralBuildings"] =
        json!([{"id":"n1","type":"NAPOWR","x":5,"y":5,"health":95,"capacity":6}]);
    v["enemies"] = json!([{"id":"e1","type":"NAPOWR","x":3,"y":5,"health":95}]);
    v["buildings"] = json!([{"id":"u1","type":"NAPOWR","x":4,"y":5,"health":95}]);
    let t = Terrain::default();
    let mut tr = Track::default();
    let (s, seen) = state(&v, &c, &mut tr);
    let ix: HashMap<_, _> = s.objects.iter().map(|o| (o.pointer_self, o)).collect();
    let orders = |name: &str| {
        let q = Order::unit(1, ix[&seen.id["u2"]], 7).aim(ix[&seen.id[name]]);
        let mut io = Io::new(&v, &c, &t, &ix, &seen, false);
        assert!(io.submit(q, "entry"));
        io.ids
    };
    assert_eq!(orders("n1"), ["r:17:garrison:u2:n1"]);
    assert_eq!(orders("e1"), ["r:17:plant_c4:u2:e1"]);
    assert_eq!(orders("u1"), ["r:17:enter:u2:u1"]);
    let i = intel::snapshot(&v, &seen, &c, &s);
    assert_eq!(i.buildings[&seen.id["n1"]].1, 6);
}

#[test]
fn reactor_occupancy_requires_unambiguous_power() {
    let mut c = fixture();
    c.models.get_mut("NAPOWR").unwrap().reactor = Some((5, 100));
    c.types[0].power_bonus = 150;
    let mut v = seat();
    let mut tr = Track::default();
    v["buildings"] = json!([{"id":"u1","type":"NAPOWR","x":4,"y":5,"health":100,"online":true}]);
    v["economy"]["powerOutput"] = json!(350);
    let (s, seen) = state(&v, &c, &mut tr);
    assert_eq!(intel::snapshot(&v, &seen, &c, &s).reactors[0].3, 2);
    v["economy"]["powerOutput"] = json!(365);
    let (s, seen) = state(&v, &c, &mut tr);
    assert!(intel::snapshot(&v, &seen, &c, &s).reactors.is_empty());
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"u5","type":"NAPOWR","x":5,"y":5,"health":100}));
    v["economy"]["powerOutput"] = json!(500);
    let (s, seen) = state(&v, &c, &mut tr);
    assert!(intel::snapshot(&v, &seen, &c, &s).reactors.is_empty());
}

#[test]
fn ambiguous_delivery_does_not_give_a_random_unit_the_job() {
    let c = fixture();
    for same_type in [false, true] {
        let mut tr = Track::default();
        let mut v = seat();
        v["units"] = json!([{"id":"u30","type":"E2","x":6,"y":6,"health":100}]);
        state(&v, &c, &mut tr);
        v["units"] = json!([]);
        v["production"] =
            json!([{"category":"infantry","state":"building","type":"E2","progress":96}]);
        let (s, _) = state(&v, &c, &mut tr);
        let product = s.factories[0].object;
        v["production"] = json!([]);
        v["units"] = json!([{"id":"u30","type":"E2","x":6,"y":6,"health":100},
            {"id":"u41","type":"E2","x":7,"y":6,"health":100}]);
        if same_type {
            v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"u42","type":"E2","x":8,"y":6,"health":100}));
        }
        let (_, seen) = state(&v, &c, &mut tr);
        assert_ne!(seen.id["u30"], product);
        if same_type {
            assert!(!seen.raw.contains_key(&product))
        } else {
            assert_eq!(seen.id["u41"], product)
        }
    }
}
