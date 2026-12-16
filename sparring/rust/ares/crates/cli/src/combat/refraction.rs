//! Share exactly the same ordinary, ground-fragment profile between the
//! approach estimate and the 16-frame local search. Missing evidence does
//! not turn the child's damage into a bonus on the original target.
use super::*;
use ares_search::planning::{Fan, Fragments};

fn fan(spec: (i32, crate::rules::Slot), profiles: &[Stats]) -> Option<Fan> {
    let (count, shot) = spec;
    let rings = shot.range / SCALE;
    if !(1..=8).contains(&count)
        || !(1..=11).contains(&rings)
        || !shot.ground
        || shot.inaccurate
        || shot.suicide
        || shot.spawner
        || shot.effect != Effect::Damage
    {
        return None;
    }
    let damage = profiles
        .iter()
        .map(|q| {
            if q.air {
                0
            } else {
                shot.damage(q).clamp(0, 100_000)
            }
        })
        .collect::<Vec<_>>();
    damage.iter().any(|v| *v > 0).then_some(Fan {
        count: count as usize,
        rings,
        damage,
    })
}

pub(super) fn profile(
    book: &Book,
    code: &str,
    s: Stats,
    actor: usize,
    profiles: &[Stats],
) -> Option<Fragments> {
    let first = fan(book.fragments(code, s.veteran, 1)?, profiles)?;
    let p = s.primary;
    if p.effect != Effect::Damage || p.spawner || p.suicide || p.inaccurate {
        return None;
    }
    let mut trigger = 0;
    for (i, q) in profiles.iter().enumerate().take(MAX_ACTORS) {
        if i == actor || q.building || q.air {
            continue;
        }
        let Some(h) = s.selected(q) else { continue };
        if h.base == p.base
            && h.min == p.min
            && h.range == p.range
            && h.reload == p.reload
            && h.burst == p.burst
            && h.effect == p.effect
            && !h.suicide
            && s.hit(q).damage > 0
        {
            trigger |= 1 << i;
        }
    }
    (trigger != 0).then(|| Fragments {
        actor,
        trigger,
        first,
        second: book
            .fragments(code, s.veteran, 2)
            .and_then(|q| fan(q, profiles)),
    })
}
