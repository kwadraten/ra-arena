//! A nuclear reactor goes up like a bomb when it falls. It hits a house once
//! for every cell that the house covers, so a lab or a radar four cells away
//! goes with it, while a tower or a yard of concrete hardly notices. That makes
//! it the best target in a crowded base. It is also what ended our landings:
//! the robots shot it from five cells away and lost nine tenths of their health
//! at once. So its fall is weighed like a trade. What goes up with it makes it
//! a better target, and the last shots come from a few healthy robots, once
//! nobody of value is left beside it.
use super::landing::afar;
use crate::{
    combat::Turn,
    rules::Stats,
    strategic::Target,
    world::{Cell, Object},
};
use ares_search::SCALE;

/// Percentage of its health at which it is always about to fall.
const SPARE: i64 = 20;
/// Smaller fires, like that of a derrick, stop nobody.
const LEAST: i32 = 4;
/// Cells around it from which it is shot at.
const RING: i32 = 9;
/// Volleys in which those who stay end it, and what is repaired meanwhile.
/// Two robots alone never got one below fifteen percent.
const VOLLEYS: i64 = 2;
const MEND: i64 = 70;
/// Credits that have to go up with it before anybody comes close for it. A
/// reactor that stands alone is passed by until nothing else is left.
const BAIT: i64 = 1_500;
/// Health at which nobody lets go of it any more. It is repaired faster than it
/// was shot down.
const BEGUN: i32 = 50;
/// Cells beyond the blast within which the others wait for it.
const EDGE: i32 = 5;
/// Health below which a unit does not survive it.
const WEAK: i32 = 60;
/// Credits of enemy houses for which a landing goes one cell further.
const STEP: i64 = 500;

/// Cells around this house in which its end takes a quarter of such a unit.
fn reach(house: &Stats, unit: &Stats) -> i32 {
    let blast = house.blast(unit);
    let far = (0..=blast.radius / SCALE)
        .rev()
        .find(|&r| blast.at(r * SCALE) * 4 >= unit.full.max(1));
    far.filter(|&r| house.building && r >= LEAST).unwrap_or(0)
}

/// The middle of a house that stands at this cell.
fn middle(at: Cell, house: &Stats) -> Cell {
    let (w, h) = house.footprint;
    Cell(at.0 + w.max(1) / 2, at.1 + h.max(1) / 2)
}

fn bomb(house: &Stats) -> bool {
    house.building && house.explodes && house.death.radius >= LEAST * SCALE
}

/// The same for an enemy house in sight, or zero for all others.
fn danger(t: &Turn, e: &Target, unit: &Stats) -> i32 {
    if e.enemy && t.policy.knobs.on("reactor-reach") {
        reach(&e.stats, unit)
    } else {
        0
    }
}

/// Credits that go up in a house of this health when a reactor does.
fn ruin(core: Cell, reactor: &Stats, at: Cell, house: &Stats, hp: i32) -> i64 {
    let blast = reactor.blast(house);
    let (w, h) = house.footprint;
    let hurt: i64 = (0..w.clamp(1, 8))
        .flat_map(|x| (0..h.clamp(1, 8)).map(move |y| Cell(at.0 + x, at.1 + y)))
        .map(|c| i64::from(blast.at(core.d(c).isqrt() * SCALE)))
        .sum();
    let left = i64::from(house.full.max(1)) * i64::from(hp.clamp(1, 100)) / 100;
    let price = i64::from(house.price.max(0));
    if hurt >= left {
        price
    } else {
        // What still stands is repaired for a part of its price.
        price * hurt / i64::from(house.full.max(1)) / 4
    }
}

/// Credits of enemy houses that fall together with the reactor at this cell.
fn harvest(t: &Turn, at: Cell, reactor: &Stats) -> i64 {
    let core = middle(at, reactor);
    let far = reactor.death.radius / SCALE + 6;
    let seen = (t.intel.targets.iter())
        .filter(|e| e.enemy && e.stats.building && e.center() != at)
        .filter(|e| !afar(e.center(), core, far))
        .map(|e| {
            ruin(
                core,
                reactor,
                e.center(),
                &e.stats,
                e.object.hp.unwrap_or(100),
            )
        });
    let known = (t.intel.knowledge.contacts.iter())
        .filter(|c| c.fixed && c.cell != at && !afar(c.cell, core, far))
        .filter(|c| !t.intel.targets.iter().any(|e| e.center() == c.cell))
        .map(|c| {
            let s = t.book.get(&c.code, &c.category, 0, None);
            ruin(core, reactor, c.cell, &s, c.health)
        });
    seen.chain(known).sum()
}

/// What falls together with this enemy house, or nothing if it does not
/// explode like that.
pub(super) fn prize(t: &Turn, code: &str, at: Cell) -> i64 {
    let s = t.book.get(code, "building", 0, None);
    if bomb(&s) && t.policy.knobs.on("reactor-prize") {
        harvest(t, at, &s)
    } else {
        0
    }
}

/// Cells that a landing goes further for it.
pub(super) fn detour(t: &Turn, code: &str, at: Cell) -> i32 {
    (prize(t, code, at) / STEP).min(12) as i32
}

/// Whether one man may end this house, and himself with it.
pub(super) fn sacrifice(t: &Turn, u: Object, s: &Stats, e: &Target) -> bool {
    let r = danger(t, e, s);
    if r == 0 {
        return true;
    }
    let core = middle(e.center(), &e.stats);
    let gain = i64::from(e.stats.price.max(0)) + prize(t, e.object.code, e.center());
    gain >= 2 * i64::from(s.price.max(1)) && crowd(t, core, r).all(|x| x.id == u.id)
}

/// Everybody of ours on the ground or on the water around it.
fn crowd<'t>(t: &'t Turn, at: Cell, r: i32) -> impl Iterator<Item = Object<'t>> + 't {
    (t.w.units.iter().copied())
        .filter(move |u| !afar(u.pos, at, r))
        .filter(|&u| !t.book.profile(u).air)
}

/// Whether the next volley or two may end it.
fn low(t: &Turn, e: &Target) -> bool {
    let volley: i64 = crowd(t, e.center(), RING).map(|u| shot(t, u, e)).sum();
    left(e) <= (i64::from(e.stats.full) * SPARE / 100).max(volley * 3 / 2)
}

/// Hit points of this target.
fn left(e: &Target) -> i64 {
    i64::from(e.stats.full.max(1)) * i64::from(e.object.hp.unwrap_or(100)) / 100
}

fn shot(t: &Turn, u: Object, e: &Target) -> i64 {
    i64::from(t.book.profile(u).hit(&e.stats).damage.max(0))
}

/// Those who stay for the last shots: enough of them to beat the repairs, and
/// first of all those who stand in front of it already.
fn crew<'t>(t: &'t Turn, e: &Target, at: Cell, r: i32) -> Vec<Object<'t>> {
    let mut all: Vec<_> = crowd(t, at, r + 3)
        .map(|x| (x, shot(t, x, e)))
        .filter(|x| x.1 > 0)
        .collect();
    all.sort_by_key(|(x, hit)| (x.hp.unwrap_or(100) < WEAK, -hit, x.pos.d(at), x.id));
    all.truncate((all.len() / 2).max(1));
    let mut sum = 0;
    all.into_iter()
        .take_while(|(_, hit)| {
            let more = sum * VOLLEYS < left(e) + MEND;
            sum += hit;
            more
        })
        .map(|x| x.0)
        .collect()
}

/// Credits of our own that go up with it, without those who stay.
fn loss(t: &Turn, e: &Target, core: Cell, stay: &[Object]) -> i64 {
    let r = e.stats.death.radius / SCALE;
    let units = crowd(t, core, r)
        .filter(|u| !stay.iter().any(|x| x.id == u.id))
        .map(|u| (u, t.book.profile(u)));
    units
        .map(|(u, s)| {
            let hurt = e.stats.blast(&s).at(core.d(u.pos).isqrt() * SCALE);
            let left = (s.full.max(1) * u.hp.unwrap_or(100) / 100).max(1);
            i64::from(s.price.max(0)) * i64::from(hurt.min(left)) / i64::from(left)
        })
        .sum()
}

/// Whether nothing but such houses is left of the enemy.
fn alone(t: &Turn) -> bool {
    !(t.intel.knowledge.contacts.iter())
        .filter(|c| c.fixed)
        .any(|c| !bomb(&t.book.get(&c.code, &c.category, 0, None)))
}

/// Whether robots and commandos leave this house alone for now.
pub(super) fn shunned(t: &Turn, code: &str, at: Cell) -> bool {
    t.policy.knobs.on("reactor-prize")
        && t.policy.knobs.on("reactor-reach")
        && bomb(&t.book.get(code, "building", 0, None))
        && prize(t, code, at) < BAIT
        && !alone(t)
        && !(t.intel.targets.iter())
            .any(|e| e.center() == at && e.object.hp.unwrap_or(100) <= BEGUN)
}

/// Whether `u` may shoot at this target now.
pub(super) fn may(t: &Turn, u: Object, s: &Stats, e: &Target) -> bool {
    let r = danger(t, e, s);
    if r > 0 && shunned(t, e.object.code, e.center()) {
        return false;
    }
    if r == 0 || !low(t, e) {
        return true;
    }
    let core = middle(e.center(), &e.stats);
    let stay = crew(t, e, core, r);
    if !stay.iter().any(|x| x.id == u.id) {
        return false;
    }
    // They go on while it cannot fall yet, and the others use that time.
    let volley: i64 = stay.iter().map(|&x| shot(t, x, e)).sum();
    let gain = i64::from(e.stats.price.max(0)) + prize(t, e.object.code, e.center());
    left(e) > volley * 3 / 2 || loss(t, e, core, &stay) * 4 <= gain
}

/// What a unit does beside a house that is about to blow up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Duty<'a> {
    /// It ends the house with this id.
    End(&'a str),
    /// It gets out of the way.
    Leave(Cell),
    /// It is far enough away and must not come back yet.
    Wait,
}

pub(super) fn duty<'a>(t: &Turn<'_, 'a>, u: Object, s: &Stats) -> Option<Duty<'a>> {
    let (e, at, r) = (t.intel.targets.iter())
        .map(|e| (e, middle(e.center(), &e.stats), danger(t, e, s)))
        .filter(|&(e, at, r)| r > 0 && !afar(u.pos, at, r + EDGE) && low(t, e))
        .min_by_key(|&(_, at, _)| (at.d(u.pos), at))?;
    let shunned = shunned(t, e.object.code, e.center());
    if !shunned && crew(t, e, at, r).iter().any(|x| x.id == u.id) {
        return may(t, u, s, e).then_some(Duty::End(e.object.id));
    }
    if afar(u.pos, at, r + 1) {
        return Some(Duty::Wait);
    }
    let way = at.d(u.pos).isqrt().max(1);
    let out = |from: i32, to: i32| from + (to - from) * (r + 3) / way;
    Some(Duty::Leave(if at == u.pos {
        t.w.home
    } else {
        Cell(out(at.0, u.pos.0), out(at.1, u.pos.1))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::Policy;

    const RULES: &str = "[InfantryTypes]\n1=GHOST\n[VehicleTypes]\n1=ROBO\n2=CMIN\n\
        [BuildingTypes]\n1=GACNST\n2=NANRCT\n3=NAPOWR\n4=CAOILD\n5=NATECH\n6=NAFLAK\n\
        [ROBO]\nStrength=180\nCost=600\nArmor=heavy\nPrimary=Gun\n\
        [CMIN]\nStrength=400\nCost=1400\nArmor=heavy\n\
        [GHOST]\nStrength=125\nCost=1000\nArmor=flak\n\
        [Gun]\nDamage=65\nROF=60\nRange=5\nWarhead=AP\nProjectile=Shell\n[Shell]\nAG=yes\n\
        [AP]\nVerses=25%,25%,15%,75%,100%,100%,65%,45%,60%,60%,100%\n\
        [NANRCT]\nStrength=1000\nCost=1000\nArmor=concrete\nPower=2000\nExplodes=yes\n\
        DeathWeapon=Nuke\nDeathWeaponDamageModifier=0.5\n\
        [Nuke]\nDamage=600\nRange=30\nWarhead=NUKE\nProjectile=Shell\n\
        [NUKE]\nCellSpread=10\nPercentAtMax=.02\n\
        Verses=100%,100%,100%,200%,100%,100%,60%,100%,8%,100%,100%\n\
        [CAOILD]\nStrength=1000\nExplodes=yes\nDeathWeapon=Fire\n\
        [Fire]\nDamage=200\nRange=3\nWarhead=OIL\nProjectile=Shell\n\
        [OIL]\nCellSpread=2\nPercentAtMax=.5\n\
        Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n\
        [NAPOWR]\nStrength=750\nCost=600\nPower=150\n\
        [NATECH]\nStrength=500\nCost=2000\nArmor=wood\n\
        [NAFLAK]\nStrength=900\nCost=1000\nArmor=steel\n\
        [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n";

    const ART: &str = "[NANRCT]\nFoundation=4x4\n[NATECH]\nFoundation=3x3\n";

    /// A house at (28, 4) with neighbours, our men at these cells of row six,
    /// and what `read` finds.
    fn scene<R>(
        house: (&str, i32),
        near: &[(&str, i32)],
        men: &[(&str, i32, i32)],
        switches: &[&str],
        read: impl Fn(&Turn, &Target) -> R,
    ) -> R {
        let book = crate::rules::tests::compile_art(RULES, ART);
        let units: Vec<_> = (men.iter().enumerate())
            .map(|(i, (code, x, hp))| {
                let kind = if *code == "GHOST" {
                    "infantry"
                } else {
                    "vehicle"
                };
                serde_json::json!({"id":format!("r{i}"),"type":code,"category":kind,
                    "x":x,"y":6,"health":hp})
            })
            .collect();
        let mut foes = vec![
            serde_json::json!({"id":"n","type":house.0,"category":"building",
            "x":28,"y":4,"health":house.1}),
        ];
        for (i, (code, x)) in near.iter().enumerate() {
            foes.push(
                serde_json::json!({"id":format!("t{i}"),"type":code,"category":"building",
                "x":x,"y":5,"health":100}),
            );
        }
        let v = serde_json::json!({"tick":900,"frame":14_400,"rally":[5,5],"units":units,
            "actions":[],"terrain":[],"neutralBuildings":[],"production":[],"enemies":foes,
            "buildings":[{"id":"h","type":"GACNST","category":"building","x":5,"y":5,
                "health":100}]});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.knowledge.contacts = (near.iter())
            .map(|&(code, x)| crate::memory::Contact::house(code, Cell(x, 5)))
            .collect();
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
        let e = (t.intel.targets.iter())
            .find(|e| e.object.id == "n")
            .unwrap();
        read(&t, e)
    }

    /// Whether each unit may shoot, and how far from the middle it is sent, or
    /// zero if it waits.
    fn told(t: &Turn, e: &Target) -> Vec<(bool, Option<i32>)> {
        (t.w.units.iter())
            .map(|&u| {
                let s = t.book.profile(u);
                let way = match duty(t, u, &s) {
                    Some(Duty::Leave(c)) => Some((c.0 - 30).abs()),
                    Some(Duty::Wait) => Some(0),
                    _ => None,
                };
                (may(t, u, &s, e), way)
            })
            .collect()
    }

    #[test]
    fn everybody_fires_at_a_reactor_until_it_is_about_to_fall() {
        let men = [("ROBO", 23, 100), ("ROBO", 24, 60)];
        let all = scene(("NANRCT", 80), &[], &men, &[], told);
        assert!(all.iter().all(|x| *x == (true, None)), "{all:?}");
    }

    #[test]
    fn a_healthy_robot_ends_it_when_the_others_are_gone() {
        // The first one stands closer, but it would not survive.
        let near = [("ROBO", 24, 50), ("ROBO", 23, 100), ("ROBO", 23, 50)];
        let all = scene(("NANRCT", 3), &[], &near, &[], told);
        assert!(all.iter().all(|x| !x.0), "somebody is too close: {all:?}");
        assert!(all[0].1.is_some_and(|d| d > 9) && all[1].1.is_none());
        // Until it is that weak, the one who stays goes on.
        let all = scene(("NANRCT", 15), &[], &near, &[], told);
        assert_eq!([all[0].0, all[1].0, all[2].0], [false, true, false]);
        let clear = [("ROBO", 18, 50), ("ROBO", 23, 100), ("ROBO", 13, 50)];
        let all = scene(("NANRCT", 3), &[], &clear, &[], told);
        let waits = (false, Some(0));
        assert_eq!(all, [waits, (true, None), (false, None)], "nobody returns");
        let ends = |t: &Turn, _: &Target| {
            let u = t.w.units[1];
            duty(t, u, &t.book.profile(u)) == Some(Duty::End("n"))
        };
        assert!(scene(("NANRCT", 3), &[], &clear, &[], ends));
        assert!(!scene(("NAPOWR", 3), &[], &clear, &[], ends));
    }

    #[test]
    fn somebody_ends_it_even_without_robots() {
        let man = [("GHOST", 24, 100), ("GHOST", 23, 100)];
        let all = scene(("NANRCT", 3), &[], &man, &[], told);
        assert!(all.iter().all(|x| x.1.is_some()), "a knife does nothing");
        let weak = [("ROBO", 23, 20)];
        let all = scene(("NANRCT", 3), &[], &weak, &[], told);
        assert_eq!(all, [(true, None)], "better than nobody");
    }

    #[test]
    fn enough_of_them_stay_to_beat_the_repairs() {
        let men: Vec<_> = (0..10).map(|i| ("ROBO", 21 + i % 4, 100)).collect();
        let stay = |hp: i32| {
            let all = scene(("NANRCT", hp), &[], &men, &[], told);
            all.iter().filter(|x| x.1.is_none()).count()
        };
        assert_eq!(stay(100), 10, "it stands for a while yet");
        assert_eq!((stay(3), stay(10), stay(35)), (2, 3, 5), "half at most");
    }

    #[test]
    fn a_full_base_around_it_is_worth_more_than_what_stands_by() {
        // A miner that cannot leave would hold everybody up for ever.
        let men = [("ROBO", 23, 100), ("CMIN", 24, 100)];
        let first = |t: &Turn, e: &Target| told(t, e)[0].0;
        assert!(!scene(("NANRCT", 3), &[], &men, &[], first));
        let labs = [("NATECH", 33), ("NATECH", 24)];
        assert!(scene(("NANRCT", 3), &labs, &men, &[], first));
    }

    #[test]
    fn a_reactor_that_stands_alone_is_passed_by() {
        let men = [("ROBO", 23, 100), ("ROBO", 24, 60)];
        let skips = |t: &Turn, e: &Target| shunned(t, e.object.code, e.center());
        let far = [("NAPOWR", 60)];
        assert!(scene(("NANRCT", 100), &far, &men, &[], skips));
        let all = scene(("NANRCT", 100), &far, &men, &[], told);
        assert_eq!(all, [(false, None), (false, None)], "other work first");
        // With a lab beside it, or as the last house, it is a target.
        assert!(!scene(("NANRCT", 100), &[("NATECH", 33)], &men, &[], skips));
        assert!(!scene(("NANRCT", 100), &[], &men, &[], skips));
        assert!(!scene(("NANRCT", 40), &far, &men, &[], skips), "half done");
        assert!(!scene(("NAPOWR", 100), &far, &men, &[], skips));
        for off in ["reactor-prize", "reactor-reach"] {
            let off = ["--ablate", off];
            assert!(!scene(("NANRCT", 100), &far, &men, &off, skips));
        }
    }

    #[test]
    fn big_wooden_houses_fall_with_it_and_towers_do_not() {
        let worth = |t: &Turn, e: &Target| prize(t, e.object.code, e.center());
        let at = |near: &[(&str, i32)]| scene(("NANRCT", 100), near, &[], &[], worth);
        assert_eq!(at(&[]), 0);
        assert_eq!(
            at(&[("NATECH", 33)]),
            2_000,
            "every one of its cells is hit"
        );
        assert!(at(&[("NATECH", 39)]) < 500, "only scratched");
        assert!(at(&[("NAFLAK", 33)]) < 100);
        assert_eq!(at(&[("NATECH", 60)]), 0, "too far away");
        // An ordinary power plant does not explode.
        let plain = scene(("NAPOWR", 100), &[("NATECH", 33)], &[], &[], worth);
        assert_eq!(plain, 0);
        let off = ["--ablate", "reactor-prize"];
        let near = [("NATECH", 33)];
        assert_eq!(scene(("NANRCT", 100), &near, &[], &off, worth), 0);
    }

    #[test]
    fn a_commando_gives_his_life_only_for_twice_his_price() {
        let goes = |t: &Turn, e: &Target| {
            let u = t.w.units[0];
            sacrifice(t, u, &t.book.profile(u), e)
        };
        let man = [("GHOST", 24, 100)];
        assert!(!scene(("NANRCT", 100), &[], &man, &[], goes));
        let lab = [("NATECH", 33)];
        assert!(scene(("NANRCT", 100), &lab, &man, &[], goes));
        let two = [("GHOST", 24, 100), ("ROBO", 23, 100)];
        assert!(!scene(("NANRCT", 100), &lab, &two, &[], goes), "not both");
        assert!(scene(("NATECH", 100), &[], &man, &[], goes), "no danger");
    }

    #[test]
    fn other_houses_fall_as_before() {
        let free = [(true, None), (true, None)];
        let men = [("ROBO", 23, 100), ("ROBO", 24, 60)];
        assert_eq!(scene(("NAPOWR", 15), &[], &men, &[], told), free);
        assert_eq!(scene(("CAOILD", 15), &[], &men, &[], told), free);
        let off = ["--ablate", "reactor-reach"];
        assert_eq!(scene(("NANRCT", 15), &[], &men, &off, told), free);
    }
}
