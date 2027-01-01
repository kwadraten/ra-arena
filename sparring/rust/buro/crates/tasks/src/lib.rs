//! Pure task ownership. IDs are local to one match and never reused.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Actor(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Task(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClaimError {
    Expired,
    Occupied(Task),
}

#[derive(Default)]
pub struct Leases {
    frame: u32,
    active: BTreeMap<Actor, (Task, u32)>,
}

impl Leases {
    /// Expiry is exclusive. A late observation cannot revive an expired claim.
    pub fn advance(&mut self, frame: u32) {
        self.frame = self.frame.max(frame);
        self.active.retain(|_, (_, end)| *end > self.frame);
    }

    pub fn owner(&self, actor: Actor) -> Option<Task> {
        self.active.get(&actor).map(|&(task, _)| task)
    }

    /// The current owner may extend a claim. Replaying a request cannot shorten it.
    pub fn claim(&mut self, actor: Actor, task: Task, until: u32) -> Result<(), ClaimError> {
        if until <= self.frame {
            return Err(ClaimError::Expired);
        }
        let (owner, end) = self.active.entry(actor).or_insert((task, until));
        if *owner != task {
            return Err(ClaimError::Occupied(*owner));
        }
        *end = (*end).max(until);
        Ok(())
    }

    pub fn release(&mut self, actor: Actor, task: Task) -> bool {
        if self.owner(actor) != Some(task) {
            return false;
        }
        self.active.remove(&actor);
        true
    }

    /// Called by the world adapter after a confirmed loss of control.
    pub fn forget(&mut self, actor: Actor) {
        self.active.remove(&actor);
    }
}

/// One table of claims and one source of task numbers for a whole match.
#[derive(Default)]
pub struct Desk {
    leases: Leases,
    serial: u64,
}

impl Desk {
    pub fn open(&mut self) -> Task {
        self.serial += 1;
        Task(self.serial)
    }

    /// Passes an actor on. The caller has to name the task that gives it up,
    /// so a plain claim can never take an actor away from its work.
    pub fn hand_over(
        &mut self,
        actor: Actor,
        from: Task,
        to: Task,
        until: u32,
    ) -> Result<(), ClaimError> {
        if until <= self.leases.frame {
            return Err(ClaimError::Expired);
        }
        if let Some(owner) = self.leases.owner(actor).filter(|&owner| owner != from) {
            return Err(ClaimError::Occupied(owner));
        }
        self.leases.active.insert(actor, (to, until));
        Ok(())
    }
}

impl std::ops::Deref for Desk {
    type Target = Leases;
    fn deref(&self) -> &Leases {
        &self.leases
    }
}

impl std::ops::DerefMut for Desk {
    fn deref_mut(&mut self) -> &mut Leases {
        &mut self.leases
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regroup_cannot_take_a_committed_actor() {
        let mut leases = Leases::default();
        leases.claim(Actor(1), Task(3), 32).unwrap();
        leases.advance(16);
        assert_eq!(
            leases.claim(Actor(1), Task(4), 96),
            Err(ClaimError::Occupied(Task(3)))
        );
        assert!(!leases.release(Actor(1), Task(4)));
        assert_eq!(leases.owner(Actor(1)), Some(Task(3)));
        leases.advance(32);
        assert_eq!(leases.owner(Actor(1)), None);
    }

    #[test]
    fn refresh_is_monotone_and_late_release_is_safe() {
        let mut leases = Leases::default();
        for end in [8, 24, 12] {
            leases.claim(Actor(1), Task(1), end).unwrap();
        }
        leases.advance(23);
        assert_eq!(leases.owner(Actor(1)), Some(Task(1)));
        leases.advance(24);
        leases.advance(2);
        assert_eq!(
            leases.claim(Actor(1), Task(2), 24),
            Err(ClaimError::Expired)
        );
        leases.claim(Actor(1), Task(2), 25).unwrap();
        assert!(!leases.release(Actor(1), Task(1)));
        assert!(leases.release(Actor(1), Task(2)));
    }

    #[test]
    fn control_loss_only_ends_the_matching_lease() {
        let mut leases = Leases::default();
        for id in 0..128 {
            leases.claim(Actor(id), Task(1), u32::MAX).unwrap();
        }
        leases.forget(Actor(3));
        assert_eq!(leases.owner(Actor(3)), None);
        assert_eq!(leases.owner(Actor(4)), Some(Task(1)));
        leases.advance(u32::MAX);
        assert!(leases.active.is_empty());
    }

    #[test]
    fn only_the_named_owner_can_give_an_actor_away() {
        let mut desk = Desk::default();
        let (guard, home, other) = (desk.open(), desk.open(), desk.open());
        assert!(guard != home && home != other);
        desk.claim(Actor(1), guard, 64).unwrap();
        assert_eq!(
            desk.claim(Actor(1), home, 64),
            Err(ClaimError::Occupied(guard))
        );
        assert_eq!(
            desk.hand_over(Actor(1), other, home, 64),
            Err(ClaimError::Occupied(guard))
        );
        desk.hand_over(Actor(1), guard, home, 64).unwrap();
        assert_eq!(desk.owner(Actor(1)), Some(home));
        desk.advance(64);
        assert_eq!(
            desk.hand_over(Actor(1), home, guard, 64),
            Err(ClaimError::Expired)
        );
        assert_eq!(desk.owner(Actor(1)), None);
    }
}
