//! Sparse public-seat observations from an existing, hash-checked replay.
//! Usage: inspect_replay REPLAY MAP RETAIL OWNER_INDEX|all [CADENCE]
//! Does not run or change a bot; useful when trace was disabled in a batch.
use anyhow::{Context, Result};
use ra_arena_vera::{
    actions::{Checks, Extensions},
    view,
};
use std::{path::Path, sync::Arc};
use vera20k_core::{
    headless_scenario,
    sim::{
        intern::InternedId,
        replay::{ReplayLog, ReplayPlayback},
        world::FrameEffects,
    },
};

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    anyhow::ensure!(args.len() >= 5, "REPLAY MAP RETAIL OWNER_INDEX [CADENCE]");
    let log = ReplayLog::load(Path::new(&args[1]))?;
    let startup = log.standalone_startup()?;
    let all = args[4] == "all";
    let owner = InternedId::from_index(if all { 0 } else { args[4].parse()? });
    let cadence: u64 = args.get(5).map(|s| s.parse()).transpose()?.unwrap_or(4000);
    anyhow::ensure!(cadence > 0, "cadence must be positive");
    let last = log.ticks.last().context("empty replay")?.tick;
    let mut loaded = headless_scenario::load_with_launch_and_ini(
        Path::new(&args[3]),
        &args[2],
        startup.seed(),
        startup.launch_descriptor(&args[2])?,
        &Default::default(),
        startup.game_mode(),
        Some(startup.native_id_prefix()?),
        None,
    )
    .map_err(anyhow::Error::msg)?;
    let sim = &mut loaded.runtime.simulation;
    let owners: Vec<_> = if all {
        sim.houses()
            .iter()
            .filter(|(_, h)| !h.multiplay_passive())
            .map(|(id, _)| *id)
            .collect()
    } else {
        vec![owner]
    };
    sim.batch_path_searches();
    sim.batch_target_scans();
    sim.present_effect_anims();
    sim.sleep_idle_objects_in_match();
    let mut playback = ReplayPlayback::prepare(
        &mut loaded.runtime,
        Arc::new(log),
        &loaded.source,
        loaded.map.ini.content_hash(),
    )?;
    let mut last_emitted = None;
    while playback.can_advance() {
        if let Some(output) = playback.advance(&mut loaded.runtime, &mut FrameEffects::empty())? {
            let frame = output.tick.tick;
            if last_emitted != Some(frame) && ((!all && frame % cadence == 0) || frame == last) {
                last_emitted = Some(frame);
                for &owner in &owners {
                    let checks = Checks {
                        sim: &loaded.runtime.simulation,
                        rules: &loaded.runtime.resources.rules,
                        owner,
                    };
                    let obs = view::observe_structured(
                        &checks,
                        0,
                        Extensions {
                            terrain_gems: true,
                            harvest_cargo: true,
                            map_objects: true,
                            ..Default::default()
                        },
                    );
                    let s = obs.structured.context("missing public view")?;
                    let own: Vec<_> = s
                        .own
                        .iter()
                        .map(|e| {
                            serde_json::json!({
                    "id":e.id,"type":e.code,"category":e.category,"x":e.x,"y":e.y,
                    "hp":e.hp,"maxHp":e.max_hp,"cargo":e.cargo})
                        })
                        .collect();
                    let enemies: Vec<_> = s
                        .enemies
                        .iter()
                        .map(|e| {
                            serde_json::json!({
                    "id":e.id,"type":e.code,"category":e.category,"x":e.x,"y":e.y,
                    "health":e.health})
                        })
                        .collect();
                    let economy = s.economy.map(|e| {
                        serde_json::json!({"credits":e.credits,
                    "powerOutput":e.power_output,"powerDrain":e.power_drain})
                    });
                    let production: Vec<_> = s
                        .production
                        .iter()
                        .map(|p| {
                            serde_json::json!({
                    "category":p.category,"type":p.prod_type,"progress":p.progress,
                    "state":p.state,"queued":p.queued})
                        })
                        .collect();
                    println!(
                        "{}",
                        serde_json::json!({"frame":frame,"owner":format!("{owner:?}"),"economy":economy,
                    "own":own,"enemies":enemies,"production":production})
                    );
                }
            }
        }
    }
    let verified = playback.verification(&loaded.runtime)?;
    if all {
        // Replay diagnostics only: this is never passed to a bot. Distinguish
        // an unseen passenger/limbo object from an empty surviving house.
        let sim = &loaded.runtime.simulation;
        for (id, h) in sim.houses().iter().filter(|(_, h)| !h.multiplay_passive()) {
            let mut objects = Vec::new();
            for (entity_id, e) in sim.entities().iter_sorted() {
                if e.owner() != *id {
                    continue;
                }
                if let Some(ty) = sim.entity_object_type(e, &loaded.runtime.resources.rules) {
                    objects.push(serde_json::json!({"id":entity_id,"type":ty.id.as_str(),
                        "hp":e.health.current(),"active":e.is_active(),"limbo":e.in_limbo(),
                        "inWorld":ra_arena_vera::contacts::in_world(e)}));
                }
            }
            eprintln!(
                "{}",
                serde_json::json!({"owner":format!("{id:?}"),"defeated":h.is_defeated(),
                "tracking":h.tracking(),"objects":objects})
            );
        }
    }
    eprintln!(
        "verified {} hashes, final {:016x}",
        verified.checked_hashes, verified.final_state_hash
    );
    Ok(())
}
