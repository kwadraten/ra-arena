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

// Keep the upstream command log readable by the viewer. Only the Arena
// verifier interprets the additional, typed top-level decision.
pub fn write_defense(log: &ReplayLog, path: &Path, proof: &crate::defense::Proof) -> Result<()> {
    #[derive(serde::Serialize)]
    struct Envelope<'a> {
        arena_defense: &'a crate::defense::Proof,
        #[serde(flatten)]
        log: &'a ReplayLog,
    }
    log.standalone_startup()?;
    let mut writer = BufWriter::new(File::create_new(path)?);
    serde_json::to_writer(
        &mut writer,
        &Envelope {
            arena_defense: proof,
            log,
        },
    )?;
    writer.flush()?;
    Ok(())
}

enum Adjudication<'a> {
    Defense(crate::defense::Proof),
    Stock(&'a MatchConfig),
}

fn verify_seats(
    retail: &Path,
    log: &ReplayLog,
    map: &str,
    policy: Adjudication<'_>,
) -> Result<vera20k_core::sim::replay::ReplayVerification> {
    use vera20k_core::sim::{
        replay::{ReplayPlayback, prepare_authored_replay_world},
        world::FrameEffects,
    };
    let start = log.standalone_startup()?;
    ensure!(start.room_inis.is_none(), "unsupported custom room INIs");
    let launch = start.launch_descriptor(map)?;
    let (teams, starts) = match &policy {
        Adjudication::Defense(proof) => {
            let seats = crate::defense::teams_and_starts(launch.session())?;
            proof
                .policy
                .check(start.map_sha256(), log.header.rules_hash, &seats.0)?;
            seats
        }
        Adjudication::Stock(cfg) => {
            use vera20k_core::skirmish_launch::{LaunchCountry, LaunchStartPosition, LaunchTeam};
            let session = launch.session();
            let opts = &session.options;
            ensure!(
                cfg.stock_mode == Some(session.mode.id)
                    && cfg.seed == start.seed()
                    && cfg.seats.len() == 2
                    && session.humans.len() == 2
                    && session.opponents.is_empty()
                    && opts.bases == cfg.full()
                    && opts.unit_count == cfg.units()
                    && opts.starting_credits == cfg.starting_credits
                    && opts.short_game == cfg.short_game.unwrap_or(cfg.full())
                    && opts.super_weapons == cfg.superweapons
                    && opts.mcv_redeploy == cfg.mcv_redeploy.unwrap_or(false)
                    && opts.fog_of_war == cfg.fog_of_war.unwrap_or(false)
                    && cfg.seats.iter().zip(&session.humans).all(|(seat, h)| {
                        !seat.native_ai
                            && seat.team.is_none()
                            && h.slot.team == LaunchTeam::None
                            && h.name == seat.name
                            && h.slot.country == LaunchCountry::ALL[seat.country]
                            && h.slot.color_index == seat.color
                            && h.slot.start_position
                                == LaunchStartPosition::Position(seat.start_waypoint)
                    }),
                "replay does not match stock room or seats"
            );
            (
                vec![],
                cfg.seats.iter().map(|seat| seat.start_waypoint).collect(),
            )
        }
    };
    let mut game = vera20k_core::headless_scenario::load_with_launch_and_ini(
        retail,
        map,
        start.seed(),
        launch,
        &Default::default(),
        start.recorded_game_mode(),
        Some(start.native_id_prefix()?),
        None,
    )
    .map_err(|e| anyhow!("{e}"))?;
    prepare_authored_replay_world(&mut game.runtime.simulation);
    let mut cursor = ReplayPlayback::prepare(
        &mut game.runtime,
        std::sync::Arc::new(log.clone()),
        &game.source,
        game.map.ini.content_hash(),
    )?;
    let owners = starts
        .iter()
        .map(|&wp| {
            game.sim()
                .session()
                .start_slot_houses()
                .get(&u32::from(wp))
                .copied()
                .ok_or_else(|| anyhow!("missing replay seat"))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut decision = None;
    while cursor.can_advance() {
        ensure!(decision.is_none(), "replay continues past defense decision");
        cursor.advance(&mut game.runtime, &mut FrameEffects::empty())?;
        if let Adjudication::Defense(proof) = &policy {
            decision = proof.policy.evaluate(game.sim(), &owners, &teams)?;
        }
    }
    let verified = cursor.verification(&game.runtime)?;
    match policy {
        Adjudication::Defense(proof) => {
            ensure!(
                decision.as_ref() == Some(&proof.decision),
                "defense result does not match playback"
            );
            println!(
                "verified defense {}",
                serde_json::to_string(&proof.decision)?
            );
        }
        Adjudication::Stock(cfg) => {
            let cap = cfg.frame_cap()?;
            let ended = verified.terminal_score_snapshot.is_some();
            ensure!(
                verified.final_tick <= cap
                    && (ended
                        || (verified.final_tick == cap
                            && !crate::elimination_complete(game.sim(), &owners, cfg))),
                "incomplete stock match"
            );
            let winners = if ended {
                crate::winners(game.sim(), &owners, cfg)
            } else {
                vec![]
            };
            let result = serde_json::json!({
                "status": if ended { "finished" } else { "timeout" },
                "winners": winners.into_iter().map(crate::seat_label).collect::<Vec<_>>(),
                "mapSha256": start.map_sha256(), "rulesHash": format!("{:016x}", log.header.rules_hash)
            });
            println!("verified stock {result}");
        }
    }
    Ok(verified)
}

pub fn verify(retail: &Path, path: &Path, expected_config: Option<&Path>) -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Metadata {
        arena_defense: Option<crate::defense::Proof>,
    }
    use std::io::Read;
    let mut bytes = vec![];
    vera20k_core::sim::replay::replay_reader(path)?.read_to_end(&mut bytes)?;
    let log = ReplayLog::decode_json(&bytes)?;
    let meta: Metadata = serde_json::from_slice(&bytes)?;
    drop(bytes);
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
    let mut stock = None;
    if let Some(config) = expected_config {
        // Do not resolve the original map path. The replay may have moved.
        let expected: MatchConfig =
            serde_json::from_reader(std::io::BufReader::new(File::open(config)?))?;
        expected.validate()?;
        if expected.defense.is_none() && meta.arena_defense.is_none() {
            stock = Some(expected);
        } else {
            let launch = startup.launch_descriptor(map_beside.as_deref().unwrap_or(map_name))?;
            let (teams, starts) = crate::defense::teams_and_starts(launch.session())?;
            ensure!(
                expected.defense.is_some()
                    && expected.defense.as_ref()
                        == meta.arena_defense.as_ref().map(|proof| &proof.policy)
                    && expected.seed == startup.seed()
                    && expected.stock_mode == Some(launch.session().mode.id)
                    && expected
                        .seats
                        .iter()
                        .map(|seat| seat.team)
                        .eq(teams.into_iter().map(Some))
                    && expected
                        .seats
                        .iter()
                        .map(|seat| seat.start_waypoint)
                        .eq(starts),
                "replay does not match expected defense policy or seats"
            );
        }
    }
    let result = if let Some(cfg) = stock {
        verify_seats(
            retail,
            &log,
            map_beside.as_deref().unwrap_or(map_name),
            Adjudication::Stock(&cfg),
        )?
    } else if let Some(proof) = meta.arena_defense {
        verify_seats(
            retail,
            &log,
            map_beside.as_deref().unwrap_or(map_name),
            Adjudication::Defense(proof),
        )?
    } else {
        vera20k_core::headless_scenario::verify_replay(retail, &log, map_beside.as_deref())
            .map_err(|e| anyhow!("{e}"))?
    };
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
