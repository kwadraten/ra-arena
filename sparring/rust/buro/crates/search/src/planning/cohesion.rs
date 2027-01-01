//! Ordinary members of an existing squad only. No persistent memberships.
use super::{
    evidence::{Evidence, STEP},
    menu::{Book, Codes},
};
use crate::{Act, SCALE};

pub(super) fn supporting(e: &Evidence) -> u64 {
    let mut allowed = 0;
    for (i, o) in e.c.orders.iter().enumerate() {
        if o.mutual_fire && e.b.actors[i].mobile && !e.controller(i) && e.flying & (1 << i) == 0 {
            allowed |= 1 << i;
        }
    }
    (0..e.b.menus.len())
        .filter(|&i| e.squads[i] & allowed != 0)
        .fold(0, |m, i| m | (1 << i))
        & allowed
}

fn timely(e: &Evidence, i: usize, j: usize) -> bool {
    let a = e.b.actors[i];
    let h = e.b.hit(i, j);
    let d = a.pos.distance(e.b.actors[j].pos);
    h.damage > 0
        && !h.suicide
        && a.ready <= 3 * STEP
        && d >= h.min
        && (d <= h.range || (d <= h.range + a.speed * 3 * STEP && e.blocked[i] & (1 << j) == 0))
}

pub(super) fn proposals(e: &Evidence, book: &Book) -> [Option<Codes>; 2] {
    let mut plans = [book.scripts[0]; 2];
    if !e.c.joint {
        return [None; 2];
    }
    for (i, o) in e.c.orders.iter().enumerate() {
        if e.squads[i] == 0 || e.controller(i) {
            continue;
        }
        let a = e.b.actors[i];
        let cmd = |k: u8| e.b.menus[i].legal[k as usize];
        let current = cmd(plans[0][i]);
        if let Some(post) = o.post
            && !matches!(current,Act::Pursue(j) if timely(e,i,j))
            && let Some((_, k)) = book.choices[i]
                .iter()
                .filter_map(|&k| {
                    let gap = a.pos.distance(post);
                    match cmd(k) {
                        Act::Guard if gap <= SCALE => Some((0, k)),
                        Act::Move(p) if gap > SCALE && p.distance(post) < gap => {
                            Some((p.distance(post), k))
                        }
                        _ => None,
                    }
                })
                .min()
        {
            plans[0][i] = k;
        }
        if e.supporting & (1 << i) == 0 {
            continue;
        }
        let mut peers = e.squads[i] & e.supporting;
        while peers != 0 {
            let k = peers.trailing_zeros() as usize;
            peers &= peers - 1;
            if let Act::Pursue(j) = e.b.menus[k].legal[book.scripts[0][k] as usize]
                && timely(e, k, j)
                && timely(e, i, j)
                && timely(e, j, k)
                && let Some(&order) = book.choices[i].iter().find(|&&x| cmd(x) == Act::Pursue(j))
            {
                plans[1][i] = order;
                break;
            }
        }
    }
    plans.map(|v| (v != book.scripts[0]).then_some(v))
}

/// Three additional *fixed joint scripts*. A non-free member can follow
/// its script, but its individual search menu is never widened. In particular
/// a Guard is never invented when the unit can only attack.
pub(super) fn march(e: &Evidence, book: &Book) -> [Option<Codes>; 3] {
    if !e.c.joint {
        return [None; 3];
    }
    let base = book.scripts[0];
    let mut plans = [base; 3];
    let mut moved = [0u64; 3];
    let mut unavailable = 0u64;
    let eligible = e.c.orders.iter().enumerate().fold(0u64, |mask, (i, o)| {
        if o.line.is_some() && e.b.actors[i].mobile && !e.controller(i) {
            mask | (1 << i)
        } else {
            mask
        }
    }) & !(e.flying | e.protected);
    for &i in &book.rank {
        if eligible & (1 << i) == 0 || e.squads[i] & eligible == 0 {
            continue;
        }
        let line = e.c.orders[i].line.unwrap();
        let at = e.b.actors[i].pos;
        let legal = &e.b.menus[i].legal;
        let group = e.squads[i] | (1 << i);
        let shot = book.choices[i].iter().find(|&&k| {
            let Act::Pursue(j) = legal[k as usize] else {
                return false;
            };
            let h = e.b.hit(i, j);
            e.b.actors[i].ready <= STEP
                && h.damage > 0
                && (h.min..=h.range).contains(&at.distance(e.b.actors[j].pos))
        });
        if let Some(&k) = shot {
            // Do not turn aside or drop a direct shot to dress a rank.
            plans[0][i] = k;
            plans[1][i] = k;
            if line.lead && !e.b.actors[i].infantry {
                plans[2][i] = k;
            }
            continue;
        }
        let guard = legal
            .iter()
            .position(|a| line.can_stop && *a == Act::Guard)
            .map(|k| k as u8);
        if line.lead && !e.b.actors[i].infantry {
            let Some(k) = guard else {
                // Do not let a front vehicle keep pursuing while its peers fan out.
                unavailable |= group;
                continue;
            };
            plans[2][i] = k;
            moved[2] |= group;
        }
        for (kind, (root, ideal)) in plans
            .iter_mut()
            .zip([
                if line.lead { at } else { line.step },
                if line.lead && line.spread == line.step {
                    at
                } else {
                    line.spread
                },
            ])
            .enumerate()
        {
            let gap = at.distance(ideal);
            let step = legal
                .iter()
                .enumerate()
                .filter_map(|(k, &a)| {
                    let Act::Move(to) = a else { return None };
                    let miss = to.distance(ideal);
                    if miss >= gap || to.distance(at) > 3 * SCALE || (line.lead && to != ideal) {
                        return None;
                    }
                    // Reserve the destination before admitting another vehicle.
                    if !e.b.actors[i].infantry
                        && book.rank.iter().any(|&j| {
                            j != i
                                && !e.b.actors[j].infantry
                                && (e.b.menus[j].legal[root[j] as usize] == a
                                    || (e.b.actors[j].pos == to
                                        && e.c
                                            .orders
                                            .get(j)
                                            .and_then(|o| o.line)
                                            .is_some_and(|l| l.lead)))
                        })
                    {
                        return None;
                    }
                    Some((miss, k as u8))
                })
                .min();
            if let Some((_, k)) = step {
                root[i] = k;
                moved[kind] |= group;
            } else if line.lead
                && let Some(k) = guard
            {
                root[i] = k;
            }
        }
    }
    // Do not spend a movement slot on a pure retarget or duplicate.
    for (plan, active) in plans.iter_mut().zip(moved) {
        for &i in &book.rank {
            if (active & !unavailable) & (1 << i) == 0 {
                plan[i] = base[i];
            }
        }
    }
    std::array::from_fn(|i| {
        (plans[i] != base && !plans[..i].contains(&plans[i])).then_some(plans[i])
    })
}
