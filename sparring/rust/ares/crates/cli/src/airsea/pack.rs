//! The ships move as one body. Alone they meet the enemy one after another,
//! and a transport slips past while each of them looks somewhere else. The
//! pack lies between the enemy and the home shore, sinks what carries
//! soldiers first, and leads the way when the robots cross.
use super::{CAPITAL, FLEET, TRANSPORT, busy, water};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::{Kind, Stats},
    strategic::Target,
    valuation::strength,
    world::{Cell, Object, text},
};
use ares_tasks::Actor;
use std::collections::BTreeMap;

/// Cells around home in which every enemy ship matters.
const GUARD: i32 = 40;
/// Cells around the pack in which it answers an enemy ship at sea. Destroyers
/// are as fast and shoot farther, so a longer chase only scatters the pack.
const LEASH: i32 = 12;
/// Cells around an own building from which a ship shells it.
const SHELL: i32 = 11;
/// Cells within which the wolves screen the decks.
const SCREEN: i32 = 10;
/// Cells around a target whose guns count.
const PARTY: i32 = 12;
/// Cells between home and the post of the pack.
const POST: (i32, i32) = (7, 34);
/// Range of the planes of a carrier.
const DECK: i32 = 25;
/// Cells that a deck keeps to the guns on the beach. A rocket launcher reaches
/// eighteen, but it aims at the dolphins in front first.
const OFFSHORE: i32 = 14;
/// Ship against planes and missiles.
const CRUISER: &str = "AEGIS";
const DOGS: &[&str] = &["ADOG", "DOG"];
/// Cells between the post and the own shore.
const BEACH: i32 = 6;
/// How long a post is kept.
const KEEP: u32 = 240;
const DOLPHIN: &str = "DLPH";
/// Ships whose weapons reach a submerged hull.
const DIVERS: &[&str] = &["SUB", "BSUB", "DEST", "SQD", DOLPHIN];
/// Cells from which a dolphin swims up to a warship before it sings.
const RAM: i32 = 9;
/// Frames in one cell after which a ship counts as lying still.
const PARKED: u32 = 48;
/// Frames for which a submarine out of sight still counts.
const LATELY: u32 = 2_400;
/// Cells around a warship within which a ship counts as part of the fight.
const FRAY: i32 = 7;

#[derive(Default)]
pub(super) struct Pack {
    post: Option<(u32, Cell)>,
    fighting: bool,
    /// Cell in which an enemy ship was first seen, by its name for this seat.
    berths: BTreeMap<String, (Cell, u32)>,
    /// The divers seen lately outweigh the pack, so it waits beside the yard.
    weak: bool,
    /// Dolphins in front of the enemy yard.
    blockade: super::blockade::Blockade,
    /// The ship that is being repaired.
    patient: Option<Actor>,
}

fn afar(p: Cell, q: Cell, r: i32) -> bool {
    p.d(q) > r * r
}

/// Whether the pack takes the fight. At the own shore there is nowhere to run
/// to, and new ships join there. At sea it wants a clear lead.
fn accepts(fighting: bool, own: i64, foe: i64, home: bool) -> bool {
    let need = match (home, fighting) {
        (true, _) => 5,
        (false, true) => 9,
        (false, false) => 12,
    };
    own > 0 && own * 10 >= foe * need
}

/// Soldiers at sea are worth more than any gun: once ashore no ship reaches
/// them. Then what falls soonest.
fn order(carrier: bool, near_home: bool, shots: i64, way: i64) -> (u8, i64) {
    match (carrier, near_home) {
        (true, true) => (0, way),
        _ => (1, shots * 4 + way),
    }
}

fn post(t: &Turn, foe: Option<Cell>, weak: bool) -> Option<Cell> {
    let home = t.w.home;
    let dock =
        t.w.bases
            .iter()
            .find(|b| t.book.kind(b.code) == Kind::Dock)
            .map(|b| b.pos)?;
    let r = POST.1;
    (-r..=r)
        .step_by(2)
        .flat_map(|x| {
            (-r..=r)
                .step_by(2)
                .map(move |y| Cell(home.0 + x, home.1 + y))
        })
        .filter(|&c| afar(c, home, POST.0) && !afar(c, home, r) && water(t.map, c))
        // Open water: a lane beside a pier holds one ship.
        .filter(|&c| {
            [(2, 0), (-2, 0), (0, 2), (0, -2)]
                .iter()
                .filter(|(x, y)| water(t.map, Cell(c.0 + x, c.1 + y)))
                .count()
                >= 3
        })
        // Close to the beach the guns and the lookout on it help, and a boat
        // that slips past is still in reach.
        .filter(|&c| {
            (-BEACH..=BEACH).step_by(2).any(|x| {
                (-BEACH..=BEACH)
                    .step_by(2)
                    .any(|y| t.map.land_reachable(Cell(c.0 + x, c.1 + y)))
            })
        })
        .min_by_key(|&c| {
            // A weak pack waits beside the yard, where the next ship appears.
            let ahead = foe.filter(|_| !weak).map_or(0, |p| c.d(p).isqrt());
            (ahead * 2 + c.d(dock).isqrt(), c)
        })
}

pub(super) fn afloat(t: &Turn, e: &Target) -> bool {
    e.enemy
        && e.stats.naval
        && !e.stats.building
        && !e.stats.air
        // A transport on the beach is still within reach from the water.
        && (water(t.map, e.center()) || TRANSPORT.contains(&e.object.code))
}

/// What a carrier takes down first. A house without its yard, its dock and its
/// factories cannot replace what it loses.
fn worth(kind: Kind, armed: bool) -> i32 {
    match kind {
        Kind::ConYard => 0,
        Kind::Dock | Kind::Factory => 1,
        Kind::Lab | Kind::Refinery => 2,
        Kind::Barracks | Kind::Radar => 3,
        Kind::Power => 4,
        _ if armed => 3,
        _ => 6,
    }
}

/// Living guns of enemy ships around a cell.
pub(super) fn guns(t: &Turn, p: Cell) -> i64 {
    t.intel
        .targets
        .iter()
        .filter(|e| afloat(t, e) && !afar(e.center(), p, PARTY))
        .map(|e| {
            let full = i64::from(strength(e.stats, e.object.hp.unwrap_or(100)));
            if t.policy.knobs.on("dolphin-depth") {
                felt(e.object.code, full)
            } else {
                full
            }
        })
        .sum()
}

/// What a dolphin feels of an enemy gun. It dives, and only torpedoes, depth
/// charges and its own kind reach it there. The others see it for the moment
/// in which it sings.
fn felt(code: &str, full: i64) -> i64 {
    if DIVERS.contains(&code) {
        full
    } else {
        full / 4
    }
}

/// Whether guns on the land are about to reach a ship.
fn exposed(t: &Turn, at: Cell) -> bool {
    t.intel
        .targets
        .iter()
        .any(|e| e.enemy && e.danger > 0 && !e.stats.air && !afar(e.center(), at, OFFSHORE))
}

/// Whether a ship belongs into the yard. Once there, it stays until it is whole.
fn hurt(hp: i32, docked: bool) -> bool {
    hp <= if docked { 95 } else { 60 }
}

/// Whether the pack attacks a ship that shells the base. Every house it burns
/// costs more than a dolphin, so only hopeless odds hold the pack back.
fn dares(own: i64, foe: i64) -> bool {
    own > 0 && own * 10 >= foe * 3
}

/// Whether too few are at the fight for the square law to be on our side.
fn ahead(there: usize, pack: usize) -> bool {
    there * 3 < pack * 2
}

/// The beam grows from the dolphin to its target and lies on the last cell only
/// for a moment. Next to the hull the same wave stays two to three times as
/// long on it, which decides a fight against submarines.
fn closes(t: &Turn, u: Object, e: &Target, parked: bool) -> bool {
    let way = u.pos.d(e.center());
    t.policy.knobs.on("dolphin-ram")
        && u.code == DOLPHIN
        // Whoever chases a ship that sails away never sings at all.
        && parked
        && e.danger > 0
        && !TRANSPORT.contains(&e.object.code)
        && u.can("move_target")
        && (3..=RAM * RAM).contains(&way)
}

/// Jets against the ships that shell the base. They fly over everything that
/// the pack has to fight its way through.
pub(super) fn hunt<'a>(t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
    if !t.policy.knobs.on("jet-hunt") || !crate::economy::harbour::active(t) {
        return;
    }
    let near = |p: Cell| t.w.bases.iter().any(|b| !afar(b.pos, p, GUARD));
    let Some(ship) = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && CAPITAL.contains(&e.object.code) && near(e.center()))
        .min_by_key(|e| (e.object.hp.unwrap_or(100), e.object.id))
    else {
        return;
    };
    for (&id, &u) in &t.ids.units {
        if u.code != "JUMPJET" || busy(id, u, tasks, out) {
            continue;
        }
        let shot =
            t.w.actions(u)
                .find(|a| text(a, "kind") == "attack" && text(a, "target") == ship.object.id);
        tasks.occupied.insert(id);
        tasks.events.push("jet_hunt");
        out.push((
            218,
            match shot {
                Some(a) => Intent::Offered(a),
                None => Intent::Route(u, ship.center(), false),
            },
        ));
    }
}

impl Pack {
    /// Sends the hurt ones to the yard while nobody shoots at them, one after
    /// the other, and returns the rest. A repair costs a fraction of a new ship.
    fn dock<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        ships: Vec<(Actor, Object<'a>, Stats)>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) -> Vec<(Actor, Object<'a>, Stats)> {
        let yard =
            t.w.bases
                .iter()
                .copied()
                .find(|b| t.book.kind(b.code) == Kind::Dock);
        let Some(yard) = yard.filter(|_| t.policy.knobs.on("ship-repair")) else {
            self.patient = None;
            return ships;
        };
        let calm = |p: Cell| {
            !t.intel
                .targets
                .iter()
                .any(|e| e.enemy && e.danger > 0 && !afar(e.center(), p, SCREEN))
        };
        let goes = |x: &(Actor, Object<'a>, Stats)| {
            let hp = x.1.hp.unwrap_or(100);
            hurt(hp, self.patient == Some(x.0)) && calm(x.1.pos) && x.1.can("enter")
        };
        let next = ships
            .iter()
            .filter(|x| goes(x))
            .min_by_key(|x| (self.patient != Some(x.0), x.1.hp, x.0))
            .map(|x| (x.0, x.1));
        self.patient = next.map(|x| x.0).filter(|_| calm(yard.pos));
        let Some((id, u)) = next.filter(|_| self.patient.is_some()) else {
            return ships;
        };
        tasks.occupied.insert(id);
        tasks.events.push("pack_dock");
        if t.w.frame % 128 < 16 || afar(u.pos, yard.pos, 6) {
            out.push((217, Intent::Interact(u, "enter", yard)));
        }
        ships.into_iter().filter(|x| x.0 != id).collect()
    }

    /// A dolphin sees four cells and a dog nine. It stands on the beach behind
    /// the pack and tells it what comes.
    fn lookout<'a>(&self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let Some((_, post)) = self.post else {
            return;
        };
        let Some((id, dog)) = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| DOGS.contains(&u.code) && !tasks.riders.contains_key(*id))
            .map(|(&id, &u)| (id, u))
            .min_by_key(|x| x.0)
        else {
            return;
        };
        let bank = (-12..=12)
            .flat_map(|x| (-12..=12).map(move |y| Cell(post.0 + x, post.1 + y)))
            .filter(|&c| !water(t.map, c) && t.map.land_reachable(c))
            .min_by_key(|&c| (c.d(post), c));
        if let Some(to) = bank
            && afar(dog.pos, to, 2)
        {
            tasks.occupied.insert(id);
            tasks.events.push("pack_lookout");
            out.push((236, Intent::Route(dog, to, false)));
        }
    }

    /// `lead` is the shore the robots cross to at this moment.
    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        lead: Option<Cell>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        if !t.policy.knobs.on("sea-pack") || !crate::economy::harbour::active(t) {
            *self = Self::default();
            return;
        }
        self.lookout(t, tasks, out);
        let ships: Vec<(Actor, Object<'a>, Stats)> = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| FLEET.contains(&u.code) && !busy(**id, **u, tasks, out))
            .filter(|(_, u)| water(t.map, u.pos))
            .map(|(&id, &u)| (id, u, t.book.profile(u)))
            .collect();
        let ships = self.dock(t, ships, tasks, out);
        if ships.is_empty() {
            self.fighting = false;
            return;
        }
        let known = t
            .intel
            .knowledge
            .contacts
            .iter()
            .filter(|c| c.fixed)
            .map(|c| c.cell)
            .min_by_key(|&p| (p.d(t.w.home), p));
        let foe = known.or(t.map.atlas.opposite);
        let now = t.w.frame;
        // Submarines out of sight are still there.
        let lately: i64 = t
            .intel
            .knowledge
            .contacts
            .iter()
            .filter(|c| !c.fixed && now.saturating_sub(c.seen) < LATELY)
            .filter(|c| DIVERS.contains(&c.code.as_str()))
            .map(|c| {
                let s = t.book.get(&c.code, &c.category, 0, None);
                i64::from(strength(s, c.health.clamp(1, 100)))
            })
            .sum();
        let own: i64 = ships
            .iter()
            .map(|(_, u, s)| i64::from(strength(*s, u.hp.unwrap_or(100))))
            .sum();
        let weak = t.policy.knobs.on("pack-muster") && !accepts(!self.weak, own, lately, false);
        if self.weak != weak
            || self
                .post
                .is_none_or(|(at, p)| now.saturating_sub(at) >= KEEP || !water(t.map, p))
        {
            self.post = post(t, foe, weak).map(|p| (now, p));
        }
        self.weak = weak;
        // Whoever lies in front of the enemy yard comes back for a base under
        // fire, but not for a single submarine that looks around.
        let alarm = lead.is_some()
            || weak
            || t.intel.targets.iter().any(|e| {
                let p = e.center();
                afloat(t, e)
                    && (super::besieges(t, e.object.code, p)
                        || TRANSPORT.contains(&e.object.code) && !afar(p, t.w.home, GUARD))
            });
        let dolphins: Vec<_> = ships
            .iter()
            .filter(|x| x.1.code == DOLPHIN)
            .copied()
            .collect();
        self.blockade.plan(t, &dolphins, alarm, tasks, out);
        let ships: Vec<_> = ships
            .into_iter()
            .filter(|x| !self.blockade.away(x.0))
            .collect();
        if ships.is_empty() {
            self.fighting = false;
            return;
        }
        let own: i64 = ships
            .iter()
            .map(|(_, u, s)| i64::from(strength(*s, u.hp.unwrap_or(100))))
            .sum();
        let center = {
            let n = ships.len() as i32;
            let sum = ships
                .iter()
                .fold((0, 0), |a, x| (a.0 + x.1.pos.0, a.1 + x.1.pos.1));
            Cell(sum.0 / n, sum.1 / n)
        };
        self.berths
            .retain(|id, b| t.w.targets.get(id.as_str()).is_some_and(|e| e.pos == b.0));
        for e in t.intel.targets.iter().filter(|e| afloat(t, e)) {
            self.berths
                .entry(e.object.id.to_owned())
                .or_insert((e.object.pos, now));
        }
        let home = |p: Cell| !afar(p, t.w.home, GUARD);
        let shelled = |p: Cell| t.w.bases.iter().any(|b| !afar(b.pos, p, SHELL));
        let decks: Vec<Cell> = ships
            .iter()
            .filter(|x| CAPITAL.contains(&x.1.code))
            .map(|x| x.1.pos)
            .collect();
        // The cruiser shoots the planes that the dolphins cannot answer, and
        // it is half as fast. The pack stays under its missiles.
        let anchor = ships
            .iter()
            .filter(|x| x.1.code == CRUISER)
            .min_by_key(|x| (x.1.pos.d(center), x.0))
            .map_or(center, |x| x.1.pos);
        let prey: Vec<&Target<'a>> = t
            .intel
            .targets
            .iter()
            .filter(|e| afloat(t, e))
            .filter(|e| {
                let p = e.center();
                let boat = TRANSPORT.contains(&e.object.code);
                boat && home(p)
                    || shelled(p)
                    || !afar(p, anchor, LEASH)
                    || super::besieges(t, e.object.code, p)
            })
            .filter(|e| {
                let p = e.center();
                let foe = guns(t, p);
                accepts(self.fighting, own, foe, home(p))
                    || super::besieges(t, e.object.code, p) && dares(own, foe)
            })
            .collect();
        self.fighting = !prey.is_empty();
        let scout = known.is_none().then(|| {
            ships
                .iter()
                .filter(|x| !CAPITAL.contains(&x.1.code))
                .map(|x| x.0)
                .max()
        });
        let wolves = ships
            .iter()
            .filter(|x| !CAPITAL.contains(&x.1.code))
            .count();
        let middle = (!decks.is_empty()).then(|| {
            let n = decks.len() as i32;
            let sum = decks.iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
            Cell(sum.0 / n, sum.1 / n)
        });
        let screen = middle.map_or(0, |m| {
            ships
                .iter()
                .filter(|x| !CAPITAL.contains(&x.1.code) && !afar(x.1.pos, m, SCREEN))
                .count()
        });
        let siege = decks.len() >= 2 && wolves >= 4;
        // All decks send their planes to the same house. A closer one wins
        // against a slightly better one.
        let house = middle.and_then(|m| {
            t.intel
                .targets
                .iter()
                .filter(|e| e.enemy && e.stats.building)
                .min_by_key(|e| {
                    let way = m.d(e.center()).isqrt();
                    let rank = worth(t.book.kind(e.object.code), e.danger > 0);
                    ((way - DECK).max(0) + rank * 5, way, e.object.id)
                })
        });
        for &(id, u, s) in &ships {
            let launcher = CAPITAL.contains(&u.code);
            if launcher && siege && screen >= 4 {
                // Two decks and a screen open fire from far away.
                let Some(e) = house else {
                    continue;
                };
                let way = u.pos.d(e.center());
                let hit =
                    t.w.actions(u)
                        .find(|a| text(a, "kind") == "attack" && text(a, "target") == e.object.id)
                        .filter(|_| way <= DECK * DECK);
                tasks.occupied.insert(id);
                if let Some(a) = hit {
                    tasks.events.push("pack_siege");
                    out.push((216, Intent::Offered(a)));
                } else if t.policy.knobs.on("deck-shore") && exposed(t, u.pos) {
                    // A tank on the beach sinks a deck in a minute. From here
                    // the planes take what stands in front, guns first.
                    let near = t
                        .intel
                        .targets
                        .iter()
                        .filter(|e| e.enemy && !e.stats.air && !afar(e.center(), u.pos, DECK))
                        .filter_map(|e| {
                            let a = t.w.actions(u).find(|a| {
                                text(a, "kind") == "attack" && text(a, "target") == e.object.id
                            })?;
                            let key = (e.danger == 0, e.center().d(u.pos), e.object.id);
                            Some((key, a))
                        })
                        .min_by_key(|x| x.0);
                    if let Some((_, a)) = near {
                        tasks.events.push("pack_sweep");
                        out.push((216, Intent::Offered(a)));
                    } else if let Some((_, p)) = self.post {
                        tasks.events.push("pack_offshore");
                        out.push((172, Intent::Route(u, p, false)));
                    }
                } else if way > (DECK - 2) * (DECK - 2)
                    && let Some(to) = super::naval::water_step_toward(t, u.pos, e.center())
                {
                    tasks.events.push("pack_close_in");
                    out.push((172, Intent::Route(u, to, false)));
                }
                continue;
            }
            let mark = prey
                .iter()
                .filter(|e| !launcher && s.hit(&e.stats).damage > 0)
                .min_by_key(|e| {
                    let p = e.center();
                    let shots = i64::from(e.stats.full.max(1))
                        * i64::from(e.object.hp.unwrap_or(100))
                        / 100
                        / i64::from(s.hit(&e.stats).damage.max(1));
                    // One distance for all ships, and all shoot the same one.
                    let way = i64::from(anchor.d(p).isqrt());
                    let boat =
                        TRANSPORT.contains(&e.object.code) || super::besieges(t, e.object.code, p);
                    (order(boat, home(p), shots, way), e.object.id)
                });
            if let Some(e) = mark {
                tasks.occupied.insert(id);
                let at = e.center();
                let there = ships.iter().filter(|x| !afar(x.1.pos, at, FRAY)).count();
                if t.policy.knobs.on("dolphin-ram")
                    && e.danger > 0
                    && !TRANSPORT.contains(&e.object.code)
                    && ahead(there, ships.len())
                    && afar(u.pos, center, 3)
                {
                    // It swims twice as fast as anything that dives.
                    tasks.events.push("pack_regroup");
                    out.push((216, Intent::Route(u, center, false)));
                    continue;
                }
                let parked = self
                    .berths
                    .get(e.object.id)
                    .is_some_and(|b| now.saturating_sub(b.1) >= PARKED);
                if closes(t, u, e, parked) {
                    tasks.events.push("pack_ram");
                    out.push((216, Intent::Interact(u, "move_target", e.object)));
                    continue;
                }
                tasks.events.push("pack_hunt");
                let hit =
                    t.w.actions(u)
                        .find(|a| text(a, "kind") == "attack" && text(a, "target") == e.object.id);
                match hit {
                    Some(a) => out.push((216, Intent::Offered(a))),
                    None if water(t.map, e.center()) => {
                        out.push((212, Intent::Route(u, e.center(), u.can("attack_march"))))
                    }
                    None => {
                        if let Some(to) = super::naval::water_step_toward(t, u.pos, e.center()) {
                            out.push((212, Intent::Route(u, to, u.can("attack_march"))));
                        }
                    }
                }
                continue;
            }
            if u.code == "DEST" && lead.is_some_and(|p| !afar(p, u.pos, LEASH)) {
                // Its gun reaches the houses on the shore.
                continue;
            }
            if scout == Some(Some(id)) && wolves >= 3 {
                continue;
            }
            let threat = prey
                .iter()
                .map(|e| e.center())
                .min_by_key(|p| (p.d(anchor), *p));
            let Some(to) = lead
                .filter(|_| !launcher)
                .and_then(|p| super::naval::water_step_toward(t, u.pos, p))
                // The cruiser follows the hunt at the range of its missiles.
                .or(threat.filter(|&p| u.code == CRUISER && afar(p, u.pos, 8)))
                .or(threat.filter(|_| u.code == CRUISER).map(|_| u.pos))
                .or(middle.filter(|_| siege && !launcher))
                .or(self.post.map(|x| x.1))
            else {
                continue;
            };
            tasks.occupied.insert(id);
            if afar(u.pos, to, 4) {
                tasks.events.push(if lead.is_some() {
                    "pack_lead"
                } else {
                    "pack_post"
                });
                out.push((172, Intent::Route(u, to, u.can("attack_march"))));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_siege_ship_does_not_frighten_the_dolphins() {
        // Three of them outweigh the pack on paper and cannot touch it.
        let pack = 4 * 100;
        assert!(!accepts(false, pack, 900, false));
        assert!(accepts(false, pack, felt("DRED", 900), false));
        assert_eq!(felt("SUB", 900), 900);
        assert!(!accepts(false, pack, felt("DEST", 900), false));
    }

    #[test]
    fn a_burning_base_is_worth_worse_odds() {
        assert!(!accepts(false, 40, 100, true) && dares(40, 100));
        assert!(!dares(20, 100) && !dares(0, 0));
    }

    #[test]
    fn a_ship_leaves_the_yard_whole() {
        assert!(hurt(25, false) && hurt(60, false));
        assert!(!hurt(65, false), "a scratch is no reason to leave the pack");
        assert!(hurt(65, true) && !hurt(100, true));
    }

    #[test]
    fn nobody_starts_the_fight_alone() {
        assert!(ahead(1, 4) && ahead(2, 4));
        assert!(!ahead(3, 4) && !ahead(1, 1));
    }

    #[test]
    fn the_pack_defends_its_shore_against_bad_odds_and_attacks_only_with_a_lead() {
        assert!(accepts(false, 60, 100, true));
        assert!(!accepts(false, 40, 100, true));
        assert!(!accepts(false, 110, 100, false));
        assert!(accepts(false, 120, 100, false));
        assert!(accepts(true, 95, 100, false), "no turning back and forth");
        assert!(!accepts(true, 80, 100, false));
        assert!(!accepts(false, 0, 0, true), "nobody there");
    }

    #[test]
    fn planes_prefer_what_cannot_be_replaced() {
        assert!(worth(Kind::ConYard, false) < worth(Kind::Factory, false));
        assert!(worth(Kind::Factory, false) < worth(Kind::Power, false));
        assert!(worth(Kind::Defense, true) < worth(Kind::Defense, false));
    }

    #[test]
    fn a_transport_near_home_comes_before_every_gun() {
        assert!(order(true, true, 9, 30) < order(false, true, 1, 1));
        assert!(order(false, true, 1, 1) < order(true, false, 9, 30));
        assert!(
            order(true, true, 9, 5) < order(true, true, 1, 9),
            "the nearest"
        );
    }
}
