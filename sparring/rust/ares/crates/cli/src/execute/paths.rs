//! Upgrade only the exact winning single click from the current plan.
//! This keeps an entire route on one actor channel and one command slot.
use super::*;
use crate::combat::Turn;
use ares_tasks::Actor;
use std::{collections::BTreeMap, fmt::Write};

pub const LIMIT: usize = 6;
pub type Sent = BTreeMap<Actor, Vec<Cell>>;

#[derive(Default)]
pub struct Candidates(BTreeMap<Actor, (Cell, bool, Vec<Cell>)>);

// Single-click search caps the straight first leg at eight cells. A
// native itinerary can continue to its bend but may not take a shortcut.
fn consistent_head(pos: Cell, issued: Cell, bend: Cell) -> bool {
    if issued == bend {
        return true;
    }
    if !(0..512).contains(&bend.0) || !(0..512).contains(&bend.1) {
        return false;
    }
    let dx = bend.0 - pos.0;
    let dy = bend.1 - pos.1;
    (dx == 0 || dy == 0 || dx.abs() == dy.abs())
        && dx.abs().max(dy.abs()) > 8
        && issued == Cell(pos.0 + dx.signum() * 8, pos.1 + dy.signum() * 8)
}

impl Candidates {
    pub fn propose(&mut self, id: Actor, first: Cell, assault: bool, path: Vec<Cell>) {
        // Steer visits proposals in stable descending priority. A lower
        // priority route can have the same clipped head and another tail.
        // Remember even a winner without a usable tail so it stays single.
        self.0.entry(id).or_insert((first, assault, path));
    }

    pub fn apply(self, t: &Turn, orders: &mut [String]) -> Sent {
        let mut sent = Sent::new();
        if self.0.is_empty() || !t.w.view["exploredTerrain"].is_array() {
            return sent;
        }
        let mut branches = BTreeMap::new();
        for order in orders {
            let mut fields = order.split(':');
            if fields.next() != Some("r") {
                continue;
            }
            let Some(verb @ ("march" | "attack_march")) = fields.nth(1) else {
                continue;
            };
            let Some(alias) = fields.next() else { continue };
            let Some((&id, &u)) = t.ids.units.iter().find(|(_, u)| u.id == alias) else {
                continue;
            };
            let Some((first, assault, points)) = self.0.get(&id) else {
                continue;
            };
            let path_verb = if *assault {
                "attack_march_path"
            } else {
                "march_path"
            };
            if !(2..=LIMIT).contains(&points.len())
                || !consistent_head(u.pos, *first, points[0])
                || !u.can(path_verb)
                || !u.can(verb)
                || *assault != (verb == "attack_march")
                || *order != format!("r:{}:{verb}:{alias}:{}:{}", t.w.tick, first.0, first.1)
                || points.iter().enumerate().any(|(i, &p)| {
                    !t.map.in_playfield(p)
                        || !(0..512).contains(&p.0)
                        || !(0..512).contains(&p.1)
                        || points[..i].contains(&p)
                        || p == u.pos
                })
            {
                continue;
            }
            // Native shared tails cannot fork. Keep the legal ordinary
            // click if it would interfere with an earlier member's route.
            let successors = || {
                (1..points.len()).map(|i| (points[i], points.get(i + 1).map(|&q| (*assault, q))))
            };
            if successors().any(|(at, next)| branches.get(&at).is_some_and(|&prior| prior != next))
            {
                continue;
            }
            let mut token = format!("r:{}:{path_verb}:{alias}", t.w.tick);
            for p in points {
                write!(&mut token, ":{}:{}", p.0, p.1).expect("write to string");
            }
            if token.len() > 96 {
                continue;
            }
            branches.extend(successors());
            *order = token;
            sent.insert(id, points.clone());
        }
        sent
    }
}
