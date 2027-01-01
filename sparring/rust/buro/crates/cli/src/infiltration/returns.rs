//! A command buys an observation window, never a permanent benefit.
//! Production owns the match between an accepted queue and a fresh actor.
use super::*;

const WATCH: u32 = 2400;
const GRACE: u32 = 480;

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Gains {
    ranked: [bool; 2],
    labs: u64,
    pub(crate) committed: Option<Actor>,
}
#[derive(Default)]
pub(super) struct Evidence {
    ranks: [Option<u32>; 2],
    lab: Option<(u32, u64)>,
    gains: Gains,
    unlocked: u64,
}
fn lab_bit(t: &Turn, code: &str) -> u64 {
    t.book
        .codes_of_kind(Kind::Lab)
        .iter()
        .take(64)
        .position(|s| s == code)
        .map_or(0, |i| 1 << i)
}
fn unlocks(t: &Turn) -> u64 {
    let mut mask = 0;
    for a in &t.w.offers {
        if a["kind"] != "produce" {
            continue;
        }
        if let Some(i) = crate::knowledge::LEDGER_UNLOCK_CODES
            .iter()
            .take(64)
            .position(|&c| c == text(a, "type"))
        {
            mask |= 1 << i;
        }
    }
    mask
}
impl Gains {
    pub(super) fn redundant(self, t: &Turn, b: Benefit, code: &str) -> bool {
        match b {
            Benefit::Infantry => self.ranked[0],
            Benefit::Vehicles => self.ranked[1],
            Benefit::Tech => self.labs & lab_bit(t, code) != 0,
            _ => false,
        }
    }
}
impl Evidence {
    // Also observe an admitted fallback order. A lost arbitration, a
    // disguise or a proposed order must never create a watch.
    pub(super) fn sent(&mut self, t: &Turn, orders: &[String]) {
        for &u in &t.w.units {
            if !t.book.has_role(u.code, UnitRole::Spy) {
                continue;
            }
            let Some(target) =
                t.w.actions(u)
                    .find(|o| o["kind"] == "infiltrate" && orders.iter().any(|key| o["id"] == *key))
                    .and_then(|o| t.intel.by_id(text(o, "target")))
            else {
                continue;
            };
            let now = t.w.frame;
            match benefit(t, target) {
                Some(Benefit::Infantry) => self.ranks[0] = Some(now),
                Some(Benefit::Vehicles) => self.ranks[1] = Some(now),
                Some(Benefit::Tech) => {
                    self.unlocked |= unlocks(t);
                    self.lab = Some((now, lab_bit(t, target.object.code)));
                }
                _ => {}
            }
        }
    }
    pub(super) fn observe(&mut self, t: &Turn, delivered: &[Actor], a: &mut Activity) -> Gains {
        let now = t.w.frame;
        let mut snapshot = self.gains;
        for (i, category) in ["infantry", "vehicle"].into_iter().enumerate() {
            let Some(at) = self.ranks[i] else { continue };
            if now < at || now - at > WATCH {
                self.ranks[i] = None;
                continue;
            }
            if now > at
                && delivered.iter().any(|&id| {
                    t.ids.get(id).is_some_and(|u| {
                        let s = t.book.profile(u);
                        u.category == category && u.hp != Some(0) && s.trainable && s.veteran > 0
                    })
                })
            {
                self.gains.ranked[i] = true;
                self.ranks[i] = None;
                a.events.push("ranked_arrival_after_spy");
            }
            // Skip an immediate second purchase while waiting for evidence.
            snapshot.ranked[i] = self.gains.ranked[i] || now - at <= GRACE;
        }
        if let Some((at, bit)) = self.lab {
            if now < at || now - at > WATCH {
                self.lab = None
            } else if now > at {
                let offers = unlocks(t);
                if offers & !self.unlocked != 0 {
                    self.gains.labs |= bit;
                    self.unlocked |= offers;
                    self.lab = None;
                    a.events.push("tech_offer_after_spy");
                }
                snapshot.labs = self.gains.labs | if now - at <= GRACE { bit } else { 0 };
            }
        }
        snapshot
    }
}

impl CellTeam {
    pub(crate) fn assess(&mut self, t: &Turn, delivered: &[Actor], a: &mut Activity) -> Gains {
        self.sync(t.w.frame);
        let mut gains = self.evidence.observe(t, delivered, a);
        gains.committed = self
            .run
            .as_ref()
            .map(|r| r.id)
            .or(self.landing.map(|x| x.0));
        gains
    }
}
