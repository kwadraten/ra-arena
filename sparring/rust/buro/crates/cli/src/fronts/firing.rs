//! Keeps riflemen shooting. Infantry cannot fire on the move, and every new
//! route restarts the walk, so a soldier with an enemy in range either keeps
//! the target it has or gets one, and the march leaves it alone. Shots are
//! spread by expected damage: finish wounded enemies first, without wasting a
//! volley on a dead one.
use super::*;

/// Between opportunistic shots and a retreat ordered by the local search.
const PRIORITY: u8 = 172;

pub(super) fn volley(s: Stats, target: &Stats) -> i32 {
    let h = s.hit(target);
    h.damage.max(0) * i32::from(h.burst.max(1))
}

struct Mark<'a> {
    id: &'a str,
    at: Cell,
    hp: i32,
    stats: Stats,
    due: i32,
}

/// The enemy that is closest to falling and still needs the shot.
pub(super) fn choose(options: &[(usize, i32, i32, i32)]) -> Option<usize> {
    // (index, remaining health, health after the shots under way, distance)
    options
        .iter()
        .min_by_key(|(i, hp, left, d)| (*left <= 0, if *left <= 0 { -left } else { *hp }, *d, *i))
        .map(|x| x.0)
}

impl Commander {
    pub fn firing<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        self.shooting.clear();
        if !t.policy.knobs.on("firing-line") {
            return;
        }
        let mut marks = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && e.danger > 0 && !e.stats.air && !e.stats.naval)
            .take(128)
            .map(|e| Mark {
                id: e.object.id,
                at: e.center(),
                hp: e.stats.full.max(1) * e.object.hp.unwrap_or(100).clamp(1, 100) / 100,
                stats: e.stats,
                due: 0,
            })
            .collect::<Vec<_>>();
        if marks.is_empty() {
            return;
        }
        if !self.leash.is_empty() {
            let bound = |alias: &str| {
                a.assignments.iter().any(|(&id, o)| {
                    o.role == Role::Intercept
                        && o.station.is_some()
                        && t.ids
                            .get(id)
                            .is_some_and(|u| u.id == alias && u.category == "infantry")
                })
            };
            out.retain(|(_, i)| {
                let Intent::Offered(x) = i else { return true };
                x["kind"] != "attack"
                    || !self.leash.iter().any(|e| e == text(x, "target"))
                    || !bound(text(x, "unit"))
            });
        }
        let mut idle = Vec::new();
        for (&id, o) in &a.assignments {
            if a.occupied.contains(&id)
                || !matches!(o.role, Role::Intercept | Role::Advance | Role::Blockade)
            {
                continue;
            }
            let Some(u) = t.ids.get(id) else { continue };
            let s = t.book.profile(u);
            if u.category != "infantry"
                || s.primary.base <= 0
                || s.primary.suicide
                || s.detector
                || s.primary.range < 2 * SCALE
            {
                continue;
            }
            let reach = s.primary.range / SCALE;
            let held = text(u.raw, "target");
            if let Some(m) = marks
                .iter_mut()
                .find(|m| m.id == held && m.at.d(u.pos) <= reach * reach)
            {
                m.due += volley(s, &m.stats);
                self.shooting.insert(id);
            } else {
                idle.push((id, u, s, reach));
            }
        }
        let mut sent = 0;
        for (id, u, s, reach) in idle {
            let options = marks
                .iter()
                .enumerate()
                .filter(|(_, m)| m.at.d(u.pos) <= reach * reach)
                .filter(|(_, m)| volley(s, &m.stats) > 0)
                .map(|(i, m)| (i, m.hp, m.hp - m.due, m.at.d(u.pos)))
                .collect::<Vec<_>>();
            let Some(i) = choose(&options) else { continue };
            let offer =
                t.w.actions(u)
                    .find(|x| x["kind"] == "attack" && text(x, "target") == marks[i].id);
            let Some(offer) = offer else { continue };
            marks[i].due += volley(s, &marks[i].stats);
            self.shooting.insert(id);
            out.push((PRIORITY, Intent::Offered(offer)));
            sent += 1;
        }
        if sent > 0 {
            a.events.push("firing_line");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weakest_enemy_that_still_stands_is_finished_first() {
        assert_eq!(choose(&[]), None);
        assert_eq!(choose(&[(0, 125, 125, 4), (1, 30, 30, 9)]), Some(1));
        // The wounded one falls to shots that are already on their way.
        assert_eq!(choose(&[(0, 125, 125, 4), (1, 30, -6, 9)]), Some(0));
        // Nobody idles because everybody in range is covered.
        assert_eq!(choose(&[(0, 60, -40, 4), (1, 30, -6, 9)]), Some(1));
        // Equal enemies are taken by distance.
        assert_eq!(choose(&[(0, 125, 125, 9), (1, 125, 125, 4)]), Some(1));
    }
}
