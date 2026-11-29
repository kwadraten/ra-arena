use std::io::{BufRead, Read, Write};

use anyhow::{Result, bail, ensure};

use crate::{
    actions::{Kind, LANES, Order, Scope, lane_name},
    config::{MAX_ORDERS_PER_STEP, MAX_SEATS},
    policy::parse_unsigned,
    view::{WIRE_MAX, type_token},
};

const INPUT_CAP: u64 = 16_384;

pub enum Reply {
    Wait,
    Order { seq: u64, order: Option<Order> },
    Batch { seq: u64, orders: Vec<Order> },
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
    let batch = match header.next() {
        Some("ORDER") => false,
        Some("BATCH") => true,
        _ => bail!("expected WAIT, ORDER or BATCH for seat {seat}"),
    };
    if header
        .next()
        .and_then(|s| parse_unsigned(s, MAX_SEATS as u64 - 1))
        != Some(seat as u64)
    {
        bail!("unexpected seat {seat}");
    }
    let seq = header
        .next()
        .and_then(|s| parse_unsigned(s, WIRE_MAX))
        .filter(|&seq| seq != 0)
        .ok_or_else(|| anyhow::anyhow!("invalid order sequence"))?;
    ensure!(
        header.next().is_none(),
        "unexpected trailing reply header fields"
    );
    if batch {
        let mut orders = Vec::new();
        for body in payload.split("\t\t") {
            ensure!(orders.len() < MAX_ORDERS_PER_STEP, "oversized order batch");
            orders
                .push(parse_order(body).ok_or_else(|| anyhow::anyhow!("invalid order in batch"))?);
        }
        return Ok(Reply::Batch { seq, orders });
    }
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
        Scope::WorldCell => subject == 0 && arg1 <= 511 && arg2 <= 511,
        Scope::WorldTarget => subject == 0 && arg1 != 0 && arg2 == 0,
        Scope::SuperWeapon => subject == 0 && arg1 <= 511 && arg2 <= 511,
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
    let superweapon = if kind.scope() == Scope::SuperWeapon {
        Some(fields.next().filter(|s| type_token(s))?.to_owned())
    } else {
        None
    };
    fields.next().is_none().then_some(Order {
        kind,
        subject,
        arg1,
        arg2,
        product,
        superweapon,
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
        assert!(matches!(
            parse_reply("ORDER 7 3\tdeploy\t1\t0\t0", 7),
            Ok(Reply::Order { seq: 3, .. })
        ));
        assert!(parse_reply("ORDER 8 3\tdeploy\t1\t0\t0", 8).is_err());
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

    #[test]
    fn batch_preserves_wire_order_and_caps_count() {
        let body = (1..=128)
            .rev()
            .map(|id| format!("stop\t{id}\t0\t0"))
            .collect::<Vec<_>>()
            .join("\t\t");
        let Reply::Batch { seq, orders } = parse_reply(&format!("BATCH 1 128\t{body}"), 1).unwrap()
        else {
            panic!()
        };
        assert_eq!(seq, 128);
        assert_eq!(
            orders.iter().map(|o| o.subject).collect::<Vec<_>>(),
            (1..=128).rev().collect::<Vec<_>>()
        );
        assert!(parse_reply(&format!("BATCH 1 129\t{body}\t\tstop\t200\t0\t0"), 1).is_err());
        assert!(parse_reply("BATCH 1 2\tstop\t1\t0\t0\t\tunknown\t2\t0\t0", 1).is_err());
    }

    #[test]
    fn extended_orders_have_unambiguous_wire_shapes() {
        for (kind, body) in [
            (Kind::Stop, "1\t0\t0"),
            (Kind::Scatter, "1\t0\t0"),
            (Kind::Guard, "1\t0\t0"),
            (Kind::GuardCell, "1\t0\t9"),
            (Kind::GuardTarget, "1\t2\t0"),
            (Kind::SetRally, "1\t511\t9"),
            (Kind::PrimaryFactory, "1\t0\t0"),
            (Kind::MoveTarget, "1\t2\t0"),
            (Kind::AttackMoveTarget, "1\t2\t0"),
            (Kind::Enter, "1\t2\t0"),
            (Kind::Garrison, "1\t2\t0"),
            (Kind::PlantC4, "1\t2\t0"),
            (Kind::SellWall, "0\t14\t9"),
            (Kind::Detonate, "0\t2\t0"),
            (Kind::Recycle, "1\t2\t0"),
            (Kind::PowerToggle, "1\t0\t0"),
            (Kind::SetArchive, "1\t2\t0"),
            (Kind::SuperWeapon, "0\t0\t0\tPsychicRevealSpecial"),
        ] {
            let wire = format!("{}\t{body}", kind.name());
            assert_eq!(parse_order(&wire).unwrap().kind, kind);
            assert!(parse_order(&format!("{wire}\textra")).is_none());
        }
        for wire in [
            "garrison\t1\t1\t0",
            "superweapon\t1\t0\t0\tNuke",
            "sell_wall\t1\t1\t0",
            "guard_cell\t1\t1\t512",
        ] {
            assert!(parse_order(wire).is_none(), "{wire}");
        }
    }
}
