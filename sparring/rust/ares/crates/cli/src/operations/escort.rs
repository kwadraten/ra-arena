//! A task allocation and a live escort have different meanings. Recheck
//! surviving actors and their present location before crediting the convoy.
use super::*;
use ares_tasks::Actor;

struct Seat {
    id: Actor,
    code: String,
    pos: Cell,
}
pub(super) struct Detail {
    at: Cell,
    seats: Vec<Seat>,
}
impl Detail {
    pub fn new(at: Cell) -> Self {
        Self {
            at,
            seats: Vec::new(),
        }
    }
    pub fn allocate(&mut self, id: Actor, u: Object) {
        if self.seats.len() < 32 {
            self.seats.push(Seat {
                id,
                code: u.code.to_owned(),
                pos: u.pos,
            });
        }
    }
    pub fn present(&self, t: &Turn, center: Cell, tank: Stats) -> (i32, i32) {
        if self.at.d(center) > 64 {
            return (0, 0);
        }
        let mut current = 0;
        let mut close = 0;
        let mut counted = Vec::new();
        for seat in &self.seats {
            // An unmatched seat may rebind only to a fresh, spatially
            // compatible actor of the same class. Never count one twice.
            let unit = t
                .ids
                .get(seat.id)
                .filter(|u| u.code == seat.code && seat.pos.d(u.pos) <= 64)
                .map(|u| (seat.id, u))
                .or_else(|| {
                    t.ids
                        .units
                        .iter()
                        .filter(|(id, u)| {
                            !t.ids.previous.contains_key(id)
                                && !counted.contains(*id)
                                && !self.seats.iter().any(|s| s.id == **id)
                                && u.code == seat.code
                                && u.pos.d(seat.pos) <= 16
                        })
                        .min_by_key(|(id, u)| (u.pos.d(seat.pos), **id))
                        .map(|(&id, &u)| (id, u))
                });
            let Some((id, u)) = unit else { continue };
            if !is_ours(t, u) || counted.contains(&id) {
                continue;
            }
            counted.push(id);
            let weight = power(u, t.book.profile(u), tank);
            current += weight;
            if center.d(u.pos) <= 100 {
                close += weight;
            }
        }
        (current, close)
    }
}
