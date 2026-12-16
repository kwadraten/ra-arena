use super::*;
use crate::execute::{Dispatch, Issued, paths::Sent};

#[derive(Default)]
pub(super) struct Traffic(BTreeMap<Actor, Leg>);
struct Leg {
    goal: Cell,
    end: Cell,
    last: Cell,
    moved: u32,
    expiry: u32,
}
impl Leg {
    fn underway(&mut self, now: u32, at: Cell, goal: Cell) -> bool {
        if goal != self.goal || now >= self.expiry || (self.end != goal && at.d(self.end) <= 4) {
            return false;
        }
        if at != self.last {
            self.moved = now;
            self.last = at;
        }
        now.saturating_sub(self.moved) < 96
    }
}
impl Traffic {
    pub(super) fn drive<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        u: Object<'a>,
        goal: Cell,
        priority: u8,
        a: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let id = t.ids.id(u);
        if let Some(leg) = self.0.get_mut(&id)
            && !t.intel.knowledge.avoid(u.pos, leg.end)
            && leg.underway(t.w.frame, u.pos, goal)
        {
            return;
        }
        self.0.remove(&id);
        a.transit.insert(id, goal);
        out.push((priority, Intent::Route(u, goal, false)));
    }
}
impl Investment {
    pub fn traffic_receipts(&mut self, t: &Turn, a: &Activity, d: &Dispatch, paths: &Sent) {
        self.traffic.0.retain(|&id, leg| {
            t.ids.get(id).is_some() && !d.contains_key(&id) && t.w.frame < leg.expiry
        });
        for (&id, &goal) in &a.transit {
            if let Some(&Issued::March(first, false)) = d.get(&id)
                && let Some(u) = t.ids.get(id)
            {
                let end = paths
                    .get(&id)
                    .and_then(|p| p.last())
                    .copied()
                    .unwrap_or(first);
                let now = t.w.frame;
                self.traffic.0.insert(
                    id,
                    Leg {
                        goal,
                        end,
                        last: u.pos,
                        moved: now,
                        expiry: now + 2400,
                    },
                );
            }
        }
    }
}
#[test]
fn replan_only_on_stall_goal_change_or_end_of_partial_queue() {
    let dest = Cell(90, 40);
    let mut leg = Leg {
        goal: dest,
        end: Cell(50, 40),
        last: Cell(10, 40),
        moved: 16,
        expiry: 2400,
    };
    for x in 11..48 {
        assert!(leg.underway(x as u32 * 16, Cell(x, 40), dest));
    }
    assert!(!leg.underway(768, Cell(48, 40), dest));
    assert!(!leg.underway(768, Cell(47, 40), Cell(45, 42)));
    assert!(!leg.underway(864, Cell(47, 40), dest));
}
