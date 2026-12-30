//! Hold district posts without tying a whole reserve to roster order.
//! Only uncommitted support units participate. A response, withdrawal,
//! AA screen or campaign detachment is decided before these seats exist.
use super::*;

#[derive(Clone, Copy)]
struct Guard {
    id: Actor,
    pos: Cell,
    prior: Option<Cell>,
}

#[derive(Clone, Copy)]
struct Post {
    pos: Cell,
    need: i32,
}

// Give a new district a first defender before adding depth at another.
// Weight the remaining places by exposed asset value. Quotas are soft:
// an unreachable post must not pull troops off their own island.
fn quotas(posts: &[Post], n: usize) -> Vec<usize> {
    let mut seats = vec![0; posts.len()];
    for _ in 0..n {
        let Some((j, _)) = posts.iter().enumerate().max_by_key(|&(j, p)| {
            (
                seats[j] == 0,
                p.need * 256 / (1 + seats[j] as i32),
                Reverse(p.pos),
            )
        }) else {
            break;
        };
        seats[j] += 1;
    }
    seats
}

fn assign(
    guards: &[Guard],
    posts: &[Post],
    allowed: impl Fn(Cell, Cell) -> bool,
) -> BTreeMap<Actor, Cell> {
    let mut seats = quotas(posts, guards.len());
    let mut edges = Vec::with_capacity(guards.len() * posts.len());
    for &Guard { id, pos, prior } in guards {
        for (j, post) in posts.iter().enumerate() {
            if !allowed(pos, post.pos) {
                continue;
            }
            let d = pos.d(post.pos).isqrt();
            // A substitute already at the post beats a straggler far away.
            // A nearby incumbent survives minor changes to the district centre.
            let same = prior.is_some_and(|p| p.d(post.pos) <= 25);
            let bid = d - if same { 13 } else { 0 } - if d <= 9 { 8 } else { 0 };
            edges.push((bid, !same, d, pos, id, j));
        }
    }
    edges.sort_unstable();
    let mut result = BTreeMap::new();
    // First cover at-risk districts with their best available local.
    // Then fill depth, finally let an island absorb its stranded surplus.
    let mut staffed = vec![false; posts.len()];
    for pass in 0..3 {
        for &(_, _, _, _, id, j) in &edges {
            if pass == 0 && staffed[j] || pass < 2 && seats[j] == 0 {
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(slot) = result.entry(id) {
                slot.insert(posts[j].pos);
                staffed[j] = true;
                seats[j] = seats[j].saturating_sub(1);
            }
        }
        if result.len() == guards.len() {
            break;
        }
    }
    result
}

/// Soldiers that are worth being divided at all.
const SQUAD: usize = 4;
/// Squared cells between two districts that one group cannot cover.
const APART: i32 = 400;
/// Value of a district that deserves guards of its own.
const DEAR: i32 = 2_400;

/// The districts that need their own guards: the dearest first, and none that
/// the guards of another one reach in time.
fn separate(hubs: &[(Cell, i32)]) -> Vec<Post> {
    let mut posts = Vec::<Post>::new();
    for &(pos, value) in hubs {
        if value >= DEAR && posts.iter().all(|p| p.pos.d(pos) >= APART) {
            let need = value.min(6_000);
            posts.push(Post { pos, need });
        }
    }
    posts
}

impl Commander {
    /// Divides the soldiers who guard the base in a calm hour. They follow the
    /// construction yard to its new place, and all of them used to stay there:
    /// two desolators then sat down between the refineries and the factory,
    /// forty cells behind nine riflemen.
    pub(super) fn divide(
        &self,
        t: &Turn,
        a: &mut Activity,
        members: &[Member],
        hubs: &[response::Hub],
    ) {
        if !t.policy.knobs.on("split-guard") || t.policy.maritime() || hubs.len() < 2 {
            return;
        }
        let values: Vec<_> = (hubs.iter())
            .map(|h| (h.pos, h.value - h.support / 2))
            .collect();
        let posts = separate(&values);
        let guards: Vec<Guard> = (members.iter())
            .filter(|m| !m.core() && m.u.category == "infantry" && m.s.primary.base > 0)
            .filter(|m| {
                a.assignments.get(&m.id).is_some_and(|o| {
                    o.role == Role::Cover
                        && o.focus.is_none()
                        && posts.iter().any(|p| p.pos.d(o.goal) < APART / 2)
                })
            })
            .map(|m| Guard {
                id: m.id,
                pos: m.u.pos,
                prior: (self.stable.get(&m.id))
                    .filter(|v| v.0 == Role::Cover)
                    .map(|v| v.2),
            })
            .collect();
        if posts.len() < 2 || guards.len() < SQUAD {
            return;
        }
        let safe = |p: Cell, q: Cell| !t.intel.knowledge.avoid(p, q);
        for (n, (id, post)) in assign(&guards, &posts, safe).into_iter().enumerate() {
            let stays = (a.assignments.get(&id)).is_some_and(|o| o.goal.d(post) < APART / 2);
            if !stays {
                a.assignments
                    .insert(id, Assignment::new(Role::Cover, post, n, 0));
                a.events.push("guard_divided");
            }
        }
    }

    pub(super) fn district_cover(
        &self,
        t: &Turn,
        a: &mut Activity,
        guards: &[Member],
        hubs: &[response::Hub],
        home: Cell,
    ) {
        let mut available = Vec::with_capacity(guards.len());
        let mut goals = BTreeMap::new();
        let op = &t.intel.directive.operation;
        let reachable = |p: Cell, q: Cell| {
            (!t.map.has_terrain() || op.connected(p, q)) && !t.intel.knowledge.avoid(p, q)
        };
        for m in guards {
            let pos = m.u.pos;
            if let Some(p) = a
                .bridgehead
                .filter(|&p| pos.d(p) < 324 && reachable(pos, p))
            {
                goals.insert(m.id, p);
                continue;
            }
            let prior = self
                .stable
                .get(&m.id)
                .filter(|v| v.0 == Role::Cover && v.1 == 0)
                .map(|v| v.2);
            available.push(Guard {
                id: m.id,
                pos,
                prior,
            });
        }
        let mut posts = Vec::<Post>::new();
        for h in hubs {
            let pos = if t.w.home.d(h.pos) < 100 { home } else { h.pos };
            if posts.iter().any(|p| p.pos == pos) {
                continue;
            }
            let need = (h.value - h.support / 2).clamp(1500, 6000);
            posts.push(Post { pos, need });
        }
        if posts.is_empty() {
            posts.push(Post {
                pos: home,
                need: 1500,
            });
        }
        goals.extend(assign(&available, &posts, reachable));
        let mut counts = BTreeMap::<Cell, usize>::new();
        for m in guards {
            let p = goals.get(&m.id).copied().unwrap_or(m.u.pos);
            let n = counts.entry(p).or_default();
            a.assignments
                .insert(m.id, Assignment::new(Role::Cover, p, *n, 0));
            *n += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Cell = Cell(4, 5);
    const B: Cell = Cell(38, 8);
    const C: Cell = Cell(56, 35);
    fn post(pos: Cell) -> Post {
        Post { pos, need: 2000 }
    }
    fn guard(i: u64, pos: Cell, prior: Option<Cell>) -> Guard {
        Guard {
            id: Actor(i),
            pos,
            prior,
        }
    }
    #[test]
    fn a_casualty_and_fresh_alias_do_not_rotate_the_entire_reserve() {
        let posts = [post(A), post(B), post(C)];
        let mut guards: Vec<_> = (0..30)
            .map(|id| {
                let home = posts[id % 3].pos;
                guard(id as u64, home, Some(home))
            })
            .collect();
        guards.remove(0);
        guards.push(guard(512, A, None));
        guards.reverse();
        let jobs = assign(&guards, &posts, |_, _| true);
        assert_eq!(jobs.len(), 30);
        assert!(guards.iter().all(|g| jobs[&g.id] == g.pos));
    }
    #[test]
    fn a_new_outpost_gets_the_nearest_relief_and_balances_the_rest() {
        let posts = [post(A), post(B)];
        let guards = [
            guard(3, A, Some(A)),
            guard(1, Cell(25, 5), Some(A)),
            guard(2, Cell(6, 5), Some(A)),
        ];
        let jobs = assign(&guards, &posts, |_, _| true);
        assert_eq!(jobs[&Actor(1)], B);
        assert_eq!(jobs[&Actor(2)], A);
        assert_eq!(jobs[&Actor(3)], A);
        assert_eq!(jobs, assign(&guards, &[post(B), post(A)], |_, _| true));
    }
    #[test]
    fn scarce_posts_weight_exposed_value_but_never_order_a_water_crossing() {
        let posts = [post(A), Post { pos: B, need: 6000 }];
        assert_eq!(quotas(&posts, 1), [0, 1]);
        assert_eq!(quotas(&posts, 8), [2, 6]);
        let guards = [guard(1, A, None), guard(2, A, None), guard(3, C, Some(B))];
        let jobs = assign(&guards, &posts, |p, q| p == q);
        assert_eq!(jobs.len(), 2);
        assert!(jobs.values().all(|&v| v == A));
        assert!(assign(&guards, &[], |_, _| true).is_empty());
    }
    #[test]
    fn two_converging_groups_keep_their_district_after_reordering() {
        let p = Cell(20, 6);
        let guards = [guard(2, p, Some(A)), guard(1, p, Some(B))];
        let jobs = assign(&guards, &[post(B), post(A)], |_, _| true);
        assert_eq!(jobs[&Actor(1)], B);
        assert_eq!(jobs[&Actor(2)], A);
        let jobs = assign(&guards, &[post(A)], |_, _| true);
        assert!(jobs.values().all(|&v| v == A));
    }

    #[test]
    fn distant_districts_get_guards_and_close_ones_share_them() {
        // The factory with two refineries, the new yard, and a lone derrick.
        let old = (Cell(90, 37), 8_736);
        let yard = (Cell(89, 77), 3_600);
        let places =
            |hubs: &[(Cell, i32)]| -> Vec<Cell> { separate(hubs).iter().map(|p| p.pos).collect() };
        assert_eq!(places(&[old, yard, (Cell(20, 20), 780)]), [old.0, yard.0]);
        assert_eq!(places(&[old, (Cell(90, 55), 3_600)]), [old.0], "close by");
        let posts = separate(&[old, yard]);
        let men: Vec<_> = (0..9).map(|i| guard(i, yard.0, Some(yard.0))).collect();
        let jobs = assign(&men, &posts, |_, _| true);
        let back = jobs.values().filter(|p| **p == old.0).count();
        assert_eq!(back, 6, "most of them where most of it stands");
    }
}
