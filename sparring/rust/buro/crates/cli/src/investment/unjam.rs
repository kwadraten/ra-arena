//! Restarts haulers that dropped out of the gather cycle. The engine leaves a
//! hauler on guard duty when its refinery is busy or no ore is close by. An
//! empty one parked on the pad then locks every loaded one out for good, and
//! the queue in front of the pad in turn blocks its way out.
use super::*;

/// Standing still this long is no longer ordinary queueing.
const PATIENCE: u32 = 96;
/// A hauler that still believes in its entry order gets more time.
const STUBBORN: u32 = 480;
/// Cells around the pad that count as the queue.
const QUEUE: i32 = 3 * 3;

#[derive(Clone, Copy, Debug)]
struct Halt {
    loaded: bool,
    /// On the pad itself.
    parked: bool,
    queued: bool,
    /// The engine has no gather or entry mission for it.
    waiting: bool,
    still: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Remedy {
    Unload,
    BackOff,
    Leave,
}

/// `squatter` is an idle empty hauler on the pad, `busy` any unit there.
fn remedy(h: Halt, squatter: bool, busy: bool) -> Option<Remedy> {
    if h.still < PATIENCE {
        return None;
    }
    if !h.loaded {
        return (h.parked && h.waiting).then_some(Remedy::Leave);
    }
    if squatter {
        return h.queued.then_some(Remedy::BackOff);
    }
    (!busy && (h.waiting || h.still >= STUBBORN)).then_some(Remedy::Unload)
}

fn waiting(u: Object) -> bool {
    !matches!(
        text(u.raw, "mission"),
        "Harvest" | "Enter" | "Unload" | "Move" | ""
    )
}

fn covered(t: &Turn, p: Cell) -> bool {
    t.w.bases.iter().any(|b| {
        let (w, h) = t.book.profile(*b).footprint;
        (0..w.max(1)).contains(&(p.0 - b.pos.0)) && (0..h.max(1)).contains(&(p.1 - b.pos.1))
    })
}

/// A free cell outside the queue, close to the hauler.
fn refuge(
    t: &Turn,
    from: Cell,
    gate: Cell,
    used: &std::collections::BTreeSet<Cell>,
) -> Option<Cell> {
    let mut best: Option<(i32, Cell)> = None;
    for dy in -8..=8 {
        for dx in -8..=8 {
            let p = Cell(gate.0 + dx, gate.1 + dy);
            let d = p.d(gate);
            if !(25..=64).contains(&d)
                || !t.map.walk(p)
                || t.map.obstruction(p)
                || used.contains(&p)
                || covered(t, p)
                || t.w.units.iter().any(|u| u.pos == p)
            {
                continue;
            }
            let key = (from.d(p), p);
            if best.is_none_or(|b| key < b) {
                best = Some(key);
            }
        }
    }
    best.map(|b| b.1)
}

impl Investment {
    /// Returns true if the hauler received an order.
    pub(super) fn unjam<'a>(
        &self,
        t: &Turn<'_, 'a>,
        out: &mut Plan<'a>,
        id: Actor,
        car: &Miner,
        used: &mut std::collections::BTreeSet<Cell>,
    ) -> bool {
        if !t.policy.knobs.on("miner-unjam") || !t.policy.knobs.on("economy") {
            return false;
        }
        let Some(u) = t.ids.get(id) else {
            return false;
        };
        let still = t.w.frame.saturating_sub(car.still_since);
        if still < PATIENCE || danger(t, u.pos) > 0 {
            return false;
        }
        let cap = t.book.profile(u).storage;
        // The queue in front of a pad makes a farther refinery attractive.
        let Some(home) =
            t.w.bases
                .iter()
                .filter(|b| {
                    t.book.kind(b.code) == Kind::Refinery
                        && t.book.deposits_at(u.code, b.code)
                        && danger(t, dock(**b)) == 0
                })
                .min_by_key(|b| {
                    let gate = dock(**b);
                    let line =
                        t.w.units
                            .iter()
                            .filter(|o| {
                                o.id != u.id
                                    && t.book.has_role(o.code, Role::Miner)
                                    && o.pos.d(gate) <= QUEUE
                            })
                            .count() as i32;
                    (cells(u.pos, gate) + line * 12, b.id)
                })
                .copied()
        else {
            return false;
        };
        let gate = dock(home);
        let guest = t.ids.units.iter().find(|(_, o)| o.pos == gate);
        let squatter = guest.is_some_and(|(other, o)| {
            *other != id
                && num(o.raw, "cargo") == Some(0)
                && waiting(*o)
                && self
                    .miners
                    .get(other)
                    .is_some_and(|c| t.w.frame.saturating_sub(c.still_since) >= PATIENCE)
        });
        let halt = Halt {
            loaded: car.cargo * 2 >= cap,
            parked: t
                .w
                .bases
                .iter()
                .any(|b| t.book.kind(b.code) == Kind::Refinery && dock(*b) == u.pos),
            queued: u.pos.d(gate) <= QUEUE,
            waiting: waiting(u),
            still,
        };
        match remedy(halt, squatter, guest.is_some_and(|(other, _)| *other != id)) {
            Some(Remedy::Unload) if u.can("enter") => {
                out.push((196, Intent::Interact(u, "enter", home)));
                true
            }
            Some(Remedy::BackOff) if u.can("march") => {
                let Some(p) = refuge(t, u.pos, gate, used) else {
                    return false;
                };
                used.insert(p);
                out.push((196, Intent::Route(u, p, false)));
                true
            }
            Some(Remedy::Leave) if u.can("march") => {
                let field = t
                    .map
                    .atlas
                    .fields
                    .iter()
                    .filter(|f| {
                        f.cells > 0
                            && !self.safety.unsafe_field(f.pos)
                            && danger(t, f.pos) == 0
                            && !t.intel.knowledge.avoid(u.pos, f.pos)
                    })
                    .min_by_key(|f| (u.pos.d(f.pos), f.pos))
                    .map(|f| f.pos)
                    .or_else(|| refuge(t, u.pos, gate, used));
                let Some(p) = field else {
                    return false;
                };
                out.push((196, Intent::Route(u, p, false)));
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Halt = Halt {
        loaded: true,
        parked: false,
        queued: true,
        waiting: true,
        still: PATIENCE,
    };
    const EMPTY: Halt = Halt {
        loaded: false,
        parked: true,
        ..FULL
    };

    #[test]
    fn a_blocked_pad_is_cleared_before_anyone_unloads() {
        assert_eq!(remedy(EMPTY, false, false), Some(Remedy::Leave));
        assert_eq!(remedy(FULL, true, true), Some(Remedy::BackOff));
        assert_eq!(remedy(FULL, false, false), Some(Remedy::Unload));
    }

    #[test]
    fn ordinary_queueing_and_unloading_are_left_alone() {
        let early = Halt {
            still: PATIENCE - 1,
            ..FULL
        };
        assert_eq!(remedy(early, true, true), None);
        // Another hauler is unloading right now.
        assert_eq!(remedy(FULL, false, true), None);
        let entering = Halt {
            waiting: false,
            ..FULL
        };
        assert_eq!(remedy(entering, false, false), None);
        let gathering = Halt {
            parked: false,
            ..EMPTY
        };
        assert_eq!(remedy(gathering, false, false), None);
        let unloading = Halt {
            waiting: false,
            ..EMPTY
        };
        assert_eq!(remedy(unloading, false, false), None);
    }

    #[test]
    fn a_loaded_hauler_elsewhere_does_not_retreat() {
        let far = Halt {
            queued: false,
            ..FULL
        };
        assert_eq!(remedy(far, true, true), None);
    }

    #[test]
    fn a_stale_entry_order_is_renewed() {
        let stale = Halt {
            waiting: false,
            still: STUBBORN,
            ..FULL
        };
        assert_eq!(remedy(stale, false, false), Some(Remedy::Unload));
    }
}
