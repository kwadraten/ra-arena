//! RA Arena v2 JSON transport. No binary format negotiation.
use std::io::{self, BufRead, Read, Write};

const MAX_BYTES: usize = 1_048_576;

fn invalid(why: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

// Allow CRLF without allowing an unbounded allocation on a missing delimiter.
fn read_frame(input: &mut impl BufRead, buf: &mut Vec<u8>) -> io::Result<bool> {
    buf.clear();
    if input.take((MAX_BYTES + 2) as u64).read_until(b'\n', buf)? == 0 {
        return Ok(false);
    }
    if buf.pop() != Some(b'\n') {
        return Err(invalid("missing LF or oversized frame"));
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    if buf.len() > MAX_BYTES {
        return Err(invalid("oversized frame"));
    }
    Ok(true)
}

/// Smoke endpoint. A valid decision always waits. It never stores action aliases.
pub fn run_waiting(input: impl BufRead, output: impl Write) -> io::Result<()> {
    run(input, output, |_| Ok(Vec::new()))
}

pub fn run(
    input: impl BufRead,
    output: impl Write,
    decide: impl FnMut(&serde_json::Value) -> io::Result<Vec<String>>,
) -> io::Result<()> {
    run_mode(input, output, false, decide)
}
pub fn run_mode(
    mut input: impl BufRead,
    mut output: impl Write,
    match_info: bool,
    mut decide: impl FnMut(&serde_json::Value) -> io::Result<Vec<String>>,
) -> io::Result<()> {
    let mut buf = Vec::new();
    if !read_frame(&mut input, &mut buf)? {
        return Ok(());
    }
    if buf != b"BOOT" {
        return Err(invalid("expected BOOT"));
    }
    let cap = if match_info {
        r#","capability":"match-info-v1""#
    } else {
        ""
    };
    writeln!(
        output,
        r#"{{"type":"ready","protocolVersion":2,"name":"Ares","version":"{}"{cap}}}"#,
        env!("CARGO_PKG_VERSION")
    )?;
    output.flush()?;
    while read_frame(&mut input, &mut buf)? {
        let view: serde_json::Value = serde_json::from_slice(&buf)?;
        let tick = view["tick"]
            .as_u64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| invalid("invalid tick"))?;
        let orders = decide(&view)?;
        let ids = serde_json::to_string(&orders)?;
        let reply = format!(r#"{{"type":"act","tick":{tick},"actionIds":{ids}}}"#);
        if reply.len() > 16384 || orders.len() > 128 {
            return Err(invalid("oversized reply"));
        }
        writeln!(output, "{reply}")?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn accepts_crlf_and_replies_to_current_tick_only() {
        let mut out = Vec::new();
        run_waiting(
            &b"BOOT\r\n{\"tick\":0,\"extra\":true}\n{\"tick\":42}\r\n"[..],
            &mut out,
        )
        .unwrap();
        let replies: Vec<Value> = std::str::from_utf8(&out)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0]["type"], "ready");
        assert_eq!(replies[0]["protocolVersion"], 2);
        for (reply, tick) in replies[1..].iter().zip([0, 42]) {
            assert_eq!(reply, &json!({"type":"act","tick":tick,"actionIds":[]}));
        }
    }

    #[test]
    fn clean_eof_is_not_a_decision() {
        let mut out = Vec::new();
        run_waiting(io::empty(), &mut out).unwrap();
        assert!(out.is_empty());
    }

    #[test]
    fn malformed_input_never_generates_an_action() {
        for msg in [
            "BAD\n",
            "BOOT",
            "BOOT\n{}",
            "BOOT\n{\n",
            "BOOT\n{}\n",
            "BOOT\n{\"tick\":-1}\n",
            "BOOT\n{\"tick\":2147483648}\n",
            "BOOT\n{\"tick\":1.5}\n",
        ] {
            let mut out = Vec::new();
            assert!(run_waiting(msg.as_bytes(), &mut out).is_err(), "{msg:?}");
            assert!(!String::from_utf8(out).unwrap().contains("actionIds"));
        }
    }

    #[test]
    fn payload_limit_excludes_delimiter() {
        for end in ["\n", "\r\n"] {
            for len in [MAX_BYTES, MAX_BYTES + 1] {
                let msg = "x".repeat(len) + end;
                assert_eq!(
                    read_frame(&mut msg.as_bytes(), &mut Vec::new()).is_ok(),
                    len == MAX_BYTES
                );
            }
        }
    }
}
