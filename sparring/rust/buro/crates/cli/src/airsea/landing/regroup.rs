//! An approach that was empty during scouting can fill up during transit.
//! Recheck the troops that can fight here, without adding the home reserve.
use super::*;

#[derive(Default)]
pub(super) struct Regroup {
    start: Option<u32>,
    tested: Option<u32>,
}

impl Regroup {
    pub(super) fn active(&self) -> bool {
        self.start.is_some()
    }

    pub(super) fn update(
        &mut self,
        t: &Turn,
        group: &[(Actor, Object, Stats)],
        sailing: bool,
        last: bool,
        chase: bool,
    ) -> bool {
        let now = t.w.frame;
        if last || chase || t.w.bases.is_empty() || !t.policy.knobs.on("landing-memory") {
            *self = Self::default();
            return false;
        }
        if let Some(since) = self.start {
            if now >= since && now - since < PATIENCE {
                return true;
            }
            self.start = None;
        }
        if !sailing
            || t.intel.targets.len() < CROWD
            || self.tested.is_some_and(|at| now >= at && now - at < 96)
        {
            return false;
        }
        let offshore = group
            .iter()
            .filter(|(_, u, _)| u.code == ROBOT && afar(u.pos, t.w.home, HOME) && u.hp != Some(0));
        let (x, y, n) = offshore.clone().fold((0, 0, 0), |(x, y, n), (_, u, _)| {
            (x + u.pos.0, y + u.pos.1, n + 1)
        });
        // A single lost scout or a cleanup force must not recall the fleet.
        if n < 3 || n > CREW as i32 {
            return false;
        }
        let center = Cell(x / n, y / n);
        let mut party = offshore
            .filter(|(_, u, _)| !afar(u.pos, center, SIGHT))
            .map(|(_, u, s)| (*s, u.hp.unwrap_or(100)))
            .collect::<Vec<_>>();
        if party.len() < 3 || party.len() * 2 < n as usize {
            return false;
        }
        let hull = &party[0].0;
        let guards = t
            .intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy
                    && e.object.hp != Some(0)
                    && e.stats.body_known
                    && super::super::swimmers::soldier(e)
                    && !afar(center, e.center(), SIGHT)
                    && e.stats.hit(hull).damage > 0
            })
            .take(CREW * 2)
            .map(|e| (e.stats, e.object.hp.unwrap_or(100)))
            .collect::<Vec<_>>();
        if guards.len() < CROWD {
            return false;
        }
        // Do not turn away from a winning fight just because a crowd was
        // spotted. Give adjacent fire support full credit in the same model.
        party.extend(
            t.w.units
                .iter()
                .copied()
                .filter(|u| {
                    (u.code == JET || crate::knowledge::MARKSMAN_CODES.contains(&u.code))
                        && u.hp != Some(0)
                        && !t.w.loaded(*u)
                        && !afar(u.pos, center, SIGHT)
                })
                .take(ESCORT)
                .map(|u| (t.book.profile(u), u.hp.unwrap_or(100))),
        );
        self.tested = Some(now);
        if storms(&party, &guards) {
            return false;
        }
        self.start = Some(now);
        true
    }
}
