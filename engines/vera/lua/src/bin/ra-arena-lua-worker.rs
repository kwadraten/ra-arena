use std::{
    io::{self, BufRead, BufReader, BufWriter, Write},
    process::ExitCode,
    time::Instant,
};

use ra_arena_lua::{
    log::{MAX_ERROR_MESSAGE_CHARS, sanitize_error_text},
    observation::ObservationDto,
    payload::{BotPayload, MAX_BYTES},
    runtime::{ErrorCategory, LuaBot, MAX_DECISIONS},
};
use serde::Serialize;

const PROTOCOL_VERSION: i32 = 2;
const OBSERVATION_BYTES: usize = 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkerPerformance {
    received: i64,
    reply_started: i64,
    json_ms: f64,
    materialize_ms: f64,
    lua_ms: f64,
    gc_pause_ms: f64,
    gen0: i32,
    gen1: i32,
    gen2: i32,
    jit_ms: f64,
    jit_methods: i64,
    jit_il_bytes: i64,
    allocated_bytes: i64,
    heap_bytes: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkerReply<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    protocol_version: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tick: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    action_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    action_ids: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    category: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    log: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    log_truncated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    performance: Option<WorkerPerformance>,
}

impl<'a> WorkerReply<'a> {
    fn empty(kind: &'static str) -> Self {
        Self {
            kind,
            protocol_version: None,
            tick: None,
            action_id: None,
            action_ids: None,
            category: None,
            message: None,
            name: None,
            version: None,
            log: None,
            log_truncated: None,
            instructions: None,
            performance: None,
        }
    }
}

fn main() -> ExitCode {
    if std::env::args_os().len() > 1 {
        return ExitCode::from(2);
    }
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::with_capacity(64 * 1024, stdin.lock());
    let mut writer = BufWriter::with_capacity(64 * 1024, stdout.lock());

    let code = run(&mut reader, &mut writer);
    let _ = writer.flush();
    ExitCode::from(code)
}

fn run(reader: &mut impl BufRead, writer: &mut impl Write) -> u8 {
    let mut redact = true;
    let mut line = Vec::with_capacity(4096);

    let boot = match read_bounded_line(reader, &mut line, 16) {
        Ok(Some(s)) => s,
        _ => {
            let _ = write_error(writer, redact, ErrorCategory::ProtocolError, "Missing BOOT", None, false, None);
            return 1;
        }
    };
    if boot != "BOOT" {
        let _ = write_error(writer, redact, ErrorCategory::ProtocolError, "Missing BOOT", None, false, None);
        return 1;
    }

    let header = match read_bounded_line(reader, &mut line, 48) {
        Ok(Some(s)) => s,
        _ => {
            let _ = write_error(writer, redact, ErrorCategory::ProtocolError, "Invalid payload header", None, false, None);
            return 1;
        }
    };
    let parts: Vec<&str> = header.split(' ').collect();
    let (mode, size) = match parts.as_slice() {
        ["PAYLOAD", mode @ ("lua" | "lua-trace" | "hidden"), size_text] => {
            match size_text.parse::<usize>() {
                Ok(n) if (1..=MAX_BYTES).contains(&n) => (*mode, n),
                _ => {
                    let _ = write_error(writer, redact, ErrorCategory::ProtocolError, "Invalid payload header", None, false, None);
                    return 1;
                }
            }
        }
        _ => {
            let _ = write_error(writer, redact, ErrorCategory::ProtocolError, "Invalid payload header", None, false, None);
            return 1;
        }
    };

    redact = mode == "hidden";
    let trace_log = mode == "lua-trace";

    let mut payload_bytes = vec![0u8; size];
    if let Err(e) = reader.read_exact(&mut payload_bytes) {
        let _ = write_error(writer, redact, ErrorCategory::ProtocolError, &e.to_string(), None, false, None);
        return 1;
    }

    let payload = match BotPayload::decode(&payload_bytes) {
        Ok(p) => p,
        Err(e) => {
            let _ = write_error(writer, redact, ErrorCategory::ProtocolError, &e.to_string(), None, false, None);
            return 1;
        }
    };

    let mut bot = match LuaBot::load(&payload, trace_log) {
        Ok(b) => b,
        Err(err) => {
            let _ = write_error(
                writer,
                redact,
                err.category,
                &err.message,
                err.log.as_deref(),
                err.log_truncated,
                err.instructions,
            );
            return 1;
        }
    };

    let ready = WorkerReply {
        protocol_version: Some(PROTOCOL_VERSION),
        name: bot.metadata().name.as_deref(),
        version: bot.metadata().version.as_deref(),
        ..WorkerReply::empty("ready")
    };
    if write_reply(writer, &ready).is_err() {
        return 1;
    }

    for _ in 0..MAX_DECISIONS {
        let raw = match read_bounded_line(reader, &mut line, OBSERVATION_BYTES) {
            Ok(Some(s)) => s,
            Ok(None) => return 0,
            Err(e) => {
                let _ = write_error(
                    writer,
                    redact,
                    ErrorCategory::ProtocolError,
                    &format!("cannot read observation: {e}"),
                    None,
                    false,
                    None,
                );
                return 2;
            }
        };
        if raw.is_empty() {
            continue;
        }

        let received = host_timestamp();
        let recv_instant = Instant::now();
        let obs: ObservationDto = match serde_json::from_str(&raw) {
            Ok(o) => o,
            Err(e) => {
                let _ = write_error(
                    writer,
                    redact,
                    ErrorCategory::ProtocolError,
                    &format!("invalid observation: {e}"),
                    None,
                    false,
                    None,
                );
                return 2;
            }
        };
        let json_ms = if trace_log {
            recv_instant.elapsed().as_secs_f64() * 1000.0
        } else {
            0.0
        };

        match bot.decide(&obs) {
            Ok(out) => {
                let mut reply = WorkerReply {
                    tick: Some(obs.tick),
                    ..WorkerReply::empty("act")
                };
                if out.actions.len() == 1 {
                    reply.action_id = Some(&out.actions[0]);
                } else {
                    reply.action_ids = Some(&out.actions);
                }
                if trace_log {
                    reply.log = out.log.as_deref();
                    reply.log_truncated = out.log_truncated.then_some(true);
                    reply.instructions = Some(out.instructions);
                    reply.performance = Some(WorkerPerformance {
                        received,
                        reply_started: host_timestamp(),
                        json_ms,
                        materialize_ms: out.materialize_ms,
                        lua_ms: out.lua_ms,
                        gc_pause_ms: 0.0,
                        gen0: 0,
                        gen1: 0,
                        gen2: 0,
                        jit_ms: 0.0,
                        jit_methods: 0,
                        jit_il_bytes: 0,
                        allocated_bytes: 0,
                        heap_bytes: bot.used_memory() as i64,
                    });
                }
                if write_reply(writer, &reply).is_err() {
                    return 2;
                }
            }
            Err(err) => {
                let _ = write_error(
                    writer,
                    redact,
                    err.category,
                    &err.message,
                    err.log.as_deref(),
                    err.log_truncated,
                    err.instructions,
                );
                return 2;
            }
        }
    }

    let _ = write_error(
        writer,
        redact,
        ErrorCategory::CpuLimit,
        "decision limit reached",
        None,
        false,
        None,
    );
    2
}

fn read_bounded_line(
    reader: &mut impl BufRead,
    buf: &mut Vec<u8>,
    max_bytes: usize,
) -> io::Result<Option<String>> {
    buf.clear();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unterminated bot protocol line",
            ));
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            if buf.len() + pos > max_bytes {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Bot protocol line too long",
                ));
            }
            buf.extend_from_slice(&available[..pos]);
            reader.consume(pos + 1);
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
            let text = String::from_utf8(buf.clone()).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "Invalid UTF-8 in protocol line")
            })?;
            return Ok(Some(text));
        } else {
            let len = available.len();
            if buf.len() + len > max_bytes {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Bot protocol line too long",
                ));
            }
            buf.extend_from_slice(available);
            reader.consume(len);
        }
    }
}

fn write_reply(writer: &mut impl Write, reply: &WorkerReply<'_>) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, reply)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn write_error(
    writer: &mut impl Write,
    redact: bool,
    category: ErrorCategory,
    message: &str,
    log: Option<&[String]>,
    log_truncated: bool,
    instructions: Option<i64>,
) -> io::Result<()> {
    let reply = WorkerReply {
        category: Some(category.as_str()),
        message: (!redact).then(|| sanitize_error_text(message, MAX_ERROR_MESSAGE_CHARS)),
        log,
        log_truncated: log_truncated.then_some(true),
        instructions,
        ..WorkerReply::empty("error")
    };
    write_reply(writer, &reply)
}

/// Match .NET `Stopwatch.GetTimestamp()` so `BotSession` can measure pipe transfer latency.
#[cfg(windows)]
fn host_timestamp() -> i64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryPerformanceCounter(lp_performance_count: *mut i64) -> i32;
    }
    let mut value: i64 = 0;
    unsafe {
        QueryPerformanceCounter(&mut value);
    }
    value
}

#[cfg(not(windows))]
fn host_timestamp() -> i64 {
    0
}
