mod map_info;

use std::{
    env,
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result, bail, ensure};
use ra_arena_vera::{
    config::{MAX_SEATS, MatchConfig, game_dir},
    controllers::Mode,
    replay, run_reviewable,
};
use vera20k_core::{
    assets::asset_manager::{AssetManager, MediaArchiveMode},
    map::{
        source::{self, LoadedMapSource, TransferMapSource},
    },
};

const HELP: &str = "\
ra-arena-vera run --config FILE --replay-out FILE [--review-orders FILE] [--ra2-dir DIR] [--controller MODE [--controller MODE]]
    [--live-out FILE_OR_PIPE] [--live-pace realtime] [--order-receipts SEAT]
ra-arena-vera verify --replay FILE [--ra2-dir DIR] [--config MATCH_FILE [--rules-at SEAT,FRAME] [--review-snapshots FILE] [--review-frame FRAME] [--trace-views SEAT]]
ra-arena-vera retail-map --name NAME [--out FILE] [--ra2-dir DIR] [--ra2]
ra-arena-vera mode-info --stock-mode ROW [--ra2-dir DIR] [--ra2]
ra-arena-vera map-catalog [--ra2-dir DIR] [--ra2]
ra-arena-vera map-info --name NAME_OR_FILE [--ra2-dir DIR] [--ra2]
MODE: stdio (default), idle, scripted; one per controlled seat, or one for all.
Native AI seats take no controller.";

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let verb = args.next().context(HELP)?;
    if verb == "--version" {
        println!(
            "ra-arena-vera {} (VR1 v6; {}; replay=7; startup=6; order-receipts; multi-seat; stock-mode-v1; crates-v1; shroud-v1; trace-views-v1; public-visuals-v1; review-v2; postgame-orders-v1; stock-layer-hash-v2; stock-layer-pin-v1; map-pin; match-info-v1; public-rules-v3; production-lanes-v1; rule-chunks-v1; defense-v1; defense-v2; defense-clock-v1; unverified-objective-v1; coop-seats-v1;terrain-gems;harvest-cargo;terrain-delta;map-objects;transport-cargo-v1;unit-state-v1;observations-v1;terrain-intel-v1;command-events-v1;placeable-v1;player-roster;strategic-movement;native-paths-v1;own-veterancy;map-knowledge;superweapon-timers;undeploy; identity-v1; native-vera-fair-v1; ra2-v1; stop-repair-v1; surrender-v1)",
            env!("CARGO_PKG_VERSION"), ra_arena_live_replay::engine::IDENTITY
        );
        return Ok(());
    }
    if verb == "--help" || verb == "-h" {
        println!("{HELP}");
        return Ok(());
    }
    let mut config = None;
    let mut out = None;
    let mut review_path = None;
    let mut replay_path = None;
    let mut live_out = None;
    let mut realtime = false;
    let mut rules_at = None;
    let mut trace_seat = None;
    let mut review_frame = None;
    let mut receipt_seat = None;
    let mut retail = None;
    let mut map_name = None;
    let mut stock_mode = None;
    let mut controllers = Vec::new();
    let mut ra2 = false;
    while let Some(flag) = args.next() {
        if flag == "--ra2" && matches!(verb.to_str(), Some("mode-info" | "map-info" | "map-catalog" | "retail-map")) {
            ensure!(!ra2, "duplicate --ra2");
            ra2 = true;
            continue;
        }
        let value = args
            .next()
            .with_context(|| format!("missing value for {}", flag.to_string_lossy()))?;
        let slot = match flag.to_str() {
            Some("--stock-mode") if verb == "mode-info" => {
                ensure!(stock_mode.is_none(), "duplicate --stock-mode");
                stock_mode = Some(value.to_str().context("invalid stock mode")?.parse::<i32>()?);
                continue;
            }
            Some("--config") if verb == "run" || verb == "verify" => &mut config,
            Some("--review-orders") if verb == "run" => &mut review_path,
            Some("--review-snapshots") if verb == "verify" => &mut review_path,
            Some("--replay-out") if verb == "run" => &mut out,
            Some("--live-out") if verb == "run" => &mut live_out,
            Some("--live-pace") if verb == "run" => {
                ensure!(
                    !realtime && value == "realtime",
                    "--live-pace accepts realtime once"
                );
                realtime = true;
                continue;
            }
            Some("--order-receipts") if verb == "run" => {
                ensure!(receipt_seat.is_none(), "duplicate --order-receipts");
                receipt_seat = Some(
                    value
                        .to_str()
                        .and_then(|s| s.parse::<usize>().ok())
                        .filter(|&seat| seat < MAX_SEATS)
                        .with_context(|| {
                            format!("--order-receipts requires a seat 0..{}", MAX_SEATS - 1)
                        })?,
                );
                continue;
            }
            Some("--review-frame") if verb == "verify" => {
                ensure!(review_frame.is_none(), "duplicate review frame");
                review_frame = Some(value.to_str().context("frame")?.parse::<u64>()?);
                continue;
            }
            Some("--trace-views") if verb == "verify" => {
                ensure!(trace_seat.is_none(), "duplicate trace seat");
                trace_seat = Some(value.to_str().context("seat")?.parse::<usize>()?);
                continue;
            }
            Some("--rules-at") if verb == "verify" => {
                ensure!(rules_at.is_none(), "duplicate --rules-at");
                let (seat, frame) = value.to_str().and_then(|s| s.split_once(','))
                    .context("--rules-at requires SEAT,FRAME (zero-based)")?;
                rules_at = Some((seat.parse::<usize>()?, frame.parse::<u64>()?));
                continue;
            }
            Some("--replay") if verb == "verify" => &mut replay_path,
            Some("--name") if verb == "retail-map" || verb == "map-info" => &mut map_name,
            Some("--out") if verb == "retail-map" => &mut out,
            Some("--ra2-dir") => &mut retail,
            Some("--controller") if verb == "run" => {
                for mode in value
                    .to_str()
                    .context("controller must be UTF-8")?
                    .split(',')
                {
                    controllers.push(Mode::parse(mode)?);
                    ensure!(
                        controllers.len() <= MAX_SEATS,
                        "specify at most {MAX_SEATS} controllers"
                    );
                }
                continue;
            }
            _ => bail!("unknown option {}\n{HELP}", flag.to_string_lossy()),
        };
        ensure!(
            slot.replace(PathBuf::from(value)).is_none(),
            "duplicate option {}",
            flag.to_string_lossy()
        );
    }
    vera20k_core::util::ra2_launch::set(ra2);
    if verb == "run" {
        let cfg = MatchConfig::load(&config.context("--config is required")?)?;
        ensure!(
            controllers.len() <= cfg.controlled_seats(),
            "too many controllers for this match"
        );
        vera20k_core::util::ra2_launch::set(cfg.ra2);
        let modes = if controllers.is_empty() {
            vec![Mode::Stdio]
        } else {
            controllers
        };
        let retail = game_dir(retail)?;
        let mut stdout = io::stdout().lock();
        let result = run_reviewable(
            &cfg,
            &retail,
            &out.context("--replay-out is required")?,
            &modes,
            &mut io::stdin().lock(),
            &mut stdout,
            live_out.as_deref(),
            realtime,
            receipt_seat,
            review_path.as_deref(),
        )?;
        writeln!(stdout, "RESULT {}", serde_json::to_string(&result)?)?;
    } else if verb == "verify" {
        let path = replay_path.context("--replay is required")?;
        if let Some(status) = ra_arena_live_replay::engine::dispatch(&path, "ra-arena-vera")? {
            std::process::exit(status.code().unwrap_or(1));
        }
        replay::verify_projected(&game_dir(retail)?, &path, config.as_deref(), rules_at, review_path.as_deref(), trace_seat, review_frame)?;
    } else if verb == "mode-info" {
        let row = stock_mode.context("--stock-mode is required")?;
        let layer = ra_arena_vera::launch::mode_info(&game_dir(retail)?, row, ra2)?;
        println!("{}", serde_json::to_string(&layer)?);
    } else if verb == "map-catalog" {
        let retail = game_dir(retail)?;
        let assets = AssetManager::new(&retail, MediaArchiveMode::STOCK_DIGITAL)?
            .with_ini_roots(&ra_arena_vera::launch::ini_roots(ra2))?;
        println!("{}", serde_json::to_string(&map_info::catalog(&assets, None)?)?);
    } else if verb == "map-info" {
        let name = map_name.context("--name is required")?;
        let name = name.to_str().context("map name must be UTF-8")?;
        let retail = game_dir(retail)?;
        let assets = AssetManager::new(&retail, MediaArchiveMode::STOCK_DIGITAL)?
            .with_ini_roots(&ra_arena_vera::launch::ini_roots(ra2))?;
        let loaded = source::load_map_ini_by_name_or_path_with_assets(&retail, name, &assets)?;
        let mut info = map_info::describe(&loaded.ini)?;
        if let LoadedMapSource::Mix { logical_name, .. } = &loaded.source {
            info["catalogCandidates"] = map_info::catalog(&assets, Some(logical_name))?.into();
        }
        info["sourceSha256"] = match loaded.source {
            LoadedMapSource::Loose { source_sha256, .. }
            | LoadedMapSource::Mix { source_sha256, .. }
            | LoadedMapSource::Bundled { source_sha256, .. } => source_sha256.into(),
            _ => serde_json::Value::Null,
        };
        println!("{info}");
    } else if verb == "retail-map" {
        let name = map_name.context("--name is required")?;
        let name = name.to_str().context("map name must be UTF-8")?;
        ensure!(
            source::is_logical_name(name) && !name.contains(['/', '\\']),
            "expected a retail map filename"
        );
        let retail = game_dir(retail)?;
        let assets = AssetManager::new(&retail, MediaArchiveMode::STOCK_DIGITAL)?
            .with_ini_roots(&ra_arena_vera::launch::ini_roots(ra2))?;
        let map = source::map_source_identity(&retail, name, &assets)?;
        ensure!(
            matches!(&map, LoadedMapSource::Mix { .. }),
            "{name} must come from the retail MIX, not a loose override"
        );
        if let Some(path) = out {
            let TransferMapSource::Memory(bytes) =
                source::prepare_transfer_map_source(&map, &assets)?
            else {
                bail!("{name} did not resolve to a MIX entry");
            };
            std::fs::File::create_new(path)?.write_all(&bytes)?;
        }
        println!("{}", serde_json::to_string(&map)?);
    } else {
        bail!("{HELP}");
    }
    Ok(())
}
