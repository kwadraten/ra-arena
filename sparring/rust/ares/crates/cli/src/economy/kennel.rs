//! One light vehicle for each desolator near the base, and one more.
//!
//! After the first battle no scout car was left. Three desolators stood in the
//! yard for 5,000 frames, every new soldier died at the door, and no harvester
//! unloaded any more. A refinery at thirty percent and a tank that cannot hurt
//! him held the money, and the rule for tank columns took the car off the belt.
use super::*;
use crate::fronts::hounds;

/// Cells from an own house within which he is as good as here. He walks as
/// far while the car is built.
const NEAR: i32 = 45;
/// Cars at most.
const MOST: usize = 3;
/// The light vehicle of each factory.
const CARS: [(&str, &str); 3] = [("GAWEAP", "FV"), ("NAWEAP", "HTK"), ("YAWEAP", "YTNK")];
/// Work that is thrown away for a car, in credits. The refund is full.
pub(super) const SUNK: i32 = 600;

/// The weapon of the desolators and launchers that are near, and their number.
fn prey<'a>(t: &Turn<'_, 'a>) -> Option<(crate::rules::Stats, usize)> {
    let mut near = (t.intel.targets.iter())
        .filter(|e| hounds::preys(t, e).is_some())
        .filter(|e| t.w.bases.iter().any(|b| b.pos.d(e.center()) <= NEAR * NEAR));
    let first = near.next()?;
    Some((first.stats, 1 + near.count()))
}

/// The weapon of those who are near, if there are too few cars against them.
fn gap(t: &Turn) -> Option<crate::rules::Stats> {
    let on = |x| t.policy.knobs.on(x);
    if !on("kennel") || !on("hounds") || t.policy.maritime() {
        return None;
    }
    let (foe, count) = prey(t)?;
    let cars = (t.w.units.iter())
        .filter(|u| u.category == "vehicle" && fits(t, u.code, &foe))
        .count();
    (cars < (count + 1).min(MOST)).then_some(foe)
}

fn fits(t: &Turn, code: &str, foe: &crate::rules::Stats) -> bool {
    !t.book.has_role(code, Role::Miner)
        && !t.book.has_role(code, Role::Mcv)
        && hounds::fits(&t.book.get(code, "vehicle", 0, None), foe)
}

fn belt<'a>(t: &Turn<'_, 'a>) -> impl Iterator<Item = &'a str> {
    (list(t.w.view, "production").iter())
        .filter(|q| text(q, "category") == "vehicle")
        .map(|q| text(q, "type"))
}

/// The car to order now, or the one on the belt that must be finished.
pub(super) fn wanted<'a>(t: &Turn<'_, 'a>) -> Option<&'a str> {
    let foe = gap(t)?;
    belt(t).find(|code| fits(t, code, &foe)).or_else(|| {
        (t.w.offers.iter())
            .filter(|x| x["kind"] == "produce" && text(x, "category") == "vehicle")
            .map(|x| text(x, "type"))
            .filter(|code| fits(t, code, &foe))
            .min_by_key(|code| (t.book.get(code, "vehicle", 0, None).price, *code))
    })
}

/// Whether this one leaves the belt for a car. A full belt offers nothing, so
/// the car of this side stands for it. A harvester at eighteen percent once
/// held the belt for 6,600 frames while three desolators stood in the yard.
pub(super) fn yields(t: &Turn, code: &str) -> bool {
    let Some(foe) = gap(t).filter(|foe| !belt(t).any(|c| fits(t, c, foe))) else {
        return false;
    };
    !t.book.has_role(code, Role::Mcv)
        && (t.w.bases.iter())
            .filter_map(|b| CARS.iter().find(|c| c.0 == b.code))
            .any(|c| fits(t, c.1, &foe))
}

/// Whether this can wait until the car is there: another dock or worker that
/// he would keep from working anyway.
pub(super) fn premature(t: &Turn, code: &str) -> bool {
    let dock = t.book.kind(code) == Kind::Refinery && count_kind(t.w, t.book, Kind::Refinery) > 0;
    let worker = t.book.has_role(code, Role::Miner)
        && t.w.count_codes(t.book.codes_of_role(Role::Miner)) >= 2;
    (dock || worker) && wanted(t).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
        world::World,
    };
    use serde_json::json;

    fn order(x: i32, cars: usize, belt: &str, options: &[&str]) -> (Option<String>, [bool; 2]) {
        against(("DESO", "infantry"), x, cars, belt, options)
    }

    /// The car that is ordered with this enemy at this column, and whether a
    /// second dock or the vehicle on the belt make way for it.
    fn against(
        foe: (&str, &str),
        x: i32,
        cars: usize,
        belt: &str,
        options: &[&str],
    ) -> (Option<String>, [bool; 2]) {
        let book = compile(
            "[VehicleTypes]\n1=FV\n2=MTNK\n3=CMIN\n4=V3\n[V3]\nCost=800\nStrength=150\nArmor=light\nSpeed=4\nPrimary=Rocket\n[Rocket]\nRange=18\nROF=150\nDamage=200\nWarhead=HE\n[FV]\nCost=600\nStrength=200\nArmor=light\nSpeed=10\nWeapon1=Missile\n\
             [MTNK]\nCost=700\nStrength=300\nArmor=heavy\nSpeed=7\nPrimary=Gun\n[CMIN]\nCost=1400\nHarvester=yes\nStrength=1000\n\
             [Missile]\nRange=6\nROF=50\nDamage=25\nBurst=2\nWarhead=HE\n[HE]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n\
             [Gun]\nRange=5\nROF=60\nDamage=65\nWarhead=AP\n[AP]\nVerses=10%,10%,15%,100%,100%,100%,60%,40%,30%,100%,100%\n\
             [InfantryTypes]\n1=DESO\n[DESO]\nCost=600\nStrength=150\nArmor=plate\nSpeed=4\nDeployer=yes\nDeployFire=yes\nPrimary=Beam\nSecondary=Field\n\
             [Beam]\nRange=6\nROF=50\nDamage=125\nWarhead=Rad\n[Rad]\nVerses=100%,100%,100%,20%,15%,10%,0%,0%,0%,100%,100%\n\
             [Field]\nRange=1\nROF=90\nDamage=1\nRadLevel=500\nWarhead=Site\n[Site]\nRadiation=yes\nCellSpread=8\nVerses=100%,100%,100%,20%,15%,10%,0%,0%,0%,100%,100%\n\
             [BuildingTypes]\n1=GACNST\n2=GAREFN\n[GACNST]\nConstructionYard=yes\n[GAREFN]\nRefinery=yes\nDockUnload=yes\nNumberOfDocks=1\nCost=2000",
        );
        let units = (0..cars)
            .map(|i| json!({"id":format!("c{i}"),"type":"FV","category":"vehicle","x":22+i,"y":20,"health":100}))
            .collect::<Vec<_>>();
        let made = |c: &str, k: &str| json!({"id":c,"kind":"produce","type":c,"category":k});
        let v = json!({"tick":900,"frame":14_400,"rally":[20,20],"units":units,"terrain":[],"neutralBuildings":[],
            "buildings":[{"id":"y","type":"GACNST","category":"building","x":20,"y":20,"health":100},
                {"id":"f","type":"GAWEAP","category":"building","x":14,"y":20,"health":100},
                {"id":"r","type":"GAREFN","category":"building","x":26,"y":20,"health":100}],
            "enemies":[{"id":"d","owner":"red","type":foe.0,"category":foe.1,"x":x,"y":20}],
            "actions":[made("MTNK","vehicle"),made("FV","vehicle")],"maxOrdersPerStep":64,
            "production":[{"type":belt,"category":"vehicle","state":"paused","progress":4}],
            "economy":{"credits":600,"powerOutput":100,"powerDrain":50}});
        let w = World::read(&v).unwrap();
        let options = crate::options::Options::parse(options.iter().map(|&x| x.into()));
        let policy = options.unwrap().policy;
        let mut map = Geography::default();
        map.update(&w);
        let intel = Intel::read(&w, &book, policy);
        let ids = Registry::default().advance(&w, &book);
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let car = wanted(&t).map(str::to_owned);
        (car, [premature(&t, "GAREFN"), yields(&t, belt)])
    }

    #[test]
    fn a_car_for_each_desolator_and_one_more() {
        let car = || Some("FV".to_owned());
        let none = (None, [false; 2]);
        assert_eq!(order(50, 0, "MTNK", &[]), (car(), [true; 2]));
        assert_eq!(order(50, 0, "CMIN", &[]), (car(), [true; 2]));
        let begun = order(50, 1, "FV", &[]);
        assert_eq!(begun, (car(), [true, false]), "the second one stays");
        assert_eq!(order(50, 2, "MTNK", &[]), none, "enough");
        assert_eq!(order(90, 0, "MTNK", &[]), none, "far away");
        for off in ["kennel", "hounds"] {
            assert_eq!(order(50, 0, "MTNK", &["--ablate", off]), none);
        }
    }

    #[test]
    fn a_rocket_launcher_is_hunted_too() {
        let launcher = |x, options: &[&str]| against(("V3", "vehicle"), x, 0, "", options);
        // A tank catches him as well, but the car is cheaper.
        assert_eq!(launcher(50, &[]).0.as_deref(), Some("FV"));
        assert_eq!(launcher(90, &[]).0, None, "far away");
        assert_eq!(launcher(50, &["--ablate", "rocket-hunt"]).0, None);
        let tank = against(("MTNK", "vehicle"), 50, 0, "", &[]);
        assert_eq!(tank.0, None, "that is the business of the army");
    }
}
