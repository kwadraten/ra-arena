//! Estimate which directions remain useful after the next expansion.
//! Atlas starts are hypotheses until a player-associated contact is observed.
use crate::{
    atlas::Field,
    combat::Turn,
    investment::Investment,
    navigation::{
        access::{self, Access, bearing},
        corridors::{Network, distances},
    },
    rules::Kind,
    world::*,
};
use ares_strategy::position::{Approach, Position, Rating, assess};
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

const FIELDS: usize = 96;
#[derive(Default, Clone, Debug)]
pub struct Picture {
    pub rivals: usize,
    pub located: usize,
    pub approaches: usize,
    pub occupied: usize,
    pub prepared: usize,
    pub ratings: BTreeMap<Cell, Site>,
    pub approaches_to_guard: Vec<(Cell, Cell)>,
    /// (mining district, lane sample on the enemy side of that district).
    pub forward_arc: Vec<(Cell, Cell)>,
}
#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub rating: Rating,
    pub access: Access,
    pub next: u8,
    pub home_distance: u32,
    pub direction: i32,
    pub crossing: Option<Cell>,
}
impl Picture {
    pub fn expansion(&self, p: Cell, value: i64) -> i64 {
        self.ratings
            .get(&p)
            .map_or(value, |s| s.rating.adjust(value))
    }
    pub fn control(&self, p: Cell, value: i64) -> i64 {
        self.ratings.get(&p).map_or(value, |s| {
            value.saturating_mul(i64::from(s.rating.control)) / 100
        })
    }
    pub fn diagnostic(&self) -> Value {
        let mut sites = self.ratings.iter().collect::<Vec<_>>();
        sites.sort_by_key(|(p, s)| (Reverse(s.rating.settle), **p));
        json!({"rivals":self.rivals,"located":self.located,"possibleStarts":self.approaches,
          "knownStarts":self.occupied,"topography":self.prepared,"sites":self.ratings.len(),
          "approach":sites.iter().take(6).map(|(p,s)|json!({"field":[p.0,p.1],"direction":s.direction,"crossing":s.crossing.map(|q|[q.0,q.1])})).collect::<Vec<_>>(),
          "guardPosts":self.approaches_to_guard.iter().map(|(_,p)|[p.0,p.1]).collect::<Vec<_>>(),
          "forwardArc":self.forward_arc.iter().map(|(f,p)|[f.0,f.1,p.0,p.1]).collect::<Vec<_>>(),
          "leaders":sites.iter().take(6).map(|(p,s)|json!([p.0,p.1,s.rating.settle,s.rating.control,
            s.rating.exposure,s.rating.share,s.access.edge,s.access.avenues,s.next,s.home_distance])).collect::<Vec<_>>()})
    }
}

#[derive(Default)]
pub struct Survey {
    home: Option<Cell>,
    fields: Vec<Field>,
    local: Vec<Access>,
    cache: BTreeMap<Cell, Vec<Option<u32>>>,
    allies: BTreeSet<String>,
    ally_seats: BTreeMap<String, Cell>,
    previous: Option<(u32, Roster, Cell)>,
    last: Rc<Picture>,
    /// Atlas revision behind `fields`, `local` and `cache`.
    revision: u32,
}

type Roster = Vec<(String, Option<Cell>)>;
// Expansion is a multiplier on the net return of an economically viable
// project. Pressure from the closest rival wins over a distant opportunity.
fn direction(home: Cell, site: Cell, foes: &[Cell], network: &Network) -> (i32, Option<Cell>) {
    let Some(&enemy) = foes.iter().min_by_key(|q| home.d(**q)) else {
        return (0, None);
    };
    let gap = home.d(enemy).isqrt();
    let travel = home.d(site).isqrt().max(1);
    let clearance = foes.iter().map(|q| site.d(*q).isqrt()).min().unwrap();
    let advance = (gap - clearance) * 100 / travel;
    if gap < 44 || clearance < 20 {
        return (
            (-advance * 38 / 100 - (20 - clearance).max(0) * 3).clamp(-68, 35),
            None,
        );
    }
    if advance < 35 || travel < 10 || clearance + 6 < travel {
        return (0, None);
    }
    let crossing = network
        .lanes
        .iter()
        .filter(|l| {
            l.cells.first().is_some_and(|q| q.d(home) <= 100)
                && l.cells.last().is_some_and(|q| q.d(enemy) <= 196)
        })
        .filter_map(|l| l.cells.get(l.nearest(site)).copied())
        .filter(|q| q.d(site) <= 12 * 12)
        .min_by_key(|q| q.d(site));
    let room = (gap - 44).min(32);
    (
        room * (advance.clamp(0, 100) / 5 + if crossing.is_some() { 22 } else { 0 }) / 32,
        crossing,
    )
}
#[cfg(test)]
mod tests;
impl Survey {
    fn roster(&mut self, t: &Turn) -> Roster {
        let w = t.w;
        // The public roster does not by itself expose team IDs. Remember
        // owners of friendly telemetry even if their units leave this view.
        for obj in list(w.view, "allies") {
            let name = text(obj, "owner");
            if !name.is_empty() && self.allies.len() < 16 {
                self.allies.insert(name.to_owned());
                if (t.book.kind(text(obj, "type")) == Kind::ConYard
                    || t.book.base_unit(text(obj, "type")))
                    && let Some(p) = Cell::at(obj)
                {
                    self.ally_seats.entry(name.to_owned()).or_insert(p);
                }
            }
        }
        let rows = list(w.view, "players");
        let mut rivals = BTreeMap::new();
        for p in rows.iter().take(16) {
            let name = text(p, "name");
            if p["own"] == false
                && p["defeated"] != true
                && !name.is_empty()
                && !self.allies.contains(name)
            {
                rivals.insert(name.to_owned(), None);
            }
        }
        if rows.is_empty() {
            for name in t
                .intel
                .knowledge
                .enemies
                .keys()
                .filter(|n| !n.is_empty())
                .take(8)
            {
                rivals.insert(name.clone(), None);
            }
        }
        for (name, anchor) in &mut rivals {
            *anchor = t.intel.knowledge.enemies.get(name).and_then(|e| e.capital);
            if anchor.is_some() {
                continue;
            }
            // Use a recently seen industrial cluster if the yard is hidden.
            // A scout, stolen oil well, or neutral never fixes a starting seat.
            *anchor = t
                .intel
                .knowledge
                .contacts
                .iter()
                .filter(|c| {
                    c.fixed
                        && c.owner == *name
                        && c.quality >= 60
                        && matches!(t.book.kind(&c.code), Kind::Factory | Kind::Refinery)
                })
                .max_by_key(|c| (c.quality, c.seen, c.value))
                .map(|c| c.cell);
        }
        rivals.into_iter().collect()
    }
    fn prepare(&mut self, t: &Turn, roster: &Roster, home: Cell) {
        let g = t.map;
        if self.revision != g.atlas.revision {
            // A live survey found or exhausted a deposit. The original seat
            // stays fixed, everything indexed by a field is rebuilt.
            self.revision = g.atlas.revision;
            self.fields.clear();
            self.local.clear();
            self.cache.clear();
            self.previous = None;
        }
        if self.home.is_none() || self.fields.is_empty() {
            self.home.get_or_insert(home);
            self.fields = g
                .atlas
                .fields
                .iter()
                .filter(|f| f.cells >= 3)
                .copied()
                .collect();
            self.fields
                .sort_by_key(|f| (home.d(f.pos), Reverse(f.cells), f.pos));
            self.fields.dedup_by_key(|f| f.pos);
            if self.fields.len() > FIELDS {
                self.fields[FIELDS / 2..]
                    .sort_by_key(|f| (Reverse(f.cells + 3 * f.gems), home.d(f.pos), f.pos));
                self.fields.truncate(FIELDS);
            }
        }
        for f in self.fields.iter().skip(self.local.len()).take(6) {
            self.local.push(access::survey(g, f.pos));
        }
        let origins = std::iter::once(home)
            .chain(roster.iter().filter_map(|r| r.1))
            .chain(g.atlas.starts.iter().copied());
        for p in origins {
            if self.cache.contains_key(&p) || self.cache.len() >= 24 {
                continue;
            }
            let points = self.fields.iter().map(|f| f.pos).collect::<Vec<_>>();
            self.cache.insert(p, distances(g, &[p], &points));
            // One field-distance flood at a time, independent of CPU speed.
            if g.has_terrain() {
                break;
            }
        }
    }
    fn travel(&self, start: Cell, i: usize) -> Option<u32> {
        self.cache.get(&start).map_or_else(
            || Some((start.d(self.fields[i].pos) as u32).isqrt() * 10),
            |paths| paths[i],
        )
    }

    pub fn update(&mut self, t: &Turn, market: &Investment, network: &Network) -> Rc<Picture> {
        let roster = self.roster(t);
        let w = t.w;
        let g = t.map;
        let home = w
            .bases
            .iter()
            .filter(|b| t.book.kind(b.code) == Kind::ConYard)
            .min_by_key(|b| b.pos.d(w.home))
            .map_or(w.home, |b| b.pos);
        if g.atlas.fields.is_empty()
            || !t.policy.knobs.on("directions")
            || !t.policy.knobs.on("map-budget")
        {
            return Rc::new(Picture {
                rivals: roster.len(),
                located: roster.iter().filter(|x| x.1.is_some()).count(),
                ..Default::default()
            });
        }
        let before = (self.local.len(), self.cache.len());
        self.prepare(t, &roster, home);
        if before == (self.local.len(), self.cache.len())
            && self.previous.as_ref().is_some_and(|(f, r, p)| {
                w.frame.saturating_sub(*f) < 128 && r == &roster && *p == home
            })
        {
            return self.last.clone();
        }
        let mut open = g.atlas.starts.clone();
        let mut remove_seat = |anchor: Cell| {
            if let Some((i, &p)) = open.iter().enumerate().min_by_key(|(_, p)| p.d(anchor))
                && p.d(anchor) <= 400
            {
                open.remove(i);
            }
        };
        remove_seat(self.home.unwrap_or(home));
        for &p in self.ally_seats.values() {
            remove_seat(p);
        }
        let anchors = roster.iter().filter_map(|r| r.1).collect::<Vec<_>>();
        for &a in &anchors {
            remove_seat(a);
        }
        let occupied = g.atlas.starts.len().saturating_sub(open.len());
        let unknown = roster.len().saturating_sub(anchors.len());
        if t.policy.knobs.on("scouting") && w.frame > 128 {
            let candidates = open
                .iter()
                .copied()
                .filter(|&p| {
                    !g.visible(p)
                        || t.intel
                            .targets
                            .iter()
                            .any(|e| e.enemy && e.stats.building && p.d(e.center()) <= 100)
                })
                .collect::<Vec<_>>();
            if candidates.len() >= unknown {
                open = candidates;
            }
        }
        let mut result = Picture {
            rivals: roster.len(),
            located: anchors.len(),
            approaches: open.len(),
            occupied,
            prepared: self.local.len(),
            ..Default::default()
        };
        // A post on the friendly side of an entrance can be held without
        // authorizing the column to enter a defended base.
        for lane in &network.lanes {
            if let Some(entry) = lane.entry
                && let Some(&target) = lane.cells.last()
                && anchors.iter().any(|q| q.d(target) < 196)
                && let Some(post) = lane.cells[..=lane.nearest(entry)]
                    .iter()
                    .rev()
                    .copied()
                    .find(|p| p.d(target) >= 25 * 25 && p.d(entry) >= 16 && p.d(home) > 100)
            {
                result.approaches_to_guard.push((target, post));
            }
        }
        let cannon_code = crate::knowledge::siege_code();
        let cannon = t.book.get(cannon_code, "building", 0, None);
        let push = t.policy.knobs.on("outpost")
            && cannon.cost_known
            && cannon.primary.ground
            && cannon.primary.base > 0
            && w.surplus.is_some_and(|p| p + cannon.power >= 0)
            && w.offers.iter().any(|o| {
                o["type"] == cannon_code
                    && (o["kind"] == "place"
                        || o["kind"] == "produce"
                            && w.cash.is_some_and(|m| m >= cannon.price + 500))
            });
        let live = |f: Field| {
            market
                .remaining(f.pos)
                .map_or(f.cells, |r| r.0.clamp(0, f.cells))
        };
        let active = self.fields.iter().copied().map(live).collect::<Vec<_>>();
        let posts = w
            .bases
            .iter()
            .filter(|o| {
                matches!(
                    t.book.kind(o.code),
                    Kind::ConYard | Kind::Refinery | Kind::Factory
                )
            })
            .map(|o| o.pos)
            .take(24)
            .collect::<Vec<_>>();
        for (i, f) in self.fields.iter().enumerate() {
            if active[i] == 0 {
                continue;
            }
            let Some(d) = self.travel(home, i) else {
                continue;
            };
            let access = self.local.get(i).copied().unwrap_or(Access {
                rays: 255,
                ..Default::default()
            });
            let approach = |p: Cell| Approach {
                distance: self.travel(p, i),
                bearing: access.towards(bearing(f.pos, p)),
            };
            let known = anchors.iter().copied().map(approach).collect::<Vec<_>>();
            let unclaimed = open.iter().copied().map(approach).collect::<Vec<_>>();
            let mut ways = 0u8;
            let mut supply = 0i32;
            for (j, q) in self.fields.iter().enumerate() {
                let r = f.pos.d(q.pos);
                if !(81..=1024).contains(&r)
                    || active[j] < 5
                    || home.d(q.pos) < 144
                    || home.d(q.pos) + 64 < home.d(f.pos)
                    || self.travel(home, j).is_none()
                {
                    continue;
                }
                let angle = bearing(f.pos, q.pos);
                if !access.directs(angle) {
                    continue;
                }
                ways |= 1 << angle;
                supply +=
                    (active[j].min(72) + q.gems.min(active[j]).min(36)) * 16 / (r.isqrt() + 8);
            }
            let options = ways.count_ones() as u8;
            let support = posts
                .iter()
                .map(|p| (100 - (f.pos.d(*p).isqrt() - 12).abs() * 4).clamp(0, 100))
                .max()
                .unwrap_or(0) as u8;
            let p = Position {
                distance: d,
                options,
                edge: access.edge,
                avenues: access.avenues,
                supply: supply.clamp(0, 100) as u8,
                support,
            };
            let mut rating = assess(p, &known, &unclaimed, unknown);
            let (mut direction, crossing) = direction(home, f.pos, &anchors, network);
            if direction > 0
                && let Some(cross) = crossing
            {
                // Sample the actual bend ahead of the field. A second tower
                // over the same crossing is less useful than covering the next leg.
                for lane in &network.lanes {
                    let i = lane.nearest(cross);
                    if lane.cells[i].d(cross) > 16 {
                        continue;
                    }
                    if let Some(&q) = lane.cells[i..]
                        .iter()
                        .find(|p| p.d(cross) >= 100 && p.d(home) > cross.d(home))
                    {
                        result.forward_arc.push((f.pos, q));
                    }
                }
            }
            if push
                && direction >= 0
                && t.intel.targets.iter().any(|e| {
                    if !e.enemy || !e.stats.building {
                        return false;
                    }
                    let h = cannon.hit(&e.stats);
                    let range = crate::strategic::point(f.pos)
                        .distance(crate::strategic::point(e.center()));
                    h.damage > 0 && (h.min..=h.range + 6 * ares_search::SCALE).contains(&range)
                })
            {
                direction += 24;
            }
            rating.settle = (rating.settle + direction).clamp(20, 190);
            rating.control = (rating.control + direction.max(0)).clamp(40, 190);
            if t.intel.knowledge.hazards.iter().any(|h| h.contains(f.pos)) {
                rating.settle = rating.settle.min(65);
            }
            result.ratings.insert(
                f.pos,
                Site {
                    rating,
                    access,
                    next: options,
                    home_distance: d,
                    direction,
                    crossing,
                },
            );
        }
        self.previous = Some((w.frame, roster, home));
        self.last = Rc::new(result);
        self.last.clone()
    }
}
