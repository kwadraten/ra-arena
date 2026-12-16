//! Select a trusted local executable before decoding a completed replay.
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    env,
    io::BufReader,
    path::Path,
    process::{Command, ExitStatus},
};

const ADAPTIVE: &str =
    "vera=0.5.0 upstream=5659482509ef8fa90fda3abf5377962c9463bd5c patch=arena-adaptive-1";
#[cfg(vera_adaptive)]
pub const IDENTITY: &str = ADAPTIVE;
#[cfg(not(vera_adaptive))]
pub const IDENTITY: &str = BASELINE;
const BASELINE: &str =
    "vera=0.4.9 upstream=f46268e28d6e987c5215e007f5135b5a49f8d723 patch=arena-2";

const PREVIOUS: &str =
    "vera=0.4.9 upstream=f46268e28d6e987c5215e007f5135b5a49f8d723 patch=arena-1";

#[derive(Deserialize)]
struct Version {
    version: u32,
    #[serde(default)]
    arena_defense: bool,
}

#[derive(Deserialize)]
struct Metadata {
    arena_engine: Option<String>,
    header: Version,
    startup: Option<Version>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Local,
    Legacy,
    Adaptive,
}

fn route(reader: impl std::io::Read) -> Result<Route> {
    let meta: Metadata = serde_json::from_reader(reader).context("invalid replay metadata")?;
    if let Some(start) = meta.startup {
        ensure!(
            !start.arena_defense || meta.arena_engine.as_deref().is_some_and(|id| id == IDENTITY || id == ADAPTIVE),
            "incompatible defense clock"
        );
        ensure!(
            start.version == 6,
            "unsupported replay startup {}",
            start.version
        );
    }
    let key = (meta.arena_engine.as_deref(), meta.header.version);
    if cfg!(vera_adaptive) {
        ensure!(key == (Some(ADAPTIVE), 7), "expected native-vera replay");
        return Ok(Route::Local);
    }
    match key {
        (Some(ADAPTIVE), 7) => Ok(Route::Adaptive),
        (Some(BASELINE | PREVIOUS) | None, 7) => Ok(Route::Local),
        // v0.4.3 Arena logs predate the provenance field.
        (None, 6) => Ok(Route::Legacy),
        _ => bail!("incompatible engine or diagnostic replay version"),
    }
}

pub fn dispatch(path: &Path, program: &str) -> Result<Option<ExitStatus>> {
    let reader = vera20k_core::sim::replay::replay_reader(path)?;
    let route = route(BufReader::new(reader))?;
    if route == Route::Local {
        return Ok(None);
    }
    // Never resolve programs relative to a replay, the working directory, or PATH.
    ensure!(
        matches!(program, "ra-arena-vera" | "ra-arena-viewer"),
        "invalid program"
    );
    let exe = env::current_exe()?;
    if route == Route::Adaptive {
        let companion = exe.with_file_name(format!("{program}-adaptive{}", env::consts::EXE_SUFFIX));
        let mut cmd = Command::new(&companion);
        let mut args = env::args_os().skip(1);
        if program == "ra-arena-viewer" {
            ensure!(args.next().as_deref() == Some(std::ffi::OsStr::new("--arena-replay")),
                "native-vera supports desktop --arena-replay only");
            cmd.arg("--replay");
        }
        return cmd.args(args).status().map(Some).with_context(|| format!(
            "cannot launch {}. Install with python tools/build-native-vera.py", companion.display()));
    }
    let root = exe
        .ancestors()
        .find(|p| p.file_name().is_some_and(|s| s == "target"))
        .and_then(Path::parent)
        .context("install the matching v0.4.3 tools under runtime/vera-legacy/0.4.3")?;
    let legacy = root
        .join("runtime/vera-legacy/0.4.3")
        .join(format!("{program}{}", env::consts::EXE_SUFFIX));
    let status = Command::new(&legacy)
        .args(env::args_os().skip(1))
        .status()
        .with_context(|| format!("cannot launch v0.4.3 tool {}", legacy.display()))?;
    Ok(Some(status))
}

#[cfg(all(test, not(vera_adaptive)))]
mod tests {
    use super::*;

    #[test]
    fn adaptive_requires_its_own_identity() {
        let data = serde_json::json!({"arena_engine":ADAPTIVE,"header":{"version":7},"startup":{"version":6}});
        assert_eq!(route(data.to_string().as_bytes()).unwrap(), Route::Adaptive);
    }

    #[test]
    fn defense_clock_requires_the_new_engine_but_old_starts_still_play() {
        for engine in [None, Some(PREVIOUS), Some(IDENTITY)] {
            let mut data = serde_json::json!({
                "arena_engine":engine, "header":{"version":7}, "startup":{"version":6}
            });
            assert_eq!(route(data.to_string().as_bytes()).unwrap(), Route::Local);
            data["startup"]["arena_defense"] = true.into();
            assert_eq!(route(data.to_string().as_bytes()).is_ok(), engine == Some(IDENTITY));
        }
    }

    #[test]
    fn routing_uses_diagnostic_version_and_engine_never_startup_alone() {
        for (version, old) in [(6, true), (7, false)] {
            let data = serde_json::json!({"header":{"version":version},"startup":{"version":6}});
            assert_eq!(route(data.to_string().as_bytes()).unwrap() == Route::Legacy, old);
        }
        for (version, engine, startup) in [(6, IDENTITY, 6), (7, "unknown", 6), (7, IDENTITY, 7)] {
            let data = serde_json::json!({"arena_engine":engine,"header":{"version":version},"startup":{"version":startup}});
            assert!(route(data.to_string().as_bytes()).is_err());
        }
    }
}
