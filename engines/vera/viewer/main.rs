//! Desktop spectator entry; the vendored client still owns the event loop.
use anyhow::{Result, ensure};
use std::{ffi::OsStr, process::ExitCode};

const HELP: &str = "\
ra-arena-viewer --arena-follow <path> --ra2-dir <dir>
ra-arena-viewer --arena-replay <file> --ra2-dir <dir> [--replay-capture <absolute-new.png>]
ra-arena-viewer --arena-control <stdin|pipe> [--arena-replay <file>] [--offscreen] [--resolution WxH] [--lock-view 1|2] --ra2-dir <dir>
Modified build, based on VERA20K";

fn main() -> Result<ExitCode> {
    let first = std::env::args_os().nth(1);
    let mut args = std::env::args_os().skip(1);
    if args.any(|arg| arg == "--arena-replay")
        && let Some(path) = args.next()
        && let Some(status) = ra_arena_live_replay::engine::dispatch(
            std::path::Path::new(&path), "ra-arena-viewer",
        )?
    {
        return Ok(ExitCode::from(status.code().and_then(|n| n.try_into().ok()).unwrap_or(1)));
    }
    match first.as_deref().and_then(OsStr::to_str) {
        Some("--version") => {
            println!(
                "ra-arena-viewer {} ({}) — Modified build, based on VERA20K",
                env!("CARGO_PKG_VERSION"), ra_arena_live_replay::engine::IDENTITY
            );
            return Ok(ExitCode::SUCCESS);
        }
        None | Some("--help" | "-h") => {
            println!("{HELP}");
            return Ok(ExitCode::SUCCESS);
        }
        Some("--arena-control") => {
            vera20k::entry::init_logging();
            return vera20k::entry::arena_control(std::env::args_os().skip(2)).map(|()| ExitCode::SUCCESS);
        }
        other => ensure!(
            matches!(other, Some("--arena-follow" | "--arena-replay")),
            "{HELP}"
        ),
    }
    vera20k::entry::init_logging();
    let code = vera20k::entry::finish(vera20k::entry::run(false))?;
    Ok(ExitCode::from(u8::try_from(code)?))
}
