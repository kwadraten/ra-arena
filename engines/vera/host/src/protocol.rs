use std::io::{BufRead, Read, Write};

use anyhow::{Result, bail, ensure};

use crate::{
    actions::{Kind, LANES, Order, Scope, lane_name},
    policy::parse_unsigned,
    view::{WIRE_MAX, type_token},
};

const INPUT_CAP: u64 = 512;

pub enum Reply {
    Wait,
    Order { seq: u64, order: Option<Order> },
}

pub fn write_view(out: &mut impl Write, seat: usize, tsv: &str) -> Result<()> {
    writeln!(out, "VIEW {seat}")?;
    out.write_all(tsv.as_bytes())?;
    writeln!(out, "END")?;
    out.flush()?;
    Ok(())
}

pub fn read_reply(input: &mut impl BufRead, seat: usize) -> Result<Reply> {
    let mut bytes = Vec::new();
    input.take(INPUT_CAP).read_until(b'\n', &mut bytes)?;
    ensure!(
        bytes.last() == Some(&b'\n'),
        "controller disconnected or reply exceeds {INPUT_CAP} bytes"
    );
    bytes.pop();
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    parse_reply(std::str::from_utf8(&bytes)?, seat)
}

fn parse_reply(line: &str, seat: usize) -> Result<Reply> {
    if line
        .strip_prefix("WAIT ")
        .is_some_and(|s| s == seat.to_string())
    {
        return Ok(Reply::Wait);
    }
    let (prefix, payload) = line.split_once('\t').unwrap_or((line, ""));
    let mut header = prefix.split(' ');
    if header.next() != Some("ORDER")
        || header.next().and_then(|s| parse_unsigned(s, 1)) != Some(seat as u64)
    {
        bail!("expected WAIT or ORDER for seat {seat}");
    }
    let seq = header
        .next()
        .and_then(|s| parse_unsigned(s, WIRE_MAX))
        .filter(|&seq| seq != 0)
        .ok_or_else(|| anyhow::anyhow!("invalid order sequence"))?;
    ensure!(header.next().is_none(), "expected ORDER <seat> <seq>");
    Ok(Reply::Order {
        seq,
        order: parse_order(payload),
    })
}

fn parse_order(payload: &str) -> Option<Order> {
    let mut fields = payload.split('\t');
    let kind = Kind::from_name(fields.next()?)?;
    let mut num = || parse_unsigned(fields.next()?, WIRE_MAX);
    let (subject, arg1, arg2) = (num()?, num()?, num()?);
    let valid = match kind.scope() {
        Scope::Cell | Scope::ForceCell => subject != 0 && arg1 <= 511 && arg2 <= 511,
        Scope::Target | Scope::TransportTarget => {
            subject != 0 && arg1 != 0 && subject != arg1 && arg2 == 0
        }
        Scope::Unit | Scope::Building => subject != 0 && arg1 == 0 && arg2 == 0,
        Scope::Product => subject == 0 && arg1 == 0 && arg2 == 0,
        Scope::Placement => subject == 0 && (arg1, arg2) != (0, 0) && arg1 <= 511 && arg2 <= 511,
    };
    if !valid {
        return None;
    }
    let product = if matches!(kind.scope(), Scope::Product | Scope::Placement) {
        let ty = fields.next().filter(|s| type_token(s))?;
        let name = fields.next()?;
        let lane = LANES.into_iter().find(|&lane| lane_name(lane) == name)?;
        Some((ty.into(), lane))
    } else {
        None
    };
    fields.next().is_none().then_some(Order {
        kind,
        subject,
        arg1,
        arg2,
        product,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_body_errors_can_be_acknowledged() {
        for body in [
            "",
            "unknown\t1\t0\t0",
            "move\t2147483648\t0\t0",
            "move\t-1\t0\t0",
            "produce\t0\t0\t0\tGAPOWR",
            "attack\t1\t2\t0\tgarbage",
            "force_attack\t1\t512\t12",
            "board\t3\t4\t1",
            "disguise\t2\t2\t0",
            "produce\t0\t0\t0\té\tbuilding",
        ] {
            assert!(matches!(
                parse_reply(&format!("ORDER 0 1\t{body}"), 0),
                Ok(Reply::Order {
                    seq: 1,
                    order: None
                })
            ));
        }
        assert!(matches!(
            parse_reply("ORDER 1 12\tproduce\t0\t0\t0\tGAPOWR\tbuilding", 1),
            Ok(Reply::Order {
                seq: 12,
                order: Some(Order {
                    kind: Kind::Produce,
                    ..
                })
            })
        ));
        assert!(parse_reply("ORDER 1 12\tdeploy\t1\t0\t0", 0).is_err());
    }

    #[test]
    fn accepts_only_complete_bounded_lines() {
        assert!(matches!(
            read_reply(&mut &b"WAIT 0\r\n"[..], 0),
            Ok(Reply::Wait)
        ));
        assert!(read_reply(&mut &b"WAIT 0"[..], 0).is_err());
        assert!(read_reply(&mut &[b'x'; 512][..], 0).is_err());
    }
}
