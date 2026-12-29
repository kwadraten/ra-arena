//! Who proposed each command, and what became of it.
//!
//! The planners share one list and none of them signs its entries. Only the
//! arbitration knows which one won, so a module that sees its unit move may
//! take the order of another for its own. This ledger is told after every
//! planner what the list looks like and works out the authors from the
//! difference. It never changes the list, so the orders are the same with it
//! and without it.
use super::*;
use crate::combat::Turn;
use ares_tasks::Actor;
use std::collections::BTreeMap;

/// What the arbitration did with a proposal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fate {
    /// The command that was sent.
    Sent,
    /// It asked for the command that somebody more urgent had sent already.
    Echo,
    /// The unit or the queue took another command.
    Outranked,
    /// A later stage took it off the list.
    Withdrawn,
    /// It cannot be written down as a command in this view.
    Illegal,
    /// The command limit was reached, or its partner in a joint action fell.
    Unsent,
}
pub const FATES: usize = 6;

/// Why a unit with a mission was given no command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Silence {
    /// It still carries out an earlier command.
    Continuing,
    /// It stands where its mission wants it.
    Posted,
    /// Nobody found a legal command for it.
    Idle,
    /// Its command lost the arbitration.
    Rejected,
}

pub struct Proposal<'a> {
    pub author: &'static str,
    priority: u8,
    intent: Intent<'a>,
    listed: bool,
}

#[derive(Default)]
pub struct Ledger<'a> {
    list: Vec<Proposal<'a>>,
}

/// Same object of the same view. Compares addresses, never text.
fn same(a: &Intent, b: &Intent) -> bool {
    let unit = |x: &Object, y: &Object| std::ptr::eq(x.raw, y.raw);
    match (a, b) {
        (Intent::Offered(x), Intent::Offered(y)) => std::ptr::eq(*x, *y),
        (Intent::Route(x, p, f), Intent::Route(y, q, g)) => unit(x, y) && p == q && f == g,
        (Intent::Stance(x, j), Intent::Stance(y, k)) => unit(x, y) && j == k,
        (Intent::Interact(x, j, s), Intent::Interact(y, k, t)) => {
            unit(x, y) && j == k && unit(s, t)
        }
        (Intent::Shell(x, p), Intent::Shell(y, q)) => unit(x, y) && p == q,
        (Intent::Drop(j, p), Intent::Drop(k, q)) => j == k && p == q,
        _ => false,
    }
}

impl<'a> Ledger<'a> {
    /// Books everything that is new since the last call under `author`, and
    /// marks what has disappeared. The list may lose entries anywhere, and it
    /// grows at its end only.
    pub fn note(&mut self, plan: &[(u8, Intent<'a>)], author: &'static str) {
        let known = self.list.len();
        let mut at = 0;
        for (i, (priority, intent)) in plan.iter().enumerate() {
            let found = (at..known).find(|&j| {
                let old = &self.list[j];
                old.listed && old.priority == *priority && same(&old.intent, intent)
            });
            self.withdraw(at, found.unwrap_or(known));
            let Some(j) = found else {
                self.list
                    .extend(plan[i..].iter().map(|&(priority, intent)| Proposal {
                        author,
                        priority,
                        intent,
                        listed: true,
                    }));
                return;
            };
            at = j + 1;
        }
        self.withdraw(at, known);
    }

    fn withdraw(&mut self, from: usize, to: usize) {
        for old in &mut self.list[from..to.max(from)] {
            old.listed = false;
        }
    }

    /// Compares the proposals with the commands that the arbitration chose,
    /// before a route is spelled out and changes their text.
    pub fn settle(&self, w: &World, orders: &[String]) -> Verdict<'a> {
        let mut rank = (0..self.list.len()).collect::<Vec<_>>();
        rank.sort_by_key(|&i| std::cmp::Reverse(self.list[i].priority));
        let keys = self
            .list
            .iter()
            .map(|p| encode(w, p.intent))
            .collect::<Vec<_>>();
        let chosen = orders.iter().map(String::as_str).collect::<BTreeSet<_>>();
        let mut verdict = Verdict {
            fates: vec![Fate::Unsent; self.list.len()],
            ..Verdict::default()
        };
        let mut taken = BTreeSet::new();
        for &i in &rank {
            let Some((channel, order)) = &keys[i] else {
                verdict.fates[i] = Fate::Illegal;
                continue;
            };
            verdict.fates[i] = if !self.list[i].listed {
                Fate::Withdrawn
            } else if !chosen.contains(order.as_str()) {
                Fate::Unsent
            } else if taken.insert(*channel) {
                if let ("actor", alias) = *channel {
                    verdict.winners.insert(alias, i);
                }
                Fate::Sent
            } else {
                Fate::Echo
            };
        }
        for (i, key) in keys.iter().enumerate() {
            if verdict.fates[i] == Fate::Unsent
                && key.as_ref().is_some_and(|(c, _)| taken.contains(c))
            {
                verdict.fates[i] = Fate::Outranked;
            }
            if let Some((("actor", alias), _)) = key
                && !verdict.winners.contains_key(alias)
            {
                verdict.refused.insert(alias);
            }
        }
        verdict
    }

    /// The author of the command that each unit was given.
    pub fn authors(&self, t: &Turn, verdict: &Verdict) -> BTreeMap<Actor, &'static str> {
        t.ids
            .units
            .iter()
            .filter_map(|(&id, u)| {
                let i = *verdict.winners.get(u.id)?;
                Some((id, self.list[i].author))
            })
            .collect()
    }

    /// Proposals by author and fate, in the order of [`Fate`].
    pub fn census(&self, verdict: &Verdict) -> BTreeMap<&'static str, [usize; FATES]> {
        let mut table = BTreeMap::<_, [usize; FATES]>::new();
        for (p, &fate) in self.list.iter().zip(&verdict.fates) {
            table.entry(p.author).or_default()[fate as usize] += 1;
        }
        table
    }
}

#[derive(Default)]
pub struct Verdict<'a> {
    fates: Vec<Fate>,
    winners: BTreeMap<&'a str, usize>,
    /// Units for which something legal was proposed and nothing was sent.
    refused: BTreeSet<&'a str>,
}

impl Verdict<'_> {
    /// Nothing when the unit was given a command.
    pub fn silence(&self, u: Object, post: Cell) -> Option<Silence> {
        if self.winners.contains_key(u.id) {
            return None;
        }
        Some(if self.refused.contains(u.id) {
            Silence::Rejected
        } else if u.raw["moving"] == true || u.raw["target"].is_string() {
            Silence::Continuing
        } else if u.pos.d(post) <= POST * POST {
            Silence::Posted
        } else {
            Silence::Idle
        })
    }
}

/// Close enough to the place of the mission to have arrived.
const POST: i32 = 6;

#[cfg(test)]
mod tests;
