//! One light vehicle for each desolator near the base, and one more.
//!
//! After the first battle no scout car was left. Three desolators stood in the
//! yard for 5,000 frames, every new soldier died at the door, and no harvester
//! unloaded any more. A refinery at thirty percent and a tank that cannot hurt
//! him held the money, and the rule for tank columns took the car off the belt.
use super::*;
use crate::combat::screening;

/// Cells from an own house within which he is as good as here. He walks as
/// far while the car is built.
const NEAR: i32 = 45;
/// Cars at most.
const MOST: usize = 3;
/// The light vehicle of each factory.
const CARS: [(&str, &str); 3] = [("GAWEAP", "FV"), ("NAWEAP", "HTK"), ("YAWEAP", "YTNK")];
pub(super) fn cars() -> impl Iterator<Item = &'static str> {
    CARS.into_iter().map(|(_, code)| code)
}
/// Work that is thrown away for a car, in credits. The refund is full.
pub(super) const SUNK: i32 = 600;

/// The weapon of the desolators and launchers that are near, and their number.
fn prey(t: &Turn, immediate: bool) -> Option<(crate::rules::Stats, usize)> {
    let mut near = (t.intel.targets.iter()).filter(|e| {
        screening::reach(e, &t.policy.knobs).is_some_and(|reach| {
            let cells = if immediate { reach } else { NEAR };
            t.w.bases
                .iter()
                .any(|b| b.pos.d(e.center()) <= cells * cells)
        })
    });
    let first = near.next()?;
    Some((first.stats, 1 + near.count()))
}

/// The weapon of those who are near, if there are too few cars against them.
fn gap(t: &Turn, alert: &field::Alert) -> Option<crate::rules::Stats> {
    let on = |x| t.policy.knobs.on(x);
    if !on("kennel") || !on("hounds") || t.policy.maritime() {
        return None;
    }
    let (foe, count) = prey(t, false)?;
    // A second escort for a distant desolator cannot replace a battle
    // tank while the yard is under an armored attack. Finish a car already
    // on the belt and allow one for a threat the hunt can reach now.
    let d = &t.intel.directive;
    let pressed = d.operation.recall
        && d.local_pressure > 0
        && d.country.soviet()
        && on("armor-screen")
        && crate::campaign::land_duel(t.w, t.policy)
        && armor::close(t)
        && !belt(t).any(|code| fits(t, alert, code, &foe));
    let (foe, limit) = if pressed {
        (prey(t, true)?.0, 1)
    } else {
        (foe, quota(count, frugal::column(t)))
    };
    let cars = (t.w.units.iter())
        .filter(|u| {
            u.category == "vehicle"
                && !(alert.enabled && u.code == crate::knowledge::DRONE_CODE)
                && fits(t, alert, u.code, &foe)
        })
        .count();
    // A queued drone is a commitment. An existing one has to be able to
    // intervene and free of any conflicting assignment as well.
    let drones = if alert.drones > 0 && fits(t, alert, crate::knowledge::DRONE_CODE, &foe) {
        alert.drones
    } else {
        0
    };
    // The reserve car must not cancel the only tank in production while
    // the enemy armor outnumbers us. Keep the first pair, and add a third
    // only against three actual threats.
    (cars + drones < limit).then_some(foe)
}

fn quota(count: usize, armor: bool) -> usize {
    let escorts = if armor { count.max(2) } else { count + 1 };
    escorts.min(MOST)
}

fn fits(t: &Turn, alert: &field::Alert, code: &str, foe: &crate::rules::Stats) -> bool {
    let own = t.book.get(code, "vehicle", 0, None);
    // Protect a committed interceptor for as long as its local task exists.
    // The new-order menu below still nominates the ordinary car. A different
    // answer can replace that claim only through production search.
    if code == crate::knowledge::DRONE_CODE && alert.enabled {
        return screening::intercepts(&own, foe) && alert.target(t).is_some();
    }
    !t.book.has_role(code, Role::Miner)
        && !t.book.has_role(code, Role::Mcv)
        && screening::fits(&own, foe)
}

fn belt<'a>(t: &Turn<'_, 'a>) -> impl Iterator<Item = &'a str> {
    (list(t.w.view, "production").iter())
        .filter(|q| text(q, "category") == "vehicle")
        .map(|q| text(q, "type"))
}

fn offers<'a>(t: &Turn<'_, 'a>) -> impl Iterator<Item = &'a str> {
    t.w.offers
        .iter()
        .copied()
        .filter(|x| x["kind"] == "produce" && text(x, "category") == "vehicle")
        .map(|x| text(x, "type"))
}

// The same live workforce, including deployed crews, governs both an
// admission and its cancellation. The first replacement restores income.
fn can_wait(t: &Turn, workers: usize, code: &str) -> bool {
    !t.book.has_role(code, Role::Mcv) && (workers > 0 || !t.book.has_role(code, Role::Miner))
}

/// One observation's shortage, expressed only as a type and the ability
/// to replace a queue head. Workers and the actual order remain live inputs.
#[derive(Default)]
pub(super) struct Escort {
    wanted: Option<String>,
    replace: bool,
}

impl Assessment {
    pub(super) fn escort(&self, t: &Turn) -> &Escort {
        self.escort.get_or_init(|| Escort::assess(t, self.field(t)))
    }
}

impl Escort {
    fn assess(t: &Turn, alert: &field::Alert) -> Self {
        let Some(foe) = gap(t, alert) else {
            return Self::default();
        };
        if let Some(code) = belt(t).find(|code| fits(t, alert, code, &foe)) {
            return Self {
                wanted: Some(code.to_owned()),
                replace: false,
            };
        }
        let mut menu = offers(t).peekable();
        if menu.peek().is_some() {
            // Even a menu without a suitable car supersedes the fallback.
            let wanted = menu
                .filter(|code| *code != crate::knowledge::DRONE_CODE)
                .filter(|code| fits(t, alert, code, &foe))
                .min_by_key(|code| (t.book.get(code, "vehicle", 0, None).price, *code));
            return Self {
                wanted: wanted.map(str::to_owned),
                replace: wanted.is_some(),
            };
        }
        // A full belt may hide the whole menu. A known factory can justify
        // a cancellation, but cannot grant a new order.
        let replace = (t.w.bases.iter())
            .filter_map(|b| CARS.iter().find(|c| c.0 == b.code))
            .any(|c| fits(t, alert, c.1, &foe));
        Self {
            wanted: None,
            replace,
        }
    }

    pub(super) fn wanted(&self) -> Option<&str> {
        self.wanted.as_deref()
    }

    pub(super) fn yields(&self, t: &Turn, workers: usize, code: &str) -> bool {
        self.replace && can_wait(t, workers, code)
    }

    pub(super) fn premature(&self, t: &Turn, workers: usize, code: &str) -> bool {
        let dock =
            t.book.kind(code) == Kind::Refinery && count_kind(t.w, t.book, Kind::Refinery) > 0;
        (dock || t.book.has_role(code, Role::Miner))
            && can_wait(t, workers, code)
            && self.wanted.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
        world::World,
    };
    use serde_json::json;

    #[test]
    fn two_escorts_hold_the_belt_until_a_third_threat_is_observed() {
        for (threats, desired, previous) in [(1, 2, 2), (2, 2, 3), (3, 3, 3), (9, 3, 3)] {
            assert_eq!(quota(threats, true), desired, "count {threats}");
            assert_eq!(quota(threats, false), previous, "legacy {threats}");
        }
    }

    #[test]
    fn one_escort_quote_is_shared_but_a_fresh_decision_reads_the_new_menu() {
        let (book, mut row) = scene(("DESO", "infantry"), 50, 0, "CMIN");
        for (case, menu, expected, clear) in [
            ("offered", row["actions"].clone(), Some("FV"), true),
            ("full belt", json!([]), None, true),
            (
                "no substitute",
                json!([{"id":"again","kind":"produce","type":"CMIN","category":"vehicle"}]),
                None,
                false,
            ),
        ] {
            let first = Assessment::default();
            row["actions"] = menu;
            at(&book, &row, &[], |t| {
                assert!(first.escort.get().is_none(), "{case}");
                let current = first.escort(t);
                assert_eq!(current.wanted(), expected, "{case}");
                assert_eq!(current.yields(t, 1, "CMIN"), clear, "{case}");
                assert!(!current.yields(t, 0, "CMIN"), "{case}");
                assert_eq!(
                    current.premature(t, 1, "GAREFN"),
                    expected.is_some(),
                    "{case}"
                );
                assert!(std::ptr::eq(current, first.escort(t)), "{case}");
            });
        }
    }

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
        let (book, v) = scene(foe, x, cars, belt);
        at(&book, &v, options, |t| {
            let report = Assessment::default();
            let escort = report.escort(t);
            (
                escort.wanted().map(str::to_owned),
                [escort.premature(t, 1, "GAREFN"), escort.yields(t, 1, belt)],
            )
        })
    }

    fn scene(foe: (&str, &str), x: i32, cars: usize, belt: &str) -> (Book, serde_json::Value) {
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
        (book, v)
    }

    fn at<R>(
        book: &Book,
        v: &serde_json::Value,
        options: &[&str],
        test: impl FnOnce(&Turn) -> R,
    ) -> R {
        let w = World::read(v).unwrap();
        let options = crate::options::Options::parse(options.iter().map(|&x| x.into()));
        let policy = options.unwrap().policy;
        let mut map = Geography::default();
        map.update(&w);
        let intel = Intel::read(&w, book, policy);
        let ids = Registry::default().advance(&w, book);
        test(&Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book,
            policy,
        })
    }

    #[test]
    fn a_worker_that_gave_way_cannot_take_the_next_vehicle_slot_back() {
        use crate::{combat::Activity, execute, production::Production};
        let (book, base) = scene(("DESO", "infantry"), 50, 0, "CMIN");
        for (case, active, progress, expected) in [
            ("last worker", 0, Some(0), None),
            ("recover", 0, None, Some("mine")),
            ("exhausted", 0, None, Some("FV")),
            ("interrupt", 1, Some(0), Some("stop")),
            ("replace", 1, None, Some("FV")),
            ("no cash", 1, None, Some("FV")),
            ("extra", 2, Some(4), Some("stop")),
            ("reserve", 2, None, Some("FV")),
            ("committed", 1, Some(70), None),
            ("blocked menu", 1, Some(0), Some("stop")),
            ("not offered", 1, Some(0), None),
            ("no substitute", 1, None, Some("mine")),
            ("clear", 1, None, Some("mine")),
        ] {
            let mut v = base.clone();
            // A first observation with three full seasons and no income
            // invokes liquidation. Test that boundary separately from a
            // replacement worker that is still allowed to earn.
            if case != "exhausted" {
                v["tick"] = json!(899);
                v["frame"] = json!(14_384);
            }
            v["economy"]["credits"] = json!(if case == "no cash" { 0 } else { 18 });
            for i in 0..active {
                v["units"].as_array_mut().unwrap().push(json!({
                    "id":format!("m{i}"),"type":"CMIN","category":"vehicle","x":20+i,"y":22,"health":100
                }));
            }
            if case == "clear" {
                v["enemies"] = json!([]);
            }
            if matches!(case, "not offered" | "no substitute") {
                v["actions"] = json!([]);
            }
            v["actions"].as_array_mut().unwrap().push(json!({
                "id":"mine","kind":"produce","category":"vehicle","type":"CMIN"
            }));
            if case == "blocked menu" {
                v["actions"] = json!([]);
            }
            if let Some(done) = progress {
                v["production"][0]["progress"] = done.into();
                v["actions"].as_array_mut().unwrap().push(json!({
                    "id":"stop","kind":"cancel","category":"vehicle","type":"CMIN"
                }));
            } else {
                v["production"] = json!([]);
            }
            at(&book, &v, &[], |t| {
                let mut m = Investment::default();
                let mut tasks = Activity::default();
                m.observe(t, &mut tasks);
                assert_eq!(m.active, active, "{case}");
                let mut p = Production::default();
                p.observe(t);
                assert_eq!(liquidate::over(t, &p), case == "exhausted", "{case}");
                let mut out = vec![];
                armor::clear_belt(t, m.active, &mut tasks, &mut out);
                // The early worker bid outranks the hunter. Both still go
                // through the live quotation and the regular queue solver.
                let mut requests = vec![Request::from_pair((251, "CMIN"))];
                if let Some(car) = tasks.assessment.escort(t).wanted() {
                    requests.push(Request::from_pair((246, car)));
                }
                let _ = schedule::Offers::read(t.w, EconomyPolicy::read(&t.policy.knobs), &p)
                    .suggest(
                        t,
                        &m,
                        &tasks,
                        &crate::relay::Requests::default(),
                        &mut requests,
                        &mut out,
                    );
                let orders = execute::resolve(t.w, out);
                assert_eq!(orders, expected.into_iter().collect::<Vec<_>>(), "{case}");
            });
        }
    }

    #[test]
    fn a_recalled_column_keeps_the_tank_while_a_reserve_car_can_wait() {
        let book = compile(
            "[VehicleTypes]\n1=HTK\n2=HTNK\n[HTK]\nCost=500\nStrength=180\nArmor=heavy\nSpeed=8\nPrimary=TrackGun\n\
            [HTNK]\nCost=900\nStrength=400\nArmor=heavy\nSpeed=6\nPrimary=Gun\n[Gun]\nRange=6\nROF=60\nDamage=90\nWarhead=AP\n\
            [AP]\nVerses=10%,10%,15%,100%,100%,100%,60%,40%,30%,100%,100%\n[TrackGun]\nRange=5\nROF=25\nDamage=25\nWarhead=HE\n\
            [HE]\nVerses=150%,125%,100%,60%,10%,10%,30%,20%,10%,100%,100%\n[InfantryTypes]\n1=DESO\n\
            [DESO]\nCost=600\nStrength=150\nArmor=plate\nSpeed=4\nDeployer=yes\nDeployFire=yes\nPrimary=Beam\nSecondary=Field\n\
            [Beam]\nRange=6\nROF=50\nDamage=125\nWarhead=Rad\n[Rad]\nVerses=100%,100%,100%,20%,15%,10%,0%,0%,0%,100%,100%\n\
            [Field]\nRange=1\nROF=90\nDamage=1\nRadLevel=500\nWarhead=Site\n[Site]\nRadiation=yes\nCellSpread=8\nVerses=100%,100%,100%,20%,15%,10%,0%,0%,0%,100%,100%\n\
            [BuildingTypes]\n1=NACNST\n2=NAWEAP\n[NACNST]\nConstructionYard=yes\n[NAWEAP]\nFactory=UnitType\n",
        );
        for (case, cars, x, queue, wants, clear) in [
            ("far", 0, 44, "HTNK", false, false),
            ("ready", 1, 34, "HTNK", false, false),
            ("first", 0, 38, "HTNK", true, true),
            ("outside", 0, 39, "HTNK", false, false),
            ("committed", 1, 44, "HTK", true, false),
            ("release", 1, 44, "HTNK", true, true),
            ("quiet", 1, 44, "HTNK", true, true),
            ("disabled", 1, 44, "HTNK", true, true),
        ] {
            let units=(0..cars).map(|n|json!({"id":format!("car-{n}"),"type":"HTK","x":25,"y":20,"category":"vehicle","health":100})).collect::<Vec<_>>();
            let v = json!({"tick":960,"frame":15360,"rally":[20,20],"terrain":[],"exploredTerrain":[],"neutralBuildings":[],"units":units,
                "players":[{"own":true,"country":"Russians"},{"own":false,"country":"Arabs","human":true}],"allies":[],
                "buildings":[{"id":"base","type":"NACNST","category":"building","x":20,"y":20,"health":100},{"id":"works","type":"NAWEAP","category":"building","x":14,"y":20,"health":100}],
                "enemies":[{"id":"a","owner":"red","type":"DESO","category":"infantry","x":x,"y":20,"health":100}],
                "production":[{"type":queue,"category":"vehicle","state":"building","progress":7}],
                "actions":[{"id":"car","kind":"produce","category":"vehicle","type":"HTK"},{"id":"tank","kind":"produce","category":"vehicle","type":"HTNK"}],
                "economy":{"credits":620}});
            let w = World::read(&v).unwrap();
            let mut p = crate::options::Policy {
                short_game: Some(true),
                ..Default::default()
            };
            if case == "disabled" {
                p.knobs =
                    crate::options::Options::parse(["--ablate", "armor-screen"].map(Into::into))
                        .unwrap()
                        .policy
                        .knobs;
            }
            let mut i = Intel::read(&w, &book, p);
            i.directive.country = crate::campaign::Country::Russia;
            i.directive.operation.recall = case != "release";
            i.directive.local_pressure = if case == "quiet" { 0 } else { 3600 };
            let mut tank = crate::memory::Contact::house("HTNK", Cell(30, 22));
            tank.category = "vehicle".into();
            tank.fixed = false;
            tank.seen = w.frame;
            i.knowledge.contacts.push(tank);
            let g = Geography::default();
            let ids = Registry::default().advance(&w, &book);
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &i,
                book: &book,
                map: &g,
                policy: p,
            };
            let report = Assessment::default();
            assert_eq!(report.escort(&t).wanted(), wants.then_some("HTK"), "{case}");
            assert_eq!(report.escort(&t).yields(&t, 0, queue), clear, "{case}");
        }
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
