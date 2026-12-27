//! Retail deployment and shroud regression tests for the referee.
use super::*;
use ra_arena_vera::config::SeatConfig;
use vera20k_core::{
    assets::asset_manager::{AssetManager, MediaArchiveMode},
    sim::world::entity_object_type,
};

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn ice_starts_see_their_real_footprint_and_deploy() {
    let dir = game_dir(None).unwrap();
    for (country, fog) in [(0, false), (6, true), (9, false)] {
        let mut cfg = fixture();
        cfg.map = "XMP32S8.MAP".into();
        cfg.shroud = Some(true);
        cfg.fog_of_war = Some(fog);
        cfg.seats = (0..8)
            .map(|i| SeatConfig {
                name: format!("P{}", i + 1),
                country,
                color: i,
                start_waypoint: i,
                team: None,
                native_ai: false,
                difficulty: None,
            })
            .collect();
        let mut game = launch(&dir, &cfg).unwrap();
        let rt = &mut game.scene.runtime;
        let sim = &rt.simulation;
        let rules = &rt.resources.rules;
        let mut orders = Vec::new();
        for (i, &owner) in game.owners.iter().enumerate() {
            let checks = Checks { sim, rules, owner };
            let (x, y) = game.starts[i];
            let view = observe(&checks, 0);
            let mcv = view.own.iter().find(|o| o.orderable).unwrap().id;
            let deploy = Order::actor(Kind::Deploy, mcv, 0, 0);
            for xx in x - 1..=x + 2 {
                for yy in y - 1..=y + 2 {
                    let lit =
                        sim.fog()
                            .shows_objects_to(owner, xx, yy, fog, sim.resolved_terrain());
                    assert!(
                        lit,
                        "stock MCV should see its site at start {i} ({xx},{yy})"
                    );
                    assert!(
                        checks.visible_cell((xx, yy)),
                        "unprojected visibility at start {i} ({xx},{yy})"
                    );
                }
            }
            for (j, &enemy) in game.starts.iter().enumerate() {
                if j != i {
                    assert!(!checks.visible_cell(enemy));
                }
            }
            assert!(view.offers(&deploy), "country {country} at start {i}");
            let command = checks.validate(&deploy).expect("valid deploy");
            orders.push(CommandEnvelope::new(
                owner,
                sim.session().tick() + 1,
                command,
            ));
        }
        for tick in 0..32 {
            let commands = if tick == 0 { orders.as_slice() } else { &[] };
            rt.advance_frame(
                commands,
                cfg.tick_ms,
                TickLane::Ordinary,
                &mut FrameEffects::empty(),
            )
            .unwrap();
        }
        let sim = &rt.simulation;
        for (i, &owner) in game.owners.iter().enumerate() {
            let (x, y) = game.starts[i];
            assert!(
                sim.entities().iter_sorted().any(|(id, e)| {
                    e.owner() == owner
                        && sim.entities().is_alive(id)
                        && (e.position.rx(), e.position.ry()) == (x - 1, y - 1)
                        && entity_object_type(sim.interner(), e, &rt.resources.rules)
                            .is_some_and(|kind| kind.construction_yard)
                }),
                "no yard at original site for country {country}, waypoint {i}"
            );
        }
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn self_deploy_checks_physical_occupancy_without_remote_placement_sight() {
    let dir = game_dir(None).unwrap();
    let map = ReplayFile::with_extension("map");
    let assets = AssetManager::new(&dir, MediaArchiveMode::STOCK_DIGITAL).unwrap();
    let mut bytes = assets.resolve_ref("XMP32S8.MAP").unwrap().bytes.to_vec();
    bytes.extend_from_slice(b"\n[AMCV]\nSight=1\n");
    fs::write(&map.0, bytes).unwrap();
    let mut cfg = fixture();
    cfg.map = map.0.to_str().unwrap().into();
    cfg.shroud = Some(true);
    let mut game = launch(&dir, &cfg).unwrap();
    let owner = game.owners[0];
    let (x, y) = game.starts[0];
    let rules = &game.scene.runtime.resources.rules;
    let sim = &mut game.scene.runtime.simulation;
    let checks = Checks { sim, rules, owner };
    let view = observe(&checks, 0);
    let actor = view.own.iter().find(|o| o.orderable).unwrap().id;
    let order = Order::actor(Kind::Deploy, actor, 0, 0);
    assert!(
        !checks.visible_cell((x + 2, y + 2)),
        "fixture requires a blind corner"
    );
    assert!(view.offers(&order) && checks.validate(&order).is_some());
    sim.spawn_object_with_map_overlays("E1", game.owners[1], x + 2, y + 2, 0, rules)
        .unwrap();
    let hidden = Checks { sim, rules, owner };
    assert!(!hidden.visible_cell((x + 2, y + 2)));
    assert!(observe(&hidden, 0).offers(&order) && hidden.validate(&order).is_some());
    sim.spawn_object_with_map_overlays("HTNK", owner, x + 2, y + 2, 0, rules)
        .unwrap();
    let blocked = Checks { sim, rules, owner };
    assert!(blocked.validate(&order).is_none());
    assert!(!observe(&blocked, 0).offers(&order));
}
