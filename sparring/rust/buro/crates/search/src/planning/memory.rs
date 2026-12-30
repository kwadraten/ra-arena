//! Rebind only a single unambiguous observation. No actor or target alias
//! survives the decision. A hint proposes a candidate, it cannot force one.
use super::*;
use crate::SCALE;

fn tolerance(b: &Battle, i: usize) -> i32 {
    let obj = b.actors[i];
    if obj.mobile && obj.speed > 0 {
        (obj.speed * 16 + SCALE).min(3 * SCALE)
    } else {
        0
    }
}

fn own(c: &Context, i: usize) -> Option<u64> {
    let Track::Own(id) = c.tracks.get(i)? else {
        return None;
    };
    (c.tracks.iter().filter(|t| **t == Track::Own(*id)).count() == 1).then_some(*id)
}

fn encode(b: &Battle, c: &Context, a: Act) -> Option<Remembered> {
    Some(match a {
        Act::Move(p) => Remembered::Move(p),
        Act::Guard => Remembered::Guard,
        Act::Pursue(j) | Act::Cross(j, _) => {
            let Track::Contact { owner, code } = c.tracks.get(j)? else {
                return None;
            };
            if owner.is_empty() || code.is_empty() {
                return None;
            }
            let at = b.actors[j].pos;
            // Reject overlapping movement envelopes on the old frame
            // too. The next frame could show only a different survivor.
            if (b.friendly..b.actors.len()).any(|k| {
                k != j
                    && c.tracks[k] == c.tracks[j]
                    && b.actors[k].pos.distance(at) <= tolerance(b, k) + tolerance(b, j)
            }) {
                return None;
            }
            Remembered::Target {
                owner: owner.clone(),
                code: code.clone(),
                at,
                through: if let Act::Cross(_, end) = a {
                    Some(end)
                } else {
                    None
                },
            }
        }
    })
}

pub(super) fn remember(b: &Battle, c: &Context, next: &[Act], later: &[Act]) -> Vec<Hint> {
    if !c.reuse || c.tracks.is_empty() {
        return Vec::new();
    }
    next.iter()
        .enumerate()
        .filter_map(|(i, &a)| {
            let actor = own(c, i)?;
            let action = encode(b, c, a)?;
            let following = later
                .get(i)
                .copied()
                .filter(|&k| k != a)
                .and_then(|k| encode(b, c, k));
            Some(Hint {
                actor,
                frame: c.frame,
                group: b.actors[i].group,
                squad: c.squads.get(i).copied().unwrap_or(0),
                from: b.actors[i].pos,
                action,
                following,
            })
        })
        .collect()
}

fn decode(b: &Battle, c: &Context, i: usize, action: &Remembered) -> Option<Act> {
    let action = match action {
        Remembered::Move(to) => Act::Move(*to),
        Remembered::Guard => Act::Guard,
        Remembered::Target {
            owner,
            code,
            at,
            through,
        } => {
            let mut matches = (b.friendly..b.actors.len()).filter(|&j| {
                let Track::Contact {
                    owner: who,
                    code: kind,
                } = &c.tracks[j]
                else {
                    return false;
                };
                if owner != who || code != kind {
                    return false;
                }
                at.distance(b.actors[j].pos) <= tolerance(b, j)
            });
            let j = matches.next()?;
            if matches.next().is_some() {
                return None;
            }
            match through {
                Some(p) if b.actors[j].pos == *at => Act::Cross(j, *p),
                Some(_) => return None,
                None => Act::Pursue(j),
            }
        }
    };

    b.menus[i].legal.contains(&action).then_some(action)
}

pub(super) fn rebind(b: &Battle, c: &Context, i: usize) -> Option<(Act, Option<Act>)> {
    if !c.reuse || c.previous.is_empty() {
        return None;
    }
    let id = own(c, i)?;
    let mut rows = c
        .previous
        .iter()
        .filter(|h| h.actor == id && h.frame.checked_add(16) == Some(c.frame));
    let hint = rows.next()?;
    let unit = b.actors[i];
    if rows.next().is_some()
        || unit.group != hint.group
        || c.squads.get(i).copied().unwrap_or(0) != hint.squad
        || unit.pos.distance(hint.from) > unit.speed * 16 + SCALE
    {
        return None;
    }

    // The continuation can be discarded independently. It cannot be
    // resurrected if the current instruction has become illegal or stale.
    let root = decode(b, c, i, &hint.action)?;
    let following = hint.following.as_ref().and_then(|x| decode(b, c, i, x));
    Some((root, following))
}
