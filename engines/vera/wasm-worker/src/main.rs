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

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = args
        .next()
        .map(std::path::PathBuf::from)
        .unwrap_or(std::env::current_exe()?.with_file_name("bot.wasm"));
    let bytes = read_module(&path)?;

    if let Some(flag) = args.next() {
        ensure!(
            flag == "--check" && args.next().is_none(),
            "usage: ra-arena-wasm-worker [bot.wasm [--check]]"
        );
        load(&bytes)?;
        return Ok(());
    }
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    ensure!(
        line(&mut input, 16)?.as_deref() == Some(b"BOOT"),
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
        serde_json::json!({"type":"ready","protocolVersion":2,"name":"WasmBot","version":"1","capability":abi::MATCH_CAPABILITY})
    )?;
    output.flush()?;
    let mut seat = seat::Seat::default();
    let mut initial = true;
    while let Some(bytes) = line(&mut input, 1_048_576)? {
        let view: model::BotView = serde_json::from_slice(&bytes).context("invalid BotView")?;
        let tick = view.tick;
        seat.observe(view)?;
        // Separate backstop for unmetered test hosts. Arena charges process CPU.
        let mut remaining = 4_000_000_000u64;
        let calls = if initial {
            &[Export::Init, Export::ScenarioStart, Export::Frame][..]
        } else {
            &[Export::Frame][..]
        };
        initial = false;
        for &callback in calls {
            match module.call(callback, remaining, &mut seat) {
                Ok(used) => remaining = remaining.saturating_sub(used),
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
