//! An answer to tanks. As long as the rival owns more of them, a refinery is
//! a gift to him: he takes it before it has paid. The gap closes with own
//! tanks, and until the factory catches up with soldiers whose weapon
//! ignores armor. They need nothing but a barracks.
use super::*;
use crate::{operations::balance::fights, production::Production};

/// One tank more or less is no gap.
const TANK: i64 = 900;
/// Soldiers that answer one tank, at most this many in total.
const MOST: usize = 6;
/// Tanks this close to the yard leave no time for a factory.
const NEAR: i32 = 40;

/// Whether growth waits, and how many anti-armor soldiers are wanted.
fn verdict(foe: i64, own: i64, crew: usize, near: bool) -> (bool, usize) {
    let gap = foe - own;
    if foe < 2 * TANK && !(near && foe >= TANK) || gap < TANK {
        return (false, 0);
    }
    // Two of them cost as much as one tank and beat it.
    let wanted = (gap / TANK) as usize + usize::from(near);
    (true, wanted.min(MOST).saturating_sub(crew))
}

fn heavy(t: &Turn, code: &str, category: &str) -> bool {
    let s = t.book.get(code, category, 0, None);
    category == "vehicle" && fights(&s) && s.price >= 600 && !t.book.has_role(code, Role::Miner)
}

/// Living value of the remembered rival tanks, and whether they are close.
fn rival(t: &Turn) -> (i64, bool) {
    t.intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| !c.fixed && heavy(t, &c.code, &c.category))
        .fold((0, false), |(sum, near), c| {
            let price = i64::from(t.book.get(&c.code, &c.category, 0, None).price);
            (
                sum + price * i64::from(c.quality.clamp(40, 100)) / 100,
                near || c.cell.d(t.w.home) <= NEAR * NEAR,
            )
        })
}

fn own(t: &Turn) -> i64 {
    t.w.units
        .iter()
        .filter(|u| heavy(t, u.code, u.category))
        .map(|u| i64::from(t.book.profile(*u).price) * i64::from(u.hp.unwrap_or(100)) / 100)
        .sum()
}

/// Soldiers with a weapon against heavy armor, by side.
const CREW: &[&str] = &["SHK", "GGI", "BRUTE"];

/// The part of the hidden army that the belief expects on tracks. A rival who
/// owns a crowd has spent his money on soldiers.
fn unseen(hidden: i64, crowd: usize, tanks: bool) -> i64 {
    if !tanks {
        return 0;
    }
    (hidden - crowd as i64 * 100).max(0) * 3 / 4
}

fn look(t: &Turn) -> (bool, usize, bool) {
    let (mut foe, near) = rival(t);
    if t.policy.knobs.on("armor-forecast")
        && let Some(p) = t.intel.knowledge.primary()
    {
        foe += unseen(
            p.belief.expected_hidden_army,
            p.crowd,
            foe > 0 || p.factories > 0,
        );
    }
    let (behind, wanted) = verdict(foe, own(t), t.w.count(CREW), near);
    (behind, wanted, near)
}

/// Rival aircraft that shoot. A spy plane is no reason for flak.
fn raided(t: &Turn) -> bool {
    t.intel.knowledge.contacts.iter().any(|c| {
        let s = t.book.get(&c.code, &c.category, 0, None);
        s.air && s.primary.base > 0
    })
}

/// Growth beyond the second refinery and the fourth worker waits, and so does
/// everything that neither stops a tank nor feeds the factory.
pub(super) fn premature(t: &Turn, code: &str) -> bool {
    if !t.policy.knobs.on("armor-gap") {
        return false;
    }
    let dock = t.book.kind(code) == Kind::Refinery && count_kind(t.w, t.book, Kind::Refinery) >= 2;
    let worker = t.book.has_role(code, Role::Miner)
        && t.w.count_codes(t.book.codes_of_role(Role::Miner)) >= 4;
    let kind = t.book.kind(code);
    let luxury = matches!(kind, Kind::Lab | Kind::Superweapon)
        || kind == Kind::Defense && !crate::outpost::fortify::ground_gun(t, code) && !raided(t)
        || t.w.offers.iter().any(|a| {
            a["kind"] == "produce"
                && text(a, "type") == code
                && text(a, "category") == "vehicle"
                && !worker
                && !t.book.has_role(code, Role::Miner)
                && !t.book.has_role(code, Role::Mcv)
                && !heavy(t, code, "vehicle")
        }) && !raided(t)
            && t.intel.knowledge.primary().is_none_or(|p| p.crowd < 14);
    if !(dock || worker || luxury) {
        return false;
    }
    let (behind, _, near) = look(t);
    // A distant gap can be closed with income, but nearby armor takes priority.
    behind
        && (near
            || !(t.policy.knobs.on("engine-workers")
                && engine::growth(t)
                && (!engine::adaptive(t) || dock || worker)))
}

pub(super) fn request(t: &Turn, p: &Production) -> Option<(u8, String)> {
    if !t.policy.knobs.on("shock-troops") {
        return None;
    }
    let (_, wanted, near) = look(t);
    // A radiation field kills them on the way. At the gates there is no choice.
    if wanted == 0 || !near && !crate::fronts::eruption::threats(t).is_empty() {
        return None;
    }
    CREW.iter()
        .find(|c| {
            t.w.offers
                .iter()
                .any(|a| a["kind"] == "produce" && text(a, "type") == **c)
                && !p.requested(c)
        })
        .map(|c| (if near { 241 } else { 233 }, (*c).to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_even_tank_race_changes_nothing() {
        assert_eq!(verdict(0, 0, 0, false), (false, 0));
        assert_eq!(verdict(900, 0, 0, false), (false, 0), "a single scout");
        assert_eq!(verdict(3_600, 3_600, 0, true), (false, 0));
    }

    #[test]
    fn the_belief_adds_tanks_only_to_a_rival_who_builds_them() {
        assert_eq!(unseen(4_000, 0, true), 3_000);
        assert_eq!(unseen(4_000, 0, false), 0);
        assert_eq!(unseen(4_000, 45, true), 0, "the money went to soldiers");
    }

    #[test]
    fn a_gap_stops_growth_and_calls_for_soldiers() {
        assert_eq!(verdict(6_300, 1_800, 0, false), (true, 5));
        assert_eq!(verdict(6_300, 1_800, 4, false), (true, 1));
        assert_eq!(verdict(900, 0, 0, true), (true, 2), "it is at the gates");
        assert_eq!(verdict(30_000, 0, 0, true).1, MOST);
    }
}
