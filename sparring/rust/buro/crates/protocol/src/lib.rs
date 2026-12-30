//! RA Arena v2 JSON transport. No binary format negotiation.
use std::io::{self, BufRead, Read, Write};

mod terrain;
pub use terrain::Sample;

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
    run_mode(input, output, Wishes::default(), decide)
}

/// Optional features that the client asks the referee for.
#[derive(Clone, Copy, Default)]
pub struct Wishes {
    pub match_info: bool,
    /// Every legal site of a building instead of a sample.
    pub sites: bool,
}

/// Decode one key in the referee's public placeable-v1 index.
/// A listed site alone does not authorize a placement order.
pub fn site(key: &serde_json::Value) -> Option<(i32, i32)> {
    let key = key.as_i64().filter(|k| (1..512 * 512).contains(k))? as i32;
    Some((key % 512, key / 512))
}

/// Turns the legal sites of finished buildings into ordinary placement offers.
/// Sites of a building that is not finished stay in the index: they only tell
/// where it could stand.
fn offer_sites(view: &mut serde_json::Value, tick: i32) {
    let field = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let ready: Vec<String> = view["production"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|q| q["state"] == "ready")
        .map(|q| field(q, "type"))
        .collect();
    let mut extra = vec![];
    for row in view["placeable"].as_array().into_iter().flatten() {
        let (code, category) = (field(row, "type"), field(row, "category"));
        if !ready.contains(&code) {
            continue;
        }
        for key in row["keys"].as_array().into_iter().flatten() {
            let Some((x, y)) = site(key) else {
                continue;
            };
            extra.push(serde_json::json!({
                "id": format!("r:{tick}:place:{code}:{x}:{y}"), "kind": "place",
                "type": code, "category": category, "x": x, "y": y,
            }));
        }
    }
    if let Some(actions) = view.get_mut("actions").and_then(|v| v.as_array_mut()) {
        actions.extend(extra);
    }
}

pub fn run_mode(
    input: impl BufRead,
    output: impl Write,
    wishes: Wishes,
    mut decide: impl FnMut(&serde_json::Value) -> io::Result<Vec<String>>,
) -> io::Result<()> {
    exchange(
        input,
        output,
        wishes,
        |buf| serde_json::from_slice(buf).map(|v| (v, ())),
        |view, ()| decide(view),
    )
}

/// Same JSON protocol and placement expansion, with the visible terrain
/// decoded into a contiguous array. The remaining view omits that one key.
pub fn run_observed(
    input: impl BufRead,
    output: impl Write,
    wishes: Wishes,
    decide: impl FnMut(&serde_json::Value, Vec<Sample>) -> io::Result<Vec<String>>,
) -> io::Result<()> {
    exchange(input, output, wishes, terrain::decode, decide)
}

fn exchange<T>(
    mut input: impl BufRead,
    mut output: impl Write,
    wishes: Wishes,
    decode: impl Fn(&[u8]) -> serde_json::Result<(serde_json::Value, T)>,
    mut decide: impl FnMut(&serde_json::Value, T) -> io::Result<Vec<String>>,
) -> io::Result<()> {
    let mut buf = Vec::new();
    if !read_frame(&mut input, &mut buf)? {
        return Ok(());
    }
    if buf != b"BOOT" {
        return Err(invalid("expected BOOT"));
    }
    let cap = if wishes.match_info {
        r#","capability":"match-info-v1""#
    } else {
        ""
    };
    let sites = if wishes.sites {
        r#","extensions":"placeable-v1""#
    } else {
        ""
    };
    writeln!(
        output,
        r#"{{"type":"ready","protocolVersion":2,"name":"Buro","version":"{}"{cap}{sites}}}"#,
        env!("CARGO_PKG_VERSION")
    )?;
    output.flush()?;
    while read_frame(&mut input, &mut buf)? {
        let (mut view, extra) = decode(&buf)?;
        let tick = view["tick"]
            .as_u64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| invalid("invalid tick"))?;
        if wishes.sites {
            offer_sites(&mut view, tick);
        }
        let orders = decide(&view, extra)?;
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
        assert_eq!(replies[0]["name"], "Buro");
        assert_eq!(replies[0]["protocolVersion"], 2);
        for (reply, tick) in replies[1..].iter().zip([0, 42]) {
            assert_eq!(reply, &json!({"type":"act","tick":tick,"actionIds":[]}));
        }
    }

    #[test]
    fn only_finished_buildings_get_the_extra_sites() {
        let mut view = json!({"tick":7,"actions":[{"id":"a1","kind":"place","type":"GAYARD","x":3,"y":2}],
            "production":[{"type":"GAYARD","category":"building","state":"ready"},
                {"type":"GAPOWR","category":"building","state":"building"}],
            "placeable":[{"type":"GAYARD","category":"building","keys":[1029, 0, "x"]},
                {"type":"GAPOWR","category":"building","keys":[2052]}]});
        offer_sites(&mut view, 7);
        let actions = view["actions"].as_array().unwrap();
        assert_eq!(actions.len(), 2, "one offer from the index: {actions:?}");
        assert_eq!(
            actions[1],
            json!({"id":"r:7:place:GAYARD:5:2","kind":"place","type":"GAYARD","category":"building","x":5,"y":2})
        );
        // An older referee sends no index at all.
        let mut plain = json!({"tick":7,"actions":[],"production":[]});
        offer_sites(&mut plain, 7);
        assert_eq!(plain["actions"], json!([]));
    }

    #[test]
    fn the_site_index_excludes_the_sentinel_and_out_of_range_keys() {
        assert_eq!(site(&json!(1)), Some((1, 0)));
        assert_eq!(site(&json!(512)), Some((0, 1)));
        assert_eq!(site(&json!(262_143)), Some((511, 511)));
        for bad in [
            json!(0),
            json!(-1),
            json!(262_144),
            json!(4_294_967_297_i64),
            json!("1029"),
        ] {
            assert_eq!(site(&bad), None, "{bad}");
        }
    }

    #[test]
    fn the_index_is_asked_for_only_on_demand() {
        for (sites, wanted) in [(false, None), (true, Some("placeable-v1"))] {
            let mut out = Vec::new();
            let wishes = Wishes {
                match_info: true,
                sites,
            };
            run_mode(&b"BOOT\n"[..], &mut out, wishes, |_| Ok(vec![])).unwrap();
            let ready: Value = serde_json::from_slice(&out).unwrap();
            assert_eq!(ready["extensions"].as_str(), wanted);
            assert_eq!(ready["capability"], "match-info-v1");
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
