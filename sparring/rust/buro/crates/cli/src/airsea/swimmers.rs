//! Commandos swim, drop a soldier with every shot and a house with one charge.
//! A team of them empties an island that is guarded by riflemen, long before
//! the first main ship is ready. Coils, towers and tanks stop them, so they go
//! early, go together and walk around the guns.
use super::{
    available,
    blow::{Blow, blow},
    fuse::{self, Duty},
    landing::{COMMANDOS, HOME, afar, berth, goal},
    water,
};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::Kind,
    strategic::Target,
    world::{Cell, Object},
};
use buro_search::SCALE;
use buro_tasks::Actor;

/// Commandos that go with one group of robots.
pub(crate) const TEAM: usize = 3;
/// Cells within which a soldier is shot before anything else is done.
const SIGHT: i32 = 8;
/// Cells within which a house is worth the walk.
const WALK: i32 = 26;

#[derive(Default)]
pub(super) struct Swimmers {
    /// Everybody at home leaves. Identical men in one cell cannot be told apart
    /// from step to step, so the order belongs to the place and not to the man.
    leaving: bool,
    /// Somebody is out looking for the enemy, and how many never came back.
    out: bool,
    lost: usize,
    /// The derrick whose guards two men shoot, how many of them have left, and
    /// how many such pairs never came back.
    patrol: Option<Cell>,
    sent: usize,
    fallen: usize,
}

/// Men who clear the way to a guarded derrick.
pub(crate) const PAIR: usize = 2;
/// Pairs that may be lost on that.
const PAIRS: usize = 2;

/// Men that may be spent on the search for the enemy base.
const SCOUTS: usize = 2;
/// Men who stay at home meanwhile. The first boats full of conscripts arrive
/// about when the first commando would be on the far side of the sea.
pub(super) const GUARD: usize = 2;

/// The man who looks for the enemy while nobody knows where he lives. Without
/// that neither a ship nor a landing has a goal. Men in one cell cannot be told
/// apart, so it is always the one closest to the place to look at.
fn scout(team: &[(Actor, Object)], to: Cell) -> Option<Actor> {
    team.iter()
        .min_by_key(|(id, u)| (u.pos.d(to), *id))
        .map(|x| x.0)
}

/// The rules call only dolphins and squids organic, so that mark does not
/// tell a man from a machine.
pub(super) fn soldier(e: &Target) -> bool {
    e.object.category == "infantry" && !e.stats.air
}

/// Whether the waiting ones leave now. A single sentry gun stops a small team,
/// so they go together with the robots, whose hulls draw the fire. Only twice
/// a team goes alone.
fn leaves(waiting: usize, robots: bool) -> bool {
    waiting >= 2 * TEAM || robots && waiting > 0
}

/// What a house is worth, in cells of detour. Without a barracks no new guards
/// appear, and without factories and yard nothing is ever rebuilt.
fn worth(kind: Kind) -> i64 {
    match kind {
        Kind::Barracks => 16,
        Kind::Factory | Kind::ConYard => 13,
        Kind::Superweapon | Kind::Refinery | Kind::Dock => 9,
        Kind::Radar | Kind::Lab | Kind::Power => 7,
        Kind::Defense => 4,
        _ => 0,
    }
}

/// Lower is better. A sentry gun needs three bursts for a man, so a covered
/// door is left to the robots while any other house is in reach.
fn price(way: i64, kind: Kind, guns: usize) -> i64 {
    way + 40 * guns as i64 - worth(kind)
}

/// Fixed guns that reach this cell.
fn guns(t: &Turn, at: Cell) -> usize {
    t.intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| c.fixed)
        .filter(|c| {
            let s = t.book.get(&c.code, &c.category, 0, None);
            let shot = s.primary;
            shot.base > 0 && shot.ground && !afar(c.cell, at, shot.range / SCALE + 2)
        })
        .count()
}

/// Whether a man alone finds something to do against the last houses: one that
/// no gun covers, or a place that nobody has looked at. In front of three guns
/// he dies, and the next one behind him, for the price of two robots each.
pub(super) fn open(t: &Turn) -> bool {
    let mut houses = (t.intel.knowledge.contacts.iter())
        .filter(|c| c.fixed)
        .peekable();
    !t.policy.knobs.on("last-storm")
        || houses.peek().is_none()
        || houses.any(|c| guns(t, c.cell) == 0)
}

impl Swimmers {
    /// Who clears the way to a derrick, and which one. They stay beside it and
    /// keep it, until another one is guarded.
    fn hunters(
        &mut self,
        t: &Turn,
        team: &[(Actor, Object)],
        waiting: usize,
    ) -> Option<(Vec<Actor>, Cell)> {
        let away = team.len() - waiting;
        if self.sent > 0 && away == 0 {
            self.fallen += 1;
            self.sent = 0;
            self.patrol = None;
        }
        let next = super::outing::guarded(t).filter(|_| self.fallen < PAIRS);
        // One man always stays behind for the boats.
        if self.patrol.is_some() || waiting > PAIR {
            self.patrol = next.or(self.patrol);
        }
        let to = self.patrol?;
        self.sent = away.min(PAIR);
        let many = if self.sent > 0 { self.sent } else { PAIR };
        let mut near: Vec<_> = team.iter().map(|(id, u)| (u.pos.d(to), *id)).collect();
        near.sort_unstable();
        near.truncate(many);
        Some((near.into_iter().map(|x| x.1).collect(), to))
    }

    /// Return the size of the available escort. Home guards and passengers
    /// cannot also fill places in the group crossing the sea.
    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        robots: bool,
        rally: Option<Cell>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        screen: &super::beach::Screen,
    ) -> usize {
        if !t.policy.knobs.on("sea-commandos") || !crate::campaign::island::active(t) {
            return 0;
        }
        let team: Vec<(Actor, Object<'a>)> = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| COMMANDOS.contains(&u.code) && available(**id, **u, tasks, out))
            .map(|(&id, &u)| (id, u))
            .collect();
        let home = t.w.home;
        let free;
        let away_team = if team.iter().any(|(id, _)| screen.held(*id)) {
            free = team
                .iter()
                .copied()
                .filter(|(id, _)| !screen.held(*id))
                .collect::<Vec<_>>();
            &free
        } else {
            &team
        };
        let waiting = away_team
            .iter()
            .filter(|x| !afar(x.1.pos, home, HOME) && !water(t.map, x.1.pos))
            .count();
        self.leaving = waiting > 0 && (self.leaving || leaves(waiting, robots));
        let away = away_team.len() > waiting;
        self.lost += usize::from(self.out && !away);
        self.out &= away;
        let pair = if self.leaving || self.out || rally.is_some() {
            self.patrol = None;
            self.sent = 0;
            None
        } else {
            self.hunters(t, away_team, waiting)
        };
        let search = (t.map.atlas.opposite)
            .filter(|_| t.map.atlas.unsettled && t.policy.knobs.on("sea-scout"))
            .filter(|_| self.lost < SCOUTS && (away || waiting > GUARD));
        let eyes = search.and_then(|to| Some((scout(away_team, to)?, to)));
        let houses: Vec<(&Target, usize)> = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && e.stats.building)
            .map(|e| (e, guns(t, e.center())))
            .collect();
        let mut shot: Vec<&str> = vec![];
        let mut mined: Vec<&str> = vec![];
        for &(id, u) in &team {
            let s = t.book.profile(u);
            match fuse::duty(t, u, &s) {
                Some(Duty::Leave(to)) => {
                    tasks.occupied.insert(id);
                    tasks.events.push("swim_clear");
                    out.push((214, Intent::Route(u, berth(t, to, u.pos), false)));
                    continue;
                }
                Some(Duty::Wait) => {
                    tasks.occupied.insert(id);
                    continue;
                }
                _ => {}
            }
            // Every shot kills, so two of them never aim at the same man.
            let prey = t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && soldier(e))
                .filter(|e| !afar(e.center(), u.pos, SIGHT))
                .filter_map(|e| Some((e, blow(t, u, e)?)))
                .min_by_key(|(e, _)| {
                    (
                        shot.contains(&e.object.id),
                        u.pos.d(e.center()),
                        e.object.id,
                    )
                });
            if let Some((e, order)) = prey {
                shot.push(e.object.id);
                tasks.occupied.insert(id);
                tasks.events.push("swim_fire");
                if let Blow::Give(order) = order {
                    out.push((217, order));
                }
                continue;
            }
            if let Some(post) = screen.sentry(id) {
                tasks.occupied.insert(id);
                tasks.events.push("swim_reserve");
                if afar(u.pos, post, 4) {
                    if u.can("march") && !u.moving_to(post) {
                        out.push((207, Intent::Route(u, post, false)));
                    }
                } else {
                    super::beach::halt(t, u, post, out);
                }
                continue;
            }
            if let Some((men, to)) = &pair
                && men.contains(&id)
            {
                tasks.occupied.insert(id);
                if afar(u.pos, *to, 4) {
                    tasks.events.push("swim_guard");
                    out.push((207, Intent::Route(u, berth(t, *to, u.pos), false)));
                }
                continue;
            }
            let looks = eyes.filter(|x| x.0 == id).map(|x| x.1);
            let gone = self.leaving || afar(u.pos, home, HOME) || water(t.map, u.pos);
            self.out |= looks.is_some() && gone;
            let gone = gone || looks.is_some();
            if gone && rally.is_none() && u.can("plant_c4") {
                let house = houses
                    .iter()
                    .filter(|(e, _)| !afar(e.center(), u.pos, WALK))
                    .filter(|(e, _)| !mined.contains(&e.object.id))
                    // One charge ends a reactor, with the man beside it.
                    .filter(|(e, _)| fuse::sacrifice(t, u, &s, e))
                    .min_by_key(|(e, n)| {
                        let kind = t.book.kind(e.object.code);
                        let way = i64::from(u.pos.d(e.center()).isqrt());
                        // The tower itself is one of the guns around it.
                        let more = fuse::detour(t, e.object.code, e.center());
                        (price(way, kind, *n) - i64::from(more), e.object.id)
                    });
                if let Some((e, _)) = house {
                    mined.push(e.object.id);
                    tasks.occupied.insert(id);
                    tasks.events.push("swim_charge");
                    out.push((216, Intent::Interact(u, "plant_c4", e.object)));
                    continue;
                }
            }
            let to = if gone {
                rally
                    .filter(|_| looks.is_none())
                    .or(looks)
                    .or_else(|| goal(t, u.pos))
                    .unwrap_or(home)
            } else {
                t.w.bases
                    .iter()
                    .find(|b| t.book.kind(b.code) == Kind::Dock)
                    .map_or(home, |b| b.pos)
            };
            // Whoever idles here would join the next land front one by one.
            tasks.occupied.insert(id);
            if afar(u.pos, to, if gone { 3 } else { 6 }) && (gone || afar(u.pos, home, HOME / 3)) {
                tasks.events.push(if looks.is_some() {
                    "swim_scout"
                } else {
                    "swim_go"
                });
                out.push((207, Intent::Route(u, berth(t, to, u.pos), false)));
            }
        }
        away_team.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::Policy;

    #[test]
    fn a_team_leaves_together_and_a_single_man_only_with_the_robots() {
        assert!(leaves(2 * TEAM, false));
        assert!(!leaves(TEAM, false));
        assert!(leaves(1, true));
        assert!(!leaves(0, true));
    }

    /// What commandos at these cells do while the enemy may sit at (60, 5).
    fn moves(at: &[(i32, i32)], unsettled: bool, plan: &mut Swimmers) -> Vec<(Cell, bool)> {
        let book = crate::rules::tests::compile(
            "[General]\n[InfantryTypes]\n1=GHOST\n[BuildingTypes]\n1=GACNST\n2=GAYARD\n\
             [GHOST]\nStrength=125\nCost=1000\nSpeed=5\n[GACNST]\nConstructionYard=yes\n\
             Strength=1000\n[GAYARD]\nStrength=1000\nNaval=yes\nFactory=UnitType\n",
        );
        let units: Vec<_> = (at.iter().enumerate())
            .map(|(i, (x, y))| {
                serde_json::json!({"id":format!("g{i}"),"type":"GHOST","category":"infantry",
                    "x":x,"y":y,"health":100,"capabilities":["march"]})
            })
            .collect();
        let v = serde_json::json!({"tick":1,"frame":16,"rally":[5,5],"units":units,"actions":[],
            "buildings":[{"id":"h","type":"GACNST","category":"building","x":5,"y":5,"health":100}],
            "terrain":[],"neutralBuildings":[],"production":[],"enemies":[],
            "exploredTerrain":(0..12).map(|y| serde_json::json!({"x":0,"y":y,
                "cells":format!("{}{}{}", "0".repeat(12), "2".repeat(43), "0".repeat(15))}))
                .collect::<Vec<_>>()});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        map.atlas.opposite = Some(Cell(60, 5));
        map.atlas.unsettled = unsettled;
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.directive.opening = crate::campaign::Opening::Island;
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy: Policy {
                sealed: true,
                ..Default::default()
            },
        };
        let mut tasks = Activity::default();
        let mut out = vec![];
        plan.plan(&t, false, None, &mut tasks, &mut out, &Default::default());
        out.iter()
            .filter_map(|(_, o)| match o {
                Intent::Route(u, to, _) => Some((u.pos, to.0 > 40)),
                _ => None,
            })
            .collect()
    }

    /// Men sent to the derrick at (60, 5) over three steps, while this enemy
    /// stands beside it, and how many stay behind.
    fn cleared(men: i32, foe: Option<(&str, usize)>, switches: &[&str]) -> (usize, usize) {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=GHOST\n2=E2\n[VehicleTypes]\n1=HTNK\n[BuildingTypes]\n1=GACNST\n\
             2=NALASR\n3=CAOILD\n[GHOST]\nStrength=125\nCost=1000\nSpeed=5\n\
             [E2]\nStrength=125\nPrimary=Gun\n[HTNK]\nStrength=400\nPrimary=Gun\n\
             [NALASR]\nStrength=400\nPrimary=Gun\n[CAOILD]\nStrength=1000\n\
             [Gun]\nDamage=20\nROF=20\nRange=5\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,\
             100%,100%,100%,100%,100%,100%,100%\n\
             [GACNST]\nConstructionYard=yes\nFactory=BuildingType\nStrength=1000\n",
        );
        let units: Vec<_> = (0..men)
            .map(|i| {
                serde_json::json!({"id":format!("g{i}"),"type":"GHOST","category":"infantry",
                    "x":6 + i,"y":6,"health":100,"capabilities":["march"]})
            })
            .collect();
        let v = serde_json::json!({"tick":900,"frame":14_400,"rally":[5,5],"units":units,
            "actions":[],"terrain":[],"neutralBuildings":[],"production":[],"enemies":[{"id":"o",
                "type":"CAOILD","category":"building","x":60,"y":5,"health":100}],
            "buildings":[{"id":"h","type":"GACNST","category":"building","x":5,"y":5,"health":100}],
            "exploredTerrain":(0..12).map(|y| serde_json::json!({"x":0,"y":y,
                "cells":format!("{}{}{}", "0".repeat(12), "2".repeat(43), "0".repeat(15))}))
                .collect::<Vec<_>>()});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        map.atlas.islets = vec![Cell(60, 5)];
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.directive.opening = crate::campaign::Opening::Island;
        if let Some((code, n)) = foe {
            for _ in 0..n {
                intel.knowledge.contacts.push(crate::memory::Contact {
                    trail: Default::default(),
                    owner: "foe".into(),
                    code: code.into(),
                    cell: Cell(62, 5),
                    previous: None,
                    seen: 14_000,
                    first: 13_000,
                    fixed: code == "NALASR",
                    quality: 100,
                    health: 100,
                    value: 100,
                    category: match code {
                        "E2" => "infantry",
                        "HTNK" => "vehicle",
                        _ => "building",
                    }
                    .into(),
                });
            }
        }
        let policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
            .unwrap()
            .policy;
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy: Policy {
                sealed: true,
                ..policy
            },
        };
        let mut plan = Swimmers::default();
        let mut sent = 0;
        for _ in 0..3 {
            let mut out = vec![];
            plan.plan(
                &t,
                false,
                None,
                &mut Activity::default(),
                &mut out,
                &Default::default(),
            );
            sent = (out.iter())
                .filter(|(_, o)| matches!(o, Intent::Route(_, to, _) if to.0 > 40))
                .count();
        }
        (sent, men as usize - sent)
    }

    #[test]
    fn a_pair_clears_a_derrick_that_only_soldiers_guard() {
        assert_eq!(cleared(4, Some(("E2", 3)), &[]), (2, 2));
        assert_eq!(cleared(3, Some(("E2", 3)), &[]), (2, 1), "one stays");
        assert_eq!(cleared(2, Some(("E2", 3)), &[]).0, 0, "nobody to spare");
        assert_eq!(cleared(4, Some(("E2", 7)), &[]).0, 0, "too many");
        assert_eq!(cleared(4, Some(("HTNK", 1)), &[]).0, 0);
        assert_eq!(cleared(4, Some(("NALASR", 1)), &[]).0, 0);
        assert_eq!(cleared(4, None, &[]).0, 0, "a boat can go there");
        let off = ["--ablate", "guard-hunt"];
        assert_eq!(cleared(4, Some(("E2", 3)), &off).0, 0);
    }

    #[test]
    fn one_man_looks_for_a_base_that_nobody_has_seen() {
        let mut s = Swimmers::default();
        assert!(moves(&[(8, 5), (9, 5)], true, &mut s).is_empty(), "guards");
        let men = [(8, 5), (9, 5), (7, 6)];
        assert_eq!(moves(&men, true, &mut s), [(Cell(9, 5), true)]);
        assert!(moves(&men, false, &mut Swimmers::default()).is_empty());
        // The same man goes on once he swims, and the others stay.
        let men = [(8, 5), (30, 5), (7, 6)];
        assert_eq!(moves(&men, true, &mut s), [(Cell(30, 5), true)]);
    }

    #[test]
    fn two_men_are_enough_for_the_search() {
        let mut s = Swimmers::default();
        let home = [(8, 5), (9, 5), (7, 6)];
        for lost in 0..SCOUTS {
            assert_eq!(moves(&home, true, &mut s).len(), 1, "{lost}");
            assert_eq!(moves(&[(30, 5)], true, &mut s).len(), 1, "{lost}");
            assert!(moves(&[], true, &mut s).is_empty());
        }
        assert!(moves(&home, true, &mut s).is_empty());
    }

    #[test]
    fn men_are_told_from_ships_and_houses() {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=E2\n[VehicleTypes]\n1=DLPH\n[BuildingTypes]\n1=NAHAND\n\
             [E2]\nStrength=125\nCost=100\n[DLPH]\nStrength=200\nOrganic=yes\nNaval=yes\n\
             [NAHAND]\nStrength=500\n",
        );
        let v = serde_json::json!({"tick":1,"frame":16,"rally":[5,5],"units":[],"buildings":[],"actions":[],"terrain":[],"neutralBuildings":[],"production":[],
            "enemies":[
                {"id":"a","type":"E2","category":"infantry","x":9,"y":9,"health":100},
                {"id":"b","type":"DLPH","category":"vehicle","x":10,"y":9,"health":100},
                {"id":"c","type":"NAHAND","category":"building","x":14,"y":9,"health":100}]});
        let w = crate::world::World::read(&v).unwrap();
        let seen = crate::strategic::Intel::read(&w, &book, Default::default());
        let men: Vec<&str> = (seen.targets.iter())
            .filter(|e| soldier(e))
            .map(|e| e.object.code)
            .collect();
        assert_eq!(men, ["E2"]);
        let dolphin = seen.targets.iter().find(|e| e.object.code == "DLPH");
        assert!(dolphin.is_some_and(|e| e.stats.organic), "not that mark");
    }

    #[test]
    fn the_door_without_guns_comes_first() {
        let barracks = price(6, Kind::Barracks, 0);
        assert!(barracks < price(6, Kind::Power, 0));
        assert!(barracks < price(6, Kind::Barracks, 1));
        // A quiet shed at the far end is worth the longer walk.
        assert!(price(24, Kind::Power, 0) < price(6, Kind::Barracks, 1));
        assert!(price(6, Kind::Power, 0) < price(6, Kind::Barracks, 2));
    }
}
