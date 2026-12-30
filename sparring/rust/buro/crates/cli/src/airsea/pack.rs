//! The ships move as one body. Alone they meet the enemy one after another,
//! and a transport slips past while each of them looks somewhere else. The
//! pack lies between the enemy and the home shore, sinks what carries
//! soldiers first, and leads the way when the robots cross.
use super::{
    CAPITAL, FLEET, TRANSPORT,
    blow::{Blow, blow},
    busy, water,
};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::{Kind, Stats},
    strategic::Target,
    valuation::strength,
    world::{Cell, Object, text},
};
use buro_tasks::Actor;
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
/// Ship against planes and missiles.
const CRUISER: &str = "AEGIS";
const DOGS: &[&str] = &["ADOG", "DOG"];
/// Cells between the post and the own shore.
const BEACH: i32 = 6;
/// How long a post is kept.
const KEEP: u32 = 240;
const DOLPHIN: &str = "DLPH";
/// Cells from which a torpedo reaches a ship, and two more.
const FIRING: i32 = 9;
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
/// Frames that an attack on such a ship may take.
const PASS: u32 = 900;
/// Frames for which the pack gathers while a siege ship burns the base. It
/// takes a house every thousand frames, and four submarines beside it take a
/// dolphin that comes alone in a hundred.
const MUSTER: u32 = 2_400;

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
    decks: super::decks::Decks,
    basin: super::basin::Basin,
    /// Since when the pack gathers against a siege ship and its escort.
    muster: Option<u32>,
    /// The ship that is being repaired.
    patient: Option<Actor>,
    /// Only a few houses are left over there.
    pub(super) last: bool,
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

/// Whether enough are here against everything that dives there. Two submarines
/// were in sight and three were not, and for forty thousand frames every new
/// dolphin went to them alone. Forty-five of them were lost like that.
fn patient(fighting: bool, own: i64, below: i64) -> bool {
    own * 10 >= below * if fighting { 5 } else { 9 }
}

/// Whether the pack still gathers before it goes for a siege ship, and since
/// when. A new count begins once an attack has failed.
fn gathers(since: Option<u32>, now: u32, fighting: bool, enough: bool) -> (Option<u32>, bool) {
    if enough {
        return (None, false);
    }
    let since = since.unwrap_or(now);
    let over = now.saturating_sub(since) >= MUSTER;
    if over && now.saturating_sub(since) >= MUSTER + PASS && !fighting {
        return (Some(now), true);
    }
    (Some(since), !over)
}

/// Strength of divers seen recently. A local engagement counts just
/// its escort, a fleet deciding whether to leave counts the whole sea.
fn divers(t: &Turn, near: Option<Cell>) -> i64 {
    (t.intel.knowledge.contacts.iter())
        .filter(|c| !c.fixed && t.w.frame.saturating_sub(c.seen) < LATELY)
        .filter(|c| DIVERS.contains(&c.code.as_str()))
        .filter(|c| near.is_none_or(|p| !afar(c.cell, p, PARTY)))
        .map(|c| {
            let s = t.book.get(&c.code, &c.category, 0, None);
            i64::from(strength(s, c.health.clamp(1, 100)))
        })
        .sum()
}

/// An inferred torpedo origin justifies a search by a lone patrol only
/// while the yard still stands and the known local escort can be faced.
pub(super) fn can_relieve(t: &Turn, boat: Object, at: Cell) -> bool {
    t.w.bases.iter().any(|b| {
        super::PORT.contains(&b.code)
            && b.hp != Some(0)
            && !afar(super::fuse::middle(b.pos, &t.book.profile(*b)), at, PARTY)
    }) && !outmatched(t, boat, at)
}

/// A solitary submarine may fight at the yard at two to one. Keep the
/// same limit on pursuing a distant ship through its known escort.
pub(super) fn outmatched(t: &Turn, boat: Object, at: Cell) -> bool {
    let below = divers(t, Some(at));
    below > 0
        && !accepts(
            false,
            i64::from(strength(t.book.profile(boat), boat.hp.unwrap_or(0))),
            below,
            true,
        )
}

/// A fleet already at sea can accept a closer fight than one which
/// fell back to its yard. A sighting only counts while it is recent.
pub(super) fn regroup(t: &Turn, own: i64, weak: bool) -> (bool, i64) {
    let lately = divers(t, None);
    let wait = t.policy.knobs.on("pack-muster") && !accepts(!weak, own, lately, false);
    (wait, lately)
}

/// Whether an enemy there already shoots at the yard or at one of our ships.
/// Then waiting saves nobody.
fn pressed(t: &Turn, p: Cell) -> bool {
    (t.w.bases.iter())
        .filter(|b| t.book.kind(b.code) == Kind::Dock)
        .chain((t.w.units.iter()).filter(|u| FLEET.contains(&u.code) && water(t.map, u.pos)))
        .any(|u| !afar(u.pos, p, FIRING))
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
            .map(|b| b.pos)
            // Without a yard the ships still belong to the island.
            .or_else(|| t.policy.knobs.on("orphan-pack").then_some(home))?;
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

/// Whether a ship can sink it. Robot tanks and swimmers count while they cross
/// the water: six robots once shot four carriers beside a pack that did not
/// see a ship in them.
pub(super) fn afloat(t: &Turn, e: &Target) -> bool {
    let crosses = t.policy.knobs.on("hover-prey") && water(t.map, e.center());
    e.enemy
        && (e.stats.naval || crosses)
        && !e.stats.building
        && !e.stats.air
        // A transport on the beach is still within reach from the water.
        && (water(t.map, e.center()) || TRANSPORT.contains(&e.object.code))
}

/// What a carrier takes down first. A house without its yard, its dock and its
/// factories cannot replace what it loses.
pub(super) fn worth(kind: Kind, armed: bool) -> i32 {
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

/// Whether a ship belongs into the yard. Once there, it stays until it is whole.
fn hurt(hp: i32, docked: bool) -> bool {
    hp <= if docked { 95 } else { 60 }
}

/// Cells from which a siege ship reaches another ship, and one more.
const BROADSIDE: i32 = 26;
/// Frames for which the last sight of such a ship counts. Mostly it is only seen
/// for the moment in which a plane passes.
const TRAIL: u32 = 900;

/// Whether this ship shells the base or the fleet. Two of them sank six
/// dolphins, three carriers and a cruiser from twenty-four cells away, and
/// nobody moved, because no house was in their reach.
fn shells(t: &Turn, code: &str, at: Cell) -> bool {
    super::besieges(t, code, at)
        || t.policy.knobs.on("counter-battery")
            && super::BESIEGERS.contains(&code)
            && (t.w.units.iter()).any(|u| {
                FLEET.contains(&u.code) && !afar(u.pos, at, BROADSIDE) && water(t.map, u.pos)
            })
}

/// Where such a ship was seen a moment ago, while nobody sees it now.
fn trail(t: &Turn, own: i64) -> Option<Cell> {
    if !t.policy.knobs.on("counter-battery") {
        return None;
    }
    (t.intel.knowledge.contacts.iter())
        .filter(|c| !c.fixed && t.w.frame.saturating_sub(c.seen) < TRAIL)
        .filter(|c| !t.map.visible(c.cell) && shells(t, &c.code, c.cell))
        .filter(|c| dares(own, guns(t, c.cell)))
        .map(|c| c.cell)
        .min_by_key(|&p| (p.d(t.w.home), p))
}

/// Whether the pack attacks a ship that shells the base. Every house it burns
/// costs more than a dolphin, so only hopeless odds hold the pack back.
fn dares(own: i64, foe: i64) -> bool {
    own > 0 && own * 10 >= foe * 3
}

/// Whether a dolphin stays in a fight in front of the own yard, although the
/// others are not there yet. A torpedo flies one cell farther than its beam.
/// Whoever turns around within that distance is shot at and shoots nobody, and
/// five of them sank like that beside six submarines that lost no ship.
fn stands(home: bool, away: i32) -> bool {
    home && away <= FIRING * FIRING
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
    if !t.policy.knobs.on("jet-hunt") || !crate::campaign::island::active(t) {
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
        tasks.occupied.insert(id);
        tasks.events.push("jet_hunt");
        match blow(t, u, ship) {
            Some(Blow::Give(order)) => out.push((218, order)),
            Some(Blow::Hold) => {}
            None => out.push((218, Intent::Route(u, ship.center(), false))),
        }
    }
}

impl Pack {
    /// Whether the carriers have no house within reach.
    pub(super) fn becalmed(&self) -> bool {
        self.decks.becalmed()
    }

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

    pub(super) fn shells(&self) -> bool {
        self.blockade.shells()
    }

    /// `lead` is the shore the robots cross to at this moment.
    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        lead: Option<Cell>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        if !t.policy.knobs.on("sea-pack") || !crate::campaign::island::active(t) {
            let last = self.last;
            *self = Self {
                last,
                ..Self::default()
            };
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
        let own: i64 = ships
            .iter()
            .map(|(_, u, s)| i64::from(strength(*s, u.hp.unwrap_or(100))))
            .sum();
        let (weak, lately) = regroup(t, own, self.weak);
        if self.weak != weak
            || self
                .post
                .is_none_or(|(at, p)| now.saturating_sub(at) >= KEEP || !water(t.map, p))
        {
            self.post = post(t, foe, weak).map(|p| (now, p));
        }
        self.weak = weak;
        // A siege ship seldom comes alone.
        let siege = (t.intel.targets.iter())
            .find(|e| afloat(t, e) && super::besieges(t, e.object.code, e.center()))
            .map(|e| e.center());
        let gathers = if let Some(p) = siege.filter(|_| t.policy.knobs.on("siege-muster")) {
            let enough = patient(self.fighting, own, divers(t, Some(p)));
            let (since, waits) = gathers(self.muster, now, self.fighting, enough);
            self.muster = since;
            waits
        } else {
            // It may only be out of sight.
            self.muster = (self.muster).filter(|&at| now.saturating_sub(at) < MUSTER);
            self.muster.is_some()
        };
        // Whoever lies in front of the enemy yard comes back for a base under
        // fire, but not for a single submarine that looks around.
        let lair = (t.intel.lurker.lair)
            .filter(|_| t.policy.knobs.on("lurker-hunt"))
            .or_else(|| trail(t, own))
            .filter(|_| !gathers);
        let last = self.last;
        let alarm = lead.is_some() && !last
            || weak
            || lair.is_some()
            || t.intel.targets.iter().any(|e| {
                let p = e.center();
                afloat(t, e)
                    && (shells(t, e.object.code, p)
                        || TRANSPORT.contains(&e.object.code) && !afar(p, t.w.home, GUARD))
            });
        let dolphins: Vec<_> = ships
            .iter()
            .filter(|x| x.1.code == DOLPHIN)
            .copied()
            .collect();
        if let Some(x) = ships.first() {
            self.basin.survey(t, x.1.pos);
        }
        self.blockade
            .plan(t, &self.basin, &dolphins, (alarm, last), tasks, out);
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
                    || shells(t, e.object.code, p)
            })
            .filter(|e| {
                let p = e.center();
                let foe = guns(t, p);
                let boat = TRANSPORT.contains(&e.object.code);
                let ready = !t.policy.knobs.on("pack-patience")
                    || boat && home(p)
                    || patient(self.fighting, own, divers(t, Some(p)))
                    || pressed(t, p);
                accepts(self.fighting, own, foe, home(p)) && ready
                    || shells(t, e.object.code, p) && dares(own, foe) && !gathers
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
        // One deck is enough for a lone derrick, if nobody dives around it.
        let sweep = last && lately == 0 && !decks.is_empty();
        let siege = decks.len() >= 2 && wolves >= 4;
        // Two decks and a screen open fire from far away. While nobody dives
        // around here they also strike without one, so that the planes work
        // when the screen leads the robots to the shore.
        let alone = decks.len() >= 2 && lately == 0 && prey.is_empty();
        let striking = (siege && screen >= 4 || alone || sweep) && {
            let decks: Vec<_> = ships
                .iter()
                .filter(|x| CAPITAL.contains(&x.1.code))
                .map(|x| (x.0, x.1))
                .collect();
            self.decks.plan(t, &self.basin, &decks, tasks, out)
        };
        for &(id, u, s) in &ships {
            let launcher = CAPITAL.contains(&u.code);
            if launcher && striking {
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
                    let boat = TRANSPORT.contains(&e.object.code) || shells(t, e.object.code, p);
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
                    && !(t.policy.knobs.on("dock-stand") && stands(home(at), u.pos.d(at)))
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
                // Nobody sees the ship that sinks the yard until a dolphin is
                // eight cells away.
                .or(lair
                    .filter(|_| !launcher)
                    .map(|p| super::naval::water_step_toward(t, u.pos, p).unwrap_or(p)))
                // The cruiser follows the hunt at the range of its missiles.
                .or(threat.filter(|&p| u.code == CRUISER && afar(p, u.pos, 8)))
                .or(threat.filter(|_| u.code == CRUISER).map(|_| u.pos))
                .or(middle.filter(|_| siege && !launcher))
                .or(self.post.map(|x| x.1))
            else {
                // Left alone it would sail to the nearest enemy, one of eight
                // that went down in front of his yard.
                if t.policy.knobs.on("orphan-pack") {
                    tasks.occupied.insert(id);
                }
                continue;
            };
            tasks.occupied.insert(id);
            if afar(u.pos, to, 4) {
                tasks.events.push(if lead.is_some() {
                    "pack_lead"
                } else if lair.is_some() {
                    "pack_search"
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
    fn nobody_turns_around_under_fire_in_front_of_the_own_yard() {
        assert!(stands(true, 49) && stands(true, FIRING * FIRING));
        assert!(!stands(true, FIRING * FIRING + 1), "time to gather");
        assert!(!stands(false, 49), "at sea the pack keeps together");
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

    /// The row in which the enemy units of these tests are dreadnoughts.
    const SIEGE: i32 = 3;
    /// Those that were seen a moment ago, and those that were seen long ago.
    const FRESH: i32 = 2;
    const STALE: i32 = 1;
    /// Submarines in the fifth row, which nobody sees at the moment.
    const DIVED: i32 = 0;

    /// Dolphins that nobody else may send away, and the farthest cell to which
    /// one of them sails.
    fn waits(yard: bool, switches: &[&str]) -> (usize, i32) {
        let (held, far, _) = meets(yard, &[], switches);
        (held, far)
    }

    /// The same with enemy units at these places, and how many are hunted.
    fn meets(yard: bool, robots: &[(i32, i32)], switches: &[&str]) -> (usize, i32, usize) {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=DLPH\n2=ROBO\n3=DRED\n4=SUB\n[BuildingTypes]\n1=GACNST\n2=GAYARD\n3=NAYARD\n\
             [DRED]\nStrength=800\nCost=2000\nNaval=yes\nSpeed=4\nPrimary=Zap\n\
             [SUB]\nStrength=600\nCost=1000\nNaval=yes\nSpeed=4\nPrimary=Zap\n\
             [ROBO]\nStrength=180\nCost=600\nPrimary=Zap\n[Zap]\nDamage=60\nROF=60\nRange=6\n\
             Warhead=Wave\nProjectile=Sonic\n[Wave]\nVerses=100%,100%,100%,100%,80%,80%,100%,60%,60%,100%,100%\n\
             [Sonic]\nAG=yes\n[DLPH]\nPrimary=Zap\nStrength=200\nNaval=yes\nSpeed=8\nMovementZone=Water\nSpeedType=Float\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n\
             [GAYARD]\nStrength=1000\nNaval=yes\nFactory=UnitType\n\
             [NAYARD]\nStrength=1000\nNaval=yes\nFactory=UnitType\n",
        );
        let units: Vec<_> = (0..4)
            .map(|i| {
                serde_json::json!({"id":format!("d{i}"),"type":"DLPH","category":"vehicle",
                    "x":30,"y":4 + i,"health":100,"capabilities":["march","attack_march"]})
            })
            .collect();
        let mut houses = vec![serde_json::json!({"id":"h","type":"GACNST",
            "category":"building","x":5,"y":5,"health":100})];
        if yard {
            houses.push(serde_json::json!({"id":"y","type":"GAYARD",
                "category":"building","x":14,"y":5,"health":100}));
        }
        let mut foes = vec![
            serde_json::json!({"id":"e","type":"NAYARD","category":"building",
            "x":60,"y":5,"health":100}),
        ];
        // Rows above the island stand for dreadnoughts.
        let (ghosts, robots): (Vec<&(i32, i32)>, Vec<_>) = robots
            .iter()
            .partition(|p| [FRESH, STALE, DIVED].contains(&p.1));
        let (sieges, robots): (Vec<&(i32, i32)>, Vec<_>) =
            robots.into_iter().partition(|p| p.1 == SIEGE);
        foes.extend(sieges.iter().enumerate().map(|(i, p)| {
            serde_json::json!({"id":format!("s{i}"),"type":"DRED","category":"vehicle",
                "x":p.0,"y":p.1,"health":100})
        }));
        foes.extend(robots.iter().enumerate().map(|(i, p)| {
            serde_json::json!({"id":format!("r{i}"),"type":"ROBO","category":"vehicle",
                "x":p.0,"y":p.1,"health":100})
        }));
        let v = serde_json::json!({"tick":125,"frame":2_000,"rally":[5,5],"units":units,
            "actions":[],"buildings":houses,"terrain":[],"neutralBuildings":[],"production":[],
            "enemies":foes,
            "exploredTerrain":(0..12).map(|y| serde_json::json!({"x":0,"y":y,
                "cells":format!("{}{}{}", "0".repeat(12), "2".repeat(43), "0".repeat(15))}))
                .collect::<Vec<_>>()});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        map.atlas.opposite = Some(Cell(60, 5));
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.directive.opening = crate::campaign::Opening::Island;
        for p in &ghosts {
            intel.knowledge.contacts.push(crate::memory::Contact {
                trail: Default::default(),
                owner: "foe".into(),
                code: if p.1 == DIVED { "SUB" } else { "DRED" }.into(),
                cell: Cell(p.0, if p.1 == DIVED { 5 } else { SIEGE }),
                previous: None,
                seen: if p.1 == STALE { 1_000 } else { 1_900 },
                first: 900,
                fixed: false,
                quality: 100,
                health: 100,
                value: 2_000,
                category: "vehicle".into(),
            });
        }
        let mut policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
            .unwrap()
            .policy;
        policy.sealed = true;
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let mut tasks = Activity::default();
        let mut out = vec![];
        Pack::default().plan(&t, None, &mut tasks, &mut out);
        let far = (out.iter())
            .filter_map(|(_, o)| match o {
                Intent::Route(_, to, _) => Some(to.0),
                _ => None,
            })
            .max();
        let hunts = |e: &&&str| matches!(**e, "pack_hunt" | "pack_ram" | "pack_search");
        (
            tasks.occupied.len(),
            far.unwrap_or(0),
            tasks.events.iter().filter(hunts).count(),
        )
    }

    #[test]
    fn a_ship_that_shells_the_fleet_is_prey() {
        assert_eq!(meets(true, &[(54, SIEGE)], &[]).2, 4);
        assert_eq!(meets(true, &[(54, 5)], &[]).2, 0, "a robot has no such gun");
        let off = ["--ablate", "counter-battery"];
        assert_eq!(meets(true, &[(54, SIEGE)], &off).2, 0);
        // Between two glances the pack goes on to where it lay.
        let away = meets(true, &[(54, FRESH)], &[]).2;
        assert_eq!(away, 3, "one of them may look around");
        assert_eq!(meets(true, &[(54, STALE)], &[]).2, 0);
        assert_eq!(meets(true, &[(54, FRESH)], &off).2, 0);
    }

    #[test]
    fn robots_on_the_water_are_prey() {
        assert_eq!(meets(true, &[(34, 5)], &[]).2, 4);
        assert_eq!(meets(true, &[], &[]).2, 0);
        assert_eq!(meets(true, &[(8, 5)], &[]).2, 0, "ashore no ship helps");
        assert_eq!(meets(true, &[(54, 5)], &[]).2, 0, "too far away");
        let off = ["--ablate", "hover-prey"];
        assert_eq!(meets(true, &[(34, 5)], &off).2, 0);
    }

    #[test]
    fn the_pack_counts_the_submarines_that_nobody_sees() {
        let dived = |n: usize, at: i32| -> Vec<(i32, i32)> {
            let mut all = vec![(at, 5)];
            all.extend(vec![(at, DIVED); n]);
            all
        };
        assert_eq!(meets(true, &dived(0, 41), &[]).2, 4);
        assert_eq!(meets(true, &dived(5, 41), &[]).2, 0, "five wait there");
        let off = ["--ablate", "pack-patience"];
        assert_eq!(meets(true, &dived(5, 41), &off).2, 4);
        assert_eq!(meets(true, &dived(5, 36), &[]).2, 4, "they shoot already");
        assert_eq!(meets(true, &dived(5, 20), &[]).2, 4, "that is at the yard");
        assert!(patient(true, 50, 100) && !patient(false, 50, 100));
        assert!(patient(false, 0, 0), "nobody dives");
    }

    #[test]
    fn the_pack_gathers_before_it_meets_an_escort() {
        // Too few of them wait, attack all together, and count again.
        let wait = |since, now, fighting| gathers(since, now, fighting, false);
        assert_eq!(wait(None, 5_000, false), (Some(5_000), true));
        assert_eq!(wait(Some(5_000), 7_399, false), (Some(5_000), true));
        assert_eq!(wait(Some(5_000), 7_400, false), (Some(5_000), false));
        assert_eq!(wait(Some(5_000), 8_400, true), (Some(5_000), false));
        assert_eq!(wait(Some(5_000), 8_400, false), (Some(8_400), true));
        assert_eq!(gathers(Some(5_000), 5_100, false, true), (None, false));
        // A dreadnought in reach of the island, with and without submarines.
        let escort = |n: usize| -> Vec<(i32, i32)> {
            let mut all = vec![(40, SIEGE)];
            all.extend(vec![(40, DIVED); n]);
            all
        };
        assert_eq!(meets(true, &escort(0), &[]).2, 4);
        assert_eq!(meets(true, &escort(5), &[]).2, 0);
        let off = ["--ablate", "siege-muster"];
        assert_eq!(meets(true, &escort(5), &off).2, 4);
    }

    #[test]
    fn a_pack_without_a_yard_stays_with_the_island() {
        let (held, far) = waits(false, &[]);
        assert_eq!(held, 3, "one of them may look around");
        assert!((1..=40).contains(&far), "{far}");
        assert_eq!(waits(true, &[]).0, 3, "the yard changes nothing");
        // That is how eight dolphins sailed to the enemy yard.
        assert_eq!(waits(false, &["--ablate", "orphan-pack"]).0, 0);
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
