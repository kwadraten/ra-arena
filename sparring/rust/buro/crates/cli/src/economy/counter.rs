//! Picks the vehicle that trades best against an infantry crowd. The usual
//! line assumes tank battles, yet a cannon spends its shells on single
//! soldiers. Values follow the square law: one unit is worth the root of its
//! damage rate times the time it survives, per credit.
use super::*;
use crate::rules::Stats;
use std::collections::BTreeMap;

/// Fewer soldiers are an escort, not a crowd.
const CROWD: usize = 10;

#[derive(Clone, Copy, Debug)]
struct Duel {
    /// Damage per 1000 frames against one soldier.
    rate: i64,
    /// Blast radius in leptons.
    splash: i32,
    body: i64,
    /// Damage per 1000 frames taken from one soldier.
    taken: i64,
    price: i64,
}

/// Square-law value per 1000 credits. Soldiers stand shoulder to shoulder, so
/// a blast of one cell reaches about three of them.
fn exchange(d: Duel) -> i64 {
    if d.rate <= 0 || d.body <= 0 || d.price <= 0 {
        return 0;
    }
    let reached = 100 + i64::from(d.splash.clamp(0, 256)) * 200 / 256;
    let survival = d.body * 1000 / d.taken.max(1);
    let square = (d.rate * reached / 100).saturating_mul(survival);
    square.max(0).isqrt() * 1000 / d.price
}

fn duel(s: Stats, soldier: &Stats) -> Duel {
    Duel {
        rate: crate::valuation::output(s, soldier),
        splash: s.hit(soldier).splash,
        body: i64::from(s.full),
        taken: crate::valuation::output(*soldier, &s),
        price: i64::from(crate::strategic::price(s)),
    }
}

/// Number of counter units for a crowd, or zero if armor is the real threat.
fn quota(foot: usize, soldier_price: i64, field: i64) -> usize {
    if foot < CROWD || foot as i64 * soldier_price * 2 < field {
        return 0;
    }
    foot.div_ceil(6).clamp(2, 8)
}

pub(super) fn request(t: &Turn, line: Option<&str>) -> Option<(u8, String)> {
    if !t.policy.knobs.on("crowd-counter") {
        return None;
    }
    let enemy = t.intel.knowledge.primary()?;
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &t.intel.knowledge.contacts {
        if c.category == "infantry" && !c.fixed {
            *kinds.entry(c.code.as_str()).or_default() += 1;
        }
    }
    let (code, _) = kinds.into_iter().max_by_key(|(code, n)| (*n, *code))?;
    let soldier = t.book.get(code, "infantry", 0, None);
    if !soldier.cost_known || !soldier.body_known {
        return None;
    }
    let wanted = quota(
        enemy.foot,
        i64::from(crate::strategic::price(soldier)),
        enemy.field,
    );
    if wanted == 0 {
        return None;
    }
    let value = |code: &str| exchange(duel(t.book.get(code, "vehicle", 0, None), &soldier));
    let (best, code) =
        t.w.offers
            .iter()
            .filter(|a| a["kind"] == "produce" && text(a, "category") == "vehicle")
            .map(|a| text(a, "type"))
            .filter(|code| {
                let s = t.book.get(code, "vehicle", 0, None);
                s.cost_known && s.body_known && crate::valuation::line(s, "vehicle")
            })
            .map(|code| (value(code), code))
            .max()?;
    // A small edge is not worth a line that is weak against everything else.
    let usual = line.map_or(0, value);
    (best * 10 > usual * 13 && t.w.count(&[code]) < wanted).then(|| (236, code.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stock numbers against a 125-point soldier with 15 damage per 25 frames.
    const FLAK: Duel = Duel {
        rate: 1250,
        splash: 256,
        body: 180,
        taken: 150,
        price: 500,
    };
    const CANNON: Duel = Duel {
        rate: 340,
        splash: 77,
        body: 400,
        taken: 150,
        price: 900,
    };

    #[test]
    fn a_blast_weapon_beats_a_cannon_against_soldiers() {
        assert!(exchange(FLAK) * 10 > exchange(CANNON) * 13);
        // Without the blast and with a slow gun the advantage is gone.
        let dud = Duel {
            rate: 300,
            splash: 0,
            ..FLAK
        };
        assert!(exchange(dud) < exchange(FLAK) / 2);
    }

    #[test]
    fn unarmed_or_unpriced_vehicles_have_no_value() {
        assert_eq!(exchange(Duel { rate: 0, ..FLAK }), 0);
        assert_eq!(exchange(Duel { price: 0, ..FLAK }), 0);
        assert!(exchange(Duel { taken: 0, ..FLAK }) > 0);
    }

    #[test]
    fn only_a_real_crowd_changes_the_line() {
        assert_eq!(quota(9, 100, 900), 0);
        assert_eq!(quota(10, 100, 1_000), 2);
        assert_eq!(quota(42, 100, 4_200), 7);
        assert_eq!(quota(200, 100, 20_000), 8);
        // Twelve soldiers next to eight tanks are an escort.
        assert_eq!(quota(12, 100, 8_400), 0);
    }
}
