//! Cover likely ground approaches from a real forward district. A cannon
//! may additionally take a legal siege position beside a forward anchor.
//! A planned shot is only a placement preference, never a targeting order.
use super::*;

#[derive(Default)]
pub(crate) struct Battery<'a> {
    pub order: Option<(u8, &'static str)>,
    pub place: Option<&'a serde_json::Value>,
}

fn reaches(at: Cell, q: Cell, min: i32, max: i32) -> bool {
    (min..=max).contains(&point(at).distance(point(q)))
}

pub(crate) fn plan<'a>(t: &Turn<'_, 'a>, m: &Investment, a: &Activity, free: i32) -> Battery<'a> {
    let w = t.w;
    let mut result = Battery::default();
    if !active(t)
        || m.selling
        || m.imminent
        || m.recovering().is_some()
        || a.rear_alarm.is_some()
        || t.intel.directive.trade.active()
        || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) == 0
    {
        return result;
    }
    // Inside the home base the site plan arranges the guns as one line.
    let apart = if t.policy.knobs.on("site-plan") {
        18 * 18
    } else {
        7 * 7
    };
    let active_sites = w
        .bases
        .iter()
        .filter(|b| {
            b.hp.unwrap_or(100) >= 50
                && b.code != "YAREFN"
                && (matches!(t.book.kind(b.code), Kind::ConYard | Kind::Refinery)
                    || t.book.profile(**b).base_normal)
        })
        .filter(|b| b.pos.d(w.home) >= apart)
        .map(|b| b.pos)
        .take(32)
        .collect::<Vec<_>>();
    if active_sites.is_empty() {
        return result;
    }
    let mut crossings = BTreeSet::new();
    let mut ahead = BTreeSet::new();
    for (&field, site) in &t.intel.directive.position.ratings {
        if let Some(p) = site.crossing
            && site.direction > 0
            && active_sites.iter().any(|s| s.d(field) <= 144)
            && m.remaining(field).is_none_or(|(left, _, _)| left >= 5)
        {
            crossings.insert(p);
            for &(district, q) in &t.intel.directive.position.forward_arc {
                if district == field {
                    ahead.insert(q);
                }
            }
        }
    }
    let mut score = 0;
    let mut placed = (false, 0);
    for emplacement in crate::knowledge::EMPLACEMENTS {
        let code = emplacement.code;
        let s = t.book.get(code, "building", 0, None);
        let gun = s.primary;
        if !s.cost_known
            || !gun.ground
            || gun.base <= 0
            || gun.range <= 0
            || gun.reload <= 0
            || w.surplus.is_none_or(|p| p + s.power < 0)
        {
            continue;
        }
        let produce = w
            .offers
            .iter()
            .any(|o| o["kind"] == "produce" && o["type"] == code)
            && !list(w.view, "production").iter().any(|o| o["type"] == code)
            && free >= s.price + 500 + m.capital();
        let siege = emplacement.siege;
        let mut targets = Vec::new();
        if siege {
            for &q in &ahead {
                targets.push((q, gun.min, gun.range, 2100));
            }
            for e in t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && e.stats.building)
                .take(48)
            {
                let h = s.hit(&e.stats);
                if h.damage <= 0 {
                    continue;
                }
                let value = if matches!(
                    t.book.kind(e.object.code),
                    Kind::ConYard | Kind::Factory | Kind::Refinery
                ) {
                    5200
                } else {
                    3400
                };
                targets.push((e.center(), h.min, h.range, value));
            }
        }
        for &q in &crossings {
            targets.push((q, gun.min, gun.range, 1200 + gun.range / SCALE * 60))
        }
        if !siege {
            let threat = t
                .intel
                .targets
                .iter()
                .filter(|e| {
                    e.enemy
                        && !e.stats.building
                        && !e.stats.air
                        && !e.stats.naval
                        && e.stats.speed > 0
                })
                .take(64)
                .map(|e| {
                    i64::from(crate::valuation::strength(
                        e.stats,
                        e.object.hp.unwrap_or(100),
                    ))
                })
                .sum::<i64>();
            if threat > 0 {
                let value = (threat / 12).clamp(1400, 4200) as i32;
                for &p in active_sites.iter().take(8) {
                    targets.push((p, gun.min, gun.range, value));
                }
            }
        }
        targets.retain(|&(q, _, _, _)| {
            !w.bases.iter().any(|b| {
                if b.hp.unwrap_or(100) < 40 || b.code != code && siege {
                    return false;
                }
                let other = t.book.profile(*b).primary;
                other.ground && other.base > 0 && reaches(b.pos, q, other.min, other.range)
            })
        });
        if targets.is_empty() {
            continue;
        }
        // Before the queue finishes, estimate whether any point around a
        // live anchor could cover the target. Never issue a guessed placement.
        if produce {
            let best = targets
                .iter()
                .filter(|&&(q, min, max, _)| {
                    active_sites
                        .iter()
                        .any(|&p| reaches(p, q, (min - 4 * SCALE).max(0), max + 4 * SCALE))
                })
                .map(|v| v.3)
                .max()
                .unwrap_or(0);
            let merit = best - s.price / 3;
            let quality = 50 + (crate::valuation::strength(s, 100) / 100).clamp(0, 400);
            let merit = merit * quality / 100;
            if merit > score {
                result.order = Some((if best >= 3400 { 241 } else { 226 }, code));
                score = merit;
            }
        }
        for &v in w
            .offers
            .iter()
            .filter(|v| v["kind"] == "place" && v["type"] == code && v["category"] == "defense")
        {
            let Some(at) = Cell::at(v) else { continue };
            if !active_sites.iter().any(|p| at.d(*p) <= 144)
                || at.d(w.home) < apart
                || !a.extension.accepts(t, v)
                || w.bases.iter().any(|b| {
                    t.book.kind(b.code) == Kind::Refinery
                        && crate::knowledge::unloading_pad(t.book, b.code, b.pos).d(at) < 9
                })
                || t.intel.knowledge.hazards.iter().any(|h| h.contains(at))
            {
                continue;
            }
            let center = Cell(at.0 + s.footprint.0 / 2, at.1 + s.footprint.1 / 2);
            let mut gain = 0i64;
            for &(q, min, max, value) in &targets {
                if reaches(center, q, min, max) {
                    gain += i64::from(value);
                }
            }
            if gain == 0 {
                continue;
            }
            let exposed = t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && e.danger > 0)
                .take(48)
                .any(|e| {
                    let h = e.stats.hit(&s);
                    h.damage > 0 && reaches(center, e.center(), h.min, h.range)
                });
            if exposed {
                continue;
            }
            // Break ties in favour of the safe edge facing the next leg.
            gain = gain * 1000 + i64::from(at.d(w.home).min(999));
            let rank = (!a.deploying.departures.exposed(t, code, at), gain);
            if rank > placed {
                result.place = Some(v);
                placed = rank;
            }
        }
    }
    result
}
