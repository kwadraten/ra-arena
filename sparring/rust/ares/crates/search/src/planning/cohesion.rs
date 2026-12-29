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
