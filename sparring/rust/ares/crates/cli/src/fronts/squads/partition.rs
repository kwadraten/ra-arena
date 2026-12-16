//! Match new missions to the groups which actually supplied them. One old
//! identity may follow a split only once. Rejoining members get preference
//! over fresh arrivals, then the largest surviving contingent wins.
use super::*;
use std::collections::BTreeSet;

pub(super) struct Ticket {
    pub actor: Actor,
    pub pos: Cell,
    pub job: Assignment,
    pub old: Option<u32>,
    pub returning: bool,
}

struct Squad {
    anchor: Cell,
    mission: Assignment,
    actors: Vec<Actor>,
    votes: BTreeMap<u32, (usize, usize)>,
    id: Option<u32>,
}

pub(super) fn bind(serial: &mut u32, tickets: &mut [Ticket]) -> BTreeMap<Actor, u32> {
    tickets.sort_unstable_by_key(|t| (!t.returning, t.old.is_none(), t.old, t.actor));
    let mut groups = Vec::<Squad>::new();
    for t in tickets {
        let existing = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| {
                g.actors.len() < 24 && t.pos.d(g.anchor) <= 625 && clusterable(t.job, g.mission)
            })
            .min_by_key(|(i, g)| {
                (
                    !t.old.is_some_and(|id| g.votes.contains_key(&id)),
                    t.pos.d(g.anchor),
                    *i,
                )
            })
            .map(|(i, _)| i);
        let idx = existing.unwrap_or_else(|| {
            groups.push(Squad {
                anchor: t.pos,
                mission: t.job,
                actors: vec![],
                votes: BTreeMap::new(),
                id: None,
            });
            groups.len() - 1
        });
        let group = &mut groups[idx];
        group.actors.push(t.actor);
        if let Some(id) = t.old {
            let v = group.votes.entry(id).or_default();
            v.0 += usize::from(t.returning);
            v.1 += 1;
        }
    }
    let mut edges = Vec::new();
    for (index, g) in groups.iter().enumerate() {
        for (&id, &votes) in &g.votes {
            edges.push((Reverse(votes), id, index));
        }
    }
    edges.sort_unstable();
    let mut used = BTreeSet::new();
    for (_, id, j) in edges {
        if groups[j].id.is_none() && used.insert(id) {
            groups[j].id = Some(id);
        }
    }
    let mut result = BTreeMap::new();
    for g in groups {
        let id = g.id.unwrap_or_else(|| fresh_id(serial));
        for actor in g.actors {
            result.insert(actor, id);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ticket(i: u64, old: u32, x: i32, role: Role) -> Ticket {
        Ticket {
            actor: Actor(i),
            old: Some(old),
            job: Assignment::new(role, Cell(x, 13), 0, 0),
            pos: Cell(7, 13),
            returning: false,
        }
    }
    #[test]
    fn preserve_identity_across_a_change_of_role_and_allocate_split_only_once() {
        let mut serial = 2;
        let mut group = (1..=6)
            .map(|i| ticket(i, 2, 60, Role::Blockade))
            .collect::<Vec<_>>();
        for m in &mut group[..2] {
            m.job = Assignment::new(Role::Cover, Cell(8, 13), 0, 0)
        }
        let a = bind(&mut serial, &mut group);
        assert_eq!(a[&Actor(1)], 3);
        assert_eq!(a[&Actor(3)], 2);
        group.reverse();
        assert_eq!(bind(&mut 2, &mut group), a);
        for m in &mut group {
            m.job = Assignment::new(Role::Advance, Cell(75, 13), 0, 0)
        }
        assert!(bind(&mut serial, &mut group).values().all(|id| *id == 2));
    }
    #[test]
    fn a_restored_team_keeps_its_number_and_separate_districts_stay_separate() {
        let mut g = (0..4)
            .map(|i| ticket(i, if i == 0 { 1 } else { 2 }, 10, Role::Cover))
            .collect::<Vec<_>>();
        g[0].returning = true;
        g[3].pos = Cell(35, 13);
        let a = bind(&mut 2, &mut g);
        assert_eq!(a[&Actor(1)], 1);
        assert_eq!(a[&Actor(3)], 2);
    }
    #[test]
    fn large_groups_split_without_aliasing_or_eating_a_newcomer() {
        let mut g = (0..50)
            .map(|i| ticket(i, 1, 10, Role::Rally))
            .collect::<Vec<_>>();
        g[0].old = None;
        let a = bind(&mut 1, &mut g);
        assert_eq!(a.len(), 50);
        for id in 1..=3 {
            assert_eq!(
                a.values().filter(|&&v| v == id).count(),
                if id == 3 { 2 } else { 24 }
            );
        }
    }
}
