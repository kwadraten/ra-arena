use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{SystemTime, UNIX_EPOCH},
};

use ra_arena_vera::{
    actions::{Checks, Kind},
    config::{MatchConfig, game_dir},
    controllers::Mode,
    launch::launch,
    replay, run, run_live,
    view::observe,
};
use vera20k_core::sim::{
    command::Command,
    replay::{LiveReplayEvent, ReplayLog, ReplayPlayback, ReplayRunner},
    world::FrameEffects,
};

fn fixture() -> MatchConfig {
    MatchConfig::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/vera-match.json"),
    )
    .unwrap()
}

struct ReplayFile(PathBuf);

impl ReplayFile {
    fn new() -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        Self(std::env::temp_dir().join(format!("arena-{}-{unique}.json", std::process::id())))
    }
}

impl Drop for ReplayFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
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
    assert!(tsv.starts_with("VIEW 0\nVR1\t0\tplaying\t0\nv\t5\n"));
    assert!(tsv.contains("VIEW 0\nVR1\t1\tplaying\t7\n"));
    assert!(tsv.contains("VIEW 1\nVR1\t1\tplaying\t0\n"));
    assert!(tsv.ends_with("VIEW 1\nVR1\t2\tdraw\t0\nv\t5\nEND\n"));
    let replay = ReplayLog::load(&file.0).unwrap();
    assert!(replay.ticks.iter().all(|tick| tick.commands.is_empty()));
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn rush_economy_replays_both_seats() {
    let retail = game_dir(None).unwrap();
    let cfg = fixture();
    let file = ReplayFile::new();
    let result = run(
        &cfg,
        &retail,
        &file.0,
        [Mode::Rush, Mode::Economy],
        &mut &[][..],
        &mut std::io::sink(),
    )
    .unwrap();
    assert!(result.orders_sent.into_iter().all(|count| count > 0));
    assert!(
        result.winner.is_some() || result.frames == cfg.max_frames || result.status == "finished"
    );
    let replay = ReplayLog::load(&file.0).unwrap();
    let commands = || replay.ticks.iter().flat_map(|tick| &tick.commands);
    let owners = commands()
        .map(|cmd| cmd.owner)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(owners.len(), 2);
    for owner in owners {
        for (description, found) in [
            (
                "mobile delivery",
                commands().any(|c| {
                    c.owner == owner && matches!(c.payload, Command::PlaceProducedMobile { .. })
                }),
            ),
            (
                "attack movement",
                commands()
                    .any(|c| c.owner == owner && matches!(c.payload, Command::AttackMove { .. })),
            ),
        ] {
            assert!(found, "missing {description} for {owner:?}");
        }
    }
    let verified = ReplayRunner::verify(&retail, &replay, None).unwrap();
    assert_eq!(verified.checked_hashes, replay.ticks.len());
    assert_eq!(verified.final_tick, result.frames);
    assert_eq!(
        format!("{:016x}", verified.final_state_hash),
        result.state_hash
    );
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn completed_victory_records_the_final_uncommitted_tail() {
    let retail = game_dir(None).unwrap();
    let mut cfg = fixture();
    cfg.map = "PCOFDUNE.MAP".into();
    cfg.max_frames = 14_000;
    let file = ReplayFile::new();
    let live = ReplayFile::new();
    let result = run_live(
        &cfg,
        &retail,
        &file.0,
        [Mode::Rush, Mode::Idle],
        &mut &[][..],
        &mut std::io::sink(),
        Some(&live.0),
        false,
    )
    .unwrap();
    assert_eq!((result.status, result.winner), ("finished", Some("p1")));
    let replay = ReplayLog::load(&file.0).unwrap();
    assert_eq!(replay.ticks.len() as u64, result.frames + 1);
    assert_eq!(replay.ticks[replay.ticks.len() - 2].tick, result.frames);
    assert_eq!(replay.ticks.last().unwrap().tick, result.frames);
    let verified = ReplayRunner::verify(&retail, &replay, None).unwrap();
    assert_eq!(verified.checked_hashes, replay.ticks.len());
    assert_eq!(verified.final_tick, result.frames);
    assert!(verified.terminal_score_snapshot.is_some());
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
