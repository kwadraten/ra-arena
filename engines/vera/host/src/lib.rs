#![forbid(unsafe_code)]

pub mod actions;
pub mod config;
pub mod contacts;
pub mod controllers;
pub mod launch;
pub mod policy;
pub mod protocol;
pub mod replay;
pub mod view;

use std::{
    collections::HashSet,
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

use actions::{Checks, MOBILE_LANES, factory};
use config::MatchConfig;
use controllers::Mode;
use launch::NativeAiProof;
use protocol::{Reply, read_reply, write_view};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchResult {
    pub status: &'static str,
    pub winner: Option<&'static str>,
    pub reason: &'static str,
    pub frames: u64,
    pub orders_sent: [u64; 2],
    pub state_hash: String,
    pub rules_hash: String,
    pub map_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_ai_proof: Option<NativeAiProof>,
}

pub fn run(
    cfg: &MatchConfig,
    retail: &Path,
    replay_out: &Path,
    modes: [Mode; 2],
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<MatchResult> {
    run_live(cfg, retail, replay_out, modes, input, output, None, false)
}

pub fn run_live(
    cfg: &MatchConfig,
    retail: &Path,
    replay_out: &Path,
    modes: [Mode; 2],
    input: &mut impl BufRead,
    output: &mut impl Write,
    live_out: Option<&Path>,
    realtime: bool,
) -> Result<MatchResult> {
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
    modes: [Mode; 2],
    input: &mut impl BufRead,
    output: &mut impl Write,
    mut live: Option<&mut ra_arena_live_replay::Writer>,
    realtime: bool,
) -> Result<MatchResult> {
    let started = Instant::now();
    ensure!(
        !replay_out.exists(),
        "replay output already exists: {}",
        replay_out.display()
    );
    let mut game = launch::launch(retail, cfg)?;
    let native_ai_proof = cfg
        .native_ai_side
        .map(|_| launch::prove_native_ai(game.scene.sim(), game.owners))
        .transpose()?;
    let mut log = replay::start(&mut game, cfg)?;
    let controlled = &game.owners[..cfg.controlled_seats()];
    if let Some(live) = live.as_mut() {
        live.startup(&log)?;
    }
    let mut orders_sent = [0; 2];
    let mut ack = [0; 2];
    let mut admitted = [0; 2];
    let mut delivered = [0; 2];
    let mut peak_contacts = [0; 2];
    let mut history: [[HashSet<u64>; 2]; 2] = Default::default();
    let mut commands = Vec::with_capacity(10);
    let mut deliveries = Vec::with_capacity(8);
    let sim_started = Instant::now();
    let period = Duration::from_secs_f64(1.0 / f64::from(log.header.tick_hz));
    let mut deadline = sim_started + period;
    let ended = loop {
        let sim = game.scene.sim();
        let frame = sim.session().tick();
        if frame >= cfg.max_frames {
            break false;
        }
        commands.clear();
        deliveries.clear();
        if frame.is_multiple_of(cfg.interval_frames) {
            for (seat, &owner) in controlled.iter().enumerate() {
                let checks = Checks {
                    sim,
                    rules: &game.scene.runtime.resources.rules,
                    owner,
                };
                let mut view = view::observe(&checks, ack[seat]);
                peak_contacts[seat] = peak_contacts[seat].max(view.enemies.len());
                history[seat].rotate_right(1);
                history[seat][0] = std::mem::take(&mut view.contacts);
                let order = if modes[seat] == Mode::Stdio {
                    write_view(output, seat, &view.tsv)?;
                    match read_reply(input, seat)? {
                        Reply::Order { seq, order } if seq > ack[seat] => {
                            ack[seat] = seq;
                            orders_sent[seat] += 1;
                            order
                        }
                        _ => None,
                    }
                } else {
                    let order = modes[seat].scripted_order(&view);
                    if order.is_some() {
                        orders_sent[seat] += 1;
                        ack[seat] += 1;
                    }
                    order
                };
                // Today the protocol supplies zero or one order. Admission
                // itself is per order, so a future batch can preserve bot order.
                for order in order.into_iter() {
                    if view.orders.contains(&order)
                        && (!matches!(
                            order.kind.scope(),
                            actions::Scope::Target | actions::Scope::TransportTarget
                        ) || view.own.iter().any(|o| o.id == order.arg1)
                            || history[seat].iter().any(|ids| ids.contains(&order.arg1)))
                        && let Some(command) = checks.validate(&order)
                    {
                        commands.push(CommandEnvelope::new(owner, frame + 1, command));
                    }
                }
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
        let hash = next.tick.state_hash;
        ensure!(
            !next.tick.frame_committed || hash.is_some(),
            "missing committed frame hash"
        );
        if hash.is_some() {
            let accepted = next.take_admitted_commands();
            for cmd in &accepted {
                if !matches!(cmd.payload, Command::PlaceProducedMobile { .. })
                    && let Some(seat) = game.owners.iter().position(|&id| id == cmd.owner)
                {
                    admitted[seat] += 1;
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
            log.record_tick(next.tick.tick, accepted, hash);
            if realtime {
                let now = Instant::now();
                std::thread::sleep(deadline.saturating_duration_since(now));
                // Do not burst to repay time spent waiting on a controller.
                deadline = deadline.max(now) + period;
            }
            if let Some(live) = live.as_mut() {
                live.frame(log.ticks.last().expect("just recorded a replay tick"))?;
            }
        }
        if next.tick.terminal_score_finalized || !next.tick.frame_committed {
            break true;
        }
    };
    let sim_ms = sim_started.elapsed().as_secs_f64() * 1000.0;
    let sim = game.scene.sim();
    if native_ai_proof.is_some() {
        launch::prove_native_ai(sim, game.owners)?;
    }
    let frames = sim.session().tick();
    let (status, winner, reason) = if ended {
        let winner = winner(sim, game.owners);
        (
            "finished",
            winner,
            if winner.is_some() {
                "VERA victory"
            } else {
                "VERA draw"
            },
        )
    } else {
        ("timeout", None, "maxFrames reached")
    };
    let state_hash = format!("{:016x}", sim.state_hash());
    log.finish(sim);
    replay::write(&log, replay_out)?;
    for (seat, mode) in modes.into_iter().take(controlled.len()).enumerate() {
        if mode == Mode::Stdio {
            let phase = match winner {
                Some(winner) if winner == SEATS[seat] => "win",
                Some(_) => "loss",
                None => "draw",
            };
            write_view(output, seat, &view::terminal(frames, phase, ack[seat]))?;
        }
    }
    if let Some(live) = live {
        live.seal(log.ending().expect("completed replay has an ending"))?;
    }
    eprintln!(
        "admitted={admitted:?} mobileDelivered={delivered:?} peakEnemyContacts={peak_contacts:?} \
        stepMs={sim_ms:.1} ms/frame={:.3} wallMs={:.1}",
        sim_ms / frames.max(1) as f64,
        started.elapsed().as_secs_f64() * 1000.0
    );
    Ok(MatchResult {
        status,
        winner,
        reason,
        frames,
        orders_sent,
        state_hash,
        rules_hash: format!("{:016x}", log.header.rules_hash),
        map_hash: format!("{:016x}", game.scene.map.ini.content_hash()),
        native_ai_proof,
    })
}

const SEATS: [&str; 2] = ["p1", "p2"];

fn winner(sim: &Simulation, owners: [InternedId; 2]) -> Option<&'static str> {
    let [a, b] = owners.map(|owner| {
        sim.houses()
            .get(&owner)
            .expect("launched house still registered")
    });
    let lost = |h: &vera20k_core::sim::house_state::HouseState| h.has_lost() || h.is_defeated();
    match (a.has_won(), b.has_won(), lost(a), lost(b)) {
        (true, false, false, _) | (false, false, false, true) => Some(SEATS[0]),
        (false, true, _, false) | (false, false, true, false) => Some(SEATS[1]),
        _ => None,
    }
}
