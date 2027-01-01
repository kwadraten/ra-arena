//! How many guns against aircraft the base needs.
//!
//! A spy plane carries a camera as its weapon. It crossed the base in every
//! one of sixteen games, counted as an air force each time, and the house
//! paid a thousand credits for missiles while nine heavy tanks were coming.
use super::*;
use crate::{combat::Activity, production::Production, rules::Stats};

/// One site answers aircraft worth this much.
const SHARE: i64 = 2_000;
const MOST: usize = 3;

/// An aircraft that shoots, or lands somebody who does. `strict` asks whether
/// its weapon can hurt anything at all.
pub(crate) fn raider(s: &Stats, strict: bool) -> bool {
    let armed = if strict {
        s.primary.harms() || s.secondary.harms()
    } else {
        s.primary.base > 0
    };
    (s.air || s.aircraft) && (armed || s.seats > 0)
}

pub(crate) fn strict(t: &Turn) -> bool {
    t.policy.knobs.on("camera-plane")
}

/// Sites for a known air force, whatever stands already.
fn sites(value: i64) -> usize {
    (((value + SHARE - 1) / SHARE).max(1) as usize).min(MOST)
}

pub(super) const MOBILE: &[&str] = &["FV", "HTK", "YTNK"];

/// A damaged hull or a gunner who has replaced the missiles can hide a
/// missing interceptor. Discount at most one hull at the normal quota.
/// A replacement counts as soon as ordered, including its trip to the post.
pub(super) fn relief(t: &Turn, a: &Activity, p: &Production, air: bool, wanted: usize) -> bool {
    if wanted == 0 || t.w.count(MOBILE) != wanted {
        return false;
    }
    if !air {
        let op = &t.intel.directive.operation;
        if !t.w.units.iter().any(|&u| {
            u.occupants().is_some_and(|n| n > 0)
                && op.advancing_with_column(u)
                && t.book.profile(u).fortress()
        }) {
            return false;
        }
    }
    !MOBILE.iter().any(|c| p.requested(c))
        && !list(t.w.view, "production")
            .iter()
            .any(|q| MOBILE.contains(&text(q, "type")))
        && t.ids.units.iter().any(|(&id, &u)| {
            MOBILE.contains(&u.code)
                && (u.hp.is_some_and(|hp| hp < 30)
                    || u.occupants() == Some(1)
                        && a.riders.contains_key(&id)
                        && crate::valuation::range_cells(t.book.profile(u), true) > 0
                        && crate::valuation::range_cells(a.unit_profile(t, id, u), true) == 0)
        })
}

/// Sites that shoot at aircraft.
const SITES: [&str; 3] = ["NASAM", "NAFLAK", "YAGGUN"];
/// Hit points of an aircraft that no soldier brings down before it drops bombs.
const HULL: i32 = 1_000;

/// One airship was seen 3,000 frames before it arrived. Nothing was built
/// against it, and it took the yard, the war factory and five more houses. The
/// men shot it down to a quarter of its hull, so two sites would have done it.
pub(crate) fn airship(s: &Stats) -> bool {
    s.air && s.full >= HULL && raider(s, true)
}

/// Airships that are on their way as far as we know.
pub(super) fn ships(t: &Turn) -> usize {
    if !t.policy.knobs.on("airship") {
        return 0;
    }
    let k = &t.intel.knowledge;
    k.doubts.values().map(|d| d.ships).sum()
}

/// Ships that shell the base with missiles or planes, as far as we know.
///
/// Four missiles take a war factory, and one such ship fires them within 200
/// frames. In all six games that were not won on one map the first site stood
/// 2,000 to 7,000 frames after the first missile, and it was the only one.
pub(super) fn sieges(t: &Turn) -> usize {
    if !t.policy.knobs.on("sea-roof") {
        return 0;
    }
    let k = &t.intel.knowledge;
    k.doubts.values().map(|d| d.sieges).sum()
}

/// Lead with a single site if the other house could complete a bombardment
/// ship before our crew can supply power and finish construction. This does
/// not claim a sighting, grant a production offer or clear a busy slip.
pub(super) fn foreseen(t: &Turn) -> bool {
    use crate::knowledge::{Country, PORT_CODES, yard_links_for};
    let Some(due) = t.intel.knowledge.siege_eta else {
        return false;
    };
    if !t.policy.knobs.on("sea-roof")
        || !t.policy.maritime()
        || !(crate::campaign::island::crossing(t)
            || t.w.count(PORT_CODES) > 0
            || t.intel
                .targets
                .iter()
                .any(|e| e.enemy && (e.stats.naval || PORT_CODES.contains(&e.object.code))))
    {
        return false;
    }
    let Some(side) = t
        .intel
        .directive
        .country
        .faction()
        .or_else(|| Country::read(t.w).faction())
    else {
        return false;
    };
    let code = SITES[side.slot()];
    if t.book.technology_access(code) == Some(false) {
        return false;
    }
    let site = t.book.get(code, "building", 0, None);
    let mut lead = t.book.duration(site, 1).unwrap_or_default() as u32;
    if t.w
        .surplus
        .is_some_and(|v| v.saturating_add(site.power) < 0)
    {
        let plant = t.book.get(yard_links_for(side).power, "building", 0, None);
        lead = lead.saturating_add(t.book.duration(plant, 1).unwrap_or_default() as u32);
    }
    t.w.frame.saturating_add(lead) >= due
}

/// Sites that this many airships or siege ships are worth. Two sites shoot down
/// the first one before it has crossed the last ten cells and another house. A
/// volley has two missiles, and one site stops one of them.
fn enough(ships: usize, foreseen: bool) -> usize {
    match ships {
        0 => usize::from(foreseen),
        n => (n + 1).min(MOST),
    }
}

/// Current and required cover. Selling a site and ordering another one
/// should agree on how many are needed.
fn cover(t: &Turn, forecast: bool) -> (usize, usize) {
    let sites = |b: &&Object| SITES.contains(&b.code);
    let standing = t.w.bases.iter().filter(sites).count();
    (standing, enough(ships(t) + sieges(t), forecast))
}

pub(super) fn protects(t: &Turn, code: &str) -> bool {
    if !SITES.contains(&code) {
        return false;
    }
    let (standing, wanted) = cover(t, foreseen(t));
    standing > 0 && wanted >= standing
}

fn missing(t: &Turn) -> usize {
    let (standing, wanted) = cover(t, foreseen(t));
    wanted.saturating_sub(standing)
}

/// A site without current does not shoot.
fn dark(t: &Turn) -> bool {
    t.w.surplus.is_some_and(|v| v < 50)
}

/// Whether this comes before every other purchase.
pub(super) fn urgent(t: &Turn, code: &str) -> bool {
    (SITES.contains(&code) || t.book.kind(code) == Kind::Power && dark(t)) && missing(t) > 0
}

pub(super) enum Saving {
    /// The ledger may reserve cash for this offer.
    Site,
    /// Only defer ground tanks. Mobile interceptors and ships remain eligible.
    Pair,
}

/// A nearby naval screen can justify saving for the first gun once the
/// production clock has run down. A ferry alone cannot. The second gun
/// needs a real launcher and a short, credible path to the full price.
pub(super) fn save_for_site(
    t: &Turn,
    code: &str,
    shortfall: i32,
    production: &Production,
    oil: i64,
) -> Option<Saving> {
    if !SITES.contains(&code)
        || t.w.surplus.is_none_or(|slack| {
            slack.saturating_add(t.book.get(code, "building", 0, None).power) < 0
        })
        || list(t.w.view, "production")
            .iter()
            .any(|q| q["category"] == "defense")
    {
        return None;
    }
    let frames = production.ready_in(t, code, "defense")?;
    let standing = t.w.count(&SITES);
    let siege = sieges(t) > 0;
    if standing == 1 && siege {
        let active = t.w.bases.iter().any(|b| {
            SITES.contains(&b.code)
                && b.hp != Some(0)
                && b.raw["online"] != false
                && b.raw["underConstruction"] != true
        });
        if !active {
            return None;
        }
        if shortfall <= 0 {
            return Some(Saving::Site);
        }
        // Do not count a future deposit as cash. Only compare the wait
        // with one build cycle, and give up on a visible incoming salvo.
        let horizon = crate::macro_budget::HORIZON;
        let possible = oil.saturating_mul(i64::from(frames).min(horizon)) / horizon;
        return (possible >= i64::from(shortfall)
            && !t.intel.targets.iter().any(|e| {
                e.enemy
                    && e.object.hp != Some(0)
                    && crate::knowledge::PROJECTILE_CODES.contains(&e.object.code)
            }))
        .then_some(Saving::Pair);
    }
    if standing > 0 {
        return None;
    }
    if siege {
        return (shortfall <= 0).then_some(Saving::Site);
    }
    (foreseen(t)
        && t.intel.targets.iter().any(|e| {
            e.enemy
                && e.object.hp != Some(0)
                && crate::knowledge::SEA_SCREEN_CODES.contains(&e.object.code)
                && e.center().d(t.w.home) <= 22 * 22
        }))
    .then_some(Saving::Site)
}

/// Whether a finished site goes up at once.
pub(crate) fn awaited(t: &Turn, code: &str) -> bool {
    t.policy.knobs.on("sea-roof") && SITES.contains(&code) && missing(t) > 0
}

fn offer(t: &Turn, p: &Production, fits: impl Fn(&str) -> bool) -> Option<String> {
    (t.w.offers.iter())
        .filter(|x| x["kind"] == "produce")
        .map(|x| text(x, "type"))
        .filter(|c| fits(c) && !p.requested(c))
        .min_by_key(|c| (t.book.get(c, "building", 0, None).price, *c))
        .map(str::to_owned)
}

fn next_site(t: &Turn, p: &Production) -> Option<String> {
    offer(t, p, |c| SITES.contains(&c))
}

/// What to order against them.
pub(super) fn requests(t: &Turn, p: &Production) -> Vec<(u8, String)> {
    if missing(t) == 0 {
        return Vec::new();
    }
    let site = next_site(t, p).map(|c| (245, c));
    let plant = offer(t, p, |c| dark(t) && t.book.kind(c) == Kind::Power).map(|c| (246, c));
    plant.into_iter().chain(site).collect()
}

/// A forecast can bid for an idle slip. Only a known threat can displace
/// a gun already being built, or each new ground defence could be cancelled
/// on the next step before the site ever wins the bid.
pub(super) fn clear_slip<'a>(
    t: &Turn<'_, 'a>,
    p: &Production,
    a: &mut Activity,
    out: &mut Plan<'a>,
) {
    let (standing, wanted) = cover(t, false);
    if standing >= wanted {
        return;
    }
    let lane = || {
        list(t.w.view, "production")
            .iter()
            .filter(|q| q["category"] == "defense")
    };
    let mut heads = lane().filter(|q| q["state"] != "queued");
    let Some(gun) = heads.next() else {
        return;
    };
    let code = text(gun, "type");
    // The cancel offer identifies a type, never a particular copy.
    if heads.next().is_some()
        || code.is_empty()
        || SITES.contains(&code)
        || !matches!(text(gun, "state"), "building" | "paused")
        || !num(gun, "progress").is_some_and(|p| (0..focus::NEARLY).contains(&p))
        || production_count(gun) != 1
        || p.reordered_defense(code)
        || lane().any(|q| q["state"] == "queued" && text(q, "type") == code)
    {
        return;
    }
    // While infantry are at the gate, finish a needed gun before
    // buying redundant cover or waiting for an unfunded replacement.
    // A first usable missile site can still preempt a partial gun.
    if a.assessment.pickets(t).hold_gun(t, code)
        && (standing > 0
            || !next_site(t, p).is_some_and(|c| {
                let s = t.book.get(&c, "building", 0, None);
                s.cost_known
                    && s.price > 0
                    && t.w.cash.is_some_and(|n| n >= s.price)
                    && t.w.surplus.is_some_and(|n| n.saturating_add(s.power) >= 0)
            }))
    {
        return;
    }
    if let Some(x) = (t.w.offers.iter())
        .find(|x| x["kind"] == "cancel" && x["category"] == "defense" && x["type"] == code)
    {
        out.push((251, Offered(x)));
        a.events.push("flak_slip_cleared");
    }
}

/// The number of sites that the base should have now.
pub(super) fn wanted(t: &Turn) -> usize {
    let known = t.intel.knowledge.contacts.iter().filter_map(|c| {
        let s = t.book.get(&c.code, &c.category, 0, None);
        (!c.fixed && raider(&s, true) && !crate::knowledge::transient(&c.code))
            .then_some(i64::from(s.price))
    });
    sites(known.sum()).max(enough(ships(t) + sieges(t), false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_is_no_reason_for_missiles() {
        let book = crate::rules::tests::compile(
            "[AircraftTypes]\n1=SPYP\n2=ORCA\n3=SHAD\n[InfantryTypes]\n1=JUMPJET\n[VehicleTypes]\n1=HTNK\n\
             [SPYP]\nStrength=150\nPrimary=Camera\n[ORCA]\nStrength=150\nCost=1200\nPrimary=Bomb\n\
             [SHAD]\nStrength=175\nCost=1100\nPassengers=5\n\
             [JUMPJET]\nStrength=125\nCost=600\nPrimary=Bomb\nJumpJet=yes\nConsideredAircraft=yes\n\
             [HTNK]\nStrength=400\nCost=900\nPrimary=Bomb\n\
             [Camera]\nDamage=6\nRange=20\nWarhead=Dummy\n[Dummy]\nVerses=0%,0%,0%,0%,0%,0%,0%,0%,0%,0%,0%\n\
             [Bomb]\nDamage=50\nRange=6\nROF=60\nWarhead=HE\n[HE]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n",
        );
        let plane = |code: &str| book.get(code, "aircraft", 0, None);
        assert!(!raider(&plane("SPYP"), true));
        assert!(raider(&plane("SPYP"), false), "as it used to be");
        assert!(raider(&plane("ORCA"), true));
        assert!(!raider(&book.get("HTNK", "vehicle", 0, None), true));
    }

    #[test]
    fn a_site_for_every_few_planes() {
        assert_eq!((sites(0), sites(1_200), sites(2_000)), (1, 1, 1));
        assert_eq!((sites(3_600), sites(12_000)), (2, 3));
    }

    /// What is ordered, and whether the gun on the slip makes way for it, when
    /// an aircraft was seen `ago` frames before and then left sight.
    fn alarm(
        code: &str,
        ago: u32,
        sites: usize,
        power: i32,
        options: &[&str],
    ) -> (Vec<String>, bool) {
        inspect(code, ago, sites, power, options, |_| {})
    }

    fn inspect(
        code: &str,
        ago: u32,
        sites: usize,
        power: i32,
        options: &[&str],
        change: impl Fn(&mut serde_json::Value),
    ) -> (Vec<String>, bool) {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=ZEP\n2=DRED\n3=DEST\n[DRED]\nCost=2000\nStrength=800\nNaval=yes\n[DEST]\nCost=1000\nStrength=600\nNaval=yes\n[ZEP]\nCost=2000\nStrength=2000\nArmor=medium\nSpeed=5\nPrimary=Bomb\nBalloonHover=yes\nConsideredAircraft=yes\n\
             [InfantryTypes]\n1=JUMPJET\n2=E2\n[E2]\nCost=100\nStrength=125\nSpeed=4\nPrimary=Rifle\n[Rifle]\nDamage=15\nROF=20\nRange=4\nWarhead=HE\n[JUMPJET]\nCost=600\nStrength=125\nPrimary=Bomb\nJumpJet=yes\nConsideredAircraft=yes\n\
             [Bomb]\nDamage=250\nROF=50\nRange=2\nWarhead=HE\n[HE]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n\
             [BuildingTypes]\n1=GACNST\n2=NASAM\n3=GAPOWR\n4=GTGCAN\n5=GAPILL\n[GAPILL]\nCost=500\nIsBaseDefense=yes\nStrength=400\nPrimary=Rifle\n[GACNST]\nConstructionYard=yes\n[NASAM]\nCost=1000\nPower=-50\nIsBaseDefense=yes\n\
             [GAPOWR]\nCost=800\nPower=200\n[GTGCAN]\nCost=2000\nIsBaseDefense=yes",
        );
        let category = if code == "JUMPJET" {
            "infantry"
        } else {
            "vehicle"
        };
        let foe = serde_json::json!([{"id":"z","owner":"red","type":code,"category":category,"x":70,"y":20}]);
        let made =
            |c: &str, k: &str| serde_json::json!({"id":c,"kind":"produce","type":c,"category":k});
        let view = |frame: u32, enemies: serde_json::Value| {
            let mut houses = vec![
                serde_json::json!({"id":"y","type":"GACNST","category":"building","x":20,"y":20,"health":100}),
            ];
            houses.extend((0..sites).map(|i| {
                serde_json::json!({"id":format!("s{i}"),"type":"NASAM","category":"defense","x":24+i,"y":20,"health":100})
            }));
            serde_json::json!({"tick":frame/16,"frame":frame,"rally":[20,20],"units":[],"terrain":[],"neutralBuildings":[],
                "buildings":houses,"enemies":enemies,"maxOrdersPerStep":64,
                "players":[{"name":"blue","own":true,"human":true},{"name":"red","own":false,"human":true,"country":"Russians"}],
                "actions":[made("NASAM","defense"),made("GAPOWR","building"),
                    {"id":"stop","kind":"cancel","type":"GTGCAN","category":"defense"}],
                "production":[{"type":"GTGCAN","category":"defense","state":"building","progress":30}],
                "economy":{"credits":1200,"powerOutput":power,"powerDrain":100}})
        };
        let options = crate::options::Options::parse(options.iter().map(|&x| x.into()));
        let policy = options.unwrap().policy;
        let mut memory = crate::memory::Memory::default();
        let mut result = (Vec::new(), false);
        for (frame, enemies) in [(9_600, foe), (9_600 + ago, serde_json::json!([]))] {
            let mut v = view(frame, enemies);
            change(&mut v);
            let w = World::read(&v).unwrap();
            let mut map = crate::geography::Geography::default();
            map.update(&w);
            let mut intel = crate::strategic::Intel::read(&w, &book, policy);
            memory.observe(&w, &map, &book, &mut intel, policy);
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
            let p = Production::default();
            clear_slip(&t, &p, &mut Activity::default(), &mut out);
            let orders = requests(&t, &p);
            result = (orders.into_iter().map(|x| x.1).collect(), !out.is_empty());
        }
        result
    }

    #[test]
    fn a_mixed_assault_only_trades_a_needed_gun_for_first_usable_cover() {
        use serde_json::json;
        for (sites, power, cash, n, stop) in [
            (0, 300, 1200, 16, true),
            (0, 100, 1200, 16, false),
            (0, 300, 50, 16, false),
            (1, 300, 1200, 16, false),
            (1, 300, 1200, 2, true),
        ] {
            let result = inspect("ZEP", 160, sites, power, &[], |v| {
                v["production"][0]["type"] = json!("GAPILL");
                v["actions"][2]["type"] = json!("GAPILL");
                v["economy"]["credits"] = json!(cash);
                v["enemies"].as_array_mut().unwrap().extend((0..n).map(|i|{
                    json!({"id":format!("r{i}"),"owner":"red","type":"E2","category":"infantry","x":28+i%4,"y":20+i/4,"health":100})
                }));
            });
            assert_eq!(
                result.1, stop,
                "sites={sites} power={power} cash={cash} infantry={n}"
            );
        }
    }

    #[test]
    fn an_airship_out_of_sight_is_still_on_its_way() {
        let nothing = (Vec::<String>::new(), false);
        let site = (vec!["NASAM".to_owned()], true);
        assert_eq!(alarm("ZEP", 1_600, 0, 300, &[]), site);
        assert_eq!(alarm("ZEP", 1_600, 1, 300, &[]), site);
        let dark = alarm("ZEP", 1_600, 0, 100, &[]).0;
        assert_eq!(dark, ["GAPOWR", "NASAM"], "no current, no missiles");
        assert_eq!(alarm("ZEP", 1_600, 2, 300, &[]), nothing, "enough");
        assert_eq!(alarm("ZEP", 9_000, 0, 300, &[]), nothing, "old news");
        assert_eq!(alarm("JUMPJET", 160, 0, 300, &[]), nothing);
        let off = ["--ablate", "airship"];
        assert_eq!(alarm("ZEP", 1_600, 0, 300, &off), nothing);
    }

    #[test]
    fn a_siege_ship_that_left_sight_still_shells_the_base() {
        let nothing = (Vec::<String>::new(), false);
        let site = (vec!["NASAM".to_owned()], true);
        assert_eq!(alarm("DRED", 1_600, 0, 300, &[]), site);
        assert_eq!(alarm("DRED", 1_600, 1, 300, &[]), site);
        assert_eq!(alarm("DRED", 1_600, 2, 300, &[]), nothing, "enough");
        assert_eq!(alarm("DEST", 1_600, 0, 300, &[]), nothing, "no missiles");
        let off = ["--ablate", "sea-roof"];
        assert_eq!(alarm("DRED", 1_600, 0, 300, &off), nothing);
    }

    #[test]
    fn one_site_stands_before_the_first_missile() {
        assert_eq!((enough(0, false), enough(0, true)), (0, 1));
        assert_eq!((enough(1, true), enough(9, false)), (2, MOST));
    }

    #[test]
    fn a_forecast_can_bid_for_the_next_site_without_scrapping_the_current_gun() {
        use serde_json::{Value, json};
        let book = Book::default();
        let policy = crate::options::Policy {
            mode: crate::options::MatchMode::NavalWar,
            ..Default::default()
        };
        let mut view = json!({"tick":719, "frame":11504, "rally":[20,20], "maxOrdersPerStep":8,
            "terrain":[], "units":[], "neutralBuildings":[], "enemies":[],
            "players":[{"name":"blue","own":true,"country":"Alliance"},{"name":"red","own":false,"country":"Russians"}],
            "buildings":[{"id":"y","type":"GACNST","category":"building","x":20,"y":20,"health":100}],
            "actions":[{"id":"buy","kind":"produce","category":"defense","type":"NASAM"},
                       {"id":"stop","kind":"cancel","category":"defense","type":"GAPILL"}],
            "production":[{"category":"defense","type":"GAPILL","state":"building","progress":3}],
            "economy":{"credits":1200,"powerOutput":300,"powerDrain":100}});
        let step = |v: &Value, siege: bool| {
            let w = World::read(v).unwrap();
            let ids = crate::tracking::Registry::default().advance(&w, &book);
            let map = crate::geography::Geography::default();
            let mut intel = crate::strategic::Intel::read(&w, &book, policy);
            intel.directive.opening = crate::campaign::Opening::Island;
            intel.knowledge.siege_eta = Some(11504);
            intel
                .knowledge
                .doubts
                .entry("red".to_owned())
                .or_default()
                .sieges = usize::from(siege);
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &map,
                book: &book,
                policy,
            };
            let mut out = Plan::new();
            let p = Production::default();
            clear_slip(&t, &p, &mut Activity::default(), &mut out);
            let bid = requests(&t, &p).iter().any(|(_, code)| code == "NASAM");
            (bid, crate::execute::resolve(&w, out))
        };
        assert_eq!(step(&view, false), (true, vec![]));
        let stop = (true, vec!["stop".to_owned()]);
        assert_eq!(step(&view, true), stop);
        for row in [
            json!({"state":"queued","progress":0}),
            json!({"state":"building","progress":null}),
            json!({"state":"building","progress":-1}),
            json!({"state":"paused","progress":80}),
            json!({"state":"ready","progress":0}),
            json!({"state":"building","progress":3,"queued":1}),
        ] {
            let mut v = view.clone();
            v["production"][0]
                .as_object_mut()
                .unwrap()
                .extend(row.as_object().unwrap().clone());
            assert_eq!(step(&v, true).1.len(), 0, "{row}");
        }
        view["production"][0]["state"] = json!("paused");
        let cancel = view["actions"].as_array_mut().unwrap().pop().unwrap();
        assert!(step(&view, true).1.is_empty());
        view["actions"].as_array_mut().unwrap().push(cancel);
        assert_eq!(step(&view, true), stop);
        view["production"] = json!([]);
        assert!(step(&view, true).1.is_empty());
    }

    #[test]
    fn a_missing_screen_gun_can_replace_one_hull_but_never_a_pending_delivery() {
        use crate::{
            geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
        };
        use serde_json::json;
        let book = compile(
            "[VehicleTypes]\n4=BFRT\n[BFRT]\nOpenTopped=yes\nOmniCrusher=yes\nPassengers=5\nSpeed=4\nStrength=600\nPrimary=Gun\n\
            [FV]\nStrength=200\nCost=600\nPrimary=Flak\nWeapon1=Flak\nWeapon2=Gun\nSpeed=10\n\
            [Flak]\nWarhead=WH\n[InfantryTypes]\n3=GGI\n[GGI]\nIFVMode=0",
        );
        let map = Geography::default();
        let p = Production::default();
        for (case, want) in [
            ("ground rider", true),
            ("missile rider", false),
            ("unknown", false),
            ("lost seat", false),
            ("moving spare", false),
            ("queued", false),
            ("halted", false),
            ("alarm", true),
            ("turning back", false),
            ("damaged", true),
            ("repaired", false),
            ("resumed", true),
        ] {
            let mut v = json!({"tick":300,"frame":4800,"rally":[50,19],"buildings":[],"actions":[],"production":[],"enemies":[],"neutralBuildings":[],"terrain":[],
            "units":[
              {"id":"gun","type":"FV","category":"vehicle","x":10,"y":10,"health":100,"occupants":1},
              {"id":"escort","type":"BFRT","category":"vehicle","x":25,"y":10,"health":100,"occupants":4,"mission":"Move","moving":true,"destinationX":85,"destinationY":10}
            ]});
            if case == "moving spare" {
                v["units"].as_array_mut().unwrap().push(json!({"id":"spare","type":"FV","category":"vehicle","x":29,"y":18,"health":100,"occupants":0,"mission":"Move","moving":true}));
            }
            if case == "queued" {
                v["production"] = json!([{"category":"vehicle","type":"FV","state":"queued"}]);
            }
            if case == "lost seat" {
                v["units"][0]["occupants"] = json!(0);
            }
            if case == "turning back" {
                v["units"][1]["destinationX"] = json!(9);
            }
            if case == "damaged" {
                v["units"][0]["health"] = json!(29);
            }
            if case == "repaired" {
                v["units"][0]["health"] = json!(30);
            }
            let w = World::read(&v).unwrap();
            let ids = Registry::default().advance(&w, &book);
            let mut intel = Intel::read(&w, &book, Default::default());
            let op = &mut intel.directive.operation;
            op.advancing = true;
            op.ready = true;
            op.required = 1;
            op.available = 3;
            op.goal = Some(Cell(90, 10));
            op.allocation.now.assault = true;
            op.pause = matches!(case, "halted" | "alarm");
            let t = Turn {
                w: &w,
                ids: &ids,
                book: &book,
                map: &map,
                intel: &intel,
                policy: Default::default(),
            };
            let mut a = Activity::default();
            let gun = ids.id(w.units[0]);
            if !matches!(case, "unknown" | "damaged" | "repaired") {
                a.riders.insert(
                    gun,
                    if case == "missile rider" { "GGI" } else { "I" }.to_owned(),
                );
            }
            assert_eq!(relief(&t, &a, &p, case == "alarm", 1), want, "{case}");
        }
    }
}
