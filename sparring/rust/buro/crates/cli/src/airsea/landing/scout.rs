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
use buro_search::SCALE;
use buro_tasks::Actor;

/// Cells from which it looks on.
const WATCH: i32 = 8;
/// Cells that it keeps beyond the range of whoever shoots at it.
const SPACE: i32 = 3;
/// Cells that it goes back at a time.
const BACK: i32 = 6;

/// Cells around the enemy seat in which somebody belongs to its guard.
const FIELD: i32 = 30;
/// The largest group that is ready before the first siege ship sails.
const MOST: usize = 10;

/// What the first robot sees, and what follows from it.
#[derive(Default)]
pub(super) struct Watch {
    eye: Option<Actor>,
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
fn pick(t: &Turn, old: Option<Actor>, sailing: bool, reported: bool) -> Option<Actor> {
    if !crate::economy::harbour::probes(t)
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
        // Once the scout reported, a lost one is not replaced. A new
        // observer would take a robot from the wave every few hundred frames.
        .or_else(|| {
            (!reported)
                .then(|| robots().map(|(&id, _)| id).min())
                .flatten()
        })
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
        self.eye = pick(t, self.eye, sailing, self.met || self.closed);
        let goal = t.map.atlas.opposite.filter(|_| self.eye.is_some())?;
        // Only Memory associates sightings across frames. An action alias can
        // name a different unit on the next frame or disappear altogether.
        self.met |= t
            .intel
            .knowledge
            .contacts
            .iter()
            .any(|c| c.fixed && !afar(c.cell, goal, FIELD));
        let guards: Vec<_> = super::guards(t, goal, super::Perimeter::Scout(FIELD)).collect();
        let need = if guards.is_empty() {
            Some(VANGUARD)
        } else {
            quorum(t.book.get(ROBOT, "vehicle", 0, None), &guards)
        };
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

    /// A scout meets a possible ambush beside the same guard post.
    #[derive(Default)]
    struct Crossing {
        landing: super::super::Landing,
        memory: crate::memory::Memory,
        registry: crate::tracking::Registry,
        lost: bool,
    }

    fn crossing_book() -> crate::rules::Book {
        crate::rules::tests::compile(
            "[VehicleTypes]\n1=ROBO\n[InfantryTypes]\n1=E2\n\
             [BuildingTypes]\n1=NAPOWR\n2=GACNST\n[GACNST]\nConstructionYard=yes\nFactory=BuildingType\n\
             [NAPOWR]\nPower=150\n\
             [ROBO]\nStrength=180\nArmor=heavy\nCost=600\nSpeed=10\nPrimary=Cannon\nCrusher=yes\nSpeedType=Hover\n\
             [E2]\nStrength=125\nArmor=flak\nCost=100\nSpeed=4\nPrimary=Rifle\n\
             [Cannon]\nDamage=65\nROF=60\nRange=5\nWarhead=AP\nProjectile=Shell\n\
             [Rifle]\nDamage=15\nROF=25\nRange=4\nWarhead=SA\nProjectile=Shell\n[Shell]\nAG=yes\n\
             [AP]\nVerses=25%,25%,15%,75%,100%,100%,65%,45%,60%,60%,100%\n\
             [SA]\nVerses=100%,80%,80%,50%,25%,25%,75%,50%,25%,100%,100%\n",
        )
    }

    fn observe(state: &mut Crossing, book: &crate::rules::Book, at: u32) {
        use crate::{
            campaign::Opening,
            options::{MatchMode, Policy},
            strategic::Intel,
        };
        use serde_json::json;
        let units: Vec<_> = (!state.lost)
            .then(|| {
                json!({"id":"s","type":"ROBO",
            "category":"vehicle","x":85,"y":10,"health":100,"capabilities":["march"]})
            })
            .into_iter()
            .collect();
        let enemies = [
            json!({"id":"post","type":"NAPOWR","category":"building","owner":"foe",
                    "x":96,"y":10,"health":100}),
            json!({"id":format!("man-{at}"),"type":"E2","category":"infantry",
                   "owner":"foe","x":94,"y":10,"health":100}),
        ];
        let v = json!({"tick":at/16,"frame":at,"rally":[10,10],"units":units,"actions":[],
                   "buildings":[{"id":"h","type":"GACNST","category":"building","x":10,"y":10,"health":100}],
                   "enemies":enemies,"neutralBuildings":[],"production":[],
                   "players":[{"own":true,"name":"me","human":true},
                              {"own":false,"name":"foe","country":"Arabs","human":true}],
                   "terrain":[{"x":85,"y":10,"kind":0},{"x":86,"y":10,"kind":0}]});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        map.atlas.opposite = Some(GOAL);
        let ids = state.registry.advance(&w, book);
        let policy = Policy {
            sealed: true,
            mode: MatchMode::NavalWar,
            ..Default::default()
        };
        let mut intel = Intel::read(&w, book, policy);
        state.memory.observe(&w, &map, book, &mut intel, policy);
        intel.directive.opening = Opening::Island;
        let t = Turn {
            w: &w,
            map: &map,
            book,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let mut activity = Activity::default();
        let mut orders = vec![];
        state
            .landing
            .plan(&t, &mut activity, &mut orders, &Default::default(), 0);
    }

    #[test]
    fn once_the_scout_reports_the_remaining_robots_wait_for_the_group() {
        let book = crossing_book();
        let mut state = Crossing::default();
        for (frame, lost, watch) in [
            (6_624, false, true),
            (6_640, true, false),
            (7_200, false, false),
        ] {
            state.lost = lost;
            observe(&mut state, &book, frame);
            assert_eq!(state.landing.watch.eye.is_some(), watch, "at {frame}");
        }
    }

    #[test]
    fn changing_an_alias_cannot_multiply_a_single_rifleman_into_an_army() {
        let mut state = Crossing::default();
        let book = crossing_book();
        for frame in (6_624..7_136).step_by(16) {
            observe(&mut state, &book, frame);
            assert_eq!(
                state.landing.open(),
                Some(true),
                "one visible man at {frame}"
            );
            assert_eq!(state.landing.watch.need(), Some(VANGUARD), "at {frame}");
        }
    }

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
