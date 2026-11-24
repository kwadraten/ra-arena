use std::{
    fs::File,
    io::{BufWriter, Write},
    num::NonZeroU64,
    path::Path,
};

use anyhow::{Result, anyhow, ensure};
use vera20k_core::sim::{
    replay::{
        REPLAY_VERSION, ReplayHeader, ReplayLaunchInput, ReplayLog, ReplayRunner, ReplayStartup,
    },
    world::Simulation,
};

use crate::{config::MatchConfig, launch::Match};

pub fn start(game: &mut Match, cfg: &MatchConfig) -> Result<ReplayLog> {
    let scene = &mut game.scene;
    let sim = &mut scene.runtime.simulation;
    sim.batch_path_searches();
    sim.batch_target_scans();
    sim.present_effect_anims();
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

pub fn write(mut log: ReplayLog, sim: &Simulation, path: &Path) -> Result<()> {
    log.finish(sim);
    log.standalone_startup()?;
    let mut writer = BufWriter::new(File::create_new(path)?);
    log.write_json(&mut writer)?;
    writer.flush()?;
    Ok(())
}

pub fn verify(retail: &Path, path: &Path) -> Result<()> {
    let log = ReplayLog::load(path)?;
    log.standalone_startup()?;
    let result = ReplayRunner::verify(retail, &log, None).map_err(|e| anyhow!("{e}"))?;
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
