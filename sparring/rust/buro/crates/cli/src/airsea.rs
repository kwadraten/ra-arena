//! Public commands only. A sortie does not establish damage or docking.
//! A salvo groups current attack offers. Old aliases never become new targets.
use crate::{
    campaign::{Country, Opening},
    combat::{Activity, Turn},
    economy::TANK,
    execute::{Intent, Plan, blow},
    geography::Geography,
    params::P,
    rules::{Kind, Stats},
    strategic::Target,
    world::{Cell, Object, text},
};
use buro_tasks::Actor;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

mod airspace;
mod basin;
mod beach;
mod blackout;
mod blockade;
mod bombard;
mod boomer;
mod column;
mod cover;
mod decks;
mod disks;
mod ferry;
mod finale;
mod fuse;
mod ground;
pub(crate) mod landing;
mod naval;
pub(crate) mod outing;
mod pack;
mod soviet;
mod spot;
mod strand;
mod survey;

pub(crate) mod swimmers;
#[cfg(test)]
mod tests;
mod wing;
pub(crate) use airspace::Airspace;
pub(crate) use beach::{incoming as incoming_landing, shore_guard};
pub(crate) use cover::hazardous_air_route;
pub(crate) use ferry::entry_beach;
pub(crate) use wing::urgent;

const DECK: &[&str] = crate::knowledge::DECK_CODES;
const PORT: &[&str] = crate::knowledge::PORT_CODES;
const PLANES: &[&str] = crate::knowledge::PLANE_CODES;
pub(crate) const TRANSPORT: &[&str] = crate::knowledge::TRANSPORT_CODES;
pub(crate) const AIR_TRANSPORT: &[&str] = crate::knowledge::AIR_TRANSPORT_CODES;
const FLEET: &[&str] = crate::knowledge::FLEET_CODES;
const AA: &[&str] = crate::knowledge::ANTI_AIR_CODES;
const AIR_RAID: &[&str] = crate::knowledge::AIR_RAID_CODES;
const AIR_THREAT: &[&str] = crate::knowledge::AIR_THREAT_CODES;
const ESCORT: &[&str] = crate::knowledge::SEA_ESCORT_CODES;
const SCREEN: &[&str] = crate::knowledge::SEA_SCREEN_CODES;
/// Enemy ships that a gun on land or on a hovering tank can hit.
pub(crate) const HULLS: &[&str] = &["DEST", "AEGIS", "HYD", "DRED", "CARRIER"];
/// Ships that shell a base from beyond the sight of its guns. One of them alone
/// burns every house within six thousand frames.
pub(crate) const BESIEGERS: &[&str] = &["DRED", "CARRIER"];
/// Cells around an own building from which such a ship fires, and a little more
/// so that the answer is already on its way.
const BARRAGE: i32 = 28;

/// Whether this enemy ship is about to shell a building or does so already.
fn besieges(t: &Turn, code: &str, at: Cell) -> bool {
    t.policy.knobs.on("siege-first")
        && BESIEGERS.contains(&code)
        && t.w.bases.iter().any(|b| b.pos.d(at) <= BARRAGE * BARRAGE)
}
const CAPITAL: &[&str] = crate::knowledge::SEA_CAPITAL_CODES;
const WARSHIPS: &[&str] = crate::knowledge::SEA_WARSHIPS_CODES;
/// Tanks that Korea has before it starts to collect planes. With one tank in
/// place of four it won the same twelve games a little later.
const EARLY: usize = 4;
/// Cash with which the next plane of a wing is begun.
const DOWN: i32 = 300;
const SORTIE: &[&str] = crate::knowledge::SEA_SORTIE_CODES;
const HEAVY_AIR: &[&str] = crate::knowledge::HEAVY_AIR_CODES;
pub(crate) const FERRY_ARMOR: &[&str] = crate::knowledge::FERRY_ARMOR_CODES;
pub(crate) const FERRY_SUPPORT: &[&str] = crate::knowledge::FERRY_SUPPORT_CODES;

pub(crate) fn water(map: &Geography, p: Cell) -> bool {
    map.surface(p).is_some_and(|(flags, _, land)| {
        flags & (8 | 16 | 32) == 0
            && match land {
                Some(k) => k == 2,
                None => map.has_terrain() && flags & 4 != 0,
            }
    })
}

// Reject isolated puddles and narrow strips. A yard still needs a legal placement.
fn coast_radius(map: &Geography, center: Cell, radius: i32) -> bool {
    let mut seen = BTreeSet::new();
    for dx in -radius..=radius {
        for dy in -radius..=radius {
            let start = Cell(center.0 + dx, center.1 + dy);
            if !water(map, start) || !seen.insert(start) {
                continue;
            }
            let mut queue = VecDeque::from([start]);
            let mut count = 0;
            let mut wide = false;
            while let Some(Cell(x, y)) = queue.pop_front() {
                count += 1;
                wide |= (-1..=1).all(|i| (-1..=1).all(|j| water(map, Cell(x + i, y + j))));
                if count >= 32 && wide {
                    return true;
                }
                if seen.len() >= 256 {
                    return false;
                }
                for next in [
                    Cell(x + 1, y),
                    Cell(x - 1, y),
                    Cell(x, y - 1),
                    Cell(x, y + 1),
                ] {
                    if water(map, next) && seen.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
        }
    }
    false
}

pub(crate) fn explored_air_frontiers(
    t: &Turn,
    from: Cell,
    visited: &BTreeSet<(i32, i32)>,
) -> Vec<Cell> {
    let w = t.w;
    let home = w.home;
    let mut pts: Vec<Cell> = t
        .map
        .atlas
        .starts
        .iter()
        .copied()
        .chain(t.map.atlas.opposite)
        .filter(|&p| {
            p.d(home) > 256 && t.map.atlas.inside(p) && t.map.in_playfield(p) && !t.map.visible(p)
        })
        .collect();
    // Without an atlas, only fly to cells ALREADY confirmed inside the map playfield by
    // exploredTerrain that sit on the shroud frontier (never blind offsets outside the diamond).
    let mut best_by_sector: [Option<(i32, Cell)>; 8] = [None; 8];
    for dy in (-104..=104_i32).step_by(2) {
        for dx in (-104..=104_i32).step_by(2) {
            let c = Cell(home.0 + dx, home.1 + dy);
            if c.d(from) < 36
                || !t.map.in_playfield(c)
                || visited.contains(&(c.0.div_euclid(8), c.1.div_euclid(8)))
            {
                continue;
            }
            if !t.map.surface(c).is_some_and(|(_, _, land)| land.is_some()) {
                continue;
            }
            let touches_shroud = [(2, 0), (-2, 0), (0, 2), (0, -2)].iter().any(|&(ox, oy)| {
                let n = Cell(c.0 + ox, c.1 + oy);
                t.map.surface(n).is_some_and(|(_, _, land)| land.is_none())
                    && !w.bases.iter().any(|b| b.pos.d(n) <= 64)
                    && !w.units.iter().any(|u| u.pos.d(n) <= 64)
            });
            if !touches_shroud {
                continue;
            }
            let sec = ((usize::from(dx >= 0)) << 2)
                | ((usize::from(dy >= 0)) << 1)
                | usize::from(dx.abs() >= dy.abs());
            let score = c.d(home) + if water(t.map, c) { 400 } else { 0 };
            if best_by_sector[sec].is_none_or(|b| score > b.0) {
                best_by_sector[sec] = Some((score, c));
            }
        }
    }
    let rot = ((w.frame / 320) as usize) % 8;
    for k in 0..8 {
        if let Some((_, c)) = best_by_sector[(rot + k) % 8] {
            pts.push(c);
        }
    }
    pts.dedup();
    pts
}

pub(crate) fn has_coast(t: &Turn) -> bool {
    let radius = if t.policy.knobs.on("amphibious") {
        14
    } else {
        7
    };
    if t.w.bases.is_empty() {
        return coast_radius(t.map, t.w.home, radius);
    }
    t.w.bases.iter().any(|b| coast_radius(t.map, b.pos, radius))
        || coast_radius(t.map, t.w.home, radius)
}

fn air_defence(s: Stats) -> i32 {
    [s.primary, s.secondary, s.deployed]
        .into_iter()
        .filter(|a| a.air && a.base > 0)
        .map(|a| a.range.div_euclid(256).clamp(1, 24) + 1)
        .max()
        .unwrap_or_default()
}

fn enemy_air(t: &Turn) -> bool {
    t.intel.targets.iter().any(|e| {
        e.enemy
            && (e.stats.air
                || e.object.category == "aircraft"
                || AIR_THREAT.contains(&e.object.code))
    })
}

/// The slip has a better use than an empty lift. Only a short, funded
/// wait may also reserve cash through the ordinary production scheduler.
struct ScreenBudget {
    saving: Option<&'static str>,
}

fn screen_budget(t: &Turn, oils: usize, cash: i32) -> Option<ScreenBudget> {
    let w = t.w;
    let guards = w.count(SCREEN);
    let engineer = |code| t.book.has_role(code, crate::rules::Role::Engineer);
    if oils == 0
        || guards >= 2
        || w.units.iter().any(|u| u.hp != Some(0) && engineer(u.code))
        || crate::world::list(w.view, "production")
            .iter()
            .any(|q| q["category"] == "naval" || engineer(text(q, "type")))
    {
        return None;
    }
    // Both choices must be real alternatives at this dock. Leave a
    // survey or recovery alone if the screen has no legal producer.
    let offer = |&code: &&'static str| {
        let s = t.book.get(code, "naval", 0, None);
        (s.cost_known
            && s.price > 0
            && w.surplus.is_some_and(|p| p.saturating_add(s.power) >= 0)
            && w.offers
                .iter()
                .any(|a| a["kind"] == "produce" && a["category"] == "naval" && a["type"] == code))
        .then_some((code, s))
    };
    let (_, lift) = TRANSPORT
        .iter()
        .filter_map(offer)
        .min_by_key(|(_, s)| s.price)?;
    let (code, ship) = SCREEN.iter().find_map(offer)?;
    if cash < lift.price || cash >= lift.price.saturating_add(ship.price) {
        return None;
    }
    let cycle = t
        .book
        .duration(ship, 1)?
        .clamp(1, crate::macro_budget::HORIZON as i32);
    let near = |p: Cell| {
        p.d(w.home) <= BARRAGE * BARRAGE
            || w.bases
                .iter()
                .any(|b| PORT.contains(&b.code) && b.pos.d(p) <= BARRAGE * BARRAGE)
    };
    if (oils > 1 || guards != 0)
        && !t.intel.targets.iter().any(|e| {
            e.enemy && e.object.hp != Some(0) && FLEET.contains(&e.object.code) && near(e.center())
        })
        && !t.intel.knowledge.contacts.iter().any(|c| {
            !c.fixed
                && c.health > 0
                && FLEET.contains(&c.code.as_str())
                && w.frame.saturating_sub(c.seen) < cycle as u32
                && near(c.cell)
        })
    {
        return None;
    }
    if !t.map.atlas.islets.is_empty()
        && crate::economy::harbour::calm(t)
        && outing::target(t).is_some()
    {
        return None;
    }
    let mut income = 0_i64;
    for &b in &w.bases {
        if t.book.kind(b.code) == Kind::Oil
            && b.hp != Some(0)
            && b.raw["online"] != false
            && b.raw["underConstruction"] != true
        {
            let s = t.book.profile(b);
            if s.income > 0 && s.frequency > 0 {
                income += i64::from(cycle / s.frequency) * i64::from(s.income);
            }
        }
    }
    let gap = ship.price - cash;
    (income > 0).then_some(ScreenBudget {
        saving: (gap > 0 && i64::from(gap) <= income).then_some(code),
    })
}

pub(crate) fn needs(t: &Turn, space: &Airspace) -> Vec<(u8, &'static str)> {
    let w = t.w;
    let mut result = vec![];
    let cash = w.cash.unwrap_or_default().max(0);
    let reserve = t.policy.knobs.get(P::NavalReserve);
    let count = |set: &[&str]| w.count(set);
    let offered = |code: &str| {
        w.offers
            .iter()
            .any(|o| o["kind"] == "produce" && o["type"] == code)
    };
    let mw = t.policy.megawealth();
    let island = t.intel.directive.opening == Opening::Island
        || t.policy.mode == crate::options::MatchMode::NavalWar;
    let cut_off = t.policy.knobs.on("amphibious") && t.intel.directive.operation.cut_off();
    let maritime = t.policy.maritime();
    let island_air = island || (maritime && cut_off);
    let effective_reserve = if mw {
        0
    } else if maritime && island_air {
        reserve.min(400)
    } else {
        reserve
    };
    let mut ask = |priority, types: &[&'static str]| {
        if let Some(&code) = types.iter().find(|&&c| {
            if !t.book.known(c) || !offered(c) || !space.admits(c) {
                return false;
            }
            let s = t.book.get(c, "", 0, None);
            s.cost_known
                && s.price > 0
                && cash >= s.price.saturating_add(effective_reserve)
                && w.surplus.is_some_and(|p| p.saturating_add(s.power) >= 0)
        }) {
            result.push((priority, code));
        }
    };
    let min_cash = effective_reserve;
    if (w.count_codes(t.book.codes_of_kind(Kind::Refinery)) == 0 && !mw)
        || cash < min_cash
        || w.surplus.is_none_or(|x| x < 0)
    {
        return result;
    }
    let sky = enemy_air(t);
    if sky && count(AA) < 2 {
        ask(234, AA);
    }
    let own_oils = w.count_codes(t.book.codes_of_kind(Kind::Oil));
    let rocketeer_mode =
        maritime && t.policy.knobs.on("island-rocketeer") && (island_air || (mw && own_oils < 2));
    let korea = t.intel.directive.country == Country::Korea || Country::read(w) == Country::Korea;
    let sea = t
        .intel
        .targets
        .iter()
        .any(|e| e.enemy && e.stats.naval && !e.stats.building);
    let emergency = t.intel.targets.iter().any(|e| {
        e.enemy
            && e.center().d(w.home) <= 81
            && !e.stats.air
            && !e.stats.naval
            && e.stats.primary.base > 0
    });
    if emergency && count(TANK) < 2 {
        return result;
    }
    let airport = count(DECK);
    let mut eagles = None;
    let defended = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && air_defence(e.stats) > 0)
        .count();
    let siege = t.policy.knobs.on("siege-shift")
        && (t.intel.directive.operation.siege_pressure() || t.intel.directive.development.stalled);
    let max_aa = if island_air || korea || siege { 5 } else { 3 };
    if rocketeer_mode {
        if airport == 0 {
            ask(236, DECK);
        }
        let jj = count(&["JUMPJET"]);
        if jj < 2 {
            ask(235, &["JUMPJET"]);
        } else if jj < 4 && defended < max_aa {
            ask(227, &["JUMPJET"]);
        }
    }
    if (island_air || korea || siege || count(TANK) >= 2) && defended < max_aa {
        if airport == 0 {
            ask(
                if island_air || korea || siege {
                    230
                } else {
                    211
                },
                DECK,
            );
        } else {
            let docks = w
                .bases
                .iter()
                .filter(|o| DECK.contains(&o.code))
                .map(|b| t.book.profile(*b).docks.clamp(0, 32) as usize)
                .sum::<usize>()
                .min(8);
            if count(PLANES) < docks
                && (count(TANK) >= 1 || island_air)
                && (!rocketeer_mode || count(&["JUMPJET"]) >= 2 || !offered("JUMPJET"))
            {
                ask(
                    if korea || island_air || siege {
                        232
                    } else {
                        215
                    },
                    if korea { &["BEAG"] } else { &["ORCA"] },
                );
            }
        }
        if (island_air || siege || t.intel.directive.change)
            && count(AIR_RAID) < if siege { 3 } else { 2 }
        {
            ask(if siege { 228 } else { 218 }, AIR_RAID);
        }
    }
    // The way of the wing is checked gun by gun, so a crowd of rockets on the
    // other side of the base does not ground it.
    if airport > 0
        && (defended < max_aa || !korea)
        && count(TANK) >= EARLY
        && w.count_codes(t.book.codes_of_kind(Kind::Refinery)) > 1
    {
        let pads = (w.bases.iter())
            .filter(|o| DECK.contains(&o.code))
            .map(|b| t.book.profile(*b).docks.clamp(0, 32) as usize)
            .sum::<usize>()
            .min(8);
        eagles = wing::shopping(t, korea, count(PLANES), pads);
    }
    let neutral_oil = w
        .targets
        .values()
        .any(|e| !w.enemy(e.id) && t.book.kind(e.code) == Kind::Oil);
    let first_lift = outing::first_lift(t);
    let generic = !crate::campaign::island::directs_fleet(t)
        && (island || cut_off || sea || (mw && has_coast(t)));
    let fleet_cap = if (island || cut_off) && t.policy.knobs.on("amphibious") {
        10
    } else {
        6
    };
    let lift = generic
        && t.policy.knobs.on("amphibious")
        && (island || cut_off || mw)
        && count(PORT) > 0
        && count(FLEET) < fleet_cap
        && count(TRANSPORT) < 2
        && !first_lift
        && count(WARSHIPS) + count(TRANSPORT) < fleet_cap;
    let screen = if mw && lift && !neutral_oil {
        screen_budget(t, own_oils, cash)
    } else {
        None
    };
    if maritime
        && t.policy.knobs.on("amphibious")
        && (island || cut_off || mw)
        && (neutral_oil || (mw && own_oils < 4))
        && !first_lift
        && screen.is_none()
        && count(AIR_TRANSPORT) < 1
        && AIR_TRANSPORT.iter().any(|c| offered(c))
    {
        ask(233, AIR_TRANSPORT);
    }
    let eng_codes: &[&str] = &["ENGINEER", "SENGINEER", "YENGINEER"];
    if mw
        && own_oils < 6
        && count(eng_codes) < 2
        && (neutral_oil
            || count(AIR_TRANSPORT) > 0
            || count(TRANSPORT) > 0
            || AIR_TRANSPORT.iter().any(|c| offered(c))
            || TRANSPORT.iter().any(|c| offered(c)))
    {
        ask(238, eng_codes);
    }
    if generic {
        if count(PORT) == 0 && PORT.iter().any(|c| offered(c)) && has_coast(t) {
            ask(if sea { 231 } else { 225 }, PORT);
        } else if count(PORT) > 0 && count(FLEET) < fleet_cap {
            if lift && screen.is_none() {
                let tr_prio = if maritime
                    && (mw || neutral_oil)
                    && count(TRANSPORT) == 0
                    && count(AIR_TRANSPORT) == 0
                {
                    233
                } else {
                    227
                };
                ask(tr_prio, TRANSPORT);
            }
            if !maritime {
                if sky && count(ESCORT) == 0 {
                    ask(233, ESCORT);
                }
                if sea || count(SCREEN) < 2 {
                    ask(224, SCREEN);
                }
                if (island || cut_off) && count(SCREEN) >= 1 && count(CAPITAL) < 2 {
                    ask(228, CAPITAL);
                }
            } else {
                if sky && count(ESCORT) < 2 {
                    ask(233, ESCORT);
                }
                let need_tech = (island || cut_off)
                    && count(SCREEN) >= 1
                    && count(&["GATECH", "NATECH", "YATECH"]) == 0
                    && ["GATECH", "NATECH", "YATECH"].iter().any(|c| offered(c));
                if need_tech {
                    ask(235, &["GATECH", "NATECH", "YATECH"]);
                }
                if (island || cut_off) && count(SCREEN) >= 1 && count(CAPITAL) < 4 {
                    ask(236, CAPITAL);
                }
                let screen_cap = if need_tech { 2 } else { 3 };
                if (sea && count(SCREEN) < 4) || count(SCREEN) < screen_cap {
                    ask(224, SCREEN);
                }
            }
        }
    }
    if let Some(code) = screen.and_then(|s| s.saving) {
        // A nomination does not authorize spending future income. The
        // cash-only scheduler releases the order only at the full quote.
        result.push((224, code));
    }
    // A plane is paid while it is built. Whoever waits for the whole price in
    // cash never gets one, because the tanks take the money first.
    if let Some(code) = eagles.filter(|&c| offered(c) && cash >= DOWN) {
        result.push((232, code));
    }
    result.sort_unstable_by_key(|r| std::cmp::Reverse(r.0));
    let mut unique = BTreeSet::new();
    result.retain(|&(_, c)| unique.insert(c));
    result
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Plane,
    Air,
    Ship,
}

fn role(o: Object, s: Stats) -> Option<Role> {
    if s.seats != 0 || s.speed <= 0 || s.primary.suicide {
        return None;
    }
    if PLANES.contains(&o.code) && o.category == "aircraft" && s.aircraft && s.ammo > 0 {
        Some(Role::Plane)
    } else if FLEET.contains(&o.code) && s.naval && o.category == "naval" {
        Some(Role::Ship)
    } else if AIR_RAID.contains(&o.code) && s.air {
        Some(Role::Air)
    } else {
        None
    }
}

fn distance_to_path(p: Cell, a: Cell, b: Cell, r: i32) -> bool {
    let v = (b.0 - a.0, b.1 - a.1);
    let len = a.d(b).max(1);
    let q = ((p.0 - a.0) * v.0 + (p.1 - a.1) * v.1).clamp(0, len);
    let dx = i64::from(p.0 - a.0) * i64::from(len) - i64::from(q) * i64::from(v.0);
    let dy = i64::from(p.1 - a.1) * i64::from(len) - i64::from(q) * i64::from(v.1);
    dx * dx + dy * dy <= (i64::from(len) * i64::from(r)).pow(2)
}
pub(crate) fn aa_along_path(t: &Turn, from: Cell, to: Cell) -> usize {
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy)
        .filter(|e| {
            let r = air_defence(e.stats);
            r > 0 && distance_to_path(e.center(), from, to, r)
        })
        .count()
}
fn threatened(t: &Turn, from: Cell, to: Cell) -> bool {
    aa_along_path(t, from, to) > 0
}
fn coast_target(t: &Turn, p: Cell) -> bool {
    (-3..=3).any(|x| (-3..=3).any(|y| water(t.map, Cell(p.0 + x, p.1 + y))))
}

/// Economic harassment belongs to the ground raiders. A worker already
/// firing on this aircraft remains a legitimate self-defence target.
pub(crate) fn air_target(u: Object, s: Stats, e: Target) -> bool {
    !e.miner
        || e.object.pursues(u.id)
            && e.stats.hit(&s).damage > 0
            && crate::memory::in_striking_distance(u.pos, e.center(), e.stats)
}

fn strike(t: &Turn, o: Object, s: Stats, role: Role, e: Target) -> Option<i32> {
    if !e.enemy || !t.book.known(e.object.code) {
        return None;
    }
    let afloat = e.stats.naval || e.object.category == "naval";
    if role != Role::Ship {
        if !air_target(o, s, e) {
            return None;
        }
        let heavy = t.policy.knobs.on("siege-shift")
            && role == Role::Air
            && HEAVY_AIR.contains(&o.code)
            && o.hp.is_some_and(|h| h > 35);
        let limit = if heavy {
            t.policy.knobs.get(P::AirRaidAaTolerance).max(0) as usize
        } else {
            0
        };
        let guns = aa_along_path(t, o.pos, e.center());
        if guns > limit || guns > 0 && cover::lethal(t, o.pos, e.center(), &s, s.hp(o)) {
            return None;
        }
    } else {
        if !water(t.map, o.pos) || afloat && !water(t.map, e.center()) {
            return None;
        }
        let inland = !afloat && !e.stats.air;
        let launcher = CAPITAL.contains(&o.code);
        if inland && !(launcher || o.code == "DEST" && coast_target(t, e.center())) {
            return None;
        }
        if launcher && inland {
            let slot = if o.code == "BSUB" {
                s.secondary
            } else {
                s.primary
            };
            if slot.range > 0 && o.pos.d(e.center()) <= (slot.range / 256 + 1).pow(2) {
                // Proxy for a legal launcher order. The spawned unit is not controllable.
                return Some(1);
            }
            return None;
        }
    }
    let hit = s.hit(&e.stats);
    if hit.damage <= 0 || hit.suicide {
        return None;
    }
    if role == Role::Ship && o.pos.d(e.center()) > (hit.range / 256 + 2).pow(2) {
        return None;
    }
    Some(
        hit.damage
            .saturating_mul(i32::from(hit.burst.max(1)))
            .min(100000),
    )
}

#[derive(Clone, Copy)]
struct Pick<'a> {
    actor: Actor,
    order: Intent<'a>,
    unit: Object<'a>,
    role: Role,
    projected: i32,
    target: Target<'a>,
}

struct Mission {
    role: Role,
    at: u32,
    pos: Cell,
    code: String,
    owner: String,
    hp: Option<i32>,
    observed: bool,
    returning: bool,
}

#[derive(Default)]
pub struct AirSea {
    cover: cover::Cover,
    meeting: column::Meeting,
    boomer: boomer::Group,
    salvo: bombard::Salvo,
    spot: spot::Watch,
    ferry: ferry::Ferry,
    landing: landing::Landing,
    finale: finale::Finale,
    outing: outing::Outing,
    beach: beach::Beach,
    swimmers: swimmers::Swimmers,
    wing: wing::Wing,
    pack: pack::Pack,
    strand: strand::Strand,
    frame: Option<u32>,
    live: BTreeMap<Actor, Mission>,
    cool: BTreeMap<Actor, u32>,
    requests: Vec<(Actor, Mission)>,
    visited_blocks: BTreeSet<(i32, i32)>,
}

fn pad(t: &Turn, u: Object) -> Option<Cell> {
    t.w.bases
        .iter()
        .filter(|b| DECK.contains(&b.code) && t.book.profile(**b).docks > 0)
        .min_by_key(|b| u.pos.d(b.pos))
        .map(|b| b.pos)
}
/// One test covers the shore patrol, pack and generic fleet, including
/// accepted missions carried from the previous observation.
fn busy(id: Actor, u: Object, tasks: &Activity, out: &Plan) -> bool {
    !tasks.free_for_front(id)
        || tasks.riders.contains_key(&id)
        || out.iter().any(|(_, i)| match i {
            Intent::Offered(a) => text(a, "unit") == u.id || text(a, "target") == u.id,
            Intent::Route(o, ..) | Intent::Stance(o, ..) | Intent::Shell(o, _) => o.id == u.id,
            Intent::Interact(o, _, other) => o.id == u.id || other.id == u.id,
            Intent::Drop(..) => false,
        })
}

/// An earlier owner or an order already planned this step also vetoes a
/// continuing assignment. Looking only at the newly selected crew is too late.
fn available(id: Actor, u: Object, tasks: &Activity, out: &Plan) -> bool {
    !busy(id, u, tasks, out)
}

fn rebase(t: &Turn, m: &Mission, u: Object) -> Option<Cell> {
    match m.role {
        Role::Plane => pad(t, u),
        Role::Air => Some(t.w.home),
        Role::Ship => {
            t.w.bases
                .iter()
                .filter(|b| PORT.contains(&b.code))
                .min_by_key(|b| u.pos.d(b.pos))
                .map(|b| b.pos)
        }
    }
}

// Compare only a unique current contact in the same cell with the same public owner and type.
fn same(m: &Mission, o: Object) -> bool {
    m.pos == o.pos && m.code == o.code && m.owner == text(o.raw, "owner")
}
fn support(t: &Turn, p: Cell) -> bool {
    t.w.units
        .iter()
        .any(|o| TANK.contains(&o.code) && o.pos.d(p) <= 100 && o.hp.is_some_and(|h| h >= 40))
}

impl AirSea {
    /// Riflemen that the next landing has to reckon with.
    pub(crate) fn crowd(&self, now: u32) -> usize {
        self.landing.crowd(now)
    }

    /// Whether robots alone have failed on the other shore.
    pub(crate) fn repelled(&self) -> bool {
        self.landing.repelled()
    }

    pub(crate) fn shore(&self) -> Option<bool> {
        self.landing.open()
    }

    /// Whether another carrier would only lie in front of a closed strait.
    pub(crate) fn becalmed(&self) -> bool {
        self.pack.becalmed()
    }

    /// Since when only a few houses of the enemy are left.
    pub(crate) fn finale(&self) -> Option<u32> {
        self.finale.since
    }

    /// Derricks that no boat goes to at the moment.
    pub fn barred(&self, now: u32) -> Vec<Cell> {
        self.outing.barred(now)
    }

    /// A purchase needs a real boarding opportunity. The current owner
    /// and manifest can cancel last turn's request before the economy runs.
    pub(crate) fn oil_lift(
        &self,
        t: &Turn,
        tasks: &Activity,
        out: &Plan,
    ) -> Option<outing::OilLift> {
        if !t.policy.maritime()
            || !t.policy.knobs.on("specials")
            || !(1..=64).contains(&t.ids.elapsed)
            || self.frame != t.w.frame.checked_sub(t.ids.elapsed)
        {
            return None;
        }
        // A generic troop ferry has no reserved seat for the opening survey.
        self.outing.oil_lift(t, tasks, out).or_else(|| {
            if t.policy.megawealth() {
                None
            } else {
                self.ferry
                    .oil_lift(t, tasks, out)
                    .map(outing::OilLift::single)
            }
        })
    }

    /// Whether dolphins have a house of the enemy within reach.
    pub(crate) fn shells(&self) -> bool {
        self.pack.shells()
    }

    fn observe<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let now = t.w.frame;
        self.cool
            .retain(|id, until| now < *until && t.ids.get(*id).is_some());
        self.live.retain(|id, m| {
            let Some(u) = t.ids.get(*id) else {
                tasks.interrupted += 1;
                tasks.events.push("sortie_contact_lost");
                return false;
            };
            if busy(*id, u, tasks, out) {
                return false;
            }
            let age = now.saturating_sub(m.at);
            let mut seen = t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && same(m, e.object));
            let unique = seen.next().filter(|_| seen.next().is_none());
            if !m.observed
                && unique.is_some_and(|e| m.hp.zip(e.object.hp).is_some_and(|(old, new)| new < old))
            {
                m.observed = true;
                tasks.events.push("sortie_target_hp_down");
            }
            if m.role == Role::Air
                && column::recalling(t)
                && unique.is_none_or(|e| !self.cover.local_defence(t, u, *e))
            {
                tasks.interrupted += 1;
                tasks.events.push("air_column_recalled");
                return false;
            }
            let heavy_air =
                m.role == Role::Air && HEAVY_AIR.contains(&u.code) && u.hp.is_none_or(|hp| hp > 35);
            let threatened_now = m.role != Role::Ship
                && (self.cover.memory(t, u.pos, m.pos)
                    || if heavy_air {
                        let s = t.book.profile(u);
                        cover::lethal(t, u.pos, m.pos, &s, s.hp(u))
                    } else {
                        threatened(t, u.pos, m.pos)
                    });
            let urgent = u.hp.is_some_and(|hp| hp <= 35) || threatened_now;
            if m.role == Role::Air && unique.is_none() && !urgent {
                tasks.events.push("sortie_released");
                return false;
            }
            // A moving ship leaves its old cell. The current attack lock can
            // keep the torpedo order alive until its original expiry, but it
            // is not evidence of damage to the previous contact.
            let tracking = m.role == Role::Ship
                && matches!(u.code, "SUB" | "BSUB")
                && !m.returning
                && !m.owner.is_empty()
                && u.raw["mission"] == "Attack"
                && u.raw["targetInRange"] == true
                && t.intel.by_id(text(u.raw, "target")).is_some_and(|e| {
                    e.enemy
                        && e.stats.naval
                        && !e.stats.building
                        && e.object.hp != Some(0)
                        && e.object.code == m.code
                        && text(e.object.raw, "owner") == m.owner
                        && t.book.profile(u).hit(&e.stats).damage > 0
                });
            let retreat = urgent || unique.is_none() && !tracking;
            let end = if m.role == Role::Plane { 240 } else { 80 };
            if age >= end {
                self.cool.insert(*id, now.saturating_add(32));
                tasks.events.push("sortie_expired");
                tasks.interrupted += 1;
                return false;
            }
            if m.role == Role::Plane && age >= 48 && pad(t, u).is_some_and(|p| u.pos.d(p) <= 25) {
                // A plane may have remained on the ground. Neither a hit nor rearm is proven.
                self.cool.insert(*id, now.saturating_add(48));
                tasks.events.push("sortie_near_pad");
                return false;
            }
            if retreat && !m.returning {
                if let Some(home) = rebase(t, m, u).filter(|p| p.d(u.pos) > 25)
                    && let Some(a) =
                        t.w.actions(u)
                            .filter(|a| text(a, "kind") == "move")
                            .take(24)
                            .filter_map(|a| {
                                let p = Cell::at(a)?;
                                let safe = if m.role == Role::Ship {
                                    water(t.map, p)
                                } else {
                                    !threatened(t, p, p) && !self.cover.memory(t, u.pos, p)
                                };
                                (p.d(home) < u.pos.d(home)
                                    && t.map.visible(p)
                                    && safe
                                    && p.d(u.pos) <= 25)
                                    .then_some((p.d(home), a))
                            })
                            .min_by_key(|r| r.0)
                            .map(|r| r.1)
                    && t.w.limit > 0
                {
                    tasks.events.push("sortie_return_attempt");
                    out.push((190, Intent::Offered(a)));
                    self.requests.push((
                        *id,
                        Mission {
                            role: m.role,
                            at: now,
                            pos: Cell::at(a).unwrap(),
                            code: String::new(),
                            owner: String::new(),
                            hp: None,
                            observed: true,
                            returning: true,
                        },
                    ));
                    tasks.occupied.insert(*id);
                    return true;
                }
                if heavy_air && threatened_now {
                    self.cover.hold(t, u, out);
                    tasks.occupied.insert(*id);
                }
                self.cool.insert(*id, now.saturating_add(32));
                tasks.interrupted += 1;
                tasks.events.push("sortie_interrupted");
                return false;
            }
            if m.returning && (age >= 48 || u.pos == m.pos) {
                tasks.events.push(if u.pos == m.pos {
                    "sortie_return_offset"
                } else {
                    "sortie_return_expired"
                });
                self.cool.insert(*id, now.saturating_add(32));
                return false;
            }
            tasks.occupied.insert(*id);
            true
        });
    }

    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let island = t.intel.directive.opening == Opening::Island
            || t.policy.mode == crate::options::MatchMode::NavalWar;
        let cut_off = t.policy.knobs.on("amphibious") && t.intel.directive.operation.cut_off();
        if t.policy.maritime() && self.visited_blocks.len() < 1024 {
            for u in &t.w.units {
                self.visited_blocks
                    .insert((u.pos.0.div_euclid(8), u.pos.1.div_euclid(8)));
            }
            for b in &t.w.bases {
                self.visited_blocks
                    .insert((b.pos.0.div_euclid(8), b.pos.1.div_euclid(8)));
            }
        }
        let last = self.finale.update(t);
        self.landing.last = last;
        self.pack.last = last;
        if last {
            tasks.events.push("finale");
        }
        use crate::campaign::island::{Doctrine, doctrine};
        let fleet = doctrine(t);
        match fleet {
            Doctrine::Soviet => soviet::plan(t, tasks, out, &mut self.spot, &mut self.salvo),
            Doctrine::Yuri => self.boomer.plan(t, tasks, out, &mut self.spot),
            Doctrine::Standard => {}
        }
        self.outing.plan(t, tasks, out);
        self.beach.plan(t, tasks, out);
        let screen = self
            .beach
            .screen(t, tasks, out)
            .local(t, tasks, out, |id| self.live.contains_key(&id));
        self.ferry.plan(
            t,
            tasks,
            out,
            island || cut_off,
            &self.visited_blocks,
            &screen,
        );
        let escorts = self.swimmers.plan(
            t,
            self.landing.shore().is_some() || last && swimmers::open(t),
            self.landing.rally(),
            tasks,
            out,
            &screen,
        );
        let surveying = self.strand.plan(t, tasks, out);
        pack::hunt(t, tasks, out);
        self.landing.plan(t, tasks, out, &screen, escorts);
        self.pack.plan(t, self.landing.shore(), tasks, out);
        if t.policy.maritime() {
            self.island_rocketeers(t, tasks, out, island, cut_off);
        }
        let disk_wing = crate::campaign::mobile_mines(t) || fleet == Doctrine::Yuri;
        self.assign(t, tasks, out, disk_wing);
        self.raid(t, tasks, out);
        if !surveying {
            naval::reveal_shore(t, tasks, out, island, cut_off);
        }
        let active_ships: BTreeSet<Actor> = self
            .live
            .iter()
            .filter_map(|(&id, m)| (m.role == Role::Ship).then_some(id))
            .collect();
        naval::maneuver(
            t,
            tasks,
            out,
            &active_ships,
            island,
            cut_off,
            &self.visited_blocks,
        );
        if t.policy.knobs.on("air-cover") {
            // A grounded, rearming or returning plane must not be relaunched by
            // the generic attack planner after the flight controller held it.
            tasks
                .occupied
                .extend(t.ids.units.iter().filter_map(|(&id, &u)| {
                    (PLANES.contains(&u.code) && role(u, t.book.profile(u)) == Some(Role::Plane))
                        .then_some(id)
                }));
        }
    }

    fn candidates<'a>(
        &self,
        t: &Turn<'_, 'a>,
        tasks: &Activity,
        out: &Plan,
    ) -> BTreeMap<&'a str, Vec<Pick<'a>>> {
        let mut groups: BTreeMap<&str, Vec<Pick<'a>>> = BTreeMap::new();
        if t.w.limit == 0 || self.live.len() >= 16 {
            return groups;
        }
        // When the host has exhausted its targeted menu, only a present
        // local field carrier can justify another directed air proposal.
        let fields = t
            .intel
            .targets
            .iter()
            .copied()
            .filter(|&e| t.w.rationed && crate::combat::screening::local_field(t, e))
            .collect::<Vec<_>>();
        let mut tested = 0;
        for (&id, &u) in &t.ids.units {
            if !SORTIE.contains(&u.code) && !FLEET.contains(&u.code) {
                continue;
            }
            if busy(id, u, tasks, out)
                || self.cover.restrict(t, u)
                || self.cool.contains_key(&id)
                || !matches!(u.hp, Some(50..=100))
                || !t.book.known(u.code)
            {
                continue;
            }
            let s = t.book.profile(u);
            let Some(kind) = role(u, s) else {
                continue;
            };
            if kind == Role::Plane && !wing::ready(t, u) {
                continue;
            }
            let recalled = kind == Role::Air && column::recalling(t);
            if recalled && !crate::operations::is_ours(t, u) {
                continue;
            }
            let directed = fields.iter().filter_map(|e| {
                if kind != Role::Plane
                    || u.raw["ammo"].as_i64().is_none_or(|n| n <= 0)
                    || !u.can("attack_move_target")
                {
                    return None;
                }
                match blow::blow(t, u, e) {
                    Some(blow::Blow::Give(action @ Intent::Interact(..))) => Some((*e, action)),
                    _ => None,
                }
            });
            let offered =
                t.w.actions(u)
                    .take(96)
                    .filter(|a| a["kind"] == "attack")
                    .filter_map(|a| Some((t.intel.by_id(text(a, "target"))?, Intent::Offered(a))));
            for (e, order) in directed.chain(offered) {
                if tested >= 256 {
                    return groups;
                }
                tested += 1;
                if recalled && !self.cover.local_defence(t, u, e) {
                    continue;
                }
                if self.meeting.joins(id)
                    && (!self.meeting.same_front(e) || threatened(t, u.pos, e.center()))
                {
                    continue;
                }
                if kind != Role::Ship && self.cover.memory(t, u.pos, e.center()) {
                    continue;
                }
                let Some(projected) = strike(t, u, s, kind, e) else {
                    continue;
                };
                let group = groups.entry(e.object.id).or_default();
                if !group.iter().any(|p| p.actor == id) {
                    group.push(Pick {
                        actor: id,
                        order,
                        unit: u,
                        role: kind,
                        projected,
                        target: e,
                    });
                }
            }
        }
        groups
    }

    fn assign<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        disk_wing: bool,
    ) {
        let now = t.w.frame;
        if self.frame == Some(now) {
            return;
        }
        if self.frame.is_some_and(|last| now < last || now - last > 64) {
            *self = Self::default();
        }
        self.frame = Some(now);
        self.requests.clear();
        if t.w.units.len() > 512 || t.intel.targets.len() > 256 || t.w.bases.len() > 256 {
            self.live.clear();
            self.cool.clear();
            self.meeting = Default::default();
            return;
        }
        self.cover.refresh(t, &self.live, tasks);
        self.observe(t, tasks, out);
        self.link(t, tasks, out);
        // Independent disks get only the remaining seats. Follow and
        // recall retain the same target, fire and route gates as bombers.
        if disk_wing && t.w.limit > 0 && !column::recalling(t) {
            disks::plan(t, tasks, out, &self.visited_blocks, &self.cover, |id| {
                !self.cool.contains_key(&id) && !self.meeting.joins(id)
            });
        }
        // Keep an accepted mission first. An idle wing may wait for a
        // larger raid only when no plane can intervene at a threatened post.
        let groups = self.candidates(t, tasks, out);
        let intercept = groups.values().any(|group| {
            group
                .iter()
                .find(|p| p.role == Role::Plane)
                .is_some_and(|p| crate::combat::screening::local_field(t, p.target))
        });
        self.wing.plan(t, tasks, out, &self.cool, intercept);
        self.cover.guide(t, tasks, out);
        // Compete with other actors only at final arbitration. A list of
        // pending intents may include many bids for the same queue or unit.
        let capacity =
            t.w.limit
                .min(4)
                .min(16usize.saturating_sub(self.live.len()));
        let space = if capacity == 0 || out.len() + capacity <= t.w.limit {
            capacity
        } else {
            // A joint strike must have room for the planned number of
            // aircraft after earlier urgent work, even under a tight cap.
            let senior = out.iter().copied().filter(|(r, _)| *r >= 180).collect();
            capacity.min(
                t.w.limit
                    .saturating_sub(crate::execute::resolve(t.w, senior).len()),
            )
        };
        if space == 0 {
            return;
        }
        let mut choice = vec![];
        let mut best = i64::MIN;
        for mut group in groups.into_values() {
            // Existing flights and protected actors have first refusal.
            group.retain(|p| !tasks.occupied.contains(&p.actor));
            let Some(target) = group.first().map(|p| p.target) else {
                continue;
            };
            let object = target.object;
            let p = object.pos;
            let ground = support(t, p);
            let urgent = p.d(t.w.home) <= 100 && target.stats.primary.base > 0
                || crate::combat::screening::local_field(t, target);
            let key = matches!(
                t.book.kind(object.code),
                Kind::Factory | Kind::Refinery | Kind::ConYard
            ) || target.miner && group.iter().all(|p| p.role == Role::Ship);
            let missing = object.hp.unwrap_or(100);
            let remaining =
                (i64::from(target.stats.full) * i64::from((missing + 5).min(100)) + 99) / 100;
            if remaining < 1 {
                continue;
            }
            group.sort_by_key(|m| (std::cmp::Reverse(m.projected), p.d(m.unit.pos), m.actor));
            let mut total = 0;
            let mut selected = vec![];
            for unit in group.into_iter().take(space) {
                if selected.len() >= 2 && unit.projected == 1 {
                    break;
                }
                total += i64::from(unit.projected);
                selected.push(unit);
                if total >= remaining {
                    break;
                }
            }
            let planes = selected.iter().filter(|c| c.role == Role::Plane).count();
            if planes > 0
                && !urgent
                && !ground
                && total < remaining
                && (selected.len() < 2 || !key && total * 2 < remaining)
            {
                continue;
            }
            let score = i64::from(target.priority())
                + i64::from(key) * 450
                + i64::from(ground) * 350
                + i64::from(urgent) * 500
                + i64::from(total >= remaining) * (600 + fuse::prize(t, object.code, p) / 4)
                + (total.min(remaining) * 100 / remaining)
                - i64::from(p.d(selected[0].unit.pos).min(20000)) / 64;
            if score > best {
                best = score;
                choice = selected;
            }
        }
        for pick in choice {
            let target = pick.target.object;
            let mission = Mission {
                role: pick.role,
                at: now,
                pos: target.pos,
                code: target.code.to_owned(),
                owner: text(target.raw, "owner").to_owned(),
                hp: target.hp,
                observed: false,
                returning: false,
            };
            self.requests.push((pick.actor, mission));
            tasks.occupied.insert(pick.actor);
            tasks.opportunities += 1;
            tasks.events.push(match pick.role {
                Role::Plane => "wing_claim",
                Role::Ship => "fleet_claim",
                Role::Air => "air_support_claim",
            });
            out.push((180, pick.order));
        }
    }
    fn raid_destination(t: &Turn, from: Cell, e: Target) -> Option<Cell> {
        let p = e.center();
        let (w, h) = e.stats.footprint;
        let (w, h) = (w.max(1), h.max(1));
        let mut best: Option<(i32, i32, Cell)> = None;
        for x in (p.0 - 1)..=(p.0 + w) {
            for y in (p.1 - 1)..=(p.1 + h) {
                if x >= p.0 && x < p.0 + w && y >= p.1 && y < p.1 + h {
                    continue;
                }
                let c = Cell(x, y);
                if !t.map.atlas.inside(c) || !t.map.in_playfield(c) {
                    continue;
                }
                let key = (c.d(from), c.d(p), c);
                if best.is_none_or(|b| key < b) {
                    best = Some(key);
                }
            }
        }
        best.map(|b| b.2)
            .or_else(|| (t.map.atlas.inside(p) && t.map.in_playfield(p)).then_some(p))
    }

    fn raid_target<'w, 'a>(
        &self,
        t: &'w Turn<'_, 'a>,
        u: Object,
        s: Stats,
        joining: bool,
        blocked: impl Fn(Cell) -> bool,
    ) -> cover::Flight<'w, 'a> {
        let candidates = t.intel.targets.iter().filter_map(|e| {
            if !e.enemy
                || e.object.hp == Some(0)
                || joining
                    && (!self.meeting.same_front(*e)
                        || threatened(t, u.pos, e.center())
                        || self.cover.memory(t, u.pos, e.center()))
                || !t.book.known(e.object.code)
                || !(e.stats.building || crate::strategic::building(e.object))
                || s.hit(&e.stats).damage <= 0
            {
                return None;
            }
            let kind = t.book.kind(e.object.code);
            let value = i64::from(crate::knowledge::assault_value(kind))
                + i64::from(e.priority().clamp(0, 20000));
            let d = i64::from(u.pos.d(e.center()).isqrt());
            Some(((value * 1000 / (100 + d), std::cmp::Reverse(e.center())), e))
        });
        cover::select(
            candidates,
            |e| Self::raid_destination(t, u.pos, *e),
            blocked,
        )
    }
    fn raid_goal(t: &Turn, u: Object) -> Option<Cell> {
        let op = &t.intel.directive.operation;
        let goal = op
            .goal
            .or(t.intel.directive.objective)
            .or(t.map.atlas.opposite)?;
        let inside = t.map.atlas.inside(goal) && t.map.in_playfield(goal);
        (inside && u.pos != goal).then_some(goal)
    }

    fn island_rocketeers<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        island: bool,
        cut_off: bool,
    ) {
        let mw_oil = t.policy.megawealth() && t.w.count_codes(t.book.codes_of_kind(Kind::Oil)) < 2;
        if !t.policy.knobs.on("island-rocketeer")
            || (!island && !cut_off && !mw_oil)
            || t.w.limit == 0
        {
            return;
        }
        let w = t.w;
        let mut rocketeers: Vec<(Actor, Object)> = t
            .ids
            .units
            .iter()
            .filter_map(|(&id, &u)| {
                (u.code == "JUMPJET"
                    && !tasks.occupied.contains(&id)
                    && !tasks.riders.contains_key(&id)
                    && !self.cool.contains_key(&id)
                    && !busy(id, u, tasks, out))
                .then_some((id, u))
            })
            .collect();
        if rocketeers.is_empty() {
            return;
        }
        rocketeers.sort_unstable_by_key(|(id, _)| *id);

        // Candidate exploration points: known starts plus explored shroud-frontier cells
        // guaranteed to lie inside the map playfield.
        let scout_points = explored_air_frontiers(t, w.home, &self.visited_blocks);

        let healthy = rocketeers
            .iter()
            .filter(|(_, u)| u.hp.is_none_or(|hp| hp > 45))
            .count();
        let any_enemy = t.intel.targets.iter().any(|e| e.enemy);
        let mut scouts_assigned = 0usize;
        let max_scouts = if scout_points.is_empty() {
            0
        } else if healthy >= 3 && !any_enemy {
            2
        } else {
            1
        };

        for (id, u) in rocketeers {
            let s = t.book.profile(u);
            // Retreat wounded Rocketeers home to preserve the wing.
            if u.hp.is_some_and(|hp| hp <= 45) && u.pos.d(w.home) > 81 {
                if u.can("march") {
                    tasks.occupied.insert(id);
                    tasks.events.push("rocketeer_retreat");
                    out.push((190, Intent::Route(u, w.home, false)));
                }
                continue;
            }
            // Dedicated island exploration so fleet & oil ferries see enemy bases and neutral oils.
            if scouts_assigned < max_scouts && !scout_points.is_empty() {
                let goal = scout_points[scouts_assigned % scout_points.len()];
                if u.can("march") {
                    scouts_assigned += 1;
                    tasks.occupied.insert(id);
                    tasks.events.push("rocketeer_scout");
                    out.push((184, Intent::Route(u, goal, false)));
                    continue;
                }
            }
            // Harass exposed enemy economy, oil derricks, power, infantry, and docks while avoiding AA.
            let mut best_attack: Option<(i64, &'a Value)> = None;
            for &a in w.by_actor.get(u.id).into_iter().flatten().take(96) {
                if text(a, "kind") != "attack" {
                    continue;
                }
                let Some(e) = t.intel.by_id(text(a, "target")) else {
                    continue;
                };
                if !e.enemy
                    || !air_target(u, s, e)
                    || !t.book.known(e.object.code)
                    || s.hit(&e.stats).damage <= 0
                {
                    continue;
                }
                if aa_along_path(t, u.pos, e.center()) > 0 || air_defence(e.stats) > 0 {
                    continue;
                }
                let kind = t.book.kind(e.object.code);
                let bonus = match kind {
                    Kind::Oil | Kind::Refinery => 1800,
                    Kind::Power | Kind::ConYard | Kind::Factory => 1400,
                    _ if e.object.category == "infantry" => 1100,
                    _ => 700,
                };
                let score = bonus + i64::from(e.priority().clamp(0, 10000))
                    - i64::from(u.pos.d(e.center()).isqrt()) * 12;
                if best_attack.is_none_or(|b| score > b.0) {
                    best_attack = Some((score, a));
                }
            }
            if let Some((_, order)) = best_attack {
                tasks.occupied.insert(id);
                tasks.events.push("rocketeer_harass");
                out.push((182, Intent::Offered(order)));
                continue;
            }
            // Otherwise fly toward the highest-value safe harassment target or unexplored island.
            let target = t
                .intel
                .targets
                .iter()
                .copied()
                .filter(|e| {
                    e.enemy
                        && air_target(u, s, *e)
                        && t.book.known(e.object.code)
                        && s.hit(&e.stats).damage > 0
                        && air_defence(e.stats) == 0
                        && aa_along_path(t, u.pos, e.center()) == 0
                })
                .max_by_key(|e| {
                    let kind = t.book.kind(e.object.code);
                    let bonus = match kind {
                        Kind::Oil | Kind::Refinery => 1800,
                        Kind::Power | Kind::ConYard | Kind::Factory => 1400,
                        _ => 700,
                    };
                    bonus - i64::from(u.pos.d(e.center()).isqrt()) * 10
                });
            if let Some(e) = target
                && let Some(dest) = Self::raid_destination(t, u.pos, e)
                && u.pos != dest
                && (u.can("attack_march") || u.can("march"))
            {
                tasks.occupied.insert(id);
                tasks.events.push("rocketeer_harass");
                out.push((176, Intent::Route(u, dest, u.can("attack_march"))));
            } else if let Some(goal) = scout_points
                .first()
                .copied()
                .or_else(|| Self::raid_goal(t, u))
                && u.can("march")
            {
                tasks.occupied.insert(id);
                tasks.events.push("rocketeer_scout");
                out.push((172, Intent::Route(u, goal, false)));
            }
        }
    }

    fn raid<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("siege-shift")
            || t.w.limit == 0
            || !t.w.view["exploredTerrain"].is_array()
        {
            return;
        }
        let recalled = column::recalling(t);
        for (&id, &u) in &t.ids.units {
            if tasks.occupied.contains(&id)
                || tasks.riders.contains_key(&id)
                || !recalled && self.cool.contains_key(&id)
                || busy(id, u, tasks, out)
            {
                continue;
            }
            let s = t.book.profile(u);
            if role(u, s) != Some(Role::Air) {
                continue;
            }
            if recalled {
                if crate::operations::is_ours(t, u) {
                    self.recall(t, u, out);
                    tasks.occupied.insert(id);
                }
                continue;
            }
            let joining = self.meeting.joins(id);
            // An alternative route must satisfy the original flight's
            // mandate. A joining wing may never peel off to a remote base.
            let heavy = HEAVY_AIR.contains(&u.code);
            let blocked = |dest| {
                self.cover.memory(t, u.pos, dest)
                    || if joining || !heavy {
                        threatened(t, u.pos, dest)
                    } else {
                        cover::lethal(t, u.pos, dest, &s, s.hp(u))
                    }
            };
            use cover::Flight;
            let route = match self.raid_target(t, u, s, joining, blocked) {
                Flight::Open {
                    destination,
                    diverted,
                    ..
                } => {
                    if destination == u.pos {
                        continue;
                    }
                    Some((destination, diverted))
                }
                Flight::Denied => None,
                Flight::Unassigned => {
                    let fallback = if joining {
                        t.intel.directive.operation.goal.filter(|&p| {
                            t.map.atlas.inside(p) && t.map.in_playfield(p) && u.pos != p
                        })
                    } else {
                        Self::raid_goal(t, u)
                    };
                    let Some(goal) = fallback else { continue };
                    (!blocked(goal)).then_some((goal, false))
                }
            };
            let Some((dest, diverted)) = route else {
                if joining || heavy {
                    // The ordinary fire selector must not undo the air veto.
                    self.cover.hold(t, u, out);
                    tasks.occupied.insert(id);
                    tasks.events.push(if joining {
                        "air_column_blocked"
                    } else {
                        "air_raid_blocked"
                    });
                }
                continue;
            };
            let attack = !joining && u.can("attack_march");
            if !attack && !u.can("march") {
                continue;
            }
            tasks.occupied.insert(id);
            tasks.events.push(if diverted {
                "air_raid_divert"
            } else {
                "air_raid_move"
            });
            if !joining || !u.moving_to(dest) {
                out.push((168, Intent::Route(u, dest, attack)));
            }
        }
    }

    pub fn submitted(&mut self, t: &Turn, orders: &[String], dispatch: &crate::execute::Dispatch) {
        self.landing.submitted(t, dispatch);
        self.salvo.submitted(dispatch);
        self.wing.submitted(t, orders, dispatch);
        self.ferry.submitted(t, orders);
        self.outing.submitted(t, orders);
        for (id, m) in self.requests.drain(..) {
            if m.at != t.w.frame {
                continue;
            }
            let Some(u) = t.ids.get(id) else {
                continue;
            };
            let sent = t.w.actions(u).any(|a| {
                if !orders.iter().any(|o| o == text(a, "id")) {
                    return false;
                }
                if m.returning {
                    text(a, "kind") == "move" && Cell::at(a) == Some(m.pos)
                } else {
                    text(a, "kind") == "attack"
                        && t.w
                            .targets
                            .get(text(a, "target"))
                            .is_some_and(|e| same(&m, *e))
                }
            });
            // Dynamic receipts identify a cell. Never attribute a shot at
            // another man sharing that cell to this mission.
            let directed = || {
                if m.returning
                    || m.role != Role::Plane
                    || !t.w.rationed
                    || !u.can("attack_move_target")
                    || dispatch.get(&id) != Some(&crate::execute::Issued::Fire(Some(m.pos)))
                {
                    return false;
                }
                let mut seen = t
                    .intel
                    .targets
                    .iter()
                    .filter(|e| e.enemy && e.center() == m.pos);
                seen.next().is_some_and(|e| same(&m, e.object)) && seen.next().is_none()
            };
            if sent || directed() {
                self.live.insert(id, m);
            }
        }
    }
}
