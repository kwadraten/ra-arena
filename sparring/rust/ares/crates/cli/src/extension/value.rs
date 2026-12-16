use super::*;

pub(super) fn known(t: &Turn, code: &str, category: &str) -> Option<(i32, i32)> {
    let s = t.book.get(code, category, 0, None);
    let live = t.book.live.get(code);
    let cost = live
        .and_then(|v| v.price)
        .or(s.cost_known.then_some(s.price))?;
    let time = live
        .and_then(|v| v.frames)
        .or_else(|| t.book.duration(s, 1))?;
    ((1..=100000).contains(&cost) && (1..=20000).contains(&time)).then_some((cost, time))
}

pub(super) fn mobile(t: &Turn, goal: Cell) -> Option<(i32, i32)> {
    let w = t.w;
    let mut best = None;
    for (i, (mcv, depot)) in [("AMCV", "GADEPT"), ("SMCV", "NADEPT"), ("PCV", "YAGRND")]
        .iter()
        .copied()
        .enumerate()
    {
        let offered = w
            .offers
            .iter()
            .any(|o| o["kind"] == "produce" && o["type"] == mcv);
        let extra = w.count(&[mcv]) > 0
            || list(w.view, "production").iter().any(|q| q["type"] == mcv)
            || w.count(YARD) > 1 && t.policy.redeploy == Some(true);
        if !offered && w.count(&[YARD[i]]) == 0 && !extra {
            continue;
        }
        let speed = t.book.get(mcv, "vehicle", 0, None).speed;
        if speed <= 0 {
            continue;
        }
        let travel = w
            .bases
            .iter()
            .filter(|v| FACTORY.contains(&v.code) || extra && YARD.contains(&v.code))
            .map(|v| v.pos.d(goal).isqrt() * 256 / speed)
            .min()
            .unwrap_or(0);
        let (mut cost, mut frames) = (0, 0);
        if !extra {
            let Some((c, f)) = known(t, mcv, "vehicle") else {
                continue;
            };
            cost += c;
            frames += f;
            if !offered && w.count(&[depot]) == 0 {
                let Some((c, f)) = known(t, depot, "building") else {
                    continue;
                };
                cost += c;
                frames += f;
            }
        }
        frames += travel + t.book.builds.max(0) + 96;
        if best.is_none_or(|(c, f)| (cost, frames) < (c, f)) {
            best = Some((cost, frames));
        }
    }
    best
}

/// Stock.left counts cells, never bales. Scale the authored mass once.
pub(super) fn reserve(t: &Turn, market: &Investment, goal: Cell) -> (i64, bool) {
    let atlas = &t.map.atlas;
    let Some(field) = atlas.fields.iter().find(|f| f.pos == goal) else {
        return (0, false);
    };
    let observed = market.remaining(goal);
    let (left, seen, stamp) = observed.unwrap_or((field.cells, 0, 0));
    let fresh = seen >= 3 && t.w.frame.saturating_sub(stamp) <= 960;
    let Some((ore, gems)) = atlas.bales(goal) else {
        return (0, false);
    };
    let total = i64::from(ore) * i64::from(t.book.ore) + i64::from(gems) * i64::from(t.book.gems);
    let estimate = total.saturating_mul(i64::from(left.max(0))) / i64::from(field.cells.max(1));
    (if fresh { estimate } else { estimate / 3 }, fresh)
}

pub(super) fn build(t: &Turn, p: &Production, code: &'static str) -> Option<Build> {
    let s = t.book.get(code, "building", 0, None);
    if !s.building || !geometry::shape(s.footprint) || !t.book.known(code) || s.adjacent < 0 {
        return None;
    }
    let (price, raw) = known(t, code, "building")?;
    let power = t
        .book
        .live
        .get(code)
        .and_then(|x| x.power)
        .unwrap_or(s.power);
    let time = match p.period(t, code, "building", 0) {
        0 => raw,
        c => (c.min(255) * 54) as i32,
    } + t.book.builds.max(0);
    let w = t.w;
    let lane = if BARRACKS.contains(&code) {
        "infantry"
    } else {
        "vehicle"
    };
    let credit = if POWER.contains(&code) && power > 0 && !s.explodes {
        if w.surplus.unwrap_or(0) < 80 {
            price * 3 / 4
        } else {
            0
        }
    } else if BARRACKS.contains(&code) || FACTORY.contains(&code) {
        list(w.view, "production")
            .iter()
            .find(|a| a["category"] == lane && a["state"] == "building")
            .map(|a| {
                p.investment(t, code, text(a, "type"), lane, 4800)
                    .saturating_add(price)
                    .clamp(0, price * 3 / 4)
            })
            .unwrap_or(0)
    } else {
        0
    };
    Some(Build {
        code,
        size: s.footprint,
        adj: s.adjacent.clamp(0, 64),
        link: s.base_normal && !s.explodes,
        power,
        price,
        time,
        credit,
    })
}

pub(super) fn affordable(cash: i32, free: i32, spend: i32, refine: i32) -> bool {
    cash >= spend + 700 && free >= spend + refine + 700
}
