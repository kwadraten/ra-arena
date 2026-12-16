use std::io::{BufRead, Read, Write};

use anyhow::{Result, bail, ensure};

use crate::{
    actions::{Kind, LANES, Order, Scope, lane_name},
    config::MAX_SEATS,
    policy::parse_unsigned,
    view::{WIRE_MAX, type_token},
};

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

include!("protocol.gen.rs");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_vectors_decode_as_controller_orders() {
        let vectors: Vec<[String; 3]> =
            serde_json::from_str(include_str!("../../../../tests/protocol/candidates.json"))
                .unwrap();
        for [kind, args, _] in vectors {
            let payload = format!("{kind}\t{}", args.replace(' ', "\t"));
            let order = parse_order(&payload).unwrap_or_else(|| panic!("{payload}"));
            assert_eq!(order.kind.name(), kind);
            assert!(parse_order(&format!("{payload}\textra")).is_none());
        }
    }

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
    fn bounded_path_pairs_need_a_distinct_authorized_verb() {
        for name in ["march_path", "attack_march_path"] {
            let body = format!("{name}\t1\t0\t1\t511\t0");
            let order = parse_order(&body).unwrap();
            assert!(order.kind.path());
            assert_eq!(order.waypoints, [(511, 0)]);
            for suffix in [
                "",
                "\t1",
                "\t0\t1",
                "\t0\t511\t0\t511",
                "\t512\t0",
                "\t-1\t4",
                "\t1\t2\t3\t4\t5\t6\t7\t8\t9\t10\t11\t12",
            ] {
                let invalid = format!("{name}\t1\t0\t1{suffix}");
                assert!(parse_order(&invalid).is_none(), "{invalid}");
            }
        }
        for wire in [
            "march\t1\t0\t1\t0\t2",
            "attack_move\t1\t0\t1\t0\t2",
            "march_path\t0\t0\t1\t0\t2",
        ] {
            assert!(parse_order(wire).is_none(), "{wire}");
        }
        let Reply::Batch { orders, .. } = parse_reply(
            "BATCH 0 2\tattack_march_path\t1\t0\t1\t0\t2\t0\t3\t\tstop\t2\t0\t0",
            0,
        )
        .unwrap() else {
            panic!("path is a single actor order")
        };
        assert_eq!(orders.len(), 2);
        assert_eq!(orders[0].waypoints, [(0, 2), (0, 3)]);
        assert_eq!(orders[1].kind, Kind::Stop);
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
