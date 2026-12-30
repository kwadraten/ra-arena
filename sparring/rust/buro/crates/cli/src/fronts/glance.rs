//! The first dog looks at the rival's yard before any other duty. It used to
//! stand at the ore field ahead, and the first sight of the rival came with
//! his tanks.
use super::*;

/// Leptons per frame from which on a walker is a dog. Riflemen make ten.
pub(super) const DOG: i32 = 15;
/// Dogs that may be lost on the way. The rival's own dogs guard his yard.
const TRIES: usize = 2;
/// Later the usual scouts have had their turn.
const UNTIL: u32 = 5_600;

/// The seat to look at next: the likeliest one that nobody has looked at.
fn seat(
    leads: &[(Cell, u64)],
    opposite: Option<Cell>,
    fresh: impl Fn(Cell) -> bool,
) -> Option<Cell> {
    leads
        .iter()
        .filter(|x| x.1 > 0 && fresh(x.0))
        .max_by_key(|x| (x.1, Reverse(x.0)))
        .map(|x| x.0)
        .or(opposite.filter(|p| fresh(*p)))
}

/// The dog on its way. It gets one order for the whole way, as the engine knows
/// the roads. The short legs of the usual router led into dead ends, and the
/// dog stood there for a thousand frames.
#[derive(Default)]
pub(super) struct Glance {
    dog: Option<Actor>,
    goal: Option<Cell>,
    sent: u32,
    at: Option<Cell>,
    moved: u32,
    tries: usize,
}

/// A dog that stands for so long is told again.
const STILL: u32 = 64;

impl Glance {
    pub(super) fn duty(&self, id: Actor) -> bool {
        self.dog == Some(id)
    }

    fn assign(&mut self, dog: Option<Actor>, goal: Option<Cell>) {
        if self.dog != dog || self.goal != goal {
            let fresh = dog.is_some() && self.dog != dog;
            *self = Self {
                dog,
                goal,
                tries: self.tries + usize::from(fresh),
                ..Self::default()
            };
        }
    }

    /// Whether the order for the whole way goes out now.
    pub(super) fn due(&mut self, now: u32, pos: Cell) -> bool {
        if self.at != Some(pos) {
            self.at = Some(pos);
            self.moved = now;
        }
        let due = self.sent == 0 || now >= self.moved.max(self.sent).saturating_add(STILL);
        if due {
            self.sent = now.max(1);
        }
        due
    }
}

pub(super) fn goal(t: &Turn) -> Option<Cell> {
    if !t.policy.knobs.on("first-look")
        || t.policy.maritime()
        || t.w.multiple_rivals()
        || t.w.frame > UNTIL
        || t.intel
            .knowledge
            .primary()
            .is_some_and(|p| p.capital.is_some())
    {
        return None;
    }
    let map = t.map;
    seat(&map.atlas.leads, map.atlas.opposite, |p| {
        !map.visible(p) && map.unscouted(p, t.w.frame, UNTIL)
    })
}

impl Commander {
    pub(super) fn glance(&mut self, t: &Turn, a: &mut Activity, free: &mut Vec<Member>) {
        let goal = goal(t);
        let dog = goal.and_then(|goal| {
            free.iter()
                .filter(|m| {
                    a.free_for_front(m.id)
                        && m.u.category == "infantry"
                        && m.s.speed >= DOG
                        && scouting::score(t, m.u.code, m.u.category).is_some()
                        && (self.glance.duty(m.id) || self.glance.tries < TRIES)
                        && m.u.hp.is_none_or(|hp| hp > 30)
                })
                .min_by_key(|m| (!self.glance.duty(m.id), m.u.pos.d(goal), m.id))
                .map(|m| m.id)
        });
        self.glance.assign(dog, goal);
        if let (Some(id), Some(goal)) = (dog, goal) {
            a.assignments
                .insert(id, Assignment::new(Role::Scout, goal, 0, 0));
            a.events.push("first_look");
            free.retain(|x| x.id != id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_likeliest_seat_comes_first_and_an_empty_one_is_not_visited_twice() {
        let leads = [(Cell(90, 10), 700), (Cell(10, 90), 300)];
        let other = Some(Cell(90, 90));
        assert_eq!(seat(&leads, other, |_| true), Some(Cell(90, 10)));
        assert_eq!(
            seat(&leads, other, |p| p != Cell(90, 10)),
            Some(Cell(10, 90))
        );
        assert_eq!(seat(&[], other, |_| true), other);
        assert_eq!(seat(&[(Cell(90, 10), 0)], None, |_| true), None);
        assert_eq!(seat(&leads, other, |_| false), None);
    }

    #[test]
    fn one_order_covers_the_way_and_only_a_standing_dog_hears_it_again() {
        let mut g = Glance::default();
        g.assign(Some(Actor(3)), Some(Cell(90, 10)));
        assert!(g.duty(Actor(3)) && !g.duty(Actor(4)));
        assert!(g.due(1_000, Cell(10, 10)));
        assert!(!g.due(1_016, Cell(10, 10)), "it turns first");
        assert!(!g.due(1_200, Cell(20, 10)), "on its way");
        assert!(!g.due(1_248, Cell(20, 10)));
        assert!(g.due(1_264, Cell(20, 10)), "stopped by something");
        assert!(!g.due(1_280, Cell(20, 10)));
        // The next dog and a new goal start from the beginning.
        g.assign(Some(Actor(3)), Some(Cell(10, 90)));
        assert!(g.due(1_296, Cell(20, 10)));
        assert_eq!(g.tries, 1, "the same dog");
        g.assign(None, None);
        assert!(!g.duty(Actor(3)));
        g.assign(Some(Actor(4)), Some(Cell(10, 90)));
        assert_eq!(g.tries, TRIES);
    }
}
