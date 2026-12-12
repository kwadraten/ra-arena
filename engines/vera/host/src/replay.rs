use std::{
    fs::File,
    io::{BufWriter, Write},
    num::NonZeroU64,
    path::Path,
};

use anyhow::{Result, anyhow, ensure};
use vera20k_core::sim::replay::{
    REPLAY_VERSION, ReplayHeader, ReplayLaunchInput, ReplayLog, ReplayStartup,
};

use crate::{config::MatchConfig, launch::Match};

pub fn start(game: &mut Match, cfg: &MatchConfig) -> Result<ReplayLog> {
    let scene = &mut game.scene;
    let sim = &mut scene.runtime.simulation;
    sim.batch_path_searches();
    sim.batch_target_scans();
    sim.present_effect_anims();
    sim.separate_turn_streams(true);
    sim.sleep_idle_objects_in_match();
    sim.hash_state_every(NonZeroU64::MIN);
    let mut log = ReplayLog::new(ReplayHeader {
        version: REPLAY_VERSION,
        tick_hz: cfg.hz().expect("validated tickMs"),
        seed: sim.session().seed(),
        map_name: sim.session().map_name().into(),
        rules_hash: scene.runtime.resources.rules.simulation_config_hash(),
        pixel_conversion_bounds: sim.session().pixel_conversion_bounds(),
    });
    log.arena_engine = Some(ra_arena_live_replay::engine::IDENTITY.into());
    log.startup = Some(Box::new(ReplayStartup::capture(
        &scene.runtime,
        ReplayLaunchInput::Slots(&game.launch),
        &scene.source,
        scene.map.ini.content_hash(),
        cfg.tick_ms,
        Default::default(),
    )?));
    Ok(log)
}

pub fn write(log: &ReplayLog, path: &Path) -> Result<()> {
    log.standalone_startup()?;
    let mut writer = BufWriter::new(File::create_new(path)?);
    log.write_json(&mut writer)?;
    writer.flush()?;
    Ok(())
}

pub fn verify(retail: &Path, path: &Path) -> Result<()> {
    let log = ReplayLog::load(path)?;
    let startup = log.standalone_startup()?;
    let map_name = &log.header.map_name;
    // As in the viewer, a loose map beside the replay (or one directory up)
    // is eligible only when it matches the original source bytes.
    let map_beside = if map_name.contains(['/', '\\']) || map_name == "." || map_name == ".." {
        None
    } else {
        path.canonicalize()?
            .ancestors()
            .skip(1)
            .take(2)
            .map(|dir| dir.join(map_name))
            .find(|map| {
                std::fs::read(map).is_ok_and(|bytes| {
                    vera20k_core::util::sha256::sha256_hex(&bytes) == startup.map_sha256()
                })
            })
            .and_then(|map| map.to_str().map(str::to_owned))
    };
    let result =
        vera20k_core::headless_scenario::verify_replay(retail, &log, map_beside.as_deref()).map_err(|e| anyhow!("{e}"))?;
    ensure!(
        result.checked_hashes == log.ticks.len(),
        "missing frame hashes"
    );
    println!(
        "verified hashes={} final_tick={} hash={:016x}",
        result.checked_hashes, result.final_tick, result.final_state_hash
    );
    Ok(())
}
