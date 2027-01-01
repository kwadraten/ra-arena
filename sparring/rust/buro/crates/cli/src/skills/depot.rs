//! A queue in front of the repair depot. A full repair costs a small share of
//! a new tank, so a casualty that made it home is worth the drive. An issued
//! order never proves a repair: only rising health keeps the place in line.
use super::*;

/// Healthy enough to keep fighting.
const HURT: i32 = 60;
/// Cash at which this queue can admit a new patient.
pub(crate) const INTAKE: i32 = 150;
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
    health: i32,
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
fn admits(hp: i32, near: bool, engaged: bool, infected: bool) -> bool {
    // A carrier may die before the usual health threshold
    // leaves enough time to reach a pad.
    let threshold = if infected { FIT } else { HURT };
    (1..threshold).contains(&hp) && near && !engaged
}

impl Job {
    // Retry only after both the last accepted entry and the last
    // observed gain have had time to take effect. The pad's overall
    // patience still depends solely on actual progress.
    fn admitted(&self, now: u32) -> bool {
        self.sent
            .is_some_and(|sent| now.saturating_sub(sent.max(self.gained)) < REPEAT)
    }

    /// Let an admitted car finish docking through a brief shortage.
    /// At the pad VERA reports Guard. Its observed building position is
    /// already the north-west cell, unlike a proposed placement target.
    fn docking(&self, t: &Turn, u: Object) -> bool {
        self.admitted(t.w.frame)
            && match text(u.raw, "mission") {
                "Enter" => true,
                "Guard" => {
                    u.raw["moving"] != true
                        && t.w.bases.iter().any(|&b| {
                            b.pos == self.pad
                                && crate::construction::covers(
                                    self.pad,
                                    t.book.profile(b).footprint,
                                    u.pos,
                                )
                        })
                }
                _ => false,
            }
    }
}

fn patient(t: &Turn, u: Object) -> Option<Stats> {
    if !vehicle(t.book, u) || !u.can("enter") || t.book.has_role(u.code, UnitRole::Miner) {
        return None;
    }
    let s = t.book.profile(u);
    (!s.air).then_some(s)
}

/// A single paid step can dislodge a parasite. Never move a distant
/// casualty on this budget, or infer treatment from an entry receipt.
fn one_visit(t: &Turn, u: Object, pad: Cell) -> bool {
    if u.pos.d(pad) > 6 * 6 || t.book.repair_step <= 0 {
        return false;
    }
    let s = t.book.profile(u);
    s.body_known
        && s.cost_known
        && s.full > 0
        && s.price > 0
        && i64::from(t.w.cash.unwrap_or(0)) >= t.book.repair_charge(s)
}

/// The longer-term building bid shares the queue's physical eligibility.
/// A current combat order can delay treatment, but cannot create demand
/// for a ground workshop from a fleet or miners that never use this queue.
pub(crate) fn casualty_loss(t: &Turn, u: Object) -> Option<i64> {
    let hp = u.hp.filter(|&hp| (1..HURT).contains(&hp))?;
    let s = patient(t, u)?;
    (!s.naval && s.primary.base > 0).then(|| i64::from(s.price.max(0)) * i64::from(100 - hp) / 100)
}

fn pads(t: &Turn) -> Vec<(Cell, bool)> {
    t.w.bases
        .iter()
        .filter_map(|&b| {
            let s = t.book.profile(b);
            (b.category == "building"
                && s.repair
                && b.raw["underConstruction"] != true
                && b.raw["online"] != false
                && b.hp.is_some_and(|hp| hp > 40)
                && (!s.powered || t.w.surplus.is_some_and(|v| v >= 0))
                && away_from_fire(t, b.pos))
            .then_some((b.pos, s.naval))
        })
        .collect()
}

impl Manager {
    pub(super) fn depot_submitted(&mut self, now: u32, sent: &Dispatch) {
        for (&id, job) in &mut self.bay {
            if sent.get(&id) == Some(&Issued::Enter(job.pad)) {
                job.sent = Some(now);
            }
        }
    }

    pub(super) fn depot<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let now = t.w.frame;
        let funded = t.w.cash.is_some_and(|cash| cash >= INTAKE);
        let rescue = !funded
            && t.w.cash.is_some_and(|cash| cash > 0)
            && self.risk.values().any(|r| matches!(r, Exposure::Reported));
        if !funded && !rescue && self.bay.is_empty() {
            return;
        }
        let pads = pads(t);
        let infected = |id: &Actor| matches!(self.risk.get(id), Some(Exposure::Reported));
        let cool = &mut self.cool;
        self.bay.retain(|&id, m| {
            let Some(u) = t.ids.get(id).filter(|_| t.ids.previous.contains_key(&id)) else {
                tasks.interrupted += 1;
                return false;
            };
            let hp = u.hp.unwrap_or(m.health);
            if hp > m.health {
                m.gained = now;
            }
            m.health = hp;
            if m.sent.is_none() && hp >= HURT && !infected(&id) {
                return false;
            }
            let capable = pads
                .iter()
                .any(|(p, naval)| *p == m.pad && *naval == t.book.profile(u).naval);
            match review(hp, now.saturating_sub(m.gained), capable) {
                Verdict::Keep => {
                    if !care::free(t, tasks, id) {
                        tasks.interrupted += 1;
                        return false;
                    }
                    if funded {
                        return true;
                    }
                    if m.docking(t, u)
                        || rescue && infected(&id) && m.admitted(now) && one_visit(t, u, m.pad)
                    {
                        tasks.occupied.insert(id);
                        true
                    } else {
                        // A budget gap releases the line. No failed pad
                        // cooldown should block a later funded return.
                        tasks.events.push("depot_deferred");
                        false
                    }
                }
                Verdict::Done => {
                    if m.sent.is_some() && !infected(&id) {
                        tasks.events.push("depot_done");
                        tasks.verified += 1;
                    }
                    false
                }
                Verdict::Failed => {
                    cool.insert(id, now + PAUSE);
                    tasks.events.push("depot_failed");
                    tasks.interrupted += 1;
                    false
                }
            }
        });
        if !funded && (!rescue || !self.bay.is_empty()) {
            return;
        }
        for &(pad, naval) in &pads {
            let line = self.bay.values().filter(|m| m.pad == pad).count();
            let mut queue = t
                .ids
                .units
                .iter()
                .filter(|(id, u)| {
                    (funded || infected(id) && one_visit(t, **u, pad))
                        && patient(t, **u).is_some_and(|s| s.naval == naval)
                        && care::free(t, tasks, **id)
                        && !self.cool.contains_key(id)
                        && !self.healing.contains_key(id)
                        && !self.bay.contains_key(id)
                        && u.hp.is_some_and(|hp| {
                            admits(
                                hp,
                                u.pos.d(pad) <= REACH * REACH,
                                !away_from_fire(t, u.pos),
                                infected(id),
                            )
                        })
                })
                .map(|(&id, &u)| (u.pos.d(pad), id, u))
                .collect::<Vec<_>>();
            queue.sort_by_key(|x| (!infected(&x.1), x.0, x.1));
            let slots = if funded { LINE + 1 } else { 1 };
            for (_, id, u) in queue.into_iter().take(slots.saturating_sub(line)) {
                self.bay.insert(
                    id,
                    Job {
                        pad,
                        since: now,
                        health: u.hp.unwrap_or(1),
                        gained: now,
                        sent: None,
                    },
                );
                tasks.opportunities += 1;
                tasks.events.push("depot_claim");
            }
            // Keep an issued admission. Prioritize carriers among those
            // still waiting, breaking ties by the oldest claim.
            let first = self
                .bay
                .iter()
                .filter(|(_, m)| m.pad == pad)
                .min_by_key(|(id, m)| (m.sent.is_none(), !infected(id), m.since, **id))
                .map(|(&id, _)| id);
            for (&id, m) in self.bay.iter_mut().filter(|(_, m)| m.pad == pad) {
                let Some(u) = t.ids.get(id) else { continue };
                tasks.occupied.insert(id);
                if Some(id) != first {
                    // Waiting in line is not a failure of the pad.
                    m.gained = now;
                    // Close enough to follow at once, far enough to let go.
                    if now % 64 < 16 && u.pos.d(pad) > 9 * 9 {
                        out.push((213, Intent::Route(u, pad, false)));
                    }
                    continue;
                }
                let Some(b) = t.w.bases.iter().find(|b| b.pos == pad) else {
                    continue;
                };
                if !m.admitted(now) {
                    out.push((239, Intent::Interact(u, "enter", *b)));
                }
            }
            // A low balance may fund only one admission across all pads.
            if !funded && !self.bay.is_empty() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_hurt_car_out_of_the_fight_is_admitted() {
        assert!(admits(20, true, false, false));
        assert!(!admits(60, true, false, false), "still fit enough");
        assert!(admits(85, true, false, true), "public parasite report");
        for infected in [false, true] {
            assert!(!admits(20, false, false, infected), "too far away");
            assert!(!admits(20, true, true, infected), "under fire");
            assert!(!admits(0, true, false, infected), "unknown health");
        }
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
