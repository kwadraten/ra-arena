use std::{env, num::NonZeroU64, path::PathBuf};

use vera20k_core::{
    headless_scenario::{HeadlessScenario, battle_session, load_session},
    map::source::LoadedMapSource,
    sim::{
        command::{Command, CommandEnvelope},
        intern::InternedId,
        replay::{
            REPLAY_VERSION, ReplayHeader, ReplayLaunchInput, ReplayLog, ReplayStartup,
        },
        world::{FrameEffects, TickLane},
    },
    skirmish_launch::{LaunchCountry, LaunchStartPosition},
};

fn forces(scene: &HeadlessScenario) -> Vec<(InternedId, u64, String)> {
    let sim = scene.sim();
    for (id, house) in sim.houses().iter() {
        let units: Vec<_> = sim
            .entities()
            .iter_sorted()
            .filter(|(_, e)| e.owner() == *id)
            .map(|(id, e)| {
                (
                    id,
                    sim.resolve(e.type_ref()),
                    (e.position.rx(), e.position.ry()),
                )
            })
            .collect();
        println!(
            "house={} country={:?} human={} local_control={} passive={} entities={} {:?}",
            sim.resolve(*id),
            house.country().map(|c| sim.resolve(c)),
            house.is_human(),
            house.player_control(),
            house.multiplay_passive(),
            units.len(),
            units
        );
    }
    sim.entities()
        .iter_sorted()
        .filter_map(|(id, e)| {
            let ty = sim.resolve(e.type_ref());
            matches!(ty, "AMCV" | "SMCV" | "GACNST" | "NACNST")
                .then(|| (e.owner(), id, ty.to_string()))
        })
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let retail = PathBuf::from(env::var_os("RA2_DIR").ok_or("set RA2_DIR")?);
    let map = env::args().nth(1).unwrap_or_else(|| "XMP02T2.MAP".into());
    let hz: u32 = env::args().nth(2).as_deref().unwrap_or("45").parse()?;
    assert!(matches!(hz, 15 | 45), "choose 15 or 45 Hz");
    let ms = 1000 / hz;
    let mut launch = battle_session(&map, &[]);
    launch.options.bases = true;
    launch.options.unit_count = 0;
    launch.humans[0].slot.start_position = LaunchStartPosition::Position(0);
    let mut second = launch.humans[0].clone();
    second.raw_slot_index = Some(1);
    second.name = "Second".into();
    second.slot.country = LaunchCountry::Russia;
    second.slot.color_index = 1;
    second.slot.start_position = LaunchStartPosition::Position(1);
    launch.humans.push(second);
    let mut scene = load_session(&retail, &map, 0xc0ffee, launch.clone())?;
    let LoadedMapSource::Mix { source_archive, .. } = &scene.source else {
        return Err("expected the stock map from MIX, not a loose override".into());
    };
    println!("{map} MIX={source_archive} tick_ms={ms} frame 0");
    let sim = &mut scene.runtime.simulation;
    sim.batch_path_searches();
    sim.batch_target_scans();
    sim.present_effect_anims();
    sim.separate_turn_streams(true);
    sim.sleep_idle_objects_in_match();
    sim.hash_state_every(NonZeroU64::MIN);
    let mut replay = ReplayLog::new(ReplayHeader {
        version: REPLAY_VERSION,
        tick_hz: hz,
        seed: sim.session().seed(),
        map_name: sim.session().map_name().into(),
        rules_hash: scene.runtime.resources.rules.simulation_config_hash(),
        pixel_conversion_bounds: sim.session().pixel_conversion_bounds(),
    });
    replay.startup = Some(Box::new(ReplayStartup::capture(
        &scene.runtime,
        ReplayLaunchInput::Slots(&launch),
        &scene.source,
        scene.map.ini.content_hash(),
        ms,
        Default::default(),
    )?));
    assert_eq!(
        scene
            .sim()
            .houses()
            .iter()
            .filter(|(_, h)| h.is_human() && !h.multiplay_passive())
            .count(),
        2
    );
    assert!(
        !scene
            .sim()
            .houses()
            .iter()
            .any(|(_, h)| !h.is_human() && !h.multiplay_passive())
    );
    let opening = forces(&scene);
    assert_eq!(opening.len(), 2);
    assert_ne!(opening[0].0, opening[1].0);
    assert!(opening.iter().all(|(_, _, ty)| ty.ends_with("MCV")));
    let mut step = |scene: &mut HeadlessScenario, commands: &[CommandEnvelope]| {
        let mut out = scene
            .runtime
            .advance_frame(commands, ms, TickLane::Ordinary, &mut FrameEffects::empty())
            .expect("advance frame");
        assert!(out.tick.frame_committed && out.tick.state_hash.is_some());
        let admitted = out.take_admitted_commands();
        assert_eq!(admitted.len(), commands.len());
        replay.record_tick(out.tick.tick, admitted, out.tick.state_hash);
    };
    for _ in 0..300 {
        step(&mut scene, &[]);
    }
    println!("tick 300");
    assert_eq!(opening, forces(&scene));
    let sim = scene.sim();
    for &(viewer, _, _) in &opening {
        for &(owner, id, _) in &opening {
            let pos = &sim.entities().get(id).unwrap().position;
            let fog = sim.fog();
            println!(
                "sight viewer={} target_owner={} visible={} revealed={}",
                sim.resolve(viewer),
                sim.resolve(owner),
                fog.is_cell_visible(viewer, pos.rx(), pos.ry()),
                fog.is_cell_revealed(viewer, pos.rx(), pos.ry()),
            );
        }
    }
    let commands: Vec<_> = opening
        .iter()
        .map(|&(owner, entity_id, _)| {
            CommandEnvelope::new(
                owner,
                scene.sim().session().tick() + 1,
                Command::DeployMcv { entity_id },
            )
        })
        .collect();
    step(&mut scene, &commands);
    for _ in 0..120 {
        step(&mut scene, &[]);
    }
    println!("tick {}", scene.sim().session().tick());
    let after = forces(&scene);
    let deployed = opening.iter().all(|(owner, _, ty)| {
        let yard = if ty == "AMCV" { "GACNST" } else { "NACNST" };
        after.iter().any(|(o, _, ty)| o == owner && ty == yard)
    });
    if !deployed {
        return Err("not all construction yards appeared".into());
    }
    replay.finish(scene.sim());
    let replay = if let Some(path) = env::args_os().nth(3) {
        let path = PathBuf::from(path);
        replay.write_json(&mut std::fs::File::create_new(&path)?)?;
        ReplayLog::load(&path)?
    } else {
        replay
    };
    let verified = vera20k_core::headless_scenario::verify_replay(&retail, &replay, None)?;
    assert_eq!(verified.checked_hashes, 421);
    assert_eq!(verified.final_state_hash, scene.sim().state_hash());
    println!(
        "verified hashes={} final_tick={} hash={:016x}",
        verified.checked_hashes, verified.final_tick, verified.final_state_hash
    );
    Ok(())
}
