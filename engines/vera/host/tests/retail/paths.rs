//! Exercise the real VR1 input, native planning queue, review and replay.
use super::*;
use ra_arena_vera::{actions::Extensions, run_reviewable, view::observe_with};

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn one_request_drives_three_legs_or_yields_to_a_new_order() {
    let dir = game_dir(None).unwrap();
    for interrupt in [false, true] {
        let mut cfg = fixture();
        cfg.max_frames = Some(768);
        cfg.interval_frames = 16;
        cfg.map_knowledge = true;
        cfg.strategic_movement = true;
        cfg.native_paths = true;
        cfg.shroud = Some(!interrupt);
        let game = launch(&dir, &cfg).unwrap();
        let checks = Checks {
            sim: game.scene.sim(),
            rules: &game.scene.runtime.resources.rules,
            owner: game.owners[0],
        };
        let ext = ra_arena_vera::view_extensions(&cfg);
        let view = observe_with(&checks, 0, ext);
        let u = view
            .own
            .iter()
            .find(|u| checks.capability(u.id, Kind::MarchPath))
            .unwrap();
        let actor = u.id;
        let e = checks.sim.entities().get(actor).unwrap();
        let (x, y) = (e.position.rx(), e.position.ry());
        let lead = (x + 4, y);
        let corner = (x + 4, y + 5);
        let end = (x - 2, y + 5);
        let mut path = Order::actor(Kind::MarchPath, actor, lead.0.into(), lead.1.into());
        path.waypoints = vec![corner, end];
        assert!(view.offers(&path));
        assert!(
            !observe_with(
                &checks,
                0,
                Extensions {
                    native_paths: false,
                    ..ext
                }
            )
            .offers(&path)
        );
        assert!(
            !observe_with(
                &checks,
                0,
                Extensions {
                    strategic_movement: false,
                    ..ext
                }
            )
            .offers(&path)
        );
        assert!(
            checks.validate_with(&path, ext).is_none(),
            "a path is not a single click"
        );
        drop(game);
        let replay_file = ReplayFile::new();
        let review_file = ReplayFile::with_extension("jsonl");
        let mut input = format!(
            "BATCH 0 1\tmarch_path\t{actor}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            lead.0, lead.1, corner.0, corner.1, end.0, end.1
        );
        for step in 1..48 {
            if interrupt && step == 2 {
                input.push_str(&format!("BATCH 0 2\tmarch\t{actor}\t{}\t{}\n", x - 3, y));
            } else {
                input.push_str("WAIT 0\n");
            }
        }
        let mut output = Vec::new();
        let result = run_reviewable(
            &cfg,
            &dir,
            &replay_file.0,
            &[Mode::Stdio, Mode::Idle],
            &mut input.as_bytes(),
            &mut output,
            None,
            false,
            Some(0),
            Some(&review_file.0),
        )
        .unwrap();
        let output = String::from_utf8(output).unwrap();
        let notices: Vec<_> = output
            .lines()
            .filter(|s| s.starts_with("RECEIPT") || s.starts_with("REJECT"))
            .collect();
        assert!(notices.contains(&"RECEIPT 0 1 1"), "{notices:?}");
        assert_eq!(result.orders_sent, [if interrupt { 2 } else { 1 }, 0]);
        let review = fs::read_to_string(review_file.0.as_path()).unwrap();
        let rows: Vec<serde_json::Value> = review
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        let row = rows
            .iter()
            .find(|r| r["kind"] == "march_path")
            .expect("one logical path review");
        assert_eq!(row["waypoints"], serde_json::json!([lead, corner, end]));
        assert_eq!(row["scheduledCommitFrame"], 2);
        let log = ReplayLog::load(&replay_file.0).unwrap();
        assert_eq!(log.ticks[0].commands.len(), 3);
        assert_eq!(log.ticks[1].commands.len(), 1);
        let mut game = launch(&dir, &cfg).unwrap();
        replay::start(&mut game, &cfg).unwrap();
        let scene = &mut game.scene;
        let mut playback = ReplayPlayback::prepare(
            &mut scene.runtime,
            std::sync::Arc::new(log),
            &scene.source,
            scene.map.ini.content_hash(),
        )
        .unwrap();
        let mut route = vec![];
        let mut queued = Vec::new();
        while playback.can_advance() {
            playback
                .advance(&mut scene.runtime, &mut FrameEffects::empty())
                .unwrap()
                .unwrap();
            let sim = &scene.runtime.simulation;
            let pos = &sim.entities().get(actor).unwrap().position;
            let cell = (pos.rx(), pos.ry());
            if route.last() != Some(&cell) {
                route.push(cell);
            }
            if sim.session().tick() <= 3 {
                queued.push(
                    sim.planning_paths(game.owners[0])
                        .into_iter()
                        .map(|p| (p.editing, p.cells))
                        .collect::<Vec<_>>(),
                );
            }
        }
        assert_eq!(playback.failure(), None);
        eprintln!("start {x},{y} queued {queued:?} route {route:?}");
        assert_eq!(queued[0], [(true, vec![corner, end])]);
        assert_eq!(queued[1], [(false, vec![corner, end])]);
        if interrupt {
            assert_eq!(route.last(), Some(&(x - 3, y)));
            assert!(!route.contains(&corner));
        } else {
            assert!(route.contains(&lead) && route.contains(&corner));
            assert_eq!(route.last(), Some(&end));
        }
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn shared_attack_path_requires_one_commit_and_rejects_bad_batches_atomically() {
    let dir = game_dir(None).unwrap();
    let mut cfg = fixture();
    cfg.max_frames = Some(80);
    cfg.unit_count = Some(10);
    cfg.interval_frames = 16;
    cfg.map_knowledge = true;
    cfg.strategic_movement = true;
    cfg.native_paths = true;
    cfg.shroud = Some(true);
    let game = launch(&dir, &cfg).unwrap();
    let checks = Checks {
        sim: game.scene.sim(),
        rules: &game.scene.runtime.resources.rules,
        owner: game.owners[0],
    };
    let ext = ra_arena_vera::view_extensions(&cfg);
    let view = observe_with(&checks, 0, ext);
    let mut units = view
        .own
        .iter()
        .filter(|u| checks.capability(u.id, Kind::AttackMarchPath))
        .map(|u| u.id);
    let a = units.next().unwrap();
    let b = units.next().unwrap();
    let enemy = checks
        .sim
        .entities()
        .iter_sorted()
        .find(|(_, e)| e.owner() == game.owners[1])
        .unwrap()
        .0;
    let (x, y) = game.starts[0];
    assert_eq!((x, y), (135, 80));
    drop(game);
    let route = |id, leg, last| format!("attack_march_path\t{id}\t{leg}\t80\t140\t85\t{last}\t85");
    let a1 = route(a, 139, 133);
    let b1 = route(b, 137, 133);
    let fork = route(b, 137, 132);
    let foreign = route(enemy, 137, 132);
    let off = format!("march_path\t{b}\t137\t80\t511\t511");
    let replies = format!(
        "BATCH 0 2\t{a1}\t\t{fork}\nBATCH 0 4\t{a1}\t\t{foreign}\nBATCH 0 6\t{a1}\t\t{off}\nBATCH 0 8\t{a1}\t\t{b1}\nWAIT 0\n"
    );
    let file = ReplayFile::new();
    let mut output = Vec::new();
    run_reviewable(
        &cfg,
        &dir,
        &file.0,
        &[Mode::Stdio, Mode::Idle],
        &mut replies.as_bytes(),
        &mut output,
        None,
        false,
        Some(0),
        None,
    )
    .unwrap();
    let text = String::from_utf8(output).unwrap();
    let notices: Vec<_> = text
        .lines()
        .filter(|s| s.starts_with("RECEIPT") || s.starts_with("REJECT"))
        .collect();
    assert_eq!(
        notices,
        ["REJECT 0 2", "REJECT 0 4", "REJECT 0 6", "RECEIPT 0 8 11"]
    );
    let log = ReplayLog::load(&file.0).unwrap();
    assert!(log.ticks[..48].iter().all(|t| t.commands.is_empty()));
    assert_eq!(log.ticks[48].commands.len(), 6);
    assert_eq!(log.ticks[49].commands.len(), 1);
    let mut game = launch(&dir, &cfg).unwrap();
    replay::start(&mut game, &cfg).unwrap();
    let scene = &mut game.scene;
    let mut playback = ReplayPlayback::prepare(
        &mut scene.runtime,
        std::sync::Arc::new(log),
        &scene.source,
        scene.map.ini.content_hash(),
    )
    .unwrap();
    let mut witnessed = false;
    while playback.can_advance() {
        playback
            .advance(&mut scene.runtime, &mut FrameEffects::empty())
            .unwrap()
            .unwrap();
        let sim = &scene.runtime.simulation;
        if sim.session().tick() == 49 {
            let plans = sim.planning_paths(game.owners[0]);
            assert_eq!(plans.len(), 2);
            for id in [a, b] {
                let p = plans.iter().find(|p| p.actor_id == id).unwrap();
                assert_eq!(p.cells, [(140, 85), (133, 85)]);
            }
            witnessed = true;
        }
    }
    assert_eq!(playback.failure(), None);
    assert!(witnessed);
}
