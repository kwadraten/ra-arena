//! Ends the rush defense. A rival who rushes keeps the label for the whole
//! game, and an army that only waits for the next crowd never wins it. The
//! Lanchester model compares the own field force with everything remembered of
//! the rival, his guns included. A clear and cheap victory opens the gate, and
//! it closes again only when the balance turns.
use super::balance::{Force, fights};
use super::*;

/// The first crowd has met the guns by then.
const EARLY: u32 = 4_500;
/// A handful of soldiers is a patrol, not a riposte.
const CORE: i32 = 12;
/// Soldiers a rival trains while the column walks, in percent of his crowd.
const FRESH: usize = 25;
/// Soldiers one desolator disposes of. Replays show up to forty.
const FIELD: usize = 10;

/// (odds in basis points, part of the own value that survives in percent)
fn decide(open: bool, odds: u32, left: i64, haste: i64) -> bool {
    if open {
        odds >= 6_000 && left >= 25 - haste / 2
    } else {
        odds >= 8_500 && left >= 55 - haste
    }
}

/// A standstill is no victory. The longer it lasts, the more a win may cost.
fn haste(frame: u32) -> i64 {
    (i64::from(frame) - 20_000).clamp(0, 24_000) / 800
}

/// Everything remembered of the rivals that fights on the ground and passes
/// the filter. Soldiers behind the remembered count are assumed as well.
pub(crate) fn rivals(
    t: &Turn,
    unseen: bool,
    keep: &dyn Fn(&crate::memory::Contact) -> bool,
) -> Force {
    let know = &t.intel.knowledge;
    let mut out = Force::default();
    let mut foot = 0;
    let mut code = "E2";
    for c in &know.contacts {
        let mut s = t.book.get(&c.code, &c.category, 0, None);
        if c.fixed && t.policy.knobs.on("hostile-bunkers") {
            s = crate::strategic::garrisoned(t.book, s);
        }
        if !fights(&s) {
            continue;
        }
        if c.category == "infantry" {
            foot += 1;
        }
        if let Some(basic) = crate::knowledge::BASIC_INFANTRY_CODES
            .iter()
            .find(|k| **k == c.code)
        {
            code = basic;
        }
        if keep(c) {
            out.add(&c.code, s, c.health, c.quality.clamp(40, 100), 1);
        }
    }
    if unseen {
        // The count lasts longer than the single contacts do.
        let crowd: usize = know.enemies.values().map(|p| p.crowd).sum();
        let n = (crowd.max(foot) * (100 + FRESH) / 100).saturating_sub(foot);
        // Whoever stands in a radiation field does not count.
        let n = n.saturating_sub(crate::fronts::eruption::carriers(t).len() * FIELD);
        out.add(
            code,
            t.book.get(code, "infantry", 0, None),
            100,
            100,
            n as i32,
        );
    }
    out
}

/// The odds in basis points that the soldiers and guns at home beat the
/// rival's known field army. Nothing is known without a single contact.
pub(crate) fn home_odds(t: &Turn) -> Option<u32> {
    let foe = rivals(t, crate::campaign::rushing(t), &|c| !c.fixed);
    if foe.len() == 0 {
        return None;
    }
    let mut own = Force::default();
    for &u in t.w.units.iter().filter(|u| is_ours(t, **u)) {
        own.add(u.code, t.book.profile(u), u.hp.unwrap_or(100), 100, 1);
    }
    own.garrison(t, None);
    Some(own.against(&foe).0)
}

/// Whether the force that waited for the crowd now goes after it.
/// Also returns own and hostile numbers, odds and the surviving share.
pub(super) fn due(t: &Turn, open: bool) -> (bool, Option<[i64; 4]>) {
    if !t.policy.knobs.on("riposte") || t.w.frame < EARLY {
        return (false, None);
    }
    let mut own = Force::default();
    for &u in
        t.w.units
            .iter()
            .filter(|u| is_ours(t, **u) && !crate::fronts::eruption::deterred(t, u.code))
    {
        own.add(u.code, t.book.profile(u), u.hp.unwrap_or(100), 100, 1);
    }
    let foe = rivals(t, true, &|_| true);
    let (odds, left) = own.against(&foe);
    let seen = [
        i64::from(own.len()),
        i64::from(foe.len()),
        i64::from(odds),
        left,
    ];
    let haste = if t.policy.knobs.on("riposte-clock") {
        haste(t.w.frame)
    } else {
        0
    };
    (
        own.len() >= CORE && decide(open, odds, left, haste),
        Some(seen),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_opens_for_a_cheap_victory_and_closes_late() {
        assert!(decide(false, 9_000, 70, 0));
        assert!(!decide(false, 9_000, 40, 0), "a costly victory can wait");
        assert!(!decide(false, 7_000, 70, 0));
        // Under way, it takes more than a small loss to turn around.
        assert!(decide(true, 7_000, 40, 0));
        assert!(!decide(true, 5_000, 40, 0));
        assert!(!decide(true, 7_000, 10, 0));
    }

    #[test]
    fn a_long_standstill_accepts_a_costly_victory_but_no_defeat() {
        assert_eq!(haste(12_000), 0);
        assert_eq!(haste(60_000), 30);
        assert!(decide(false, 9_000, 40, haste(36_000)));
        assert!(!decide(false, 9_000, 20, haste(60_000)));
        assert!(!decide(false, 5_000, 40, haste(60_000)));
    }
}
