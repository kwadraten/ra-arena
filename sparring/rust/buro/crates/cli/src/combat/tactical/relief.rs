//! Finish an already submitted exchange of positions before allowing the
//! wounded unit to chase the same opponent. No alias or order crosses a tick.
use super::*;
#[derive(Clone, Copy)]
struct Cover {
    helper: Actor,
    start: Cell,
    frame: u32,
}
#[derive(Default)]
pub(in crate::combat) struct Relief(BTreeMap<Actor, Cover>);

impl Relief {
    pub(in crate::combat) fn register(&mut self, t: &Turn, r: &Trace, orders: &[String]) {
        for pair in &r.pairs {
            let [(lead, _), (helper, _)] = pair;
            let Some(u) = t.ids.get(*lead) else { continue };
            if r.active(pair, orders) {
                self.0.remove(helper);
                self.0.entry(*lead).or_insert(Cover {
                    helper: *helper,
                    start: u.pos,
                    frame: t.w.frame,
                });
            }
        }
    }
    pub(in crate::combat) fn continue_motion<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let now = t.w.frame;
        self.0.retain(|&id, c| {
            let Some(age) = now.checked_sub(c.frame) else {
                return false;
            };
            if !(1..=48).contains(&age)
                || tasks.occupied.contains(&id)
                || t.ids.elapsed != 16
                || !t.ids.previous.contains_key(&id)
                || !t.ids.previous.contains_key(&c.helper)
                || tasks
                    .assignments
                    .get(&id)
                    .is_some_and(|o| o.role == crate::fronts::Role::Withdraw)
            {
                return false;
            }
            let (Some(u), Some(peer)) = (t.ids.get(id), t.ids.get(c.helper)) else {
                return false;
            };
            if !t.ids.previous.contains_key(&id)
                || !t.ids.previous.contains_key(&c.helper)
                || u.pos.d(peer.pos) > 49
                || u.hp.unwrap_or(100) > 60
                || peer.hp.unwrap_or(0) <= u.hp.unwrap_or(100)
            {
                return false;
            }
            let s = t.book.profile(u);
            let Some((e, hit)) = t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && !e.stats.air && e.center().d(u.pos) < 169)
                .filter_map(|e| {
                    let hit = e.stats.hit(&s);
                    (hit.damage > 0
                        && point(e.center()).distance(point(u.pos)) <= hit.range + 2 * SCALE)
                        .then_some((e, hit))
                })
                .min_by_key(|(e, _)| e.center().d(u.pos))
            else {
                return false;
            };
            let aim = e.center();
            let ours = s.hit(&e.stats);
            let gap = point(u.pos).distance(point(aim));
            let safe = gap > hit.range + SCALE && peer.pos.d(aim) < u.pos.d(aim);
            let finish =
                ours.damage >= e.stats.hp(e.object) && (ours.min..=ours.range).contains(&gap);
            if finish || c.start.d(u.pos) > 16 {
                return false;
            }
            if safe {
                // Do not reverse the withdrawal into an out-of-range pursuit
                // in the first two frames of the handoff. The previous
                // short movement order already remains in effect.
                if age <= 32 && gap > ours.range {
                    tasks.occupied.insert(id);
                    tasks.events.push("rotation_hold");
                    return true;
                }
                return false;
            }
            let mut choices = Vec::new();
            for a in t.w.actions(u).filter(|o| o["kind"] == "move").take(32) {
                if let Some(p) = Cell::at(a) {
                    choices.push((p, Intent::Offered(a)));
                }
            }
            if u.can("march") && t.w.view["exploredTerrain"].is_array() {
                let dx = (u.pos.0 - aim.0).signum();
                let dy = (u.pos.1 - aim.1).signum();
                for step in [2, 3] {
                    for (x, y) in [(dx, dy), (dx, 0), (0, dy)] {
                        let p = Cell(u.pos.0 + x * step, u.pos.1 + y * step);
                        choices.push((p, Intent::Route(u, p, false)));
                    }
                }
            }
            let next = choices
                .into_iter()
                .filter(|(p, _)| {
                    p.d(c.start) <= 16
                        && p.d(aim) > u.pos.d(aim)
                        && !t.intel.knowledge.avoid(u.pos, *p)
                        && steps::clear(t, u.pos, *p)
                        && !tasks.paths.iter().any(|m| m.threatens(*p))
                })
                .min_by_key(|(p, _)| {
                    let d = point(*p).distance(point(aim));
                    (
                        (hit.range + SCALE - d).max(0),
                        p.d(u.pos),
                        p.d(t.w.home),
                        *p,
                    )
                });
            if let Some((_, intent)) = next {
                tasks.occupied.insert(id);
                tasks.events.push("rotation_fall_back");
                out.push((175, intent));
                true
            } else {
                false
            }
        });
    }
}
