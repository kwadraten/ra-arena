//! Continue a previously submitted route only while a live track, a
//! compatible assignment and observed progress still support it.
use super::*;
use crate::{
    execute::{Dispatch, Issued, ledger::Verdict, paths::Sent},
    navigation::{Navigation, RouteKind, RouteStatus},
};
use std::collections::BTreeSet;

impl Route {
    /// Retry only an accepted, unchanged order. A delivered first bend
    /// takes the normal actor channel and cannot change the assignment.
    pub(super) fn resume(
        &self,
        t: &Turn,
        a: &Activity,
        nav: &mut Navigation,
        u: Object,
        job: Assignment,
        at: Cell,
    ) -> Option<Cell> {
        if !t.policy.knobs.on("maintain-move")
            || self.next != Some(at)
            || self.mission.role != job.role
            || self.mission.group != job.group
            || self.mission.lane != job.lane
            || self.mission.goal != job.goal
            || self.mission.station != job.station
            || !matches!(
                job.role,
                Role::Rally | Role::Cover | Role::Patrol | Role::Blockade | Role::Advance
            )
            || job.escort()
            || job.hard_trade
            || job.bypass
            || u.category != "vehicle"
            || !text(u.raw, "target").is_empty()
            || t.ids.elapsed != 16
        {
            return Some(at);
        }
        let id = t.ids.id(u);
        let Some(&(from, _, _)) = t.ids.previous.get(&id) else {
            return Some(at);
        };
        let since = t.w.frame.saturating_sub(self.sent.max(self.progress));
        // The engine can be taking a valid detour off our straight line.
        // The public destination alone does not prove motion.
        if job.role != Role::Advance && u.moving_to(at) && from != u.pos {
            return None;
        }
        if since < 96 || from != u.pos {
            return Some(at);
        }
        // Retry once more after three decisions if a narrow crossing
        // clears. The normal 192-frame deadline still releases the route.
        if since % 48 >= 16 {
            return None;
        }
        let next = nav.route(t, u, at, RouteKind::Recovery);
        match (next, nav.last) {
            (None, RouteStatus::Blocked | RouteStatus::Arrived) => None,
            (Some(p), _) if p != at => (t.map.in_playfield(p)
                && !t.map.wall(p)
                && !t.map.obstruction(p)
                && !t.w.units.iter().any(|v| v.pos == p)
                && nav.clear_leg(t, u, u.pos, p)
                && !a.paths.iter().any(|v| v.crossing(u.pos, p).is_some()))
            .then_some(p),
            // Unknown ground or a spent budget cannot prove a blockage.
            _ => Some(at),
        }
    }
}

struct Journey {
    mission: Assignment,
    assigned: Cell,
    points: Vec<Cell>,
    cursor: usize,
    attack: bool,
    sent: u32,
    progress: u32,
    closest: i32,
}
impl Journey {
    fn native(&self) -> bool {
        self.points.len() > 1
    }

    fn update(&mut self, pos: Cell, was: Cell, now: u32) -> Option<&'static str> {
        while self.cursor + 1 < self.points.len() {
            let p = self.points[self.cursor];
            let next = self.points[self.cursor + 1];
            // A fast actor can round a turn between two observations.
            let v = (next.0 - p.0, next.1 - p.1);
            let offset = (pos.0 - p.0, pos.1 - p.1);
            let passed = was.d(p) <= 9
                && pos.d(p) <= 9
                && pos.d(next) < was.d(next)
                && v.0 * offset.0 + v.1 * offset.1 > 0
                && (v.0 * offset.1 - v.1 * offset.0).pow(2) <= next.d(p);
            if p != pos && !passed {
                break;
            }
            self.cursor += 1;
            self.closest = next.d(pos);
            self.progress = now;
        }
        let d = self.points[self.cursor].d(pos);
        if self.cursor + 1 == self.points.len() && (d == 0 || !self.native() && d <= 1) {
            return Some("reached");
        }
        if d < self.closest {
            self.progress = now;
            self.closest = d;
        }
        if now.saturating_sub(self.progress) >= 80 {
            return Some("stalled");
        }
        if now.saturating_sub(self.sent) >= if self.native() { 512 } else { 240 } {
            return Some("expired");
        }
        if d > self.closest && (d.isqrt() - self.closest.isqrt()) >= 3 {
            return Some("diverged");
        }
        None
    }
    fn check(
        &mut self,
        t: &Turn,
        id: Actor,
        a: &Activity,
        nav: &Navigation,
    ) -> Option<&'static str> {
        let (Some(u), Some(&(prior, hp, _))) = (t.ids.get(id), t.ids.previous.get(&id)) else {
            return Some("track");
        };
        if t.ids.elapsed != 16 {
            return Some("interval");
        }
        if a.occupied.contains(&id)
            || a.site_defense.contains_key(&id)
            || a.breaking.contains(&id)
            || a.riders.contains_key(&id)
            || a.psychic.contains_key(&id)
        {
            return Some("preempted");
        }
        let Some(&job) = a.assignments.get(&id) else {
            return Some("released");
        };
        if !self.mission_matches(t, job) {
            return Some("changed");
        }
        if !u.can(if self.attack { "attack_march" } else { "march" }) {
            return Some("capability");
        }
        if hp.zip(u.hp).is_some_and(|(old, new)| new < old) || u.hp.is_some_and(|p| p <= 35) {
            return Some("hurt");
        }
        if let Some(reason) = self.update(u.pos, prior, t.w.frame) {
            return Some(reason);
        }
        let mut from = u.pos;
        for &p in &self.points[self.cursor..] {
            if !nav.clear_leg(t, u, from, p)
                || a.paths.iter().any(|v| v.crossing(from, p).is_some())
            {
                return Some("hazard");
            }
            from = p;
        }
        None
    }
    fn mission_matches(&self, t: &Turn, job: Assignment) -> bool {
        self.mission.role == job.role
            && self.mission.lane == job.lane
            && self.mission.group == job.group
            && self.mission.gather == job.gather
            && self.mission.focus == job.focus
            && self.mission.hard_trade == job.hard_trade
            && self.mission.bypass == job.bypass
            && self.mission.goal.d(job.goal) <= 9
            && self.assigned.d(slot(t, job)) <= 4
    }
}

#[derive(Default)]
pub(super) struct Continuity {
    journeys: BTreeMap<Actor, Journey>,
    held: BTreeSet<Actor>,
    ended: Vec<(u64, &'static str)>,
}

impl Continuity {
    pub(super) fn continues(&mut self, id: Actor) -> bool {
        if !self.journeys.contains_key(&id) {
            return false;
        }
        self.held.insert(id);
        true
    }
}

impl Commander {
    pub(crate) fn path_candidate(&self, a: &Activity, id: Actor, priority: u8) -> bool {
        !a.occupied.contains(&id)
            && !a.breaking.contains(&id)
            && !a.riders.contains_key(&id)
            && !a.psychic.contains_key(&id)
            && !a.site_defense.contains_key(&id)
            && self.next.get(&id).is_some_and(|(job, _)| {
                priority_of_role(job.role) == priority
                    && !matches!(job.role, Role::Withdraw | Role::Intercept)
                    && !job.escort()
            })
    }

    pub(crate) fn follow<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &Activity,
        nav: &Navigation,
        plan: &mut Plan<'a>,
    ) {
        let state = &mut self.continuity;
        state.held.clear();
        state.ended.clear();
        state.journeys.retain(|&id, trip| {
            if let Some(reason) = trip.check(t, id, a, nav) {
                if t.policy.record_economy {
                    state.ended.push((id.0, reason));
                }
                if trip.native() && !matches!(reason, "preempted" | "track" | "interval") {
                    self.routes.remove(&id);
                }
                // Never let an unsafe native tail continue solely because
                // rerouting found no legal alternative. Real orders win.
                if trip.native()
                    && matches!(reason, "hazard" | "hurt" | "released" | "changed")
                    && let Some(u) = t.ids.get(id)
                    && u.can("stop")
                {
                    plan.push((1, Intent::Stance(u, "stop")));
                }
                return false;
            }
            if let Some(r) = self.routes.get_mut(&id) {
                r.next = Some(trip.points[trip.cursor]);
                r.progress = r.progress.max(trip.progress);
            }
            true
        });
    }

    pub(crate) fn remember(
        &mut self,
        t: &Turn,
        a: &Activity,
        issued: &Dispatch,
        paths: &Sent,
        nav: &Navigation,
    ) {
        let retain = t.policy.knobs.on("maintain-move");
        for (&id, &command) in issued {
            self.continuity.journeys.remove(&id);
            self.continuity.held.remove(&id);
            let Issued::March(first, attack) = command else {
                continue;
            };
            let (Some(&(job, expected)), Some(u)) = (self.next.get(&id), t.ids.get(id)) else {
                continue;
            };
            if command != expected
                || !self.path_candidate(a, id, priority_of_role(job.role))
                || !paths.contains_key(&id)
                    && (!retain
                        || first.d(u.pos) <= 1
                        || first.d(u.pos) > 24 * 24
                        || !nav.clear_leg(t, u, u.pos, first))
                || u.hp.is_some_and(|p| p <= 35)
            {
                continue;
            }
            let points = paths.get(&id).cloned().unwrap_or_else(|| vec![first]);
            self.continuity.journeys.insert(
                id,
                Journey {
                    mission: job,
                    assigned: slot(t, job),
                    points,
                    cursor: 0,
                    attack,
                    sent: t.w.frame,
                    progress: t.w.frame,
                    closest: first.d(u.pos),
                },
            );
        }
    }

    /// This is a same-observation census. A move may be preempted or
    /// continue an older route. Neither case is credited as an arrival.
    pub(crate) fn deployment(
        t: &Turn,
        a: &Activity,
        issued: &Dispatch,
        verdict: &Verdict,
    ) -> Value {
        let op = &t.intel.directive.operation;
        let goal = a.wave_goal(t);
        let mut groups = BTreeMap::<_, [usize; 8]>::new();
        let mut infantry = [0usize; 3];
        for (&id, u) in &t.ids.units {
            if knowledge::BASIC_INFANTRY_CODES.contains(&u.code) {
                infantry[0] += 1;
                infantry[1] += usize::from(t.ids.retained(id));
                infantry[2] += usize::from(t.ids.previous.contains_key(&id));
            }
            let Some(o) = a.assignments.get(&id) else {
                continue;
            };
            let key = match o.detachment {
                Some(Detachment::Wave) => "wave",
                Some(Detachment::Flank) => "flank",
                None if o.escort() => "escort",
                None if o.main_advance() => "advance",
                None if o.awaiting_main() => "muster",
                None => "other",
            };
            let row = groups.entry(key).or_default();
            row[0] += 1;
            match issued.get(&id) {
                Some(Issued::Move(_) | Issued::March(..)) => row[1] += 1,
                Some(_) => row[2] += 1,
                None => {}
            }
            if u.pos.d(o.goal) <= crate::operations::ESCORT_RADIUS2 {
                row[3] += 1;
            }
            if let Some(silence) = verdict.silence(*u, o.goal) {
                row[4 + silence as usize] += 1;
            }
        }
        let by_task = groups.into_iter().map(|(name,[assigned,moves,other,near,going,posted,idle,refused])|
            (name,json!({"assigned":assigned,"moveOrders":moves,"otherOrders":other,"within10":near,
                "continuing":going,"posted":posted,"noAction":idle,"rejected":refused})))
            .collect::<BTreeMap<_,_>>();
        json!({
            "infantry":{"seen":infantry[0],"retained":infantry[1],"individual":infantry[2]},
            "plan":{"train":goal.map(|g|g.train),"launch":goal.map(|g|g.launch),
                "escortNeed":op.escort_count,"escortBudget":op.allocation.now.escort,"mainBudget":op.allocation.now.primary},
            "tasks":by_task
        })
    }

    pub(crate) fn journey_report(
        &self,
        t: &Turn,
        orders: usize,
        issued: &Dispatch,
        paths: &Sent,
    ) -> Value {
        let kept = self
            .continuity
            .held
            .iter()
            .filter_map(|id| {
                let j = self.continuity.journeys.get(id)?;
                let u = t.ids.get(*id)?;
                let step = j.points[j.cursor];
                Some(
                    json!({"actor":id.0,"at":[u.pos.0,u.pos.1],"next":[step.0,step.1],
                "sent":j.sent,"age":t.w.frame-j.sent,"leg":j.cursor,"legs":j.points.len(),
                "idle":t.w.frame.saturating_sub(j.progress)}),
                )
            })
            .collect::<Vec<_>>();
        let routes = paths
            .iter()
            .map(|(id, points)| {
                let cells = points.iter().map(|p| [p.0, p.1]).collect::<Vec<_>>();
                (id.0, cells)
            })
            .collect::<Vec<_>>();
        json!({"orderCount":orders,"actors":issued.keys().map(|id|id.0).collect::<Vec<_>>(),
            "paths":routes,"kept":kept,"ended":self.continuity.ended})
    }
}

#[cfg(test)]
mod tests;
