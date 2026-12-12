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

fn legacy(reader: impl std::io::Read) -> Result<bool> {
    let meta: Metadata = serde_json::from_reader(reader).context("invalid replay metadata")?;
    if let Some(start) = meta.startup {
        ensure!(
            !start.arena_defense || meta.arena_engine.as_deref() == Some(IDENTITY),
            "incompatible defense clock"
        );
        ensure!(
            start.version == 6,
            "unsupported replay startup {}",
            start.version
        );
    }
    match (meta.arena_engine.as_deref(), meta.header.version) {
        (Some(IDENTITY | PREVIOUS) | None, 7) => Ok(false),
        // v0.4.3 Arena logs predate the provenance field.
        (None, 6) => Ok(true),
        _ => bail!("incompatible engine or diagnostic replay version"),
    }
}

pub fn dispatch(path: &Path, program: &str) -> Result<Option<ExitStatus>> {
    let reader = vera20k_core::sim::replay::replay_reader(path)?;
    if !legacy(BufReader::new(reader))? {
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
    fn defense_clock_requires_the_new_engine_but_old_starts_still_play() {
        for engine in [None, Some(PREVIOUS), Some(IDENTITY)] {
            let mut data = serde_json::json!({
                "arena_engine":engine, "header":{"version":7}, "startup":{"version":6}
            });
            assert!(!legacy(data.to_string().as_bytes()).unwrap());
            data["startup"]["arena_defense"] = true.into();
            assert_eq!(legacy(data.to_string().as_bytes()).is_ok(), engine == Some(IDENTITY));
        }
    }

    #[test]
    fn routing_uses_diagnostic_version_and_engine_never_startup_alone() {
        for (version, old) in [(6, true), (7, false)] {
            let data = serde_json::json!({"header":{"version":version},"startup":{"version":6}});
            assert_eq!(legacy(data.to_string().as_bytes()).unwrap(), old);
        }
        for (version, engine, startup) in [(6, IDENTITY, 6), (7, "unknown", 6), (7, IDENTITY, 7)] {
            let data = serde_json::json!({"arena_engine":engine,"header":{"version":version},"startup":{"version":startup}});
            assert!(legacy(data.to_string().as_bytes()).is_err());
        }
    }
}
