//! Conservative direct-fire timing. An assigned in-flight hit keeps its
//! intended recipient even after movement or a change in shooter identity.
//! A public point alone never confirms who fired or who will be hit.
use super::*;
use crate::planning::evidence::CYCLES;

#[derive(Clone, Copy)]
pub(super) struct Volley {
    pub actor: usize,
    pub target: usize,
    pub at: i32,
    pub flight: i32,
    pub wait: i32,
}

impl Sim {
    fn refract(
        &mut self,
        e: &Evidence,
        i: usize,
        j: usize,
        rounds: i32,
        loss: &mut [i32; MAX_ACTORS],
    ) {
        let Some(row) = e.fans[i] else { return };
        let opponents = if self.hostile & bit(i) == 0 {
            self.hostile
        } else {
            !self.hostile
        };
        let ground = self.alive & opponents & !(self.aloft | self.hidden | self.warped | e.flying);
        let pos = |k: usize| self.pieces[k].at;
        row.distribute(j, ground, pos, |k, damage| {
            loss[k] = loss[k]
                .saturating_add(rounds.saturating_mul(damage))
                .min(1_000_000_000);
            self.events.fragments += 1;
        })
    }

    pub(super) fn cadence(&mut self, e: &Evidence, model: Reply) {
        use crate::planning::Cadence;
        for &row in &e.c.cadence {
            match row {
                Cadence::Ordered { actor, ready } if model.adverse() => {
                    self.pieces[actor].ready = self.pieces[actor].ready.max(ready);
                }
                Cadence::Damage {
                    actor,
                    target,
                    ready,
                } if !model.adverse() => {
                    self.pieces[actor].ready = self.pieces[actor].ready.max(ready);
                    if model == Reply::Nearest {
                        self.pieces[actor].order = Act::Pursue(target);
                    }
                }
                Cadence::Aiming {
                    actor,
                    target,
                    ready,
                    remaining,
                } if model == Reply::Focus => {
                    self.pieces[actor].order = Act::Pursue(target);
                    self.pieces[actor].ready = self.pieces[actor].ready.max(ready);
                    self.pending.push(Impact {
                        actor,
                        target,
                        due: remaining,
                        damage: e.b.hit(actor, target).damage,
                        rounds: 1,
                    });
                }
                _ => {}
            }
        }
    }

    pub(super) fn emit(
        &mut self,
        e: &Evidence,
        model: Reply,
        now: i32,
        shot: Volley,
        loss: &mut [i32; MAX_ACTORS],
        attackers: &mut [u64; MAX_ACTORS],
    ) {
        let Volley {
            actor: i,
            target: j,
            at,
            flight,
            ..
        } = shot;
        let h = self.hit(e, i, j);
        // VERA FireAt returns after the self receiver. Any target or area
        // damage belongs to the subsequent death resolver, even if zero.
        if h.suicide {
            loss[i] = self.pieces[i].hp;
            return;
        }
        if at > now {
            self.pieces[i].ready = at;
        }
        let ready = self.pieces[i].ready;
        let delay = self.delay(e, model, i, j, now, ready).unwrap_or(flight);
        let mut rounds = 0;
        let mut due = 0;
        let before = self.pending.len();
        sequence(&mut self.pieces[i], h, at, e.burst_delays[i], |launched| {
            let arrival = launched + delay;
            if delay > 0 && arrival > now {
                self.pending.push(Impact {
                    actor: i,
                    target: j,
                    due: arrival,
                    damage: h.damage,
                    rounds: 1,
                });
            } else {
                rounds += 1;
                due = arrival;
            }
        });
        self.events.delayed += usize::from(self.pending.len() > before);
        if rounds == 0 {
            return;
        }
        self.direct_hit(e, i, j, due, rounds * h.damage, loss[j]);
        loss[j] += rounds * h.damage;
        if !e.receivers.is_empty() {
            self.receive(e, i, j, due, loss);
        }
        attackers[j] |= bit(i);
        self.refract(e, i, j, rounds, loss);
        if h.splash > 0 {
            self.splash(e, i, j, h, rounds, loss);
        }
    }

    /// Resolve approach fire only after every unit's movement and immediate
    /// launch have been projected. Equal-time entrants get the same test,
    /// regardless of which side appears first in the actor array.
    pub(super) fn entries(
        &mut self,
        e: &Evidence,
        model: Reply,
        now: i32,
        shots: &mut [Volley],
        next: &mut [Point; MAX_ACTORS],
        results: (&mut [i32; MAX_ACTORS], &mut [u64; MAX_ACTORS]),
    ) {
        let (loss, attackers) = results;
        // Read the same simultaneous motion sample for every pursuer.
        // A target can leave the original firing point while the attacker
        // is closing. Allow the rest of the interval for a real pursuit.
        let projected = *next;
        for shot in shots.iter_mut() {
            let (i, j) = (shot.actor, shot.target);
            let target = self.pieces[j].at;
            if target == projected[j] {
                continue;
            }
            let h = self.hit(e, i, j);
            let from = self.pieces[i].at;
            let speed = e.b.actors[i].speed;
            let start = shot.at - now;
            shot.at = now + STEP;
            for t in start..=STEP {
                let axis = |a: i32, b: i32| a + (b - a) * t / STEP;
                let at = Point(
                    axis(target.0, projected[j].0),
                    axis(target.1, projected[j].1),
                );
                if t == start && (h.min..=h.range + 1).contains(&projected[i].distance(at)) {
                    shot.at = now + t;
                    break;
                }
                let gap = (from.distance(at) - h.range).max(0);
                let travelled = speed * (t - shot.wait);
                if t < STEP && gap > travelled {
                    continue;
                }
                let to = from.toward(at, (gap + 1).min(travelled));
                let actual = self.project(e, model, i, to, Act::Pursue(j));
                if t == STEP || actual == to && (h.min..=h.range + 1).contains(&actual.distance(at))
                {
                    next[i] = actual;
                    shot.at = now + t;
                    break;
                }
            }
        }
        shots.sort_unstable_by_key(|s| (s.at, s.actor));
        for batch in shots.chunk_by(|a, b| a.at == b.at) {
            if batch[0].at >= now + STEP {
                break;
            }
            let mut eligible = 0;
            for &shot in batch {
                let (i, j) = (shot.actor, shot.target);
                let already_hit =
                    |k: usize| loss[k] + self.pending_loss(k, shot.at - 1) >= self.pieces[k].hp;
                if !already_hit(i) && !already_hit(j) {
                    eligible |= bit(i);
                }
            }
            for &shot in batch {
                if eligible & bit(shot.actor) != 0 {
                    if self.hit(e, shot.actor, shot.target).suicide {
                        self.pieces[shot.actor].at = next[shot.actor];
                    }
                    self.emit(e, model, now, shot, loss, attackers);
                }
            }
        }
    }

    /// One adverse explanation of an already visible projectile. The other
    /// replies initialize without it. Do not also fire the same round again.
    pub(super) fn airborne(&mut self, e: &Evidence) {
        for &(i, j, due) in &e.incoming {
            let h = e.b.hit(i, j);
            let d = self.pieces[i].at.distance(self.pieces[j].at);
            let elapsed = (e.flight(i, j, d) - due).max(0);
            let a = &mut self.pieces[i];
            if a.ready == 0 {
                a.ready = (h.reload - elapsed).max(1);
            }
            a.order = Act::Pursue(j);
            self.pending.push(Impact {
                actor: i,
                target: j,
                due,
                damage: h.damage,
                rounds: 1,
            });
            self.events.incoming += 1;
        }
    }

    /// An estimated salvo already on its way cannot be diverted by placing
    /// another actor in front. Reserve only its central, unexpired damage.
    pub(super) fn pending_loss(&self, j: usize, through: i32) -> i32 {
        if (self.warped | self.aloft | self.hidden) & bit(j) != 0 {
            return 0;
        }
        self.pending
            .iter()
            .filter(|p| p.target == j && p.due <= through)
            .map(|p| p.damage)
            .sum()
    }

    /// Include arrivals strictly inside the final interval. No new orders,
    /// movement, or fresh fire after the last 16-frame decision.
    pub(in crate::planning) fn finish(&mut self, e: &Evidence) {
        self.last_arrivals(e);
        if e.c.fire_cycles && e.supporting != 0 {
            self.events.unsupported = self.fire.cost(e);
        }
    }
    fn last_arrivals(&mut self, e: &Evidence) {
        let end = CYCLES as i32 * STEP;
        if self.pending.iter().all(|p| p.due >= end) {
            return;
        }
        let mut loss = [0; MAX_ACTORS];
        let mut attackers = [0; MAX_ACTORS];
        self.arrivals(e, end - 1, CYCLES - 1, &mut loss, &mut attackers);
        if loss.iter().any(|&v| v > 0) {
            let stationary: [_; MAX_ACTORS] = std::array::from_fn(|i| self.pieces[i].at);
            self.resolve(e, CYCLES - 1, loss, &stationary, 0);
            self.release(e);
        }
        if !e.c.squads.is_empty() {
            for (i, &fire) in attackers.iter().enumerate().take(e.b.menus.len()) {
                self.exchange.attacked[CYCLES - 2][i] |= fire;
            }
        }
        self.exchange.survivors = self.alive & !self.hostile;
    }

    pub(super) fn arrivals(
        &mut self,
        e: &Evidence,
        now: i32,
        tick: usize,
        loss: &mut [i32; MAX_ACTORS],
        attackers: &mut [u64; MAX_ACTORS],
    ) {
        if self.pending.iter().all(|p| p.due > now) {
            return;
        }
        let mut pending = std::mem::take(&mut self.pending);
        // Damage arriving strictly before this decision preempts a casualty's
        // next shot. At equality both volleys remain possible, as for ordinary
        // simultaneous fire. Resolve the earlier arrivals in one bounded batch.
        for before in [true, false] {
            let mut hit = false;
            pending.retain(|p| {
                if p.due > now || (p.due < now) != before {
                    return true;
                }
                let i = p.actor;
                let j = p.target;
                if self.alive & !(self.warped | self.aloft | self.hidden) & bit(j) != 0 {
                    hit = true;
                    self.direct_hit(e, i, j, p.due, p.damage, loss[j]);
                    loss[j] += p.damage;
                    if !e.receivers.is_empty() {
                        self.receive(e, i, j, p.due, loss);
                    }
                    attackers[j] |= bit(i);
                    self.refract(e, i, j, p.rounds, loss);
                    let h = e.b.hit(i, j);
                    if h.splash > 0 {
                        self.splash(e, i, j, h, p.rounds, loss);
                    }
                }
                false
            });
            if before && hit {
                let stationary: [_; MAX_ACTORS] = std::array::from_fn(|i| self.pieces[i].at);
                self.resolve(e, tick, *loss, &stationary, 0);
                loss.fill(0);
                self.release(e);
            }
        }
        self.pending = pending;
    }
}
