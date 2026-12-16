//! Reversible events are not converted into direct hit damage. A relationship
//! can fail, expire or transfer ownership again during the same rollout.
use super::*;

impl Sim {
    pub(super) fn attach(&mut self, row: Link) {
        self.held[row.subject] = Some(Held {
            by: row.controller,
            limit: row.limit,
        });
        self.occupied[row.controller] += 1;
        self.native ^= bit(row.subject);
    }

    pub(super) fn release(&mut self, e: &Evidence) {
        // A transferred power source can disable a different controller. Each
        // pass either releases another subject or terminates.
        if e.controls == 0 {
            return;
        }
        for _ in 0..e.n {
            let mut changed = false;
            for j in 0..e.n {
                let Some(link) = self.held[j] else { continue };
                let alive = self.alive & bit(j) != 0;
                let in_range = link.limit == 0
                    || distance_sq(self.pieces[j].at, self.pieces[link.by].at) <= sq(link.limit);
                if alive && self.active(e, link.by) && self.same(j, link.by) && in_range {
                    continue;
                }
                self.held[j] = None;
                self.occupied[link.by] -= 1;
                if alive {
                    self.handoff(e, j);
                    self.events.releases += 1;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    pub(super) fn apply(&mut self, e: &Evidence, edge: Ability, now: i32) {
        let (i, j) = match edge {
            Ability::Control(r) => (r.actor, r.target),
            Ability::Special(r) => (r.actor, r.target),
        };
        if !self.active(e, i)
            || self.alive & bit(j) == 0
            || self.hidden & bit(j) != 0
            || !self.valid_cast(i, j, edge)
        {
            return;
        }
        match edge {
            Ability::Control(r) => {
                self.handoff(e, j);
                self.held[j] = Some(Held {
                    by: i,
                    limit: r.limit,
                });
                self.occupied[i] += 1;
                self.events.controls += 1;
            }
            Ability::Special(effect) => {
                self.events.effects += 1;
                if effect.kind == EffectKind::Erase {
                    // The target owns the unfinished work. Losing a single
                    // emitter must not reset a surviving emitter's progress.
                    if self.warped & bit(j) == 0 {
                        self.warped |= bit(j);
                        self.warps[j] = Warp {
                            remaining: e.b.actors[j].full * 10,
                            emitters: 0,
                        };
                    }
                    self.warps[j].emitters |= bit(i);
                    return;
                }
                let next = now
                    + match effect.kind {
                        EffectKind::Grapple { .. } if effect.delay == 0 => 70,
                        EffectKind::Parasite | EffectKind::Bite => effect.delay.max(1),
                        _ => effect.delay,
                    };
                let end = if effect.duration == 0 {
                    i32::MAX
                } else {
                    next + effect.duration
                };
                self.affected[j] = Some(Condition {
                    effect,
                    next,
                    end,
                    suppressed_until: 0,
                });
                if matches!(
                    effect.kind,
                    EffectKind::Parasite | EffectKind::Bite | EffectKind::Grapple { .. }
                ) {
                    self.hidden |= bit(i);
                    self.pieces[i].at = self.pieces[j].at;
                    self.pieces[i].order = Act::Guard;
                }
            }
        }
    }

    fn channel(&self, e: &Evidence, r: Effect) -> bool {
        let (i, j) = (r.actor, r.target);
        self.alive & bit(j) != 0
            && self.active(e, i)
            && !self.same(i, j)
            && self.warped & bit(i) == 0
            && self.pieces[i].order == Act::Pursue(j)
            && distance_sq(self.pieces[i].at, self.pieces[j].at) <= sq(r.range)
    }

    /// VERA temporal.rs uses ten times full strength, irrespective of prior
    /// HP loss. A continuous chain adds the raw per-frame work of each active
    /// caster. A completely broken link loses the progress, but never HP.
    fn temporal(&mut self, e: &Evidence, loss: &mut [i32], erased: &mut u64) -> u64 {
        let mut targets = self.warped;
        let mut frozen = 0;
        while targets != 0 {
            let j = targets.trailing_zeros() as usize;
            targets &= targets - 1;
            let mut emitters = self.warps[j].emitters;
            let mut active = 0;
            let mut rate = 0;
            while emitters != 0 {
                let i = emitters.trailing_zeros() as usize;
                emitters &= emitters - 1;
                if let Some(Ability::Special(r)) = e.ability(i, j)
                    && r.kind == EffectKind::Erase
                    && self.channel(e, r)
                {
                    active |= bit(i);
                    rate += if r.damage > 0 {
                        r.damage
                    } else {
                        // Legacy duration-only rows have no raw weapon work.
                        (e.b.actors[j].full * 10 + r.delay - 1) / r.delay
                    };
                }
            }
            if active == 0 {
                self.warps[j] = Warp::default();
                self.warped &= !bit(j);
            } else {
                self.warps[j].emitters = active;
                self.warps[j].remaining -= rate * STEP;
                frozen |= active | bit(j);
                if self.warps[j].remaining <= 0 {
                    loss[j] = self.pieces[j].hp;
                    *erased |= bit(j);
                }
            }
        }
        frozen
    }

    /// A third party shooting a host can also destroy a suppressed drone.
    /// Raw damage, not post-armor loss or the sum of a burst, arms the timer.
    /// Sonic releases immediately and cannot itself arm suppression.
    pub(super) fn receive(
        &mut self,
        e: &Evidence,
        shooter: usize,
        j: usize,
        at: i32,
        loss: &mut [i32],
    ) {
        let Some(s) = self.affected[j].as_mut() else {
            return;
        };
        let r = s.effect;
        let i = r.actor;
        if r.kind != EffectKind::Parasite || shooter == i {
            return;
        }
        let Some(row) = e.receivers.get(shooter * e.n + j).copied().flatten() else {
            return;
        };
        if !row.sonic
            && let Some(threshold) = e.threshold[i]
            && row.raw > threshold
        {
            s.suppressed_until = at + 2 * row.raw - threshold;
            self.events.suppressions += 1;
        }
        if !row.sonic && loss[j] < self.pieces[j].hp {
            return;
        }
        if at < s.suppressed_until {
            loss[i] = self.pieces[i].hp;
            self.events.suppressed_losses += 1;
        }
        self.hidden &= !bit(i);
        self.affected[j] = None;
        self.pieces[i].ready = at + r.reload;
    }

    /// A bite uses current HP once. Vehicle parasite ticks begin on the
    /// first host update and do not paralyze. The squid freezes its host and
    /// checks the sinking threshold BEFORE, not after, each impact.
    fn attached(
        &mut self,
        e: &Evidence,
        model: Reply,
        now: i32,
        s: &mut Condition,
        loss: &mut [i32],
        frozen: &mut u64,
    ) -> bool {
        let r = s.effect;
        let (i, j) = (r.actor, r.target);
        self.pieces[i].at = self.pieces[j].at;
        let alive = self.alive & bit(j) != 0 && self.alive & bit(i) != 0;
        let cure =
            alive && r.kind == EffectKind::Parasite && e.repair & bit(j) != 0 && model.adverse();
        let mut ended = !alive || now >= s.end || cure;
        if alive {
            // A plausible action at the next decision cannot undo a tick
            // already due on the very first host update.
            let last = if cure { now - STEP + 1 } else { now }.min(s.end - 1);
            if matches!(r.kind, EffectKind::Grapple { .. }) && !ended {
                *frozen |= bit(j);
            }
            if last >= s.next {
                let ticks = (last - s.next) / r.reload + 1;
                s.next += ticks * r.reload;
                match r.kind {
                    EffectKind::Bite => {
                        loss[j] = self.pieces[j].hp;
                        *frozen |= bit(i) | bit(j);
                        ended = true;
                    }
                    EffectKind::Grapple { elite } => {
                        let factor = if elite { 2 } else { 4 };
                        for _ in 0..ticks {
                            let hp = (self.pieces[j].hp - loss[j]).max(0);
                            if hp * factor <= e.b.actors[j].full {
                                loss[j] = self.pieces[j].hp;
                                break;
                            }
                            loss[j] += r.damage;
                        }
                    }
                    EffectKind::Parasite => {
                        let hp = self.pieces[j].hp - loss[j];
                        if hp > 0 && ticks * r.damage >= hp {
                            let lethal = s.next - (ticks - (hp - 1) / r.damage) * r.reload;
                            if lethal < s.suppressed_until {
                                loss[i] = self.pieces[i].hp;
                                self.events.suppressed_losses += 1;
                                *frozen |= bit(i);
                            }
                            ended = true;
                        }
                        loss[j] += ticks * r.damage;
                    }
                    _ => unreachable!("attached effects only"),
                }
                if loss[j] >= self.pieces[j].hp {
                    *frozen |= bit(j);
                }
            }
        }
        if ended {
            self.hidden &= !bit(i);
            self.pieces[i].ready = now + r.reload;
            if cure {
                loss[i] = loss[i].max(self.pieces[i].hp);
                *frozen |= bit(i);
            }
        }
        ended
    }

    /// Effects are sampled on the same 16-frame boundary as attacks. Short
    /// periods still contribute all elapsed damage ticks. Repair is a possible
    /// intervention in the adverse replies, never a guaranteed observation.
    pub(super) fn conditions(
        &mut self,
        e: &Evidence,
        model: Reply,
        now: i32,
        loss: &mut [i32],
        erased: &mut u64,
    ) -> u64 {
        if e.c.effects.is_empty() {
            return 0;
        }
        let mut frozen = self.temporal(e, loss, erased);
        self.aloft = 0;
        for j in 0..e.n {
            let Some(mut s) = self.affected[j] else {
                continue;
            };
            let r = s.effect;
            let mut ended = self.alive & bit(j) == 0 || now >= s.end;
            match r.kind {
                EffectKind::Parasite | EffectKind::Bite | EffectKind::Grapple { .. } => {
                    ended = self.attached(e, model, now, &mut s, loss, &mut frozen);
                }
                EffectKind::Lift => {
                    ended |= !self.channel(e, r);
                    if !ended {
                        frozen |= bit(r.actor);
                        if now >= s.next {
                            frozen |= bit(j);
                            self.aloft |= bit(j);
                        }
                    }
                }
                EffectKind::Erase => unreachable!("temporal has a per-target chain"),
                EffectKind::Frenzy => {
                    if ended {
                        self.pieces[j].order = Act::Guard;
                    }
                }
            }
            self.affected[j] = (!ended).then_some(s);
        }
        frozen
    }
}
