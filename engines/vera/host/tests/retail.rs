use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{SystemTime, UNIX_EPOCH},
};

use ra_arena_vera::{
    actions::{Checks, Kind, Order},
    config::{MatchConfig, game_dir},
    controllers::Mode,
    launch::launch,
    replay, run, run_live,
    view::observe,
};
use vera20k_core::sim::{
    combat::TargetKind,
    command::{Command, CommandEnvelope},
    replay::{LiveReplayEvent, ReplayLog, ReplayPlayback},
    world::{ArenaAction, FrameEffects, TickLane},
};

#[path = "retail/ground.rs"]
mod ground;
#[path = "retail/paths.rs"]
mod paths;
#[path = "retail/tower.rs"]
mod tower;

#[test]
#[ignore = "requires retail RA2 and YR assets (RA2_DIR)"]
fn vera_uses_player_economy_and_replays_in_both_editions() {
    // Retail assets are selected process-wide, so launch each edition in its own host.
    let host = || std::process::Command::new(env!("CARGO_BIN_EXE_ra-arena-vera"));
    let ffa = host().args(["mode-info", "--ra2", "--stock-mode", "2"]).output().unwrap();
    assert!(ffa.status.success(), "{}", String::from_utf8_lossy(&ffa.stderr));
    let layer: serde_json::Value = serde_json::from_slice(&ffa.stdout).unwrap();
    assert_eq!(layer["overrideFile"], "MPFreeForAll.ini");
    assert_eq!(layer["overrideSha256"].as_str().unwrap().len(), 64);
    for (ra2, map, namespace) in [(true, "MP02T2.MAP", "ra2"), (false, "PCOFDUNE.MAP", "yr")] {
        let config = ReplayFile::new();
        let replay = ReplayFile::new();
        let mut cfg: serde_json::Value =
            serde_json::from_str(include_str!("../../../../examples/vera-hard-match.json")).unwrap();
        cfg["map"] = map.into();
        cfg["ra2"] = ra2.into();
        cfg["stockMode"] = 1.into();
        cfg["maxFrames"] = 32.into();
        cfg["seats"][1]["name"] = "native-vera".into();
        cfg["seats"][1]["difficulty"] = "vera".into();
        fs::write(&config.0, cfg.to_string()).unwrap();
        let output = host().args(["run", "--controller", "idle", "--config"])
            .arg(&config.0).arg("--replay-out").arg(&replay.0).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let stdout = String::from_utf8(output.stdout).unwrap();
        let result: serde_json::Value = serde_json::from_str(
            stdout.lines().find_map(|line| line.strip_prefix("RESULT ")).unwrap()
        ).unwrap();
        assert_eq!(result["effectiveMode"]["namespace"], namespace);
        assert_eq!(result["nativeAiProof"]["difficulty"], "vera");
        assert_eq!(result["frames"], 32);
        let verify = || {
            let mut cmd = host();
            cmd.args(["verify", "--replay"]).arg(&replay.0).arg("--config").arg(&config.0);
            cmd.output().unwrap()
        };
        let check = verify();
        assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
        cfg["ra2"] = (!ra2).into();
        fs::write(&config.0, cfg.to_string()).unwrap();
        let mismatch = verify();
        assert!(!mismatch.status.success());
        assert!(String::from_utf8_lossy(&mismatch.stderr).contains("replay edition differs"));
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn surrender_is_opt_in_and_replayed_as_a_house_defeat() {
    let retail = game_dir(None).unwrap();
    let mut cfg = fixture();
    cfg.max_frames = Some(160);
    cfg.interval_frames = 16;
    let path = ReplayFile::new();
    let mut input = "ORDER 0 1\tsurrender\t0\t0\t0\n".to_owned();
    input.push_str(&"WAIT 0\n".repeat(10));
    let mut output = Vec::new();
    let game = launch(&retail, &cfg).unwrap();
    let checks = Checks {
        sim: game.scene.sim(),
        rules: &game.scene.runtime.resources.rules,
        owner: game.owners[0],
    };
    let order = Order::actor(Kind::Surrender, 0, 0, 0);
    assert!(!observe(&checks, 0).offers(&order));
    assert!(checks.validate(&order).is_none());
    cfg.allow_surrender = true;
    let ext = ra_arena_vera::view_extensions(&cfg);
    assert!(ra_arena_vera::view::observe_with(&checks, 0, ext).offers(&order));
    assert!(
        checks
            .validate_with(&Order::actor(Kind::Surrender, 1, 0, 0), ext)
            .is_none()
    );
    drop(game);
    let result = run(
        &cfg,
        &retail,
        &path.0,
        &[Mode::Stdio, Mode::Idle],
        &mut input.as_bytes(),
        &mut output,
    )
    .unwrap();
    assert_eq!(result.winner.as_deref(), Some("p2"));
    assert_eq!(result.status, "finished");
    replay::verify(&retail, &path.0, None, None).unwrap();
    let room = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/vera-match.json");
    let error = replay::verify(&retail, &path.0, Some(&room), None).unwrap_err();
    assert!(error.to_string().contains("surrender"), "{error}");
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn queued_building_does_not_keep_a_defeated_player_alive() {
    use vera20k_core::sim::production::ProductionCategory;
    use vera20k_core::sim::world::UninitContext;
    let retail = game_dir(None).unwrap();
    for (placed_only, short_game) in [(false, true), (true, true), (true, false)] {
        let mut cfg = fixture();
        cfg.short_game = Some(short_game);
        let mut game = launch(&retail, &cfg).unwrap();
        let owner = game.owners[0];
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        let sim = &mut rt.simulation;
        sim.set_arena_placed_buildings(placed_only);
        let rules = &rt.resources.rules;
        let mcv = observe(&Checks { sim, rules, owner }, 0)
            .own
            .iter()
            .find(|o| o.code == "AMCV")
            .unwrap()
            .id;
        let yard = sim
            .spawn_object_at_height("GACNST", owner, x + 4, y + 2, 0, 0, rules)
            .unwrap();
        let code = sim.interner().get("GAPOWR").unwrap();
        rt.advance_frame(
            &[CommandEnvelope::new(
                owner,
                1,
                Command::QueueProduction { type_id: code },
            )],
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
        let held = rt
            .simulation
            .production()
            .factories()
            .view(owner, ProductionCategory::Building)
            .unwrap()
            .object
            .unwrap()
            .entity_id
            .unwrap();
        assert!(rt.simulation.entities().in_limbo(held));
        assert_eq!(
            rt.simulation
                .houses()
                .get(&owner)
                .unwrap()
                .tracking()
                .buildings(),
            2
        );
        rt.simulation
            .uninit_with_context(yard, UninitContext::new(&rt.resources.rules));
        // Normal factory detach cancels its product. Recreate the very same
        // pre-placement state to exercise delayed cleanup independently.
        let pending = rt
            .simulation
            .construct_object_limbo_at_height(
                "GAPOWR",
                owner,
                0,
                0,
                0,
                0,
                &rt.resources.rules,
                &mut FrameEffects::empty(),
            )
            .unwrap();
        let advance = |rt: &mut vera20k_core::sim::runtime::SimRuntime| {
            for _ in 0..4 {
                rt.advance_frame(
                    &[],
                    cfg.tick_ms,
                    TickLane::Ordinary,
                    &mut FrameEffects::empty(),
                )
                .unwrap();
            }
        };
        advance(rt);
        let house = rt.simulation.houses().get(&owner).unwrap();
        assert_eq!(house.tracking().buildings(), 1);
        assert!(rt.simulation.entities().in_limbo(pending));
        assert!(!house.is_defeated(), "a live MCV still counts");
        let placed = rt.simulation
            .spawn_object_at_height("GAPOWR", owner, x + 4, y + 2, 0, 0, &rt.resources.rules)
            .unwrap();
        rt.simulation
            .uninit_with_context(mcv, UninitContext::new(&rt.resources.rules));
        advance(rt);
        let alive = |rt: &vera20k_core::sim::runtime::SimRuntime| {
            !rt.simulation.houses().get(&owner).unwrap().is_defeated()
        };
        assert!(alive(rt), "an actual power plant counts without the MCV");
        let tank = rt.simulation
            .spawn_object_at_height("MTNK", owner, x + 2, y + 1, 0, 0, &rt.resources.rules)
            .unwrap();
        rt.simulation
            .uninit_with_context(placed, UninitContext::new(&rt.resources.rules));
        advance(rt);
        if !short_game {
            assert!(alive(rt), "a tank keeps a non-short game alive");
            rt.simulation
                .uninit_with_context(tank, UninitContext::new(&rt.resources.rules));
            advance(rt);
        }
        assert_eq!(
            rt.simulation.houses().get(&owner).unwrap().is_defeated(),
            placed_only,
            "only an unplaced building counts in the old gate (short_game={short_game})"
        );
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn stop_building_repair_only_while_repairing() {
    let cfg = fixture();
    let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
    let owner = game.owners[0];
    let (x, y) = game.starts[0];
    let rt = &mut game.scene.runtime;
    let yard = rt
        .simulation
        .spawn_object_at_height("GACNST", owner, x + 4, y + 2, 0, 0, &rt.resources.rules)
        .unwrap();
    let tank = rt
        .simulation
        .spawn_object_at_height("MTNK", owner, x + 2, y + 1, 0, 0, &rt.resources.rules)
        .unwrap();
    let step = |rt: &mut vera20k_core::sim::runtime::SimRuntime, command: Option<Command>| {
        let tick = rt.simulation.session().tick() + 1;
        let commands: Vec<_> = command
            .map(|c| CommandEnvelope::new(owner, tick, c))
            .into_iter()
            .collect();
        rt.advance_frame(
            &commands,
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
    };
    let offered = |rt: &vera20k_core::sim::runtime::SimRuntime, seat: usize, kind| {
        let checks = Checks {
            sim: &rt.simulation,
            rules: &rt.resources.rules,
            owner: game.owners[seat],
        };
        let order = Order::actor(kind, yard, 0, 0);
        let command = checks.validate(&order);
        assert_eq!(
            observe(&checks, 0).orders.contains(&order),
            command.is_some()
        );
        command
    };
    assert!(offered(rt, 0, Kind::StopRepair).is_none());
    let start = rt.simulation.entities().health(yard).unwrap().current();
    step(
        rt,
        Some(Command::Attack {
            attacker_id: tank,
            target_id: yard,
        }),
    );
    for _ in 0..150 {
        if rt.simulation.entities().health(yard).unwrap().current() < start - 20 {
            break;
        }
        step(rt, None);
    }
    step(rt, Some(Command::Stop { entity_id: tank }));
    let repair = offered(rt, 0, Kind::Repair).expect("damaged yard");
    step(rt, Some(repair));
    assert!(offered(rt, 0, Kind::Repair).is_none());
    assert!(offered(rt, 1, Kind::StopRepair).is_none());
    let stop = offered(rt, 0, Kind::StopRepair).expect("active repair");
    step(rt, Some(stop));
    assert!(offered(rt, 0, Kind::StopRepair).is_none());
    assert!(offered(rt, 0, Kind::Repair).is_some());
}

fn fixture() -> MatchConfig {
    MatchConfig::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/vera-match.json"),
    )
    .unwrap()
}

fn skirmish() -> MatchConfig {
    MatchConfig::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/vera-hard-match.json"),
    )
    .unwrap()
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn launch_shroud_is_symmetric_and_independent_of_current_sight() {
    let dir = game_dir(None).unwrap();
    for shroud in [false, true] {
        for fog in [false, true] {
            let mut cfg = fixture();
            cfg.shroud = Some(shroud);
            cfg.fog_of_war = Some(fog);
            let game = launch(&dir, &cfg).unwrap();
            let sim = game.scene.sim();
            assert_eq!(sim.session().game_options().shroud, shroud);
            assert_eq!(sim.session().game_options().fog_of_war, fog);
            for seat in 0..2 {
                let viewer = game.owners[seat];
                let (x,y) = game.starts[1-seat];
                assert_eq!(sim.fog().is_cell_revealed(viewer,x,y), !shroud);
                if fog {
                    assert!(!sim.fog().is_cell_visible(viewer,x,y));
                }
            }
        }
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn catalog_retail_maps_load_from_multimd_with_default_starts() {
    use vera20k_core::map::source::LoadedMapSource;
    let dir = game_dir(None).unwrap();
    for (file, right, starts) in [
        ("XMP32S8.MAP", 6, [(39, 82), (146, 76)]),
        ("XTN04T2.MAP", 1, [(89, 124), (93, 58)]),
    ] {
        let mut cfg = skirmish();
        cfg.map = file.to_owned();
        cfg.seats[1].start_waypoint = right;
        let game = launch(&dir, &cfg).unwrap();
        assert_eq!(game.starts, starts.to_vec());
        assert!(
            matches!(&game.scene.source, LoadedMapSource::Mix { logical_name, source_archive, .. }
            if logical_name.eq_ignore_ascii_case(file) && source_archive.eq_ignore_ascii_case("multimd.mix"))
        );
        ra_arena_vera::launch::prove_native_ai(game.scene.sim(), &game.owners, 1, &cfg.seats)
            .unwrap();
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn terrain_gems_projection_marks_only_visible_gem_cells() {
    use ra_arena_vera::{actions::Extensions, view::observe_with};
    use vera20k_core::sim::{miner::ResourceType, tiberium::tiberium_cell_view};
    let dir = game_dir(None).unwrap();
    let cfg = fixture();
    let mut game = launch(&dir, &cfg).unwrap();
    let owner = game.owners[0];
    let gem_cells: Vec<(u16, u16)> = {
        let sim = game.scene.sim();
        let rules = &game.scene.runtime.resources.rules;
        let grid = sim.overlay_grid().expect("retail map has an overlay grid");
        grid.iter_occupied()
            .map(|(x, y, _)| (x, y))
            .filter(|&cell| {
                tiberium_cell_view(grid, rules.overlay_registry(), &rules.tiberium_types, cell)
                    .ok()
                    .flatten()
                    .is_some_and(|view| view.resource_type == ResourceType::Gem)
            })
            .collect()
    };
    assert!(!gem_cells.is_empty(), "fixture map has gem cells");
    // Reveal one gem cell with a spawned scout; the projection must then mark it.
    let rt = &mut game.scene.runtime;
    let mut revealed = None;
    for &cell in &gem_cells {
        if rt
            .simulation
            .spawn_object_with_map_overlays("E1", owner, cell.0, cell.1, 0, &rt.resources.rules)
            .is_some()
        {
            revealed = Some(cell);
            break;
        }
    }
    let gem = revealed.expect("a gem cell accepts a scout");
    for _ in 0..5 {
        rt.advance_frame(
            &[],
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
    }
    let sim = game.scene.sim();
    let rules = &game.scene.runtime.resources.rules;
    let checks = Checks { sim, rules, owner };
    let off = observe_with(&checks, 0, Extensions::default());
    assert!(
        !off.tsv.contains("\tgems"),
        "unnegotiated views stay four-column"
    );
    assert!(
        off.tsv
            .lines()
            .any(|l| l == format!("t\t{}\t{}\t5", gem.0, gem.1)),
        "scout reveals the gem cell as plain tiberium"
    );
    let on = observe_with(
        &checks,
        0,
        Extensions {
            terrain_gems: true,
            ..Extensions::default()
        },
    );
    assert!(
        on.tsv
            .lines()
            .any(|l| l == format!("t\t{}\t{}\t5\tgems", gem.0, gem.1)),
        "negotiated view marks the visible gem cell"
    );
    for line in on.tsv.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        if fields.first() == Some(&"t") && fields.get(4) == Some(&"gems") {
            assert_eq!(fields[3], "5", "gems only on tiberium cells");
            let cell = (
                fields[1].parse::<u16>().unwrap(),
                fields[2].parse::<u16>().unwrap(),
            );
            assert!(
                gem_cells.contains(&cell),
                "marked cell {cell:?} is a sim gem cell"
            );
        }
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn map_objects_mark_visible_trees_and_stay_off_unnegotiated() {
    use ra_arena_vera::{actions::Extensions, view::observe_with};
    let dir = game_dir(None).unwrap();
    let cfg = fixture();
    let mut game = launch(&dir, &cfg).unwrap();
    let owner = game.owners[0];
    let trees: Vec<((u16, u16), String)> = {
        let sim = game.scene.sim();
        let store = sim.terrain_objects();
        store
            .cell_index()
            .iter()
            .filter_map(|(&cell, &id)| {
                let o = store.get(id)?;
                o.is_live()
                    .then(|| (cell, sim.resolve(o.type_ref()).to_owned()))
            })
            .collect()
    };
    assert!(!trees.is_empty(), "fixture map has terrain objects");
    let rt = &mut game.scene.runtime;
    let mut seen = None;
    for (cell, name) in &trees {
        for (dx, dy) in [(1i16, 0i16), (0, 1), (-1, 0), (0, -1)] {
            let (x, y) = (
                cell.0.wrapping_add_signed(dx),
                cell.1.wrapping_add_signed(dy),
            );
            if rt
                .simulation
                .spawn_object_with_map_overlays("E1", owner, x, y, 0, &rt.resources.rules)
                .is_some()
            {
                seen = Some((*cell, name.clone()));
                break;
            }
        }
        if seen.is_some() {
            break;
        }
    }
    let ((x, y), name) = seen.expect("a scout fits beside some terrain object");
    for _ in 0..5 {
        rt.advance_frame(
            &[],
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
    }
    let sim = game.scene.sim();
    let rules = &game.scene.runtime.resources.rules;
    let checks = Checks { sim, rules, owner };
    let off = observe_with(&checks, 0, Extensions::default());
    assert!(
        !off.tsv.contains("\tobject\t") && !off.tsv.contains("\tgarrison\t"),
        "unnegotiated views carry no map-object marks"
    );
    let on = observe_with(
        &checks,
        0,
        Extensions {
            map_objects: true,
            ..Extensions::default()
        },
    );
    let prefix = format!("t\t{x}\t{y}\t");
    let intel = observe_with(&checks, 0, Extensions {
        terrain_intel: true, observations: true, map_objects: true, ..Extensions::default()
    });
    let live = intel.tsv.lines().find(|r| r.starts_with(&prefix)).unwrap();
    let flags: u32 = live.split_once("\tsite\t").unwrap().1.split('\t').next().unwrap().parse().unwrap();
    assert_ne!(flags & (1 << 10), 0, "{live}");
    for row in intel.tsv.lines().filter(|r| r.starts_with("t\t")) {
        let mut f = row.split('\t').skip(1);
        assert!(checks.visible_cell((f.next().unwrap().parse().unwrap(), f.next().unwrap().parse().unwrap())));
    }
    let row = on
        .tsv
        .lines()
        .find(|l| l.starts_with(&prefix))
        .expect("the scout sees the object cell");
    assert!(
        row.contains(&format!("\tobject\t{name}")),
        "visible terrain object is marked: {row}"
    );
}

// P5b retail fixtures: stock assets and effects; setup objects are placed
// directly. No test-only rules unless explicitly supplied through fixture_map.
mod extended {
    use super::*;
    use ra_arena_vera::{actions::Extensions, launch::Match, view::observe_with};
    use vera20k_core::sim::{
        intern::InternedId,
        runtime::SimRuntime,
        world::{SimFrameOutput, Simulation},
    };

    fn advance(
        rt: &mut SimRuntime,
        cfg: &MatchConfig,
        commands: &[CommandEnvelope],
    ) -> SimFrameOutput {
        rt.advance_frame(
            commands,
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap()
    }

    fn issue(
        rt: &mut SimRuntime,
        cfg: &MatchConfig,
        owner: InternedId,
        order: Order,
        ext: Extensions,
    ) -> Command {
        let checks = Checks {
            sim: &rt.simulation,
            rules: &rt.resources.rules,
            owner,
        };
        assert!(
            observe_with(&checks, 0, ext).offers(&order),
            "not offered: {order:?}"
        );
        let payload = checks
            .validate_with(&order, ext)
            .unwrap_or_else(|| panic!("validation refused {order:?}"));
        let tick = rt.simulation.session().tick() + 1;
        let frame = advance(
            rt,
            cfg,
            &[CommandEnvelope::new(owner, tick, payload.clone())],
        );
        assert!(
            frame.tick.executed_commands > 0,
            "engine did not execute {order:?}"
        );
        payload
    }

    fn wait(
        rt: &mut SimRuntime,
        cfg: &MatchConfig,
        max: usize,
        effect: &str,
        mut done: impl FnMut(&Simulation) -> bool,
    ) {
        for _ in 0..max {
            if done(&rt.simulation) {
                println!("{effect}: frame {}", rt.simulation.session().tick());
                return;
            }
            advance(rt, cfg, &[]);
        }
        assert!(done(&rt.simulation), "timed out waiting for {effect}");
    }

    fn fixture_map(cfg: &mut MatchConfig, extra: &str) -> Match {
        use vera20k_core::assets::asset_manager::{AssetManager, MediaArchiveMode};
        let dir = game_dir(None).unwrap();
        let assets = AssetManager::new(&dir, MediaArchiveMode::STOCK_DIGITAL).unwrap();
        let path = std::env::temp_dir().join(format!(
            "arena-p5b-effect-{}-{}.map",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut map = assets.resolve_ref(&cfg.map).unwrap().bytes.to_vec();
        map.extend(b"\r\n");
        map.extend(extra.bytes());
        fs::write(&path, map).unwrap();
        cfg.map = path.to_str().unwrap().to_owned();
        let result = launch(&dir, cfg);
        fs::remove_file(path).unwrap();
        result.unwrap()
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn v3_rocket_sight_and_click_admission() {
        let mut cfg = fixture();
        cfg.map = "PCOFDUNE.MAP".into();
        cfg.seed = 42;
        cfg.shroud = Some(true);
        cfg.fog_of_war = Some(true);
        let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let owner = game.owners[0];
        let rt = &mut game.scene.runtime;
        let id = rt.simulation.spawn_object_with_map_overlays(
            "V3", owner, 57, 81, 0, &rt.resources.rules).unwrap();
        for _ in 0..24 { advance(rt, &cfg, &[]); }
        let goal = (71,81);
        assert!(!rt.simulation.fog().is_cell_revealed(owner, goal.0, goal.1));
        assert!(rt.simulation.foot_cell_shroud_action(owner, id, goal, &rt.resources.rules).is_some());
        let ext = Extensions { map_knowledge: true, terrain_intel: true,
            observations: true, ..Default::default() };
        let click = Order::actor(Kind::FireGround, id, goal.0.into(), goal.1.into());
        let checks = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
        assert!(checks.validate(&click).is_none());
        assert!(checks.validate_with(&Order::actor(Kind::FireGround, id, 58, 81), ext).is_none());
        assert!(checks.validate_with(&Order::actor(Kind::FireGround, id, 80, 81), ext).is_none());
        let dark: Vec<_> = (50..85).flat_map(|x| (60..100).map(move |y| (x,y)))
            .filter(|&(x,y)| !rt.simulation.fog().is_cell_revealed(owner,x,y)).collect();
        issue(rt, &cfg, owner, click, ext);
        let mut flew = false;
        let mut sight = false;
        let mut revealed_in_flight = false;
        for _ in 0..240 {
            advance(rt, &cfg, &[]);
            let sim = &rt.simulation;
            for (rocket, e) in sim.entities().iter_sorted() {
                if e.owner() == owner && sim.resolve(e.type_ref()) == "V3ROCKET" && e.position.rx() > 62 {
                    flew = true;
                    sight |= sim.fog().source_sight(rocket, owner).is_some();
                }
            }
            if flew && sight {
                revealed_in_flight |= dark.iter().any(|&(x,y)| sim.fog().is_cell_revealed(owner,x,y)
                    && sim.fog().is_cell_visible(owner,x,y));
            }
        }
        assert!(flew && sight && revealed_in_flight, "rocket must reveal some previously dark ground");
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn black_ground_click_uses_building_and_foot_rules() {
        let mut cfg = fixture();
        cfg.map = "PCOFDUNE.MAP".into();
        cfg.seed = 42;
        cfg.shroud = Some(true);
        cfg.fog_of_war = Some(true);
        let mut game = fixture_map(&mut cfg, "[ATESLA]\r\nSight=1\r\nPowered=no\r\n");
        let owner = game.owners[0];
        let rt = &mut game.scene.runtime;
        let mut put = |name, x, y| rt.simulation.spawn_object_with_map_overlays(
            name, owner, x, y, 0, &rt.resources.rules).unwrap();
        let gun = put("ATESLA", 62, 81);
        let v3 = put("V3", 57, 81);
        let _power = put("GAPOWR", 55, 84);
        for _ in 0..16 { advance(rt, &cfg, &[]); }
        let ext = Extensions { map_knowledge: true, terrain_intel: true,
            observations: true, ..Default::default() };
        let c = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
        let shot = (65..=70).find_map(|x| {
            let o = Order::actor(Kind::TurretFire, gun, x, 81);
            let cell = o.cell().unwrap();
            (!c.sim.fog().is_cell_revealed(owner, cell.0, cell.1)
                && !c.visible_cell(cell) && c.validate_with(&o, ext).is_some()).then_some(o)
        }).expect("unexplored cell in cannon range");
        let cell = shot.cell().unwrap();
        assert!(c.sim.foot_cell_shroud_action(owner, v3, cell, c.rules).is_some());
        assert!(!c.actor_capabilities(v3, ext).contains(&Kind::TurretFire));
        assert!(c.validate_with(&Order::actor(Kind::ForceCell, v3, shot.arg1, shot.arg2), ext).is_none());
        let view = observe_with(&c, 0, ext);
        assert!(!view.tsv.lines().any(|l| l.starts_with(&format!("t\t{}\t{}\t",cell.0,cell.1))));
        issue(rt, &cfg, owner, shot, ext);
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn disguised_occupant_cannot_change_placement_or_terrain_delta() {
        use ra_arena_vera::view::{TerrainMemory, observe_delta};
        let mut cfg = fixture();
        let mut game = fixture_map(&mut cfg, "[GAPOWR]\r\nAdjacent=10\r\n[GACNST]\r\nSight=14\r\n");
        let owner = game.owners[0];
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        rt.simulation.spawn_object_at_height("GACNST", owner, x + 4, y + 2, 0, 0, &rt.resources.rules).unwrap();
        for _ in 0..16 { advance(rt, &cfg, &[]); }
        let ext = Extensions { observations: true, terrain_intel: true, placeable: true,
            map_objects: true, ..Default::default() };
        let mut memory = TerrainMemory::new();
        let project = |sim: &Simulation, memory: &mut TerrainMemory| {
            let c = Checks { sim, rules: &rt.resources.rules, owner };
            let view = observe_delta(&c, 0, ext, memory);
            assert!(!view.overflow);
            let keys = view.tsv.lines().find_map(|l| l.strip_prefix("I\tGAPOWR:building:")).unwrap();
            (keys.to_owned(), view.tsv.lines().filter(|l| l.starts_with("t\t") || l.starts_with("r\t")).count())
        };
        let (before, _) = project(&rt.simulation, &mut memory);
        let key = u32::from_str_radix(&before[..5], 16).unwrap();
        let (a,b) = ((key%512) as u16,(key/512) as u16);
        let spy = rt.simulation.spawn_object_with_map_overlays(
            "SPY", game.owners[1], a, b, 0, &rt.resources.rules).unwrap();
        assert!(rt.simulation.occupancy().contains_entity(a,b,spy));
        let c = Checks {sim:&rt.simulation, rules:&rt.resources.rules, owner};
        assert!(c.visible_cell((a,b)) && !observe_with(&c,0,ext).contacts.contains(&spy));
        let (after, changes) = project(&rt.simulation, &mut memory);
        assert_eq!(changes, 0);
        assert_eq!(before, after);

        // Positive control: a known occupant in the same foundation must
        // remove the origin, even though the spy did not.
        rt.simulation.spawn_object_with_map_overlays(
            "E1", owner, a + 1, b, 0, &rt.resources.rules).unwrap();
        let (occupied, _) = project(&rt.simulation, &mut memory);
        assert!(!occupied.as_bytes().chunks_exact(5).any(|k| k == &before.as_bytes()[..5]));
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn indexed_placement_and_receiver_refusal() {
        use ra_arena_vera::actions::factory;
        use vera20k_core::sim::{command::CommandRefusal, production::ProductionCategory::Building};
        let mut cfg = fixture();
        let mut game = fixture_map(&mut cfg, "[GAPOWR]\r\nCost=10\r\nAdjacent=10\r\n[GACNST]\r\nSight=14\r\n");
        let owner = game.owners[0];
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        rt.simulation.spawn_object_at_height("GACNST", owner, x + 4, y + 2, 0, 0, &rt.resources.rules).unwrap();
        let type_id = rt.simulation.interner().get("GAPOWR").unwrap();
        let tick = rt.simulation.session().tick() + 1;
        advance(rt, &cfg, &[CommandEnvelope::new(owner, tick, Command::QueueProduction { type_id })]);
        let before = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
        let early = observe_with(&before,
            0, Extensions { observations: true, placeable: true, ..Extensions::default() });
        assert!(early.tsv.contains("I\tGAPOWR:building:"));
        assert!(!early.orders.iter().any(|a| a.kind == Kind::Place));
        wait(rt, &cfg, 500, "ready building", |sim| {
            factory(sim, owner, Building).and_then(|f| f.complete_object()).is_some()
        });
        let checks = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
        let ext = Extensions { observations: true, placeable: true, ..Extensions::default() };
        let view = observe_with(&checks, 0, ext);
        let keys = view.tsv.lines().find_map(|r| r.strip_prefix("I\tGAPOWR:building:")).unwrap();
        let mut extra = None;
        for bytes in keys.as_bytes().chunks_exact(5) {
            let key = u32::from_str_radix(std::str::from_utf8(bytes).unwrap(), 16).unwrap();
            let cell = ((key % 512) as u16, (key / 512) as u16);
            let order = Order::product(Kind::Place, "GAPOWR", Building, cell);
            assert!(view.offers(&order) && checks.visible_cell(cell));
            let cmd = checks.validate(&order).unwrap();
            assert!(!view.orders.contains(&order), "duplicate indexed candidate");
            extra = Some(cmd);
        }
        let command = extra.expect("site outside legacy budget");
        assert!(!view.offers(&Order::product(Kind::Place, "GAPOWR", Building, (0, 0))));
        for expected in [None, Some(Err(CommandRefusal::NotReady))] {
            let cmd = CommandEnvelope::new(owner, rt.simulation.session().tick() + 1, command.clone());
            let mut got = None;
            rt.advance_frame(std::slice::from_ref(&cmd), cfg.tick_ms, TickLane::Ordinary,
                &mut FrameEffects::empty().with_arena_outcome(&mut |c, result| {
                    if c == &cmd { got = Some(result); }
                })).unwrap();
            assert_eq!(got, expected);
        }
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn boarding_requests_cover_pairs_beyond_candidate_budget() {
        let mut cfg = fixture();
        cfg.map = "XTsunami.MAP".into();
        cfg.stock_mode = Some(8);
        cfg.seed = 42;
        cfg.seats[0].country = 6;
        let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let owner = game.owners[0];
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        let mut spawn = |ty, dx, dy| rt.simulation.spawn_object_at_height(
            ty, owner, x + dx, y + dy, 0, 0, &rt.resources.rules
        ).unwrap();
        let ships = [spawn("SAPC", 2u16, 1u16), spawn("SAPC", 3, 1)];
        let troops: Vec<_> = (0u16..40).map(|i| spawn("E2", i % 8, 2 + i / 8)).collect();
        let checks = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
        let ext = Extensions { unit_state: true, observations: true, ..Default::default() };
        let view = observe_with(&checks, 0, ext);
        assert!(view.tsv.contains("\tcombat\t") && view.tsv.contains("\tground\t"));
        let old = observe(&checks, 0);
        let mut missing = None;
        for ship in ships {
            for &unit in &troops {
                let order = Order::actor(Kind::Board, unit, ship, 0);
                assert!(checks.validate_with(&order, ext).is_some() && view.offers(&order));
                if !view.orders.contains(&order) {
                    assert!(!old.offers(&order));
                    missing = Some(order);
                }
            }
        }
        assert!(!view.offers(&Order::actor(Kind::Board, troops[0], troops[1], 0)));
        assert!(!view.offers(&Order::actor(Kind::Board, ships[0], ships[0], 0)));
        let order = missing.expect("fixture exceeds transport budget");
        let (unit, ship) = (order.subject, order.arg1);
        issue(rt, &cfg, owner, order, ext);
        wait(rt, &cfg, 500, "uncatalogued passenger boards", |s| {
            s.entities().get(unit).unwrap().passenger_role().inside_transport_id() == Some(ship)
        });
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn naval_transport_reports_load_across_islands() {
        let mut cfg = fixture();
        cfg.map = "XTsunami.MAP".into();
        cfg.stock_mode = Some(8);
        cfg.seed = 42;
        cfg.seats[0].country = 6;
        cfg.superweapons = true;
        let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let owner = game.owners[0];
        let (x, y) = game.starts[0];
        let (tx, ty) = game.starts[1];
        let rt = &mut game.scene.runtime;
        let rules = &rt.resources.rules;
        let rider = rt.simulation.spawn_object_at_height("HTK", owner, x + 1, y + 1, 0, 0, rules).unwrap();
        let ship = rt.simulation.spawn_object_at_height("SAPC", owner, x + 2, y + 1, 0, 0, rules).unwrap();
        let ext = Extensions {
            unit_state: true,
            strategic_movement: true,
            map_knowledge: true,
            ..Default::default()
        };
        let check = |rt: &SimRuntime, loaded: bool| {
            let checks = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
            let view = observe_with(&checks, 0, ext);
            let row = view.tsv.lines().find(|l| l.starts_with(&format!("o\t{ship}\t"))).unwrap();
            let hold = checks.sim.entities().get(ship).unwrap().passenger_role().cargo().unwrap();
            assert_eq!(row.contains(&format!("\trider\t{rider}")), loaded);
            assert_eq!(hold.count(), u32::from(loaded));
            assert_eq!(hold.total_size() > 1, loaded);
            assert!(row.contains(&format!("\ttransport\t{}\t{}\t{}", hold.count(), hold.capacity(), hold.total_size())), "{row}");
            assert!(!observe(&checks, 0).tsv.contains("\ttransport\t"));
        };
        check(rt, false);
        issue(rt, &cfg, owner, Order::actor(Kind::Board, rider, ship, 0), ext);
        wait(rt, &cfg, 200, "vehicle boards", |s| {
            s.entities().get(rider).unwrap().passenger_role().inside_transport_id() == Some(ship)
        });
        check(rt, true);
        issue(rt, &cfg, owner, Order::actor(Kind::March, ship, (tx + 3).into(), (ty + 1).into()), ext);
        for _ in 0..100 {
            advance(rt, &cfg, &[]);
        }
        {
            let checks = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
            let moving = observe_with(&checks, 0, ext);
            let row = moving.tsv.lines().find(|l| l.starts_with(&format!("o\t{ship}\t"))).unwrap();
            assert!(row.contains(&format!("\tstate\tMove\t1\t{}\t{}\t", tx + 3, ty + 1)), "{row}");
        }
        wait(rt, &cfg, 1800, "reaches enemy island", |s| {
            let p = &s.entities().get(ship).unwrap().position;
            p.rx().abs_diff(tx) <= 5 && p.ry().abs_diff(ty) <= 5
        });
        check(rt, true);
        issue(rt, &cfg, owner, Order::actor(Kind::Unload, ship, 0, 0), ext);
        wait(rt, &cfg, 200, "vehicle lands", |s| {
            let unit = s.entities().get(rider).unwrap();
            unit.passenger_role().inside_transport_id().is_none()
                && unit.position.rx().abs_diff(tx) <= 7 && unit.position.ry().abs_diff(ty) <= 7
        });
        check(rt, false);
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn fog_projection_removes_passengers_until_unloaded() {
        let cfg = fixture();
        let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let [owner, viewer] = game.owners[..] else {
            unreachable!()
        };
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        let sim = &mut rt.simulation;
        let rules = &rt.resources.rules;
        let rider = sim
            .spawn_object_at_height("ENGINEER", owner, x + 1, y + 1, 0, 0, rules)
            .unwrap();
        let vehicle = sim
            .spawn_object_at_height("FV", owner, x + 2, y + 1, 0, 0, rules)
            .unwrap();
        sim.spawn_object_at_height("ENGINEER", viewer, x + 2, y + 2, 0, 0, rules)
            .unwrap();
        let check = |rt: &SimRuntime, outside: bool| {
            let checks = |owner| Checks {
                sim: &rt.simulation,
                rules: &rt.resources.rules,
                owner,
            };
            let ours = checks(owner);
            let theirs = checks(viewer);
            let ext = Extensions { unit_state: true, ..Default::default() };
            let own = observe_with(&ours, 0, ext);
            let other = observe_with(&theirs, 0, ext);
            assert!(other.contacts.contains(&vehicle));
            assert!(!other.tsv.contains("\ttransport\t") && !other.tsv.contains("\trider\t"));
            let contact = other.tsv.lines().find(|l| l.starts_with(&format!("e\t{vehicle}\t"))).unwrap();
            assert!(!contact.contains("\tstate\t"));
            assert!(own.tsv.contains(if outside { "\ttransport\t0\t1\t0" } else { "\ttransport\t1\t1\t1" }));
            assert_eq!(own.own.iter().any(|e| e.id == rider), outside);
            assert_eq!(other.contacts.contains(&rider), outside);
            if !outside {
                assert!(own.orders.iter().all(|o| o.subject != rider));
                assert!(
                    !other
                        .tsv
                        .lines()
                        .any(|row| row.starts_with(&format!("e\t{rider}\t")))
                );
            }
        };
        check(rt, true);
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::Board, rider, vehicle, 0),
            Extensions::default(),
        );
        wait(rt, &cfg, 200, "passenger enters", |s| {
            s.entities()
                .get(rider)
                .unwrap()
                .passenger_role()
                .inside_transport_id()
                == Some(vehicle)
        });
        check(rt, false);
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::Unload, vehicle, 0, 0),
            Extensions::default(),
        );
        wait(rt, &cfg, 200, "passenger returns", |s| {
            s.entities()
                .get(rider)
                .is_some_and(|e| ra_arena_vera::contacts::in_world(s, rider, e))
        });
        check(rt, true);
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn fog_projection_blocks_post_defeat_reveal() {
        use ra_arena_vera::view::{ExplorationMap, observe_map};
        let mut cfg = fixture();
        cfg.short_game = Some(true);
        cfg.mcv_redeploy = Some(false);
        cfg.fog_of_war = Some(false);
        let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let [viewer, other] = game.owners[..] else {
            unreachable!()
        };
        let rt = &mut game.scene.runtime;
        let (x, y) = game.starts[0];
        let map = ExplorationMap::capture(&rt.simulation);
        let project = |rt: &SimRuntime| {
            let checks = Checks {
                sim: &rt.simulation,
                rules: &rt.resources.rules,
                owner: viewer,
            };
            let v = observe_map(&checks, 0, Extensions::default(), None, &map);
            assert!(!v.overflow);
            (v.tsv, v.contacts)
        };
        let deploy = observe(
            &Checks {
                sim: &rt.simulation,
                rules: &rt.resources.rules,
                owner: viewer,
            },
            0,
        )
        .orders
        .into_iter()
        .find(|o| o.kind == Kind::Deploy)
        .unwrap();
        issue(rt, &cfg, viewer, deploy, Extensions::default());
        let sale = |rt: &SimRuntime| {
            observe(
                &Checks {
                    sim: &rt.simulation,
                    rules: &rt.resources.rules,
                    owner: viewer,
                },
                0,
            )
            .orders
            .into_iter()
            .find(|o| o.kind == Kind::Sell)
        };
        for _ in 0..120 {
            if sale(rt).is_some() {
                break;
            }
            advance(rt, &cfg, &[]);
        }
        let sell = sale(rt).expect("deployed yard available for sale");
        let contact = (y - 4..=y + 4)
            .flat_map(|yy| (x - 4..=x + 4).map(move |xx| (xx, yy)))
            .find_map(|(xx, yy)| {
                let checks = Checks {
                    sim: &rt.simulation,
                    rules: &rt.resources.rules,
                    owner: viewer,
                };
                if !checks.visible_cell((xx, yy)) {
                    return None;
                }
                rt.simulation.spawn_object_at_height(
                    "ENGINEER",
                    other,
                    xx,
                    yy,
                    0,
                    0,
                    &rt.resources.rules,
                )
            })
            .expect("visible free cell beside yard");
        let opening = project(rt);
        assert!(opening.1.contains(&contact) && opening.0.contains("\nm\t"));
        issue(rt, &cfg, viewer, sell, Extensions::default());
        wait(rt, &cfg, 240, "last yard sold", |s| {
            let h = s.houses().get(&viewer).unwrap();
            h.is_defeated() || h.has_lost()
        });
        let after = project(rt);
        assert!(after.0.contains("\tdefeated\town\n"));
        assert!(after.1.is_empty());
        assert!(
            !after
                .0
                .lines()
                .any(|row| matches!(row.split('\t').next(), Some("m" | "t" | "L" | "e" | "n")))
        );
        // Vary a world object only after the house has lost. The opponent
        // cannot use the observer map during the delayed outcome.
        rt.simulation
            .spawn_object_at_height("E1", other, x + 5, y + 1, 0, 0, &rt.resources.rules)
            .unwrap();
        assert_eq!(after, project(rt));
    }

    #[test]
    #[ignore = "requires retail YR assets and runtime/maps/YiKuaiDi.yrm (see docs/matches.md#地图)"]
    fn plot_spy_sat_controls_each_seats_terrain_contacts_and_target_orders() {
        let mut cfg = skirmish();
        cfg.map = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../runtime/maps/YiKuaiDi.yrm")
            .canonicalize()
            .expect("install the documented plot map")
            .to_str()
            .unwrap()
            .to_owned();
        cfg.native_ai_side = None;
        cfg.seats[1].start_waypoint = 4;
        cfg.fog_of_war = Some(false);
        cfg.mcv_redeploy = Some(true);
        cfg.short_game = Some(false);
        let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let [left, right] = game.owners[..] else {
            unreachable!()
        };
        assert_eq!(game.starts, [(32, 54), (68, 47)]);
        assert_eq!(
            game.scene.source.physical_identity().unwrap().1,
            "e5b375fd96078566ca689e3327f6419cbe2968637447531ee3089320803f4821"
        );
        let rt = &mut game.scene.runtime;
        let counts = |rt: &SimRuntime, owner| {
            let checks = Checks {
                sim: &rt.simulation,
                rules: &rt.resources.rules,
                owner,
            };
            let view = observe(&checks, 0);
            (
                view.tsv.lines().filter(|r| r.starts_with("t\t")).count(),
                view.enemies.len(),
            )
        };
        assert_eq!(counts(rt, left), (121, 0));
        assert_eq!(counts(rt, right), (121, 0));
        for owner in [left, right] {
            let mcv = observe(
                &Checks {
                    sim: &rt.simulation,
                    rules: &rt.resources.rules,
                    owner,
                },
                0,
            )
            .own
            .iter()
            .find(|e| e.code == "AMCV")
            .unwrap()
            .id;
            issue(
                rt,
                &cfg,
                owner,
                Order::actor(Kind::Deploy, mcv, 0, 0),
                Extensions::default(),
            );
        }
        wait(
            rt,
            &cfg,
            120,
            "both construction yards activate SpySat",
            |sim| {
                [left, right]
                    .into_iter()
                    .all(|owner| sim.houses()[&owner].spy_sat_active())
            },
        );
        let open = 3735; // YR bridge count on this exact map, including both half-cells per tile.
        assert_eq!(counts(rt, left), (open, 1));
        assert_eq!(counts(rt, right), (open, 1));
        let yards: Vec<_> = [left, right]
            .into_iter()
            .map(|owner| {
                observe(
                    &Checks {
                        sim: &rt.simulation,
                        rules: &rt.resources.rules,
                        owner,
                    },
                    0,
                )
                .own
                .iter()
                .find(|e| e.code == "GACNST")
                .unwrap()
                .id
            })
            .collect();
        let infantry = rt
            .simulation
            .spawn_object_with_map_overlays("E1", left, 30, 55, 0, &rt.resources.rules)
            .unwrap();
        let attack = Order::actor(Kind::Attack, infantry, yards[1], 0);
        let order_visible = |rt: &SimRuntime| {
            let checks = Checks {
                sim: &rt.simulation,
                rules: &rt.resources.rules,
                owner: left,
            };
            observe(&checks, 0).contacts.contains(&yards[1]) && checks.validate(&attack).is_some()
        };
        assert!(
            order_visible(rt),
            "revealed enemy yard should accept a legal distant attack"
        );
        for _ in 0..90 {
            advance(rt, &cfg, &[]);
        }
        // Repack through the same own-building candidate used by both SDKs.
        let repack = Order::actor(Kind::Undeploy, yards[0], 0, 0);
        let checks = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner: left };
        assert!(!observe(&checks, 0).offers(&repack));
        issue(rt, &cfg, left, repack, Extensions { undeploy: true, ..Extensions::default() });
        wait(
            rt,
            &cfg,
            120,
            "packing last SpySat yard resets only its owner's shroud",
            |sim| !sim.houses()[&left].spy_sat_active(),
        );
        assert!(counts(rt, left).0 < 500);
        assert_eq!(counts(rt, left).1, 0);
        assert!(!order_visible(rt));
        assert!(
            Checks {
                sim: &rt.simulation,
                rules: &rt.resources.rules,
                owner: left
            }
            .validate(&attack)
            .is_none()
        );
        assert_eq!(counts(rt, right).0, open);
        wait(rt, &cfg, 120, "repacked MCV enters play", |sim| {
            sim.entities()
                .values()
                .any(|e| e.owner() == left && sim.resolve(e.type_ref()) == "AMCV")
        });
        assert!(counts(rt, left).0 < 500);
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn object_movement_and_aircraft_rearm() {
        let cfg = fixture();
        let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let [owner, foe] = game.owners[..] else {
            unreachable!()
        };
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        let rules = &rt.resources.rules;
        let sim = &mut rt.simulation;
        let spawn = |sim: &mut Simulation, ty: &str, house, dx, dy| {
            sim.spawn_object_with_map_overlays(
                ty,
                house,
                x.checked_add_signed(dx).unwrap(),
                y.checked_add_signed(dy).unwrap(),
                0,
                rules,
            )
            .unwrap_or_else(|| panic!("spawn {ty}"))
        };
        let pad = spawn(sim, "AMRADR", owner, -6, 2);
        let plane = spawn(sim, "ORCA", owner, -3, -2);
        let mover = spawn(sim, "MTNK", owner, 2, 1);
        let marker = spawn(sim, "MTNK", owner, 3, 4);
        let enemy = spawn(sim, "NAPOWR", foe, 6, 0);
        let target = spawn(sim, "NAPOWR", foe, -2, 1);
        let start = (x + 2, y + 1);
        let ammo = |s: &Simulation| s.entities().get(plane).unwrap().ammo().unwrap().current();
        let full = ammo(sim);
        let snapshot = |rt: &SimRuntime| {
            let checks = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
            let view = observe_with(&checks, 0, Extensions { unit_state: true, ..Default::default() });
            let row = view.tsv.lines().find(|l| l.starts_with(&format!("o\t{plane}\t"))).unwrap();
            let state = row.split_once("\tstate\t").unwrap().1.split('\t').collect::<Vec<_>>();
            assert_eq!(state[4], ammo(&rt.simulation).to_string());
            assert_eq!(state[5], full.to_string());
            state[6] == "1"
        };
        let enemy_hp = sim.entities().health(enemy).unwrap().current();
        let ext = Extensions::default();
        let payload = issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::MoveTarget, mover, marker, 0),
            ext,
        );
        assert!(
            matches!(payload, Command::MoveToObject { target_id, .. } if target_id == marker)
                || matches!(payload, Command::Move { .. })
        );
        assert!(
            rt.simulation
                .entities()
                .get(mover)
                .unwrap()
                .navigation
                .nav_com()
                .is_some()
        );
        wait(rt, &cfg, 150, "object move changed position", |s| {
            let p = &s.entities().get(mover).unwrap().position;
            (p.rx(), p.ry()) != start
        });
        let payload = issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::AttackMoveTarget, mover, enemy, 0),
            ext,
        );
        assert!(
            matches!(payload, Command::AttackMove { target: Some(TargetKind::Entity(id)), .. } if id == enemy)
        );
        wait(rt, &cfg, 200, "object attack-move damaged target", |s| {
            s.entities()
                .health(enemy)
                .is_none_or(|h| h.current() < enemy_hp)
        });
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::Attack, plane, target, 0),
            ext,
        );
        wait(rt, &cfg, 450, "aircraft expended ammo", |s| ammo(s) < full);
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::Enter, plane, pad, 0),
            ext,
        );
        let mut servicing = false;
        for _ in 0..700 {
            if ammo(&rt.simulation) == full { break; }
            let a = rt.simulation.entities().get(plane).unwrap();
            if a.seldom.radio_contacts.contains(pad) && !servicing {
                servicing = snapshot(rt);
            }
            advance(rt, &cfg, &[]);
        }
        assert!(servicing, "airfield service must be observable before full ammo");
        assert!(!snapshot(rt));
        wait(rt, &cfg, 700, "aircraft docked and rearmed", |s| {
            let a = s.entities().get(plane).unwrap();
            ammo(s) == full && a.seldom.radio_contacts.contains(pad)
        });
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn guard_object_and_cell_write_posts() {
        let cfg = fixture();
        let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let [owner, foe] = game.owners[..] else {
            unreachable!()
        };
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        let rules = &rt.resources.rules;
        let sim = &mut rt.simulation;
        let actor = sim
            .spawn_object_with_map_overlays("E1", owner, x + 2, y + 1, 0, rules)
            .unwrap();
        let friendly = sim
            .spawn_object_with_map_overlays("GAPOWR", owner, x + 2, y + 4, 0, rules)
            .unwrap();
        let hostile = sim
            .spawn_object_with_map_overlays("NAPOWR", foe, x + 4, y + 1, 0, rules)
            .unwrap();
        let ext = Extensions::default();
        let checks = Checks { sim, rules, owner };
        assert!(
            checks
                .validate(&Order::actor(Kind::GuardTarget, actor, hostile, 0))
                .is_none()
        );
        assert!(
            matches!(issue(rt, &cfg, owner, Order::actor(Kind::GuardTarget, actor, friendly, 0), ext),
            Command::Guard { target: Some(TargetKind::Entity(id)), .. } if id == friendly)
        );
        let post = |s: &Simulation| s.entities().get(actor).unwrap().archive_target();
        assert_eq!(post(&rt.simulation), Some(TargetKind::Entity(friendly)));
        assert!(matches!(
            issue(
                rt,
                &cfg,
                owner,
                Order::actor(Kind::GuardCell, actor, (x + 1).into(), (y + 2).into()),
                ext
            ),
            Command::Guard {
                target: Some(TargetKind::Cell(..)),
                ..
            }
        ));
        assert_eq!(post(&rt.simulation), Some(TargetKind::Cell(x + 1, y + 2)));
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn manual_ivan_and_archive_flags() {
        let mut cfg = fixture();
        // The stock rules explicitly disallow manually detonating timed bombs.
        let mut game = fixture_map(&mut cfg, "[CombatDamage]\r\nCanDetonateTimeBomb=yes\r\n");
        let [owner, foe] = game.owners[..] else {
            unreachable!()
        };
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        let sim = &mut rt.simulation;
        let rules = &rt.resources.rules;
        let ivan = sim
            .spawn_object_with_map_overlays("IVAN", owner, x + 2, y + 1, 0, rules)
            .unwrap();
        let tank = sim
            .spawn_object_with_map_overlays("MTNK", owner, x + 4, y + 1, 0, rules)
            .unwrap();
        let building = sim
            .spawn_object_with_map_overlays("GAPOWR", owner, x + 3, y + 4, 0, rules)
            .unwrap();
        let ext = Extensions::default();
        let archive = Order::actor(Kind::SetArchive, building, tank, 0);
        let hp = sim.entities().health(tank).unwrap().current();
        let checks = Checks { sim, rules, owner };
        assert!(!observe(&checks, 0).offers(&archive));
        assert!(!observe(&checks, 0).offers(&Order::actor(Kind::PowerToggle, building, 0, 0)));
        assert!(checks.validate(&archive).is_none());
        issue(
            rt,
            &cfg,
            owner,
            archive,
            Extensions {
                set_archive: true,
                ..ext
            },
        );
        assert_eq!(
            rt.simulation
                .entities()
                .get(building)
                .unwrap()
                .archive_target(),
            Some(TargetKind::Entity(tank))
        );
        // Bomb planting uses the engine's shared attack event, not a state injection.
        let tick = rt.simulation.session().tick() + 1;
        advance(
            rt,
            &cfg,
            &[CommandEnvelope::new(
                owner,
                tick,
                Command::Attack {
                    attacker_id: ivan,
                    target_id: tank,
                },
            )],
        );
        wait(rt, &cfg, 120, "Ivan planted timed bomb", |s| {
            s.has_bomb(tank)
        });
        let detonate = Order::actor(Kind::Detonate, 0, tank, 0);
        assert!(
            Checks {
                sim: &rt.simulation,
                rules: &rt.resources.rules,
                owner: foe
            }
            .validate(&detonate)
            .is_none()
        );
        assert!(matches!(
            issue(rt, &cfg, owner, detonate, ext),
            Command::SynchronizedRecord { .. }
        ));
        assert!(
            rt.simulation
                .entities()
                .get(tank)
                .is_none_or(|_| !rt.simulation.has_bomb(tank))
                && rt
                    .simulation
                    .entities()
                    .health(tank)
                    .is_none_or(|h| h.current() < hp)
        );
        println!("Ivan manual detonation damaged carrier; archive flag was required");
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn stock_rules_do_not_activate_ares_orders() {
        check_stock_rules(false);
        check_stock_rules(true);
    }

    fn check_stock_rules(phobos_cost: bool) {
        use vera20k_core::sim::production::credits_for_owner;
        let mut cfg = fixture();
        cfg.superweapons = true;
        let mut extra = String::from("[General]\r\nTogglePowerAllowed=yes\r\n[GAWEAP]\r\nTogglePower=yes\r\n[AMRADR]\r\nPower=0\r\nSuperWeapon=SpyPlaneSpecial\r\n[SpyPlaneSpecial]\r\nRechargeTime=0.01\r\n");
        if phobos_cost {
            extra.push_str("Money.Amount=-500\r\n");
        }
        let mut game = fixture_map(&mut cfg, &extra);
        let owner = game.owners[0];
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        let rules = &rt.resources.rules;
        assert!(
            !rules.ares_form(),
            "standard Arena launch loads stock rules"
        );
        assert_eq!(
            rules.super_weapon("SpyPlaneSpecial").unwrap().money_amount,
            if phobos_cost { -500 } else { 0 }
        );
        let sim = &mut rt.simulation;
        let factory = sim
            .spawn_object_with_map_overlays("GAWEAP", owner, x - 5, y + 2, 0, rules)
            .unwrap();
        sim.spawn_object_with_map_overlays("AMRADR", owner, x + 2, y + 2, 0, rules)
            .unwrap();
        sim.spawn_object_with_map_overlays("GAPOWR", owner, x + 4, y - 2, 0, rules)
            .unwrap();
        for _ in 0..150 {
            advance(rt, &cfg, &[]);
        }
        let off = Extensions {
            superweapons: true,
            ..Extensions::default()
        };
        let on = Extensions {
            power_toggle: true,
            paid_superweapons: true,
            ..off
        };
        let power = Order::actor(Kind::PowerToggle, factory, 0, 0);
        let mut paid = Order::actor(Kind::SuperWeapon, 0, x.into(), y.into());
        paid.superweapon = Some("SpyPlaneSpecial".into());
        let checks = Checks {
            sim: &rt.simulation,
            rules: &rt.resources.rules,
            owner,
        };
        let disabled = observe_with(&checks, 0, off);
        assert!(!disabled.offers(&power));
        assert!(!observe_with(&checks, 0, on).offers(&power));
        assert!(
            checks.validate_with(&power, off).is_none()
                && checks.validate_with(&power, on).is_none()
        );
        assert!(
            rt.simulation
                .entities()
                .get(factory)
                .unwrap()
                .building_online()
        );
        let credits = |s: &Simulation| credits_for_owner(s, s.resolve(owner));
        let before = credits(&rt.simulation);
        if phobos_cost {
            // v0.4.9 recognizes Money.Amount without Ares. Arena has no
            // Phobos payment contract, even with the Ares extension enabled.
            assert!(checks.rules.phobos());
            for ext in [off, on] {
                assert!(!observe_with(&checks, 0, ext).offers(&paid));
                assert!(checks.validate_with(&paid, ext).is_none());
            }
            assert_eq!(credits(&rt.simulation), before);
            return;
        }
        issue(rt, &cfg, owner, paid, on);
        assert_eq!(credits(&rt.simulation), before);
        assert!(
            rt.simulation
                .entities()
                .values()
                .any(|e| e.owner() == owner && rt.simulation.resolve(e.type_ref()) == "SPYP")
        );
        println!("stock launch: power remains unavailable and the free launch is charged nothing");
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn authored_no_target_storm_launches_without_a_cell() {
        use vera20k_core::sim::superweapon::lightning_storm;
        let mut cfg = fixture();
        cfg.superweapons = true;
        // LightningStorm treats the empty cell as a request to choose a cell.
        // Change only the fixture's charging and sidebar click shape.
        let mut game = fixture_map(
            &mut cfg,
            "[GAWEAT]\r\nPower=0\r\n[LightningStormSpecial]\r\nRechargeTime=0.01\r\nAction=None\r\n",
        );
        let owner = game.owners[0];
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        rt.simulation
            .spawn_object_with_map_overlays("GAWEAT", owner, x - 4, y + 2, 0, &rt.resources.rules)
            .unwrap();
        for _ in 0..150 {
            advance(rt, &cfg, &[]);
        }
        let ext = Extensions {
            superweapons: true,
            ..Extensions::default()
        };
        let checks = Checks {
            sim: &rt.simulation,
            rules: &rt.resources.rules,
            owner,
        };
        assert!(
            checks
                .superweapon_options(ext)
                .contains(&("LightningStormSpecial", true))
        );
        let mut order = Order::actor(Kind::SuperWeapon, 0, x.into(), y.into());
        order.superweapon = Some("LightningStormSpecial".into());
        assert!(checks.visible_cell((x, y)));
        assert!(checks.validate_with(&order, ext).is_none());
        order.arg1 = 0;
        order.arg2 = 0;
        assert!(matches!(
            issue(rt, &cfg, owner, order, ext),
            Command::LaunchSuperWeapon {
                target_rx: 0,
                target_ry: 0,
                ..
            }
        ));
        wait(
            rt,
            &cfg,
            500,
            "no-target weather storm",
            |s| lightning_storm::raging(s.lightning_storm()),
        );
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn primary_factory_exit_and_rally_destination() {
        use ra_arena_vera::actions::factory;
        use vera20k_core::sim::production::ProductionCategory::Vehicle;
        let cfg = fixture();
        let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let [owner, _] = game.owners[..] else {
            unreachable!()
        };
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        let rules = &rt.resources.rules;
        let sim = &mut rt.simulation;
        let a = sim
            .spawn_object_with_map_overlays("GAWEAP", owner, x - 6, y + 1, 0, rules)
            .unwrap();
        let b = sim
            .spawn_object_with_map_overlays("GAWEAP", owner, x + 3, y + 3, 0, rules)
            .unwrap();
        sim.spawn_object_with_map_overlays("GAREFN", owner, x - 4, y - 4, 0, rules)
            .unwrap();
        sim.spawn_object_with_map_overlays("GAPOWR", owner, x + 1, y - 4, 0, rules)
            .unwrap();
        let ext = Extensions::default();
        let primary = [b, a]
            .into_iter()
            .find(|&id| vera20k_core::sim::production::can_select_factory_primary(sim.entities(), sim.interner(), sim.production(), rules, id))
            .unwrap();
        let alternative = if primary == a { b } else { a };
        let origin = |s: &Simulation, id| {
            let p = &s.entities().get(id).unwrap().position;
            (p.rx(), p.ry())
        };
        let pos = origin(sim, primary);
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::PrimaryFactory, primary, 0, 0),
            ext,
        );
        let desired = (pos.0, pos.1 - 3);
        let payload = issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::SetRally, primary, desired.0.into(), desired.1.into()),
            ext,
        );
        let Command::SetRally { rx, ry, .. } = payload else {
            panic!("expected rally command")
        };
        issue(
            rt,
            &cfg,
            owner,
            Order::product(Kind::Produce, "MTNK", Vehicle, (0, 0)),
            ext,
        );
        wait(rt, &cfg, 2000, "tank built", |s| {
            factory(s, owner, Vehicle)
                .and_then(|f| f.complete_object())
                .is_some()
        });
        let id = factory(&rt.simulation, owner, Vehicle)
            .unwrap()
            .complete_object()
            .unwrap()
            .entity_id
            .unwrap();
        let tick = rt.simulation.session().tick() + 1;
        advance(
            rt,
            &cfg,
            &[CommandEnvelope::new(
                owner,
                tick,
                Command::PlaceProducedMobile { category: Vehicle },
            )],
        );
        let exit = origin(&rt.simulation, id);
        let dist = |a: (u16, u16), b: (u16, u16)| a.0.abs_diff(b.0) + a.1.abs_diff(b.1);
        assert!(
            dist(exit, pos) < dist(exit, origin(&rt.simulation, alternative)),
            "vehicle exited at {exit:?}; chosen factory {pos:?}"
        );
        wait(rt, &cfg, 500, "produced tank reached rally cell", |s| {
            origin(s, id) == (rx, ry)
        });
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn own_superweapon_countdown() {
        let mut cfg = fixture();
        cfg.superweapons = true;
        let mut game = fixture_map(
            &mut cfg,
            "[NAIRON]\r\nPower=0\r\nSuperWeapon=IronCurtainSpecial\r\n\
             [IronCurtainSpecial]\r\nRechargeTime=0.10\r\n",
        );
        let [owner, foe] = game.owners[..] else {
            unreachable!()
        };
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        rt.simulation
            .spawn_object_with_map_overlays("NAIRON", owner, x - 4, y + 2, 0, &rt.resources.rules)
            .unwrap();
        let ext = Extensions {
            superweapons: true,
            ..Extensions::default()
        };
        let mut previous = None;
        let mut saw_countdown = false;
        for _ in 0..400 {
            advance(rt, &cfg, &[]);
            let checks = Checks {
                sim: &rt.simulation,
                rules: &rt.resources.rules,
                owner,
            };
            const TIMER: &str = "W\tIronCurtainSpecial\t";
            const OFFER: &str = "w\tIronCurtainSpecial\tcell\n";
            let view = ra_arena_vera::view::observe_with(&checks, 0, ext);
            if let Some(frames) = view.tsv.lines().find_map(|line| {
                line.strip_prefix(TIMER)?
                    .strip_prefix("charging\t")?
                    .parse::<i32>()
                    .ok()
            }).filter(|&frames| frames > 0) {
                assert!(!view.tsv.contains(OFFER));
                let opponent = Checks { owner: foe, ..checks };
                let hud = ra_arena_vera::view::observe_with(&opponent, 0,
                    Extensions { public_visuals: true, ..ext });
                assert!(hud.tsv.lines().any(|l| l.starts_with("S\t") &&
                    l.ends_with(&format!("\tIronCurtainSpecial\t{}", frames / 15))));
                assert!(!hud.tsv.contains(TIMER) && !hud.tsv.contains(OFFER));
                saw_countdown |= previous.is_some_and(|last| frames < last);
                previous = Some(frames);
            }
            if view.tsv.contains(OFFER) {
                assert!(saw_countdown, "no decreasing timer was visible while charging");
                assert!(view.tsv.contains("W\tIronCurtainSpecial\tready\t0\n"));
                assert!(!observe(&checks, 0).tsv.contains(TIMER));
                let opponent = Checks { owner: foe, ..checks };
                assert!(!ra_arena_vera::view::observe_with(&opponent, 0, ext).tsv.contains(TIMER));
                return;
            }
        }
        panic!("Iron Curtain never became available");
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn paradrop_visibility_and_room_switch() {
        for (code, satellite) in [("AmericanParaDropSpecial", false), ("ParaDropSpecial", true)] {
            let mut cfg = fixture();
            cfg.superweapons = false;
            cfg.fog_of_war = Some(true);
            let producer = if satellite { "CAAIRP" } else { "AMRADR" };
            let mut game = fixture_map(&mut cfg, &format!(
                "[{producer}]\r\nPower=0\r\n[{code}]\r\nRechargeTime=0.01\r\n\
                 [NAMISL]\r\nPower=0\r\n[NukeSpecial]\r\nRechargeTime=0.01\r\n"
            ));
            let owner = game.owners[0];
            let [(x, y), target] = game.starts[..] else { unreachable!() };
            let rt = &mut game.scene.runtime;
            let rules = &rt.resources.rules;
            let sim = &mut rt.simulation;
            sim.spawn_object_at_height(producer, owner, x - 4, y + 2, 0, 0, rules).unwrap();
            sim.spawn_object_at_height("NAMISL", owner, x + 4, y - 4, 0, 0, rules).unwrap();
            if satellite {
                sim.spawn_object_at_height("NANRCT", owner, x + 3, y + 1, 0, 0, rules).unwrap();
                sim.spawn_object_at_height("GASPYSAT", owner, x - 5, y - 3, 0, 0, rules).unwrap();
            }
            for _ in 0..150 { advance(rt, &cfg, &[]); }
            let checks = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
            assert!(!checks.visible_cell(target));
            assert_eq!(checks.sim.fog().is_cell_revealed(owner, target.0, target.1), satellite);
            let ext = ra_arena_vera::view_extensions(&cfg);
            let options = checks.superweapon_options(ext);
            assert!(options.contains(&(code, false)), "{code} engine grants: {options:?}");
            assert!(!options.iter().any(|(name, _)| *name == "NukeSpecial"));
            let mut order = Order::actor(Kind::SuperWeapon, 0, target.0.into(), target.1.into());
            order.superweapon = Some(code.into());
            let observed = observe_with(&checks, 0, ext);
            assert!(observed.offers(&order), "{code} missing in Arena despite grant: {options:?}");
            assert!(observed.tsv.contains(&format!("W\t{code}\tready\t0\n")));
            assert!(!observed.tsv.contains("NukeSpecial"));
            let mut denied = order.clone();
            denied.superweapon = Some("NukeSpecial".into());
            assert!(!observed.offers(&denied) && checks.validate_with(&denied, ext).is_none());
            assert!(matches!(issue(rt, &cfg, owner, order, ext), Command::LaunchSuperWeapon { .. }));
            wait(rt, &cfg, 1200, code, |s| s.entities().iter_sorted().any(|(id, e)| {
                e.owner() == owner && matches!(s.resolve(e.type_ref()), "E1" | "E2" | "INIT")
                    && ra_arena_vera::contacts::in_world(s, id, e)
            }));
        }
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn stock_superweapon_effects() {
        use vera20k_core::sim::superweapon::{invulnerability::is_invulnerable, lightning_storm};
        for (code, producer) in [
            ("NukeSpecial", "NAMISL"),
            ("LightningStormSpecial", "GAWEAT"),
            ("IronCurtainSpecial", "NAIRON"),
            ("ForceShieldSpecial", "GATECH"),
            ("PsychicDominatorSpecial", "YAPPET"),
            ("GeneticConverterSpecial", "YAGNTC"),
            ("ParaDropSpecial", "AMRADR"),
            ("AmericanParaDropSpecial", "AMRADR"),
            ("SpyPlaneSpecial", "NARADR"),
            ("PsychicRevealSpecial", "NAPSIS"),
        ] {
            let mut cfg = fixture();
            cfg.superweapons = true;
            // Test-only: pin the desired existing grant to the authentic
            // producer (including its silo/airstrip), remove drain, and
            // accelerate charging. Launch/target properties stay stock.
            let mut game = fixture_map(
                &mut cfg,
                &format!(
                    "[{producer}]\r\nPower=0\r\nSuperWeapon={code}\r\n[{code}]\r\nRechargeTime=0.01\r\n[GAGAP]\r\nPower=0\r\n"
                ),
            );
            let [owner, foe] = game.owners[..] else {
                unreachable!()
            };
            let (x, y) = game.starts[0];
            let rt = &mut game.scene.runtime;
            let rules = &rt.resources.rules;
            let sim = &mut rt.simulation;
            sim.spawn_object_with_map_overlays(producer, owner, x - 4, y + 2, 0, rules)
                .unwrap_or_else(|| panic!("spawn superweapon producer {producer}"));
            let shield = sim
                .spawn_object_with_map_overlays("GAPOWR", owner, x + 3, y + 2, 0, rules)
                .unwrap();
            let tank = sim
                .spawn_object_with_map_overlays("MTNK", owner, x + 3, y, 0, rules)
                .unwrap();
            let victim = sim
                .spawn_object_with_map_overlays("E1", foe, x + 6, y + 2, 0, rules)
                .unwrap();
            if code == "NukeSpecial" {
                sim.spawn_object_with_map_overlays("GAGAP", foe, x + 6, y + 3, 0, rules)
                    .expect("spawn hostile gap generator near the nuclear target");
            }
            let ext = Extensions {
                superweapons: true,
                ..Extensions::default()
            };
            for _ in 0..150 {
                advance(rt, &cfg, &[]);
            }
            let checks = Checks {
                sim: &rt.simulation,
                rules: &rt.resources.rules,
                owner,
            };
            let hp = checks
                .sim
                .entities()
                .health(victim)
                .expect("victim survived charge warmup")
                .current();
            let existing: std::collections::HashSet<_> =
                checks.sim.entities().keys_sorted().into_iter().collect();
            let options = checks.superweapon_options(ext);
            let no_target = options
                .iter()
                .find(|(name, _)| *name == code)
                .unwrap_or_else(|| panic!("missing {code}; {options:?}"))
                .1;
            let make = |(x, y): (u16, u16)| {
                let mut order = Order::actor(Kind::SuperWeapon, 0, x.into(), y.into());
                order.superweapon = Some(code.to_owned());
                order
            };
            let pick = match code {
                "IronCurtainSpecial" => (x + 3, y),
                "ForceShieldSpecial" => (x + 3, y + 2),
                "PsychicRevealSpecial" => (x + 7, y + 2),
                _ => (x + 6, y + 2),
            };
            let blind = (x + 11..x + 17)
                .flat_map(|xx| (y - 3..y + 7).map(move |yy| (xx, yy)))
                .find(|&(xx, yy)| {
                    checks.playfield(xx.into(), yy.into())
                        && !checks.sim.fog().is_cell_revealed(owner, xx, yy)
                        && xx.abs_diff(pick.0).max(yy.abs_diff(pick.1)) <= 8
                });
            assert!(
                !observe(&checks, 0).offers(&make(pick)),
                "disabled SW offered: {code}"
            );
            assert!(checks.validate_with(&make((511, 511)), ext).is_none());
            if code == "ForceShieldSpecial" {
                assert!(checks.validate_with(&make((x + 6, y + 2)), ext).is_none());
            }
            if code == "NukeSpecial" {
                let cell = blind.expect("nuclear targeting fixture needs a shrouded tile");
                assert!(!checks.visible_cell(cell));
                assert!(checks.sim.fog().arena_cell_has_hostile_gap(owner, pick.0, pick.1));
                assert!(!checks.visible_cell(pick));
                assert!(matches!(
                    checks.validate_with(&make(cell), ext),
                    Some(Command::LaunchSuperWeapon { .. })
                ));
            } else if let Some(cell) = blind {
                assert_eq!(
                    checks.validate_with(&make(cell), ext).is_some(),
                    !no_target && code != "ForceShieldSpecial",
                    "{code} targeting into shroud"
                );
            }
            let order = make(if no_target { (0, 0) } else { pick });
            assert!(matches!(
                issue(rt, &cfg, owner, order, ext),
                Command::LaunchSuperWeapon { .. }
            ));
            let protected = |s: &Simulation, id| {
                s.entities().get(id).is_some_and(|e| {
                    is_invulnerable(e.invulnerability(), s.session().binary_frame())
                })
            };
            let changed = |s: &Simulation| {
                s.entities()
                    .health(victim)
                    .is_none_or(|h| h.current() < hp)
            };
            let friendly_type = |s: &Simulation, ty| {
                s.entities()
                    .values()
                    .any(|e| e.owner() == owner && s.resolve(e.type_ref()) == ty)
            };
            match code {
                "IronCurtainSpecial" => wait(rt, &cfg, 3, code, |s| protected(s, tank)),
                "ForceShieldSpecial" => wait(rt, &cfg, 3, code, |s| protected(s, shield)),
                "LightningStormSpecial" => wait(rt, &cfg, 500, code, |s| lightning_storm::raging(s.lightning_storm())),
                "GeneticConverterSpecial" => wait(rt, &cfg, 350, code, |s| {
                    s.entities()
                        .values()
                        .any(|e| s.resolve(e.type_ref()) == "BRUTE")
                }),
                "PsychicDominatorSpecial" => wait(rt, &cfg, 700, code, |s| {
                    s.entities().get(victim).is_some_and(|e| e.owner() == owner)
                }),
                "NukeSpecial" => wait(rt, &cfg, 1800, code, changed),
                "SpyPlaneSpecial" => wait(rt, &cfg, 50, code, |s| friendly_type(s, "SPYP")),
                "PsychicRevealSpecial" => {
                    let (xx, yy) = blind.expect("fixture needs an adjacent shrouded tile");
                    wait(rt, &cfg, 20, code, |s| {
                        s.fog().is_cell_revealed(owner, xx, yy)
                    });
                }
                _ => wait(rt, &cfg, 900, code, |s| {
                    s.entities().iter_sorted().any(|(id, e)| {
                        !existing.contains(&e.stable_id())
                            && e.owner() == owner
                            && matches!(s.resolve(e.type_ref()), "E1" | "E2" | "INIT")
                            && ra_arena_vera::contacts::in_world(s, id, e)
                    })
                }),
            }
        }
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn grinder_rejects_brute_and_its_transport() {
        use vera20k_core::sim::{mission::MissionType, production::credits_for_owner};
        let mut cfg = fixture();
        let mut game = fixture_map(&mut cfg, "[YAGRND]\r\nPower=0\r\n");
        let owner = game.owners[0];
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        let mut spawn = |name, dx, dy| {
            rt.simulation
                .spawn_object_with_map_overlays(name, owner, x + dx, y + dy, 0, &rt.resources.rules)
                .unwrap()
        };
        let grinder = spawn("YAGRND", 5, 2);
        let brute = spawn("BRUTE", 1, 2);
        let transport = spawn("HTK", 2, 2);
        let ext = Extensions::default();
        let can_recycle = |rt: &SimRuntime, actor| {
            let checks = Checks {
                sim: &rt.simulation,
                rules: &rt.resources.rules,
                owner,
            };
            let order = Order::actor(Kind::Recycle, actor, grinder, 0);
            let valid = checks.validate(&order).is_some();
            assert_eq!(observe_with(&checks, 0, ext).offers(&order), valid);
            valid
        };
        assert!(!can_recycle(rt, brute));
        assert!(can_recycle(rt, transport));
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::Board, brute, transport, 0),
            ext,
        );
        let aboard = |sim: &Simulation| {
            sim.entities().get(brute).is_some_and(|unit| {
                unit.passenger_role().inside_transport_id() == Some(transport)
            })
        };
        wait(rt, &cfg, 180, "brute boards transport", aboard);
        assert!(!can_recycle(rt, transport));

        let money = |s: &Simulation| credits_for_owner(s, s.resolve(owner));
        let before = money(&rt.simulation);
        let tick = rt.simulation.session().tick() + 1;
        let raw = Command::clicked_mission(
            transport,
            MissionType::Eaten,
            TargetKind::Entity(grinder),
        );
        let mut frame = advance(rt, &cfg, &[CommandEnvelope::new(owner, tick, raw)]);
        assert_eq!(frame.take_admitted_commands().len(), 1);
        for _ in 0..120 {
            advance(rt, &cfg, &[]);
        }
        assert!(aboard(&rt.simulation));
        assert_eq!(money(&rt.simulation), before);
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn depot_reactor_grinder_and_slave_miner() {
        use vera20k_core::sim::production::credits_for_owner;
        let mut cfg = fixture();
        // Test-only: a clear repair target and convenient powered service buildings.
        let mut game = fixture_map(&mut cfg, "[GADEPT]\r\nPower=0\r\n[YAGRND]\r\nPower=0\r\n");
        let [owner, _] = game.owners[..] else {
            unreachable!()
        };
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        let rules = &rt.resources.rules;
        let sim = &mut rt.simulation;
        let spawn = |sim: &mut Simulation, ty, dx, dy| {
            sim.spawn_object_with_map_overlays(
                ty,
                owner,
                x.checked_add_signed(dx).unwrap(),
                y.checked_add_signed(dy).unwrap(),
                0,
                rules,
            )
            .unwrap_or_else(|| panic!("spawn {ty}"))
        };
        let depot = spawn(sim, "GADEPT", -6, 0);
        let tank = spawn(sim, "MTNK", -3, 1);
        let gun = spawn(sim, "MTNK", -2, 2);
        let reactor = spawn(sim, "YAPOWR", 2, 3);
        let gi = spawn(sim, "E1", 2, 2);
        let grinder = spawn(sim, "YAGRND", 4, 0);
        let fodder = spawn(sim, "E1", 3, 0);
        let miner = spawn(sim, "SMIN", -2, -4);
        let hp = |s: &Simulation| s.entities().health(tank).unwrap().current();
        let full = hp(sim);
        let ext = Extensions::default();
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::ForceTarget, gun, tank, 0),
            ext,
        );
        wait(rt, &cfg, 100, "tank damaged", |s| hp(s) < full);
        issue(rt, &cfg, owner, Order::actor(Kind::Stop, gun, 0, 0), ext);
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::Enter, tank, depot, 0),
            ext,
        );
        wait(rt, &cfg, 600, "depot repaired tank", |s| hp(s) == full);
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::Enter, gi, reactor, 0),
            ext,
        );
        wait(rt, &cfg, 250, "bio reactor absorbed infantry", |s| {
            s.entities()
                .get(reactor)
                .unwrap()
                .passenger_role()
                .cargo()
                .is_some_and(|c| c.passengers().contains(&gi))
        });
        let money = |s: &Simulation| credits_for_owner(s, s.resolve(owner));
        let before = money(&rt.simulation);
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::Recycle, fodder, grinder, 0),
            ext,
        );
        wait(
            rt,
            &cfg,
            250,
            "grinder recycled infantry and paid refund",
            |s| s.entities().get(fodder).is_none() && money(s) > before,
        );
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::Deploy, miner, 0, 0),
            ext,
        );
        wait(rt, &cfg, 250, "slave miner deployed into refinery", |s| {
            s.entities()
                .values()
                .any(|e| e.owner() == owner && s.resolve(e.type_ref()) == "YAREFN")
        });
    }

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn manual_cash_out_pays_partial_cargo() {
        use vera20k_core::sim::production::credits_for_owner;
        use vera20k_core::sim::{miner::ResourceType, tiberium::tiberium_cell_view};
        let cfg = fixture();
        let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let [owner, _] = game.owners[..] else {
            unreachable!()
        };
        let (x, y) = game.starts[0];
        let rt = &mut game.scene.runtime;
        let rules = &rt.resources.rules;
        // Find the nearest ore cell that has another ore cell on the stock
        // harvest-offer lattice (cardinal/diagonal offsets at distance 1, 3
        // or 5): the manual click must target a lattice cell, and the patch
        // nearest the start can be a single isolated chunk.
        const LATTICE: [(i32, i32); 24] = [
            (1, 0),
            (0, 1),
            (-1, 0),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
            (3, 0),
            (0, 3),
            (-3, 0),
            (0, -3),
            (3, 3),
            (3, -3),
            (-3, 3),
            (-3, -3),
            (5, 0),
            (0, 5),
            (-5, 0),
            (0, -5),
            (5, 5),
            (5, -5),
            (-5, 5),
            (-5, -5),
        ];
        let mut best: Option<((u16, u16), (u16, u16), i64)> = None;
        {
            let sim = &rt.simulation;
            let grid = sim.overlay_grid().expect("retail map has an overlay grid");
            let registry = rules.overlay_registry();
            let ore = |cell: (u16, u16)| {
                tiberium_cell_view(grid, registry, &rules.tiberium_types, cell)
                    .ok()
                    .flatten()
                    .is_some_and(|view| view.resource_type != ResourceType::Gem)
            };
            for (cx, cy, _) in grid.iter_occupied() {
                if !ore((cx, cy)) {
                    continue;
                }
                for (dx, dy) in LATTICE {
                    let (nx, ny) = (cx as i32 + dx, cy as i32 + dy);
                    if nx < 0 || ny < 0 || !ore((nx as u16, ny as u16)) {
                        continue;
                    }
                    let d = (cx as i64 - x as i64).pow(2) + (cy as i64 - y as i64).pow(2);
                    if best.is_none_or(|(_, _, bd)| d < bd) {
                        best = Some(((cx, cy), (nx as u16, ny as u16), d));
                    }
                }
            }
        }
        // `ore` is the click target on the lattice; `near` is one lattice
        // step away from it and the spawn request point.
        let (ore, near, _) = best.expect("retail map has a lattice-connected ore patch");
        let sim = &mut rt.simulation;
        // Power, a refinery between the start and the ore, and a war miner
        // parked a lattice step off the click target.
        sim.spawn_object_with_map_overlays("GAPOWR", owner, x + 2, y + 3, 0, rules)
            .expect("spawn power");
        let refinery = sim
            .spawn_object_with_map_overlays("GAREFN", owner, x - 4, y + 4, 0, rules)
            .expect("spawn refinery");
        let mut spawn: Option<u64> = sim
            .spawn_object_with_map_overlays("HARV", owner, near.0, near.1, 0, rules)
            .filter(|_| near != ore);
        if spawn.is_none() {
            for r in [1i32, 3, 5] {
                for (dx, dy) in LATTICE {
                    if dx.abs().max(dy.abs()) != r {
                        continue;
                    }
                    let (mx, my) = (ore.0 as i32 + dx, ore.1 as i32 + dy);
                    if mx < 0 || my < 0 {
                        continue;
                    }
                    if let Some(id) = sim.spawn_object_with_map_overlays(
                        "HARV", owner, mx as u16, my as u16, 0, rules,
                    ) {
                        spawn = Some(id);
                        break;
                    }
                }
                if spawn.is_some() {
                    break;
                }
            }
        }
        let miner = spawn.expect("spawn war miner beside the ore");
        // Spawns adjust to a free cell; confirm the click target is still on
        // the lattice measured from the position the miner actually occupies
        // (and not the cell underneath it), else pick the closest lattice ore.
        let miner_pos = {
            let entity = sim.entities().get(miner).expect("miner exists");
            (entity.position.rx(), entity.position.ry())
        };
        let _initial_ore = {
            let registry = rules.overlay_registry();
            let grid = sim.overlay_grid().expect("retail map has an overlay grid");
            let on_lattice = LATTICE.iter().any(|(dx, dy)| {
                miner_pos.0 as i32 + dx == ore.0 as i32 && miner_pos.1 as i32 + dy == ore.1 as i32
            });
            if on_lattice {
                ore
            } else {
                let mut target = ore;
                let mut best_d = i64::MAX;
                for (dx, dy) in LATTICE {
                    let (cx, cy) = (miner_pos.0 as i32 + dx, miner_pos.1 as i32 + dy);
                    if cx < 0 || cy < 0 {
                        continue;
                    }
                    let cell = (cx as u16, cy as u16);
                    let view = tiberium_cell_view(grid, registry, &rules.tiberium_types, cell)
                        .ok()
                        .flatten();
                    if let Some(view) = view {
                        if view.resource_type != ResourceType::Gem {
                            let d = (dx as i64).pow(2) + (dy as i64).pow(2);
                            if d < best_d {
                                best_d = d;
                                target = cell;
                            }
                        }
                    }
                }
                assert!(best_d < i64::MAX, "no lattice ore in reach of the miner");
                target
            }
        };
        for _ in 0..160 {
            advance(rt, &cfg, &[]);
        }
        let ext = Extensions {
            harvest_cargo: true,
            ..Extensions::default()
        };
        let cargo = |s: &Simulation| {
            s.entities()
                .get(miner)
                .and_then(|e| s.miner_of(e))
                .map_or(0, |m| m.cargo().len())
        };
        // An idle miner wanders off on its own, so the lattice arithmetic
        // above only decides where it starts. The click target itself is
        // whichever ore cell the view offers the harvester right now — by
        // construction the offered row is the exact legal manual click.
        let ore = {
            let checks = Checks {
                sim: &rt.simulation,
                rules: &rt.resources.rules,
                owner,
            };
            let mut offered = observe_with(&checks, 0, ext)
                .orders
                .iter()
                .filter(|o| o.kind == Kind::Harvest && o.subject == miner)
                .map(|o| (o.arg1 as u16, o.arg2 as u16))
                .collect::<Vec<_>>();
            assert!(
                !offered.is_empty(),
                "the view offers the parked miner at least one harvest click"
            );
            offered.sort_unstable();
            offered[0]
        };
        issue(
            rt,
            &cfg,
            owner,
            Order::actor(Kind::Harvest, miner, ore.0.into(), ore.1.into()),
            ext,
        );
        wait(rt, &cfg, 1200, "war miner bites at least five bales", |s| {
            cargo(s) >= 5
        });
        // While the hull is still far from full, the manual cash-out must be
        // the same legal enter the stock UI offers over a home refinery.
        assert!(
            cargo(&rt.simulation) < 40,
            "fixture wants a partial hull, not a full one"
        );
        let partial = cargo(&rt.simulation);
        let checks = Checks {
            sim: &rt.simulation,
            rules: &rt.resources.rules,
            owner,
        };
        let enter = Order::actor(Kind::Enter, miner, refinery, 0);
        let view = observe_with(&checks, 0, ext);
        assert!(view.offers(&enter), "manual enter is not offered");
        assert!(checks.validate_with(&enter, ext).is_some());
        // The same own-unit row carries the visible bale count the decision
        // logic needs instead of guessing.
        let row = view
            .tsv
            .lines()
            .find(|l| l.starts_with(&format!("o\t{miner}\t")))
            .expect("miner has an own row");
        assert!(
            row.ends_with(&format!("cargo\t{partial}")),
            "own row carries bale count: {row}"
        );
        let money = |s: &Simulation| credits_for_owner(s, s.resolve(owner));
        let before = money(&rt.simulation);
        let tick = rt.simulation.session().tick() + 1;
        let payload = checks.validate_with(&enter, ext).unwrap();
        assert!(
            advance(rt, &cfg, &[CommandEnvelope::new(owner, tick, payload)])
                .tick
                .executed_commands
                > 0,
            "manual enter did not execute"
        );
        // The deposit lands with a partial hull: proof this is the manual
        // cash-out, not an automatic full-load return.
        wait(rt, &cfg, 2400, "partial cargo deposited", |s| {
            cargo(s) == 0 && money(s) > before
        });
        let paid = money(&rt.simulation) - before;
        println!(
            "manual cash-out: {} bales paid {paid} credits, hull far below capacity",
            partial
        );
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn extended_movement_offers_and_batch_effects() {
    use vera20k_core::sim::mission::MissionType;
    let cfg = fixture();
    let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
    let [owner, foe] = game.owners[..] else {
        unreachable!()
    };
    let (x, y) = game.starts[0];
    let runtime = &mut game.scene.runtime;
    let rules = &runtime.resources.rules;
    let sim = &mut runtime.simulation;
    let tank = sim
        .spawn_object_at_height("MTNK", owner, x + 2, y + 1, 0, 0, rules)
        .unwrap();
    let guard = sim
        .spawn_object_at_height("E1", owner, x + 1, y + 2, 0, 0, rules)
        .unwrap();
    let scatter = sim
        .spawn_object_at_height("E1", owner, x - 5, y + 2, 0, 0, rules)
        .unwrap();
    let hostile = sim
        .spawn_object_at_height("MTNK", foe, x + 3, y + 2, 0, 0, rules)
        .unwrap();
    let scout = sim
        .spawn_object_at_height("MTNK", owner, x - 5, y, 0, 0, rules)
        .unwrap();
    let origin = (x + 2, y + 1);
    let checks = Checks { sim, rules, owner };
    let view = observe(&checks, 0);
    let far = Checks::nearby_cells(sim.entities().get(scout).unwrap())
        .find(|&(xx, yy)| {
            origin.0.abs_diff(xx).max(origin.1.abs_diff(yy)) > 5
                && checks
                    .validate(&Order::actor(Kind::Move, tank, xx.into(), yy.into()))
                    .is_some()
        })
        .expect("scout reveals a legal move over five cells away");
    let mv = Order::actor(Kind::Move, tank, far.0.into(), far.1.into());
    assert!(view.offers(&mv) && !view.orders.contains(&mv));
    let (fx, fy) = game.starts[1];
    assert!(
        checks
            .validate(&Order::actor(Kind::Move, tank, fx.into(), fy.into()))
            .is_none()
    );
    assert!(
        checks
            .validate(&Order::actor(Kind::GuardTarget, guard, hostile, 0))
            .is_none()
    );
    assert!(
        checks
            .validate(&Order::actor(Kind::GuardTarget, guard, tank, 0))
            .is_some()
    );
    assert!(
        matches!(checks.validate(&Order::actor(Kind::AttackMoveTarget, tank, hostile, 0)), Some(Command::AttackMove { target: Some(TargetKind::Entity(id)), .. }) if id == hostile)
    );
    let batch = [
        mv,
        Order::actor(Kind::Guard, guard, 0, 0),
        Order::actor(Kind::Scatter, scatter, 0, 0),
    ];
    let batch = batch
        .iter()
        .map(|o| {
            assert!(view.offers(o));
            CommandEnvelope::new(owner, 1, checks.validate(o).unwrap())
        })
        .collect::<Vec<_>>();
    let mut tick = runtime
        .advance_frame(
            &batch,
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
    let admitted = tick.take_admitted_commands();
    assert!(matches!(
        admitted.as_slice(),
        [
            CommandEnvelope {
                payload: Command::Move { .. },
                ..
            },
            CommandEnvelope {
                payload: Command::Guard { .. },
                ..
            },
            CommandEnvelope {
                payload: Command::Scatter { .. },
                ..
            }
        ]
    ));
    let sim = &runtime.simulation;
    let guarded = sim.entities().get(guard).unwrap();
    assert_eq!(
        guarded.archive_target(),
        Some(TargetKind::Cell(x + 1, y + 2))
    );
    assert!(matches!(
        sim.entities().mission(guard).unwrap().effective().known(),
        Some(MissionType::AreaGuard | MissionType::Guard)
    ));
    let checks = Checks {
        sim,
        rules: &runtime.resources.rules,
        owner,
    };
    assert!(
        sim.entities()
            .get(tank)
            .unwrap()
            .navigation
            .nav_com()
            .is_some(),
        "far move set a destination"
    );
    let stop = Order::actor(Kind::Stop, tank, 0, 0);
    assert!(observe(&checks, 0).offers(&stop));
    let order = CommandEnvelope::new(
        owner,
        sim.session().tick() + 1,
        checks.validate(&stop).unwrap(),
    );
    runtime
        .advance_frame(
            &[order],
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
    // Native IDLE clears the destination immediately; the Move mission can
    // retain its enum until its next AI dispatch.
    assert!(
        runtime
            .simulation
            .entities()
            .get(tank)
            .unwrap()
            .navigation
            .nav_com()
            .is_none()
    );
    let mut scattered = false;
    for _ in 0..60 {
        let p = &runtime.simulation.entities().get(scatter).unwrap().position;
        if (p.rx(), p.ry()) != (x - 5, y + 2) {
            scattered = true;
            break;
        }
        runtime
            .advance_frame(
                &[],
                cfg.tick_ms,
                TickLane::Ordinary,
                &mut FrameEffects::empty(),
            )
            .unwrap();
    }
    assert!(scattered, "scatter moved the infantry to another cell");
    println!(
        "extended movement: far={far:?}, fog rejected, area guard set, stop cleared move, three same-frame envelopes admitted in order"
    );
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn extended_factory_commands_change_archives_and_primary() {
    use vera20k_core::sim::production;
    let cfg = fixture();
    let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
    let [owner, foe] = game.owners[..] else {
        unreachable!()
    };
    let (x, y) = game.starts[0];
    let rt = &mut game.scene.runtime;
    let rules = &rt.resources.rules;
    let a = rt
        .simulation
        .spawn_object_at_height("GAWEAP", owner, x - 4, y + 1, 0, 0, rules)
        .unwrap();
    let b = rt
        .simulation
        .spawn_object_at_height("GAWEAP", owner, x + 1, y + 3, 0, 0, rules)
        .unwrap();
    let issue = |rt: &mut vera20k_core::sim::runtime::SimRuntime, order: Order| {
        let checks = Checks {
            sim: &rt.simulation,
            rules: &rt.resources.rules,
            owner,
        };
        assert!(observe(&checks, 0).offers(&order), "not offered {order:?}");
        let cmd = CommandEnvelope::new(
            owner,
            checks.sim.session().tick() + 1,
            checks.validate(&order).expect("valid fixture order"),
        );
        assert!(
            Checks {
                owner: foe,
                ..checks
            }
            .validate(&order)
            .is_none()
        );
        let mut tick = rt
            .advance_frame(
                &[cmd],
                cfg.tick_ms,
                TickLane::Ordinary,
                &mut FrameEffects::empty(),
            )
            .unwrap();
        assert_eq!(tick.take_admitted_commands().len(), 1);
    };
    let rally = Order::actor(Kind::SetRally, a, (x - 1).into(), y.into());
    // Bypass the host filter. The simulation must reject a stale issuer too.
    let command = Checks {
        sim: &rt.simulation,
        rules: &rt.resources.rules,
        owner,
    }
    .validate(&rally)
    .unwrap();
    let stale = CommandEnvelope::new(foe, rt.simulation.session().tick() + 1, command);
    let mut tick = rt
        .advance_frame(
            &[stale],
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
    // The replay records the admitted envelope even when execution refuses it.
    assert_eq!(tick.take_admitted_commands().len(), 1);
    assert!(rt.simulation.entities().get(a).unwrap().archive_target().is_none());
    issue(rt, rally);
    assert!(matches!(
        rt.simulation.entities().get(a).unwrap().archive_target(),
        Some(TargetKind::Cell(..))
    ));
    let find_nonprimary = |rt: &vera20k_core::sim::runtime::SimRuntime| {
        [a, b]
            .into_iter()
            .find(|&id| {
                production::can_select_factory_primary(rt.simulation.entities(), rt.simulation.interner(), rt.simulation.production(), &rt.resources.rules, id)
            })
            .unwrap()
    };
    let f = find_nonprimary(rt);
    issue(rt, Order::actor(Kind::PrimaryFactory, f, 0, 0));
    assert!(!production::can_select_factory_primary(
        rt.simulation.entities(), rt.simulation.interner(), rt.simulation.production(),
        &rt.resources.rules,
        f
    ));
    let other = find_nonprimary(rt);
    assert_ne!(other, f);
    issue(rt, Order::actor(Kind::PrimaryFactory, other, 0, 0));
    assert!(production::can_select_factory_primary(
        rt.simulation.entities(), rt.simulation.interner(), rt.simulation.production(),
        &rt.resources.rules,
        f
    ));
    println!("factory effects: archive cell set and primary switched {f} → {other}");
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn extended_building_entries_and_c4() {
    use vera20k_core::sim::{runtime::SimRuntime, world::Simulation};
    let cfg = fixture();
    let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
    let [owner, foe] = game.owners[..] else {
        unreachable!()
    };
    let (x, y) = game.starts[0];
    let rt = &mut game.scene.runtime;
    let rules = &rt.resources.rules;
    let sim = &mut rt.simulation;
    let garrison = sim
        .spawn_object_at_height("CASTL03", "Neutral", x - 5, y, 0, 0, rules)
        .unwrap();
    let gi = sim
        .spawn_object_at_height("E1", owner, x - 5, y - 1, 0, 0, rules)
        .unwrap();
    let reactor = sim
        .spawn_object_at_height("NATBNK", owner, x + 1, y + 3, 0, 0, rules)
        .unwrap();
    let tank = sim
        .spawn_object_at_height("MTNK", owner, x + 1, y + 2, 0, 0, rules)
        .unwrap();
    let tanya = sim
        .spawn_object_at_height("TANY", owner, x + 4, y, 0, 0, rules)
        .unwrap();
    let target = sim
        .spawn_object_at_height("NAPOWR", foe, x + 5, y + 1, 0, 0, rules)
        .unwrap();
    let issue = |rt: &mut SimRuntime, kind, actor, target| {
        let checks = Checks {
            sim: &rt.simulation,
            rules: &rt.resources.rules,
            owner,
        };
        let order = Order::actor(kind, actor, target, 0);
        assert!(observe(&checks, 0).offers(&order), "missing {order:?}");
        let cmd = CommandEnvelope::new(
            owner,
            checks.sim.session().tick() + 1,
            checks
                .validate(&order)
                .unwrap_or_else(|| panic!("illegal {order:?}")),
        );
        rt.advance_frame(
            &[cmd],
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
    };
    let until = |rt: &mut SimRuntime, what, effect: &dyn Fn(&Simulation) -> bool| {
        for _ in 0..900 {
            if effect(&rt.simulation) {
                println!("{what} at {}", rt.simulation.session().tick());
                return;
            }
            rt.advance_frame(
                &[],
                cfg.tick_ms,
                TickLane::Ordinary,
                &mut FrameEffects::empty(),
            )
            .unwrap();
        }
        assert!(effect(&rt.simulation), "no effect: {what}");
    };
    issue(rt, Kind::Garrison, gi, garrison);
    until(rt, "GI occupied building", &|s| {
        !s.entities()
            .get(garrison)
            .unwrap()
            .passenger_role()
            .occupants()
            .is_empty()
    });
    issue(rt, Kind::Enter, tank, reactor);
    until(rt, "tank entered bunker", &|s| {
        s.entities().get(reactor).unwrap().bunker.occupant() == Some(tank)
    });
    issue(rt, Kind::Unload, reactor, 0);
    until(rt, "tank ejected", &|s| {
        s.entities()
            .get(reactor)
            .unwrap()
            .bunker
            .occupant()
            .is_none()
    });
    issue(rt, Kind::PlantC4, tanya, target);
    until(rt, "C4 destroyed building", &|s| {
        !s.entities().is_alive(target)
    });
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn extended_simple_and_deploy_fire_units() {
    let cfg = fixture();
    let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
    let [owner, _] = game.owners[..] else {
        unreachable!()
    };
    let (x, y) = game.starts[0];
    let rt = &mut game.scene.runtime;
    let rules = &rt.resources.rules;
    let sim = &mut rt.simulation;
    let siege = sim
        .spawn_object_at_height("SCHP", owner, x - 3, y + 1, 0, 0, rules)
        .unwrap();
    let drone = sim
        .spawn_object_at_height("CAOS", owner, x + 2, y + 1, 0, 0, rules)
        .unwrap();
    let checks = Checks { sim, rules, owner };
    let view = observe(&checks, 0);
    let mut batch = Vec::new();
    for actor in [siege, drone] {
        let order = Order::actor(Kind::Deploy, actor, 0, 0);
        assert!(view.offers(&order));
        let cmd = checks.validate(&order).unwrap();
        assert!(matches!(cmd, Command::DeployMcv { entity_id } if entity_id == actor));
        batch.push(CommandEnvelope::new(owner, 1, cmd));
    }
    rt.advance_frame(
        &batch,
        cfg.tick_ms,
        TickLane::Ordinary,
        &mut FrameEffects::empty(),
    )
    .unwrap();
    let mut drone_unload = false;
    for _ in 0..200 {
        let sim = &rt.simulation;
        drone_unload |= sim
            .entities()
            .mission(drone)
            .unwrap()
            .effective()
            .known()
            == Some(vera20k_core::sim::mission::MissionType::Unload);
        if drone_unload && sim.entities().get(siege).unwrap().is_fully_deployed() {
            println!(
                "simple deploy switched Siege Chopper mode; Chaos Drone entered its deploy-fire mission"
            );
            return;
        }
        rt.advance_frame(
            &[],
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
    }
    panic!("expected siege deployed and drone unload; drone unload={drone_unload}");
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn extended_owned_wall_sale() {
    let cfg = fixture();
    let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
    let [owner, foe] = game.owners[..] else {
        unreachable!()
    };
    let (x, y) = game.starts[0];
    let rt = &mut game.scene.runtime;
    let rules = &rt.resources.rules;
    let sim = &mut rt.simulation;
    let cell = (x + 2, y + 1);
    sim.spawn_object_with_map_overlays("GAWALL", owner, cell.0, cell.1, 0, rules)
        .unwrap();
    let wall = sim.overlay_grid().unwrap().cell(cell.0, cell.1);
    assert_eq!(wall.wall_owner, Some(owner));
    assert!(wall.overlay_id.is_some());
    let order = Order::actor(Kind::SellWall, 0, cell.0.into(), cell.1.into());
    let checks = Checks { owner, rules, sim };
    assert!(observe(&checks, 0).offers(&order));
    assert!(
        Checks {
            owner: foe,
            ..checks
        }
        .validate(&order)
        .is_none()
    );
    let command = CommandEnvelope::new(owner, 1, checks.validate(&order).unwrap());
    rt.advance_frame(
        &[command],
        cfg.tick_ms,
        TickLane::Ordinary,
        &mut FrameEffects::empty(),
    )
    .unwrap();
    assert!(
        rt.simulation
            .overlay_grid()
            .unwrap()
            .cell(cell.0, cell.1)
            .overlay_id
            .is_none()
    );
    println!("owned wall sold at {cell:?}");
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn extended_stock_chronosphere_transaction() {
    use ra_arena_vera::{actions::Extensions, view::observe_with};
    use vera20k_core::{
        assets::asset_manager::{AssetManager, MediaArchiveMode},
        sim::runtime::SimRuntime,
    };
    let retail = game_dir(None).unwrap();
    let mut cfg = fixture();
    let assets = AssetManager::new(&retail, MediaArchiveMode::STOCK_DIGITAL).unwrap();
    let path = std::env::temp_dir().join(format!("arena-p5b-sw-{}.map", std::process::id()));
    let mut map = assets.resolve_ref(&cfg.map).unwrap().bytes.to_vec();
    // Test-only rules: short recharge, independent of the user's game files.
    map.extend(b"\r\n[GACSPH]\r\nPower=0\r\n[ChronoSphereSpecial]\r\nRechargeTime=0.01\r\n");
    fs::write(&path, map).unwrap();
    cfg.map = path.to_str().unwrap().to_owned();
    cfg.superweapons = true;
    let game = launch(&retail, &cfg);
    fs::remove_file(&path).unwrap();
    let mut game = game.unwrap();
    let [owner, _] = game.owners[..] else {
        unreachable!()
    };
    let (x, y) = game.starts[0];
    let rt = &mut game.scene.runtime;
    let rules = &rt.resources.rules;
    let sim = &mut rt.simulation;
    for (ty, dx, dy) in [("GACSPH", -4i16, 2i16), ("GAPOWR", 3, 2)] {
        sim.spawn_object_at_height(
            ty,
            owner,
            x.checked_add_signed(dx).unwrap(),
            y.checked_add_signed(dy).unwrap(),
            0,
            0,
            rules,
        )
        .unwrap_or_else(|| panic!("fixture could not spawn {ty}"));
    }
    let tank = sim
        .spawn_object_at_height("MTNK", owner, x, y + 3, 0, 0, rules)
        .unwrap();
    let step = |rt: &mut SimRuntime, commands: &[CommandEnvelope]| {
        rt.advance_frame(
            commands,
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap()
    };
    let ext = Extensions {
        superweapons: true,
        ..Extensions::default()
    };
    for _ in 0..150 {
        step(rt, &[]);
    }
    let issue = |rt: &mut SimRuntime, code: &str, cell: (u16, u16), ext| {
        let checks = Checks {
            sim: &rt.simulation,
            rules: &rt.resources.rules,
            owner,
        };
        let mut order = Order::actor(Kind::SuperWeapon, 0, cell.0.into(), cell.1.into());
        order.superweapon = Some(code.into());
        assert!(
            observe_with(&checks, 0, ext).offers(&order),
            "missing {code}; offers={:?}",
            checks.superweapon_options(ext)
        );
        let command = checks
            .validate_with(&order, ext)
            .unwrap_or_else(|| panic!("invalid {code} at {cell:?}"));
        let issued = CommandEnvelope::new(owner, checks.sim.session().tick() + 1, command);
        let mut tick = step(rt, &[issued]);
        assert_eq!(
            tick.take_admitted_commands().len(),
            1,
            "engine refused {code}"
        );
        println!(
            "{code} admitted at frame {}",
            rt.simulation.session().tick()
        );
    };
    let source = (x, y + 3);
    issue(rt, "ChronoSphereSpecial", source, ext);
    let source_id = rt.simulation.interner().get("ChronoSphereSpecial").unwrap();
    assert_eq!(
        rt.simulation
            .arena_confirmed_chrono_source(owner, source_id),
        Some(source)
    );
    let pending = Extensions {
        chrono: Some((source_id, source)),
        ..ext
    };
    let checks = Checks {
        sim: &rt.simulation,
        rules: &rt.resources.rules,
        owner,
    };
    let mut retry = Order::actor(Kind::SuperWeapon, 0, source.0.into(), source.1.into());
    retry.superweapon = Some("ChronoSphereSpecial".into());
    assert!(!observe_with(&checks, 0, pending).offers(&retry));
    assert!(checks.validate_with(&retry, pending).is_none());
    let dest = (x + 3, y + 2);
    let mut warp = Order::actor(Kind::SuperWeapon, 0, dest.0.into(), dest.1.into());
    warp.superweapon = Some("ChronoWarpSpecial".into());
    assert!(checks.validate_with(&warp, ext).is_none());
    issue(rt, "ChronoWarpSpecial", dest, pending);
    assert_eq!(
        rt.simulation
            .arena_confirmed_chrono_source(owner, source_id),
        None
    );
    for _ in 0..180 {
        step(rt, &[]);
    }
    let p = &rt.simulation.entities().get(tank).unwrap().position;
    let landed = (p.rx(), p.ry());
    // The clicked cell is occupied by GAPOWR; the teleport locomotor
    // resolves the landing onto a neighboring cell, not inside the building.
    assert_ne!(landed, source);
    assert!(
        landed.0.abs_diff(dest.0).max(landed.1.abs_diff(dest.1)) <= 1,
        "stock Chronosphere landed at {landed:?}, away from destination {dest:?}"
    );
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn arena_startup_flags_have_independent_hashes() {
    let retail = game_dir(None).unwrap();
    let cfg = fixture();
    let mut game = launch(&retail, &cfg).unwrap();
    let original = game.scene.runtime.simulation.state_hash();
    let mut hashes = std::collections::HashSet::new();
    for mask in 0u8..8 {
        let sim = &mut game.scene.runtime.simulation;
        sim.set_arena_effect_rules(mask & 1 != 0);
        sim.set_arena_no_brute_recycle(mask & 2 != 0);
        sim.set_arena_defense(mask & 4 != 0);
        let hash = sim.state_hash();
        assert!(hashes.insert(hash), "startup flags alias at mask {mask}");
        assert_eq!(hash == original, mask == 3, "unexpected host defaults");
    }
    let fresh = launch(&retail, &cfg).unwrap();
    assert_eq!(fresh.scene.runtime.simulation.state_hash(), original);
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn arena_queries_are_mirrored_and_do_not_change_frame_zero() {
    let retail = game_dir(None).unwrap();
    let mut game = launch(&retail, &fixture()).unwrap();
    let rules = &game.scene.runtime.resources.rules;
    let sim = &mut game.scene.runtime.simulation;
    let mut participants = Vec::new();
    for (i, (&owner, &(x, y))) in game.owners.iter().zip(&game.starts).enumerate() {
        let foe = game.owners[1 - i];
        let spawn = |sim: &mut vera20k_core::sim::world::Simulation, ty, house, dx, dy| {
            sim.spawn_object_at_height(ty, house, x + dx, y + dy, 0, 0, rules)
                .unwrap()
        };
        let engineer = spawn(sim, "ENGINEER", owner, 1, 2);
        let carrier = spawn(sim, "FV", owner, 2, 2);
        let tank = spawn(sim, "MTNK", owner, 3, 2);
        let enemy = spawn(sim, "MTNK", foe, 4, 2);
        participants.push((owner, foe, engineer, carrier, tank, enemy));
    }
    let hash = sim.state_hash();
    let dummy = sim.effective_shared_cell_dummy().snapshot();
    for (owner, foe, engineer, carrier, tank, enemy) in participants {
        let query = |house, actor, target, force| {
            sim.arena_action_for(house, actor, TargetKind::Entity(target), force, rules)
        };
        assert_eq!(query(owner, engineer, carrier, false), ArenaAction::Board);
        assert_eq!(query(foe, engineer, carrier, false), ArenaAction::None);
        assert_eq!(
            query(owner, tank, enemy, false),
            ArenaAction::Attack { temporal: false }
        );
        assert_eq!(query(owner, tank, carrier, false), ArenaAction::None);
        assert_eq!(
            query(owner, tank, carrier, true),
            ArenaAction::Attack { temporal: false }
        );
        let p = &sim.entities().get(tank).unwrap().position;
        let moves = [(0isize, 1isize), (0, 2), (1, 1), (1, 2)]
            .into_iter()
            .any(|(dx, dy)| {
                let x = (p.rx() as isize + dx) as u16;
                let y = (p.ry() as isize + dy) as u16;
                sim.arena_action_for(owner, tank, TargetKind::Cell(x, y), false, rules)
                    == ArenaAction::Move
            });
        assert!(moves, "each seat can order a move on nearby clear ground");
    }
    assert_eq!(sim.state_hash(), hash);
    assert_eq!(sim.effective_shared_cell_dummy().snapshot(), dummy);
    for &owner in &game.owners {
        let checks = Checks { sim, rules, owner };
        let view = observe(&checks, 0);
        assert!(!view.tsv.is_empty());
    }
    assert_eq!(
        sim.state_hash(),
        hash,
        "offering orders must not affect recorded state"
    );
    assert_eq!(sim.effective_shared_cell_dummy().snapshot(), dummy);
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn arena_spy_arrival_rechecks_current_owner() {
    let retail = game_dir(None).unwrap();
    let cfg = fixture();
    for (flip, neutral) in [(false, false), (true, false), (false, true)] {
        let mut game = launch(&retail, &cfg).unwrap();
        let [owner, enemy] = game.owners[..] else {
            unreachable!()
        };
        let (x, y) = game.starts[0];
        let runtime = &mut game.scene.runtime;
        let rules = &runtime.resources.rules;
        let sim = &mut runtime.simulation;
        let spy = sim
            .spawn_object_at_height("SPY", owner, x - 8, y, 0, 0, rules)
            .unwrap();
        let plant = sim
            .spawn_object_at_height("NAPOWR", enemy, x - 1, y + 2, 0, 0, rules)
            .unwrap();
        assert_eq!(
            sim.arena_action_for(owner, spy, TargetKind::Entity(plant), false, rules),
            ArenaAction::Infiltrate
        );
        let mut orders = vec![CommandEnvelope::new(
            owner,
            1,
            Command::CaptureBuilding {
                engineer_id: spy,
                target_building_id: plant,
            },
        )];
        if flip {
            let engineer = sim
                .spawn_object_at_height("ENGINEER", owner, x - 2, y + 2, 0, 0, rules)
                .unwrap();
            orders.push(CommandEnvelope::new(
                owner,
                1,
                Command::CaptureBuilding {
                    engineer_id: engineer,
                    target_building_id: plant,
                },
            ));
        }
        runtime
            .advance_frame(
                &orders,
                cfg.tick_ms,
                TickLane::Ordinary,
                &mut FrameEffects::empty(),
            )
            .unwrap();
        assert!(runtime.simulation.entities().get(spy).is_some());
        if neutral {
            assert!(runtime.simulation.make_house_multiplay_passive(enemy));
        }
        for _ in 0..500 {
            runtime
                .advance_frame(
                    &[],
                    cfg.tick_ms,
                    TickLane::Ordinary,
                    &mut FrameEffects::empty(),
                )
                .unwrap();
        }
        let sim = &runtime.simulation;
        assert_eq!(
            sim.entities().get(plant).unwrap().owner(),
            if flip { owner } else { enemy }
        );
        assert_eq!(sim.entities().get(spy).is_some(), flip || neutral);
        let blacked_out = sim
            .power_states()
            .get(&enemy)
            .is_some_and(|s| s.blackout_remaining(sim.session().binary_frame()) > 0);
        assert_eq!(blacked_out, !flip && !neutral);
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn production_pause_is_offered_for_the_head_only() {
    let retail = game_dir(None).unwrap();
    let cfg = fixture();
    let mut game = launch(&retail, &cfg).unwrap();
    let owner = game.owners[0];
    let (x, y) = game.starts[0];
    let runtime = &mut game.scene.runtime;
    let sim = &mut runtime.simulation;
    let rules = &runtime.resources.rules;
    sim.spawn_object_at_height("GACNST", owner, x + 4, y + 2, 0, 0, rules)
        .unwrap();
    let code = sim.interner().get("GAPOWR").unwrap();
    let lane = vera20k_core::sim::production::ProductionCategory::Building;
    fn advance(
        runtime: &mut vera20k_core::sim::runtime::SimRuntime,
        owner: vera20k_core::sim::intern::InternedId,
        command: Command,
        tick_ms: u32,
    ) {
        let tick = runtime.simulation.session().tick() + 1;
        runtime
            .advance_frame(
                &[CommandEnvelope::new(owner, tick, command)],
                tick_ms,
                TickLane::Ordinary,
                &mut FrameEffects::empty(),
            )
            .unwrap();
    }
    advance(
        runtime,
        owner,
        Command::QueueProduction { type_id: code },
        cfg.tick_ms,
    );
    for kind in [Kind::Hold, Kind::Resume] {
        let checks = Checks {
            sim: &runtime.simulation,
            rules: &runtime.resources.rules,
            owner,
        };
        assert!(
            checks
                .validate(&Order::product(kind, "GAPILE", lane, (0, 0)))
                .is_none()
        );
        let order = Order::product(kind, "GAPOWR", lane, (0, 0));
        assert!(observe(&checks, 0).orders.contains(&order));
        advance(
            runtime,
            owner,
            checks.validate(&order).unwrap(),
            cfg.tick_ms,
        );
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn capture_board_ifv_repair_unload_and_sale_take_effect() {
    let retail = game_dir(None).unwrap();
    let cfg = fixture();
    let mut game = launch(&retail, &cfg).unwrap();
    let owner = game.owners[0];
    let (x, y) = game.starts[0];
    let runtime = &mut game.scene.runtime;
    let rules = &runtime.resources.rules;
    let sim = &mut runtime.simulation;
    let oil = sim
        .spawn_object_at_height("CAOILD", "Neutral", x - 4, y + 1, 0, 0, rules)
        .unwrap();
    let captor = sim
        .spawn_object_at_height("ENGINEER", owner, x - 4, y, 0, 0, rules)
        .unwrap();
    let rider = sim
        .spawn_object_at_height("ENGINEER", owner, x + 1, y + 1, 0, 0, rules)
        .unwrap();
    let ifv = sim
        .spawn_object_at_height("FV", owner, x + 2, y + 1, 0, 0, rules)
        .unwrap();
    let firer = sim
        .spawn_object_at_height("MTNK", owner, x + 3, y + 1, 0, 0, rules)
        .unwrap();
    let tank = sim
        .spawn_object_at_height("MTNK", owner, x + 3, y + 3, 0, 0, rules)
        .unwrap();

    let issue = |rt: &mut vera20k_core::sim::runtime::SimRuntime, order: Order| {
        let sim = &rt.simulation;
        let checks = Checks {
            sim,
            rules: &rt.resources.rules,
            owner,
        };
        assert!(
            observe(&checks, 0).orders.contains(&order),
            "missing offer {order:?}"
        );
        let command = checks.validate(&order).unwrap();
        let tick = sim.session().tick() + 1;
        rt.advance_frame(
            &[CommandEnvelope::new(owner, tick, command)],
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
    };
    let until = |rt: &mut vera20k_core::sim::runtime::SimRuntime,
                 limit,
                 test: &dyn Fn(&vera20k_core::sim::world::Simulation) -> bool,
                 why| {
        for _ in 0..limit {
            if test(&rt.simulation) {
                return;
            }
            rt.advance_frame(
                &[],
                cfg.tick_ms,
                TickLane::Ordinary,
                &mut FrameEffects::empty(),
            )
            .unwrap();
        }
        assert!(test(&rt.simulation), "{why}");
    };
    issue(runtime, Order::actor(Kind::Capture, captor, oil, 0));
    until(
        runtime,
        200,
        &|sim| sim.entities().get(oil).unwrap().owner() == owner,
        "oil must change owner",
    );
    issue(runtime, Order::actor(Kind::Board, rider, ifv, 0));
    until(
        runtime,
        200,
        &|sim| {
            sim.entities()
                .get(rider)
                .unwrap()
                .passenger_role()
                .inside_transport_id()
                == Some(ifv)
        },
        "engineer must be aboard",
    );
    let hp = |sim: &vera20k_core::sim::world::Simulation| {
        sim.entities().health(tank).unwrap().current()
    };
    let full = hp(&runtime.simulation);
    issue(runtime, Order::actor(Kind::ForceTarget, firer, tank, 0));
    until(
        runtime,
        90,
        &|sim| hp(sim) < full,
        "friendly Ctrl attack must deal damage",
    );
    let tick = runtime.simulation.session().tick() + 1;
    runtime
        .advance_frame(
            &[CommandEnvelope::new(
                owner,
                tick,
                Command::Stop { entity_id: firer },
            )],
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
    let damaged = hp(&runtime.simulation);
    issue(runtime, Order::actor(Kind::RepairVehicle, ifv, tank, 0));
    until(
        runtime,
        180,
        &|sim| hp(sim) > damaged,
        "repair weapon must restore HP",
    );
    issue(runtime, Order::actor(Kind::Unload, ifv, 0, 0));
    until(
        runtime,
        200,
        &|sim| {
            sim.entities()
                .get(rider)
                .unwrap()
                .passenger_role()
                .inside_transport_id()
                .is_none()
        },
        "engineer must be back on the map",
    );
    let building = runtime
        .simulation
        .spawn_object_at_height(
            "GAPOWR",
            owner,
            x + 5,
            y + 1,
            0,
            0,
            &runtime.resources.rules,
        )
        .unwrap();
    issue(runtime, Order::actor(Kind::Sell, building, 0, 0));
    let checks = Checks {
        sim: &runtime.simulation,
        rules: &runtime.resources.rules,
        owner,
    };
    for kind in [Kind::Sell, Kind::Repair] {
        assert!(
            checks
                .validate(&Order::actor(kind, building, 0, 0))
                .is_none()
        );
    }
    assert!(
        checks
            .validate(&Order::actor(Kind::ForceTarget, firer, building, 0))
            .is_none()
    );
    until(
        runtime,
        180,
        &|sim| sim.entities().get(building).is_none(),
        "sale must remove the building",
    );
}

struct ReplayFile(PathBuf);

impl ReplayFile {
    fn new() -> Self {
        Self::with_extension("json")
    }

    fn with_extension(extension: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        Self(
            std::env::temp_dir().join(format!("arena-{}-{unique}.{extension}", std::process::id())),
        )
    }
}

impl Drop for ReplayFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn contact_detection_uses_sensor_disguise_and_gap_state() {
    use ra_arena_vera::contacts::visible_contact;
    use vera20k_core::assets::asset_manager::{AssetManager, MediaArchiveMode};
    use vera20k_core::sim::mission::MissionType;

    let retail = game_dir(None).unwrap();
    let map = ReplayFile::with_extension("map");
    let assets = AssetManager::new(&retail, MediaArchiveMode::STOCK_DIGITAL).unwrap();
    let mut bytes = assets.resolve_ref("XMP02T2.MAP").unwrap().bytes.to_vec();
    bytes.extend_from_slice(b"\n[HTNK]\nCloakable=yes\n[MTNK]\nSensorsSight=0\n[FV]\nSensorsSight=12\n[GAGAP]\nGapRadiusInCells=9\n");
    fs::write(&map.0, bytes).unwrap();
    let mut cfg = fixture();
    cfg.map = map.0.to_str().unwrap().to_owned();
    let mut game = launch(&retail, &cfg).unwrap();
    let [viewer, enemy] = game.owners[..] else {
        unreachable!()
    };
    let (x, y) = game.starts[0];
    let (ex, ey) = game.starts[1];
    let runtime = &mut game.scene.runtime;
    let rules = &runtime.resources.rules;
    let sim = &mut runtime.simulation;
    let observer = sim
        .spawn_object_at_height("MTNK", viewer, x - 4, y - 2, 0, 0, rules)
        .unwrap();
    let cloak = sim
        .spawn_object_at_height("HTNK", enemy, x - 4, y - 3, 0, 0, rules)
        .unwrap();
    let mirage = sim
        .spawn_object_at_height("MGTK", enemy, x - 4, y, 0, 0, rules)
        .unwrap();
    let spy = sim
        .spawn_object_at_height("SPY", enemy, x - 4, y - 4, 0, 0, rules)
        .unwrap();
    let infantry = sim
        .spawn_object_at_height("E1", viewer, x - 5, y - 4, 0, 0, rules)
        .unwrap();
    let command = |id, owner, payload| CommandEnvelope::new(owner, id, payload);
    let quiet = |id, entity_id, owner| {
        command(
            id,
            owner,
            Command::MegaMission {
                entity_id,
                mission: MissionType::Sleep,
                target: None,
                destination: None,
            },
        )
    };
    let mut first = [
        quiet(1, observer, viewer),
        quiet(1, infantry, viewer),
        quiet(1, cloak, enemy),
        quiet(1, mirage, enemy),
        command(
            1,
            enemy,
            Command::Attack {
                attacker_id: spy,
                target_id: infantry,
            },
        ),
    ]
    .to_vec();
    for _ in 0..200 {
        runtime
            .advance_frame(
                &first,
                cfg.tick_ms,
                TickLane::Ordinary,
                &mut FrameEffects::empty(),
            )
            .unwrap();
        first.clear();
    }
    let rules = &runtime.resources.rules;
    let sim = &mut runtime.simulation;
    for id in [cloak, mirage, spy] {
        let e = sim.entities().get(id).unwrap();
        assert!(
            sim.fog()
                .is_cell_visible(viewer, e.position.rx(), e.position.ry()),
            "{id} should be in sight"
        );
        assert!(
            visible_contact(sim, rules, viewer, id).is_none(),
            "{} ({id}) exposed through cloak/disguise: cloak={:?}, disguise={:?}, sensed={}, detected={}",
            sim.resolve(e.type_ref()),
            e.cloak().map(|c| c.is_fully_cloaked()),
            e.disguise_state().map(|d| d.is_disguised()),
            sim.fog().senses_object_for_house(viewer, e),
            sim.fog()
                .detects_disguise_for_house(viewer, e.position.rx(), e.position.ry()),
        );
    }
    assert!(
        sim.entities()
            .get(cloak)
            .unwrap()
            .cloak()
            .unwrap()
            .is_fully_cloaked()
    );
    for id in [mirage, spy] {
        assert!(
            sim.entities()
                .get(id)
                .unwrap()
                .disguise_state()
                .unwrap()
                .is_disguised()
        );
    }
    let _sensor = sim
        .spawn_object_at_height("FV", viewer, x - 3, y - 4, 0, 0, rules)
        .unwrap();
    assert!(visible_contact(sim, rules, viewer, cloak).is_some());
    for id in [mirage, spy] {
        assert!(visible_contact(sim, rules, viewer, id).is_none());
    }
    let gap = sim
        .spawn_object_at_height("GAGAP", enemy, x - 6, y - 6, 0, 0, rules)
        .unwrap();
    for _ in 0..32 {
        runtime
            .advance_frame(
                &[],
                cfg.tick_ms,
                TickLane::Ordinary,
                &mut FrameEffects::empty(),
            )
            .unwrap();
    }
    runtime
        .simulation
        .spawn_object_at_height(
            "NANRCT",
            enemy,
            ex + 3,
            ey + 1,
            0,
            0,
            &runtime.resources.rules,
        )
        .unwrap();
    for _ in 0..32 {
        runtime
            .advance_frame(
                &[],
                cfg.tick_ms,
                TickLane::Ordinary,
                &mut FrameEffects::empty(),
            )
            .unwrap();
    }
    let sim = &runtime.simulation;
    assert_eq!(
        sim.building_operational_state(gap, &runtime.resources.rules),
        Some(true)
    );
    let e = sim.entities().get(cloak).unwrap();
    assert!(sim.fog().senses_object_for_house(viewer, e));
    assert!(
        sim.fog()
            .is_cell_visible(viewer, e.position.rx(), e.position.ry())
    );
    assert!(
        sim.fog()
            .arena_cell_has_hostile_gap(viewer, e.position.rx(), e.position.ry())
    );
    assert!(visible_contact(sim, &runtime.resources.rules, viewer, cloak).is_none());
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn building_contact_requires_anchor_not_just_a_visible_foundation_edge() {
    use ra_arena_vera::contacts::visible_contact;
    use vera20k_core::assets::asset_manager::{AssetManager, MediaArchiveMode};

    let retail = game_dir(None).unwrap();
    let map = ReplayFile::with_extension("map");
    let assets = AssetManager::new(&retail, MediaArchiveMode::STOCK_DIGITAL).unwrap();
    let mut bytes = assets.resolve_ref("XMP02T2.MAP").unwrap().bytes.to_vec();
    bytes.extend_from_slice(b"\n[AMCV]\nSight=1\n[E1]\nSight=5\n");
    fs::write(&map.0, bytes).unwrap();
    let mut cfg = fixture();
    cfg.map = map.0.to_str().unwrap().to_owned();
    let mut game = launch(&retail, &cfg).unwrap();
    let [viewer, enemy] = game.owners[..] else {
        unreachable!()
    };
    let (x, y) = game.starts[0];
    let rules = &game.scene.runtime.resources.rules;
    let sim = &mut game.scene.runtime.simulation;
    let building = sim
        .spawn_object_at_height("GACNST", enemy, x - 5, y - 3, 0, 0, rules)
        .unwrap();
    let target = sim.entities().get(building).unwrap();
    let anchor = (target.position.rx(), target.position.ry());
    let ty = vera20k_core::sim::world::entity_object_type(sim.interner(), target, rules).unwrap();
    let any_visible_edge = ty
        .foundation
        .cell_offsets()
        .filter(|&(dx, dy)| (dx, dy) != (0, 0))
        .any(|(dx, dy)| {
            sim.fog().is_cell_visible(
                viewer,
                anchor.0.checked_add_signed(dx).unwrap(),
                anchor.1.checked_add_signed(dy).unwrap(),
            )
        });
    assert!(any_visible_edge && !sim.fog().is_cell_visible(viewer, anchor.0, anchor.1));
    assert!(visible_contact(sim, rules, viewer, building).is_none());
    sim.spawn_object_at_height("E1", viewer, anchor.0 - 1, anchor.1, 0, 0, rules)
        .unwrap();
    assert!(
        sim.fog().is_cell_visible(viewer, anchor.0, anchor.1),
        "spotter must reveal the anchor"
    );
    assert!(visible_contact(sim, rules, viewer, building).is_some());
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn player_roster_is_negotiated_and_keeps_fog() {
    use ra_arena_vera::{actions::Extensions, view::observe_with};
    let mut cfg = fixture();
    cfg.seats[1].name = "対戦相手%".into();
    let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
    let [owner, rival] = [game.owners[0], game.owners[1]];
    let hidden = game.scene.sim().entities().iter_sorted()
        .find(|(_, e)| e.owner() == rival).unwrap().0;
    let rt = &mut game.scene.runtime;
    let (x, y) = game.starts[0];
    let visible = (1..=6).find_map(|d| rt.simulation.spawn_object_with_map_overlays(
        "E1", rival, x + d, y, 0, &rt.resources.rules)).expect("spawn a visible enemy");
    for _ in 0..4 {
        rt.advance_frame(&[], cfg.tick_ms, TickLane::Ordinary, &mut FrameEffects::empty()).unwrap();
    }
    let checks = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
    let legacy = observe(&checks, 0);
    let ext = Extensions { player_roster: true, ..Extensions::default() };
    let stdio = observe_with(&checks, 0, ext);
    assert_eq!(stdio.contacts, legacy.contacts);
    assert!(!stdio.contacts.contains(&hidden));
    assert!(stdio.contacts.contains(&visible));
    assert!(!legacy.tsv.contains("\nP\t") && !legacy.tsv.contains("\towner\t"));
    let players: Vec<_> = stdio
        .tsv
        .lines()
        .filter(|row| row.starts_with("P\t"))
        .collect();
    assert_eq!(players.len(), 2);
    assert_eq!(
        players.iter().filter(|row| row.ends_with("\talive\town")).count(),
        1
    );
    let rival_name = players
        .iter()
        .find(|row| row.ends_with("\talive\tother"))
        .unwrap()
        .split('\t')
        .nth(1)
        .unwrap();
    // UTF-8 bytes and literal '%' are escaped on the ASCII wire.
    assert_eq!(rival_name, "%E5%AF%BE%E6%88%A6%E7%9B%B8%E6%89%8B%25");
    assert!(stdio.tsv.lines().any(|row| {
        row.starts_with(&format!("e\t{visible}\t"))
            && row.ends_with(&format!("\towner\t{rival_name}"))
    }));
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn map_knowledge_shows_allies_and_admits_blind_march() {
    use ra_arena_vera::{actions::Extensions, view::{ExplorationMap, observe_map}};
    let mut cfg = fixture();
    cfg.map = "XMP32S8.MAP".into();
    cfg.fog_of_war = Some(true);
    cfg.seats[0].team = Some(0);
    cfg.seats[1].team = Some(0);
    cfg.seats.push(ra_arena_vera::config::SeatConfig {
        name: "rival".into(), country: 3, color: 2, start_waypoint: 6,
        team: Some(1), native_ai: false, difficulty: None,
    });
    let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
    let [owner, ally, ..] = game.owners[..] else { unreachable!() };
    let (x, y) = game.starts[0];
    let map = ExplorationMap::capture(game.scene.sim());
    let rt = &mut game.scene.runtime;
    let scout = (1..=5).find_map(|d| rt.simulation.spawn_object_with_map_overlays(
        "E1", ally, x + d, y, 0, &rt.resources.rules)).expect("spawn an allied scout");
    for _ in 0..4 {
        rt.advance_frame(&[], cfg.tick_ms, TickLane::Ordinary, &mut FrameEffects::empty()).unwrap();
    }
    let checks = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
    let ext = Extensions { map_knowledge: true, strategic_movement: true, ..Extensions::default() };
    let view = observe_map(&checks, 0, ext, None, &map);
    assert!(!view.tsv.is_empty() && !view.overflow);
    assert!(view.tsv.lines().any(|r| r.starts_with(&format!("L\t{scout}\t"))));
    assert!(view.tsv.lines().any(|r| r.starts_with("m\t")));
    assert!(!view.contacts.contains(&scout));
    assert!(!view.own.iter().any(|o| o.id == scout));
    assert!(!observe(&checks, 0).tsv.contains("\nL\t"));
    let unit = view.own.iter().find(|o| checks.capability(o.id, Kind::March)).unwrap();
    let unseen = checks.sim.resolved_terrain().unwrap().iter().find_map(|c| {
        let cell = (c.rx, c.ry);
        if checks.sim.fog().is_cell_revealed(owner, cell.0, cell.1) { return None; }
        let order = Order::actor(Kind::March, unit.id, cell.0.into(), cell.1.into());
        checks.march_request(&order, ext).then_some((cell, order))
    }).expect("map has unrevealed destinations");
    let ((rx, ry), order) = unseen;
    assert!(!checks.march_request(&order, Extensions { map_knowledge: false, ..ext }));
    assert!(matches!(checks.validate_with(&order, ext),
        Some(Command::Move { entity_id, target_rx, target_ry })
        if entity_id == unit.id && target_rx == rx && target_ry == ry));
    assert!(checks.validate_with(&Order::actor(Kind::March, scout, rx.into(), ry.into()), ext).is_none());

    // A map script can ally a passive house with the player. It is not a teammate.
    assert!(rt.simulation.make_house_multiplay_passive(ally));
    assert!(rt.simulation.house_alliances().is_allied(rt.simulation.interner(), owner, ally));
    let checks = Checks { sim: &rt.simulation, rules: &rt.resources.rules, owner };
    let view = observe_map(&checks, 0, ext, None, &map);
    assert!(!view.tsv.lines().any(|r| r.starts_with(&format!("L\t{scout}\t"))));
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn identity_projection_preserves_gameplay() {
    let retail = game_dir(None).unwrap();
    let mut cfg = fixture();
    cfg.max_frames = Some(256);
    cfg.interval_frames = 16;
    cfg.observations = true;
    cfg.unit_state = true;
    let game = launch(&retail, &cfg).unwrap();
    let checks = Checks { sim: game.scene.sim(), rules: &game.scene.runtime.resources.rules, owner: game.owners[0] };
    let truck = observe(&checks, 0).own.iter().find(|o| o.code == "AMCV").unwrap().id;
    drop(game);
    let mut replies = format!("ORDER 0 1\tdeploy\t{truck}\t0\t0\nWAIT 1\n");
    for step in 1..16 {
        replies.push_str(match step {
            8 => "ORDER 0 2\tproduce\t0\t0\t0\tGAPOWR\tbuilding\n",
            9 => "ORDER 0 3\tcancel\t0\t0\t0\tGAPOWR\tbuilding\n",
            10 => "ORDER 0 4\tproduce\t0\t0\t0\tGAPOWR\tbuilding\n",
            _ => "WAIT 0\n",
        });
        replies.push_str("WAIT 1\n");
    }
    let play = |cfg: &MatchConfig| {
        let file = ReplayFile::new();
        let mut output = Vec::new();
        let result = run(cfg, &retail, &file.0, &[Mode::Stdio], &mut replies.as_bytes(), &mut output).unwrap();
        (result.state_hash, String::from_utf8(output).unwrap(), file)
    };
    let (baseline, old, _) = play(&cfg);
    cfg.identity_seats = vec![0];
    let (hash, new, file) = play(&cfg);
    assert_eq!(hash, baseline);
    let extra = |s: &str| s == "Z" || ["Z\t", "K\t", "B\t", "G\t"].iter().any(|p| s.starts_with(p));
    assert_eq!(new.lines().filter(|s| !extra(s)).collect::<Vec<_>>(), old.lines().collect::<Vec<_>>());
    assert!(new.split("VIEW 1\n").skip(1).all(|s| !s.split("END\n").next().unwrap().lines().any(extra)));
    let rows: Vec<_> = new.lines().filter(|s| extra(s)).collect();
    assert!(rows.iter().any(|s| s.ends_with("\tdeploy")), "{rows:?}");
    assert!(rows.contains(&"K\t1\t129\tbuilding\tGAPOWR\tcancelled\t0"), "{rows:?}");
    assert!(rows.iter().any(|s| s.starts_with("K\t2\t161\tbuilding\tGAPOWR\t")), "{rows:?}");
    let replay = ReplayLog::load(&file.0).unwrap();
    let verified = vera20k_core::headless_scenario::verify_replay(&retail, &replay, None).unwrap();
    assert_eq!(format!("{:016x}", verified.final_state_hash), hash);
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn seat_visibility_and_stdio_ack() {
    let retail = game_dir(None).unwrap();
    let mut cfg = fixture();
    cfg.max_frames = Some(2);
    cfg.interval_frames = 1;
    let game = launch(&retail, &cfg).unwrap();
    let sim = game.scene.sim();
    let rules = &game.scene.runtime.resources.rules;
    let own_ids = [0, 1].map(|seat| {
        sim.entities()
            .iter_sorted()
            .find(|(_, e)| e.owner() == game.owners[seat])
            .unwrap()
            .0
    });
    for (seat, &owner) in game.owners.iter().enumerate() {
        let checks = Checks { sim, rules, owner };
        let view = observe(&checks, 0);
        assert!(view.own.iter().any(|o| o.id == own_ids[seat]));
        assert!(
            view.orders
                .iter()
                .any(|o| o.kind == Kind::Move && o.subject == own_ids[seat])
        );
        assert!(!view.contacts.contains(&own_ids[1 - seat]));
        let cell = &sim.entities().get(own_ids[1 - seat]).unwrap().position;
        assert!(!sim.fog().is_cell_visible(owner, cell.rx(), cell.ry()));
    }
    drop(game);

    let file = ReplayFile::new();
    let replies = format!(
        "ORDER 0 7\tdeploy\t{}\t0\t0\nWAIT 1\nORDER 0 7\tdeploy\t{}\t0\t0\nWAIT 1\n",
        own_ids[1], own_ids[0],
    );
    let mut output = Vec::new();
    let result = run(
        &cfg,
        &retail,
        &file.0,
        &[Mode::Stdio],
        &mut replies.as_bytes(),
        &mut output,
    )
    .unwrap();
    assert_eq!(result.orders_sent, [1, 0]);
    assert_eq!(result.status, "timeout");
    let tsv = String::from_utf8(output).unwrap();
    assert!(tsv.starts_with("VIEW 0\nVR1\t0\tplaying\t0\nv\t6\n"));
    assert!(tsv.contains("VIEW 0\nVR1\t1\tplaying\t7\n"));
    assert!(tsv.contains("VIEW 1\nVR1\t1\tplaying\t0\n"));
    assert!(tsv.ends_with("VIEW 1\nVR1\t2\tdraw\t0\nv\t6\nEND\n"));
    let replay = ReplayLog::load(&file.0).unwrap();
    assert!(replay.ticks.iter().all(|tick| tick.commands.is_empty()));

    // One invalid actor, one own MCV, and a separate receipt for the opposing seat.
    cfg.observations = true;
    cfg.command_event_seats = vec![0];
    cfg.max_orders_per_step = 2;
    let file = ReplayFile::new();
    let replies = format!(
        "BATCH 0 2\tdeploy\t{}\t0\t0\t\tdeploy\t{}\t0\t0\nBATCH 1 1\tdeploy\t{}\t0\t0\nWAIT 0\nWAIT 1\n",
        own_ids[1], own_ids[0], own_ids[1],
    );
    let mut output = Vec::new();
    run(&cfg, &retail, &file.0, &[Mode::Stdio], &mut replies.as_bytes(), &mut output).unwrap();
    let tsv = String::from_utf8(output).unwrap();
    assert!(tsv.contains("RECEIPT 0 2 v1 -C\n") && tsv.contains("RECEIPT 1 1 1\n"),
        "{:?}", tsv.lines().filter(|l|l.starts_with("RE")).collect::<Vec<_>>());
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn native_hard_grant_and_single_seat_protocol() {
    let retail = game_dir(None).unwrap();
    let mut cfg = skirmish();
    let game = launch(&retail, &cfg).unwrap();
    let sim = game.scene.sim();
    let [human, ai] = [0, 1].map(|i| sim.houses().get(&game.owners[i]).unwrap());
    assert_eq!(human.economy().available_money(), 10_000);
    assert_eq!(ai.economy().available_money(), 50_000);

    // Selecting the Vera commander in the same host must remove the classic grant.
    let mut fair = skirmish();
    fair.seats[1].difficulty = Some("vera".into());
    let fair_game = launch(&retail, &fair).unwrap();
    for owner in &fair_game.owners {
        let house = fair_game.scene.sim().houses().get(owner).unwrap();
        assert_eq!(house.economy().available_money(), 10_000);
    }
    assert!(
        ra_arena_vera::launch::prove_native_ai(
            sim,
            &[game.owners[1], game.owners[0]],
            1,
            &cfg.seats,
        )
        .is_err()
    );
    cfg.max_frames = Some(2);
    cfg.interval_frames = 1;
    let file = ReplayFile::new();
    let mut output = Vec::new();
    let result = run(
        &cfg,
        &retail,
        &file.0,
        &[Mode::Stdio],
        &mut &b"WAIT 0\nWAIT 0\n"[..],
        &mut output,
    )
    .unwrap();
    assert_eq!(result.orders_sent, [0, 0]);
    assert_eq!(result.status, "timeout");
    assert!(result.native_ai_proof.is_some());
    let tsv = String::from_utf8(output).unwrap();
    assert_eq!(
        tsv.lines()
            .filter(|line| line.starts_with("VIEW "))
            .collect::<Vec<_>>(),
        ["VIEW 0"; 3]
    );
    assert!(!tsv.lines().any(|line| line.starts_with("s\t")));
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn completed_victory_records_the_final_uncommitted_tail() {
    use vera20k_core::assets::asset_manager::{AssetManager, MediaArchiveMode};

    let retail = game_dir(None).unwrap();
    let mut cfg = skirmish();
    // Use the real map and starting-unit generation, but bring the two starts
    // together so the starting forces fight without a scripted combat controller.
    let map = ReplayFile::with_extension("map");
    let assets = AssetManager::new(&retail, MediaArchiveMode::STOCK_DIGITAL).unwrap();
    let asset = assets.resolve_ref(&cfg.map).unwrap();
    let text = std::str::from_utf8(&asset.bytes).unwrap();
    assert!(text.contains("1=54082"), "retail waypoint 1 is missing");
    fs::write(&map.0, text.replacen("1=54082", "1=77061", 1)).unwrap();
    cfg.map = map.0.to_str().unwrap().to_owned();
    cfg.seats[1].country = 8;
    cfg.native_ai_side = Some(8);
    cfg.unit_count = Some(10);
    cfg.max_frames = Some(4_000);
    let file = ReplayFile::new();
    let live = ReplayFile::new();
    let result = run_live(
        &cfg,
        &retail,
        &file.0,
        &[Mode::Scripted, Mode::Idle],
        &mut &[][..],
        &mut std::io::sink(),
        Some(&live.0),
        false,
    )
    .unwrap();
    assert_eq!(
        (result.status, result.winner.as_deref()),
        ("finished", Some("p2"))
    );
    assert!(result.native_ai_proof.is_some());
    assert_eq!(result.orders_sent, [1, 0]);
    // VERA20K v0.4.9. The v0.4.3 fixture ended at frame 692.
    assert_eq!(result.frames, 666);
    let replay = ReplayLog::load(&file.0).unwrap();
    assert_eq!(replay.ticks.len() as u64, result.frames + 1);
    assert_eq!(replay.ticks[replay.ticks.len() - 2].tick, result.frames);
    assert_eq!(replay.ticks.last().unwrap().tick, result.frames);
    assert!(replay.ticks.last().unwrap().arena_score_tail);
    let verified = vera20k_core::headless_scenario::verify_replay(&retail, &replay, map.0.to_str()).unwrap();
    assert_eq!(verified.checked_hashes, replay.ticks.len());
    assert_eq!(verified.final_tick, result.frames);
    assert!(
        verified
            .terminal_score_snapshot
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .any(|row| row.kills > 0),
        "the native AI must win through real combat"
    );
    assert_eq!(
        format!("{:016x}", verified.final_state_hash),
        result.state_hash
    );

    // Verify the actual wire values as well as reconstructing the stream.
    let lines = fs::read_to_string(&live.0).unwrap();
    let mut records = lines
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap());
    let startup = records.next().unwrap();
    let log_json = serde_json::to_value(&replay).unwrap();
    assert_eq!(startup["record"], "startup");
    assert_eq!(startup["startup"], log_json["startup"]);
    assert_eq!(startup["startup"]["arena_effect_rules"], true);
    assert_eq!(startup["header"], log_json["header"]);
    for expected in log_json["ticks"].as_array().unwrap() {
        let frame = records.next().unwrap();
        assert_eq!(frame["record"], "frame");
        assert_eq!(&frame["frame"], expected);
    }
    let seal = records.next().unwrap();
    assert_eq!(seal["record"], "seal");
    assert_eq!(seal["ending"], log_json["ending"]);
    assert!(records.next().is_none());
    // Avoid retaining two large parsed copies while replaying.
    drop((startup, log_json, lines));

    let (startup, source) = ra_arena_live_replay::follow(&live.0).unwrap();
    let mut game = launch(&retail, &cfg).unwrap();
    replay::start(&mut game, &cfg).unwrap();
    let scene = &mut game.scene;
    let mut playback = ReplayPlayback::prepare_live(
        &mut scene.runtime,
        startup,
        &scene.source,
        scene.map.ini.content_hash(),
        source,
    )
    .unwrap();
    let mut view = None;
    for _ in &replay.ticks {
        let sim = &scene.runtime.simulation;
        let hash = sim.state_hash();
        let last = view;
        view = ra_arena_live_replay::view::next(sim, view);
        assert_ne!(last, view);
        assert!(view.is_none() || game.owners.contains(&view.unwrap()));
        assert_eq!(sim.state_hash(), hash);
        assert_eq!(sim.session().current_house(), Some(game.owners[0]));
        // The reader is intentionally asynchronous, even for an already sealed file.
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !(playback.can_advance() || playback.failure().is_some()) {
            assert!(std::time::Instant::now() < limit, "missing expected frame");
            playback.poll_live(&scene.runtime.simulation);
            if playback.waiting_for_frames() {
                std::thread::yield_now();
            }
        }
        assert!(
            playback
                .advance(&mut scene.runtime, &mut FrameEffects::empty())
                .unwrap()
                .is_some(),
            "{:?}",
            playback.failure()
        );
    }
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while playback.waiting_for_frames() {
        assert!(std::time::Instant::now() < limit, "missing seal");
        playback.poll_live(&scene.runtime.simulation);
        std::thread::yield_now();
    }
    let streamed = playback.verification(&scene.runtime).unwrap();
    assert_eq!(streamed.checked_hashes, verified.checked_hashes);
    assert_eq!(streamed.final_state_hash, verified.final_state_hash);
    assert_eq!(streamed.terminal_score_snapshot, verified.terminal_score_snapshot);
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn live_gap_is_not_an_end_and_host_failure_stops_playback() {
    let retail = game_dir(None).unwrap();
    let cfg = fixture();
    let file = ReplayFile::new();
    let live = ReplayFile::new();
    let error = run_live(
        &cfg,
        &retail,
        &file.0,
        &[Mode::Stdio],
        &mut &[][..],
        &mut std::io::sink(),
        Some(&live.0),
        false,
    )
    .err()
    .expect("controller EOF aborts the match")
    .to_string();
    assert!(!file.0.exists());
    let (startup, host_source) = ra_arena_live_replay::follow(&live.0).unwrap();
    let startup_rules = serde_json::to_value(startup.startup_projection().unwrap()).unwrap();
    assert_eq!(startup_rules["arena_no_brute_recycle"], true);
    let failure = host_source
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    assert!(matches!(&failure, LiveReplayEvent::Failure(message) if message.contains(&error)));
    let (send, receive) = mpsc::channel();
    let mut producer = launch(&retail, &cfg).unwrap();
    replay::start(&mut producer, &cfg).unwrap();
    let produced = producer
        .scene
        .runtime
        .advance_frame(
            &[],
            cfg.tick_ms,
            vera20k_core::sim::world::TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
    let mut game = launch(&retail, &cfg).unwrap();
    replay::start(&mut game, &cfg).unwrap();
    let scene = &mut game.scene;
    let mut playback = ReplayPlayback::prepare_live(
        &mut scene.runtime,
        startup,
        &scene.source,
        scene.map.ini.content_hash(),
        receive,
    )
    .unwrap();
    assert!(playback.waiting_for_frames());
    assert!(!playback.is_finished());
    assert!(
        playback
            .advance(&mut scene.runtime, &mut FrameEffects::empty())
            .unwrap()
            .is_none()
    );
    assert_eq!(scene.runtime.simulation.session().tick(), 0);
    send.send(LiveReplayEvent::Frame(
        vera20k_core::sim::replay::ReplayTick {
            tick: produced.tick.tick,
            bot_inputs: Vec::new(),
            computer_inputs: Vec::new(),
            commands: Vec::new(),
            state_hash: produced.tick.state_hash,
            arena_score_tail: false,
            scenario_services: Vec::new(),
        },
    ))
    .unwrap();
    playback.poll_live(&scene.runtime.simulation);
    assert!(playback.can_advance());
    assert!(
        playback
            .advance(&mut scene.runtime, &mut FrameEffects::empty())
            .unwrap()
            .is_some()
    );
    assert_eq!(scene.runtime.simulation.session().tick(), 1);
    assert!(playback.waiting_for_frames());
    send.send(failure).unwrap();
    playback.poll_live(&scene.runtime.simulation);
    assert!(playback.failure().unwrap().contains(&error));
    assert!(!playback.can_advance() && !playback.is_finished() && !playback.waiting_for_frames());
}

#[test]
#[ignore = "requires RA2_DIR"]
fn hidden_reinforcements_do_not_change_the_opposing_seat_snapshot() {
    let retail = game_dir(None).unwrap();
    let cfg = fixture();
    let mut game = launch(&retail, &cfg).unwrap();
    let [viewer, enemy] = game.owners[..] else { unreachable!() };
    let snapshot = |sim: &vera20k_core::sim::world::Simulation, owner| {
        let checks = Checks { sim, rules: &game.scene.runtime.resources.rules, owner };
        let view = ra_arena_vera::view::observe_with(&checks, 0, ra_arena_vera::actions::Extensions {
            observations: true, map_objects: true, terrain_intel: true, placeable: true, ..Default::default()
        });
        assert!(!view.overflow);
        view.tsv.clone()
    };
    let sim = &mut game.scene.runtime.simulation;
    let public = snapshot(sim, viewer);
    let private = snapshot(sim, enemy);
    let (x, y) = game.starts[1];
    assert!(!sim.fog().is_cell_visible(viewer, x + 3, y + 1));
    sim.spawn_object_at_height("E1", enemy, x + 3, y + 1, 0, 0, &game.scene.runtime.resources.rules).unwrap();
    assert_ne!(private, snapshot(sim, enemy));
    assert_eq!(public, snapshot(sim, viewer));
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn stock_layers_change_loaded_technology() {
    let dir = game_dir(None).unwrap();
    let mut cfg = skirmish();
    cfg.map = "XMP02T2.MAP".into();

    for row in [1, 6, 8] {
        cfg.stock_mode = Some(row);
        let game = launch(&dir, &cfg).unwrap();
        let rules = &game.scene.runtime.resources.rules;
        let tank = rules.object("MTNK").unwrap();
        assert_eq!(tank.tech_level, if row == 8 { 11 } else { 2 });
        assert_eq!(tank.allowed_to_start_in_multiplayer, row != 6);
        assert_eq!(rules.object("E1").unwrap().allowed_to_start_in_multiplayer, row != 6);
        assert_eq!(rules.object("ADOG").unwrap().allowed_to_start_in_multiplayer, row == 6);
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn land_rush_start_permissions_match_reviewed_declaration() {
    let dir = game_dir(None).unwrap();
    let mut cfg = fixture();
    cfg.map = "XMP09DU.MAP".into();
    cfg.stock_mode = Some(6);
    let game = launch(&dir, &cfg).unwrap();
    let rules = &game.scene.runtime.resources.rules;
    for code in ["DOG", "ADOG", "MTNK", "E1", "GGI", "HTNK", "E2", "INIT", "LTNK"] {
        assert_eq!(
            rules.object(code).unwrap().allowed_to_start_in_multiplayer,
            matches!(code, "DOG" | "ADOG"),
            "{code}"
        );
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn additional_stock_modes_load_distinct_layers_and_rules() {
    use std::collections::BTreeSet;
    let dir = game_dir(None).unwrap();
    let mut cfg = skirmish();
    cfg.map = "XMP02T2.MAP".into();
    let mut layers = BTreeSet::new();
    let mut hashes = BTreeSet::new();
    for row in [1, 2, 5, 6, 7, 8, 9] {
        cfg.stock_mode = Some(row);
        if row == 9 {
            assert!(cfg.validate().is_err());
            cfg.seats[0].team = Some(0);
            cfg.seats[1].team = Some(1);
        }
        let game = launch(&dir, &cfg).unwrap();
        let rules = &game.scene.runtime.resources.rules;
        assert!(layers.insert(game.layer.unwrap().sha256));
        assert!(hashes.insert(rules.simulation_config_hash()));
        if row == 7 {
            assert_eq!(rules.object("ORCA").unwrap().tech_level, 11);
        }
    }
    cfg.stock_mode = Some(2);
    assert!(cfg.validate().is_err());
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn satellite_map_does_not_grant_current_sight_in_fog() {
    use ra_arena_vera::actions::Extensions;
    use ra_arena_vera::view::{ExplorationMap, observe_map};
    let dir = game_dir(None).unwrap();
    for fog in [true, false] {
        let mut cfg = fixture();
        cfg.stock_mode = Some(1);
        cfg.fog_of_war = Some(fog);
        let mut game = launch(&dir, &cfg).unwrap();
        let [viewer, enemy] = game.owners[..] else { unreachable!() };
        let [(x, y), (ex, ey)] = game.starts[..] else { unreachable!() };
        let rt = &mut game.scene.runtime;
        let map = ExplorationMap::capture(&rt.simulation);
        let rules = &rt.resources.rules;
        let sim = &mut rt.simulation;
        assert!(!sim.fog().is_cell_revealed(viewer, ex, ey));
        sim.spawn_object_at_height("NANRCT", viewer, x + 3, y + 1, 0, 0, rules).unwrap();
        sim.spawn_object_at_height("GASPYSAT", viewer, x - 5, y - 3, 0, 0, rules).unwrap();
        for _ in 0..96 {
            rt.advance_frame(&[], cfg.tick_ms, TickLane::Ordinary, &mut FrameEffects::empty()).unwrap();
        }
        let rules = &rt.resources.rules;
        let sim = &mut rt.simulation;
        assert!(sim.houses().get(&viewer).unwrap().spy_sat_active());
        assert!(sim.fog().is_cell_revealed(viewer, ex, ey));
        let project = |sim: &vera20k_core::sim::world::Simulation| {
            let checks = Checks { sim, rules, owner: viewer };
            let v = observe_map(&checks, 0, Extensions::default(), None, &map);
            assert!(!v.overflow);
            (v.tsv, v.contacts)
        };
        let before = project(sim);
        let id = sim.spawn_object_at_height("E1", enemy, ex + 3, ey + 1, 0, 0, rules).unwrap();
        let after = project(sim);
        assert_eq!(after.1.contains(&id), !fog);
        assert_eq!(before.0 == after.0, fog);
        let symbol = after.0.lines().find_map(|line| {
            let mut row = line.split('\t');
            if row.next()? != "m" || row.next()?.parse::<u16>().ok()? != ey { return None; }
            let start = row.next()?.parse::<u16>().ok()?;
            row.next()?.as_bytes().get(usize::from(ex.checked_sub(start)?)).copied()
        }).unwrap();
        assert!(if fog { b"0123456789ab" } else { b"ghijklmnopqr" }.contains(&symbol));
    }
}
