//! A dog that left with a scouting patrol does not cover an entrance.
//! Only an advertised static detector radius can reduce demand for a post.
use super::*;

pub(super) fn late(t: &Turn) -> bool {
    t.policy.knobs.on("counterespionage") && t.w.frame >= 4000
}

/// An early refinery can already expose the entire treasury, including
/// after a capture. Only keep an existing local detector. A lone scout
/// on the far side of the map is never recalled for this insurance.
pub(super) fn treasury(t: &Turn) -> Option<Cell> {
    let w = t.w;
    if !t.policy.knobs.on("counterespionage")
        || w.frame >= 3000
        || w.units.len() > 512
        || w.bases.len() > 256
        || t.book.spy_percent <= 0
        || !w.view["exploredTerrain"].is_array()
    {
        return None;
    }
    let loss = i64::from(w.cash?.max(0)) * i64::from(t.book.spy_percent.min(100)) / 100;
    w.bases
        .iter()
        .filter(|&&b| {
            let stats = t.book.profile(b);
            b.hp != Some(0) && stats.spyable && stats.storage > 0
        })
        .filter_map(|b| {
            w.units
                .iter()
                .filter_map(|&u| {
                    if !SCOUT.contains(&u.code)
                        || u.hp == Some(0)
                        || !u.can("march")
                        || u.pos.d(b.pos) > 100
                    {
                        return None;
                    }
                    let dog = t.book.profile(u);
                    (dog.detector
                        && dog.cost_known
                        && dog.price > 0
                        && loss >= 10 * i64::from(dog.price))
                    .then_some((u.pos.d(b.pos), b.pos))
                })
                .min()
        })
        .min()
        .map(|(_, p)| p)
}

// Secondary may be a NeverUse scanner. Its range informs patrol position
// only. It cannot establish ground truth about a disguise or a kill.
pub(super) fn overlap(
    t: &Turn,
    b: Object,
    dog: Object,
    covered: &BTreeSet<Cell>,
    goal: Cell,
) -> Vec<(Cell, i32)> {
    let s = t.book.profile(dog);
    let reach = (s.secondary.range / SCALE).clamp(0, 10);
    if !t.policy.knobs.on("counterespionage")
        || !s.detector
        || reach < 3
        || t.w.frame < 3000
        || !exposed(t, b)
        || t.intel.knowledge.provenance.alert.is_some()
    {
        return vec![];
    }
    let mut approaches =
        t.w.bases
            .iter()
            .copied()
            .filter_map(|q| {
                if b.pos == q.pos
                    || b.pos.d(q.pos) > (reach * 2 + 4).pow(2)
                    || covered.iter().any(|p| p.d(q.pos) <= 16)
                    || !exposed(t, q)
                {
                    return None;
                }
                let (w, h) = t.book.profile(q).footprint;
                let entry = Cell(
                    goal.0.clamp(q.pos.0, q.pos.0 + w.clamp(1, 6) - 1),
                    goal.1.clamp(q.pos.1, q.pos.1 + h.clamp(1, 6) - 1),
                );
                Some((entry, alarm_value(t, q).clamp(1, 12000)))
            })
            .collect::<Vec<_>>();
    approaches.sort_unstable_by_key(|&(p, v)| (p.d(b.pos), Reverse(v), p));
    approaches.truncate(8);
    approaches
}

fn exposed(t: &Turn, b: Object) -> bool {
    let s = t.book.profile(b);
    s.spyable
        && b.hp != Some(0)
        && (s.power > 0
            || s.storage > 0
            || matches!(t.book.kind(b.code), Kind::Factory | Kind::Lab))
}

pub(super) fn vacancy(t: &Turn, staff: usize, emergency: bool) -> bool {
    let w = t.w;
    if !late(t) || staff >= 4 || !emergency && w.cash.unwrap_or(0) < 1100 {
        return false;
    }
    let mut sites = w
        .bases
        .iter()
        .copied()
        .filter(|&b| exposed(t, b))
        .collect::<Vec<_>>();
    if sites.is_empty() {
        return false;
    }
    let local = w
        .units
        .iter()
        .filter(|&&u| {
            SCOUT.contains(&u.code)
                && u.hp != Some(0)
                && t.book.profile(u).detector
                && sites.iter().any(|b| u.pos.d(b.pos) <= 144)
        })
        .count();
    // Buy a third local guard only after an observed intrusion, a large
    // treasury at risk or evidence of opponent technology. Preserve the
    // infantry queue for our own specialists in a tight economy.
    if local >= 2
        && !emergency
        && w.cash.unwrap_or(0) < 3500
        && !t.intel.knowledge.contacts.iter().any(|c| {
            c.quality >= 50
                && crate::knowledge::contains_code(crate::knowledge::CodeSet::TechContact, &c.code)
        })
    {
        return false;
    }
    if local >= 3 {
        return false;
    }
    sites.sort_by_key(|b| (Reverse(alarm_value(t, *b)), b.pos));
    let mut gaps = Vec::with_capacity(3);
    for b in sites {
        if gaps.iter().any(|p: &Cell| p.d(b.pos) <= 25)
            || w.bases.iter().any(|&u| {
                let s = t.book.profile(u);
                s.detector
                    && s.detect_range > 0
                    && (!s.powered || w.surplus.is_some_and(|x| x >= 0))
                    && b.pos.d(u.pos) < s.detect_range.pow(2)
            })
        {
            continue;
        }
        gaps.push(b.pos);
        if gaps.len() > local {
            return true;
        }
    }
    false
}

pub(super) fn priority(t: &Turn, b: Object, built: bool, covered: &BTreeSet<Cell>) -> i32 {
    if !late(t) || !exposed(t, b) || built {
        return 0;
    }
    let s = t.book.profile(b);
    // A power infiltration blacks out the grid regardless of current surplus.
    // A cash infiltration can transfer a fraction of all our funds.
    let risk = if s.power > 0 && t.book.spy_blackout > 0 {
        2300 + (t.book.spy_blackout.min(1600) as i32)
            + if covered.iter().any(|p| {
                t.w.bases
                    .iter()
                    .any(|&q| q.pos == *p && t.book.profile(q).power > 0)
            }) {
                0
            } else {
                900
            }
    } else if s.storage > 0 && t.book.spy_percent > 0 {
        1300 + t.w.cash.unwrap_or(0).clamp(0, 16000) * t.book.spy_percent.clamp(0, 100) / 100
    } else if t.book.kind(b.code) == Kind::Factory {
        4000
    } else if t.book.kind(b.code) == Kind::Lab {
        3300
    } else {
        0
    };
    // A single sentry is useful at several nearby entrances. Re-evaluate uncovered
    // neighbors for each post, so a second dog covers a different cluster.
    risk + t
        .w
        .bases
        .iter()
        .filter(|&&q| {
            q.pos != b.pos
                && q.pos.d(b.pos) <= 49
                && !covered.iter().any(|p| p.d(q.pos) <= 16)
                && exposed(t, q)
        })
        .take(3)
        .count() as i32
        * 240
}
