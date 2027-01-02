// Generated from protocol/transport/vr1.toml and protocol/messages.toml. Do not edit.
pub const MAX_ORDERS_PER_STEP: usize = 128;
pub const MAX_PATH_POINTS: usize = 6;
const INPUT_CAP: u64 = 16384;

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
    let subject = parse_unsigned(fields.next()?, WIRE_MAX)?;
    let arg1 = parse_unsigned(fields.next()?, WIRE_MAX)?;
    let arg2 = parse_unsigned(fields.next()?, WIRE_MAX)?;
    let valid = match kind.scope() {
        Scope::Cell | Scope::ForceCell => subject != 0 && arg1 <= 511 && arg2 <= 511,
        Scope::Target | Scope::TransportTarget => subject != 0 && arg1 != 0 && subject != arg1 && arg2 == 0,
        Scope::Building | Scope::Unit => subject != 0 && arg1 == 0 && arg2 == 0,
        Scope::Product => subject == 0 && arg1 == 0 && arg2 == 0,
        Scope::Placement => subject == 0 && (arg1, arg2) != (0, 0) && arg1 <= 511 && arg2 <= 511,
        Scope::House => subject == 0 && arg1 == 0 && arg2 == 0,
        Scope::WorldCell | Scope::SuperWeapon => subject == 0 && arg1 <= 511 && arg2 <= 511,
        Scope::WorldTarget => subject == 0 && arg1 != 0 && arg2 == 0,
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
    let mut waypoints = Vec::new();
    if kind.path() {
        while let Some(field) = fields.next() {
            if waypoints.len() + 1 >= MAX_PATH_POINTS {
                return None;
            }
            let point = (parse_unsigned(field, 511)? as u16,
                         parse_unsigned(fields.next()?, 511)? as u16);
            if point == (arg1 as u16, arg2 as u16) || waypoints.contains(&point) {
                return None;
            }
            waypoints.push(point);
        }
        if waypoints.is_empty() {
            return None;
        }
    }
    fields.next().is_none().then_some(Order {
        waypoints,
        kind,
        subject,
        arg1,
        arg2,
        product,
        superweapon,
    })
}
