//! The opening against a house that the engine runs. Such a house starts with
//! several times the usual bank and earns more from its ore, but it spends the
//! money only as fast as its yards work and sends nothing serious before its
//! factories stand. Whoever meets it with an early crowd wastes the only time
//! in which the own income can grow in peace. The factory therefore comes
//! right after the first refinery, and its first products are workers.
use super::*;

/// Soldiers that keep scouts and engineers out meanwhile.
pub(super) const GUARD: usize = 10;
/// The first armored wave of such a house arrives around this time.
const PEACE: u32 = 8_600;
/// Workers that the peace pays for.
const WORKERS: usize = 6;
/// With that many the first tank may roll.
const CORE: usize = 4;

/// Whether every rival still standing is run by the engine. The players' list
/// says so in public, and the belief about the rival's bank rests on it too.
pub(crate) fn mechanical(t: &Turn) -> bool {
    engine_run(list(t.w.view, "players"))
}

fn engine_run(players: &[serde_json::Value]) -> bool {
    let mut foes = players
        .iter()
        .filter(|p| p["own"] == false && p["defeated"] != true)
        .peekable();
    foes.peek().is_some() && foes.all(|p| p["human"] == false)
}

/// A body of enemies at the gates ends the peace at once.
fn peaceful(frame: u32, quiet: bool) -> bool {
    frame <= PEACE && quiet
}

/// Whether growth has the first claim on the money.
pub(crate) fn opening(t: &Turn) -> bool {
    t.policy.knobs.on("steady-growth") && mechanical(t) && peaceful(t.w.frame, industry::calm(t))
}

/// Whether the line and the workers it is built for are still missing. Guns
/// and specialists wait until then.
pub(crate) fn busy(t: &Turn) -> bool {
    opening(t)
        && unfinished(
            t.w.count(&kind_codes(t.book, Kind::Factory)),
            t.w.count(MINER),
        )
}

fn unfinished(factories: usize, workers: usize) -> bool {
    factories == 0 || workers < CORE
}

/// Everything that the growing plant neither needs nor feeds.
pub(super) fn premature(t: &Turn, code: &str) -> bool {
    if !busy(t) {
        return false;
    }
    let kind = t.book.kind(code);
    let have = count_kind(t.w, t.book, kind);
    let basic = crate::knowledge::BASIC_INFANTRY_CODES.contains(&code);
    !(essential(kind, have)
        || t.book.has_role(code, Role::Miner)
        || t.book.has_role(code, Role::Mcv)
        || basic && t.w.count(crate::knowledge::BASIC_INFANTRY_CODES) < GUARD
        || crate::knowledge::SCOUT_CODES.contains(&code) && t.w.count(&[code]) == 0
        // An oil derrick pays for the engineer who takes it.
        || t.book.has_role(code, Role::Engineer) && t.w.count(&[code]) == 0)
}

fn essential(kind: Kind, have: usize) -> bool {
    match kind {
        Kind::ConYard | Kind::Power | Kind::Refinery => true,
        Kind::Barracks | Kind::Factory => have == 0,
        _ => false,
    }
}

/// Workers that the opening asks for before the first tank.
pub(super) fn workers(t: &Turn) -> Option<usize> {
    opening(t).then_some(WORKERS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_field_of_engine_houses_counts() {
        let own = json!({"own": true, "human": true});
        let engine = json!({"own": false, "human": false});
        let bot = json!({"own": false, "human": true});
        let gone = json!({"own": false, "human": true, "defeated": true});
        assert!(engine_run(&[own.clone(), engine.clone()]));
        assert!(!engine_run(&[own.clone(), bot.clone()]));
        assert!(!engine_run(&[own.clone(), engine.clone(), bot]));
        assert!(engine_run(&[own.clone(), engine, gone]));
        assert!(!engine_run(&[own]), "nobody is left to judge");
    }

    #[test]
    fn guns_wait_for_the_line_and_most_of_its_workers() {
        assert!(unfinished(0, 9));
        assert!(unfinished(1, CORE - 1));
        assert!(!unfinished(1, CORE));
        assert!(essential(Kind::Refinery, 2) && essential(Kind::Factory, 0));
        assert!(!essential(Kind::Factory, 1) && !essential(Kind::Defense, 0));
    }

    #[test]
    fn a_body_at_the_gates_or_the_clock_ends_the_peace() {
        assert!(peaceful(3_000, true));
        assert!(!peaceful(3_000, false));
        assert!(!peaceful(PEACE + 1, true));
    }
}
