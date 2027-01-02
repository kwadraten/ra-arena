//! Select a trusted local executable before decoding a completed replay.
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    env,
    io::BufReader,
    path::Path,
    process::{Command, ExitStatus},
};

pub const IDENTITY: &str =
    "vera=0.5.4 upstream=1ebc53b1a7bad5f46c19577e611f12b13ff0e1c4 patch=arena-5";

pub const ARENA_4: &str =
    "vera=0.5.4 upstream=1ebc53b1a7bad5f46c19577e611f12b13ff0e1c4 patch=arena-4";

#[derive(Deserialize)]
struct Version {
    version: u32,
    #[serde(default)]
    arena_defense: bool,
    #[serde(default)]
    arena_ra2: bool,
    #[serde(default)]
    arena_placed_buildings: bool,
}

#[derive(Deserialize)]
struct Metadata {
    arena_engine: Option<String>,
    header: Version,
    startup: Option<Version>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Local { ra2: bool },
    Legacy,
}

fn route(reader: impl std::io::Read) -> Result<Route> {
    let meta: Metadata = serde_json::from_reader(reader).context("invalid replay metadata")?;
    let ra2 = meta.startup.as_ref().is_some_and(|s| s.arena_ra2);
    if let Some(start) = meta.startup {
        ensure!(
            !(start.arena_defense || ra2) || matches!(meta.arena_engine.as_deref(), Some(IDENTITY | ARENA_4)),
            "incompatible Arena startup"
        );
        ensure!(
            start.arena_placed_buildings == (meta.arena_engine.as_deref() == Some(IDENTITY)),
            "incompatible Arena startup"
        );
        ensure!(
            start.version == 6,
            "unsupported replay startup {}",
            start.version
        );
    }
    let key = (meta.arena_engine.as_deref(), meta.header.version);
    match key {
        (Some(IDENTITY | ARENA_4) | None, 7) => Ok(Route::Local { ra2 }),
        // v0.4.3 Arena logs predate the provenance field.
        (None, 6) => Ok(Route::Legacy),
        _ => bail!("incompatible engine or diagnostic replay version"),
    }
}

pub fn dispatch(path: &Path, program: &str) -> Result<Option<ExitStatus>> {
    let reader = vera20k_core::sim::replay::replay_reader(path)?;
    let route = route(BufReader::new(reader))?;
    if let Route::Local { ra2 } = route {
        vera20k_core::util::ra2_launch::set(ra2);
        return Ok(None);
    }
    // Never resolve programs relative to a replay, the working directory, or PATH.
    ensure!(
        matches!(program, "ra-arena-vera" | "ra-arena-viewer"),
        "invalid program"
    );
    let exe = env::current_exe()?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ra2_requires_matching_engine() {
        let mut data = serde_json::json!({"arena_engine":IDENTITY,"header":{"version":7},"startup":{"version":6,"arena_ra2":true,"arena_placed_buildings":true}});
        assert_eq!(route(data.to_string().as_bytes()).unwrap(), Route::Local { ra2: true });
        data["arena_engine"] = ARENA_4.into();
        assert!(route(data.to_string().as_bytes()).is_err());
        data["startup"]["arena_placed_buildings"] = false.into();
        assert_eq!(route(data.to_string().as_bytes()).unwrap(), Route::Local { ra2: true });
        data["arena_engine"] = "obsolete".into();
        assert!(route(data.to_string().as_bytes()).is_err());
    }

    #[test]
    fn defense_clock_requires_the_new_engine_but_old_starts_still_play() {
        for engine in [None, Some(ARENA_4), Some(IDENTITY)] {
            let mut data = serde_json::json!({
                "arena_engine":engine, "header":{"version":7}, "startup":{"version":6, "arena_placed_buildings":engine == Some(IDENTITY)}
            });
            assert_eq!(route(data.to_string().as_bytes()).unwrap(), Route::Local { ra2: false });
            data["startup"]["arena_defense"] = true.into();
            assert_eq!(route(data.to_string().as_bytes()).is_ok(), engine.is_some());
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
