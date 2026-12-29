//! The first robot looks at the other shore before the others follow. The same
//! country sent six submarines in one match and forty riflemen in another. An
//! early crossing won against the first and lost everything to the second, and
//! nothing on the list of players tells them apart. One robot costs 600 and is
//! over there 3,000 frames before the group.
use super::{ROBOT, VANGUARD, afar, berth, odds};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::Stats,
    world::{Cell, Object},
};
use ares_search::SCALE;
use ares_tasks::Actor;
use std::collections::BTreeMap;

/// Cells from which it looks on.
const WATCH: i32 = 8;
/// Cells that it keeps beyond the range of whoever shoots at it.
const SPACE: i32 = 3;
/// Cells that it goes back at a time.
const BACK: i32 = 6;

/// Cells around the enemy seat in which somebody belongs to its guard.
const FIELD: i32 = 30;
/// Frames for which a soldier who left sight is taken to be there still.
const FRESH: u32 = 4_000;
/// The largest group that is ready before the first siege ship sails.
const MOST: usize = 10;

/// Somebody who shoots at robots over there.
struct Guard {
    stats: Stats,
    health: i32,
    seen: u32,
    /// The place of a gun, which can be seen to be gone.
    fixed: Option<Cell>,
}

/// What the first robot sees, and what follows from it.
#[derive(Default)]
pub(super) struct Watch {
    eye: Option<Actor>,
    guards: BTreeMap<String, Guard>,
    /// A house of the enemy came into view.
    met: bool,
    need: Option<usize>,
    /// The shore was too strong once. It does not get weaker by waiting.
    closed: bool,
}

/// Percentage of the group that has to be left after the fight with those who
/// were seen. More of them come out of the barracks meanwhile, and the houses
/// have to fall as well. Shores that were taken in the matches promised 74 and
/// more to seven robots, and the one on which eight were lost 23.
const LEFT: i64 = 60;

/// The smallest group that beats these guards without great losses, by the
/// square law with the armour on both sides.
fn quorum(robot: Stats, guards: &[(Stats, i32)]) -> Option<usize> {
    let left = |n: usize| odds(&vec![(robot, 100); n], guards);
    (VANGUARD..=MOST).find(|&n| left(n).is_some_and(|x| x >= LEFT))
}

/// Who looks on: the first robot, until the group sets sail.
fn pick(t: &Turn, old: Option<Actor>, sailing: bool) -> Option<Actor> {
    if !t.policy.knobs.on("hover-scout")
        || sailing
        || !crate::economy::harbour::bold(t)
        || !crate::economy::harbour::rush(t)
    {
        return None;
    }
    let robots = || (t.ids.units.iter()).filter(|(_, u)| u.code == ROBOT);
    robots()
        .map(|(&id, _)| id)
        .find(|&id| Some(id) == old)
        .or_else(|| robots().map(|(&id, _)| id).min())
}

impl Watch {
    /// Robots that the group needs, once the shore was seen.
    pub(super) fn need(&self) -> Option<usize> {
        self.need
    }

    pub(super) fn open(&self) -> Option<bool> {
        if self.closed {
            Some(false)
        } else {
            self.need.map(|_| true)
        }
    }

    /// Takes in what is in view and returns the robot that looks on.
    pub(super) fn update(&mut self, t: &Turn, sailing: bool) -> Option<Actor> {
        self.eye = pick(t, self.eye, sailing);
        let goal = t.map.atlas.opposite.filter(|_| self.eye.is_some())?;
        let now = t.w.frame;
        for e in t.intel.targets.iter().filter(|e| e.enemy) {
            if afar(e.center(), goal, FIELD) || e.stats.naval || e.stats.air || e.miner {
                continue;
            }
            self.met |= e.stats.building;
            if e.danger > 0 && e.stats.primary.ground {
                let guard = Guard {
                    stats: e.stats,
                    health: e.object.hp.unwrap_or(100),
                    seen: now,
                    fixed: e.stats.building.then(|| e.center()),
                };
                self.guards.insert(e.object.id.to_owned(), guard);
            }
        }
        self.guards.retain(|_, g| match g.fixed {
            Some(c) => g.seen == now || !t.map.visible(c),
            None => now.saturating_sub(g.seen) < FRESH,
        });
        let guards: Vec<_> = self.guards.values().map(|g| (g.stats, g.health)).collect();
        let need = quorum(t.book.get(ROBOT, "vehicle", 0, None), &guards);
        // A crowd settles it even if it keeps the robot out of sight of every
        // house. An empty beach says nothing before a house was seen.
        self.closed |= need.is_none();
        if self.met {
            self.need = need;
        }
        self.eye
    }
}

/// Where it goes next. It stops in sight of the enemy, and steps back from
/// those who could hit it.
fn step(at: Cell, home: Cell, goal: Cell, foes: &[(Cell, i32)]) -> Option<Cell> {
    let close = |&&(p, range): &&(Cell, i32)| !afar(p, at, range + SPACE);
    if foes.iter().any(|f| close(&f)) {
        let way = at.d(home).isqrt().max(1);
        let back = |a: i32, b: i32| a + (b - a) * BACK.min(way) / way;
        return Some(Cell(back(at.0, home.0), back(at.1, home.1)));
    }
    let seen = foes
        .iter()
        .any(|&(p, range)| !afar(p, at, range + SPACE + 2));
    (!seen && afar(at, goal, WATCH)).then_some(goal)
}

pub(super) fn steer<'a>(t: &Turn<'_, 'a>, u: Object<'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
    let Some(goal) = t.map.atlas.opposite else {
        return;
    };
    let me = t.book.profile(u);
    let foes: Vec<(Cell, i32)> = (t.intel.targets.iter())
        .filter(|e| e.enemy && e.danger > 0 && !e.stats.air && !e.miner)
        .filter(|e| e.stats.hit(&me).damage > 0)
        .map(|e| (e.center(), e.stats.primary.range / SCALE))
        .collect();
    if let Some(to) = step(u.pos, t.w.home, goal, &foes) {
        tasks.events.push("landing_scout");
        out.push((207, Intent::Route(u, berth(t, to, u.pos), false)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Cell = Cell(10, 10);
    const GOAL: Cell = Cell(90, 10);

    #[test]
    fn it_goes_on_until_it_sees_the_enemy() {
        assert_eq!(step(HOME, HOME, GOAL, &[]), Some(GOAL));
        assert_eq!(step(Cell(82, 10), HOME, GOAL, &[]), None, "near enough");
        // A rifleman hits at four cells. Beyond seven nobody turns around.
        let man = |x| [(Cell(x, 10), 4)];
        assert_eq!(step(Cell(60, 10), HOME, GOAL, &man(80)), Some(GOAL));
        assert_eq!(step(Cell(60, 10), HOME, GOAL, &man(68)), None);
    }

    #[test]
    fn it_steps_back_from_whoever_can_hit_it() {
        let man = [(Cell(66, 10), 4)];
        assert_eq!(step(Cell(60, 10), HOME, GOAL, &man), Some(Cell(54, 10)));
        // A coil reaches further.
        let coil = [(Cell(70, 10), 8)];
        assert_eq!(step(Cell(60, 10), HOME, GOAL, &coil), Some(Cell(54, 10)));
        assert_eq!(step(HOME, HOME, GOAL, &man), Some(GOAL), "far from here");
        assert_eq!(step(HOME, HOME, GOAL, &[(HOME, 4)]), Some(HOME));
    }

    /// Those who shoot at robots, with the numbers of the game.
    fn guard(code: &str, category: &str) -> (Stats, i32) {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=ROBO\n2=TTNK\n[InfantryTypes]\n1=E2\n2=DESO\n[BuildingTypes]\n1=NALASR\n\
             [ROBO]\nStrength=180\nArmor=heavy\nCost=600\nSpeed=10\nPrimary=Cannon\n\
             [TTNK]\nStrength=300\nArmor=heavy\nCost=1200\nSpeed=6\nPrimary=Bolt\n\
             [E2]\nStrength=125\nArmor=flak\nCost=100\nSpeed=4\nPrimary=Rifle\n\
             [DESO]\nStrength=150\nArmor=plate\nCost=600\nSpeed=4\nPrimary=Beam\n\
             [NALASR]\nStrength=400\nArmor=steel\nCost=500\nIsBaseDefense=yes\nPrimary=Vulcan\n\
             [Cannon]\nDamage=65\nROF=60\nRange=5\nWarhead=AP\nProjectile=Shell\n\
             [Bolt]\nDamage=135\nROF=75\nRange=4\nWarhead=Electric\nProjectile=Shell\n\
             [Rifle]\nDamage=15\nROF=25\nRange=4\nWarhead=SA\nProjectile=Shell\n\
             [Beam]\nDamage=125\nROF=50\nRange=6\nWarhead=Rad\nProjectile=Shell\n\
             [Vulcan]\nDamage=50\nROF=26\nRange=5.5\nWarhead=SA\nProjectile=Shell\n\
             [Shell]\nAG=yes\n\
             [AP]\nVerses=25%,25%,15%,75%,100%,100%,65%,45%,60%,60%,100%\n\
             [SA]\nVerses=100%,80%,80%,50%,25%,25%,75%,50%,25%,100%,100%\n\
             [Rad]\nVerses=100%,100%,100%,20%,15%,10%,0%,0%,0%,100%,100%\n\
             [Electric]\nVerses=100%,100%,100%,85%,100%,100%,50%,50%,50%,200%,100%\n",
        );
        (book.get(code, category, 0, None), 100)
    }

    #[test]
    fn the_square_law_tells_an_empty_shore_from_a_held_one() {
        let robot = guard("ROBO", "vehicle").0;
        let (gun, beam) = (guard("NALASR", "building"), guard("DESO", "infantry"));
        let (man, coil) = (guard("E2", "infantry"), guard("TTNK", "vehicle"));
        assert_eq!(quorum(robot, &[]), Some(VANGUARD), "nobody is at home");
        // What the first opponent had, and what the second one had.
        assert_eq!(quorum(robot, &[gun, gun, beam]), Some(VANGUARD));
        assert_eq!(
            quorum(robot, &[gun, man, man, man, man, man, man, coil, coil]),
            None
        );
        assert_eq!(quorum(robot, &vec![man; 25]), None);
        // A little more than seven can take.
        let more = quorum(robot, &[gun, gun, beam, coil]);
        assert!(more.is_none_or(|n| n > VANGUARD), "{more:?}");
    }

    #[test]
    fn a_shore_that_was_too_strong_stays_closed() {
        let mut w = Watch::default();
        assert_eq!((w.open(), w.need()), (None, None), "nobody was there yet");
        w.need = Some(8);
        assert_eq!(w.open(), Some(true));
        w.closed = true;
        assert_eq!(w.open(), Some(false));
    }
}
