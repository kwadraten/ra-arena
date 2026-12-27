//! Commandos swim, drop a soldier with every shot and a house with one charge.
//! A team of them empties an island that is guarded by riflemen, long before
//! the first main ship is ready. Coils, towers and tanks stop them, so they go
//! early, go together and walk around the guns.
use super::{
    busy,
    landing::{COMMANDOS, afar, berth, goal},
    water,
};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::Kind,
    strategic::Target,
    world::{Cell, Object, text},
};
use ares_search::SCALE;
use ares_tasks::Actor;

/// Commandos that go with one group of robots.
pub(crate) const TEAM: usize = 3;
/// Cells around home in which they still wait for each other.
const HOME: i32 = 22;
/// Cells within which a soldier is shot before anything else is done.
const SIGHT: i32 = 8;
/// Cells within which a house is worth the walk.
const WALK: i32 = 26;

#[derive(Default)]
pub(super) struct Swimmers {
    /// Everybody at home leaves. Identical men in one cell cannot be told apart
    /// from step to step, so the order belongs to the place and not to the man.
    leaving: bool,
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

impl Swimmers {
    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        robots: bool,
        rally: Option<Cell>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        if !t.policy.knobs.on("sea-commandos") || !crate::economy::harbour::active(t) {
            return;
        }
        let team: Vec<(Actor, Object<'a>)> = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| COMMANDOS.contains(&u.code) && !busy(**id, **u, tasks, out))
            .map(|(&id, &u)| (id, u))
            .collect();
        let home = t.w.home;
        let waiting = team
            .iter()
            .filter(|x| !afar(x.1.pos, home, HOME) && !water(t.map, x.1.pos))
            .count();
        self.leaving = waiting > 0 && (self.leaving || leaves(waiting, robots));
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
            let order = |e: &Target| {
                t.w.actions(u)
                    .find(|a| text(a, "kind") == "attack" && text(a, "target") == e.object.id)
            };
            // Every shot kills, so two of them never aim at the same man.
            let prey = t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && soldier(e))
                .filter(|e| !afar(e.center(), u.pos, SIGHT))
                .filter_map(|e| Some((e, order(e)?)))
                .min_by_key(|(e, _)| {
                    (
                        shot.contains(&e.object.id),
                        u.pos.d(e.center()),
                        e.object.id,
                    )
                });
            if let Some((e, a)) = prey {
                shot.push(e.object.id);
                tasks.occupied.insert(id);
                tasks.events.push("swim_fire");
                out.push((217, Intent::Offered(a)));
                continue;
            }
            let gone = self.leaving || afar(u.pos, home, HOME) || water(t.map, u.pos);
            if gone && rally.is_none() && u.can("plant_c4") {
                let house = houses
                    .iter()
                    .filter(|(e, _)| !afar(e.center(), u.pos, WALK))
                    .filter(|(e, _)| !mined.contains(&e.object.id))
                    .min_by_key(|(e, n)| {
                        let kind = t.book.kind(e.object.code);
                        let way = i64::from(u.pos.d(e.center()).isqrt());
                        // The tower itself is one of the guns around it.
                        (price(way, kind, *n), e.object.id)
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
                rally.or_else(|| goal(t, u.pos)).unwrap_or(home)
            } else {
                t.w.bases
                    .iter()
                    .find(|b| t.book.kind(b.code) == Kind::Dock)
                    .map_or(home, |b| b.pos)
            };
            // Whoever idles here would join the next land front one by one.
            tasks.occupied.insert(id);
            if afar(u.pos, to, if gone { 3 } else { 6 }) && (gone || afar(u.pos, home, HOME / 3)) {
                tasks.events.push("swim_go");
                out.push((207, Intent::Route(u, berth(t, to, u.pos), false)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_team_leaves_together_and_a_single_man_only_with_the_robots() {
        assert!(leaves(2 * TEAM, false));
        assert!(!leaves(TEAM, false));
        assert!(leaves(1, true));
        assert!(!leaves(0, true));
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
