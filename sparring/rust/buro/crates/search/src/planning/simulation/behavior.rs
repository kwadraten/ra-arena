//! Independent hypotheses inspired by the VERA team VM (quarry selection,
//! regroup and under-strength retreat), OpenRA release-20250330 GroundStates,
//! AttackOrFleeFuzzy and ProtectionStates, and Vanilla-Conquer's team regroup.
//! Thresholds below are local planner priors, not transcribed AI settings.
use super::*;
use crate::planning::ObjectiveKind;

impl Sim {
    pub(super) fn behavior(&mut self, e: &Evidence, i: usize, model: Reply) -> Option<Act> {
        match model {
            Reply::Nearest => None,
            Reply::Focus => {
                let j = self.quarry(e, i)?;
                self.events.quarry += 1;
                Some(Act::Pursue(j))
            }
            Reply::Hold => {
                if let Some(j) = self.relief(e, i) {
                    self.events.reliefs += 1;
                    return Some(Act::Pursue(j));
                }
                let order = self.regroup(e, i)?;
                self.events.regroups += 1;
                Some(order)
            }
            Reply::Kite => {
                let next = self.withdraw(e, i)?;
                self.events.retreats += 1;
                Some(Act::Move(next))
            }
        }
    }

    /// A team committed to a target class can retain its choice while there
    /// is a legal victim. Different aimd.ini rows favour different classes;
    /// we rank the reachable opportunities instead of inferring a script ID.
    fn quarry(&self, e: &Evidence, i: usize) -> Option<usize> {
        let at = self.pieces[i].at;
        let mut candidates = e.auto[i]
            & self.alive
            & !self.hostile
            & !self.hidden
            & e.assets
            & !(self.warped | self.aloft);
        let mut best = None;
        let mut best_value = i64::MIN;
        while candidates != 0 {
            let j = candidates.trailing_zeros() as usize;
            candidates &= candidates - 1;
            let Some(kind) = e.objectives[j] else {
                continue;
            };
            let h = e.b.hit(i, j);
            if !h.triggers() || e.ability(i, j).is_some() {
                continue;
            }
            let distance = at.distance(self.pieces[j].at);
            let damage = e.b.payload(i, j, h, distance);
            if damage == 0 {
                continue;
            }
            if distance > h.range && e.blocked[i] & bit(j) != 0 {
                continue;
            }
            let wait = (distance - h.range).max(0) / e.b.actors[i].speed.max(1);
            if distance < h.min || wait > STEP * 6 {
                continue;
            }
            if self.pieces[i].order == Act::Pursue(j) {
                return Some(j);
            }
            let b = e.b.actors[j];
            let opportunity = match kind {
                ObjectiveKind::Generator
                    if b.power > 0
                        && self.grid[0] >= 0
                        && supply(b, self.pieces[j].hp) > self.grid[0] =>
                {
                    4
                }
                ObjectiveKind::Miner | ObjectiveKind::Factory => 3,
                ObjectiveKind::Defense | ObjectiveKind::Generator => 2,
                ObjectiveKind::Asset => 1,
            };
            let hp = self.pieces[j].hp;
            let v = opportunity * i64::from(b.value + 100) * i64::from(damage.min(hp)) * 32
                / (i64::from(hp) * i64::from(32 + wait));
            if v > best_value {
                best = Some(j);
                best_value = v;
            }
        }
        best
    }

    fn mates(&self, e: &Evidence, i: usize) -> u64 {
        e.cohort[i] & self.alive & self.hostile & !self.hidden
    }

    /// Only a nearby defender with an observed same-owner asset actually hit
    /// in the previous simulated interval considers breaking its station.
    fn relief(&self, e: &Evidence, i: usize) -> Option<usize> {
        let at = self.pieces[i].at;
        let mut mates = self.mates(e, i) & e.assets;
        let mut threats = 0;
        while mates != 0 {
            let j = mates.trailing_zeros() as usize;
            mates &= mates - 1;
            if self.attackers[j] != 0
                && e.objectives[j].is_some()
                && distance_sq(at, self.pieces[j].at) <= sq(8 * SCALE)
            {
                threats |= self.attackers[j];
            }
        }
        threats &=
            e.auto[i] & self.alive & !self.hostile & !self.hidden & !(self.warped | self.aloft);
        let mut best = None;
        let mut minimum = i64::MAX;
        while threats != 0 {
            let j = threats.trailing_zeros() as usize;
            threats &= threats - 1;
            let d = distance_sq(at, self.pieces[j].at);
            if d > sq(e.b.hit(i, j).range) && e.blocked[i] & bit(j) != 0 {
                continue;
            }
            if d >= sq(e.b.hit(i, j).min) && d < minimum && e.ability(i, j).is_none() {
                minimum = d;
                best = Some(j);
            }
        }
        best
    }

    /// A slower rear section catches up while the vanguard holds. A nearby
    /// engagement takes precedence. Unknown owners never form a pair here.
    fn regroup(&self, e: &Evidence, i: usize) -> Option<Act> {
        let mut others = self.mates(e, i);
        if others == 0 {
            return None;
        }
        let enemy = self.choose(e, i, Reply::Nearest, false, false)?;
        others &= e.leaders[enemy];
        if others == 0 {
            return None;
        }
        let at = self.pieces[i].at;
        let goal = self.pieces[enemy].at;
        let distance = distance_sq(at, goal);
        if distance <= sq(e.reach(i, enemy, e.b.hit(i, enemy))) {
            return None;
        }
        let mut leader = None;
        let mut best = i64::MAX;
        while others != 0 {
            let j = others.trailing_zeros() as usize;
            others &= others - 1;
            if self.held[j].is_some() {
                continue;
            }
            let to = self.pieces[j].at;
            if !(sq(3 * SCALE)..=sq(8 * SCALE)).contains(&distance_sq(at, to)) {
                continue;
            }
            let d = distance_sq(goal, to);
            if d < best {
                best = d;
                leader = Some(j);
            }
        }
        let ahead = self.pieces[leader?].at;
        // Both distances were rounded down. A tie at one cell still waits
        // for normal acquisition, including a fractional excess below one unit.
        let distance = distance.isqrt() as i32;
        if best < sq((distance - SCALE).max(0)) {
            Some(Act::Move(ahead))
        } else if best >= sq(distance + SCALE + 1) {
            Some(Act::Guard)
        } else {
            None
        }
    }

    /// A damaged mobile unit facing stronger return fire may fall back
    /// toward a friendly site. Do not infer a hidden base or teleport there.
    fn withdraw(&self, e: &Evidence, i: usize) -> Option<Point> {
        let a = e.b.actors[i];
        let p = self.pieces[i];
        if p.hp * 2 >= a.full {
            return None;
        }
        let j = self.choose(e, i, Reply::Nearest, false, false)?;
        let b = e.b.actors[j];
        let other = self.pieces[j];
        let answer = e.b.hit(j, i);
        let h = e.b.hit(i, j);
        if answer.damage == 0
            || h.suicide
            || answer.suicide
            || i64::from(other.hp) * i64::from(a.full) < i64::from(p.hp) * i64::from(b.full)
            || p.at.distance(other.at) > answer.range + 2 * SCALE + b.speed * STEP
        {
            return None;
        }
        let incoming = i64::from(answer.damage) * i64::from(h.reload.max(1)) * i64::from(other.hp);
        let outgoing = i64::from(h.damage) * i64::from(answer.reload.max(1)) * i64::from(p.hp);
        if incoming <= outgoing && p.hp * 4 > a.full {
            return None;
        }
        let mut cover = self.mates(e, i);
        let mut best = None;
        let mut distance = i64::MAX;
        while cover != 0 {
            let k = cover.trailing_zeros() as usize;
            cover &= cover - 1;
            let site = self.pieces[k].at;
            let d = distance_sq(site, p.at);
            if e.objectives[k].is_some()
                && !e.b.actors[k].mobile
                && d < distance
                && distance_sq(site, other.at) > distance_sq(p.at, other.at)
            {
                best = Some(site);
                distance = d;
            }
        }
        if best.is_some() {
            return best;
        }
        if a.speed < b.speed {
            return None;
        }
        let clamp = |v: i32| v.clamp(0, 512 * SCALE - 1);
        let x = (p.at.0 - other.at.0).signum();
        let y = (p.at.1 - other.at.1).signum();
        let q = Point(clamp(p.at.0 + x * 3 * SCALE), clamp(p.at.1 + y * 3 * SCALE));
        (q != p.at).then_some(q)
    }
}
