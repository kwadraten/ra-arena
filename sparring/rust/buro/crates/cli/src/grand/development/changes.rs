//! Persistent observations constrain every decision. Only transitions
//! invalidate the rolling search, including casualties masked by reinforcements.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Changes {
    frame: Option<u32>,
    target: Option<Cell>,
    blocked: bool,
    options: (bool, bool),
    danger: bool,
    loss: bool,
    loss_wave: Option<u32>,
    stalled: bool,
    window: bool,
    labs: BTreeMap<String, usize>,
}
impl Changes {
    pub(super) fn rewound(&self, now: u32) -> bool {
        self.frame.is_some_and(|f| now < f)
    }

    pub(super) fn discontinuous(&self, now: u32) -> bool {
        self.frame.is_some_and(|f| now <= f || now - f > 192)
    }
    pub(super) fn observe(
        &mut self,
        t: &Turn,
        op: &Operation,
        input: &Input,
        stalled: bool,
        loss: bool,
    ) -> EventTrigger {
        let now = t.w.frame;
        let d = &t.intel.directive;
        let options = (input.can_attack, input.can_contain);
        let danger = d.local_pressure > 0;
        let window = op.timing.urgency_bps >= 7_000;
        let target = op.goal.or(d.objective);
        let mut tech = false;
        let rivals = &t.intel.knowledge.enemies;
        self.labs.retain(|owner, _| rivals.contains_key(owner));
        for (owner, estimate) in rivals.iter().take(32) {
            let labs = estimate.observed_labs;
            if labs > 0 {
                tech |= self.labs.get(owner).copied().unwrap_or_default() < labs;
                if self.labs.get(owner) != Some(&labs) {
                    self.labs.insert(owner.clone(), labs);
                }
            } else {
                self.labs.remove(owner);
            }
        }
        // The deployed column and the whole army have different
        // denominators. Reinforcements elsewhere cannot replace its losses.
        let wave_lost = op.heavy_losses() && self.loss_wave != Some(op.waves);
        if wave_lost {
            self.loss_wave = Some(op.waves);
        }
        let event = if op.consolidating() {
            EventTrigger::EnemyCapacityLost
        } else if op.repulsed() || wave_lost || loss && !self.loss {
            EventTrigger::MajorBattleLoss
        } else if danger && !self.danger {
            EventTrigger::BaseUnderAttack
        } else if tech {
            EventTrigger::NewEnemyTech
        } else if self.frame.is_some() && self.blocked != op.blocked {
            EventTrigger::RouteChanged
        } else if self.frame.is_some()
            && match (self.target, target) {
                (Some(a), Some(b)) => a.d(b) > 64,
                _ => self.target != target,
            }
        {
            EventTrigger::ObjectiveChanged
        } else if self.frame.is_some() && self.options != options {
            EventTrigger::ManeuversChanged
        } else if stalled && !self.stalled {
            EventTrigger::AdvanceStalled
        } else if window && !self.window {
            EventTrigger::WindowOpened
        } else {
            EventTrigger::None
        };
        self.frame = Some(now);
        self.target = target;
        self.blocked = op.blocked;
        self.options = options;
        self.danger = danger;
        self.loss = loss;
        self.window = window;
        self.stalled = stalled;
        event
    }
}
