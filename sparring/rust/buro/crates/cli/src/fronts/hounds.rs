//! Vehicles that go for a desolator before he reaches the men in the trench.
//! He shoots one cell farther than a rifleman who lies down, kills one man
//! with every shot and walks ahead of the tanks. Two of them emptied a trench
//! of six men. His beam hardly scratches a vehicle, and two light ones with
//! missiles kill him while he aims for the second time.
use super::*;
use crate::{
    execute::{Intent, Plan},
    world::text,
};

/// Cells from an own house or a man in his trench within which he is met.
const MEET: i32 = 18;
/// The same for artillery, and the range in cells that makes it one.
const SIEGE: i32 = 24;
const OUTRANGES: i32 = 14;
/// Cells from which vehicles come.
const CALL: i32 = 26;
/// Tanks around him that would shoot the hounds first, and in which circle.
const GUARD: (usize, i32) = (3, 7);
/// Tanks that were seen this close to a launcher lately end the hunt. Three
/// vehicles went for one while eight tanks were fifty cells away, and none of
/// them came back to the battle at the yard.
const ALOOF: i32 = 60;
/// Frames in which he should be dead, and vehicles at most for that.
const QUICK: i32 = 120;
const PACK: usize = 4;
/// Share of the health that his weapon may take from a hound with each shot.
const SCRATCH: i32 = 8;

/// The best vehicles against one of them: everybody who comes in time, those
/// first who hurt him most. `rates` are frames until each alone has killed him
/// and squared cells to him.
fn pack(rates: &[(i32, i32)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rates.len())
        .filter(|&i| rates[i].0 > 0 && rates[i].1 <= CALL * CALL)
        .collect();
    // A cell of the way costs a light vehicle about ten frames.
    order.sort_by_key(|&i| (rates[i].0 + 10 * rates[i].1.isqrt(), i));
    let mut speed = 0.0;
    let mut out = Vec::new();
    for i in order {
        if out.len() == PACK || speed * f64::from(QUICK) >= 1.0 {
            break;
        }
        speed += 1.0 / f64::from(rates[i].0);
        out.push(i);
    }
    out
}

/// Frames that this weapon needs for him alone, or nothing if it is useless.
fn frames(own: &Stats, foe: &Stats, hp: i32) -> i32 {
    // Missiles leave the car in pairs. Counted singly they took too long, and
    // no car was ever ordered.
    let hit = own.primary.damage(foe) * own.primary.burst.max(1);
    if hit <= 0 || own.primary.reload <= 0 || own.primary.range < 4 * 256 {
        return 0;
    }
    let left = (foe.full * hp / 100).max(1);
    (left + hit - 1) / hit * own.primary.reload
}

/// Whether this shoots so far that nobody at home reaches it. One rocket
/// launcher stood alone seventeen cells from the yard for 4,000 frames, broke
/// a Grand Cannon and the yard, and nine men with missiles lay beside them.
fn artillery(s: &Stats) -> bool {
    !s.air && !s.building && !s.naval && s.primary.range >= OUTRANGES * 256
}

/// Whether vehicles go for him, and from how far.
pub(crate) fn preys(t: &Turn, e: &crate::strategic::Target) -> Option<i32> {
    match e.object.category {
        "infantry" if eruption::erupts(&e.stats) => Some(MEET),
        "vehicle" if t.policy.knobs.on("rocket-hunt") && artillery(&e.stats) => Some(SIEGE),
        _ => None,
    }
    .filter(|_| e.enemy)
}

/// Whether a column is so near that the vehicles are needed at home.
fn crowded(prey: Cell, tanks: &[Cell]) -> bool {
    let near = tanks.iter().filter(|p| p.d(prey) <= ALOOF * ALOOF);
    near.count() >= GUARD.0
}

/// Whether his weapon does no harm to this vehicle that would matter. Rockets
/// that take seconds to land miss everything that drives.
fn harmless(own: &Stats, foe: &Stats) -> bool {
    artillery(foe) || foe.primary.damage(own).max(0) * SCRATCH <= 2 * own.full.max(1)
}

/// Whether two of these kill him before they are in danger.
pub(crate) fn fits(own: &Stats, foe: &Stats) -> bool {
    let need = frames(own, foe, 100);
    !own.air && own.primary.ground && need > 0 && need <= 2 * QUICK && harmless(own, foe)
}

/// A pair of tanks can each hit a light car twice before it gets back.
/// Include the last approach to the man and tanks already beside the car.
/// A car with a clear shot need not move. A battle tank is more useful
/// fighting the escort than firing its cannon at one man for 600 frames.
fn screened(u: Object, s: &Stats, e: &Target, guards: &[&Target]) -> bool {
    if e.object.category != "infantry" {
        return false;
    }
    let d = point(u.pos).distance(point(e.center()));
    if fits(s, &e.stats) && (s.primary.min..=s.primary.range).contains(&d) {
        return false;
    }
    guards
        .iter()
        .filter(|g| {
            let p = g.center();
            (p.d(e.center()) <= 12 * 12 || p.d(u.pos) <= 8 * 8)
                && g.stats.hit(s).damage.saturating_mul(8) >= s.full.max(1)
        })
        .nth(1)
        .is_some()
}

impl Commander {
    /// Runs before the men get their orders, so nobody else sends them away.
    pub fn hound<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("hounds") || t.policy.maritime() {
            return;
        }
        let men: Vec<Cell> = self.trench.men(t).map(|u| u.pos).collect();
        let close = |p: Cell, r: i32| {
            let mut places = t.w.bases.iter().map(|b| b.pos).chain(men.iter().copied());
            places.any(|q| q.d(p) <= r * r)
        };
        let tanks: Vec<Cell> = (t.intel.knowledge.contacts.iter())
            .filter(|c| !c.fixed && crate::memory::tank(c, t.book))
            .filter(|c| !artillery(&t.book.get(&c.code, &c.category, 0, None)))
            .map(|c| c.cell)
            .collect();
        let guards: Vec<_> = t
            .intel
            .targets
            .iter()
            .filter(|g| {
                g.enemy
                    && g.object.category == "vehicle"
                    && !g.miner
                    && !artillery(&g.stats)
                    && g.danger > 0
            })
            .collect();
        let mut prey: Vec<&crate::strategic::Target> = (t.intel.targets.iter())
            .filter(|e| preys(t, e).is_some_and(|r| close(e.center(), r)))
            .filter(|e| !artillery(&e.stats) || !crowded(e.center(), &tanks))
            .filter(|e| {
                guards
                    .iter()
                    .filter(|g| g.center().d(e.center()) <= GUARD.1 * GUARD.1)
                    .count()
                    < GUARD.0
            })
            .collect();
        let screen = !prey.is_empty()
            && guards.len() >= 2
            && t.policy.knobs.on("armor-screen")
            && crate::campaign::land_duel(t.w, t.policy);
        let way = |p: Cell| men.iter().map(|m| m.d(p)).min().unwrap_or(i32::MAX);
        prey.sort_by_key(|e| (way(e.center()), e.object.id));
        for e in prey {
            let mut free: Vec<(Actor, Object, Stats)> = Vec::new();
            for (&id, &u) in &t.ids.units {
                if u.category != "vehicle"
                    || !a.free_for_front(id)
                    || t.ids.slot_only(id)
                    || t.book.has_role(u.code, crate::rules::Role::Miner)
                    || t.book.has_role(u.code, crate::rules::Role::Mcv)
                    || u.hp.unwrap_or(100) < 40
                {
                    continue;
                }
                let s = a.unit_profile(t, id, u);
                if !s.air
                    && s.primary.ground
                    && harmless(&s, &e.stats)
                    && !(screen && screened(u, &s, e, &guards))
                {
                    free.push((id, u, s));
                }
            }
            let hp = e.object.hp.unwrap_or(100).max(1);
            let rates: Vec<(i32, i32)> = (free.iter())
                .map(|(_, u, s)| (frames(s, &e.stats, hp), u.pos.d(e.center())))
                .collect();
            for i in pack(&rates) {
                let (id, u, _) = free[i];
                a.occupied.insert(id);
                a.events.push("hound");
                if text(u.raw, "target") == e.object.id && t.w.frame % 64 >= 16 {
                    continue;
                }
                let shot = (t.w.actions(u))
                    .find(|x| text(x, "kind") == "attack" && text(x, "target") == e.object.id);
                if let Some(x) = shot {
                    out.push((205, Intent::Offered(x)));
                } else if u.raw["moving"] != true || t.w.frame % 48 < 16 {
                    out.push((205, Intent::Route(u, e.center(), true)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_quick_vehicles_are_enough_and_slow_ones_come_together() {
        let missile = (150, 25);
        let tank = (900, 25);
        assert_eq!(pack(&[tank, missile, tank, missile]), [1, 3]);
        assert_eq!(pack(&[tank; 6]).len(), PACK, "nobody else is here");
        assert_eq!(pack(&[(50, 25), missile]), [0], "a gunner does it alone");
        assert!(pack(&[(150, (CALL + 1) * (CALL + 1)), (0, 9)]).is_empty());
        let v3 = Cell(79, 56);
        let column = [Cell(134, 77), Cell(133, 76), Cell(132, 74)];
        assert!(crowded(v3, &column), "they will be here in 500 frames");
        assert!(!crowded(v3, &column[..2]));
        assert!(!crowded(Cell(60, 60), &column));
        // One beside him is worth more than a faster one far away.
        assert_eq!(pack(&[(80, 400), (120, 4)]), [1]);
    }

    /// Where a vehicle in front of a yard at column fifty is sent. `foes` are
    /// the columns of desolators and of tanks.
    fn sent(code: &str, foes: (&[i32], &[i32]), options: &[&str]) -> Option<i32> {
        assignment(code, foes, options, false)
    }

    fn assignment(
        code: &str,
        foes: (&[i32], &[i32]),
        options: &[&str],
        reserved: bool,
    ) -> Option<i32> {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=FV\n2=MTNK\n[FV]\nCost=600\nStrength=200\nArmor=light\nSpeed=10\nWeapon1=Missile\n\
             [MTNK]\nCost=700\nStrength=300\nArmor=heavy\nSpeed=7\nPrimary=Gun\n[Missile]\nRange=6\nROF=50\nDamage=25\nBurst=2\nWarhead=HE\n\
             [HE]\nVerses=100%,100%,100%,70%,70%,35%,75%,40%,20%,100%,100%\n[Gun]\nRange=5\nROF=60\nDamage=65\nWarhead=AP\n\
             [AP]\nVerses=10%,10%,15%,100%,100%,100%,60%,40%,30%,100%,100%\n[InfantryTypes]\n1=DESO\n[DESO]\nCost=600\nStrength=150\nArmor=plate\n\
             Speed=4\nDeployer=yes\nDeployFire=yes\nPrimary=Beam\nSecondary=Field\n[Beam]\nRange=6\nROF=50\nDamage=125\nWarhead=Rad\n\
             [Rad]\nVerses=100%,100%,100%,20%,15%,10%,0%,0%,0%,100%,100%\n[Field]\nRange=1\nROF=90\nDamage=1\nRadLevel=500\nWarhead=Site\n\
             [Site]\nRadiation=yes\nCellSpread=8\nVerses=100%,100%,100%,20%,15%,10%,0%,0%,0%,100%,100%\n[BuildingTypes]\n1=GACNST\n[GACNST]\nConstructionYard=yes",
        );
        let foe = |i: usize, code: &str, category: &str, x: i32| serde_json::json!({"id":format!("{code}{i}"),"owner":"red","type":code,"category":category,"x":x,"y":50 + i as i32,"health":100});
        let mut enemies: Vec<_> = (foes.0.iter().enumerate())
            .map(|(i, x)| foe(i, "DESO", "infantry", *x))
            .collect();
        enemies.extend((foes.1.iter().enumerate()).map(|(i, x)| foe(i, "MTNK", "vehicle", *x)));
        let v = serde_json::json!({"tick":600,"frame":9600,"rally":[50,50],"terrain":[],"neutralBuildings":[],
            "units":[{"id":"c","type":code,"category":"vehicle","x":56,"y":50,"health":100}],
            "players":[{"own":true,"country":"Americans"},{"own":false,"country":"Arabs","human":true}],
            "buildings":[{"id":"y","type":"GACNST","category":"building","x":50,"y":50,"health":100}],
            "enemies":enemies,"maxOrdersPerStep":64,"production":[],"actions":[],
            "economy":{"credits":900,"powerOutput":100,"powerDrain":50}});
        let w = World::read(&v).unwrap();
        let options = crate::options::Options::parse(options.iter().map(|&x| x.into()));
        let mut policy = options.unwrap().policy;
        policy.short_game = Some(true);
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let intel = crate::strategic::Intel::read(&w, &book, policy);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let mut out = Plan::new();
        let mut a = Activity::default();
        if reserved {
            a.breaking.insert(ids.id(w.units[0]));
        }
        Commander::default().hound(&t, &mut a, &mut out);
        out.into_iter().find_map(|(_, o)| match o {
            Intent::Route(_, p, _) => Some(p.0),
            _ => None,
        })
    }

    #[test]
    fn a_car_on_a_breach_can_hunt_only_after_release() {
        assert_eq!(assignment("FV", (&[63], &[]), &[], true), None);
        assert_eq!(assignment("FV", (&[63], &[]), &[], false), Some(63));
    }

    #[test]
    fn a_pair_of_tanks_screens_the_approach_while_cars_in_reach_can_fire() {
        for (name, code, x, guards, expected) in [
            ("behind", "FV", 64, &[75, 75][..], None),
            ("in front", "FV", 65, &[60, 61], None),
            ("single", "FV", 65, &[60], Some(65)),
            ("too far", "FV", 64, &[78, 80], Some(64)),
            ("clear shot", "FV", 60, &[68, 69], Some(60)),
            ("own tank", "MTNK", 60, &[68, 69], None),
        ] {
            assert_eq!(
                sent(code, (&[x], guards), &[]),
                expected,
                "{name}, {code}, prey {x}, guards {guards:?}"
            );
        }
        assert_eq!(
            sent("FV", (&[64], &[75, 75]), &["--ablate", "armor-screen"]),
            Some(64)
        );
    }

    #[test]
    fn a_car_meets_him_when_he_comes_without_his_tanks() {
        assert_eq!(sent("FV", (&[63], &[]), &[]), Some(63));
        assert_eq!(sent("FV", (&[63], &[64; 3]), &[]), None, "well guarded");
        assert_eq!(sent("FV", (&[90], &[]), &[]), None, "far away");
        assert_eq!(sent("FV", (&[], &[63]), &[]), None, "a tank");
        // A tank helps as well, it only takes longer.
        assert_eq!(sent("MTNK", (&[63], &[]), &[]), Some(63));
        assert_eq!(sent("FV", (&[63], &[]), &["--ablate", "hounds"]), None);
    }
}
