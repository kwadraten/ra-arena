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
    replay::{LiveReplayEvent, ReplayLog, ReplayPlayback, ReplayRunner},
    world::{ArenaAction, FrameEffects, TickLane},
};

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
fn extended_movement_offers_and_batch_effects() {
    use vera20k_core::sim::mission::MissionType;
    let cfg = fixture();
    let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
    let [owner, foe] = game.owners;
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
        guarded.mission.effective().known(),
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
    let [owner, foe] = game.owners;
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
    issue(rt, rally);
    assert!(matches!(
        rt.simulation.entities().get(a).unwrap().archive_target(),
        Some(TargetKind::Cell(..))
    ));
    let find_nonprimary = |rt: &vera20k_core::sim::runtime::SimRuntime| {
        [a, b]
            .into_iter()
            .find(|&id| {
                production::can_select_factory_primary(&rt.simulation, &rt.resources.rules, id)
            })
            .unwrap()
    };
    let f = find_nonprimary(rt);
    issue(rt, Order::actor(Kind::PrimaryFactory, f, 0, 0));
    assert!(!production::can_select_factory_primary(
        &rt.simulation,
        &rt.resources.rules,
        f
    ));
    let other = find_nonprimary(rt);
    assert_ne!(other, f);
    issue(rt, Order::actor(Kind::PrimaryFactory, other, 0, 0));
    assert!(production::can_select_factory_primary(
        &rt.simulation,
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
    let [owner, foe] = game.owners;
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
        s.entities().get(target).is_none_or(|b| !b.is_alive())
    });
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn extended_simple_and_deploy_fire_units() {
    let cfg = fixture();
    let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
    let [owner, _] = game.owners;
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
            .get(drone)
            .unwrap()
            .mission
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
    let [owner, foe] = game.owners;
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
    let [owner, _] = game.owners;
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
    issue(
        rt,
        "ChronoWarpSpecial",
        (x + 3, y + 2),
        Extensions {
            chrono: Some((source_id, source)),
            ..ext
        },
    );
    assert_eq!(
        rt.simulation
            .arena_confirmed_chrono_source(owner, source_id),
        None
    );
    for _ in 0..180 {
        step(rt, &[]);
    }
    let p = &rt.simulation.entities().get(tank).unwrap().position;
    assert_ne!(
        (p.rx(), p.ry()),
        source,
        "stock Chronosphere moved its source tank"
    );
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
    for owner in game.owners {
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
        let [owner, enemy] = game.owners;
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
        sim.entities().get(tank).unwrap().health.current()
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
    let [viewer, enemy] = game.owners;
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
            e.cloak.as_ref().map(|c| c.is_fully_cloaked()),
            e.seldom.disguise.as_ref().map(|d| d.is_disguised()),
            sim.fog().senses_object_for_house(viewer, e),
            sim.fog()
                .detects_disguise_for_house(viewer, e.position.rx(), e.position.ry()),
        );
    }
    assert!(
        sim.entities()
            .get(cloak)
            .unwrap()
            .cloak
            .as_ref()
            .unwrap()
            .is_fully_cloaked()
    );
    for id in [mirage, spy] {
        assert!(
            sim.entities()
                .get(id)
                .unwrap()
                .seldom
                .disguise
                .as_ref()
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
    let [viewer, enemy] = game.owners;
    let (x, y) = game.starts[0];
    let rules = &game.scene.runtime.resources.rules;
    let sim = &mut game.scene.runtime.simulation;
    let building = sim
        .spawn_object_at_height("GACNST", enemy, x - 5, y - 3, 0, 0, rules)
        .unwrap();
    let target = sim.entities().get(building).unwrap();
    let anchor = (target.position.rx(), target.position.ry());
    let ty = sim.entity_object_type(target, rules).unwrap();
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
fn seat_visibility_and_stdio_ack() {
    let retail = game_dir(None).unwrap();
    let mut cfg = fixture();
    cfg.max_frames = 2;
    cfg.interval_frames = 1;
    let game = launch(&retail, &cfg).unwrap();
    let sim = game.scene.sim();
    let rules = &game.scene.runtime.resources.rules;
    let own_ids = game.owners.map(|owner| {
        sim.entities()
            .iter_sorted()
            .find(|(_, e)| e.owner() == owner)
            .unwrap()
            .0
    });
    for (seat, owner) in game.owners.into_iter().enumerate() {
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
        [Mode::Stdio; 2],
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
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn native_hard_grant_and_single_seat_protocol() {
    let retail = game_dir(None).unwrap();
    let mut cfg = skirmish();
    let game = launch(&retail, &cfg).unwrap();
    let sim = game.scene.sim();
    let [human, ai] = game.owners.map(|id| sim.houses().get(&id).unwrap());
    assert_eq!(human.economy().available_money(), 10_000);
    assert_eq!(ai.economy().available_money(), 50_000);
    assert!(ra_arena_vera::launch::prove_native_ai(sim, [game.owners[1], game.owners[0]]).is_err());
    cfg.max_frames = 2;
    cfg.interval_frames = 1;
    let file = ReplayFile::new();
    let mut output = Vec::new();
    let result = run(
        &cfg,
        &retail,
        &file.0,
        [Mode::Stdio; 2],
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
    cfg.max_frames = 4_000;
    let file = ReplayFile::new();
    let live = ReplayFile::new();
    let result = run_live(
        &cfg,
        &retail,
        &file.0,
        [Mode::Scripted, Mode::Idle],
        &mut &[][..],
        &mut std::io::sink(),
        Some(&live.0),
        false,
    )
    .unwrap();
    assert_eq!((result.status, result.winner), ("finished", Some("p2")));
    assert!(result.native_ai_proof.is_some());
    assert_eq!(result.orders_sent, [1, 0]);
    let replay = ReplayLog::load(&file.0).unwrap();
    assert_eq!(replay.ticks.len() as u64, result.frames + 1);
    assert_eq!(replay.ticks[replay.ticks.len() - 2].tick, result.frames);
    assert_eq!(replay.ticks.last().unwrap().tick, result.frames);
    let verified = ReplayRunner::verify(&retail, &replay, map.0.to_str()).unwrap();
    assert_eq!(verified.checked_hashes, replay.ticks.len());
    assert_eq!(verified.final_tick, result.frames);
    assert!(
        verified
            .terminal_score_snapshot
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
        [Mode::Stdio; 2],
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
            commands: Vec::new(),
            state_hash: produced.tick.state_hash,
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
