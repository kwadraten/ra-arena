use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use ra_arena_vera::{
    actions::{Checks, Kind},
    config::{MatchConfig, game_dir},
    controllers::Mode,
    launch::launch,
    run,
    view::observe,
};
use vera20k_core::sim::{
    command::Command,
    replay::{ReplayLog, ReplayRunner},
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
    let result = run(
        &cfg,
        &retail,
        &file.0,
        [Mode::Rush, Mode::Idle],
        &mut &[][..],
        &mut std::io::sink(),
    )
    .unwrap();
    assert_eq!((result.status, result.winner), ("finished", Some("p1")));
    let replay = ReplayLog::load(&file.0).unwrap();
    assert_eq!(replay.ticks.len() as u64, result.frames + 1);
    let verified = ReplayRunner::verify(&retail, &replay, None).unwrap();
    assert_eq!(verified.checked_hashes, replay.ticks.len());
    assert_eq!(verified.final_tick, result.frames);
    assert!(verified.terminal_score_snapshot.is_some());
    assert_eq!(
        format!("{:016x}", verified.final_state_hash),
        result.state_hash
    );
}
