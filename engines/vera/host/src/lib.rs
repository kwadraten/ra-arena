#![forbid(unsafe_code)]

pub mod actions;
pub mod config;
pub mod contacts;
pub mod controllers;
pub mod embedded;
pub mod launch;
pub mod policy;
pub mod protocol;
pub mod replay;
pub mod view;

use std::{
    collections::{BTreeMap, HashSet},
    io::{BufRead, Write},
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Result, ensure};
use serde::Serialize;
use vera20k_core::sim::{
    command::{Command, CommandEnvelope},
    intern::InternedId,
    world::{FrameEffects, Simulation, TickLane},
};

use actions::{Checks, Extensions, MOBILE_LANES, factory};
use config::MatchConfig;
use controllers::Mode;
use launch::NativeAiProof;
use protocol::{Reply, read_reply, write_view};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchResult {
    pub status: &'static str,
    /// The lone winning seat; `None` for a draw or a shared team victory.
    pub winner: Option<String>,
    /// Every winning seat (`p1`, `p2`, ...); empty for a draw or timeout.
    pub winners: Vec<String>,
    pub reason: &'static str,
    pub frames: u64,
    pub orders_sent: Vec<u64>,
    pub orders_per_step: Vec<BTreeMap<usize, u64>>,
    pub state_hash: String,
    pub rules_hash: String,
    pub map_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_ai_proof: Option<NativeAiProof>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faults: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decisions: Option<u64>,
}

pub fn run(
    cfg: &MatchConfig,
    retail: &Path,
    replay_out: &Path,
    modes: &[Mode],
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<MatchResult> {
    run_live(cfg, retail, replay_out, modes, input, output, None, false)
}

pub fn run_live(
    cfg: &MatchConfig,
    retail: &Path,
    replay_out: &Path,
    modes: &[Mode],
    input: &mut impl BufRead,
    output: &mut impl Write,
    live_out: Option<&Path>,
    realtime: bool,
) -> Result<MatchResult> {
    run_live_with_receipts(
        cfg, retail, replay_out, modes, input, output, live_out, realtime, None,
    )
}

pub fn run_live_with_receipts(
    cfg: &MatchConfig,
    retail: &Path,
    replay_out: &Path,
    modes: &[Mode],
    input: &mut impl BufRead,
    output: &mut impl Write,
    live_out: Option<&Path>,
    realtime: bool,
    receipt_seat: Option<usize>,
) -> Result<MatchResult> {
    ensure!(!modes.is_empty(), "specify at least one controller mode");
    ensure!(
        receipt_seat
            .is_none_or(|seat| seat < cfg.controlled_seats() && mode(modes, seat) == Mode::Stdio),
        "order receipts require a controlled stdio seat"
    );
    ensure!(
        live_out != Some(replay_out),
        "live and completed replay outputs must differ"
    );
    let mut live = live_out
        .map(ra_arena_live_replay::Writer::open)
        .transpose()?;
    let result = run_match(
        cfg,
        retail,
        replay_out,
        modes,
        input,
        output,
        live.as_mut(),
        realtime,
        receipt_seat,
    );
    if let Err(error) = &result
        && let Some(live) = live.as_mut()
        && let Err(report_error) = live.failure(&format!("{error:#}"))
    {
        eprintln!("could not report live replay failure: {report_error:#}");
    }
    result
}

fn run_match(
    cfg: &MatchConfig,
    retail: &Path,
    replay_out: &Path,
    modes: &[Mode],
    input: &mut impl BufRead,
    output: &mut impl Write,
    mut live: Option<&mut ra_arena_live_replay::Writer>,
    realtime: bool,
    receipt_seat: Option<usize>,
) -> Result<MatchResult> {
    let started = Instant::now();
    let profile = std::env::var_os("RA_ARENA_PROFILE").is_some_and(|v| v == "1");
    let mut view_time = Duration::ZERO;
    let mut view_write_time = Duration::ZERO;
    let mut reply_wait_time = Duration::ZERO;
    let mut advance_time = Duration::ZERO;
    let mut record_time = Duration::ZERO;
    let mut live_time = Duration::ZERO;
    let mut views = 0;
    ensure!(
        !replay_out.exists(),
        "replay output already exists: {}",
        replay_out.display()
    );
    let mut game = launch::launch(retail, cfg)?;
    let seats = cfg.seats.len();
    let native_ai_proof = (cfg.native_seats() > 0)
        .then(|| {
            launch::prove_native_ai(
                game.scene.sim(),
                &game.owners,
                cfg.controlled_seats(),
                &cfg.seats,
            )
        })
        .transpose()?;
    let mut log = replay::start(&mut game, cfg)?;
    let controlled = game.owners[..cfg.controlled_seats()].to_vec();
    if let Some(live) = live.as_mut() {
        live.startup(&log)?;
    }
    // Results list every seat; native AI seats send nothing.
    let mut orders_sent = vec![0; seats];
    let mut orders_per_step = vec![BTreeMap::<usize, u64>::new(); seats];
    let mut ack = vec![0; controlled.len()];
    let mut admitted = vec![0; seats];
    let mut delivered = vec![0; controlled.len()];
    let extensions = Extensions {
        superweapons: cfg.superweapons,
        paid_superweapons: cfg.allow_paid_superweapons,
        power_toggle: cfg.allow_power_toggle,
        set_archive: cfg.allow_set_archive,
        terrain_gems: cfg.terrain_gems,
        harvest_cargo: cfg.harvest_cargo,
        map_objects: cfg.map_objects,
        player_roster: cfg.player_roster,
        ..Extensions::default()
    };
    let mut chrono = vec![None; controlled.len()];
    let mut peak_contacts = vec![0; controlled.len()];
    let mut terrain = vec![view::TerrainMemory::new(); controlled.len()];
    let mut history: Vec<[HashSet<u64>; 2]> = vec![Default::default(); controlled.len()];
    let mut embedded_seats: Vec<Option<embedded::EmbeddedSeat>> = Vec::with_capacity(controlled.len());
    let mut load_faults = BTreeMap::new();
    for seat in 0..controlled.len() {
        if mode(modes, seat) == Mode::Embedded {
            let bot_dir = cfg.seats[seat]
                .bot_dir
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("seat {seat} requires botDir for embedded mode"))?;
            match embedded::EmbeddedSeat::load(Path::new(bot_dir), cfg.seats[seat].bot_entry.as_deref()) {
                Ok(bot) => embedded_seats.push(Some(bot)),
                Err(err) => {
                    load_faults.insert(seat_label(seat), err.message);
                    embedded_seats.push(None);
                }
            }
        } else {
            embedded_seats.push(None);
        }
    }
    let any_embedded = (0..controlled.len()).any(|s| mode(modes, s) == Mode::Embedded);
    let all_embedded = any_embedded && (0..controlled.len()).all(|s| mode(modes, s) == Mode::Embedded);
    let rally = cfg.rally.unwrap_or([0, 0]);
    if !load_faults.is_empty() {
        let winner = (seats == 2 && load_faults.len() == 1)
            .then(|| if load_faults.contains_key("p1") { "p2".to_string() } else { "p1".to_string() });
        let winners = winner.iter().cloned().collect();
        let state_hash = format!("{:016x}", game.scene.sim().state_hash());
        return Ok(MatchResult {
            status: "forfeit",
            winner,
            winners,
            reason: "Bot failed",
            frames: 0,
            orders_sent,
            orders_per_step,
            state_hash,
            rules_hash: format!("{:016x}", log.header.rules_hash),
            map_hash: format!("{:016x}", game.scene.map.ini.content_hash()),
            native_ai_proof,
            faults: Some(load_faults),
            decisions: Some(0),
        });
    }
    let mut decisions: u64 = 0;
    let mut forfeit_faults: Option<BTreeMap<String, String>> = None;
    let mut commands = Vec::with_capacity(10);
    let mut deliveries = Vec::with_capacity(8);
    let max_frames = cfg.frame_cap()?;
    let sim_started = Instant::now();
    let frames_per_minute = u64::from(log.header.tick_hz) * 60;
    let mut frame_times: Vec<Vec<f64>> = Vec::new();
    let period = Duration::from_secs_f64(1.0 / f64::from(log.header.tick_hz));
    let mut deadline = sim_started + period;
    let ended = loop {
        let sim = game.scene.sim();
        let frame = sim.session().tick();
        if frame >= max_frames {
            break false;
        }
        commands.clear();
        deliveries.clear();
        let mut receipt = None;
        if frame.is_multiple_of(cfg.interval_frames) {
            if all_embedded {
                let tick = decisions as i32;
                let seat_checks: Vec<Checks<'_>> = controlled
                    .iter()
                    .map(|&owner| Checks {
                        sim,
                        rules: &game.scene.runtime.resources.rules,
                        owner,
                    })
                    .collect();
                let mut seat_views = Vec::with_capacity(controlled.len());
                for (seat, (&owner, checks)) in controlled.iter().zip(seat_checks.iter()).enumerate() {
                    let view_started = profile.then(Instant::now);
                    if chrono[seat].is_some_and(|(id, cell)| {
                        sim.arena_confirmed_chrono_source(owner, id) != Some(cell)
                    }) {
                        chrono[seat] = None;
                    }
                    let ext = Extensions {
                        chrono: chrono[seat],
                        ..extensions
                    };
                    let view = view::observe_structured(checks, ack[seat], ext);
                    peak_contacts[seat] = peak_contacts[seat].max(view.enemies.len());
                    history[seat].rotate_right(1);
                    history[seat][0].clone_from(&view.contacts);
                    if let Some(start) = view_started {
                        views += 1;
                        view_time += start.elapsed();
                    }
                    seat_views.push((ext, view));
                }

                let decide_started = profile.then(Instant::now);
                let mut results: Vec<Result<Vec<actions::Order>, ra_arena_lua::runtime::BotError>> =
                    Vec::with_capacity(controlled.len());
                if controlled.len() == 1 {
                    let bot = embedded_seats[0].as_mut().unwrap();
                    results.push(bot.decide(
                        tick,
                        frame as i32,
                        rally,
                        cfg.max_orders_per_step,
                        &seat_views[0].1,
                    ));
                } else {
                    std::thread::scope(|s| {
                        let handles: Vec<_> = embedded_seats
                            .iter_mut()
                            .zip(seat_views.iter())
                            .map(|(bot_opt, (_, view))| {
                                let bot = bot_opt.as_mut().unwrap();
                                s.spawn(move || {
                                    bot.decide(
                                        tick,
                                        frame as i32,
                                        rally,
                                        cfg.max_orders_per_step,
                                        view,
                                    )
                                })
                            })
                            .collect();
                        for handle in handles {
                            results.push(handle.join().expect("embedded Lua thread panicked"));
                        }
                    });
                }
                if let Some(start) = decide_started {
                    reply_wait_time += start.elapsed();
                }

                let mut step_faults = BTreeMap::new();
                for (seat, res) in results.iter().enumerate() {
                    if let Err(err) = res {
                        step_faults.insert(seat_label(seat), err.message.clone());
                    }
                }
                if !step_faults.is_empty() {
                    forfeit_faults = Some(step_faults);
                    break false;
                }

                for (seat, (&owner, ((ext, view), res))) in controlled
                    .iter()
                    .zip(seat_views.into_iter().zip(results.into_iter()))
                    .enumerate()
                {
                    let orders = res.unwrap();
                    let sent_before = orders_sent[seat];
                    let count = orders.len() as u64;
                    if count > 0 {
                        ack[seat] += count;
                        orders_sent[seat] += count;
                    }
                    *orders_per_step[seat]
                        .entry((orders_sent[seat] - sent_before) as usize)
                        .or_default() += 1;
                    let checks = Checks {
                        sim,
                        rules: &game.scene.runtime.resources.rules,
                        owner,
                    };
                    let start = commands.len();
                    let mut rejected = !batch_shape_valid(&orders, cfg.max_orders_per_step);
                    for order in orders {
                        if !rejected
                            && view.offers(&order)
                            && (!matches!(
                                order.kind.scope(),
                                actions::Scope::Target | actions::Scope::TransportTarget
                            ) || view.own.iter().any(|o| o.id == order.arg1)
                                || history[seat].iter().any(|ids| ids.contains(&order.arg1)))
                            && let Some(command) = checks.validate_with(&order, ext)
                        {
                            commands.push(CommandEnvelope::new(owner, frame + 1, command));
                        } else {
                            rejected = true;
                        }
                    }
                    if rejected {
                        commands.truncate(start);
                        let mut bad = BTreeMap::new();
                        bad.insert(seat_label(seat), "invalid_action".to_string());
                        forfeit_faults = Some(bad);
                        break;
                    }
                }
                if forfeit_faults.is_some() {
                    break false;
                }
                decisions += 1;
            } else {
            for (seat, &owner) in controlled.iter().enumerate() {
                let view_started = profile.then(Instant::now);
                if chrono[seat].is_some_and(|(id, cell)| {
                    sim.arena_confirmed_chrono_source(owner, id) != Some(cell)
                }) {
                    chrono[seat] = None;
                }
                let ext = Extensions {
                    chrono: chrono[seat],
                    ..extensions
                };
                let checks = Checks {
                    sim,
                    rules: &game.scene.runtime.resources.rules,
                    owner,
                };
                let view = if mode(modes, seat) == Mode::Embedded {
                    view::observe_structured(&checks, ack[seat], ext)
                } else if cfg.terrain_delta {
                    view::observe_delta(&checks, ack[seat], ext, &mut terrain[seat])
                } else {
                    view::observe_with(&checks, ack[seat], ext)
                };
                ensure!(
                    !view.overflow,
                    "seat {seat} terrain delta exceeds the view byte cap"
                );
                peak_contacts[seat] = peak_contacts[seat].max(view.enemies.len());
                history[seat].rotate_right(1);
                history[seat][0].clone_from(&view.contacts);
                if let Some(start) = view_started {
                    views += 1;
                    view_time += start.elapsed();
                }
                let mut strict = None;
                let sent_before = orders_sent[seat];
                let orders = if mode(modes, seat) == Mode::Stdio {
                    let write_started = profile.then(Instant::now);
                    write_view(output, seat, &view.tsv)?;
                    if let Some(start) = write_started {
                        view_write_time += start.elapsed();
                    }
                    let reply_started = profile.then(Instant::now);
                    let reply = read_reply(input, seat)?;
                    if let Some(start) = reply_started {
                        reply_wait_time += start.elapsed();
                    }
                    match reply {
                        Reply::Order { seq, order } if seq > ack[seat] => {
                            ack[seat] = seq;
                            orders_sent[seat] += 1;
                            order.into_iter().collect()
                        }
                        Reply::Batch { seq, orders } if seq > ack[seat] => {
                            let count = orders.len() as u64;
                            ensure!(seq == ack[seat] + count, "invalid batch sequence");
                            ack[seat] = seq;
                            orders_sent[seat] += count;
                            strict = Some(seq);
                            orders
                        }
                        _ => Vec::new(),
                    }
                } else if mode(modes, seat) == Mode::Embedded {
                    let bot = embedded_seats[seat].as_mut().unwrap();
                    match bot.decide(
                        decisions as i32,
                        frame as i32,
                        rally,
                        cfg.max_orders_per_step,
                        &view,
                    ) {
                        Ok(orders) => {
                            let count = orders.len() as u64;
                            if count > 0 {
                                ack[seat] += count;
                                orders_sent[seat] += count;
                            }
                            orders
                        }
                        Err(err) => {
                            let mut bad = BTreeMap::new();
                            bad.insert(seat_label(seat), err.message);
                            forfeit_faults = Some(bad);
                            break;
                        }
                    }
                } else {
                    let order = mode(modes, seat).scripted_order(&view);
                    if order.is_some() {
                        orders_sent[seat] += 1;
                        ack[seat] += 1;
                    }
                    order.into_iter().collect()
                };
                *orders_per_step[seat]
                    .entry((orders_sent[seat] - sent_before) as usize)
                    .or_default() += 1;
                let start = commands.len();
                let mut rejected = !batch_shape_valid(&orders, cfg.max_orders_per_step);
                for order in orders {
                    if !rejected
                        && view.offers(&order)
                        && (!matches!(
                            order.kind.scope(),
                            actions::Scope::Target | actions::Scope::TransportTarget
                        ) || view.own.iter().any(|o| o.id == order.arg1)
                            || history[seat].iter().any(|ids| ids.contains(&order.arg1)))
                        && let Some(command) = checks.validate_with(&order, ext)
                    {
                        commands.push(CommandEnvelope::new(owner, frame + 1, command));
                    } else {
                        rejected = true;
                    }
                }
                if rejected {
                    commands.truncate(start);
                    if let Some(seq) = strict {
                        writeln!(output, "REJECT {seat} {seq}")?;
                        output.flush()?;
                    }
                } else if receipt_seat == Some(seat) && commands.len() > start {
                    receipt = Some((seat, ack[seat], start..commands.len()));
                }
            }
            if forfeit_faults.is_some() {
                break false;
            }
            decisions += 1;
            }
        }
        // Native factories exit through the engine's AI factory lifecycle.
        for (seat, &owner) in controlled.iter().enumerate() {
            for &category in MOBILE_LANES {
                if let Some(held) = factory(sim, owner, category).and_then(|f| f.complete_object())
                {
                    commands.push(CommandEnvelope::new(
                        owner,
                        frame + 1,
                        Command::PlaceProducedMobile { category },
                    ));
                    if let Some(id) = held.entity_id {
                        deliveries.push((seat, id));
                    }
                }
            }
        }
        let advance_started = Instant::now();
        let mut next = game
            .scene
            .runtime
            .advance_frame(
                &commands,
                cfg.tick_ms,
                TickLane::Ordinary,
                &mut FrameEffects::empty(),
            )
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let elapsed = advance_started.elapsed();
        advance_time += elapsed;
        let hash = next.tick.state_hash;
        if next.tick.frame_committed {
            let minute = (frame / frames_per_minute) as usize;
            if minute == frame_times.len() {
                frame_times.push(Vec::with_capacity(frames_per_minute as usize));
            }
            frame_times[minute].push(elapsed.as_secs_f64() * 1000.0);
        }
        ensure!(
            !next.tick.frame_committed || hash.is_some(),
            "missing committed frame hash"
        );
        if hash.is_some() {
            let accepted = next.take_admitted_commands();
            if let Some((seat, seq, range)) = receipt {
                // Report just the ordered admission bits for this seat. Never emit
                // engine IDs, target state, or other seats' commands in a receipt.
                let mut available: Vec<_> = accepted
                    .iter()
                    .filter(|cmd| cmd.owner == game.owners[seat])
                    .collect();
                let bits: String = commands[range]
                    .iter()
                    .map(|command| {
                        if let Some(index) =
                            available.iter().position(|candidate| *candidate == command)
                        {
                            available.swap_remove(index);
                            '1'
                        } else {
                            // Other local/generated admissions need not participate in this batch.
                            '0'
                        }
                    })
                    .collect();
                writeln!(output, "RECEIPT {seat} {seq} {bits}")?;
                output.flush()?;
            }
            for cmd in &accepted {
                if !matches!(cmd.payload, Command::PlaceProducedMobile { .. })
                    && let Some(seat) = game.owners.iter().position(|&id| id == cmd.owner)
                {
                    admitted[seat] += 1;
                    if let Command::LaunchSuperWeapon {
                        sw_type_id,
                        target_rx,
                        target_ry,
                    } = cmd.payload
                    {
                        use vera20k_core::rules::superweapon_type::SuperWeaponKind;
                        let sim = game.scene.sim();
                        match game
                            .scene
                            .runtime
                            .resources
                            .rules
                            .super_weapon(sim.resolve(sw_type_id))
                            .map(|sw| sw.kind)
                        {
                            Some(SuperWeaponKind::ChronoSphere) => {
                                let cell = (target_rx, target_ry);
                                chrono[seat] = (sim
                                    .arena_confirmed_chrono_source(cmd.owner, sw_type_id)
                                    == Some(cell))
                                .then_some((sw_type_id, cell));
                            }
                            Some(SuperWeaponKind::ChronoWarp) => chrono[seat] = None,
                            _ => {}
                        }
                    }
                }
            }
            for &(seat, id) in &deliveries {
                if game
                    .scene
                    .sim()
                    .entities()
                    .get(id)
                    .is_some_and(contacts::in_world)
                {
                    delivered[seat] += 1;
                }
            }
            let record_started = profile.then(Instant::now);
            log.record_tick(next.tick.tick, accepted, hash);
            if let Some(start) = record_started {
                record_time += start.elapsed();
            }
            if realtime {
                let now = Instant::now();
                std::thread::sleep(deadline.saturating_duration_since(now));
                // Do not burst to repay time spent waiting on a controller.
                deadline = deadline.max(now) + period;
            }
            if let Some(live) = live.as_mut() {
                let live_started = profile.then(Instant::now);
                live.frame(log.ticks.last().expect("just recorded a replay tick"))?;
                if let Some(start) = live_started {
                    live_time += start.elapsed();
                }
            }
        }
        // The client outcome timer can remain pending after every opposing
        // house has already been defeated. The arena's existing survivor
        // rule must end that match too; no surviving opponent is timed out.
        if next.tick.terminal_score_finalized || !next.tick.frame_committed
            || elimination_complete(game.scene.sim(), &game.owners, cfg) {
            break true;
        }
    };
    let sim_ms = sim_started.elapsed().as_secs_f64() * 1000.0;
    let sim = game.scene.sim();
    if native_ai_proof.is_some() {
        launch::prove_native_ai(sim, &game.owners, cfg.controlled_seats(), &cfg.seats)?;
    }
    let frames = sim.session().tick();
    let (status, winners, reason) = if let Some(ref bad) = forfeit_faults {
        let mut w = Vec::new();
        if seats == 2 && bad.len() == 1 {
            w.push(if bad.contains_key("p1") { 1 } else { 0 });
        }
        ("forfeit", w, "Bot failed")
    } else if ended {
        let winners = winners(sim, &game.owners, cfg);
        let reason = if winners.is_empty() {
            "VERA draw"
        } else {
            "VERA victory"
        };
        ("finished", winners, reason)
    } else {
        ("timeout", Vec::new(), "maxFrames reached")
    };
    let state_hash = format!("{:016x}", sim.state_hash());
    let replay_started = profile.then(Instant::now);
    log.finish(sim);
    replay::write(&log, replay_out)?;
    let replay_time = replay_started.map_or(Duration::ZERO, |s| s.elapsed());
    for seat in 0..controlled.len() {
        if mode(modes, seat) == Mode::Stdio {
            let phase = if winners.is_empty() {
                "draw"
            } else if winners.contains(&seat) {
                "win"
            } else {
                "loss"
            };
            write_view(output, seat, &view::terminal(frames, phase, ack[seat]))?;
        }
    }
    if let Some(live) = live {
        live.seal(log.ending().expect("completed replay has an ending"))?;
    }
    if profile {
        let ms = |span: Duration| span.as_secs_f64() * 1000.0;
        eprintln!(
            "veraPipeline frames={frames} views={views} wallMs={:.3} setupMs={:.3} \
            loopMs={sim_ms:.3} advanceMs={:.3} viewMs={:.3} viewWriteMs={:.3} replyWaitMs={:.3} \
            replayRecordMs={:.3} replayWriteMs={:.3} liveFrameMs={:.3}",
            ms(started.elapsed()),
            ms(sim_started.duration_since(started)),
            ms(advance_time),
            ms(view_time),
            ms(view_write_time),
            ms(reply_wait_time),
            ms(record_time),
            ms(replay_time),
            ms(live_time)
        );
    }
    eprintln!(
        "admitted={admitted:?} mobileDelivered={delivered:?} peakEnemyContacts={peak_contacts:?} \
        stepMs={sim_ms:.1} ms/frame={:.3} wallMs={:.1}",
        sim_ms / frames.max(1) as f64,
        started.elapsed().as_secs_f64() * 1000.0
    );
    for (minute, times) in frame_times.iter_mut().enumerate() {
        times.sort_unstable_by(f64::total_cmp);
        let percentile = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
        eprintln!(
            "veraFrameMs minute={} n={} mean={:.3} p50={:.3} p95={:.3} p99={:.3} max={:.3}",
            minute + 1,
            times.len(),
            times.iter().sum::<f64>() / times.len() as f64,
            percentile(50),
            percentile(95),
            percentile(99),
            percentile(100),
        );
    }
    Ok(MatchResult {
        status,
        winner: (winners.len() == 1).then(|| seat_label(winners[0])),
        winners: winners.into_iter().map(seat_label).collect(),
        reason,
        frames,
        orders_sent,
        orders_per_step,
        state_hash,
        rules_hash: format!("{:016x}", log.header.rules_hash),
        map_hash: format!("{:016x}", game.scene.map.ini.content_hash()),
        native_ai_proof,
        faults: forfeit_faults,
        decisions: any_embedded.then_some(decisions),
    })
}

fn batch_shape_valid(orders: &[actions::Order], limit: usize) -> bool {
    let mut keys = HashSet::with_capacity(orders.len());
    orders.len() <= limit && orders.iter().all(|order| keys.insert(order.key()))
}

#[cfg(test)]
mod batch_tests {
    use super::*;
    use actions::{Kind, Order};
    use vera20k_core::sim::production::ProductionCategory::Vehicle;

    #[test]
    fn elimination_requires_one_surviving_side_and_an_elimination() {
        let ffa = |_| None;
        assert!(one_surviving_side(&[0], 8, ffa));
        assert!(!one_surviving_side(&[0, 7], 8, ffa));
        assert!(!one_surviving_side(&[], 8, ffa));
        assert!(!one_surviving_side(&[0, 1], 2, |_| Some(0)));
        assert!(one_surviving_side(&[0, 2], 8, |_| Some(1)));
        assert!(!one_surviving_side(&[0, 2], 8, |i| Some(i as u8)));
    }

    #[test]
    fn actor_building_and_queue_keys_apply_across_kinds() {
        let stop = Order::actor(Kind::Stop, 1, 0, 0);
        let cells = [stop.clone(), Order::actor(Kind::GuardCell, 2, 17, 22)];
        assert!(batch_shape_valid(&cells, 2));
        assert!(!batch_shape_valid(&cells, 1));
        assert!(!batch_shape_valid(
            &[stop, Order::actor(Kind::Move, 1, 17, 22)],
            128
        ));
        assert!(!batch_shape_valid(
            &[
                Order::product(Kind::Produce, "FV", Vehicle, (0, 0)),
                Order::product(Kind::Cancel, "MTNK", Vehicle, (0, 0))
            ],
            128
        ));
        assert!(!batch_shape_valid(
            &[
                Order::actor(Kind::SetRally, 10, 2, 3),
                Order::actor(Kind::Sell, 10, 0, 0)
            ],
            128
        ));
    }
}

/// A single mode applies to every controlled seat.
fn mode(modes: &[Mode], seat: usize) -> Mode {
    modes
        .get(seat)
        .or(modes.last())
        .copied()
        .unwrap_or(Mode::Stdio)
}

pub fn seat_label(seat: usize) -> String {
    format!("p{}", seat + 1)
}

fn one_surviving_side(survivors: &[usize], total: usize, team: impl Fn(usize) -> Option<u8>) -> bool {
    if survivors.len() >= total { return false; }
    match survivors {
        [] => false,
        [_] => true,
        [first, rest @ ..] => {
            let side=team(*first);
            side.is_some() && rest.iter().all(|&i| team(i)==side)
        }
    }
}

fn elimination_complete(sim: &Simulation, owners: &[InternedId], cfg: &MatchConfig) -> bool {
    let survivors: Vec<_> = owners.iter().enumerate().filter_map(|(seat, owner)| {
        let house=sim.houses().get(owner).expect("launched house still registered");
        (!house.is_defeated()).then_some(seat)
    }).collect();
    one_surviving_side(&survivors, owners.len(), |i| cfg.seats[i].team)
}

/// Winning seats in seat order; empty is a draw. Houses the engine declared
/// winners take precedence. Otherwise the survivors win once they are a single
/// seat or a single team and someone has been eliminated.
fn winners(sim: &Simulation, owners: &[InternedId], cfg: &MatchConfig) -> Vec<usize> {
    let houses: Vec<_> = owners
        .iter()
        .map(|owner| {
            sim.houses()
                .get(owner)
                .expect("launched house still registered")
        })
        .collect();
    let lost = |h: &vera20k_core::sim::house_state::HouseState| h.has_lost() || h.is_defeated();
    let all = houses.len();
    let won: Vec<_> = (0..all)
        .filter(|&i| houses[i].has_won() && !lost(houses[i]))
        .collect();
    if !won.is_empty() {
        return if won.len() < all { won } else { Vec::new() };
    }
    let survivors: Vec<_> = (0..all).filter(|&i| !lost(houses[i])).collect();
    if one_surviving_side(&survivors, all, |i| cfg.seats[i].team) {
        survivors
    } else {
        Vec::new()
    }
}
