//! A repair depot as soon as the casualties are worth one. A tank with a
//! twentieth of its body left shoots like a new one, but it hides at home and
//! is missing from every attack. The depot returns it for a sixth of the price.
use super::*;
use crate::{investment::Investment, production::Production};

/// Healthier tanks still fight.
const HURT: i32 = 60;
/// Damage in credits that pays for the first pad, and for the second one.
const FIRST: i64 = 900;
const SECOND: i64 = 4_500;

/// How many pads the damage calls for.
fn pads(damage: i64) -> usize {
    usize::from(damage >= FIRST) + usize::from(damage >= SECOND)
}

/// What a full repair of all casualties restores, in credits.
fn damage(t: &Turn) -> i64 {
    t.w.units
        .iter()
        .filter(|u| u.category == "vehicle")
        .filter_map(|u| {
            Some((
                u.hp.filter(|&hp| (1..HURT).contains(&hp))?,
                t.book.profile(*u),
            ))
        })
        .filter(|(_, s)| s.primary.base > 0 && !s.air)
        .map(|(hp, s)| i64::from(s.price.max(0)) * i64::from(100 - hp) / 100)
        .sum()
}

pub(super) fn request(t: &Turn, m: &Investment, p: &Production) -> Option<(u8, String)> {
    let codes = crate::knowledge::REPAIR_CODES;
    if !t.policy.knobs.on("clinic")
        || !t.policy.knobs.on("depot-repair")
        || m.selling
        || (m.imminent || industry::pressed(t)) && !industry::lull(t)
        || t.w.count(codes) >= pads(damage(t))
        || codes.iter().any(|c| p.requested(c))
    {
        return None;
    }
    codes
        .iter()
        .find(|c| {
            t.w.offers
                .iter()
                .any(|a| a["kind"] == "produce" && text(a, "type") == **c)
        })
        .map(|c| (237, (*c).to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratches_do_not_pay_for_a_pad() {
        assert_eq!(pads(0), 0);
        assert_eq!(pads(600), 0, "one casualty can wait");
        assert_eq!(pads(1_300), 1);
        assert_eq!(pads(6_000), 2, "a queue of eight blocks one pad for long");
    }
}
