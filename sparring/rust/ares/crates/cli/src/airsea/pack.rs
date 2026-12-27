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
/// Ship against planes and missiles.
const CRUISER: &str = "AEGIS";
const DOGS: &[&str] = &["ADOG", "DOG"];
/// Cells between the post and the own shore.
const BEACH: i32 = 6;
/// How long a post is kept.
const KEEP: u32 = 240;
const DOLPHIN: &str = "DLPH";
/// Cells from which a dolphin swims up to a warship before it sings.
const RAM: i32 = 9;
/// Cells around a warship within which a ship counts as part of the fight.
const FRAY: i32 = 7;

#[derive(Default)]
pub(super) struct Pack {
    post: Option<(u32, Cell)>,
    fighting: bool,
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

fn post(t: &Turn, foe: Option<Cell>) -> Option<Cell> {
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
            let ahead = foe.map_or(0, |p| c.d(p).isqrt());
            (ahead * 2 + c.d(dock).isqrt(), c)
        })
}

fn afloat(t: &Turn, e: &Target) -> bool {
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
fn guns(t: &Turn, p: Cell) -> i64 {
    t.intel
        .targets
        .iter()
        .filter(|e| afloat(t, e) && !afar(e.center(), p, PARTY))
        .map(|e| i64::from(strength(e.stats, e.object.hp.unwrap_or(100))))
        .sum()
}

/// Whether too few are at the fight for the square law to be on our side.
fn ahead(there: usize, pack: usize) -> bool {
    there * 3 < pack * 2
}

/// The beam grows from the dolphin to its target and lies on the last cell only
/// for a moment. Next to the hull the same wave stays two to three times as
/// long on it, which decides a fight against submarines.
fn closes(t: &Turn, u: Object, e: &Target) -> bool {
    let way = u.pos.d(e.center());
    t.policy.knobs.on("dolphin-ram")
        && u.code == DOLPHIN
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
        if self
            .post
            .is_none_or(|(at, p)| now.saturating_sub(at) >= KEEP || !water(t.map, p))
        {
            self.post = post(t, foe).map(|p| (now, p));
        }
        let center = {
            let n = ships.len() as i32;
            let sum = ships
                .iter()
                .fold((0, 0), |a, x| (a.0 + x.1.pos.0, a.1 + x.1.pos.1));
            Cell(sum.0 / n, sum.1 / n)
        };
        let own: i64 = ships
            .iter()
            .map(|(_, u, s)| i64::from(strength(*s, u.hp.unwrap_or(100))))
            .sum();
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
                boat && home(p) || shelled(p) || !afar(p, anchor, LEASH)
            })
            .filter(|e| {
                let p = e.center();
                accepts(self.fighting, own, guns(t, p), home(p))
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
                    let boat = TRANSPORT.contains(&e.object.code);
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
                if closes(t, u, e) {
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
