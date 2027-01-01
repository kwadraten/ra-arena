//! Recon for a seat with shroud. The live roster is still view::Track's
//! responsibility. Forgotten contacts can only contribute area avoidance.
use super::*;
use crate::nav::dist;
use view::at;
mod coast;
mod route;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
struct Zone {
    radius: i32,
    until: u32,
}

struct Scout {
    key: (u32, u32),
    pos: Pos,
    route: Option<route::Route>,
    prior: Option<Pos>,
    yard: Option<u32>,
    arrived: Option<u32>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Travel {
    #[default]
    Land,
    Air,
    Sea,
}

#[derive(Default)]
pub(super) struct Recon {
    scout: Option<Scout>,
    zones: BTreeMap<Pos, Zone>,
    domain: Travel,
    surveyed: route::Survey,
    naval_war: bool,
    avoid: BTreeMap<Pos, Zone>,
    next: u32,
    air_until: u32,
    losses: u32,
    phase: &'static str,
}

fn unit(country: i32, travel: Travel) -> &'static str {
    match (country, travel) {
        (0..=4, Travel::Land) => "ADOG",
        (5..=8, Travel::Land) => "DOG",
        (_, Travel::Land) => "INIT",
        (0..=4, Travel::Air) => "JUMPJET",
        (5..=8, Travel::Air) => "SCHP",
        (_, Travel::Air) => "DISK",
        (0..=4, Travel::Sea) => "DEST",
        (5..=8, Travel::Sea) => "SUB",
        (_, Travel::Sea) => "BSUB",
    }
}

fn air_only(w: &World, map: &PublicMap, home: Pos, target: Option<Pos>) -> bool {
    if let Some(p) = target {
        return w.arena_ground_link(home, p) == Some(false);
    }
    // On non-ladder layouts, an ambiguous start is not evidence of water.
    let mut others = map.starts.iter().filter(|&&p| p != home).peekable();
    others.peek().is_some() && others.all(|&p| w.arena_ground_link(home, p) == Some(false))
}

impl Recon {
    fn hazards(&mut self, t: &Terrain, snap: &Snap, u: &Object, enemy: u32) {
        let f = snap.s.current_frame;
        self.zones.retain(|p, z| f < z.until && !t.visible(*p));
        self.avoid.retain(|_, z| f < z.until);
        for e in snap
            .s
            .objects
            .iter()
            .filter(|e| e.pointer_house == enemy && e.on_map && !e.in_limbo && e.health > 0)
        {
            let tower = e.object_type == 6;
            let reach = snap.w.arena_reach(e, u);
            // Give a newly observed base a perimeter even before its
            // defenders come into sight. Respect the scout's air/land armor.
            let radius = match (tower, reach) {
                (true, r) => (r.unwrap_or_default() + 4).max(7),
                (false, Some(r)) => (r + 4).max(6),
                (false, None) => continue,
            }
            .min(40);
            let until = f.saturating_add(if tower { 3600 } else { 240 });
            let zone = self.zones.entry(at(e)).or_insert(Zone { radius, until });
            zone.radius = zone.radius.max(radius);
            zone.until = zone.until.max(until);
        }
    }

    pub(super) fn step(
        &mut self,
        snap: &Snap,
        brain: &Brain,
        track: &view::Track,
        map: &PublicMap,
        io: &output::Io,
    ) -> Option<ScoutTask> {
        let t = io.terrain;
        let f = snap.s.current_frame;
        if let Some(mode) = io.d["matchInfo"]["mode"]["id"].as_str() {
            self.naval_war = mode.eq_ignore_ascii_case("navalwar");
        }
        let us = snap.s.houses.iter().find(|h| h.self_ == OWN)?;
        let duel = snap.duel?;
        let &home = track.starts.get(&OWN)?;
        let (covered, total) = t.coverage();
        let yard = coast::pending(io);
        if (covered >= total && yard.is_none())
            || !io.d["exploredTerrain"].is_array()
            || snap
                .s
                .houses
                .iter()
                .any(|h| h.self_ == duel.enemy && h.defeated)
        {
            self.phase = "complete";
            self.scout = None;
            return None;
        }
        // Once a flyer has taken over the inaccessible pockets, let it
        // finish even if the initial ground-to-air retry timer elapses.
        let flying = self.scout.as_ref().is_some_and(|s| {
            snap.index.get(&s.key.0).is_some_and(|o| {
                o.unique_id == s.key.1 && o.pointer_house == OWN && o.movement_domain == 3
            })
        });
        let country = us.type_array_index;
        let air_unit = unit(country, Travel::Air);
        let wants_air = flying || f < self.air_until || air_only(snap.w, map, home, duel.base);
        let air_ready = flying
            || io.can_produce(air_unit)
            || snap.s.objects.iter().any(|o| {
                o.pointer_house == OWN && o.on_map && o.health > 0 && snap.w.name(o) == air_unit
            });
        // Naval War disables the usual air scouts. A live production grant
        // or an existing unit also supports maps with custom overrides.
        let domain = if yard.is_some() && !air_ready {
            Travel::Land
        } else if !wants_air && yard.is_none() {
            Travel::Land
        } else if air_ready
            || (!self.naval_war && snap.w.arena_tech_allows(air_unit, snap.s.tech_level))
        {
            Travel::Air
        } else {
            Travel::Sea
        };
        let reg = unit(country, domain);
        if let Some(prev) = &self.scout {
            let (ptr, uid) = prev.key;
            if snap
                .index
                .get(&ptr)
                .is_none_or(|o| o.unique_id != uid || o.pointer_house != OWN)
            {
                // Do not feed replacements into the same ambush. This is an
                // avoidance hint, never a synthetic enemy in the unit table.
                self.losses += 1;
                self.avoid.insert(
                    prev.pos,
                    Zone {
                        radius: 10,
                        until: f + 1800,
                    },
                );
                self.next = f + if self.domain != Travel::Land {
                    1800
                } else {
                    240 * self.losses.min(5)
                };
                self.scout = None;
            }
        }
        if self.domain != domain {
            self.zones.clear();
            self.surveyed = route::Survey::default();
            self.domain = domain;
            self.scout = None;
            self.next = 0;
        }
        self.phase = "cooldown";
        if f < self.next {
            return None;
        }
        let active = self.scout.as_ref().map(|s| s.key);
        let mut present = false;
        let actor = snap
            .s
            .objects
            .iter()
            .filter(|o| o.pointer_house == OWN && snap.w.name(o) == reg && o.health > 0)
            .inspect(|_| present = true)
            .filter(|o| {
                brain.scout_available(snap, o)
                    && io
                        .seen
                        .raw
                        .get(&o.pointer_self)
                        .is_some_and(|r| output::cap(r, "march"))
            })
            .min_by_key(|o| {
                (
                    Some((o.pointer_self, o.unique_id)) != active,
                    o.pointer_self,
                )
            });
        let Some(u) = actor else {
            self.scout = None;
            self.phase = "waiting";
            if !present && io.can_produce(reg) {
                self.phase = "request";
                return Some(ScoutTask::Request(reg));
            }
            return None;
        };
        let here = at(u);
        let key = (u.pointer_self, u.unique_id);
        if active != Some(key) || self.scout.as_ref().is_some_and(|s| s.yard != yard) {
            self.scout = Some(Scout {
                key,
                pos: here,
                route: None,
                prior: None,
                yard,
                arrived: None,
            });
        }
        self.hazards(t, snap, u, duel.enemy);
        let scout = self.scout.as_mut()?;
        let prior = track
            .base
            .unconfirmed()
            .filter(|&p| yard.is_none() && t.unexplored(p));
        let previous = scout.pos;
        scout.pos = here;
        if let Some(ty) = yard {
            // The entire foundation must be in sight at placement time.
            // Stay on station for the handoff. If this overlook still does
            // not reveal an accepted site, inspect a different stretch.
            let posted = scout
                .route
                .as_ref()
                .is_some_and(|r| !r.evade && here == r.post);
            if posted && !io.has_site(ty) && f.saturating_sub(*scout.arrived.get_or_insert(f)) >= 96
            {
                self.avoid.insert(
                    here,
                    Zone {
                        radius: 1,
                        until: f + 480,
                    },
                );
                scout.route = None;
                scout.arrived = None;
            }
        }
        if scout.route.as_ref().is_some_and(|r| {
            here != r.waypoint && io.movement.is_some_and(|m| m.motionless(u, r.waypoint, f))
        }) {
            if let Some(r) = scout.route.take() {
                self.avoid.insert(
                    r.waypoint,
                    Zone {
                        radius: 2,
                        until: f + 480,
                    },
                );
            }
        }
        let safe = |p: Pos| {
            self.zones
                .iter()
                .chain(&self.avoid)
                .all(|(&c, z)| dist(p, c) > z.radius * z.radius)
        };
        let sight = snap.w.arena_sight(u);
        self.surveyed.visit(here, sight);
        // An old march remains live until it is superseded. Do not let
        // normal command deduplication delay a turn away from new contact.
        let interrupt = scout.prior.is_some() && prior.is_none()
            || !safe(here)
            || scout.route.as_ref().is_some_and(|r| {
                !route::straight(here, r.waypoint, |a, b| {
                    safe(b) && route::step(t, here, a, b, domain)
                })
            });
        // A flyer can overshoot the planned escape point before the next
        // observation. Never turn it back toward an obsolete escape waypoint.
        let replan = interrupt
            || scout.prior != prior
            || scout.route.as_ref().is_none_or(|r| {
                r.evade
                    || if yard.is_some() {
                        here == r.waypoint && here != r.post
                    } else {
                        dist(here, r.waypoint) <= 4
                    }
            });
        if replan {
            let mut danger = self.zones.clone();
            for (&p, &zone) in &self.avoid {
                danger
                    .entry(p)
                    .and_modify(|z| z.radius = z.radius.max(zone.radius))
                    .or_insert(zone);
            }
            let posts;
            let goal = if !safe(here) {
                // Preserve the *direction* of an escape when equal exits
                // trade places. The old destination may already be behind us.
                let heading = scout
                    .route
                    .as_ref()
                    .filter(|r| r.evade)
                    .map_or((0, 0), |r| {
                        (r.waypoint.0 - previous.0, r.waypoint.1 - previous.1)
                    });
                route::Goal::Escape(heading)
            } else if let Some(ty) = yard {
                posts = coast::posts(brain, snap, io, ty, sight);
                route::Goal::Shore(&posts)
            } else {
                self.surveyed.explore(prior)
            };
            scout.route = route::find(t, map, here, domain, sight, goal, &danger);
            scout.prior = prior;
            scout.arrived = None;
        }
        let Some(r) = &scout.route else {
            // Islands, dead ends and defended pockets can leave blind cells.
            // Retry later rather than reporting full coverage or rushing in.
            self.phase = "blocked";
            if domain == Travel::Land && yard.is_none() {
                self.air_until = f + 1800;
            }
            self.next = f + 128;
            self.scout = None;
            return None;
        };
        self.phase = if r.evade {
            "evade"
        } else if yard.is_some() {
            "coast"
        } else if prior.is_some() {
            "locate"
        } else {
            "sweep"
        };
        Some(ScoutTask::Move {
            actor: key.0,
            serial: key.1,
            goal: r.waypoint,
            urgent: r.evade || interrupt,
        })
    }

    pub(super) fn diagnostic(&self, snap: &Snap, io: &output::Io) -> Value {
        let (covered, total) = io.terrain.coverage();
        let active = self.scout.as_ref();
        let reg = match snap.scout {
            Some(ScoutTask::Request(id)) => Some(id),
            Some(ScoutTask::Move { actor, .. }) => snap.index.get(&actor).map(|u| snap.w.name(u)),
            None => None,
        };
        let r = active.and_then(|s| s.route.as_ref());
        json!({"phase":self.phase,"type":reg,"alias":active.and_then(|s|io.seen.alias(s.key.0)),
            "at":active.map(|s|s.pos),"waypoint":r.map(|r|r.waypoint),
            "post":r.map(|r|r.post),"covered":covered,"total":total,"lost":self.losses,
            "domain":format!("{:?}",self.domain),"navalWar":self.naval_war})
    }
}
