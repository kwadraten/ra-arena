//! A field alert belongs to one observation. The scheduler and the escort
//! buyer see the same target and the same number of available drones.
use super::*;
use crate::{
    combat::{Activity, screening},
    knowledge,
    rules::Stats,
    strategic::Target,
};
use std::cmp::Reverse;

pub(super) struct Alert {
    pub(super) enabled: bool,
    /// Index into this turn's immutable target list, never an order handle.
    index: Option<usize>,
    pub(super) drones: usize,
}

impl Alert {
    fn read(t: &Turn, coverage: impl FnOnce(Target) -> usize) -> Self {
        let enabled = counter_enabled(t);
        let index = if enabled {
            t.intel
                .targets
                .iter()
                .enumerate()
                .filter(|&(_, &e)| screening::local_field(t, e))
                .max_by_key(|(_, e)| (e.priority(), Reverse(e.center())))
                .map(|(i, _)| i)
        } else {
            None
        };
        let drones = index.map_or(0, |i| coverage(t.intel.targets[i]));
        Self {
            enabled,
            index,
            drones,
        }
    }

    pub(super) fn target<'a>(&self, t: &Turn<'_, 'a>) -> Option<Target<'a>> {
        t.intel.targets.get(self.index?).copied()
    }
}

impl Assessment {
    pub(super) fn field(&self, t: &Turn) -> &Alert {
        // A caller without mission evidence cannot promise a committed unit.
        self.field.get_or_init(|| Alert::read(t, |_| 0))
    }
}

impl Activity {
    /// Ask the mission owner before pricing the queues. No lease is made,
    /// moved or released by this query.
    pub(crate) fn assess_drones(&self, t: &Turn, permitted: impl Fn(Object, Object) -> bool) {
        self.assessment.field.get_or_init(|| {
            Alert::read(t, |foe| {
                t.w.units
                    .iter()
                    .copied()
                    .filter(|&u| {
                        u.category == "vehicle"
                            && u.code == knowledge::DRONE_CODE
                            && responder(t, self, u, foe)
                                .is_some_and(|s| screening::intercepts(&s, &foe.stats))
                            && t.drone_reaches(u, foe.object)
                            && permitted(u, foe.object)
                    })
                    .count()
            })
        });
    }
}

/// Physical and current-task conditions shared by all response types.
pub(super) fn responder(t: &Turn, a: &Activity, u: Object, foe: Target) -> Option<Stats> {
    let reach = screening::reach(&foe, &t.policy.knobs)?;
    if u.hp.is_some_and(|h| h < 40)
        || u.raw["reloading"] == true
        || u.pos.d(foe.center()) > reach * reach
        || a.occupied.contains(&t.ids.id(u)) && !u.pursues(foe.object.id)
    {
        return None;
    }
    let s = t.book.profile(u);
    (!(s.ammo > 0 && u.raw["ammo"] == 0)).then_some(s)
}
