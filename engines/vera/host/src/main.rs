use std::{
    env,
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result, bail, ensure};
use ra_arena_vera::{
    config::{MatchConfig, game_dir},
    controllers::Mode,
    replay, run_live,
};

const HELP: &str = "\
ra-arena-vera run --config FILE --replay-out FILE [--ra2-dir DIR] [--controller MODE [--controller MODE]]
    [--live-out FILE_OR_PIPE] [--live-pace realtime]
ra-arena-vera verify --replay FILE [--ra2-dir DIR]
MODE: stdio (default), idle, scripted. Native AI skirmish accepts only one controller.";

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let verb = args.next().context(HELP)?;
    if verb == "--version" {
        println!("ra-arena-vera {} (VR1 v5)", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if verb == "--help" || verb == "-h" {
        println!("{HELP}");
        return Ok(());
    }
    let mut config = None;
    let mut out = None;
    let mut replay_path = None;
    let mut live_out = None;
    let mut realtime = false;
    let mut retail = None;
    let mut controllers = Vec::new();
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .with_context(|| format!("missing value for {}", flag.to_string_lossy()))?;
        let slot = match flag.to_str() {
            Some("--config") if verb == "run" => &mut config,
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
            Some("--replay") if verb == "verify" => &mut replay_path,
            Some("--ra2-dir") => &mut retail,
            Some("--controller") if verb == "run" => {
                for mode in value
                    .to_str()
                    .context("controller must be UTF-8")?
                    .split(',')
                {
                    controllers.push(Mode::parse(mode)?);
                    ensure!(controllers.len() <= 2, "specify at most two controllers");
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
    if verb == "run" {
        let cfg = MatchConfig::load(&config.context("--config is required")?)?;
        ensure!(
            controllers.len() <= cfg.controlled_seats(),
            "too many controllers for this match"
        );
        let modes = match controllers[..] {
            [] => [Mode::Stdio; 2],
            [mode] => [mode; 2],
            [a, b] => [a, b],
            _ => unreachable!(),
        };
        let retail = game_dir(retail)?;
        let mut stdout = io::stdout().lock();
        let result = run_live(
            &cfg,
            &retail,
            &out.context("--replay-out is required")?,
            modes,
            &mut io::stdin().lock(),
            &mut stdout,
            live_out.as_deref(),
            realtime,
        )?;
        writeln!(stdout, "RESULT {}", serde_json::to_string(&result)?)?;
    } else if verb == "verify" {
        replay::verify(
            &game_dir(retail)?,
            &replay_path.context("--replay is required")?,
        )?;
    } else {
        bail!("{HELP}");
    }
    Ok(())
}
