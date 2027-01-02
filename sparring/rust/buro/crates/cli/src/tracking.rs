//! Owned uN keys identify units across consecutive observations in this seat.
//! Action subjects always come from the current Frame.
//! An Actor can carry an interchangeable infantry slot. Only individual
//! correspondences carry history in Frame::previous. Neither is an engine ID.
mod motion;
use crate::{rules::Book, world::*};
use buro_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone)]
struct Seen {
    actor: Actor,
    key: Option<u32>,
    code: String,
    pos: Cell,
    hp: Option<i32>,
    delta: Option<Cell>,
    rank: i32,
}
#[derive(Default)]
pub struct Registry {
    next: u64,
    at: u32,
    tick: Option<u32>,
    identity_stream: bool,
    old: Vec<Seen>,
    /// Enabled by the Arena adapter. Other callers may supply frame-local aliases.
    pub stable_units: bool,
    pub disable_motion: bool,
    pub matching: [u32; 5],
}
/// Only the canonical owned namespace carries the referee's identity guarantee.
fn own_key(id: &str) -> Option<u32> {
    let digits = id.strip_prefix('u')?;
    if !matches!(digits.as_bytes().first(), Some(b'1'..=b'9')) {
        return None;
    }
    digits.parse().ok()
}

/// A known identity does not mean the vehicle has left the factory bay.
fn unloading<'a>(w: &World<'a>, book: &Book) -> BTreeSet<&'a str> {
    let bays = w
        .bases
        .iter()
        .filter_map(|&b| {
            let s = book.profile(b);
            let (dx, dy) = s.footprint;
            (s.vehicle_bay
                && s.factory == "vehicle"
                && !s.naval
                && b.hp != Some(0)
                && (2..=12).contains(&dx)
                && (2..=12).contains(&dy))
            .then_some((b.pos, dx, dy))
        })
        .take(64)
        .collect::<Vec<_>>();
    if bays.is_empty() {
        return BTreeSet::new();
    }
    w.units
        .iter()
        .filter(|&&u| {
            u.category == "vehicle"
                && bays.iter().any(|&(base, dx, dy)| {
                    (0..dx).contains(&(u.pos.0 - base.0)) && (0..dy).contains(&(u.pos.1 - base.1))
                })
                && {
                    let s = book.profile(u);
                    // Deployed yards and their mobile forms have a separate
                    // production handoff. Ignore aircraft and naval producers.
                    !s.naval && !s.air && !s.aircraft && book.yard_for(u.code).is_none()
                }
        })
        .map(|u| u.id)
        .collect()
}

pub struct Frame<'a> {
    pub unloading: BTreeSet<&'a str>,
    pub units: BTreeMap<Actor, Object<'a>>,
    pub previous: BTreeMap<Actor, (Cell, Option<i32>, i32)>,
    ids: BTreeMap<&'a str, Actor>,
    previous_max: u64,
    uncertain_arrivals: BTreeSet<Actor>,
    pub elapsed: u32,
}
impl<'a> Frame<'a> {
    /// Includes interchangeable slots as well as individual links.
    pub(crate) fn retained(&self, id: Actor) -> bool {
        id.0 <= self.previous_max && self.units.contains_key(&id)
    }

    /// A group may keep its mission. A member's order, reload or personal
    /// trajectory cannot be credited to an interchangeable replacement.
    pub(crate) fn slot_only(&self, id: Actor) -> bool {
        self.retained(id) && !self.previous.contains_key(&id)
    }

    /// An extra slot in a crowd need not identify the person who just arrived.
    pub(crate) fn fresh(&self, id: Actor) -> bool {
        id.0 > self.previous_max
            && !self.uncertain_arrivals.contains(&id)
            && self.units.contains_key(&id)
    }

    pub fn current(&self, o: Object) -> Option<Actor> {
        self.ids.get(o.id).copied().filter(|a| {
            self.get(*a)
                .is_some_and(|u| u.code == o.code && u.pos == o.pos)
        })
    }
    pub fn id(&self, o: Object) -> Actor {
        self.ids[o.id]
    }
    pub fn get(&self, id: Actor) -> Option<Object<'a>> {
        self.units.get(&id).copied()
    }
}
#[derive(Default, Clone, Copy)]
struct Closest {
    best: Option<(i32, usize)>,
    tie: bool,
}
impl Closest {
    fn offer(&mut self, d: i32, j: usize) {
        match self.best {
            Some((v, _)) if v < d => {}
            Some((v, _)) if v == d => self.tie = true,
            _ => {
                self.best = Some((d, j));
                self.tie = false;
            }
        }
    }
    fn unique(self) -> Option<usize> {
        self.best.map(|(_, j)| j).filter(|_| !self.tie)
    }
}
/// A same-type crowd can be larger than an entire local battle. Restrict
/// both passes by coordinate before considering identity, never by alias order.
const INDEX_AT: usize = 64;
fn index_peers(old: &[Seen], groups: &mut BTreeMap<&str, Vec<usize>>) {
    for entries in groups.values_mut().filter(|v| v.len() > INDEX_AT) {
        entries.sort_unstable_by_key(|&j| (old[j].pos.0, j));
    }
}

fn near_x<'a>(old: &[Seen], entries: &'a [usize], x: i32, bound: i32) -> &'a [usize] {
    if entries.len() <= INDEX_AT {
        return entries;
    }
    // Leave a full, excessively large type unmatched. Truncation can
    // create a spurious unique nearest neighbor for the reverse pass.
    if entries.len() > 1024 {
        return &[];
    }
    let first = entries.partition_point(|&j| old[j].pos.0 < x - bound);
    let end = entries.partition_point(|&j| old[j].pos.0 <= x + bound);
    &entries[first..end]
}
impl Registry {
    pub fn advance<'a>(&mut self, w: &World<'a>, book: &Book) -> Frame<'a> {
        let dt = w.frame.saturating_sub(self.at);
        // Plain JSON has stable aliases without events. Once an event stream
        // starts, a missing batch also breaks continuity for that step.
        let events = &w.view["identityEvents"];
        self.identity_stream |= !events.is_null();
        let consecutive = dt == 16
            && self
                .tick
                .is_some_and(|tick| tick.checked_add(1) == Some(w.tick))
            && (!self.identity_stream
                || (events[0]["kind"] == "interval" && events[0]["frame"] == self.at));
        let keys: Vec<_> = w
            .units
            .iter()
            .map(|u| {
                if self.stable_units {
                    own_key(u.id)
                } else {
                    None
                }
            })
            .collect();
        let mut known = BTreeMap::new();
        let survey = dt == 16 && !self.disable_motion && w.frame > self.at;
        let mut edges = motion::Edges::default();
        let mut back = vec![Closest::default(); w.units.len()];
        let mut next = vec![Closest::default(); self.old.len()];
        if dt <= 192 {
            let mut indices: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
            for (j, o) in self.old.iter().enumerate() {
                if let Some(key) = o.key {
                    if consecutive {
                        known.insert(key, j);
                    }
                } else {
                    indices.entry(&o.code).or_default().push(j);
                }
            }
            index_peers(&self.old, &mut indices);
            for (i, &o) in w.units.iter().enumerate() {
                if keys[i].is_some() {
                    continue;
                }
                let Some(peers) = indices.get(o.code) else {
                    continue;
                };

                // Observation coordinates are rounded cells. A diagonal two-cell
                // step has squared length eight even for an ordinary Rhino.
                let bound = (2 + (book.profile(o).speed * dt as i32 + 255) / 256).min(20);
                let rank = num(o.raw, "veterancy");
                for &j in near_x(&self.old, peers, o.pos.0, bound) {
                    let last = &self.old[j];
                    let dist = o.pos.d(last.pos);
                    if dist > bound * bound
                        || (dt > 96 && dist != 0)
                        || rank.is_some_and(|r| r < last.rank)
                    {
                        continue;
                    }
                    // Public HP buckets disambiguate two neighboring vehicles
                    // crossing a file. Identical tracks at equal cost still break.
                    let hp = last
                        .hp
                        .zip(o.hp)
                        .map_or(0, |(a, b)| (a - b).abs().min(60) / 5);
                    if survey {
                        edges.observe(&self.old, w, i, j, dist);
                    }
                    let score = dist * 8 + hp;
                    back[i].offer(score, j);
                    next[j].offer(score, i);
                }
            }
        }
        // Resolve high-confidence stationary peers first. One second
        // mutual pass can then recover the vehicle driving past them.
        // Require identical health and rank in that pass. Avoid carrying
        // orders across a disappearance or ambiguous motion.
        let mut assigned: Vec<_> = back
            .iter()
            .enumerate()
            .map(|(i, b)| b.unique().filter(|&j| next[j].unique() == Some(i)))
            .collect();
        if dt > 0
            && dt <= 32
            && keys
                .iter()
                .zip(&assigned)
                .any(|(k, a)| k.is_none() && a.is_none())
        {
            let mut used = vec![false; self.old.len()];
            for &j in assigned.iter().flatten() {
                used[j] = true;
            }
            let mut pending = BTreeMap::<&str, Vec<usize>>::new();
            for (j, old) in self.old.iter().enumerate() {
                if old.key.is_none() && !used[j] && old.hp.is_some() {
                    pending.entry(&old.code).or_default().push(j);
                }
            }
            back.fill(Closest::default());
            next.fill(Closest::default());
            index_peers(&self.old, &mut pending);
            for (i, &o) in w.units.iter().enumerate() {
                if keys[i].is_some() || assigned[i].is_some() {
                    continue;
                }
                let Some(js) = pending.get(o.code) else {
                    continue;
                };
                let rank = num(o.raw, "veterancy").unwrap_or_default();
                for &j in near_x(&self.old, js, o.pos.0, 3) {
                    let old = &self.old[j];
                    let d = old.pos.d(o.pos);
                    if old.rank == rank && o.hp == old.hp && d <= 9 {
                        back[i].offer(d, j);
                        next[j].offer(d, i);
                    }
                }
            }
            for (i, cell) in assigned.iter_mut().enumerate() {
                if cell.is_none() {
                    *cell = back[i].unique().filter(|&j| next[j].unique() == Some(i));
                }
            }
        }
        let mut slots = vec![false; w.units.len()];
        self.matching = edges.solve(w, &self.old, &mut assigned, &mut slots);
        // A missing key, replacement or clock gap must never fall back to a
        // similarly positioned peer, even when both have identical health.
        for (i, key) in keys.iter().enumerate() {
            if let Some(key) = key {
                assigned[i] = known
                    .get(key)
                    .copied()
                    .filter(|&j| self.old[j].code == w.units[i].code);
            }
        }
        let mut result = Frame {
            unloading: unloading(w, book),
            units: BTreeMap::new(),
            previous: BTreeMap::new(),
            ids: BTreeMap::new(),
            previous_max: self.next,
            uncertain_arrivals: BTreeSet::new(),
            elapsed: dt,
        };
        let mut seen = Vec::new();
        for (i, &o) in w.units.iter().enumerate() {
            let actor = if let Some(j) = assigned[i] {
                let s = &self.old[j];
                if !slots[i] {
                    result.previous.insert(s.actor, (s.pos, s.hp, s.rank));
                }
                s.actor
            } else {
                self.next += 1;
                let id = Actor(self.next);
                if slots[i] {
                    result.uncertain_arrivals.insert(id);
                }
                id
            };
            let rank = num(o.raw, "veterancy").unwrap_or(0);
            result.ids.insert(o.id, actor);
            result.units.insert(actor, o);
            seen.push(Seen {
                actor,
                key: keys[i],
                code: o.code.to_owned(),
                pos: o.pos,
                hp: o.hp,
                delta: assigned[i]
                    .filter(|_| survey && !slots[i])
                    .map(|j| self.old[j].pos)
                    .filter(|p| p.d(o.pos) <= 9)
                    .map(|p| Cell(o.pos.0 - p.0, o.pos.1 - p.1)),
                rank,
            });
        }
        self.old = seen;
        self.tick = Some(w.tick);
        self.at = w.frame;
        result
    }
}
