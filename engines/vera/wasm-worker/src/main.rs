//! One process per seat. The module receives only the public v2 snapshot.
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{self, BufRead, Read, Write},
    path::Path,
};
use vera20k_wasm_ext::{Export, Limits, SIM_IMPORT_MODULE, SimModule};
use wasmparser::{Parser, Payload, TypeRef};

#[allow(dead_code)]
#[path = "../../../../protocol/generated/rust/wasm.rs"]
mod abi;
#[path = "../../../../protocol/generated/rust/model.rs"]
mod model;
mod seat;

fn load(bytes: &[u8]) -> Result<SimModule> {
    ensure!(bytes.len() as u64 <= abi::FILE_BYTES, "module too large");
    for item in Parser::new(0).parse_all(bytes) {
        match item? {
            Payload::StartSection { .. } => bail!("start section is forbidden"),
            Payload::ImportSection(imports) => {
                for entry in imports.into_imports() {
                    let entry = entry?;
                    ensure!(
                        entry.module == SIM_IMPORT_MODULE
                            && matches!(entry.ty, TypeRef::Func(_))
                            && abi::IMPORTS.contains(&entry.name),
                        "unsupported import {}::{}",
                        entry.module,
                        entry.name
                    );
                }
            }
            Payload::MemorySection(memories) => {
                for mem in memories {
                    let mem = mem?;
                    ensure!(
                        !mem.memory64 && !mem.shared && mem.initial <= abi::MEMORY_BYTES / 65536,
                        "invalid bot memory"
                    );
                }
            }
            _ => {}
        }
    }
    let module = SimModule::load(bytes, Limits::BOT).map_err(|e| anyhow::anyhow!("{e}"))?;
    ensure!(
        module.has_export(Export::Frame),
        "missing on_frame callback"
    );
    Ok(module)
}

fn read_module(path: &Path) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path)?
        .take(abi::FILE_BYTES + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= abi::FILE_BYTES, "module too large");
    Ok(data)
}

fn line(input: &mut impl BufRead, max: usize) -> Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    if input.take(max as u64 + 2).read_until(b'\n', &mut buf)? == 0 {
        return Ok(None);
    }
    ensure!(buf.pop() == Some(b'\n'), "missing newline");
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    ensure!(buf.len() <= max, "oversize input");
    Ok(Some(buf))
}

// A complete JSON body must validate before even the first guest callback.
fn observation(input: &mut impl BufRead, first: Vec<u8>) -> Result<Vec<u8>> {
    use sha2::{Digest, Sha256};
    if !first.starts_with(abi::OBS_PREFIX.as_bytes()) {
        return Ok(first);
    }
    ensure!(first.len() <= 96, "invalid observation header");
    let mut fields = std::str::from_utf8(&first[abi::OBS_PREFIX.len()..])?.split(' ');
    let size = fields.next().context("missing size")?.parse::<usize>()?;
    ensure!(
        size > abi::PART_BYTES && size <= abi::OBSERVATION_BYTES,
        "invalid size"
    );
    let count = size.div_ceil(abi::PART_BYTES);
    let declared = fields.next().context("missing count")?;
    let digest = fields.next().context("missing digest")?;
    ensure!(
        fields.next().is_none()
            && declared == count.to_string()
            && digest.len() == 64
            && first == format!("{}{size} {count} {digest}", abi::OBS_PREFIX).as_bytes(),
        "invalid frame header"
    );
    let mut body = Vec::with_capacity(size);
    for index in 0..count {
        let prefix = format!("{}{index} ", abi::PART_PREFIX);
        let bytes = (size - body.len()).min(abi::PART_BYTES);
        let part = line(input, prefix.len() + bytes)?.context("missing observation part")?;
        ensure!(
            part.len() == prefix.len() + bytes && part.starts_with(prefix.as_bytes()),
            "invalid observation part"
        );
        body.extend_from_slice(&part[prefix.len()..]);
    }
    ensure!(
        format!("{:x}", Sha256::digest(&body)) == digest,
        "observation digest mismatch"
    );
    Ok(body)
}

// Static inspection never runs a callback. Dynamic property IDs and command
// numbers are checked by the host when the module actually calls an import.
fn inspection(bytes: &[u8]) -> Result<serde_json::Value> {
    load(bytes)?;
    let mut imports = Vec::new();
    let mut called = Vec::new();
    let mut ignored = Vec::new();
    for item in Parser::new(0).parse_all(bytes) {
        match item? {
            Payload::ImportSection(section) => {
                for entry in section.into_imports() {
                    imports.push(entry?.name);
                }
            }
            Payload::ExportSection(section) => {
                for entry in section {
                    let entry = entry?;
                    if entry.kind != wasmparser::ExternalKind::Func {
                        continue;
                    }
                    if abi::CALLBACKS.contains(&entry.name) {
                        called.push(entry.name);
                    } else {
                        ignored.push(entry.name);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(serde_json::json!({
        "module": SIM_IMPORT_MODULE, "imports": imports, "callbacks": called,
        "ignoredFunctionExports": ignored, "dynamicChecks": ["properties", "orders", "scopes"]
    }))
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some(std::ffi::OsStr::new("--capabilities")) {
        ensure!(args.next().is_none(), "--capabilities takes no arguments");
        print!("{}", include_str!("../../../../protocol/generated/wasm-abi.json"));
        return Ok(());
    }
    // Only the supervisor selects this profile. The guest never receives process arguments.
    let supervised = first.as_deref() == Some(std::ffi::OsStr::new("--arena"));
    let (path, operation_limit) = if supervised {
        ensure!(
            args.next().is_none(),
            "--arena always loads the local snapshot"
        );
        (
            std::env::current_exe()?.with_file_name("bot.wasm"),
            abi::ARENA_OPS,
        )
    } else {
        (
            first
                .map(std::path::PathBuf::from)
                .unwrap_or(std::env::current_exe()?.with_file_name("bot.wasm")),
            abi::STANDALONE_OPS,
        )
    };
    let bytes = read_module(&path)?;

    let mut measure = false;
    if let Some(flag) = args.next() {
        ensure!(
            (flag == "--check" || flag == "--measure") && args.next().is_none(),
            "usage: ra-arena-wasm-worker [--capabilities | bot.wasm [--check | --measure]]"
        );
        if flag == "--check" {
            println!("{}", inspection(&bytes)?);
            return Ok(());
        }
        measure = true;
    }
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    ensure!(
        line(&mut input, 16)?.as_deref() == Some(abi::BOOT),
        "expected BOOT"
    );
    let mut module = match load(&bytes) {
        Ok(m) => m,
        Err(_) => {
            writeln!(
                output,
                "{}",
                serde_json::json!({
                    "type":"error","category":"protocol_error","message":"module_load"
                })
            )?;
            output.flush()?;
            return Ok(());
        }
    };
    writeln!(
        output,
        "{}",
        serde_json::json!({"type":"ready","protocolVersion":abi::PROTOCOL_VERSION,"name":"WasmBot","version":"1","capability":abi::CHUNK_CAPABILITY})
    )?;
    output.flush()?;
    let mut seat = seat::Seat::default();
    let mut initial = true;
    while let Some(first) = line(&mut input, abi::OBSERVATION_BYTES)? {
        let bytes = match observation(&mut input, first) {
            Ok(body) => body,
            Err(_) => {
                writeln!(
                    output,
                    "{}",
                    serde_json::json!({
                        "type":"error", "category":"protocol_error", "message":"observation_chunks"
                    })
                )?;
                output.flush()?;
                return Ok(());
            }
        };
        let view: model::BotView = serde_json::from_slice(&bytes).context("invalid BotView")?;
        let tick = view.tick;
        seat.observe(view)?;
        // Initialization, scenario start and frame share one decision allowance.
        let mut remaining = operation_limit;
        let calls = if initial {
            &[Export::Init, Export::ScenarioStart, Export::Frame][..]
        } else {
            &[Export::Frame][..]
        };
        initial = false;
        let mut costs = Vec::new();
        for &callback in calls {
            match module.call(callback, remaining, &mut seat) {
                Ok(used) => {
                    if measure && module.has_export(callback) {
                        costs.push((callback.name(), used));
                    }
                    remaining = remaining.saturating_sub(used);
                }
                Err(fault) => {
                    let reason = match fault {
                        vera20k_wasm_ext::Fault::Budget => "operation_limit",
                        vera20k_wasm_ext::Fault::Trap(_) => "trap",
                        _ => "invalid_import_call",
                    };
                    writeln!(
                        output,
                        "{}",
                        serde_json::json!({"type":"error","category":"runtime_error","message":reason})
                    )?;
                    output.flush()?;
                    return Ok(());
                }
            }
        }
        // Standalone diagnostics only. Never put costs on the guest protocol.
        if measure {
            eprintln!("{}", serde_json::json!({
                "tick": tick, "callbacks": costs, "operations": operation_limit - remaining
            }));
        }
        let reply = if seat.refused {
            serde_json::json!({"type":"error","category":"invalid_action","message":"order_batch"})
        } else {
            serde_json::json!({"type":"act","tick":tick,"actionIds":seat.pending})
        };
        writeln!(output, "{reply}")?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
