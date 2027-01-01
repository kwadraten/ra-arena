//! Separate lifecycles for occupiable houses, vehicle bunkers, and mobile cover.
use crate::{
    combat::{Activity, Turn},
    economy::*,
    execute::{Intent, Plan},
    rules::{Role, Stats},
    strategic::point,
    world::*,
};
use buro_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Default)]
pub struct Shelters {
    controllers_seen: bool,
    sites: BTreeMap<Cell, Post>,
    attempts: BTreeMap<Actor, Transfer>,
    pub shelters: u32,
    pub returns: u32,
}
struct Post {
    code: String,
    since: u32,
    count: i32,
    first_occupied: Option<u32>,
    last_danger: u32,
    unload: Option<u32>,
    locked: bool,
    footprint: (i32, i32),
    delay: u32,
    gun: Option<Stats>,
    crew: Option<String>,
}
struct Transfer {
    to: Cell,
    until: u32,
    issued: Option<u32>,
    stats: Stats,
    code: String,
    tank: bool,
}

// A tank still overlapping the footprint after an exit can advertise
// Enter and fail this particular interaction. Another vehicle outside
// the foundation can still enter. A delayed request must pass this test
// again on the frame where it is actually submitted.
fn overlaps(pos: Cell, base: Cell, footprint: (i32, i32)) -> bool {
    (0..footprint.0).contains(&(pos.0 - base.0)) && (0..footprint.1).contains(&(pos.1 - base.1))
}

fn present(turn: &Turn, b: Object, s: Stats) -> Option<i32> {
    if s.bunker {
        return Some(i32::from(turn.w.actions(b).any(|a| a["kind"] == "unload")));
    }
    num(b.raw, "occupants").filter(|&n| n >= 0 && n <= s.capacity)
}
/// Soldiers inside own structures. They are not on the unit list any more.
pub(crate) fn crew(t: &Turn) -> usize {
    if !t.policy.knobs.on("rush-bunkers") {
        return 0;
    }
    t.w.bases
        .iter()
        .filter(|b| t.book.profile(**b).can_occupy)
        .filter_map(|b| num(b.raw, "occupants"))
        .map(|n| n.clamp(0, 16) as usize)
        .sum()
}

/// The same status gate serves reserve planning and local cover. A silent
/// post can be used again on a subsequent observation, without a timer.
fn operational(t: &Turn, b: Object) -> Option<Stats> {
    let s = t.book.profile(b);
    if t.policy.knobs.on("post-cover")
        && (b.hp == Some(0)
            || b.raw["underConstruction"] == true
            || b.raw["online"] == false
            || s.powered && t.w.surplus.is_none_or(|v| v < 0))
    {
        return None;
    }
    Some(s)
}

/// Include powered mind control in the strategic reserve, without
/// treating it as a normal weapon in a local damage exchange.
pub(crate) fn reserve(t: &Turn, b: Object) -> Option<Stats> {
    let s = operational(t, b)?;
    if !t.policy.knobs.on("post-cover") {
        return (!s.powered || t.w.surplus.is_some_and(|p| p >= 0)).then_some(s);
    }
    if s.control_slots > 0 {
        Some(s)
    } else {
        battery(t, b, s)
    }
}

/// The firepower of a structure as it stands. A battle bunker shoots through
/// its crew, so an empty one is only a wall.
pub(crate) fn armed(t: &Turn, b: Object) -> Option<Stats> {
    battery(t, b, operational(t, b)?)
}

fn battery(t: &Turn, b: Object, s: Stats) -> Option<Stats> {
    if s.primary.base > 0 && s.primary.range > 0 {
        return Some(s);
    }
    if !t.policy.knobs.on("rush-bunkers") || !s.can_occupy || !s.occupy_fire {
        return None;
    }
    let n = num(b.raw, "occupants").filter(|&n| n > 0 && n <= s.capacity)?;
    let known = crate::knowledge::BASIC_INFANTRY_CODES
        .iter()
        .filter(|c| t.w.count(&[**c]) > 0)
        .map(|c| {
            t.book
                .shelter
                .manned(s, t.book.get(c, "infantry", 0, None), n)
        })
        .find(|s| s.primary.base > 0 && s.primary.range > 0);
    // The last man entering drops off the mobile list. Keep the real
    // occupancy, using the common hidden-uniform estimate as a fallback.
    let gun = known.unwrap_or_else(|| crate::strategic::crew_estimate(t.book, s, n));
    (gun.primary.base > 0 && gun.primary.range > 0).then_some(gun)
}

/// How many people wait inside before anybody comes. A flood leaves no time
/// to fill the house once it is there.
fn watch(rush: bool, capacity: i32) -> i32 {
    if rush { capacity.max(2) } else { 2 }
}

/// Fewer visitors than this are scouts. They do not call the crowd that is
/// about to leave for the rival into the houses.
pub(crate) const VISITORS: usize = 6;

/// Whether the house keeps its usual two guards although enemies are near.
fn spared(gathering: bool, visitors: usize) -> bool {
    gathering && visitors < VISITORS
}

fn exposure(turn: &Turn, p: Cell, s: Stats, horizon: i32) -> i32 {
    turn.intel
        .targets
        .iter()
        .filter(|t| t.enemy)
        .map(|t| {
            let h = t.stats.hit(&s);
            let d = point(p).distance(point(t.center()));
            if h.damage == 0 || d > h.range + t.stats.speed * horizon {
                return 0;
            }
            h.damage.min(10000) * (1 + horizon / h.reload.max(1))
        })
        .sum::<i32>()
}
impl Shelters {
    fn update<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = t.w;
        let frame = w.frame;
        let mut seen = BTreeSet::new();
        for &b in w
            .bases
            .iter()
            .chain(w.targets.values().filter(|o| !w.enemy(o.id)))
        {
            let s = t.book.profile(b);
            if (!s.can_occupy && !s.bunker) || b.category != "building" {
                continue;
            }
            let neutral = w.targets.contains_key(b.id);
            if neutral && s.bunker {
                continue;
            }
            let Some(n) = (if neutral {
                num(b.raw, "capacity").map(|_| 0)
            } else {
                present(t, b, s)
            }) else {
                continue;
            };
            seen.insert(b.pos);
            let post = self.sites.entry(b.pos).or_insert_with(|| Post {
                code: b.code.to_owned(),
                since: frame,
                count: 0,
                first_occupied: None,
                last_danger: frame,
                unload: None,
                locked: false,
                footprint: s.footprint,
                delay: 0,
                gun: None,
                crew: None,
            });
            if post.code != b.code {
                post.locked = true;
                continue;
            }
            let danger = t
                .intel
                .targets
                .iter()
                .any(|x| x.enemy && x.danger > 0 && x.center().d(b.pos) <= 169);
            if danger {
                post.last_danger = frame;
            }
            if n > post.count {
                post.first_occupied.get_or_insert(frame);
                for _ in 0..n - post.count {
                    let admitted = self
                        .attempts
                        .iter()
                        .filter(|(_, m)| m.to == b.pos && m.issued.is_some())
                        .min_by_key(|(id, m)| (t.ids.get(**id).is_some(), m.issued))
                        .map(|(&k, _)| k);
                    if let Some(id) = admitted
                        && let Some(m) = self.attempts.remove(&id)
                    {
                        post.gun = Some(m.stats);
                        post.crew = Some(m.code);
                        self.shelters += 1;
                        tasks.verified += 1;
                        tasks.events.push(if s.bunker {
                            "tank_sheltered"
                        } else {
                            "garrison_added"
                        });
                    }
                }
            } else if n < post.count && s.bunker {
                if let Some(at) = post.unload
                    && frame - at <= 160
                    && w.units
                        .iter()
                        .any(|o| post.crew.as_deref() == Some(o.code) && o.pos.d(b.pos) <= 25)
                {
                    self.returns += 1;
                    tasks.verified += 1;
                    tasks.events.push("bunker_return_nearby");
                } else {
                    tasks.interrupted += 1;
                    tasks.events.push("bunker_empty");
                }
                post.first_occupied = None;
                post.delay = frame + 256;
                post.unload = None;
                post.gun = None;
                post.locked = false;
            }
            post.count = n;
            if n == 0 {
                continue;
            }
            if let Some(crew) = post.gun {
                tasks
                    .positions
                    .insert(b.pos, t.book.shelter.manned(s, crew, n));
            }
            if !s.bunker {
                continue;
            }
            let risk = exposure(t, b.pos, s, 64);
            let time = frame.saturating_sub(post.first_occupied.unwrap_or(frame));
            let about_to_fall = b.hp.is_some_and(|p| p <= 35) || risk >= s.hp(b);
            let ready = frame.saturating_sub(post.last_danger) >= 144 && time >= 128;
            let out_of_range = time > 384
                && t.intel
                    .targets
                    .iter()
                    .filter(|x| x.enemy && x.danger > 0)
                    .all(|x| x.center().d(b.pos) > 100);
            if (about_to_fall || ready || out_of_range)
                && post.unload.is_none_or(|at| frame - at >= 96)
                && let Some(a) = w.actions(b).find(|a| a["kind"] == "unload")
            {
                out.push((248, Intent::Offered(a)));
                tasks.events.push("bunker_release_order");
            }
        }
        self.sites.retain(|p, _| seen.contains(p));
        self.attempts.retain(|&id, m| {
            let valid = self.sites.get(&m.to).is_some_and(|p| {
                p.delay <= frame
                    && (!m.tank
                        || m.issued.is_some()
                        || t.ids
                            .get(id)
                            .is_some_and(|u| !overlaps(u.pos, m.to, p.footprint)))
            }) && frame < m.until
                && (t.ids.get(id).is_some() || m.issued.is_some_and(|f| frame - f <= 80));
            if !valid {
                if m.tank
                    && m.issued.is_some()
                    && let Some(site) = self.sites.get_mut(&m.to)
                {
                    site.locked = true;
                }
                tasks.interrupted += 1;
                tasks.events.push("cover_interrupted");
            }
            valid
        });
    }
    pub fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        risks: &BTreeSet<Actor>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        self.update(t, tasks, out);
        let w = t.w;
        self.controllers_seen |= w
            .units
            .iter()
            .chain(&w.bases)
            .any(|&o| t.book.profile(o).primary.effect == crate::rules::Effect::Control);
        let mut slots: BTreeMap<_, i32> = BTreeMap::new();
        for m in self.attempts.values() {
            *slots.entry(m.to).or_default() += 1;
        }
        for &b in w
            .bases
            .iter()
            .chain(w.targets.values().filter(|o| !w.enemy(o.id)))
        {
            let Some(site) = self.sites.get(&b.pos) else {
                continue;
            };
            let s = t.book.profile(b);
            let n = site.count + slots.get(&b.pos).copied().unwrap_or(0);
            let protected = b.hp.is_some_and(|v| v > t.book.building_red + 5 && v > 45)
                && t.map.visible(b.pos)
                && t.map.atlas.inside(b.pos);
            if site.locked
                || !protected
                || site.delay > w.frame
                || s.bunker && (n != 0 || w.frame - site.since < 192)
                || !s.bunker
                    && (!s.occupy_fire
                        || n >= s.capacity
                        || num(b.raw, "capacity").is_none_or(|c| n >= c))
            {
                continue;
            }
            let neutral = w.targets.contains_key(b.id);
            if neutral && (w.frame < 300 || n > 0 || !s.can_occupy) {
                continue;
            }
            let visitors = t
                .intel
                .targets
                .iter()
                .filter(|x| x.enemy && x.center().d(b.pos) < 169 && x.danger > 0)
                .count();
            let engaged = visitors > 0;
            let spared =
                t.policy.knobs.on("lean-garrison") && spared(tasks.gathering(t) > 0, visitors);
            if neutral && !engaged && w.home.d(b.pos) > 169 {
                continue;
            }
            let choice = t
                .ids
                .units
                .iter()
                .filter_map(|(&id, &u)| {
                    if tasks.occupied.contains(&id)
                        || self.attempts.contains_key(&id)
                        || risks.contains(&id)
                        || u.pos.d(b.pos) > 144
                    {
                        return None;
                    }
                    let a = t.book.profile(u);
                    if s.bunker {
                        if !u.can("enter")
                            || !a.bunker_fit
                            || overlaps(u.pos, b.pos, s.footprint)
                            || u.category != "vehicle"
                            || t.book.has_role(u.code, Role::Miner)
                            || a.primary.suicide
                            || a.gunner && t.w.actions(u).any(|x| x["kind"] == "unload")
                            || u.pos.d(b.pos) > 64
                        {
                            return None;
                        }
                        let threatened = exposure(t, u.pos, a, 64);
                        if threatened == 0 && !engaged || exposure(t, b.pos, s, 64) >= s.hp(b) {
                            return None;
                        }
                        if a.veteran == 0
                            && u.hp.unwrap_or(100) > 65
                            && threatened * 3 < a.hp(u)
                            && w.count(TANK) < 2
                        {
                            return None;
                        }
                    } else {
                        if !a.occupier
                            || !u.can("garrison")
                            || u.category != "infantry"
                            || a.veteran > 0 && !engaged
                        {
                            return None;
                        }
                        // The projected owner and garrison capability also occur on controlled infantry.
                        // Never infer origin just from an alias, a uniform or a captured barracks.
                        if self.controllers_seen
                            && !(crate::knowledge::contains_code(
                                crate::knowledge::CodeSet::Init,
                                u.code,
                            ) && w.count(&[crate::knowledge::yard_links_for(
                                crate::knowledge::Faction::Yuri,
                            )
                            .yard])
                                > 0
                                && !t.intel.targets.iter().any(|x| {
                                    x.enemy
                                        && crate::knowledge::contains_code(
                                            crate::knowledge::CodeSet::Init,
                                            x.object.code,
                                        )
                                }))
                        {
                            return None;
                        }
                        if neutral && n > 0 {
                            return None;
                        }
                        let rush = !neutral
                            && t.policy.knobs.on("rush-bunkers")
                            && crate::campaign::rushing(t);
                        if (!engaged || spared) && n >= watch(rush, s.capacity) {
                            return None;
                        }
                    }
                    let covered = t.book.shelter.manned(s, a, n + 1);
                    let gain = t
                        .intel
                        .targets
                        .iter()
                        .filter(|x| x.enemy && x.center().d(b.pos) < 100)
                        .map(|x| {
                            let h = covered.hit(&x.stats);
                            h.damage * 100 / h.reload.max(1)
                        })
                        .max()
                        .unwrap_or(0);
                    let priority = i64::from(crate::valuation::strength(
                        a,
                        (105 - u.hp.unwrap_or(100)).clamp(1, 100),
                    )) + 1000 * i64::from(a.veteran)
                        + i64::from(gain)
                        - i64::from(u.pos.d(b.pos));
                    Some((priority, id, u, a))
                })
                .max_by_key(|x| x.0);
            if let Some((_, id, o, stats)) = choice {
                self.attempts.insert(
                    id,
                    Transfer {
                        to: b.pos,
                        until: w.frame + 480,
                        issued: None,
                        stats,
                        code: o.code.to_owned(),
                        tank: s.bunker,
                    },
                );
                tasks.opportunities += 1;
                tasks.events.push(if s.bunker {
                    "tank_cover_claim"
                } else {
                    "garrison_claim"
                });
            }
        }

        for (&id, m) in &self.attempts {
            let Some(o) = t.ids.get(id) else {
                continue;
            };
            if !tasks.occupied.insert(id) || m.issued.is_some() {
                continue;
            }
            let Some(&b) = w
                .bases
                .iter()
                .chain(w.targets.values().filter(|o| !w.enemy(o.id)))
                .find(|o| o.pos == m.to)
            else {
                continue;
            };
            if !t.map.visible(b.pos) || b.hp.unwrap_or(0) <= t.book.building_red + 5 {
                continue;
            }
            let k = if m.tank { "enter" } else { "garrison" };
            out.push((229, Intent::Interact(o, k, b)));
        }
    }
    pub fn submitted(&mut self, t: &Turn, orders: &[String]) {
        let w = t.w;
        for (&id, m) in &mut self.attempts {
            if let Some(u) = t.ids.get(id)
                && orders.iter().any(|o| {
                    o.starts_with("r:")
                        && matches!(o.split(':').nth(2), Some("enter") | Some("garrison"))
                        && o.split(':').nth(3) == Some(u.id)
                })
            {
                m.issued = Some(w.frame);
            }
        }
        for &b in &w.bases {
            if let Some(post) = self.sites.get_mut(&b.pos)
                && w.actions(b)
                    .any(|a| a["kind"] == "unload" && orders.iter().any(|s| a["id"] == *s))
            {
                post.unload = Some(w.frame);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_scouts_do_not_hold_the_crowd_at_home() {
        assert!(spared(true, 3));
        assert!(!spared(true, VISITORS), "an attack");
        assert!(!spared(false, 3), "nobody is about to leave");
    }

    #[test]
    fn a_rush_finds_the_bunker_full() {
        assert_eq!(watch(true, 5), 5);
        assert_eq!(watch(false, 5), 2);
        assert_eq!(watch(true, 0), 2);
    }
}
