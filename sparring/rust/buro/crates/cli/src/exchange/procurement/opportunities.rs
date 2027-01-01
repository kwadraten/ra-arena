//! Each scenario is local to an observed target group. Do not sum mutually
//! exclusive captures, damage, or opportunities on opposite sides of the map.
use super::*;

fn anti_air(t: &Turn, at: Cell, child: Stats) -> bool {
    t.intel.targets.iter().any(|e| {
        let hit = e.stats.hit(&child);
        e.enemy && hit.damage > 0 && point(at).distance(point(e.center())) <= hit.range + 4 * SCALE
    }) || t.intel.knowledge.contacts.iter().any(|e| {
        if !e.fixed || t.w.frame.saturating_sub(e.seen) > 640 {
            return false;
        }
        let d = t.book.get(&e.code, &e.category, 0, None);
        let hit = d.hit(&child);
        hit.damage > 0 && point(at).distance(point(e.cell)) <= hit.range + 3 * SCALE
    })
}
fn reach(t: &Turn, e: &Target, min: i32, range: i32) -> bool {
    t.w.bases
        .iter()
        .filter(|b| t.book.kind(b.code) == Kind::Factory)
        .any(|b| {
            let d = point(b.pos).distance(point(e.center()));
            d >= min && d <= range - SCALE
        })
}

fn rack(t: &Turn, code: &str, s: Stats, enemies: &[Target], r: &mut Review) {
    let siege = t.policy.knobs.on("siege-shift") && t.intel.directive.operation.siege_pressure();
    let max_count = if siege { 3 } else { 1 };
    let cash_mult = if siege { 2 } else { 3 };
    if t.w.count(TANK) < if siege { 2 } else { 3 }
        || t.w.count(&[code]) >= max_count
        || t.w.cash.unwrap_or(0) < r.cost.saturating_mul(cash_mult)
    {
        return;
    }
    let Some(child) = t.book.child_type(code) else {
        return;
    };
    let mut air = t.book.get(child, "aircraft", 0, None);
    if !air.body_known {
        return;
    }
    air.air = true;
    let mut best = 0;
    let mut exposed = 0;
    let max_waves = if siege { 4 } else { 2 };
    for e in enemies
        .iter()
        .filter(|e| e.stats.building && !e.stats.naval)
    {
        let Some(slot) = s.selected(&e.stats) else {
            continue;
        };
        let reachable = if s.naval {
            true
        } else if siege {
            t.w.bases
                .iter()
                .filter(|b| t.book.kind(b.code) == Kind::Factory)
                .any(|b| {
                    point(b.pos).distance(point(e.center())) >= slot.min
                        && t.intel.directive.operation.connected(b.pos, e.center())
                })
        } else {
            reach(t, e, slot.min, slot.range)
        };
        if !slot.spawner || !reachable {
            continue;
        }
        let Some(plan) = t.book.sortie(code, &s, &e.stats) else {
            continue;
        };
        if plan.child_hp <= 0 || anti_air(t, e.center(), air) || e.stats.hit(&s).range >= slot.range
        {
            continue;
        }
        let hp = e.stats.hp(e.object);
        let bound = plan.delivered(plan.passes, hp);
        if bound <= 0 {
            continue;
        }
        let waves = (hp - 1) / bound + 1;
        if waves > max_waves {
            continue;
        }
        // A visible unprotected target and a short cycle. No value for
        // speculative future anti-air investments or lost vision.
        exposed += 1;
        let denial = if !e.stats.factory.is_empty() || t.book.kind(e.object.code) == Kind::ConYard {
            e.value.clamp(0, 2500) / 3
        } else {
            0
        };
        let value = (asset(e) + denial) * 2 / (waves + 2);
        best = best.max(value);
    }
    r.conditional("exposed_site", best, exposed);
}

fn control(t: &Turn, s: Stats, enemies: &[Target], r: &mut Review) {
    let escorts = t
        .w
        .units
        .iter()
        .filter(|u| {
            u.hp.is_some_and(|h| h >= 50) && crate::valuation::line(t.book.profile(**u), u.category)
        })
        .count();
    if escorts == 0 {
        return;
    }
    let capacity = usize::from(s.control_slots).min(3);
    let filled = t
        .intel
        .knowledge
        .links
        .held
        .values()
        .copied()
        .sum::<usize>();
    let reserved =
        t.w.units
            .iter()
            .map(|&u| usize::from(t.book.profile(u).control_slots))
            .sum::<usize>()
            .saturating_sub(filled)
            .min(CAP);
    let viable = enemies
        .iter()
        .filter(|e| s.can_control(&e.stats) && !e.stats.air && !e.stats.naval)
        .filter(|e| e.stats.hit(&s).range <= s.primary.range + SCALE || e.stats.building)
        .collect::<Vec<_>>();
    if viable.len() <= reserved {
        return;
    }
    for group in &viable {
        let mut targets = viable
            .iter()
            .filter(|e| group.center().d(e.center()) <= 100)
            .map(|e| asset(e))
            .collect::<Vec<_>>();
        targets.sort_unstable_by(|a, b| b.cmp(a));
        if targets.len() <= reserved {
            continue;
        }
        let mut value = 0;
        for (k, v) in targets.iter().skip(reserved).take(capacity).enumerate() {
            // At most one first acquisition. Later slots require remaining
            // in range and yielding a live controller for another cooldown.
            value += v.saturating_mul(2) / (1 + k as i32);
        }
        let overload = s.primary.infinite
            && targets.len() > capacity
            && targets.iter().filter(|&&p| p < 400).count() >= 2;
        let escort = if overload {
            25
        } else if escorts < 2 {
            42
        } else {
            65
        };
        r.conditional(
            "reversible_control",
            value * escort / 100,
            targets.len().min(capacity),
        );
    }
}

fn special(t: &Turn, s: Stats, enemies: &[Target], r: &mut Review) {
    for target in enemies {
        let b = target.stats;
        let available = asset(target);
        if s.can_parasite(&b)
            && let Some(slot) = s.selected(&b)
        {
            if b.infantry() || b.building || s.naval != b.naval || b.speed >= s.speed && b.speed > 0
            {
                continue;
            }
            let repairing = t.intel.targets.iter().any(|x| {
                x.enemy
                    && target.center().d(x.center()) <= 144
                    && (x.stats.repair || x.stats.primary.effect == Effect::Repair)
                    && text(x.object.raw, "owner") == text(target.object.raw, "owner")
            });
            if repairing {
                continue;
            }
            let hp = b.hp(target.object);
            let ticks = if slot.grapple {
                1 + (320 - 70) / 40
            } else {
                1 + 319 / slot.reload.max(1)
            };
            let bite = slot.damage(&b).saturating_mul(ticks).clamp(0, hp);
            // Assume successful attachment for only the favorable branch.
            // Account for an intercepting screen or a bad approach.
            let risk = enemies
                .iter()
                .filter(|x| x.center().d(target.center()) <= 49 && x.stats.hit(&s).damage > 0)
                .count();
            let credit = (i64::from(available) * i64::from(bite) / i64::from(hp.max(1))) as i32;
            r.conditional("attachment", credit * 3 / (4 + risk.min(8) as i32), 1);
        }
        if let Some(ch) = s.channel(&b) {
            match ch.status {
                Status::Erase
                    if ch.updates > 0 && ch.updates <= 320 && b.hit(&s).range < ch.range =>
                {
                    r.conditional("erase", available * 160 / (160 + ch.updates), 1);
                }
                Status::Lift if ch.range > ch.min => {
                    let mut air = b;
                    air.air = true;
                    let pressure =
                        t.w.units
                            .iter()
                            .filter(|u| !t.book.has_role(u.code, Role::Miner))
                            .take(64)
                            .map(|&u| t.book.profile(u).hit(&air))
                            .filter(|h| h.damage > 0)
                            .map(|h| h.damage.min(10000) * (1 + 96 / h.reload.max(1)))
                            .take(4)
                            .sum::<i32>();
                    if pressure > 0 {
                        let hp = b.hp(target.object);
                        let credit = (i64::from(available) * i64::from(pressure.min(hp))
                            / i64::from(hp.max(1))) as i32;
                        r.conditional("lift_with_aa", credit * 2 / 3, 1);
                    }
                }
                Status::Frenzy if ch.updates >= 32 => {
                    let victims = enemies.iter().filter(|x| {
                        x.object.id != target.object.id
                            && x.center().d(target.center()) <= 36
                            && b.hit(&x.stats).damage > 0
                    });
                    let bound = victims.map(|e| asset(e).min(2000)).take(3).sum::<i32>();
                    if bound > 0 {
                        r.conditional("confusion", bound.min(available) / 2, 1);
                    }
                }
                Status::Drain if b.power > 0 && !anti_air(t, target.center(), s) => {
                    r.conditional("power_drain", target.value.clamp(0, 4000) / 2, 1);
                }
                Status::Strike
                    if b.building
                        && !anti_air(
                            t,
                            target.center(),
                            t.book.get("BPLN", "aircraft", 0, None),
                        ) =>
                {
                    r.conditional("airstrike", available / 2, 1);
                }
                _ => {}
            }
        }
        if s.demolition && b.building && b.hit(&s).damage == 0 && t.w.count(TANK) >= 2 {
            r.conditional("demolition", available / 2, 1);
        }
    }
}

fn siege_break(t: &Turn, code: &str, s: Stats, enemies: &[Target], r: &mut Review) {
    if !t.policy.knobs.on("siege-shift")
        || !matches!(
            code,
            "SREF" | "TELE" | "V3" | "DISK" | "DRED" | "CARRIER" | "BSUB"
        )
    {
        return;
    }
    let defense_count = enemies
        .iter()
        .filter(|e| e.stats.building && e.stats.primary.base > 0)
        .count();
    if !t.intel.directive.operation.siege_pressure()
        && t.intel.directive.operation.fortification() < 2000
        && defense_count < 2
    {
        return;
    }
    let mut best = 0;
    let mut count = 0;
    for e in enemies
        .iter()
        .filter(|e| e.stats.building && (e.stats.primary.base > 0 || defense_count >= 2))
    {
        let outranged = if s.primary.spawner || s.secondary.spawner {
            let Some(slot) = s.selected(&e.stats).filter(|slot| slot.spawner) else {
                continue;
            };
            let connected = s.naval
                || t.w
                    .bases
                    .iter()
                    .filter(|b| t.book.kind(b.code) == Kind::Factory)
                    .any(|b| t.intel.directive.operation.connected(b.pos, e.center()));
            let Some(child) = t.book.child_type(code) else {
                continue;
            };
            let mut air = t.book.get(child, "aircraft", 0, None);
            air.air = true;
            connected
                && air.body_known
                && t.book.sortie(code, &s, &e.stats).is_some_and(|p| {
                    p.child_hp > 0 && p.delivered(p.passes, e.stats.hp(e.object)) > 0
                })
                && !anti_air(t, e.center(), air)
                && slot.range > e.stats.hit(&s).range
        } else {
            let hit = s.hit(&e.stats);
            let opp = e.stats.hit(&s);
            (hit.damage > 0 && hit.range > opp.range)
                || (s.channel(&e.stats).is_some() && (!s.air || !anti_air(t, e.center(), s)))
        };
        if outranged {
            count += 1;
            let val = (asset(e) + 500).min(5000) / 2;
            best = best.max(val);
        }
    }
    r.conditional("siege_break", best, count);
}

pub(super) fn assess(t: &Turn, code: &str, s: Stats, enemies: &[Target], r: &mut Review) {
    if crate::knowledge::LEDGER_UNLOCK_CODES.contains(&code) {
        if !s.infantry() || s.speed <= 0 || !crate::combat::combatant(t.book, code) {
            return;
        }
        // A live offer establishes access, not the value of infiltration.
        // Price only attacks our field controller can deliver on this front.
        let local = enemies
            .iter()
            .copied()
            .filter(|e| {
                !e.stats.air
                    && !e.stats.naval
                    && e.acceptable_blast()
                    && t.intel.directive.operation.connected(t.w.home, e.center())
            })
            .collect::<Vec<_>>();
        if s.primary.effect == Effect::Control && t.policy.knobs.on("mind") {
            control(t, s, &local, r);
        } else if s.guns(false).next().is_some() {
            // A timed charge is not a gun. Never count its nominal damage.
            conventional(t, code, &s, &local, r);
        }
        return;
    }
    if s.primary.spawner || s.secondary.spawner {
        rack(t, code, s, enemies, r);
    }
    if s.control_slots > 0 {
        control(t, s, enemies, r);
    }
    if s.control_slots == 0 && !s.primary.spawner {
        conventional(t, code, &s, enemies, r);
        special(t, s, enemies, r);
    }
    siege_break(t, code, s, enemies, r);
}
