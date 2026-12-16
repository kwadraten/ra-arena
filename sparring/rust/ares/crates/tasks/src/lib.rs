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
}
