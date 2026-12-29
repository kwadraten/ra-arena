//! A queue in front of the repair depot. A full repair costs a small share of
//! a new tank, so a casualty that made it home is worth the drive. An issued
//! order never proves a repair: only rising health keeps the place in line.
use super::*;

/// Healthy enough to keep fighting.
const HURT: i32 = 60;
/// Leaving earlier brings the same casualty back at once.
const FIT: i32 = 95;
/// A pad heals one step in about fifteen frames. This long without any means
/// that the way is blocked or the pad is dead.
const PATIENCE: u32 = 640;
/// Until a car that could not be helped may ask again.
const PAUSE: u32 = 1_200;
/// The same order may restart a dock procedure, so it is not repeated early.
const REPEAT: u32 = 192;
/// Cars that wait beside each pad. The others stay with their group.
const LINE: usize = 2;
/// Longest drive in cells.
const REACH: i32 = 48;

pub(super) struct Job {
    pad: Cell,
    since: u32,
    best: i32,
    gained: u32,
    sent: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Keep,
    Done,
    Failed,
}

fn review(hp: i32, idle: u32, pad: bool) -> Verdict {
    if hp >= FIT {
        Verdict::Done
    } else if !pad || idle > PATIENCE {
        Verdict::Failed
    } else {
        Verdict::Keep
    }
}

/// Whether a casualty may leave its post: hurt, and not in the middle of a
/// fight where turning around only exposes the back.
fn admits(hp: i32, near: bool, engaged: bool) -> bool {
    (1..HURT).contains(&hp) && near && !engaged
}

fn pads(t: &Turn) -> Vec<Cell> {
    if t.w.cash.unwrap_or(0) < 150 {
        return Vec::new();
    }
    t.w.bases
        .iter()
        .filter(|b| {
            let s = t.book.profile(**b);
            b.category == "building"
                && s.repair
                && b.hp.is_some_and(|hp| hp > 40)
                && (!s.powered || t.w.surplus.is_some_and(|v| v >= 0))
                && away_from_fire(t, b.pos)
        })
        .map(|b| b.pos)
        .collect()
}

impl Manager {
    pub(super) fn depot<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let now = t.w.frame;
        let pads = pads(t);
        let cool = &mut self.cool;
        self.bay.retain(|&id, m| {
            let Some(u) = t.ids.get(id) else {
                tasks.interrupted += 1;
                return false;
            };
            let hp = u.hp.unwrap_or(m.best);
            if hp > m.best {
                m.best = hp;
                m.gained = now;
            }
            // Waiting in line is not a failure of the pad.
            if m.sent.is_none() {
                m.gained = now;
            }
            match review(hp, now.saturating_sub(m.gained), pads.contains(&m.pad)) {
                Verdict::Keep if !tasks.occupied.contains(&id) => true,
                Verdict::Done => {
                    tasks.events.push("depot_done");
                    tasks.verified += 1;
                    false
                }
                _ => {
                    cool.insert(id, now + PAUSE);
                    tasks.events.push("depot_failed");
                    tasks.interrupted += 1;
                    false
                }
            }
        });
        for &pad in &pads {
            let line = self.bay.values().filter(|m| m.pad == pad).count();
            let mut queue = t
                .ids
                .units
                .iter()
                .filter(|(id, u)| {
                    vehicle(t.book, **u)
                        && u.can("enter")
                        && !t.book.has_role(u.code, UnitRole::Miner)
                        && !tasks.occupied.contains(id)
                        && !self.cool.contains_key(id)
                        && !self.healing.contains_key(id)
                        && !self.bay.contains_key(id)
                        && u.hp.is_some_and(|hp| {
                            admits(hp, u.pos.d(pad) <= REACH * REACH, !away_from_fire(t, u.pos))
                        })
                })
                .map(|(&id, &u)| (u.pos.d(pad), id, u))
                .collect::<Vec<_>>();
            queue.sort_by_key(|x| (x.0, x.1));
            for (_, id, u) in queue.into_iter().take((LINE + 1).saturating_sub(line)) {
                self.bay.insert(
                    id,
                    Job {
                        pad,
                        since: now,
                        best: u.hp.unwrap_or(1),
                        gained: now,
                        sent: None,
                    },
                );
                tasks.opportunities += 1;
                tasks.events.push("depot_claim");
            }
            // Whoever has the pad keeps it. Then the oldest claim goes first.
            let first = self
                .bay
                .iter()
                .filter(|(_, m)| m.pad == pad)
                .min_by_key(|(id, m)| (m.sent.is_none(), m.since, **id))
                .map(|(&id, _)| id);
            for (&id, m) in self.bay.iter_mut().filter(|(_, m)| m.pad == pad) {
                let Some(u) = t.ids.get(id) else { continue };
                tasks.occupied.insert(id);
                if Some(id) != first {
                    // Close enough to follow at once, far enough to let go.
                    if now % 64 < 16 && u.pos.d(pad) > 9 * 9 {
                        out.push((213, Intent::Route(u, pad, false)));
                    }
                    continue;
                }
                let Some(b) = t.w.bases.iter().find(|b| b.pos == pad) else {
                    continue;
                };
                let stalled = now.saturating_sub(m.gained) >= REPEAT;
                if m.sent
                    .is_none_or(|f| stalled && now.saturating_sub(f) >= REPEAT)
                {
                    m.sent = Some(now);
                    out.push((239, Intent::Interact(u, "enter", *b)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_hurt_car_out_of_the_fight_is_admitted() {
        assert!(admits(20, true, false));
        assert!(!admits(60, true, false), "still fit enough");
        assert!(!admits(20, false, false), "too far away");
        assert!(!admits(20, true, true), "under fire");
        assert!(!admits(0, true, false), "unknown health");
    }

    #[test]
    fn a_job_ends_with_health_with_the_pad_or_without_progress() {
        assert_eq!(review(94, 0, true), Verdict::Keep);
        assert_eq!(review(95, 0, true), Verdict::Done);
        assert_eq!(review(100, 9_999, false), Verdict::Done);
        assert_eq!(review(50, 0, false), Verdict::Failed);
        assert_eq!(review(50, PATIENCE, true), Verdict::Keep);
        assert_eq!(review(50, PATIENCE + 1, true), Verdict::Failed);
    }
}
