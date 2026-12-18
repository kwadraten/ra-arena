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

// Reuse the host's public-seat projection rather than reading raw replay state
// for these rows. Keep the diagnostic JSON schema independent of the VR1 layout.
fn summarize_view(frame: u64, owner: InternedId, tsv: &str) -> Result<serde_json::Value> {
    use serde_json::json;

    let mut economy = None;
    let mut own = Vec::new();
    let mut enemies = Vec::new();
    let mut production = Vec::new();
    for row in tsv.lines() {
        if !matches!(row.as_bytes().first(), Some(b'p' | b'o' | b'e' | b'q')) {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        match fields.as_slice() {
            ["p", credits, output, drain] => {
                economy = Some(json!({
                    "credits": credits.parse::<i32>()?, "powerOutput": output.parse::<i32>()?,
                    "powerDrain": drain.parse::<i32>()?,
                }))
            }
            ["o", id, x, y, category, code, hp, max_hp, rest @ ..] => {
                // Optional fields include a standalone `repair` flag and tagged values.
                let cargo = rest
                    .windows(2)
                    .find(|pair| pair[0] == "cargo")
                    .map(|pair| pair[1].parse::<i32>())
                    .transpose()?;
                own.push(json!({
                    "id": id.parse::<u64>()?, "x": x.parse::<i32>()?, "y": y.parse::<i32>()?,
                    "category": category, "type": code, "hp": hp.parse::<i32>()?,
                    "maxHp": max_hp.parse::<i32>()?, "cargo": cargo,
                }));
            }
            ["e", id, x, y, category, code, health, ..] => enemies.push(json!({
                "id": id.parse::<u64>()?, "x": x.parse::<i32>()?, "y": y.parse::<i32>()?,
                "category": category, "type": code, "health": health.parse::<i32>()?,
            })),
            ["q", category, code, progress, state, queued] => production.push(json!({
                "category": category, "type": code, "progress": progress.parse::<u32>()?,
                "state": state, "queued": queued.parse::<usize>()?,
            })),
            _ => {}
        }
    }
    Ok(json!({
        "frame": frame, "owner": format!("{owner:?}"), "economy": economy,
        "own": own, "enemies": enemies, "production": production,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vr1_summary_keeps_json_shape_and_optional_cargo() -> Result<()> {
        let tsv = concat!(
            "VR1\t2\tplaying\t1\nv\t6\n",
            "p\t1000\t200\t100\n",
            "o\t1\t3\t4\tvehicle\tHARV\t20\t30\trepair\tcargo\t2\n",
            "o\t2\t3\t5\tbuilding\tGAPOWR\t50\t50\n",
            "e\t3\t4\t4\tinfantry\tE1\t5\towner\tRival\n",
            "n\t4\t4\t5\tbuilding\tCAOILD\t5\n",
            "q\tvehicle\tHARV\t50\tbuilding\t1\n",
        );
        let owner = InternedId::from_index(0);
        assert_eq!(
            summarize_view(2, owner, tsv)?,
            serde_json::json!({
                "frame": 2, "owner": format!("{owner:?}"),
                "economy": {"credits": 1000, "powerOutput": 200, "powerDrain": 100},
                "own": [
                    {"id": 1, "x": 3, "y": 4, "category": "vehicle", "type": "HARV", "hp": 20, "maxHp": 30, "cargo": 2},
                    {"id": 2, "x": 3, "y": 5, "category": "building", "type": "GAPOWR", "hp": 50, "maxHp": 50, "cargo": null},
                ],
                "enemies": [{"id": 3, "x": 4, "y": 4, "category": "infantry", "type": "E1", "health": 5}],
                "production": [{"category": "vehicle", "type": "HARV", "progress": 50, "state": "building", "queued": 1}],
            })
        );
        Ok(())
    }
}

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
                    let obs = view::observe_with(
                        &checks,
                        0,
                        Extensions {
                            terrain_gems: true,
                            harvest_cargo: true,
                            map_objects: true,
                            player_roster: true,
                            ..Default::default()
                        },
                    );
                    println!("{}", summarize_view(frame, owner, &obs.tsv)?);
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
                if let Some(ty) = vera20k_core::sim::world::entity_object_type(sim.interner(), e, &loaded.runtime.resources.rules) {
                    objects.push(serde_json::json!({"id":entity_id,"type":ty.id.as_str(),
                        "hp":sim.entities().health(entity_id).map_or(0,|h|h.current()),
                        "active":sim.entities().is_active(entity_id),
                        "limbo":sim.entities().in_limbo(entity_id),
                        "inWorld":ra_arena_vera::contacts::in_world(sim, entity_id, e)}));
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
